//! Seção-tipo e cálculo transversal exato de ensecadeira (aterro zoneado com limpeza e
//! trincheira de vedação até a rocha).
//!
//! Convenção de coordenadas: `x` negativo corresponde ao lado de **montante**
//! ([`Lado::Esquerdo`]), `x` positivo corresponde ao lado de **jusante**
//! ([`Lado::Direito`]), com o eixo de projeto em `x = 0`.
//!
//! O cálculo de áreas e polígonos é feito por colunas exatas (regra do trapézio),
//! particionando o eixo `x` em todos os vértices do terreno e da rocha, bordas da crista,
//! pés dos taludes, quebras das zonas, bordas da trincheira e todos os cruzamentos exatos
//! entre pares das funções lineares por partes envolvidas. Faces verticais de zonas
//! (`talude_montante == 0` ou `talude_jusante == 0`) são tratadas por limites laterais em
//! cada subintervalo.

use std::fmt;

use civil_base::{ErroCivil, ForaDoDominio, Grandeza, Invalida, Ponto2, tol};

use crate::geometria::Curva;
use crate::parametros::Lado;
use crate::perfil::PerfilTransversal;
use crate::secao::{ErroNaSecao, SecaoTipo};
use crate::soma::SomaCompensada;

/// Número máximo de zonas internas permitidas em uma ensecadeira.
pub const MAX_ZONAS_ENSECADEIRA: usize = 8;

/// Definição da cota da crista da ensecadeira.
#[derive(Debug, Clone, PartialEq)]
pub enum CristaEnsecadeira {
    /// Cota fixa constante ao longo do eixo, em m.
    CotaFixa(f64),
    /// Nome de um perfil longitudinal que fornece a cota da crista em cada estaca.
    Perfil(String),
}

/// Zona interna de uma ensecadeira (ex.: núcleo de argila, filtro, transição).
///
/// A zona é definida por um trapézio com topo horizontal na cota `z_crista - rebaixo_topo`,
/// centrado em `afastamento` com largura `largura_topo`, descendo com taludes `H:V`
/// (`talude_montante` para `x` negativo e `talude_jusante` para `x` positivo). Talude igual
/// a zero representa face vertical (a zona termina exatamente na borda do topo).
#[derive(Debug, Clone)]
pub struct ZonaEnsecadeira {
    /// Nome identificador da zona (ex.: `"nucleo"`, `"transicao"`).
    pub nome: String,
    /// Nome do material de aterro da zona (ex.: `"argila"`, `"nucleo"`, `"transicao"`).
    pub material: String,
    /// Afastamento do centro do topo da zona em relação ao eixo, em m (negativo = montante).
    pub afastamento: f64,
    /// Largura do topo da zona, em m (`>= 0`).
    pub largura_topo: f64,
    /// Rebaixo do topo da zona em relação à cota da crista, em m (`>= 0`).
    pub rebaixo_topo: f64,
    /// Talude do lado de montante (`H:V`, `>= 0`; zero indica face vertical).
    pub talude_montante: f64,
    /// Talude do lado de jusante (`H:V`, `>= 0`; zero indica face vertical).
    pub talude_jusante: f64,
}

impl ZonaEnsecadeira {
    pub(crate) fn validar(&self) -> Result<(), ErroCivil> {
        validar_texto_nao_vazio(&self.nome)?;
        validar_texto_nao_vazio(&self.material)?;
        validar_finito(self.afastamento, Grandeza::Comprimento)?;
        validar_nao_negativo(self.largura_topo, Grandeza::Comprimento)?;
        validar_nao_negativo(self.rebaixo_topo, Grandeza::Comprimento)?;
        validar_nao_negativo(self.talude_montante, Grandeza::Talude)?;
        validar_nao_negativo(self.talude_jusante, Grandeza::Talude)?;
        Ok(())
    }

    pub(crate) fn x_topo_esq(&self) -> f64 {
        self.afastamento - 0.5 * self.largura_topo
    }

    pub(crate) fn x_topo_dir(&self) -> f64 {
        self.afastamento + 0.5 * self.largura_topo
    }

    /// Avalia o trapézio da zona nos limites laterais `(z(a+), z(b-))` do subintervalo `(a, b)`.
    ///
    /// Assume que `x_topo_esq` e `x_topo_dir` não estão no interior de `(a, b)`, de modo
    /// que o ramo é único e determinado pelo ponto médio `x_mid`. Retorna `None` quando o
    /// subintervalo está fora do domínio por causa de uma face vertical (`talude == 0`).
    pub(crate) fn avaliar_no_subintervalo(
        &self,
        z_crista: f64,
        a: f64,
        b: f64,
    ) -> Option<(f64, f64)> {
        let x_mid = 0.5 * (a + b);
        let x_esq = self.x_topo_esq();
        let x_dir = self.x_topo_dir();
        let z_topo = z_crista - self.rebaixo_topo;
        if x_mid < x_esq {
            if self.talude_montante <= 0.0 {
                None
            } else {
                let za = z_topo + (a - x_esq) / self.talude_montante;
                let zb = z_topo + (b - x_esq) / self.talude_montante;
                Some((za, zb))
            }
        } else if x_mid > x_dir {
            if self.talude_jusante <= 0.0 {
                None
            } else {
                let za = z_topo - (a - x_dir) / self.talude_jusante;
                let zb = z_topo - (b - x_dir) / self.talude_jusante;
                Some((za, zb))
            }
        } else {
            Some((z_topo, z_topo))
        }
    }
}

/// Trincheira de vedação escavada a partir da linha de limpeza até o topo de rocha.
#[derive(Debug, Clone)]
pub struct TrincheiraEnsecadeira {
    /// Largura do fundo da trincheira sobre a rocha, em m (`> 0`).
    pub largura_fundo: f64,
    /// Talude das paredes da trincheira (`H:V`, `> 0`).
    pub talude: f64,
    /// Afastamento do centro do fundo da trincheira em relação ao eixo, em m.
    pub afastamento: f64,
    /// Material de preenchimento da trincheira (somado ao aterro desse material).
    pub material: String,
}

impl TrincheiraEnsecadeira {
    pub(crate) fn validar(&self) -> Result<(), ErroCivil> {
        validar_positivo(self.largura_fundo, Grandeza::Comprimento)?;
        validar_positivo(self.talude, Grandeza::Talude)?;
        validar_finito(self.afastamento, Grandeza::Comprimento)?;
        validar_texto_nao_vazio(&self.material)?;
        Ok(())
    }

    pub(crate) fn x_fundo_esq(&self) -> f64 {
        self.afastamento - 0.5 * self.largura_fundo
    }

    pub(crate) fn x_fundo_dir(&self) -> f64 {
        self.afastamento + 0.5 * self.largura_fundo
    }
}

/// Parâmetros de entrada para criar uma [`SecaoTipoEnsecadeira`].
#[derive(Debug, Clone)]
pub struct ParametrosEnsecadeira {
    /// Nome da ensecadeira (não vazio).
    pub nome: String,
    /// Definição da cota da crista (fixa ou por perfil longitudinal).
    pub crista: CristaEnsecadeira,
    /// Largura da crista, em m (`> 0`).
    pub largura_crista: f64,
    /// Afastamento do centro da crista em relação ao eixo, em m (padrão `0.0`).
    pub afastamento_crista: f64,
    /// Talude externo de montante (`H:V`, `> 0`, lado `x < 0`).
    pub talude_montante: f64,
    /// Talude externo de jusante (`H:V`, `> 0`, lado `x > 0`).
    pub talude_jusante: f64,
    /// Nome do material da casca externa (ex.: `"enrocamento"`).
    pub material_casca: String,
    /// Zonas internas em ordem de prioridade (0 a 8; a primeira ganha onde houver sobreposição).
    pub zonas: Vec<ZonaEnsecadeira>,
    /// Espessura da limpeza do terreno sob a base da ensecadeira, em m (`>= 0`).
    pub espessura_limpeza: f64,
    /// Trincheira de vedação opcional até o topo de rocha.
    pub trincheira: Option<TrincheiraEnsecadeira>,
    /// Faixa de busca lateral a partir do eixo, em m (`> 0`).
    pub faixa_busca: f64,
}

/// Seção-tipo de ensecadeira validada.
#[derive(Debug, Clone)]
pub struct SecaoTipoEnsecadeira {
    nome: String,
    crista: CristaEnsecadeira,
    largura_crista: f64,
    afastamento_crista: f64,
    talude_montante: f64,
    talude_jusante: f64,
    material_casca: String,
    zonas: Vec<ZonaEnsecadeira>,
    espessura_limpeza: f64,
    trincheira: Option<TrincheiraEnsecadeira>,
    faixa_busca: f64,
}

/// Aviso emitido durante o cálculo de uma seção de ensecadeira (não impede o cálculo).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AvisoEnsecadeira {
    /// A rocha está acima ou no nível da limpeza em toda a largura do fundo da trincheira:
    /// trincheira dispensada nesta seção.
    RochaAcimaDaLimpeza,
    /// A linha de limpeza está acima ou no nível da crista em toda a sua largura:
    /// seção vazia em ombreira.
    SecaoEmOmbreira,
}

impl fmt::Display for AvisoEnsecadeira {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RochaAcimaDaLimpeza => write!(
                f,
                "topo de rocha acima ou no nível da limpeza em todo o fundo da trincheira: \
                 trincheira dispensada nesta seção"
            ),
            Self::SecaoEmOmbreira => write!(
                f,
                "terreno após limpeza acima da crista (ombreira): seção vazia"
            ),
        }
    }
}

/// Área calculada de um material de aterro na seção da ensecadeira, em m².
#[derive(Debug, Clone)]
pub struct AreaMaterialEnsecadeira {
    /// Nome do material.
    pub material: String,
    /// Área transversal do material nesta seção, em m².
    pub area: f64,
}

/// Polígonos fechados (anti-horários) pertencentes a um material de aterro para desenho.
///
/// Um mesmo material pode possuir múltiplos polígonos desconexos (por exemplo, a casca
/// dividida em montante e jusante quando o núcleo alcança a crista).
#[derive(Debug, Clone)]
pub struct PoligonosMaterial {
    /// Nome do material.
    pub material: String,
    /// Lista de polígonos fechados (sem repetir o primeiro ponto no final), em `(x, z)`.
    pub poligonos: Vec<Vec<Ponto2>>,
}

/// Resultado do cálculo transversal de uma seção de ensecadeira.
#[derive(Debug, Clone)]
pub struct SecaoEnsecadeira {
    vazia: bool,
    cota_crista: f64,
    borda_crista_montante: Ponto2,
    borda_crista_jusante: Ponto2,
    pe_montante: Option<Ponto2>,
    pe_jusante: Option<Ponto2>,
    areas_materiais: Vec<AreaMaterialEnsecadeira>,
    area_limpeza: f64,
    area_trincheira: f64,
    avisos: Vec<AvisoEnsecadeira>,
    poligonos: Vec<PoligonosMaterial>,
    contorno_externo: Vec<Ponto2>,
    linha_limpeza: Vec<Ponto2>,
    linha_base: Vec<Ponto2>,
    terreno: Vec<Ponto2>,
    rocha: Vec<Vec<Ponto2>>,
}

impl SecaoEnsecadeira {
    /// Indica se a seção é vazia (ombreira: nenhum ponto com contorno acima da limpeza).
    pub fn vazia(&self) -> bool {
        self.vazia
    }

    /// Cota da crista utilizada nesta seção, em m.
    pub fn cota_crista(&self) -> f64 {
        self.cota_crista
    }

    /// Borda de montante da crista `(x_esq, z_crista)`.
    pub fn borda_crista_montante(&self) -> Ponto2 {
        self.borda_crista_montante
    }

    /// Borda de jusante da crista `(x_dir, z_crista)`.
    pub fn borda_crista_jusante(&self) -> Ponto2 {
        self.borda_crista_jusante
    }

    /// Pé do talude de montante `(x, z)`, ou `None` em seção vazia (ombreira).
    pub fn pe_montante(&self) -> Option<Ponto2> {
        self.pe_montante
    }

    /// Pé do talude de jusante `(x, z)`, ou `None` em seção vazia (ombreira).
    pub fn pe_jusante(&self) -> Option<Ponto2> {
        self.pe_jusante
    }

    /// Áreas de aterro por material, em ordem determinística.
    pub fn areas_materiais(&self) -> &[AreaMaterialEnsecadeira] {
        &self.areas_materiais
    }

    /// Área de aterro de um material específico, em m² (`0.0` se não existir na seção).
    pub fn area_material(&self, material: &str) -> f64 {
        self.areas_materiais
            .iter()
            .find(|a| a.material == material)
            .map_or(0.0, |a| a.area)
    }

    /// Soma total das áreas de todos os materiais de aterro, em m².
    pub fn area_aterro_total(&self) -> f64 {
        let mut s = SomaCompensada::nova();
        for a in &self.areas_materiais {
            s.somar(a.area);
        }
        s.valor()
    }

    /// Área de escavação da limpeza entre os pés dos taludes, em m².
    pub fn area_limpeza(&self) -> f64 {
        self.area_limpeza
    }

    /// Área de escavação da trincheira de vedação, em m².
    pub fn area_trincheira(&self) -> f64 {
        self.area_trincheira
    }

    /// Avisos emitidos durante o cálculo da seção.
    pub fn avisos(&self) -> &[AvisoEnsecadeira] {
        &self.avisos
    }

    /// Polígonos para desenho agrupados por material, em ordem determinística.
    pub fn poligonos(&self) -> &[PoligonosMaterial] {
        &self.poligonos
    }

    /// Polígonos para desenho de um material específico.
    pub fn poligonos_material(&self, material: &str) -> &[Vec<Ponto2>] {
        self.poligonos
            .iter()
            .find(|p| p.material == material)
            .map_or(&[], |p| p.poligonos.as_slice())
    }

    /// Contorno externo da ensecadeira (do pé de montante ao pé de jusante).
    pub fn contorno_externo(&self) -> &[Ponto2] {
        &self.contorno_externo
    }

    /// Linha de limpeza `zl(x)` entre os pés dos taludes.
    pub fn linha_limpeza(&self) -> &[Ponto2] {
        &self.linha_limpeza
    }

    /// Linha de base efetiva `nb(x)` (limpeza com a escavação da trincheira).
    pub fn linha_base(&self) -> &[Ponto2] {
        &self.linha_base
    }

    /// Pontos do terreno cortados pela seção transversal `(afastamento, cota)`.
    pub fn terreno(&self) -> &[Ponto2] {
        &self.terreno
    }

    /// Trechos do topo de rocha cortados pela seção transversal `(afastamento, cota)`.
    pub fn rocha(&self) -> &[Vec<Ponto2>] {
        &self.rocha
    }
}

impl SecaoTipoEnsecadeira {
    /// Cria e valida a seção-tipo de ensecadeira.
    ///
    /// # Erros
    /// - `EntradaInvalida(TextoVazio)`: nome da ensecadeira, perfil, casca, zona ou material vazio;
    /// - `EntradaInvalida(NaoFinito(_))`: algum parâmetro numérico NaN ou infinito;
    /// - `EntradaInvalida(NaoPositivo(_))`: `largura_crista`, `talude_montante`,
    ///   `talude_jusante`, `faixa_busca`, ou `largura_fundo`/`talude` da trincheira `<= 0`;
    /// - `EntradaInvalida(ForaDaFaixa(_))`: parâmetro não negativo com valor `< 0`;
    /// - `EntradaInvalida(LimiteExcedido)`: mais de [`MAX_ZONAS_ENSECADEIRA`] zonas.
    pub fn nova(params: ParametrosEnsecadeira) -> Result<SecaoTipoEnsecadeira, ErroCivil> {
        validar_texto_nao_vazio(&params.nome)?;
        match &params.crista {
            CristaEnsecadeira::CotaFixa(z) => validar_finito(*z, Grandeza::Comprimento)?,
            CristaEnsecadeira::Perfil(nome_perfil) => validar_texto_nao_vazio(nome_perfil)?,
        }
        validar_positivo(params.largura_crista, Grandeza::Comprimento)?;
        validar_finito(params.afastamento_crista, Grandeza::Comprimento)?;
        validar_positivo(params.talude_montante, Grandeza::Talude)?;
        validar_positivo(params.talude_jusante, Grandeza::Talude)?;
        validar_texto_nao_vazio(&params.material_casca)?;
        if params.zonas.len() > MAX_ZONAS_ENSECADEIRA {
            return Err(ErroCivil::EntradaInvalida(Invalida::LimiteExcedido));
        }
        for z in &params.zonas {
            z.validar()?;
        }
        validar_nao_negativo(params.espessura_limpeza, Grandeza::Comprimento)?;
        if let Some(tr) = &params.trincheira {
            tr.validar()?;
        }
        validar_positivo(params.faixa_busca, Grandeza::Comprimento)?;

        Ok(SecaoTipoEnsecadeira {
            nome: params.nome,
            crista: params.crista,
            largura_crista: params.largura_crista,
            afastamento_crista: params.afastamento_crista,
            talude_montante: params.talude_montante,
            talude_jusante: params.talude_jusante,
            material_casca: params.material_casca,
            zonas: params.zonas,
            espessura_limpeza: params.espessura_limpeza,
            trincheira: params.trincheira,
            faixa_busca: params.faixa_busca,
        })
    }

    /// Nome da ensecadeira.
    pub fn nome(&self) -> &str {
        &self.nome
    }

    /// Definição da crista (cota fixa ou nome de perfil).
    pub fn crista(&self) -> &CristaEnsecadeira {
        &self.crista
    }

    /// Largura da crista, em m.
    pub fn largura_crista(&self) -> f64 {
        self.largura_crista
    }

    /// Afastamento do centro da crista em relação ao eixo, em m.
    pub fn afastamento_crista(&self) -> f64 {
        self.afastamento_crista
    }

    /// Talude externo de montante (`H:V`).
    pub fn talude_montante(&self) -> f64 {
        self.talude_montante
    }

    /// Talude externo de jusante (`H:V`).
    pub fn talude_jusante(&self) -> f64 {
        self.talude_jusante
    }

    /// Material da casca externa.
    pub fn material_casca(&self) -> &str {
        &self.material_casca
    }

    /// Zonas internas em ordem de prioridade.
    pub fn zonas(&self) -> &[ZonaEnsecadeira] {
        &self.zonas
    }

    /// Espessura de limpeza do terreno, em m.
    pub fn espessura_limpeza(&self) -> f64 {
        self.espessura_limpeza
    }

    /// Trincheira de vedação, se houver.
    pub fn trincheira(&self) -> Option<&TrincheiraEnsecadeira> {
        self.trincheira.as_ref()
    }

    /// Faixa de busca lateral a partir do eixo, em m.
    pub fn faixa_busca(&self) -> f64 {
        self.faixa_busca
    }

    /// Monta a seção usando a cota fixa configurada em [`CristaEnsecadeira::CotaFixa`].
    ///
    /// # Erros
    /// Retorna `EntradaInvalida(ForaDaFaixa(Comprimento))` se a crista estiver configurada
    /// por perfil longitudinal (caso em que se deve chamar [`Self::montar`] com a cota
    /// interpolada do perfil), além dos erros de [`Self::montar`].
    pub fn montar_cota_fixa(
        &self,
        perfil: &PerfilTransversal,
    ) -> Result<SecaoEnsecadeira, ErroNaSecao> {
        match self.crista {
            CristaEnsecadeira::CotaFixa(z_c) => self.montar(perfil, z_c),
            CristaEnsecadeira::Perfil(_) => Err(da_secao(ErroCivil::EntradaInvalida(
                Invalida::ForaDaFaixa(Grandeza::Comprimento),
            ))),
        }
    }

    /// Monta a seção da ensecadeira sobre o perfil transversal com a crista na cota dada.
    ///
    /// # Erros (com o lado quando aplicável: `Esquerdo` = montante, `Direito` = jusante)
    /// - `EntradaInvalida(NaoFinito(Comprimento))`: `cota_crista` não finita;
    /// - `TrincheiraSemRocha`: trincheira configurada sem superfície de rocha no perfil;
    /// - `ForaDoDominio(PontoForaDaSuperficie)`: terreno (ou rocha sob a trincheira) acaba
    ///   antes de fechar a seção;
    /// - `TaludeNaoFecha`: pé de talude (ou parede da trincheira) não encontrado dentro de
    ///   `faixa_busca`;
    /// - `AreaInconsistente`: área negativa além de [`tol::AREA`] (defeito interno).
    pub fn montar(
        &self,
        perfil: &PerfilTransversal,
        cota_crista: f64,
    ) -> Result<SecaoEnsecadeira, ErroNaSecao> {
        if !cota_crista.is_finite() {
            return Err(da_secao(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
                Grandeza::Comprimento,
            ))));
        }

        // Regra inviolável: trincheira pedida sem superfície de rocha falha antes de calcular.
        if self.trincheira.is_some() && perfil.curvas_rocha().is_empty() {
            return Err(da_secao(ErroCivil::TrincheiraSemRocha));
        }

        let x_esq = self.afastamento_crista - 0.5 * self.largura_crista;
        let x_dir = self.afastamento_crista + 0.5 * self.largura_crista;
        let borda_m = Ponto2::novo(x_esq, cota_crista);
        let borda_j = Ponto2::novo(x_dir, cota_crista);

        let terreno = perfil.curva_terreno();
        let rochas = perfil.curvas_rocha();

        // Verifica se o terreno cobre a crista.
        if terreno.inicio() > x_esq + tol::COMPRIMENTO {
            return Err(no_lado(
                Lado::Esquerdo,
                ErroCivil::ForaDoDominio(ForaDoDominio::PontoForaDaSuperficie),
            ));
        }
        if terreno.fim() < x_dir - tol::COMPRIMENTO {
            return Err(no_lado(
                Lado::Direito,
                ErroCivil::ForaDoDominio(ForaDoDominio::PontoForaDaSuperficie),
            ));
        }

        let segs_zl = construir_segmentos_zl(terreno, rochas, self.espessura_limpeza);
        let ordem_materiais = self.materiais_ordenados();

        // Verifica se existe algum ponto na crista com topo > zl (senão: ombreira, seção vazia).
        if !existe_topo_acima_zl_na_crista(&segs_zl, x_esq, x_dir, cota_crista) {
            return Ok(SecaoEnsecadeira {
                vazia: true,
                cota_crista,
                borda_crista_montante: borda_m,
                borda_crista_jusante: borda_j,
                pe_montante: None,
                pe_jusante: None,
                areas_materiais: ordem_materiais
                    .iter()
                    .map(|m| AreaMaterialEnsecadeira {
                        material: m.clone(),
                        area: 0.0,
                    })
                    .collect(),
                area_limpeza: 0.0,
                area_trincheira: 0.0,
                avisos: vec![AvisoEnsecadeira::SecaoEmOmbreira],
                poligonos: ordem_materiais
                    .into_iter()
                    .map(|m| PoligonosMaterial {
                        material: m,
                        poligonos: Vec::new(),
                    })
                    .collect(),
                contorno_externo: Vec::new(),
                linha_limpeza: Vec::new(),
                linha_base: Vec::new(),
                terreno: perfil.terreno().to_vec(),
                rocha: perfil.rocha().map(|t| t.to_vec()).collect(),
            });
        }

        let (x_pe_m, z_pe_m) =
            self.encontrar_pe_montante(terreno, &segs_zl, x_esq, x_dir, cota_crista)?;
        let (x_pe_j, z_pe_j) =
            self.encontrar_pe_jusante(terreno, &segs_zl, x_esq, x_dir, cota_crista)?;

        if x_pe_j <= x_pe_m + tol::COMPRIMENTO {
            return Ok(SecaoEnsecadeira {
                vazia: true,
                cota_crista,
                borda_crista_montante: borda_m,
                borda_crista_jusante: borda_j,
                pe_montante: None,
                pe_jusante: None,
                areas_materiais: ordem_materiais
                    .iter()
                    .map(|m| AreaMaterialEnsecadeira {
                        material: m.clone(),
                        area: 0.0,
                    })
                    .collect(),
                area_limpeza: 0.0,
                area_trincheira: 0.0,
                avisos: vec![AvisoEnsecadeira::SecaoEmOmbreira],
                poligonos: ordem_materiais
                    .into_iter()
                    .map(|m| PoligonosMaterial {
                        material: m,
                        poligonos: Vec::new(),
                    })
                    .collect(),
                contorno_externo: Vec::new(),
                linha_limpeza: Vec::new(),
                linha_base: Vec::new(),
                terreno: perfil.terreno().to_vec(),
                rocha: perfil.rocha().map(|t| t.to_vec()).collect(),
            });
        }

        let mut avisos = Vec::new();
        let trincheira_ativa = match &self.trincheira {
            Some(tr) => self.resolver_trincheira(tr, terreno, rochas, &segs_zl, &mut avisos)?,
            None => None,
        };

        // Intervalo total de integração (pés do talude + eventual alcance da trincheira).
        let x_min = match &trincheira_ativa {
            Some(ta) => x_pe_m.min(ta.x_esq),
            None => x_pe_m,
        };
        let x_max = match &trincheira_ativa {
            Some(ta) => x_pe_j.max(ta.x_dir),
            None => x_pe_j,
        };

        let xs = self.construir_pontos_criticos(
            terreno,
            rochas,
            x_min,
            x_max,
            x_pe_m,
            x_pe_j,
            x_esq,
            x_dir,
            cota_crista,
            trincheira_ativa.as_ref(),
        );

        let n_mat = ordem_materiais.len();
        let idx_casca = indice_material(&ordem_materiais, &self.material_casca);
        let idx_zonas: Vec<usize> = self
            .zonas
            .iter()
            .map(|z| indice_material(&ordem_materiais, &z.material))
            .collect();
        let idx_tr = trincheira_ativa
            .as_ref()
            .map(|ta| indice_material(&ordem_materiais, &ta.material));

        let mut somas_mat: Vec<SomaCompensada> = vec![SomaCompensada::nova(); n_mat];
        let mut soma_limpeza = SomaCompensada::nova();
        let mut soma_trincheira = SomaCompensada::nova();
        let mut construtores: Vec<ConstrutorPoligonos> =
            (0..n_mat).map(|_| ConstrutorPoligonos::novo()).collect();

        let mut linha_limpeza = Vec::new();
        let mut linha_base = Vec::new();

        for par in xs.windows(2) {
            let [a, b] = par else { continue };
            let (a, b) = (*a, *b);
            let dx = b - a;
            if dx <= tol::COMPRIMENTO {
                continue;
            }
            let x_mid = 0.5 * (a + b);

            let (Some(ta_v), Some(tb_v)) = (terreno.cota(a), terreno.cota(b)) else {
                return Err(da_secao(ErroCivil::ForaDoDominio(
                    ForaDoDominio::PontoForaDaSuperficie,
                )));
            };
            let rocha_ab = avaliar_rocha_no_subintervalo(rochas, a, b, x_mid);
            let (zl_a, zl_b) = avaliar_zl_par(ta_v, tb_v, rocha_ab, self.espessura_limpeza);

            let dentro_dos_pes = x_mid > x_pe_m && x_mid < x_pe_j;

            // Limpeza: integral de t(x) - zl(x) entre os pés [x_pe_m, x_pe_j].
            if dentro_dos_pes {
                let h_limp_a = (ta_v - zl_a).max(0.0);
                let h_limp_b = (tb_v - zl_b).max(0.0);
                soma_limpeza.somar(0.5 * (h_limp_a + h_limp_b) * dx);
                empurrar_ponto(&mut linha_limpeza, Ponto2::novo(a, zl_a));
                empurrar_ponto(&mut linha_limpeza, Ponto2::novo(b, zl_b));
            }

            // Trincheira: entre nb(x) e zl(x) onde g(x) < zl(x).
            let mut nb_a = zl_a;
            let mut nb_b = zl_b;
            let mut fatias_coluna: Vec<(usize, Fatia)> = Vec::new();

            if let (Some(ta), Some(m_idx)) = (&trincheira_ativa, idx_tr)
                && x_mid > ta.x_esq
                && x_mid < ta.x_dir
                && let Some((g_a, g_b)) = ta.avaliar_no_subintervalo(rochas, a, b, x_mid)
            {
                nb_a = zl_a.min(g_a);
                nb_b = zl_b.min(g_b);
                let h_tr_a = (zl_a - nb_a).max(0.0);
                let h_tr_b = (zl_b - nb_b).max(0.0);
                let area_tr = 0.5 * (h_tr_a + h_tr_b) * dx;
                if area_tr > 0.0 {
                    soma_trincheira.somar(area_tr);
                    if let Some(s) = somas_mat.get_mut(m_idx) {
                        s.somar(area_tr);
                    }
                    fatias_coluna.push((
                        m_idx,
                        Fatia {
                            y_inf_esq: nb_a,
                            y_sup_esq: zl_a,
                            y_inf_dir: nb_b,
                            y_sup_dir: zl_b,
                        },
                    ));
                }
            }

            if dentro_dos_pes || nb_a < zl_a - tol::COMPRIMENTO || nb_b < zl_b - tol::COMPRIMENTO {
                empurrar_ponto(&mut linha_base, Ponto2::novo(a, nb_a));
                empurrar_ponto(&mut linha_base, Ponto2::novo(b, nb_b));
            }

            // Zonas e casca acima de zl(x) dentro dos pés [x_pe_m, x_pe_j].
            if dentro_dos_pes {
                let topo_a = self.avaliar_topo(cota_crista, x_esq, x_dir, a);
                let topo_b = self.avaliar_topo(cota_crista, x_esq, x_dir, b);
                let teto_a = topo_a.max(zl_a);
                let teto_b = topo_b.max(zl_b);

                let mut ocupado_a = zl_a;
                let mut ocupado_b = zl_b;

                for (zona, &m_idx) in self.zonas.iter().zip(&idx_zonas) {
                    if let Some((tz_a, tz_b)) = zona.avaliar_no_subintervalo(cota_crista, a, b) {
                        let h_a = teto_a.min(tz_a);
                        let h_b = teto_b.min(tz_b);
                        let novo_a = ocupado_a.max(h_a);
                        let novo_b = ocupado_b.max(h_b);
                        let esp_a = (novo_a - ocupado_a).max(0.0);
                        let esp_b = (novo_b - ocupado_b).max(0.0);
                        let area_z = 0.5 * (esp_a + esp_b) * dx;
                        if area_z > 0.0 {
                            if let Some(s) = somas_mat.get_mut(m_idx) {
                                s.somar(area_z);
                            }
                            fatias_coluna.push((
                                m_idx,
                                Fatia {
                                    y_inf_esq: ocupado_a,
                                    y_sup_esq: novo_a,
                                    y_inf_dir: ocupado_b,
                                    y_sup_dir: novo_b,
                                },
                            ));
                        }
                        ocupado_a = novo_a;
                        ocupado_b = novo_b;
                    }
                }

                // Casca ocupa o restante até o contorno externo.
                let esp_c_a = (teto_a - ocupado_a).max(0.0);
                let esp_c_b = (teto_b - ocupado_b).max(0.0);
                let area_c = 0.5 * (esp_c_a + esp_c_b) * dx;
                if area_c > 0.0 {
                    if let Some(s) = somas_mat.get_mut(idx_casca) {
                        s.somar(area_c);
                    }
                    fatias_coluna.push((
                        idx_casca,
                        Fatia {
                            y_inf_esq: ocupado_a,
                            y_sup_esq: teto_a,
                            y_inf_dir: ocupado_b,
                            y_sup_dir: teto_b,
                        },
                    ));
                }
            }

            // Alimenta o construtor de polígonos de cada material para a coluna [a, b].
            for (m_idx, construtor) in construtores.iter_mut().enumerate() {
                let mut fatias_m: Vec<Fatia> = fatias_coluna
                    .iter()
                    .filter(|(idx, _)| *idx == m_idx)
                    .map(|(_, f)| *f)
                    .collect();
                fundir_fatias_verticais(&mut fatias_m);
                construtor.adicionar_coluna(a, b, &fatias_m);
            }
        }

        let areas_materiais: Vec<AreaMaterialEnsecadeira> = ordem_materiais
            .iter()
            .zip(&somas_mat)
            .map(|(m, s)| {
                let v = validar_area_nao_negativa(s.valor())?;
                Ok(AreaMaterialEnsecadeira {
                    material: m.clone(),
                    area: v,
                })
            })
            .collect::<Result<Vec<_>, ErroNaSecao>>()?;

        let area_limpeza = validar_area_nao_negativa(soma_limpeza.valor())?;
        let area_trincheira = validar_area_nao_negativa(soma_trincheira.valor())?;

        let poligonos: Vec<PoligonosMaterial> = ordem_materiais
            .into_iter()
            .zip(construtores)
            .map(|(m, c)| PoligonosMaterial {
                material: m,
                poligonos: c.finalizar(),
            })
            .collect();

        let mut contorno_externo = Vec::with_capacity(4);
        empurrar_ponto(&mut contorno_externo, Ponto2::novo(x_pe_m, z_pe_m));
        if x_esq > x_pe_m + tol::COMPRIMENTO && x_esq < x_pe_j - tol::COMPRIMENTO {
            empurrar_ponto(&mut contorno_externo, borda_m);
        }
        if x_dir > x_pe_m + tol::COMPRIMENTO && x_dir < x_pe_j - tol::COMPRIMENTO {
            empurrar_ponto(&mut contorno_externo, borda_j);
        }
        empurrar_ponto(&mut contorno_externo, Ponto2::novo(x_pe_j, z_pe_j));

        Ok(SecaoEnsecadeira {
            vazia: false,
            cota_crista,
            borda_crista_montante: borda_m,
            borda_crista_jusante: borda_j,
            pe_montante: Some(Ponto2::novo(x_pe_m, z_pe_m)),
            pe_jusante: Some(Ponto2::novo(x_pe_j, z_pe_j)),
            areas_materiais,
            area_limpeza,
            area_trincheira,
            avisos,
            poligonos,
            contorno_externo,
            linha_limpeza,
            linha_base,
            terreno: perfil.terreno().to_vec(),
            rocha: perfil.rocha().map(|t| t.to_vec()).collect(),
        })
    }

    fn avaliar_topo(&self, z_crista: f64, x_esq: f64, x_dir: f64, x: f64) -> f64 {
        if x < x_esq {
            z_crista + (x - x_esq) / self.talude_montante
        } else if x > x_dir {
            z_crista - (x - x_dir) / self.talude_jusante
        } else {
            z_crista
        }
    }

    fn materiais_ordenados(&self) -> Vec<String> {
        let mut mats = Vec::new();
        for z in &self.zonas {
            if !mats.iter().any(|m: &String| m == &z.material) {
                mats.push(z.material.clone());
            }
        }
        if let Some(tr) = &self.trincheira
            && !mats.iter().any(|m| m == &tr.material)
        {
            mats.push(tr.material.clone());
        }
        if !mats.iter().any(|m| m == &self.material_casca) {
            mats.push(self.material_casca.clone());
        }
        mats
    }

    fn encontrar_pe_montante(
        &self,
        terreno: &Curva,
        segs_zl: &[SegmentoLinear],
        x_esq: f64,
        x_dir: f64,
        z_crista: f64,
    ) -> Result<(f64, f64), ErroNaSecao> {
        let d_borda = z_crista - cota_zl_em(segs_zl, x_esq, false).unwrap_or(z_crista);
        if d_borda > tol::COMPRIMENTO {
            let lim = -self.faixa_busca;
            if x_esq < lim - tol::COMPRIMENTO {
                return Err(no_lado(Lado::Esquerdo, ErroCivil::TaludeNaoFecha));
            }
            for seg in segs_zl.iter().rev() {
                if seg.x0 >= x_esq {
                    continue;
                }
                if seg.x1 <= lim {
                    break;
                }
                let a = seg.x0.max(lim);
                let b = seg.x1.min(x_esq);
                if b <= a {
                    continue;
                }
                let za = seg.cota(a);
                let zb = seg.cota(b);
                let da = self.avaliar_topo(z_crista, x_esq, x_dir, a) - za;
                let db = self.avaliar_topo(z_crista, x_esq, x_dir, b) - zb;
                if db <= tol::COMPRIMENTO {
                    return Ok((b, self.avaliar_topo(z_crista, x_esq, x_dir, b)));
                }
                if da <= tol::COMPRIMENTO {
                    let xc = if da < 0.0 {
                        b - (b - a) * db / (db - da)
                    } else {
                        a
                    };
                    return Ok((xc, self.avaliar_topo(z_crista, x_esq, x_dir, xc)));
                }
            }
            if terreno.inicio() > lim + tol::COMPRIMENTO {
                return Err(no_lado(
                    Lado::Esquerdo,
                    ErroCivil::ForaDoDominio(ForaDoDominio::PontoForaDaSuperficie),
                ));
            }
            return Err(no_lado(Lado::Esquerdo, ErroCivil::TaludeNaoFecha));
        }

        // Borda já em ombreira (topo <= zl): buscar para dentro da crista [x_esq, x_dir].
        for seg in segs_zl {
            if seg.x1 <= x_esq {
                continue;
            }
            if seg.x0 >= x_dir {
                break;
            }
            let a = seg.x0.max(x_esq);
            let b = seg.x1.min(x_dir);
            if b <= a {
                continue;
            }
            let da = z_crista - seg.cota(a);
            let db = z_crista - seg.cota(b);
            if da > tol::COMPRIMENTO {
                return Ok((a, z_crista));
            }
            if db > tol::COMPRIMENTO {
                let xc = if da < 0.0 {
                    a + (b - a) * (-da) / (db - da)
                } else {
                    a
                };
                return Ok((xc, z_crista));
            }
        }
        Ok((x_esq, z_crista))
    }

    fn encontrar_pe_jusante(
        &self,
        terreno: &Curva,
        segs_zl: &[SegmentoLinear],
        x_esq: f64,
        x_dir: f64,
        z_crista: f64,
    ) -> Result<(f64, f64), ErroNaSecao> {
        let d_borda = z_crista - cota_zl_em(segs_zl, x_dir, true).unwrap_or(z_crista);
        if d_borda > tol::COMPRIMENTO {
            let lim = self.faixa_busca;
            if x_dir > lim + tol::COMPRIMENTO {
                return Err(no_lado(Lado::Direito, ErroCivil::TaludeNaoFecha));
            }
            for seg in segs_zl {
                if seg.x1 <= x_dir {
                    continue;
                }
                if seg.x0 >= lim {
                    break;
                }
                let a = seg.x0.max(x_dir);
                let b = seg.x1.min(lim);
                if b <= a {
                    continue;
                }
                let za = seg.cota(a);
                let zb = seg.cota(b);
                let da = self.avaliar_topo(z_crista, x_esq, x_dir, a) - za;
                let db = self.avaliar_topo(z_crista, x_esq, x_dir, b) - zb;
                if da <= tol::COMPRIMENTO {
                    return Ok((a, self.avaliar_topo(z_crista, x_esq, x_dir, a)));
                }
                if db <= tol::COMPRIMENTO {
                    let xc = if db < 0.0 {
                        a + (b - a) * da / (da - db)
                    } else {
                        b
                    };
                    return Ok((xc, self.avaliar_topo(z_crista, x_esq, x_dir, xc)));
                }
            }
            if terreno.fim() < lim - tol::COMPRIMENTO {
                return Err(no_lado(
                    Lado::Direito,
                    ErroCivil::ForaDoDominio(ForaDoDominio::PontoForaDaSuperficie),
                ));
            }
            return Err(no_lado(Lado::Direito, ErroCivil::TaludeNaoFecha));
        }

        // Borda já em ombreira (topo <= zl): buscar para dentro da crista [x_esq, x_dir].
        for seg in segs_zl.iter().rev() {
            if seg.x0 >= x_dir {
                continue;
            }
            if seg.x1 <= x_esq {
                break;
            }
            let a = seg.x0.max(x_esq);
            let b = seg.x1.min(x_dir);
            if b <= a {
                continue;
            }
            let da = z_crista - seg.cota(a);
            let db = z_crista - seg.cota(b);
            if db > tol::COMPRIMENTO {
                return Ok((b, z_crista));
            }
            if da > tol::COMPRIMENTO {
                let xc = if db < 0.0 {
                    b - (b - a) * (-db) / (da - db)
                } else {
                    b
                };
                return Ok((xc, z_crista));
            }
        }
        Ok((x_dir, z_crista))
    }

    fn resolver_trincheira(
        &self,
        tr: &TrincheiraEnsecadeira,
        terreno: &Curva,
        rochas: &[Curva],
        segs_zl: &[SegmentoLinear],
        avisos: &mut Vec<AvisoEnsecadeira>,
    ) -> Result<Option<TrincheiraAtiva>, ErroNaSecao> {
        let x_f_esq = tr.x_fundo_esq();
        let x_f_dir = tr.x_fundo_dir();

        let (Some(z_r_esq), Some(z_r_dir)) = (
            cota_rocha_em(rochas, x_f_esq),
            cota_rocha_em(rochas, x_f_dir),
        ) else {
            return Err(da_secao(ErroCivil::ForaDoDominio(
                ForaDoDominio::PontoForaDaSuperficie,
            )));
        };

        // Verifica se existe algum ponto no fundo [x_f_esq, x_f_dir] com r(x) < zl(x).
        let mut tem_escavacao = false;
        let mut xs_fundo = vec![x_f_esq, x_f_dir];
        for r in rochas {
            xs_fundo.extend(r.quebras(x_f_esq, x_f_dir));
            if r.inicio() > x_f_esq && r.inicio() < x_f_dir {
                xs_fundo.push(r.inicio());
            }
            if r.fim() > x_f_esq && r.fim() < x_f_dir {
                xs_fundo.push(r.fim());
            }
        }
        for s in segs_zl {
            if s.x0 > x_f_esq && s.x0 < x_f_dir {
                xs_fundo.push(s.x0);
            }
            if s.x1 > x_f_esq && s.x1 < x_f_dir {
                xs_fundo.push(s.x1);
            }
        }
        ordenar_e_deduplicar(&mut xs_fundo);

        for par in xs_fundo.windows(2) {
            let [a, b] = par else { continue };
            let x_mid = 0.5 * (*a + *b);
            let Some((ra, rb)) = avaliar_rocha_no_subintervalo(rochas, *a, *b, x_mid) else {
                return Err(da_secao(ErroCivil::ForaDoDominio(
                    ForaDoDominio::PontoForaDaSuperficie,
                )));
            };
            let Some(zla) = cota_zl_em(segs_zl, *a, true) else {
                return Err(da_secao(ErroCivil::ForaDoDominio(
                    ForaDoDominio::PontoForaDaSuperficie,
                )));
            };
            let Some(zlb) = cota_zl_em(segs_zl, *b, false) else {
                return Err(da_secao(ErroCivil::ForaDoDominio(
                    ForaDoDominio::PontoForaDaSuperficie,
                )));
            };
            if ra < zla - tol::COMPRIMENTO || rb < zlb - tol::COMPRIMENTO {
                tem_escavacao = true;
            }
        }

        if !tem_escavacao {
            avisos.push(AvisoEnsecadeira::RochaAcimaDaLimpeza);
            return Ok(None);
        }

        // Busca encontro da parede esquerda com zl(x).
        let x_esq = {
            let z_zl_esq = cota_zl_em(segs_zl, x_f_esq, false).ok_or_else(|| {
                no_lado(
                    Lado::Esquerdo,
                    ErroCivil::ForaDoDominio(ForaDoDominio::PontoForaDaSuperficie),
                )
            })?;
            if z_r_esq >= z_zl_esq - tol::COMPRIMENTO {
                x_f_esq
            } else {
                let lim = -self.faixa_busca;
                let mut achou = None;
                for seg in segs_zl.iter().rev() {
                    if seg.x0 >= x_f_esq {
                        continue;
                    }
                    if seg.x1 <= lim {
                        break;
                    }
                    let a = seg.x0.max(lim);
                    let b = seg.x1.min(x_f_esq);
                    if b <= a {
                        continue;
                    }
                    let ga = z_r_esq + (x_f_esq - a) / tr.talude;
                    let gb = z_r_esq + (x_f_esq - b) / tr.talude;
                    let da = seg.cota(a) - ga;
                    let db = seg.cota(b) - gb;
                    if db <= tol::COMPRIMENTO {
                        achou = Some(b);
                        break;
                    }
                    if da <= tol::COMPRIMENTO {
                        let xc = if da < 0.0 {
                            b - (b - a) * db / (db - da)
                        } else {
                            a
                        };
                        achou = Some(xc);
                        break;
                    }
                }
                match achou {
                    Some(x) => x,
                    None if terreno.inicio() > lim + tol::COMPRIMENTO => {
                        return Err(no_lado(
                            Lado::Esquerdo,
                            ErroCivil::ForaDoDominio(ForaDoDominio::PontoForaDaSuperficie),
                        ));
                    }
                    None => return Err(no_lado(Lado::Esquerdo, ErroCivil::TaludeNaoFecha)),
                }
            }
        };

        // Busca encontro da parede direita com zl(x).
        let x_dir = {
            let z_zl_dir = cota_zl_em(segs_zl, x_f_dir, true).ok_or_else(|| {
                no_lado(
                    Lado::Direito,
                    ErroCivil::ForaDoDominio(ForaDoDominio::PontoForaDaSuperficie),
                )
            })?;
            if z_r_dir >= z_zl_dir - tol::COMPRIMENTO {
                x_f_dir
            } else {
                let lim = self.faixa_busca;
                let mut achou = None;
                for seg in segs_zl {
                    if seg.x1 <= x_f_dir {
                        continue;
                    }
                    if seg.x0 >= lim {
                        break;
                    }
                    let a = seg.x0.max(x_f_dir);
                    let b = seg.x1.min(lim);
                    if b <= a {
                        continue;
                    }
                    let ga = z_r_dir + (a - x_f_dir) / tr.talude;
                    let gb = z_r_dir + (b - x_f_dir) / tr.talude;
                    let da = seg.cota(a) - ga;
                    let db = seg.cota(b) - gb;
                    if da <= tol::COMPRIMENTO {
                        achou = Some(a);
                        break;
                    }
                    if db <= tol::COMPRIMENTO {
                        let xc = if db < 0.0 {
                            a + (b - a) * da / (da - db)
                        } else {
                            b
                        };
                        achou = Some(xc);
                        break;
                    }
                }
                match achou {
                    Some(x) => x,
                    None if terreno.fim() < lim - tol::COMPRIMENTO => {
                        return Err(no_lado(
                            Lado::Direito,
                            ErroCivil::ForaDoDominio(ForaDoDominio::PontoForaDaSuperficie),
                        ));
                    }
                    None => return Err(no_lado(Lado::Direito, ErroCivil::TaludeNaoFecha)),
                }
            }
        };

        Ok(Some(TrincheiraAtiva {
            x_fundo_esq: x_f_esq,
            x_fundo_dir: x_f_dir,
            z_borda_esq: z_r_esq,
            z_borda_dir: z_r_dir,
            talude: tr.talude,
            x_esq,
            x_dir,
            material: tr.material.clone(),
        }))
    }

    #[allow(clippy::too_many_arguments)]
    fn construir_pontos_criticos(
        &self,
        terreno: &Curva,
        rochas: &[Curva],
        x_min: f64,
        x_max: f64,
        x_pe_m: f64,
        x_pe_j: f64,
        x_esq: f64,
        x_dir: f64,
        cota_crista: f64,
        trincheira: Option<&TrincheiraAtiva>,
    ) -> Vec<f64> {
        let mut base = vec![x_min, x_max, x_pe_m, x_pe_j];
        if x_esq > x_min && x_esq < x_max {
            base.push(x_esq);
        }
        if x_dir > x_min && x_dir < x_max {
            base.push(x_dir);
        }
        base.extend(terreno.quebras(x_min, x_max));
        for r in rochas {
            if r.inicio() > x_min && r.inicio() < x_max {
                base.push(r.inicio());
            }
            if r.fim() > x_min && r.fim() < x_max {
                base.push(r.fim());
            }
            base.extend(r.quebras(x_min, x_max));
        }
        for z in &self.zonas {
            let ze = z.x_topo_esq();
            let zd = z.x_topo_dir();
            if ze > x_min && ze < x_max {
                base.push(ze);
            }
            if zd > x_min && zd < x_max {
                base.push(zd);
            }
        }
        if let Some(tr) = trincheira {
            for x in [tr.x_esq, tr.x_fundo_esq, tr.x_fundo_dir, tr.x_dir] {
                if x > x_min && x < x_max {
                    base.push(x);
                }
            }
        }
        ordenar_e_deduplicar(&mut base);

        let mut todos = base.clone();
        let mut funcoes: Vec<(f64, f64)> = Vec::with_capacity(6 + self.zonas.len());

        for par in base.windows(2) {
            let [a, b] = par else { continue };
            let (a, b) = (*a, *b);
            if b - a <= tol::COMPRIMENTO {
                continue;
            }
            let x_mid = 0.5 * (a + b);
            funcoes.clear();

            if let (Some(ta), Some(tb)) = (terreno.cota(a), terreno.cota(b)) {
                funcoes.push((ta, tb));
                if self.espessura_limpeza > 0.0 {
                    funcoes.push((ta - self.espessura_limpeza, tb - self.espessura_limpeza));
                }
            }
            if let Some(rab) = avaliar_rocha_no_subintervalo(rochas, a, b, x_mid) {
                funcoes.push(rab);
            }
            funcoes.push((
                self.avaliar_topo(cota_crista, x_esq, x_dir, a),
                self.avaliar_topo(cota_crista, x_esq, x_dir, b),
            ));
            for z in &self.zonas {
                if let Some(zab) = z.avaliar_no_subintervalo(cota_crista, a, b) {
                    funcoes.push(zab);
                }
            }
            if let Some(tr) = trincheira
                && x_mid > tr.x_esq
                && x_mid < tr.x_dir
                && let Some(gab) = tr.avaliar_no_subintervalo(rochas, a, b, x_mid)
            {
                funcoes.push(gab);
            }

            // Todos os cruzamentos entre pares das funções lineares em [a, b].
            for (i, &(fa, fb)) in funcoes.iter().enumerate() {
                for &(qa, qb) in funcoes.iter().skip(i + 1) {
                    let da = fa - qa;
                    let db = fb - qb;
                    if (da < 0.0 && db > 0.0) || (da > 0.0 && db < 0.0) {
                        let xc = a + (b - a) * da / (da - db);
                        if xc > a + tol::COMPRIMENTO && xc < b - tol::COMPRIMENTO {
                            todos.push(xc);
                        }
                    }
                }
            }
        }

        ordenar_e_deduplicar(&mut todos);
        todos
    }
}

impl SecaoTipo for SecaoTipoEnsecadeira {
    type Saida = SecaoEnsecadeira;

    fn aplicar(
        &self,
        terreno: &PerfilTransversal,
        cota_referencia: f64,
    ) -> Result<SecaoEnsecadeira, ErroCivil> {
        self.montar(terreno, cota_referencia).map_err(|e| e.erro)
    }
}

// ---------------------------------------------------------------------------
// Estruturas e funções auxiliares internas
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
pub(crate) struct SegmentoLinear {
    pub(crate) x0: f64,
    pub(crate) x1: f64,
    pub(crate) z0: f64,
    pub(crate) z1: f64,
}

impl SegmentoLinear {
    pub(crate) fn cota(&self, x: f64) -> f64 {
        let dx = self.x1 - self.x0;
        if dx <= 0.0 {
            self.z0
        } else {
            let t = ((x - self.x0) / dx).clamp(0.0, 1.0);
            self.z0 + t * (self.z1 - self.z0)
        }
    }
}

pub(crate) struct TrincheiraAtiva {
    pub(crate) x_fundo_esq: f64,
    pub(crate) x_fundo_dir: f64,
    pub(crate) z_borda_esq: f64,
    pub(crate) z_borda_dir: f64,
    pub(crate) talude: f64,
    pub(crate) x_esq: f64,
    pub(crate) x_dir: f64,
    pub(crate) material: String,
}

impl TrincheiraAtiva {
    pub(crate) fn avaliar_no_subintervalo(
        &self,
        rochas: &[Curva],
        a: f64,
        b: f64,
        x_mid: f64,
    ) -> Option<(f64, f64)> {
        if x_mid < self.x_fundo_esq {
            let ga = self.z_borda_esq + (self.x_fundo_esq - a) / self.talude;
            let gb = self.z_borda_esq + (self.x_fundo_esq - b) / self.talude;
            Some((ga, gb))
        } else if x_mid > self.x_fundo_dir {
            let ga = self.z_borda_dir + (a - self.x_fundo_dir) / self.talude;
            let gb = self.z_borda_dir + (b - self.x_fundo_dir) / self.talude;
            Some((ga, gb))
        } else {
            avaliar_rocha_no_subintervalo(rochas, a, b, x_mid)
        }
    }
}

/// Constrói a representação linear por partes exata de `zl(x)` sobre o domínio do terreno,
/// preservando eventuais saltos verticais nas pontas de trechos de rocha.
pub(crate) fn construir_segmentos_zl(
    terreno: &Curva,
    rochas: &[Curva],
    espessura: f64,
) -> Vec<SegmentoLinear> {
    let lo = terreno.inicio();
    let hi = terreno.fim();
    let mut base = vec![lo, hi];
    base.extend(terreno.quebras(lo, hi));
    for r in rochas {
        if r.inicio() > lo && r.inicio() < hi {
            base.push(r.inicio());
        }
        if r.fim() > lo && r.fim() < hi {
            base.push(r.fim());
        }
        base.extend(r.quebras(lo, hi));
    }
    ordenar_e_deduplicar(&mut base);

    let mut segs = Vec::with_capacity(base.len() * 2);
    for par in base.windows(2) {
        let [a, b] = par else { continue };
        let (a, b) = (*a, *b);
        if b - a <= tol::COMPRIMENTO {
            continue;
        }
        let (Some(ta), Some(tb)) = (terreno.cota(a), terreno.cota(b)) else {
            continue;
        };
        let x_mid = 0.5 * (a + b);
        let rocha_ab = avaliar_rocha_no_subintervalo(rochas, a, b, x_mid);
        let mut pts_x = vec![a, b];
        if let Some((ra, rb)) = rocha_ab {
            // Cruzamento de r com t - e
            let da1 = ra - (ta - espessura);
            let db1 = rb - (tb - espessura);
            if (da1 < 0.0 && db1 > 0.0) || (da1 > 0.0 && db1 < 0.0) {
                let xc = a + (b - a) * da1 / (da1 - db1);
                if xc > a + tol::COMPRIMENTO && xc < b - tol::COMPRIMENTO {
                    pts_x.push(xc);
                }
            }
            // Cruzamento de r com t
            let da2 = ra - ta;
            let db2 = rb - tb;
            if (da2 < 0.0 && db2 > 0.0) || (da2 > 0.0 && db2 < 0.0) {
                let xc = a + (b - a) * da2 / (da2 - db2);
                if xc > a + tol::COMPRIMENTO && xc < b - tol::COMPRIMENTO {
                    pts_x.push(xc);
                }
            }
        }
        ordenar_e_deduplicar(&mut pts_x);
        for sub in pts_x.windows(2) {
            let [x0, x1] = sub else { continue };
            let (x0, x1) = (*x0, *x1);
            if x1 - x0 <= tol::COMPRIMENTO {
                continue;
            }
            let t0 = ta + (tb - ta) * (x0 - a) / (b - a);
            let t1 = ta + (tb - ta) * (x1 - a) / (b - a);
            let r_sub = rocha_ab.map(|(ra, rb)| {
                let r0 = ra + (rb - ra) * (x0 - a) / (b - a);
                let r1 = ra + (rb - ra) * (x1 - a) / (b - a);
                (r0, r1)
            });
            let (z0, z1) = avaliar_zl_par(t0, t1, r_sub, espessura);
            segs.push(SegmentoLinear { x0, x1, z0, z1 });
        }
    }
    segs
}

pub(crate) fn avaliar_zl_par(
    ta: f64,
    tb: f64,
    rocha: Option<(f64, f64)>,
    espessura: f64,
) -> (f64, f64) {
    match rocha {
        Some((ra, rb)) => (
            (ta - espessura).max(ta.min(ra)),
            (tb - espessura).max(tb.min(rb)),
        ),
        None => (ta - espessura, tb - espessura),
    }
}

/// Avalia `zl(x)` no limite à direita (`lado_direito = true`: `x+`) ou à esquerda (`x-`).
pub(crate) fn cota_zl_em(segs: &[SegmentoLinear], x: f64, lado_direito: bool) -> Option<f64> {
    if lado_direito {
        for s in segs {
            if x >= s.x0 - tol::COMPRIMENTO && x < s.x1 - tol::COMPRIMENTO {
                return Some(s.cota(x));
            }
        }
        segs.last()
            .filter(|s| (x - s.x1).abs() <= tol::COMPRIMENTO)
            .map(|s| s.z1)
    } else {
        for s in segs.iter().rev() {
            if x > s.x0 + tol::COMPRIMENTO && x <= s.x1 + tol::COMPRIMENTO {
                return Some(s.cota(x));
            }
        }
        segs.first()
            .filter(|s| (x - s.x0).abs() <= tol::COMPRIMENTO)
            .map(|s| s.z0)
    }
}

pub(crate) fn existe_topo_acima_zl_na_crista(
    segs_zl: &[SegmentoLinear],
    x_esq: f64,
    x_dir: f64,
    z_crista: f64,
) -> bool {
    for s in segs_zl {
        if s.x1 <= x_esq {
            continue;
        }
        if s.x0 >= x_dir {
            break;
        }
        let a = s.x0.max(x_esq);
        let b = s.x1.min(x_dir);
        if b < a {
            continue;
        }
        if z_crista - s.cota(a) > tol::COMPRIMENTO || z_crista - s.cota(b) > tol::COMPRIMENTO {
            return true;
        }
    }
    false
}

/// Avalia a rocha nas extremidades `(a, b)` do trecho que cobre `x_mid`.
pub(crate) fn avaliar_rocha_no_subintervalo(
    rochas: &[Curva],
    a: f64,
    b: f64,
    x_mid: f64,
) -> Option<(f64, f64)> {
    for r in rochas {
        if x_mid >= r.inicio() && x_mid <= r.fim() {
            let ra = r.cota(a)?;
            let rb = r.cota(b)?;
            return Some((ra, rb));
        }
    }
    None
}

pub(crate) fn cota_rocha_em(rochas: &[Curva], x: f64) -> Option<f64> {
    for r in rochas {
        if r.contem(x) {
            return r.cota(x);
        }
    }
    None
}

pub(crate) fn ordenar_e_deduplicar(xs: &mut Vec<f64>) {
    xs.sort_by(f64::total_cmp);
    xs.dedup_by(|b, a| (*b - *a).abs() <= tol::COMPRIMENTO);
}

pub(crate) fn indice_material(ordem: &[String], nome: &str) -> usize {
    ordem.iter().position(|m| m == nome).unwrap_or(0)
}

pub(crate) fn empurrar_ponto(pts: &mut Vec<Ponto2>, p: Ponto2) {
    let igual = pts.last().is_some_and(|u| {
        (u.x - p.x).abs() <= tol::COMPRIMENTO && (u.y - p.y).abs() <= tol::COMPRIMENTO
    });
    if !igual {
        pts.push(p);
    }
}

// ---------------------------------------------------------------------------
// Construção de polígonos por material a partir das fatias trapezoidais
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
pub(crate) struct Fatia {
    pub(crate) y_inf_esq: f64,
    pub(crate) y_sup_esq: f64,
    pub(crate) y_inf_dir: f64,
    pub(crate) y_sup_dir: f64,
}

/// Funde fatias verticais do mesmo material que se encostam na mesma coluna
/// (ex.: trincheira preenchida com o mesmo material do núcleo imediatamente acima).
pub(crate) fn fundir_fatias_verticais(fatias: &mut Vec<Fatia>) {
    if fatias.len() <= 1 {
        return;
    }
    fatias.sort_by(|a, b| {
        let ma = 0.5 * (a.y_inf_esq + a.y_inf_dir);
        let mb = 0.5 * (b.y_inf_esq + b.y_inf_dir);
        ma.total_cmp(&mb)
    });
    let mut saida: Vec<Fatia> = Vec::with_capacity(fatias.len());
    for f in fatias.drain(..) {
        if let Some(ult) = saida.last_mut()
            && (ult.y_sup_esq - f.y_inf_esq).abs() <= tol::COMPRIMENTO
            && (ult.y_sup_dir - f.y_inf_dir).abs() <= tol::COMPRIMENTO
        {
            ult.y_sup_esq = f.y_sup_esq;
            ult.y_sup_dir = f.y_sup_dir;
            continue;
        }
        saida.push(f);
    }
    *fatias = saida;
}

struct FaixaAberta {
    x_ult: f64,
    y_inf_ult: f64,
    y_sup_ult: f64,
    inferior: Vec<Ponto2>,
    superior: Vec<Ponto2>,
}

impl FaixaAberta {
    fn nova(a: f64, b: f64, f: Fatia) -> Self {
        let mut inferior = Vec::with_capacity(8);
        let mut superior = Vec::with_capacity(8);
        inferior.push(Ponto2::novo(a, f.y_inf_esq));
        inferior.push(Ponto2::novo(b, f.y_inf_dir));
        superior.push(Ponto2::novo(a, f.y_sup_esq));
        superior.push(Ponto2::novo(b, f.y_sup_dir));
        Self {
            x_ult: b,
            y_inf_ult: f.y_inf_dir,
            y_sup_ult: f.y_sup_dir,
            inferior,
            superior,
        }
    }

    fn estender(&mut self, a: f64, b: f64, f: Fatia) {
        if (self.y_inf_ult - f.y_inf_esq).abs() > tol::COMPRIMENTO {
            empurrar_ponto(&mut self.inferior, Ponto2::novo(a, f.y_inf_esq));
        }
        if (self.y_sup_ult - f.y_sup_esq).abs() > tol::COMPRIMENTO {
            empurrar_ponto(&mut self.superior, Ponto2::novo(a, f.y_sup_esq));
        }
        empurrar_ponto(&mut self.inferior, Ponto2::novo(b, f.y_inf_dir));
        empurrar_ponto(&mut self.superior, Ponto2::novo(b, f.y_sup_dir));
        self.x_ult = b;
        self.y_inf_ult = f.y_inf_dir;
        self.y_sup_ult = f.y_sup_dir;
    }

    fn fechar(self) -> Vec<Ponto2> {
        let mut poli = Vec::with_capacity(self.inferior.len() + self.superior.len());
        for p in self.inferior {
            empurrar_ponto(&mut poli, p);
        }
        for p in self.superior.into_iter().rev() {
            empurrar_ponto(&mut poli, p);
        }
        // Remove último ponto se coincidir com o primeiro (fechamento implícito).
        while poli.len() > 2 {
            let fecha = match (poli.first(), poli.last()) {
                (Some(p0), Some(p1)) => {
                    (p0.x - p1.x).abs() <= tol::COMPRIMENTO
                        && (p0.y - p1.y).abs() <= tol::COMPRIMENTO
                }
                _ => false,
            };
            if fecha {
                poli.pop();
            } else {
                break;
            }
        }
        poli
    }
}

pub(crate) struct ConstrutorPoligonos {
    abertas: Vec<FaixaAberta>,
    fechados: Vec<Vec<Ponto2>>,
}

impl ConstrutorPoligonos {
    pub(crate) fn novo() -> Self {
        Self {
            abertas: Vec::new(),
            fechados: Vec::new(),
        }
    }

    pub(crate) fn adicionar_coluna(&mut self, a: f64, b: f64, fatias: &[Fatia]) {
        // Determina conexões entre faixas abertas que terminam em `a` e as novas fatias.
        let n_ab = self.abertas.len();
        let n_fa = fatias.len();
        let mut matches_ab: Vec<Vec<usize>> = vec![Vec::new(); n_ab];
        let mut matches_fa: Vec<Vec<usize>> = vec![Vec::new(); n_fa];

        for (i, ab) in self.abertas.iter().enumerate() {
            if (ab.x_ult - a).abs() > tol::COMPRIMENTO {
                continue;
            }
            for (j, f) in fatias.iter().enumerate() {
                let topo_comum = ab.y_sup_ult.min(f.y_sup_esq);
                let base_comum = ab.y_inf_ult.max(f.y_inf_esq);
                // Conecta somente com sobreposição vertical estrita na fronteira x = a.
                if topo_comum - base_comum > tol::COMPRIMENTO {
                    if let Some(v) = matches_ab.get_mut(i) {
                        v.push(j);
                    }
                    if let Some(v) = matches_fa.get_mut(j) {
                        v.push(i);
                    }
                }
            }
        }

        // Só estende pareamentos 1-para-1 (evita bifurcações e furos topológicos).
        let mut fatia_usada = vec![false; n_fa];
        let mut proximas_abertas: Vec<FaixaAberta> = Vec::with_capacity(n_ab + n_fa);

        for (i, mut ab) in self.abertas.drain(..).enumerate() {
            let par_unico = matches_ab
                .get(i)
                .filter(|v| v.len() == 1)
                .and_then(|v| v.first().copied())
                .filter(|&j| matches_fa.get(j).is_some_and(|w| w.len() == 1));
            if let Some(j) = par_unico
                && let Some(&f) = fatias.get(j)
            {
                ab.estender(a, b, f);
                proximas_abertas.push(ab);
                if let Some(flag) = fatia_usada.get_mut(j) {
                    *flag = true;
                }
            } else {
                let poli = ab.fechar();
                if poli.len() >= 3 {
                    self.fechados.push(poli);
                }
            }
        }

        for (j, &f) in fatias.iter().enumerate() {
            if !fatia_usada.get(j).copied().unwrap_or(false) {
                proximas_abertas.push(FaixaAberta::nova(a, b, f));
            }
        }
        self.abertas = proximas_abertas;
    }

    pub(crate) fn finalizar(mut self) -> Vec<Vec<Ponto2>> {
        for ab in self.abertas {
            let poli = ab.fechar();
            if poli.len() >= 3 {
                self.fechados.push(poli);
            }
        }
        self.fechados
    }
}

// ---------------------------------------------------------------------------
// Validadores
// ---------------------------------------------------------------------------

pub(crate) fn no_lado(lado: Lado, erro: ErroCivil) -> ErroNaSecao {
    ErroNaSecao {
        lado: Some(lado),
        erro,
    }
}

pub(crate) fn da_secao(erro: ErroCivil) -> ErroNaSecao {
    ErroNaSecao { lado: None, erro }
}

pub(crate) fn validar_texto_nao_vazio(texto: &str) -> Result<(), ErroCivil> {
    if texto.trim().is_empty() {
        return Err(ErroCivil::EntradaInvalida(Invalida::TextoVazio));
    }
    Ok(())
}

pub(crate) fn validar_finito(v: f64, g: Grandeza) -> Result<(), ErroCivil> {
    if !v.is_finite() {
        return Err(ErroCivil::EntradaInvalida(Invalida::NaoFinito(g)));
    }
    Ok(())
}

pub(crate) fn validar_positivo(v: f64, g: Grandeza) -> Result<(), ErroCivil> {
    validar_finito(v, g)?;
    if v <= 0.0 {
        return Err(ErroCivil::EntradaInvalida(Invalida::NaoPositivo(g)));
    }
    Ok(())
}

pub(crate) fn validar_nao_negativo(v: f64, g: Grandeza) -> Result<(), ErroCivil> {
    validar_finito(v, g)?;
    if v < 0.0 {
        return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(g)));
    }
    Ok(())
}

pub(crate) fn validar_area_nao_negativa(a: f64) -> Result<f64, ErroNaSecao> {
    if !a.is_finite() || a < -tol::AREA {
        return Err(da_secao(ErroCivil::AreaInconsistente));
    }
    Ok(a.max(0.0))
}

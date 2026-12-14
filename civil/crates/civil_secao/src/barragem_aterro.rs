//! Seção-tipo e cálculo transversal exato de barragem de aterro (extensão da ensecadeira).
//!
//! Reutiliza a infraestrutura de [`crate::ensecadeira`] (limpeza, trincheira até a rocha,
//! zonas trapezoidais por medidas, integrador por colunas exato com [`SomaCompensada`] e
//! construção de polígonos) e acrescenta:
//! - bermas horizontais nos taludes externos ([`BermaTalude`]);
//! - proteção superficial de talude ([`ProtecaoTalude`]), descontada da casca;
//! - tapete drenante na base ([`TapeteDrenante`]);
//! - zonas definidas diretamente por polilinha `(x, z)` ([`ZonaPolilinha`]);
//! - verificação de borda livre (`na_max` opcional vs `borda_livre_min`).

use std::fmt;

use civil_base::{Degeneracao, ErroCivil, ForaDoDominio, Grandeza, Invalida, Ponto2, tol};

use crate::ensecadeira::{
    AreaMaterialEnsecadeira, ConstrutorPoligonos, CristaEnsecadeira, Fatia, MAX_ZONAS_ENSECADEIRA,
    PoligonosMaterial, SegmentoLinear, TrincheiraAtiva, TrincheiraEnsecadeira, ZonaEnsecadeira,
    avaliar_rocha_no_subintervalo, avaliar_zl_par, construir_segmentos_zl, cota_rocha_em,
    cota_zl_em, da_secao, empurrar_ponto, existe_topo_acima_zl_na_crista, fundir_fatias_verticais,
    indice_material, no_lado, ordenar_e_deduplicar, validar_area_nao_negativa, validar_finito,
    validar_nao_negativo, validar_positivo, validar_texto_nao_vazio,
};
use crate::geometria::Curva;
use crate::parametros::Lado;
use crate::perfil::PerfilTransversal;
use crate::secao::{ErroNaSecao, SecaoTipo};
use crate::soma::SomaCompensada;

/// Número máximo de zonas internas (por medidas ou por polilinha) em uma barragem.
pub const MAX_ZONAS_BARRAGEM: usize = MAX_ZONAS_ENSECADEIRA;

/// Borda livre mínima padrão, em m.
pub const BORDA_LIVRE_MIN_PADRAO: f64 = 1.5;

/// Número máximo de bermas por lado do talude externo.
pub const MAX_BERMAS_POR_LADO: usize = 6;

/// Lado do talude externo da barragem de aterro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LadoBarragem {
    /// Lado de montante (`x < x_esq`, correspondente a [`Lado::Esquerdo`]).
    Montante,
    /// Lado de jusante (`x > x_dir`, correspondente a [`Lado::Direito`]).
    Jusante,
}

impl LadoBarragem {
    /// Rótulo curto em português.
    pub fn rotulo(self) -> &'static str {
        match self {
            Self::Montante => "montante",
            Self::Jusante => "jusante",
        }
    }
}

/// Berma horizontal no talude externo da barragem.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BermaTalude {
    /// Lado em que a berma está posicionada (montante ou jusante).
    pub lado: LadoBarragem,
    /// Cota do patamar da berma, em m.
    pub cota: f64,
    /// Largura horizontal da berma, em m (`> 0`).
    pub largura: f64,
}

impl BermaTalude {
    fn validar(&self) -> Result<(), ErroCivil> {
        validar_finito(self.cota, Grandeza::Comprimento)?;
        validar_positivo(self.largura, Grandeza::Comprimento)?;
        Ok(())
    }
}

/// Camada de proteção superficial (ex.: rip-rap ou enrocamento) sobre o talude externo.
#[derive(Debug, Clone, PartialEq)]
pub struct ProtecaoTalude {
    /// Lado do talude protegido (montante ou jusante).
    pub lado: LadoBarragem,
    /// Espessura perpendicular à face, em m (`> 0`).
    pub espessura: f64,
    /// Cota mínima de aplicação da proteção no talude, em m.
    pub cota_minima: f64,
    /// Nome do material da proteção (ex.: `"rip_rap"`, `"protecao_montante"`).
    pub material: String,
}

impl ProtecaoTalude {
    fn validar(&self) -> Result<(), ErroCivil> {
        validar_positivo(self.espessura, Grandeza::Comprimento)?;
        validar_finito(self.cota_minima, Grandeza::Comprimento)?;
        validar_texto_nao_vazio(&self.material)?;
        Ok(())
    }
}

/// Tapete drenante horizontal na base do maciço (imediatamente acima da limpeza).
#[derive(Debug, Clone, PartialEq)]
pub struct TapeteDrenante {
    /// Abscissa inicial do tapete em relação ao eixo, em m.
    pub x_inicio: f64,
    /// Abscissa final do tapete em relação ao eixo, em m (`> x_inicio`).
    pub x_fim: f64,
    /// Espessura do tapete drenante, em m (`> 0`).
    pub espessura: f64,
    /// Nome do material do tapete drenante (ex.: `"areia"`, `"tapete_drenante"`).
    pub material: String,
}

impl TapeteDrenante {
    fn validar(&self) -> Result<(), ErroCivil> {
        validar_finito(self.x_inicio, Grandeza::Comprimento)?;
        validar_finito(self.x_fim, Grandeza::Comprimento)?;
        if self.x_fim - self.x_inicio <= tol::COMPRIMENTO {
            return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
                Grandeza::Comprimento,
            )));
        }
        validar_positivo(self.espessura, Grandeza::Comprimento)?;
        validar_texto_nao_vazio(&self.material)?;
        Ok(())
    }
}

/// Zona interna definida diretamente por polilinha `(x, z)` (segundo modo de entrada).
///
/// A polilinha é a LINHA DE TOPO da zona (a zona vai da base ocupada até ela); polilinha fechada
/// não é aceita nesta versão. Os x devem ser todos não decrescentes ou todos não crescentes, na
/// ordem em que foram digitados (se não crescentes, a lista é invertida antes do uso). Dois
/// pontos seguidos com o mesmo x (trecho vertical) só são aceitos no primeiro e no último par;
/// ex.: filtro chaminé vertical `[(1.5, 0.0), (1.5, 9.5), (3.0, 9.5), (3.0, 0.0)]`.
#[derive(Debug, Clone)]
pub struct ZonaPolilinha {
    /// Nome identificador da zona (ex.: `"filtro_chamine"`).
    pub nome: String,
    /// Nome do material da zona (ex.: `"areia_filtro"`).
    pub material: String,
    /// Vértices `(afastamento, cota)` da polilinha em metros.
    pub pontos_xz: Vec<Ponto2>,
}

impl ZonaPolilinha {
    fn validar(&self) -> Result<(), ErroCivil> {
        validar_texto_nao_vazio(&self.nome)?;
        validar_texto_nao_vazio(&self.material)?;
        if self.pontos_xz.len() < 2 {
            return Err(ErroCivil::EntradaInvalida(Invalida::ElementosInsuficientes));
        }
        let mut xs = Vec::with_capacity(self.pontos_xz.len());
        for p in &self.pontos_xz {
            validar_finito(p.x, Grandeza::Comprimento)?;
            validar_finito(p.y, Grandeza::Comprimento)?;
            xs.push(p.x);
        }
        let min_x = xs.iter().copied().fold(f64::INFINITY, f64::min);
        let max_x = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        if max_x - min_x <= tol::COMPRIMENTO {
            return Err(ErroCivil::Degenerada(Degeneracao::SegmentoNulo));
        }
        let n = self.pontos_xz.len();
        let mut sobe = false;
        let mut desce = false;
        let mut pares_verticais_ok = true;
        for (i, par) in self.pontos_xz.windows(2).enumerate() {
            let [p0, p1] = par else { continue };
            let dx = p1.x - p0.x;
            if dx > tol::COMPRIMENTO {
                sobe = true;
            } else if dx < -tol::COMPRIMENTO {
                desce = true;
            } else if i != 0 && i + 2 != n {
                pares_verticais_ok = false;
            }
        }
        if (sobe && desce) || !pares_verticais_ok {
            return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
                Grandeza::Comprimento,
            )));
        }
        Ok(())
    }

    /// Pontos na ordem de x crescente (inverte a lista se foi digitada com x não crescente).
    fn pontos_em_x_crescente(&self) -> Vec<Ponto2> {
        let mut pts = self.pontos_xz.clone();
        let decrescente = match (pts.first(), pts.last()) {
            (Some(a), Some(b)) => a.x > b.x,
            _ => false,
        };
        if decrescente {
            pts.reverse();
        }
        pts
    }

    fn avaliar_no_subintervalo(pts_ord: &[Ponto2], a: f64, b: f64) -> Option<(f64, f64)> {
        let x_mid = 0.5 * (a + b);
        for seg in pts_ord.windows(2) {
            let [p0, p1] = seg else { continue };
            let dx = p1.x - p0.x;
            if dx <= tol::COMPRIMENTO {
                continue;
            }
            if x_mid >= p0.x && x_mid <= p1.x {
                let ta = ((a - p0.x) / dx).clamp(0.0, 1.0);
                let tb = ((b - p0.x) / dx).clamp(0.0, 1.0);
                let za = p0.y + (p1.y - p0.y) * ta;
                let zb = p0.y + (p1.y - p0.y) * tb;
                return Some((za, zb));
            }
        }
        None
    }
}

/// Parâmetros de entrada para criar uma [`SecaoTipoBarragemAterro`].
#[derive(Debug, Clone)]
pub struct ParametrosBarragemAterro {
    /// Nome da barragem (não vazio).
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
    /// Nome do material da casca externa (ex.: `"enrocamento"`, `"aterro"`).
    pub material_casca: String,
    /// Zonas internas por medidas (modo 1, 0 a 8; prioridade pela ordem).
    pub zonas: Vec<ZonaEnsecadeira>,
    /// Zonas internas por polilinha `(x, z)` (modo 2, 0 a 8; avaliadas após as zonas por medidas).
    pub zonas_polilinha: Vec<ZonaPolilinha>,
    /// Espessura da limpeza do terreno sob a base, em m (`>= 0`).
    pub espessura_limpeza: f64,
    /// Trincheira de vedação opcional até o topo de rocha.
    pub trincheira: Option<TrincheiraEnsecadeira>,
    /// Bermas horizontais nos taludes externos.
    pub bermas: Vec<BermaTalude>,
    /// Camadas de proteção superficial nos taludes externos.
    pub protecoes: Vec<ProtecaoTalude>,
    /// Tapete drenante opcional na base do maciço.
    pub tapete: Option<TapeteDrenante>,
    /// Cota do nível d'água máximo de projeto, em m (opcional; habilita verificação de borda livre).
    pub na_max: Option<f64>,
    /// Borda livre mínima exigida, em m (`>= 0`; padrão `1.5`).
    pub borda_livre_min: f64,
    /// Faixa de busca lateral a partir do eixo, em m (`> 0`).
    pub faixa_busca: f64,
}

/// Seção-tipo de barragem de aterro validada.
#[derive(Debug, Clone)]
pub struct SecaoTipoBarragemAterro {
    nome: String,
    crista: CristaEnsecadeira,
    largura_crista: f64,
    afastamento_crista: f64,
    talude_montante: f64,
    talude_jusante: f64,
    material_casca: String,
    zonas: Vec<ZonaEnsecadeira>,
    zonas_polilinha: Vec<ZonaPolilinha>,
    espessura_limpeza: f64,
    trincheira: Option<TrincheiraEnsecadeira>,
    bermas: Vec<BermaTalude>,
    protecoes: Vec<ProtecaoTalude>,
    tapete: Option<TapeteDrenante>,
    na_max: Option<f64>,
    borda_livre_min: f64,
    faixa_busca: f64,
}

/// Aviso emitido durante o cálculo de uma seção de barragem de aterro.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum AvisoBarragemAterro {
    /// A rocha está acima ou no nível da limpeza em toda a largura do fundo da trincheira.
    RochaAcimaDaLimpeza,
    /// A linha de limpeza está acima ou no nível da crista em toda a sua largura (ombreira).
    SecaoEmOmbreira,
    /// Berma na cota da crista ou acima: a berma é ignorada nesta seção.
    BermaNaCristaOuAcima {
        /// Lado do talude em que a berma foi definida.
        lado: LadoBarragem,
        /// Cota da berma, em m.
        cota: f64,
    },
    /// Borda livre (`cota_crista - na_max`) abaixo do mínimo exigido.
    BordaLivreInsuficiente {
        /// Borda livre calculada (`cota_crista - na_max`), em m.
        borda_livre: f64,
        /// Borda livre mínima configurada, em m.
        minima: f64,
    },
}

impl fmt::Display for AvisoBarragemAterro {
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
            Self::BermaNaCristaOuAcima { lado, cota } => write!(
                f,
                "berma de {} na cota {cota:.2} m está na crista ou acima: ignorada nesta seção",
                lado.rotulo()
            ),
            Self::BordaLivreInsuficiente {
                borda_livre,
                minima,
            } => write!(
                f,
                "borda livre insuficiente: {borda_livre:.2} m < {minima:.2} m"
            ),
        }
    }
}

/// Resultado do cálculo transversal de uma seção de barragem de aterro.
#[derive(Debug, Clone)]
pub struct SecaoBarragemAterro {
    vazia: bool,
    cota_crista: f64,
    borda_crista_montante: Ponto2,
    borda_crista_jusante: Ponto2,
    pe_montante: Option<Ponto2>,
    pe_jusante: Option<Ponto2>,
    areas_materiais: Vec<AreaMaterialEnsecadeira>,
    area_limpeza: f64,
    area_trincheira: f64,
    area_tapete: f64,
    area_protecao_montante: f64,
    area_protecao_jusante: f64,
    area_casca: f64,
    area_macico_total: f64,
    borda_livre: Option<f64>,
    avisos: Vec<AvisoBarragemAterro>,
    poligonos: Vec<PoligonosMaterial>,
    contorno_externo: Vec<Ponto2>,
    linha_limpeza: Vec<Ponto2>,
    linha_base: Vec<Ponto2>,
    terreno: Vec<Ponto2>,
    rocha: Vec<Vec<Ponto2>>,
}

impl SecaoBarragemAterro {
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

    /// Soma total das áreas de todos os materiais de aterro (incluindo trincheira), em m².
    pub fn area_aterro_total(&self) -> f64 {
        let mut s = SomaCompensada::nova();
        for a in &self.areas_materiais {
            s.somar(a.area);
        }
        s.valor()
    }

    /// Área total do maciço acima da linha de limpeza (`top - zl`) entre os pés, em m².
    pub fn area_macico_total(&self) -> f64 {
        self.area_macico_total
    }

    /// Área de escavação da limpeza entre os pés dos taludes, em m².
    pub fn area_limpeza(&self) -> f64 {
        self.area_limpeza
    }

    /// Área de escavação da trincheira de vedação, em m².
    pub fn area_trincheira(&self) -> f64 {
        self.area_trincheira
    }

    /// Área do tapete drenante na base, em m².
    pub fn area_tapete(&self) -> f64 {
        self.area_tapete
    }

    /// Área da proteção superficial no talude de montante, em m².
    pub fn area_protecao_montante(&self) -> f64 {
        self.area_protecao_montante
    }

    /// Área da proteção superficial no talude de jusante, em m².
    pub fn area_protecao_jusante(&self) -> f64 {
        self.area_protecao_jusante
    }

    /// Área da casca externa (já descontadas zonas, tapete e proteções), em m².
    pub fn area_casca(&self) -> f64 {
        self.area_casca
    }

    /// Borda livre calculada (`cota_crista - na_max`), em m, quando `na_max` foi informado.
    pub fn borda_livre(&self) -> Option<f64> {
        self.borda_livre
    }

    /// Avisos emitidos durante o cálculo da seção.
    pub fn avisos(&self) -> &[AvisoBarragemAterro] {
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

    /// Contorno externo da barragem (do pé de montante ao pé de jusante, incluindo bermas).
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

/// Perfil externo linear por partes `top(x)` com suporte a múltiplas bermas por lado.
struct PerfilExterno {
    /// Segmentos ordenados da esquerda para a direita (montante -> crista -> jusante).
    segmentos: Vec<SegmentoLinear>,
    /// Vértices internos do perfil (entre o prolongamento inferior de montante e jusante).
    vertices: Vec<Ponto2>,
    /// Pontos de quebra em `x` (bordas da crista e cantos das bermas).
    quebras_x: Vec<f64>,
}

impl PerfilExterno {
    fn construir(
        z_crista: f64,
        x_esq: f64,
        x_dir: f64,
        mm: f64,
        mj: f64,
        bermas: &[BermaTalude],
    ) -> Self {
        let mut bm: Vec<BermaTalude> = bermas
            .iter()
            .copied()
            .filter(|b| b.lado == LadoBarragem::Montante)
            .collect();
        bm.sort_by(|a, b| b.cota.total_cmp(&a.cota));

        let mut bj: Vec<BermaTalude> = bermas
            .iter()
            .copied()
            .filter(|b| b.lado == LadoBarragem::Jusante)
            .collect();
        bj.sort_by(|a, b| b.cota.total_cmp(&a.cota));

        let z_fundo = z_crista - 10_000.0;

        // Lado de montante descendo de (x_esq, z_crista) para a esquerda.
        let mut esq_desc = vec![Ponto2::novo(x_esq, z_crista)];
        let (mut cur_x, mut cur_z) = (x_esq, z_crista);
        for b in &bm {
            if b.cota < cur_z {
                cur_x -= (cur_z - b.cota) * mm;
                cur_z = b.cota;
                esq_desc.push(Ponto2::novo(cur_x, cur_z));
                cur_x -= b.largura;
                esq_desc.push(Ponto2::novo(cur_x, cur_z));
            }
        }
        esq_desc.push(Ponto2::novo(cur_x - (cur_z - z_fundo) * mm, z_fundo));

        // Lado de jusante descendo de (x_dir, z_crista) para a direita.
        let mut dir_desc = vec![Ponto2::novo(x_dir, z_crista)];
        let (mut cur_x, mut cur_z) = (x_dir, z_crista);
        for b in &bj {
            if b.cota < cur_z {
                cur_x += (cur_z - b.cota) * mj;
                cur_z = b.cota;
                dir_desc.push(Ponto2::novo(cur_x, cur_z));
                cur_x += b.largura;
                dir_desc.push(Ponto2::novo(cur_x, cur_z));
            }
        }
        dir_desc.push(Ponto2::novo(cur_x + (cur_z - z_fundo) * mj, z_fundo));

        // Junta em ordem crescente de x: esq_desc[::-1] + dir_desc.
        let mut vertices = Vec::with_capacity(esq_desc.len() + dir_desc.len());
        for p in esq_desc.into_iter().rev() {
            empurrar_ponto(&mut vertices, p);
        }
        for p in dir_desc {
            empurrar_ponto(&mut vertices, p);
        }

        let mut segmentos = Vec::with_capacity(vertices.len().saturating_sub(1));
        for par in vertices.windows(2) {
            let [p0, p1] = par else { continue };
            if p1.x - p0.x > tol::COMPRIMENTO {
                segmentos.push(SegmentoLinear {
                    x0: p0.x,
                    x1: p1.x,
                    z0: p0.y,
                    z1: p1.y,
                });
            }
        }

        let mut quebras_x: Vec<f64> = vertices
            .iter()
            .skip(1)
            .take(vertices.len().saturating_sub(2))
            .map(|p| p.x)
            .collect();
        ordenar_e_deduplicar(&mut quebras_x);

        Self {
            segmentos,
            vertices,
            quebras_x,
        }
    }

    fn cota(&self, x: f64) -> f64 {
        for seg in &self.segmentos {
            if x <= seg.x1 {
                return seg.cota(x);
            }
        }
        self.segmentos.last().map_or(0.0, |s| s.cota(x))
    }

    /// Encontra as abscissas onde `top(x) == cota_alvo` no lado indicado.
    fn abscissas_na_cota(
        &self,
        lado: LadoBarragem,
        x_esq: f64,
        x_dir: f64,
        cota_alvo: f64,
    ) -> Vec<f64> {
        let mut out = Vec::new();
        for seg in &self.segmentos {
            let no_lado = match lado {
                LadoBarragem::Montante => seg.x1 <= x_esq + tol::COMPRIMENTO,
                LadoBarragem::Jusante => seg.x0 >= x_dir - tol::COMPRIMENTO,
            };
            if !no_lado {
                continue;
            }
            let d0 = seg.z0 - cota_alvo;
            let d1 = seg.z1 - cota_alvo;
            if (d0 < 0.0 && d1 > 0.0) || (d0 > 0.0 && d1 < 0.0) {
                let xc = seg.x0 + (seg.x1 - seg.x0) * d0 / (d0 - d1);
                out.push(xc);
            }
        }
        out
    }
}

/// Linha interna de uma proteção: a face deslocada para dentro (perpendicular, distância `t`),
/// com juntas em quina (interseção das linhas deslocadas de segmentos vizinhos). A face vai em
/// `x` crescente; a polilinha devolvida também.
fn linha_interna(face: &[Ponto2], t: f64) -> Result<Vec<Ponto2>, ErroNaSecao> {
    let fora_da_faixa = || {
        da_secao(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
            Grandeza::Comprimento,
        )))
    };
    let mut linhas: Vec<(f64, f64)> = Vec::with_capacity(face.len());
    for par in face.windows(2) {
        let [p0, p1] = par else { continue };
        let dx = p1.x - p0.x;
        if dx.is_nan() || dx <= 0.0 {
            return Err(fora_da_faixa());
        }
        let s = (p1.y - p0.y) / dx;
        // z = s x + c - t sqrt(1 + s^2), com c = z0 - s x0 da face.
        linhas.push((s, p0.y - s * p0.x - t * (1.0 + s * s).sqrt()));
    }
    let (Some(&(s_ini, c_ini)), Some(&(s_fim, c_fim))) = (linhas.first(), linhas.last()) else {
        return Err(fora_da_faixa());
    };
    let (Some(f_ini), Some(f_fim)) = (face.first(), face.last()) else {
        return Err(fora_da_faixa());
    };

    let mut pts = Vec::with_capacity(linhas.len() + 1);
    pts.push(Ponto2::novo(f_ini.x, s_ini * f_ini.x + c_ini));
    for (&(s1, c1), &(s2, c2)) in linhas.iter().zip(linhas.iter().skip(1)) {
        let x = (c2 - c1) / (s1 - s2);
        if !x.is_finite() {
            return Err(fora_da_faixa());
        }
        pts.push(Ponto2::novo(x, s1 * x + c1));
    }
    pts.push(Ponto2::novo(f_fim.x, s_fim * f_fim.x + c_fim));

    let monotona = pts.windows(2).all(|par| match par {
        [a, b] => b.x > a.x,
        _ => false,
    });
    if !monotona {
        return Err(fora_da_faixa());
    }
    Ok(pts)
}

/// Ordenada de uma polilinha `pts` (em `x` crescente) em `x`, linear entre vértices.
fn z_na_linha(pts: &[Ponto2], x: f64) -> Option<f64> {
    for par in pts.windows(2) {
        let [a, b] = par else { continue };
        if x >= a.x && x <= b.x {
            let dx = b.x - a.x;
            if dx <= 0.0 {
                return Some(a.y);
            }
            return Some(a.y + (b.y - a.y) * (x - a.x) / dx);
        }
    }
    None
}

impl SecaoTipoBarragemAterro {
    /// Cria e valida a seção-tipo de barragem de aterro.
    ///
    /// # Erros
    /// - `EntradaInvalida(TextoVazio)`: nome, perfil, casca, zona, tapete, proteção ou material vazio;
    /// - `EntradaInvalida(NaoFinito(_))`: parâmetro numérico NaN ou infinito;
    /// - `EntradaInvalida(NaoPositivo(_))`: dimensão ou talude externo `<= 0`;
    /// - `EntradaInvalida(ForaDaFaixa(_))`: parâmetro não negativo `< 0` ou tapete com `x_fim <= x_inicio`;
    /// - `EntradaInvalida(LimiteExcedido)`: mais de [`MAX_ZONAS_BARRAGEM`] zonas (medidas + polilinha)
    ///   ou mais de [`MAX_BERMAS_POR_LADO`] bermas num mesmo lado, ou mais de uma proteção
    ///   num mesmo lado;
    /// - `EntradaInvalida(TrechosSobrepostos)`: duas bermas no mesmo lado na mesma cota;
    /// - `EntradaInvalida(ForaDaFaixa(Comprimento))`: polilinha que não é monotônica em x (ou com
    ///   trecho vertical fora do primeiro ou do último par).
    pub fn nova(params: ParametrosBarragemAterro) -> Result<SecaoTipoBarragemAterro, ErroCivil> {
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
        if params.zonas.len() + params.zonas_polilinha.len() > MAX_ZONAS_BARRAGEM {
            return Err(ErroCivil::EntradaInvalida(Invalida::LimiteExcedido));
        }
        for z in &params.zonas {
            z.validar()?;
        }
        for zp in &params.zonas_polilinha {
            zp.validar()?;
        }
        validar_nao_negativo(params.espessura_limpeza, Grandeza::Comprimento)?;
        if let Some(tr) = &params.trincheira {
            tr.validar()?;
        }
        for b in &params.bermas {
            b.validar()?;
        }
        for lado in [LadoBarragem::Montante, LadoBarragem::Jusante] {
            let do_lado: Vec<&BermaTalude> =
                params.bermas.iter().filter(|b| b.lado == lado).collect();
            if do_lado.len() > MAX_BERMAS_POR_LADO {
                return Err(ErroCivil::EntradaInvalida(Invalida::LimiteExcedido));
            }
            for (i, a) in do_lado.iter().enumerate() {
                for b in do_lado.iter().skip(i + 1) {
                    if (a.cota - b.cota).abs() <= tol::COMPRIMENTO {
                        return Err(ErroCivil::EntradaInvalida(Invalida::TrechosSobrepostos));
                    }
                }
            }
        }
        for p in &params.protecoes {
            p.validar()?;
        }
        for lado in [LadoBarragem::Montante, LadoBarragem::Jusante] {
            if params.protecoes.iter().filter(|p| p.lado == lado).count() > 1 {
                return Err(ErroCivil::EntradaInvalida(Invalida::LimiteExcedido));
            }
        }
        if let Some(tap) = &params.tapete {
            tap.validar()?;
        }
        if let Some(na) = params.na_max {
            validar_finito(na, Grandeza::Comprimento)?;
        }
        validar_nao_negativo(params.borda_livre_min, Grandeza::Comprimento)?;
        validar_positivo(params.faixa_busca, Grandeza::Comprimento)?;

        Ok(SecaoTipoBarragemAterro {
            nome: params.nome,
            crista: params.crista,
            largura_crista: params.largura_crista,
            afastamento_crista: params.afastamento_crista,
            talude_montante: params.talude_montante,
            talude_jusante: params.talude_jusante,
            material_casca: params.material_casca,
            zonas: params.zonas,
            zonas_polilinha: params.zonas_polilinha,
            espessura_limpeza: params.espessura_limpeza,
            trincheira: params.trincheira,
            bermas: params.bermas,
            protecoes: params.protecoes,
            tapete: params.tapete,
            na_max: params.na_max,
            borda_livre_min: params.borda_livre_min,
            faixa_busca: params.faixa_busca,
        })
    }

    /// Nome da barragem.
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

    /// Zonas internas por medidas.
    pub fn zonas(&self) -> &[ZonaEnsecadeira] {
        &self.zonas
    }

    /// Zonas internas por polilinha.
    pub fn zonas_polilinha(&self) -> &[ZonaPolilinha] {
        &self.zonas_polilinha
    }

    /// Espessura de limpeza do terreno, em m.
    pub fn espessura_limpeza(&self) -> f64 {
        self.espessura_limpeza
    }

    /// Trincheira de vedação, se houver.
    pub fn trincheira(&self) -> Option<&TrincheiraEnsecadeira> {
        self.trincheira.as_ref()
    }

    /// Bermas nos taludes externos.
    pub fn bermas(&self) -> &[BermaTalude] {
        &self.bermas
    }

    /// Proteções superficiais nos taludes externos.
    pub fn protecoes(&self) -> &[ProtecaoTalude] {
        &self.protecoes
    }

    /// Tapete drenante na base, se houver.
    pub fn tapete(&self) -> Option<&TapeteDrenante> {
        self.tapete.as_ref()
    }

    /// Cota do nível d'água máximo de projeto, se informada.
    pub fn na_max(&self) -> Option<f64> {
        self.na_max
    }

    /// Borda livre mínima exigida, em m.
    pub fn borda_livre_min(&self) -> f64 {
        self.borda_livre_min
    }

    /// Faixa de busca lateral a partir do eixo, em m.
    pub fn faixa_busca(&self) -> f64 {
        self.faixa_busca
    }

    /// Monta a seção usando a cota fixa configurada em [`CristaEnsecadeira::CotaFixa`].
    pub fn montar_cota_fixa(
        &self,
        perfil: &PerfilTransversal,
    ) -> Result<SecaoBarragemAterro, ErroNaSecao> {
        match self.crista {
            CristaEnsecadeira::CotaFixa(z_c) => self.montar(perfil, z_c),
            CristaEnsecadeira::Perfil(_) => Err(da_secao(ErroCivil::EntradaInvalida(
                Invalida::ForaDaFaixa(Grandeza::Comprimento),
            ))),
        }
    }

    /// Monta a seção da barragem de aterro sobre o perfil transversal com a crista na cota dada.
    pub fn montar(
        &self,
        perfil: &PerfilTransversal,
        cota_crista: f64,
    ) -> Result<SecaoBarragemAterro, ErroNaSecao> {
        if !cota_crista.is_finite() {
            return Err(da_secao(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
                Grandeza::Comprimento,
            ))));
        }

        if self.trincheira.is_some() && perfil.curvas_rocha().is_empty() {
            return Err(da_secao(ErroCivil::TrincheiraSemRocha));
        }

        let x_esq = self.afastamento_crista - 0.5 * self.largura_crista;
        let x_dir = self.afastamento_crista + 0.5 * self.largura_crista;
        let borda_m = Ponto2::novo(x_esq, cota_crista);
        let borda_j = Ponto2::novo(x_dir, cota_crista);

        let terreno = perfil.curva_terreno();
        let rochas = perfil.curvas_rocha();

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
        let mut avisos = Vec::new();
        for b in &self.bermas {
            if b.cota >= cota_crista - tol::COMPRIMENTO {
                avisos.push(AvisoBarragemAterro::BermaNaCristaOuAcima {
                    lado: b.lado,
                    cota: b.cota,
                });
            }
        }
        let borda_livre = self.verificar_borda_livre(cota_crista, &mut avisos);

        if !existe_topo_acima_zl_na_crista(&segs_zl, x_esq, x_dir, cota_crista) {
            avisos.push(AvisoBarragemAterro::SecaoEmOmbreira);
            return Ok(self.secao_vazia(
                cota_crista,
                borda_m,
                borda_j,
                ordem_materiais,
                borda_livre,
                avisos,
                perfil,
            ));
        }

        let perfil_ext = PerfilExterno::construir(
            cota_crista,
            x_esq,
            x_dir,
            self.talude_montante,
            self.talude_jusante,
            &self.bermas,
        );

        // Linha interna de cada proteção (face do lado, deslocada `espessura` perpendicular à face).
        let mut linhas_internas: Vec<Vec<Ponto2>> = Vec::with_capacity(self.protecoes.len());
        for prot in &self.protecoes {
            let face: Vec<Ponto2> = perfil_ext
                .vertices
                .iter()
                .copied()
                .filter(|v| match prot.lado {
                    LadoBarragem::Montante => v.x <= x_esq + tol::COMPRIMENTO,
                    LadoBarragem::Jusante => v.x >= x_dir - tol::COMPRIMENTO,
                })
                .collect();
            linhas_internas.push(linha_interna(&face, prot.espessura)?);
        }

        let (x_pe_m, z_pe_m) =
            self.encontrar_pe_montante(terreno, &segs_zl, &perfil_ext, x_esq, x_dir, cota_crista)?;
        let (x_pe_j, z_pe_j) =
            self.encontrar_pe_jusante(terreno, &segs_zl, &perfil_ext, x_esq, x_dir, cota_crista)?;

        if x_pe_j <= x_pe_m + tol::COMPRIMENTO {
            avisos.push(AvisoBarragemAterro::SecaoEmOmbreira);
            return Ok(self.secao_vazia(
                cota_crista,
                borda_m,
                borda_j,
                ordem_materiais,
                borda_livre,
                avisos,
                perfil,
            ));
        }

        let trincheira_ativa = match &self.trincheira {
            Some(tr) => self.resolver_trincheira(tr, terreno, rochas, &segs_zl, &mut avisos)?,
            None => None,
        };

        let x_min = match &trincheira_ativa {
            Some(ta) => x_pe_m.min(ta.x_esq),
            None => x_pe_m,
        };
        let x_max = match &trincheira_ativa {
            Some(ta) => x_pe_j.max(ta.x_dir),
            None => x_pe_j,
        };

        let polis_ord: Vec<Vec<Ponto2>> = self
            .zonas_polilinha
            .iter()
            .map(ZonaPolilinha::pontos_em_x_crescente)
            .collect();

        let xs = self.construir_pontos_criticos(
            terreno,
            rochas,
            &segs_zl,
            &perfil_ext,
            &polis_ord,
            x_min,
            x_max,
            x_pe_m,
            x_pe_j,
            x_esq,
            x_dir,
            cota_crista,
            trincheira_ativa.as_ref(),
            &linhas_internas,
        );

        let n_mat = ordem_materiais.len();
        let idx_casca = indice_material(&ordem_materiais, &self.material_casca);
        let idx_zonas: Vec<usize> = self
            .zonas
            .iter()
            .map(|z| indice_material(&ordem_materiais, &z.material))
            .collect();
        let idx_polis: Vec<usize> = self
            .zonas_polilinha
            .iter()
            .map(|z| indice_material(&ordem_materiais, &z.material))
            .collect();
        let idx_tapete = self
            .tapete
            .as_ref()
            .map(|t| indice_material(&ordem_materiais, &t.material));
        let idx_prots: Vec<usize> = self
            .protecoes
            .iter()
            .map(|p| indice_material(&ordem_materiais, &p.material))
            .collect();
        let idx_tr = trincheira_ativa
            .as_ref()
            .map(|ta| indice_material(&ordem_materiais, &ta.material));

        let mut somas_mat: Vec<SomaCompensada> = vec![SomaCompensada::nova(); n_mat];
        let mut soma_limpeza = SomaCompensada::nova();
        let mut soma_trincheira = SomaCompensada::nova();
        let mut soma_tapete = SomaCompensada::nova();
        let mut soma_prot_m = SomaCompensada::nova();
        let mut soma_prot_j = SomaCompensada::nova();
        let mut soma_casca = SomaCompensada::nova();
        let mut soma_macico_total = SomaCompensada::nova();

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

            if dentro_dos_pes {
                let h_limp_a = (ta_v - zl_a).max(0.0);
                let h_limp_b = (tb_v - zl_b).max(0.0);
                soma_limpeza.somar(0.5 * (h_limp_a + h_limp_b) * dx);
                empurrar_ponto(&mut linha_limpeza, Ponto2::novo(a, zl_a));
                empurrar_ponto(&mut linha_limpeza, Ponto2::novo(b, zl_b));
            }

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

            if dentro_dos_pes {
                let topo_a = perfil_ext.cota(a);
                let topo_b = perfil_ext.cota(b);
                let teto_a = topo_a.max(zl_a);
                let teto_b = topo_b.max(zl_b);

                soma_macico_total.somar(0.5 * ((teto_a - zl_a) + (teto_b - zl_b)) * dx);

                // 0) Proteção superficial de talude (ganha de tapete, zonas e casca): ocupa de
                // `teto_resto` até `teto`, com `teto_resto = max(zl, min(teto, z_in))`.
                let topo_mid = 0.5 * (topo_a + topo_b);
                let prot_coluna =
                    self.protecoes
                        .iter()
                        .zip(&linhas_internas)
                        .zip(&idx_prots)
                        .find_map(|((prot, linha), &m_idx)| {
                            let lado_ok = match prot.lado {
                                LadoBarragem::Montante => x_mid < x_esq,
                                LadoBarragem::Jusante => x_mid > x_dir,
                            };
                            (lado_ok && topo_mid >= prot.cota_minima - tol::COMPRIMENTO)
                                .then_some((linha.as_slice(), m_idx, prot.lado))
                        });
                let (teto_resto_a, teto_resto_b) = match prot_coluna {
                    Some((linha, _, _)) => {
                        let erro_faixa = || {
                            da_secao(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
                                Grandeza::Comprimento,
                            )))
                        };
                        let z_in_a = z_na_linha(linha, a).ok_or_else(erro_faixa)?;
                        let z_in_b = z_na_linha(linha, b).ok_or_else(erro_faixa)?;
                        (zl_a.max(teto_a.min(z_in_a)), zl_b.max(teto_b.min(z_in_b)))
                    }
                    None => (teto_a, teto_b),
                };

                let mut ocupado_a = zl_a;
                let mut ocupado_b = zl_b;

                if let Some((_, m_idx, lado)) = prot_coluna {
                    let esp_p_a = (teto_a - teto_resto_a).max(0.0);
                    let esp_p_b = (teto_b - teto_resto_b).max(0.0);
                    let area_p = 0.5 * (esp_p_a + esp_p_b) * dx;
                    if area_p > 0.0 {
                        match lado {
                            LadoBarragem::Montante => soma_prot_m.somar(area_p),
                            LadoBarragem::Jusante => soma_prot_j.somar(area_p),
                        }
                        if let Some(s) = somas_mat.get_mut(m_idx) {
                            s.somar(area_p);
                        }
                        fatias_coluna.push((
                            m_idx,
                            Fatia {
                                y_inf_esq: teto_resto_a,
                                y_sup_esq: teto_a,
                                y_inf_dir: teto_resto_b,
                                y_sup_dir: teto_b,
                            },
                        ));
                    }
                }

                // 1) Tapete drenante na base (antes das zonas superiores, limitado a `teto_resto`).
                if let (Some(tap), Some(m_idx)) = (&self.tapete, idx_tapete)
                    && x_mid >= tap.x_inicio
                    && x_mid <= tap.x_fim
                {
                    let h_a = teto_resto_a.min(zl_a + tap.espessura);
                    let h_b = teto_resto_b.min(zl_b + tap.espessura);
                    let novo_a = ocupado_a.max(h_a);
                    let novo_b = ocupado_b.max(h_b);
                    let esp_a = (novo_a - ocupado_a).max(0.0);
                    let esp_b = (novo_b - ocupado_b).max(0.0);
                    let area_t = 0.5 * (esp_a + esp_b) * dx;
                    if area_t > 0.0 {
                        soma_tapete.somar(area_t);
                        if let Some(s) = somas_mat.get_mut(m_idx) {
                            s.somar(area_t);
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

                // 2) Zonas por medidas (modo 1 - igual à ensecadeira).
                for (zona, &m_idx) in self.zonas.iter().zip(&idx_zonas) {
                    if let Some((tz_a, tz_b)) = zona.avaliar_no_subintervalo(cota_crista, a, b) {
                        let h_a = teto_resto_a.min(tz_a);
                        let h_b = teto_resto_b.min(tz_b);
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

                // 3) Zonas por polilinha (modo 2 - mesmo integrador por colunas).
                for (pts_ord, &m_idx) in polis_ord.iter().zip(&idx_polis) {
                    if let Some((pz_a, pz_b)) =
                        ZonaPolilinha::avaliar_no_subintervalo(pts_ord, a, b)
                    {
                        let h_a = teto_resto_a.min(pz_a);
                        let h_b = teto_resto_b.min(pz_b);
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

                // 4) Casca ocupa o restante até `teto_resto` (abaixo da proteção, se houver).
                let esp_c_a = (teto_resto_a - ocupado_a).max(0.0);
                let esp_c_b = (teto_resto_b - ocupado_b).max(0.0);
                let area_c = 0.5 * (esp_c_a + esp_c_b) * dx;
                if area_c > 0.0 {
                    soma_casca.somar(area_c);
                    if let Some(s) = somas_mat.get_mut(idx_casca) {
                        s.somar(area_c);
                    }
                    fatias_coluna.push((
                        idx_casca,
                        Fatia {
                            y_inf_esq: ocupado_a,
                            y_sup_esq: teto_resto_a,
                            y_inf_dir: ocupado_b,
                            y_sup_dir: teto_resto_b,
                        },
                    ));
                }
            }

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
        let area_tapete = validar_area_nao_negativa(soma_tapete.valor())?;
        let area_protecao_montante = validar_area_nao_negativa(soma_prot_m.valor())?;
        let area_protecao_jusante = validar_area_nao_negativa(soma_prot_j.valor())?;
        let area_casca = validar_area_nao_negativa(soma_casca.valor())?;
        let area_macico_total = validar_area_nao_negativa(soma_macico_total.valor())?;

        let poligonos: Vec<PoligonosMaterial> = ordem_materiais
            .into_iter()
            .zip(construtores)
            .map(|(m, c)| PoligonosMaterial {
                material: m,
                poligonos: c.finalizar(),
            })
            .collect();

        // Contorno externo com todas as quebras (bermas e bordas da crista) entre os pés.
        let mut contorno_externo = Vec::with_capacity(4 + perfil_ext.vertices.len());
        empurrar_ponto(&mut contorno_externo, Ponto2::novo(x_pe_m, z_pe_m));
        for v in &perfil_ext.vertices {
            if v.x > x_pe_m + tol::COMPRIMENTO && v.x < x_pe_j - tol::COMPRIMENTO {
                empurrar_ponto(&mut contorno_externo, *v);
            }
        }
        empurrar_ponto(&mut contorno_externo, Ponto2::novo(x_pe_j, z_pe_j));

        Ok(SecaoBarragemAterro {
            vazia: false,
            cota_crista,
            borda_crista_montante: borda_m,
            borda_crista_jusante: borda_j,
            pe_montante: Some(Ponto2::novo(x_pe_m, z_pe_m)),
            pe_jusante: Some(Ponto2::novo(x_pe_j, z_pe_j)),
            areas_materiais,
            area_limpeza,
            area_trincheira,
            area_tapete,
            area_protecao_montante,
            area_protecao_jusante,
            area_casca,
            area_macico_total,
            borda_livre,
            avisos,
            poligonos,
            contorno_externo,
            linha_limpeza,
            linha_base,
            terreno: perfil.terreno().to_vec(),
            rocha: perfil.rocha().map(|t| t.to_vec()).collect(),
        })
    }

    fn verificar_borda_livre(
        &self,
        cota_crista: f64,
        avisos: &mut Vec<AvisoBarragemAterro>,
    ) -> Option<f64> {
        let na = self.na_max?;
        let bl = cota_crista - na;
        if bl < self.borda_livre_min {
            avisos.push(AvisoBarragemAterro::BordaLivreInsuficiente {
                borda_livre: bl,
                minima: self.borda_livre_min,
            });
        }
        Some(bl)
    }

    #[allow(clippy::too_many_arguments)]
    fn secao_vazia(
        &self,
        cota_crista: f64,
        borda_m: Ponto2,
        borda_j: Ponto2,
        ordem_materiais: Vec<String>,
        borda_livre: Option<f64>,
        avisos: Vec<AvisoBarragemAterro>,
        perfil: &PerfilTransversal,
    ) -> SecaoBarragemAterro {
        SecaoBarragemAterro {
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
            area_tapete: 0.0,
            area_protecao_montante: 0.0,
            area_protecao_jusante: 0.0,
            area_casca: 0.0,
            area_macico_total: 0.0,
            borda_livre,
            avisos,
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
        }
    }

    fn materiais_ordenados(&self) -> Vec<String> {
        let mut mats = Vec::new();
        if let Some(tap) = &self.tapete
            && !mats.iter().any(|m: &String| m == &tap.material)
        {
            mats.push(tap.material.clone());
        }
        for z in &self.zonas {
            if !mats.iter().any(|m: &String| m == &z.material) {
                mats.push(z.material.clone());
            }
        }
        for zp in &self.zonas_polilinha {
            if !mats.iter().any(|m: &String| m == &zp.material) {
                mats.push(zp.material.clone());
            }
        }
        for p in &self.protecoes {
            if !mats.iter().any(|m: &String| m == &p.material) {
                mats.push(p.material.clone());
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
        perfil_ext: &PerfilExterno,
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
                let a_seg = seg.x0.max(lim);
                let b_seg = seg.x1.min(x_esq);
                if b_seg <= a_seg {
                    continue;
                }
                let mut pts = vec![a_seg, b_seg];
                for &qx in &perfil_ext.quebras_x {
                    if qx > a_seg + tol::COMPRIMENTO && qx < b_seg - tol::COMPRIMENTO {
                        pts.push(qx);
                    }
                }
                ordenar_e_deduplicar(&mut pts);
                for sub in pts.windows(2).rev() {
                    let [a, b] = sub else { continue };
                    let (a, b) = (*a, *b);
                    if b <= a {
                        continue;
                    }
                    let za = seg.cota(a);
                    let zb = seg.cota(b);
                    let da = perfil_ext.cota(a) - za;
                    let db = perfil_ext.cota(b) - zb;
                    if db <= tol::COMPRIMENTO {
                        return Ok((b, perfil_ext.cota(b)));
                    }
                    if da <= tol::COMPRIMENTO {
                        let xc = if da < 0.0 {
                            b - (b - a) * db / (db - da)
                        } else {
                            a
                        };
                        return Ok((xc, perfil_ext.cota(xc)));
                    }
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
        perfil_ext: &PerfilExterno,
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
                let a_seg = seg.x0.max(x_dir);
                let b_seg = seg.x1.min(lim);
                if b_seg <= a_seg {
                    continue;
                }
                let mut pts = vec![a_seg, b_seg];
                for &qx in &perfil_ext.quebras_x {
                    if qx > a_seg + tol::COMPRIMENTO && qx < b_seg - tol::COMPRIMENTO {
                        pts.push(qx);
                    }
                }
                ordenar_e_deduplicar(&mut pts);
                for sub in pts.windows(2) {
                    let [a, b] = sub else { continue };
                    let (a, b) = (*a, *b);
                    if b <= a {
                        continue;
                    }
                    let za = seg.cota(a);
                    let zb = seg.cota(b);
                    let da = perfil_ext.cota(a) - za;
                    let db = perfil_ext.cota(b) - zb;
                    if da <= tol::COMPRIMENTO {
                        return Ok((a, perfil_ext.cota(a)));
                    }
                    if db <= tol::COMPRIMENTO {
                        let xc = if db < 0.0 {
                            a + (b - a) * da / (da - db)
                        } else {
                            b
                        };
                        return Ok((xc, perfil_ext.cota(xc)));
                    }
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
        avisos: &mut Vec<AvisoBarragemAterro>,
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
            avisos.push(AvisoBarragemAterro::RochaAcimaDaLimpeza);
            return Ok(None);
        }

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
        segs_zl: &[SegmentoLinear],
        perfil_ext: &PerfilExterno,
        polis_ord: &[Vec<Ponto2>],
        x_min: f64,
        x_max: f64,
        x_pe_m: f64,
        x_pe_j: f64,
        x_esq: f64,
        x_dir: f64,
        cota_crista: f64,
        trincheira: Option<&TrincheiraAtiva>,
        linhas_internas: &[Vec<Ponto2>],
    ) -> Vec<f64> {
        let mut base = vec![x_min, x_max, x_pe_m, x_pe_j];
        for &qx in &perfil_ext.quebras_x {
            if qx > x_min && qx < x_max {
                base.push(qx);
            }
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
        if let Some(tap) = &self.tapete {
            if tap.x_inicio > x_min && tap.x_inicio < x_max {
                base.push(tap.x_inicio);
            }
            if tap.x_fim > x_min && tap.x_fim < x_max {
                base.push(tap.x_fim);
            }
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
        for pts in polis_ord {
            for p in pts {
                if p.x > x_min && p.x < x_max {
                    base.push(p.x);
                }
            }
        }
        for prot in &self.protecoes {
            for xc in perfil_ext.abscissas_na_cota(prot.lado, x_esq, x_dir, prot.cota_minima) {
                if xc > x_min && xc < x_max {
                    base.push(xc);
                }
            }
        }
        // Vértices das linhas internas (quinas e pontas): entre eles a linha é linear.
        for linha in linhas_internas {
            for p in linha {
                if p.x > x_min && p.x < x_max {
                    base.push(p.x);
                }
            }
        }
        // Pontas dos trechos de zl (quebras onde a rocha cruza terreno - limpeza): sem elas o
        // cruzamento do tapete com o talude sai pela corda (defeito B1).
        for s in segs_zl {
            for x in [s.x0, s.x1] {
                if x > x_min && x < x_max {
                    base.push(x);
                }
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
        let mut funcoes: Vec<(f64, f64)> = Vec::with_capacity(
            8 + self.zonas.len() + self.zonas_polilinha.len() + self.protecoes.len(),
        );

        for par in base.windows(2) {
            let [a, b] = par else { continue };
            let (a, b) = (*a, *b);
            if b - a <= tol::COMPRIMENTO {
                continue;
            }
            let x_mid = 0.5 * (a + b);
            funcoes.clear();

            let rocha_ab = avaliar_rocha_no_subintervalo(rochas, a, b, x_mid);
            if let (Some(ta), Some(tb)) = (terreno.cota(a), terreno.cota(b)) {
                funcoes.push((ta, tb));
                if self.espessura_limpeza > 0.0 {
                    funcoes.push((ta - self.espessura_limpeza, tb - self.espessura_limpeza));
                }
                let (zl_a, zl_b) = avaliar_zl_par(ta, tb, rocha_ab, self.espessura_limpeza);
                funcoes.push((zl_a, zl_b));
                if let Some(tap) = &self.tapete
                    && x_mid >= tap.x_inicio
                    && x_mid <= tap.x_fim
                {
                    funcoes.push((zl_a + tap.espessura, zl_b + tap.espessura));
                }
            }
            if let Some(rab) = rocha_ab {
                funcoes.push(rab);
            }
            let topo_a = perfil_ext.cota(a);
            let topo_b = perfil_ext.cota(b);
            funcoes.push((topo_a, topo_b));

            for z in &self.zonas {
                if let Some(zab) = z.avaliar_no_subintervalo(cota_crista, a, b) {
                    funcoes.push(zab);
                }
            }
            for pts in polis_ord {
                if let Some(pab) = ZonaPolilinha::avaliar_no_subintervalo(pts, a, b) {
                    funcoes.push(pab);
                }
            }
            for (prot, linha) in self.protecoes.iter().zip(linhas_internas) {
                let lado_ok = match prot.lado {
                    LadoBarragem::Montante => x_mid < x_esq,
                    LadoBarragem::Jusante => x_mid > x_dir,
                };
                if lado_ok
                    && let (Some(za), Some(zb)) = (z_na_linha(linha, a), z_na_linha(linha, b))
                {
                    funcoes.push((za, zb));
                }
            }
            if let Some(tr) = trincheira
                && x_mid > tr.x_esq
                && x_mid < tr.x_dir
                && let Some(gab) = tr.avaliar_no_subintervalo(rochas, a, b, x_mid)
            {
                funcoes.push(gab);
            }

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

impl SecaoTipo for SecaoTipoBarragemAterro {
    type Saida = SecaoBarragemAterro;

    fn aplicar(
        &self,
        terreno: &PerfilTransversal,
        cota_referencia: f64,
    ) -> Result<SecaoBarragemAterro, ErroCivil> {
        self.montar(terreno, cota_referencia).map_err(|e| e.erro)
    }
}

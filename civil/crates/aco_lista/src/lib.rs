//! Leitura de armaduras em IFC (STEP), agrupamento por posição, numeração estável
//! (`N1..Nn`), posições avulsas, ajustes do projetista (`VAR.`), resumo por aço e bitola
//! com perda configurável e exportação CSV.
//!
//! `encosto`: encosto da barra no contorno, cobrimento, distribuição das barras e folga
//! do eixo ao contorno (Parte 3A1).
//! `conjunto`: conjunto modelado, registro dos conjuntos e composição com a lista (Parte 3A2).
//! `malha`: armadura de área, barras por direção e malha nas faces (Parte 4A).
//! `concreto`: contorno do concreto cortado por um plano, em `(u, v)` (Parte C1a); o leitor do
//! concreto do IFC (`ifc::concreto`, Parte C1b) entrega as peças que esse corte recebe.
//! Depende apenas de `civil_base`, `aco_catalogo` e da biblioteca padrão.
#![forbid(unsafe_code)]

pub mod chamadas;
pub mod concreto;
pub mod conjunto;
pub mod corte;
pub mod encosto;
mod ifc;
pub mod malha;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Write as _};
use std::fs;
use std::path::Path;

pub use aco_catalogo::{Aco, Bitola, ErroCatalogo, excede_comprimento_padrao, formato};
pub use chamadas::{
    Barra3D, ChamadaAgrupada, CotaExterna, DetalheDobrado, ElementoCorte, ErroChamada, PlanoCorte,
    TipoDobra, agrupar_chamadas, formatar_etiqueta_detalhe, formatar_texto_chamada,
    gerar_detalhe_dobrado,
};
pub use ifc::concreto::{LeituraConcreto, ler_ifc_concreto};
pub use ifc::ler_ifc_armaduras;

/// Perda padrão de aço (10% = 0,10).
pub const PERDA_PADRAO: f64 = 0.10;

/// Erros da lista de armaduras e do leitor IFC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErroLista {
    /// Falha ao ler o arquivo IFC do disco.
    LeituraArquivo(String),
    /// Arquivo IFC sem nenhuma entidade STEP reconhecida.
    IfcSemEntidades,
    /// Diâmetro no IFC não corresponde a nenhuma bitola do catálogo.
    Catalogo(ErroCatalogo),
    /// Comprimento unitário inválido no IFC ou na entrada.
    ComprimentoInvalido,
    /// Quantidade inválida (deve ser maior que zero).
    QuantidadeInvalida,
    /// Percentual ou fração de perda inválido (NaN, infinito ou negativo).
    PerdaInvalida,
    /// Posição solicitada não existe na lista.
    PosicaoNaoEncontrada(u32),
    /// Barra do IFC sem diâmetro nominal legível (id STEP da barra).
    BarraSemDiametro(u64),
}

impl From<ErroCatalogo> for ErroLista {
    fn from(erro: ErroCatalogo) -> Self {
        Self::Catalogo(erro)
    }
}

impl fmt::Display for ErroLista {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LeituraArquivo(msg) => write!(f, "não foi possível ler o IFC: {msg}"),
            Self::IfcSemEntidades => write!(f, "arquivo IFC sem entidades STEP válidas"),
            Self::Catalogo(e) => write!(f, "{e}"),
            Self::ComprimentoInvalido => {
                write!(f, "comprimento de barra inválido: deve ser maior que zero")
            }
            Self::QuantidadeInvalida => {
                write!(f, "quantidade de barras inválida: deve ser maior que zero")
            }
            Self::PerdaInvalida => {
                write!(
                    f,
                    "perda inválida: deve ser um número finito e não negativo"
                )
            }
            Self::PosicaoNaoEncontrada(pos) => {
                write!(f, "posição N{pos} não encontrada na lista")
            }
            Self::BarraSemDiametro(id) => write!(
                f,
                "barra #{id} sem diâmetro nominal no IFC (IFC4 guarda no tipo; ainda não suportado)"
            ),
        }
    }
}

impl std::error::Error for ErroLista {}

/// Normaliza o texto cru de um código de formato do IFC (ex.: `IFCLABEL('17')` vira `17`).
///
/// Tira espaços; desembrulha `IFCLABEL(...)`, `IFCTEXT(...)` e `IFCIDENTIFIER(...)`; tira as
/// aspas simples das pontas; decodifica `\X\hh` (byte ISO 8859-1 em hexadecimal) e `''` para
/// `'`. Texto não reconhecido volta apenas aparado.
#[must_use]
pub fn normalizar_formato(cru: &str) -> String {
    let aparado = cru.trim();
    let maiusculo = aparado.to_ascii_uppercase();
    let mut texto = aparado;
    for prefixo in ["IFCLABEL(", "IFCTEXT(", "IFCIDENTIFIER("] {
        if maiusculo.starts_with(prefixo)
            && aparado.ends_with(')')
            && let Some(interno) = aparado.get(prefixo.len()..aparado.len() - 1)
        {
            texto = interno.trim();
            break;
        }
    }
    let sem_aspas = texto
        .strip_prefix('\'')
        .and_then(|t| t.strip_suffix('\''))
        .unwrap_or(texto);
    decodificar_iso_8859_1(&sem_aspas.replace("''", "'"))
        .trim()
        .to_owned()
}

/// Troca cada `\X\hh` pelo byte ISO 8859-1 de mesmo valor hexadecimal.
fn decodificar_iso_8859_1(texto: &str) -> String {
    let caracteres: Vec<char> = texto.chars().collect();
    let mut saida = String::with_capacity(texto.len());
    let mut i: usize = 0;
    while let Some(&c) = caracteres.get(i) {
        if c == '\\'
            && caracteres.get(i + 1) == Some(&'X')
            && caracteres.get(i + 2) == Some(&'\\')
            && let Some(alto) = caracteres.get(i + 3).and_then(|h| h.to_digit(16))
            && let Some(baixo) = caracteres.get(i + 4).and_then(|h| h.to_digit(16))
            && let Ok(byte) = u8::try_from(alto * 16 + baixo)
        {
            saida.push(char::from(byte));
            i += 5;
            continue;
        }
        saida.push(c);
        i += 1;
    }
    saida
}

/// Uma posição consolidada na lista de ferros (`N1..Nn`).
#[derive(Debug, Clone, PartialEq)]
pub struct PosicaoLista {
    /// Número da posição (`1` corresponde a `N1`).
    pub pos: u32,
    /// Categoria do aço (`CA-50` ou `CA-60`).
    pub aco: Aco,
    /// Bitola adotada.
    pub bitola: Bitola,
    /// Quantidade de barras adotada.
    pub quantidade: u32,
    /// Comprimento unitário adotado, em centímetros inteiros.
    pub c_unt_cm: u32,
    /// Código de formato ISO CD 3766 (ou descrição de formato).
    pub formato: String,
    /// Parâmetros geométricos do formato em centímetros inteiros.
    pub parametros_cm: Vec<(char, i32)>,
    /// Indica se a posição foi inserida manualmente como avulsa (etapa 6.3).
    pub avulsa: bool,
    /// Indica se a posição sofreu ajuste manual do projetista (`VAR.`).
    pub ajustada: bool,
    /// Quantidade original do modelo antes do ajuste, quando alterada.
    pub quant_modelo: Option<u32>,
    /// Comprimento unitário original do modelo (cm) antes do ajuste, quando alterado.
    pub c_unt_modelo_cm: Option<u32>,
    /// Bitola original do modelo antes do ajuste, quando alterada.
    pub bitola_modelo: Option<Bitola>,
    /// Eixo 3D das barras da posição: uma polilinha por barra, em metros, nas coordenadas de mapa
    /// quando o IFC tem georreferência (`IfcMapConversion` / `ePSet_MapConversion`); senão nas
    /// coordenadas do IFC (mundo, depois da cadeia de placements e da unidade). Vazio = sem eixo
    /// legível.
    pub eixos: Vec<Vec<[f64; 3]>>,
    /// Tamanho (nº de barras) de cada conjunto do eixo, na ordem de `eixos`; a soma é `eixos.len()`.
    /// Vazio = divisão desconhecida (a posição inteira é um conjunto só).
    pub conjuntos: Vec<u32>,
}

impl PosicaoLista {
    /// Comprimento total da posição, em centímetros (`quantidade * c_unt_cm`).
    #[must_use]
    pub const fn c_tot_cm(&self) -> u64 {
        (self.quantidade as u64) * (self.c_unt_cm as u64)
    }

    /// Etiqueta da coluna `OBS.` (`"avulsa"`, `"VAR."`, `"avulsa, VAR."` ou `""`).
    #[must_use]
    pub fn observacao(&self) -> &'static str {
        match (self.avulsa, self.ajustada) {
            (true, true) => "avulsa, VAR.",
            (true, false) => "avulsa",
            (false, true) => "VAR.",
            (false, false) => "",
        }
    }
}

/// Dados para inclusão de uma posição avulsa (etapa 6.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NovaAvulsa {
    /// Categoria do aço.
    pub aco: Aco,
    /// Bitola da barra.
    pub bitola: Bitola,
    /// Quantidade de barras.
    pub quantidade: u32,
    /// Comprimento unitário em centímetros inteiros.
    pub c_unt_cm: u32,
    /// Código ou descrição do formato.
    pub formato: String,
    /// Parâmetros geométricos em centímetros inteiros.
    pub parametros_cm: Vec<(char, i32)>,
}

/// Ajustes manuais do projetista sobre uma posição existente (etapa 6.3).
///
/// Os campos `Some(...)` substituem o valor adotado mantendo o valor original do modelo
/// preservado nos campos `*_modelo` da [`PosicaoLista`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AjustePosicao {
    /// Nova quantidade adotada.
    pub quantidade: Option<u32>,
    /// Novo comprimento unitário adotado, em cm.
    pub c_unt_cm: Option<u32>,
    /// Nova bitola adotada.
    pub bitola: Option<Bitola>,
}

/// Linha do resumo de aço por categoria (`CA-50` / `CA-60`) e bitola.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LinhaResumo {
    /// Categoria do aço.
    pub aco: Aco,
    /// Bitola.
    pub bitola: Bitola,
    /// Comprimento total sem perda, em metros.
    pub comprimento_sem_perda_m: f64,
    /// Comprimento total com perda aplicada, em metros.
    pub comprimento_com_perda_m: f64,
    /// Massa total sem perda, em kg.
    pub massa_sem_perda_kg: f64,
    /// Massa total com perda aplicada, em kg.
    pub massa_com_perda_kg: f64,
}

/// Totais consolidados de uma categoria de aço (`CA-50` ou `CA-60`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TotalPorAco {
    /// Categoria do aço.
    pub aco: Aco,
    /// Comprimento total sem perda, em metros.
    pub comprimento_sem_perda_m: f64,
    /// Comprimento total com perda, em metros.
    pub comprimento_com_perda_m: f64,
    /// Massa total sem perda, em kg.
    pub massa_sem_perda_kg: f64,
    /// Massa total com perda, em kg.
    pub massa_com_perda_kg: f64,
}

/// Resumo completo da lista de armaduras.
#[derive(Debug, Clone, PartialEq)]
pub struct ResumoLista {
    /// Fração de perda aplicada (ex.: `0.10` para `10%`).
    pub perda_fracao: f64,
    /// Linhas agrupadas e ordenadas por `(aco, bitola)`.
    pub linhas: Vec<LinhaResumo>,
    /// Totais separados por categoria de aço (`CA-50` e `CA-60`).
    pub por_aco: Vec<TotalPorAco>,
    /// Número total de barras somando todas as posições.
    pub total_barras: u64,
    /// Comprimento total sem perda, em metros.
    pub total_sem_perda_m: f64,
    /// Comprimento total com perda, em metros.
    pub total_com_perda_m: f64,
    /// Massa total sem perda, em kg.
    pub total_sem_perda_kg: f64,
    /// Massa total com perda, em kg.
    pub total_com_perda_kg: f64,
}

/// Mensagens da mescla de reimportação ([`ListaDeFerros::mesclar_reimportacao`]): uma por
/// decisão que o projetista precisa conhecer (posição que sumiu, nova, fundida, ajuste `VAR.`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RelatorioMescla {
    /// Textos para o usuário, na ordem em que as decisões foram tomadas.
    pub mensagens: Vec<String>,
}

/// Chave de casamento de uma posição: aço, bitola, formato normalizado e comprimento.
type ChaveCasamento = (Aco, Bitola, String, u32);

/// Chave da posição antiga, usando o modelo (`*_modelo`) quando a posição foi ajustada.
fn chave_do_modelo(p: &PosicaoLista) -> ChaveCasamento {
    (
        p.aco,
        p.bitola_modelo.unwrap_or(p.bitola),
        normalizar_formato(&p.formato),
        p.c_unt_modelo_cm.unwrap_or(p.c_unt_cm),
    )
}

/// Chave da posição nova, lida do IFC (sem ajustes).
fn chave_da_nova(p: &PosicaoLista) -> ChaveCasamento {
    (p.aco, p.bitola, normalizar_formato(&p.formato), p.c_unt_cm)
}

/// Combina a antiga (casada) com a nova: mantém os valores adotados e atualiza os `*_modelo`
/// (regra M2/M3). Escreve em `mensagens` quando o modelo mudou sob um ajuste `VAR.`.
fn mesclar_par(
    antiga: &PosicaoLista,
    nova: &PosicaoLista,
    mensagens: &mut Vec<String>,
) -> PosicaoLista {
    let (quantidade, quant_modelo) = match antiga.quant_modelo {
        Some(modelo_antigo) => {
            if modelo_antigo != nova.quantidade {
                mensagens.push(format!(
                    "N{}: quantidade do modelo mudou de {modelo_antigo} para {}; mantida a adotada {} (VAR.)",
                    antiga.pos, nova.quantidade, antiga.quantidade
                ));
            }
            (antiga.quantidade, Some(nova.quantidade))
        }
        None => (nova.quantidade, None),
    };
    let (c_unt_cm, c_unt_modelo_cm) = match antiga.c_unt_modelo_cm {
        Some(modelo_antigo) => {
            if modelo_antigo != nova.c_unt_cm {
                mensagens.push(format!(
                    "N{}: comprimento do modelo mudou de {modelo_antigo} para {}; mantida a adotada {} (VAR.)",
                    antiga.pos, nova.c_unt_cm, antiga.c_unt_cm
                ));
            }
            (antiga.c_unt_cm, Some(nova.c_unt_cm))
        }
        None => (nova.c_unt_cm, None),
    };
    let (bitola, bitola_modelo) = match antiga.bitola_modelo {
        Some(modelo_antigo) => {
            if modelo_antigo != nova.bitola {
                mensagens.push(format!(
                    "N{}: bitola do modelo mudou de {} para {}; mantida a adotada {} (VAR.)",
                    antiga.pos,
                    modelo_antigo.texto_mm(),
                    nova.bitola.texto_mm(),
                    antiga.bitola.texto_mm()
                ));
            }
            (antiga.bitola, Some(nova.bitola))
        }
        None => (nova.bitola, None),
    };
    PosicaoLista {
        pos: antiga.pos,
        aco: antiga.aco,
        bitola,
        quantidade,
        c_unt_cm,
        formato: normalizar_formato(&nova.formato),
        parametros_cm: nova.parametros_cm.clone(),
        avulsa: false,
        ajustada: antiga.ajustada,
        quant_modelo,
        c_unt_modelo_cm,
        bitola_modelo,
        eixos: nova.eixos.clone(),
        conjuntos: nova.conjuntos.clone(),
    }
}

/// Lista consolidada de posições de armadura e seus avisos.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ListaDeFerros {
    /// Posições da lista, com numeração estável `N1..Nn`.
    pub posicoes: Vec<PosicaoLista>,
    /// Avisos gerados na leitura ou inclusão (ex.: bitola fora da NBR 7480, barra > 12 m).
    pub avisos: Vec<String>,
}

impl ListaDeFerros {
    /// Lê um arquivo IFC (STEP) do disco e consolida as posições de armadura.
    pub fn ler_arquivo(caminho: &Path) -> Result<Self, ErroLista> {
        let conteudo = fs::read_to_string(caminho)
            .map_err(|e| ErroLista::LeituraArquivo(format!("{}: {e}", caminho.display())))?;
        ler_ifc_armaduras(&conteudo)
    }

    /// Adiciona uma posição avulsa com numeração estável (`max_pos + 1`) e marcada como `avulsa`.
    pub fn adicionar_avulsa(&mut self, nova: NovaAvulsa) -> Result<u32, ErroLista> {
        self.adicionar_avulsa_com_piso(nova, 0)
    }

    /// Como [`ListaDeFerros::adicionar_avulsa`], mas o N novo é `max(maior N da lista, piso) + 1`.
    /// O `piso` vem do registro de conjuntos modelados (`maior_pos`), para que o N não repita.
    pub fn adicionar_avulsa_com_piso(
        &mut self,
        nova: NovaAvulsa,
        piso: u32,
    ) -> Result<u32, ErroLista> {
        if nova.quantidade == 0 {
            return Err(ErroLista::QuantidadeInvalida);
        }
        if nova.c_unt_cm == 0 {
            return Err(ErroLista::ComprimentoInvalido);
        }
        if !nova.bitola.dentro_nbr7480() {
            self.avisos.push(format!(
                "Bitola fora da NBR 7480 padrão: Ø{} mm",
                nova.bitola.texto_mm()
            ));
        }
        if excede_comprimento_padrao(nova.c_unt_cm) {
            self.avisos.push(format!(
                "Barra com comprimento > 12 m ({} cm)",
                nova.c_unt_cm
            ));
        }
        let prox = self
            .posicoes
            .iter()
            .map(|p| p.pos)
            .max()
            .unwrap_or(0)
            .max(piso)
            .saturating_add(1);
        self.posicoes.push(PosicaoLista {
            pos: prox,
            aco: nova.aco,
            bitola: nova.bitola,
            quantidade: nova.quantidade,
            c_unt_cm: nova.c_unt_cm,
            formato: nova.formato,
            parametros_cm: nova.parametros_cm,
            avulsa: true,
            ajustada: false,
            quant_modelo: None,
            c_unt_modelo_cm: None,
            bitola_modelo: None,
            eixos: Vec::new(),
            conjuntos: Vec::new(),
        });
        Ok(prox)
    }

    /// Remove a posição `pos`, preservando a numeração (e eventuais buracos) das demais.
    pub fn remover_posicao(&mut self, pos: u32) -> bool {
        let antes = self.posicoes.len();
        self.posicoes.retain(|p| p.pos != pos);
        self.posicoes.len() < antes
    }

    /// Renumera sequencialmente as posições atuais (`1..=len`), fechando eventuais buracos.
    pub fn renumerar(&mut self) {
        for (idx, p) in self.posicoes.iter_mut().enumerate() {
            p.pos = u32::try_from(idx + 1).unwrap_or(u32::MAX);
        }
    }

    /// Aplica ajustes manuais do projetista na posição `pos`, preservando os valores
    /// originais do modelo nos campos `*_modelo` e marcando `ajustada = true` (`VAR.`).
    pub fn ajustar_posicao(&mut self, pos: u32, ajuste: AjustePosicao) -> Result<(), ErroLista> {
        if let Some(q) = ajuste.quantidade
            && q == 0
        {
            return Err(ErroLista::QuantidadeInvalida);
        }
        if let Some(c) = ajuste.c_unt_cm
            && c == 0
        {
            return Err(ErroLista::ComprimentoInvalido);
        }
        let Some(p) = self.posicoes.iter_mut().find(|p| p.pos == pos) else {
            return Err(ErroLista::PosicaoNaoEncontrada(pos));
        };

        if let Some(q) = ajuste.quantidade
            && q != p.quantidade
        {
            if p.quant_modelo.is_none() {
                p.quant_modelo = Some(p.quantidade);
            }
            p.quantidade = q;
            p.ajustada = true;
        }
        if let Some(c) = ajuste.c_unt_cm
            && c != p.c_unt_cm
        {
            if p.c_unt_modelo_cm.is_none() {
                p.c_unt_modelo_cm = Some(p.c_unt_cm);
            }
            p.c_unt_cm = c;
            p.ajustada = true;
        }
        if let Some(b) = ajuste.bitola
            && b != p.bitola
        {
            if p.bitola_modelo.is_none() {
                p.bitola_modelo = Some(p.bitola);
            }
            p.bitola = b;
            p.ajustada = true;
        }
        Ok(())
    }

    /// Calcula o resumo consolidado por aço (`CA-50` e `CA-60`) e bitola com a perda informada
    /// (por exemplo `0.10` para 10%).
    pub fn resumo(&self, perda_fracao: f64) -> Result<ResumoLista, ErroLista> {
        if !perda_fracao.is_finite() || perda_fracao < 0.0 {
            return Err(ErroLista::PerdaInvalida);
        }

        let mut por_chave: BTreeMap<(Aco, Bitola), u64> = BTreeMap::new();
        let mut total_barras: u64 = 0;

        for p in &self.posicoes {
            total_barras = total_barras.saturating_add(u64::from(p.quantidade));
            let entry = por_chave.entry((p.aco, p.bitola)).or_insert(0);
            *entry = entry.saturating_add(p.c_tot_cm());
        }

        let mut linhas = Vec::with_capacity(por_chave.len());
        let mut total_sem_perda_m = 0.0;
        let mut total_com_perda_m = 0.0;
        let mut total_sem_perda_kg = 0.0;
        let mut total_com_perda_kg = 0.0;

        let mut acum_aco: BTreeMap<Aco, (f64, f64, f64, f64)> = BTreeMap::new();

        for ((aco, bitola), tot_cm) in por_chave {
            let sem_m = (tot_cm as f64) / 100.0;
            let com_m = sem_m * (1.0 + perda_fracao);
            let massa_lin = bitola.massa_nominal_kg_m();
            let sem_kg = sem_m * massa_lin;
            let com_kg = com_m * massa_lin;

            total_sem_perda_m += sem_m;
            total_com_perda_m += com_m;
            total_sem_perda_kg += sem_kg;
            total_com_perda_kg += com_kg;

            let aco_entry = acum_aco.entry(aco).or_insert((0.0, 0.0, 0.0, 0.0));
            aco_entry.0 += sem_m;
            aco_entry.1 += com_m;
            aco_entry.2 += sem_kg;
            aco_entry.3 += com_kg;

            linhas.push(LinhaResumo {
                aco,
                bitola,
                comprimento_sem_perda_m: sem_m,
                comprimento_com_perda_m: com_m,
                massa_sem_perda_kg: sem_kg,
                massa_com_perda_kg: com_kg,
            });
        }

        let por_aco = acum_aco
            .into_iter()
            .map(|(aco, (sm, cm, skg, ckg))| TotalPorAco {
                aco,
                comprimento_sem_perda_m: sm,
                comprimento_com_perda_m: cm,
                massa_sem_perda_kg: skg,
                massa_com_perda_kg: ckg,
            })
            .collect();

        Ok(ResumoLista {
            perda_fracao,
            linhas,
            por_aco,
            total_barras,
            total_sem_perda_m,
            total_com_perda_m,
            total_sem_perda_kg,
            total_com_perda_kg,
        })
    }

    /// Exporta a lista no formato CSV (`POS.;BIT.;QUANT.;C.UNT.;C.Tot.;OBS.` + `RESUMO`).
    pub fn exportar_csv(&self, perda_fracao: f64) -> Result<String, ErroLista> {
        let resumo = self.resumo(perda_fracao)?;
        let mut out = String::new();
        out.push_str("POS.;BIT.;QUANT.;C.UNT.;C.Tot.;OBS.\n");
        for p in &self.posicoes {
            let _ = writeln!(
                out,
                "{};{};{};{};{};{}",
                p.pos,
                p.bitola.texto_mm(),
                p.quantidade,
                p.c_unt_cm,
                p.c_tot_cm(),
                p.observacao()
            );
        }

        let perda_pct = (perda_fracao * 100.0).round() as u32;
        let _ = writeln!(out, "\nRESUMO +{perda_pct}%");
        out.push_str("Aço;Diâmetro (mm);Total(m);Peso(kg)\n");
        for l in &resumo.linhas {
            let _ = writeln!(
                out,
                "{};{};{};{}",
                l.aco,
                l.bitola.texto_mm(),
                format!("{:.2}", l.comprimento_com_perda_m).replace('.', ","),
                format!("{:.2}", l.massa_com_perda_kg).replace('.', ","),
            );
        }
        let _ = writeln!(
            out,
            ";;TOTAL;{}",
            format!("{:.2}", resumo.total_com_perda_kg).replace('.', ",")
        );
        Ok(out)
    }

    /// Mescla a lista nova (recém-lida do IFC) na lista antiga do desenho (`self`).
    ///
    /// Casamento por aço, bitola do modelo, formato normalizado e comprimento do modelo. Avulsas
    /// nunca casam e ficam iguais. A posição que casa mantém o N e os ajustes `VAR.`; a nova
    /// vai ao fim, com N acima do maior N da lista antiga; a que sumiu do modelo sai e é avisada.
    #[must_use]
    pub fn mesclar_reimportacao(&self, nova: ListaDeFerros) -> (ListaDeFerros, RelatorioMescla) {
        self.mesclar_reimportacao_com_piso(nova, 0)
    }

    /// Como [`ListaDeFerros::mesclar_reimportacao`], com piso para a numeração das posições novas:
    /// `maior_antigo = max(maior N de self, piso)`. Com `self` vazia e `piso > 0`, a nova é ordenada
    /// por N e renumerada em sequência a partir de `piso + 1`; com `piso == 0`, vale como antes.
    #[must_use]
    pub fn mesclar_reimportacao_com_piso(
        &self,
        nova: ListaDeFerros,
        piso: u32,
    ) -> (ListaDeFerros, RelatorioMescla) {
        let mut relatorio = RelatorioMescla::default();
        if self.posicoes.is_empty() {
            let mut nova = nova;
            nova.posicoes.sort_by_key(|p| p.pos);
            if piso > 0 {
                for (k, p) in nova.posicoes.iter_mut().enumerate() {
                    let deslocado = u32::try_from(k + 1).unwrap_or(u32::MAX);
                    p.pos = piso.saturating_add(deslocado);
                }
            }
            return (nova, relatorio);
        }

        let maior_antigo = self
            .posicoes
            .iter()
            .map(|p| p.pos)
            .max()
            .unwrap_or(0)
            .max(piso);
        let mut saida: Vec<PosicaoLista> =
            self.posicoes.iter().filter(|p| p.avulsa).cloned().collect();

        // Casamento: cada posição nova pega a primeira antiga não avulsa (menor N) com a mesma chave.
        let mut antigas: Vec<&PosicaoLista> = self.posicoes.iter().filter(|p| !p.avulsa).collect();
        antigas.sort_by_key(|p| p.pos);
        let mut tomadas: BTreeSet<usize> = BTreeSet::new();
        let mut par_de_nova: Vec<Option<usize>> = Vec::with_capacity(nova.posicoes.len());
        for n in &nova.posicoes {
            let chave = chave_da_nova(n);
            let achado = antigas.iter().enumerate().find_map(|(i, a)| {
                (!tomadas.contains(&i) && chave_do_modelo(a) == chave).then_some(i)
            });
            if let Some(i) = achado {
                tomadas.insert(i);
            }
            par_de_nova.push(achado);
        }

        // Antigas não avulsas sem par: fundidas (mesma chave de uma que casou) ou retiradas.
        for (i, a) in antigas.iter().enumerate() {
            if tomadas.contains(&i) {
                continue;
            }
            let chave = chave_do_modelo(a);
            let fundida_em = antigas.iter().enumerate().find_map(|(j, b)| {
                (tomadas.contains(&j) && chave_do_modelo(b) == chave).then_some(b.pos)
            });
            let tinha_var = if a.ajustada {
                " (tinha ajuste VAR.)"
            } else {
                ""
            };
            match fundida_em {
                Some(rep) => {
                    let perdido = if a.ajustada {
                        " (ajuste VAR. perdido)"
                    } else {
                        ""
                    };
                    relatorio.mensagens.push(format!(
                        "N{}: fundida em N{rep} (mesma bitola, formato e comprimento){perdido}",
                        a.pos
                    ));
                }
                None => relatorio.mensagens.push(format!(
                    "N{}: sumiu do modelo e foi retirada da lista{tinha_var}",
                    a.pos
                )),
            }
        }

        // Saída na ordem da lista nova: casadas mantêm o N; as novas recebem N acima de todos.
        let mut proximo = maior_antigo.saturating_add(1);
        for (k, n) in nova.posicoes.iter().enumerate() {
            match par_de_nova
                .get(k)
                .copied()
                .flatten()
                .and_then(|i| antigas.get(i))
            {
                Some(antiga) => saida.push(mesclar_par(antiga, n, &mut relatorio.mensagens)),
                None => {
                    let pos = proximo;
                    proximo = proximo.saturating_add(1);
                    relatorio.mensagens.push(format!(
                        "N{pos}: posição nova (Ø{} C={})",
                        n.bitola.texto_mm(),
                        n.c_unt_cm
                    ));
                    saida.push(PosicaoLista {
                        pos,
                        aco: n.aco,
                        bitola: n.bitola,
                        quantidade: n.quantidade,
                        c_unt_cm: n.c_unt_cm,
                        formato: normalizar_formato(&n.formato),
                        parametros_cm: n.parametros_cm.clone(),
                        avulsa: false,
                        ajustada: false,
                        quant_modelo: None,
                        c_unt_modelo_cm: None,
                        bitola_modelo: None,
                        eixos: n.eixos.clone(),
                        conjuntos: n.conjuntos.clone(),
                    });
                }
            }
        }

        saida.sort_by_key(|p| p.pos);
        let lista = ListaDeFerros {
            posicoes: saida,
            avisos: nova.avisos,
        };
        (lista, relatorio)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn lista_exemplo() -> ListaDeFerros {
        ListaDeFerros {
            posicoes: vec![
                PosicaoLista {
                    pos: 1,
                    aco: Aco::CA50,
                    bitola: Bitola::D10,
                    quantidade: 10,
                    c_unt_cm: 200,
                    formato: "00".to_owned(),
                    parametros_cm: vec![('A', 200)],
                    avulsa: false,
                    ajustada: false,
                    quant_modelo: None,
                    c_unt_modelo_cm: None,
                    bitola_modelo: None,
                    eixos: Vec::new(),
                    conjuntos: Vec::new(),
                },
                PosicaoLista {
                    pos: 2,
                    aco: Aco::CA60,
                    bitola: Bitola::D5,
                    quantidade: 20,
                    c_unt_cm: 100,
                    formato: "51".to_owned(),
                    parametros_cm: vec![('A', 20), ('B', 30)],
                    avulsa: false,
                    ajustada: false,
                    quant_modelo: None,
                    c_unt_modelo_cm: None,
                    bitola_modelo: None,
                    eixos: Vec::new(),
                    conjuntos: Vec::new(),
                },
            ],
            avisos: Vec::new(),
        }
    }

    #[test]
    fn posicao_avulsa_e_numeracao_estavel_com_buraco_e_renumerar() {
        let mut lista = lista_exemplo();
        let pos_avulsa = lista
            .adicionar_avulsa(NovaAvulsa {
                aco: Aco::CA50,
                bitola: Bitola::D12_5,
                quantidade: 4,
                c_unt_cm: 350,
                formato: "21".to_owned(),
                parametros_cm: vec![('A', 50), ('B', 250), ('C', 50)],
            })
            .expect("avulsa válida");
        assert_eq!(pos_avulsa, 3);
        assert!(lista.posicoes[2].avulsa);
        assert_eq!(lista.posicoes[2].observacao(), "avulsa");

        // Remove N2 preservando o buraco (N1 e N3 permanecem)
        assert!(lista.remover_posicao(2));
        assert!(!lista.remover_posicao(99));
        let nums: Vec<u32> = lista.posicoes.iter().map(|p| p.pos).collect();
        assert_eq!(nums, vec![1, 3]);

        // Nova avulsa após buraco pega max + 1 = 4
        let pos_4 = lista
            .adicionar_avulsa(NovaAvulsa {
                aco: Aco::CA50,
                bitola: Bitola::D8,
                quantidade: 2,
                c_unt_cm: 120,
                formato: "00".to_owned(),
                parametros_cm: vec![('A', 120)],
            })
            .expect("avulsa válida");
        assert_eq!(pos_4, 4);

        // Renumerar fecha os buracos para 1..=3
        lista.renumerar();
        let nums_renum: Vec<u32> = lista.posicoes.iter().map(|p| p.pos).collect();
        assert_eq!(nums_renum, vec![1, 2, 3]);
    }

    #[test]
    fn ajuste_manual_preserva_valor_do_modelo_e_marca_var() {
        let mut lista = lista_exemplo();
        lista
            .ajustar_posicao(
                1,
                AjustePosicao {
                    quantidade: Some(15),
                    c_unt_cm: Some(220),
                    bitola: Some(Bitola::D12_5),
                },
            )
            .expect("ajuste válido");

        let p = &lista.posicoes[0];
        assert!(p.ajustada);
        assert_eq!(p.observacao(), "VAR.");
        assert_eq!(p.quantidade, 15);
        assert_eq!(p.c_unt_cm, 220);
        assert_eq!(p.bitola, Bitola::D12_5);
        // Valores originais do modelo preservados!
        assert_eq!(p.quant_modelo, Some(10));
        assert_eq!(p.c_unt_modelo_cm, Some(200));
        assert_eq!(p.bitola_modelo, Some(Bitola::D10));

        // Segundo ajuste não sobrescreve o valor original do modelo
        lista
            .ajustar_posicao(
                1,
                AjustePosicao {
                    quantidade: Some(18),
                    c_unt_cm: None,
                    bitola: None,
                },
            )
            .expect("segundo ajuste válido");
        let p = &lista.posicoes[0];
        assert_eq!(p.quantidade, 18);
        assert_eq!(p.quant_modelo, Some(10));
    }

    #[test]
    fn resumo_separa_ca50_e_ca60_e_aplica_perda() {
        let lista = lista_exemplo();
        let r = lista.resumo(PERDA_PADRAO).expect("resumo válido");
        assert_eq!(r.por_aco.len(), 2);
        assert_eq!(r.por_aco[0].aco, Aco::CA50);
        assert_eq!(r.por_aco[1].aco, Aco::CA60);
        assert_eq!(r.total_barras, 30);
        // CA-50: 10*200cm = 20 m -> +10% = 22 m * 0.617 = 13.574 kg
        // CA-60: 20*100cm = 20 m -> +10% = 22 m * 0.154 = 3.388 kg
        assert!((r.total_sem_perda_m - 40.0).abs() <= 1e-9);
        assert!((r.total_com_perda_m - 44.0).abs() <= 1e-9);
        assert!((r.total_com_perda_kg - (13.574 + 3.388)).abs() <= 1e-6);

        let csv = lista.exportar_csv(PERDA_PADRAO).expect("csv válido");
        assert!(csv.contains("POS.;BIT.;QUANT.;C.UNT.;C.Tot.;OBS."));
        assert!(csv.contains("RESUMO +10%"));
        assert!(csv.contains("CA-50;10;22,00;13,57"));
        assert!(csv.contains("CA-60;5;22,00;3,39"));
    }

    #[test]
    fn leitor_ifc_respeita_unidade_centi_milli_e_metre() {
        let ifc_centi = "\
ISO-10303-21;
DATA;
#10=IFCSIUNIT(*,.LENGTHUNIT.,.CENTI.,.METRE.);
#20=IFCPRODUCTDEFINITIONSHAPE($,$,(#21));
#21=IFCSHAPEREPRESENTATION(#1,'Body','SweptSolid',(#22,#23));
#30=IFCREINFORCINGBAR('g',#1,'B1',$,'CA-50',#1,#20,$,$,1.25,$,500.0,$,$);
ENDSEC;
END-ISO-10303-21;
";
        let lista = ler_ifc_armaduras(ifc_centi).expect("ifc válido");
        assert_eq!(lista.posicoes.len(), 1);
        assert_eq!(lista.posicoes[0].quantidade, 2);
        assert_eq!(lista.posicoes[0].bitola, Bitola::D12_5);
        assert_eq!(lista.posicoes[0].c_unt_cm, 500);
    }

    /// Barra sintética para os testes do leitor IFC.
    struct BarraSint<'a> {
        id: u64,
        obj: &'a str,
        /// Texto cru do SteelGrade (argumento 8), já com aspas quando houver, ou `$`.
        steel: &'a str,
        diametro: &'a str,
        comprimento: &'a str,
        itens: usize,
        /// Valor cru do ShapeCode (ex.: `IFCLABEL('16')`); `None` = sem pset ISO CD 3766.
        forma: Option<&'a str>,
        cotas: &'a [(char, &'a str)],
    }

    /// Monta um IFC STEP mínimo: `unidades` (IFCSIUNIT ou vazio) e uma IFCREINFORCINGBAR por
    /// barra, com `itens` itens de representação e, se houver forma, o pset ISO CD 3766.
    fn ifc_sintetico(unidades: &str, barras: &[BarraSint<'_>]) -> String {
        let mut s = String::from("ISO-10303-21;\nDATA;\n");
        s.push_str(unidades);
        for b in barras {
            let base = b.id * 100;
            let itens: Vec<String> = (0..b.itens)
                .map(|i| format!("#{}", base + 10 + i as u64))
                .collect();
            s.push_str(&format!(
                "#{}=IFCREINFORCINGBAR('g',#1,'B',$,'{}',#1,#{},$,{},{},$,{},$,$);\n",
                b.id,
                b.obj,
                base + 1,
                b.steel,
                b.diametro,
                b.comprimento
            ));
            s.push_str(&format!(
                "#{}=IFCPRODUCTDEFINITIONSHAPE($,$,(#{}));\n",
                base + 1,
                base + 2
            ));
            s.push_str(&format!(
                "#{}=IFCSHAPEREPRESENTATION(#1,'Body','SweptSolid',({}));\n",
                base + 2,
                itens.join(",")
            ));
            if let Some(forma) = b.forma {
                let mut props = vec![format!("#{}", base + 20)];
                s.push_str(&format!(
                    "#{}=IFCPROPERTYSINGLEVALUE('ISOCD3766ShapeCode',$,{},$);\n",
                    base + 20,
                    forma
                ));
                for (k, (letra, valor)) in b.cotas.iter().enumerate() {
                    let id = base + 21 + k as u64;
                    props.push(format!("#{id}"));
                    s.push_str(&format!(
                        "#{id}=IFCPROPERTYSINGLEVALUE('ISOCD3766ShapeParameter_{letra}',$,IFCLENGTHMEASURE({valor}),$);\n"
                    ));
                }
                s.push_str(&format!(
                    "#{}=IFCPROPERTYSET('p',$,'Pset',$,({}));\n",
                    base + 3,
                    props.join(",")
                ));
                s.push_str(&format!(
                    "#{}=IFCRELDEFINESBYPROPERTIES('r',$,$,$,(#{}),#{});\n",
                    base + 4,
                    b.id,
                    base + 3
                ));
            }
        }
        s.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
        s
    }

    #[test]
    fn posicao_nao_parte_por_ruido() {
        let cotas_menor_id = [('A', "55.499999999998"), ('B', "78.28")];
        let cotas_outra = [('A', "55.500000000015"), ('B', "78.28")];
        let ifc = ifc_sintetico(
            "#10=IFCSIUNIT(*,.LENGTHUNIT.,.CENTI.,.METRE.);\n",
            &[
                BarraSint {
                    id: 2,
                    obj: "CA-50",
                    steel: "$",
                    diametro: "1.0",
                    comprimento: "185.",
                    itens: 21,
                    forma: Some("IFCLABEL('16')"),
                    cotas: &cotas_menor_id,
                },
                BarraSint {
                    id: 3,
                    obj: "CA-50",
                    steel: "$",
                    diametro: "1.0",
                    comprimento: "185.",
                    itens: 23,
                    forma: Some("IFCLABEL('16')"),
                    cotas: &cotas_outra,
                },
            ],
        );
        let lista = ler_ifc_armaduras(&ifc).expect("ifc válido");
        assert_eq!(lista.posicoes.len(), 1);
        let p = &lista.posicoes[0];
        assert_eq!(p.quantidade, 44);
        assert_eq!(p.bitola, Bitola::D10);
        assert_eq!(p.c_unt_cm, 185);
        assert_eq!(p.formato, "16");
        // A = cota da barra de menor id (55,499999999998 -> 55); B é a mesma nas duas.
        assert_eq!(p.parametros_cm, vec![('A', 55), ('B', 78)]);
    }

    #[test]
    fn expoente_sem_decimais_e_comprimento_com_ponto_final() {
        // Unidade metro (sem IFCSIUNIT): diâmetro 1.E-2 m = 1 cm -> Ø10; BarLength 5. m -> 500 cm.
        let ifc = ifc_sintetico(
            "",
            &[BarraSint {
                id: 5,
                obj: "CA-50",
                steel: "$",
                diametro: "1.E-2",
                comprimento: "5.",
                itens: 1,
                forma: None,
                cotas: &[],
            }],
        );
        let lista = ler_ifc_armaduras(&ifc).expect("ifc válido");
        assert_eq!(lista.posicoes[0].bitola, Bitola::D10);
        assert_eq!(lista.posicoes[0].c_unt_cm, 500);
    }

    /// IFC de uma barra (`#30`) com `itens` itens de representação (`None` = Representation `$`) e,
    /// se houver, o `Pset_TRSulArmadura` com `Quantidade` = `quantidade` (valor cru, ex.: `IFCINTEGER(8)`).
    fn ifc_barra_com_quantidade(itens: Option<usize>, quantidade: Option<&str>) -> String {
        let (rep, shape) = match itens {
            Some(n) => {
                let refs: Vec<String> = (0..n).map(|i| format!("#{}", 22 + i)).collect();
                (
                    "#20".to_owned(),
                    format!(
                        "#20=IFCPRODUCTDEFINITIONSHAPE($,$,(#21));\n\
                         #21=IFCSHAPEREPRESENTATION(#1,'Body','SweptSolid',({}));\n",
                        refs.join(",")
                    ),
                )
            }
            None => ("$".to_owned(), String::new()),
        };
        let mut s = format!(
            "ISO-10303-21;\nDATA;\n\
             #10=IFCSIUNIT(*,.LENGTHUNIT.,.CENTI.,.METRE.);\n\
             {shape}\
             #30=IFCREINFORCINGBAR('g',#1,'B1',$,'CA-50',#1,{rep},$,$,1.25,$,500.0,$,$);\n"
        );
        if let Some(valor) = quantidade {
            s.push_str(&format!(
                "#40=IFCPROPERTYSINGLEVALUE('Quantidade',$,{valor},$);\n\
                 #41=IFCPROPERTYSET('p',$,'Pset_TRSulArmadura',$,(#40));\n\
                 #42=IFCRELDEFINESBYPROPERTIES('r',$,$,$,(#30),#41);\n"
            ));
        }
        s.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
        s
    }

    #[test]
    fn quantidade_do_pset_vale_sem_representacao() {
        // Barra sem forma (Representation $) e Pset com Quantidade 8: a quantidade é 8.
        let ifc = ifc_barra_com_quantidade(None, Some("IFCINTEGER(8)"));
        let lista = ler_ifc_armaduras(&ifc).expect("ifc válido");
        assert_eq!(lista.posicoes.len(), 1);
        assert_eq!(lista.posicoes[0].quantidade, 8);
    }

    #[test]
    fn sem_pset_a_quantidade_e_a_contagem_dos_itens() {
        // Sem o Pset, três itens de representação dão três barras.
        let ifc = ifc_barra_com_quantidade(Some(3), None);
        let lista = ler_ifc_armaduras(&ifc).expect("ifc válido");
        assert_eq!(lista.posicoes[0].quantidade, 3);
    }

    #[test]
    fn pset_manda_sobre_a_contagem_dos_itens() {
        // Três itens, mas Quantidade 5 no Pset: o Pset manda.
        let ifc = ifc_barra_com_quantidade(Some(3), Some("IFCINTEGER(5)"));
        let lista = ler_ifc_armaduras(&ifc).expect("ifc válido");
        assert_eq!(lista.posicoes[0].quantidade, 5);
    }

    #[test]
    fn quantidade_zero_no_pset_e_ignorada() {
        // IFCINTEGER(0) não vale: fica a contagem de dois itens.
        let ifc = ifc_barra_com_quantidade(Some(2), Some("IFCINTEGER(0)"));
        let lista = ler_ifc_armaduras(&ifc).expect("ifc válido");
        assert_eq!(lista.posicoes[0].quantidade, 2);
    }

    #[test]
    fn quantidade_do_pset_certo_mesmo_em_segundo_pset() {
        // Barra ligada a dois Psets, o Pset_TRSulArmadura em segundo. A ordem dos Psets da barra vem
        // de um HashMap (muda a cada leitura), então repete a leitura: em qualquer ordem a quantidade é 7.
        let ifc = "ISO-10303-21;\nDATA;\n\
            #10=IFCSIUNIT(*,.LENGTHUNIT.,.CENTI.,.METRE.);\n\
            #30=IFCREINFORCINGBAR('g',#1,'B1',$,'CA-50',#1,$,$,$,1.25,$,500.0,$,$);\n\
            #40=IFCPROPERTYSINGLEVALUE('Outra',$,IFCINTEGER(3),$);\n\
            #41=IFCPROPERTYSET('o',$,'Pset_Outro',$,(#40));\n\
            #43=IFCPROPERTYSINGLEVALUE('Quantidade',$,IFCINTEGER(7),$);\n\
            #44=IFCPROPERTYSET('p',$,'Pset_TRSulArmadura',$,(#43));\n\
            #42=IFCRELDEFINESBYPROPERTIES('r',$,$,$,(#30),#41);\n\
            #45=IFCRELDEFINESBYPROPERTIES('s',$,$,$,(#30),#44);\n\
            ENDSEC;\nEND-ISO-10303-21;\n";
        for _ in 0..16 {
            let lista = ler_ifc_armaduras(ifc).expect("ifc válido");
            assert_eq!(lista.posicoes.len(), 1);
            assert_eq!(lista.posicoes[0].quantidade, 7);
        }
    }

    #[test]
    fn sem_diametro_no_ifc_e_erro_com_id_da_barra() {
        let ifc = ifc_sintetico(
            "",
            &[BarraSint {
                id: 30,
                obj: "CA-50",
                steel: "$",
                diametro: "$",
                comprimento: "500.",
                itens: 1,
                forma: None,
                cotas: &[],
            }],
        );
        assert_eq!(
            ler_ifc_armaduras(&ifc),
            Err(ErroLista::BarraSemDiametro(30))
        );
    }

    #[test]
    fn aco_do_leitor_usa_steelgrade_antes_do_objecttype() {
        let caso = |obj: &str, steel: &str| {
            let ifc = ifc_sintetico(
                "#10=IFCSIUNIT(*,.LENGTHUNIT.,.CENTI.,.METRE.);\n",
                &[BarraSint {
                    id: 7,
                    obj,
                    steel,
                    diametro: "1.0",
                    comprimento: "100.",
                    itens: 1,
                    forma: None,
                    cotas: &[],
                }],
            );
            ler_ifc_armaduras(&ifc).expect("ifc válido").posicoes[0].aco
        };
        assert_eq!(caso("Vergalhao:16 CA-50 (L=600)", "$"), Aco::CA50);
        assert_eq!(caso("Fio CA60", "$"), Aco::CA60);
        assert_eq!(caso("CA-50", "'CA-60'"), Aco::CA60);
    }

    #[test]
    fn formato_normalizado_e_letras_em_maiuscula_no_leitor() {
        // ShapeCode IFCLABEL('17') (Revit) e cotas com letras minúsculas.
        let cotas = [('a', "50."), ('b', "100.")];
        let ifc = ifc_sintetico(
            "#10=IFCSIUNIT(*,.LENGTHUNIT.,.CENTI.,.METRE.);\n",
            &[BarraSint {
                id: 4,
                obj: "CA-50",
                steel: "$",
                diametro: "1.0",
                comprimento: "150.",
                itens: 1,
                forma: Some("IFCLABEL('17')"),
                cotas: &cotas,
            }],
        );
        let lista = ler_ifc_armaduras(&ifc).expect("ifc válido");
        assert_eq!(lista.posicoes[0].formato, "17");
        assert_eq!(lista.posicoes[0].parametros_cm, vec![('A', 50), ('B', 100)]);
    }

    #[test]
    fn aviso_para_barra_maior_que_12_m() {
        let ifc = ifc_sintetico(
            "#10=IFCSIUNIT(*,.LENGTHUNIT.,.CENTI.,.METRE.);\n",
            &[BarraSint {
                id: 9,
                obj: "CA-50",
                steel: "$",
                diametro: "1.0",
                comprimento: "1250.",
                itens: 1,
                forma: None,
                cotas: &[],
            }],
        );
        let lista = ler_ifc_armaduras(&ifc).expect("ifc válido");
        assert!(
            lista.avisos.iter().any(|a| a.contains("> 12 m")),
            "avisos: {:?}",
            lista.avisos
        );
    }

    #[test]
    fn leitor_ifc_milli_e_metre() {
        let milli = "#10=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);\n";
        let ifc_milli = ifc_sintetico(
            milli,
            &[BarraSint {
                id: 11,
                obj: "CA-50",
                steel: "$",
                diametro: "12.5",
                comprimento: "5000.",
                itens: 1,
                forma: None,
                cotas: &[],
            }],
        );
        let lm = ler_ifc_armaduras(&ifc_milli).expect("ifc milímetro válido");
        assert_eq!(lm.posicoes[0].bitola, Bitola::D12_5);
        assert_eq!(lm.posicoes[0].c_unt_cm, 500);

        // Sem IFCSIUNIT: metro (padrão).
        let ifc_metro = ifc_sintetico(
            "",
            &[BarraSint {
                id: 12,
                obj: "CA-50",
                steel: "$",
                diametro: "0.0125",
                comprimento: "5.",
                itens: 1,
                forma: None,
                cotas: &[],
            }],
        );
        let lmt = ler_ifc_armaduras(&ifc_metro).expect("ifc metro válido");
        assert_eq!(lmt.posicoes[0].bitola, Bitola::D12_5);
        assert_eq!(lmt.posicoes[0].c_unt_cm, 500);
    }

    #[test]
    fn normalizar_formato_desembrulha_e_decodifica() {
        assert_eq!(
            normalizar_formato("IFCLABEL('Formato do vergalh\\X\\E3o 3')"),
            "Formato do vergalhão 3"
        );
        assert_eq!(normalizar_formato("IFCLABEL('17')"), "17");
        assert_eq!(normalizar_formato("  IFCLABEL('17')  "), "17");
        assert_eq!(normalizar_formato("'21'"), "21");
        assert_eq!(normalizar_formato(" 51 "), "51");
        assert_eq!(normalizar_formato("IFCTEXT('it''s')"), "it's");
        assert_eq!(normalizar_formato("IFCIDENTIFIER('u')"), "u");
        assert_eq!(
            normalizar_formato("Formato do vergalhão 3"),
            "Formato do vergalhão 3"
        );
    }

    #[test]
    fn resumo_usa_a_perda_informada() {
        // lista_exemplo: CA-50 20 m e CA-60 20 m sem perda. Com 5%: 21 m de cada.
        let r = lista_exemplo().resumo(0.05).expect("resumo válido");
        assert!(
            (r.total_com_perda_m - 42.0).abs() <= 1e-9,
            "{}",
            r.total_com_perda_m
        );
        let esperado_kg = 21.0 * 0.617 + 21.0 * 0.154;
        assert!(
            (r.total_com_perda_kg - esperado_kg).abs() <= 1e-6,
            "{}",
            r.total_com_perda_kg
        );
    }

    #[test]
    fn avulsa_com_quantidade_ou_comprimento_zero_e_erro() {
        let mut lista = lista_exemplo();
        let base = NovaAvulsa {
            aco: Aco::CA50,
            bitola: Bitola::D8,
            quantidade: 2,
            c_unt_cm: 120,
            formato: "00".to_owned(),
            parametros_cm: vec![('A', 120)],
        };
        let sem_comprimento = NovaAvulsa {
            c_unt_cm: 0,
            ..base.clone()
        };
        assert_eq!(
            lista.adicionar_avulsa(sem_comprimento),
            Err(ErroLista::ComprimentoInvalido)
        );
        let sem_quantidade = NovaAvulsa {
            quantidade: 0,
            ..base
        };
        assert_eq!(
            lista.adicionar_avulsa(sem_quantidade),
            Err(ErroLista::QuantidadeInvalida)
        );
    }

    #[test]
    fn avulsa_ajustada_tem_observacao_combinada() {
        let mut lista = lista_exemplo();
        let pos = lista
            .adicionar_avulsa(NovaAvulsa {
                aco: Aco::CA50,
                bitola: Bitola::D8,
                quantidade: 2,
                c_unt_cm: 120,
                formato: "00".to_owned(),
                parametros_cm: vec![('A', 120)],
            })
            .expect("avulsa válida");
        lista
            .ajustar_posicao(
                pos,
                AjustePosicao {
                    quantidade: Some(3),
                    ..AjustePosicao::default()
                },
            )
            .expect("ajuste válido");
        assert_eq!(lista.posicoes[2].observacao(), "avulsa, VAR.");
    }

    #[test]
    fn gabarito_sfq_cm_super_ifc() {
        let Ok(caminho_str) = std::env::var("TR_GABARITO_SFQ_IFC") else {
            return;
        };
        let caminho = Path::new(&caminho_str);
        if !caminho.exists() {
            return;
        }
        let lista = ListaDeFerros::ler_arquivo(caminho).expect("leitura do gabarito IFC");
        let resumo = lista.resumo(0.0).expect("resumo sem perda");
        assert_eq!(lista.posicoes.len(), 67);
        assert_eq!(resumo.total_barras, 7694);
        assert!(
            (resumo.total_sem_perda_m - 31659.34).abs() <= 0.1,
            "comprimento total = {:.2} m",
            resumo.total_sem_perda_m
        );
        let total_t = resumo.total_sem_perda_kg / 1000.0;
        assert!(
            (total_t - 41.59).abs() <= 0.05,
            "massa total = {total_t:.4} t"
        );

        let por_bitola = |b: Bitola| -> f64 {
            resumo
                .linhas
                .iter()
                .filter(|l| l.bitola == b)
                .map(|l| l.comprimento_sem_perda_m)
                .sum()
        };
        assert!((por_bitola(Bitola::D8) - 702.24).abs() <= 0.05);
        assert!((por_bitola(Bitola::D10) - 7273.15).abs() <= 0.05);
        assert!((por_bitola(Bitola::D12_5) - 11254.98).abs() <= 0.05);
        assert!((por_bitola(Bitola::D16) - 5250.00).abs() <= 0.05);
        assert!((por_bitola(Bitola::D20) - 7178.97).abs() <= 0.05);

        // Ø10 C=185 forma "16": cotas 55,4999 e 55,5000 no IFC viram uma posição só (quantidade 90).
        let d10_185: Vec<&PosicaoLista> = lista
            .posicoes
            .iter()
            .filter(|p| p.bitola == Bitola::D10 && p.c_unt_cm == 185 && p.formato == "16")
            .collect();
        assert_eq!(d10_185.len(), 1, "Ø10 C=185 forma 16 deve ser uma posição");
        assert_eq!(d10_185[0].quantidade, 90);
        // A = 56: cota bruta 55,500000000015454 da barra de menor id (arredonda para cima).
        let a_d10_185 = d10_185[0]
            .parametros_cm
            .iter()
            .find(|(l, _)| *l == 'A')
            .map(|(_, v)| *v);
        assert_eq!(a_d10_185, Some(56));

        // N96: Ø12,5 C=500 forma "16" -> U com cotas do IFC.
        let n96: Vec<&PosicaoLista> = lista
            .posicoes
            .iter()
            .filter(|p| p.bitola == Bitola::D12_5 && p.c_unt_cm == 500 && p.formato == "16")
            .collect();
        assert_eq!(n96.len(), 1, "N96 deve ser uma posição");
        assert_eq!(n96[0].quantidade, 237);
        match TipoDobra::de_posicao(n96[0]) {
            Some(TipoDobra::U { a_cm, b_cm, c_cm }) => {
                assert_eq!(a_cm, 56, "N96 a medido");
                assert!((394..=395).contains(&b_cm), "N96 b = {b_cm}");
                assert_eq!(b_cm, 394, "N96 b medido");
                assert_eq!(c_cm, 56, "N96 c = {c_cm}");
            }
            outro => panic!("N96 deveria ser U, veio {outro:?}"),
        }

        // Tipos de dobra da lista inteira: Reta 16, L 22, U 18, sem detalhe 11.
        let (mut reta, mut em_l, mut em_u, mut estribo, mut nenhum) = (0, 0, 0, 0, 0);
        for p in &lista.posicoes {
            match TipoDobra::de_posicao(p) {
                Some(TipoDobra::Reta { .. }) => reta += 1,
                Some(TipoDobra::L { .. }) => em_l += 1,
                Some(TipoDobra::U { .. }) => em_u += 1,
                Some(TipoDobra::EstriboFechado { .. }) => estribo += 1,
                None => nenhum += 1,
            }
        }
        assert_eq!((reta, em_l, em_u, nenhum), (16, 22, 18, 11));
        assert_eq!(estribo, 0);
    }

    fn p_mescla(
        pos: u32,
        bitola: Bitola,
        c_unt_cm: u32,
        formato: &str,
        quantidade: u32,
        params: &[(char, i32)],
    ) -> PosicaoLista {
        PosicaoLista {
            pos,
            aco: Aco::CA50,
            bitola,
            quantidade,
            c_unt_cm,
            formato: formato.to_owned(),
            parametros_cm: params.to_vec(),
            avulsa: false,
            ajustada: false,
            quant_modelo: None,
            c_unt_modelo_cm: None,
            bitola_modelo: None,
            eixos: Vec::new(),
            conjuntos: Vec::new(),
        }
    }

    fn nova_de(posicoes: Vec<PosicaoLista>) -> ListaDeFerros {
        ListaDeFerros {
            posicoes,
            avisos: Vec::new(),
        }
    }

    /// Antiga da tabela do briefing: N1, N2 (U com cotas), N3 ajustada (VAR. quantidade) e N5 avulsa.
    fn lista_antiga_base() -> ListaDeFerros {
        let n3 = PosicaoLista {
            ajustada: true,
            quant_modelo: Some(46),
            ..p_mescla(3, Bitola::D10, 185, "16", 40, &[('A', 56), ('B', 78)])
        };
        let n5 = PosicaoLista {
            avulsa: true,
            ..p_mescla(5, Bitola::D8, 120, "00", 4, &[('A', 120)])
        };
        nova_de(vec![
            p_mescla(1, Bitola::D10, 200, "00", 10, &[('A', 200)]),
            p_mescla(2, Bitola::D12_5, 500, "16", 237, &[('A', 56), ('B', 394)]),
            n3,
            n5,
        ])
    }

    /// Nova da tabela do briefing: N1', N2' e N3' (mesmas chaves, quantidades novas).
    fn nova_base() -> ListaDeFerros {
        nova_de(vec![
            p_mescla(1, Bitola::D10, 200, "00", 12, &[('A', 200)]),
            p_mescla(2, Bitola::D12_5, 500, "16", 240, &[('A', 56), ('B', 394)]),
            p_mescla(3, Bitola::D10, 185, "16", 50, &[('A', 56), ('B', 78)]),
        ])
    }

    fn numeros(lista: &ListaDeFerros) -> Vec<u32> {
        lista.posicoes.iter().map(|p| p.pos).collect()
    }

    #[test]
    fn mescla_casa_e_mantem_n() {
        let (m, rel) = lista_antiga_base().mesclar_reimportacao(nova_base());
        assert_eq!(numeros(&m), vec![1, 2, 3, 5]);
        assert_eq!(m.posicoes[0].quantidade, 12);
        assert_eq!(m.posicoes[0].quant_modelo, None);
        assert_eq!(m.posicoes[0].c_unt_modelo_cm, None);
        assert_eq!(m.posicoes[0].bitola_modelo, None);
        assert!(!m.posicoes[0].ajustada);
        assert_eq!(m.posicoes[1].quantidade, 240);
        assert_eq!(m.posicoes[1].c_unt_modelo_cm, None);
        assert_eq!(m.posicoes[1].bitola_modelo, None);
        let n3 = &m.posicoes[2];
        assert_eq!(n3.quantidade, 40);
        assert_eq!(n3.quant_modelo, Some(50));
        assert!(n3.ajustada);
        assert_eq!(
            rel.mensagens,
            vec!["N3: quantidade do modelo mudou de 46 para 50; mantida a adotada 40 (VAR.)"]
        );
        assert!(m.posicoes[3].avulsa);
        assert_eq!(m.posicoes[3].quantidade, 4);
        assert_eq!(m.posicoes.len(), 4);
    }

    #[test]
    fn mescla_nova_vai_ao_fim() {
        let mut nova = nova_base();
        nova.posicoes
            .push(p_mescla(4, Bitola::D16, 400, "01", 380, &[('A', 400)]));
        let (m, rel) = lista_antiga_base().mesclar_reimportacao(nova);
        assert_eq!(numeros(&m), vec![1, 2, 3, 5, 6]);
        assert_eq!(m.posicoes[4].quantidade, 380);
        assert!(!m.posicoes[4].avulsa);
        assert!(
            rel.mensagens
                .contains(&"N6: posição nova (Ø16 C=400)".to_owned()),
            "{:?}",
            rel.mensagens
        );
    }

    #[test]
    fn mescla_sumiu() {
        let nova = nova_de(vec![
            p_mescla(1, Bitola::D10, 200, "00", 12, &[('A', 200)]),
            p_mescla(3, Bitola::D10, 185, "16", 50, &[('A', 56), ('B', 78)]),
        ]);
        let (m, rel) = lista_antiga_base().mesclar_reimportacao(nova);
        assert_eq!(numeros(&m), vec![1, 3, 5]);
        assert_eq!(
            rel.mensagens,
            vec![
                "N2: sumiu do modelo e foi retirada da lista",
                "N3: quantidade do modelo mudou de 46 para 50; mantida a adotada 40 (VAR.)",
            ]
        );
    }

    #[test]
    fn mescla_sumiu_ajustada_avisa_que_tinha_var() {
        let mut antiga = lista_antiga_base();
        antiga.posicoes[1].ajustada = true;
        antiga.posicoes[1].c_unt_modelo_cm = Some(500);
        antiga.posicoes[1].c_unt_cm = 510;
        let nova = nova_de(vec![p_mescla(1, Bitola::D10, 200, "00", 12, &[('A', 200)])]);
        let (m, rel) = antiga.mesclar_reimportacao(nova);
        assert!(!numeros(&m).contains(&2));
        assert_eq!(
            rel.mensagens,
            vec![
                "N2: sumiu do modelo e foi retirada da lista (tinha ajuste VAR.)",
                "N3: sumiu do modelo e foi retirada da lista (tinha ajuste VAR.)",
            ]
        );
    }

    #[test]
    fn mescla_formato_antigo() {
        let mut antiga = lista_antiga_base();
        antiga.posicoes[1].formato = "IFCLABEL('16')".to_owned();
        let (m, rel) = antiga.mesclar_reimportacao(nova_base());
        assert_eq!(numeros(&m), vec![1, 2, 3, 5]);
        assert_eq!(m.posicoes[1].formato, "16");
        assert_eq!(m.posicoes[1].quantidade, 240);
        assert_eq!(
            rel.mensagens,
            vec!["N3: quantidade do modelo mudou de 46 para 50; mantida a adotada 40 (VAR.)"]
        );
    }

    #[test]
    fn mescla_fundida() {
        let antiga = nova_de(vec![
            p_mescla(3, Bitola::D10, 185, "16", 46, &[('A', 56), ('B', 78)]),
            p_mescla(4, Bitola::D10, 185, "16", 44, &[('A', 56), ('B', 78)]),
        ]);
        let nova = nova_de(vec![p_mescla(
            3,
            Bitola::D10,
            185,
            "16",
            90,
            &[('A', 56), ('B', 78)],
        )]);
        let (m, rel) = antiga.mesclar_reimportacao(nova);
        assert_eq!(numeros(&m), vec![3]);
        assert_eq!(m.posicoes[0].quantidade, 90);
        assert_eq!(
            rel.mensagens,
            vec!["N4: fundida em N3 (mesma bitola, formato e comprimento)"]
        );
    }

    #[test]
    fn mescla_fundida_de_ajustada_diz_que_var_foi_perdido() {
        let mut antiga = nova_de(vec![
            p_mescla(3, Bitola::D10, 185, "16", 46, &[('A', 56), ('B', 78)]),
            p_mescla(4, Bitola::D10, 185, "16", 44, &[('A', 56), ('B', 78)]),
        ]);
        antiga.posicoes[1].ajustada = true;
        antiga.posicoes[1].quant_modelo = Some(44);
        let nova = nova_de(vec![p_mescla(
            3,
            Bitola::D10,
            185,
            "16",
            90,
            &[('A', 56), ('B', 78)],
        )]);
        let (_, rel) = antiga.mesclar_reimportacao(nova);
        assert_eq!(
            rel.mensagens,
            vec!["N4: fundida em N3 (mesma bitola, formato e comprimento) (ajuste VAR. perdido)"]
        );
    }

    #[test]
    fn mescla_bitola_ajustada() {
        let antiga = nova_de(vec![PosicaoLista {
            ajustada: true,
            bitola: Bitola::D10,
            bitola_modelo: Some(Bitola::D12_5),
            eixos: Vec::new(),
            conjuntos: Vec::new(),
            ..p_mescla(7, Bitola::D10, 300, "17", 20, &[('A', 50), ('B', 100)])
        }]);
        let nova = nova_de(vec![p_mescla(
            7,
            Bitola::D12_5,
            300,
            "17",
            20,
            &[('A', 50), ('B', 100)],
        )]);
        let (m, rel) = antiga.mesclar_reimportacao(nova);
        assert_eq!(numeros(&m), vec![7]);
        let p = &m.posicoes[0];
        assert_eq!(p.bitola, Bitola::D10);
        assert_eq!(p.bitola_modelo, Some(Bitola::D12_5));
        assert!(p.ajustada);
        assert_eq!(p.observacao(), "VAR.");
        assert!(rel.mensagens.is_empty(), "{:?}", rel.mensagens);
    }

    #[test]
    fn mescla_var_de_comprimento_e_bitola_mantem_adotados() {
        // Com a chave do briefing, a posição só casa se a nova tiver o valor do modelo (185 e Ø10).
        let antiga = nova_de(vec![PosicaoLista {
            ajustada: true,
            c_unt_cm: 190,
            c_unt_modelo_cm: Some(185),
            bitola: Bitola::D8,
            bitola_modelo: Some(Bitola::D10),
            eixos: Vec::new(),
            conjuntos: Vec::new(),
            ..p_mescla(3, Bitola::D8, 190, "16", 40, &[('A', 56), ('B', 78)])
        }]);
        let nova = nova_de(vec![p_mescla(
            3,
            Bitola::D10,
            185,
            "16",
            40,
            &[('A', 56), ('B', 78)],
        )]);
        let (m, rel) = antiga.mesclar_reimportacao(nova);
        let p = &m.posicoes[0];
        assert_eq!(p.c_unt_cm, 190);
        assert_eq!(p.c_unt_modelo_cm, Some(185));
        assert_eq!(p.bitola, Bitola::D8);
        assert_eq!(p.bitola_modelo, Some(Bitola::D10));
        assert!(rel.mensagens.is_empty(), "{:?}", rel.mensagens);
    }

    #[test]
    fn mescla_lista_vazia() {
        let nova = nova_base();
        let (m, rel) = ListaDeFerros::default().mesclar_reimportacao(nova.clone());
        assert_eq!(m, nova);
        assert!(rel.mensagens.is_empty());
    }

    #[test]
    fn mescla_ordem_e_avisos() {
        let mut antiga = lista_antiga_base();
        antiga.avisos = vec!["aviso antigo".to_owned()];
        let mut nova = nova_base();
        nova.avisos = vec!["aviso novo".to_owned()];
        let (m, _) = antiga.mesclar_reimportacao(nova);
        assert_eq!(numeros(&m), vec![1, 2, 3, 5]);
        assert_eq!(m.avisos, vec!["aviso novo".to_owned()]);
    }

    #[test]
    fn mescla_n_retirado_nao_e_reaproveitado() {
        // Antiga N1..N3; N3 some. A nova recebe N4, não N3.
        let antiga = nova_de(vec![
            p_mescla(1, Bitola::D10, 200, "00", 10, &[('A', 200)]),
            p_mescla(2, Bitola::D12_5, 500, "00", 5, &[('A', 500)]),
            p_mescla(3, Bitola::D8, 100, "00", 7, &[('A', 100)]),
        ]);
        let nova = nova_de(vec![
            p_mescla(1, Bitola::D10, 200, "00", 12, &[('A', 200)]),
            p_mescla(9, Bitola::D16, 400, "01", 380, &[('A', 400)]),
        ]);
        let (m, rel) = antiga.mesclar_reimportacao(nova);
        assert_eq!(numeros(&m), vec![1, 4]);
        assert!(
            rel.mensagens
                .contains(&"N4: posição nova (Ø16 C=400)".to_owned()),
            "{:?}",
            rel.mensagens
        );
    }

    #[test]
    fn mescla_avulsa_nunca_casa() {
        let antiga = nova_de(vec![PosicaoLista {
            avulsa: true,
            ..p_mescla(2, Bitola::D10, 200, "00", 3, &[('A', 200)])
        }]);
        let nova = nova_de(vec![p_mescla(1, Bitola::D10, 200, "00", 12, &[('A', 200)])]);
        let (m, rel) = antiga.mesclar_reimportacao(nova);
        assert_eq!(numeros(&m), vec![2, 3]);
        assert!(m.posicoes[0].avulsa);
        assert_eq!(m.posicoes[0].quantidade, 3);
        assert_eq!(m.posicoes[1].quantidade, 12);
        assert_eq!(rel.mensagens, vec!["N3: posição nova (Ø10 C=200)"]);
    }

    #[test]
    fn mescla_eixo_vem_sempre_da_lista_nova() {
        let eixo_velho = vec![vec![[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]];
        let eixo_novo = vec![vec![[7.0, 8.0, 9.0], [10.0, 11.0, 12.0]]];
        let eixo_nova_pos = vec![vec![[0.5, 0.5, 0.5], [0.6, 0.6, 0.6]]];
        let mut casada_antiga = p_mescla(1, Bitola::D10, 200, "00", 3, &[('A', 200)]);
        casada_antiga.eixos = eixo_velho;
        let avulsa = PosicaoLista {
            avulsa: true,
            ..p_mescla(2, Bitola::D12_5, 100, "00", 1, &[])
        };
        let antiga = nova_de(vec![casada_antiga, avulsa]);
        let mut casada_nova = p_mescla(1, Bitola::D10, 200, "00", 12, &[('A', 200)]);
        casada_nova.eixos = eixo_novo.clone();
        let mut sem_par = p_mescla(2, Bitola::D16, 50, "00", 2, &[]);
        sem_par.eixos = eixo_nova_pos.clone();
        let nova = nova_de(vec![casada_nova, sem_par]);
        let (m, _) = antiga.mesclar_reimportacao(nova);
        assert_eq!(numeros(&m), vec![1, 2, 3]);
        assert_eq!(m.posicoes[0].eixos, eixo_novo, "casada leva o eixo novo");
        assert!(m.posicoes[1].avulsa);
        assert!(
            m.posicoes[1].eixos.is_empty(),
            "avulsa mantém o seu (vazio)"
        );
        assert_eq!(
            m.posicoes[2].eixos, eixo_nova_pos,
            "posição nova leva o seu"
        );
    }

    #[test]
    fn mescla_leva_os_conjuntos_da_lista_nova() {
        let antiga = nova_de(vec![p_mescla(1, Bitola::D10, 200, "00", 3, &[('A', 200)])]);
        let mut casada_nova = p_mescla(1, Bitola::D10, 200, "00", 12, &[('A', 200)]);
        casada_nova.eixos = vec![vec![[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]; 2];
        casada_nova.conjuntos = vec![1, 1];
        let mut sem_par = p_mescla(2, Bitola::D16, 50, "00", 2, &[]);
        sem_par.eixos = vec![vec![[0.5, 0.5, 0.5], [0.6, 0.6, 0.6]]; 2];
        sem_par.conjuntos = vec![2];
        let nova = nova_de(vec![casada_nova, sem_par]);
        let (m, _) = antiga.mesclar_reimportacao(nova);
        assert_eq!(
            m.posicoes[0].conjuntos,
            vec![1, 1],
            "casada leva os conjuntos novos"
        );
        assert_eq!(
            m.posicoes[1].conjuntos,
            vec![2],
            "posição nova leva os seus"
        );
    }

    #[test]
    fn avulsa_com_piso_pega_o_maior_entre_lista_e_piso() {
        let base = nova_de(vec![
            p_mescla(1, Bitola::D10, 100, "00", 1, &[('A', 100)]),
            p_mescla(2, Bitola::D10, 100, "00", 1, &[('A', 100)]),
            p_mescla(3, Bitola::D10, 100, "00", 1, &[('A', 100)]),
        ]);
        let nova = NovaAvulsa {
            aco: Aco::CA50,
            bitola: Bitola::D10,
            quantidade: 1,
            c_unt_cm: 100,
            formato: "00".to_owned(),
            parametros_cm: vec![('A', 100)],
        };
        let mut com_piso = base.clone();
        assert_eq!(com_piso.adicionar_avulsa_com_piso(nova.clone(), 7), Ok(8));
        let mut sem_piso = base.clone();
        assert_eq!(sem_piso.adicionar_avulsa_com_piso(nova.clone(), 0), Ok(4));
        let mut padrao = base;
        assert_eq!(padrao.adicionar_avulsa(nova), Ok(4));
    }

    #[test]
    fn mescla_com_piso_numera_a_nova_acima_do_piso() {
        let antiga = nova_de(vec![
            p_mescla(1, Bitola::D10, 200, "00", 10, &[('A', 200)]),
            p_mescla(2, Bitola::D10, 200, "00", 10, &[('A', 200)]),
            p_mescla(3, Bitola::D10, 200, "00", 10, &[('A', 200)]),
        ]);
        let nova = nova_de(vec![p_mescla(
            1,
            Bitola::D8,
            100,
            "21",
            2,
            &[('A', 50), ('B', 50), ('C', 50)],
        )]);
        let (com_piso, _) = antiga.mesclar_reimportacao_com_piso(nova.clone(), 7);
        assert_eq!(numeros(&com_piso), vec![8]);
        let (sem_piso, _) = antiga.mesclar_reimportacao(nova);
        assert_eq!(numeros(&sem_piso), vec![4]);
    }

    #[test]
    fn mescla_com_antiga_vazia_renumera_a_partir_do_piso() {
        let nova = nova_de(vec![
            p_mescla(2, Bitola::D10, 100, "00", 1, &[('A', 100)]),
            p_mescla(1, Bitola::D8, 200, "00", 1, &[('A', 200)]),
        ]);
        let (com_piso, _) = ListaDeFerros::default().mesclar_reimportacao_com_piso(nova.clone(), 7);
        assert_eq!(numeros(&com_piso), vec![8, 9]);
        assert_eq!(
            com_piso.posicoes.first().map(|p| p.bitola),
            Some(Bitola::D8)
        );
        let (sem_piso, _) = ListaDeFerros::default().mesclar_reimportacao_com_piso(nova, 0);
        assert_eq!(numeros(&sem_piso), vec![1, 2]);
    }

    #[test]
    fn mescla_com_antiga_vazia_e_piso_1_renumera_a_partir_de_2() {
        // Revisão T01: piso exatamente 1 também vale (a renumeração só começa com piso > 0).
        let nova = nova_de(vec![
            p_mescla(2, Bitola::D10, 100, "00", 1, &[('A', 100)]),
            p_mescla(1, Bitola::D8, 200, "00", 1, &[('A', 200)]),
        ]);
        let (com_piso_1, _) = ListaDeFerros::default().mesclar_reimportacao_com_piso(nova, 1);
        assert_eq!(numeros(&com_piso_1), vec![2, 3]);
    }
}

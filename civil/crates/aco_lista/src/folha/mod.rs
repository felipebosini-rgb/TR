//! Folha da prancha de armação (A1, A2 ou A3): cortes em escala, detalhes e tabelas, em milímetros de papel.
//!
//! Espelha `prototipo/folha.py` função por função, na mesma ordem de operações. Módulos:
//! `texto` (caixas e textos), `celula` (croqui da tabela de dobra e cotas), `tabelas` (tabelas e
//! colunas). Este arquivo tem o arranjo: escolha da escala, posição dos cortes e das tabelas.
//!
//! Regras:
//! - Coordenadas em mm de papel, y para cima, origem no canto inferior esquerdo da FOLHA. Área útil:
//!   A1 `[25, 45, 831, 584]`, A2 `[25, 45, 584, 410]`, A3 `[25, 45, 410, 287]` (margens 25/10/10/10 e faixa do
//!   selo de 35).
//! - Coordenadas dos detalhes (`pontos`, `textos`, `caixa_mm`): mm na escala, medidos da origem (u, v)
//!   do CORTE, não da folha. `deslocamento_mm` é o quanto o detalhe foi empurrado no corte.
//! - Escala: o corte fica na maior escala em que cabe com todos os detalhes (ao lado da coluna de
//!   tabelas antes da folha inteira). Se nenhuma, vale a que deixa menos detalhes de fora; no empate,
//!   as escalas até 1:50 antes das menores, a região estreita antes da inteira, e a maior escala.
//!   Vários cortes numa folha só: reduz até 1:50 (ou até a escala própria, se menor). Empate de escala
//!   = a primeira opção.
//! - Bloco largo demais para a região estreita procura primeiro nas folhas já abertas, e só então
//!   abre folha nova (na região inteira).
//! - Detalhe ao lado (mais alto que largo) ou embaixo; 4 mm entre detalhes; 8 mm entre blocos; 5 mm
//!   das tabelas; janela = desenho + 2 mm de margem; legenda logo abaixo do corte, a 3 mm da caixa
//!   (2 mm de margem da janela + 1 mm de folga); os detalhes desviam da legenda.
//! - Título do corte: cortado com «…» para a legenda nunca ficar abaixo de 2 mm; «ESC. 1:…» nunca é
//!   cortado.
//! - Colunas de tabela: lidas da esquerda para a direita, encostadas à margem direita; coluna que não
//!   cabe na folha vai à seguinte. Folha nova que não recebe nenhuma coluna é erro (`TabelaNaoCabe`).
//! - Validação, nesta ordem: cortes (opções vazias, denominador ≤ 0 ou não finito, caixa não finita ou
//!   com mínimo ≥ máximo = `CorteInvalido`); os detalhes de cada corte (diâmetro não finito ou ≤ 0,
//!   croqui sem lados, com menos de 2 pontos, com coordenada não finita ou com lado nulo =
//!   `DetalheInvalido`); depois `ocupado` (caixa não finita, mínimo ≥ máximo, ou folha ≥ 200 =
//!   `OcupadoInvalido`).
//! - Número: até 3 casas, sem zeros à direita, vírgula decimal.
//! - Ordenação de floats por `total_cmp`; ordenação de opções estável; empate = a primeira.
//! - Nenhum laço sem limite: as tentativas têm fim garantido.
//!
//! Tolerâncias: `civil_base::tol::FOLHA_MM` (1 µm de papel) e `DEGENERADO_FOLHA_MM`; nenhum número
//! com expoente negativo aqui.

mod celula;
mod tabelas;
mod texto;

#[cfg(test)]
mod testes;

use std::cmp::Ordering;
use std::fmt;

use civil_base::tol;

use crate::croqui::Croqui;

pub use celula::{CroquiNaCelula, croqui_na_celula};
pub use tabelas::{
    ItemDobra, Tabela, TabelasDaPrancha, quadro_de_ferros, quadro_resumo, tabela_de_dobra,
    tabelas_da_prancha,
};
pub use texto::{AncoraTexto, Caixa, TextoFolha};

use celula::{cotar, escala_lados, escala_pts, lados_de, lista_cotas};
use tabelas::{GAP_COL, LARG, colunas, desenhar_coluna};
use texto::{
    ALTURA_LEGENDA_MIN_MM, ALTURA_LEGENDA_MM, ALTURA_TEXTO_MM, FOLGA_MM, LETRA_EM_ALTURAS, caber,
    caixa, invade, larg, texto, unir,
};

/// Folga entre detalhes de um mesmo corte, em mm.
const GAP_DET: f64 = 4.0;
/// Folga entre blocos (cortes) na folha, em mm.
const GAP_BLOCO: f64 = 8.0;
/// Margem da janela em volta do desenho do corte, em mm.
const JAN: f64 = 2.0;
/// Para juntar cortes numa folha, a escala não é reduzida além de 1:50.
const ESCALA_JUNTA: f64 = 50.0;
/// Número de folhas fora do alcance (folha ≥ este valor é inválida).
const FOLHAS_MAX: usize = 200;
/// Folga entre a caixa do que vem antes e a etiqueta do detalhe de dobra, em mm. A etiqueta em pé fica
/// AO LADO do detalhe, e a deitada, EMBAIXO. Vale também entre as linhas da etiqueta. Não é a folga de
/// `cotar` nem das tabelas.
const FOLGA_ETIQUETA_MM: f64 = 2.0;

/// Formato da folha de papel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatoFolha {
    /// A1: 841 × 594 mm.
    A1,
    /// A2: 594 × 420 mm.
    A2,
    /// A3: 420 × 297 mm.
    A3,
}

impl FormatoFolha {
    /// Dimensões do papel, em mm: largura e altura.
    #[must_use]
    pub const fn papel_mm(self) -> [f64; 2] {
        match self {
            Self::A1 => [841.0, 594.0],
            Self::A2 => [594.0, 420.0],
            Self::A3 => [420.0, 297.0],
        }
    }

    /// Área útil de desenho, em mm de papel: `[25, 45, largura − 10, altura − 10]`.
    #[must_use]
    pub fn area_util_mm(self) -> Caixa {
        let p = self.papel_mm();
        [25.0, 45.0, p[0] - 10.0, p[1] - 10.0]
    }
}

/// Detalhe de armação de um corte: croqui em (u, v) do corte, em cm, com diâmetro e etiqueta.
#[derive(Debug, Clone, PartialEq)]
pub struct DetalheDoCorte {
    /// Croqui da barra, com pontos e cotas em cm.
    pub croqui: Croqui,
    /// Diâmetro da barra, em cm (para desenhar a espessura).
    pub diametro_cm: f64,
    /// Etiqueta do detalhe (sai no desenho).
    pub etiqueta: String,
}

/// Uma escala possível de um corte: denominador (1:50 → 50) e a caixa do desenho do corte, com
/// chamadas e título, em (u, v), em metros.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OpcaoEscala {
    /// Denominador da escala (50 para 1:50).
    pub denominador: f64,
    /// Caixa do desenho do corte, em metros: `[u0, v0, u1, v1]`.
    pub caixa_m: Caixa,
}

/// Corte a ser posto na folha: título, escalas possíveis e os detalhes dele.
#[derive(Debug, Clone, PartialEq)]
pub struct CorteParaFolha {
    /// Título do corte (sai na legenda, antes de «ESC. 1:…»).
    pub titulo: String,
    /// Escalas possíveis, em qualquer ordem (o arranjo ordena).
    pub opcoes: Vec<OpcaoEscala>,
    /// Detalhes de armação do corte.
    pub detalhes: Vec<DetalheDoCorte>,
}

/// Área já ocupada numa folha (por exemplo, por um carimbo): número da folha e caixa em mm.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AreaOcupada {
    /// Número da folha, a partir de 0.
    pub folha: usize,
    /// Caixa ocupada, em mm de papel.
    pub caixa_mm: Caixa,
}

/// Pedido de arranjo: formato, cortes, tabelas e áreas ocupadas.
#[derive(Debug, Clone, PartialEq)]
pub struct PedidoFolha {
    /// Formato da folha.
    pub formato: FormatoFolha,
    /// Cortes a arranjar.
    pub cortes: Vec<CorteParaFolha>,
    /// Tabelas a arranjar em colunas.
    pub tabelas: Vec<Tabela>,
    /// Áreas que não podem ser usadas.
    pub ocupado: Vec<AreaOcupada>,
}

/// Detalhe posto no corte: índice do detalhe, quanto foi deslocado e o desenho, em mm da escala.
#[derive(Debug, Clone, PartialEq)]
pub struct DetalhePosto {
    /// Índice do detalhe em `CorteParaFolha::detalhes`.
    pub indice: usize,
    /// Deslocamento aplicado ao detalhe no corte, em mm: `[du, dv]`.
    pub deslocamento_mm: [f64; 2],
    /// Pontos do desenho, em mm, medidos da origem do corte.
    pub pontos: Vec<[f64; 2]>,
    /// Textos do detalhe, em mm, medidos da origem do corte.
    pub textos: Vec<TextoFolha>,
    /// Caixa do detalhe (com textos), em mm, medida da origem do corte.
    pub caixa_mm: Caixa,
}

/// Corte posto na folha.
#[derive(Debug, Clone, PartialEq)]
pub struct CorteNaFolha {
    /// Índice do corte em `PedidoFolha::cortes`.
    pub corte: usize,
    /// Denominador da escala escolhida.
    pub denominador: f64,
    /// Caixa do bloco (igual à janela), em mm de papel.
    pub bloco_mm: Caixa,
    /// Janela do desenho na folha, em mm de papel (igual à caixa do bloco; legenda e detalhes ficam dentro).
    pub janela_mm: Caixa,
    /// Centro do desenho do corte, em (u, v), em metros.
    pub centro_uv_m: [f64; 2],
    /// Legenda do corte, logo abaixo do corte, dentro da janela, em mm de papel.
    pub legenda: TextoFolha,
    /// Detalhes postos no corte.
    pub detalhes: Vec<DetalhePosto>,
    /// Índices dos detalhes que não couberam nesta escala.
    pub detalhes_fora: Vec<usize>,
}

/// Tabela posta na folha: caixa, segmentos, textos e polilinhas, em mm de papel.
#[derive(Debug, Clone, PartialEq)]
pub struct TabelaNaFolha {
    /// Caixa da coluna da tabela, em mm de papel.
    pub caixa_mm: Caixa,
    /// Segmentos da moldura, em mm de papel: `[ponto inicial, ponto final]`.
    pub linhas: Vec<[[f64; 2]; 2]>,
    /// Textos, em mm de papel.
    pub textos: Vec<TextoFolha>,
    /// Polilinhas (croquis), em mm de papel.
    pub barras: Vec<Vec<[f64; 2]>>,
}

/// Uma folha arranjada: cortes e tabelas, em mm de papel.
#[derive(Debug, Clone, PartialEq)]
pub struct Folha {
    /// Cortes postos nesta folha.
    pub cortes: Vec<CorteNaFolha>,
    /// Tabelas postas nesta folha.
    pub tabelas: Vec<TabelaNaFolha>,
}

impl Folha {
    /// Folha sem cortes nem tabelas.
    fn vazia() -> Self {
        Self {
            cortes: Vec::new(),
            tabelas: Vec::new(),
        }
    }
}

/// Erros do arranjo da folha. Erro de entrada não entra em pânico.
#[derive(Debug, Clone, PartialEq)]
pub enum ErroFolha {
    /// Corte com dados inválidos (sem escala, escala não positiva, caixa inválida).
    CorteInvalido(usize),
    /// Detalhe com dados inválidos (diâmetro, croqui vazio ou com lado nulo).
    DetalheInvalido {
        /// Índice do corte.
        corte: usize,
        /// Índice do detalhe no corte.
        detalhe: usize,
    },
    /// Área ocupada inválida (caixa invertida ou folha ≥ 200).
    OcupadoInvalido(usize),
    /// Corte que não cabe na folha nem sozinho, na menor escala.
    NaoCabe {
        /// Índice do corte, a partir de 0.
        corte: usize,
        /// Largura necessária, em mm.
        largura_mm: f64,
        /// Altura necessária, em mm.
        altura_mm: f64,
    },
    /// Tabela (uma coluna) que não cabe nem em folha nova: `largura_mm` × `altura_mm`.
    TabelaNaoCabe {
        /// Largura da coluna, em mm.
        largura_mm: f64,
        /// Altura da coluna, em mm.
        altura_mm: f64,
    },
    /// Prancha que não existe no conjunto de pranchas.
    PranchaInexistente(usize),
    /// Posição de uma linha de prancha que não existe na lista.
    PosicaoInexistente(u32),
    /// Perda de aço inválida para o resumo (negativa ou não finita).
    PerdaInvalida,
}

impl fmt::Display for ErroFolha {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CorteInvalido(i) => write!(f, "corte {i} inválido: escala ou caixa"),
            Self::DetalheInvalido { corte, detalhe } => {
                write!(f, "detalhe {detalhe} do corte {corte} inválido")
            }
            Self::OcupadoInvalido(i) => write!(f, "área ocupada {i} inválida"),
            Self::TabelaNaoCabe {
                largura_mm,
                altura_mm,
            } => write!(
                f,
                "tabela não cabe na folha ({largura_mm:.1} × {altura_mm:.1} mm)"
            ),
            Self::NaoCabe {
                corte,
                largura_mm,
                altura_mm,
            } => write!(
                f,
                "corte {corte} não cabe na folha ({largura_mm:.1} × {altura_mm:.1} mm)"
            ),
            Self::PranchaInexistente(i) => write!(f, "prancha {i} não existe"),
            Self::PosicaoInexistente(p) => write!(f, "posição N{p} não existe na lista"),
            Self::PerdaInvalida => write!(f, "perda de aço inválida"),
        }
    }
}

impl std::error::Error for ErroFolha {}

/// Converte uma medida do detalhe (mm na escala) em metros do corte: `· denominador / 1000`.
#[must_use]
pub fn mm_para_corte_m(ponto_mm: [f64; 2], denominador: f64) -> [f64; 2] {
    [
        ponto_mm[0] * denominador / 1000.0,
        ponto_mm[1] * denominador / 1000.0,
    ]
}

/// Quantização de 1 µm de papel: `round(x / FOLHA_MM)` com empate para o par.
fn q(x: f64) -> i64 {
    (x / tol::FOLHA_MM).round_ties_even() as i64
}

/// Número com até 3 casas, sem zeros à direita, vírgula decimal.
fn num(e: f64) -> String {
    let s = format!("{e:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.replace('.', ",")
}

/// Detalhe já em mm na escala, com a caixa e o deslocamento aplicado.
#[derive(Debug, Clone, PartialEq)]
struct DetalheMm {
    pontos: Vec<[f64; 2]>,
    textos: Vec<TextoFolha>,
    caixa: Caixa,
    lado: bool,
    desl: [f64; 2],
}

/// Corte em uma escala, com os detalhes que couberam. `desenho` inclui a faixa da legenda, abaixo da
/// caixa do corte. `ponto_leg` é o meio da borda ESQUERDA da legenda, em coordenadas do corte (medidas
/// da origem do corte).
#[derive(Debug, Clone, PartialEq)]
struct Bloco {
    /// Opção de escala de onde saiu o bloco (escala e caixa).
    opcao: OpcaoEscala,
    escala: f64,
    desenho: Caixa,
    w: f64,
    h: f64,
    detalhes: Vec<(usize, DetalheMm)>,
    fora: Vec<usize>,
    legenda: String,
    h_leg: f64,
    ponto_leg: [f64; 2],
}

/// Os primeiros `k` caracteres de `s`, como o fatiamento `s[:k]` do protótipo: `k` negativo conta do
/// fim, e nunca passa do tamanho.
fn prefixo(s: &str, k: i64) -> String {
    let len = s.chars().count() as i64;
    let fim = if k >= 0 { k.min(len) } else { (len + k).max(0) };
    s.chars().take(fim as usize).collect()
}

/// Desenho de um detalhe em mm na escala, com a origem no corte (sem deslocamento).
fn detalhe(c: &DetalheDoCorte, escala: f64) -> DetalheMm {
    let f = 10.0 / escala;
    let pontos = escala_pts(&c.croqui.pontos, f);
    let lados = escala_lados(&lados_de(&c.croqui), f);
    let b0 = caixa(&pontos);
    let lado = q(b0[3] - b0[1]) > q(b0[2] - b0[0]);
    let d = c.diametro_cm * f;
    let mut b: Caixa = [
        b0[0] - d / 2.0,
        b0[1] - d / 2.0,
        b0[2] + d / 2.0,
        b0[3] + d / 2.0,
    ];
    let mut textos: Vec<TextoFolha> = Vec::new();
    let mut linhas = vec![c.etiqueta.clone()];
    match cotar(&pontos, &lados, d) {
        Some(t) => textos = t,
        None => linhas.push(lista_cotas(&c.croqui)),
    }
    for t in &textos {
        b = unir(b, caixa(&t.cantos(0.0)));
    }
    for t in &linhas {
        let x = if lado {
            texto(
                t,
                [
                    b[2] + FOLGA_ETIQUETA_MM + ALTURA_TEXTO_MM / 2.0,
                    (b[1] + b[3]) / 2.0,
                ],
                ALTURA_TEXTO_MM,
                std::f64::consts::FRAC_PI_2,
                AncoraTexto::Centro,
            )
        } else {
            texto(
                t,
                [
                    (b[0] + b[2]) / 2.0,
                    b[1] - FOLGA_ETIQUETA_MM - ALTURA_TEXTO_MM / 2.0,
                ],
                ALTURA_TEXTO_MM,
                0.0,
                AncoraTexto::Centro,
            )
        };
        b = unir(b, caixa(&x.cantos(0.0)));
        textos.push(x);
    }
    DetalheMm {
        pontos,
        textos,
        caixa: b,
        lado,
        desl: [0.0, 0.0],
    }
}

/// Empurra o detalhe por `(dx, dy)` mm, e anota o deslocamento.
fn mover(d: DetalheMm, dx: f64, dy: f64) -> DetalheMm {
    let m = |p: [f64; 2]| [p[0] + dx, p[1] + dy];
    let b = d.caixa;
    DetalheMm {
        pontos: d.pontos.iter().map(|p| m(*p)).collect(),
        textos: d
            .textos
            .iter()
            .map(|t| TextoFolha {
                ponto: m(t.ponto),
                ..t.clone()
            })
            .collect(),
        caixa: [b[0] + dx, b[1] + dy, b[2] + dx, b[3] + dy],
        lado: d.lado,
        desl: [dx, dy],
    }
}

/// Coloca o corte numa escala: desenho, detalhes em volta e legenda. `maximo` é a largura e a altura
/// que o bloco (com legenda) pode ter; `None` não tem limite. `None` se nem o desenho cabe.
fn bloco(corte: &CorteParaFolha, opcao: &OpcaoEscala, maximo: Option<[f64; 2]>) -> Option<Bloco> {
    let e = opcao.denominador;
    let f = 1000.0 / e;
    let cx = opcao.caixa_m;
    let base: Caixa = [cx[0] * f, cx[1] * f, cx[2] * f, cx[3] * f];
    let mut det: Vec<(usize, DetalheMm)> = Vec::new();
    let mut fora: Vec<usize> = Vec::new();
    let esc = format!(" ESC. 1:{}", num(e));
    let tit = corte.titulo.trim();
    // Título com no máximo o que cabe em LARG com a legenda na altura mínima; a escala nunca é cortada.
    let n = ((LARG + tol::FOLHA_MM) / (LETRA_EM_ALTURAS * ALTURA_LEGENDA_MIN_MM)).trunc() as i64
        - esc.chars().count() as i64;
    let tit: String = if tit.chars().count() as i64 > n {
        format!("{}…", prefixo(tit, n - 1))
    } else {
        tit.to_string()
    };
    let leg = format!("{tit}{esc}").trim().to_string();
    let hl = caber(&leg, LARG, ALTURA_LEGENDA_MM);
    // Faixa da legenda: logo abaixo da caixa do corte; os detalhes desviam dela.
    // Ela tem 5,5 mm; o texto de 3,5 mm vai de 3 a 6,5 mm abaixo da base e entra 1 mm na margem da janela, então
    // sobram 3 mm (e não 4) entre a legenda e o detalhe que fica embaixo dela.
    let faixa: Caixa = [
        base[0],
        base[1] - ALTURA_LEGENDA_MM - 2.0 * FOLGA_MM,
        base[0] + larg(&leg, hl),
        base[1],
    ];
    let mut postos: Vec<Caixa> = vec![base, faixa];
    let mut total = unir(base, faixa);
    let medida = |b: &Caixa| -> (f64, f64) { (b[2] - b[0] + 2.0 * JAN, b[3] - b[1] + 2.0 * JAN) };
    let cabe = |b: &Caixa| -> bool {
        match maximo {
            None => true,
            Some(m) => {
                let (w, h) = medida(b);
                w <= m[0] + tol::FOLHA_MM && h <= m[1] + tol::FOLHA_MM
            }
        }
    };
    if !cabe(&total) {
        return None;
    }
    for (i, d) in corte.detalhes.iter().enumerate() {
        let mut dm = detalhe(d, e);
        let b = dm.caixa;
        if dm.lado {
            let x = postos
                .iter()
                .filter(|p| {
                    p[1] < b[3] + GAP_DET - tol::FOLHA_MM && b[1] < p[3] + GAP_DET - tol::FOLHA_MM
                })
                .map(|p| p[2])
                .fold(base[2], f64::max)
                + GAP_DET;
            dm = mover(dm, x - b[0], 0.0);
        } else {
            let y = postos
                .iter()
                .filter(|p| {
                    p[0] < b[2] + GAP_DET - tol::FOLHA_MM && b[0] < p[2] + GAP_DET - tol::FOLHA_MM
                })
                .map(|p| p[1])
                .fold(base[1], f64::min)
                - GAP_DET;
            dm = mover(dm, 0.0, y - b[3]);
        }
        let n = unir(total, dm.caixa);
        if !cabe(&n) {
            fora.push(i);
            continue;
        }
        total = n;
        postos.push(dm.caixa);
        det.push((i, dm));
    }
    let (w, h) = medida(&total);
    Some(Bloco {
        opcao: *opcao,
        escala: e,
        desenho: total,
        w,
        h,
        detalhes: det,
        fora,
        legenda: leg,
        h_leg: hl,
        // Meio da borda esquerda da legenda (x = esquerda da caixa; y = 2 mm de margem da janela, 1 mm de
        // folga e meia altura da legenda, abaixo da base).
        ponto_leg: [base[0], base[1] - JAN - FOLGA_MM - ALTURA_LEGENDA_MM / 2.0],
    })
}

/// Posição de um bloco: canto superior esquerdo mais alto e, no empate, mais à esquerda, sem invadir
/// ninguém. `None` se não cabe.
fn encaixar(postos: &[Caixa], w: f64, h: f64, reg: Caixa) -> Option<Caixa> {
    let mut xs: Vec<f64> = vec![reg[0]];
    xs.extend(postos.iter().map(|p| p[2] + GAP_BLOCO));
    let mut ys: Vec<f64> = vec![reg[3]];
    ys.extend(postos.iter().map(|p| p[1] - GAP_BLOCO));
    let mut melhor: Option<((i64, i64), Caixa)> = None;
    for y in &ys {
        for x in &xs {
            let b: Caixa = [*x, y - h, x + w, *y];
            if b[0] < reg[0] - tol::FOLHA_MM
                || b[2] > reg[2] + tol::FOLHA_MM
                || b[1] < reg[1] - tol::FOLHA_MM
                || b[3] > reg[3] + tol::FOLHA_MM
            {
                continue;
            }
            if postos.iter().any(|p| invade(&b, p, GAP_BLOCO)) {
                continue;
            }
            let k = (-q(*y), q(*x));
            if melhor.is_none_or(|(mk, _)| k < mk) {
                melhor = Some((k, b));
            }
        }
    }
    melhor.map(|(_, b)| b)
}

/// Folhas (caixas ocupadas por folha) e, para cada bloco, `(folha, caixa)`.
type Distribuicao = (Vec<Vec<Caixa>>, Vec<(usize, Caixa)>);

/// Coloca cada bloco na primeira folha em que cabe. Bloco mais largo que a região estreita usa a região
/// inteira (e também procura nas folhas já abertas); se não cabe em nenhuma, abre folha nova.
fn distribuir(
    blocos: &[Bloco],
    reg: Caixa,
    estreita: Caixa,
    ocupado: &[AreaOcupada],
) -> Result<Distribuicao, ErroFolha> {
    let nk = ocupado.iter().map(|o| o.folha + 1).max().unwrap_or(0);
    let mut f: Vec<Vec<Caixa>> = (0..nk)
        .map(|k| {
            ocupado
                .iter()
                .filter(|o| o.folha == k)
                .map(|o| o.caixa_mm)
                .collect()
        })
        .collect();
    let mut out: Vec<(usize, Caixa)> = Vec::new();
    for (i, b) in blocos.iter().enumerate() {
        let larga = b.w > estreita[2] - estreita[0] + tol::FOLHA_MM;
        let r = if larga { reg } else { estreita };
        let mut achou: Option<(usize, Caixa)> = None;
        for (k, boxes) in f.iter().enumerate() {
            if let Some(c) = encaixar(boxes, b.w, b.h, r) {
                achou = Some((k, c));
                break;
            }
        }
        let (k, c) = match achou {
            Some(x) => x,
            None => {
                f.push(Vec::new());
                let k = f.len() - 1;
                let c = encaixar(&[], b.w, b.h, r).ok_or(ErroFolha::NaoCabe {
                    corte: i,
                    largura_mm: b.w,
                    altura_mm: b.h,
                })?;
                (k, c)
            }
        };
        match f.get_mut(k) {
            Some(boxes) => boxes.push(c),
            None => {
                return Err(ErroFolha::NaoCabe {
                    corte: i,
                    largura_mm: b.w,
                    altura_mm: b.h,
                });
            }
        }
        out.push((k, c));
    }
    Ok((f, out))
}

/// Melhor escala de um corte sozinho: a que deixa menos detalhes de fora (nenhum, se der). Ordem das
/// tentativas: primeiro as escalas até 1:50 (na largura estreita e depois na inteira), depois as
/// menores. No empate vale a primeira tentada.
fn melhor_bloco(
    c: &CorteParaFolha,
    op: &[OpcaoEscala],
    reg: Caixa,
    estreita: Caixa,
) -> Option<Bloco> {
    let dim = |r: Caixa| [r[2] - r[0], r[3] - r[1]];
    let mut melhor: Option<Bloco> = None;
    for fina in [false, true] {
        for d in [dim(estreita), dim(reg)] {
            for o in op {
                if (o.denominador > ESCALA_JUNTA) != fina {
                    continue;
                }
                if let Some(x) = bloco(c, o, Some(d))
                    && melhor.as_ref().is_none_or(|m| x.fora.len() < m.fora.len())
                {
                    if x.fora.is_empty() {
                        return Some(x);
                    }
                    melhor = Some(x);
                }
            }
        }
    }
    melhor
}

/// Escolhe a escala de cada corte e a folha de cada bloco. Primeiro, cada corte sozinho na maior
/// escala que cabe. Depois, tenta todos numa folha só (ou em menos folhas), reduzindo até 1:50.
fn escolher(
    cortes: &[CorteParaFolha],
    reg: Caixa,
    estreita: Caixa,
    ocupado: &[AreaOcupada],
) -> Result<(Vec<Bloco>, Distribuicao), ErroFolha> {
    let dim = |r: Caixa| [r[2] - r[0], r[3] - r[1]];
    let mut ops: Vec<Vec<OpcaoEscala>> = Vec::new();
    for c in cortes {
        let mut op = c.opcoes.clone();
        op.sort_by(|a, b| a.denominador.total_cmp(&b.denominador));
        ops.push(op);
    }
    let mut blocos: Vec<Bloco> = Vec::new();
    for (i, (c, op)) in cortes.iter().zip(ops.iter()).enumerate() {
        let b = match melhor_bloco(c, op, reg, estreita) {
            Some(b) => b,
            None => {
                let menor = op.last().ok_or(ErroFolha::CorteInvalido(i))?;
                let sem = CorteParaFolha {
                    titulo: c.titulo.clone(),
                    opcoes: c.opcoes.clone(),
                    detalhes: Vec::new(),
                };
                let x = bloco(&sem, menor, None).ok_or(ErroFolha::CorteInvalido(i))?;
                return Err(ErroFolha::NaoCabe {
                    corte: i,
                    largura_mm: x.w,
                    altura_mm: x.h,
                });
            }
        };
        blocos.push(b);
    }
    let r = distribuir(&blocos, reg, estreita, ocupado)?;
    let uma = ocupado
        .iter()
        .map(|o| o.folha + 1)
        .max()
        .unwrap_or(0)
        .max(1);
    if r.0.len() <= uma {
        return Ok((blocos, r));
    }
    let r_inicial = r;
    let mut lims: Vec<f64> = ops
        .iter()
        .flat_map(|c| c.iter().map(|o| o.denominador))
        .collect();
    lims.sort_by(f64::total_cmp);
    lims.dedup_by(|a, b| a.total_cmp(b) == Ordering::Equal);
    let estreita_dim = dim(estreita);
    for lim in lims {
        let mut nova: Vec<Bloco> = Vec::new();
        let mut ok = true;
        for ((c, op), b) in cortes.iter().zip(ops.iter()).zip(blocos.iter()) {
            let teto = ESCALA_JUNTA.max(b.escala);
            let pode: Vec<OpcaoEscala> = op
                .iter()
                .filter(|o| b.escala <= o.denominador && o.denominador <= teto)
                .copied()
                .collect();
            let escolhida = pode.iter().find(|o| o.denominador >= lim).or(pode.last());
            // A mesma opção do bloco próprio, que cabe na região estreita sem detalhe de fora: o
            // resultado de `bloco` seria igual, então reaproveita (não refaz o desenho).
            let reaproveita = b.fora.is_empty()
                && b.w <= estreita_dim[0] + tol::FOLHA_MM
                && b.h <= estreita_dim[1] + tol::FOLHA_MM;
            let x = match escolhida {
                Some(o) if reaproveita && *o == b.opcao => b.clone(),
                _ => match escolhida.and_then(|o| bloco(c, o, Some(estreita_dim))) {
                    Some(x) if x.fora.is_empty() => x,
                    _ => {
                        ok = false;
                        break;
                    }
                },
            };
            nova.push(x);
        }
        if ok {
            let s = distribuir(&nova, reg, estreita, ocupado)?;
            if s.0.len() <= uma {
                return Ok((nova, s));
            }
        }
    }
    Ok((blocos, r_inicial))
}

/// Confere o pedido antes de arranjar. Ordem: cada corte, depois os detalhes dele; depois `ocupado`.
fn validar(pedido: &PedidoFolha) -> Result<(), ErroFolha> {
    let finito = |v: &[f64; 4]| v.iter().all(|x| x.is_finite());
    for (i, c) in pedido.cortes.iter().enumerate() {
        let opcoes_ok = !c.opcoes.is_empty()
            && c.opcoes.iter().all(|o| {
                o.denominador.is_finite()
                    && o.denominador > 0.0
                    && finito(&o.caixa_m)
                    && o.caixa_m[0] < o.caixa_m[2]
                    && o.caixa_m[1] < o.caixa_m[3]
            });
        if !opcoes_ok {
            return Err(ErroFolha::CorteInvalido(i));
        }
        for (j, d) in c.detalhes.iter().enumerate() {
            let erro = ErroFolha::DetalheInvalido {
                corte: i,
                detalhe: j,
            };
            if !d.diametro_cm.is_finite() || d.diametro_cm <= 0.0 {
                return Err(erro);
            }
            let cr = &d.croqui;
            let pontos_ok = cr.pontos.len() >= 2
                && cr
                    .pontos
                    .iter()
                    .all(|p| p[0].is_finite() && p[1].is_finite());
            if cr.lados.is_empty() || !pontos_ok {
                return Err(erro);
            }
            for l in &cr.lados {
                let coords_ok = [l.inicio, l.fim, l.normal]
                    .iter()
                    .all(|p| p[0].is_finite() && p[1].is_finite());
                if !coords_ok {
                    return Err(erro);
                }
                let comp = (l.fim[0] - l.inicio[0]).hypot(l.fim[1] - l.inicio[1]);
                if comp <= tol::DEGENERADO_FOLHA_MM {
                    return Err(erro);
                }
            }
        }
    }
    for (i, o) in pedido.ocupado.iter().enumerate() {
        let c = o.caixa_mm;
        if !finito(&c) || c[0] >= c[2] || c[1] >= c[3] || o.folha >= FOLHAS_MAX {
            return Err(ErroFolha::OcupadoInvalido(i));
        }
    }
    Ok(())
}

/// Arranja os cortes e as tabelas do pedido em uma ou mais folhas. Entrada inválida devolve erro, sem
/// pânico.
///
/// # Errors
/// `CorteInvalido`, `DetalheInvalido` e `OcupadoInvalido` para entrada inválida; `NaoCabe` quando um
/// corte não cabe na folha, nem sozinho na menor escala.
pub fn arranjar_folhas(pedido: &PedidoFolha) -> Result<Vec<Folha>, ErroFolha> {
    validar(pedido)?;
    let reg = pedido.formato.area_util_mm();
    let alt = reg[3] - reg[1];
    let cols = colunas(&pedido.tabelas, alt);
    let estreita: Caixa = [
        reg[0],
        reg[1],
        reg[2] - if cols.is_empty() { 0.0 } else { LARG + GAP_COL },
        reg[3],
    ];
    let (blocos, (mut f, lugares)) = escolher(&pedido.cortes, reg, estreita, &pedido.ocupado)?;
    let mut out: Vec<Folha> = f.iter().map(|_| Folha::vazia()).collect();

    for (i, (b, (k, c))) in blocos.iter().zip(lugares.iter()).enumerate() {
        let jw = b.desenho[2] - b.desenho[0] + 2.0 * JAN;
        let jh = b.desenho[3] - b.desenho[1] + 2.0 * JAN;
        let jan: Caixa = [c[0], c[3] - jh, c[0] + jw, c[3]];
        let fe = b.escala / 1000.0;
        let d = b.desenho;
        let centro = [(d[0] + d[2]) / 2.0 * fe, (d[1] + d[3]) / 2.0 * fe];
        let legenda = texto(
            &b.legenda,
            [
                jan[0] + JAN + b.ponto_leg[0] - d[0],
                jan[1] + JAN + b.ponto_leg[1] - d[1],
            ],
            b.h_leg,
            0.0,
            AncoraTexto::Esquerda,
        );
        let detalhes: Vec<DetalhePosto> = b
            .detalhes
            .iter()
            .map(|(di, dm)| DetalhePosto {
                indice: *di,
                deslocamento_mm: dm.desl,
                pontos: dm.pontos.clone(),
                textos: dm.textos.clone(),
                caixa_mm: dm.caixa,
            })
            .collect();
        let corte = CorteNaFolha {
            corte: i,
            denominador: b.escala,
            bloco_mm: *c,
            janela_mm: jan,
            centro_uv_m: centro,
            legenda,
            detalhes,
            detalhes_fora: b.fora.clone(),
        };
        match out.get_mut(*k) {
            Some(fo) => fo.cortes.push(corte),
            None => {
                return Err(ErroFolha::NaoCabe {
                    corte: i,
                    largura_mm: b.w,
                    altura_mm: b.h,
                });
            }
        }
    }

    // Colunas de tabela: em cada folha, o maior número de colunas seguidas, da esquerda para a
    // direita, encostadas à margem direita. Coluna que não acha lugar vai à folha seguinte.
    let alturas: Vec<f64> = cols
        .iter()
        .map(|col| col.last().map_or(0.0, |(y, r, _)| y + r.h))
        .collect();
    let nmax_f = ((reg[2] - reg[0] + GAP_COL + tol::FOLHA_MM) / (LARG + GAP_COL)).trunc();
    let nmax: usize = if nmax_f >= 1.0 { nmax_f as usize } else { 0 };
    let mut i = 0usize;
    let mut k = 0usize;
    while i < cols.len() {
        let nova = k == f.len();
        if nova {
            f.push(Vec::new());
            out.push(Folha::vazia());
        }
        let ocupadas: Vec<Caixa> = f.get(k).cloned().unwrap_or_default();
        let mut achou: Option<Vec<Caixa>> = None;
        for m in (1..=nmax.min(cols.len() - i)).rev() {
            for s in 0..=(nmax - m) {
                let cx: Vec<Caixa> = (0..m)
                    .map(|j| {
                        let x1 = reg[2] - ((s + m - 1 - j) as f64) * (LARG + GAP_COL);
                        let alt = alturas.get(i + j).copied().unwrap_or(0.0);
                        [x1 - LARG, reg[3] - alt, x1, reg[3]]
                    })
                    .collect();
                if !cx
                    .iter()
                    .any(|a| ocupadas.iter().any(|p| invade(a, p, GAP_COL)))
                {
                    achou = Some(cx);
                    break;
                }
            }
            if achou.is_some() {
                break;
            }
        }
        match achou {
            Some(cx) => {
                let primeira = i;
                i += cx.len();
                for (j, c) in cx.into_iter().enumerate() {
                    if let Some(boxes) = f.get_mut(k) {
                        boxes.push(c);
                    }
                    if let (Some(col), Some(fo)) = (cols.get(primeira + j), out.get_mut(k)) {
                        let (segs, textos, polis) = desenhar_coluna(col, c[0], c[3]);
                        fo.tabelas.push(TabelaNaFolha {
                            caixa_mm: c,
                            linhas: segs,
                            textos,
                            barras: polis,
                        });
                    }
                }
            }
            None => {
                if nova {
                    return Err(ErroFolha::TabelaNaoCabe {
                        largura_mm: LARG,
                        altura_mm: alturas.get(i).copied().unwrap_or(0.0),
                    });
                }
            }
        }
        k += 1;
    }
    Ok(out)
}

//! Armadura de área (Parte 4A do módulo de armaduras): barras de uma direção numa peça com
//! contorno e aberturas ([`barras_da_direcao`]) e a malha nas faces, como conjuntos modelados
//! ([`armar`]).
//!
//! Tradução de `prototipo/malha.py` (versão 3), função a função, na mesma ordem das regiões e das
//! comparações. Tudo em centímetros no plano do contorno; coordenadas 3D em metros.
//!
//! Regiões proibidas para o corpo da barra: por aresta, o retângulo da aresta deslocado do
//! cobrimento para dentro do concreto; por vértice reentrante, o quadrilátero do canto (ou a
//! cunha, no canto agudo). Barra mais comprida que 12 m sai em peças emendadas por traspasse.
//! Os lados do contorno são trechos seguidos a até 0,1° do primeiro trecho do lado (vértice no
//! meio de um lado reto não o parte); os extremos de cada linha seguem o lado quase paralelo.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::FRAC_PI_2;
use std::fmt;

use aco_catalogo::COMPRIMENTO_MAXIMO_PADRAO_CM;
use aco_catalogo::formato::{self, ErroFormato, Receita, UsoDobra};
use civil_base::{Ponto2, Vetor2, Vetor3, tol};

use crate::conjunto::NovoConjunto;
use crate::encosto::{
    Distribuicao, ErroEncosto, MAX_BARRAS_CONJUNTO, RegraDistribuicao, distribuir, limpar_contorno,
};
use crate::traspasse::{Proporcao, proporcao};
use crate::{Aco, Bitola};

/// Teto de barras da armadura de área (todas as faces e direções), conferido antes de montar os
/// conjuntos.
pub const MAX_BARRAS_MALHA: u32 = 20_000;

/// Razão da mitra do canto reentrante: a cunha entra quando `|M − v| ≥ c·MITRA`.
const MITRA: f64 = 2.0;

/// Centros de emendas de linhas vizinhas a pelo menos este número de traspasses ficam
/// alternados; mais perto, a linha conta como coincidente.
const AFASTAMENTO_EMENDA: f64 = 1.2;

/// Uma casa de centésimo de cm: folga do arredondamento das posições de emenda. Dois centros a
/// menos de `AFASTAMENTO_EMENDA · traspasse − CASA_CENTESIMO_CM` são coincidentes.
const CASA_CENTESIMO_CM: f64 = 0.01;

/// Comprimento comercial de barra reta (eixo, com as dobras), em cm.
const BARRA_MAXIMA_CM: f64 = COMPRIMENTO_MAXIMO_PADRAO_CM as f64;

/// Comprimento mínimo efetivo de uma barra, em cm, mesmo que o pedido peça menos.
const COMPRIMENTO_MINIMO_EFETIVO_CM: f64 = 1.0;

/// Folga do piso em centésimos de cm: `floor(v·100 + folga)` não perde um centésimo por ruído.
const FOLGA_PISO_CENTESIMO: f64 = 0.000_001;

/// Erros da armadura de área.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErroMalha {
    /// Contorno com menos de 3 vértices depois de limpar, área nula ou coordenada não finita.
    ContornoInvalido,
    /// Abertura de índice `i` (a partir de 0 no dado) com as mesmas falhas do contorno.
    AberturaInvalida(usize),
    /// O contorno cruza ou encosta em si mesmo.
    ContornoCruzado,
    /// A abertura de índice `i` cruza ou encosta em si mesma.
    AberturaCruzada(usize),
    /// Número não finito, fora da faixa, ou direção e plano que não são unitários; traspasse de
    /// zero ou negativo.
    ValorInvalido,
    /// A peça não comporta a barra com o cobrimento.
    NaoCabe,
    /// A peça comporta uma barra, mas não duas lado a lado na emenda (segunda passada).
    EmendaNaoCabe,
    /// A espessura não comporta as camadas de barras com os cobrimentos.
    EspessuraInsuficiente,
    /// Mais de [`MAX_BARRAS_MALHA`] barras, ou mais de 10 000 linhas numa direção.
    MuitasBarras,
    /// O traspasse é grande demais para barras de 12 m, com as dobras das pontas; ou a perna
    /// comprida demais deixa a peça que sobra menor que o traspasse mais a dobra.
    Traspasse,
    /// O motor de formatos recusou a receita de um conjunto dobrado.
    Formato(ErroFormato),
}

impl fmt::Display for ErroMalha {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ContornoInvalido => {
                write!(f, "contorno inválido: menos de 3 vértices ou área nula")
            }
            Self::AberturaInvalida(i) => write!(
                f,
                "abertura {} inválida: menos de 3 vértices ou área nula",
                i + 1
            ),
            Self::ContornoCruzado => write!(f, "o contorno cruza ou encosta em si mesmo"),
            Self::AberturaCruzada(i) => {
                write!(f, "a abertura {} cruza ou encosta em si mesma", i + 1)
            }
            Self::ValorInvalido => write!(
                f,
                "valor inválido: número não finito, fora da faixa, ou direção ou plano não unitário"
            ),
            Self::NaoCabe => write!(f, "a peça não comporta a barra com o cobrimento"),
            Self::EmendaNaoCabe => write!(
                f,
                "a peça comporta uma barra, mas não duas lado a lado na emenda; diminua a bitola ou o cobrimento, ou digite 0 no traspasse para não emendar"
            ),
            Self::EspessuraInsuficiente => {
                write!(f, "a espessura não comporta as duas camadas de barras")
            }
            Self::MuitasBarras => write!(
                f,
                "mais de {MAX_BARRAS_MALHA} barras na armadura de área, ou mais de {MAX_BARRAS_CONJUNTO} linhas numa direção"
            ),
            Self::Traspasse => write!(f, "traspasse grande demais para barras de 12 m"),
            Self::Formato(e) => write!(f, "formato: {e}"),
        }
    }
}

impl std::error::Error for ErroMalha {}

/// Ponta de uma barra: encosta na borda do contorno, numa abertura, ou numa emenda com outra peça
/// da mesma linha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PontaDaBarra {
    /// A ponta encosta na borda do contorno (cobrimento).
    Borda,
    /// A ponta encosta numa abertura.
    Abertura,
    /// A ponta é uma emenda por traspasse com a peça seguinte (ou anterior) da mesma linha.
    Emenda,
}

/// Dobra numa ponta da barra: acréscimo ao comprimento do eixo e ajuste do cobrimento (cm). A
/// dobra padrão (zeros) é a ponta reta.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct DobraDaPonta {
    /// Acréscimo ao comprimento do eixo, em cm (comprimento do eixo da dobra − 100).
    pub acrescimo_cm: f64,
    /// Ajuste da posição da ponta, em cm (raio do eixo + Ø/2).
    pub ajuste_cm: f64,
}

/// Emenda por traspasse de uma direção.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Emenda {
    /// Traspasse, em cm (positivo).
    pub traspasse_cm: f64,
    /// `true`: as emendas de linhas vizinhas ficam alternadas (ida e volta).
    pub alternada: bool,
}

/// Pedido de uma direção de barras: direção unitária no plano do contorno, cobrimento, diâmetro,
/// regra de distribuição, comprimento mínimo (cm; barra mais curta não é colocada), dobras das
/// pontas e emenda.
#[derive(Debug, Clone, Copy)]
pub struct PedidoDirecao {
    /// Direção das barras, unitária, no plano do contorno.
    pub direcao: Vetor2,
    /// Cobrimento, em cm.
    pub cobrimento_cm: f64,
    /// Diâmetro da barra, em cm.
    pub diametro_cm: f64,
    /// Espaçamento máximo ou quantidade de barras.
    pub regra: RegraDistribuicao,
    /// Comprimento mínimo de barra, em cm.
    pub comprimento_minimo_cm: f64,
    /// Dobra das pontas que encostam na borda do contorno.
    pub dobra_borda: DobraDaPonta,
    /// Dobra das pontas que encostam numa abertura.
    pub dobra_abertura: DobraDaPonta,
    /// Emenda por traspasse, se a direção tiver; só entra se alguma barra passa de 12 m.
    pub emenda: Option<Emenda>,
}

/// Um grupo de barras de uma direção: linhas com o mesmo início, a mesma cota, as mesmas pontas e
/// o mesmo salto entre linhas (1, ou 2 nas emendas alternadas).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GrupoDeBarras {
    /// Primeira linha do grupo (índice a partir de 0).
    pub primeira_linha: u32,
    /// Número de barras (linhas) do grupo.
    pub n: u32,
    /// Ordenada da primeira barra, no plano local da direção, em cm.
    pub w_cm: f64,
    /// Início da barra, em cm, a partir do primeiro vértice do contorno na direção.
    pub t0_cm: f64,
    /// Comprimento reto da barra, em cm, com centésimos (sem as dobras).
    pub comprimento_cm: f64,
    /// Ponta de início.
    pub ponta_inicio: PontaDaBarra,
    /// Ponta de fim.
    pub ponta_fim: PontaDaBarra,
    /// Distância entre linhas consecutivas do grupo, em número de linhas (1 ou 2).
    pub salto: u32,
}

/// Barras de uma direção: origem do plano local, número de linhas, passo, grupos e contagens.
#[derive(Debug, Clone)]
pub struct BarrasDaDirecao {
    /// Primeiro vértice do contorno (depois de limpar): origem do plano local, em cm.
    pub origem_local: Ponto2,
    /// Número de linhas (barras paralelas) da direção.
    pub linhas: u32,
    /// Passo entre as linhas, em cm (zero com uma linha só).
    pub passo_cm: f64,
    /// Grupos de barras, na ordem em que foram abertos.
    pub grupos: Vec<GrupoDeBarras>,
    /// Barras descartadas por ficarem abaixo do comprimento mínimo.
    pub curtos: u32,
    /// Linhas sem nenhuma barra.
    pub linhas_vazias: u32,
    /// Emendas feitas (traspasses) nesta direção.
    pub emendas: u32,
    /// Linhas com alguma emenda a menos de 1,2 traspasse de uma emenda da linha de cima ou de
    /// baixo (só nas alternadas; zero nas outras).
    pub emendas_coincidentes: u32,
    /// `true` se, na seção de alguma emenda, mais da metade das barras tem emenda (`traspasse::proporcao`). Sem emenda, `false`.
    pub mais_da_metade_na_secao: bool,
    /// `true` se alguma barra, com as dobras, passa de 12 m; existe com ou sem emenda.
    pub barra_longa: bool,
}

/// Faces da peça em que a malha é colocada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FacesDaMalha {
    /// Só a face do contorno.
    Contorno,
    /// Só a face oposta.
    Oposta,
    /// As duas faces.
    Ambas,
}

/// Uma direção da malha: bitola, regra de distribuição e traspasse (se a direção tem emenda).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DirecaoMalha {
    /// Bitola da barra.
    pub bitola: Bitola,
    /// Espaçamento máximo ou quantidade de barras.
    pub regra: RegraDistribuicao,
    /// Traspasse da emenda, em cm; `None` = a direção não emenda.
    pub traspasse_cm: Option<f64>,
}

/// Pedido da armadura de área.
#[derive(Debug, Clone)]
pub struct PedidoMalha {
    /// Contorno da face, em cm, no plano da peça.
    pub contorno: Vec<Ponto2>,
    /// Aberturas, em cm, no mesmo plano.
    pub aberturas: Vec<Vec<Ponto2>>,
    /// Categoria do aço.
    pub aco: Aco,
    /// Cobrimento, em cm.
    pub cobrimento_cm: f64,
    /// Espessura da peça, em cm.
    pub espessura_cm: f64,
    /// Faces em que a malha é colocada.
    pub faces: FacesDaMalha,
    /// Ângulo da direção 1 em relação ao eixo x do plano, em radianos; `None` = lado mais
    /// comprido do contorno.
    pub angulo_rad: Option<f64>,
    /// Primeira direção.
    pub direcao_1: DirecaoMalha,
    /// Segunda direção, perpendicular à primeira (à esquerda dela), se houver.
    pub direcao_2: Option<DirecaoMalha>,
    /// Indica se a direção 2 é a camada externa (sua barra fica por fora da 1).
    pub externa_e_a_2: bool,
    /// Dobra nas pontas que não encostam em abertura.
    pub dobra_na_borda: bool,
    /// Dobra nas pontas que encostam em abertura.
    pub dobra_na_abertura: bool,
    /// Perna das dobras, em cm; `None` = até o cobrimento da outra face.
    pub perna_cm: Option<f64>,
    /// Comprimento mínimo de barra, em cm.
    pub comprimento_minimo_cm: f64,
    /// Emendas alternadas (ida e volta) nas direções com traspasse.
    pub emendas_alternadas: bool,
}

/// Plano 3D da peça: origem (m) do contorno, eixos unitários `u` e `v` e o sentido da peça.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlanoMalha {
    /// Ponto 3D (m) da origem do plano do contorno.
    pub origem_m: [f64; 3],
    /// Eixo unitário `u` do plano (coordenada x do contorno).
    pub u: [f64; 3],
    /// Eixo unitário `v` do plano (coordenada y do contorno), perpendicular a `u`.
    pub v: [f64; 3],
    /// `true`: a peça segue `u × v` a partir do contorno; `false`: contra.
    pub fundo_segue_uxv: bool,
}

/// Um conjunto da malha, pronto para o registro: face, direção e o conjunto novo.
#[derive(Debug, Clone, PartialEq)]
pub struct ConjuntoDaMalha {
    /// `true` se o conjunto está na face oposta.
    pub oposta: bool,
    /// `true` se o conjunto é da segunda direção.
    pub segunda_direcao: bool,
    /// Dados do conjunto (sem id nem N).
    pub novo: NovoConjunto,
}

/// Resumo de uma direção da malha, por face.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResumoDirecao {
    /// `true` se é a segunda direção.
    pub segunda_direcao: bool,
    /// Número de linhas da direção.
    pub linhas: u32,
    /// Passo entre as linhas, em cm.
    pub passo_cm: f64,
    /// Barras em cada face.
    pub barras_por_face: u32,
    /// Barras descartadas por comprimento mínimo, em cada face.
    pub curtos_por_face: u32,
    /// Linhas sem nenhuma barra.
    pub linhas_vazias: u32,
    /// Emendas (traspasses) da direção, em cada face.
    pub emendas_por_face: u32,
    /// Linhas com emenda coincidente com a linha de cima ou de baixo, da direção, em cada face.
    pub coincidentes_por_face: u32,
    /// `true` se, na seção de alguma emenda, mais da metade das barras tem emenda (`traspasse::proporcao`). Sem emenda, `false`.
    pub mais_da_metade_na_secao: bool,
    /// `true` se alguma barra, com as dobras, passa de 12 m; existe com ou sem emenda.
    pub barra_longa: bool,
}

/// Resultado da armadura de área: conjuntos (direção 1 e depois 2, face do contorno e depois a
/// oposta, grupo a grupo) e o resumo de cada direção.
#[derive(Debug, Clone, PartialEq)]
pub struct Malha {
    /// Conjuntos da malha, na ordem do protótipo.
    pub conjuntos: Vec<ConjuntoDaMalha>,
    /// Resumo de cada direção.
    pub resumos: Vec<ResumoDirecao>,
}

/// Trecho livre de uma linha: intervalo em x e, em cada ponta, o tipo de ponta.
#[derive(Debug, Clone, Copy)]
struct Trecho {
    t0: f64,
    t1: f64,
    ponta0: PontaDaBarra,
    ponta1: PontaDaBarra,
}

/// Segmento de uma linha, antes da emenda e do agrupamento.
#[derive(Debug, Clone, Copy)]
struct Segmento {
    linha: u32,
    w: f64,
    t0: f64,
    comprimento: f64,
    ponta0: PontaDaBarra,
    ponta1: PontaDaBarra,
}

/// Peça de uma linha (depois da emenda): como [`Segmento`], com o salto até a próxima linha.
#[derive(Debug, Clone, Copy)]
struct Peca {
    linha: u32,
    w: f64,
    t0: f64,
    comprimento: f64,
    ponta0: PontaDaBarra,
    ponta1: PontaDaBarra,
    salto: u32,
}

/// Grupo em montagem: como [`GrupoDeBarras`], com a última linha, o número de barras e o
/// comprimento em centésimos de cm (inteiro guardado em `f64`).
#[derive(Debug, Clone, Copy)]
struct Grupo {
    primeira: u32,
    ult: u32,
    n: u32,
    w: f64,
    t0: f64,
    comprimento: f64,
    centesimos: f64,
    ponta0: PontaDaBarra,
    ponta1: PontaDaBarra,
    salto: u32,
}

/// Uma passada sobre as linhas: distribuição, segmentos e contagens.
#[derive(Debug, Clone)]
struct Passada {
    passo: f64,
    linhas: u32,
    segmentos: Vec<Segmento>,
    curtos: u32,
    vazias: u32,
}

/// Dobras de borda e de abertura de uma direção; a ponta de emenda não tem dobra.
#[derive(Debug, Clone, Copy)]
struct Dobras {
    borda: DobraDaPonta,
    abertura: DobraDaPonta,
}

impl Dobras {
    /// Dobra da ponta `p`: a reta para a emenda.
    fn de(self, p: PontaDaBarra) -> DobraDaPonta {
        match p {
            PontaDaBarra::Borda => self.borda,
            PontaDaBarra::Abertura => self.abertura,
            PontaDaBarra::Emenda => DobraDaPonta::default(),
        }
    }
}

/// Tangente de `tol::ALINHAMENTO_BARRA_GRAUS`: lado e barra mais inclinados que isto não são a
/// mesma direção.
fn tangente_alinhamento() -> f64 {
    tol::ALINHAMENTO_BARRA_GRAUS.to_radians().tan()
}

/// Lados de um contorno limpo (`lados` do protótipo v3): trechos seguidos formam um lado enquanto
/// cada um estiver a até `tol::ALINHAMENTO_BARRA_GRAUS` do trecho mais comprido do lado até ali
/// (a referência), ou com afastamento de até `tol::FOLGA_ALINHAMENTO_CM` (vértices arredondados a
/// 1 mm desencontram até 1,41 mm; um trecho curto não tem ângulo confiável). Devolve
/// `(comprimento, direção)` de cada lado, na corda (do primeiro ao último vértice). A volta começa
/// num canto, para não partir o lado que contém o vértice 0.
fn lados(anel: &[Ponto2]) -> Vec<(f64, Vetor2)> {
    let trechos: Vec<Vetor2> = arestas(anel).map(|(a, b)| b - a).collect();
    let m = trechos.len();
    if m == 0 {
        return Vec::new();
    }
    let tangente = tangente_alinhamento();
    let mesma = |u: Vetor2, v: Vetor2| {
        let escalar = u.escalar(v);
        // Trecho curto entre vértices arredondados: o ângulo não diz nada; vale o afastamento do
        // trecho menor em relação à direção do maior.
        let maior = u.comprimento().max(v.comprimento());
        escalar > 0.0
            && (u.vetorial(v).abs() <= tangente * escalar
                || u.vetorial(v).abs() <= tol::FOLGA_ALINHAMENTO_CM * maior)
    };
    let trecho = |i: usize| trechos.get(i % m).copied();
    // Início do primeiro lado: o primeiro trecho que não é a mesma direção do anterior.
    let i0 = (0..m)
        .find(|&i| match (trecho(i + m - 1), trecho(i)) {
            (Some(u), Some(v)) => !mesma(u, v),
            _ => false,
        })
        .unwrap_or(0);
    // Cada lado: primeiro e último trecho (índices), com o último trecho antes do próximo canto.
    // `referencia`: o trecho mais comprido do lado até aqui.
    let mut faixas: Vec<(usize, usize)> = Vec::new();
    let mut referencia: Option<Vetor2> = None;
    for k in 0..m {
        let i = (i0 + k) % m;
        let Some(t) = trecho(i) else { continue };
        let seguido = referencia.is_some_and(|p| mesma(p, t));
        match faixas.last_mut() {
            Some(ultimo) if seguido => {
                ultimo.1 = i;
                if referencia.is_none_or(|p| t.comprimento() > p.comprimento()) {
                    referencia = Some(t);
                }
            }
            _ => {
                faixas.push((i, i));
                referencia = Some(t);
            }
        }
    }
    faixas
        .into_iter()
        .filter_map(|(primeiro, ultimo)| {
            let a = anel.get(primeiro)?;
            let b = anel.get((ultimo + 1) % m)?;
            let d = *b - *a;
            let comprimento = d.comprimento();
            Some((
                comprimento,
                Vetor2::novo(d.x / comprimento, d.y / comprimento),
            ))
        })
        .collect()
}

/// Arestas de um anel fechado: pares de vértices consecutivos, o último com o primeiro.
fn arestas(anel: &[Ponto2]) -> impl Iterator<Item = (Ponto2, Ponto2)> + '_ {
    anel.iter()
        .zip(anel.iter().cycle().skip(1))
        .map(|(a, b)| (*a, *b))
}

/// Produto vetorial de `v − u` por `w − u` (sinal da curva `u → v → w`). Zero quando `w` está a
/// até `tol::COMPRIMENTO` da reta `uv`: o ruído de arredondamento de trechos de um mesmo lado reto
/// não decide cruzamento.
fn orientacao(u: Ponto2, v: Ponto2, w: Ponto2) -> f64 {
    let produto = (v - u).vetorial(w - u);
    if produto.abs() <= tol::COMPRIMENTO * (v - u).comprimento() {
        0.0
    } else {
        produto
    }
}

/// Cruzamento próprio de dois segmentos (os extremos de um não tocam o outro).
fn cruzam(a: Ponto2, b: Ponto2, c: Ponto2, d: Ponto2) -> bool {
    orientacao(a, b, c) * orientacao(a, b, d) < 0.0
        && orientacao(c, d, a) * orientacao(c, d, b) < 0.0
}

/// Distância de `p` ao segmento `ab`.
fn dist_ponto_segmento(p: Ponto2, a: Ponto2, b: Ponto2) -> f64 {
    let d = b - a;
    let c2 = d.escalar(d);
    let t = if c2 > 0.0 {
        ((p - a).escalar(d) / c2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let q = Ponto2::novo(a.x + t * d.x, a.y + t * d.y);
    (p - q).comprimento()
}

/// Distância entre os segmentos `ab` e `cd`; zero quando se cruzam.
fn dist_segmentos(a: Ponto2, b: Ponto2, c: Ponto2, d: Ponto2) -> f64 {
    if cruzam(a, b, c, d) {
        return 0.0;
    }
    dist_ponto_segmento(a, c, d)
        .min(dist_ponto_segmento(b, c, d))
        .min(dist_ponto_segmento(c, a, b))
        .min(dist_ponto_segmento(d, a, b))
}

/// Anel simples: nenhum lado volta sobre o anterior, e dois lados não vizinhos ficam a mais de
/// `tol::COMPRIMENTO` um do outro (cruzar ou encostar recusa).
fn simples(anel: &[Ponto2]) -> bool {
    let m = anel.len();
    let triplas = anel
        .iter()
        .zip(anel.iter().cycle().skip(1))
        .zip(anel.iter().cycle().skip(2))
        .take(m);
    for ((a, b), c) in triplas {
        let u = *b - *a;
        let v = *c - *b;
        if u.escalar(v) < 0.0
            && u.vetorial(v).abs() <= tol::COMPRIMENTO * u.comprimento().min(v.comprimento())
        {
            return false;
        }
    }
    let lados: Vec<(Ponto2, Ponto2)> = arestas(anel).collect();
    for (i, (a, b)) in lados.iter().enumerate() {
        for (j, (c, d)) in lados.iter().enumerate().skip(i + 2) {
            if (j + 1) % m == i {
                continue;
            }
            if dist_segmentos(*a, *b, *c, *d) <= tol::COMPRIMENTO {
                return false;
            }
        }
    }
    true
}

/// Ponto dentro do anel pela regra par-ímpar (raio para a direita), como `pip` do protótipo.
fn dentro_do_anel(anel: &[Ponto2], p: Ponto2) -> bool {
    let mut dentro = false;
    for (a, b) in arestas(anel) {
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y) {
            dentro = !dentro;
        }
    }
    dentro
}

/// Distância de `p` à borda do anel.
fn dist_ao_anel(anel: &[Ponto2], p: Ponto2) -> f64 {
    arestas(anel).fold(f64::INFINITY, |menor, (a, b)| {
        menor.min(dist_ponto_segmento(p, a, b))
    })
}

/// Ponto dentro do anel e a mais de `tol::COMPRIMENTO` da borda: o toque não conta como dentro.
fn dentro_com_folga(anel: &[Ponto2], p: Ponto2) -> bool {
    dentro_do_anel(anel, p) && dist_ao_anel(anel, p) > tol::COMPRIMENTO
}

/// Pontos de prova de um anel: os vértices e os pontos médios dos lados.
fn pontos_de_prova(anel: &[Ponto2]) -> impl Iterator<Item = Ponto2> + '_ {
    anel.iter()
        .copied()
        .chain(arestas(anel).map(|(a, b)| Ponto2::novo((a.x + b.x) / 2.0, (a.y + b.y) / 2.0)))
}

/// Desloca `p` por `k` vezes o vetor `n`.
fn desloca(p: Ponto2, k: f64, n: Vetor2) -> Ponto2 {
    Ponto2::novo(p.x + k * n.x, p.y + k * n.y)
}

/// Polígono proibido no vértice reentrante `v`, com as normais `n1` e `n2` (para o concreto) das
/// duas arestas. Canto vivo: `v, v + c·n1, M, v + c·n2`, com `M` o cruzamento das arestas
/// deslocadas. Canto agudo (`|M − v| ≥ c·MITRA`): cada aresta deslocada avança `c` além do
/// vértice (`cunha`).
fn cunha(v: Ponto2, n1: Vetor2, n2: Vetor2, c: f64) -> Vec<Ponto2> {
    let p1 = desloca(v, c, n1);
    let p2 = desloca(v, c, n2);
    // |M − v| = c·sqrt(2/k): a mitra compara k com 2/MITRA².
    let k = 1.0 + n1.x * n2.x + n1.y * n2.y;
    if k > 2.0 / (MITRA * MITRA) + tol::FOLGA_ARREDONDAMENTO_CORTE {
        let m = Ponto2::novo(v.x + c * (n1.x + n2.x) / k, v.y + c * (n1.y + n2.y) / k);
        return vec![v, p1, m, p2];
    }
    let t1 = Vetor2::novo(-n1.y, n1.x);
    let t2 = Vetor2::novo(-n2.y, n2.x);
    let s1 = if t1.escalar(n2) > 0.0 { 1.0 } else { -1.0 };
    let s2 = if t2.escalar(n1) > 0.0 { 1.0 } else { -1.0 };
    vec![v, p1, desloca(p1, s1 * c, t1), desloca(p2, s2 * c, t2), p2]
}

/// Regiões proibidas de um anel (protótipo `regioes`): um retângulo por aresta e uma cunha por
/// vértice reentrante, com o concreto à esquerda depois de orientar. `ccw`: o anel é
/// anti-horário; `furo`: o anel é uma abertura.
fn regioes(anel: &[Ponto2], ccw: bool, furo: bool, c: f64) -> Vec<Vec<Ponto2>> {
    let mut q: Vec<Ponto2> = anel.to_vec();
    if ccw == furo {
        q.reverse();
    }
    let lados: Vec<(Ponto2, Ponto2)> = arestas(&q).collect();
    let normais: Vec<Vetor2> = lados
        .iter()
        .map(|(a, b)| {
            let d = *b - *a;
            let l = d.comprimento();
            Vetor2::novo(-d.y / l, d.x / l)
        })
        .collect();
    let mut saida: Vec<Vec<Ponto2>> = Vec::with_capacity(2 * lados.len());
    for ((a, b), n) in lados.iter().zip(normais.iter()) {
        saida.push(vec![*a, *b, desloca(*b, c, *n), desloca(*a, c, *n)]);
    }
    // Normal da aresta anterior de cada vértice (`N[i − 1]`).
    let anteriores = normais
        .iter()
        .cycle()
        .skip(normais.len().saturating_sub(1))
        .take(normais.len())
        .copied();
    for ((v, n1), n2) in q.iter().zip(anteriores).zip(normais.iter()) {
        if n1.vetorial(*n2) < -tol::ANGULO {
            saida.push(cunha(*v, n1, *n2, c));
        }
    }
    saida
}

/// Extensão em x do polígono convexo recortado pela faixa `w − h ≤ y ≤ w + h`; `None` se vazio.
fn extensao(poligono: &[Ponto2], w: f64, h: f64) -> Option<(f64, f64)> {
    let mut ts: Vec<f64> = Vec::new();
    for (a, b) in arestas(poligono) {
        if (w - h..=w + h).contains(&a.y) {
            ts.push(a.x);
        }
        for y in [w - h, w + h] {
            if (a.y < y) != (b.y < y) {
                ts.push(a.x + (y - a.y) * (b.x - a.x) / (b.y - a.y));
            }
        }
    }
    let menor = ts.iter().copied().reduce(f64::min)?;
    let maior = ts.iter().copied().reduce(f64::max)?;
    Some((menor, maior))
}

/// Intervalos do interior de um anel na linha de ordenada `w`: pares de cruzamentos em x crescente.
fn intervalos_na_linha(anel: &[Ponto2], w: f64) -> Vec<(f64, f64)> {
    let mut xs: Vec<f64> = arestas(anel)
        .filter(|(a, b)| (a.y > w) != (b.y > w))
        .map(|(a, b)| a.x + (w - a.y) * (b.x - a.x) / (b.y - a.y))
        .collect();
    xs.sort_by(f64::total_cmp);
    xs.as_chunks::<2>()
        .0
        .iter()
        .map(|&[x0, x1]| (x0, x1))
        .collect()
}

/// Retira de cada trecho livre o intervalo `[a, b]`. A ponta nova que encosta na região leva o
/// tipo `ponta`.
fn tirar(livres: Vec<Trecho>, a: f64, b: f64, ponta: PontaDaBarra) -> Vec<Trecho> {
    let mut saida = Vec::with_capacity(livres.len() + 1);
    for t in livres {
        if b <= t.t0 || a >= t.t1 {
            saida.push(t);
            continue;
        }
        if a > t.t0 {
            saida.push(Trecho {
                t0: t.t0,
                t1: a,
                ponta0: t.ponta0,
                ponta1: ponta,
            });
        }
        if b < t.t1 {
            saida.push(Trecho {
                t0: b,
                t1: t.t1,
                ponta0: ponta,
                ponta1: t.ponta1,
            });
        }
    }
    saida
}

/// Ordem dos trechos por (t0, t1), como a ordenação do protótipo.
fn comparar_trechos(a: &Trecho, b: &Trecho) -> Ordering {
    a.t0.total_cmp(&b.t0).then(a.t1.total_cmp(&b.t1))
}

/// Centésimos de cm, arredondados meio para par (como o `round` do protótipo).
fn centesimos(valor: f64) -> f64 {
    (valor * 100.0).round_ties_even()
}

/// Limpa um anel de contorno ou abertura (vértice repetido some). Devolve os vértices e `true`
/// se o anel é anti-horário.
fn limpar(anel: &[Ponto2]) -> Result<(Vec<Ponto2>, bool), ErroEncosto> {
    limpar_contorno(anel)
}

/// Erro do distribuidor para o erro da armadura de área. `ValorInvalido` do distribuidor, com a
/// regra já conferida, só acontece acima do teto de linhas.
fn de_distribuicao(erro: ErroEncosto) -> ErroMalha {
    match erro {
        ErroEncosto::NaoCabe => ErroMalha::NaoCabe,
        ErroEncosto::ContornoInvalido => ErroMalha::ContornoInvalido,
        ErroEncosto::Formato(e) => ErroMalha::Formato(e),
        ErroEncosto::ValorInvalido => ErroMalha::MuitasBarras,
        ErroEncosto::LadosInvalidos | ErroEncosto::LadosParalelos => ErroMalha::ValorInvalido,
    }
}

/// Confere o pedido de uma direção: tudo finito, cobrimento e diâmetro positivos, comprimento
/// mínimo não negativo, direção unitária, regra válida, traspasse positivo.
fn validar_direcao(pedido: &PedidoDirecao) -> Result<(), ErroMalha> {
    let d = pedido.direcao;
    let unitaria = d.x.is_finite() && d.y.is_finite() && (d.comprimento() - 1.0).abs() <= tol::HV;
    let regra_valida = match pedido.regra {
        RegraDistribuicao::Espacamento(s) => s.is_finite() && s > 0.0,
        RegraDistribuicao::Quantidade(q) => q >= 1,
    };
    let dobras_finitas = [pedido.dobra_borda, pedido.dobra_abertura]
        .iter()
        .all(|dobra| dobra.acrescimo_cm.is_finite() && dobra.ajuste_cm.is_finite());
    let emenda_valida = pedido
        .emenda
        .is_none_or(|e| e.traspasse_cm.is_finite() && e.traspasse_cm > 0.0);
    let ok = unitaria
        && pedido.cobrimento_cm.is_finite()
        && pedido.cobrimento_cm > 0.0
        && pedido.diametro_cm.is_finite()
        && pedido.diametro_cm > 0.0
        && pedido.comprimento_minimo_cm.is_finite()
        && pedido.comprimento_minimo_cm >= 0.0
        && regra_valida
        && dobras_finitas
        && emenda_valida;
    if ok {
        Ok(())
    } else {
        Err(ErroMalha::ValorInvalido)
    }
}

/// Direção do lado do contorno que alinha com o pedido, ou o lado mais comprido.
///
/// `pedida = None`: a direção do lado mais comprido do contorno (empate dentro de
/// `tol::COMPRIMENTO`: o de menor ângulo com o eixo x, depois o primeiro), no sentido de x
/// positivo. `pedida = Some(d)`: a direção do lado mais comprido que faz com `d` (módulo 90°) um
/// ângulo de até `tol::ALINHAMENTO_BARRA_GRAUS`; sem lado assim, devolve `d`.
///
/// # Errors
/// `ContornoInvalido` pela limpeza do contorno; `ValorInvalido` se `pedida` não é unitária.
pub fn direcao_alinhada(contorno: &[Ponto2], pedida: Option<Vetor2>) -> Result<Vetor2, ErroMalha> {
    let (c, _) = limpar(contorno).map_err(|_| ErroMalha::ContornoInvalido)?;
    if let Some(d) = pedida {
        let unitaria =
            d.x.is_finite() && d.y.is_finite() && (d.comprimento() - 1.0).abs() <= tol::HV;
        if !unitaria {
            return Err(ErroMalha::ValorInvalido);
        }
    }
    let tangente = tangente_alinhamento();
    let mut melhor: Option<(f64, Vetor2)> = None;
    for (l, mut e) in lados(&c) {
        match pedida {
            None => {
                if e.x < -tol::ANGULO || (e.x.abs() <= tol::ANGULO && e.y < 0.0) {
                    e = Vetor2::novo(-e.x, -e.y);
                }
                let troca = match melhor {
                    None => true,
                    Some((ml, me)) => {
                        l > ml + tol::COMPRIMENTO
                            || (l >= ml - tol::COMPRIMENTO && e.y.abs() < me.y.abs() - tol::ANGULO)
                    }
                };
                if troca {
                    melhor = Some((l, e));
                }
            }
            Some(dd) => {
                for _ in 0..4 {
                    let escalar = e.escalar(dd);
                    if escalar > 0.0 && e.vetorial(dd).abs() <= tangente * escalar {
                        if melhor.is_none_or(|(ml, _)| l > ml + tol::COMPRIMENTO) {
                            melhor = Some((l, e));
                        }
                        break;
                    }
                    e = Vetor2::novo(-e.y, e.x);
                }
            }
        }
    }
    match (melhor, pedida) {
        (Some((_, e)), _) => Ok(e),
        (None, Some(d)) => Ok(d),
        (None, None) => Err(ErroMalha::ContornoInvalido),
    }
}

/// Índices das aberturas que estão fora do contorno (protótipo `fora`, com as regras de toque):
/// nenhum vértice nem ponto médio de lado de uma está dentro da outra, e nenhum lado cruza.
/// Um vértice sobre a borda (até `tol::COMPRIMENTO`) conta como toque, não como dentro. Abertura
/// cujos pontos de prova estão todos sobre a borda do contorno (abertura igual a ele) cobre a
/// peça: não é «fora».
///
/// # Errors
/// `ContornoInvalido` e `AberturaInvalida(i)` pela limpeza dos anéis.
pub fn aberturas_fora(
    contorno: &[Ponto2],
    aberturas: &[Vec<Ponto2>],
) -> Result<Vec<usize>, ErroMalha> {
    let (c, _) = limpar(contorno).map_err(|_| ErroMalha::ContornoInvalido)?;
    let mut fora = Vec::new();
    for (i, aberto) in aberturas.iter().enumerate() {
        let (f, _) = limpar(aberto).map_err(|_| ErroMalha::AberturaInvalida(i))?;
        let dentro = pontos_de_prova(&f).any(|p| dentro_com_folga(&c, p))
            || pontos_de_prova(&c).any(|p| dentro_com_folga(&f, p));
        let lados_cruzam = arestas(&f).any(|(a, b)| arestas(&c).any(|(p, q)| cruzam(a, b, p, q)));
        let cobre_a_borda = pontos_de_prova(&f).all(|p| dist_ao_anel(&c, p) <= tol::COMPRIMENTO);
        if !dentro && !lados_cruzam && !cobre_a_borda {
            fora.push(i);
        }
    }
    Ok(fora)
}

/// Passada sobre as linhas de uma direção (protótipo `_passada`): extremos pelo lado quase
/// paralelo, distribuição, regiões proibidas e segmentos com comprimento mínimo efetivo.
///
/// `larg` é a largura do corpo (o diâmetro, ou 2Ø na direção com emenda). O mínimo de cada
/// segmento é `max(lmin, 1 cm, ajuste das duas pontas)`.
#[allow(clippy::too_many_arguments)]
fn passada(
    c: &[Ponto2],
    ccw: bool,
    furos: &[(Vec<Ponto2>, bool)],
    larg: f64,
    cobr: f64,
    regra: RegraDistribuicao,
    lmin: f64,
    dobras: Dobras,
) -> Result<Passada, ErroMalha> {
    let y0 = c.iter().map(|p| p.y).fold(f64::INFINITY, f64::min);
    let y1 = c.iter().map(|p| p.y).fold(f64::NEG_INFINITY, f64::max);
    let x0 = c.iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
    let x1 = c.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max);
    let mut b0 = y0;
    let mut b1 = y1;
    // Extremos pelo lado quase paralelo, pelo ponto mais para dentro dele, até estabilizar: um
    // vértice no meio do lado não esconde o trecho seguinte. Conta o trecho a até 0,1° da barra, ou
    // com desnível de até `FOLGA_ALINHAMENTO_CM` (coordenada arredondada). `teto` é o máximo que um
    // lado a 0,1° sobe na largura da peça: sem ele, um arco de trechos curtos seria subido trecho a
    // trecho.
    let folga = tol::FOLGA_ALINHAMENTO_CM;
    let teto = folga + tangente_alinhamento() * (x1 - x0);
    let mut mudou = true;
    while mudou {
        mudou = false;
        for (a, b) in arestas(c) {
            let dx = (b.x - a.x).abs();
            let dy = (b.y - a.y).abs();
            let lo = a.y.min(b.y);
            let hi = a.y.max(b.y);
            if dy <= tangente_alinhamento() * dx || dy <= folga {
                if lo <= b0 + folga && hi <= y0 + teto && hi > b0 {
                    b0 = hi;
                    mudou = true;
                }
                if hi >= b1 - folga && lo >= y1 - teto && lo < b1 {
                    b1 = lo;
                    mudou = true;
                }
            }
        }
    }
    let dist = distribuir(b1 - b0, cobr, larg, regra).map_err(de_distribuicao)?;
    let ini = b0 + dist.inicio_cm;
    let passo = dist.passo_cm;
    let n = dist.n;

    // Vértice que o extremo já absorveu (na borda da distribuição ou além dela): a barra fica a mais
    // de `cobr` dele, então o canto vivo da cunha, mais alto que o disco de raio `cobr`, não corta.
    let (arestas_c, cunhas_c) = {
        let mut todas = regioes(c, ccw, false, cobr);
        let cunhas = todas.split_off(c.len().min(todas.len()));
        (todas, cunhas)
    };
    let rc: Vec<Vec<Ponto2>> = arestas_c
        .into_iter()
        .chain(
            cunhas_c
                .into_iter()
                .filter(|r| r.first().is_some_and(|v| v.y > b0 && v.y < b1)),
        )
        .collect();
    let rf: Vec<Vec<Ponto2>> = furos
        .iter()
        .flat_map(|(f, f_ccw)| regioes(f, *f_ccw, true, cobr))
        .collect();
    // Meia altura da faixa de cada barra, com a folga de `tol::MEIO_DECIMO_MM`: com coordenada
    // arredondada a 1 mm, um trechinho inclinado põe o canto da região proibida a 0,0004 cm dentro
    // da faixa, e a barra inteira seria cortada.
    let h = larg / 2.0 - tol::MEIO_DECIMO_MM;

    let mut segmentos: Vec<Segmento> = Vec::new();
    let mut curtos: u32 = 0;
    let mut vazias: u32 = 0;
    for k in 0..n {
        let w = ini + f64::from(k) * passo;
        let mut livres: Vec<Trecho> = intervalos_na_linha(c, w)
            .into_iter()
            .map(|(a, b)| Trecho {
                t0: a,
                t1: b,
                ponta0: PontaDaBarra::Borda,
                ponta1: PontaDaBarra::Borda,
            })
            .collect();
        for (f, _) in furos {
            for (a, b) in intervalos_na_linha(f, w) {
                livres = tirar(livres, a, b, PontaDaBarra::Abertura);
            }
        }
        for (lista, ponta) in [(&rc, PontaDaBarra::Borda), (&rf, PontaDaBarra::Abertura)] {
            for r in lista {
                if let Some((a, b)) = extensao(r, w, h) {
                    livres = tirar(livres, a, b, ponta);
                }
            }
        }
        livres.sort_by(comparar_trechos);
        let antes = segmentos.len();
        for t in livres {
            let bruto = t.t1 - t.t0;
            let comprimento = centesimos(bruto) / 100.0;
            let minimo = lmin
                .max(COMPRIMENTO_MINIMO_EFETIVO_CM)
                .max(dobras.de(t.ponta0).ajuste_cm + dobras.de(t.ponta1).ajuste_cm);
            if comprimento < minimo {
                if bruto > tol::COMPRIMENTO {
                    curtos += 1;
                }
                continue;
            }
            segmentos.push(Segmento {
                linha: k,
                w,
                t0: t.t0,
                comprimento,
                ponta0: t.ponta0,
                ponta1: t.ponta1,
            });
        }
        if segmentos.len() == antes {
            vazias += 1;
        }
        // Passou do teto: as barras desta linha já bastam para recusar a direção.
        if u64::try_from(segmentos.len()).unwrap_or(u64::MAX) > u64::from(MAX_BARRAS_MALHA) {
            return Err(ErroMalha::MuitasBarras);
        }
    }
    Ok(Passada {
        passo,
        linhas: n,
        segmentos,
        curtos,
        vazias,
    })
}

/// Peças de uma barra reta externa de comprimento `comprimento` (protótipo `dividir`): a primeira
/// peça tem o comprimento que cabe com a dobra da ponta inicial, e assim por diante; o resto
/// vai no fim, com a dobra da ponta final. Devolve `(desloc, x)` em centésimos de cm.
///
/// # Errors
/// `Traspasse` quando a peça que sobra, a penúltima, fica menor que o traspasse mais o ajuste da
/// dobra da ponta inicial (perna comprida demais para a peça).
fn dividir(
    comprimento: f64,
    traspasse: f64,
    inicio: DobraDaPonta,
    fim: DobraDaPonta,
) -> Result<Vec<(f64, f64)>, ErroMalha> {
    if comprimento + inicio.acrescimo_cm + fim.acrescimo_cm
        <= BARRA_MAXIMA_CM + tol::FOLGA_ARREDONDAMENTO_CORTE
    {
        return Ok(vec![(0.0, comprimento)]);
    }
    let piso = |v: f64| (v * 100.0 + FOLGA_PISO_CENTESIMO).floor() / 100.0;
    let cap_inicio = piso(BARRA_MAXIMA_CM - inicio.acrescimo_cm);
    let cap_fim = piso(BARRA_MAXIMA_CM - fim.acrescimo_cm);
    let mut pecas: Vec<(f64, f64)> = Vec::new();
    let mut pos = 0.0;
    let mut cap = cap_inicio;
    loop {
        pecas.push((pos, cap));
        pos += cap - traspasse;
        cap = BARRA_MAXIMA_CM;
        if comprimento - pos <= cap_fim + tol::FOLGA_ARREDONDAMENTO_CORTE {
            break;
        }
    }
    let mut ult = comprimento - pos;
    let rmin = (2.0 * traspasse).max(traspasse + fim.ajuste_cm);
    if ult < rmin {
        let falta = rmin - ult;
        if let Some(anterior) = pecas.last_mut() {
            anterior.1 -= falta;
        }
        pos -= falta;
        ult = rmin;
    }
    // A penúltima peça (a última das que vêm antes do resto) tem de caber o traspasse e a dobra da
    // ponta inicial: pernas compridas demais não saem como peça de comprimento negativo.
    let penultima = pecas.last().map_or(0.0, |p| p.1);
    if penultima < traspasse + inicio.ajuste_cm {
        return Err(ErroMalha::Traspasse);
    }
    pecas.push((pos, ult));
    Ok(pecas
        .into_iter()
        .map(|(a, x)| (centesimos(a) / 100.0, centesimos(x) / 100.0))
        .collect())
}

/// Expande os segmentos em peças com emenda (protótipo `direcao`, trecho das emendas): ida e volta
/// nas linhas alternadas. Conta as emendas e guarda, por linha, os centros de todas as suas emendas
/// (na ordenada do trecho), para `emendas_coincidentes`.
fn expandir(
    segmentos: &[Segmento],
    traspasse: f64,
    alternada: bool,
    diametro: f64,
    dobras: Dobras,
    emendas: &mut u32,
    centros: &mut BTreeMap<u32, Vec<f64>>,
) -> Result<Vec<Peca>, ErroMalha> {
    let mut pecas: Vec<Peca> = Vec::new();
    for s in segmentos {
        let ida = dividir(
            s.comprimento,
            traspasse,
            dobras.de(s.ponta0),
            dobras.de(s.ponta1),
        )?;
        let volta: Vec<(f64, f64)> = dividir(
            s.comprimento,
            traspasse,
            dobras.de(s.ponta1),
            dobras.de(s.ponta0),
        )?
        .into_iter()
        .rev()
        .map(|(q, x)| (centesimos(s.comprimento - q - x) / 100.0, x))
        .collect();
        let sentido_volta = alternada && s.linha % 2 == 1;
        let p = if sentido_volta { &volta } else { &ida };
        let salto = if alternada && p.len() > 1 { 2 } else { 1 };
        *emendas += u32::try_from(p.len().saturating_sub(1)).unwrap_or(u32::MAX);
        centros
            .entry(s.linha)
            .or_default()
            .extend(p.iter().skip(1).map(|(q, _)| s.t0 + q + traspasse / 2.0));
        let ultimo = p.len().saturating_sub(1);
        for (j, (q, x)) in p.iter().enumerate() {
            let deslocamento = if j % 2 == 1 {
                diametro / 2.0
            } else {
                -diametro / 2.0
            };
            pecas.push(Peca {
                linha: s.linha,
                w: s.w + deslocamento,
                t0: s.t0 + q,
                comprimento: *x,
                ponta0: if j == 0 {
                    s.ponta0
                } else {
                    PontaDaBarra::Emenda
                },
                ponta1: if j == ultimo {
                    s.ponta1
                } else {
                    PontaDaBarra::Emenda
                },
                salto,
            });
            if u64::try_from(pecas.len()).unwrap_or(u64::MAX) > u64::from(MAX_BARRAS_MALHA) {
                return Err(ErroMalha::MuitasBarras);
            }
        }
    }
    Ok(pecas)
}

/// Linhas coincidentes (protótipo v3, `perto`): uma linha conta se algum dos seus centros de emenda
/// está a menos de `AFASTAMENTO_EMENDA · traspasse − 0,01` cm de um centro da linha de cima ou de
/// baixo (`k − 1` ou `k + 1`). Linha sem emenda, ou sem vizinha emendada perto, não conta.
fn emendas_coincidentes(centros: &BTreeMap<u32, Vec<f64>>, traspasse: f64) -> u32 {
    let limite = AFASTAMENTO_EMENDA * traspasse - CASA_CENTESIMO_CM;
    let mut linhas: u32 = 0;
    for (k, minhas) in centros {
        let vizinhas = [k.checked_sub(1), k.checked_add(1)];
        let perto = vizinhas
            .into_iter()
            .flatten()
            .filter_map(|v| centros.get(&v))
            .any(|outras| {
                minhas
                    .iter()
                    .any(|x| outras.iter().any(|y| (x - y).abs() < limite))
            });
        if perto {
            linhas += 1;
        }
    }
    linhas
}

/// Intervalo de uma linha numa seção, em cm. A fronteira é fechada no trecho da barra e aberta na
/// faixa de uma emenda (`|x − centro| < limite`).
#[derive(Debug, Clone, Copy)]
struct Intervalo {
    ini: f64,
    ini_fechado: bool,
    fim: f64,
    fim_fechado: bool,
}

/// Une os intervalos que se cruzam ou se tocam num ponto que os dois contêm. Assim a união de uma
/// linha vira intervalos disjuntos, e cada um conta uma vez. Fronteira aberta contra aberta, no
/// mesmo ponto, não se une: o ponto não está em nenhum dos dois.
fn unir(mut intervalos: Vec<Intervalo>) -> Vec<Intervalo> {
    intervalos.sort_by(|a, b| {
        a.ini
            .total_cmp(&b.ini)
            .then_with(|| b.ini_fechado.cmp(&a.ini_fechado))
    });
    let mut saida: Vec<Intervalo> = Vec::with_capacity(intervalos.len());
    for it in intervalos {
        let absorvido = saida.last_mut().is_some_and(|atual| absorve(atual, &it));
        if !absorvido {
            saida.push(it);
        }
    }
    saida
}

/// Estende `atual` com `it` se os dois se cruzam ou se tocam num ponto que contêm; `true` nesse
/// caso.
fn absorve(atual: &mut Intervalo, it: &Intervalo) -> bool {
    let encosta = match it.ini.partial_cmp(&atual.fim) {
        Some(Ordering::Less) => true,
        Some(Ordering::Equal) => atual.fim_fechado && it.ini_fechado,
        _ => false,
    };
    if !encosta {
        return false;
    }
    match it.fim.partial_cmp(&atual.fim) {
        Some(Ordering::Greater) => {
            atual.fim = it.fim;
            atual.fim_fechado = it.fim_fechado;
        }
        Some(Ordering::Equal) => atual.fim_fechado |= it.fim_fechado,
        _ => {}
    }
    true
}

/// Fronteiras de intervalos disjuntos, ordenadas e separadas em abertas e fechadas. Quantos
/// contêm um ponto sai de uma conta de inícios menos fins, por busca binária.
#[derive(Debug, Default)]
struct Fronteiras {
    ini_fechado: Vec<f64>,
    ini_aberto: Vec<f64>,
    fim_fechado: Vec<f64>,
    fim_aberto: Vec<f64>,
}

impl Fronteiras {
    fn acrescenta(&mut self, it: &Intervalo) {
        if it.ini_fechado {
            self.ini_fechado.push(it.ini);
        } else {
            self.ini_aberto.push(it.ini);
        }
        if it.fim_fechado {
            self.fim_fechado.push(it.fim);
        } else {
            self.fim_aberto.push(it.fim);
        }
    }

    fn ordena(&mut self) {
        for lista in [
            &mut self.ini_fechado,
            &mut self.ini_aberto,
            &mut self.fim_fechado,
            &mut self.fim_aberto,
        ] {
            lista.sort_by(|a, b| a.total_cmp(b));
        }
    }

    /// Quantos intervalos contêm `x`: os que começam até `x` (aberto: antes dele) menos os que
    /// acabam antes de `x` (aberto: até ele). Quem acaba antes de `x` também começou, então a
    /// conta não fica negativa.
    fn contem(&self, x: f64) -> usize {
        let comecaram = self.ini_fechado.partition_point(|&v| v <= x)
            + self.ini_aberto.partition_point(|&v| v < x);
        let acabaram = self.fim_fechado.partition_point(|&v| v < x)
            + self.fim_aberto.partition_point(|&v| v <= x);
        comecaram.saturating_sub(acabaram)
    }
}

/// Barras e emendas em cada seção de emenda (protótipo `secao.py`, `medir`): para cada centro `x`
/// de `centros`, na ordem do mapa, devolve `(emendadas, barras)`. Emendadas: linhas com algum
/// centro a menos de `limite = AFASTAMENTO_EMENDA · traspasse − CASA_CENTESIMO_CM` de `x`. Barras:
/// linhas com um trecho que contém `x`, mais as emendadas. Cada linha conta uma vez. Sem laço
/// entre centros: a faixa é aberta e o trecho é fechado, e as fronteiras são contadas por busca
/// binária (`n log n`).
fn contagem_nas_secoes(
    segmentos: &[Segmento],
    centros: &BTreeMap<u32, Vec<f64>>,
    traspasse: f64,
) -> Vec<(u32, u32)> {
    let limite = AFASTAMENTO_EMENDA * traspasse - CASA_CENTESIMO_CM;
    let mut faixas_da_linha: BTreeMap<u32, Vec<Intervalo>> = BTreeMap::new();
    for (linha, cs) in centros {
        let faixas = faixas_da_linha.entry(*linha).or_default();
        for c in cs {
            faixas.push(Intervalo {
                ini: c - limite,
                ini_fechado: false,
                fim: c + limite,
                fim_fechado: false,
            });
        }
    }
    let mut trechos_da_linha: BTreeMap<u32, Vec<Intervalo>> = BTreeMap::new();
    for s in segmentos {
        trechos_da_linha
            .entry(s.linha)
            .or_default()
            .push(Intervalo {
                ini: s.t0,
                ini_fechado: true,
                fim: s.t0 + s.comprimento,
                fim_fechado: true,
            });
    }
    let linhas: BTreeSet<u32> = faixas_da_linha
        .keys()
        .chain(trechos_da_linha.keys())
        .copied()
        .collect();
    let mut faixas = Fronteiras::default();
    let mut barras = Fronteiras::default();
    for linha in linhas {
        let faixa = unir(faixas_da_linha.remove(&linha).unwrap_or_default());
        for it in &faixa {
            faixas.acrescenta(it);
        }
        let mut tudo = trechos_da_linha.remove(&linha).unwrap_or_default();
        tudo.extend(faixa);
        for it in unir(tudo) {
            barras.acrescenta(&it);
        }
    }
    faixas.ordena();
    barras.ordena();
    let mut saida: Vec<(u32, u32)> = Vec::new();
    for cs in centros.values() {
        for &x in cs {
            let emendadas = u32::try_from(faixas.contem(x)).unwrap_or(u32::MAX);
            let total = u32::try_from(barras.contem(x)).unwrap_or(u32::MAX);
            saida.push((emendadas, total));
        }
    }
    saida
}

/// Agrupa as peças em grupos (protótipo `agrupar`): uma peça entra no primeiro grupo, na ordem de
/// criação, cuja última linha é a sua linha menos o salto, e que casa: mesmo salto, início a até
/// 0,05 mm, mesmo comprimento em centésimos, mesmas pontas e mesma cota (0,05 mm). Só os grupos
/// que chegaram à linha `k − salto` são candidatos, então a busca não é quadrática no total.
fn agrupar(pecas: &[Peca], passo: f64, linhas: u32) -> Vec<Grupo> {
    let mut grupos: Vec<Grupo> = Vec::new();
    // Grupos (índices) por última linha: `por_ultima[k]` lista os que chegaram à linha k.
    let mut por_ultima: Vec<Vec<usize>> = vec![Vec::new(); usize::try_from(linhas).unwrap_or(0)];
    for p in pecas {
        let centesimos_peca = centesimos(p.comprimento);
        let achado = p
            .linha
            .checked_sub(p.salto)
            .and_then(|anterior| usize::try_from(anterior).ok())
            .and_then(|i| por_ultima.get(i))
            .and_then(|candidatos| {
                candidatos
                    .iter()
                    .copied()
                    .filter(|&gi| {
                        grupos.get(gi).is_some_and(|g| {
                            g.ult.checked_add(p.salto) == Some(p.linha)
                                && g.salto == p.salto
                                && (g.t0 - p.t0).abs() <= tol::MEIO_DECIMO_MM
                                && (g.centesimos - centesimos_peca).abs() < 0.5
                                && g.ponta0 == p.ponta0
                                && g.ponta1 == p.ponta1
                                && (g.w + f64::from(p.linha.saturating_sub(g.primeira)) * passo
                                    - p.w)
                                    .abs()
                                    <= tol::MEIO_DECIMO_MM
                        })
                    })
                    .min()
            });
        let indice = match achado {
            Some(i) => {
                if let Some(g) = grupos.get_mut(i) {
                    g.ult = p.linha;
                    g.n += 1;
                }
                i
            }
            None => {
                grupos.push(Grupo {
                    primeira: p.linha,
                    ult: p.linha,
                    n: 1,
                    w: p.w,
                    t0: p.t0,
                    comprimento: p.comprimento,
                    centesimos: centesimos_peca,
                    ponta0: p.ponta0,
                    ponta1: p.ponta1,
                    salto: p.salto,
                });
                grupos.len() - 1
            }
        };
        if let Some(lista) = usize::try_from(p.linha)
            .ok()
            .and_then(|k| por_ultima.get_mut(k))
        {
            lista.push(indice);
        }
    }
    grupos
}

/// Barras de uma direção (protótipo `direcao` e `agrupar`).
///
/// O contorno e as aberturas são limpos (vértice repetido some) e conferidos (sem cruzamento nem
/// encosto em si mesmos). As linhas vêm de [`distribuir`] sobre a altura do contorno no plano
/// local. Cada linha é cortada pelo interior, retirando-se as regiões proibidas (aresta, cunha e
/// abertura); os trechos com comprimento de pelo menos o mínimo efetivo viram barras. Se alguma
/// barra com as dobras passa de 12 m e há emenda, a direção é refeita com a largura de 2Ø e cada
/// barra longa sai em peças emendadas. As barras de linhas seguidas com o mesmo início, a mesma
/// cota e as mesmas pontas formam um grupo.
///
/// # Errors
/// `ValorInvalido` para valor não finito, cobrimento, diâmetro ou traspasse não positivos,
/// comprimento mínimo negativo, direção não unitária ou regra inválida; `ContornoInvalido` e
/// `AberturaInvalida(i)` pela limpeza; `ContornoCruzado` e `AberturaCruzada(i)` pela simplicidade;
/// `NaoCabe` quando a peça não comporta a barra; `EmendaNaoCabe` quando cabe uma barra, mas não
/// duas lado a lado na emenda; `Traspasse` quando o traspasse, ou a perna, é grande demais;
/// `MuitasBarras` acima de 10 000 linhas ou de [`MAX_BARRAS_MALHA`] barras.
pub fn barras_da_direcao(
    contorno: &[Ponto2],
    aberturas: &[Vec<Ponto2>],
    pedido: &PedidoDirecao,
) -> Result<BarrasDaDirecao, ErroMalha> {
    validar_direcao(pedido)?;
    let (c, ccw) = limpar(contorno).map_err(|_| ErroMalha::ContornoInvalido)?;
    let mut furos: Vec<(Vec<Ponto2>, bool)> = Vec::with_capacity(aberturas.len());
    for (i, f) in aberturas.iter().enumerate() {
        let limpo = limpar(f).map_err(|_| ErroMalha::AberturaInvalida(i))?;
        furos.push(limpo);
    }
    if !simples(&c) {
        return Err(ErroMalha::ContornoCruzado);
    }
    for (i, (f, _)) in furos.iter().enumerate() {
        if !simples(f) {
            return Err(ErroMalha::AberturaCruzada(i));
        }
    }

    let o = *c.first().ok_or(ErroMalha::ContornoInvalido)?;
    let (ca, sa) = (pedido.direcao.x, pedido.direcao.y);
    let loc = |p: Ponto2| {
        let dx = p.x - o.x;
        let dy = p.y - o.y;
        Ponto2::novo(dx * ca + dy * sa, -dx * sa + dy * ca)
    };
    let c_loc: Vec<Ponto2> = c.iter().map(|p| loc(*p)).collect();
    let furos_loc: Vec<(Vec<Ponto2>, bool)> = furos
        .iter()
        .map(|(f, f_ccw)| (f.iter().map(|p| loc(*p)).collect(), *f_ccw))
        .collect();
    let dobras = Dobras {
        borda: pedido.dobra_borda,
        abertura: pedido.dobra_abertura,
    };
    let diametro = pedido.diametro_cm;
    let cobr = pedido.cobrimento_cm;
    let lmin = pedido.comprimento_minimo_cm;

    let primeira = passada(
        &c_loc,
        ccw,
        &furos_loc,
        diametro,
        cobr,
        pedido.regra,
        lmin,
        dobras,
    )?;
    let longa = primeira.segmentos.iter().any(|s| {
        s.comprimento + dobras.de(s.ponta0).acrescimo_cm + dobras.de(s.ponta1).acrescimo_cm
            > BARRA_MAXIMA_CM + tol::FOLGA_ARREDONDAMENTO_CORTE
    });

    let mut emendas: u32 = 0;
    let mut centros: BTreeMap<u32, Vec<f64>> = BTreeMap::new();
    let mut traspasse_usado = 0.0;
    let (r, pecas) = match pedido.emenda {
        Some(emenda) if longa => {
            // Traspasse com dois centésimos, como o protótipo; as pontas não podem caber nele.
            let traspasse = centesimos(emenda.traspasse_cm) / 100.0;
            if traspasse <= 0.0 {
                return Err(ErroMalha::ValorInvalido);
            }
            for dobra in [dobras.borda, dobras.abertura] {
                if BARRA_MAXIMA_CM - dobra.acrescimo_cm
                    < (2.0 * traspasse).max(traspasse + dobra.ajuste_cm) + 2.0 * traspasse
                {
                    return Err(ErroMalha::Traspasse);
                }
            }
            // Segunda passada com a largura de 2Ø: cabe uma barra, mas duas lado a lado não.
            let segunda = passada(
                &c_loc,
                ccw,
                &furos_loc,
                2.0 * diametro,
                cobr,
                pedido.regra,
                lmin,
                dobras,
            )
            .map_err(|erro| match erro {
                ErroMalha::NaoCabe => ErroMalha::EmendaNaoCabe,
                outro => outro,
            })?;
            let pecas = expandir(
                &segunda.segmentos,
                traspasse,
                emenda.alternada,
                diametro,
                dobras,
                &mut emendas,
                &mut centros,
            )?;
            traspasse_usado = traspasse;
            (segunda, pecas)
        }
        _ => {
            let pecas = primeira
                .segmentos
                .iter()
                .map(|s| Peca {
                    linha: s.linha,
                    w: s.w,
                    t0: s.t0,
                    comprimento: s.comprimento,
                    ponta0: s.ponta0,
                    ponta1: s.ponta1,
                    salto: 1,
                })
                .collect();
            (primeira, pecas)
        }
    };

    let coincidentes = match pedido.emenda {
        Some(emenda) if emenda.alternada => emendas_coincidentes(&centros, traspasse_usado),
        _ => 0,
    };
    let mais_da_metade_na_secao = contagem_nas_secoes(&r.segmentos, &centros, traspasse_usado)
        .into_iter()
        .any(|(emendadas, barras)| proporcao(emendadas, barras) == Proporcao::AcimaDeMetade);
    let grupos = agrupar(&pecas, r.passo, r.linhas)
        .into_iter()
        .map(|g| GrupoDeBarras {
            primeira_linha: g.primeira,
            n: g.n,
            w_cm: g.w,
            t0_cm: g.t0,
            comprimento_cm: g.comprimento,
            ponta_inicio: g.ponta0,
            ponta_fim: g.ponta1,
            salto: g.salto,
        })
        .collect();
    Ok(BarrasDaDirecao {
        origem_local: o,
        linhas: r.linhas,
        passo_cm: r.passo,
        grupos,
        curtos: r.curtos,
        linhas_vazias: r.vazias,
        emendas,
        emendas_coincidentes: coincidentes,
        mais_da_metade_na_secao,
        barra_longa: longa,
    })
}

/// Direção unitária `(cos, sen)` do ângulo, com `tol::ANGULO` exato: seno ou cosseno de módulo
/// até essa tolerância vira 0, e o outro vira ±1.
fn direcao_do_angulo(angulo: f64) -> (f64, f64) {
    let (c0, s0) = (angulo.cos(), angulo.sin());
    if c0.abs() <= tol::ANGULO {
        (0.0, s0.signum())
    } else if s0.abs() <= tol::ANGULO {
        (c0.signum(), 0.0)
    } else {
        (c0, s0)
    }
}

/// Vetor 3D a partir do vetor de `[f64; 3]`.
fn vetor(a: [f64; 3]) -> Vetor3 {
    let [x, y, z] = a;
    Vetor3::novo(x, y, z)
}

/// Combinação linear de vetores 3D.
fn comb(termos: &[(f64, Vetor3)]) -> Vetor3 {
    termos
        .iter()
        .fold(Vetor3::novo(0.0, 0.0, 0.0), |acc, &(k, v)| {
            Vetor3::novo(acc.x + k * v.x, acc.y + k * v.y, acc.z + k * v.z)
        })
}

/// Vetor 3D para `[f64; 3]`.
fn arranjo(v: Vetor3) -> [f64; 3] {
    [v.x, v.y, v.z]
}

/// Confere o pedido da malha antes de calcular: números finitos (inclusive a origem do plano e o
/// ângulo), cobrimento, diâmetro e espessura positivos, comprimento mínimo não negativo, perna
/// positiva quando dada e plano com `u` e `v` unitários e perpendiculares.
fn validar_malha(pedido: &PedidoMalha, plano: &PlanoMalha) -> Result<(), ErroMalha> {
    let [ux, uy, uz] = plano.u;
    let [vx, vy, vz] = plano.v;
    let [ox, oy, oz] = plano.origem_m;
    let u = Vetor3::novo(ux, uy, uz);
    let v = Vetor3::novo(vx, vy, vz);
    let finitos = [ox, oy, oz, ux, uy, uz, vx, vy, vz]
        .iter()
        .all(|x| x.is_finite())
        && pedido.angulo_rad.is_none_or(f64::is_finite)
        && pedido.cobrimento_cm.is_finite()
        && pedido.espessura_cm.is_finite()
        && pedido.comprimento_minimo_cm.is_finite()
        && pedido.perna_cm.is_none_or(f64::is_finite);
    let positivos = pedido.cobrimento_cm > 0.0
        && pedido.espessura_cm > 0.0
        && pedido.comprimento_minimo_cm >= 0.0
        && pedido.perna_cm.is_none_or(|p| p > 0.0);
    let unitarios = (u.comprimento() - 1.0).abs() <= tol::HV
        && (v.comprimento() - 1.0).abs() <= tol::HV
        && u.escalar(v).abs() <= tol::HV;
    if finitos && positivos && unitarios {
        Ok(())
    } else {
        Err(ErroMalha::ValorInvalido)
    }
}

/// Dobra de uma ponta: o motor dobra a perna (com 100 cm do lado seguinte) a 90°. O acréscimo é o
/// comprimento do eixo menos 100 cm; o ajuste, o raio do eixo mais Ø/2.
fn dobra_da_ponta(bitola: Bitola, aco: Aco, perna_cm: f64) -> Result<DobraDaPonta, ErroMalha> {
    let raio = formato::raio_eixo_cm(bitola, aco, UsoDobra::Barra).map_err(ErroMalha::Formato)?;
    let diametro = bitola.diametro_cm();
    let receita = Receita {
        cotas_cm: vec![perna_cm, 100.0],
        desvios_rad: vec![FRAC_PI_2],
        gancho_inicio: None,
        gancho_fim: None,
    };
    let eixo = formato::eixo_plano(&receita, raio, diametro).map_err(ErroMalha::Formato)?;
    Ok(DobraDaPonta {
        acrescimo_cm: eixo.comprimento_cm - 100.0,
        ajuste_cm: raio + diametro / 2.0,
    })
}

/// Armadura de área: barras das duas direções nas faces pedidas, como conjuntos modelados
/// (protótipo `armar`). A ordem dos conjuntos é a do protótipo: direção 1 (face do contorno,
/// depois a oposta), depois a direção 2.
///
/// A direção 1 passa por [`direcao_alinhada`] (ângulo ou lado mais comprido), e a direção 2 é a
/// esquerda dela. O número total de barras é conferido antes de montar os conjuntos; cada direção
/// para antes da seguinte se já estourou. Todo conjunto dobrado passa pelo motor de formatos
/// (`formato::eixo_plano`), que confere a receita.
///
/// # Errors
/// `ValorInvalido` para os números do pedido (cobrimento, espessura, perna, plano unitário);
/// `EspessuraInsuficiente` quando as camadas não cabem na espessura; os erros de
/// [`barras_da_direcao`]; `MuitasBarras` acima de [`MAX_BARRAS_MALHA`]; `Formato` pela receita de
/// uma dobra ou de um conjunto dobrado (perna que não comporta a própria dobra).
pub fn armar(pedido: &PedidoMalha, plano: &PlanoMalha) -> Result<Malha, ErroMalha> {
    validar_malha(pedido, plano)?;
    let c = pedido.cobrimento_cm;
    let e = pedido.espessura_cm;
    let mut dirs: Vec<DirecaoMalha> = vec![pedido.direcao_1];
    if let Some(d2) = pedido.direcao_2 {
        dirs.push(d2);
    }
    let soma: f64 = dirs.iter().map(|d| d.bitola.diametro_cm()).sum();
    let camadas = if pedido.faces == FacesDaMalha::Ambas {
        2.0
    } else {
        1.0
    };
    if e < 2.0 * c + soma * camadas - tol::COMPRIMENTO {
        return Err(ErroMalha::EspessuraInsuficiente);
    }

    let ext = if dirs.len() == 2 && pedido.externa_e_a_2 {
        1
    } else {
        0
    };
    let diam_ext = dirs.get(ext).map_or(0.0, |d| d.bitola.diametro_cm());
    let faces_lista: Vec<bool> = match pedido.faces {
        FacesDaMalha::Contorno => vec![false],
        FacesDaMalha::Oposta => vec![true],
        FacesDaMalha::Ambas => vec![false, true],
    };
    let faces_n = u64::try_from(faces_lista.len()).unwrap_or(u64::MAX);

    let pedida = pedido.angulo_rad.map(|a| {
        let (ca, sa) = direcao_do_angulo(a);
        Vetor2::novo(ca, sa)
    });
    let d1 = direcao_alinhada(&pedido.contorno, pedida)?;
    let vetores = [d1, Vetor2::novo(-d1.y, d1.x)];

    let mut barras: Vec<BarrasDaDirecao> = Vec::with_capacity(dirs.len());
    let mut total: u64 = 0;
    for (i, (dir, vetor)) in dirs.iter().zip(vetores).enumerate() {
        let diam = dir.bitola.diametro_cm();
        let fora = c + if i == ext { 0.0 } else { diam_ext };
        let perna = pedido.perna_cm.unwrap_or(e - c - fora);
        let dobra_borda = if pedido.dobra_na_borda {
            dobra_da_ponta(dir.bitola, pedido.aco, perna)?
        } else {
            DobraDaPonta::default()
        };
        let dobra_abertura = if pedido.dobra_na_abertura {
            dobra_da_ponta(dir.bitola, pedido.aco, perna)?
        } else {
            DobraDaPonta::default()
        };
        let pedido_dir = PedidoDirecao {
            direcao: vetor,
            cobrimento_cm: c,
            diametro_cm: diam,
            regra: dir.regra,
            comprimento_minimo_cm: pedido.comprimento_minimo_cm,
            dobra_borda,
            dobra_abertura,
            emenda: dir.traspasse_cm.map(|t| Emenda {
                traspasse_cm: t,
                alternada: pedido.emendas_alternadas,
            }),
        };
        let bar = barras_da_direcao(&pedido.contorno, &pedido.aberturas, &pedido_dir)?;
        let por_face: u64 = bar.grupos.iter().map(|g| u64::from(g.n)).sum();
        total = total.saturating_add(por_face.saturating_mul(faces_n));
        if total > u64::from(MAX_BARRAS_MALHA) {
            return Err(ErroMalha::MuitasBarras);
        }
        barras.push(bar);
    }

    let origem = vetor(plano.origem_m);
    let u = vetor(plano.u);
    let v = vetor(plano.v);
    let normal = u.vetorial(v);
    let fundo = if plano.fundo_segue_uxv { 1.0 } else { -1.0 };
    let q0 = comb(&[(fundo, normal)]);
    let mut conjuntos: Vec<ConjuntoDaMalha> = Vec::new();
    let mut resumos: Vec<ResumoDirecao> = Vec::with_capacity(barras.len());
    for (i, ((dir, bar), vetor)) in dirs
        .iter()
        .zip(barras.iter())
        .zip(vetores.iter().copied())
        .enumerate()
    {
        let segunda = i == 1;
        // Direção do eixo x e da normal n (esquerda da direção) no plano 3D.
        let (ci, si) = (vetor.x, vetor.y);
        let d3 = comb(&[(ci, u), (si, v)]);
        let n3 = comb(&[(-si, u), (ci, v)]);
        let diam = dir.bitola.diametro_cm();
        let fora = c + if i == ext { 0.0 } else { diam_ext };
        let perna = pedido.perna_cm.unwrap_or(e - c - fora);
        let raio = formato::raio_eixo_cm(dir.bitola, pedido.aco, UsoDobra::Barra)
            .map_err(ErroMalha::Formato)?;
        let passo_dir = bar.passo_cm;
        for &oposta in &faces_lista {
            let q = if oposta { comb(&[(-1.0, q0)]) } else { q0 };
            let base0 = if oposta { e } else { 0.0 };
            for g in &bar.grupos {
                let dobra_ponta = |p: PontaDaBarra| match p {
                    PontaDaBarra::Borda => pedido.dobra_na_borda,
                    PontaDaBarra::Abertura => pedido.dobra_na_abertura,
                    PontaDaBarra::Emenda => false,
                };
                let di = dobra_ponta(g.ponta_inicio);
                let df = dobra_ponta(g.ponta_fim);
                let l = g.comprimento_cm;
                let ponto = |t: f64, prof: f64| {
                    comb(&[
                        (1.0, origem),
                        (0.01 * bar.origem_local.x, u),
                        (0.01 * bar.origem_local.y, v),
                        (0.01 * t, d3),
                        (0.01 * g.w_cm, n3),
                        (0.01 * base0, q0),
                        (0.01 * prof, q),
                    ])
                };
                let (inicio, x, anda, cotas) = if !di && !df {
                    (ponto(g.t0_cm, fora + diam / 2.0), d3, None, vec![l])
                } else {
                    let x = comb(&[(-1.0, q)]);
                    let (inicio, anda) = if di {
                        (ponto(g.t0_cm + diam / 2.0, fora + perna), d3)
                    } else {
                        (
                            ponto(g.t0_cm + l - diam / 2.0, fora + perna),
                            comb(&[(-1.0, d3)]),
                        )
                    };
                    let mut cotas = vec![perna, l];
                    if di && df {
                        cotas.push(perna);
                    }
                    (inicio, x, Some(anda), cotas)
                };
                let y = n3.vetorial(x);
                let s = match anda {
                    None => 0.0,
                    Some(a) => {
                        if a.escalar(y) > 0.0 {
                            1.0
                        } else {
                            -1.0
                        }
                    }
                };
                let desvios = vec![s * FRAC_PI_2; cotas.len().saturating_sub(1)];
                let receita = Receita {
                    cotas_cm: cotas,
                    desvios_rad: desvios,
                    gancho_inicio: None,
                    gancho_fim: None,
                };
                if anda.is_some() {
                    formato::eixo_plano(&receita, raio, diam).map_err(ErroMalha::Formato)?;
                }
                let passo_conjunto = if g.n > 1 {
                    f64::from(g.salto) * passo_dir
                } else {
                    0.0
                };
                conjuntos.push(ConjuntoDaMalha {
                    oposta,
                    segunda_direcao: segunda,
                    novo: NovoConjunto {
                        aco: pedido.aco,
                        bitola: dir.bitola,
                        uso: UsoDobra::Barra,
                        receita,
                        origem_m: arranjo(inicio),
                        eixo_x: arranjo(x),
                        eixo_y: arranjo(y),
                        distribuicao: Distribuicao {
                            inicio_cm: 0.0,
                            passo_cm: passo_conjunto,
                            n: g.n,
                        },
                        cobrimento_cm: c,
                    },
                });
            }
        }
        let barras_por_face: u32 = bar.grupos.iter().map(|g| g.n).sum();
        resumos.push(ResumoDirecao {
            segunda_direcao: segunda,
            linhas: bar.linhas,
            passo_cm: passo_dir,
            barras_por_face,
            curtos_por_face: bar.curtos,
            linhas_vazias: bar.linhas_vazias,
            emendas_por_face: bar.emendas,
            coincidentes_por_face: bar.emendas_coincidentes,
            mais_da_metade_na_secao: bar.mais_da_metade_na_secao,
            barra_longa: bar.barra_longa,
        });
    }
    Ok(Malha { conjuntos, resumos })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn dobra_da_ponta_tem_ajuste_de_raio_mais_meio_diametro() {
        let raio =
            formato::raio_eixo_cm(Bitola::D12_5, Aco::CA50, UsoDobra::Barra).unwrap_or(f64::NAN);
        let ajuste =
            dobra_da_ponta(Bitola::D12_5, Aco::CA50, 30.0).map_or(f64::NAN, |d| d.ajuste_cm);
        assert!(
            (ajuste - (raio + 0.625)).abs() <= 0.000_000_001,
            "{ajuste} != raio + Ø/2"
        );
    }

    #[test]
    fn ajuste_da_dobra_maior_que_o_traspasse_pesa_na_ultima_peca() {
        // T1 N01: traspasse 12 e ajuste da dobra 30 (Ø40). A peça que sobra tem de ter
        // traspasse + ajuste = 42 cm, e não 2 × traspasse = 24 cm; a penúltima cede os 12 cm.
        let dobra = DobraDaPonta {
            acrescimo_cm: 30.0,
            ajuste_cm: 30.0,
        };
        let pecas = dividir(1218.0, 12.0, DobraDaPonta::default(), dobra).expect("pecas");
        assert_eq!(pecas, vec![(0.0, 1188.0), (1176.0, 42.0)]);
    }

    #[test]
    fn linhas_coincidentes_so_com_distancia_abaixo_do_limite_menos_um_centesimo() {
        // Com traspasse 60 o limite é 1,2 × 60 − 0,01 = 71,99 cm: 71,995 não coincide; 71,98 coincide
        // nas duas linhas (cada uma vê a outra).
        let mut centros: BTreeMap<u32, Vec<f64>> = BTreeMap::new();
        centros.insert(0, vec![100.0]);
        centros.insert(1, vec![100.0 + 71.995]);
        assert_eq!(emendas_coincidentes(&centros, 60.0), 0);
        centros.insert(1, vec![100.0 + 71.98]);
        assert_eq!(emendas_coincidentes(&centros, 60.0), 2);
    }

    /// Sorteio congruente de 64 bits, fixo: a mesma sequência a cada rodada, sem `rand`.
    struct Sorteio(u64);

    impl Sorteio {
        fn prox(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            self.0 >> 33
        }

        /// Inteiro em `[a, b]`.
        fn entre(&mut self, a: u64, b: u64) -> u64 {
            a + self.prox() % (b - a + 1)
        }
    }

    #[test]
    fn contagem_nas_secoes_igual_a_direta() {
        // Conta escrita do jeito direto (laço duplo, só aqui): a faixa é aberta e o trecho é
        // fechado, como na contagem por fronteiras.
        let mut sorteio = Sorteio(20_261_228);
        let mut testadas = 0u32;
        let mut acima = 0u32;
        for _ in 0..300 {
            let linhas = sorteio.entre(1, 25) as u32;
            let alternada = sorteio.prox().is_multiple_of(2);
            let traspasse = sorteio.entre(30, 300) as f64;
            let acrescimo = [0.0, 40.0, 250.0][sorteio.entre(0, 2) as usize];
            let dobras = Dobras {
                borda: DobraDaPonta {
                    acrescimo_cm: acrescimo,
                    ajuste_cm: acrescimo / 40.0,
                },
                abertura: DobraDaPonta::default(),
            };
            let mut segmentos: Vec<Segmento> = Vec::new();
            for k in 0..linhas {
                let mut t0 = 0.0;
                for _ in 0..sorteio.entre(1, 3) {
                    t0 += sorteio.entre(1, 200) as f64;
                    let comprimento = sorteio.entre(30, 3030) as f64;
                    segmentos.push(Segmento {
                        linha: k,
                        w: f64::from(k) * 10.0,
                        t0,
                        comprimento,
                        ponta0: PontaDaBarra::Borda,
                        ponta1: PontaDaBarra::Borda,
                    });
                    t0 += comprimento;
                }
            }
            let mut emendas = 0u32;
            let mut centros: BTreeMap<u32, Vec<f64>> = BTreeMap::new();
            if expandir(
                &segmentos,
                traspasse,
                alternada,
                1.0,
                dobras,
                &mut emendas,
                &mut centros,
            )
            .is_err()
            {
                continue;
            }
            testadas += 1;
            let obtido = contagem_nas_secoes(&segmentos, &centros, traspasse);
            let limite = AFASTAMENTO_EMENDA * traspasse - CASA_CENTESIMO_CM;
            let mut direto: Vec<(u32, u32)> = Vec::new();
            for cs in centros.values() {
                for &x in cs {
                    let mut em_n = 0u32;
                    let mut total = 0u32;
                    for k in centros.keys() {
                        let faixa = centros[k].iter().any(|&c| c - limite < x && x < c + limite);
                        let trecho = segmentos
                            .iter()
                            .any(|s| s.linha == *k && s.t0 <= x && x <= s.t0 + s.comprimento);
                        em_n += u32::from(faixa);
                        total += u32::from(faixa || trecho);
                    }
                    direto.push((em_n, total));
                }
            }
            assert_eq!(obtido, direto, "malha {testadas}");
            acima += obtido
                .iter()
                .filter(|&&(e, b)| proporcao(e, b) == Proporcao::AcimaDeMetade)
                .count() as u32;
        }
        assert!(testadas >= 200, "malhas testadas: {testadas}");
        assert!(acima > 100, "seções acima da metade: {acima}");
    }

    #[test]
    fn contagem_no_empate_exato() {
        // Trecho fechado e faixa aberta que se encontram no mesmo ponto: cada linha conta uma vez,
        // e só se o ponto é dela. Tudo em quartos de cm, com o limite exato em binário.
        let mut r = Sorteio(77);
        let (mut secoes, mut empates) = (0u32, 0u32);
        for _ in 0..4_000 {
            let limite = r.entre(4, 80) as f64 / 4.0;
            let traspasse = (limite + CASA_CENTESIMO_CM) / AFASTAMENTO_EMENDA;
            if (AFASTAMENTO_EMENDA * traspasse - CASA_CENTESIMO_CM - limite).abs() > 0.0 {
                continue;
            }
            let mut segmentos: Vec<Segmento> = Vec::new();
            let mut centros: BTreeMap<u32, Vec<f64>> = BTreeMap::new();
            for linha in 0..r.entre(1, 14) as u32 {
                let mut t0 = 0.0;
                for _ in 0..r.entre(1, 4) {
                    t0 += r.entre(1, 60) as f64 / 4.0;
                    let quartos = r.entre(4, 200);
                    let comprimento = quartos as f64 / 4.0;
                    segmentos.push(Segmento {
                        linha,
                        w: 0.0,
                        t0,
                        comprimento,
                        ponta0: PontaDaBarra::Borda,
                        ponta1: PontaDaBarra::Borda,
                    });
                    let da_linha = centros.entry(linha).or_default();
                    for _ in 0..r.entre(0, 2) {
                        da_linha.push(t0 + r.entre(0, quartos) as f64 / 4.0);
                    }
                    t0 += comprimento;
                }
            }
            let mut direto: Vec<(u32, u32)> = Vec::new();
            for &x in centros.values().flatten() {
                let (mut emendadas, mut barras) = (0u32, 0u32);
                for (linha, cs) in &centros {
                    let faixa = cs.iter().any(|c| (x - c).abs() < limite);
                    let trecho = segmentos
                        .iter()
                        .any(|s| s.linha == *linha && s.t0 <= x && x <= s.t0 + s.comprimento);
                    empates += u32::from(cs.iter().any(|c| ((x - c).abs() - limite).abs() <= 0.0));
                    emendadas += u32::from(faixa);
                    barras += u32::from(faixa || trecho);
                }
                direto.push((emendadas, barras));
            }
            secoes += u32::try_from(direto.len()).expect("seções");
            assert_eq!(
                contagem_nas_secoes(&segmentos, &centros, traspasse),
                direto,
                "limite {limite}, centros {centros:?}"
            );
        }
        assert!(secoes > 10_000 && empates > 1_000, "{secoes} {empates}");
    }
}

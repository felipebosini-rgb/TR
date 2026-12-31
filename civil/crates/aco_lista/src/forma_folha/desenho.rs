//! Desenho de cada vista na folha (D1 a D13 do contrato 2C2): traços de cada vista (linhas visíveis
//! emendadas pela G8, tracejado das ocultas, hachura com o D5), cotas nativas, Ø, eixos, marcas de
//! corte com seta e letra (D8), setas das vistas na planta (D9), teto na frontal (D10), títulos (D11),
//! norte (D12) e pontos de locação (D13).
//!
//! Tudo em mm do referencial do desenho (origem no canto da caixa do `DesenhoCotado`). Os traços que
//! vêm da 2B (`tracos`, `letras`, `marcas`, `diametros`) já estão em mm desse referencial; as vistas
//! (`visiveis`, `cadeias_ocultas`, `regioes`) estão em metros e passam por `m`. A colisão de letras e
//! setas é conferida contra o que já está posto (`toca`), com as folgas do contrato.

use std::f64::consts::{FRAC_1_SQRT_2, PI};

use civil_base::tol::{DEGENERADO_FOLHA_MM, FOLHA_MM};

use crate::forma_cotas::{
    DesenhoCotado, DesenhoDaFolha, LARG_DIAMETRO, LugarDaCota, Origem, TipoDeTraco, cotar,
};
use crate::forma_vista::plano::{cadeias, dentro_par_impar};
use crate::forma_vista::{PecaForma, Referencial, VistaDaPeca};

use super::traco::{dist, tracejado, traco_ponto};
use super::{
    ALT_MARCA_MM, ALT_TEXTO_MM, AncoraForma, Elemento, ErroFormaFolha, LARG, LARG_NOTA,
    LARG_TITULO, P2, Pena, Pronta, Tipo, VistasProntas,
};

/// Haste da marca de corte (D8), em mm: a seta vai de `t − 8·olhar` a `t − 4·olhar`.
const HASTE_MARCA_MM: f64 = 8.0;
/// Ponta cheia da marca de corte e da seta de vista (D8, D9), em mm.
const PONTA_MARCA_MM: f64 = 4.0;
/// Letra da marca de corte e da seta de vista (D8, D9), a partir de `t`: centrada em `t − 11·olhar`.
const LETRA_MARCA_MM: f64 = 11.0;
/// Ponta do Ø (D7), em mm.
const PONTA_DIAMETRO_MM: f64 = 2.5;
/// Quanto o número da cota se afasta da linha, para fora, em mm (D6), nos lugares «linha» e «prolongada».
const DESLOCAMENTO_NUMERO_MM: f64 = 0.1;
/// Folga da caixa de letra até a hachura, em mm (D5).
const FOLGA_HACHURA_MM: f64 = 0.5;
/// Distância da seta da vista até a caixa do desenho, em mm (D9).
const DISTANCIA_SETA_MM: f64 = 3.0;
/// Folga da seta com letra até o que já está posto, em mm (D9).
const FOLGA_SETA_MM: f64 = 1.0;
/// Folga da letra de locação até o que já está posto, em mm (D13).
const FOLGA_LOCACAO_MM: f64 = 0.5;
/// Distância entre a caixa do desenho e o título, em mm (D11): ESC. 4 mm, título 4 + 2,5 + 2 mm.
const ESPACO_ESCALA_MM: f64 = 4.0;
/// Espaço entre a linha da escala e o título, em mm (D11).
const ESPACO_TITULO_MM: f64 = 2.0;
/// Haste do norte (D12), em mm, centrada em `c`.
const HASTE_NORTE_MM: f64 = 12.0;
/// Distância da letra «N» à ponta do norte, em mm (D12).
const LETRA_NORTE_MM: f64 = 3.0;
/// Comprimento de cada braço da cruz de locação (D13), em mm.
const CRUZ_LOCACAO_MM: f64 = 3.0;
/// Distâncias das letras de locação ao ponto, em mm (D13, M1): de 5 em 3 mm, até achar lugar livre.
const DISTANCIAS_LOCACAO_MM: [f64; 13] = [
    5.0, 8.0, 11.0, 14.0, 17.0, 20.0, 23.0, 26.0, 29.0, 32.0, 35.0, 38.0, 41.0,
];
/// Direções das letras de locação, em graus (D13).
const DIRECOES_LOCACAO_GRAUS: [f64; 8] = [45.0, 135.0, 225.0, 315.0, 0.0, 90.0, 180.0, 270.0];
/// Distância da linha do teto abaixo da caixa da frontal, em mm (D10).
const FOLGA_TETO_MM: f64 = 3.0;
/// Perna de cada «V» do teto, em mm (D10).
const PERNA_TETO_MM: f64 = 2.5;
/// Distância entre os dois «V» do teto, em mm (D10).
const ESPACO_TETO_MM: f64 = 1.5;
/// Largura de referência das letras do norte e do título, em mm (D12, para a conta do canto).
const RECUO_NORTE_MM: f64 = 8.0;
/// Altura do norte acima da caixa sem título, em mm (D12).
const ALTURA_NORTE_MM: f64 = 12.0;
/// Folga entre o norte e o título, em mm (D12).
const FOLGA_TITULO_NORTE_MM: f64 = 12.0;
/// Passo, em mm, com que o traço grosso de uma ponta de corte se alonga para fora (I3).
const PASSO_MARCA_MM: f64 = 6.0;
/// Número máximo de passos de alongamento de uma ponta de corte (I3).
const PASSOS_MARCA: usize = 6;
/// Quanto a extensão de uma cota passa da linha de cota, em mm (M2).
const PASSA_COTA_MM: f64 = 1.5;

/// Desenho montado, antes da folha.
#[derive(Debug, Clone)]
pub(crate) struct Montado {
    /// Identificador (D1).
    pub(crate) id: String,
    /// Título com a letra (D3).
    pub(crate) titulo: String,
    /// Caixa de tudo que o desenho tem, `[x0, y0, x1, y1]`, no referencial do desenho.
    pub(crate) caixa: [f64; 4],
    /// Elementos no referencial do desenho.
    pub(crate) elementos: Vec<Elemento>,
    /// Ø sem rótulo por falta de lugar (aviso E3).
    pub(crate) sem_rotulo: Vec<String>,
}

impl Montado {
    /// Largura e altura da caixa, em mm.
    pub(crate) fn tamanho(&self) -> P2 {
        [self.caixa[2] - self.caixa[0], self.caixa[3] - self.caixa[1]]
    }
}

/// Coordenada `k` de um ponto (0 é x, 1 é y).
fn cc(p: P2, k: usize) -> f64 {
    if k == 0 { p[0] } else { p[1] }
}

/// Ponto com a coordenada `k` igual a `u` e a outra igual a `v`.
fn no_eixo(k: usize, u: f64, v: f64) -> P2 {
    if k == 0 { [u, v] } else { [v, u] }
}

/// Produto escalar de vetores de 3 componentes.
fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Vetor unitário (ou `[0, 1]` se nulo: nunca entra em pânico).
fn unit(v: P2) -> P2 {
    let l = v[0].hypot(v[1]);
    if l > DEGENERADO_FOLHA_MM {
        [v[0] / l, v[1] / l]
    } else {
        [0.0, 1.0]
    }
}

/// Tangente de 15 graus: metade da ponta de 30 graus.
fn tan15() -> f64 {
    (PI / 12.0).tan()
}

/// Ponta cheia de `comp` mm e 30 graus: a ponta em `tip`, a base a `comp` mm dela no sentido `tras`
/// (vetor unitário que aponta da ponta para trás, ao longo da seta).
fn ponta_cheia(tip: P2, tras: P2, comp: f64) -> Vec<P2> {
    let lt = comp * tan15();
    let base = [tip[0] + comp * tras[0], tip[1] + comp * tras[1]];
    let perp = [-tras[1], tras[0]];
    vec![
        tip,
        [base[0] + lt * perp[0], base[1] + lt * perp[1]],
        [base[0] - lt * perp[0], base[1] - lt * perp[1]],
    ]
}

/// Largura de um texto com `fator` por letra, em mm: `caracteres · fator · altura`.
fn largura_com(valor: &str, altura: f64, fator: f64) -> f64 {
    valor.chars().count() as f64 * fator * altura
}

/// Largura de um título de desenho ou de quadro, em mm (`LARG_TITULO`, correção 2).
pub(crate) fn largura_titulo(valor: &str, altura: f64) -> f64 {
    largura_com(valor, altura, LARG_TITULO)
}

/// Largura de nota, letra, ESC., EL. ou Ø, em mm (`LARG_NOTA`, correção 2).
pub(crate) fn largura_nota(valor: &str, altura: f64) -> f64 {
    largura_com(valor, altura, LARG_NOTA)
}

/// Largura de um número de cota, em mm (`LARG`, que não muda com a correção 2).
pub(crate) fn largura_numero(valor: &str, altura: f64) -> f64 {
    largura_com(valor, altura, LARG)
}

/// Caixa `[x0, y0, x1, y1]` de um texto do desenho com a ancoragem e a direção dadas: título com `LARG_TITULO`
/// por letra, o resto com `LARG_NOTA`.
pub(crate) fn caixa_texto(
    ponto: P2,
    altura: f64,
    vertical: bool,
    ancora: AncoraForma,
    valor: &str,
    titulo: bool,
) -> [f64; 4] {
    let fator = if titulo { LARG_TITULO } else { LARG_NOTA };
    caixa_com_fator(ponto, altura, vertical, ancora, valor, fator)
}

/// Caixa de um texto para a colisão (`toca`): `LARG` por letra, e `LARG_DIAMETRO` no rótulo de Ø (I5 da
/// revisão B2), que a folha desenha com esse mesmo tamanho. As colisões das letras não mudam na correção 2.
fn caixa_colisao(
    ponto: P2,
    altura: f64,
    vertical: bool,
    ancora: AncoraForma,
    valor: &str,
) -> [f64; 4] {
    let fator = if valor.contains('Ø') {
        LARG_DIAMETRO
    } else {
        LARG
    };
    caixa_com_fator(ponto, altura, vertical, ancora, valor, fator)
}

fn caixa_com_fator(
    ponto: P2,
    altura: f64,
    vertical: bool,
    ancora: AncoraForma,
    valor: &str,
    fator: f64,
) -> [f64; 4] {
    let w = largura_com(valor, altura, fator);
    let [px, py] = ponto;
    if vertical {
        // linha de base vertical: os caracteres ficam à esquerda dela
        let (x0, x1) = match ancora {
            AncoraForma::MeioCentro => (px - altura / 2.0, px + altura / 2.0),
            _ => (px - altura, px),
        };
        let (y0, y1) = match ancora {
            AncoraForma::BaseEsquerda => (py, py + w),
            _ => (py - w / 2.0, py + w / 2.0),
        };
        [x0, y0, x1, y1]
    } else {
        let (x0, x1) = match ancora {
            AncoraForma::BaseEsquerda => (px, px + w),
            _ => (px - w / 2.0, px + w / 2.0),
        };
        let (y0, y1) = match ancora {
            AncoraForma::MeioCentro => (py - altura / 2.0, py + altura / 2.0),
            _ => (py, py + altura),
        };
        [x0, y0, x1, y1]
    }
}

/// Caixa centrada em `c`, com largura `w` e altura `h`.
fn caixa_centrada(c: P2, w: f64, h: f64) -> [f64; 4] {
    [
        c[0] - w / 2.0,
        c[1] - h / 2.0,
        c[0] + w / 2.0,
        c[1] + h / 2.0,
    ]
}

/// Caixa expandida em `f` por lado.
fn expandida(c: [f64; 4], f: f64) -> [f64; 4] {
    [c[0] - f, c[1] - f, c[2] + f, c[3] + f]
}

/// Caixa envolvente de um conjunto de pontos.
fn bbox_pontos<I: IntoIterator<Item = P2>>(pts: I) -> Option<[f64; 4]> {
    let mut c: Option<[f64; 4]> = None;
    for p in pts {
        c = Some(match c {
            None => [p[0], p[1], p[0], p[1]],
            Some(b) => [
                b[0].min(p[0]),
                b[1].min(p[1]),
                b[2].max(p[0]),
                b[3].max(p[1]),
            ],
        });
    }
    c
}

/// Caixa de tudo o que o desenho tem: `[0, w] × [0, h]` mais os elementos.
pub(crate) fn caixa_de(elementos: &[Elemento], w: f64, h: f64) -> [f64; 4] {
    let mut c = [0.0, 0.0, w, h];
    for e in elementos {
        for b in limites_de(e) {
            c = [
                c[0].min(b[0]),
                c[1].min(b[1]),
                c[2].max(b[2]),
                c[3].max(b[3]),
            ];
        }
    }
    c
}

/// Caixa de texto de um número de cota: 2,5 mm, centrado em `meio`; na vertical, girado.
fn caixa_texto_cota(meio: P2, texto: &str, eixo: u8) -> [f64; 4] {
    let w = largura_numero(texto, ALT_TEXTO_MM);
    if eixo == 0 {
        caixa_centrada(meio, w, ALT_TEXTO_MM)
    } else {
        caixa_centrada(meio, ALT_TEXTO_MM, w)
    }
}

/// Caixas de um elemento, para a caixa do desenho.
fn limites_de(e: &Elemento) -> Vec<[f64; 4]> {
    match e {
        Elemento::Linha { pontos, .. } | Elemento::Cheio { pontos, .. } => {
            bbox_pontos(pontos.iter().copied()).into_iter().collect()
        }
        Elemento::Texto {
            ponto,
            altura,
            vertical,
            ancora,
            valor,
            titulo,
        } => vec![caixa_texto(
            *ponto, *altura, *vertical, *ancora, valor, *titulo,
        )],
        Elemento::Hachura { fora, vazios } => {
            bbox_pontos(fora.iter().copied().chain(vazios.iter().flatten().copied()))
                .into_iter()
                .collect()
        }
        Elemento::Cota {
            eixo,
            a,
            b,
            linha,
            texto,
            meio,
        } => {
            let k = usize::from(*eixo);
            let pa = no_eixo(k, cc(*a, k), *linha);
            let pb = no_eixo(k, cc(*b, k), *linha);
            // M2: a extensão passa a linha de cota por 1,5 mm (para fora dos vãos)
            let alem = if *linha > 0.0 {
                *linha + PASSA_COTA_MM
            } else if *linha < 0.0 {
                *linha - PASSA_COTA_MM
            } else {
                0.0
            };
            let qa = no_eixo(k, cc(*a, k), alem);
            let qb = no_eixo(k, cc(*b, k), alem);
            let mut v: Vec<[f64; 4]> = bbox_pontos([*a, *b, pa, pb, qa, qb]).into_iter().collect();
            v.push(caixa_texto_cota(*meio, texto, *eixo));
            v
        }
    }
}

/// Segmentos de um elemento, para o teste de colisão.
fn segmentos(e: &Elemento) -> Vec<(P2, P2)> {
    let aberta = |pts: &[P2]| -> Vec<(P2, P2)> {
        pts.windows(2)
            .filter_map(|w| match w {
                [a, b] => Some((*a, *b)),
                _ => None,
            })
            .collect()
    };
    let fechada = |pts: &[P2]| -> Vec<(P2, P2)> {
        let mut v = aberta(pts);
        if let (Some(a), Some(b)) = (pts.first(), pts.last()) {
            v.push((*b, *a));
        }
        v
    };
    match e {
        Elemento::Linha {
            pontos, fechada: f, ..
        } => {
            if *f {
                fechada(pontos)
            } else {
                aberta(pontos)
            }
        }
        Elemento::Cheio { pontos, .. } => fechada(pontos),
        Elemento::Hachura { fora, vazios } => {
            let mut v = fechada(fora);
            for z in vazios {
                v.extend(fechada(z));
            }
            v
        }
        Elemento::Cota {
            eixo, a, b, linha, ..
        } => {
            let k = usize::from(*eixo);
            let pa = no_eixo(k, cc(*a, k), *linha);
            let pb = no_eixo(k, cc(*b, k), *linha);
            vec![(*a, pa), (*b, pb), (pa, pb)]
        }
        Elemento::Texto { .. } => Vec::new(),
    }
}

/// Caixas de texto de um elemento (letra ou número de cota), para a colisão.
fn textos_de(e: &Elemento) -> Vec<[f64; 4]> {
    match e {
        Elemento::Texto {
            ponto,
            altura,
            vertical,
            ancora,
            valor,
            ..
        } => vec![caixa_colisao(*ponto, *altura, *vertical, *ancora, valor)],
        Elemento::Cota {
            eixo, meio, texto, ..
        } => vec![caixa_texto_cota(*meio, texto, *eixo)],
        _ => Vec::new(),
    }
}

/// Sinal do produto vetorial (a→b, a→c).
fn orient(a: P2, b: P2, c: P2) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// Se os segmentos `ab` e `cd` se cruzam por dentro (cruzamento próprio).
fn cruza(a: P2, b: P2, c: P2, d: P2) -> bool {
    let d1 = orient(c, d, a);
    let d2 = orient(c, d, b);
    let d3 = orient(a, b, c);
    let d4 = orient(a, b, d);
    ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
}

/// Se o ponto está dentro da caixa (fronteira incluída).
fn dentro_caixa(p: P2, b: [f64; 4]) -> bool {
    p[0] >= b[0] && p[0] <= b[2] && p[1] >= b[1] && p[1] <= b[3]
}

/// Cantos da caixa, no sentido anti-horário.
fn cantos(b: [f64; 4]) -> [P2; 4] {
    [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]]
}

/// Se o segmento `pq` toca a caixa (uma ponta dentro, ou cruza uma aresta).
fn seg_toca_caixa(p: P2, q: P2, b: [f64; 4]) -> bool {
    if dentro_caixa(p, b) || dentro_caixa(q, b) {
        return true;
    }
    let c = cantos(b);
    let arestas = [(c[0], c[1]), (c[1], c[2]), (c[2], c[3]), (c[3], c[0])];
    arestas.iter().any(|(a, d)| cruza(p, q, *a, *d))
}

/// Se duas caixas se tocam ou se cruzam.
fn caixas_se_tocam(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3]
}

/// Arestas de um polígono fechado (a última ligada à primeira).
fn arestas_fechadas(poly: &[P2]) -> Vec<(P2, P2)> {
    let mut v: Vec<(P2, P2)> = poly
        .windows(2)
        .filter_map(|w| match w {
            [a, b] => Some((*a, *b)),
            _ => None,
        })
        .collect();
    if let (Some(a), Some(b)) = (poly.last(), poly.first()) {
        v.push((*a, *b));
    }
    v
}

/// Se a caixa `b` fica inteira dentro do polígono `poly`, sem tocar o contorno.
fn caixa_dentro_poligono(poly: &[P2], b: [f64; 4]) -> bool {
    let anel: Vec<Vec<P2>> = vec![poly.to_vec()];
    if !cantos(b).iter().all(|p| dentro_par_impar(&anel, *p)) {
        return false;
    }
    !arestas_fechadas(poly)
        .iter()
        .any(|(a, c)| seg_toca_caixa(*a, *c, b))
}

/// Se a caixa `b` toca o polígono `poly` (canto dentro dele, vértice dentro da caixa, ou aresta que a
/// cruza).
fn caixa_toca_poligono(poly: &[P2], b: [f64; 4]) -> bool {
    let anel: Vec<Vec<P2>> = vec![poly.to_vec()];
    if cantos(b).iter().any(|p| dentro_par_impar(&anel, *p)) {
        return true;
    }
    if poly.iter().any(|p| dentro_caixa(*p, b)) {
        return true;
    }
    arestas_fechadas(poly)
        .iter()
        .any(|(a, c)| seg_toca_caixa(*a, *c, b))
}

/// Se algum elemento já posto toca a caixa `b` (segmento ou texto).
pub(crate) fn toca(elementos: &[Elemento], b: [f64; 4]) -> bool {
    elementos.iter().any(|e| {
        segmentos(e).iter().any(|(p, q)| seg_toca_caixa(*p, *q, b))
            || textos_de(e).iter().any(|c| caixas_se_tocam(*c, b))
    })
}

/// Posição de um ponto de cota da 2B, em mm do desenho: `(posicao − canto) · f`.
fn pos_mm(dc: &DesenhoCotado, k: usize, idx: usize, f: f64) -> Option<f64> {
    dc.posicoes
        .get(k)
        .and_then(|v| v.get(idx))
        .map(|p| (p.posicao_m - cc(dc.canto_m, k)) * f)
}

/// Intervalo `[lo, hi]` que a cota `i` cobre no eixo dela, em mm do desenho.
fn intervalo_cota(dc: &DesenhoCotado, i: usize, f: f64) -> Option<(f64, f64)> {
    let c = dc.cotas.get(i)?;
    let k = usize::from(c.eixo);
    let a = pos_mm(dc, k, c.de, f)?;
    let b = pos_mm(dc, k, c.ate, f)?;
    Some((a.min(b), a.max(b)))
}

/// Intervalo `[lo, hi]` que as cotas de um eixo cobrem, em mm do desenho: o trecho da linha da cadeia
/// que as cotas nativas desenham (B1). `None` se o eixo não tem cota.
fn intervalo_cadeia(dc: &DesenhoCotado, k: usize, f: f64) -> Option<(f64, f64)> {
    let mut v: Option<(f64, f64)> = None;
    for (i, c) in dc.cotas.iter().enumerate() {
        if usize::from(c.eixo) != k {
            continue;
        }
        if let Some((lo, hi)) = intervalo_cota(dc, i, f) {
            v = Some(match v {
                None => (lo, hi),
                Some((a, b)) => (a.min(lo), b.max(hi)),
            });
        }
    }
    v
}

/// Partes de `[u0, u1]` que ficam fora de `[lo, hi]` (com a folga de `FOLHA_MM`).
fn partes_fora(u0: f64, u1: f64, lo: f64, hi: f64) -> Vec<(f64, f64)> {
    let (a, b) = (u0.min(u1), u0.max(u1));
    let mut v = Vec::new();
    if a < lo - FOLHA_MM {
        v.push((a, b.min(lo)));
    }
    if b > hi + FOLHA_MM {
        v.push((a.max(hi), b));
    }
    v.retain(|(p, q)| q - p > DEGENERADO_FOLHA_MM);
    v
}

/// Elementos de base de um desenho (D4 a D8): linhas, hachura, cotas, traços da 2B, Ø e marcas.
fn base(
    dc: &DesenhoCotado,
    vista: &VistaDaPeca,
    escala: f64,
    id: &str,
) -> (Vec<Elemento>, Vec<String>) {
    let f = 1000.0 / escala;
    let lo = dc.canto_m;
    // Vistas (metros, referencial da 2A) para o desenho (mm).
    let m = |p: P2| [(p[0] - lo[0]) * f, (p[1] - lo[1]) * f];
    let mut out: Vec<Elemento> = Vec::new();
    let mut avisos: Vec<String> = Vec::new();

    // D4: visíveis emendadas pela G8 (contínuas); ocultas em tracejado (T1).
    for cad in cadeias(&vista.visiveis) {
        let mut pts: Vec<P2> = cad.iter().map(|p| m(*p)).collect();
        let fecha = pts.len() >= 4
            && match (pts.first(), pts.last()) {
                (Some(a), Some(b)) => dist(*a, *b) <= FOLHA_MM,
                _ => false,
            };
        if fecha {
            pts.pop();
        }
        out.push(Elemento::Linha {
            pena: Pena::Visivel,
            pontos: pts,
            fechada: fecha,
        });
    }
    for cad in &vista.cadeias_ocultas {
        let pts: Vec<P2> = cad.iter().map(|p| m(*p)).collect();
        for tr in tracejado(&pts) {
            out.push(Elemento::Linha {
                pena: Pena::Oculta,
                pontos: tr,
                fechada: false,
            });
        }
    }

    // D4 e D5: cada região vira contorno (Corte) e hachura; letra inteira dentro vira vazio a mais.
    let caixas_letras: Vec<[f64; 4]> = dc.letras.iter().map(|l| l.caixa).collect();
    for reg in &vista.regioes {
        let fora: Vec<P2> = reg.fora.iter().map(|p| m(*p)).collect();
        if fora.len() < 3 {
            continue;
        }
        let vazios: Vec<Vec<P2>> = reg
            .vazios
            .iter()
            .map(|z| z.iter().map(|p| m(*p)).collect())
            .collect();
        out.push(Elemento::Linha {
            pena: Pena::Corte,
            pontos: fora.clone(),
            fechada: true,
        });
        for z in &vazios {
            out.push(Elemento::Linha {
                pena: Pena::Corte,
                pontos: z.clone(),
                fechada: true,
            });
        }
        let mut vz = vazios.clone();
        for c in &caixas_letras {
            let b = expandida(*c, FOLGA_HACHURA_MM);
            if caixa_dentro_poligono(&fora, b) && !vazios.iter().any(|z| caixa_toca_poligono(z, b))
            {
                vz.push(cantos(b).to_vec());
            }
        }
        out.push(Elemento::Hachura { fora, vazios: vz });
    }

    // D6: cotas nativas do CAD (extensões a partir da borda do desenho, linha, número).
    for c in &dc.cotas {
        let k = usize::from(c.eixo);
        let (Some(sa), Some(sb)) = (pos_mm(dc, k, c.de, f), pos_mm(dc, k, c.ate, f)) else {
            continue;
        };
        let base_linha = dc
            .tracos
            .iter()
            .find(|t| t.tipo == TipoDeTraco::Cota && t.origem == Origem::Cadeia(c.eixo))
            .map(|t| cc(t.a, 1 - k));
        let Some(base_linha) = base_linha else {
            continue;
        };
        let linha = if k == 0 {
            base_linha + c.linha_mm
        } else {
            base_linha - c.linha_mm
        };
        let centro = dc
            .letras
            .get(c.letra)
            .map(|l| {
                [
                    (l.caixa[0] + l.caixa[2]) / 2.0,
                    (l.caixa[1] + l.caixa[3]) / 2.0,
                ]
            })
            .unwrap_or([0.0, 0.0]);
        let meio = match c.lugar {
            LugarDaCota::Chamada => centro,
            LugarDaCota::Linha | LugarDaCota::Prolongada => {
                if k == 0 {
                    [centro[0], centro[1] + DESLOCAMENTO_NUMERO_MM]
                } else {
                    [centro[0] - DESLOCAMENTO_NUMERO_MM, centro[1]]
                }
            }
        };
        out.push(Elemento::Cota {
            eixo: c.eixo,
            a: no_eixo(k, sa, 0.0),
            b: no_eixo(k, sb, 0.0),
            linha,
            texto: c.texto.clone(),
            meio,
        });
    }

    // D6 (o resto): traços de origem `Cota` que a cota nativa não faz (prolongamento, chamada, referência).
    for t in &dc.tracos {
        match t.origem {
            Origem::Cadeia(k8) => {
                // B1: o trecho da linha da cadeia que sai das cotas nativas (o prolongamento da última
                // parcial, que não cabe no vão) é `Linha` pena Cota; o resto a cota nativa já desenha.
                if t.tipo == TipoDeTraco::Cota {
                    let k = usize::from(k8);
                    if let Some((ini, fim)) = intervalo_cadeia(dc, k, f) {
                        let (ua, ub) = (cc(t.a, k), cc(t.b, k));
                        let outro = cc(t.a, 1 - k);
                        for (p, q) in partes_fora(ua, ub, ini, fim) {
                            out.push(Elemento::Linha {
                                pena: Pena::Cota,
                                pontos: vec![no_eixo(k, p, outro), no_eixo(k, q, outro)],
                                fechada: false,
                            });
                        }
                    }
                }
            }
            Origem::Cota(i) => {
                let Some(c) = dc.cotas.get(i) else {
                    continue;
                };
                let k = usize::from(c.eixo);
                let Some((lo_c, hi_c)) = intervalo_cota(dc, i, f) else {
                    continue;
                };
                let (ua, ub) = (cc(t.a, k), cc(t.b, k));
                match t.tipo {
                    TipoDeTraco::Cota => {
                        let outro = cc(t.a, 1 - k);
                        for (p, q) in partes_fora(ua, ub, lo_c, hi_c) {
                            out.push(Elemento::Linha {
                                pena: Pena::Cota,
                                pontos: vec![no_eixo(k, p, outro), no_eixo(k, q, outro)],
                                fechada: false,
                            });
                        }
                    }
                    TipoDeTraco::Tique | TipoDeTraco::Extensao => {
                        let meio = (ua + ub) / 2.0;
                        let dentro = meio >= lo_c - FOLHA_MM && meio <= hi_c + FOLHA_MM;
                        if !dentro {
                            out.push(Elemento::Linha {
                                pena: Pena::Cota,
                                pontos: vec![t.a, t.b],
                                fechada: false,
                            });
                        }
                    }
                    _ => out.push(Elemento::Linha {
                        pena: Pena::Cota,
                        pontos: vec![t.a, t.b],
                        fechada: false,
                    }),
                }
            }
            Origem::Nivel(_) | Origem::Diametro(_) => {
                if t.tipo != TipoDeTraco::Eixo {
                    out.push(Elemento::Linha {
                        pena: Pena::Cota,
                        pontos: vec![t.a, t.b],
                        fechada: false,
                    });
                }
            }
            Origem::Eixo(_) => {
                if t.tipo == TipoDeTraco::Eixo {
                    for tr in traco_ponto(&[t.a, t.b]) {
                        out.push(Elemento::Linha {
                            pena: Pena::Eixo,
                            pontos: tr,
                            fechada: false,
                        });
                    }
                }
            }
        }
    }

    // D7: letras de nível e de Ø, em texto de 2,5 mm.
    for l in &dc.letras {
        if matches!(l.origem, Origem::Nivel(_) | Origem::Diametro(_)) {
            let ponto = if l.vertical {
                [l.caixa[2], l.caixa[1]]
            } else {
                [l.caixa[0], l.caixa[1]]
            };
            out.push(Elemento::Texto {
                ponto,
                altura: ALT_TEXTO_MM,
                vertical: l.vertical,
                ancora: AncoraForma::BaseEsquerda,
                valor: l.texto.clone(),
                titulo: false,
            });
        }
    }

    // D7: a chamada do Ø termina no contorno, com seta cheia de 2,5 mm e 30 graus.
    for (i, d) in dc.diametros.iter().enumerate() {
        if !d.livre {
            continue;
        }
        let chamada = dc
            .tracos
            .iter()
            .find(|t| t.tipo == TipoDeTraco::Chamada && t.origem == Origem::Diametro(i));
        if let Some(ch) = chamada {
            let u = unit([ch.b[0] - ch.a[0], ch.b[1] - ch.a[1]]);
            out.push(Elemento::Cheio {
                pena: Pena::Cota,
                pontos: ponta_cheia(ch.a, u, PONTA_DIAMETRO_MM),
            });
        }
    }

    // D8 e I3: marcas de corte (traço grosso, traço fino entre as letras, seta e letra em cada ponta
    // grossa). Se a seta com letra toca marca já posta, o traço grosso se alonga para fora.
    for mc in &dc.marcas {
        let o = unit(mc.olhar);
        let (grossos, bateu) = pontas_do_corte(mc.grossos, o, &mc.nome, &out);
        if let Some(outro) = bateu {
            avisos.push(format!(
                "corte {}: a marca ficou sobre a do corte {outro} na {id}",
                mc.nome
            ));
        }
        for g in &grossos {
            out.push(Elemento::Linha {
                pena: Pena::Marca,
                pontos: vec![g[0], g[1]],
                fechada: false,
            });
        }
        for fino in &mc.finos {
            for tr in traco_ponto(&[fino[0], fino[1]]) {
                out.push(Elemento::Linha {
                    pena: Pena::Eixo,
                    pontos: tr,
                    fechada: false,
                });
            }
        }
        for g in &grossos {
            let t = meio_do(*g);
            seta(&mut out, t, o, HASTE_MARCA_MM, PONTA_MARCA_MM, Pena::Marca);
            out.push(Elemento::Texto {
                ponto: [t[0] - LETRA_MARCA_MM * o[0], t[1] - LETRA_MARCA_MM * o[1]],
                altura: ALT_MARCA_MM,
                vertical: false,
                ancora: AncoraForma::MeioCentro,
                valor: mc.nome.clone(),
                titulo: false,
            });
        }
    }
    (out, avisos)
}

/// Se o elemento é traço ou seta de marca de corte (pena Marca).
fn eh_marca(e: &Elemento) -> bool {
    matches!(
        e,
        Elemento::Linha {
            pena: Pena::Marca,
            ..
        } | Elemento::Cheio {
            pena: Pena::Marca,
            ..
        }
    )
}

/// Caixa da letra de uma marca de corte, se o texto é uma: 3,5 mm e um caractere (I3).
fn caixa_letra_marca(e: &Elemento) -> Option<[f64; 4]> {
    match e {
        Elemento::Texto {
            ponto,
            altura,
            vertical,
            ancora,
            valor,
            ..
        } if altura.total_cmp(&ALT_MARCA_MM).is_eq() && valor.chars().count() == 1 => Some(
            caixa_texto(*ponto, *altura, *vertical, *ancora, valor, false),
        ),
        _ => None,
    }
}

/// O traço grosso `g` alongado para fora, em `d` mm, no lado `lado` (0 é o início, 1 é o fim). O traço
/// grosso de cada ponta vai da borda do desenho para fora (D8): o início do lado 0 e o fim do lado 1.
fn alonga(g: [P2; 2], d: f64, lado: usize) -> [P2; 2] {
    let u = unit([g[1][0] - g[0][0], g[1][1] - g[0][1]]);
    if lado == 0 {
        [[g[0][0] - d * u[0], g[0][1] - d * u[1]], g[1]]
    } else {
        [g[0], [g[1][0] + d * u[0], g[1][1] + d * u[1]]]
    }
}

/// Ponto médio de um traço (é o `t` da seta, D8).
fn meio_do(g: [P2; 2]) -> P2 {
    [(g[0][0] + g[1][0]) / 2.0, (g[0][1] + g[1][1]) / 2.0]
}

/// Pontas de um corte (I3). O traço grosso de cada ponta se alonga para fora, em passos de 6 mm, até 6
/// passos, com as duas pontas no mesmo passo. Fica com o primeiro passo em que a seta com letra (folga
/// de 1 mm) não toca marca já posta, e o traço grosso não cruza letra de marca. Sem passo livre, fica
/// como está e devolve o nome do corte com que bate (o de letra mais perto de `t`).
fn pontas_do_corte(
    grossos: [[P2; 2]; 2],
    o: P2,
    letra: &str,
    posto: &[Elemento],
) -> ([[P2; 2]; 2], Option<String>) {
    let marcas: Vec<Elemento> = posto.iter().filter(|e| eh_marca(e)).cloned().collect();
    let letras: Vec<[f64; 4]> = posto.iter().filter_map(caixa_letra_marca).collect();
    for passo in 0..=PASSOS_MARCA {
        let d = PASSO_MARCA_MM * passo as f64;
        let g = [alonga(grossos[0], d, 0), alonga(grossos[1], d, 1)];
        let livre = g.iter().all(|gr| {
            let (_, b) = seta_com_letra(meio_do(*gr), o, letra);
            let bf = expandida(b, FOLGA_SETA_MM);
            !toca(&marcas, bf)
                && letras.iter().all(|c| !caixas_se_tocam(*c, bf))
                && letras.iter().all(|c| !seg_toca_caixa(gr[0], gr[1], *c))
        });
        if livre {
            return (g, None);
        }
    }
    let t = meio_do(grossos[0]);
    let outro = posto
        .iter()
        .filter_map(|e| match e {
            Elemento::Texto { ponto, valor, .. } if caixa_letra_marca(e).is_some() => {
                Some((dist(*ponto, t), valor.clone()))
            }
            _ => None,
        })
        .min_by(|p, q| p.0.total_cmp(&q.0))
        .map(|(_, v)| v);
    (grossos, outro)
}

/// Seta de marca (D8): haste de `t − haste·olhar` a `t − ponta·olhar`, e a ponta cheia em `t`, apontando
/// para `olhar` (vetor unitário).
fn seta(out: &mut Vec<Elemento>, t: P2, olhar: P2, haste: f64, ponta: f64, pena: Pena) {
    let tras = [-olhar[0], -olhar[1]];
    out.push(Elemento::Linha {
        pena,
        pontos: vec![
            [t[0] + haste * tras[0], t[1] + haste * tras[1]],
            [t[0] + ponta * tras[0], t[1] + ponta * tras[1]],
        ],
        fechada: false,
    });
    out.push(Elemento::Cheio {
        pena,
        pontos: ponta_cheia(t, tras, ponta),
    });
}

/// Elementos de uma seta de vista (D9) com a letra, com a ponta em `t`, e a caixa dela com a letra.
fn seta_com_letra(t: P2, olhar: P2, letra: &str) -> (Vec<Elemento>, [f64; 4]) {
    let mut el: Vec<Elemento> = Vec::new();
    seta(
        &mut el,
        t,
        olhar,
        HASTE_MARCA_MM,
        PONTA_MARCA_MM,
        Pena::Marca,
    );
    let letra_c = [
        t[0] - LETRA_MARCA_MM * olhar[0],
        t[1] - LETRA_MARCA_MM * olhar[1],
    ];
    el.push(Elemento::Texto {
        ponto: letra_c,
        altura: ALT_MARCA_MM,
        vertical: false,
        ancora: AncoraForma::MeioCentro,
        valor: letra.to_string(),
        titulo: false,
    });
    let tras = [-olhar[0], -olhar[1]];
    let mut pts: Vec<P2> = vec![
        t,
        [
            t[0] + HASTE_MARCA_MM * tras[0],
            t[1] + HASTE_MARCA_MM * tras[1],
        ],
    ];
    pts.extend(ponta_cheia(t, tras, PONTA_MARCA_MM));
    let mut b = bbox_pontos(pts).unwrap_or([t[0], t[1], t[0], t[1]]);
    let lc = caixa_texto(
        letra_c,
        ALT_MARCA_MM,
        false,
        AncoraForma::MeioCentro,
        letra,
        false,
    );
    b = [
        b[0].min(lc[0]),
        b[1].min(lc[1]),
        b[2].max(lc[2]),
        b[3].max(lc[3]),
    ];
    (el, b)
}

/// Lado da caixa de onde o observador olha: o oposto a `d` (0 esquerda, 1 direita, 2 baixo, 3 cima).
fn lado_do_observador(d: P2) -> u8 {
    if d[0].abs() >= d[1].abs() {
        if d[0] > 0.0 { 0 } else { 1 }
    } else if d[1] > 0.0 {
        2
    } else {
        3
    }
}

/// Ponta da seta de vista num lado da caixa, a `dist` mm dela, na fração `f` do lado do desenho.
fn ponta_no_lado(lado: u8, c: [f64; 4], w: f64, h: f64, dist: f64, f: f64) -> P2 {
    match lado {
        0 => [c[0] - dist, f * h],
        1 => [c[2] + dist, f * h],
        2 => [f * w, c[1] - dist],
        _ => [f * w, c[3] + dist],
    }
}

/// Seta de vista na planta (D9): do lado da caixa de onde o observador olha, a 3 mm dela, no meio do lado
/// do desenho (1/2 de `w` ou `h`). A caixa já inclui todo o desenho e as setas postas, então a ponta cai
/// sempre fora de tudo: nunca toca nada, e as posições alternativas (1/4, 3/4…) não são usadas (conferido
/// na correção 2, por teste de instrumentação: 1/2 foi aceita em todos os casos).
fn seta_da_vista(pl: &mut Vec<Elemento>, w: f64, h: f64, d: P2, letra: &str) {
    let d = unit(d);
    let lado = lado_do_observador(d);
    let c = caixa_de(pl, w, h);
    let t = ponta_no_lado(lado, c, w, h, DISTANCIA_SETA_MM, 0.5);
    let (el, _) = seta_com_letra(t, d, letra);
    pl.extend(el);
}

/// Teto na frontal (D10): linha T2 abaixo da caixa da frontal, com duas setas duplas abertas (dois «V»)
/// nas pontas, para cima.
fn teto_na_frontal(fr: &mut Vec<Elemento>, w: f64, h: f64) {
    let c = caixa_de(fr, w, h);
    let y = c[1] - FOLGA_TETO_MM;
    for tr in traco_ponto(&[[0.0, y], [w, y]]) {
        fr.push(Elemento::Linha {
            pena: Pena::Eixo,
            pontos: tr,
            fechada: false,
        });
    }
    let d = PERNA_TETO_MM * FRAC_1_SQRT_2;
    for x in [0.0, w] {
        for k in 0..2 {
            let ap = [x, y + ESPACO_TETO_MM * f64::from(k)];
            fr.push(Elemento::Linha {
                pena: Pena::Marca,
                pontos: vec![[ap[0] - d, ap[1] - d], ap, [ap[0] + d, ap[1] - d]],
                fechada: false,
            });
        }
    }
}

/// Norte (D12), na planta: haste de 12 mm centrada em `c`, ponta cheia, e «N» a 3 mm da ponta.
fn norte(pl: &mut Vec<Elemento>, w: f64, h: f64, n: P2, titulo: &str) {
    let c0 = caixa_de(pl, w, h);
    let lw = largura_titulo(titulo, ALT_MARCA_MM);
    let cx = (c0[2] - RECUO_NORTE_MM).max(w / 2.0 + lw / 2.0 + FOLGA_TITULO_NORTE_MM);
    let c = [cx, c0[3] + ALTURA_NORTE_MM];
    let n = unit(n);
    let meia = HASTE_NORTE_MM / 2.0;
    let ponta = [c[0] + n[0] * meia, c[1] + n[1] * meia];
    pl.push(Elemento::Linha {
        pena: Pena::Marca,
        pontos: vec![[c[0] - n[0] * meia, c[1] - n[1] * meia], ponta],
        fechada: false,
    });
    pl.push(Elemento::Cheio {
        pena: Pena::Marca,
        pontos: ponta_cheia(ponta, [-n[0], -n[1]], PONTA_MARCA_MM),
    });
    pl.push(Elemento::Texto {
        ponto: [
            ponta[0] + LETRA_NORTE_MM * n[0],
            ponta[1] + LETRA_NORTE_MM * n[1],
        ],
        altura: ALT_MARCA_MM,
        vertical: false,
        ancora: AncoraForma::MeioCentro,
        valor: "N".into(),
        titulo: false,
    });
}

/// Locação (D13): cruz de 3 mm (dois traços a 45 e 135 graus) em cada ponto, e a letra «P1», «P2» na
/// primeira posição livre; nenhuma livre: a primeira direção que aponta para fora do desenho, a 11 mm.
fn locacao_na_planta(pl: &mut Vec<Elemento>, w: f64, h: f64, p: P2, rotulo: &str) {
    for g in [45.0_f64, 135.0] {
        let r = g.to_radians();
        let u = [
            r.cos() * CRUZ_LOCACAO_MM / 2.0,
            r.sin() * CRUZ_LOCACAO_MM / 2.0,
        ];
        pl.push(Elemento::Linha {
            pena: Pena::Marca,
            pontos: vec![[p[0] - u[0], p[1] - u[1]], [p[0] + u[0], p[1] + u[1]]],
            fechada: false,
        });
    }
    let dirs: Vec<P2> = DIRECOES_LOCACAO_GRAUS
        .iter()
        .map(|g| {
            let r = g.to_radians();
            [r.cos(), r.sin()]
        })
        .collect();
    let larg = largura_nota(rotulo, ALT_TEXTO_MM);
    let mut escolhido: Option<P2> = None;
    'busca: for dd in DISTANCIAS_LOCACAO_MM {
        for d in &dirs {
            let c = [p[0] + dd * d[0], p[1] + dd * d[1]];
            let b = expandida(caixa_centrada(c, larg, ALT_TEXTO_MM), FOLGA_LOCACAO_MM);
            if !toca(pl, b) {
                escolhido = Some(c);
                break 'busca;
            }
        }
    }
    let c = escolhido.unwrap_or_else(|| {
        let longe = DISTANCIAS_LOCACAO_MM[2];
        let fora = dirs
            .iter()
            .find(|d| {
                let q = [p[0] + longe * d[0], p[1] + longe * d[1]];
                q[0] < 0.0 || q[0] > w || q[1] < 0.0 || q[1] > h
            })
            .copied()
            .unwrap_or([1.0, 0.0]);
        [p[0] + longe * fora[0], p[1] + longe * fora[1]]
    });
    pl.push(Elemento::Texto {
        ponto: c,
        altura: ALT_TEXTO_MM,
        vertical: false,
        ancora: AncoraForma::MeioCentro,
        valor: rotulo.to_string(),
        titulo: false,
    });
}

/// Escala como se escreve no título: vírgula decimal, até duas casas e sem zeros à direita (M6).
fn texto_escala(e: f64) -> String {
    format!("{e:.2}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .replace('.', ",")
}

/// Se a vista tem alguma linha (visível, oculta ou de contorno). Corte sem nenhuma não pega a peça (I4).
fn tem_linhas(v: &VistaDaPeca) -> bool {
    !v.visiveis.is_empty() || !v.cadeias_ocultas.is_empty() || !v.regioes.is_empty()
}

/// Monta os desenhos da folha para uma escala (D1 a D13): `cotar` (uma vez, na ordem das vistas),
/// elementos de cada vista e as regras por vista (setas, norte, locação, teto, títulos). Um corte que
/// não pega a peça sai da folha com aviso, e a letra dele fica reservada (I4). Devolve os desenhos e
/// os avisos deles.
pub(crate) fn montar_desenhos(
    pc: &PecaForma,
    r: &Referencial,
    v: &VistasProntas,
    escala: f64,
    coordenadas: bool,
) -> Result<(Vec<Montado>, Vec<String>), ErroFormaFolha> {
    let mut avisos: Vec<String> = Vec::new();
    let mut sairam: Vec<String> = Vec::new();
    let mut prontas: Vec<Pronta> = Vec::new();
    for p in &v.prontas {
        if p.tipo == Tipo::Corte && !tem_linhas(&p.vista) {
            let l = p.letra.clone().unwrap_or_default();
            avisos.push(format!(
                "o corte {l} não passa pela peça; ficou fora da folha"
            ));
            sairam.push(l);
        } else {
            prontas.push(p.clone());
        }
    }
    if prontas.is_empty() {
        return Err(ErroFormaFolha::SemDesenho);
    }
    for p in &mut prontas {
        p.marcas.retain(|m| !sairam.contains(&m.nome));
    }
    let z0 = pc.origem()[2];
    let lista: Vec<DesenhoDaFolha<'_>> = prontas
        .iter()
        .map(|p| DesenhoDaFolha {
            vista: &p.vista,
            cortes: &p.marcas,
        })
        .collect();
    let cotados = match cotar(&lista, escala, z0, r) {
        Ok(c) => c,
        Err(erro) => {
            // acha o desenho que falha sozinho, para o erro levar o id (I4)
            let desenho = prontas
                .iter()
                .find(|p| {
                    cotar(
                        &[DesenhoDaFolha {
                            vista: &p.vista,
                            cortes: &p.marcas,
                        }],
                        escala,
                        z0,
                        r,
                    )
                    .is_err()
                })
                .map(|p| p.id.clone())
                .unwrap_or_default();
            return Err(ErroFormaFolha::Cotas { desenho, erro });
        }
    };
    let mut elems: Vec<Vec<Elemento>> = Vec::with_capacity(cotados.len());
    for (dc, p) in cotados.iter().zip(prontas.iter()) {
        let (el, av) = base(dc, &p.vista, escala, &p.id);
        elems.push(el);
        avisos.extend(av);
    }
    let idx = |t: Tipo| prontas.iter().position(|p| p.tipo == t);
    let (ip, ifr, ilat, iteto) = (
        idx(Tipo::Planta),
        idx(Tipo::Frontal),
        idx(Tipo::Lateral),
        idx(Tipo::Teto),
    );

    // Planta: setas das vistas (D9) e locação (D13). O norte fica ao lado do título, depois (D12).
    if let Some(ip) = ip
        && let (Some(dcp), Some(pp)) = (cotados.get(ip), prontas.get(ip))
    {
        let (w, h) = (dcp.tamanho_mm[0], dcp.tamanho_mm[1]);
        let mut pl = elems.get_mut(ip).map(std::mem::take).unwrap_or_default();
        let (dir, cim) = (pp.vista.direita, pp.vista.cima);
        for i in [ifr, ilat].into_iter().flatten() {
            if let Some(q) = prontas.get(i)
                && let Some(l) = &q.letra
            {
                let o = q.vista.olhar;
                seta_da_vista(&mut pl, w, h, [dot3(o, dir), dot3(o, cim)], l);
            }
        }
        if coordenadas {
            let f = 1000.0 / escala;
            for (i, p) in v.locacao.iter().enumerate() {
                // o ponto sai em (p·direita, p·cima) da planta, como as outras coordenadas do desenho
                let q = [
                    (dot3(p.ponto, dir) - dcp.canto_m[0]) * f,
                    (dot3(p.ponto, cim) - dcp.canto_m[1]) * f,
                ];
                locacao_na_planta(&mut pl, w, h, q, &format!("P{}", i + 1));
            }
        }
        if let Some(slot) = elems.get_mut(ip) {
            *slot = pl;
        }
    }

    // Teto na frontal (D10): só com teto e frontal desenhados.
    if let (Some(ifr), Some(_), Some(dcf)) = (ifr, iteto, ifr.and_then(|i| cotados.get(i))) {
        let mut fr = elems.get_mut(ifr).map(std::mem::take).unwrap_or_default();
        teto_na_frontal(&mut fr, dcf.tamanho_mm[0], dcf.tamanho_mm[1]);
        if let Some(slot) = elems.get_mut(ifr) {
            *slot = fr;
        }
    }

    // Títulos (D11), norte (D12) e caixa de cada desenho. A escala fica 4 mm acima do que há sem o
    // norte e sem o título; o norte fica ao lado do título, na mesma base.
    let mut out: Vec<Montado> = Vec::with_capacity(cotados.len());
    for ((dc, p), mut el) in cotados.iter().zip(prontas.iter()).zip(elems) {
        let (w, h) = (dc.tamanho_mm[0], dc.tamanho_mm[1]);
        let c = caixa_de(&el, w, h);
        if p.tipo == Tipo::Planta {
            norte(&mut el, w, h, v.norte, &p.titulo);
        }
        let cx = w / 2.0;
        let base_esc = c[3] + ESPACO_ESCALA_MM;
        el.push(Elemento::Texto {
            ponto: [cx, base_esc],
            altura: ALT_TEXTO_MM,
            vertical: false,
            ancora: AncoraForma::BaseCentro,
            valor: format!("ESC. 1:{}", texto_escala(escala)),
            titulo: false,
        });
        el.push(Elemento::Texto {
            ponto: [cx, base_esc + ALT_TEXTO_MM + ESPACO_TITULO_MM],
            altura: ALT_MARCA_MM,
            vertical: false,
            ancora: AncoraForma::BaseCentro,
            valor: p.titulo.clone(),
            titulo: true,
        });
        let caixa = caixa_de(&el, w, h);
        let sem_rotulo = dc
            .diametros
            .iter()
            .filter(|d| !d.livre)
            .map(|d| d.texto.clone())
            .collect();
        out.push(Montado {
            id: p.id.clone(),
            titulo: p.titulo.clone(),
            caixa,
            elementos: el,
            sem_rotulo,
        });
    }
    Ok((out, avisos))
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Colisão do rótulo de Ø com 0,80 por letra: «Ø60» ocupa 6,0 mm, e uma caixa a 5,2 mm do início toca.
    #[test]
    fn toca_ve_o_rotulo_de_diametro_com_0_80_por_letra() {
        let rotulo = Elemento::Texto {
            ponto: [0.0, 0.0],
            altura: ALT_TEXTO_MM,
            vertical: false,
            ancora: AncoraForma::BaseEsquerda,
            valor: "Ø60".to_string(),
            titulo: false,
        };
        assert!(toca(std::slice::from_ref(&rotulo), [5.2, 0.5, 5.6, 1.0]));
    }

    /// A colisão das letras (sem Ø) continua em 0,65 por caractere: «AB» ocupa 3,25 mm, e uma caixa a 3,5 mm não toca.
    #[test]
    fn toca_nao_muda_a_colisao_das_letras() {
        let letras = Elemento::Texto {
            ponto: [0.0, 0.0],
            altura: ALT_TEXTO_MM,
            vertical: false,
            ancora: AncoraForma::BaseEsquerda,
            valor: "AB".to_string(),
            titulo: false,
        };
        assert!(!toca(std::slice::from_ref(&letras), [3.5, 0.5, 3.9, 1.0]));
    }

    #[test]
    fn d5_letra_inteira_dentro_e_na_borda() {
        let quadrado = vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]];
        // caixa de letra dentro, com a folga de 0,5 mm inteira no quadrado
        assert!(caixa_dentro_poligono(
            &quadrado,
            expandida([5.0, 5.0, 6.0, 7.5], FOLGA_HACHURA_MM)
        ));
        // letra encostada na borda: a caixa com folga cruza o contorno
        assert!(!caixa_dentro_poligono(
            &quadrado,
            expandida([19.8, 5.0, 20.0, 7.5], FOLGA_HACHURA_MM)
        ));
    }

    #[test]
    fn caixa_de_texto_base_esquerda() {
        // conta: 2 caracteres · 0,80 · 2,5 = 4,0 mm (`LARG_NOTA`, correção 2; antes 0,65: 3,25 mm)
        let c = caixa_texto(
            [1.0, 2.0],
            2.5,
            false,
            AncoraForma::BaseEsquerda,
            "ab",
            false,
        );
        assert!((c[2] - c[0] - 2.0 * LARG_NOTA * 2.5).abs() < 1e-9);
        assert!((c[3] - c[1] - 2.5).abs() < 1e-9);
    }

    #[test]
    fn caixa_de_numero_de_cota_usa_0_65_por_caractere() {
        // Correção 2: número de cota fica em `LARG` (0,65). "12,5" = 4 caracteres · 0,65 · 2,5 = 6,5 mm, centrado em
        // (10, 20). Na horizontal (eixo 0) o comprimento vai para x; na vertical (eixo 1), para y.
        let h = caixa_texto_cota([10.0, 20.0], "12,5", 0);
        assert!(
            (h[0] - 6.75).abs() <= 1e-9 && (h[2] - 13.25).abs() <= 1e-9,
            "{h:?}"
        );
        assert!(
            (h[1] - 18.75).abs() <= 1e-9 && (h[3] - 21.25).abs() <= 1e-9,
            "{h:?}"
        );
        let v = caixa_texto_cota([10.0, 20.0], "12,5", 1);
        assert!(
            (v[0] - 8.75).abs() <= 1e-9 && (v[2] - 11.25).abs() <= 1e-9,
            "{v:?}"
        );
        assert!(
            (v[1] - 16.75).abs() <= 1e-9 && (v[3] - 23.25).abs() <= 1e-9,
            "{v:?}"
        );
    }

    #[test]
    fn caixa_texto_vertical_base_centro() {
        // conta: 3 caracteres · 0,80 · 2,5 = 6,0 mm de comprimento (`LARG_NOTA`; antes 4,875 com 0,65). Vertical com
        // base centrada: os caracteres ficam à esquerda da base (x de 10 − 2,5 a 10) e centrados em y (20 ± 6/2).
        let c = caixa_texto(
            [10.0, 20.0],
            2.5,
            true,
            AncoraForma::BaseCentro,
            "abc",
            false,
        );
        assert!(
            (c[0] - 7.5).abs() <= 1e-12 && (c[2] - 10.0).abs() <= 1e-12,
            "{c:?}"
        );
        assert!(
            (c[1] - 17.0).abs() <= 1e-9 && (c[3] - 23.0).abs() <= 1e-9,
            "{c:?}"
        );
    }

    #[test]
    fn toca_detecta_segmento_sobre_a_caixa() {
        let e = vec![Elemento::Linha {
            pena: Pena::Visivel,
            pontos: vec![[0.0, 0.0], [10.0, 0.0]],
            fechada: false,
        }];
        assert!(toca(&e, [4.0, -1.0, 5.0, 1.0]));
        assert!(!toca(&e, [4.0, 1.0, 5.0, 2.0]));
    }

    #[test]
    fn lado_do_observador_oposto_a_d() {
        // olhar para cima (+y): o observador fica embaixo
        assert_eq!(lado_do_observador([0.0, 1.0]), 2);
        assert_eq!(lado_do_observador([-1.0, 0.0]), 1);
    }

    #[test]
    fn vetores_e_pontas_exatos() {
        // conta: (1,2,3)·(4,5,6) = 4 + 10 + 18 = 32
        assert!((dot3([1.0, 2.0, 3.0], [4.0, 5.0, 6.0]) - 32.0).abs() <= 1e-12);
        // conta: (3,4) tem comprimento 5; (0,0) é nulo e vira (0,1)
        let u = unit([3.0, 4.0]);
        assert!((u[0] - 0.6).abs() <= 1e-12 && (u[1] - 0.8).abs() <= 1e-12);
        assert_eq!(unit([0.0, 0.0]), [0.0, 1.0]);
        // conta: tan 15° = 2 − √3 = 0,267949...
        assert!((tan15() - (2.0 - 3.0_f64.sqrt())).abs() <= 1e-12);
        // ponta de 4 mm para a direita (tras = (1,0)): base em (4, 0), meia-largura 4·tan15
        let p = ponta_cheia([0.0, 0.0], [1.0, 0.0], 4.0);
        assert_eq!(p.len(), 3);
        assert_eq!(p[0], [0.0, 0.0]);
        assert!((p[1][0] - 4.0).abs() <= 1e-12 && (p[2][0] - 4.0).abs() <= 1e-12);
        assert!((p[1][1] - 4.0 * tan15()).abs() <= 1e-12);
        assert!((p[2][1] + 4.0 * tan15()).abs() <= 1e-12);
    }

    #[test]
    fn caixas_centradas_e_expandidas() {
        // conta: centro (10, 20), w 4, h 2 → [8, 19, 12, 21]
        assert_eq!(
            caixa_centrada([10.0, 20.0], 4.0, 2.0),
            [8.0, 19.0, 12.0, 21.0]
        );
        assert_eq!(
            expandida([8.0, 19.0, 12.0, 21.0], 0.5),
            [7.5, 18.5, 12.5, 21.5]
        );
        // texto de 3 caracteres, altura 2,5: largura 3 · 0,80 · 2,5 = 6,0 (`largura_nota`; antes 4,875 com 0,65)
        assert!((largura_nota("abc", 2.5) - 6.0).abs() <= 1e-12);
    }

    #[test]
    fn caixa_do_texto_por_ancora() {
        // horizontal, base à esquerda: x de 10 a 10 + 6,0 (antes 14,875 com 4,875); y de 20 a 22,5
        let e = caixa_texto(
            [10.0, 20.0],
            2.5,
            false,
            AncoraForma::BaseEsquerda,
            "abc",
            false,
        );
        assert!((e[0] - 10.0).abs() <= 1e-12 && (e[2] - 16.0).abs() <= 1e-12);
        assert!((e[1] - 20.0).abs() <= 1e-12 && (e[3] - 22.5).abs() <= 1e-12);
        // base no centro: x de 10 − 3 a 10 + 3 (antes 7,5625 a 12,4375); y igual
        let c = caixa_texto(
            [10.0, 20.0],
            2.5,
            false,
            AncoraForma::BaseCentro,
            "abc",
            false,
        );
        assert!((c[0] - 7.0).abs() <= 1e-9 && (c[2] - 13.0).abs() <= 1e-9);
        assert!((c[1] - 20.0).abs() <= 1e-12);
        // centro da caixa: y de 20 − 1,25 a 20 + 1,25
        let m = caixa_texto(
            [10.0, 20.0],
            2.5,
            false,
            AncoraForma::MeioCentro,
            "abc",
            false,
        );
        assert!((m[1] - 18.75).abs() <= 1e-12 && (m[3] - 21.25).abs() <= 1e-12);
        // vertical, base à esquerda: caracteres à esquerda da linha de base (x de 10 − 2,5 a 10)
        // e para cima (y de 20 a 26,0; antes 24,875)
        let v = caixa_texto(
            [10.0, 20.0],
            2.5,
            true,
            AncoraForma::BaseEsquerda,
            "abc",
            false,
        );
        assert!((v[0] - 7.5).abs() <= 1e-12 && (v[2] - 10.0).abs() <= 1e-12);
        assert!((v[1] - 20.0).abs() <= 1e-12 && (v[3] - 26.0).abs() <= 1e-9);
        // vertical, centro da caixa: x de 10 − 1,25 a 10 + 1,25
        let vm = caixa_texto(
            [10.0, 20.0],
            2.5,
            true,
            AncoraForma::MeioCentro,
            "abc",
            false,
        );
        assert!((vm[0] - 8.75).abs() <= 1e-12 && (vm[2] - 11.25).abs() <= 1e-12);
    }

    /// Anel de `n` pontos de raio `r` em volta de `c`, como linha visível fechada.
    fn anel(c: P2, r: f64) -> Elemento {
        let pontos: Vec<P2> = (0..720)
            .map(|i| {
                let a = f64::from(i) * PI / 360.0;
                [c[0] + r * a.cos(), c[1] + r * a.sin()]
            })
            .collect();
        Elemento::Linha {
            pena: Pena::Visivel,
            pontos,
            fechada: true,
        }
    }

    #[test]
    fn m1_letra_de_locacao_vai_a_14_mm_quando_5_8_e_11_estao_ocupadas() {
        // anéis de raio 5, 8 e 11 mm em volta do ponto: as letras a 5, 8 e 11 mm tocam algum anel
        let p = [50.0, 50.0];
        let mut pl = vec![anel(p, 5.0), anel(p, 8.0), anel(p, 11.0)];
        locacao_na_planta(&mut pl, 200.0, 200.0, p, "P1");
        let c = pl
            .iter()
            .find_map(|e| match e {
                Elemento::Texto { ponto, valor, .. } if valor == "P1" => Some(*ponto),
                _ => None,
            })
            .expect("letra P1");
        // conta: a primeira direção livre a 14 mm é 45 graus (o anel de 11 mm fica longe dela)
        let esperado = [p[0] + 14.0 * FRAC_1_SQRT_2, p[1] + 14.0 * FRAC_1_SQRT_2];
        assert!(
            (c[0] - esperado[0]).abs() <= 1e-9 && (c[1] - esperado[1]).abs() <= 1e-9,
            "letra em {c:?}, esperada {esperado:?}"
        );
    }

    #[test]
    fn m2_caixa_da_cota_inclui_a_extensao_de_1_5_mm_alem_da_linha() {
        // cota horizontal de 10 mm com a linha 9 mm abaixo: a extensão passa 1,5 mm além dela
        let abaixo = Elemento::Cota {
            eixo: 0,
            a: [0.0, 0.0],
            b: [10.0, 0.0],
            linha: -9.0,
            texto: "10".into(),
            meio: [5.0, -7.65],
        };
        let c = caixa_de(&[abaixo], 10.0, 0.0);
        assert!((c[1] + 10.5).abs() <= 1e-12, "y0 {}", c[1]);
        // e acima: a mesma conta com a linha 9 mm acima põe o topo em 10,5
        let acima = Elemento::Cota {
            eixo: 0,
            a: [0.0, 0.0],
            b: [10.0, 0.0],
            linha: 9.0,
            texto: "10".into(),
            meio: [5.0, 10.85],
        };
        let c = caixa_de(&[acima], 10.0, 0.0);
        assert!(c[3] >= 10.5 - 1e-12, "y1 {}", c[3]);
    }

    #[test]
    fn d9_seta_da_planta_sai_do_lado_do_observador_com_a_ponta_a_3_mm() {
        // desenho de 40 × 20 mm; o observador olha de cada lado: a ponta cai no meio do lado, a 3 mm
        let casos: [(P2, P2); 4] = [
            ([0.0, -1.0], [20.0, 23.0]), // olhar para baixo: o observador está em cima
            ([0.0, 1.0], [20.0, -3.0]),  // olhar para cima: embaixo
            ([-1.0, 0.0], [43.0, 10.0]), // olhar para a esquerda: à direita
            ([1.0, 0.0], [-3.0, 10.0]),  // olhar para a direita: à esquerda
        ];
        for (d, tip) in casos {
            let mut pl: Vec<Elemento> = Vec::new();
            seta_da_vista(&mut pl, 40.0, 20.0, d, "A");
            let ponta = pl
                .iter()
                .find_map(|e| match e {
                    Elemento::Cheio { pontos, .. } => pontos.first().copied(),
                    _ => None,
                })
                .expect("ponta da seta");
            assert!(
                (ponta[0] - tip[0]).abs() <= 1e-9 && (ponta[1] - tip[1]).abs() <= 1e-9,
                "olhar {d:?}: ponta {ponta:?}, esperada {tip:?}"
            );
            // haste de 8 a 4 mm, para fora do desenho; letra a 11 mm, centrada
            let tras = [-d[0], -d[1]];
            let haste = pl.iter().any(|e| match e {
                Elemento::Linha { pontos, .. } => {
                    pontos.len() == 2
                        && (pontos[0][0] - (ponta[0] + 8.0 * tras[0])).abs() <= 1e-9
                        && (pontos[0][1] - (ponta[1] + 8.0 * tras[1])).abs() <= 1e-9
                        && (pontos[1][0] - (ponta[0] + 4.0 * tras[0])).abs() <= 1e-9
                        && (pontos[1][1] - (ponta[1] + 4.0 * tras[1])).abs() <= 1e-9
                }
                _ => false,
            });
            assert!(haste, "olhar {d:?}: haste fora de 8 a 4 mm");
            let letra = pl.iter().any(|e| match e {
                Elemento::Texto { ponto, .. } => {
                    (ponto[0] - (ponta[0] - 11.0 * d[0])).abs() <= 1e-9
                        && (ponto[1] - (ponta[1] - 11.0 * d[1])).abs() <= 1e-9
                }
                _ => false,
            });
            assert!(letra, "olhar {d:?}: letra fora de 11 mm");
        }
    }

    #[test]
    fn d9_seta_fica_3_mm_acima_do_traco_mais_alto_do_lado() {
        // um traço no meio do lado de cima: a caixa inclui o traço, então o lado sobe até ele e a seta
        // sai 3 mm acima dele, no meio (x = 20). Nenhuma posição do lado cai sobre o traço.
        let mut pl: Vec<Elemento> = vec![Elemento::Linha {
            pena: Pena::Visivel,
            pontos: vec![[18.0, 30.0], [22.0, 30.0]],
            fechada: false,
        }];
        seta_da_vista(&mut pl, 40.0, 20.0, [0.0, -1.0], "B");
        let ponta = pl.iter().find_map(|e| match e {
            Elemento::Cheio { pontos, .. } => pontos.first().copied(),
            _ => None,
        });
        // conta: o traço sobe o lado de cima para y = 30; ponta a 3 mm dele, em x = 20 (1/2 de 40 mm)
        assert_eq!(ponta, Some([20.0, 33.0]));
    }

    #[test]
    fn d10_teto_na_frontal_tem_linha_a_3_mm_e_dois_v_por_ponta() {
        let mut fr: Vec<Elemento> = Vec::new();
        teto_na_frontal(&mut fr, 40.0, 20.0);
        // conta: a linha fica 3 mm abaixo da caixa (y = 0 − 3)
        let linhas_eixo = fr
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    Elemento::Linha {
                        pena: Pena::Eixo,
                        ..
                    }
                )
            })
            .count();
        assert!(linhas_eixo >= 1);
        for e in &fr {
            if let Elemento::Linha {
                pena: Pena::Eixo,
                pontos,
                ..
            } = e
            {
                for p in pontos {
                    assert!((p[1] + 3.0).abs() <= 1e-9, "linha do teto em {}", p[1]);
                }
            }
        }
        // dois «V» em cada ponta: apex em y = −3 e −1,5 (afastados 1,5 mm); pernas de 2,5 mm
        let vs: Vec<&Vec<P2>> = fr
            .iter()
            .filter_map(|e| match e {
                Elemento::Linha {
                    pena: Pena::Marca,
                    pontos,
                    ..
                } if pontos.len() == 3 => Some(pontos),
                _ => None,
            })
            .collect();
        assert_eq!(vs.len(), 4, "quatro «V» (dois por ponta)");
        for v in &vs {
            assert!(
                (dist(v[0], v[1]) - 2.5).abs() <= 1e-9,
                "perna {}",
                dist(v[0], v[1])
            );
            assert!((dist(v[1], v[2]) - 2.5).abs() <= 1e-9);
            let y = v[1][1];
            assert!(
                (y + 3.0).abs() <= 1e-9 || (y + 1.5).abs() <= 1e-9,
                "vértice em y {y}"
            );
        }
    }

    #[test]
    fn d5_caixa_e_poligono_nos_tres_casos() {
        let quadrado = vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]];
        // dentro: canto do poligono dentro da caixa
        assert!(caixa_toca_poligono(&quadrado, [5.0, 5.0, 6.0, 6.0]));
        // um vértice do poligono dentro da caixa, caixa cruzando a borda
        assert!(caixa_toca_poligono(&quadrado, [19.0, 19.0, 25.0, 25.0]));
        // fora: nada em comum
        assert!(!caixa_toca_poligono(&quadrado, [30.0, 30.0, 31.0, 31.0]));
        // aresta cortando a caixa sem canto nem vértice dentro dela
        assert!(caixa_toca_poligono(&quadrado, [-1.0, 9.0, 1.0, 11.0]));
    }

    #[test]
    fn colisao_orient_cruza_e_caixas() {
        // orient: sinal do produto vetorial (a→b, a→c): anti-horário positivo
        assert!(orient([0.0, 0.0], [1.0, 0.0], [0.0, 1.0]) > 0.0);
        assert!(orient([0.0, 0.0], [1.0, 0.0], [0.0, -1.0]) < 0.0);
        assert_eq!(orient([0.0, 0.0], [1.0, 0.0], [2.0, 0.0]), 0.0);
        // cruza: dois segmentos que se cruzam por dentro; um que só encosta na ponta, não
        assert!(cruza([0.0, 0.0], [2.0, 2.0], [0.0, 2.0], [2.0, 0.0]));
        assert!(!cruza([0.0, 0.0], [2.0, 0.0], [1.0, 0.0], [1.0, 2.0]));
        // dentro_caixa: a fronteira conta
        assert!(dentro_caixa([1.0, 1.0], [0.0, 0.0, 1.0, 1.0]));
        assert!(!dentro_caixa([1.1, 1.0], [0.0, 0.0, 1.0, 1.0]));
        // seg_toca_caixa: ponta dentro; cruza sem ponta dentro; passa longe
        let b = [0.0, 0.0, 2.0, 2.0];
        assert!(seg_toca_caixa([1.0, 1.0], [5.0, 5.0], b));
        assert!(seg_toca_caixa([-1.0, 1.0], [3.0, 1.0], b));
        assert!(!seg_toca_caixa([3.0, 3.0], [4.0, 4.0], b));
        // caixas_se_tocam: encostando na aresta conta; só um eixo sobreposto não
        assert!(caixas_se_tocam([0.0, 0.0, 1.0, 1.0], [1.0, 0.0, 2.0, 1.0]));
        assert!(!caixas_se_tocam([0.0, 0.0, 1.0, 1.0], [0.5, 2.0, 1.5, 3.0]));
        // textos_de: texto e cota têm caixa; linha não
        let t = Elemento::Texto {
            ponto: [0.0, 0.0],
            altura: 2.5,
            vertical: false,
            ancora: AncoraForma::BaseEsquerda,
            valor: "ab".into(),
            titulo: false,
        };
        assert_eq!(textos_de(&t).len(), 1);
        let l = Elemento::Linha {
            pena: Pena::Visivel,
            pontos: vec![[0.0, 0.0], [1.0, 0.0]],
            fechada: false,
        };
        assert!(textos_de(&l).is_empty());
    }

    #[test]
    fn toca_ve_a_letra_e_o_numero_da_cota() {
        // A marca de corte se alonga quando bate em letra ou número: a caixa de cada um está onde ele está.
        let letra = Elemento::Texto {
            ponto: [10.0, 20.0],
            altura: 2.5,
            vertical: false,
            ancora: AncoraForma::BaseEsquerda,
            valor: "ab".into(),
            titulo: false,
        };
        assert!(toca(std::slice::from_ref(&letra), [10.5, 20.5, 11.0, 21.0]));
        assert!(!toca(std::slice::from_ref(&letra), [0.0, 0.0, 2.0, 2.0]));
        // Cota de 40 mm com a linha em y = −9 e o número acima dela, sem encostar em linha nenhuma.
        let cota = Elemento::Cota {
            eixo: 0,
            a: [0.0, 0.0],
            b: [40.0, 0.0],
            linha: -9.0,
            texto: "200".into(),
            meio: [20.0, -7.0],
        };
        assert!(toca(std::slice::from_ref(&cota), [19.5, -7.5, 20.5, -6.5]));
        assert!(!toca(std::slice::from_ref(&cota), [5.0, -7.5, 6.0, -6.5]));
        // A extensão passa a linha de cota por 1,5 mm (M2): −9 − 1,5 = −10,5.
        let baixo = limites_de(&cota).iter().fold(f64::MAX, |m, c| m.min(c[1]));
        assert!((baixo + 10.5).abs() < 1e-12, "{baixo}");
    }

    #[test]
    fn i3_alonga_o_grosso_para_fora_e_so_quando_preciso() {
        // traço grosso de 9 mm de cada lado do corte: a ponta de fora alonga 6 mm por passo
        let g = [[0.0, -9.0], [0.0, 0.0]];
        assert_eq!(alonga(g, 6.0, 0), [[0.0, -15.0], [0.0, 0.0]]);
        let h = [[0.0, 10.0], [0.0, 19.0]];
        assert_eq!(alonga(h, 6.0, 1), [[0.0, 10.0], [0.0, 25.0]]);
        // sem nada posto, a ponta fica como está (passo 0)
        let (ok, outro) = pontas_do_corte([g, h], [0.0, 1.0], "A", &[]);
        assert_eq!(ok, [g, h]);
        assert!(outro.is_none());
    }

    #[test]
    fn alonga_o_grosso_para_fora_dos_dois_lados() {
        let proximo = |a: f64, b: f64| (a - b).abs() <= 1e-9;
        // g de (1,1) a (4,5): diferença (3,4), u = (0,6; 0,8). Início para fora 5 mm:
        // (1,1) − 5·u = (−2; −3). Fim para fora 5 mm: (4,5) + 5·u = (7; 9).
        let g = [[1.0, 1.0], [4.0, 5.0]];
        let ini = alonga(g, 5.0, 0);
        assert!(
            proximo(ini[0][0], -2.0) && proximo(ini[0][1], -3.0),
            "início {ini:?}"
        );
        assert_eq!(ini[1], [4.0, 5.0]);
        let fim = alonga(g, 5.0, 1);
        assert_eq!(fim[0], [1.0, 1.0]);
        assert!(
            proximo(fim[1][0], 7.0) && proximo(fim[1][1], 9.0),
            "fim {fim:?}"
        );
    }

    #[test]
    fn eh_marca_so_pena_marca() {
        let marca = Elemento::Linha {
            pena: Pena::Marca,
            pontos: vec![[0.0, 0.0], [1.0, 0.0]],
            fechada: false,
        };
        let visivel = Elemento::Linha {
            pena: Pena::Visivel,
            pontos: vec![[0.0, 0.0], [1.0, 0.0]],
            fechada: false,
        };
        assert!(eh_marca(&marca));
        assert!(!eh_marca(&visivel));
        let seta = Elemento::Cheio {
            pena: Pena::Marca,
            pontos: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
        };
        assert!(eh_marca(&seta));
        let cheio_visivel = Elemento::Cheio {
            pena: Pena::Visivel,
            pontos: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
        };
        assert!(!eh_marca(&cheio_visivel));
        let texto = Elemento::Texto {
            ponto: [0.0, 0.0],
            altura: ALT_MARCA_MM,
            vertical: false,
            ancora: AncoraForma::MeioCentro,
            valor: "A".to_string(),
            titulo: false,
        };
        assert!(!eh_marca(&texto));
    }

    #[test]
    fn caixa_letra_marca_so_letra_de_3_5_mm() {
        let texto = |altura: f64, valor: &str| Elemento::Texto {
            ponto: [10.0, 10.0],
            altura,
            vertical: false,
            ancora: AncoraForma::MeioCentro,
            valor: valor.to_string(),
            titulo: false,
        };
        assert!(caixa_letra_marca(&texto(ALT_MARCA_MM, "A")).is_some());
        // dois caracteres, ou outra altura: não é letra de marca
        assert!(caixa_letra_marca(&texto(ALT_MARCA_MM, "AB")).is_none());
        assert!(caixa_letra_marca(&texto(ALT_MARCA_MM * 2.0, "A")).is_none());
        let linha = Elemento::Linha {
            pena: Pena::Marca,
            pontos: vec![[0.0, 0.0], [1.0, 0.0]],
            fechada: false,
        };
        assert!(caixa_letra_marca(&linha).is_none());
        // a caixa é a da própria letra: contém o ponto de referência
        let c = caixa_letra_marca(&texto(ALT_MARCA_MM, "A")).unwrap_or([0.0; 4]);
        assert!(
            c[0] < 10.0 && 10.0 < c[2] && c[1] < 10.0 && 10.0 < c[3],
            "caixa {c:?}"
        );
    }
}

#[cfg(test)]
mod testes_b3 {
    use super::*;
    use crate::forma_cotas::{Cota, PosicaoDeCota, TipoDePosicao};

    /// Vista sem nenhuma linha.
    fn vista_vazia() -> VistaDaPeca {
        VistaDaPeca {
            direita: [1.0, 0.0, 0.0],
            cima: [0.0, 1.0, 0.0],
            olhar: [0.0, 0.0, 1.0],
            visiveis: Vec::new(),
            ocultas: Vec::new(),
            cadeias_ocultas: Vec::new(),
            linhas: Vec::new(),
            cumes: Vec::new(),
            flecha_m: 0.0,
            regioes: Vec::new(),
            area_m2: None,
        }
    }

    #[test]
    fn tem_linhas_so_com_alguma_linha_da_vista() {
        assert!(!tem_linhas(&vista_vazia()));
        let visivel = VistaDaPeca {
            visiveis: vec![[[0.0, 0.0], [1.0, 0.0]]],
            ..vista_vazia()
        };
        assert!(tem_linhas(&visivel));
        let oculta = VistaDaPeca {
            cadeias_ocultas: vec![vec![[0.0, 0.0], [1.0, 0.0]]],
            ..vista_vazia()
        };
        assert!(tem_linhas(&oculta));
    }

    fn cota_de(eixo: u8, de: usize, ate: usize) -> Cota {
        Cota {
            eixo,
            de,
            ate,
            mm: 0,
            texto: String::new(),
            lugar: LugarDaCota::default(),
            total: false,
            linha_mm: 0.0,
            letra: 0,
        }
    }

    fn posicao_de(m: f64) -> PosicaoDeCota {
        PosicaoDeCota {
            posicao_m: m,
            tipo: TipoDePosicao::Extremo,
        }
    }

    fn perto(a: Option<(f64, f64)>, b: (f64, f64)) -> bool {
        a.is_some_and(|(x, y)| (x - b.0).abs() < 1e-9 && (y - b.1).abs() < 1e-9)
    }

    #[test]
    fn intervalo_cadeia_une_as_cotas_do_eixo_e_ignora_o_outro() {
        let dc = DesenhoCotado {
            posicoes: [
                vec![posicao_de(0.010), posicao_de(0.030), posicao_de(0.050)],
                vec![posicao_de(0.002)],
            ],
            cotas: vec![cota_de(0, 0, 1), cota_de(0, 1, 2), cota_de(1, 0, 0)],
            ..DesenhoCotado::default()
        };
        // Eixo 0: as cotas 10–30 e 30–50 mm (f = 1000) dão 10–50. A cota do eixo 1 não entra.
        assert!(
            perto(intervalo_cadeia(&dc, 0, 1000.0), (10.0, 50.0)),
            "{:?}",
            intervalo_cadeia(&dc, 0, 1000.0)
        );
        // Eixo 1: só a cota de 2 mm.
        assert!(
            perto(intervalo_cadeia(&dc, 1, 1000.0), (2.0, 2.0)),
            "{:?}",
            intervalo_cadeia(&dc, 1, 1000.0)
        );
        // Sem cota no eixo: nenhum intervalo.
        let so_horizontal = DesenhoCotado {
            posicoes: dc.posicoes.clone(),
            cotas: vec![cota_de(0, 0, 1)],
            ..DesenhoCotado::default()
        };
        assert_eq!(intervalo_cadeia(&so_horizontal, 1, 1000.0), None);
    }

    #[test]
    fn intervalo_cadeia_une_cota_que_vai_de_trás_para_frente() {
        // Cota com `de` maior que `ate`: o intervalo sai em ordem crescente, e a união pega o mínimo e o máximo.
        let dc = DesenhoCotado {
            posicoes: [
                vec![posicao_de(0.030), posicao_de(0.010), posicao_de(0.050)],
                Vec::new(),
            ],
            cotas: vec![cota_de(0, 0, 1), cota_de(0, 2, 1)],
            ..DesenhoCotado::default()
        };
        assert!(
            perto(intervalo_cadeia(&dc, 0, 1000.0), (10.0, 50.0)),
            "{:?}",
            intervalo_cadeia(&dc, 0, 1000.0)
        );
    }

    /// Ponta de corte com o grosso de `t` = (0, 5) em cima da linha vertical de x = 0.
    fn grossos_de_teste() -> [[P2; 2]; 2] {
        [[[0.0, 0.0], [0.0, 10.0]], [[30.0, 0.0], [30.0, 10.0]]]
    }

    fn letra_marca(ponto: P2, ancora: AncoraForma, valor: &str) -> Elemento {
        Elemento::Texto {
            ponto,
            altura: ALT_MARCA_MM,
            vertical: false,
            ancora,
            valor: valor.to_owned(),
            titulo: false,
        }
    }

    #[test]
    fn pontas_do_corte_sem_nada_posto_ficam_como_estao() {
        let g = grossos_de_teste();
        let (saida, outro) = pontas_do_corte(g, [1.0, 0.0], "A", &[]);
        assert_eq!(saida, g);
        assert_eq!(outro, None);
    }

    #[test]
    fn pontas_do_corte_com_marca_no_meio_alonga_o_grosso_em_passos_de_6_mm() {
        let g = grossos_de_teste();
        // Marca (pena Marca) que passa pelo meio da ponta: bloqueia o passo 0.
        let marca = Elemento::Linha {
            pena: Pena::Marca,
            pontos: vec![[-4.0, 5.0], [4.0, 5.0]],
            fechada: false,
        };
        let (saida, outro) = pontas_do_corte(g, [1.0, 0.0], "A", &[marca]);
        // O grosso se alonga para fora em passos de 6 mm: a ponta de baixo desce ao menos um passo, e a de cima fica.
        assert!(saida[0][0][1] <= -PASSO_MARCA_MM + 1e-9, "{:?}", saida[0]);
        assert!(
            (saida[0][0][1] / -PASSO_MARCA_MM).fract().abs() < 1e-9,
            "{:?}",
            saida[0]
        );
        assert_eq!(saida[0][1], g[0][1]);
        assert_eq!(outro, None);
    }

    #[test]
    fn pontas_do_corte_sem_passo_livre_fica_e_aponta_a_letra_de_marca_mais_perto() {
        let g = grossos_de_teste();
        // B cruza o grosso em todos os passos (letra de marca no meio da linha). Z é texto comum, mais perto de t, e
        // não conta. C é letra de marca, mais longe que B.
        let posto = vec![
            letra_marca([0.0, 3.0], AncoraForma::MeioCentro, "B"),
            Elemento::Texto {
                ponto: [0.5, 5.0],
                altura: 2.5,
                vertical: false,
                ancora: AncoraForma::BaseEsquerda,
                valor: "Z".into(),
                titulo: false,
            },
            letra_marca([0.0, 30.0], AncoraForma::MeioCentro, "C"),
        ];
        let (saida, outro) = pontas_do_corte(g, [1.0, 0.0], "A", &posto);
        assert_eq!(saida, g, "sem passo livre, fica como está");
        assert_eq!(outro, Some("B".to_owned()));
    }

    #[test]
    fn pontas_do_corte_so_com_a_letra_que_cruza_o_grosso_nao_tem_passo_livre() {
        let g = grossos_de_teste();
        let posto = vec![letra_marca([0.0, 3.0], AncoraForma::MeioCentro, "B")];
        let (saida, outro) = pontas_do_corte(g, [1.0, 0.0], "A", &posto);
        assert_eq!(saida, g);
        assert_eq!(outro, Some("B".to_owned()));
    }

    #[test]
    fn pontas_do_corte_letra_longe_do_grosso_nao_bloqueia() {
        // Letra de marca longe do traço e da seta: o passo 0 é livre, o grosso fica e não há letra a apontar.
        let g = grossos_de_teste();
        let posto = vec![letra_marca([20.0, 30.0], AncoraForma::MeioCentro, "D")];
        let (saida, outro) = pontas_do_corte(g, [1.0, 0.0], "A", &posto);
        assert_eq!(saida, g);
        assert_eq!(outro, None);
    }

    #[test]
    fn locacao_sem_lugar_livre_sai_para_fora_do_desenho_a_11_mm() {
        // Traços em todo o disco da letra: nenhuma posição está livre. A letra sai para fora da caixa, na distância
        // mais longe (11 mm), na primeira direção que aponta para fora.
        let mut pl: Vec<Elemento> = Vec::new();
        // Cobre o disco de todas as distâncias da lista (até 41 mm), com traços de meio milímetro.
        for k in -160..=160 {
            let y = f64::from(k) * 0.5;
            pl.push(Elemento::Linha {
                pena: Pena::Visivel,
                pontos: vec![[-60.0, y], [60.0, y]],
                fechada: false,
            });
        }
        let p = [1.0, 1.0];
        locacao_na_planta(&mut pl, 100.0, 100.0, p, "P1");
        let texto = pl
            .iter()
            .find_map(|e| match e {
                Elemento::Texto { ponto, valor, .. } if valor == "P1" => Some(*ponto),
                _ => None,
            })
            .expect("letra P1");
        let longe = DISTANCIAS_LOCACAO_MM[2];
        assert!(
            (dist(texto, p) - longe).abs() < 1e-9,
            "distância {}",
            dist(texto, p)
        );
        assert!(
            texto[0] < 0.0 || texto[0] > 100.0 || texto[1] < 0.0 || texto[1] > 100.0,
            "{texto:?}"
        );
    }
}

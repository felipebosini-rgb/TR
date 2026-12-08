//! Oráculo independente de corte, aterro e revestimento (porte para Rust do oráculo da
//! revisão 2, `conferir.py`), rodado sobre seções aleatórias de semente fixa.
//!
//! O oráculo não usa a linha de escavação E da crate. Ele parte só da face acabada (saída
//! da crate, conferida pelos outros testes), do terreno e dos parâmetros, e monta o
//! revestimento por PEÇAS, cada uma um polígono simples:
//! - fundo: retângulo de 0 à borda, entre a cota do fundo e a paralela (conta inteiro);
//! - corte: quadrilátero de cada segmento revestido entre a face e a sua paralela, de canto
//!   (interseção das paralelas vizinhas) a canto; o último vai até H (altura revestida) ou
//!   até o primeiro encontro da paralela com T, procurado só além da vertical da borda
//!   (regra (ii) da revisão 3 com a decisão da revisão 4). Cada peça é partida na vertical
//!   da borda: até ela conta inteira (regra (i): sob o fundo o revestimento é integral);
//!   além dela, só abaixo de T (E é recortada por T). Se o canto C1 cai além da borda, o
//!   triângulo borda, C1, vertical da borda na paralela do fundo também conta só abaixo de
//!   T (achado A da revisão 2). É o `oraculo4.py` do revisor da revisão 4;
//! - aterro: faixa do talude (face e paralela, fechada pelas normais) recortada em x ≥ 0;
//!   até a borda, o fundo vai da cota do fundo até a mais baixa entre a paralela do fundo e
//!   a faixa; além da borda conta só a parte acima de T.
//!
//! Corte = vazio sob T acima da face + revestimento abaixo de T; aterro = face acima de T
//! menos revestimento acima de T. A área de cada peça contra T sai do recorte do polígono
//! por faixas verticais entre vértices de T (Sutherland–Hodgman escrito aqui).
//!
//! Também confere a cunha da TIN de cada lado: corte sob a linha de superfície menos corte
//! sob E (com o ponto do eixo), as duas contra T, calculadas pelo mesmo recorte.
//!
//! Terrenos: caminhada aleatória (vários passos e variações, com rocha) e alta frequência
//! (vértice a cada 0,05–0,3 m, saltos de 0,3 a 1,5 m entre vértices, em torno de uma base).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use civil_base::{Material, Ponto2, Talude, TipoTalude, tol};
use civil_secao::{
    Bermas, Lado, ParametrosLado, PerfilTransversal, Regime, Revestimento, SecaoCalculada,
    SecaoTipoCanal,
};

type P = (f64, f64);

// ---------------------------------------------------------------------------------------
// Geometria do oráculo
// ---------------------------------------------------------------------------------------

fn area(pol: &[P]) -> f64 {
    let n = pol.len();
    if n < 3 {
        return 0.0;
    }
    let (ox, oy) = pol[0];
    let mut s = 0.0;
    for i in 0..n {
        let (ax, ay) = (pol[i].0 - ox, pol[i].1 - oy);
        let (bx, by) = (pol[(i + 1) % n].0 - ox, pol[(i + 1) % n].1 - oy);
        s += ax * by - bx * ay;
    }
    0.5 * s
}

/// Peça montada no sentido horário (a face do eixo para fora e a volta pelo lado do
/// material): inverte por construção, não pelo sinal da área, porque a peça pode se
/// cruzar quando T desce abaixo da paralela.
fn horario(mut pol: Vec<P>) -> Vec<P> {
    pol.reverse();
    pol
}

fn positivo(mut pol: Vec<P>) -> Vec<P> {
    if area(&pol) < 0.0 {
        pol.reverse();
    }
    pol
}

/// Recorte do polígono pelo semiplano f ≤ 0.
fn recortar(pol: &[P], f: impl Fn(P) -> f64) -> Vec<P> {
    let n = pol.len();
    let mut out = Vec::with_capacity(n + 2);
    for i in 0..n {
        let (p, q) = (pol[i], pol[(i + 1) % n]);
        let (fp, fq) = (f(p), f(q));
        if fp <= 0.0 {
            out.push(p);
        }
        if (fp <= 0.0) != (fq <= 0.0) {
            let t = fp / (fp - fq);
            out.push((p.0 + t * (q.0 - p.0), p.1 + t * (q.1 - p.1)));
        }
    }
    out
}

fn cota(t: &[P], x: f64) -> f64 {
    if x <= t[0].0 {
        return t[0].1;
    }
    if x >= t[t.len() - 1].0 {
        return t[t.len() - 1].1;
    }
    let (mut lo, mut hi) = (0, t.len() - 1);
    while hi - lo > 1 {
        let m = (lo + hi) / 2;
        if t[m].0 <= x {
            lo = m;
        } else {
            hi = m;
        }
    }
    let (a, b) = (t[lo], t[hi]);
    a.1 + (x - a.0) / (b.0 - a.0) * (b.1 - a.1)
}

/// Integral do número de voltas do polígono na região abaixo (ou acima) de T.
fn area_contra_t(pol: &[P], t: &[P], abaixo: bool) -> f64 {
    if pol.len() < 3 {
        return 0.0;
    }
    let xmin = pol.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
    let xmax = pol.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
    let mut tot = 0.0;
    for w in t.windows(2) {
        let (a, b) = (w[0], w[1]);
        if b.0 < xmin || a.0 > xmax {
            continue;
        }
        let m = (b.1 - a.1) / (b.0 - a.0);
        let q = recortar(pol, |p| a.0 - p.0);
        let q = recortar(&q, |p| p.0 - b.0);
        let linha = |p: P| a.1 + m * (p.0 - a.0);
        let q = if abaixo {
            recortar(&q, |p| p.1 - linha(p))
        } else {
            recortar(&q, |p| linha(p) - p.1)
        };
        tot += area(&q);
    }
    tot
}

fn inter(p: P, d: P, q: P, e: P) -> Option<P> {
    let det = d.0 * e.1 - d.1 * e.0;
    if det.abs() < 1e-12 {
        return None;
    }
    let (wx, wy) = (q.0 - p.0, q.1 - p.1);
    let t = (wx * e.1 - wy * e.0) / det;
    Some((p.0 + t * d.0, p.1 + t * d.1))
}

fn dist(a: P, b: P) -> f64 {
    (b.0 - a.0).hypot(b.1 - a.1)
}

/// Peça de talude (no sentido da face) partida na vertical da borda `xb`: até ela conta
/// inteira (regra (i)); além, só abaixo de T.
fn partir(pol: &[P], xb: f64) -> Vec<Peca> {
    let mut v = Vec::new();
    let ate = recortar(pol, |p| p.0 - xb);
    if ate.len() >= 3 {
        v.push(Peca::Inteira(positivo(ate)));
    }
    let alem = recortar(pol, |p| xb - p.0);
    if alem.len() >= 3 {
        v.push(Peca::AbaixoDeT(horario(alem)));
    }
    v
}

// ---------------------------------------------------------------------------------------
// Revestimento por peças
// ---------------------------------------------------------------------------------------

enum Peca {
    /// Conta inteira (separando a parte acima e abaixo de T).
    Inteira(Vec<P>),
    /// Conta só a parte abaixo de T.
    AbaixoDeT(Vec<P>),
    /// Conta só a parte acima de T.
    AcimaDeT(Vec<P>),
}

struct Rev {
    ef: f64,
    et: f64,
    h: f64,
}

/// Peças do revestimento de um lado (coordenadas do lado). `Err` se o canto do fundo
/// passar do eixo ou a paralela não encontrar T (caso não conferido).
#[allow(clippy::too_many_lines)]
fn pecas_do_lado(
    face: &[P],
    t: &[P],
    zf: f64,
    r: &Rev,
    aterro: bool,
    b2: f64,
) -> Result<Vec<Peca>, &'static str> {
    let folga = tol::COMPRIMENTO;
    let (ef, et) = (r.ef, r.et);
    let tem_talude = face.windows(2).any(|w| dist(w[0], w[1]) > folga);
    let ret = positivo(vec![(0.0, zf), (0.0, zf - ef), (b2, zf - ef), (b2, zf)]);
    if !tem_talude || r.h <= folga {
        return Ok(vec![Peca::Inteira(ret)]);
    }
    if aterro {
        let (b, pe) = (face[0], face[face.len() - 1]);
        let l = dist(b, pe);
        let d = ((pe.0 - b.0) / l, (pe.1 - b.1) / l);
        let off = |q: P| (q.0 + et * d.1, q.1 - et * d.0);
        let quad = positivo(vec![b, pe, off(pe), off(b)]);
        let q0 = recortar(&quad, |p| -p.0);
        let fora = recortar(&q0, |p| b2 - p.0);
        let fundo_faixa = |x: f64| -> Option<f64> {
            let mut ys: Vec<f64> = Vec::new();
            for i in 0..4 {
                let (p, q) = (quad[i], quad[(i + 1) % 4]);
                if p.0.min(q.0) - 1e-15 <= x && x <= p.0.max(q.0) + 1e-15 {
                    if (q.0 - p.0).abs() < 1e-15 {
                        ys.push(p.1);
                        ys.push(q.1);
                    } else {
                        ys.push(p.1 + (x - p.0) / (q.0 - p.0) * (q.1 - p.1));
                    }
                }
            }
            ys.into_iter().reduce(f64::min)
        };
        let mut xs = vec![0.0, b2];
        xs.extend(quad.iter().map(|p| p.0).filter(|&x| x > 0.0 && x < b2));
        for i in 0..4 {
            let (p, q) = (quad[i], quad[(i + 1) % 4]);
            if (q.1 - p.1).abs() > 1e-15 {
                let s = (zf - ef - p.1) / (q.1 - p.1);
                if s > 0.0 && s < 1.0 {
                    let x = p.0 + s * (q.0 - p.0);
                    if x > 0.0 && x < b2 {
                        xs.push(x);
                    }
                }
            }
        }
        xs.sort_by(f64::total_cmp);
        xs.dedup();
        let g = |x: f64| fundo_faixa(x).map_or(zf - ef, |v| v.min(zf - ef));
        let mut baixo: Vec<P> = Vec::new();
        for w in xs.windows(2) {
            let (x0, x1) = (w[0], w[1]);
            let (u, v) = (x0 + 0.25 * (x1 - x0), x0 + 0.75 * (x1 - x0));
            let (gu, gv) = (g(u), g(v));
            let m = (gv - gu) / (v - u);
            baixo.push((x0, gu + m * (x0 - u)));
            baixo.push((x1, gu + m * (x1 - u)));
        }
        let mut pol = vec![(b2, zf), (0.0, zf)];
        pol.extend(baixo);
        return Ok(vec![
            Peca::Inteira(positivo(pol)),
            Peca::AcimaDeT(positivo(fora)),
        ]);
    }
    // corte
    let zh = zf + r.h;
    let mut revestida = vec![face[0]];
    let mut q: Option<P> = None;
    for w in face.windows(2) {
        let (a, b) = (w[0], w[1]);
        if b.1 >= zh - folga {
            let pt = if b.1 <= zh + folga {
                b
            } else {
                let s = (zh - a.1) / (b.1 - a.1);
                (a.0 + s * (b.0 - a.0), zh)
            };
            revestida.push(pt);
            q = Some(pt);
            break;
        }
        revestida.push(b);
    }
    let segs: Vec<(P, P)> = revestida
        .windows(2)
        .filter(|w| dist(w[0], w[1]) > folga)
        .map(|w| (w[0], w[1]))
        .collect();
    if segs.is_empty() {
        return Ok(vec![Peca::Inteira(ret)]);
    }
    let mut linhas: Vec<(P, P)> = vec![((0.0, zf - ef), (1.0, 0.0))];
    for &(a, b) in &segs {
        let l = dist(a, b);
        let d = ((b.0 - a.0) / l, (b.1 - a.1) / l);
        linhas.push(((a.0 + et * d.1, a.1 - et * d.0), d));
    }
    let cantos: Vec<P> = linhas
        .windows(2)
        .map(|w| inter(w[0].0, w[0].1, w[1].0, w[1].1).unwrap_or(w[1].0))
        .collect();
    if cantos[0].0 < 0.0 {
        return Err("eixo");
    }
    let mut pecas = Vec::new();
    let borda = segs[0].0;
    if cantos[0].0 > borda.0 {
        // canto além da borda: retângulo até a borda inteiro, triângulo além só abaixo de T
        pecas.push(Peca::Inteira(ret));
        pecas.push(Peca::AbaixoDeT(horario(vec![
            borda,
            cantos[0],
            (borda.0, zf - ef),
        ])));
    } else {
        pecas.push(Peca::Inteira(horario(vec![
            (0.0, zf),
            borda,
            cantos[0],
            (0.0, zf - ef),
        ])));
    }
    for (k, &(a, b)) in segs.iter().enumerate() {
        if k + 1 < segs.len() {
            pecas.extend(partir(&[a, b, cantos[k + 1], cantos[k]], borda.0));
            continue;
        }
        let (o, d) = linhas[k + 1];
        if q.is_some() {
            let h = if d.1.abs() < 1e-12 {
                (b.0 + et * d.1, b.1 - et * d.0)
            } else {
                inter(o, d, (0.0, zh), (1.0, 0.0)).ok_or("H")?
            };
            pecas.extend(partir(&[a, b, h, cantos[k]], borda.0));
        } else {
            // raio do canto na direção d até o primeiro encontro com T além da borda
            let c0 = cantos[k];
            let mut melhor: Option<f64> = None;
            for w in t.windows(2) {
                let (p1, p2) = (w[0], w[1]);
                let e = (p2.0 - p1.0, p2.1 - p1.1);
                let det = d.0 * (-e.1) - d.1 * (-e.0);
                if det.abs() < 1e-15 {
                    continue;
                }
                let (wx, wy) = (p1.0 - c0.0, p1.1 - c0.1);
                let ss = (wx * (-e.1) - wy * (-e.0)) / det;
                let uu = (d.0 * wy - d.1 * wx) / det;
                if (-1e-12..=1.0 + 1e-12).contains(&uu)
                    && ss >= -1e-9
                    && c0.0 + ss * d.0 > borda.0
                    && melhor.is_none_or(|m| ss < m)
                {
                    melhor = Some(ss);
                }
            }
            if c0.0 > borda.0 && cota(t, c0.0) <= c0.1 {
                melhor = Some(0.0);
            }
            let s = melhor.ok_or("semX")?;
            let x = (c0.0 + s * d.0, c0.1 + s * d.1);
            let mut pol = vec![a, b];
            pol.extend(t.iter().filter(|p| p.0 > b.0 && p.0 < x.0));
            pol.push(x);
            pol.push(c0);
            pecas.extend(partir(&pol, borda.0));
        }
    }
    Ok(pecas)
}

struct Oraculo {
    corte: f64,
    aterro: f64,
    revestimento: f64,
}

fn espelhar(v: &[P]) -> Vec<P> {
    v.iter().rev().map(|&(x, y)| (-x, y)).collect()
}

fn conferir(s: &SecaoCalculada, t: &[P], b: f64, zf: f64, r: Option<&Rev>) -> Option<Oraculo> {
    let b2 = 0.5 * b;
    let face: Vec<P> = s.face().iter().map(|q| (q.x, q.y)).collect();
    let i_e = face
        .iter()
        .rposition(|p| (p.0 + b2).abs() < 1e-12 && (p.1 - zf).abs() < 1e-12)?;
    let i_d = face
        .iter()
        .position(|p| (p.0 - b2).abs() < 1e-12 && (p.1 - zf).abs() < 1e-12)?;
    let fe = espelhar(&face[..=i_e]);
    let fd = face[i_d..].to_vec();
    let te = espelhar(t);
    // vazio e aterro pela face
    let (f0, f1) = (face[0], face[face.len() - 1]);
    let mut f = face.clone();
    f.push((f1.0, cota(t, f1.0)));
    f.extend(t.iter().rev().filter(|p| p.0 > f0.0 && p.0 < f1.0));
    f.push((f0.0, cota(t, f0.0)));
    let vazio = area_contra_t(&f, t, true);
    let enchido = -area_contra_t(&f, t, false);
    let (mut l, mut acima, mut abaixo) = (0.0, 0.0, 0.0);
    if let Some(r) = r {
        for (fs, ts, regime) in [
            (&fe, &te, s.regime(Lado::Esquerdo)),
            (&fd, &t.to_vec(), s.regime(Lado::Direito)),
        ] {
            let pecas = pecas_do_lado(fs, ts, zf, r, regime == Regime::Aterro, b2).ok()?;
            for p in pecas {
                match p {
                    Peca::Inteira(pol) => {
                        l += area(&pol);
                        acima += area_contra_t(&pol, ts, false);
                        abaixo += area_contra_t(&pol, ts, true);
                    }
                    Peca::AbaixoDeT(pol) => {
                        let a = area_contra_t(&pol, ts, true);
                        l += a;
                        abaixo += a;
                    }
                    Peca::AcimaDeT(pol) => {
                        let a = area_contra_t(&pol, ts, false);
                        l += a;
                        acima += a;
                    }
                }
            }
        }
    }
    Some(Oraculo {
        corte: vazio + abaixo,
        aterro: enchido - acima,
        revestimento: l,
    })
}

/// Corte sob uma linha de um lado (de x = 0 ao fim), contra T, pelo recorte do oráculo.
fn corte_sob(linha: &[P], t: &[P]) -> f64 {
    let fim = linha[linha.len() - 1];
    let mut pol = linha.to_vec();
    pol.push((fim.0, cota(t, fim.0)));
    pol.extend(t.iter().rev().filter(|p| p.0 > 0.0 && p.0 < fim.0));
    pol.push((0.0, cota(t, 0.0)));
    area_contra_t(&pol, t, true)
}

// ---------------------------------------------------------------------------------------
// Gerador
// ---------------------------------------------------------------------------------------

/// Gerador congruencial linear (constantes de Knuth, MMIX).
struct Lcg(u64);

impl Lcg {
    fn proximo(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    fn entre(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.proximo()
    }

    fn sim(&mut self, chance: f64) -> bool {
        self.proximo() < chance
    }
}

fn caminhada(g: &mut Lcg, base: f64, amplitude: f64, passo: (f64, f64)) -> Vec<Ponto2> {
    let mut v = Vec::new();
    let (mut x, mut z) = (-300.0, base);
    while x < 300.0 {
        v.push(Ponto2::novo(x, z));
        x += g.entre(passo.0, passo.1);
        z += g.entre(-amplitude, amplitude);
    }
    v.push(Ponto2::novo(300.0, z));
    v
}

fn lado(g: &mut Lcg) -> ParametrosLado {
    let talude = |g: &mut Lcg, m: Material| {
        let h = if g.sim(0.2) { 0.0 } else { g.entre(0.2, 3.0) };
        Talude::novo(h, TipoTalude::Corte, m).unwrap()
    };
    let bermas = |g: &mut Lcg| {
        if g.sim(0.5) {
            Bermas {
                altura: g.entre(0.5, 5.0),
                largura: g.entre(0.3, 4.0),
            }
        } else {
            Bermas::NENHUMA
        }
    };
    ParametrosLado {
        talude_rocha: talude(g, Material::Rocha),
        bermas_rocha: bermas(g),
        largura_transicao: if g.sim(0.5) { g.entre(0.3, 3.0) } else { 0.0 },
        talude_solo: talude(g, Material::Solo),
        bermas_solo: bermas(g),
        talude_aterro: Talude::novo(
            if g.sim(0.15) { 0.0 } else { g.entre(0.5, 3.0) },
            TipoTalude::Aterro,
            Material::Solo,
        )
        .unwrap(),
    }
}

#[derive(Default)]
struct Contagem {
    conferidas: usize,
    com_rev: usize,
    com_aterro: usize,
    rev_em_aterro: usize,
    cunhas: usize,
    cunhas_positivas: usize,
}

/// Terreno de alta frequência: vértice a cada `passo` (m) em −40 ≤ x < 40, em torno da
/// base com afastamento de ±½·`salto` (saltos entre vértices de até `salto.1`), plano fora.
fn alta_frequencia(g: &mut Lcg, base: f64, salto: (f64, f64), passo: (f64, f64)) -> Vec<Ponto2> {
    let mut v = vec![Ponto2::novo(-300.0, base)];
    let mut x = -40.0;
    while x < 40.0 {
        let sinal = if g.sim(0.5) { 1.0 } else { -1.0 };
        v.push(Ponto2::novo(
            x,
            base + sinal * 0.5 * g.entre(salto.0, salto.1),
        ));
        x += g.entre(passo.0, passo.1);
    }
    v.push(Ponto2::novo(40.0, base));
    v.push(Ponto2::novo(300.0, base));
    v
}

#[derive(Clone, Copy)]
enum Terreno {
    /// Caminhada aleatória com passo e variação por passo; fundo em −3 a 16.
    Caminhada { passo: (f64, f64), amplitude: f64 },
    /// Alta frequência (salto entre vértices); fundo de 3 abaixo a 1 acima da base.
    AltaFrequencia {
        passo: (f64, f64),
        salto: (f64, f64),
    },
}

fn rodar(semente: u64, passo: (f64, f64), amplitude: f64, n: usize) -> Contagem {
    rodar_em(semente, Terreno::Caminhada { passo, amplitude }, n)
}

fn rodar_em(semente: u64, tipo: Terreno, n: usize) -> Contagem {
    let mut g = Lcg(semente);
    let mut c = Contagem::default();
    for _ in 0..n {
        let b = if g.sim(0.1) { 0.0 } else { g.entre(0.5, 12.0) };
        let rev = g.sim(0.85).then(|| Revestimento {
            espessura_fundo: if g.sim(0.1) { 0.0 } else { g.entre(0.05, 0.8) },
            espessura_taludes: if g.sim(0.1) { 0.0 } else { g.entre(0.05, 0.8) },
            altura: if g.sim(0.1) { 0.0 } else { g.entre(0.0, 15.0) },
            material: "concreto".into(),
        });
        let (le, ld) = (lado(&mut g), lado(&mut g));
        let Ok(sec) = SecaoTipoCanal::nova(b, le, ld, rev.clone(), 200.0) else {
            continue;
        };
        let base_t = g.entre(5.0, 15.0);
        let (terreno, passo, amplitude) = match tipo {
            Terreno::Caminhada { passo, amplitude } => (
                caminhada(&mut g, base_t, amplitude, passo),
                passo,
                amplitude,
            ),
            Terreno::AltaFrequencia { passo, salto } => (
                alta_frequencia(&mut g, base_t, salto, passo),
                (0.5, 3.0),
                0.5,
            ),
        };
        let rocha = if g.sim(0.5) {
            let base = g.entre(-5.0, 10.0);
            vec![caminhada(&mut g, base, 1.5 * amplitude, passo)]
        } else {
            vec![]
        };
        let perfil = PerfilTransversal::novo(terreno.clone(), rocha).unwrap();
        let zf = match tipo {
            Terreno::Caminhada { .. } => g.entre(-3.0, 16.0),
            Terreno::AltaFrequencia { .. } => base_t + g.entre(-3.0, 1.0),
        };
        let Ok(s) = sec.montar(&perfil, zf) else {
            continue;
        };
        let t: Vec<P> = terreno.iter().map(|q| (q.x, q.y)).collect();
        let ligado = rev.as_ref().and_then(|r| {
            let nulo = |v: f64| if v > tol::COMPRIMENTO { v } else { 0.0 };
            let (ef, et) = (nulo(r.espessura_fundo), nulo(r.espessura_taludes));
            (ef > 0.0 || et > 0.0).then_some(Rev {
                ef,
                et,
                h: r.altura,
            })
        });
        let Some(o) = conferir(&s, &t, b, zf, ligado.as_ref()) else {
            continue;
        };
        let a = s.areas();
        let escala = 1e-6 * (1.0 + a.corte_total + a.aterro + a.revestimento);
        assert!(
            (a.corte_total - o.corte).abs() <= escala
                && (a.aterro - o.aterro).abs() <= escala
                && (a.revestimento - o.revestimento).abs() <= escala,
            "semente {semente}: crate (corte {}, aterro {}, rev {}) oráculo ({}, {}, {}); b {b} \
             zf {zf} rev {rev:?} regimes {:?}/{:?}",
            a.corte_total,
            a.aterro,
            a.revestimento,
            o.corte,
            o.aterro,
            o.revestimento,
            s.regime(Lado::Esquerdo),
            s.regime(Lado::Direito),
        );
        c.conferidas += 1;
        if ligado.is_some() {
            c.com_rev += 1;
            if s.regime(Lado::Esquerdo) == Regime::Aterro
                || s.regime(Lado::Direito) == Regime::Aterro
            {
                c.rev_em_aterro += 1;
            }
        }
        if a.aterro > 0.0 {
            c.com_aterro += 1;
        }
        if ligado.is_some() {
            conferir_cunhas(&s, &t, &mut c);
        }
    }
    c
}

/// Cunha de cada lado = corte sob a linha de superfície − corte sob E (com o eixo).
fn conferir_cunhas(s: &SecaoCalculada, t: &[P], c: &mut Contagem) {
    let e: Vec<P> = s.escavacao().iter().map(|q| (q.x, q.y)).collect();
    // E de cada lado começa no eixo (revisão 4, G): o primeiro ponto no eixo é do lado
    // esquerdo, o último do direito (um só, se as cotas coincidem). Sem ponto no eixo (canto
    // do fundo além do eixo), não confere.
    let no_eixo = |p: &P| p.0.abs() < 1e-12;
    let (Some(i0), Some(i1)) = (e.iter().position(no_eixo), e.iter().rposition(no_eixo)) else {
        return;
    };
    if e[..i0].iter().any(|p| p.0 > 0.0) || e[i1 + 1..].iter().any(|p| p.0 < 0.0) {
        return;
    }
    let te = espelhar(t);
    let e_esq: Vec<P> = espelhar(&e[..=i0]);
    let e_dir: Vec<P> = e[i1..].to_vec();
    for (lado, es, ts) in [
        (Lado::Esquerdo, e_esq, te.clone()),
        (Lado::Direito, e_dir, t.to_vec()),
    ] {
        let env: Vec<P> = s
            .linha_de_superficie(lado)
            .iter()
            .map(|q| (q.x, q.y))
            .collect();
        if es.is_empty() || (env.len() > 1 && env[1].0.abs() < 1e-12) {
            continue;
        }
        let mut l = vec![(0.0, es[0].1)];
        l.extend(es);
        let esperado = corte_sob(&env, &ts) - corte_sob(&l, &ts);
        let obtido = s.area_cunha_tin(lado);
        assert!(
            (esperado - obtido).abs() <= 1e-6 * (1.0 + obtido.abs()),
            "cunha {lado:?}: oráculo {esperado}, crate {obtido}"
        );
        assert!(obtido >= 0.0);
        c.cunhas += 1;
        if obtido > tol::AREA {
            c.cunhas_positivas += 1;
        }
    }
}

fn exigir(c: &Contagem, n: usize) {
    // a amostra precisa exercitar os casos (senão a conferência não diz nada)
    assert!(c.conferidas >= n / 2, "só {} conferidas", c.conferidas);
    assert!(c.com_rev >= n / 3, "só {} com revestimento", c.com_rev);
    assert!(c.com_aterro >= n / 20, "só {} com aterro", c.com_aterro);
    assert!(
        c.rev_em_aterro >= n / 20,
        "só {} revestidas em aterro",
        c.rev_em_aterro
    );
    assert!(c.cunhas >= n / 2, "só {} cunhas", c.cunhas);
    assert!(
        c.cunhas_positivas >= n / 10,
        "só {} cunhas positivas",
        c.cunhas_positivas
    );
}

#[test]
fn oraculo_passos_longos() {
    let c = rodar(7919 + 17, (2.0, 15.0), 1.0, 1500);
    exigir(&c, 1500);
}

#[test]
fn oraculo_passos_curtos() {
    let c = rodar(2 * 7919 + 17, (0.1, 1.5), 0.3, 1500);
    exigir(&c, 1500);
}

#[test]
fn oraculo_passos_muito_curtos() {
    let c = rodar(3 * 7919 + 17, (0.05, 0.6), 0.5, 1500);
    exigir(&c, 1500);
}

#[test]
fn oraculo_terreno_acidentado() {
    let c = rodar(4 * 7919 + 17, (1.0, 8.0), 2.5, 1500);
    exigir(&c, 1500);
}

#[test]
fn oraculo_terreno_com_lombadas() {
    // passos de 5 a 30 cm com variação de até 40 cm: o terreno tem lombadas estreitas que
    // cruzam duas vezes o mesmo segmento de E (achado E da revisão 3). Esta semente falha
    // se a junção dos trechos sobre T não conferir a lombada (conferido por mutante).
    let c = rodar(5 * 7919 + 17, (0.05, 0.3), 0.4, 1500);
    exigir(&c, 1500);
}

#[test]
fn oraculo_terreno_de_alta_frequencia() {
    // vértices a cada 0,05–0,3 m com saltos de 0,3 a 1,5 m (revisão 4, F: T cruzando o
    // fundo entre os cantos C1 e a paralela entre C1 e a borda). Falha sem a correção F.
    let n = 1000;
    let c = rodar_em(
        6 * 7919 + 17,
        Terreno::AltaFrequencia {
            passo: (0.05, 0.3),
            salto: (0.3, 1.5),
        },
        n,
    );
    println!(
        "alta frequência: {} conferidas, {} com revestimento, {} com aterro, {} revestidas em \
         aterro, {} cunhas ({} positivas)",
        c.conferidas, c.com_rev, c.com_aterro, c.rev_em_aterro, c.cunhas, c.cunhas_positivas
    );
    // a altura revestida raramente cabe sob T de alta frequência: poucas cunhas positivas
    assert!(
        c.cunhas_positivas >= n / 40,
        "só {} cunhas positivas",
        c.cunhas_positivas
    );
    exigir(
        &Contagem {
            cunhas_positivas: n,
            ..c
        },
        n,
    );
}

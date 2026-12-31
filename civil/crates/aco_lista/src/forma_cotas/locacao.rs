//! K11 (`forma_cotas.py`, `locacao`): pontos de locação da peça, em metros, nos eixos do mundo, sem a origem da peça.
//!
//! Cantos da base: vértices da base (a até `JUNTA_COTA` do Z mais baixo, nos vértices LOCAIS) em que
//! duas arestas vivas da base dobram mais de 30 graus. Com dois ou mais: o de menor e o de maior
//! `x + y` (empate: o de menor x). Com menos, a base é de círculos se a caixa dos círculos cobre a
//! caixa da base (folga de 1 mm nos dois eixos). Então: os centros de menor e de maior `x + y`; se
//! coincidem, o segundo é o centro mais distante do primeiro; se todos coincidem, um centro só.
//! Senão, duas pontas (meios dos lados opostos da caixa da base, na maior medida).
//!
//! Os desempates seguem o Python: o de menor `x` entre os de mesmo `x + y`, e, entre os centros
//! mais distantes, o primeiro da lista.

use std::collections::BTreeMap;

use civil_base::tol::JUNTA_COTA;

use super::{P2, PontoDeLocacao, Seg2, TipoDeLocacao};
use crate::forma_vista::circulos::circulos;
use crate::forma_vista::{Circulo, PecaForma, Referencial};

/// Giro máximo entre duas arestas vivas sem canto, em graus (CANTO).
const CANTO_GRAUS: f64 = 30.0;

/// Pontos de locação (K11) da peça: cantos da base, ou o centro. Ver a doc do módulo.
pub fn locacao(pc: &PecaForma, r: &Referencial) -> Vec<PontoDeLocacao> {
    let e = [r.e0, r.e1, r.e2];
    let p = &pc.vertices;
    let z = p.iter().map(|v| v[2]).fold(f64::INFINITY, f64::min);
    let base: Vec<bool> = p.iter().map(|v| v[2] <= z + JUNTA_COTA).collect();
    let x: Vec<f64> = p.iter().map(|v| dot(*v, e[0])).collect();
    let y: Vec<f64> = p.iter().map(|v| dot(*v, e[1])).collect();
    let canto = CANTO_GRAUS.to_radians();

    let mut viz: BTreeMap<usize, Vec<P2>> = BTreeMap::new();
    let mut segs: Vec<Seg2> = Vec::new();
    for ar in pc.arestas.iter().filter(|a| a.viva) {
        let (a, b) = ar.chave;
        if !(base.get(a).copied().unwrap_or(false) && base.get(b).copied().unwrap_or(false)) {
            continue;
        }
        let (xa, ya, xb, yb) = (at_vec(&x, a), at_vec(&y, a), at_vec(&x, b), at_vec(&y, b));
        let l = (xb - xa).hypot(yb - ya);
        if l <= 0.0 {
            continue;
        }
        let u = [(xb - xa) / l, (yb - ya) / l];
        viz.entry(a).or_default().push(u);
        viz.entry(b).or_default().push([-u[0], -u[1]]);
        segs.push([[xa, ya], [xb, yb]]);
    }

    let mut cantos: Vec<usize> = Vec::new();
    for (i, us) in &viz {
        let dobra = us.iter().enumerate().any(|(n, a)| {
            us.iter().skip(n + 1).any(|b| {
                (a[0] * b[1] - a[1] * b[0])
                    .atan2(-(a[0] * b[0] + a[1] * b[1]))
                    .abs()
                    > canto
            })
        });
        if dobra {
            cantos.push(*i);
        }
    }
    if cantos.len() >= 2 {
        let mut out: Vec<usize> = Vec::new();
        for s in [1.0, -1.0] {
            let soma = |i: usize| s * (at_vec(&x, i) + at_vec(&y, i));
            let m = cantos
                .iter()
                .map(|&i| soma(i))
                .fold(f64::INFINITY, f64::min);
            let mut melhor: Option<usize> = None;
            for &i in &cantos {
                if soma(i) <= m + JUNTA_COTA {
                    melhor = match melhor {
                        Some(j) if at_vec(&x, j) <= at_vec(&x, i) => Some(j),
                        _ => Some(i),
                    };
                }
            }
            if let Some(i) = melhor {
                out.push(i);
            }
        }
        if let [a, b] = out.as_slice()
            && a != b
        {
            return [*a, *b]
                .iter()
                .filter_map(|&i| p.get(i).copied())
                .map(|v| PontoDeLocacao {
                    ponto: v,
                    tipo: TipoDeLocacao::Canto,
                })
                .collect();
        }
    }

    // Sem dois cantos. Ponto (em metros, nos eixos do mundo, sem a origem da peça) do plano (x, y) da base, na altura `z`.
    let pt = |x: f64, y: f64| {
        [
            e[0][0] * x + e[1][0] * y + e[2][0] * z,
            e[0][1] * x + e[1][1] * y + e[2][1] * z,
            e[0][2] * x + e[1][2] * y + e[2][2] * z,
        ]
    };
    let bx: Vec<f64> = (0..p.len())
        .filter(|&i| base.get(i).copied().unwrap_or(false))
        .map(|i| at_vec(&x, i))
        .collect();
    let by: Vec<f64> = (0..p.len())
        .filter(|&i| base.get(i).copied().unwrap_or(false))
        .map(|i| at_vec(&y, i))
        .collect();
    let extremos = |v: &[f64]| {
        let lo = v.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        (lo, hi)
    };
    let ((x0, x1), (y0, y1)) = (extremos(&bx), extremos(&by));
    let (mx, my) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let circ = circulos(&segs);
    // Base só de círculos: a caixa deles cobre a caixa da base (1 mm). Um centro, ou os dois opostos.
    let cobre = |k: usize, lo: f64, hi: f64| {
        let a = circ
            .iter()
            .map(|c| super::comp(c.centro, k) - c.raio)
            .fold(f64::INFINITY, f64::min);
        let b = circ
            .iter()
            .map(|c| super::comp(c.centro, k) + c.raio)
            .fold(f64::NEG_INFINITY, f64::max);
        a <= lo + JUNTA_COTA && b >= hi - JUNTA_COTA
    };
    if cobre(0, x0, x1)
        && cobre(1, y0, y1)
        && let (Some(a), Some(b)) = (centro_de_soma(&circ, 1.0), centro_de_soma(&circ, -1.0))
    {
        let dist = |c: P2| (c[0] - a[0]).hypot(c[1] - a[1]);
        let longe = circ.iter().fold(a, |m, c| {
            if dist(c.centro) > dist(m) {
                c.centro
            } else {
                m
            }
        });
        let b = if dist(b) > JUNTA_COTA { b } else { longe };
        let centros = if dist(b) > JUNTA_COTA {
            vec![a, b]
        } else {
            vec![a]
        };
        return centros
            .iter()
            .map(|c| PontoDeLocacao {
                ponto: pt(c[0], c[1]),
                tipo: TipoDeLocacao::Centro,
            })
            .collect();
    }
    // 3. Sem círculo que sirva: dois pontos, nos meios dos lados opostos da caixa da base, nas pontas
    // da maior medida (no empate, a de e0).
    let ps = if x1 - x0 >= y1 - y0 - JUNTA_COTA {
        [(x0, my), (x1, my)]
    } else {
        [(mx, y0), (mx, y1)]
    };
    ps.iter()
        .map(|&(px, py)| PontoDeLocacao {
            ponto: pt(px, py),
            tipo: TipoDeLocacao::Ponta,
        })
        .collect()
}

/// Centro com o menor (`s = 1`) ou o maior (`s = -1`) de `x + y` entre os círculos, com a folga de
/// `JUNTA_COTA` no `x + y`; no empate de `x`, o primeiro da lista (o `min` do Python).
fn centro_de_soma(circ: &[Circulo], s: f64) -> Option<P2> {
    let soma = |c: &Circulo| s * (c.centro[0] + c.centro[1]);
    let m = circ.iter().map(soma).fold(f64::INFINITY, f64::min);
    let mut melhor: Option<P2> = None;
    for c in circ {
        if soma(c) <= m + JUNTA_COTA {
            melhor = match melhor {
                Some(b) if b[0] <= c.centro[0] => Some(b),
                _ => Some(c.centro),
            };
        }
    }
    melhor
}

/// Produto escalar de dois vetores de 3 componentes.
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Valor de um vetor por índice, zero fora da lista.
fn at_vec(v: &[f64], i: usize) -> f64 {
    v.get(i).copied().unwrap_or(0.0)
}

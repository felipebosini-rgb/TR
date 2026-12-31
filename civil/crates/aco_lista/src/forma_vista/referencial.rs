//! Referencial da peça (V1 e V2 do protótipo `forma_vista.py`, função `referencial`).
//!
//! A frente é a maior face plana vertical: triângulos verticais de mesma direção e mesmo plano somam
//! área. Empate (0,1 % da área, o caso comum de frente e fundo iguais): vale a face que deixa o centro
//! de massa do sólido à ESQUERDA do meio da caixa da peça (folga de 1 mm); depois a que o deixa mais
//! longe do observador; só em peça simétrica nos dois sentidos, a normal mais perto de -Y, depois de
//! -X. `e1` é o sentido do olhar da vista frontal (contra a normal da frente), `e0 = e1 × Z` (direita
//! da vista frontal) e `e2 = Z`. Sem face plana vertical, são os eixos do desenho.

use std::f64::consts::TAU;

use civil_base::tol;

use super::peca::PecaForma;
use super::plano::cmp_f;
use super::superficie::{V3, cruz, norma, produto, sub, unitaria};

/// Face de frente da peça (V1): a maior face plana vertical, com a área e a normal dela.
#[derive(Debug, Clone, PartialEq)]
pub struct FrenteDaPeca {
    /// Área da face de frente, em metros quadrados.
    pub area_m2: f64,
    /// Normal unitária da face de frente (aponta para fora da peça).
    pub normal: [f64; 3],
    /// Quantas faces disputaram o empate (área dentro de 0,1 % da maior).
    pub empate: usize,
    /// `true` se a peça é simétrica nos dois sentidos (o centro de massa cai no meio da caixa).
    pub simetrica: bool,
}

/// Referencial da peça (V1 e V2): eixos `e0` (direita da vista frontal), `e1` (sentido do olhar da
/// frontal), `e2` (Z) e a face de frente, se houver.
#[derive(Debug, Clone, PartialEq)]
pub struct Referencial {
    /// Direita da vista frontal.
    pub e0: [f64; 3],
    /// Sentido do olhar da vista frontal (contra a normal da frente).
    pub e1: [f64; 3],
    /// Vertical (Z).
    pub e2: [f64; 3],
    /// Face de frente, se a peça tem face plana vertical.
    pub frente: Option<FrenteDaPeca>,
}

impl Referencial {
    /// Direção do norte (+Y do desenho) no papel da planta alinhada à peça: `(e0.y, e1.y)` (V2).
    pub fn norte_na_planta(&self) -> [f64; 2] {
        [self.e0[1], self.e1[1]]
    }

    /// Eixos do desenho (X, Y, Z), sem face de frente: é o caso sem face plana vertical.
    pub(crate) fn identidade() -> Self {
        Self {
            e0: [1.0, 0.0, 0.0],
            e1: [0.0, 1.0, 0.0],
            e2: [0.0, 0.0, 1.0],
            frente: None,
        }
    }
}

/// Face plana vertical de um triângulo: normal unitária, área do triângulo e o primeiro canto.
#[derive(Debug, Clone, Copy)]
struct Vertical {
    n: V3,
    area: f64,
    a0: V3,
}

/// Face plana vertical já agrupada: área somada e normal do maior triângulo do grupo.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Face {
    /// Área somada dos triângulos da face, em metros quadrados.
    pub(crate) area: f64,
    /// Normal unitária da face (para fora da peça).
    pub(crate) n: V3,
}

/// Vértice `i` da peça, em metros (sem a origem); índice inexistente vira a origem.
fn ponto(pc: &PecaForma, i: usize) -> V3 {
    pc.vertices.get(i).copied().unwrap_or([0.0; 3])
}

/// Eixos da vista frontal para a normal `n`: `[e0, e1, e2]` (V2).
fn eixos(n: V3) -> [V3; 3] {
    let [n0, n1, _] = n;
    let e1 = unitaria([-n0, -n1, 0.0]);
    let e2 = [0.0, 0.0, 1.0];
    [cruz(e1, e2), e1, e2]
}

/// Sinal do centro de massa em relação ao meio da caixa: 0 dentro de `CENTRO_FRENTE`.
fn sinal_do_centro(c: f64) -> i64 {
    if c.abs() < tol::CENTRO_FRENTE {
        0
    } else if c > 0.0 {
        1
    } else {
        -1
    }
}

/// Número de casas de 1 µm (6 casas decimais) de um valor, arredondado: chave de comparação.
fn seis_casas(x: f64) -> i64 {
    (x * 1e6).round_ties_even() as i64
}

/// Chave de desempate de uma face (`chave` do protótipo): `(-s0, s1, round(-n1, 6), round(-n0, 6))`.
/// `s0`, `s1` dizem de que lado do meio da caixa fica o centro de massa, nos eixos da frontal.
fn chave(n: V3, cg: V3, vertices: &[V3]) -> (i64, i64, i64, i64) {
    let [e0, e1, e2] = eixos(n);
    let linhas = [e0, e1, e2];
    let mut faixa = [(f64::INFINITY, f64::NEG_INFINITY); 3];
    for v in vertices {
        for (f, ek) in faixa.iter_mut().zip(linhas.iter()) {
            let q = produto(*ek, *v);
            f.0 = f.0.min(q);
            f.1 = f.1.max(q);
        }
    }
    let [f0, f1, _] = faixa;
    let c0 = produto(e0, cg) - (f0.0 + f0.1) / 2.0;
    let c1 = produto(e1, cg) - (f1.0 + f1.1) / 2.0;
    let s0 = sinal_do_centro(c0);
    let s1 = sinal_do_centro(c1);
    let [n0, n1, _] = n;
    (-s0, s1, seis_casas(-n1), seis_casas(-n0))
}

/// Faces planas verticais da peça (V1): as que disputam a frente, agrupadas por direção e plano. Vazio se a
/// peça não tem nenhuma. Usado pela frente e pelo movimento da peça (`movimento`).
pub(crate) fn faces_verticais(pc: &PecaForma) -> Vec<Face> {
    let mut verticais: Vec<Vertical> = Vec::new();
    for (t, tr) in pc.triangulos.iter().enumerate() {
        let [i0, i1, i2] = *tr;
        let (a, b, c) = (ponto(pc, i0), ponto(pc, i1), ponto(pc, i2));
        let nrm = cruz(sub(b, a), sub(c, a));
        let ar = norma(nrm) / 2.0;
        if ar.is_nan() || ar <= tol::NULO_VISTA {
            continue;
        }
        let n = unitaria(nrm);
        let [_, _, nz] = n;
        let face = pc.face_do_triangulo.get(t).copied().unwrap_or(0);
        let plana = pc.plana.get(face).copied().unwrap_or(false);
        if nz.abs() <= tol::VERTICAL_VISTA && plana {
            verticais.push(Vertical { n, area: ar, a0: a });
        }
    }
    if verticais.is_empty() {
        return Vec::new();
    }

    // Agrupa as normais por ângulo (DIRECAO_FRENTE), na ordem estável do ângulo.
    let angulo = |i: usize| -> f64 {
        let [nx, ny, _] = verticais.get(i).map(|v| v.n).unwrap_or([0.0; 3]);
        ny.atan2(nx)
    };
    let mut ordem: Vec<usize> = (0..verticais.len()).collect();
    ordem.sort_by(|&i, &j| cmp_f(angulo(i), angulo(j)));
    let mut grupos: Vec<Vec<usize>> = Vec::new();
    for &i in &ordem {
        let cabe = grupos
            .last()
            .and_then(|g| g.last())
            .is_some_and(|&ult| angulo(i) - angulo(ult) <= tol::DIRECAO_FRENTE);
        if cabe {
            if let Some(g) = grupos.last_mut() {
                g.push(i);
            }
        } else {
            grupos.push(vec![i]);
        }
    }
    if grupos.len() > 1 {
        let ini = grupos.first().and_then(|g| g.first()).copied();
        let fim = grupos.last().and_then(|g| g.last()).copied();
        if let (Some(ini), Some(fim)) = (ini, fim)
            && angulo(ini) + TAU - angulo(fim) <= tol::DIRECAO_FRENTE
        {
            let ultimo = grupos.pop().unwrap_or_default();
            if let Some(primeiro) = grupos.first_mut() {
                let antigo = std::mem::take(primeiro);
                let mut novo = ultimo;
                novo.extend(antigo);
                *primeiro = novo;
            }
        }
    }

    // Faces: dentro de cada grupo, os triângulos são separados pelo plano (DIRECAO e PLANO_FRENTE).
    let mut faces: Vec<Face> = Vec::new();
    for gr in &grupos {
        let mut melhor: Option<usize> = None;
        for &i in gr {
            let av = verticais.get(i).map(|v| v.area).unwrap_or(0.0);
            let maior = melhor
                .and_then(|m| verticais.get(m))
                .map(|v| v.area)
                .unwrap_or(f64::NEG_INFINITY);
            if av > maior {
                melhor = Some(i);
            }
        }
        let Some(j) = melhor else { continue };
        let n = verticais.get(j).map(|v| v.n).unwrap_or([0.0; 3]);
        let mut off: Vec<(f64, usize)> = gr
            .iter()
            .filter_map(|&i| verticais.get(i).map(|v| (produto(v.a0, n), i)))
            .collect();
        off.sort_by(|x, y| cmp_f(x.0, y.0).then(x.1.cmp(&y.1)));
        let mut cur: Vec<(f64, usize)> = Vec::new();
        for &(o, i) in &off {
            if let Some(&(ult, _)) = cur.last() {
                if o - ult <= tol::PLANO_FRENTE {
                    cur.push((o, i));
                    continue;
                }
                faces.push(Face {
                    area: soma_areas(&cur, &verticais),
                    n,
                });
                cur.clear();
            }
            cur.push((o, i));
        }
        if !cur.is_empty() {
            faces.push(Face {
                area: soma_areas(&cur, &verticais),
                n,
            });
        }
    }

    faces
}

/// Centro de massa do sólido (soma de volumes de tetraedros com a origem), no sistema da peça.
pub(crate) fn centro_de_massa(pc: &PecaForma) -> V3 {
    let mut v6_total = 0.0_f64;
    let mut cg = [0.0_f64; 3];
    for tr in &pc.triangulos {
        let [i0, i1, i2] = *tr;
        let (a, b, c) = (ponto(pc, i0), ponto(pc, i1), ponto(pc, i2));
        let v6 = produto(a, cruz(b, c));
        v6_total += v6;
        let [ax, ay, az] = a;
        let [bx, by, bz] = b;
        let [cx, cy, cz] = c;
        let somas = [ax + bx + cx, ay + by + cy, az + bz + cz];
        for (acc, s) in cg.iter_mut().zip(somas) {
            *acc += v6 * s / 4.0;
        }
    }
    let [g0, g1, g2] = cg;
    [g0 / v6_total, g1 / v6_total, g2 / v6_total]
}

/// Referencial de uma peça (V1 e V2). Sem face plana vertical, devolve os eixos do desenho.
pub(crate) fn calcular(pc: &PecaForma) -> Referencial {
    let faces = faces_verticais(pc);
    let amax = faces
        .iter()
        .map(|f| f.area)
        .fold(f64::NEG_INFINITY, f64::max);
    let cand: Vec<Face> = faces
        .iter()
        .copied()
        .filter(|f| f.area >= amax * (1.0 - tol::EMPATE_FRENTE))
        .collect();

    let cg = centro_de_massa(pc);
    let vertices = &pc.vertices;

    // A maior área vence; no empate, a de maior chave (o primeiro, se a chave também empatar).
    let mut escolhido: Option<((i64, i64, i64, i64), Face)> = None;
    for f in &cand {
        let k = chave(f.n, cg, vertices);
        let troca = match &escolhido {
            None => true,
            Some((kb, _)) => k > *kb,
        };
        if troca {
            escolhido = Some((k, *f));
        }
    }
    let Some((k, f)) = escolhido else {
        return Referencial::identidade();
    };
    let [e0, e1, e2] = eixos(f.n);
    Referencial {
        e0,
        e1,
        e2,
        frente: Some(FrenteDaPeca {
            area_m2: f.area,
            normal: f.n,
            empate: cand.len(),
            simetrica: k.0 == 0 && k.1 == 0,
        }),
    }
}

/// Soma das áreas dos triângulos de um grupo de faces, na ordem do grupo.
fn soma_areas(cur: &[(f64, usize)], verticais: &[Vertical]) -> f64 {
    cur.iter()
        .map(|&(_, i)| verticais.get(i).map(|v| v.area).unwrap_or(0.0))
        .fold(0.0_f64, |acc, a| acc + a)
}

impl PecaForma {
    /// Referencial da peça (V1 e V2): frente, `e0`, `e1` e `e2`.
    pub fn referencial(&self) -> Referencial {
        calcular(self)
    }
}

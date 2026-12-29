//! Superfícies das faces da peça (N1 e N2 do protótipo `superficie.py`).
//!
//! A normal exata de um ponto sai da fórmula da superfície, nunca da malha: plano pela normal;
//! cone pelo raio na altura e pelo semiângulo; esfera pelo ponto menos o centro; toro pelo ponto
//! menos o ponto mais perto do círculo do eixo; spline pelo produto `Su × Sv` no (u, v) achado por
//! Gauss-Newton. O sinal não sai daqui: quem vira a normal para o lado da malha é `peca.rs` (N3).
//! A normal indefinida (ápice, centro, eixo, `Su × Sv` nulo) e a superfície sem leitor viram `None`;
//! quem decide a média dos triângulos da face é `peca.rs` (N4).

use civil_base::tol;

/// Passos da grade inicial da spline em `u` (9 amostras) e `v` (33), para achar (u, v) do ponto.
const GRADE_U: usize = 9;
/// Passos da grade inicial da spline em `v`.
const GRADE_V: usize = 33;
/// Voltas de Gauss-Newton por ponto da spline.
const VOLTAS_GAUSS_NEWTON: usize = 30;

/// Vetor de três coordenadas, em metros (ou adimensional, para normais).
pub(crate) type V3 = [f64; 3];

/// Superfície de uma face da peça (linha `S` do arquivo de entrada).
#[derive(Debug, Clone, PartialEq)]
pub enum SuperficieFace {
    /// Plano que passa por `ponto`, com normal `normal` (não precisa ser unitária).
    Plano {
        /// Ponto do plano, em metros.
        ponto: [f64; 3],
        /// Normal do plano (qualquer módulo acima de `SUPERFICIE_NULA`).
        normal: [f64; 3],
    },
    /// Cone (o cilindro é cone com `seno_semi = 0`): eixo a partir de `centro`, raio `raio` no centro.
    Cone {
        /// Centro da base do cone, em metros.
        centro: [f64; 3],
        /// Direção do eixo (qualquer módulo acima de `SUPERFICIE_NULA`).
        eixo: [f64; 3],
        /// Raio da base, em metros.
        raio: f64,
        /// Seno do semiângulo (0 para cilindro).
        seno_semi: f64,
        /// Cosseno do semiângulo (módulo acima de `SUPERFICIE_NULA`).
        cos_semi: f64,
    },
    /// Esfera de centro `centro` e raio `raio`.
    Esfera {
        /// Centro, em metros.
        centro: [f64; 3],
        /// Raio, em metros.
        raio: f64,
    },
    /// Toro de centro `centro`, com o eixo na direção `normal`.
    Toro {
        /// Centro do toro, em metros.
        centro: [f64; 3],
        /// Direção do eixo do toro.
        normal: [f64; 3],
        /// Raio do círculo do eixo, em metros.
        raio_maior: f64,
        /// Raio do tubo, em metros.
        raio_menor: f64,
    },
    /// B-spline racional (LOFT).
    Spline(SplineRacional),
    /// Superfície sem leitor de normal: a normal vem da média dos triângulos (N4).
    SemLeitor,
}

/// B-spline racional como o ACIS guarda: pesos já multiplicados nos pontos homogêneos.
#[derive(Debug, Clone, PartialEq)]
pub struct SplineRacional {
    /// Grau em `u`.
    pub grau_u: usize,
    /// Grau em `v`.
    pub grau_v: usize,
    /// Número de pontos de controle em `u`.
    pub nu: usize,
    /// Número de pontos de controle em `v`.
    pub nv: usize,
    /// Nós em `u` (`nu + grau_u + 1` valores, não decrescentes).
    pub u_nos: Vec<f64>,
    /// Nós em `v` (`nv + grau_v + 1` valores, não decrescentes).
    pub v_nos: Vec<f64>,
    /// Pontos homogêneos `[x·w, y·w, z·w, w]`, `nu · nv` deles, com `u` mais rápido.
    pub pontos: Vec<[f64; 4]>,
}

/// Coordenada do vetor `v` no índice `i`. O índice já foi conferido pela `valida`; fora dele vale 0,0.
fn valor(v: &[f64], i: usize) -> f64 {
    v.get(i).copied().unwrap_or(0.0)
}

/// Soma `x` na posição `i` do vetor `v`, se ela existir.
fn soma_na_posicao(v: &mut [f64], i: usize, x: f64) {
    if let Some(s) = v.get_mut(i) {
        *s += x;
    }
}

/// Igualdade exata de dois floats, sem `==` (dois NaN não são iguais).
fn iguais(a: f64, b: f64) -> bool {
    a.partial_cmp(&b) == Some(std::cmp::Ordering::Equal)
}

/// Valor `i` de uma grade `linspace(a, b, n)` do numpy: o último é `b` exato.
fn linspace(a: f64, b: f64, n: usize, i: usize) -> f64 {
    if i + 1 >= n {
        b
    } else {
        let passo = (b - a) / ((n - 1) as f64);
        (i as f64) * passo + a
    }
}

/// Produto escalar `a · b`.
pub(crate) fn produto(a: V3, b: V3) -> f64 {
    let [a0, a1, a2] = a;
    let [b0, b1, b2] = b;
    a0 * b0 + a1 * b1 + a2 * b2
}

/// Soma de vetores.
pub(crate) fn soma(a: V3, b: V3) -> V3 {
    let [a0, a1, a2] = a;
    let [b0, b1, b2] = b;
    [a0 + b0, a1 + b1, a2 + b2]
}

/// Diferença de vetores `a - b`.
pub(crate) fn sub(a: V3, b: V3) -> V3 {
    let [a0, a1, a2] = a;
    let [b0, b1, b2] = b;
    [a0 - b0, a1 - b1, a2 - b2]
}

/// Vetor `a` vezes o escalar `s`.
pub(crate) fn escala(a: V3, s: f64) -> V3 {
    let [a0, a1, a2] = a;
    [a0 * s, a1 * s, a2 * s]
}

/// Produto vetorial `a × b`.
pub(crate) fn cruz(a: V3, b: V3) -> V3 {
    let [a0, a1, a2] = a;
    let [b0, b1, b2] = b;
    [a1 * b2 - a2 * b1, a2 * b0 - a0 * b2, a0 * b1 - a1 * b0]
}

/// Módulo do vetor.
pub(crate) fn norma(a: V3) -> f64 {
    produto(a, a).sqrt()
}

/// Vetor unitário (`UNI` do protótipo): divide por `max(|a|, f64::MIN_POSITIVE)`; o nulo sai nulo.
pub(crate) fn unitaria(a: V3) -> V3 {
    let m = norma(a).max(f64::MIN_POSITIVE);
    let [a0, a1, a2] = a;
    [a0 / m, a1 / m, a2 / m]
}

/// Normal indefinida se o módulo for menor que meio: `None`; senão, a própria normal unitária.
/// É o critério `nulo = norm < .5` do protótipo (N4).
fn definida(n: V3) -> Option<V3> {
    if norma(n) < 0.5 { None } else { Some(n) }
}

/// Todas as coordenadas do vetor são finitas.
fn finito(a: V3) -> bool {
    a.iter().all(|x| x.is_finite())
}

/// Funções de base de grau `k` e suas derivadas no ponto `t` (`_base` do protótipo).
/// Devolve `(N, D)`, cada um com `len(nos) - k - 1` valores.
fn base_bspline(k: usize, nos: &[f64], t: f64) -> (Vec<f64>, Vec<f64>) {
    let m = nos.len().saturating_sub(k + 1);
    let t = t.max(valor(nos, k)).min(valor(nos, m));
    let n_nos = nos.len().saturating_sub(1);
    let ult = (0..n_nos)
        .rev()
        .find(|&i| valor(nos, i) < valor(nos, i + 1))
        .unwrap_or(0);
    let mut n: Vec<f64> = (0..n_nos)
        .map(|i| {
            let (ti, tj) = (valor(nos, i), valor(nos, i + 1));
            let dentro = ti <= t && t < tj;
            let fim = i == ult && iguais(t, tj);
            if dentro || fim { 1.0 } else { 0.0 }
        })
        .collect();
    let mut ant = n.clone();
    for g in 1..=k {
        ant = n.clone();
        let tam = n_nos.saturating_sub(g);
        let mut prox = vec![0.0; tam];
        for (i, cada) in prox.iter_mut().enumerate() {
            let ti = valor(nos, i);
            if valor(nos, i + g) > ti {
                *cada += (t - ti) / (valor(nos, i + g) - ti) * valor(&n, i);
            }
            if valor(nos, i + g + 1) > valor(nos, i + 1) {
                *cada += (valor(nos, i + g + 1) - t) / (valor(nos, i + g + 1) - valor(nos, i + 1))
                    * valor(&n, i + 1);
            }
        }
        n = prox;
    }
    let kf = k as f64;
    let mut d = vec![0.0; m];
    for i in 0..m {
        if valor(nos, i + k) > valor(nos, i) {
            soma_na_posicao(
                &mut d,
                i,
                kf / (valor(nos, i + k) - valor(nos, i)) * valor(&ant, i),
            );
        }
        if valor(nos, i + k + 1) > valor(nos, i + 1) {
            soma_na_posicao(
                &mut d,
                i,
                -(kf / (valor(nos, i + k + 1) - valor(nos, i + 1)) * valor(&ant, i + 1)),
            );
        }
    }
    (n, d)
}

impl SplineRacional {
    /// Ponto `S(u, v)` e derivadas `(S, Su, Sv)` (`em` do protótipo, um ponto por vez).
    pub(crate) fn em(&self, u: f64, v: f64) -> (V3, V3, V3) {
        let (a, da) = base_bspline(self.grau_u, &self.u_nos, u);
        let (b, db) = base_bspline(self.grau_v, &self.v_nos, v);
        let mut h = [0.0_f64; 4];
        let mut hu = [0.0_f64; 4];
        let mut hv = [0.0_f64; 4];
        for (linha, (bj, dbj)) in self
            .pontos
            .chunks(self.nu.max(1))
            .zip(b.iter().zip(db.iter()))
        {
            for (p, (ai, dai)) in linha.iter().zip(a.iter().zip(da.iter())) {
                for (((hk, huk), hvk), pk) in h
                    .iter_mut()
                    .zip(hu.iter_mut())
                    .zip(hv.iter_mut())
                    .zip(p.iter())
                {
                    *hk += bj * ai * pk;
                    *huk += bj * dai * pk;
                    *hvk += dbj * ai * pk;
                }
            }
        }
        let [hx, hy, hz, hw] = h;
        let [ux, uy, uz, uw] = hu;
        let [vx, vy, vz, vw] = hv;
        let (sx, sy, sz) = (hx / hw, hy / hw, hz / hw);
        let s = [sx, sy, sz];
        let su = [
            (ux - sx * uw) / hw,
            (uy - sy * uw) / hw,
            (uz - sz * uw) / hw,
        ];
        let sv = [
            (vx - sx * vw) / hw,
            (vy - sy * vw) / hw,
            (vz - sz * vw) / hw,
        ];
        (s, su, sv)
    }

    /// Amostras da grade inicial (`GRADE_U` × `GRADE_V`), na ordem de `achar`: `(u, v, ponto)`. Sai
    /// uma vez por face (K6c), e não uma vez por vértice.
    pub(crate) fn amostras(&self) -> Vec<(f64, f64, V3)> {
        let u0 = valor(&self.u_nos, self.grau_u);
        let u1 = valor(&self.u_nos, self.nu);
        let v0 = valor(&self.v_nos, self.grau_v);
        let v1 = valor(&self.v_nos, self.nv);
        let mut out = Vec::with_capacity(GRADE_U * GRADE_V);
        for iv in 0..GRADE_V {
            let vv = linspace(v0, v1, GRADE_V, iv);
            for iu in 0..GRADE_U {
                let uu = linspace(u0, u1, GRADE_U, iu);
                out.push((uu, vv, self.em(uu, vv).0));
            }
        }
        out
    }

    /// Acha (u, v) do ponto `p` por Gauss-Newton, a partir da melhor amostra de `grade` (a grade de
    /// `amostras`), com 30 voltas e `clip` no domínio (`achar` do protótipo).
    pub(crate) fn achar_com(&self, p: V3, grade: &[(f64, f64, V3)]) -> (f64, f64) {
        let u0 = valor(&self.u_nos, self.grau_u);
        let u1 = valor(&self.u_nos, self.nu);
        let v0 = valor(&self.v_nos, self.grau_v);
        let v1 = valor(&self.v_nos, self.nv);
        let (mut u, mut v) = (u0, v0);
        let mut melhor = f64::INFINITY;
        for &(uu, vv, ponto) in grade {
            let d = norma(sub(p, ponto));
            if d < melhor {
                melhor = d;
                u = uu;
                v = vv;
            }
        }
        for _ in 0..VOLTAS_GAUSS_NEWTON {
            let (s, su, sv) = self.em(u, v);
            let r = sub(p, s);
            let a = produto(su, su);
            let b = produto(su, sv);
            let c = produto(sv, sv);
            let e = produto(su, r);
            let f = produto(sv, r);
            let det = (a * c - b * b).max(f64::MIN_POSITIVE);
            let nu_ = (u + (c * e - b * f) / det).max(u0).min(u1);
            let nv_ = (v + (a * f - b * e) / det).max(v0).min(v1);
            u = nu_;
            v = nv_;
        }
        (u, v)
    }

    /// Validação da spline: graus, contagens, nós, pesos e domínio (ver `valida`).
    fn valida(&self) -> bool {
        let (gu, gv, nu, nv) = (self.grau_u, self.grau_v, self.nu, self.nv);
        if gu < 1 || gv < 1 || nu <= gu || nv <= gv {
            return false;
        }
        if self.u_nos.len() != nu.saturating_add(gu).saturating_add(1)
            || self.v_nos.len() != nv.saturating_add(gv).saturating_add(1)
        {
            return false;
        }
        if nu.checked_mul(nv) != Some(self.pontos.len()) {
            return false;
        }
        let nos_ok = |nos: &[f64]| {
            nos.iter().all(|x| x.is_finite())
                && nos.iter().zip(nos.iter().skip(1)).all(|(a, b)| b >= a)
        };
        if !nos_ok(&self.u_nos) || !nos_ok(&self.v_nos) {
            return false;
        }
        if valor(&self.u_nos, nu) - valor(&self.u_nos, gu) <= 0.0
            || valor(&self.v_nos, nv) - valor(&self.v_nos, gv) <= 0.0
        {
            return false;
        }
        self.pontos.iter().all(|&[x, y, z, w]| {
            x.is_finite() && y.is_finite() && z.is_finite() && w.is_finite() && w > 0.0
        })
    }
}

impl SuperficieFace {
    /// Normal exata (sem sinal) e distância do ponto à superfície (N1). Devolve `None` se não há
    /// leitor. Normal interna `None` = indefinida ali (ápice de cone, centro de esfera, eixo do toro,
    /// `Su × Sv` nulo); o chamador usa a média dos triângulos da face (N4).
    #[cfg(test)]
    pub(crate) fn normal_e_distancia(&self, p: V3) -> Option<(Option<V3>, f64)> {
        self.normal_e_distancia_com(p, &self.amostras_da_face())
    }

    /// Amostras da grade inicial da spline desta face (vazio se não é spline). Quem acha normais de
    /// vários vértices da mesma face calcula uma vez e passa para `normal_e_distancia_com` (K6c).
    pub(crate) fn amostras_da_face(&self) -> Vec<(f64, f64, V3)> {
        match self {
            Self::Spline(s) => s.amostras(),
            _ => Vec::new(),
        }
    }

    /// Como `normal_e_distancia`, com a grade de amostras da face já calculada (`amostras_da_face`).
    pub(crate) fn normal_e_distancia_com(
        &self,
        p: V3,
        grade: &[(f64, f64, V3)],
    ) -> Option<(Option<V3>, f64)> {
        match self {
            Self::Plano { ponto, normal } => {
                let n = unitaria(*normal);
                Some((Some(n), produto(sub(p, *ponto), n).abs()))
            }
            Self::Cone {
                centro,
                eixo,
                raio,
                seno_semi,
                cos_semi,
            } => {
                let a = unitaria(*eixo);
                let w = sub(p, *centro);
                let h = produto(w, a);
                let rad = sub(w, escala(a, h));
                let r = norma(rad);
                let tg = seno_semi / cos_semi;
                let normal = if r < tol::SUPERFICIE_NULA {
                    None
                } else {
                    definida(unitaria(sub(unitaria(rad), escala(a, tg))))
                };
                let dist = (r - (raio.abs() + h * tg).abs()).abs() / (1.0 + tg * tg).sqrt();
                Some((normal, dist))
            }
            Self::Esfera { centro, raio } => {
                let w = sub(p, *centro);
                let normal = definida(unitaria(w));
                Some((normal, (norma(w) - raio.abs()).abs()))
            }
            Self::Toro {
                centro,
                normal,
                raio_maior,
                raio_menor,
            } => {
                let a = unitaria(*normal);
                let w = sub(p, *centro);
                let rad = sub(w, escala(a, produto(w, a)));
                let t = sub(w, escala(unitaria(rad), raio_maior.abs()));
                let normal = if norma(rad) < tol::SUPERFICIE_NULA {
                    None
                } else {
                    definida(unitaria(t))
                };
                Some((normal, (norma(t) - raio_menor.abs()).abs()))
            }
            Self::Spline(s) => {
                let (u, v) = s.achar_com(p, grade);
                let (sp, su, sv) = s.em(u, v);
                let n = cruz(su, sv);
                let ruim = norma(n)
                    < tol::PARAMETRICA_NULA * (norma(su) * norma(sv)).max(tol::PARAMETRICA_MINIMA);
                let normal = if ruim { None } else { definida(unitaria(n)) };
                Some((normal, norma(sub(p, sp))))
            }
            Self::SemLeitor => None,
        }
    }

    /// Normal exata e distância COM SINAL de `p` à superfície, ao longo dela (`com_sinal` do
    /// protótipo, A9 da rodada 2): positiva do lado da normal. `grade` é a grade de amostras da face
    /// (`amostras_da_face`), calculada uma vez por face. `None` sem leitor ou com normal indefinida
    /// (ápice de cone, centro de esfera, eixo do toro, `Su × Sv` nulo).
    pub(crate) fn com_sinal(&self, p: V3, grade: &[(f64, f64, V3)]) -> Option<(V3, f64)> {
        match self {
            Self::Plano { ponto, normal } => {
                let n = unitaria(*normal);
                Some((n, produto(sub(p, *ponto), n)))
            }
            Self::Cone {
                centro,
                eixo,
                raio,
                seno_semi,
                cos_semi,
            } => {
                let a = unitaria(*eixo);
                let w = sub(p, *centro);
                let h = produto(w, a);
                let rad = sub(w, escala(a, h));
                let r = norma(rad);
                if r < tol::SUPERFICIE_NULA {
                    return None;
                }
                let tg = seno_semi / cos_semi;
                let rh = raio.abs() + h * tg;
                let normal = if rh < 0.0 {
                    definida(unitaria(soma(unitaria(rad), escala(a, tg))))?
                } else {
                    definida(unitaria(sub(unitaria(rad), escala(a, tg))))?
                };
                let d = (r - rh.abs()) / (1.0 + tg * tg).sqrt();
                Some((normal, d))
            }
            Self::Esfera { centro, raio } => {
                let w = sub(p, *centro);
                let normal = definida(unitaria(w))?;
                Some((normal, norma(w) - raio.abs()))
            }
            Self::Toro {
                centro,
                normal,
                raio_maior,
                raio_menor,
            } => {
                let a = unitaria(*normal);
                let w = sub(p, *centro);
                let rad = sub(w, escala(a, produto(w, a)));
                if norma(rad) < tol::SUPERFICIE_NULA {
                    return None;
                }
                let t = sub(w, escala(unitaria(rad), raio_maior.abs()));
                let n = definida(unitaria(t))?;
                Some((n, norma(t) - raio_menor.abs()))
            }
            Self::Spline(s) => {
                let (u, v) = s.achar_com(p, grade);
                let (sp, su, sv) = s.em(u, v);
                let n = cruz(su, sv);
                let ruim = norma(n)
                    < tol::PARAMETRICA_NULA * (norma(su) * norma(sv)).max(tol::PARAMETRICA_MINIMA);
                if ruim {
                    return None;
                }
                let normal = definida(unitaria(n))?;
                Some((normal, produto(sub(p, sp), normal)))
            }
            Self::SemLeitor => None,
        }
    }

    /// A superfície é um plano (`true`) ou não.
    pub(crate) fn plana(&self) -> bool {
        matches!(self, Self::Plano { .. })
    }

    /// A mesma superfície com a origem `o` tirada de todos os pontos. Na spline, `x·w` e `y·w`
    /// e `z·w` perdem `w·o`.
    pub(crate) fn deslocada(&self, o: V3) -> Self {
        let [o0, o1, o2] = o;
        match self {
            Self::Plano { ponto, normal } => Self::Plano {
                ponto: sub(*ponto, o),
                normal: *normal,
            },
            Self::Cone {
                centro,
                eixo,
                raio,
                seno_semi,
                cos_semi,
            } => Self::Cone {
                centro: sub(*centro, o),
                eixo: *eixo,
                raio: *raio,
                seno_semi: *seno_semi,
                cos_semi: *cos_semi,
            },
            Self::Esfera { centro, raio } => Self::Esfera {
                centro: sub(*centro, o),
                raio: *raio,
            },
            Self::Toro {
                centro,
                normal,
                raio_maior,
                raio_menor,
            } => Self::Toro {
                centro: sub(*centro, o),
                normal: *normal,
                raio_maior: *raio_maior,
                raio_menor: *raio_menor,
            },
            Self::Spline(s) => {
                let mut nova = s.clone();
                nova.pontos = s
                    .pontos
                    .iter()
                    .map(|&[x, y, z, w]| [x - w * o0, y - w * o1, z - w * o2, w])
                    .collect();
                Self::Spline(nova)
            }
            Self::SemLeitor => Self::SemLeitor,
        }
    }

    /// A superfície é válida: tudo finito, normal e eixo com módulo de `SUPERFICIE_NULA` para cima,
    /// cone com `|cos_semi|` de `SUPERFICIE_NULA` para cima, e a spline bem formada. `SemLeitor` é válida.
    pub(crate) fn valida(&self) -> bool {
        match self {
            Self::Plano { ponto, normal } => {
                finito(*ponto) && finito(*normal) && norma(*normal) >= tol::SUPERFICIE_NULA
            }
            Self::Cone {
                centro,
                eixo,
                raio,
                seno_semi,
                cos_semi,
            } => {
                finito(*centro)
                    && finito(*eixo)
                    && raio.is_finite()
                    && seno_semi.is_finite()
                    && cos_semi.is_finite()
                    && norma(*eixo) >= tol::SUPERFICIE_NULA
                    && cos_semi.abs() >= tol::SUPERFICIE_NULA
            }
            Self::Esfera { centro, raio } => finito(*centro) && raio.is_finite(),
            Self::Toro {
                centro,
                normal,
                raio_maior,
                raio_menor,
            } => {
                finito(*centro)
                    && finito(*normal)
                    && raio_maior.is_finite()
                    && raio_menor.is_finite()
                    && norma(*normal) >= tol::SUPERFICIE_NULA
            }
            Self::Spline(s) => s.valida(),
            Self::SemLeitor => true,
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::forma_vista::comum;

    /// M3: a grade de `amostras` tem de cobrir as 33 linhas em v. Spline de grau 1 em u e 2 em v,
    /// com 5 pontos de controle em (y, z) que sobem e descem: a cota ao longo de v sobe até 0,44
    /// perto de v = 0,3 e cai até -0,62 em v = 1. Com só a primeira linha da grade, o Gauss-Newton
    /// parte de v = 0 e erra por mais de 1 m para os alvos de v entre 0,7 e 1 (medido). Com a grade
    /// cheia, o erro fica abaixo de 1e-9 m.
    #[test]
    fn achar_pega_o_ponto_perto_do_fim_de_v() {
        let pontos = [
            (0.219, -0.469),
            (1.771, 0.671),
            (0.651, 0.121),
            (1.588, -0.217),
            (1.630, -0.624),
        ];
        let mut pc = Vec::new();
        for (j, (y, z)) in pontos.iter().enumerate() {
            for iu in 0..2usize {
                pc.push([iu as f64 * 0.5 * (1.0 + j as f64), *y, *z, 1.0]);
            }
        }
        let s = SplineRacional {
            grau_u: 1,
            grau_v: 2,
            nu: 2,
            nv: 5,
            u_nos: vec![0.0, 0.0, 1.0, 1.0],
            v_nos: vec![0.0, 0.0, 0.0, 0.33, 0.67, 1.0, 1.0, 1.0],
            pontos: pc,
        };
        assert!(s.valida(), "spline de teste inválida");
        let grade = s.amostras();
        let mut pior = 0.0_f64;
        for k in 0..=20 {
            let v = 0.7 + 0.3 * k as f64 / 20.0;
            let alvo = s.em(0.5, v).0;
            let (u, w) = s.achar_com(alvo, &grade);
            let erro = norma(sub(alvo, s.em(u, w).0));
            pior = pior.max(erro);
        }
        assert!(pior < 1e-9, "achar_com errou {pior:e} m perto do fim de v");
    }

    /// Dois vetores iguais a até 1e-12 em cada coordenada.
    fn perto(a: V3, b: V3) -> bool {
        a.iter().zip(b.iter()).all(|(x, y)| (x - y).abs() <= 1e-12)
    }

    #[test]
    fn normais_por_formula() {
        let s2 = std::f64::consts::FRAC_1_SQRT_2;
        let cil = SuperficieFace::Cone {
            centro: [0.0, 0.0, 0.0],
            eixo: [0.0, 0.0, 1.0],
            raio: 2.0,
            seno_semi: 0.0,
            cos_semi: 1.0,
        };
        let (n, d) = cil.normal_e_distancia([2.0, 0.0, 5.0]).expect("tem leitor");
        assert!(perto(n.expect("definida"), [1.0, 0.0, 0.0]));
        assert!(d.abs() <= 1e-12);
        let (_, d) = cil.normal_e_distancia([3.0, 0.0, 5.0]).expect("tem leitor");
        assert!((d - 1.0).abs() <= 1e-12);

        let cone = SuperficieFace::Cone {
            centro: [0.0, 0.0, 0.0],
            eixo: [0.0, 0.0, 1.0],
            raio: 1.0,
            seno_semi: s2,
            cos_semi: s2,
        };
        let (n, d) = cone
            .normal_e_distancia([2.0, 0.0, 1.0])
            .expect("tem leitor");
        assert!(perto(n.expect("definida"), [s2, 0.0, -s2]));
        assert!(d.abs() <= 1e-12);

        let esfera = SuperficieFace::Esfera {
            centro: [0.0, 0.0, 0.0],
            raio: 2.0,
        };
        let (n, d) = esfera
            .normal_e_distancia([0.0, 0.0, 3.0])
            .expect("tem leitor");
        assert!(perto(n.expect("definida"), [0.0, 0.0, 1.0]));
        assert!((d - 1.0).abs() <= 1e-12);

        let toro = SuperficieFace::Toro {
            centro: [0.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
            raio_maior: 3.0,
            raio_menor: 0.5,
        };
        let (n, d) = toro
            .normal_e_distancia([3.5, 0.0, 0.0])
            .expect("tem leitor");
        assert!(perto(n.expect("definida"), [1.0, 0.0, 0.0]));
        assert!(d.abs() <= 1e-12);
    }

    #[test]
    fn normal_indefinida() {
        let cone = SuperficieFace::Cone {
            centro: [0.0, 0.0, 0.0],
            eixo: [0.0, 0.0, 1.0],
            raio: 1.0,
            seno_semi: std::f64::consts::FRAC_1_SQRT_2,
            cos_semi: std::f64::consts::FRAC_1_SQRT_2,
        };
        let (n, d) = cone
            .normal_e_distancia([0.0, 0.0, -1.0])
            .expect("tem leitor");
        assert!(n.is_none());
        assert!(d.abs() <= 1e-12);
        let esfera = SuperficieFace::Esfera {
            centro: [1.0, 2.0, 3.0],
            raio: 2.0,
        };
        let (n, _) = esfera
            .normal_e_distancia([1.0, 2.0, 3.0])
            .expect("tem leitor");
        assert!(n.is_none());
        let toro = SuperficieFace::Toro {
            centro: [0.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
            raio_maior: 3.0,
            raio_menor: 0.5,
        };
        let (n, _) = toro
            .normal_e_distancia([0.0, 0.0, 2.0])
            .expect("tem leitor");
        assert!(n.is_none());
        assert!(
            SuperficieFace::SemLeitor
                .normal_e_distancia([0.0; 3])
                .is_none()
        );
    }

    /// Carrega a spline `indice` da peça `tomada` (a que o arquivo traz).
    fn splines_da_tomada() -> Vec<SplineRacional> {
        let arq = comum::carregar("tomada");
        arq.superficies
            .iter()
            .filter_map(|s| match s {
                comum::Sup::Spline {
                    grau_u,
                    grau_v,
                    nu,
                    nv,
                    u_nos,
                    v_nos,
                    pontos,
                } => Some(SplineRacional {
                    grau_u: *grau_u,
                    grau_v: *grau_v,
                    nu: *nu,
                    nv: *nv,
                    u_nos: u_nos.clone(),
                    v_nos: v_nos.clone(),
                    pontos: pontos.clone(),
                }),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn loft_normal() {
        let splines = splines_da_tomada();
        assert_eq!(splines.len(), 4, "a tomada tem quatro faces spline");
        let h = 1e-6;
        // Gerador congruencial com semente fixa (sorteio próprio do teste).
        let mut semente: u64 = 0x2AF0_1234_5678_9ABC;
        let mut uniforme = || {
            semente = semente
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((semente >> 11) as f64) / ((1_u64 << 53) as f64)
        };
        for s in &splines {
            let sup = SuperficieFace::Spline(s.clone());
            let (u0, u1) = (valor(&s.u_nos, s.grau_u), valor(&s.u_nos, s.nu));
            let (v0, v1) = (valor(&s.v_nos, s.grau_v), valor(&s.v_nos, s.nv));
            for _ in 0..50 {
                let u = u0 + (u1 - u0) * (0.05 + 0.9 * uniforme());
                let v = v0 + (v1 - v0) * (0.05 + 0.9 * uniforme());
                let (ponto, _, _) = s.em(u, v);
                let (n, dist) = sup.normal_e_distancia(ponto).expect("tem leitor");
                assert!(dist < 1e-9, "ponto volta a {dist:e} m");
                let n = n.expect("normal definida na amostra");
                // Diferença finita das posições S(u ± h, v) e S(u, v ± h): a normal sai do produto.
                let (s_u1, _, _) = s.em(u + h, v);
                let (s_u0, _, _) = s.em(u - h, v);
                let (s_v1, _, _) = s.em(u, v + h);
                let (s_v0, _, _) = s.em(u, v - h);
                let nf = unitaria(cruz(sub(s_u1, s_u0), sub(s_v1, s_v0)));
                let cos = produto(n, nf).abs().min(1.0);
                let graus = cos.acos().to_degrees();
                assert!(graus < 1e-3, "normal a {graus:e} graus da diferença finita");
            }
        }
    }

    #[test]
    fn deslocada_spline_respeita_peso() {
        let s = splines_da_tomada().into_iter().next().expect("uma spline");
        let o = [1.25, -2.5, 3.0];
        let sup = SuperficieFace::Spline(s.clone());
        let SuperficieFace::Spline(nova) = sup.deslocada(o) else {
            panic!("a superfície deslocada continua spline");
        };
        for (u, v) in [(0.3, 0.4), (0.7, 0.2), (0.5, 0.9)] {
            let (p, _, _) = s.em(u, v);
            let (q, _, _) = nova.em(u, v);
            let [p0, p1, p2] = p;
            let [o0, o1, o2] = o;
            assert!((q[0] - (p0 - o0)).abs() <= 1e-9);
            assert!((q[1] - (p1 - o1)).abs() <= 1e-9);
            assert!((q[2] - (p2 - o2)).abs() <= 1e-9);
        }
    }

    #[test]
    fn valida_recusa_normal_nula_e_spline_torta() {
        let plano = SuperficieFace::Plano {
            ponto: [0.0; 3],
            normal: [0.0; 3],
        };
        assert!(!plano.valida());
        assert!(SuperficieFace::SemLeitor.valida());
        let mut s = splines_da_tomada().into_iter().next().expect("uma spline");
        s.u_nos.pop();
        assert!(!SuperficieFace::Spline(s).valida());
    }
}

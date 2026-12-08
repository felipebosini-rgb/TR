//! Geometria plana da seção, em (afastamento, cota) ou (distância ao eixo, cota).
//!
//! Tudo aqui é interno: curvas que são função do afastamento (terreno, rocha), recorte de
//! polígono por semiplano (Sutherland–Hodgman) e fórmula do laço.

use civil_base::{Ponto2, tol};

/// Polilinha que é função de x: x estritamente crescente, pelo menos dois pontos, tudo
/// finito.
#[derive(Debug, Clone)]
pub(crate) struct Curva {
    pts: Vec<Ponto2>,
}

impl Curva {
    /// Cria a curva; `None` se tiver menos de dois pontos, ponto não finito ou x que não
    /// cresce estritamente.
    pub(crate) fn nova(pts: Vec<Ponto2>) -> Option<Curva> {
        if pts.len() < 2 || !pts.iter().all(|p| p.e_finito()) {
            return None;
        }
        if !pts.windows(2).all(|w| matches!(w, [a, b] if b.x > a.x)) {
            return None;
        }
        Some(Curva { pts })
    }

    pub(crate) fn pontos(&self) -> &[Ponto2] {
        &self.pts
    }

    pub(crate) fn inicio(&self) -> f64 {
        self.pts.first().map_or(f64::NAN, |p| p.x)
    }

    pub(crate) fn fim(&self) -> f64 {
        self.pts.last().map_or(f64::NAN, |p| p.x)
    }

    /// x dentro do domínio, com folga de [`tol::COMPRIMENTO`].
    pub(crate) fn contem(&self, x: f64) -> bool {
        x >= self.inicio() - tol::COMPRIMENTO && x <= self.fim() + tol::COMPRIMENTO
    }

    /// Cota em x (interpolação linear); fora do domínio com folga: `None`. Dentro da folga
    /// vale a ponta.
    pub(crate) fn cota(&self, x: f64) -> Option<f64> {
        if !x.is_finite() || !self.contem(x) {
            return None;
        }
        let x = x.clamp(self.inicio(), self.fim());
        let i = self.pts.partition_point(|p| p.x < x);
        match (self.pts.get(i.wrapping_sub(1)), self.pts.get(i)) {
            (Some(a), Some(b)) => {
                let t = (x - a.x) / (b.x - a.x);
                Some(a.y + t * (b.y - a.y))
            }
            (None, Some(b)) => Some(b.y),
            (Some(a), None) => Some(a.y),
            (None, None) => None,
        }
    }

    /// Abscissas dos vértices estritamente entre `a` e `b` (em qualquer ordem), em ordem
    /// crescente.
    pub(crate) fn quebras(&self, a: f64, b: f64) -> impl Iterator<Item = f64> + '_ {
        let (lo, hi) = (a.min(b), a.max(b));
        self.pts
            .iter()
            .map(|p| p.x)
            .filter(move |&x| x > lo && x < hi)
    }

    /// Curva espelhada (x vira −x), ainda com x crescente.
    pub(crate) fn espelhada(&self) -> Curva {
        Curva {
            pts: self
                .pts
                .iter()
                .rev()
                .map(|p| Ponto2::novo(-p.x, p.y))
                .collect(),
        }
    }

    pub(crate) fn cota_maxima(&self) -> f64 {
        self.pts
            .iter()
            .map(|p| p.y)
            .fold(f64::NEG_INFINITY, f64::max)
    }

    pub(crate) fn cota_minima(&self) -> f64 {
        self.pts.iter().map(|p| p.y).fold(f64::INFINITY, f64::min)
    }

    /// Pontos da curva de x = `a` até x = `b`, nessa ordem (`a` pode ser maior que `b`),
    /// com as pontas interpoladas. `None` se `a` ou `b` estiver fora do domínio.
    pub(crate) fn trecho(&self, a: f64, b: f64) -> Option<Vec<Ponto2>> {
        let za = self.cota(a)?;
        let zb = self.cota(b)?;
        let mut v = vec![Ponto2::novo(a, za)];
        let meio: Vec<Ponto2> = self
            .pts
            .iter()
            .filter(|p| p.x > a.min(b) && p.x < a.max(b))
            .copied()
            .collect();
        if a <= b {
            v.extend(meio);
        } else {
            v.extend(meio.into_iter().rev());
        }
        v.push(Ponto2::novo(b, zb));
        Some(v)
    }
}

/// Menor de duas curvas no domínio comum, com os cruzamentos inseridos. `None` se o
/// domínio comum for menor que [`tol::COMPRIMENTO`].
pub(crate) fn minimo(a: &Curva, b: &Curva) -> Option<Curva> {
    let lo = a.inicio().max(b.inicio());
    let hi = a.fim().min(b.fim());
    if hi - lo <= tol::COMPRIMENTO {
        return None;
    }
    let mut xs: Vec<f64> = vec![lo, hi];
    xs.extend(a.quebras(lo, hi));
    xs.extend(b.quebras(lo, hi));
    xs.sort_by(f64::total_cmp);
    xs.dedup_by(|p, q| *p - *q <= 0.0);
    let mut pts: Vec<Ponto2> = Vec::with_capacity(xs.len() * 2);
    let mut anterior: Option<(f64, f64)> = None; // (x, za - zb)
    for &x in &xs {
        let (za, zb) = (a.cota(x)?, b.cota(x)?);
        let d = za - zb;
        if let Some((x0, d0)) = anterior
            && ((d0 < 0.0 && d > 0.0) || (d0 > 0.0 && d < 0.0))
        {
            let xc = x0 + (x - x0) * d0 / (d0 - d);
            if xc > x0 && xc < x {
                let zc = a.cota(xc)?;
                pts.push(Ponto2::novo(xc, zc));
            }
        }
        pts.push(Ponto2::novo(x, za.min(zb)));
        anterior = Some((x, d));
    }
    Curva::nova(pts)
}

/// Área orientada (fórmula do laço): positiva no sentido anti-horário. O polígono é
/// fechado implicitamente. As coordenadas são transladadas para o primeiro ponto.
pub(crate) fn area_orientada(pts: &[Ponto2]) -> f64 {
    let Some(&o) = pts.first() else {
        return 0.0;
    };
    let n = pts.len();
    let mut soma = 0.0;
    for i in 0..n {
        if let (Some(p), Some(q)) = (pts.get(i), pts.get((i + 1) % n)) {
            let (ax, ay) = (p.x - o.x, p.y - o.y);
            let (bx, by) = (q.x - o.x, q.y - o.y);
            soma += ax * by - bx * ay;
        }
    }
    0.5 * soma
}

/// Recorte de Sutherland–Hodgman por um semiplano `f(p) <= 0`, com `f` afim.
///
/// Vale para polígono qualquer (até não simples): a área orientada do resultado é a
/// integral do número de voltas do polígono dentro do semiplano.
fn recortar<F: Fn(Ponto2) -> f64>(poli: &[Ponto2], f: F) -> Vec<Ponto2> {
    let n = poli.len();
    let mut saida = Vec::with_capacity(n + 4);
    for i in 0..n {
        let (Some(&p), Some(&q)) = (poli.get(i), poli.get((i + 1) % n)) else {
            continue;
        };
        let (fp, fq) = (f(p), f(q));
        let p_dentro = fp <= 0.0;
        let q_dentro = fq <= 0.0;
        if p_dentro {
            saida.push(p);
        }
        if p_dentro != q_dentro {
            let t = fp / (fp - fq);
            saida.push(Ponto2::novo(p.x + t * (q.x - p.x), p.y + t * (q.y - p.y)));
        }
    }
    saida
}

/// Integral do número de voltas do polígono `poli` na região abaixo (`abaixo = true`) ou
/// acima da curva, dentro do domínio da curva. Cada faixa entre dois vértices da curva é
/// recortada por três semiplanos (dois verticais e a reta da curva) e medida pelo laço.
pub(crate) fn area_relativa_a_curva(poli: &[Ponto2], curva: &Curva, abaixo: bool) -> f64 {
    let (mut xmin, mut xmax) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in poli {
        xmin = xmin.min(p.x);
        xmax = xmax.max(p.x);
    }
    let mut total = 0.0;
    for par in curva.pontos().windows(2) {
        let [a, b] = par else { continue };
        if b.x < xmin || a.x > xmax {
            continue;
        }
        let m = (b.y - a.y) / (b.x - a.x);
        let (a, b) = (*a, *b);
        let faixa = recortar(poli, |p| a.x - p.x);
        let faixa = recortar(&faixa, |p| p.x - b.x);
        let reta = |p: Ponto2| p.y - (a.y + m * (p.x - a.x));
        let parte = if abaixo {
            recortar(&faixa, reta)
        } else {
            recortar(&faixa, |p| -reta(p))
        };
        total += area_orientada(&parte);
    }
    total
}

/// Interseção das retas `p + t d` e `q + s e`; `None` se paralelas (seno do ângulo até
/// [`tol::ANGULO`]). `d` e `e` unitários.
pub(crate) fn intersecao_retas(
    p: Ponto2,
    d: (f64, f64),
    q: Ponto2,
    e: (f64, f64),
) -> Option<Ponto2> {
    let det = d.0 * e.1 - d.1 * e.0;
    if det.abs() <= tol::ANGULO {
        return None;
    }
    let (wx, wy) = (q.x - p.x, q.y - p.y);
    let t = (wx * e.1 - wy * e.0) / det;
    Some(Ponto2::novo(p.x + t * d.0, p.y + t * d.1))
}

/// Indica se os segmentos `a`-`b` e `c`-`d` se tocam ou se cruzam (com folga de
/// [`tol::COMPRIMENTO`] na distância entre eles).
pub(crate) fn segmentos_se_tocam(a: Ponto2, b: Ponto2, c: Ponto2, d: Ponto2) -> bool {
    distancia_segmentos(a, b, c, d) <= tol::COMPRIMENTO
}

fn distancia_ponto_segmento(p: Ponto2, a: Ponto2, b: Ponto2) -> f64 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 {
        (((p.x - a.x) * dx + (p.y - a.y) * dy) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    p.distancia(Ponto2::novo(a.x + t * dx, a.y + t * dy))
}

fn distancia_segmentos(a: Ponto2, b: Ponto2, c: Ponto2, d: Ponto2) -> f64 {
    let o = |p: Ponto2, q: Ponto2, r: Ponto2| (q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x);
    let (d1, d2) = (o(a, b, c), o(a, b, d));
    let (d3, d4) = (o(c, d, a), o(c, d, b));
    let cruza = ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0));
    if cruza {
        return 0.0;
    }
    distancia_ponto_segmento(a, c, d)
        .min(distancia_ponto_segmento(b, c, d))
        .min(distancia_ponto_segmento(c, a, b))
        .min(distancia_ponto_segmento(d, a, b))
}

#[cfg(test)]
mod testes {
    use super::*;

    fn p(x: f64, y: f64) -> Ponto2 {
        Ponto2::novo(x, y)
    }

    #[test]
    fn curva_rejeita_degenerada() {
        assert!(Curva::nova(vec![p(0.0, 0.0)]).is_none());
        assert!(Curva::nova(vec![p(0.0, 0.0), p(0.0, 1.0)]).is_none());
        assert!(Curva::nova(vec![p(1.0, 0.0), p(0.0, 1.0)]).is_none());
        assert!(Curva::nova(vec![p(0.0, f64::NAN), p(1.0, 1.0)]).is_none());
    }

    #[test]
    fn cota_e_trecho() {
        let c = Curva::nova(vec![p(0.0, 0.0), p(2.0, 2.0), p(4.0, 0.0)]).unwrap();
        assert!((c.cota(1.0).unwrap() - 1.0).abs() < 1e-12);
        assert!((c.cota(3.0).unwrap() - 1.0).abs() < 1e-12);
        assert!(c.cota(5.0).is_none());
        let t = c.trecho(3.0, 1.0).unwrap();
        assert_eq!(t.len(), 3);
        assert!((t[1].x - 2.0).abs() < 1e-12);
    }

    #[test]
    fn minimo_insere_cruzamento() {
        let a = Curva::nova(vec![p(0.0, 0.0), p(2.0, 2.0)]).unwrap();
        let b = Curva::nova(vec![p(0.0, 1.0), p(2.0, 1.0)]).unwrap();
        let m = minimo(&a, &b).unwrap();
        // cruzamento em x = 1
        assert_eq!(m.pontos().len(), 3);
        assert!((m.cota(1.5).unwrap() - 1.0).abs() < 1e-12);
        assert!((m.cota(0.5).unwrap() - 0.5).abs() < 1e-12);
    }

    #[test]
    fn laco_quadrado() {
        let q = [p(0.0, 0.0), p(2.0, 0.0), p(2.0, 2.0), p(0.0, 2.0)];
        assert!((area_orientada(&q) - 4.0).abs() < 1e-12);
        let r: Vec<Ponto2> = q.iter().rev().copied().collect();
        assert!((area_orientada(&r) + 4.0).abs() < 1e-12);
        assert!(area_orientada(&[]).abs() < 1e-12);
    }

    #[test]
    fn area_abaixo_de_reta_diagonal() {
        // quadrado 2x2 e a reta z = x: abaixo fica o triângulo de área 2
        let q = [p(0.0, 0.0), p(2.0, 0.0), p(2.0, 2.0), p(0.0, 2.0)];
        let c = Curva::nova(vec![p(-1.0, -1.0), p(3.0, 3.0)]).unwrap();
        assert!((area_relativa_a_curva(&q, &c, true) - 2.0).abs() < 1e-12);
        assert!((area_relativa_a_curva(&q, &c, false) - 2.0).abs() < 1e-12);
    }

    #[test]
    fn retas_paralelas_e_segmentos() {
        assert!(intersecao_retas(p(0.0, 0.0), (1.0, 0.0), p(0.0, 1.0), (1.0, 0.0)).is_none());
        let i = intersecao_retas(p(0.0, 0.0), (1.0, 0.0), p(1.0, -1.0), (0.0, 1.0)).unwrap();
        assert!((i.x - 1.0).abs() < 1e-12 && i.y.abs() < 1e-12);
        assert!(segmentos_se_tocam(
            p(0.0, 0.0),
            p(2.0, 2.0),
            p(0.0, 2.0),
            p(2.0, 0.0)
        ));
        assert!(!segmentos_se_tocam(
            p(0.0, 0.0),
            p(1.0, 0.0),
            p(0.0, 1.0),
            p(1.0, 1.0)
        ));
        assert!(segmentos_se_tocam(
            p(0.0, 0.0),
            p(1.0, 0.0),
            p(1.0, 0.0),
            p(1.0, 1.0)
        ));
    }
}

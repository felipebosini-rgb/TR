//! S1 a S6 (`sugerir.py`): sugestão de cortes A-A, B-B e C-C, sem shapely.
//!
//! S1 a seção é medida em 200 posições iguais nas direções e0, e1 e e2 (A-A, B-B e C-C); S2 o vazio
//! é a área do casco convexo da seção menos a área do concreto; S3 sem vazio (menos de 1 cm²) o
//! corte vai ao meio da peça; S4 o trecho de maior vazio (98 % do máximo), com as pontas por bisseção;
//! S5 a posição vai a 5 cm da borda, se continua dentro do trecho; S6 o olhar: perpendicular a e0
//! olha para -e0, perpendicular a e1 para +e1, e o horizontal para baixo (-e2).
//!
//! Armadilhas da tradução: `np.round` é meio para o par (`round_ties_even`); a grade é a de 1 µm
//! (`QUANTUM_ORDEM_CORTE`); o `round` das pontas também é meio para o par.

use civil_base::tol::{
    BISSECAO_CORTE, EMPATE_COTA, EMPATE_VAZIO_CORTE, JUNTA_COTA, QUANTUM_ORDEM_CORTE,
    VAZIO_MIN_CORTE,
};

use super::{CorteSugerido, P2, comp3, eixos_de, ix};
use crate::forma_vista::circulos::casco_convexo;
use crate::forma_vista::{PecaForma, Referencial};

/// Número de posições de medida em cada eixo (N_VARRE).
const N_VARRE: usize = 200;
/// Fração do vazio máximo que conta como vazio de um trecho (QUASE, 98 %).
const QUASE: f64 = 0.98;
/// Passo das posições de corte: 5 cm, contados da borda (S5).
const PASSO_CORTE: f64 = 0.05;

/// Triângulo com os três vértices no referencial da peça: `t[vértice][eixo]`.
type Tri = [[f64; 3]; 3];

/// Área de um laço (fórmula do polígono, na ordem dos vértices), `area_laco` do protótipo.
fn area_laco(l: &[P2]) -> f64 {
    let Some(&ultimo) = l.last() else {
        return 0.0;
    };
    let mut ant = ultimo;
    let mut soma = 0.0;
    for &p in l {
        soma += ant[0] * p[1] - p[0] * ant[1];
        ant = p;
    }
    soma / 2.0
}

/// Concreto e casco da seção no plano `x_k = p` (`medir`, S1 e S2): `(área do concreto, área do casco)`.
fn medir(tris: &[Tri], k: usize, p: f64) -> (f64, f64) {
    let (o0, o1) = ((k + 1) % 3, (k + 2) % 3);
    let mut area = 0.0;
    let mut pts: Vec<P2> = Vec::new();
    for vs in tris {
        let h: [f64; 3] = vs.map(|v| comp3(v, k) - p);
        let neg: [bool; 3] = h.map(|hh| (hh / QUANTUM_ORDEM_CORTE).round_ties_even() <= 0.0);
        let cruza = neg.iter().any(|&x| x) && !neg.iter().all(|&x| x);
        if !cruza {
            continue;
        }
        let mut par: Vec<(P2, bool)> = Vec::new();
        for m in 0..3 {
            let a = (m + 2) % 3;
            let b = m;
            let (na, nb) = (ix(&neg, a, false), ix(&neg, b, false));
            if na != nb {
                let (i, j) = if na { (a, b) } else { (b, a) };
                let (hi_, hj) = (ix(&h, i, 0.0), ix(&h, j, 0.0));
                let (vi, vj) = (ix(vs, i, [0.0; 3]), ix(vs, j, [0.0; 3]));
                let den = hi_ - hj;
                let s = if den.abs() > 0.0 { hi_ / den } else { 0.0 };
                let s = s.clamp(0.0, 1.0);
                let q: [f64; 3] =
                    [0, 1, 2].map(|c| comp3(vi, c) + (comp3(vj, c) - comp3(vi, c)) * s);
                par.push(([comp3(q, o0), comp3(q, o1)], na));
            }
        }
        if let [(p0, s0), (p1, _)] = par.as_slice() {
            let c = p0[0] * p1[1] - p0[1] * p1[0];
            area += if *s0 { c / 2.0 } else { -c / 2.0 };
            pts.push(*p0);
            pts.push(*p1);
        }
    }
    if pts.is_empty() {
        return (0.0, 0.0);
    }
    (area.abs(), area_laco(&casco_convexo(&pts)))
}

/// Vazio da seção em `x`: casco menos concreto (S2).
fn vazio(tris: &[Tri], k: usize, x: f64) -> f64 {
    let (a, c) = medir(tris, k, x);
    c - a
}

/// Uma das pontas do trecho, por bisseção até `BISSECAO_CORTE`, arredondada ao milímetro da borda
/// (S4). `dentro` tem vazio >= `lim`; `fora` não.
fn ponta(tris: &[Tri], k: usize, dentro0: f64, fora0: f64, lim: f64, lo: f64) -> f64 {
    let (mut dentro, mut fora) = (dentro0, fora0);
    while (dentro - fora).abs() > BISSECAO_CORTE {
        let m = (dentro + fora) / 2.0;
        if vazio(tris, k, m) >= lim {
            dentro = m;
        } else {
            fora = m;
        }
    }
    lo + ((dentro - lo) / JUNTA_COTA).round_ties_even() * JUNTA_COTA
}

/// Um corte sugerido no eixo `k` (S1 a S6). `ek` é o eixo da peça, `sent` o sentido (-1 ou +1),
/// `lo` e `hi` a caixa da peça nesse eixo.
fn corte_do_eixo(
    tris: &[Tri],
    k: usize,
    ek: [f64; 3],
    sent: f64,
    marcado: bool,
    lo: f64,
    hi: f64,
) -> CorteSugerido {
    let l = hi - lo;
    let xs: Vec<f64> = (0..N_VARRE)
        .map(|i| lo + (l * (i as f64 + 0.5)) / N_VARRE as f64)
        .collect();
    let vz: Vec<f64> = xs.iter().map(|&x| vazio(tris, k, x)).collect();
    let vmax = vz.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let x_at = |i: usize| ix(&xs, i, lo);
    let vz_at = |i: usize| ix(&vz, i, 0.0);
    let (ini, fim, trecho) = if vmax < VAZIO_MIN_CORTE {
        (lo, hi, None)
    } else {
        let lim = QUASE * vmax;
        // Maior trecho de posições seguidas com vazio >= lim; no empate, o primeiro.
        let mut melhor = (0_usize, 0_usize, 0_usize);
        let mut i0: Option<usize> = None;
        for m in 0..=N_VARRE {
            if m < N_VARRE && vz_at(m) >= lim {
                i0 = i0.or(Some(m));
            } else if let Some(s) = i0.take()
                && m - s > melhor.0
            {
                melhor = (m - s, s, m - 1);
            }
        }
        let (_, a, b) = melhor;
        let ini = if a > 0 {
            ponta(tris, k, x_at(a), x_at(a - 1), lim, lo)
        } else {
            lo
        };
        let fim = if b + 1 < N_VARRE {
            ponta(tris, k, x_at(b), x_at(b + 1), lim, lo)
        } else {
            hi
        };
        (ini, fim, Some((ini - lo, fim - lo)))
    };
    let p0 = (ini + fim) / 2.0;
    let r = lo + ((p0 - lo) / PASSO_CORTE + 0.5 + EMPATE_COTA).floor() * PASSO_CORTE;
    // S5: o arredondado a 5 cm só vale se ainda cai no trecho e se o vazio ali não é menor que o do
    // meio do trecho (um tubo cortado fora do eixo mostra a corda, não o diâmetro).
    let p = if serve_arredondado(
        ini,
        fim,
        r,
        vmax,
        || vazio(tris, k, r),
        || vazio(tris, k, p0),
    ) {
        r
    } else {
        lo + ((p0 - lo) / JUNTA_COTA + 0.5 + EMPATE_COTA).floor() * JUNTA_COTA
    };
    CorteSugerido {
        eixo: k as u8,
        plano: sent * p,
        da_borda_m: p - lo,
        olhar: ek.map(|c| sent * c),
        marcado,
        vazio_m2: vmax,
        trecho_m: trecho,
    }
}

/// S5: o arredondado a 5 cm só vale se cai dentro do trecho (com a folga de empate) e se o vazio ali
/// não é menor que o do meio do trecho, na fração `EMPATE_VAZIO_CORTE`; sem vazio, não compara.
pub(crate) fn serve_arredondado(
    ini: f64,
    fim: f64,
    r: f64,
    vmax: f64,
    vazio_r: impl FnOnce() -> f64,
    vazio_p0: impl FnOnce() -> f64,
) -> bool {
    ini + EMPATE_COTA < r
        && r < fim - EMPATE_COTA
        && (vmax < VAZIO_MIN_CORTE || vazio_r() >= vazio_p0() * (1.0 - EMPATE_VAZIO_CORTE))
}

/// Sugestão de cortes da peça (S1 a S6): `[A-A, B-B, C-C]`, nessa ordem. A-A e B-B vêm marcados; o
/// C-C (horizontal) vem desmarcado. Os nomes são do plugin.
pub fn sugerir_cortes(pc: &PecaForma, r: &Referencial) -> [CorteSugerido; 3] {
    let [e0, e1, e2] = eixos_de(r);
    let q: Vec<[f64; 3]> = pc
        .vertices
        .iter()
        .map(|v| [dot3(*v, e0), dot3(*v, e1), dot3(*v, e2)])
        .collect();
    let lo: [f64; 3] = [0, 1, 2].map(|c| q.iter().fold(f64::INFINITY, |m, p| m.min(comp3(*p, c))));
    let hi: [f64; 3] =
        [0, 1, 2].map(|c| q.iter().fold(f64::NEG_INFINITY, |m, p| m.max(comp3(*p, c))));
    let tris: Vec<Tri> = pc
        .triangulos
        .iter()
        .map(|t| t.map(|i| q.get(i).copied().unwrap_or([0.0; 3])))
        .collect();
    [
        corte_do_eixo(&tris, 0, e0, -1.0, true, comp3(lo, 0), comp3(hi, 0)),
        corte_do_eixo(&tris, 1, e1, 1.0, true, comp3(lo, 1), comp3(hi, 1)),
        corte_do_eixo(&tris, 2, e2, -1.0, false, comp3(lo, 2), comp3(hi, 2)),
    ]
}

/// Produto escalar de dois vetores de 3 componentes.
fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[cfg(test)]
mod testes_s5 {
    use super::serve_arredondado;

    /// S5 (correção 4b): fora do trecho não serve, na borda não serve; dentro serve sem vazio; com
    /// vazio, só se o vazio ali não é menor (e vale a fração de empate).
    #[test]
    fn arredondado_so_serve_dentro_do_trecho() {
        // um vazio que fosse comparado daria NaN, e a conta falharia
        let nao_compara = || f64::NAN;
        assert!(serve_arredondado(
            0.10,
            0.12,
            0.11,
            0.0,
            nao_compara,
            nao_compara
        ));
        assert!(
            !serve_arredondado(0.10, 0.12, 0.13, 0.0, nao_compara, nao_compara),
            "depois do trecho"
        );
        assert!(
            !serve_arredondado(0.10, 0.12, 0.09, 0.0, nao_compara, nao_compara),
            "antes do trecho"
        );
        assert!(
            !serve_arredondado(0.10, 0.12, 0.10, 0.0, nao_compara, nao_compara),
            "na borda"
        );
        assert!(
            !serve_arredondado(0.10, 0.12, 0.12, 0.0, nao_compara, nao_compara),
            "na borda final"
        );
        assert!(
            serve_arredondado(0.0, 1.0, 0.5, 1e-3, || 1.0, || 1.0),
            "vazio igual serve"
        );
        assert!(
            !serve_arredondado(0.0, 1.0, 0.5, 1e-3, || 0.5, || 1.0),
            "vazio menor não serve"
        );
    }
}

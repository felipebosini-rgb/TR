//! Cumes da vista (A10 do protótipo `forma_vista.py`, funções `cume`, `cumes_das_arestas` e
//! `cumes_do_desenho`): ponto em que uma linha curva é extrema no eixo `k` do papel (0 horizontal,
//! 1 vertical). Só as cotas usam; desenho, hachura e área não mudam.
//!
//! Vale nas arestas vivas curvas (tangente = produto das duas normais) e nos segmentos do corte em
//! face curva (tangente = perpendicular da normal no papel). Tangentes com sinais contrários em `k`
//! dão o ponto na cúbica de Hermite com essas tangentes (bisseção na derivada). Só fica o cume a até
//! duas flechas mais `CUME_REPETIDO_VISTA` de uma linha de `linhas`; o sentido sai dela.

use civil_base::tol;

use super::contorno::Base;
use super::peca::PecaForma;
use super::plano::P2;
use super::superficie::{V3, cruz, produto, unitaria};
use super::vista::{CumeDaVista, LinhaDaVista};

/// Número de passos da bisseção que acha o zero da derivada da Hermite (`range(60)` do protótipo).
const PASSOS_BISSECAO: usize = 60;

/// Cume de uma linha `a -> b` no papel, com as tangentes `ta` e `tb` nas pontas (sentido qualquer).
/// As tangentes são unitárias no espaço e vêm projetadas no papel; `l3` é a corda no espaço. A tangente
/// entra com o módulo da projeção (`fa = |t|·l3/L`, M2): de través a curva anda menos no papel. Devolve
/// `(ponto, eixo)` para cada eixo em que a linha é extrema. Linha reta, de comprimento nulo, ou com
/// tangente rasante, não tem cume.
pub(crate) fn cume(a: P2, b: P2, ta: P2, tb: P2, l3: f64) -> Vec<(P2, usize)> {
    let mut out: Vec<(P2, usize)> = Vec::new();
    let e = [b[0] - a[0], b[1] - a[1]];
    let l = e[0].hypot(e[1]);
    if l < tol::LINHA_NULA_VISTA {
        return out;
    }
    let na = ta[0].hypot(ta[1]);
    let nb = tb[0].hypot(tb[1]);
    if na < tol::RASANTE_VISTA || nb < tol::RASANTE_VISTA {
        return out;
    }
    let sa = if ta[0] * e[0] + ta[1] * e[1] > 0.0 {
        1.0
    } else {
        -1.0
    };
    let sb = if tb[0] * e[0] + tb[1] * e[1] > 0.0 {
        1.0
    } else {
        -1.0
    };
    let ta = [ta[0] / na * sa, ta[1] / na * sa];
    let tb = [tb[0] / nb * sb, tb[1] / nb * sb];
    let fa = na * l3 / l;
    let fb = nb * l3 / l;
    if (ta[0] * tb[1] - ta[1] * tb[0]).abs() < tol::PERFIL_VISTA {
        return out;
    }
    for k in 0..2 {
        let x = eixo(ta, k);
        let y = eixo(tb, k);
        if x.abs() <= tol::TANGENTE_CUME_VISTA {
            out.push((a, k));
            continue;
        }
        if y.abs() <= tol::TANGENTE_CUME_VISTA {
            out.push((b, k));
            continue;
        }
        if (x > 0.0) == (y > 0.0) {
            continue;
        }
        // Hermite: p'(w) = c0 + c1 w + c2 w^2 (dividido por L em cada termo), com as tangentes
        // encurtadas por `fa` e `fb`.
        let s = eixo(e, k) / l;
        let (x, y) = (x * fa, y * fb);
        let c0 = x;
        let c1 = 6.0 * s - 4.0 * x - 2.0 * y;
        let c2 = 3.0 * x + 3.0 * y - 6.0 * s;
        let mut lo = 0.0_f64;
        let mut hi = 1.0_f64;
        // p' troca de sinal em [0, 1]: bisseção.
        for _ in 0..PASSOS_BISSECAO {
            let w = (lo + hi) / 2.0;
            let f = c0 + c1 * w + c2 * w * w;
            if (f > 0.0) == (x > 0.0) {
                lo = w;
            } else {
                hi = w;
            }
        }
        let w = (lo + hi) / 2.0;
        let h0 = 3.0 * w * w - 2.0 * w * w * w;
        let h1 = w - 2.0 * w * w + w * w * w;
        let h2 = w * w * w - w * w;
        let p = [
            a[0] + e[0] * h0 + (ta[0] * fa * h1 + tb[0] * fb * h2) * l,
            a[1] + e[1] * h0 + (ta[1] * fa * h1 + tb[1] * fb * h2) * l,
        ];
        out.push((p, k));
    }
    out
}

/// Elemento `k` (0 ou 1) de um par do papel.
fn eixo(v: P2, k: usize) -> f64 {
    if k == 0 { v[0] } else { v[1] }
}

/// Cumes das arestas vivas curvas da peça, no papel do olhar `base`. Com plano, as arestas que estão
/// no lado de cá dele (o menor `d·p` das pontas abaixo do plano) não entram.
pub(crate) fn cumes_das_arestas(
    pc: &PecaForma,
    base: &Base,
    plano: Option<f64>,
) -> Vec<(P2, usize)> {
    let mut out: Vec<(P2, usize)> = Vec::new();
    let no_papel = |p: V3| -> P2 { [produto(p, base.r), produto(p, base.u)] };
    for ar in pc.arestas.iter().filter(|ar| ar.viva) {
        let [(t, i, j), (z, k, l)] = ar.entradas.as_slice() else {
            continue;
        };
        let (t, i, j, z, k, l) = (*t, *i, *j, *z, *k, *l);
        let plana = |tri: usize| -> bool {
            let face = pc.face_do_triangulo.get(tri).copied().unwrap_or(0);
            pc.plana.get(face).copied().unwrap_or(false)
        };
        if plana(t) && plana(z) {
            continue;
        }
        let nt = pc.normais.get(t).copied().unwrap_or([[0.0; 3]; 3]);
        let nz = pc.normais.get(z).copied().unwrap_or([[0.0; 3]; 3]);
        let (ni, nj) = (canto_normal(nt, i), canto_normal(nt, j));
        let (nk, nl) = (canto_normal(nz, k), canto_normal(nz, l));
        let ta = cruz(ni, nk);
        let tb = cruz(nj, nl);
        if norma_v(ta) < tol::PARALELAS_VISTA || norma_v(tb) < tol::PARALELAS_VISTA {
            continue;
        }
        let (a, b) = ar.chave;
        let (pa, pb) = (ponto_da_peca(pc, a), ponto_da_peca(pc, b));
        if let Some(pl) = plano
            && produto(pa, base.d).min(produto(pb, base.d)) < pl
        {
            continue;
        }
        let corda = norma_v([pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]]);
        out.extend(cume(
            no_papel(pa),
            no_papel(pb),
            no_papel(unitaria(ta)),
            no_papel(unitaria(tb)),
            corda,
        ));
    }
    out
}

/// Normal de um canto do triângulo (0, 1 ou 2), sem entrar em pânico.
fn canto_normal(nc: [V3; 3], i: usize) -> V3 {
    match i % 3 {
        0 => nc[0],
        1 => nc[1],
        _ => nc[2],
    }
}

/// Módulo de um vetor (a norma do protótipo, `np.linalg.norm`).
fn norma_v(a: V3) -> f64 {
    produto(a, a).sqrt()
}

/// Ponto `i` da peça (sem a origem); índice inexistente vira a origem.
fn ponto_da_peca(pc: &PecaForma, i: usize) -> V3 {
    pc.vertices.get(i).copied().unwrap_or([0.0; 3])
}

/// Fica o que está numa linha do desenho (`cumes_do_desenho` do protótipo): cada candidato `(ponto,
/// eixo)` a até `folga` de uma linha de `linhas`. O sentido (`+1` o lado alto está em `+k`) vem da
/// primeira linha perto com lado alto e atravessada no eixo `k`. Repetidos (mesmo eixo, a menos de
/// `CUME_REPETIDO_VISTA`) saem uma vez.
pub(crate) fn cumes_do_desenho(
    cand: &[(P2, usize)],
    linhas: &[LinhaDaVista],
    folga: f64,
) -> Vec<CumeDaVista> {
    let mut out: Vec<CumeDaVista> = Vec::new();
    if cand.is_empty() || linhas.is_empty() {
        return out;
    }
    for &(p, k) in cand {
        let mut perto = false;
        let mut sentido: i8 = 0;
        for l in linhas {
            let e = [l.b[0] - l.a[0], l.b[1] - l.a[1]];
            let l2 = e[0] * e[0] + e[1] * e[1];
            let w = (((p[0] - l.a[0]) * e[0] + (p[1] - l.a[1]) * e[1]) / l2).clamp(0.0, 1.0);
            let dx = p[0] - l.a[0] - w * e[0];
            let dy = p[1] - l.a[1] - w * e[1];
            // Fora da folga, ou não-número: a distância NaN não passa (M7).
            let d = dx.hypot(dy);
            if d > folga || d.is_nan() {
                continue;
            }
            perto = true;
            // Sentido: a primeira linha perto com lado alto, atravessada em k (pelo lado esquerdo da
            // linha, `(-e_y, e_x)` para o eixo horizontal e `e_x` para o vertical).
            let esq = if k == 0 { -e[1] } else { e[0] };
            if l.alto != 0 && esq.abs() > 0.5 * l2.sqrt() {
                sentido = if esq > 0.0 { l.alto } else { -l.alto };
                break;
            }
        }
        if !perto {
            continue;
        }
        let eixo_u8 = u8::try_from(k).unwrap_or(0);
        let repetido = out.iter().any(|c| {
            c.eixo == eixo_u8
                && (p[0] - c.ponto[0]).hypot(p[1] - c.ponto[1]) < tol::CUME_REPETIDO_VISTA
        });
        if !repetido {
            out.push(CumeDaVista {
                ponto: p,
                eixo: eixo_u8,
                sentido,
            });
        }
    }
    out
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Cume a 1,5 flecha de uma linha a 80 graus fica na folga (2 flechas + folga); a 2,5 flechas, cai.
    #[test]
    fn cume_a_80_graus_respeita_a_folga_em_flechas() {
        let f = 1e-3;
        let folga = 2.0 * f + 1e-5;
        let t = 80f64.to_radians();
        let a = [0.0, 0.0];
        let b = [t.cos(), t.sin()];
        let m = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        let nrm = [-t.sin(), t.cos()];
        let linhas = vec![LinhaDaVista { a, b, alto: 1 }];
        let perto = [m[0] + 1.5 * f * nrm[0], m[1] + 1.5 * f * nrm[1]];
        let longe = [m[0] + 2.5 * f * nrm[0], m[1] + 2.5 * f * nrm[1]];
        let dentro = cumes_do_desenho(&[(perto, 1)], &linhas, folga);
        assert_eq!(
            dentro.len(),
            1,
            "cume a 1,5 flecha fora da folga: {dentro:?}"
        );
        let fora = cumes_do_desenho(&[(longe, 1)], &linhas, folga);
        assert!(fora.is_empty(), "cume a 2,5 flechas ficou: {fora:?}");
    }

    /// Arco com a tangente da ponta `a` de 3e-6 fora do eixo `k=0`: o cume sai na própria ponta.
    #[test]
    fn tangente_de_3e_6_na_ponta_da_um_cume_na_ponta() {
        let a = [0.0, 0.0];
        let b = [0.1, 1.0];
        let ta = [3e-6, 1.0];
        let tb = [-0.5, 1.0];
        let out = cume(a, b, ta, tb, (b[0] - a[0]).hypot(b[1] - a[1]));
        assert!(
            out.iter()
                .any(|(p, k)| *k == 0 && (p[0] - a[0]).hypot(p[1] - a[1]) <= 1e-12),
            "cume na ponta a: {out:?}"
        );
    }

    /// Tangentes de 3e-5 e 4e-5 no mesmo sentido em `k=0`: nem ponta nem troca de sinal, sem cume.
    #[test]
    fn tangente_de_3e_5_sem_troca_de_sinal_nao_da_cume() {
        let a = [0.0, 0.0];
        let b = [0.1, 1.0];
        let out = cume(
            a,
            b,
            [3e-5, 1.0],
            [4e-5, 1.0],
            (b[0] - a[0]).hypot(b[1] - a[1]),
        );
        assert!(out.is_empty(), "sem cume esperado: {out:?}");
    }

    /// Produto das tangentes de 5e-6 (acima de `PERFIL_VISTA`): não é reta, e o cume de ponta sai.
    #[test]
    fn produto_de_5e_6_nao_e_reta() {
        let a = [0.0, 0.0];
        let b = [0.1, 1.0];
        let out = cume(
            a,
            b,
            [0.0, 1.0],
            [5e-6, 1.0],
            (b[0] - a[0]).hypot(b[1] - a[1]),
        );
        assert!(!out.is_empty(), "não pode ser tratada como reta");
    }
}

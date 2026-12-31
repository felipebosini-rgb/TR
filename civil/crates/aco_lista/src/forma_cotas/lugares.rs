//! K6 e K7 (`forma_cotas.py`, `largura`, `lugares`, `poe_cadeia`, `poe_elevacoes`): lugar de cada
//! número, traços e letras de uma cadeia, e as elevações.
//!
//! Armadilhas da tradução: `lugares` varre do último para o primeiro; a fileira é 1 mais a maior das
//! chamadas seguintes cujo ponto fica antes do fim da letra (com `SOBRE`); a largura conta
//! CARACTERES (`chars().count()`), não bytes; a vertical usa `(-DP - n, s)`, a horizontal `(s, n - DP)` (`DP` = `DISTANCIA_DA_LINHA_MM`).

use civil_base::tol::EMPATE_COTA;

use super::textos::{elevacao, txt};
use super::{
    ALT, Cota, DISTANCIA_DA_LINHA_MM, DesenhoCotado, LARG, LARG_DIAMETRO, Letra, LugarDaCota,
    MARGEM, Nivel, Origem, PASSA, PASSO_EL, SOBRE, TIQUE, TipoDeTraco, Traco,
};

/// Largura de um texto, em mm: `caracteres · LARG · ALT` (`largura`).
pub(crate) fn largura(t: &str) -> f64 {
    t.chars().count() as f64 * LARG * ALT
}

/// Largura de um rótulo de Ø, em mm: `caracteres · LARG_DIAMETRO · ALT` (`largura_diametro`).
pub(crate) fn largura_diametro(t: &str) -> f64 {
    t.chars().count() as f64 * LARG_DIAMETRO * ALT
}

/// Lugar de um número: tipo, início do texto (`s0`), fileira e posição do ponto (`m`), em mm.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Lugar {
    pub(crate) tipo: LugarDaCota,
    pub(crate) s0: f64,
    pub(crate) fileira: usize,
    pub(crate) m: f64,
}

/// Lugar de cada número (K6), a partir das posições em mm e dos textos. Devolve os lugares e o número
/// de fileiras de chamadas (0 sem chamada).
pub(crate) fn lugares(ps: &[f64], ts: &[String]) -> (Vec<Lugar>, usize) {
    let n = ts.len();
    let fim = ps.last().copied().unwrap_or(0.0);
    let at = |i: usize| ps.get(i).copied().unwrap_or(0.0);
    let mut out: Vec<Lugar> = vec![Lugar::default(); n];
    let mut ch: Vec<(f64, usize)> = Vec::new();
    for i in (0..n).rev() {
        let (a, b) = (at(i), at(i + 1));
        let w = ts.get(i).map_or(0.0, |t| largura(t));
        let m = (a + b) / 2.0;
        let lugar = if w + 2.0 * MARGEM <= b - a + EMPATE_COTA {
            Lugar {
                tipo: LugarDaCota::Linha,
                s0: m - w / 2.0,
                fileira: 0,
                m,
            }
        } else if i + 1 == n {
            Lugar {
                tipo: LugarDaCota::Prolongada,
                s0: fim + MARGEM,
                fileira: 0,
                m,
            }
        } else {
            let mut s = m + SOBRE;
            if s + w > fim - SOBRE {
                s = fim + MARGEM;
            }
            let f = 1 + ch
                .iter()
                .filter(|x| x.0 <= s + w + SOBRE + EMPATE_COTA)
                .map(|x| x.1)
                .max()
                .unwrap_or(0);
            ch.push((m, f));
            Lugar {
                tipo: LugarDaCota::Chamada,
                s0: s,
                fileira: f,
                m,
            }
        };
        if let Some(slot) = out.get_mut(i) {
            *slot = lugar;
        }
    }
    let nf = out.iter().map(|o| o.fileira).max().unwrap_or(0);
    (out, nf)
}

/// Ponto do papel para o eixo `k`: horizontal `(s, n - DP)`, vertical `(-DP - n, s)` (`DP` = `DISTANCIA_DA_LINHA_MM`).
fn ponto_do_eixo(k: usize, s: f64, n: f64) -> [f64; 2] {
    if k == 0 {
        [s, n - DISTANCIA_DA_LINHA_MM]
    } else {
        [-DISTANCIA_DA_LINHA_MM - n, s]
    }
}

/// Acrescenta a letra `t` (`s0`, `n`) no papel do eixo `k` (`letra` de `poe_cadeia`), de `origem`.
/// Devolve o índice dela em `letras`.
fn letra(pp: &mut DesenhoCotado, k: usize, t: &str, s0: f64, n: f64, origem: Origem) -> usize {
    let a = ponto_do_eixo(k, s0, n + SOBRE);
    let b = ponto_do_eixo(k, s0 + largura(t), n + SOBRE + ALT);
    let indice = pp.letras.len();
    pp.letras.push(Letra {
        texto: t.to_string(),
        caixa: [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[0].max(b[0]),
            a[1].max(b[1]),
        ],
        vertical: k == 1,
        origem,
    });
    indice
}

/// Acrescenta um traço do tipo `tipo`, de `a` até `b`, de `origem`.
fn traco(pp: &mut DesenhoCotado, tipo: TipoDeTraco, a: [f64; 2], b: [f64; 2], origem: Origem) {
    pp.tracos.push(Traco { tipo, a, b, origem });
}

/// Cadeia de cotas no papel (`poe_cadeia`, K6): extensões, linha das parciais, letras, chamadas e a
/// total. `pos` em metros; `lo` é o mínimo do desenho nesse eixo; `f` é mm por metro. As cotas
/// novas são acrescentadas a `pp.cotas`, na ordem das parciais e depois a total.
// Assinatura espelha `poe_cadeia` do protótipo (nove entradas).
#[allow(clippy::too_many_arguments)]
pub(crate) fn poe_cadeia(
    pp: &mut DesenhoCotado,
    k: usize,
    pos: &[f64],
    lo: f64,
    f: f64,
    un: &[i64],
    tot: i64,
    par: &[bool],
    par_tot: bool,
) {
    let ps: Vec<f64> = pos.iter().map(|p| (p - lo) * f).collect();
    let ts: Vec<String> = un
        .iter()
        .zip(par.iter())
        .map(|(u, q)| {
            if *q {
                format!("({})", txt(*u))
            } else {
                txt(*u)
            }
        })
        .collect();
    let (lg, nf) = lugares(&ps, &ts);
    let fim = ps.last().copied().unwrap_or(0.0);
    let fora = if k == 0 { -1.0 } else { 1.0 };
    let desenho = DISTANCIA_DA_LINHA_MM - PASSA;
    let tem = ts.len() > 1;
    let nt = fora * (8.0_f64).max(5.0 + 4.0 * nf as f64);
    let base = pp.cotas.len();
    let comum = Origem::Cadeia(u8::try_from(k).unwrap_or(1));
    let da_parcial = |i: usize| Origem::Cota(base + i);
    let da_total = Origem::Cota(base + ts.len());
    for (i, q) in ps.iter().enumerate() {
        let ate_n = if tem && (i == 0 || i + 1 == ps.len()) {
            nt
        } else {
            0.0
        };
        traco(
            pp,
            TipoDeTraco::Extensao,
            ponto_do_eixo(k, *q, -fora * desenho),
            ponto_do_eixo(k, *q, ate_n + fora * PASSA),
            comum,
        );
    }
    let ultimo = lg.last().copied().unwrap_or_default();
    let ext_total = if ultimo.tipo == LugarDaCota::Prolongada {
        MARGEM + ts.last().map_or(0.0, |t| largura(t))
    } else {
        0.0
    };
    linha(pp, k, 0.0, 0.0, fim + ext_total, &ps, comum);
    for (i, (t, lu)) in ts.iter().zip(lg.iter()).enumerate() {
        let n = if lu.fileira == 0 {
            0.0
        } else if k == 0 {
            -(1.0 + 4.0 * lu.fileira as f64)
        } else {
            4.0 * lu.fileira as f64
        };
        let indice_letra = letra(pp, k, t, lu.s0, n, da_parcial(i));
        if lu.tipo == LugarDaCota::Chamada {
            traco(
                pp,
                TipoDeTraco::Chamada,
                ponto_do_eixo(k, lu.m, 0.0),
                ponto_do_eixo(k, lu.m, n),
                da_parcial(i),
            );
            traco(
                pp,
                TipoDeTraco::Referencia,
                ponto_do_eixo(k, lu.m, n),
                ponto_do_eixo(k, lu.s0 + largura(t), n),
                da_parcial(i),
            );
        }
        pp.cotas.push(Cota {
            eixo: k as u8,
            de: i,
            ate: i + 1,
            mm: un.get(i).copied().unwrap_or(0),
            texto: t.clone(),
            lugar: lu.tipo,
            total: false,
            linha_mm: 0.0,
            letra: indice_letra,
        });
    }
    if tem {
        let t = if par_tot {
            format!("({})", txt(tot))
        } else {
            txt(tot)
        };
        let w = largura(&t);
        let cabe = w + 2.0 * MARGEM <= fim + EMPATE_COTA;
        let ext = if cabe { 0.0 } else { MARGEM + w };
        linha(pp, k, nt, 0.0, fim + ext, &[0.0, fim], da_total);
        let s0 = if cabe { (fim - w) / 2.0 } else { fim + MARGEM };
        let indice_letra = letra(pp, k, &t, s0, nt, da_total);
        pp.cotas.push(Cota {
            eixo: k as u8,
            de: 0,
            ate: ts.len(),
            mm: tot,
            texto: t,
            lugar: if cabe {
                LugarDaCota::Linha
            } else {
                LugarDaCota::Prolongada
            },
            total: true,
            linha_mm: nt,
            letra: indice_letra,
        });
    }
}

/// Linha de cota (`linha` de `poe_cadeia`): a linha de `s0` a `s1` na altura `n`, com os tiques nas
/// posições `cc`, de `origem`.
fn linha(pp: &mut DesenhoCotado, k: usize, n: f64, s0: f64, s1: f64, cc: &[f64], origem: Origem) {
    traco(
        pp,
        TipoDeTraco::Cota,
        ponto_do_eixo(k, s0, n),
        ponto_do_eixo(k, s1, n),
        origem,
    );
    for &q in cc {
        let p = ponto_do_eixo(k, q, n);
        traco(
            pp,
            TipoDeTraco::Tique,
            [p[0] - TIQUE, p[1] - TIQUE],
            [p[0] + TIQUE, p[1] + TIQUE],
            origem,
        );
    }
}

/// Elevações (K7, `poe_elevacoes`): uma por posição da cadeia vertical, à direita do desenho, com
/// marca que sobe quando junta. `w` é a largura do desenho em mm; `z0` a origem somada à cota.
pub(crate) fn poe_elevacoes(pp: &mut DesenhoCotado, pos: &[f64], lo: f64, f: f64, w: f64, z0: f64) {
    let mut ant = f64::NEG_INFINITY;
    for (i, &p) in pos.iter().enumerate() {
        let origem = Origem::Nivel(i);
        let y = (p - lo) * f;
        let ym = y.max(ant + PASSO_EL);
        ant = ym;
        let t = elevacao(p + z0);
        let x = w + 9.0;
        traco(
            pp,
            TipoDeTraco::Extensao,
            [w + PASSA, y],
            [w + 3.0, y],
            origem,
        );
        traco(
            pp,
            TipoDeTraco::Extensao,
            [w + 3.0, y],
            [w + 7.0, ym],
            origem,
        );
        traco(
            pp,
            TipoDeTraco::Extensao,
            [w + 7.0, ym],
            [x + 2.0, ym],
            origem,
        );
        traco(pp, TipoDeTraco::Seta, [x, ym], [x - 1.0, ym + 1.0], origem);
        traco(pp, TipoDeTraco::Seta, [x, ym], [x + 1.0, ym + 1.0], origem);
        traco(pp, TipoDeTraco::Chamada, [x, ym], [x, ym + 3.0], origem);
        traco(
            pp,
            TipoDeTraco::Referencia,
            [x, ym + 3.0],
            [x + SOBRE + largura(&t), ym + 3.0],
            origem,
        );
        pp.letras.push(Letra {
            texto: t.clone(),
            caixa: [
                x + SOBRE,
                ym + 3.0 + SOBRE,
                x + SOBRE + largura(&t),
                ym + 3.0 + SOBRE + ALT,
            ],
            vertical: false,
            origem,
        });
        pp.niveis.push(Nivel {
            z_m: p + z0,
            y_mm: y,
            y_marca_mm: ym,
            texto: t,
        });
    }
}

#[cfg(test)]
mod testes {
    use super::super::comum;
    use super::super::textos::fechar;
    use super::*;

    /// Letras e traços, em mm, de uma cadeia (C4): nenhuma letra cruzada por linha nem por letra.
    #[test]
    fn c4_cadeias_sorteadas_sem_letra_cruzada() {
        let mut g = comum::Lcg::novo(3);
        let passos = [0.02, 0.05, 0.1, 0.15, 0.3, 0.8, 2.0];
        let escalas = [50.0, 100.0, 200.0];
        let mut letras = 0;
        for sem in 0..1500 {
            let n = g.inteiro(1, 8);
            let mut pos = vec![0.0];
            for _ in 0..n {
                let d = passos[g.inteiro(0, passos.len() - 1)];
                pos.push(pos.last().copied().unwrap_or(0.0) + d);
            }
            let (un, tot, _) = fechar(&pos, &[], None).expect("cadeia sorteada fecha");
            let par: Vec<bool> = (0..n).map(|_| g.inteiro(0, 1) == 1).collect();
            for k in 0..2 {
                let mut pp = DesenhoCotado::default();
                let escala = escalas[sem % 3];
                poe_cadeia(&mut pp, k, &pos, 0.0, 1000.0 / escala, &un, tot, &par, true);
                letras += pp.letras.len();
                let caixas: Vec<[f64; 4]> = pp.letras.iter().map(|l| l.caixa).collect();
                let segs: Vec<[[f64; 2]; 2]> = pp.tracos.iter().map(|t| [t.a, t.b]).collect();
                let ruins = comum::conflitos(&caixas, &segs, 0.3);
                assert!(ruins.is_empty(), "cadeia {pos:?} eixo {k}: {ruins:?}");
            }
        }
        assert!(letras > 10_000, "as cadeias sorteadas têm letras: {letras}");
    }

    /// Elevações juntas: nenhuma letra cruzada (K7).
    #[test]
    fn elevacoes_juntas_sem_letra_cruzada() {
        let mut pp = DesenhoCotado::default();
        poe_elevacoes(
            &mut pp,
            &[0.0, 0.1, 0.2, 0.25, 3.0, 3.1, 9.0],
            0.0,
            10.0,
            80.0,
            0.0,
        );
        let caixas: Vec<[f64; 4]> = pp.letras.iter().map(|l| l.caixa).collect();
        let segs: Vec<[[f64; 2]; 2]> = pp.tracos.iter().map(|t| [t.a, t.b]).collect();
        let ruins = comum::conflitos(&caixas, &segs, 0.3);
        assert!(ruins.is_empty(), "{ruins:?}");
        assert_eq!(pp.niveis.len(), 7);
    }

    /// Largura conta caracteres, não bytes: «Ø» tem 2 bytes e 1 caractere (K6, armadilha 9).
    #[test]
    fn largura_conta_caracteres() {
        assert!((largura("Ø") - LARG * ALT).abs() <= EMPATE_COTA);
        assert!((largura("(40)") - 4.0 * LARG * ALT).abs() <= EMPATE_COTA);
    }

    /// Ø: a letra tem `LARG_DIAMETRO` (0,80) da altura por caractere; o número de cota fica em `LARG` (0,65).
    #[test]
    fn largura_do_diametro_usa_0_80_e_o_numero_0_65() {
        assert!((largura_diametro("Ø") - LARG_DIAMETRO * ALT).abs() <= EMPATE_COTA);
        assert!((largura_diametro("3 x Ø5") - 6.0 * LARG_DIAMETRO * ALT).abs() <= EMPATE_COTA);
        assert!((largura("(40)") - 4.0 * LARG * ALT).abs() <= EMPATE_COTA);
    }
}

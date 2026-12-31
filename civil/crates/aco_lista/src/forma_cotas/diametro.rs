//! K9 (`forma_cotas.py`, `seg_caixa`, `lugares_do_diametro`, `poe_diametros`): diâmetros dos círculos.
//!
//! Um rótulo por diâmetro: «Ø60», ou «48 x Ø5» quando há 48 círculos com o mesmo diâmetro (grupos na
//! ordem do primeiro círculo). A chamada sai do contorno para fora. Para cada círculo do grupo, em
//! ordem, a letra fica na primeira posição da tabela (ângulos e distâncias, na ordem) em que a letra,
//! com 0,4 mm de folga, não toca nenhuma linha nem outra letra, e a chamada e a referência ficam a
//! 0,4 mm ou mais de toda letra. Sem posição livre em nenhum círculo do grupo: não há letra nem
//! chamada, e o diâmetro sai com `livre` falso (quem desenha avisa).

use civil_base::tol::PARALELO_CAIXA;

use super::lugares::largura_diametro;
use super::textos::cm;
use super::{ALT, DesenhoCotado, Diametro, Letra, Origem, SOBRE, TipoDeTraco, Traco};
use crate::forma_vista::Circulo;

/// Escolha de uma posição do Ø: contorno, cotovelo, ponto da referência e caixa da letra.
type Escolha = ([f64; 2], [f64; 2], [f64; 2], [f64; 4]);

/// Folga, em mm, que a letra ganha em volta para testar as linhas (0,4).
const FOLGA_LETRA_DIAMETRO: f64 = 0.4;
/// Eixo do círculo: quanto ele passa do raio, em mm (`r1 + 4`).
const PASSO_EIXO_DIAMETRO: f64 = 4.0;

/// Chamada do Ø (p→e e e→q) cruza alguma caixa de letra.
fn chamada_bate(
    p: [f64; 2],
    e: [f64; 2],
    q: [f64; 2],
    caixas: impl Iterator<Item = [f64; 4]>,
) -> bool {
    caixas
        .into_iter()
        .any(|c| seg_caixa(p, e, c) || seg_caixa(e, q, c))
}

/// Um diâmetro do desenho: o texto e os círculos dele, em mm (centro e raio).
type Grupo = (String, Vec<([f64; 2], f64)>);

/// Segmento `a-b` toca a caixa `c = [x0, y0, x1, y1]`? (`seg_caixa`, Liang-Barsky.)
pub(crate) fn seg_caixa(a: [f64; 2], b: [f64; 2], c: [f64; 4]) -> bool {
    let mut t0 = 0.0_f64;
    let mut t1 = 1.0_f64;
    for (ai, bi, ci0, ci1) in [(a[0], b[0], c[0], c[2]), (a[1], b[1], c[1], c[3])] {
        let d = bi - ai;
        if d.abs() < PARALELO_CAIXA {
            if ai < ci0 || ai > ci1 {
                return false;
            }
            continue;
        }
        let x = (ci0 - ai) / d;
        let y = (ci1 - ai) / d;
        t0 = t0.max(x.min(y));
        t1 = t1.min(x.max(y));
    }
    t0 <= t1
}

/// Posições de chamada do diâmetro, em ordem de preferência: `(ponto do contorno, cotovelo, sentido)`.
/// `c` e `r` em mm de papel.
pub(crate) fn lugares_do_diametro(c: [f64; 2], r: f64) -> Vec<([f64; 2], [f64; 2], i8)> {
    let ang: [f64; 12] = [
        45.0, 135.0, 315.0, 225.0, 30.0, 60.0, 120.0, 150.0, 330.0, 300.0, 240.0, 210.0,
    ];
    let mut out = Vec::new();
    let mut poe = |d: f64, dentro: bool| {
        for a in ang {
            let x = a.to_radians().cos();
            let y = a.to_radians().sin();
            let s: i8 = if (x > 0.0) != dentro { 1 } else { -1 };
            let z = if dentro { r - d } else { r + d };
            out.push((
                [c[0] + r * x, c[1] + r * y],
                [c[0] + z * x, c[1] + z * y],
                s,
            ));
        }
    };
    for d in (4..17).step_by(2) {
        poe(f64::from(d), false);
    }
    for d in (4..41).step_by(3) {
        if f64::from(d) < r {
            poe(f64::from(d), true);
        }
    }
    for d in (18..61).step_by(3) {
        poe(f64::from(d), false);
    }
    out
}

/// Caixa da letra com a folga de 0,4 mm em volta (`folgada`).
fn folgada(z: [f64; 4]) -> [f64; 4] {
    [
        z[0] - FOLGA_LETRA_DIAMETRO,
        z[1] - FOLGA_LETRA_DIAMETRO,
        z[2] + FOLGA_LETRA_DIAMETRO,
        z[3] + FOLGA_LETRA_DIAMETRO,
    ]
}

/// Diâmetros, cruzes de eixo e chamadas (`poe_diametros`, K9). `m` leva o centro do mundo ao papel;
/// `f` é mm por metro; `segs` são as linhas do desenho e dos cortes, em mm.
pub(crate) fn poe_diametros(
    pp: &mut DesenhoCotado,
    circ: &[Circulo],
    m: &dyn Fn([f64; 2]) -> [f64; 2],
    f: f64,
    segs: &[[[f64; 2]; 2]],
) {
    for (i, ci) in circ.iter().enumerate() {
        let c = m(ci.centro);
        let r1 = ci.raio * f;
        for z in [[1.0, 0.0], [0.0, 1.0]] {
            let e = PASSO_EIXO_DIAMETRO + r1;
            pp.tracos.push(Traco {
                tipo: TipoDeTraco::Eixo,
                a: [c[0] - z[0] * e, c[1] - z[1] * e],
                b: [c[0] + z[0] * e, c[1] + z[1] * e],
                origem: Origem::Eixo(i),
            });
        }
    }
    // Grupos por diâmetro, na ordem do primeiro círculo: (texto, [(centro em mm, raio em mm)]).
    let mut grupos: Vec<Grupo> = Vec::new();
    for ci in circ {
        let chave = cm(2.0 * ci.raio);
        let c_mm = (m(ci.centro), ci.raio * f);
        match grupos.iter_mut().find(|(k, _)| *k == chave) {
            Some((_, v)) => v.push(c_mm),
            None => grupos.push((chave, vec![c_mm])),
        }
    }
    for (chave, cs) in &grupos {
        let texto = if cs.len() == 1 {
            format!("Ø{chave}")
        } else {
            format!("{} x Ø{chave}", cs.len())
        };
        let w = largura_diametro(&texto);
        let indice = pp.diametros.len();
        let todas: Vec<[[f64; 2]; 2]> = segs
            .iter()
            .copied()
            .chain(pp.tracos.iter().map(|tr| [tr.a, tr.b]))
            .collect();
        let mut escolha: Option<Escolha> = None;
        'busca: for &(c, r) in cs {
            for (p, e, s) in lugares_do_diametro(c, r) {
                let sg = f64::from(s);
                let x0 = if s > 0 {
                    e[0] + SOBRE
                } else {
                    e[0] - SOBRE - w
                };
                let cx = [x0, e[1] + SOBRE, x0 + w, e[1] + SOBRE + ALT];
                let fl = folgada(cx);
                let q = [e[0] + sg * (SOBRE + w), e[1]];
                let bate_linha = todas.iter().any(|sg2| seg_caixa(sg2[0], sg2[1], fl));
                let bate_letra = pp.letras.iter().any(|l| {
                    fl[0] < l.caixa[2]
                        && l.caixa[0] < fl[2]
                        && fl[1] < l.caixa[3]
                        && l.caixa[1] < fl[3]
                });
                if bate_linha || bate_letra {
                    continue;
                }
                let bate_chamada =
                    chamada_bate(p, e, q, pp.letras.iter().map(|l| folgada(l.caixa)));
                if bate_chamada || seg_caixa(p, e, fl) {
                    continue;
                }
                escolha = Some((p, e, q, cx));
                break 'busca;
            }
        }
        match escolha {
            Some((p, e, q, cx)) => {
                pp.tracos.push(Traco {
                    tipo: TipoDeTraco::Chamada,
                    a: p,
                    b: e,
                    origem: Origem::Diametro(indice),
                });
                pp.tracos.push(Traco {
                    tipo: TipoDeTraco::Referencia,
                    a: e,
                    b: q,
                    origem: Origem::Diametro(indice),
                });
                pp.letras.push(Letra {
                    texto: texto.clone(),
                    caixa: cx,
                    vertical: false,
                    origem: Origem::Diametro(indice),
                });
                pp.diametros.push(Diametro {
                    texto,
                    contorno: p,
                    livre: true,
                    quantos: cs.len(),
                });
            }
            None => {
                // Sem posição livre: nada de letra nem de chamada; o ponto é o do primeiro círculo.
                let (c, r) = cs.first().copied().unwrap_or(([0.0, 0.0], 0.0));
                pp.diametros.push(Diametro {
                    texto,
                    contorno: [c[0] + r, c[1]],
                    livre: false,
                    quantos: cs.len(),
                });
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn chamada_cruza_letra_so_no_segundo_trecho() {
        // p→e está em y = 0; e→q sobe em x = 1 e passa pela caixa (y entre 0,5 e 0,6), que o
        // primeiro trecho não toca
        let caixa = [0.9, 0.5, 1.1, 0.6];
        assert!(chamada_bate(
            [0.0, 0.0],
            [1.0, 0.0],
            [1.0, 1.0],
            std::iter::once(caixa)
        ));
        assert!(!chamada_bate(
            [0.0, 0.0],
            [1.0, 0.0],
            [1.0, 1.0],
            std::iter::empty()
        ));
    }
}

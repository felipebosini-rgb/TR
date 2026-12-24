//! Testes da revisão do Opus (Parte 6D1) que FALHAM hoje: um por achado B1, I2, I3 e I5. Entram com a correção.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use aco_lista::concreto::SolidoConcreto;
use aco_lista::forma::{Caixa, Forma, ReceitaProposta, propor, reconhecer};

type V3 = [f64; 3];
const ID: [V3; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// Caixa com o canto em `o`, medidas `m`, girada `a` em planta.
fn caixa(o: V3, a: f64, m: V3) -> SolidoConcreto {
    let (c, s) = (a.cos(), a.sin());
    let p = |x: f64, y: f64, z: f64| [o[0] + x * c - y * s, o[1] + x * s + y * c, o[2] + z];
    let q = [[0.0, 0.0], [m[0], 0.0], [m[0], m[1]], [0.0, m[1]]];
    let t = |z: f64| vec![q.iter().map(|r| p(r[0], r[1], z)).collect::<Vec<V3>>()];
    let mut f = vec![t(0.0), t(m[2])];
    for k in 0..4 {
        let (r, u) = (q[k], q[(k + 1) % 4]);
        f.push(vec![vec![
            p(r[0], r[1], 0.0),
            p(u[0], u[1], 0.0),
            p(u[0], u[1], m[2]),
            p(r[0], r[1], m[2]),
        ]]);
    }
    f
}

/// B1: abertura que cobre a peça inteira não está «fora do contorno»: tem de dar erro, não Ok sem furo.
#[test]
fn b1_abertura_que_cobre_a_peca_inteira_e_erro() {
    let placa = reconhecer(&caixa([0.0; 3], 0.0, [6.0, 4.0, 0.3]))
        .expect("placa")
        .como_placa();
    let ab = caixa([-1.0, -1.0, -0.1], 0.0, [8.0, 6.0, 0.5]);
    assert!(placa.com_aberturas(&[ab]).is_err());
}

/// I2: vigas comuns (vão ≥ 3 alturas, h/b entre 3 e 4) são viga, não parede. Depende da regra que o diretor fixar.
#[test]
fn i2_vigas_comuns_sao_viga() {
    for m in [
        [6.0, 0.20, 0.70],
        [6.0, 0.15, 0.50],
        [5.0, 0.12, 0.40],
        [7.0, 0.20, 0.80],
    ] {
        let f = Forma::Caixa(Caixa {
            centro_m: [0.0; 3],
            eixos: ID,
            medidas_m: m,
        });
        assert_eq!(propor(&f), Some(ReceitaProposta::Viga), "{m:?}");
    }
}

/// I3a: a proposta não muda com a posição da peça (razão 3 exata: viga 20 × 60, pilar 30 × 30 × 90).
#[test]
fn i3a_proposta_na_razao_3_nao_depende_da_posicao() {
    for m in [
        [5.0, 0.2, 0.6],
        [0.3, 0.3, 0.9],
        [5.0, 0.6, 0.2],
        [0.2, 0.2, 0.2],
    ] {
        let base = propor(&reconhecer(&caixa([0.0; 3], 0.0, m)).expect("origem"));
        for k in 0..40 {
            let a = 0.15 * f64::from(k);
            let o = [
                650_000.0 + 7.3 * f64::from(k),
                7_000_000.0 + 3.1 * f64::from(k),
                300.0,
            ];
            let f = reconhecer(&caixa(o, a, m)).expect("utm");
            assert_eq!(propor(&f), base, "{m:?} k = {k}");
        }
    }
}

/// I3b: proposta «laje» por empate (dv = dh2): a placa padrão tem a espessura no eixo mais vertical.
#[test]
fn i3b_laje_por_empate_tem_espessura_vertical() {
    for m in [[0.2, 0.2, 0.2], [1.0, 0.5, 0.5], [0.5, 1.0, 0.5]] {
        for eixos in [ID, [ID[2], ID[0], ID[1]], [ID[1], ID[2], ID[0]]] {
            // a mesma caixa com os eixos em outra ordem
            let medidas_m = eixos.map(|e: V3| e[0] * m[0] + e[1] * m[1] + e[2] * m[2]);
            let cx = Caixa {
                centro_m: [0.0; 3],
                eixos,
                medidas_m,
            };
            assert_eq!(
                propor(&Forma::Caixa(cx.clone())),
                Some(ReceitaProposta::Laje)
            );
            assert!(
                cx.como_placa(None).w[2] > 0.9,
                "{m:?} {eixos:?}: w {:?}",
                cx.como_placa(None).w
            );
        }
    }
}

/// I5: caixa com um vértice a mais, colinear, só na tampa de cima (e na face lateral vizinha): é a mesma caixa.
#[test]
fn i5_vertice_colinear_so_numa_tampa_nao_recusa() {
    let mut s = caixa([0.0; 3], 0.0, [6.0, 4.0, 0.3]);
    s[1][0].insert(1, [2.0, 0.0, 0.3]);
    s[2][0].insert(3, [2.0, 0.0, 0.3]); // laterais: (0,0)-(6,0) embaixo, depois (6,0)-(0,0) em cima
    assert!(
        matches!(reconhecer(&s), Ok(Forma::Caixa(_))),
        "{:?}",
        reconhecer(&s)
    );
}

//! Testes da 2ª revisão da Parte 6D1 (Opus, 23/12/2026) que ficam VERMELHOS no código revisado: um por
//! achado. Entram com a correção.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use aco_lista::concreto::SolidoConcreto;
use aco_lista::forma::{Caixa, Forma, ReceitaProposta, propor, reconhecer};

fn caixa(x: [f64; 2], y: [f64; 2], z: [f64; 2]) -> SolidoConcreto {
    let p = |i: usize, j: usize, k: usize| [x[i], y[j], z[k]];
    [
        [p(0, 0, 0), p(1, 0, 0), p(1, 1, 0), p(0, 1, 0)],
        [p(0, 0, 1), p(1, 0, 1), p(1, 1, 1), p(0, 1, 1)],
        [p(0, 0, 0), p(1, 0, 0), p(1, 0, 1), p(0, 0, 1)],
        [p(1, 0, 0), p(1, 1, 0), p(1, 1, 1), p(1, 0, 1)],
        [p(1, 1, 0), p(0, 1, 0), p(0, 1, 1), p(1, 1, 1)],
        [p(0, 1, 0), p(0, 0, 0), p(0, 0, 1), p(0, 1, 1)],
    ]
    .iter()
    .map(|f| vec![f.to_vec()])
    .collect()
}

/// Área do contorno da parede 6 × 3 (deitada, para a conta) com os vãos `(x0, y0, x1, y1)`, nas duas ordens.
fn areas(vaos: &[[f64; 4]]) -> Vec<Result<f64, String>> {
    let placa = reconhecer(&caixa([0.0, 6.0], [0.0, 3.0], [0.0, 0.3]))
        .expect("parede")
        .como_placa();
    let mut s: Vec<SolidoConcreto> = vaos
        .iter()
        .map(|v| caixa([v[0], v[2]], [v[1], v[3]], [-0.1, 0.5]))
        .collect();
    (0..2)
        .map(|_| {
            let r = placa.com_aberturas(&s).map_err(|e| e.to_string()).map(|p| {
                let c = &p.contorno_m;
                (0..c.len())
                    .map(|i| {
                        let (a, b) = (c[i], c[(i + 1) % c.len()]);
                        a[0] * b[1] - a[1] * b[0]
                    })
                    .sum::<f64>()
                    / 2.0
            });
            s.reverse();
            r
        })
        .collect()
}

/// I1: vãos vizinhos que se encostam, com uma linha em comum (mesma verga ou mesmo batente), nas duas ordens.
#[test]
fn i1_vaos_encostados_com_linha_em_comum() {
    let porta = [1.0, 0.0, 2.0, 2.1];
    let casos = [
        (
            "duas portas de mesma verga",
            [porta, [2.0, 0.0, 3.0, 2.1]],
            13.8,
        ),
        (
            "porta e janela de mesma verga",
            [porta, [2.0, 1.0, 3.5, 2.1]],
            14.25,
        ),
        (
            "porta e janela, vergas diferentes",
            [porta, [2.0, 1.0, 3.5, 2.0]],
            14.4,
        ),
        ("porta e bandeira", [porta, [1.0, 2.1, 2.0, 2.6]], 15.4),
        (
            "porta e vão bruto, mesma verga",
            [porta, [0.95, 0.0, 2.05, 2.1]],
            15.69,
        ),
    ];
    let mut falhas = Vec::new();
    for (nome, vaos, area) in casos {
        for (ordem, r) in areas(&vaos).into_iter().enumerate() {
            match r {
                Ok(a) if (a - area).abs() < 1e-3 => {}
                outro => falhas.push(format!("{nome}, ordem {ordem}: {outro:?}")),
            }
        }
    }
    assert!(falhas.is_empty(), "{}", falhas.join("\n"));
}

/// I2: sapata retangular e bloco baixo não são viga (a regra 3 tem de olhar também a largura).
#[test]
fn i2_sapata_retangular_nao_e_viga() {
    for m in [
        [2.0, 1.5, 0.6],
        [1.0, 0.8, 0.3],
        [2.4, 1.6, 0.7],
        [3.0, 2.0, 0.8],
    ] {
        let f = Forma::Caixa(Caixa {
            centro_m: [0.0; 3],
            eixos: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            medidas_m: m,
        });
        assert_eq!(propor(&f), Some(ReceitaProposta::Laje), "{m:?}");
    }
}

//! Testes da 3ª revisão da Parte 7A (Opus): estribo com um gancho só e os casos que matam os mutantes
//! vivos da rodada 3 (folga do limite, forma do estribo fechado, giro entre cordas, mais de meia volta).
//!
//! Arquivo de teste de integração: `expect` e índice aqui são asserções.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::f64::consts::PI;

use aco_lista::croqui::{Croqui, SemCroqui, croqui_do_eixo};
use aco_lista::formato::{Gancho, Receita, eixo_plano};

type Eixo = Vec<[f64; 3]>;

/// Ponta reta de gancho de 135° com `ponta` cm, para o mesmo lado dos cantos.
fn gancho(ponta: f64) -> Option<Gancho> {
    Some(Gancho {
        desvio_rad: 135.0_f64.to_radians(),
        ponta_cm: ponta,
    })
}

/// Eixo (m) de uma receita com cotas (cm), giros (graus) e ganchos, raio de eixo de `fator` Ø, girado de
/// `pose`, em UTM, com 4 casas ou não.
fn eixo(
    (cotas, graus): (&[f64], &[f64]),
    ganchos: [Option<Gancho>; 2],
    (d, fator): (f64, f64),
    (pose, casas4): (f64, bool),
) -> Eixo {
    let receita = Receita {
        cotas_cm: cotas.to_vec(),
        desvios_rad: graus.iter().map(|g| g.to_radians()).collect(),
        gancho_inicio: ganchos[0],
        gancho_fim: ganchos[1],
    };
    let (s, c) = pose.sin_cos();
    eixo_plano(&receita, fator * d, d)
        .expect("eixo")
        .polilinha(PI / 18.0)
        .expect("polilinha")
        .iter()
        .map(|p| {
            let (x, y) = (p.x / 100.0, p.y / 100.0);
            let q = [
                600_000.0 + x * c - y * s,
                6_800_000.0 + x * s + y * c,
                300.0,
            ];
            if casas4 {
                q.map(|v| (v * 1e4).round() / 1e4)
            } else {
                q
            }
        })
        .collect()
}

fn lados(c: &Croqui) -> Vec<(u32, bool)> {
    c.lados.iter().map(|l| (l.cota_inteira, l.gancho)).collect()
}

const ESTRIBO: (&[f64], &[f64]) = (&[20.0, 50.0, 20.0, 50.0], &[90.0; 3]);

// ----- falha na rodada 3, passa com `correcao-croqui-r3.patch` -----

/// Estribo com um gancho só, no início ou no fim: a ponta mostra o gancho inteiro, em qualquer comprimento.
#[test]
fn estribo_com_um_gancho_so() {
    for d in [0.5, 0.63, 0.8, 1.0, 1.25] {
        for ponta in [7.0, 10.0, 12.0, 15.0, 20.0] {
            for k in 0..20 {
                let pose = (0.37 * f64::from(k), k % 2 == 1);
                let c = ponta as u32;
                let ini = eixo(ESTRIBO, [gancho(ponta), None], (d, 2.0), pose);
                let fim = eixo(ESTRIBO, [None, gancho(ponta)], (d, 2.0), pose);
                assert_eq!(
                    lados(&croqui_do_eixo(&ini, d).expect("croqui")),
                    [
                        (c, true),
                        (20, false),
                        (50, false),
                        (20, false),
                        (50, false)
                    ],
                    "Ø{d} C {ponta} no início"
                );
                assert_eq!(
                    lados(&croqui_do_eixo(&fim, d).expect("croqui")),
                    [
                        (20, false),
                        (50, false),
                        (20, false),
                        (50, false),
                        (c, true)
                    ],
                    "Ø{d} C {ponta} no fim"
                );
            }
        }
    }
}

// ----- passam nas duas; matam os mutantes vivos -----

/// A folga do limite é de 0,1 cm: fora do estribo, ponta de 10,5 cm (ou 10 Ø mais 0,5 cm) já é lado.
#[test]
fn folga_do_limite_e_de_um_milimetro() {
    for (d, ponta) in [(0.5, 10.5), (0.8, 10.5), (1.6, 16.5), (2.0, 20.5)] {
        let e = eixo(
            (&[250.0], &[]),
            [gancho(ponta), gancho(ponta)],
            (d, 3.0),
            (0.3, true),
        );
        let c = croqui_do_eixo(&e, d).expect("croqui");
        assert!(c.lados.iter().all(|l| !l.gancho), "Ø{d}: {:?}", lados(&c));
    }
}

/// Escada (cantos alternados) e paralelogramo não são estribo fechado: a ponta comprida é lado.
#[test]
fn escada_e_paralelogramo_nao_sao_estribo() {
    for graus in [[90.0, -90.0, 90.0], [80.0, 100.0, 80.0]] {
        let e = eixo(
            (ESTRIBO.0, &graus),
            [gancho(14.0), gancho(14.0)],
            (0.8, 2.0),
            (0.3, false),
        );
        let c = croqui_do_eixo(&e, 0.8).expect("croqui");
        assert_eq!(c.lados.len(), 6);
        assert!(!c.lados[0].gancho && !c.lados[5].gancho, "{graus:?}");
    }
}

/// Três cantos de 90° com só um par de lados iguais não fecham retângulo: a ponta comprida é lado.
#[test]
fn volta_com_um_par_de_lados_diferente_nao_e_estribo() {
    for cotas in [[20.0, 50.0, 20.0, 35.0], [20.0, 50.0, 28.0, 50.0]] {
        let e = eixo(
            (&cotas, &[90.0; 3]),
            [gancho(14.0), gancho(14.0)],
            (0.8, 2.0),
            (0.3, true),
        );
        let c = croqui_do_eixo(&e, 0.8).expect("croqui");
        assert!(!c.lados[0].gancho && !c.lados[5].gancho, "{cotas:?}");
    }
}

/// Mais de meia volta sem trecho reto sai `Curva` também na barra que vira à direita.
#[test]
fn mais_de_meia_volta_a_direita_e_curva() {
    // Ø10, raio 3: com 7 cm entre dois cantos de 90° o reto é zero; o de 135° seguinte soma 225°.
    let e = eixo(
        (&[100.0, 7.0, 80.0], &[-90.0, -135.0]),
        [None, None],
        (1.0, 3.0),
        (0.3, false),
    );
    assert_eq!(croqui_do_eixo(&e, 1.0), Err(SemCroqui::Curva));
}

/// Pino de 15 Ø em Ø5 com 4 casas: o giro entre cordas passa de 11° e a barra continua com croqui.
#[test]
fn pino_de_15_diametros_em_d5_com_4_casas() {
    for k in 0..400 {
        let e = eixo(
            (&[90.0, 200.0], &[90.0]),
            [None, None],
            (0.5, 8.0),
            (0.037 * f64::from(k), true),
        );
        let c = croqui_do_eixo(&e, 0.5).unwrap_or_else(|e| panic!("posição {k}: {e}"));
        assert_eq!(lados(&c), [(90, false), (200, false)], "posição {k}");
    }
}

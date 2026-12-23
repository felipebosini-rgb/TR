//! Giros do contorno do concreto (Parte C1a, revisão B1): estrutura girada em planta, fora dos eixos.
//!
//! Vem do teste do revisor (`revisao-opus-c1a-anexos/teste_b1.rs`). Os dois casos são 900 giros de
//! 0,1° (0 a 89,9°) e têm de passar em todos. Na regra v2 os três blocos são UMA peça com três sólidos.
#![allow(clippy::expect_used, clippy::indexing_slicing)]
use aco_lista::concreto::{PecaConcreto, SolidoConcreto, cortar_concreto};
use aco_lista::corte::PlanoDeCorte;

/// Caixa [x0, x1] x [y0, y1] x [z0, z1] girada `g` graus em planta em torno da origem.
fn caixa(x: [f64; 2], y: [f64; 2], z: [f64; 2], g: f64) -> SolidoConcreto {
    let (s, c) = g.to_radians().sin_cos();
    let p = |k: usize, z: f64| {
        let (a, b) = [(x[0], y[0]), (x[1], y[0]), (x[1], y[1]), (x[0], y[1])][k % 4];
        [c * a - s * b, s * a + c * b, z]
    };
    let mut f: SolidoConcreto = z
        .iter()
        .map(|&h| vec![(0..4).map(|k| p(k, h)).collect()])
        .collect();
    f.extend((0..4).map(|k| vec![vec![p(k, z[0]), p(k + 1, z[0]), p(k + 1, z[1]), p(k, z[1])]]));
    f
}

#[test]
fn parede_girada_com_porta_rente_da_dois_retangulos_em_todo_giro() {
    let plano = PlanoDeCorte::horizontal(1.5, 0.5, None).expect("plano");
    let mut ruins = Vec::new();
    for k in 0..900 {
        let g = f64::from(k) / 10.0;
        let peca = PecaConcreto {
            solidos: vec![caixa([0.0, 5.0], [0.0, 0.25], [0.0, 3.0], g)],
            aberturas: vec![caixa([1.5, 2.4], [0.0, 0.25], [0.0, 2.1], g)],
            ..PecaConcreto::default()
        };
        let r = cortar_concreto(&[peca], &plano);
        let ok = r.len() == 1
            && r[0].polilinhas.len() == 2
            && r[0]
                .polilinhas
                .iter()
                .all(|p| p.fechada && p.pontos.len() == 4);
        if !ok {
            ruins.push(g);
        }
    }
    assert!(ruins.is_empty(), "{} giros errados: {ruins:?}", ruins.len());
}

#[test]
fn tres_blocos_girados_de_uma_peca_dao_um_contorno_em_todo_giro() {
    let plano = PlanoDeCorte::horizontal(0.5, 0.5, None).expect("plano");
    let mut ruins = Vec::new();
    for k in 0..900 {
        let g = f64::from(k) / 10.0;
        let solidos: Vec<SolidoConcreto> = [
            ([0.0, 3.0], [0.0, 1.0]),
            ([1.0, 4.0], [0.0, 1.0]),
            ([0.5, 2.5], [0.0, 1.0]),
        ]
        .iter()
        .map(|&(x, y)| caixa(x, y, [0.0, 1.0], g))
        .collect();
        let peca = PecaConcreto {
            solidos,
            ..PecaConcreto::default()
        };
        let r = cortar_concreto(&[peca], &plano);
        let ok = r.len() == 1
            && r[0].polilinhas.len() == 1
            && r[0].polilinhas[0].fechada
            && r[0].polilinhas[0].pontos.len() == 4;
        if !ok {
            ruins.push(g);
        }
    }
    assert!(ruins.is_empty(), "{} giros errados: {ruins:?}", ruins.len());
}

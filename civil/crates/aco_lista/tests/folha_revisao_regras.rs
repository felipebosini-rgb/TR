//! Testes da revisão da Parte 7B (Opus) que FALHAM na entrega e passam com `correcao-2-regras.patch`.
//!
//! Arquivo de teste de integração: `expect` e índice aqui são asserções.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::f64::consts::PI;

use aco_lista::croqui::{Croqui, croqui_do_eixo};
use aco_lista::folha::{
    CorteParaFolha, DetalheDoCorte, FormatoFolha, OpcaoEscala, PedidoFolha, arranjar_folhas,
    croqui_na_celula,
};
use aco_lista::formato::{Receita, eixo_plano};

/// Croqui de uma barra Ø8 com as cotas (cm) e os giros (graus) dados, sem ganchos.
fn croqui(cotas: &[f64], graus: &[f64]) -> Croqui {
    let receita = Receita {
        cotas_cm: cotas.to_vec(),
        desvios_rad: graus.iter().map(|g| g.to_radians()).collect(),
        gancho_inicio: None,
        gancho_fim: None,
    };
    let eixo: Vec<[f64; 3]> = eixo_plano(&receita, 1.6, 0.8)
        .expect("eixo")
        .polilinha(PI / 18.0)
        .expect("polilinha")
        .iter()
        .map(|p| [p.x / 100.0, p.y / 100.0, 0.0])
        .collect();
    croqui_do_eixo(&eixo, 0.8).expect("croqui")
}

fn pedido(formato: FormatoFolha, escalas: &[f64], detalhes: Vec<DetalheDoCorte>) -> PedidoFolha {
    PedidoFolha {
        formato,
        cortes: vec![CorteParaFolha {
            titulo: "A".to_owned(),
            opcoes: escalas
                .iter()
                .map(|e| OpcaoEscala {
                    denominador: *e,
                    caixa_m: [0.0, 0.0, 5.0, 3.0],
                })
                .collect(),
            detalhes,
        }],
        tabelas: Vec::new(),
        ocupado: Vec::new(),
    }
}

/// Estribo em L e em T fecha na peça e tem de fechar na tabela de dobra, em escala ou não.
#[test]
fn estribo_em_l_e_em_t_continua_fechado_na_tabela() {
    let l = |a: f64, b: f64, e: f64| {
        croqui(
            &[a, e, a - e, b - e, e, b],
            &[90.0, 90.0, -90.0, 90.0, 90.0],
        )
    };
    let t = |a: f64, b: f64, e: f64| {
        let m = (a - e) / 2.0;
        croqui(
            &[a, e, m, b, e, b, m, e],
            &[90.0, 90.0, -90.0, 90.0, 90.0, -90.0, 90.0],
        )
    };
    for (nome, c) in [
        ("L 60×50×20", l(60.0, 50.0, 20.0)),
        ("L 200×80×40", l(200.0, 80.0, 40.0)),
        ("L 100×100×15", l(100.0, 100.0, 15.0)),
        ("T 100×60×20", t(100.0, 60.0, 20.0)),
        ("T 200×150×40", t(200.0, 150.0, 40.0)),
    ] {
        let d = croqui_na_celula(&c, 54.0, 20.0).expect("desenho");
        let (a, b) = (d.pontos[0], d.pontos[d.pontos.len() - 1]);
        let vao = (a[0] - b[0]).hypot(a[1] - b[1]);
        assert!(vao < 3.0, "{nome}: vão de {vao:.1} mm entre as pontas");
    }
}

/// Se nenhuma escala leva todos os detalhes, vale a que deixa menos de fora, não a maior.
#[test]
fn escala_com_detalhes_de_fora_e_a_que_deixa_menos() {
    let detalhes: Vec<DetalheDoCorte> = (0..20)
        .map(|k| {
            let mut c = croqui(&[480.0], &[]);
            c.pontos
                .iter_mut()
                .for_each(|p| p[1] += 10.0 * f64::from(k));
            for l in &mut c.lados {
                l.inicio[1] += 10.0 * f64::from(k);
                l.fim[1] += 10.0 * f64::from(k);
            }
            DetalheDoCorte {
                croqui: c,
                diametro_cm: 1.25,
                etiqueta: format!("N{k} Ø12.5 mm C/15 cm C=480 cm"),
            }
        })
        .collect();
    let folhas = arranjar_folhas(&pedido(
        FormatoFolha::A3,
        &[20.0, 25.0, 50.0, 75.0, 100.0],
        detalhes,
    ))
    .expect("arranjo");
    let c = &folhas[0].cortes[0];
    assert!((c.denominador - 100.0).abs() < 1e-9, "1:{}", c.denominador);
    assert_eq!(c.detalhes_fora.len(), 2);
}

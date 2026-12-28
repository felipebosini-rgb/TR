//! Testes da 2ª revisão da Parte 7B (Opus), que só passam com `correcao-cotas.patch`: o estribo comum não
//! perde as cotas no detalhe em escala, e a cota do lado de dentro vale na célula em escala.
//!
//! Arquivo de teste de integração: `expect`, índice e `panic` aqui são asserções.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::f64::consts::{FRAC_PI_2, PI};

use aco_lista::croqui::{Croqui, croqui_do_eixo};
use aco_lista::folha::{
    CorteParaFolha, DetalheDoCorte, FormatoFolha, OpcaoEscala, PedidoFolha, arranjar_folhas,
    croqui_na_celula,
};
use aco_lista::formato::{Gancho, Receita, eixo_plano};

/// Estribo `a × b` cm com os dois ganchos de `graus` e `ponta` cm, raio do eixo `raio` e diâmetro `d`.
fn estribo(a: f64, b: f64, graus: f64, ponta: f64, raio: f64, d: f64) -> Croqui {
    let g = Gancho {
        desvio_rad: graus * PI / 180.0,
        ponta_cm: ponta,
    };
    let receita = Receita {
        cotas_cm: vec![a, b, a, b],
        desvios_rad: vec![FRAC_PI_2; 3],
        gancho_inicio: Some(g),
        gancho_fim: Some(g),
    };
    let eixo: Vec<[f64; 3]> = eixo_plano(&receita, raio, d)
        .expect("eixo")
        .polilinha(PI / 18.0)
        .expect("polilinha")
        .iter()
        .map(|p| [p.x / 100.0, p.y / 100.0, 0.0])
        .collect();
    croqui_do_eixo(&eixo, d).expect("croqui")
}

#[test]
fn estribo_comum_leva_as_cotas_no_detalhe_em_escala() {
    // Ø8, ganchos de 135° com 5 cm, 1:20. O gancho só tem lugar por fora do canto.
    for (a, b) in [
        (60.0, 40.0),
        (40.0, 60.0),
        (100.0, 30.0),
        (50.0, 50.0),
        (120.0, 90.0),
    ] {
        let folhas = arranjar_folhas(&PedidoFolha {
            formato: FormatoFolha::A1,
            cortes: vec![CorteParaFolha {
                titulo: "CORTE A".to_owned(),
                opcoes: vec![OpcaoEscala {
                    denominador: 20.0,
                    caixa_m: [0.0, 0.0, 3.0, 2.0],
                }],
                detalhes: vec![DetalheDoCorte {
                    croqui: estribo(a, b, 135.0, 5.0, 1.6, 0.8),
                    diametro_cm: 0.8,
                    etiqueta: "N1".to_owned(),
                }],
            }],
            tabelas: Vec::new(),
            ocupado: Vec::new(),
        })
        .expect("arranjo");
        let mut t: Vec<&str> = folhas[0].cortes[0].detalhes[0]
            .textos
            .iter()
            .map(|t| t.texto.as_str())
            .collect();
        t.sort_unstable();
        let (sa, sb) = (format!("{a:.0}"), format!("{b:.0}"));
        let mut esperado = vec!["5", "5", "N1", sa.as_str(), sb.as_str()];
        esperado.sort_unstable();
        assert_eq!(t, esperado, "{a} × {b}");
    }
}

#[test]
fn celula_em_escala_aceita_a_cota_do_lado_de_dentro() {
    // Ø25 em estribo de 60 × 40 com ganchos de 135°: as cotas dos ganchos vão por dentro, e o desenho sai em
    // escala (antes, o traço da cota de dentro cruzava o eixo do próprio lado e o lugar era recusado).
    let c = estribo(60.0, 40.0, 135.0, 12.5, 11.25, 2.5);
    let r = croqui_na_celula(&c, 54.0, 20.0).expect("desenho");
    assert!(!r.sem_cota);
    assert_eq!(r.pontos.len(), c.pontos.len());
    let ext = |p: &[[f64; 2]], i: usize| {
        let v = p.iter().map(|q| q[i]);
        v.clone().fold(f64::NEG_INFINITY, f64::max) - v.fold(f64::INFINITY, f64::min)
    };
    let (kx, ky) = (
        ext(&r.pontos, 0) / ext(&c.pontos, 0),
        ext(&r.pontos, 1) / ext(&c.pontos, 1),
    );
    assert!((kx - ky).abs() < 1e-9, "fora de escala: {kx} e {ky}");
    for (p, q) in r.pontos.iter().zip(&c.pontos) {
        assert!((p[0] - r.pontos[0][0] - (q[0] - c.pontos[0][0]) * kx).abs() < 1e-9);
        assert!((p[1] - r.pontos[0][1] - (q[1] - c.pontos[0][1]) * kx).abs() < 1e-9);
    }
}

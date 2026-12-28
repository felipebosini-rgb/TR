//! Testes da 2ª revisão da Parte 7A (Opus): gancho no limite de 10 cm / 10 Ø, pino grande com 4 casas,
//! mais de meia volta sem trecho reto e os casos que matam os mutantes da rodada.
//!
//! Arquivo de teste de integração: `expect` e índice aqui são asserções.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::f64::consts::PI;

use aco_lista::corte::PlanoDeCorte;
use aco_lista::croqui::{
    Croqui, SemCroqui, croqui_da_posicao, croqui_do_conjunto_no_corte, croqui_do_eixo,
    croqui_no_corte,
};
use aco_lista::formato::{Gancho, Receita, UsoDobra, eixo_plano, raio_eixo_cm};
use aco_lista::{Aco, Bitola, ListaDeFerros, PosicaoLista};

type Eixo = Vec<[f64; 3]>;

fn posicao(bitola: Bitola, eixos: Vec<Eixo>, conjuntos: Vec<u32>) -> PosicaoLista {
    PosicaoLista {
        pos: 1,
        aco: Aco::CA50,
        bitola,
        quantidade: u32::try_from(eixos.len().max(1)).expect("poucas"),
        c_unt_cm: 100,
        formato: "Livre".to_owned(),
        parametros_cm: Vec::new(),
        avulsa: false,
        ajustada: false,
        quant_modelo: None,
        c_unt_modelo_cm: None,
        bitola_modelo: None,
        eixos,
        conjuntos,
    }
}

/// Eixo de uma receita com cotas e giros (graus), raio de eixo em cm, girado e com 4 casas ou não.
fn eixo(cotas: &[f64], graus: &[f64], raio: f64, d: f64, pose: f64, casas4: bool) -> Eixo {
    let receita = Receita {
        cotas_cm: cotas.to_vec(),
        desvios_rad: graus.iter().map(|g| g.to_radians()).collect(),
        gancho_inicio: None,
        gancho_fim: None,
    };
    let (s, c) = pose.sin_cos();
    eixo_plano(&receita, raio, d)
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

fn avisa_formas(eixos: Vec<Eixo>, bitola: Bitola) -> bool {
    croqui_da_posicao(&posicao(bitola, eixos, Vec::new()))
        .avisos
        .iter()
        .any(|a| a.contains("cotas diferentes"))
}

fn lados(c: &Croqui) -> Vec<(u32, bool)> {
    c.lados.iter().map(|l| (l.cota_inteira, l.gancho)).collect()
}

// ----- falham na entrega 2, passam com `correcao-croqui-r2.patch` -----

/// Estribo avulso (`51`) com o gancho C digitado: as duas pontas mostram C, também no limite de 10 cm e
/// 10 Ø (não depende do ruído da conta) e acima dele.
#[test]
fn estribo_avulso_mostra_o_gancho_digitado() {
    for (bitola, ganchos) in [
        (Bitola::D5, vec![5, 10, 12]),
        (Bitola::D6_3, vec![7, 10, 12]),
        (Bitola::D8, vec![7, 10, 12, 15]),
        (Bitola::D10, vec![8, 10, 12, 15]),
        (Bitola::D16, vec![10, 16, 20]),
    ] {
        for c in ganchos {
            for a in 15..=40 {
                for b in 30..=60 {
                    let mut p = posicao(bitola, Vec::new(), Vec::new());
                    p.formato = "51".to_owned();
                    p.parametros_cm = vec![('A', a), ('B', b), ('C', c)];
                    let croqui = croqui_da_posicao(&p).croqui.expect("estribo");
                    let l = lados(&croqui);
                    let c = u32::try_from(c).expect("positivo");
                    assert_eq!(l.len(), 6, "{a}x{b}");
                    assert_eq!((l[0], l[5]), ((c, true), (c, true)), "{a}x{b} C={c}");
                }
            }
        }
    }
}

/// Estribos iguais com gancho de 10 cm (IFC): o mesmo desenho em qualquer posição, sem aviso.
#[test]
fn estribos_iguais_com_gancho_de_10_cm_nao_avisam() {
    let d = 0.8;
    let raio = raio_eixo_cm(Bitola::D8, Aco::CA50, UsoDobra::Estribo).expect("raio");
    let g = Gancho {
        desvio_rad: 135.0_f64.to_radians(),
        ponta_cm: 10.0,
    };
    let plano = eixo_plano(&Receita::estribo(20.0, 50.0, g), raio, d).expect("eixo");
    let pontos = plano.polilinha(PI / 18.0).expect("polilinha");
    let eixos: Vec<Eixo> = (0..40)
        .map(|k| {
            let (s, c) = (0.37 * f64::from(k)).sin_cos();
            pontos
                .iter()
                .map(|p| {
                    [
                        6e5 + (p.x * c - p.y * s) / 100.0,
                        6.8e6 + (p.x * s + p.y * c) / 100.0,
                        f64::from(k),
                    ]
                })
                .collect()
        })
        .collect();
    assert!(!avisa_formas(eixos, Bitola::D8));
}

/// Barra reta com dois ganchos de 135° e ponta no limite (10 cm e 10 Ø): são ganchos em qualquer posição.
#[test]
fn ponta_no_limite_fora_de_estribo_e_gancho() {
    for (d, ponta) in [(0.8, 10.0), (1.0, 10.0), (1.6, 16.0), (2.0, 20.0)] {
        let g = Gancho {
            desvio_rad: 135.0_f64.to_radians(),
            ponta_cm: ponta,
        };
        let mut r = Receita::reta(250.0);
        r.gancho_inicio = Some(g);
        r.gancho_fim = Some(g);
        let pontos = eixo_plano(&r, 3.0 * d, d)
            .expect("eixo")
            .polilinha(PI / 18.0)
            .expect("polilinha");
        for k in 0..200 {
            let (s, c) = (0.37 * f64::from(k)).sin_cos();
            let e: Eixo = pontos
                .iter()
                .map(|p| {
                    [
                        6e5 + (p.x * c - p.y * s) / 100.0,
                        6.8e6 + (p.x * s + p.y * c) / 100.0,
                        0.0,
                    ]
                    .map(|v| (v * 1e4).round() / 1e4)
                })
                .collect();
            let croqui = croqui_do_eixo(&e, d).expect("croqui");
            let ganchos: Vec<bool> = croqui.lados.iter().map(|l| l.gancho).collect();
            assert_eq!(ganchos, [true, false, true], "Ø{d}, posição {k}");
        }
    }
}

/// Pino de 15 Ø e 18 Ø com as 4 casas do desenho salvo: continua com croqui e sem aviso.
#[test]
fn pino_grande_com_4_casas_tem_croqui() {
    for (bitola, d) in [(Bitola::D8, 0.8), (Bitola::D12_5, 1.25), (Bitola::D20, 2.0)] {
        for fator in [15.0, 18.0] {
            let raio = (fator + 1.0) * d / 2.0;
            let eixos: Vec<Eixo> = (0..60)
                .map(|k| eixo(&[90.0, 200.0], &[90.0], raio, d, 0.1 * f64::from(k), true))
                .collect();
            for e in &eixos {
                let c = croqui_do_eixo(e, d).unwrap_or_else(|e| panic!("Ø{d} pino {fator}: {e}"));
                assert_eq!(c.lados.len(), 2);
            }
            assert!(!avisa_formas(eixos, bitola));
        }
    }
}

/// Dois cantos sem trecho reto entre eles que somam mais de meia volta: falta um lado, sai `Curva`.
#[test]
fn mais_de_meia_volta_nao_esconde_lado() {
    let e = eixo(
        &[249.0, 355.0, 7.0, 24.0, 327.0],
        &[60.0, 90.0, 130.0, -90.0],
        3.0,
        1.0,
        0.0,
        false,
    );
    assert_eq!(croqui_do_eixo(&e, 1.0), Err(SemCroqui::Curva));
    let e = eixo(&[20.0; 4], &[90.0; 3], 9.0, 2.0, 0.0, false);
    assert_eq!(croqui_do_eixo(&e, 2.0), Err(SemCroqui::Curva));
}

// ----- passam nas duas; matam os mutantes vivos -----

/// Fora do estribo o limite do gancho continua: ponta de 9 cm é gancho, de 11 cm e de 249 cm é lado.
#[test]
fn ponta_comprida_fora_de_estribo_e_lado() {
    let (d, raio) = (0.5, 1.5);
    for (reto, gancho) in [(9.0, true), (11.0, false)] {
        let e = eixo(
            &[300.0, 100.0, reto + raio + d / 2.0],
            &[90.0, 135.0],
            raio,
            d,
            0.3,
            false,
        );
        let c = croqui_do_eixo(&e, d).expect("croqui");
        assert_eq!(c.lados[2].gancho, gancho, "reto {reto}");
    }
    // Três cantos de 90° sem fechar retângulo não fazem estribo.
    let e = eixo(
        &[259.0, 48.0, 266.0, 123.0, 31.0, 26.0],
        &[115.0, 140.0, 90.0, 90.0, 90.0],
        9.0,
        2.0,
        0.3,
        false,
    );
    let c = croqui_do_eixo(&e, 2.0).expect("croqui");
    assert_eq!(lados(&c)[0], (259, false));
}

/// Ponta de até 1 Ø com canto vivo é lado, não corda.
#[test]
fn ponta_menor_que_um_diametro_e_lado() {
    let e = [[0.0, 0.008, 0.0], [0.0; 3], [1.0, 0.0, 0.0]];
    assert_eq!(croqui_do_eixo(&e, 1.0).expect("croqui").lados.len(), 2);
}

/// Só a meia volta com arco abre a base: canto vivo de 180° e dobra de 175° não.
#[test]
fn base_so_abre_na_meia_volta_com_arco() {
    let e = [[0.0; 3], [1.0, 0.0, 0.0], [0.2, 0.0, 0.0], [0.2, 0.5, 0.0]];
    assert_eq!(croqui_do_eixo(&e, 1.0).expect("croqui").lados.len(), 3);
    let e = eixo(&[100.0, 100.0], &[175.0], 3.0, 1.0, 0.0, false);
    assert_eq!(croqui_do_eixo(&e, 1.0).expect("croqui").lados.len(), 2);
}

/// A base aberta liga as faces externas das duas pernas, também no corte.
#[test]
fn base_aberta_liga_as_pernas_no_corte() {
    let plano = PlanoDeCorte::vertical([0.0, 0.0], [10.0, 0.0], 1.0, None).expect("plano");
    for sinal in [1.0, -1.0] {
        let e: Eixo = eixo(
            &[100.0, 7.0, 60.0],
            &[90.0 * sinal, 90.0 * sinal],
            3.0,
            1.0,
            0.0,
            false,
        )
        .iter()
        .map(|p| [p[0] - 600_000.0, 5.0, p[1] - 6_800_000.0])
        .collect();
        let c = croqui_no_corte(&e, 1.0, &plano).expect("croqui");
        assert_eq!(lados(&c), [(100, false), (7, false), (60, false)]);
        for par in c.lados.windows(2) {
            let v = [
                par[0].fim[0] - par[1].inicio[0],
                par[0].fim[1] - par[1].inicio[1],
            ];
            assert!(v[0].hypot(v[1]) <= 1e-3, "{v:?}");
        }
        assert!((c.lados[1].normal[0] - 1.0).abs() <= 1e-3);
        assert!((c.lados[1].inicio[0] - 100.0).abs() <= 1e-3);
    }
}

/// O mesmo N: ângulos diferentes avisam; a mesma barra vista do outro lado ou lida da outra ponta, não.
#[test]
fn mesmo_n_compara_a_forma() {
    let u = |a: f64, b: f64| eixo(&[56.0, 200.0, 56.0], &[a, b], 3.75, 1.25, 0.0, false);
    assert!(avisa_formas(
        vec![u(90.0, 90.0), u(80.0, 100.0)],
        Bitola::D12_5
    ));
    // O lado deitado troca do 1º para o 3º (empate de 100 cm com ruído) e o desenho sai espelhado.
    let g = |a: f64, c: f64| {
        eixo(
            &[a, 30.0, c, 90.0],
            &[90.0, 90.0, -90.0],
            3.75,
            1.25,
            0.0,
            false,
        )
    };
    assert!(!avisa_formas(
        vec![g(100.03, 100.0), g(100.0, 100.03)],
        Bitola::D12_5
    ));
    // Não plana lida da outra ponta.
    let np: Eixo = vec![
        [0.45, 0.0, 0.0],
        [0.0; 3],
        [0.0, 1.8, 0.0],
        [0.0, 1.8, 0.76],
    ];
    let mut inversa = np.clone();
    inversa.reverse();
    assert!(!avisa_formas(vec![np, inversa], Bitola::D20));
}

/// Barra curva e barra de pontos repetidos no mesmo N: motivos diferentes avisam.
#[test]
fn motivos_diferentes_avisam() {
    let anel: Eixo = (0..=36)
        .map(|k| {
            let t = f64::from(k) * PI / 18.0;
            [0.5 * t.cos(), 0.5 * t.sin(), 0.0]
        })
        .collect();
    assert!(!avisa_formas(vec![anel.clone(), anel.clone()], Bitola::D10));
    assert!(avisa_formas(vec![anel, vec![[1.0; 3]; 2]], Bitola::D10));
}

/// Barra ilegível no começo do conjunto não tira o croqui dele no corte.
#[test]
fn conjunto_no_corte_usa_a_primeira_barra_utilizavel() {
    let plano = PlanoDeCorte::vertical([0.0, 0.0], [10.0, 0.0], 1.0, None).expect("plano");
    let boa: Eixo = vec![[1.0, 0.0, 1.0], [4.0, 0.0, 1.0]];
    let lista = ListaDeFerros {
        posicoes: vec![posicao(
            Bitola::D10,
            vec![vec![[f64::NAN; 3]; 2], boa],
            vec![2],
        )],
        avisos: Vec::new(),
    };
    let c = croqui_do_conjunto_no_corte(&lista, 0, &plano).expect("croqui");
    assert_eq!(lados(&c), [(300, false)]);
}

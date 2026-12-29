//! Regras do traspasse (normas, Parte 2A): fronteiras de fck e de bitola, contas à mão, folgas da
//! aderência, casos acima de 300 cm, avisos, a mensagem de `EmendaNaoCabe`, o resumo que `armar`
//! entrega (mais da metade e barra longa), e o teto de tempo no trapézio.
//!
//! Os números são da conta à mão e do `prototipo/traspasse.py` (ver `traspasse_dourado.rs`).
//!
//! Arquivo de teste de integração: `expect` e índice aqui são asserções.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::f64::consts::FRAC_1_SQRT_2;
use std::time::Instant;

use aco_catalogo::{Aco, Bitola};
use aco_lista::avisos::{Aviso, CodigoAviso, DadosDoTraspasse, avisos_do_traspasse};
use aco_lista::encosto::RegraDistribuicao;
use aco_lista::malha::{
    DirecaoMalha, DobraDaPonta, Emenda, ErroMalha, FacesDaMalha, PedidoDirecao, PedidoMalha,
    PlanoMalha, armar, barras_da_direcao,
};
use aco_lista::traspasse::{
    Aderencia, ErroTraspasse, Proporcao, Traspasse, aderencia, cm_inteiro, comprimento_basico_cm,
    emenda_por_traspasse, proporcao, traspasse_exato_cm,
};
use civil_base::{Ponto2, Vetor2};

/// Cm inteiro do traspasse calculado, para comparar com a tabela.
fn cm(aco: Aco, bitola: Bitola, fck: f64, ader: Aderencia, prop: Proporcao) -> f64 {
    cm_inteiro(traspasse_exato_cm(aco, bitola, fck, ader, prop).expect("traspasse"))
}

fn ret(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Ponto2> {
    vec![
        Ponto2::novo(x0, y0),
        Ponto2::novo(x1, y0),
        Ponto2::novo(x1, y1),
        Ponto2::novo(x0, y1),
    ]
}

#[test]
fn fronteiras() {
    // fck fora da faixa, ou não finito: recusa em toda bitola, com e sem traspasse.
    for fck in [14.999, 90.001, 0.0, -25.0, f64::NAN, f64::INFINITY] {
        for bitola in [Bitola::D10, Bitola::D40] {
            assert!(
                matches!(
                    comprimento_basico_cm(Aco::CA50, bitola, fck, Aderencia::Boa),
                    Err(ErroTraspasse::FckForaDaFaixa)
                ),
                "ℓb fck {fck}"
            );
            assert!(
                matches!(
                    traspasse_exato_cm(
                        Aco::CA50,
                        bitola,
                        fck,
                        Aderencia::Boa,
                        Proporcao::AteMetade
                    ),
                    Err(ErroTraspasse::FckForaDaFaixa)
                ),
                "traspasse fck {fck}"
            );
        }
    }
    // fck 15 e 90 são aceitos.
    for fck in [15.0, 90.0] {
        assert!(comprimento_basico_cm(Aco::CA50, Bitola::D10, fck, Aderencia::Boa).is_ok());
    }
    // Ø40 não se emenda, mas tem ℓb.
    assert!(matches!(
        traspasse_exato_cm(
            Aco::CA50,
            Bitola::D40,
            25.0,
            Aderencia::Boa,
            Proporcao::AteMetade
        ),
        Err(ErroTraspasse::BitolaSemTraspasse)
    ));
    assert!(comprimento_basico_cm(Aco::CA50, Bitola::D40, 25.0, Aderencia::Boa).is_ok());
    // cm inteiro: a folga não sobe 1 cm por ruído, mas 0,0001 sobe.
    assert!((cm_inteiro(68.0) - 68.0).abs() <= 1e-9);
    assert!((cm_inteiro(68.000_000_000_5) - 68.0).abs() <= 1e-9);
    assert!((cm_inteiro(68.0001) - 69.0).abs() <= 1e-9);
    assert_eq!(proporcao(u32::MAX, u32::MAX), Proporcao::AcimaDeMetade);
    assert!(emenda_por_traspasse(Bitola::D32));
    assert!(!emenda_por_traspasse(Bitola::D40));
    assert_eq!(Traspasse::default(), Traspasse::Calcular);
}

#[test]
fn contas_a_mao() {
    // fck 25, boa, CA-50: Ø10 até metade e acima; Ø12,5 até metade; Ø10 má até metade.
    assert!(
        (cm(
            Aco::CA50,
            Bitola::D10,
            25.0,
            Aderencia::Boa,
            Proporcao::AteMetade
        ) - 68.0)
            .abs()
            <= 1e-9
    );
    assert!(
        (cm(
            Aco::CA50,
            Bitola::D10,
            25.0,
            Aderencia::Boa,
            Proporcao::AcimaDeMetade
        ) - 76.0)
            .abs()
            <= 1e-9
    );
    assert!(
        (cm(
            Aco::CA50,
            Bitola::D12_5,
            25.0,
            Aderencia::Boa,
            Proporcao::AteMetade
        ) - 85.0)
            .abs()
            <= 1e-9
    );
    assert!(
        (cm(
            Aco::CA50,
            Bitola::D10,
            25.0,
            Aderencia::Ma,
            Proporcao::AteMetade
        ) - 97.0)
            .abs()
            <= 1e-9
    );
    // ℓb: CA-60 Ø8 fck 25 boa = 81,36 cm; CA-50 Ø10 fck 60 = 25 cm (25 Ø, o mínimo).
    let lb_ca60 = comprimento_basico_cm(Aco::CA60, Bitola::D8, 25.0, Aderencia::Boa).expect("lb");
    assert!((lb_ca60 - 81.36).abs() <= 0.05, "ℓb CA-60 Ø8: {lb_ca60}");
    let lb_ca50 = comprimento_basico_cm(Aco::CA50, Bitola::D10, 60.0, Aderencia::Boa).expect("lb");
    assert!(
        (lb_ca50 - 25.0).abs() <= 1e-9,
        "ℓb CA-50 Ø10 fck 60: {lb_ca50}"
    );
}

#[test]
fn maiores_que_300_cm() {
    // Até metade e acima de metade, com cm inteiro.
    let esperados = [
        (Aco::CA50, Bitola::D32, 25.0, Aderencia::Ma, 310.0, 345.0),
        (Aco::CA50, Bitola::D32, 30.0, Aderencia::Ma, 275.0, 305.0),
        (Aco::CA50, Bitola::D25, 20.0, Aderencia::Ma, 281.0, 313.0),
        (Aco::CA50, Bitola::D20, 15.0, Aderencia::Ma, 273.0, 303.0),
    ];
    for (aco, bitola, fck, ader, ate, acima) in esperados {
        assert!(
            (cm(aco, bitola, fck, ader, Proporcao::AteMetade) - ate).abs() <= 1e-9,
            "{bitola:?} fck {fck} até metade"
        );
        assert!(
            (cm(aco, bitola, fck, ader, Proporcao::AcimaDeMetade) - acima).abs() <= 1e-9,
            "{bitola:?} fck {fck} acima"
        );
    }
    assert!(
        (cm(
            Aco::CA60,
            Bitola::D10,
            20.0,
            Aderencia::Ma,
            Proporcao::AteMetade
        ) - 304.0)
            .abs()
            <= 1e-9
    );
    assert!(
        (cm(
            Aco::CA50,
            Bitola::D32,
            15.0,
            Aderencia::Boa,
            Proporcao::AteMetade
        ) - 306.0)
            .abs()
            <= 1e-9
    );
}

#[test]
fn folgas_da_aderencia() {
    let casos = [
        (0.0, 50.0, 30.000_000_5, Aderencia::Boa),
        (0.0, 50.0, 30.00001, Aderencia::Ma),
        (0.0, 80.0, 50.000_000_5, Aderencia::Boa),
        (0.0, 80.0, 50.00001, Aderencia::Ma),
        (FRAC_1_SQRT_2 + 5e-10, 100.0, 97.0, Aderencia::Ma),
        (FRAC_1_SQRT_2 + 2e-9, 100.0, 97.0, Aderencia::Boa),
    ];
    for (seno, altura, topo, esperado) in casos {
        assert_eq!(
            aderencia(seno, altura, topo),
            esperado,
            "seno {seno}, h {altura}, topo {topo}"
        );
    }
}

#[test]
fn aderencia_medida_sem_sentido_da_ma() {
    // Antes da conferência de medida, a barra a mais de 45° continua boa.
    assert_eq!(aderencia(1.0, -5.0, -3.0), Aderencia::Boa);
    assert_eq!(
        aderencia(FRAC_1_SQRT_2 + 2e-9, f64::NAN, 10.0),
        Aderencia::Boa
    );
    let casos = [
        (0.0, -5.0, -3.0),
        (0.0, 10.0, -1.0),
        (0.0, 10.0, 0.0),
        (0.0, f64::INFINITY, 10.0),
        (0.0, 10.0, f64::INFINITY),
        (0.0, f64::NAN, 10.0),
        (0.0, 10.0, f64::NAN),
        (0.0, 10.0, 25.0),
        (0.0, 10.0, 10.03),
    ];
    for (seno, altura, topo) in casos {
        assert_eq!(
            aderencia(seno, altura, topo),
            Aderencia::Ma,
            "h {altura}, topo {topo}"
        );
    }
    // Dentro da folga de 0,02 cm, a regra normal: topo a 10,01 cm do fundo é boa.
    assert_eq!(aderencia(0.0, 10.0, 10.01), Aderencia::Boa);
}

#[test]
fn emenda_nao_cabe_manda_digitar_zero() {
    let texto = ErroMalha::EmendaNaoCabe.to_string();
    assert_eq!(
        texto,
        "a peça comporta uma barra, mas não duas lado a lado na emenda; diminua a bitola ou o cobrimento, ou digite 0 no traspasse para não emendar"
    );
}

fn dados(
    bitola: Bitola,
    proporcao: Proporcao,
    digitado: Option<f64>,
    emendas: u32,
    longa: bool,
) -> DadosDoTraspasse {
    DadosDoTraspasse {
        aco: Aco::CA50,
        bitola,
        fck_mpa: 25.0,
        aderencia: Aderencia::Boa,
        proporcao,
        digitado_cm: digitado,
        emendas,
        barra_longa: longa,
    }
}

#[test]
fn avisos_do_traspasse_por_caso() {
    let ate = Proporcao::AteMetade;
    // Base: Ø12,5 boa até metade, digitado 60, 3 emendas, longa: 60 e 85.
    let base = avisos_do_traspasse(&dados(Bitola::D12_5, ate, Some(60.0), 3, true));
    assert_eq!(
        base,
        vec![Aviso {
            codigo: CodigoAviso::TraspasseCurto,
            valor: 60.0,
            limite: 85.0
        }]
    );
    assert_eq!(
        base[0].texto(),
        "traspasse de 60 cm; o calculado para a barra na tensão máxima é 85 cm (NBR 6118, 9.5.2.2)"
    );
    // Digitado 84,75 não avisa (exato 84,754137); 84,73 avisa, com limite 85.
    assert!(avisos_do_traspasse(&dados(Bitola::D12_5, ate, Some(84.75), 3, true)).is_empty());
    let perto = avisos_do_traspasse(&dados(Bitola::D12_5, ate, Some(84.73), 3, true));
    assert_eq!(perto.len(), 1);
    assert!((perto[0].limite - 85.0).abs() <= 1e-9);
    // Acima de metade, boa: limite 95. Má até metade: limite 122.
    let acima = avisos_do_traspasse(&dados(
        Bitola::D12_5,
        Proporcao::AcimaDeMetade,
        Some(60.0),
        3,
        true,
    ));
    assert!((acima[0].limite - 95.0).abs() <= 1e-9);
    let mut ma = dados(Bitola::D12_5, ate, Some(60.0), 3, true);
    ma.aderencia = Aderencia::Ma;
    let ma_avisos = avisos_do_traspasse(&ma);
    assert!((ma_avisos[0].limite - 122.0).abs() <= 1e-9);
    // Sem emendas, sem digitado, NaN, 0, −1 ou fck 14: nada.
    assert!(avisos_do_traspasse(&dados(Bitola::D12_5, ate, Some(60.0), 0, true)).is_empty());
    assert!(avisos_do_traspasse(&dados(Bitola::D12_5, ate, None, 3, true)).is_empty());
    assert!(avisos_do_traspasse(&dados(Bitola::D12_5, ate, Some(f64::NAN), 3, true)).is_empty());
    assert!(avisos_do_traspasse(&dados(Bitola::D12_5, ate, Some(0.0), 3, true)).is_empty());
    assert!(avisos_do_traspasse(&dados(Bitola::D12_5, ate, Some(-1.0), 3, true)).is_empty());
    let mut fck14 = dados(Bitola::D12_5, ate, Some(60.0), 3, true);
    fck14.fck_mpa = 14.0;
    assert!(avisos_do_traspasse(&fck14).is_empty());
    // Ø40 longa: só o aviso de bitola (40 e 32), seja qual for o digitado ou as emendas.
    let bitola_40 = Aviso {
        codigo: CodigoAviso::TraspasseBitola,
        valor: 40.0,
        limite: 32.0,
    };
    for (digitado, emendas) in [(Some(60.0), 3), (None, 3), (Some(0.0), 0), (None, 0)] {
        let saida = avisos_do_traspasse(&dados(Bitola::D40, ate, digitado, emendas, true));
        assert_eq!(
            saida,
            vec![bitola_40],
            "Ø40 digitado {digitado:?} emendas {emendas}"
        );
    }
    assert_eq!(
        bitola_40.texto(),
        "barra de Ø40 mm com mais de 12 m ficou inteira; acima de Ø32 mm não se emenda por traspasse: use luva ou solda (NBR 6118, 9.5.2)"
    );
    assert!(avisos_do_traspasse(&dados(Bitola::D40, ate, Some(60.0), 3, false)).is_empty());
    // Ø32 digitado abaixo do calculado (217 cm, boa, até metade): TraspasseCurto.
    let d32 = avisos_do_traspasse(&dados(Bitola::D32, ate, Some(200.0), 3, true));
    assert_eq!(d32.len(), 1);
    assert_eq!(d32[0].codigo, CodigoAviso::TraspasseCurto);
    assert!((d32[0].limite - 217.0).abs() <= 1e-9);
}

#[test]
fn resumo_diz_longa_e_metade() {
    // Retângulo L × B, duas direções Ø10 c/15, duas faces, espessura 20, cobrimento 3, mínimo 30,
    // ângulo 0 (direção 1 em x). Por direção: (mais da metade, longa, emendas).
    let armar_com = |l: f64, b: f64, traspasse: Option<f64>, dobra: bool| {
        let direcao = |t: Option<f64>| DirecaoMalha {
            bitola: Bitola::D10,
            regra: RegraDistribuicao::Espacamento(15.0),
            traspasse_cm: t,
        };
        let pedido = PedidoMalha {
            contorno: ret(0.0, 0.0, l, b),
            aberturas: Vec::new(),
            aco: Aco::CA50,
            cobrimento_cm: 3.0,
            espessura_cm: 20.0,
            faces: FacesDaMalha::Ambas,
            angulo_rad: Some(0.0),
            direcao_1: direcao(traspasse),
            direcao_2: Some(direcao(traspasse)),
            externa_e_a_2: false,
            dobra_na_borda: dobra,
            dobra_na_abertura: dobra,
            perna_cm: None,
            comprimento_minimo_cm: 30.0,
            emendas_alternadas: true,
        };
        let plano = PlanoMalha {
            origem_m: [0.0, 0.0, 0.0],
            u: [1.0, 0.0, 0.0],
            v: [0.0, 1.0, 0.0],
            fundo_segue_uxv: true,
        };
        let malha = armar(&pedido, &plano).expect("armar");
        let resumo = |i: usize| {
            let r = malha.resumos[i];
            (r.mais_da_metade_na_secao, r.barra_longa, r.emendas_por_face)
        };
        (resumo(0), resumo(1))
    };
    let t = Some(68.0);
    assert_eq!(
        armar_com(1500.0, 400.0, t, false),
        ((false, true, 28), (false, false, 0))
    );
    assert_eq!(
        armar_com(1500.0, 125.0, t, false),
        ((true, true, 9), (false, false, 0))
    );
    assert_eq!(
        armar_com(1500.0, 125.0, None, false),
        ((false, true, 0), (false, false, 0))
    );
    assert_eq!(
        armar_com(2306.0, 400.0, t, false),
        ((true, true, 28), (false, false, 0))
    );
    assert_eq!(
        armar_com(1206.0, 400.0, None, false),
        ((false, false, 0), (false, false, 0))
    );
    assert_eq!(
        armar_com(1206.02, 400.0, None, false),
        ((false, true, 0), (false, false, 0))
    );
    assert_eq!(
        armar_com(1200.0, 400.0, None, false),
        ((false, false, 0), (false, false, 0))
    );
    assert_eq!(
        armar_com(1200.0, 400.0, None, true),
        ((false, true, 0), (false, false, 0))
    );
    assert_eq!(
        armar_com(400.0, 1200.0, None, true),
        ((false, false, 0), (false, true, 0))
    );
}

#[test]
fn perto_do_teto_em_menos_de_1_s() {
    // Trapézio alto: 6 001 linhas de Ø10 c/10 com traspasse 68 alternado.
    let contorno = vec![
        Ponto2::novo(0.0, 0.0),
        Ponto2::novo(3400.0, 0.0),
        Ponto2::novo(2500.0, 60000.0),
        Ponto2::novo(0.0, 60000.0),
    ];
    let pedido = PedidoDirecao {
        direcao: Vetor2::novo(1.0, 0.0),
        cobrimento_cm: 3.0,
        diametro_cm: 1.0,
        regra: RegraDistribuicao::Espacamento(10.0),
        comprimento_minimo_cm: 30.0,
        dobra_borda: DobraDaPonta::default(),
        dobra_abertura: DobraDaPonta::default(),
        emenda: Some(Emenda {
            traspasse_cm: 68.0,
            alternada: true,
        }),
    };
    let inicio = Instant::now();
    let r = barras_da_direcao(&contorno, &[], &pedido).expect("trapézio");
    let decorrido = inicio.elapsed();
    let barras: u32 = r.grupos.iter().map(|g| g.n).sum();
    assert_eq!(r.linhas, 6001, "linhas");
    assert_eq!(r.emendas, 12_002, "emendas");
    assert_eq!(barras, 18_003, "barras");
    assert!(r.mais_da_metade_na_secao, "mais da metade");
    assert!(decorrido.as_secs_f64() < 1.0, "tempo {decorrido:?}");
}

fn direcao_x(contorno: &[Ponto2], traspasse: f64, dobra: DobraDaPonta) -> (bool, bool, u32) {
    let pedido = PedidoDirecao {
        direcao: Vetor2::novo(1.0, 0.0),
        cobrimento_cm: 3.0,
        diametro_cm: 1.0,
        regra: RegraDistribuicao::Espacamento(15.0),
        comprimento_minimo_cm: 30.0,
        dobra_borda: dobra,
        dobra_abertura: DobraDaPonta::default(),
        emenda: Some(Emenda {
            traspasse_cm: traspasse,
            alternada: true,
        }),
    };
    let r = barras_da_direcao(contorno, &[], &pedido).expect("direção");
    (r.mais_da_metade_na_secao, r.barra_longa, r.emendas)
}

#[test]
fn a_pior_secao_decide_mesmo_fora_da_primeira() {
    // Corpo de 15 x 4 m e, em cima dele, faixa de 27 x 0,45 m. A 1ª seção (linha 0) tem metade das
    // linhas emendada; além do corpo só passam as linhas da faixa, e lá são 2 de 3.
    let l = [
        (0.0, 0.0),
        (1500.0, 0.0),
        (1500.0, 400.0),
        (2700.0, 400.0),
        (2700.0, 445.0),
        (0.0, 445.0),
    ]
    .map(|(x, y)| Ponto2::novo(x, y));
    let (metade, longa, _) = direcao_x(&l, 68.0, DobraDaPonta::default());
    assert!(metade && longa);
    // Só o corpo: metade justa.
    let (metade, _, _) = direcao_x(&ret(0.0, 0.0, 1500.0, 400.0), 68.0, DobraDaPonta::default());
    assert!(!metade);
}

#[test]
fn folga_de_um_centesimo_no_afastamento() {
    // Ida em 1200 - t/2 e volta em L - 1200 + t/2. Com t = 50, as emendas vizinhas ficam a
    // 2350 - L: em L = 2290,00 estão a 1,2 t = 60 cm; em 2290,01, a 59,99 (ainda a folga); em
    // 2290,03, a 59,97 (mesma seção).
    let caso = |l: f64| {
        direcao_x(
            &ret(0.0, 0.0, l + 6.0, 400.0),
            50.0,
            DobraDaPonta::default(),
        )
    };
    assert_eq!(caso(2289.9), (false, true, 28));
    assert_eq!(caso(2290.01), (false, true, 28));
    assert_eq!(caso(2290.03), (true, true, 28));
}

#[test]
fn barra_longa_soma_as_dobras_das_duas_pontas() {
    // 1 185 cm retos com 10 cm de acréscimo em cada ponta: 1 205 cm. Com uma ponta só, 1 195.
    let dobra = DobraDaPonta {
        acrescimo_cm: 10.0,
        ajuste_cm: 3.0,
    };
    let (_, longa, emendas) = direcao_x(&ret(0.0, 0.0, 1191.0, 400.0), 68.0, dobra);
    assert!(longa);
    assert_eq!(emendas, 28);
    let (_, longa, emendas) = direcao_x(&ret(0.0, 0.0, 1186.0, 400.0), 68.0, dobra);
    assert!(!longa);
    assert_eq!(emendas, 0);
}

#[test]
fn aviso_usa_o_aco_o_fck_e_nao_a_barra_longa() {
    let limite = |d: &DadosDoTraspasse| avisos_do_traspasse(d).first().map(|a| a.limite);
    let mut d = dados(Bitola::D10, Proporcao::AteMetade, Some(60.0), 3, true);
    assert_eq!(limite(&d), Some(68.0));
    // As emendas bastam: `barra_longa` só decide na bitola que não se emenda.
    d.barra_longa = false;
    assert_eq!(limite(&d), Some(68.0));
    // fck 20: 79 cm. CA-60 Ø10, fck 25: 1,8 x (1/4) x 521,74/1,2825 = 183,1; sobe para 184.
    d.fck_mpa = 20.0;
    assert_eq!(limite(&d), Some(79.0));
    d.fck_mpa = 25.0;
    d.aco = Aco::CA60;
    assert_eq!(limite(&d), Some(184.0));
    // Ø40 longa avisa também com fck que não dá conta.
    let mut d40 = dados(Bitola::D40, Proporcao::AteMetade, None, 0, true);
    for fck in [14.0, f64::NAN] {
        d40.fck_mpa = fck;
        assert_eq!(limite(&d40), Some(32.0));
    }
}

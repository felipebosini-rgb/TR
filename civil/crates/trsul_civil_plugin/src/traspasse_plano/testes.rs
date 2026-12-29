//! Testes de `traspasse_plano`: as passadas, os avisos, a recusa, a leitura da janela e a linha do calculado.

use std::cell::RefCell;
use std::collections::HashMap;

use std::f64::consts::FRAC_PI_2;

use aco_lista::avisos::CodigoAviso;
use aco_lista::encosto::RegraDistribuicao;
use aco_lista::malha::DirecaoMalha;
use aco_lista::peca_malha::FaceDaParede;
use aco_lista::{Aco, Bitola};
use ocs_plugin_api::dialog::DialogValue;

use super::*;

/// Resumo de uma direção com as flags dadas (mais da metade, emendas numa face, barra longa).
fn resumo(mais: bool, emendas: u32, longa: bool) -> ResumoDirecao {
    ResumoDirecao {
        segunda_direcao: false,
        linhas: 10,
        passo_cm: 15.0,
        barras_por_face: 10,
        curtos_por_face: 0,
        linhas_vazias: 0,
        emendas_por_face: emendas,
        coincidentes_por_face: 0,
        mais_da_metade_na_secao: mais,
        barra_longa: longa,
    }
}

fn emendas(alternadas: bool) -> Emendas {
    Emendas {
        aco: Aco::CA50,
        fck_mpa: 25.0,
        alternadas,
    }
}

fn direcao(bitola: Bitola, aderencia: Aderencia, pedido: Traspasse) -> Direcao {
    Direcao {
        bitola,
        aderencia,
        pedido,
    }
}

fn resolvida(bitola: Bitola, pedido: Traspasse, emendas: u32, usado: Option<f64>) -> Resolvida {
    Resolvida {
        bitola,
        pedido,
        usado_cm: usado,
        emendas,
        aviso: None,
    }
}

/// Resultado da `arma` falsa: a peça (vazia aqui) e um resumo por direção.
type Armada = Result<((), Vec<Option<ResumoDirecao>>), String>;

/// `arma` falsa que grava cada chamada e devolve um resumo por direção, com as flags dadas.
fn arma_com_flags(
    flags: Vec<bool>,
    chamadas: &RefCell<Vec<Vec<Option<f64>>>>,
) -> impl Fn(&[Option<f64>]) -> Armada + '_ {
    move |valores: &[Option<f64>]| {
        chamadas.borrow_mut().push(valores.to_vec());
        let resumos = flags
            .iter()
            .map(|mais| Some(resumo(*mais, 1, false)))
            .collect();
        Ok(((), resumos))
    }
}

// A assinatura é a que o resolver pede (o erro é `String`, passado por referência).
#[allow(clippy::ptr_arg)]
fn sem_traspasse(erro: &String) -> bool {
    erro.contains("traspasse")
}

#[test]
fn resolver_passadas() {
    // Calculado sempre acima da metade: [68] e [76], e para.
    let c = RefCell::new(Vec::new());
    let d = [direcao(Bitola::D10, Aderencia::Boa, Traspasse::Calcular)];
    let r = resolver(
        &emendas(true),
        &d,
        sem_traspasse,
        arma_com_flags(vec![true], &c),
    );
    assert!(r.is_ok());
    assert_eq!(*c.borrow(), vec![vec![Some(68.0)], vec![Some(76.0)]]);

    // Nunca acima: só [68].
    let c = RefCell::new(Vec::new());
    let r = resolver(
        &emendas(true),
        &d,
        sem_traspasse,
        arma_com_flags(vec![false], &c),
    );
    assert!(r.is_ok());
    assert_eq!(*c.borrow(), vec![vec![Some(68.0)]]);

    // Não alternadas: só [76], com ou sem metade.
    for flag in [true, false] {
        let c = RefCell::new(Vec::new());
        let r = resolver(
            &emendas(false),
            &d,
            sem_traspasse,
            arma_com_flags(vec![flag], &c),
        );
        assert!(r.is_ok());
        assert_eq!(*c.borrow(), vec![vec![Some(76.0)]]);
    }

    // Duas calculadas (Boa, Má), só a 1ª acima: [68, 97] e [76, 97].
    let c = RefCell::new(Vec::new());
    let d2 = [
        direcao(Bitola::D10, Aderencia::Boa, Traspasse::Calcular),
        direcao(Bitola::D10, Aderencia::Ma, Traspasse::Calcular),
    ];
    let r = resolver(
        &emendas(true),
        &d2,
        sem_traspasse,
        arma_com_flags(vec![true, false], &c),
    );
    assert!(r.is_ok());
    assert_eq!(
        *c.borrow(),
        vec![vec![Some(68.0), Some(97.0)], vec![Some(76.0), Some(97.0)]]
    );

    // Digitado 60 e NaoEmendar, as duas acima: só [60, None].
    let c = RefCell::new(Vec::new());
    let d3 = [
        direcao(Bitola::D10, Aderencia::Boa, Traspasse::Digitado(60.0)),
        direcao(Bitola::D10, Aderencia::Boa, Traspasse::NaoEmendar),
    ];
    let r = resolver(
        &emendas(true),
        &d3,
        sem_traspasse,
        arma_com_flags(vec![true, true], &c),
    );
    assert!(r.is_ok());
    assert_eq!(*c.borrow(), vec![vec![Some(60.0), None]]);

    // Digitado 60 e calculado Má, as duas acima: [60, 97] e [60, 108].
    let c = RefCell::new(Vec::new());
    let d4 = [
        direcao(Bitola::D10, Aderencia::Boa, Traspasse::Digitado(60.0)),
        direcao(Bitola::D10, Aderencia::Ma, Traspasse::Calcular),
    ];
    let r = resolver(
        &emendas(true),
        &d4,
        sem_traspasse,
        arma_com_flags(vec![true, true], &c),
    );
    assert!(r.is_ok());
    assert_eq!(
        *c.borrow(),
        vec![vec![Some(60.0), Some(97.0)], vec![Some(60.0), Some(108.0)]]
    );
}

#[test]
fn resolver_avisos() {
    // Digitado 70, 3 emendas: com metade o calculado é 76 (aviso); sem metade é 68 (nada).
    let d = [direcao(
        Bitola::D10,
        Aderencia::Boa,
        Traspasse::Digitado(70.0),
    )];
    for (mais, espera) in [(true, Some(76.0)), (false, None)] {
        let c = RefCell::new(Vec::new());
        let arma = |v: &[Option<f64>]| {
            c.borrow_mut().push(v.to_vec());
            Ok::<_, String>(((), vec![Some(resumo(mais, 3, false))]))
        };
        let (_, r) = resolver(&emendas(true), &d, sem_traspasse, arma)
            .ok()
            .unwrap_or_else(|| panic!("a passada não podia recusar"));
        match (espera, r[0].aviso) {
            (Some(limite), Some(aviso)) => {
                assert_eq!(aviso.codigo, CodigoAviso::TraspasseCurto);
                assert!((aviso.valor - 70.0).abs() < 1e-9);
                assert!((aviso.limite - limite).abs() < 1e-9);
            }
            (None, None) => {}
            outro => panic!("aviso inesperado: {outro:?}"),
        }
    }

    // Ø40 longa: vazio, 60 e 0 não emendam; o aviso é o de bitola nos três.
    for pedido in [
        Traspasse::Calcular,
        Traspasse::Digitado(60.0),
        Traspasse::NaoEmendar,
    ] {
        let d40 = [direcao(Bitola::D40, Aderencia::Boa, pedido)];
        let arma = |_: &[Option<f64>]| Ok::<_, String>(((), vec![Some(resumo(false, 0, true))]));
        let (_, r) = resolver(&emendas(true), &d40, sem_traspasse, arma)
            .ok()
            .unwrap_or_else(|| panic!("a passada não podia recusar"));
        assert_eq!(r[0].usado_cm, None);
        assert_eq!(
            r[0].aviso.map(|a| a.codigo),
            Some(CodigoAviso::TraspasseBitola)
        );
    }
}

#[test]
fn resolver_recusa() {
    // Arma que falha com «traspasse» se algum valor passa de 300 cm.
    let falha_acima_de = |limite: f64| {
        move |v: &[Option<f64>]| -> Result<((), Vec<Option<ResumoDirecao>>), String> {
            if v.iter().flatten().any(|x| *x > limite) {
                Err("traspasse grande demais".to_owned())
            } else {
                Ok((
                    (),
                    v.iter().map(|_| Some(resumo(false, 1, false))).collect(),
                ))
            }
        }
    };
    let m300 = falha_acima_de(300.0);

    // (Ø10, Ø32 Má) calculadas: a culpada é Ø32 com 310.
    let d = [
        direcao(Bitola::D10, Aderencia::Boa, Traspasse::Calcular),
        direcao(Bitola::D32, Aderencia::Ma, Traspasse::Calcular),
    ];
    let r = resolver(&emendas(true), &d, sem_traspasse, m300);
    assert_eq!(
        r.err().map(|x| x.texto("TRS_ARMAR", |e| e)).as_deref(),
        Some(
            "TRS_ARMAR: o traspasse calculado da barra de Ø32 mm é 310 cm e não cabe em barras de 12 m: use bitola menor, ou digite o traspasse (0 = não emendar)"
        )
    );

    // Digitado 1300 e Ø10 calculado: Outra (o calculado cabe sozinho).
    let d = [
        direcao(Bitola::D10, Aderencia::Boa, Traspasse::Digitado(1300.0)),
        direcao(Bitola::D10, Aderencia::Boa, Traspasse::Calcular),
    ];
    let r = resolver(&emendas(false), &d, sem_traspasse, m300);
    assert!(matches!(r, Err(Recusa::Outra(_))));

    // Digitado 1300 e Ø32 Má calculado: Ø32 310.
    let d = [
        direcao(Bitola::D10, Aderencia::Boa, Traspasse::Digitado(1300.0)),
        direcao(Bitola::D32, Aderencia::Ma, Traspasse::Calcular),
    ];
    let r = resolver(&emendas(true), &d, sem_traspasse, m300);
    assert!(matches!(
        r,
        Err(Recusa::CalculadoNaoCabe { bitola: Bitola::D32, traspasse_cm }) if (traspasse_cm - 310.0).abs() < 1e-9
    ));

    // Falha acima de 240, Ø32 Boa sempre acima da metade: 217 na 1ª passada, 242 na 2ª.
    let m240 = falha_acima_de(240.0);
    let d = [direcao(Bitola::D32, Aderencia::Boa, Traspasse::Calcular)];
    // A 1ª passada passa (217) e a 2ª (242) falha: vira calculado que não cabe.
    let c = RefCell::new(Vec::new());
    let arma_sempre_acima = |v: &[Option<f64>]| {
        c.borrow_mut().push(v.to_vec());
        m240(v).map(|(x, _)| (x, vec![Some(resumo(true, 1, false))]))
    };
    let r2 = resolver(&emendas(true), &d, sem_traspasse, arma_sempre_acima);
    assert!(matches!(
        r2,
        Err(Recusa::CalculadoNaoCabe { bitola: Bitola::D32, traspasse_cm }) if (traspasse_cm - 242.0).abs() < 1e-9
    ));
    assert_eq!(c.borrow().len(), 3, "1ª passada, 2ª passada e a culpada");

    // Falha com outro erro: Outra, com uma chamada só.
    let c = RefCell::new(0_u32);
    let outro = |_: &[Option<f64>]| {
        *c.borrow_mut() += 1;
        Err::<((), Vec<Option<ResumoDirecao>>), String>("outro erro".to_owned())
    };
    let d = [direcao(Bitola::D32, Aderencia::Boa, Traspasse::Calcular)];
    let r = resolver(&emendas(true), &d, sem_traspasse, outro);
    assert!(matches!(r, Err(Recusa::Outra(ref e)) if e == "outro erro"));
    assert_eq!(*c.borrow(), 1);
}

fn mapa_com(pares: &[(&str, &str)]) -> HashMap<String, DialogValue> {
    pares
        .iter()
        .map(|(k, v)| ((*k).to_owned(), DialogValue::Text((*v).to_owned())))
        .collect()
}

#[test]
fn leitura_e_padroes() {
    // fck: erros e limites.
    for texto in ["14,9", "90,1", "-1"] {
        let erro = fck_de(&mapa_com(&[(ID_FCK, texto)]), "TRS_ARMAR").err();
        assert_eq!(
            erro.as_deref(),
            Some("TRS_ARMAR: fck do concreto (MPa): o valor tem de estar entre 15 e 90"),
            "fck {texto}"
        );
    }
    for texto in ["x", ""] {
        let erro = fck_de(&mapa_com(&[(ID_FCK, texto)]), "TRS_ARMAR").err();
        assert_eq!(
            erro.as_deref(),
            Some("TRS_ARMAR: fck do concreto (MPa): número inválido"),
            "fck {texto}"
        );
    }
    assert!(matches!(fck_de(&mapa_com(&[(ID_FCK, "15")]), "C"), Ok(v) if (v - 15.0).abs() < 1e-9));
    assert!(matches!(fck_de(&mapa_com(&[(ID_FCK, "90")]), "C"), Ok(v) if (v - 90.0).abs() < 1e-9));
    assert!(matches!(fck_de(&HashMap::new(), "C"), Ok(v) if (v - 25.0).abs() < 1e-9));

    // Traspasse: -1 erro; x erro; vazio calcula; 0 não emenda; 55 digitado.
    let t = |texto: &str| {
        traspasse_de(
            &mapa_com(&[(ID_TRASPASSE, texto)]),
            ID_TRASPASSE,
            "Traspasse",
            "C",
        )
    };
    assert_eq!(
        t("-1").err().as_deref(),
        Some("C: Traspasse: o valor não pode ser negativo")
    );
    assert_eq!(
        t("x").err().as_deref(),
        Some("C: Traspasse: número inválido")
    );
    assert_eq!(t("").ok(), Some(Traspasse::Calcular));
    assert_eq!(t("0").ok(), Some(Traspasse::NaoEmendar));
    assert_eq!(t("55").ok(), Some(Traspasse::Digitado(55.0)));
    assert_eq!(
        traspasse_de(&HashMap::new(), ID_TRASPASSE, "Traspasse", "C").ok(),
        Some(Traspasse::Calcular)
    );

    // Outra peça: só o traspasse de número menor ou igual a zero fica.
    let campo_com = |texto: &str| {
        let mut campos = vec![(
            ID_TRASPASSE.to_owned(),
            CampoJanela::Texto(texto.to_owned()),
        )];
        para_outra_peca(&mut campos);
        campos
    };
    let esperado = |campos: &[(String, CampoJanela)], texto: &str| matches!(&campos[0].1, CampoJanela::Texto(t) if t == texto);
    assert!(esperado(&campo_com("60"), ""));
    assert!(esperado(&campo_com("0"), "0"));
    assert!(esperado(&campo_com(""), ""));
    assert!(esperado(&campo_com("abc"), ""));

    // fck_maior.
    assert!(fck_maior(30.0, 25.0));
    assert!(!fck_maior(25.0, 25.0));
    assert!(!fck_maior(27.13, 27.126));
    assert!(fck_maior(27.14, 27.126));
    assert!(!fck_maior(20.0, 25.0));
    assert!(fck_maior(15.0, 12.0));

    // fck na janela: limitado a 15 e 90, com duas casas.
    let texto_de = |v: f64| match fck_na_janela(v) {
        CampoJanela::Texto(t) => t,
        CampoJanela::Indice(_) => String::new(),
    };
    assert_eq!(texto_de(12.0), "15");
    assert_eq!(texto_de(95.0), "90");
    assert_eq!(texto_de(27.126), "27,13");
}

#[test]
fn linha_do_calculado_por_bitola() {
    let direcoes = vec![
        resolvida(Bitola::D12_5, Traspasse::Calcular, 3, Some(135.0)),
        resolvida(Bitola::D10, Traspasse::Calcular, 3, Some(68.0)),
        resolvida(Bitola::D12_5, Traspasse::Calcular, 1, Some(122.0)),
        resolvida(Bitola::D12_5, Traspasse::Calcular, 0, Some(200.0)),
    ];
    assert_eq!(
        linha_do_calculado("TRS_ARMAR", 27.5, &direcoes).as_deref(),
        Some("TRS_ARMAR: traspasse calculado com fck 27,5 MPa: Ø10 68 cm; Ø12,5 122 a 135 cm")
    );
    let so_zero = vec![resolvida(
        Bitola::D12_5,
        Traspasse::Calcular,
        0,
        Some(200.0),
    )];
    assert_eq!(linha_do_calculado("TRS_ARMAR", 27.5, &so_zero), None);
    let digitado = vec![resolvida(
        Bitola::D10,
        Traspasse::Digitado(60.0),
        3,
        Some(60.0),
    )];
    assert_eq!(linha_do_calculado("TRS_ARMAR", 27.5, &digitado), None);
    let vazia: Vec<Resolvida> = Vec::new();
    assert_eq!(linha_do_calculado("TRS_ARMAR", 27.5, &vazia), None);
}

#[test]
fn aderencia_das_faces() {
    // Laje deitada com h = 40 cm e c = 3 cm: a de cima tem o topo a 37 cm, acima de 30 cm: má.
    assert_eq!(deitada(40.0, 3.0), (Aderencia::Boa, Aderencia::Ma));
    // Com h = 20: topo a 17 cm, até 30 cm do fundo: boa.
    assert_eq!(deitada(20.0, 3.0), (Aderencia::Boa, Aderencia::Boa));
    assert_eq!(horizontais(97.0, 3.0), Aderencia::Ma);
}

/// Face de parede com a horizontal dada (as outras medidas não entram nos testes de vagas).
fn face_de(horizontal: Bitola) -> FaceDaParede {
    FaceDaParede {
        vertical: Bitola::D8,
        espacamento_vertical_cm: 15.0,
        horizontal,
        regra_horizontal: RegraDistribuicao::Espacamento(15.0),
        traspasse_horizontal_cm: None,
        pe_cm: None,
    }
}

/// Malha de face com uma só direção, de bitola dada, sem traspasse.
fn malha_de(bitola: Bitola) -> MalhaDeFace {
    MalhaDeFace {
        direcao_1: DirecaoMalha {
            bitola,
            regra: RegraDistribuicao::Espacamento(15.0),
            traspasse_cm: None,
        },
        direcao_2: None,
        externa_e_a_2: false,
        dobra_na_borda: false,
        dobra_na_abertura: false,
        perna_cm: None,
    }
}

/// Plano vertical: o x do contorno é a altura (u = (0, 0, 1)), e o y vai na horizontal (v = (1, 0, 0)).
fn plano_vertical() -> PlanoMalha {
    PlanoMalha {
        origem_m: [0.0; 3],
        u: [0.0, 0.0, 1.0],
        v: [1.0, 0.0, 0.0],
        fundo_segue_uxv: true,
    }
}

#[test]
fn nan_e_infinito_nao_sao_numero_no_campo() {
    for texto in ["nan", "inf", "-inf"] {
        let erro = fck_de(&mapa_com(&[(ID_FCK, texto)]), "TRS_ARMAR").expect_err(texto);
        assert!(erro.contains("número inválido"), "{texto}: {erro}");
    }
    let mut campos = vec![(
        ID_TRASPASSE.to_owned(),
        CampoJanela::Texto("-inf".to_owned()),
    )];
    para_outra_peca(&mut campos);
    assert!(matches!(&campos[0].1, CampoJanela::Texto(t) if t.is_empty()));
}

#[test]
fn em_pe_a_altura_e_a_do_contorno_e_o_seno_vem_da_direcao() {
    // Contorno de x 100 a 120 (altura 20 cm, Z de 100 a 120) e 50 cm no y. A barra na vertical (seno zero) tem o topo a
    // 16 cm do fundo da peça: boa. Com a altura do maior Z (120), seria má.
    let contorno = [
        Ponto2::novo(100.0, 0.0),
        Ponto2::novo(120.0, 0.0),
        Ponto2::novo(120.0, 50.0),
        Ponto2::novo(100.0, 50.0),
    ];
    let (direcao_1, _) = em_pe(&contorno, Some(FRAC_PI_2), &plano_vertical(), 4.0);
    assert_eq!(direcao_1, Aderencia::Boa);
}

#[test]
fn em_pe_sem_direcao_da_seno_zero() {
    // Dois pontos não formam contorno: a direção não sai, e o seno fica zero (a conta recusa o contorno depois).
    // Z de 0 a 100 cm, topo a 96 cm: sem inclinação é má; com seno 1 seria boa (mais de 45°).
    let contorno = [Ponto2::novo(0.0, 0.0), Ponto2::novo(100.0, 0.0)];
    let (direcao_1, direcao_2) = em_pe(&contorno, None, &plano_vertical(), 4.0);
    assert_eq!((direcao_1, direcao_2), (Aderencia::Ma, Aderencia::Ma));
}

#[test]
fn vagas_de_parede_e_de_muro_dizem_a_face_e_a_sapata_certas() {
    let mut parede = PedidoParede {
        aco: Aco::CA50,
        cobrimento_cm: 3.0,
        comprimento_minimo_cm: 30.0,
        emendas_alternadas: true,
        face_mais: Some(face_de(Bitola::D8)),
        face_menos: Some(face_de(Bitola::D10)),
    };
    let papeis: Vec<(PapelArmado, Bitola)> = vagas_da_parede(&mut parede)
        .iter()
        .map(|v| (v.papel, v.bitola))
        .collect();
    assert_eq!(
        papeis,
        [
            (PapelArmado::ParedeMaisHorizontal, Bitola::D8),
            (PapelArmado::ParedeMenosHorizontal, Bitola::D10)
        ]
    );
    let mut muro = PedidoMuro {
        aco: Aco::CA50,
        cobrimento_cm: 3.0,
        comprimento_minimo_cm: 30.0,
        emendas_alternadas: true,
        face_mais: None,
        face_menos: None,
        sapata_superior: Some(malha_de(Bitola::D8)),
        sapata_inferior: Some(malha_de(Bitola::D10)),
    };
    let papeis: Vec<(PapelArmado, Bitola)> = vagas_do_muro(&mut muro)
        .iter()
        .map(|v| (v.papel, v.bitola))
        .collect();
    assert_eq!(
        papeis,
        [
            (PapelArmado::SapataSuperior, Bitola::D8),
            (PapelArmado::SapataInferior, Bitola::D10)
        ]
    );
}

#[test]
fn resolver_devolve_a_peca_da_ultima_passada_e_a_primeira_culpada() {
    // A peça devolvida é a armada com o valor que a mensagem diz: 76, da 2ª passada, e não 68.
    let d = [direcao(Bitola::D10, Aderencia::Boa, Traspasse::Calcular)];
    let arma =
        |v: &[Option<f64>]| Ok::<_, String>((v.to_vec(), vec![Some(resumo(true, 1, false))]));
    let (peca, r) = resolver(&emendas(true), &d, sem_traspasse, arma).expect("arma");
    assert_eq!(peca, [Some(76.0)]);
    assert_eq!(r[0].usado_cm, peca[0]);
    // Emendas vizinhas coincidentes, mas até metade na seção: fica em 68, sem outra passada.
    let coincide = |v: &[Option<f64>]| {
        let mut r = resumo(false, 3, false);
        r.coincidentes_por_face = 2;
        Ok::<_, String>((v.to_vec(), vec![Some(r)]))
    };
    let (peca, _) = resolver(&emendas(true), &d, sem_traspasse, coincide).expect("arma");
    assert_eq!(peca, [Some(68.0)]);
    // Duas direções que não cabem: a recusa fala da primeira.
    let d = [Bitola::D32, Bitola::D25].map(|b| direcao(b, Aderencia::Ma, Traspasse::Calcular));
    let recusa = |v: &[Option<f64>]| {
        if v.iter().flatten().any(|x| *x > 200.0) {
            Err("traspasse".to_owned())
        } else {
            Ok(((), vec![None; v.len()]))
        }
    };
    assert!(matches!(
        resolver(&emendas(true), &d, sem_traspasse, recusa),
        Err(Recusa::CalculadoNaoCabe {
            bitola: Bitola::D32,
            ..
        })
    ));
}

#[test]
fn em_pe_no_limite_e_com_o_plano_girado() {
    // Plano com u e v inclinados a 30° e 60° da horizontal: a direção 1 a 0° sobe 30° (má), a 2 sobe 60° (boa).
    let (s, c) = 30.0_f64.to_radians().sin_cos();
    let plano = PlanoMalha {
        origem_m: [0.0; 3],
        u: [c, 0.0, s],
        v: [-s, 0.0, c],
        fundo_segue_uxv: true,
    };
    let quadrado =
        [(0.0, 0.0), (500.0, 0.0), (500.0, 500.0), (0.0, 500.0)].map(|(x, y)| Ponto2::novo(x, y));
    assert_eq!(
        em_pe(&quadrado, Some(0.0), &plano, 4.0),
        (Aderencia::Ma, Aderencia::Boa)
    );
    // A 30° no plano: a 1 sobe 0,75 (seno; 48,6°, boa) e a 2 fica com o resto do giro (má).
    assert_eq!(
        em_pe(&quadrado, Some(30.0_f64.to_radians()), &plano, 4.0),
        (Aderencia::Boa, Aderencia::Ma)
    );
}

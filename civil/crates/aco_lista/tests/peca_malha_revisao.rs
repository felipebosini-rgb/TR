//! Testes da revisão da Parte 6B (sugeridos pelo Opus, rodada 2): matam os mutantes X.. que a entrega da
//! rodada 1 deixava vivos. Os marcados `ACHADO` provam os achados I1, m1 e m2, e passam com as correções.
#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unwrap_used
)]
use aco_lista::conjunto::RegistroConjuntos;
use aco_lista::encosto::RegraDistribuicao as R;
use aco_lista::formato::ErroFormato;
use aco_lista::malha::{DirecaoMalha, ErroMalha, PlanoMalha};
use aco_lista::peca_malha::*;
use aco_lista::{Aco, Bitola, ListaDeFerros};
use civil_base::Ponto2;
use std::f64::consts::FRAC_1_SQRT_2;

const ID: PoseDaPeca = PoseDaPeca {
    origem_m: [0.0; 3],
    e1: [1.0, 0.0, 0.0],
    e2: [0.0, 1.0, 0.0],
};
fn dm(b: Bitola, s: f64) -> DirecaoMalha {
    DirecaoMalha {
        bitola: b,
        regra: R::Espacamento(s),
        traspasse_cm: None,
    }
}
fn mf(a: DirecaoMalha, b: Option<DirecaoMalha>, dobra: bool) -> MalhaDeFace {
    MalhaDeFace {
        direcao_1: a,
        direcao_2: b,
        externa_e_a_2: false,
        dobra_na_borda: dobra,
        dobra_na_abertura: false,
        perna_cm: None,
    }
}
fn bp(b: Bitola, n: u32) -> Option<BarrasDoPilar> {
    Some(BarrasDoPilar { bitola: b, n })
}
/// Pilar a × b, cobrimento c, estribo dt, sem estribos no arranque.
fn pil(
    a: f64,
    b: f64,
    c: f64,
    dt: Bitola,
    inf: Option<BarrasDoPilar>,
    sup: Option<BarrasDoPilar>,
    pele: Option<BarrasDoPilar>,
) -> PilarSobreASapata {
    PilarSobreASapata {
        largura_cm: a,
        altura_cm: b,
        centro_x_cm: 0.0,
        centro_y_cm: 0.0,
        angulo_rad: 0.0,
        cobrimento_cm: c,
        estribo: dt,
        aco_estribo: Aco::CA50,
        inferior: inf,
        superior: sup,
        pele,
        pe_cm: 25.0,
        espera_cm: 40.0,
        estribos: 0,
    }
}
fn sap(
    lx: f64,
    ly: f64,
    hb: f64,
    c: f64,
    malha: MalhaDeFace,
    aco: Aco,
    p: PilarSobreASapata,
) -> Result<PecaArmada, ErroPecaMalha> {
    armar_sapata(
        &Sapata {
            largura_x_cm: lx,
            largura_y_cm: ly,
            altura_bloco_cm: hb,
            altura_pescoco_cm: 0.0,
            topo_x_cm: lx,
            topo_y_cm: ly,
        },
        &PedidoSapata {
            aco,
            cobrimento_cm: c,
            malha,
            pilar: Some(p),
        },
        &ID,
    )
}
fn m10() -> MalhaDeFace {
    mf(dm(Bitola::D10, 15.0), Some(dm(Bitola::D10, 15.0)), false)
}
fn fp(dv: Bitola, sv: f64, dh: Bitola, pe: Option<f64>) -> FaceDaParede {
    FaceDaParede {
        vertical: dv,
        espacamento_vertical_cm: sv,
        horizontal: dh,
        regra_horizontal: R::Espacamento(20.0),
        traspasse_horizontal_cm: None,
        pe_cm: pe,
    }
}
#[allow(clippy::too_many_arguments)]
fn parede(
    l: f64,
    h: f64,
    eb: f64,
    et: f64,
    c: f64,
    lmin: f64,
    mais: Option<FaceDaParede>,
    menos: Option<FaceDaParede>,
) -> Result<PecaArmada, ErroPecaMalha> {
    armar_parede(
        &Parede {
            comprimento_cm: l,
            altura_cm: h,
            espessura_base_cm: eb,
            espessura_topo_cm: et,
        },
        &PedidoParede {
            aco: Aco::CA50,
            cobrimento_cm: c,
            comprimento_minimo_cm: lmin,
            emendas_alternadas: true,
            face_mais: mais,
            face_menos: menos,
        },
        &ID,
        None,
    )
}
fn muro(
    l: f64,
    ls: f64,
    lmin: f64,
    aco: Aco,
    inf: Option<MalhaDeFace>,
) -> Result<PecaArmada, ErroPecaMalha> {
    armar_muro(
        &Muro {
            parede: Parede {
                comprimento_cm: l,
                altura_cm: 300.0,
                espessura_base_cm: 30.0,
                espessura_topo_cm: 30.0,
            },
            largura_sapata_cm: ls,
            espessura_sapata_cm: 40.0,
        },
        &PedidoMuro {
            aco,
            cobrimento_cm: 4.0,
            comprimento_minimo_cm: lmin,
            emendas_alternadas: true,
            face_mais: Some(fp(Bitola::D10, 20.0, Bitola::D8, Some(40.0))),
            face_menos: None,
            sapata_superior: None,
            sapata_inferior: inf,
        },
        &ID,
    )
}
/// Eixos em cm.
fn eixos(c: &ConjuntoArmado) -> Vec<Vec<[f64; 3]>> {
    let mut reg = RegistroConjuntos::default();
    reg.inserir(&ListaDeFerros::default(), c.novo.clone())
        .unwrap();
    let mut v = reg.conjuntos[0].eixos_m(0.05).unwrap();
    v.iter_mut().flatten().flatten().for_each(|x| *x *= 100.0);
    v
}
fn plano() -> PlanoMalha {
    PlanoMalha {
        origem_m: [0.0; 3],
        u: [1.0, 0.0, 0.0],
        v: [0.0, 1.0, 0.0],
        fundo_segue_uxv: false,
    }
}
fn laje(
    l: f64,
    b: f64,
    esp: f64,
    c: f64,
    f: Option<MalhaDeFace>,
) -> Result<PecaArmada, ErroPecaMalha> {
    armar_laje(
        &Laje {
            contorno: vec![
                Ponto2::novo(0.0, 0.0),
                Ponto2::novo(l, 0.0),
                Ponto2::novo(l, b),
                Ponto2::novo(0.0, b),
            ],
            aberturas: vec![],
            espessura_cm: esp,
        },
        &PedidoLaje {
            aco: Aco::CA50,
            cobrimento_cm: c,
            angulo_rad: None,
            comprimento_minimo_cm: 0.0,
            emendas_alternadas: true,
            face_do_contorno: f,
            face_oposta: f,
        },
        &plano(),
    )
}

/// X12, X13 e X15: cada conjunto sai com o seu aço; estribo de CA-60 acima de Ø10 não tem pino (`Formato`).
#[test]
fn aco_do_estribo_e_das_barras_nao_se_trocam() {
    for (barras, est) in [(Aco::CA50, Aco::CA60), (Aco::CA60, Aco::CA50)] {
        let mut p = pil(
            30.0,
            40.0,
            3.0,
            Bitola::D6_3,
            bp(Bitola::D16, 2),
            bp(Bitola::D16, 2),
            bp(Bitola::D10, 1),
        );
        p.aco_estribo = est;
        p.estribos = 2;
        for c in &sap(200.0, 200.0, 50.0, 4.0, m10(), barras, p)
            .unwrap()
            .conjuntos
        {
            let e = c.papel == PapelArmado::ArranqueEstribo;
            assert_eq!(c.novo.aco, if e { est } else { barras }, "{:?}", c.papel);
        }
    }
    let mut p = pil(
        40.0,
        40.0,
        3.0,
        Bitola::D12_5,
        bp(Bitola::D16, 2),
        None,
        None,
    );
    p.estribos = 2;
    assert!(sap(200.0, 200.0, 50.0, 4.0, m10(), Aco::CA60, p).is_ok());
    p.aco_estribo = Aco::CA60;
    assert_eq!(
        sap(200.0, 200.0, 50.0, 4.0, m10(), Aco::CA50, p),
        Err(ErroPecaMalha::Formato(ErroFormato::SemPinoNaNorma))
    );
}

/// X14: o raio da dobra é o do aço pedido: Ø16 sobe a 6,8 + 4,8 = 11,6 cm (CA-50) ou 6,8 + 5,6 = 12,4 cm (CA-60) num
/// bloco de 12 cm. E a haste do muro em CA-60 fica a `c + Øv/2` da face.
#[test]
fn raio_da_dobra_e_o_do_aco_pedido() {
    let r = muro(300.0, 200.0, 0.0, Aco::CA60, None).unwrap();
    let topo = *eixos(&r.conjuntos[0])[0].last().unwrap();
    assert!((topo[1] - (15.0 - 4.0 - 0.5)).abs() < 1e-6, "{topo:?}");
    let p = pil(
        30.0,
        40.0,
        3.0,
        Bitola::D6_3,
        bp(Bitola::D16, 2),
        None,
        None,
    );
    assert!(sap(200.0, 200.0, 12.0, 4.0, m10(), Aco::CA50, p).is_ok());
    assert_eq!(
        sap(200.0, 200.0, 12.0, 4.0, m10(), Aco::CA60, p),
        Err(ErroPecaMalha::NaoCabe)
    );
}

/// X03: com dobra na borda, a margem da ponta do pé é a MAIOR das duas direções.
#[test]
fn margem_do_pe_usa_a_maior_dobra() {
    let malha = mf(dm(Bitola::D10, 20.0), Some(dm(Bitola::D16, 20.0)), true);
    let mut p = pil(
        25.0,
        30.0,
        3.0,
        Bitola::D5,
        bp(Bitola::D12_5, 2),
        None,
        None,
    );
    // margem 3 + 1,6 + 4,8 = 9,4 (com a menor: 3 + 1 + 3 = 7); a ponta fica a 60 − 8 = 52 do centro
    // haste em y = −(15 − 3,5 − 0,625 − 1,25) = −9,625; ponta = −9,625 − (pe − 0,625)
    p.pe_cm = 43.0;
    assert_eq!(
        sap(300.0, 120.0, 30.0, 3.0, malha, Aco::CA50, p),
        Err(ErroPecaMalha::PeForaDaSapata)
    );
    p.pe_cm = 41.5;
    assert!(sap(300.0, 120.0, 30.0, 3.0, malha, Aco::CA50, p).is_ok());
}

/// X05, X06 e X07: hastes contra barras do pilar e contra hastes, e a pele contra a fileira mais grossa.
#[test]
fn hastes_e_pele_apertadas_nao_cabem() {
    // X05: haste da inferior (Ø12,5) contra a pele (Ø16)
    let p = pil(
        25.0,
        20.0,
        2.5,
        Bitola::D5,
        bp(Bitola::D12_5, 5),
        bp(Bitola::D12_5, 5),
        bp(Bitola::D16, 4),
    );
    assert_eq!(
        sap(200.0, 200.0, 40.0, 4.0, m10(), Aco::CA50, p),
        Err(ErroPecaMalha::NaoCabe)
    );
    // X06: a haste da pele contra a haste da fileira
    let p = pil(
        12.0,
        20.0,
        2.5,
        Bitola::D5,
        bp(Bitola::D20, 2),
        bp(Bitola::D20, 2),
        bp(Bitola::D16, 2),
    );
    assert_eq!(
        sap(200.0, 200.0, 40.0, 4.0, m10(), Aco::CA50, p),
        Err(ErroPecaMalha::NaoCabe)
    );
    // X07: pele Ø12,5 com inferior Ø20 e superior Ø10
    let p = pil(
        12.0,
        12.0,
        1.5,
        Bitola::D6_3,
        bp(Bitola::D20, 1),
        bp(Bitola::D10, 1),
        bp(Bitola::D12_5, 3),
    );
    assert_eq!(
        sap(200.0, 200.0, 40.0, 4.0, m10(), Aco::CA50, p),
        Err(ErroPecaMalha::NaoCabe)
    );
}

/// X24: com o pilar girado, a ÚLTIMA barra do conjunto é a que sai da sapata.
#[test]
fn pe_da_ultima_barra_tambem_e_conferido() {
    let malha = MalhaDeFace {
        externa_e_a_2: true,
        ..mf(
            DirecaoMalha {
                regra: R::Quantidade(9),
                ..dm(Bitola::D8, 1.0)
            },
            Some(DirecaoMalha {
                regra: R::Quantidade(8),
                ..dm(Bitola::D16, 1.0)
            }),
            true,
        )
    };
    let mut p = pil(
        40.0,
        40.0,
        2.5,
        Bitola::D6_3,
        bp(Bitola::D20, 5),
        bp(Bitola::D16, 1),
        None,
    );
    p.angulo_rad = 30.0_f64.to_radians();
    p.pe_cm = 20.0;
    assert_eq!(
        sap(80.0, 150.0, 60.0, 4.0, malha, Aco::CA50, p),
        Err(ErroPecaMalha::PeForaDaSapata)
    );
}

/// X17 e X18: teto de barras por fileira e por lado de pele.
#[test]
fn teto_de_barras_do_pilar() {
    let l = 30_000.0;
    let p = pil(
        25_000.0,
        100.0,
        3.0,
        Bitola::D6_3,
        bp(Bitola::D16, 10_001),
        None,
        None,
    );
    assert_eq!(
        sap(
            l,
            l,
            60.0,
            4.0,
            mf(dm(Bitola::D10, 30.0), Some(dm(Bitola::D10, 30.0)), false),
            Aco::CA50,
            p
        ),
        Err(ErroPecaMalha::MuitasBarras)
    );
    let p = pil(
        100.0,
        25_000.0,
        3.0,
        Bitola::D6_3,
        bp(Bitola::D16, 2),
        bp(Bitola::D16, 2),
        bp(Bitola::D16, 10_001),
    );
    assert_eq!(
        sap(
            l,
            l,
            60.0,
            4.0,
            mf(dm(Bitola::D10, 30.0), Some(dm(Bitola::D10, 30.0)), false),
            Aco::CA50,
            p
        ),
        Err(ErroPecaMalha::MuitasBarras)
    );
}

/// X19, X20, X35, X36 e X37: validação.
#[test]
fn validacao_campo_a_campo() {
    let inv = Err(ErroPecaMalha::ValorInvalido);
    let base = pil(
        30.0,
        40.0,
        3.0,
        Bitola::D6_3,
        bp(Bitola::D16, 2),
        None,
        None,
    );
    let s = Sapata {
        largura_x_cm: 200.0,
        largura_y_cm: 200.0,
        altura_bloco_cm: 50.0,
        altura_pescoco_cm: 0.0,
        topo_x_cm: 200.0,
        topo_y_cm: 200.0,
    };
    let ped = PedidoSapata {
        aco: Aco::CA50,
        cobrimento_cm: 4.0,
        malha: m10(),
        pilar: Some(base),
    };
    assert_eq!(
        armar_sapata(
            &s,
            &ped,
            &PoseDaPeca {
                e2: [0.0, 1.1, 0.0],
                ..ID
            }
        ),
        inv
    );
    let mut p = base;
    p.pe_cm = f64::NAN;
    assert_eq!(sap(200.0, 200.0, 50.0, 4.0, m10(), Aco::CA50, p), inv);
    p = base;
    p.espera_cm = f64::INFINITY;
    assert_eq!(sap(200.0, 200.0, 50.0, 4.0, m10(), Aco::CA50, p), inv);
    let mut m = m10();
    m.direcao_2.as_mut().unwrap().traspasse_cm = Some(50.0);
    assert_eq!(sap(200.0, 200.0, 50.0, 4.0, m, Aco::CA50, base), inv);
    let mut m = m10();
    m.direcao_1.regra = R::Espacamento(f64::NAN);
    assert_eq!(sap(200.0, 200.0, 50.0, 4.0, m, Aco::CA50, base), inv);
    assert_eq!(laje(300.0, 200.0, 12.0, 0.0, Some(m10())), inv);
}

/// X21: parede mais larga que a sapata.
#[test]
fn muro_com_parede_mais_larga_que_a_sapata_e_recusado() {
    assert_eq!(
        muro(300.0, 29.0, 0.0, Aco::CA50, None),
        Err(ErroPecaMalha::ValorInvalido)
    );
}

/// X31: uma face só, espessura no fio (2·3 + 1 + 0,8 = 7,8).
#[test]
fn parede_de_uma_face_no_limite_da_espessura() {
    assert!(
        parede(
            300.0,
            300.0,
            7.8,
            7.8,
            3.0,
            0.0,
            Some(fp(Bitola::D10, 20.0, Bitola::D8, None)),
            None
        )
        .is_ok()
    );
}

/// X34 e X42: o comprimento mínimo chega às horizontais e à malha da sapata do muro (e o resumo conta as curtas).
#[test]
fn comprimento_minimo_chega_a_malha() {
    let r = parede(
        60.0,
        300.0,
        20.0,
        20.0,
        3.0,
        80.0,
        Some(fp(Bitola::D10, 20.0, Bitola::D8, None)),
        None,
    )
    .unwrap();
    assert_eq!(r.conjuntos.len(), 1);
    assert!(r.resumos[0].resumo.curtos_por_face > 0 && r.resumos[0].resumo.barras_por_face == 0);
    let r = muro(60.0, 200.0, 80.0, Aco::CA50, Some(m10())).unwrap();
    let longitudinais = r
        .conjuntos
        .iter()
        .filter(|c| c.papel == PapelArmado::SapataInferior && c.segunda_direcao)
        .count();
    assert_eq!(longitudinais, 0);
}

/// X45: fileira com as barras encostadas (passo = Ø, com ruído de ponto flutuante) cabe na conta «lado a lado».
#[test]
fn fileira_encostada_passa_na_conta_lado_a_lado() {
    for n in 2..40_u32 {
        let a = 2.0 * (3.0 + 0.63) + 1.6 * f64::from(n);
        let p = pil(a, 40.0, 3.0, Bitola::D6_3, bp(Bitola::D16, n), None, None);
        assert!(
            sap(300.0, 300.0, 50.0, 4.0, m10(), Aco::CA50, p).is_ok(),
            "n = {n}"
        );
    }
}

/// ACHADO m1 (X01): a folga da espessura da laje é a de 1e-4 cm do protótipo, como na parede.
#[test]
fn achado_folga_da_espessura_da_laje() {
    let f = Some(mf(dm(Bitola::D8, 15.0), Some(dm(Bitola::D8, 15.0)), false));
    assert!(laje(600.0, 400.0, 8.2 - 5e-5, 2.5, f).is_ok());
}

/// X02: a mesma folga na parede (passa hoje).
#[test]
fn folga_da_espessura_da_parede() {
    let f = Some(fp(Bitola::D8, 15.0, Bitola::D8, None));
    assert!(parede(300.0, 300.0, 8.2 - 5e-5, 8.2 - 5e-5, 2.5, 0.0, f, f).is_ok());
}

/// ACHADO I1: parede com o topo mais grosso que a base: a seção que manda é a da base.
#[test]
fn achado_parede_com_a_base_mais_fina_que_as_camadas() {
    let f = Some(fp(Bitola::D12_5, 15.0, Bitola::D10, None));
    assert_eq!(
        parede(300.0, 300.0, 10.0, 40.0, 3.0, 0.0, f, f),
        Err(ErroPecaMalha::EspessuraInsuficiente)
    );
    assert_eq!(
        parede(300.0, 300.0, 2.0, 40.0, 3.0, 0.0, f, None),
        Err(ErroPecaMalha::EspessuraInsuficiente)
    );
}

/// ACHADO m2: espaçamento vertical infinito não é número finito.
#[test]
fn achado_espacamento_vertical_infinito() {
    let f = Some(fp(Bitola::D10, f64::INFINITY, Bitola::D8, None));
    assert_eq!(
        parede(300.0, 300.0, 20.0, 20.0, 3.0, 0.0, f, None),
        Err(ErroPecaMalha::ValorInvalido)
    );
}

/// m9: plano (`u`, `v`) inválido na laje (não unitário, ou não perpendicular) sai como `Malha(ValorInvalido)`.
#[test]
fn plano_invalido_na_laje_sai_como_malha_valor_invalido() {
    let lj = Laje {
        contorno: vec![
            Ponto2::novo(0.0, 0.0),
            Ponto2::novo(300.0, 0.0),
            Ponto2::novo(300.0, 200.0),
            Ponto2::novo(0.0, 200.0),
        ],
        aberturas: vec![],
        espessura_cm: 20.0,
    };
    let pd = PedidoLaje {
        aco: Aco::CA50,
        cobrimento_cm: 2.5,
        angulo_rad: None,
        comprimento_minimo_cm: 0.0,
        emendas_alternadas: true,
        face_do_contorno: Some(mf(dm(Bitola::D8, 15.0), Some(dm(Bitola::D8, 15.0)), false)),
        face_oposta: None,
    };
    let erro = ErroPecaMalha::Malha(ErroMalha::ValorInvalido);
    let escala = PlanoMalha {
        u: [2.0, 0.0, 0.0],
        ..plano()
    };
    assert_eq!(armar_laje(&lj, &pd, &escala).err(), Some(erro));
    let torto = PlanoMalha {
        v: [FRAC_1_SQRT_2, FRAC_1_SQRT_2, 0.0],
        ..plano()
    };
    assert_eq!(armar_laje(&lj, &pd, &torto).err(), Some(erro));
}

/// m2 no muro: o espaçamento vertical da face da parede tem de ser finito (como na parede).
#[test]
fn espacamento_vertical_infinito_no_muro_e_recusado() {
    let muro = Muro {
        parede: Parede {
            comprimento_cm: 300.0,
            altura_cm: 300.0,
            espessura_base_cm: 30.0,
            espessura_topo_cm: 30.0,
        },
        largura_sapata_cm: 200.0,
        espessura_sapata_cm: 40.0,
    };
    let face = FaceDaParede {
        vertical: Bitola::D10,
        espacamento_vertical_cm: f64::INFINITY,
        horizontal: Bitola::D8,
        regra_horizontal: R::Espacamento(20.0),
        traspasse_horizontal_cm: None,
        pe_cm: Some(40.0),
    };
    let pedido = PedidoMuro {
        aco: Aco::CA50,
        cobrimento_cm: 4.0,
        comprimento_minimo_cm: 0.0,
        emendas_alternadas: true,
        face_mais: Some(face),
        face_menos: None,
        sapata_superior: None,
        sapata_inferior: None,
    };
    assert_eq!(
        armar_muro(&muro, &pedido, &ID).err(),
        Some(ErroPecaMalha::ValorInvalido)
    );
}

/// T2, T4, F4: camadas de 2 × 3 + 2 × (1,25 + 1,0) = 10,5 cm; manda a seção mais fina, com o cosseno.
#[test]
fn parede_a_secao_mais_fina_manda_nos_dois_sentidos() {
    let f = Some(fp(Bitola::D12_5, 20.0, Bitola::D10, None));
    let p = |h: f64, eb: f64, et: f64| parede(300.0, h, eb, et, 3.0, 0.0, f, f);
    let nao = Err(ErroPecaMalha::EspessuraInsuficiente);
    assert_eq!(p(300.0, 40.0, 9.0), nao); // topo fino, base grossa
    assert_eq!(p(100.0, 60.5, 10.5), nao); // só o cosseno recusa
    assert_eq!(p(300.0, 10.499, 10.499), nao); // a folga é 1e-4, não 1e-2
    assert!(p(300.0, 40.0, 10.6).is_ok());
}

/// F2, F3: camadas da laje 2 × 2,5 + 4 × 0,8 = 8,2 cm; perna até 20 − 2,5 − 3,3 = 14,2 cm.
#[test]
fn folgas_da_laje_e_da_perna() {
    let d = dm(Bitola::D8, 20.0);
    let nua = Some(mf(d, Some(d), false));
    assert_eq!(
        laje(300.0, 200.0, 8.199, 2.5, nua),
        Err(ErroPecaMalha::EspessuraInsuficiente)
    );
    let perna = |p: f64| {
        Some(MalhaDeFace {
            perna_cm: Some(p),
            ..mf(d, Some(d), true)
        })
    };
    assert!(laje(300.0, 200.0, 20.0, 2.5, perna(14.200_05)).is_ok());
    assert_eq!(
        laje(300.0, 200.0, 20.0, 2.5, perna(14.201)),
        Err(ErroPecaMalha::PernaNaoCabe)
    );
}

//! Testes das correções propostas na revisão da Parte 7D1 (Opus): vermelhos com o código da 1ª entrega.
//!
//! Arquivo de teste de integração: `expect`, `panic` e índice aqui são asserções.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::collections::BTreeSet;
use std::f64::consts::PI;

use aco_lista::conjunto::RegistroConjuntos;
use aco_lista::corte::{ConjuntoBarras, ErroCorte, conjuntos_da_lista, cortar};
use aco_lista::cortes_da_peca::{
    CorteProposto, ErroCortesDaPeca, PlanoProposto, TipoDaPeca, cortes_da_peca,
};
use aco_lista::encosto::RegraDistribuicao;
use aco_lista::malha::{DirecaoMalha, PlanoMalha};
use aco_lista::peca_malha::{
    BarrasDoPilar, FaceDaParede, Laje, MalhaDeFace, Muro, Parede, PecaArmada, PedidoLaje,
    PedidoMuro, PedidoParede, PedidoSapata, PilarSobreASapata, PoseDaPeca, Sapata, armar_laje,
    armar_muro, armar_parede, armar_sapata,
};
use aco_lista::{Aco, Bitola, ListaDeFerros};
use civil_base::Ponto2;

const ID: PoseDaPeca = PoseDaPeca {
    origem_m: [0.0; 3],
    e1: [1.0, 0.0, 0.0],
    e2: [0.0, 1.0, 0.0],
};

fn direcao(bitola: Bitola, espacamento: f64) -> DirecaoMalha {
    DirecaoMalha {
        bitola,
        regra: RegraDistribuicao::Espacamento(espacamento),
        traspasse_cm: None,
    }
}

fn malha(d1: DirecaoMalha, d2: DirecaoMalha) -> MalhaDeFace {
    MalhaDeFace {
        direcao_1: d1,
        direcao_2: Some(d2),
        externa_e_a_2: false,
        dobra_na_borda: false,
        dobra_na_abertura: false,
        perna_cm: None,
    }
}

fn conjuntos(peca: PecaArmada) -> Vec<ConjuntoBarras> {
    let vazia = ListaDeFerros::default();
    let mut registro = RegistroConjuntos::default();
    for c in peca.conjuntos {
        registro.inserir(&vazia, c.novo).expect("inserir");
    }
    conjuntos_da_lista(&registro.compor(&vazia, PI / 18.0).expect("compor"))
}

fn achar<'a>(cortes: &'a [CorteProposto], papel: &str) -> &'a CorteProposto {
    cortes
        .iter()
        .find(|c| c.papel == papel)
        .unwrap_or_else(|| panic!("sem «{papel}»"))
}

/// Faixa de cotas das barras que passam na seção e correm ao longo dela (não são furadas): uma por camada.
fn camadas_em_vista(cj: &[ConjuntoBarras], corte: &CorteProposto) -> BTreeSet<i64> {
    cortar(cj, &corte.plano.plano().expect("plano"))
        .iter()
        .flat_map(|c| &c.linhas)
        .filter(|l| {
            let (a, b) = (l.pontos[0], l.pontos[l.pontos.len() - 1]);
            (b[0] - a[0]).abs() > 0.3 && (b[1] - a[1]).abs() < 1e-6
        })
        .map(|l| (l.pontos[0][1] * 1000.0).round() as i64)
        .collect()
}

#[test]
fn elevacao_de_uma_face_corta_a_parede_em_toda_a_altura() {
    // Parede 40 -> 20 cm, 3 m de altura. O plano da elevação (y constante) tem de ficar dentro da parede
    // também no topo (|y| < 10 cm) e mostrar todos os conjuntos da parede.
    let face = |pe: Option<f64>| {
        Some(FaceDaParede {
            vertical: Bitola::D12_5,
            espacamento_vertical_cm: 15.0,
            horizontal: Bitola::D10,
            regra_horizontal: RegraDistribuicao::Espacamento(20.0),
            traspasse_horizontal_cm: None,
            pe_cm: pe,
        })
    };
    let parede = Parede {
        comprimento_cm: 600.0,
        altura_cm: 300.0,
        espessura_base_cm: 40.0,
        espessura_topo_cm: 20.0,
    };
    let sapata = Some(malha(
        direcao(Bitola::D12_5, 15.0),
        direcao(Bitola::D10, 20.0),
    ));
    for mais in [true, false] {
        let lado = |pe| {
            if mais {
                (face(pe), None)
            } else {
                (None, face(pe))
            }
        };
        let (face_mais, face_menos) = lado(Some(30.0));
        let muro = armar_muro(
            &Muro {
                parede,
                largura_sapata_cm: 200.0,
                espessura_sapata_cm: 40.0,
            },
            &PedidoMuro {
                aco: Aco::CA50,
                cobrimento_cm: 4.0,
                comprimento_minimo_cm: 30.0,
                emendas_alternadas: true,
                face_mais,
                face_menos,
                sapata_superior: sapata,
                sapata_inferior: sapata,
            },
            &ID,
        )
        .expect("muro");
        let (face_mais, face_menos) = lado(None);
        let so_parede = armar_parede(
            &parede,
            &PedidoParede {
                aco: Aco::CA50,
                cobrimento_cm: 3.0,
                comprimento_minimo_cm: 30.0,
                emendas_alternadas: true,
                face_mais,
                face_menos,
            },
            &ID,
            None,
        )
        .expect("parede");
        for (tipo, peca) in [(TipoDaPeca::Muro, muro), (TipoDaPeca::Parede, so_parede)] {
            let cj = conjuntos(peca);
            let cortes = cortes_da_peca(tipo, &cj).expect("cortes");
            assert_eq!(cortes.len(), 2, "{tipo:?} mais {mais}: {cortes:?}");
            let corte = achar(&cortes, "elevação");
            let PlanoProposto::Vertical { a, b, .. } = &corte.plano else {
                panic!("elevação é vertical");
            };
            assert!((a[1] - b[1]).abs() < 1e-9);
            assert!(
                a[1].abs() < 0.10,
                "{tipo:?} mais {mais}: plano em y = {}",
                a[1]
            );
            let vistos = cortar(&cj, &corte.plano.plano().expect("plano")).len();
            assert_eq!(vistos, cj.len(), "{tipo:?} mais {mais}");
        }
    }
}

#[test]
fn secao_da_sapata_mostra_as_duas_direcoes_da_malha_com_pilar_estreito() {
    // Pilar de 15 cm entre duas barras da malha c/15: a faixa do arranque não pega a barra paralela.
    let sapata = Sapata {
        largura_x_cm: 80.0,
        largura_y_cm: 120.0,
        altura_bloco_cm: 50.0,
        altura_pescoco_cm: 0.0,
        topo_x_cm: 80.0,
        topo_y_cm: 120.0,
    };
    let fileira = Some(BarrasDoPilar {
        bitola: Bitola::D12_5,
        n: 2,
    });
    let pedido = PedidoSapata {
        aco: Aco::CA50,
        cobrimento_cm: 5.0,
        malha: malha(direcao(Bitola::D12_5, 15.0), direcao(Bitola::D12_5, 15.0)),
        pilar: Some(PilarSobreASapata {
            largura_cm: 15.0,
            altura_cm: 60.0,
            centro_x_cm: 0.0,
            centro_y_cm: 0.0,
            angulo_rad: 0.0,
            cobrimento_cm: 3.0,
            estribo: Bitola::D6_3,
            aco_estribo: Aco::CA50,
            inferior: fileira,
            superior: fileira,
            pele: None,
            pe_cm: 30.0,
            espera_cm: 60.0,
            estribos: 2,
        }),
    };
    let cj = conjuntos(armar_sapata(&sapata, &pedido, &ID).expect("sapata"));
    let cortes = cortes_da_peca(TipoDaPeca::Sapata, &cj).expect("cortes");
    let vistos = cortar(&cj, &achar(&cortes, "seção").plano.plano().expect("plano"));
    assert_eq!(vistos.len(), cj.len(), "a seção mostra as duas direções");
}

#[test]
fn secao_da_laje_em_trapezio_mostra_a_barra_paralela_das_duas_faces() {
    // No trapézio cada barra tem um comprimento, e cada conjunto só tem uma barra. A seção mostra a barra
    // ao longo dela nas DUAS faces (duas camadas), não só na que ela mira.
    let face = |b, s| Some(malha(direcao(b, s), direcao(b, s)));
    let laje = Laje {
        contorno: [[0.0, 0.0], [600.0, 0.0], [500.0, 400.0], [0.0, 400.0]]
            .iter()
            .map(|p| Ponto2::novo(p[0], p[1]))
            .collect(),
        aberturas: Vec::new(),
        espessura_cm: 15.0,
    };
    let pedido = PedidoLaje {
        aco: Aco::CA50,
        cobrimento_cm: 3.0,
        angulo_rad: Some(0.0),
        comprimento_minimo_cm: 30.0,
        emendas_alternadas: true,
        face_do_contorno: face(Bitola::D10, 15.0),
        face_oposta: face(Bitola::D8, 20.0),
    };
    let plano = PlanoMalha {
        origem_m: [0.0; 3],
        u: [1.0, 0.0, 0.0],
        v: [0.0, 1.0, 0.0],
        fundo_segue_uxv: true,
    };
    let cj = conjuntos(armar_laje(&laje, &pedido, &plano).expect("laje"));
    let cortes = cortes_da_peca(TipoDaPeca::Laje, &cj).expect("cortes");
    assert_eq!(camadas_em_vista(&cj, achar(&cortes, "seção")).len(), 2);
}

#[test]
fn janela_cresce_ate_o_concreto_sem_mudar_o_plano() {
    let vertical = PlanoProposto::Vertical {
        a: [1.0, 5.0],
        b: [1.0, 7.0],
        profundidade: 0.1,
        cotas: [0.0, 1.0],
    };
    let pontos = [[0.0, 4.0, -1.0], [9.0, 6.0, 0.5], [f64::NAN, 99.0, 99.0]];
    let PlanoProposto::Vertical {
        a,
        b,
        profundidade,
        cotas,
    } = vertical.com_janela_em(&pontos)
    else {
        panic!("vertical continua vertical");
    };
    let perto = |x: f64, y: f64| assert!((x - y).abs() < 1e-9, "{x} != {y}");
    perto(a[0], 1.0);
    perto(a[1], 3.85);
    perto(b[0], 1.0);
    perto(b[1], 7.0);
    perto(profundidade, 0.1);
    perto(cotas[0], -1.15);
    perto(cotas[1], 1.0);
    let planta = PlanoProposto::Planta {
        z: 2.0,
        profundidade: 0.3,
        janela: [0.0, 1.0, 0.0, 1.0],
    };
    let PlanoProposto::Planta { z, janela, .. } = planta.com_janela_em(&pontos) else {
        panic!("planta continua planta");
    };
    perto(z, 2.0);
    for (x, y) in janela.iter().zip([-0.15, 9.15, 0.0, 6.15]) {
        perto(*x, y);
    }
    assert_eq!(vertical.com_janela_em(&[]), vertical);
}

#[test]
fn vista_complementar_invalida_e_erro_e_nao_corte() {
    // Coordenadas finitas, mas tão grandes que a profundidade da vista complementar estoura para infinito:
    // sai erro, e não um corte com plano inválido.
    let g = 1e300;
    let c = |pos: u32, a: [f64; 3], b: [f64; 3]| ConjuntoBarras {
        pos,
        diametro_m: 0.01,
        c_unt_cm: 1,
        espacamento_cm: None,
        barras: vec![vec![a, b]],
    };
    let conjuntos = [
        c(1, [0.0, g, 0.0], [g, -g, 0.0]),
        c(2, [f64::MAX, f64::MAX, 1.0], [-g, 1.0, g]),
    ];
    assert_eq!(
        cortes_da_peca(TipoDaPeca::Sapata, &conjuntos),
        Err(ErroCortesDaPeca::Corte(ErroCorte::PlanoInvalido))
    );
}

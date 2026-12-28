//! Testes da revisão da Parte 7D1 (Opus): matam os mutantes que a 1ª entrega deixava vivos. Passam com o
//! código da 1ª entrega e com as correções propostas.
//!
//! Arquivo de teste de integração: `expect`, `panic` e índice aqui são asserções.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use aco_catalogo::formato::{Receita, UsoDobra};
use aco_lista::conjunto::{ConjuntoModelado, RegistroConjuntos};
use aco_lista::corte::{ConjuntoBarras, cortar};
use aco_lista::cortes_da_peca::{CorteProposto, PlanoProposto, TipoDaPeca, cortes_da_peca};
use aco_lista::encosto::Distribuicao;
use aco_lista::{Aco, Bitola, ListaDeFerros};

type P = [f64; 3];

fn conj(pos: u32, barras: Vec<Vec<P>>) -> ConjuntoBarras {
    ConjuntoBarras {
        pos,
        diametro_m: 0.01,
        c_unt_cm: 100,
        espacamento_cm: None,
        barras,
    }
}

/// Barra reta de `a` a `b`.
fn reta(a: P, b: P) -> Vec<P> {
    vec![a, b]
}

/// Barra transversal a X, em `s`, de y = 0 a 0,4 m.
fn estribo(s: f64) -> Vec<P> {
    reta([s, 0.0, 0.0], [s, 0.4, 0.0])
}

fn achar<'a>(cortes: &'a [CorteProposto], papel: &str) -> &'a CorteProposto {
    cortes
        .iter()
        .find(|c| c.papel == papel)
        .unwrap_or_else(|| panic!("sem «{papel}» em {cortes:?}"))
}

fn posicoes(conjuntos: &[ConjuntoBarras], corte: &CorteProposto) -> Vec<u32> {
    cortar(conjuntos, &corte.plano.plano().expect("plano"))
        .iter()
        .map(|c| c.pos)
        .collect()
}

fn vertical(corte: &CorteProposto) -> ([f64; 2], [f64; 2], f64) {
    match &corte.plano {
        PlanoProposto::Vertical {
            a, b, profundidade, ..
        } => (*a, *b, *profundidade),
        PlanoProposto::Planta { .. } => panic!("esperava corte vertical"),
    }
}

fn cota(corte: &CorteProposto) -> f64 {
    match &corte.plano {
        PlanoProposto::Planta { z, .. } => *z,
        PlanoProposto::Vertical { .. } => panic!("esperava planta"),
    }
}

#[test]
fn zona_mais_curta_que_a_ponta_ainda_ganha_secao() {
    // Viga de 10 m: zonas de 40 cm nas pontas (N1 e N3), mais curtas que os 10% que a seção mira (a barra
    // mais perto do alvo é do N2). A seção da ponta mira o conjunto da ponta, não o mais perto.
    let conjuntos = [
        conj(9, vec![reta([0.0, 0.1, 0.0], [10.0, 0.1, 0.0])]),
        conj(1, vec![estribo(0.1), estribo(0.3)]),
        conj(
            2,
            (0..18)
                .map(|i| estribo(0.8 + 0.49 * f64::from(i)))
                .collect(),
        ),
        conj(3, vec![estribo(9.7), estribo(9.9)]),
    ];
    let cortes = cortes_da_peca(TipoDaPeca::Viga, &conjuntos).expect("viga");
    assert_eq!(posicoes(&conjuntos, achar(&cortes, "seção início")), [9, 1]);
    assert_eq!(posicoes(&conjuntos, achar(&cortes, "seção meio")), [9, 2]);
    assert_eq!(posicoes(&conjuntos, achar(&cortes, "seção fim")), [9, 3]);
}

#[test]
fn fatia_ignora_barra_antes_do_plano_e_prefere_a_mais_curta() {
    // Mira em s = 2 m (N1). O N2 tem barra 5 mm antes (atrás do plano) e a seguinte em 2,1 m: a
    // profundidade vai até 2,1 m. O N3 tem duas barras em 2 m, uma reta e uma que vai até 2,15 m: vale a
    // reta.
    let longa = conj(9, vec![reta([0.0, -1.0, 0.0], [4.0, -1.0, 0.0])]);
    let n1 = conj(1, vec![estribo(2.0)]);
    let n2 = conj(2, vec![estribo(1.0), estribo(1.995), estribo(2.1)]);
    let n3 = conj(
        3,
        vec![reta([2.0, 0.0, 0.0], [2.15, 0.4, 0.0]), estribo(2.0)],
    );
    let prof = |conjuntos: &[ConjuntoBarras]| {
        let cortes = cortes_da_peca(TipoDaPeca::Viga, conjuntos).expect("viga");
        let planos: Vec<f64> = cortes
            .iter()
            .skip(1)
            .map(vertical)
            .filter(|(a, _, _)| (a[0] - 1.99).abs() < 1e-9)
            .map(|(_, _, p)| p)
            .collect();
        assert_eq!(planos.len(), 1, "{cortes:?}");
        planos[0]
    };
    assert!((prof(&[longa.clone(), n1.clone(), n2]) - 0.12).abs() < 1e-9);
    assert!((prof(&[longa, n1, n3]) - 0.02).abs() < 1e-9);
}

#[test]
fn direcao_do_muro_sem_horizontal_acima_do_meio_usa_as_de_baixo() {
    let conjuntos = [
        conj(
            1,
            (0..5)
                .map(|i| {
                    reta(
                        [0.0, f64::from(i) * 0.5, 0.0],
                        [0.0, f64::from(i) * 0.5, 3.0],
                    )
                })
                .collect(),
        ),
        conj(2, vec![reta([0.0, 0.0, 0.2], [0.0, 2.0, 0.2])]),
    ];
    let cortes = cortes_da_peca(TipoDaPeca::Muro, &conjuntos).expect("muro");
    let (a, b, _) = vertical(achar(&cortes, "elevação"));
    assert!(
        (a[0] - b[0]).abs() < 1e-9 && b[1] - a[1] > 2.0,
        "{a:?} {b:?}"
    );
}

#[test]
fn direcao_compara_comprimentos_em_milimetros() {
    // 2,05 m em Y contra 2,00 m em X: a diferença de 5 cm decide, e a direção é Y.
    let conjuntos = [
        conj(1, vec![reta([0.0, 0.0, 0.0], [2.0, 0.0, 0.0])]),
        conj(2, vec![reta([0.0, 0.0, 0.1], [0.0, 2.05, 0.1])]),
    ];
    let cortes = cortes_da_peca(TipoDaPeca::Viga, &conjuntos).expect("viga");
    let (a, b, _) = vertical(&cortes[0]);
    assert!((a[0] - b[0]).abs() < 1e-9, "{a:?} {b:?}");
}

#[test]
fn planta_da_sapata_para_no_meio_do_vao_quando_a_camada_de_cima_esta_perto() {
    // Ø10: camadas em 0 e 16 mm. Ø/2 + 5 mm = 10 mm passaria do meio do vão (8 mm): vale o meio.
    let conjuntos = [
        conj(1, vec![reta([0.0, 0.0, 0.0], [1.0, 0.0, 0.0])]),
        conj(2, vec![reta([0.0, 0.0, 0.016], [0.0, 1.0, 0.016])]),
    ];
    let cortes = cortes_da_peca(TipoDaPeca::Sapata, &conjuntos).expect("sapata");
    assert!((cota(achar(&cortes, "planta")) - 0.008).abs() < 1e-9);
    // Só barra em pé: não há nível, e a planta sai acima de tudo.
    let so_em_pe = [conj(1, vec![reta([0.0, 0.0, 0.0], [0.0, 0.0, 1.0])])];
    let cortes = cortes_da_peca(TipoDaPeca::Sapata, &so_em_pe).expect("sapata");
    assert!((cota(achar(&cortes, "planta")) - 1.01).abs() < 1e-9);
}

#[test]
fn barra_inclinada_mais_de_1_por_cento_nao_define_camada() {
    // Duas malhas a 5% de inclinação, 15 cm uma da outra: sem nível, uma planta só. A 0,5%, duas.
    let malhas = |i: f64| {
        [0.0, 0.15].map(|z| {
            let barras = (0..4)
                .map(|k| {
                    let y = f64::from(k) * 0.2;
                    reta([0.0, y, z], [2.0, y, z + 2.0 * i])
                })
                .collect();
            conj(1, barras)
        })
    };
    let papeis = |i: f64| {
        cortes_da_peca(TipoDaPeca::Laje, &malhas(i))
            .expect("laje")
            .into_iter()
            .map(|c| c.papel)
            .collect::<Vec<_>>()
    };
    assert_eq!(papeis(0.05), ["planta", "seção"]);
    assert_eq!(
        papeis(0.005),
        ["planta inferior", "planta superior", "seção"]
    );
}

#[test]
fn conjunto_com_uma_barra_ruim_continua_na_conta() {
    let conjuntos = [conj(
        1,
        vec![
            reta([f64::NAN, 0.0, 0.0], [1.0, 0.0, 0.0]),
            reta([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
        ],
    )];
    let cortes = cortes_da_peca(TipoDaPeca::Viga, &conjuntos).expect("viga");
    assert_eq!(posicoes(&conjuntos, &cortes[0]), [1]);
}

#[test]
fn lista_com_mais_partes_que_o_registro_nao_devolve_a_posicao() {
    let modelado = |id: u32| ConjuntoModelado {
        id,
        pos: 1,
        aco: Aco::CA50,
        bitola: Bitola::D12_5,
        uso: UsoDobra::Barra,
        receita: Receita::reta(250.0),
        origem_m: [0.0, f64::from(id), 0.0],
        eixo_x: [1.0, 0.0, 0.0],
        eixo_y: [0.0, 1.0, 0.0],
        distribuicao: Distribuicao {
            inicio_cm: 0.0,
            passo_cm: 20.0,
            n: 2,
        },
        cobrimento_cm: 0.0,
    };
    let mut registro = RegistroConjuntos {
        conjuntos: vec![modelado(1), modelado(2), modelado(3)],
        maior_pos: 1,
        maior_id: 3,
    };
    let lista = ListaDeFerros {
        posicoes: Vec::new(),
        avisos: Vec::new(),
    };
    let completa = registro.compor(&lista, 0.1).expect("compor");
    assert_eq!(registro.indices_na_lista(&completa, |_| true), [0, 1, 2]);
    assert!(registro.remover(2));
    assert!(registro.indices_na_lista(&completa, |_| true).is_empty());
}

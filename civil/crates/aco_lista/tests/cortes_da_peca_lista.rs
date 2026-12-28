//! `RegistroConjuntos::indices_na_lista` (Parte 7D1): índices, em `conjuntos_da_lista(completa)`, dos
//! conjuntos modelados escolhidos. O oráculo é a comparação barra a barra entre `eixos_m` de cada
//! conjunto modelado e os conjuntos de `conjuntos_da_lista`.
//!
//! Arquivo de teste de integração: `expect` e índice aqui são asserções.
#![allow(clippy::expect_used, clippy::indexing_slicing)]

use std::f64::consts::PI;

use aco_catalogo::formato::{Receita, UsoDobra};
use aco_lista::conjunto::{ConjuntoModelado, RegistroConjuntos};
use aco_lista::corte::conjuntos_da_lista;
use aco_lista::encosto::Distribuicao;
use aco_lista::{Aco, Bitola, ListaDeFerros, PosicaoLista};

/// Passo do arco do eixo, em radianos (o do IFC de produção, 10°).
const PASSO: f64 = PI / 18.0;

/// Conjunto modelado de N `pos`, de `n` barras, deslocado em `y` (m) para não coincidir com os outros.
fn modelado(id: u32, pos: u32, n: u32, y: f64) -> ConjuntoModelado {
    ConjuntoModelado {
        id,
        pos,
        aco: Aco::CA50,
        bitola: Bitola::D12_5,
        uso: UsoDobra::Barra,
        receita: Receita::reta(250.0),
        origem_m: [650_000.0, 7_000_000.0 + y, 102.5],
        eixo_x: [1.0, 0.0, 0.0],
        eixo_y: [0.0, 1.0, 0.0],
        distribuicao: Distribuicao {
            inicio_cm: 0.0,
            passo_cm: 20.0,
            n,
        },
        cobrimento_cm: 0.0,
    }
}

/// Posição do IFC com `eixos` e a divisão `conjuntos`; sem eixo, é avulsa.
fn posicao(pos: u32, eixos: Vec<Vec<[f64; 3]>>, conjuntos: Vec<u32>) -> PosicaoLista {
    PosicaoLista {
        pos,
        aco: Aco::CA50,
        bitola: Bitola::D12_5,
        quantidade: u32::try_from(eixos.len()).expect("barras"),
        c_unt_cm: 250,
        formato: "00".to_owned(),
        parametros_cm: Vec::new(),
        avulsa: eixos.is_empty(),
        ajustada: false,
        quant_modelo: None,
        c_unt_modelo_cm: None,
        bitola_modelo: None,
        eixos,
        conjuntos,
    }
}

/// Eixo reto de 2,5 m, a `y` (m), para `k` barras com 0,1 m de passo em z.
fn eixos_retos(k: u32, y: f64) -> Vec<Vec<[f64; 3]>> {
    (0..k)
        .map(|i| {
            let z = 0.1 * f64::from(i);
            vec![[0.0, y, z], [2.5, y, z]]
        })
        .collect()
}

/// Oráculo: índices de `conjuntos_da_lista(completa)` cujo conjunto modelado escolhido tem as mesmas
/// barras (e o mesmo N) de `eixos_m`.
fn oraculo(
    registro: &RegistroConjuntos,
    completa: &ListaDeFerros,
    escolhe: impl Fn(u32) -> bool,
) -> Vec<usize> {
    let lista = conjuntos_da_lista(completa);
    let mut saida = Vec::new();
    for (i, cj) in lista.iter().enumerate() {
        let casa = registro.conjuntos.iter().any(|m| {
            escolhe(m.id)
                && m.pos == cj.pos
                && m.eixos_m(PASSO).expect("eixo do modelado") == cj.barras
        });
        if casa {
            saida.push(i);
        }
    }
    saida
}

#[test]
fn bate_com_a_comparacao_barra_a_barra() {
    // Lista do IFC: N1 com 2 barras e divisão [2] (um conjunto), e N2 avulsa sem eixo.
    let lista = ListaDeFerros {
        posicoes: vec![
            posicao(1, eixos_retos(2, 0.0), vec![2]),
            posicao(2, Vec::new(), Vec::new()),
        ],
        avisos: Vec::new(),
    };
    // Registro: 5 conjuntos em 3 N; N3 e N5 têm dois conjuntos cada (N repetido).
    let registro = RegistroConjuntos {
        conjuntos: vec![
            modelado(1, 3, 2, 1.0),
            modelado(2, 3, 3, 2.0),
            modelado(3, 5, 1, 3.0),
            modelado(4, 5, 2, 4.0),
            modelado(5, 7, 1, 5.0),
        ],
        maior_pos: 7,
        maior_id: 5,
    };
    let completa = registro.compor(&lista, PASSO).expect("compor");
    let total = conjuntos_da_lista(&completa).len();
    assert_eq!(total, 6, "1 da IFC + 2 do N3 + 2 do N5 + 1 do N7");

    // O mesmo registro com os conjuntos na ordem inversa dos ids: o resultado não muda.
    let mut invertido = registro.clone();
    invertido.conjuntos.reverse();
    assert_eq!(
        invertido.indices_na_lista(&completa, |_| true),
        vec![1, 2, 3, 4, 5]
    );
    assert_eq!(
        invertido.indices_na_lista(&completa, |id| id % 2 == 1),
        vec![1, 3, 5]
    );

    let todos = registro.indices_na_lista(&completa, |_| true);
    assert_eq!(todos, oraculo(&registro, &completa, |_| true));
    assert_eq!(todos, vec![1, 2, 3, 4, 5]);

    let impares = registro.indices_na_lista(&completa, |id| id % 2 == 1);
    assert_eq!(impares, oraculo(&registro, &completa, |id| id % 2 == 1));
    assert_eq!(impares, vec![1, 3, 5]);

    assert!(registro.indices_na_lista(&completa, |_| false).is_empty());
}

#[test]
fn posicao_com_partes_diferentes_nao_devolve_nada() {
    // Lista de outra origem: N3 tem uma parte só, mas o registro tem dois conjuntos nesse N.
    let registro = RegistroConjuntos {
        conjuntos: vec![
            modelado(1, 3, 2, 1.0),
            modelado(2, 3, 3, 2.0),
            modelado(3, 5, 1, 3.0),
        ],
        maior_pos: 5,
        maior_id: 3,
    };
    let eixos = |id: u32| {
        registro
            .conjuntos
            .iter()
            .find(|c| c.id == id)
            .expect("conjunto")
            .eixos_m(PASSO)
            .expect("eixo")
    };
    // N3: as 5 barras dos dois conjuntos juntas, numa parte só. N5: o eixo do próprio conjunto.
    let mut eixos_n3 = eixos(1);
    eixos_n3.extend(eixos(2));
    let manual = ListaDeFerros {
        posicoes: vec![posicao(3, eixos_n3, vec![5]), posicao(5, eixos(3), vec![1])],
        avisos: Vec::new(),
    };
    let achados = registro.indices_na_lista(&manual, |_| true);
    assert_eq!(achados, vec![1], "só o N5 casa: o N3 tem partes diferentes");
    assert_eq!(achados, oraculo(&registro, &manual, |_| true));
}

#[test]
fn saida_e_crescente_com_posicao_sem_eixo_no_meio() {
    let registro = RegistroConjuntos {
        conjuntos: vec![modelado(1, 9, 1, 1.0), modelado(2, 4, 2, 2.0)],
        maior_pos: 9,
        maior_id: 2,
    };
    let lista = ListaDeFerros {
        posicoes: vec![
            posicao(1, eixos_retos(1, 0.0), vec![1]),
            posicao(2, Vec::new(), Vec::new()),
            posicao(3, eixos_retos(2, 0.5), vec![1, 1]),
        ],
        avisos: Vec::new(),
    };
    let completa = registro.compor(&lista, PASSO).expect("compor");
    let achados = registro.indices_na_lista(&completa, |_| true);
    let mut ordenados = achados.clone();
    ordenados.sort_unstable();
    assert_eq!(achados, ordenados);
    assert_eq!(achados, oraculo(&registro, &completa, |_| true));
}

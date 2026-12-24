//! Pranchas e croquis no IFC real do SFQ (Parte 7A, gabarito do protótipo do diretor).
//!
//! O arquivo do cliente só entra pela variável `TR_GABARITO_SFQ_IFC`; nunca é copiado para o
//! repositório nem impresso. Sem a variável, o teste é pulado.
//!
//! Números: duas pranchas, a 1ª com os conjuntos 0, 3, 6… e a 2ª com 0, 2, 4…; sobra e totais
//! (barras exatas, metros com ±0,01). Croquis: a 1ª barra de cada posição com eixo; 66 `Ok` e 1
//! `NaoPlana` com as cotas 33, 179, 70, 76 e 266 cm, sem aviso; as posições sem formato conhecido por
//! `TipoDobra` têm cotas (10 com desenho).
//!
//! Arquivo de teste de integração: `expect` e índice aqui são asserções (as opções
//! `allow-*-in-tests` do clippy só cobrem `#[cfg(test)]`, não a pasta `tests/`).
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::print_stderr)]

use std::path::Path;

use aco_lista::croqui::{SemCroqui, croqui_da_posicao, croqui_do_eixo};
use aco_lista::prancha::{PedidoPrancha, distribuir_aco};
use aco_lista::{ListaDeFerros, TipoDobra};

/// Cotas (cm inteiros) da única barra não plana na 1ª barra de cada posição do SFQ.
const COTAS_NAO_PLANA: [u32; 5] = [33, 179, 70, 76, 266];

fn carregar_sfq() -> Option<ListaDeFerros> {
    let Ok(caminho_str) = std::env::var("TR_GABARITO_SFQ_IFC") else {
        eprintln!("SFQ: pulado (TR_GABARITO_SFQ_IFC não definida)");
        return None;
    };
    let caminho = Path::new(&caminho_str);
    if !caminho.exists() {
        eprintln!("SFQ: pulado (arquivo não existe)");
        return None;
    }
    Some(ListaDeFerros::ler_arquivo(caminho).expect("leitura do SFQ"))
}

#[test]
fn sfq_soma_das_pranchas_e_sobra() {
    let Some(lista) = carregar_sfq() else {
        return;
    };
    let m = aco_lista::corte::conjuntos_da_lista(&lista).len();
    assert_eq!(m, 511, "conjuntos do SFQ");
    let todos: Vec<usize> = (0..m).collect();
    let pedidos = vec![
        PedidoPrancha {
            nome: "P1".to_owned(),
            mostrados: todos.iter().copied().filter(|c| c % 3 == 0).collect(),
            contam: None,
            sem_barra: Vec::new(),
        },
        PedidoPrancha {
            nome: "P2".to_owned(),
            mostrados: todos.iter().copied().filter(|c| c % 2 == 0).collect(),
            contam: None,
            sem_barra: Vec::new(),
        },
    ];
    let r = distribuir_aco(&lista, &pedidos).expect("distribuição do SFQ");

    let barras = |l: &ListaDeFerros| -> u32 { l.posicoes.iter().map(|p| p.quantidade).sum() };
    let metros = |l: &ListaDeFerros| -> f64 {
        l.posicoes
            .iter()
            .map(|p| f64::from(p.quantidade) * f64::from(p.c_unt_cm) / 100.0)
            .sum()
    };
    let b1 = barras(&r.pranchas[0].lista);
    let b2 = barras(&r.pranchas[1].lista);
    let bs = barras(&r.sobra);
    assert_eq!(b1, 2422, "barras da prancha 1");
    assert_eq!(b2, 2862, "barras da prancha 2");
    assert_eq!(bs, 2410, "barras da sobra");
    assert_eq!(b1 + b2 + bs, 7694, "barras totais");
    assert_eq!(r.conjuntos_sem_prancha, 170, "conjuntos sem prancha");

    let total = metros(&r.pranchas[0].lista) + metros(&r.pranchas[1].lista) + metros(&r.sobra);
    assert!(
        (total - 31_659.34).abs() <= 0.01,
        "metros totais {total} (esperado 31 659,34)"
    );
}

#[test]
fn sfq_croquis_da_primeira_barra_de_cada_posicao() {
    let Some(lista) = carregar_sfq() else {
        return;
    };
    let com_eixo: Vec<_> = lista
        .posicoes
        .iter()
        .filter(|p| !p.eixos.is_empty())
        .collect();
    assert_eq!(com_eixo.len(), 67, "posições com eixo");

    let mut ok = 0;
    let mut nao_planas: Vec<(u32, Vec<u32>)> = Vec::new();
    for p in &com_eixo {
        let Some(primeira) = p.eixos.first() else {
            continue;
        };
        match croqui_do_eixo(primeira, p.bitola.diametro_cm()) {
            Ok(_) => ok += 1,
            Err(SemCroqui::NaoPlana { cotas_cm }) => nao_planas.push((p.pos, cotas_cm)),
            Err(outro) => panic!("N{}: {outro}", p.pos),
        }
        let r = croqui_da_posicao(p);
        assert!(r.avisos.is_empty(), "N{}: avisos {:?}", p.pos, r.avisos);
    }
    assert_eq!(ok, 66, "croquis Ok");
    assert_eq!(nao_planas.len(), 1, "posições não planas");
    assert_eq!(
        nao_planas.first().map(|(_, c)| c.clone()),
        Some(COTAS_NAO_PLANA.to_vec()),
        "cotas da não plana"
    );

    let mut sem_formato = 0;
    let mut com_desenho = 0;
    for p in &lista.posicoes {
        if TipoDobra::de_posicao(p).is_some() {
            continue;
        }
        sem_formato += 1;
        let r = croqui_da_posicao(p);
        match &r.croqui {
            Ok(_) => com_desenho += 1,
            Err(SemCroqui::NaoPlana { .. }) => {}
            Err(outro) => panic!("N{} sem formato: {outro}", p.pos),
        }
    }
    assert_eq!(
        sem_formato, 11,
        "posições sem formato conhecido por TipoDobra"
    );
    assert_eq!(com_desenho, 10, "posições sem formato com desenho");
}

//! Testes da revisão da Parte 7B (Opus) que FALHAM na entrega e passam com `correcao-1-segura.patch`: entrada
//! não finita e texto do erro.
//!
//! Arquivo de teste de integração: `expect` e índice aqui são asserções.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use aco_lista::croqui::croqui_do_eixo;
use aco_lista::folha::{
    CorteParaFolha, DetalheDoCorte, ErroFolha, FormatoFolha, OpcaoEscala, PedidoFolha,
    arranjar_folhas,
};

/// Normal não finita no croqui do detalhe: erro próprio, e não uma cota em posição não finita.
#[test]
fn detalhe_com_normal_nao_finita_e_invalido() {
    for v in [f64::NAN, f64::INFINITY] {
        let eixo = [[0.0, 0.5, 0.0], [0.0, 0.0, 0.0], [1.0, 0.0, 0.0]];
        let mut croqui = croqui_do_eixo(&eixo, 0.8).expect("croqui");
        croqui.lados[0].normal = [v, 0.0];
        let pedido = PedidoFolha {
            formato: FormatoFolha::A1,
            cortes: vec![CorteParaFolha {
                titulo: "A".to_owned(),
                opcoes: vec![OpcaoEscala {
                    denominador: 50.0,
                    caixa_m: [0.0, 0.0, 5.0, 3.0],
                }],
                detalhes: vec![DetalheDoCorte {
                    croqui,
                    diametro_cm: 0.8,
                    etiqueta: "N1".to_owned(),
                }],
            }],
            tabelas: Vec::new(),
            ocupado: Vec::new(),
        };
        let erro = ErroFolha::DetalheInvalido {
            corte: 0,
            detalhe: 0,
        };
        assert_eq!(arranjar_folhas(&pedido), Err(erro));
    }
}

/// O erro de tabela sem lugar tem nome próprio (`TabelaNaoCabe`), sem número interno de corte.
#[test]
fn erro_de_tabela_sem_lugar_e_legivel() {
    let e = ErroFolha::TabelaNaoCabe {
        largura_mm: 120.0,
        altura_mm: 600.0,
    };
    assert_eq!(e.to_string(), "tabela não cabe na folha (120.0 × 600.0 mm)");
}

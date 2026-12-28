//! Testes da 2ª revisão da Parte 7B (Opus): passam na entrega e matam os mutantes que sobreviveram.
//!
//! Arquivo de teste de integração: `expect`, índice e `panic` aqui são asserções.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use aco_lista::croqui::{Croqui, LadoCroqui};
use aco_lista::folha::{
    AreaOcupada, CorteParaFolha, DetalheDoCorte, Folha, FormatoFolha, OpcaoEscala, PedidoFolha,
    Tabela, arranjar_folhas, quadro_de_ferros, tabelas_da_prancha,
};
use aco_lista::prancha::{AcoDaPrancha, AcoDasPranchas, LinhaPrancha};
use aco_lista::{Aco, Bitola, ListaDeFerros, PosicaoLista};

fn arranja(
    formato: FormatoFolha,
    cortes: Vec<CorteParaFolha>,
    tabelas: Vec<Tabela>,
    ocupado: Vec<AreaOcupada>,
) -> Vec<Folha> {
    arranjar_folhas(&PedidoFolha {
        formato,
        cortes,
        tabelas,
        ocupado,
    })
    .expect("arranjo")
}

/// Corte com as escalas dadas (denominador, caixa em metros), sem detalhes, e o título.
fn corte(
    titulo: &str,
    escalas: &[(f64, [f64; 4])],
    detalhes: Vec<DetalheDoCorte>,
) -> CorteParaFolha {
    CorteParaFolha {
        titulo: titulo.to_string(),
        opcoes: escalas
            .iter()
            .map(|(d, c)| OpcaoEscala {
                denominador: *d,
                caixa_m: *c,
            })
            .collect(),
        detalhes,
    }
}

/// Quadro de ferros com `n` linhas de altura de uma linha (5 mm cada).
fn quadro(n: usize) -> Tabela {
    let linhas: Vec<[String; 6]> = (0..n)
        .map(|i| {
            [
                format!("N{}", i + 1),
                "12,5".to_string(),
                "10".to_string(),
                "120".to_string(),
                "1200".to_string(),
                String::new(),
            ]
        })
        .collect();
    quadro_de_ferros(&linhas)
}

/// Barra reta de `comp_cm` em cm, com cota inteira, como um detalhe de corte.
fn barra_reta(comp_cm: f64) -> Croqui {
    Croqui {
        pontos: vec![[0.0, 0.0], [comp_cm, 0.0]],
        lados: vec![LadoCroqui {
            inicio: [0.0, 0.0],
            fim: [comp_cm, 0.0],
            normal: [0.0, 1.0],
            cota_cm: comp_cm,
            cota_inteira: comp_cm.round() as u32,
            gancho: false,
            repetida: false,
        }],
        giros_rad: Vec::new(),
        raios_cm: Vec::new(),
        comprimento_cm: comp_cm,
    }
}

const CAIXA_35X8: [f64; 4] = [0.0, 0.0, 35.0, 8.0];

/// Prancha com uma posição de `c_unt_cm` (e, se houver, o comprimento do modelo).
fn posicao(pos: u32, quantidade: u32, c_unt_cm: u32, modelo: Option<u32>) -> PosicaoLista {
    PosicaoLista {
        pos,
        aco: Aco::CA50,
        bitola: Bitola::D12_5,
        quantidade,
        c_unt_cm,
        formato: "00".to_owned(),
        parametros_cm: vec![('A', c_unt_cm as i32)],
        avulsa: false,
        ajustada: modelo.is_some(),
        quant_modelo: None,
        c_unt_modelo_cm: modelo,
        bitola_modelo: None,
        eixos: Vec::new(),
        conjuntos: Vec::new(),
    }
}

fn prancha_com(posicoes: Vec<PosicaoLista>) -> (ListaDeFerros, AcoDasPranchas) {
    let linhas: Vec<LinhaPrancha> = posicoes
        .iter()
        .map(|p| LinhaPrancha {
            pos: p.pos,
            quantidade: p.quantidade,
            ver: Vec::new(),
            barras_sem_prancha: 0,
        })
        .collect();
    let completa = ListaDeFerros {
        posicoes: posicoes.clone(),
        avisos: Vec::new(),
    };
    let aco = AcoDasPranchas {
        pranchas: vec![AcoDaPrancha {
            nome: "ARM-01".to_string(),
            lista: ListaDeFerros {
                posicoes,
                avisos: Vec::new(),
            },
            linhas,
        }],
        sobra: ListaDeFerros::default(),
        conjuntos_sem_prancha: 0,
        avisos: Vec::new(),
    };
    (completa, aco)
}

fn textos_da(folhas: &[Folha]) -> Vec<String> {
    folhas
        .iter()
        .flat_map(|f| &f.tabelas)
        .flat_map(|t| t.textos.iter().map(|x| x.texto.clone()))
        .collect()
}

/// Escalas de cada folha, em ordem: `(corte, denominador, detalhes fora)`.
fn resumo_de(folhas: &[Folha]) -> Vec<Vec<(usize, u32, usize)>> {
    folhas
        .iter()
        .map(|f| {
            f.cortes
                .iter()
                .map(|c| (c.corte, c.denominador.round() as u32, c.detalhes_fora.len()))
                .collect()
        })
        .collect()
}

#[test]
fn juncao_nao_acontece_com_detalhe_de_fora_nem_com_corte_mais_largo_que_a_regiao() {
    // Regra de hoje (protótipo v2): a junção numa folha só exige todo corte inteiro na região estreita.
    let pequeno = || {
        corte(
            "",
            &[
                (20.0, [0.0, 0.0, 10.0, 6.0]),
                (25.0, [0.0, 0.0, 10.0, 6.0]),
                (50.0, [0.0, 0.0, 10.0, 6.0]),
            ],
            Vec::new(),
        )
    };
    // Barra de 50 m: não cabe em escala nenhuma.
    let impossivel = DetalheDoCorte {
        croqui: barra_reta(5000.0),
        diametro_cm: 1.0,
        etiqueta: "N1".to_owned(),
    };
    let caixa = [0.0, 0.0, 5.0, 3.0];
    let com_fora = corte("", &[(50.0, caixa)], vec![impossivel]);
    let folhas = arranja(
        FormatoFolha::A1,
        vec![com_fora, pequeno(), pequeno(), pequeno()],
        vec![quadro(3)],
        Vec::new(),
    );
    assert_eq!(
        resumo_de(&folhas),
        vec![
            vec![(0, 50, 1), (1, 20, 0)],
            vec![(2, 20, 0)],
            vec![(3, 20, 0)]
        ]
    );
    let largo = corte("", &[(50.0, CAIXA_35X8)], Vec::new());
    let folhas = arranja(
        FormatoFolha::A1,
        vec![largo, pequeno(), pequeno(), pequeno()],
        vec![quadro(3)],
        Vec::new(),
    );
    assert_eq!(
        resumo_de(&folhas),
        vec![
            vec![(0, 50, 0), (1, 20, 0)],
            vec![(2, 20, 0)],
            vec![(3, 20, 0)]
        ]
    );
}

#[test]
fn titulo_de_65_letras_fica_inteiro_o_de_66_e_cortado_e_espaco_em_volta_nao_conta() {
    let legenda = |t: &str| {
        let c = corte(t, &[(50.0, [0.0, 0.0, 5.0, 3.0])], Vec::new());
        arranja(FormatoFolha::A1, vec![c], Vec::new(), Vec::new())[0].cortes[0]
            .legenda
            .texto
            .clone()
    };
    let l65 = "Ç".repeat(65);
    assert_eq!(legenda(&l65), format!("{l65} ESC. 1:50"));
    assert_eq!(
        legenda(&"Ç".repeat(66)),
        format!("{}… ESC. 1:50", "Ç".repeat(64))
    );
    assert_eq!(legenda(&format!("   {l65}  ")), format!("{l65} ESC. 1:50"));
    assert_eq!(legenda("  CORTE A "), "CORTE A ESC. 1:50");
}

#[test]
fn seis_colunas_cabem_numa_a1_sem_corte() {
    // 6 × 120 + 5 × 5 = 745 mm em 806 mm: seis colunas, a primeira em x = 86.
    let folhas = arranja(FormatoFolha::A1, Vec::new(), vec![quadro(600)], Vec::new());
    assert_eq!(folhas.len(), 1, "uma folha");
    let x0: Vec<f64> = folhas[0].tabelas.iter().map(|t| t.caixa_mm[0]).collect();
    assert_eq!(x0, vec![86.0, 211.0, 336.0, 461.0, 586.0, 711.0]);
}

/// Eixo em zigue-zague de `n` trechos (m): plano (sem cota no desenho, com a lista) ou fora do plano (motivo).
fn eixo_quebrado(n: usize, plano: bool) -> Vec<[f64; 3]> {
    let mut p = [0.0f64; 3];
    let mut e = vec![p];
    for k in 0..n {
        let eixo = if plano { k % 2 } else { k % 3 };
        p[eixo] += 0.31 + 0.01 * (k as f64);
        e.push(p);
    }
    e
}

#[test]
fn aviso_de_texto_cortado_e_var_vao_na_posicao_certa_e_com_o_texto_inteiro() {
    // (posição, trechos, plana, comprimento do modelo, corta)
    let casos = [
        (11, 2, true, None, false),
        (22, 30, true, Some(600), true),
        (33, 9, true, Some(500), false),
        (44, 30, false, Some(400), true),
        (55, 3, false, None, false),
        (66, 34, true, None, true),
    ];
    let posicoes: Vec<PosicaoLista> = casos
        .iter()
        .map(|(n, trechos, plano, modelo, _)| {
            let mut p = posicao(*n, 2, 500, *modelo);
            p.eixos = vec![eixo_quebrado(*trechos, *plano)];
            p.conjuntos = vec![1];
            p
        })
        .collect();
    let (completa, aco) = prancha_com(posicoes);
    let t = tabelas_da_prancha(&completa, &aco, 0, 0.10).expect("prancha");
    let avisos = t.avisos.clone();
    let textos = textos_da(&arranja(
        FormatoFolha::A1,
        Vec::new(),
        t.tabelas,
        Vec::new(),
    ));
    for (n, trechos, _, modelo, corta) in casos {
        let var = modelo.is_some_and(|m| m != 500);
        let etiqueta = format!("N{n} Ø12.5 mm C=500 cm{}", if var { " (VAR.)" } else { "" });
        assert!(textos.contains(&etiqueta), "{etiqueta}: {textos:?}");
        let inicio = format!("N{n}: texto cortado na tabela de dobra; ");
        let dele: Vec<&String> = avisos.iter().filter(|a| a.starts_with(&inicio)).collect();
        assert_eq!(dele.len(), usize::from(corta), "N{n}: {avisos:?}");
        if let Some(a) = dele.first() {
            // Uma cota por trecho, todas no aviso, e nada de «…».
            assert_eq!(
                a.matches(", ").count() + 1,
                trechos + usize::from(a.contains("sem desenho")),
                "{a}"
            );
            assert!(!a.contains('…'), "{a}");
        }
    }
}

//! Testes das regras da revisão 2 da Parte 7B (folha da prancha): escolha de escala, colunas de tabela,
//! título cortado, texto cortado com aviso, «(VAR.)» e distribuição que procura nas folhas abertas.
//!
//! Os números de cortes e de folhas vêm do protótipo v2 (`prototipo/folha.py`), rodado para este fim.
//! A cota que não atravessa outro trecho tem testes na própria crate (`src/folha/testes.rs`).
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

/// Igualdade exata de floats (sem `==`): só admite a mesma medida.
fn exato(a: f64, b: f64) -> bool {
    (a - b).abs() < f64::MIN_POSITIVE
}

#[test]
fn titulo_de_120_letras_e_cortado_e_a_legenda_nao_desce_de_2_mm() {
    let titulo = "ABCDEFGHIJ".repeat(12);
    let folhas = arranja(
        FormatoFolha::A1,
        vec![corte(&titulo, &[(50.0, [0.0, 0.0, 5.0, 3.0])], Vec::new())],
        Vec::new(),
        Vec::new(),
    );
    let leg = &folhas[0].cortes[0].legenda;
    // Igual ao protótipo: 64 letras do título, «…» e «ESC. 1:50» (75 caracteres), legenda com 2,0 mm.
    assert_eq!(
        leg.texto,
        "ABCDEFGHIJABCDEFGHIJABCDEFGHIJABCDEFGHIJABCDEFGHIJABCDEFGHIJABCD… ESC. 1:50"
    );
    assert!(leg.altura_mm >= 2.0 - 1e-9, "altura {}", leg.altura_mm);
    assert!(
        (leg.altura_mm - 2.0).abs() < 1e-9,
        "altura {}",
        leg.altura_mm
    );
    assert!(leg.texto.ends_with("ESC. 1:50"));
}

#[test]
fn tres_cortes_de_35_por_8_so_em_1_50_com_quadro_vao_em_duas_folhas() {
    let cortes: Vec<CorteParaFolha> = (0..3)
        .map(|i| {
            corte(
                &format!("CORTE {}", i + 1),
                &[(50.0, CAIXA_35X8)],
                Vec::new(),
            )
        })
        .collect();
    let folhas = arranja(FormatoFolha::A1, cortes, vec![quadro(3)], Vec::new());
    // Protótipo v2: os três cortes na folha 0, em 1:50; o quadro na folha 1.
    assert_eq!(folhas.len(), 2, "folhas");
    assert_eq!(folhas[0].cortes.len(), 3);
    assert!(folhas[0].cortes.iter().all(|c| exato(c.denominador, 50.0)));
    assert!(folhas[0].tabelas.is_empty());
    assert_eq!(folhas[1].tabelas.len(), 1);
    assert!(folhas[1].cortes.is_empty());
}

#[test]
fn corte_de_35_por_8_com_quadro_sai_em_1_50_mesmo_com_escala_menor_que_cabe_ao_lado() {
    // 1:75 caberia ao lado do quadro; a regra escolhe 1:50 (escalas até 1:50 primeiro).
    let c = corte(
        "CORTE",
        &[(50.0, CAIXA_35X8), (75.0, CAIXA_35X8), (100.0, CAIXA_35X8)],
        Vec::new(),
    );
    let folhas = arranja(FormatoFolha::A1, vec![c], vec![quadro(3)], Vec::new());
    assert_eq!(folhas.len(), 2, "folhas");
    assert!(exato(folhas[0].cortes[0].denominador, 50.0));
}

#[test]
fn colunas_de_tabela_vao_da_esquerda_para_a_direita_e_encostam_na_margem_direita() {
    // 250 linhas: três colunas numa A1 (protótipo v2): x = 461, 586, 711, a última encostada em 831.
    let folhas = arranja(FormatoFolha::A1, Vec::new(), vec![quadro(250)], Vec::new());
    assert_eq!(folhas.len(), 1, "uma folha");
    let tabs = &folhas[0].tabelas;
    assert_eq!(tabs.len(), 3, "três colunas");
    let x0: Vec<f64> = tabs.iter().map(|t| t.caixa_mm[0]).collect();
    let x1: Vec<f64> = tabs.iter().map(|t| t.caixa_mm[2]).collect();
    assert_eq!(x0, vec![461.0, 586.0, 711.0]);
    assert_eq!(x1, vec![581.0, 706.0, 831.0]);
    for t in tabs {
        assert!(
            exato(t.caixa_mm[3], 584.0),
            "topo da coluna na margem de cima"
        );
    }
    // A primeira coluna começa a tabela; as outras são continuação.
    assert_eq!(tabs[0].textos[0].texto, "LISTA DE FERROS");
    assert_eq!(tabs[1].textos[0].texto, "LISTA DE FERROS (continuação)");
    assert_eq!(tabs[2].textos[0].texto, "LISTA DE FERROS (continuação)");
}

#[test]
fn i2_escolhe_a_escala_com_menos_detalhes_fora_e_nao_a_maior() {
    // A3, corte de 5 × 3 m, 20 barras de 4,80 m (Ø8). Protótipo: 1:100 com 4 de 20 fora.
    // Cada etiqueta deitada fica 1 mm mais alta, com a folga de 2 mm.
    let detalhes: Vec<DetalheDoCorte> = (0..20)
        .map(|k| DetalheDoCorte {
            croqui: barra_reta(480.0),
            diametro_cm: 0.8,
            etiqueta: format!("N{}", k + 1),
        })
        .collect();
    let c = corte(
        "",
        &[
            (20.0, [0.0, 0.0, 5.0, 3.0]),
            (25.0, [0.0, 0.0, 5.0, 3.0]),
            (50.0, [0.0, 0.0, 5.0, 3.0]),
            (75.0, [0.0, 0.0, 5.0, 3.0]),
            (100.0, [0.0, 0.0, 5.0, 3.0]),
        ],
        detalhes,
    );
    let folhas = arranja(FormatoFolha::A3, vec![c], Vec::new(), Vec::new());
    assert_eq!(folhas.len(), 1, "uma folha");
    let corte_na_folha = &folhas[0].cortes[0];
    assert!(exato(corte_na_folha.denominador, 100.0));
    assert_eq!(corte_na_folha.detalhes_fora.len(), 4, "fora");
    assert_eq!(corte_na_folha.detalhes.len(), 16, "no desenho");
}

#[test]
fn bloco_largo_procura_nas_folhas_ja_abertas_antes_de_abrir_outra() {
    // Corte de 35 × 8 m em 1:50 (704 mm) com uma área ocupada na folha 0, no canto de cima à esquerda.
    // Protótipo v2: fica na folha 0, em [25, 222,5, 729, 392], sem abrir a folha 1.
    let folhas = arranja(
        FormatoFolha::A1,
        vec![corte("", &[(50.0, CAIXA_35X8)], Vec::new())],
        Vec::new(),
        vec![AreaOcupada {
            folha: 0,
            caixa_mm: [25.0, 400.0, 200.0, 584.0],
        }],
    );
    assert_eq!(folhas.len(), 1, "uma folha");
    let b = folhas[0].cortes[0].bloco_mm;
    let esperado = [25.0, 222.5, 729.0, 392.0];
    for (x, y) in b.iter().zip(esperado.iter()) {
        assert!((x - y).abs() < 1e-6, "bloco {b:?}");
    }
}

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

#[test]
fn var_na_etiqueta_da_dobra_so_quando_o_comprimento_foi_ajustado() {
    // Modelo de 500 cm, ajustado para 510: a célula diz «(VAR.)».
    let (completa, aco) = prancha_com(vec![posicao(96, 3, 510, Some(500))]);
    let t = tabelas_da_prancha(&completa, &aco, 0, 0.10).expect("prancha");
    let folhas = arranja(FormatoFolha::A1, Vec::new(), t.tabelas, Vec::new());
    let textos = textos_da(&folhas);
    assert!(
        textos.iter().any(|x| x == "N96 Ø12.5 mm C=510 cm (VAR.)"),
        "etiqueta com VAR.: {textos:?}"
    );
    // Sem ajuste (modelo igual ao adotado): sem «(VAR.)».
    let (completa, aco) = prancha_com(vec![posicao(96, 3, 500, Some(500))]);
    let t = tabelas_da_prancha(&completa, &aco, 0, 0.10).expect("prancha");
    let folhas = arranja(FormatoFolha::A1, Vec::new(), t.tabelas, Vec::new());
    let textos = textos_da(&folhas);
    assert!(
        textos.iter().any(|x| x == "N96 Ø12.5 mm C=500 cm"),
        "etiqueta sem VAR.: {textos:?}"
    );
    assert!(!textos.iter().any(|x| x.contains("(VAR.)")), "{textos:?}");
}

#[test]
fn barra_nao_plana_com_motivo_longo_gera_aviso_de_texto_cortado() {
    // Eixo de 41 pontos fora do plano: sem desenho, e o motivo traz as 40 cotas, que não cabem em 4
    // linhas da célula. O aviso leva o nº da posição e o texto inteiro.
    let eixo: Vec<[f64; 3]> = (0..41)
        .map(|k| {
            [
                0.25 * f64::from(k),
                0.05 * f64::from(k % 2),
                0.05 * f64::from(k % 3),
            ]
        })
        .collect();
    let mut p = posicao(96, 1, 500, None);
    p.eixos = vec![eixo];
    p.conjuntos = vec![1];
    let (completa, aco) = prancha_com(vec![p]);
    let t = tabelas_da_prancha(&completa, &aco, 0, 0.10).expect("prancha");
    let aviso = t
        .avisos
        .iter()
        .find(|a| a.starts_with("N96: texto cortado na tabela de dobra; barra não plana"))
        .unwrap_or_else(|| panic!("aviso de corte: {:?}", t.avisos));
    assert!(
        aviso.contains("; barra não plana: sem desenho, cotas 26, 26, 28, 26, 26, 28,"),
        "{aviso}"
    );
    assert!(aviso.ends_with(" cm"), "{aviso}");
}

#[test]
fn barra_curta_sem_corte_nao_gera_aviso_de_texto_cortado() {
    // Um lado só, motivo curto: nenhum aviso de texto cortado.
    let eixo: Vec<[f64; 3]> = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]];
    let mut p = posicao(7, 1, 100, None);
    p.eixos = vec![eixo];
    p.conjuntos = vec![1];
    let (completa, aco) = prancha_com(vec![p]);
    let t = tabelas_da_prancha(&completa, &aco, 0, 0.10).expect("prancha");
    assert!(
        !t.avisos.iter().any(|a| a.contains("texto cortado")),
        "{:?}",
        t.avisos
    );
}

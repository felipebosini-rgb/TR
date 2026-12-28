//! Arquivo dourado dos avisos de detalhamento (normas, Parte 1): 4 057 casos (57 fixos e 4 000
//! sorteados) e a saída do oráculo `regras.py dourado` (`prototipo/regras.py`).
//!
//! `tests/dados/avisos_dourado.txt` é cópia sem edição de `prototipo/dourado.txt`. Cada linha é
//! `tipo|campos => SIGLA=valor/limite ...`: `P` pilar, `V` viga, `F` face de malha, `S` sapata. A
//! ordem dos campos é a dos argumentos do Python. Valor e limite são comparados com
//! `tol::igual_relativa_teste`; as siglas, em ordem alfabética, têm de ser iguais.
//!
//! Arquivo de teste de integração: `expect` e índice aqui são asserções.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::collections::BTreeMap;

use aco_lista::avisos::{
    Aviso, Barras, Camada, DadosArranque, DadosDaFace, DadosPilar, DadosSapata, DadosViga,
    DirecaoDaFace, avisos_da_face, avisos_da_sapata, avisos_da_viga, avisos_do_pilar,
};
use aco_lista::{Aco, Bitola};
use civil_base::tol;

const DOURADO: &str = include_str!("dados/avisos_dourado.txt");
const CASOS_ESPERADOS: usize = 4057;
const AVISOS_ESPERADOS: usize = 8322;

/// Contagem por sigla do arquivo (tabela de testes da Parte 1A).
const POR_SIGLA_ESPERADA: [(&str, usize); 24] = [
    ("ACO_BARRA_FINA", 574),
    ("ACO_FIO_GROSSO", 625),
    ("BRITA_COB", 712),
    ("COB_BARRA", 379),
    ("LAJ_BITOLA_MAX", 99),
    ("LAJ_PASSO_PRINCIPAL", 284),
    ("LAJ_PASSO_SECUNDARIA", 129),
    ("PIL_BITOLA_MAX", 55),
    ("PIL_BITOLA_MIN", 213),
    ("PIL_COB_SOLO", 444),
    ("PIL_ESP_MAX", 341),
    ("PIL_ESTRIBO_MIN", 75),
    ("PIL_ESTRIBO_PASSO", 738),
    ("PIL_FLAMBAGEM", 929),
    ("PIL_PAREDE", 44),
    ("PIL_TAXA_MAX", 78),
    ("PIL_TAXA_MIN", 410),
    ("SAP_GANCHO_CURTO", 287),
    ("SAP_SEM_GANCHO", 197),
    ("VAO_MIN", 584),
    ("VIG_ESTRIBO_MAX", 18),
    ("VIG_ESTRIBO_PASSO", 251),
    ("VIG_PELE_AREA", 587),
    ("VIG_PELE_PASSO", 269),
];

fn numero(texto: &str) -> f64 {
    texto.parse::<f64>().expect("número do dourado")
}

/// Quantidade escrita com ponto (`2.0`).
fn contagem(texto: &str) -> u32 {
    numero(texto) as u32
}

fn bitola(texto: &str) -> Bitola {
    Bitola::de_mm(numero(texto)).expect("bitola do dourado")
}

/// Aço escrito como `50.0` ou `60.0`: compara o texto, sem igualdade de float.
fn aco(texto: &str) -> Aco {
    if texto.starts_with("60") {
        Aco::CA60
    } else if texto.starts_with("50") {
        Aco::CA50
    } else {
        panic!("aço desconhecido no dourado: {texto}")
    }
}

fn booleano(texto: &str) -> bool {
    match texto {
        "1" => true,
        "0" => false,
        outro => panic!("booleano desconhecido no dourado: {outro}"),
    }
}

/// Lista com vírgula; `-` é lista vazia.
fn lista(texto: &str) -> Vec<f64> {
    if texto == "-" {
        Vec::new()
    } else {
        texto.split(',').map(numero).collect()
    }
}

/// `Ø,passo,linhas` ou `-`.
fn direcao(texto: &str) -> Option<DirecaoDaFace> {
    if texto == "-" {
        return None;
    }
    let p: Vec<&str> = texto.split(',').collect();
    Some(DirecaoDaFace {
        bitola: bitola(p[0]),
        passo_cm: numero(p[1]),
        linhas_com_barra: contagem(p[2]),
    })
}

fn pilar(c: &[&str]) -> DadosPilar {
    assert_eq!(c.len(), 14, "campos do pilar");
    DadosPilar {
        largura_cm: numero(c[0]),
        altura_cm: numero(c[1]),
        cobrimento_cm: numero(c[2]),
        aco: aco(c[3]),
        barra: bitola(c[4]),
        n: contagem(c[5]),
        inter: contagem(c[6]),
        aco_estribo: aco(c[7]),
        estribo: bitola(c[8]),
        posicoes_estribos_cm: lista(c[9]),
        espera_cm: numero(c[10]),
        emenda_no_pe: booleano(c[11]),
        brita_mm: numero(c[12]),
        sobre_sapata: booleano(c[13]),
    }
}

/// Viga: sempre com as três fileiras montadas; `n = 0` vale como ausente (é o que a regra prova).
fn viga(c: &[&str]) -> DadosViga {
    assert_eq!(c.len(), 14, "campos da viga");
    DadosViga {
        largura_cm: numero(c[0]),
        altura_cm: numero(c[1]),
        cobrimento_cm: numero(c[2]),
        aco: aco(c[3]),
        inferior: Some(Barras {
            bitola: bitola(c[4]),
            n: contagem(c[5]),
        }),
        superior: Some(Barras {
            bitola: bitola(c[6]),
            n: contagem(c[7]),
        }),
        pele: Some(Barras {
            bitola: bitola(c[8]),
            n: contagem(c[9]),
        }),
        aco_estribo: aco(c[10]),
        estribo: bitola(c[11]),
        posicoes_estribos_cm: lista(c[12]),
        brita_mm: numero(c[13]),
    }
}

/// Face: `h, c, aço, externa, interna`, e a principal (`ext`, `int` ou `-`; ausente = `-`).
fn face(c: &[&str]) -> DadosDaFace {
    assert!(c.len() == 5 || c.len() == 6, "campos da face");
    let principal = match c.get(5).copied() {
        Some("ext") => Some(Camada::Externa),
        Some("int") => Some(Camada::Interna),
        _ => None,
    };
    DadosDaFace {
        espessura_cm: numero(c[0]),
        cobrimento_cm: numero(c[1]),
        aco: aco(c[2]),
        externa: direcao(c[3]),
        interna: direcao(c[4]),
        principal,
    }
}

/// Sapata: `hb, c, aço, Ø1, Ø2, dobrada, arranque`; arranque `c,aço do estribo,Øt,Ø` ou `-`.
fn sapata(c: &[&str]) -> DadosSapata {
    assert_eq!(c.len(), 7, "campos da sapata");
    let arranque = if c[6] == "-" {
        None
    } else {
        let p: Vec<&str> = c[6].split(',').collect();
        Some(DadosArranque {
            cobrimento_cm: numero(p[0]),
            aco_estribo: aco(p[1]),
            estribo: bitola(p[2]),
            barra: bitola(p[3]),
        })
    };
    DadosSapata {
        altura_bloco_cm: numero(c[0]),
        cobrimento_cm: numero(c[1]),
        aco: aco(c[2]),
        direcao_1: bitola(c[3]),
        direcao_2: bitola(c[4]),
        dobrada: booleano(c[5]),
        arranque,
    }
}

/// Avisos esperados de uma linha: `SIGLA=valor/limite`, separados por espaço.
fn esperados(texto: &str) -> Vec<(String, f64, f64)> {
    texto
        .split_whitespace()
        .map(|par| {
            let (sigla, vl) = par.split_once('=').expect("SIGLA=valor/limite");
            let (valor, limite) = vl.split_once('/').expect("valor/limite");
            (sigla.to_string(), numero(valor), numero(limite))
        })
        .collect()
}

fn em_tupla(avisos: &[Aviso]) -> Vec<(String, f64, f64)> {
    avisos
        .iter()
        .map(|a| (a.codigo.sigla().to_string(), a.valor, a.limite))
        .collect()
}

#[test]
fn dourado_avisos_com_totais() {
    let mut casos = 0_usize;
    let mut total = 0_usize;
    let mut por_sigla: BTreeMap<String, usize> = BTreeMap::new();
    for (num, linha) in DOURADO.lines().enumerate() {
        if linha.starts_with('#') {
            continue;
        }
        let (entrada, saida) = linha.split_once("=>").expect("linha sem '=>'");
        let (tipo, campos) = entrada.trim().split_once('|').expect("tipo|campos");
        let campos: Vec<&str> = campos.split('|').collect();
        let avisos = match tipo {
            "P" => avisos_do_pilar(&pilar(&campos)),
            "V" => avisos_da_viga(&viga(&campos)),
            "F" => avisos_da_face(&face(&campos)),
            "S" => avisos_da_sapata(&sapata(&campos)),
            outro => panic!("tipo desconhecido: {outro}"),
        };
        let mut obtidos = em_tupla(&avisos);
        obtidos.sort_by(|x, y| x.0.cmp(&y.0));
        let mut previstos = esperados(saida);
        previstos.sort_by(|x, y| x.0.cmp(&y.0));

        let siglas_obtidas: Vec<&str> = obtidos.iter().map(|x| x.0.as_str()).collect();
        let siglas_previstas: Vec<&str> = previstos.iter().map(|x| x.0.as_str()).collect();
        assert_eq!(
            siglas_obtidas,
            siglas_previstas,
            "linha {}: {linha}",
            num + 1
        );
        for (o, p) in obtidos.iter().zip(previstos.iter()) {
            assert!(
                tol::igual_relativa_teste(o.1, p.1) && tol::igual_relativa_teste(o.2, p.2),
                "linha {}: {} obtido {}/{}, esperado {}/{}",
                num + 1,
                o.0,
                o.1,
                o.2,
                p.1,
                p.2
            );
            *por_sigla.entry(o.0.clone()).or_insert(0) += 1;
        }
        casos += 1;
        total += previstos.len();
    }
    assert_eq!(casos, CASOS_ESPERADOS, "casos do dourado");
    assert_eq!(total, AVISOS_ESPERADOS, "avisos do dourado");
    let obtida: Vec<(String, usize)> = por_sigla.into_iter().collect();
    let esperada: Vec<(String, usize)> = POR_SIGLA_ESPERADA
        .iter()
        .map(|(s, n)| (s.to_string(), *n))
        .collect();
    assert_eq!(obtida, esperada, "contagem por sigla");
}

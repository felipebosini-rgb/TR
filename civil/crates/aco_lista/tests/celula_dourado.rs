//! Arquivo dourado da célula da tabela de dobra (Parte 7B): 160 croquis sintéticos e a saída do
//! protótipo do diretor (`prototipo/folha.py`, `na_celula` com a célula de 54 × 20 mm).
//!
//! `tests/dados/celula_dourado.txt` é cópia sem edição de `prototipo/celula_dourado.txt`. Cada `celula`
//! traz o croqui (`croqui np nl`, `p x y`, `l a0 a1 b0 b1 n0 n1 cota cm gancho rep`, `g giro raio`),
//! depois `fora s` (1 = saiu sem cota), a polilinha (`P x y …`) e os textos (`T` TAB `x y h ang` TAB
//! ancora TAB texto; `C` centro, `E` esquerda).
//!
//! Tolerâncias: 1e-4 mm em pontos, pontos de texto e alturas; 1e-6 rad no ângulo do texto. Textos,
//! âncoras, quantidades e a ordem são exatos. Os totais (160 casos) são afirmados.
//!
//! Arquivo de teste de integração: `expect`, índice e `panic` aqui são asserções.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use aco_lista::croqui::{Croqui, LadoCroqui};
use aco_lista::folha::{AncoraTexto, croqui_na_celula};

const DOURADO: &str = include_str!("dados/celula_dourado.txt");
const CASOS_ESPERADOS: usize = 160;
const TOL_MM: f64 = 1e-4;
const TOL_RAD: f64 = 1e-6;

/// Texto esperado, como no arquivo.
#[derive(Debug)]
struct TextoEsperado {
    x: f64,
    y: f64,
    altura: f64,
    ang: f64,
    ancora: AncoraTexto,
    texto: String,
}

/// Um caso: croqui de entrada e a saída esperada.
#[derive(Debug)]
struct Caso {
    croqui: Croqui,
    sem: bool,
    pontos: Vec<[f64; 2]>,
    textos: Vec<TextoEsperado>,
}

fn numeros(s: &str) -> Vec<f64> {
    s.split_whitespace()
        .map(|t| t.parse::<f64>().expect("número do dourado"))
        .collect()
}

/// Lê os casos do arquivo, linha a linha.
fn ler_casos(texto: &str) -> Vec<Caso> {
    let linhas: Vec<&str> = texto.lines().collect();
    let mut i = 0usize;
    let mut casos = Vec::new();
    while i < linhas.len() {
        if linhas[i] != "celula" {
            i += 1;
            continue;
        }
        i += 1;
        let cab = numeros(linhas[i].trim_start_matches("croqui"));
        i += 1;
        let (np, nl) = (cab[0] as usize, cab[1] as usize);
        let mut pontos_croqui = Vec::new();
        for _ in 0..np {
            let v = numeros(linhas[i].trim_start_matches("p "));
            pontos_croqui.push([v[0], v[1]]);
            i += 1;
        }
        let mut lados = Vec::new();
        for _ in 0..nl {
            let v = numeros(linhas[i].trim_start_matches("l "));
            lados.push(LadoCroqui {
                inicio: [v[0], v[1]],
                fim: [v[2], v[3]],
                normal: [v[4], v[5]],
                cota_cm: v[6],
                cota_inteira: v[7] as u32,
                gancho: v[8] >= 0.5,
                repetida: v[9] >= 0.5,
            });
            i += 1;
        }
        let mut giros = Vec::new();
        let mut raios = Vec::new();
        for _ in 0..nl.saturating_sub(1) {
            let v = numeros(linhas[i].trim_start_matches("g "));
            giros.push(v[0]);
            raios.push(v[1]);
            i += 1;
        }
        let sem = numeros(linhas[i].trim_start_matches("fora "))[0] >= 0.5;
        i += 1;
        let pontos: Vec<[f64; 2]> = numeros(linhas[i].trim_start_matches("P "))
            .chunks(2)
            .map(|c| [c[0], c[1]])
            .collect();
        i += 1;
        let mut textos = Vec::new();
        while i < linhas.len() && linhas[i].starts_with("T\t") {
            let campos: Vec<&str> = linhas[i].split('\t').collect();
            let v = numeros(campos[1]);
            let ancora = match campos[2] {
                "C" => AncoraTexto::Centro,
                "E" => AncoraTexto::Esquerda,
                outra => panic!("âncora desconhecida no dourado: {outra}"),
            };
            textos.push(TextoEsperado {
                x: v[0],
                y: v[1],
                altura: v[2],
                ang: v[3],
                ancora,
                texto: campos[3].to_string(),
            });
            i += 1;
        }
        casos.push(Caso {
            croqui: Croqui {
                pontos: pontos_croqui,
                lados,
                giros_rad: giros,
                raios_cm: raios,
                comprimento_cm: 0.0,
            },
            sem,
            pontos,
            textos,
        });
    }
    casos
}

fn perto(a: f64, b: f64, tol: f64, caso: usize, onde: &str) {
    assert!(
        (a - b).abs() <= tol,
        "caso {caso}: {onde}: obtido {a}, esperado {b}"
    );
}

#[test]
fn dourado_das_160_celulas_bate_com_o_prototipo() {
    let casos = ler_casos(DOURADO);
    assert_eq!(casos.len(), CASOS_ESPERADOS, "casos lidos do dourado");
    for (i, caso) in casos.iter().enumerate() {
        let r = croqui_na_celula(&caso.croqui, 54.0, 20.0)
            .unwrap_or_else(|| panic!("caso {i}: sem desenho, o protótipo desenha"));
        assert_eq!(r.sem_cota, caso.sem, "caso {i}: sem_cota");
        assert_eq!(r.pontos.len(), caso.pontos.len(), "caso {i}: nº de pontos");
        for (k, (a, b)) in r.pontos.iter().zip(caso.pontos.iter()).enumerate() {
            perto(a[0], b[0], TOL_MM, i, &format!("ponto {k} x"));
            perto(a[1], b[1], TOL_MM, i, &format!("ponto {k} y"));
        }
        assert_eq!(r.textos.len(), caso.textos.len(), "caso {i}: nº de textos");
        for (k, (t, e)) in r.textos.iter().zip(caso.textos.iter()).enumerate() {
            assert_eq!(t.texto, e.texto, "caso {i}: texto {k}");
            assert_eq!(t.ancora, e.ancora, "caso {i}: âncora {k}");
            perto(t.ponto[0], e.x, TOL_MM, i, &format!("texto {k} x"));
            perto(t.ponto[1], e.y, TOL_MM, i, &format!("texto {k} y"));
            perto(
                t.altura_mm,
                e.altura,
                TOL_MM,
                i,
                &format!("texto {k} altura"),
            );
            perto(
                t.angulo_rad,
                e.ang,
                TOL_RAD,
                i,
                &format!("texto {k} ângulo"),
            );
        }
    }
}

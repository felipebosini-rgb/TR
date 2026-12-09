//! As funções `*_do_projeto` (projeto já lido em memória) dão o mesmo resultado que os comandos
//! que leem o `projeto.txt` do disco.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::fs;
use std::path::{Path, PathBuf};

use civil_cli::projeto::Projeto;
use civil_cli::{
    hidraulica, hidraulica_do_projeto, superficies, superficies_do_projeto, volumes,
    volumes_do_projeto,
};

/// `exemplos/projeto-exemplo.txt`, a partir da raiz da crate.
fn exemplo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("exemplos/projeto-exemplo.txt")
}

fn pasta_do_exemplo() -> PathBuf {
    exemplo().parent().unwrap().to_path_buf()
}

#[test]
fn volumes_em_memoria_igual_ao_do_arquivo() {
    let caminho = exemplo().to_string_lossy().into_owned();
    let texto = fs::read_to_string(exemplo()).unwrap();
    let projeto = Projeto::ler(&texto, &pasta_do_exemplo()).unwrap();
    let em_memoria = volumes_do_projeto(&projeto);
    assert_eq!(volumes(&caminho), em_memoria);
    assert!(
        em_memoria.as_ref().is_ok_and(|c| !c.csv.is_empty()),
        "{em_memoria:?}"
    );
}

#[test]
fn superficies_em_memoria_igual_ao_do_arquivo() {
    let caminho = exemplo().to_string_lossy().into_owned();
    let texto = fs::read_to_string(exemplo()).unwrap();
    let projeto = Projeto::ler(&texto, &pasta_do_exemplo()).unwrap();
    let em_memoria = superficies_do_projeto(&projeto);
    assert_eq!(superficies(&caminho), em_memoria);
    assert!(
        em_memoria.as_ref().is_ok_and(|c| !c.csv.is_empty()),
        "{em_memoria:?}"
    );
}

#[test]
fn hidraulica_em_memoria_igual_ao_do_arquivo() {
    let caminho = exemplo().to_string_lossy().into_owned();
    let texto = fs::read_to_string(exemplo()).unwrap();
    let projeto = Projeto::ler(&texto, &pasta_do_exemplo()).unwrap();
    let em_memoria = hidraulica_do_projeto(&projeto);
    assert_eq!(hidraulica(&caminho), em_memoria);
    assert!(
        em_memoria.as_ref().is_ok_and(|c| !c.csv.is_empty()),
        "{em_memoria:?}"
    );
}

#[test]
fn hidraulica_sem_vazao_dá_o_mesmo_erro_nos_dois_caminhos() {
    // O mesmo projeto sem `hidraulica.vazao`, gravado num arquivo temporário. Um milhar no
    // `estacas.fim` gera um aviso de leitura, que tem de chegar aos dois caminhos.
    let mut texto = fs::read_to_string(exemplo())
        .unwrap()
        .lines()
        .filter(|l| !l.trim_start().starts_with("hidraulica.vazao"))
        .collect::<Vec<_>>()
        .join("\n");
    texto.push_str("\nestacas.fim = 1.000");
    let arquivo = std::env::temp_dir().join(format!(
        "trsul-civil-4a-sem-vazao-{}.txt",
        std::process::id()
    ));
    fs::write(&arquivo, &texto).unwrap();
    let caminho = arquivo.to_string_lossy().into_owned();

    let do_arquivo = hidraulica(&caminho);
    let projeto = Projeto::ler(&texto, arquivo.parent().unwrap()).unwrap();
    let em_memoria = hidraulica_do_projeto(&projeto);
    let _ = fs::remove_file(&arquivo);

    assert_eq!(do_arquivo, em_memoria);
    let erro = em_memoria.unwrap_err();
    assert_eq!(erro.mensagem, "falta a chave `hidraulica.vazao`");
    assert_eq!(erro.avisos.len(), 1, "{:?}", erro.avisos);
    assert!(erro.avisos[0].contains("«1.000»"), "{:?}", erro.avisos);
}

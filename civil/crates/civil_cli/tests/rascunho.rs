//! Projeto incompleto (rascunho): `conferir_rascunho` aplica as regras do leitor sem exigir as
//! chaves obrigatórias (passo 4B, Parte A).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::path::Path;

use civil_cli::projeto::{Projeto, conferir_rascunho};

const EXEMPLO: &str = include_str!("../exemplos/projeto-exemplo.txt");

fn erro_de(texto: &str) -> (Option<usize>, String) {
    let e = conferir_rascunho(texto).unwrap_err();
    (e.linha, e.mensagem)
}

#[test]
fn vazio_e_so_comentarios_sao_ok() {
    assert_eq!(conferir_rascunho("").unwrap(), Vec::<String>::new());
    assert_eq!(
        conferir_rascunho("# so um comentario\n\n# outro\n").unwrap(),
        Vec::<String>::new()
    );
}

#[test]
fn so_o_terreno_e_o_landxml_sao_ok() {
    assert!(conferir_rascunho("landxml = /x.xml\nsuperficie.terreno = T\n").is_ok());
}

#[test]
fn so_as_secoes_sao_ok() {
    assert!(
        conferir_rascunho(
            "secao.largura_fundo = 6\nsecao.talude_solo = 1,5\nsecao.talude_aterro = 2\n"
        )
        .is_ok()
    );
}

#[test]
fn chave_desconhecida_e_erro_com_a_linha() {
    let (linha, msg) = erro_de("chave_errada = 1\n");
    assert_eq!(linha, Some(1));
    assert!(msg.contains("chave desconhecida"), "{msg}");
}

#[test]
fn numero_invalido_e_erro_com_a_linha() {
    let (linha, msg) = erro_de("secao.talude_solo = abc\n");
    assert_eq!(linha, Some(1));
    assert!(msg.contains("não é um número"), "{msg}");
}

#[test]
fn berma_sem_largura_e_erro() {
    let (_, msg) = erro_de("secao.berma_solo_altura = 4\n");
    assert!(msg.contains("precisa de altura e largura"), "{msg}");
}

#[test]
fn revestimento_sem_espessuras_e_erro() {
    let (_, msg) = erro_de("revestimento.altura = 3\n");
    assert!(
        msg.contains("falta a chave `revestimento.espessura_fundo`"),
        "{msg}"
    );
}

#[test]
fn exemplo_inteiro_devolve_os_mesmos_avisos_da_leitura() {
    let av = conferir_rascunho(EXEMPLO).unwrap();
    let esperado = Projeto::ler(EXEMPLO, Path::new(""))
        .expect("o exemplo é válido")
        .avisos;
    assert_eq!(av, esperado);
}

#[test]
fn numero_com_ponto_de_milhar_da_um_aviso() {
    let av = conferir_rascunho("secao.talude_solo = 1.000\n").unwrap();
    assert_eq!(av.len(), 1, "{av:?}");
}

#[test]
fn texto_sem_quebra_final_recebe_a_quebra_de_juncao() {
    assert!(conferir_rascunho("secao.largura_fundo = 6").is_ok());
}

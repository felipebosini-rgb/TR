//! `corredor_do_projeto` (para o plugin) dá as mesmas seções e os mesmos avisos que o CSV de
//! `volumes_do_projeto` mostra: a conta é uma só, então as áreas e os avisos têm de bater.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::fs;
use std::path::{Path, PathBuf};

use civil_cli::formato::fixo;
use civil_cli::projeto::Projeto;
use civil_cli::{corredor_do_projeto, volumes_do_projeto};
use civil_volume::AvisoVolume;

/// `exemplos/projeto-exemplo.txt`, a partir da raiz da crate.
fn exemplo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("exemplos/projeto-exemplo.txt")
}

fn projeto_do_exemplo() -> Projeto {
    let texto = fs::read_to_string(exemplo()).unwrap();
    let pasta = exemplo().parent().unwrap().to_path_buf();
    Projeto::ler(&texto, &pasta).unwrap()
}

/// Linhas de dados do CSV de `volumes_do_projeto`: sem cabeçalho e sem `TOTAL`.
fn linhas_de_dados(csv: &str) -> Vec<Vec<String>> {
    csv.lines()
        .skip(1)
        .filter(|l| !l.starts_with("TOTAL;"))
        .map(|l| l.split(';').map(str::to_owned).collect())
        .collect()
}

/// Texto de um aviso da semissoma (os três tipos de `AvisoVolume`).
fn e_aviso_de_volume(texto: &str) -> bool {
    texto == AvisoVolume::UmaEstacaSo.to_string()
        || texto == AvisoVolume::SemRevestimento.to_string()
        || (texto.starts_with("estaca ")
            && texto.contains(": distância até a estaca ")
            && texto.ends_with("pode faltar estaca"))
}

#[test]
fn numero_de_secoes_e_o_das_linhas_do_csv() {
    let projeto = projeto_do_exemplo();
    let csv = volumes_do_projeto(&projeto).unwrap().csv;
    let linhas = linhas_de_dados(&csv);
    let corredor = corredor_do_projeto(&projeto).unwrap();
    assert!(!linhas.is_empty());
    assert_eq!(corredor.corredor.secoes().len(), linhas.len());
}

#[test]
fn areas_de_cada_secao_sao_as_colunas_do_csv() {
    let projeto = projeto_do_exemplo();
    let csv = volumes_do_projeto(&projeto).unwrap().csv;
    let linhas = linhas_de_dados(&csv);
    let corredor = corredor_do_projeto(&projeto).unwrap();
    for (secao, linha) in corredor.corredor.secoes().iter().zip(linhas.iter()) {
        let areas = secao.secao.areas();
        assert_eq!(fixo(areas.corte_solo, 3), linha[3], "solo, {}", linha[0]);
        assert_eq!(fixo(areas.corte_rocha, 3), linha[4], "rocha, {}", linha[0]);
        assert_eq!(fixo(areas.aterro, 3), linha[5], "aterro, {}", linha[0]);
        assert_eq!(
            fixo(areas.revestimento, 3),
            linha[6],
            "revestimento, {}",
            linha[0]
        );
    }
}

#[test]
fn avisos_do_corredor_sao_o_inicio_dos_avisos_do_volume() {
    let projeto = projeto_do_exemplo();
    let corpo = volumes_do_projeto(&projeto).unwrap();
    let corredor = corredor_do_projeto(&projeto).unwrap();
    assert!(
        corpo.avisos.starts_with(&corredor.avisos),
        "{:?}\n{:?}",
        corpo.avisos,
        corredor.avisos
    );
    for extra in &corpo.avisos[corredor.avisos.len()..] {
        assert!(
            e_aviso_de_volume(extra),
            "aviso do volume inesperado: {extra}"
        );
    }
}

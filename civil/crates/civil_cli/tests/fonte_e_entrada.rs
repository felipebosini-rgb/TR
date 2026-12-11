//! Testes da Parte A (Parte 2): `Entrada` pronta e chave `fonte = landxml | desenho`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::fs;
use std::path::{Path, PathBuf};

use civil_cli::projeto::{Fonte, Projeto};
use civil_cli::{
    Carimbo, barragem_do_projeto, barragem_do_projeto_com, corredor_barragem_do_projeto,
    corredor_barragem_do_projeto_com, corredor_do_projeto, corredor_do_projeto_com,
    corredor_ensecadeira_do_projeto, corredor_ensecadeira_do_projeto_com, ensecadeira_do_projeto,
    ensecadeira_do_projeto_com, entrada_do_landxml, entrada_obra_do_landxml, executar,
    exportar_do_projeto, exportar_do_projeto_com, hidraulica_do_projeto, hidraulica_do_projeto_com,
    superficies_do_projeto, superficies_do_projeto_com, terreno_final_do_projeto,
    terreno_final_do_projeto_com, volumes_do_projeto, volumes_do_projeto_com,
};

fn sintetico() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/dados/sintetico.txt")
}

fn ler_sintetico() -> Projeto {
    let caminho = sintetico();
    let texto = fs::read_to_string(&caminho).unwrap();
    Projeto::ler(&texto, caminho.parent().unwrap()).unwrap()
}

#[test]
fn a1_volumes_com_entrada_igual_byte_a_byte() {
    let projeto = ler_sintetico();
    let entrada = entrada_do_landxml(&projeto).unwrap();
    let antigo = volumes_do_projeto(&projeto).unwrap();
    let novo = volumes_do_projeto_com(&projeto, &entrada).unwrap();
    assert_eq!(antigo, novo);
}

#[test]
fn a2_superficies_hidraulica_exportar_corredor_com_entrada_iguais() {
    let projeto = ler_sintetico();
    let entrada = entrada_do_landxml(&projeto).unwrap();

    assert_eq!(
        superficies_do_projeto(&projeto),
        superficies_do_projeto_com(&projeto, &entrada)
    );
    assert_eq!(
        hidraulica_do_projeto(&projeto),
        hidraulica_do_projeto_com(&projeto, &entrada)
    );

    let carimbo = Carimbo {
        data: "2026-12-10".to_owned(),
        hora: "12:00:00".to_owned(),
    };
    let exp_antigo = exportar_do_projeto(&projeto, "Canal", carimbo.clone()).unwrap();
    let exp_novo = exportar_do_projeto_com(&projeto, &entrada, "Canal", carimbo).unwrap();
    assert_eq!(exp_antigo.landxml, exp_novo.landxml);
    assert_eq!(exp_antigo.avisos, exp_novo.avisos);

    let tf_antigo = terreno_final_do_projeto(&projeto).unwrap();
    let tf_novo = terreno_final_do_projeto_com(&projeto, &entrada).unwrap();
    assert_eq!(tf_antigo.corredor.avisos, tf_novo.corredor.avisos);

    let cor_antigo = corredor_do_projeto(&projeto).unwrap();
    let cor_novo = corredor_do_projeto_com(&projeto, &entrada).unwrap();
    assert_eq!(cor_antigo.avisos, cor_novo.avisos);
    assert_eq!(
        cor_antigo.corredor.secoes().len(),
        cor_novo.corredor.secoes().len()
    );
}

#[test]
fn a3_fonte_desenho_sem_landxml_le_sem_erro_e_binario_recusa() {
    let texto = "\
fonte = desenho
superficie.terreno = TOPOGRAFIA
secao.largura_fundo = 4
secao.talude_solo = 1
secao.talude_aterro = 1,5
";
    let projeto = Projeto::ler(texto, Path::new("")).unwrap();
    assert_eq!(projeto.fonte, Fonte::Desenho);
    assert!(projeto.avisos.is_empty(), "{:?}", projeto.avisos);

    let dir = std::env::temp_dir().join(format!("trsul-a3-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let arq = dir.join("proj.txt");
    fs::write(&arq, texto).unwrap();
    let saida = executar(&["volumes".to_owned(), arq.display().to_string()]);
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(saida.codigo, 1);
    assert!(
        saida
            .stderr
            .contains("este projeto lê do desenho; rode no CAD"),
        "{}",
        saida.stderr
    );
}

#[test]
fn a3_fonte_desenho_com_landxml_avisa_ignorado() {
    let texto = "\
fonte = desenho
landxml = algo.xml
superficie.terreno = TOPOGRAFIA
secao.largura_fundo = 4
secao.talude_solo = 1
secao.talude_aterro = 1,5
";
    let projeto = Projeto::ler(texto, Path::new("")).unwrap();
    assert_eq!(projeto.fonte, Fonte::Desenho);
    assert_eq!(
        projeto.avisos,
        vec!["landxml ignorado porque fonte = desenho".to_owned()]
    );
}

#[test]
fn a4_fonte_invalida_da_erro_com_linha() {
    let texto = "\
# comentário
fonte = outro
superficie.terreno = TOPOGRAFIA
secao.largura_fundo = 4
secao.talude_solo = 1
secao.talude_aterro = 1,5
";
    let erro = Projeto::ler(texto, Path::new("")).unwrap_err();
    assert_eq!(erro.linha, Some(2));
    assert!(erro.mensagem.contains("fonte"), "{}", erro.mensagem);
}

#[test]
fn a5_ensecadeira_e_barragem_com_entrada_obra_e_crista_fixa_sem_perfil() {
    let xml = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/dados/prisma.xml");
    let texto = format!(
        "\
landxml = {}
superficie.terreno = TOPOGRAFIA
estacas.intervalo = 50
ensecadeira.m1.nome = Montante
ensecadeira.m1.cota_crista = 15
ensecadeira.m1.largura_crista = 6
ensecadeira.m1.talude_montante = 2
ensecadeira.m1.talude_jusante = 1,5
ensecadeira.m1.material_casca = enrocamento
barragem.b1.nome = Barragem Principal
barragem.b1.cota_crista = 15
barragem.b1.largura_crista = 6
barragem.b1.talude_montante = 2
barragem.b1.talude_jusante = 1,5
barragem.b1.material_casca = enrocamento
",
        xml.display()
    );
    let proj_xml = Projeto::ler(&texto, Path::new("")).unwrap();
    let entrada = entrada_obra_do_landxml(&proj_xml, None, None).unwrap();
    assert!(entrada.perfil.is_none());

    let ens_xml = ensecadeira_do_projeto(&proj_xml, Some("Montante")).unwrap();
    let cor_ens_xml = corredor_ensecadeira_do_projeto(&proj_xml, Some("Montante")).unwrap();
    let bar_xml = barragem_do_projeto(&proj_xml, Some("Barragem Principal")).unwrap();
    let cor_bar_xml = corredor_barragem_do_projeto(&proj_xml, Some("Barragem Principal")).unwrap();

    // Com `fonte = desenho` (landxml vazio), funções sem `_com` recusam com mensagem clara,
    // enquanto funções `*_com` funcionam perfeitamente sem exigir perfil de canal.
    let texto_desenho = texto.replace(
        &format!("landxml = {}\n", xml.display()),
        "fonte = desenho\n",
    );
    let proj_desenho = Projeto::ler(&texto_desenho, Path::new("")).unwrap();
    assert_eq!(proj_desenho.fonte, Fonte::Desenho);

    let err_ens = ensecadeira_do_projeto(&proj_desenho, Some("Montante")).unwrap_err();
    assert!(
        err_ens
            .mensagem
            .contains("este projeto lê do desenho; rode no CAD"),
        "{}",
        err_ens.mensagem
    );
    let err_bar = barragem_do_projeto(&proj_desenho, Some("Barragem Principal")).unwrap_err();
    assert!(
        err_bar
            .mensagem
            .contains("este projeto lê do desenho; rode no CAD"),
        "{}",
        err_bar.mensagem
    );

    let ens_com = ensecadeira_do_projeto_com(&proj_desenho, Some("Montante"), &entrada).unwrap();
    let cor_ens_com =
        corredor_ensecadeira_do_projeto_com(&proj_desenho, Some("Montante"), &entrada).unwrap();
    assert_eq!(ens_xml, ens_com);
    assert_eq!(
        cor_ens_xml.corredor.secoes().len(),
        cor_ens_com.corredor.secoes().len()
    );

    let bar_com =
        barragem_do_projeto_com(&proj_desenho, Some("Barragem Principal"), &entrada).unwrap();
    let cor_bar_com =
        corredor_barragem_do_projeto_com(&proj_desenho, Some("Barragem Principal"), &entrada)
            .unwrap();
    assert_eq!(bar_xml, bar_com);
    assert_eq!(
        cor_bar_xml.corredor.secoes().len(),
        cor_bar_com.corredor.secoes().len()
    );
}

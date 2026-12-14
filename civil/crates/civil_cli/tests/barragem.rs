//! Testes do comando `barragem` e leitura de `barragem.<id>.*` em `civil_cli`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

mod comum;

use std::fs;
use std::path::Path;

use civil_cli::executar;
use civil_cli::projeto::Projeto;
use comum::{ponto_xml, xml_arquivo, xml_superficie};

fn xml_terreno_plano(z: f64) -> String {
    let xs = [-250.0, 250.0];
    let ys = [-30.0, 130.0];
    let terreno = xml_superficie("Terreno", &xs, &ys, |_, _| z);
    let eixo = format!(
        "<Alignment name=\"EixoBarragem\" length=\"100\" staStart=\"0\"><CoordGeom>\n\
         <Line length=\"100\"><Start>{}</Start><End>{}</End></Line>\n\
         </CoordGeom></Alignment>\n",
        ponto_xml(0.0, 0.0),
        ponto_xml(0.0, 100.0)
    );
    xml_arquivo(&[terreno], &[eixo])
}

#[test]
fn cli_barragem_berma_3m_cota_5_produz_25000_m3_em_100m() {
    let dir = std::env::temp_dir().join(format!("civil_cli_barragem_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let xml_path = dir.join("terreno.xml");
    fs::write(&xml_path, xml_terreno_plano(0.0)).unwrap();

    let proj_path = dir.join("projeto.txt");
    let proj_txt = "\
landxml = terreno.xml
superficie.terreno = Terreno
eixo = EixoBarragem
estacas.intervalo = 20

barragem.principal.nome = Barragem Principal
barragem.principal.cota_crista = 10
barragem.principal.largura_crista = 6
barragem.principal.talude_montante = 2
barragem.principal.talude_jusante = 1.5
barragem.principal.material_casca = enrocamento
barragem.principal.berma.1 = lado=jusante; cota=5; largura=3
barragem.principal.tapete.x_inicio = 0
barragem.principal.tapete.x_fim = 12
barragem.principal.tapete.espessura = 0.5
barragem.principal.tapete.material = areia_tapete
barragem.principal.zona_polilinha.1 = nome=filtro; material=areia_filtro; pontos=1.5:0.5 | 1.5:9.5 | 3.0:9.5 | 3.0:0.5
barragem.principal.protecao.1 = lado=montante; espessura=0.6; cota_minima=2; material=rip_rap
barragem.principal.na_max = 9.0
barragem.principal.borda_livre_min = 1.5
";
    fs::write(&proj_path, proj_txt).unwrap();

    let proj = Projeto::ler(proj_txt, &dir).unwrap();
    assert_eq!(proj.barragens.len(), 1);
    assert_eq!(proj.barragens[0].bermas.len(), 1);
    assert_eq!(proj.barragens[0].protecoes.len(), 1);
    assert_eq!(proj.barragens[0].zonas_polilinha.len(), 1);
    assert!(proj.barragens[0].tapete.is_some());

    let args = vec![
        "barragem".to_string(),
        proj_path.to_string_lossy().into_owned(),
    ];
    let saida = executar(&args);
    assert_eq!(saida.codigo, 0, "stderr: {}", saida.stderr);
    assert!(
        saida.stderr.contains("borda livre"),
        "esperava aviso de borda livre no stderr, obtive: {}",
        saida.stderr
    );
    assert!(saida.stdout.contains("area_aterro_total_m2"));
    assert!(saida.stdout.contains("TOTAL;;Semissoma;"));
    assert!(saida.stdout.contains(";25000,000;25000,000\n"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn erro_quando_barragem_ausente_ou_fora_de_ordem() {
    let err = Projeto::ler(
        "landxml = t.xml\nsuperficie.terreno = T\nbarragem.b1.berma.2 = lado=jusante; cota=5; largura=3\n",
        Path::new("."),
    )
    .unwrap_err();
    assert!(err.mensagem.contains("fora de ordem"), "{}", err);
}

/// Texto de projeto com uma barragem fixa; `extra` entra no fim (superfícies próprias etc.).
fn texto_barragem(extra: &str) -> String {
    format!(
        "landxml = terreno.xml\nsuperficie.terreno = Terreno\neixo = EixoBarragem\n\
         estacas.intervalo = 20\nbarragem.principal.nome = Barragem Principal\n\
         barragem.principal.cota_crista = 10\nbarragem.principal.largura_crista = 6\n\
         barragem.principal.talude_montante = 2\nbarragem.principal.talude_jusante = 1.5\n\
         barragem.principal.material_casca = enrocamento\n{extra}"
    )
}

fn dir_de_teste(nome: &str) -> std::path::PathBuf {
    let dir =
        std::env::temp_dir().join(format!("civil_cli_barragem_{nome}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("terreno.xml"), xml_terreno_plano(0.0)).unwrap();
    dir
}

#[test]
fn barragem_usa_terreno_proprio_no_calculo() {
    let dir = dir_de_teste("terreno_proprio");
    let proj = Projeto::ler(
        &texto_barragem("barragem.principal.terreno = NAO_EXISTE\n"),
        &dir,
    )
    .unwrap();
    let erro = civil_cli::corredor_barragem_do_projeto(&proj, None).unwrap_err();
    assert!(erro.mensagem.contains("NAO_EXISTE"), "{}", erro.mensagem);
    assert!(
        erro.mensagem.contains("`barragem.principal.terreno`"),
        "{}",
        erro.mensagem
    );
    assert!(
        !erro.mensagem.contains("superficie.terreno"),
        "{}",
        erro.mensagem
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn barragem_usa_rocha_propria_no_calculo() {
    let dir = dir_de_teste("rocha_propria");
    let proj = Projeto::ler(
        &texto_barragem("barragem.principal.rocha = NAO_EXISTE_R\n"),
        &dir,
    )
    .unwrap();
    let erro = civil_cli::corredor_barragem_do_projeto(&proj, None).unwrap_err();
    assert!(erro.mensagem.contains("NAO_EXISTE_R"), "{}", erro.mensagem);
    assert!(
        erro.mensagem.contains("`barragem.principal.rocha`"),
        "{}",
        erro.mensagem
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn projeto_da_barragem_troca_so_as_superficies_proprias() {
    let dir = dir_de_teste("projeto_da_barragem");

    let sem = Projeto::ler(&texto_barragem(""), &dir).unwrap();
    let p = civil_cli::projeto_da_barragem(&sem, &sem.barragens[0]);
    assert_eq!(p.superficie_terreno, "Terreno");
    assert_eq!(p.superficie_rocha, None);

    let com = Projeto::ler(
        &texto_barragem("barragem.principal.terreno = OUTRO\nbarragem.principal.rocha = ROCHA2\n"),
        &dir,
    )
    .unwrap();
    let p = civil_cli::projeto_da_barragem(&com, &com.barragens[0]);
    assert_eq!(p.superficie_terreno, "OUTRO");
    assert_eq!(p.superficie_rocha.as_deref(), Some("ROCHA2"));

    let so_rocha = Projeto::ler(
        &texto_barragem("superficie.rocha = Rocha\nbarragem.principal.rocha = ROCHA2\n"),
        &dir,
    )
    .unwrap();
    let p = civil_cli::projeto_da_barragem(&so_rocha, &so_rocha.barragens[0]);
    assert_eq!(p.superficie_terreno, "Terreno");
    assert_eq!(p.superficie_rocha.as_deref(), Some("ROCHA2"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn espessura_vertical_nao_vale_mais_erro_com_a_linha() {
    // A linha 11 é a primeira depois do cabeçalho da barragem de `texto_barragem`.
    let texto = texto_barragem(
        "barragem.principal.protecao.1 = lado=montante; espessura_vertical=0.6; cota_minima=2; material=rip_rap\n",
    );
    let err = Projeto::ler(&texto, Path::new(".")).unwrap_err();
    assert_eq!(err.linha, Some(11), "{err:?}");
    assert!(err.mensagem.contains("espessura_vertical"), "{err:?}");
    assert!(
        err.mensagem
            .contains("`espessura_vertical` não vale mais: use `espessura` (perpendicular à face)"),
        "{err:?}"
    );
}

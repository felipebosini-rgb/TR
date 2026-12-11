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
barragem.principal.protecao.1 = lado=montante; espessura_vertical=0.6; cota_minima=2; material=rip_rap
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

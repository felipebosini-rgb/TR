//! Testes obrigatórios da Parte B (ensecadeira) em `civil_cli`:
//! - T11: corredor + volume por semissoma em prisma reto de 100 m com a seção do T2;
//! - T12: corredor + volume com crista por perfil inclinado de 10 a 11 em 100 m;
//! - Propagação de `ErroNoCorredor` com estaca e lado;
//! - Leitura e validação de múltiplas ensecadeiras no `projeto.txt`;
//! - Execução do subcomando `trsul-civil ensecadeira` e formato do CSV.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

mod comum;

use std::fs;
use std::path::Path;

use civil_alinhamento::{EixoPlanta, ElementoPlanta, PerfilProjeto, Piv, estacas_de_calculo};
use civil_base::{ErroCivil, Estaca, Origem, Ponto2, Ponto3};
use civil_cli::executar;
use civil_cli::projeto::{CristaDaEnsecadeira, Projeto};
use civil_secao::{
    CorredorEnsecadeira, CristaEnsecadeira, Lado, ParametrosEnsecadeira, SecaoTipoEnsecadeira,
    ZonaEnsecadeira,
};
use civil_superficie::Tin;
use civil_volume::{EntradaVolumeEnsecadeira, MetodoVolume, SemissomaPorEstaca};
use comum::{ponto_xml, xml_arquivo, xml_superficie};

const TOL: f64 = 1e-6;

fn origem() -> Origem {
    Origem::nova(Ponto2::novo(500_000.0, 7_000_000.0)).unwrap()
}

fn tin_plano(z: f64) -> Tin {
    let o = origem().ponto();
    let meio = 300.0;
    let pts = [
        Ponto3::novo(o.x - meio, o.y - meio, z),
        Ponto3::novo(o.x + meio, o.y - meio, z),
        Ponto3::novo(o.x + meio, o.y + meio, z),
        Ponto3::novo(o.x - meio, o.y + meio, z),
    ];
    Tin::de_triangulos(origem(), &pts, &[[0, 1, 2], [0, 2, 3]])
        .unwrap()
        .0
}

fn eixo_reto_100m() -> EixoPlanta {
    let seg = ElementoPlanta::Reta {
        a: Ponto2::novo(0.0, 0.0),
        b: Ponto2::novo(0.0, 100.0),
    };
    EixoPlanta::novo(Estaca(0.0), vec![seg]).unwrap().0
}

fn perfil_linear(z0: f64, z1: f64) -> PerfilProjeto {
    PerfilProjeto::novo(vec![
        Piv {
            estaca: Estaca(0.0),
            cota: z0,
            curva: None,
        },
        Piv {
            estaca: Estaca(100.0),
            cota: z1,
            curva: None,
        },
    ])
    .unwrap()
}

fn perto(medido: f64, esperado: f64, rotulo: &str) {
    assert!(
        (medido - esperado).abs() <= TOL,
        "{rotulo}: medido = {medido:.9}, esperado = {esperado:.9}, diff = {:.3e}",
        (medido - esperado).abs()
    );
}

#[test]
fn t11_corredor_e_volume_prisma_reto_100m_secao_t2() {
    let eixo = eixo_reto_100m();
    let terreno = tin_plano(0.0);
    let rocha = tin_plano(-3.5);
    let tipo = SecaoTipoEnsecadeira::nova(ParametrosEnsecadeira {
        nome: "Ensecadeira T11".to_string(),
        crista: CristaEnsecadeira::CotaFixa(10.0),
        largura_crista: 6.0,
        afastamento_crista: 0.0,
        talude_montante: 2.0,
        talude_jusante: 1.5,
        material_casca: "enrocamento".to_string(),
        zonas: vec![ZonaEnsecadeira {
            nome: "nucleo".to_string(),
            material: "nucleo".to_string(),
            afastamento: 0.0,
            largura_topo: 3.0,
            rebaixo_topo: 0.0,
            talude_montante: 0.5,
            talude_jusante: 0.5,
        }],
        espessura_limpeza: 0.0,
        trincheira: None,
        faixa_busca: 200.0,
    })
    .unwrap();

    let estacas = [
        Estaca(0.0),
        Estaca(20.0),
        Estaca(40.0),
        Estaca(60.0),
        Estaca(80.0),
        Estaca(100.0),
    ];

    let corredor = CorredorEnsecadeira::calcular(
        &eixo,
        Option::<&PerfilProjeto>::None,
        &terreno,
        Some(&rocha),
        &tipo,
        &estacas,
    )
    .unwrap();

    assert_eq!(corredor.secoes().len(), 6);
    assert!(corredor.avisos().is_empty());

    let entrada = EntradaVolumeEnsecadeira::do_corredor(&corredor).unwrap();
    let rel = SemissomaPorEstaca.calcular_ensecadeira(&entrada).unwrap();

    assert_eq!(rel.metodo, MetodoVolume::Semissoma);
    perto(rel.total_material("nucleo"), 8_000.0, "T11 núcleo");
    perto(rel.total_material("enrocamento"), 15_500.0, "T11 casca");
    perto(rel.total_aterro(), 23_500.0, "T11 aterro total");
}

#[test]
fn t12_corredor_e_volume_perfil_inclinado_10_a_11_em_100m() {
    let eixo = eixo_reto_100m();
    let perfil = perfil_linear(10.0, 11.0);
    let terreno = tin_plano(0.0);
    let tipo = SecaoTipoEnsecadeira::nova(ParametrosEnsecadeira {
        nome: "Ensecadeira T12".to_string(),
        crista: CristaEnsecadeira::Perfil("CristaInclinada".to_string()),
        largura_crista: 6.0,
        afastamento_crista: 0.0,
        talude_montante: 2.0,
        talude_jusante: 1.5,
        material_casca: "enrocamento".to_string(),
        zonas: vec![],
        espessura_limpeza: 0.0,
        trincheira: None,
        faixa_busca: 200.0,
    })
    .unwrap();

    let estacas = estacas_de_calculo(&eixo, &perfil, 20.0).unwrap();
    let corredor =
        CorredorEnsecadeira::calcular(&eixo, Some(&perfil), &terreno, None, &tipo, &estacas)
            .unwrap();

    let mut soma_trapezios = 0.0;
    let mut anterior: Option<(f64, f64)> = None;
    for s in corredor.secoes() {
        let h = 10.0 + 0.01 * s.estaca.metros();
        perto(s.cota_crista, h, "T12 cota da crista");
        let a_esp = 6.0 * h + 1.75 * h * h;
        perto(
            s.secao.area_material("enrocamento"),
            a_esp,
            &format!("T12 área na estaca {:.1}", s.estaca.metros()),
        );
        if let Some((e_ant, a_ant)) = anterior {
            soma_trapezios += 0.5 * (a_ant + a_esp) * (s.estaca.metros() - e_ant);
        }
        anterior = Some((s.estaca.metros(), a_esp));
    }

    let entrada = EntradaVolumeEnsecadeira::do_corredor(&corredor).unwrap();
    let rel = SemissomaPorEstaca.calcular_ensecadeira(&entrada).unwrap();

    assert_eq!(rel.metodo, MetodoVolume::Semissoma);
    perto(
        rel.total_material("enrocamento"),
        soma_trapezios,
        "T12 semissoma vs trapézios",
    );
    perto(rel.total_material("enrocamento"), 25_609.5, "T12 total");
}

#[test]
fn corredor_ensecadeira_propaga_talude_nao_fecha_com_estaca_e_lado() {
    let eixo = eixo_reto_100m();
    let terreno = tin_plano(0.0);
    let tipo = SecaoTipoEnsecadeira::nova(ParametrosEnsecadeira {
        nome: "Faixa Curta".to_string(),
        crista: CristaEnsecadeira::CotaFixa(10.0),
        largura_crista: 6.0,
        afastamento_crista: 0.0,
        talude_montante: 2.0,
        talude_jusante: 1.5,
        material_casca: "enrocamento".to_string(),
        zonas: vec![],
        espessura_limpeza: 0.0,
        trincheira: None,
        faixa_busca: 20.0,
    })
    .unwrap();

    let err = CorredorEnsecadeira::calcular(
        &eixo,
        Option::<&PerfilProjeto>::None,
        &terreno,
        None,
        &tipo,
        &[Estaca(0.0), Estaca(50.0), Estaca(100.0)],
    )
    .unwrap_err();
    assert_eq!(err.erro, ErroCivil::TaludeNaoFecha);
    assert_eq!(err.lado, Some(Lado::Esquerdo));
    perto(err.estaca.unwrap().metros(), 0.0, "estaca do erro");
}

#[test]
fn projeto_multiplas_ensecadeiras_e_validacoes() {
    let texto = "\
landxml = terreno.xml
superficie.terreno = TOPOGRAFIA
superficie.rocha = Rocha
estacas.intervalo = 20

ensecadeira.montante.nome = Ensecadeira de Montante
ensecadeira.montante.cota_crista = 10,0
ensecadeira.montante.largura_crista = 6,0
ensecadeira.montante.afastamento_crista = -0,5
ensecadeira.montante.talude_montante = 2,0
ensecadeira.montante.talude_jusante = 1,5
ensecadeira.montante.material_casca = enrocamento
ensecadeira.montante.espessura_limpeza = 0,5
ensecadeira.montante.zona.1 = nome=nucleo; material=nucleo; afastamento=0; largura_topo=3; rebaixo_topo=0; talude_montante=0,5; talude_jusante=0,5
ensecadeira.montante.zona.2 = nome=transicao; material=transicao; afastamento=0; largura_topo=5; rebaixo_topo=0; talude_montante=0,7; talude_jusante=0,7
ensecadeira.montante.trincheira.largura_fundo = 4,0
ensecadeira.montante.trincheira.talude = 1,0
ensecadeira.montante.trincheira.afastamento = 0,0
ensecadeira.montante.trincheira.material = nucleo

ensecadeira.jusante.nome = Ensecadeira de Jusante
ensecadeira.jusante.perfil = CristaInclinada
ensecadeira.jusante.largura_crista = 6,0
ensecadeira.jusante.talude_montante = 2,0
ensecadeira.jusante.talude_jusante = 1,5
ensecadeira.jusante.material_casca = enrocamento
";

    let proj = Projeto::ler(texto, Path::new(".")).unwrap();
    assert_eq!(proj.ensecadeiras.len(), 2);
    assert_eq!(proj.ensecadeiras[0].id, "montante");
    assert_eq!(proj.ensecadeiras[0].nome, "Ensecadeira de Montante");
    assert_eq!(
        proj.ensecadeiras[0].crista,
        CristaDaEnsecadeira::CotaFixa(10.0)
    );
    assert_eq!(proj.ensecadeiras[0].zonas.len(), 2);
    assert!(proj.ensecadeiras[0].trincheira.is_some());

    assert_eq!(proj.ensecadeiras[1].id, "jusante");
    assert_eq!(
        proj.ensecadeiras[1].crista,
        CristaDaEnsecadeira::Perfil("CristaInclinada".to_string())
    );
    assert!(proj.ensecadeiras[1].zonas.is_empty());

    // Nomes repetidos devem falhar
    let repetido = texto.replace("Ensecadeira de Jusante", "Ensecadeira de Montante");
    assert!(Projeto::ler(&repetido, Path::new(".")).is_err());

    // Zona fora de ordem (zona.2 sem zona.1) deve falhar
    let fora_ordem = "\
landxml = terreno.xml
superficie.terreno = TOPOGRAFIA
ensecadeira.a.cota_crista = 10
ensecadeira.a.largura_crista = 6
ensecadeira.a.talude_montante = 2
ensecadeira.a.talude_jusante = 1,5
ensecadeira.a.material_casca = enrocamento
ensecadeira.a.zona.2 = material=nucleo; largura_topo=3; talude_montante=0,5; talude_jusante=0,5
";
    assert!(Projeto::ler(fora_ordem, Path::new(".")).is_err());

    // cota_crista e perfil simultâneos deve falhar
    let ambos = "\
landxml = terreno.xml
superficie.terreno = TOPOGRAFIA
ensecadeira.a.cota_crista = 10
ensecadeira.a.perfil = Greide
ensecadeira.a.largura_crista = 6
ensecadeira.a.talude_montante = 2
ensecadeira.a.talude_jusante = 1,5
ensecadeira.a.material_casca = enrocamento
";
    assert!(Projeto::ler(ambos, Path::new(".")).is_err());
}

#[test]
fn cli_subcomando_ensecadeira_csv_e_selecao_por_nome() {
    let dir = std::env::temp_dir().join(format!(
        "trsul_civil_ensecadeira_cli_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    // LandXML com terreno plano z = 0, rocha plana z = -3.5, eixo reto 100 m e perfil 10->11.
    let xs = [-250.0, 250.0];
    let ys = [-30.0, 130.0];
    let terreno = xml_superficie("TOPOGRAFIA", &xs, &ys, |_, _| 0.0);
    let rocha = xml_superficie("Rocha", &xs, &ys, |_, _| -3.5);
    let eixo = format!(
        "<Alignment name=\"Eixo\" length=\"100\" staStart=\"0\"><CoordGeom>\n\
         <Line length=\"100\"><Start>{}</Start><End>{}</End></Line>\n\
         </CoordGeom><Profile name=\"Perfis\">\n\
         <ProfAlign name=\"CristaInclinada\"><PVI>0 10</PVI><PVI>100 11</PVI></ProfAlign>\n\
         </Profile></Alignment>\n",
        ponto_xml(0.0, 0.0),
        ponto_xml(0.0, 100.0)
    );
    let xml = xml_arquivo(&[terreno, rocha], &[eixo]);
    fs::write(dir.join("terreno.xml"), xml).unwrap();

    // 1. Projeto com 1 ensecadeira (T11): `trsul-civil ensecadeira projeto_uma.txt`
    let proj_uma = dir.join("projeto_uma.txt");
    fs::write(
        &proj_uma,
        "\
landxml = terreno.xml
superficie.terreno = TOPOGRAFIA
superficie.rocha = Rocha
estacas.intervalo = 20
ensecadeira.montante.cota_crista = 10
ensecadeira.montante.largura_crista = 6
ensecadeira.montante.talude_montante = 2
ensecadeira.montante.talude_jusante = 1,5
ensecadeira.montante.material_casca = enrocamento
ensecadeira.montante.zona.1 = nome=nucleo; material=nucleo; afastamento=0; largura_topo=3; rebaixo_topo=0; talude_montante=0,5; talude_jusante=0,5
",
    )
    .unwrap();

    let saida = executar(&[
        "ensecadeira".to_owned(),
        proj_uma.to_string_lossy().into_owned(),
    ]);
    assert_eq!(saida.codigo, 0, "stderr: {}", saida.stderr);
    let linhas: Vec<&str> = saida.stdout.lines().collect();
    assert_eq!(linhas.len(), 8); // cabeçalho + 6 estacas + TOTAL
    assert!(linhas[0].starts_with(
        "estaca;estaca_m;metodo;area_nucleo_m2;parcial_nucleo_m3;acumulado_nucleo_m3;\
         area_enrocamento_m2;parcial_enrocamento_m3;acumulado_enrocamento_m3;\
         area_limpeza_m2;parcial_limpeza_m3;acumulado_limpeza_m3;\
         area_trincheira_m2;parcial_trincheira_m3;acumulado_trincheira_m3;\
         area_aterro_total_m2;parcial_aterro_total_m3;acumulado_aterro_total_m3"
    ));
    let total = linhas.last().unwrap();
    assert!(total.starts_with("TOTAL;;Semissoma;"));
    assert!(total.contains(";8000,000;8000,000;"));
    assert!(total.contains(";15500,000;15500,000;"));
    assert!(total.contains(";23500,000;23500,000"));

    // 2. Projeto com 2 ensecadeiras (T11 + T12)
    let proj_duas = dir.join("projeto_duas.txt");
    fs::write(
        &proj_duas,
        "\
landxml = terreno.xml
superficie.terreno = TOPOGRAFIA
superficie.rocha = Rocha
estacas.intervalo = 20
ensecadeira.montante.nome = Ensecadeira Montante
ensecadeira.montante.cota_crista = 10
ensecadeira.montante.largura_crista = 6
ensecadeira.montante.talude_montante = 2
ensecadeira.montante.talude_jusante = 1,5
ensecadeira.montante.material_casca = enrocamento
ensecadeira.montante.zona.1 = nome=nucleo; material=nucleo; afastamento=0; largura_topo=3; rebaixo_topo=0; talude_montante=0,5; talude_jusante=0,5

ensecadeira.jusante.nome = Ensecadeira Jusante
ensecadeira.jusante.perfil = CristaInclinada
ensecadeira.jusante.largura_crista = 6
ensecadeira.jusante.talude_montante = 2
ensecadeira.jusante.talude_jusante = 1,5
ensecadeira.jusante.material_casca = enrocamento
",
    )
    .unwrap();

    // Sem especificar nome -> erro listando existentes
    let s_amb = executar(&[
        "ensecadeira".to_owned(),
        proj_duas.to_string_lossy().into_owned(),
    ]);
    assert_eq!(s_amb.codigo, 1);
    assert!(s_amb.stderr.contains("Ensecadeira Montante"));
    assert!(s_amb.stderr.contains("Ensecadeira Jusante"));

    // Selecionando pelo nome da segunda (T12) -> 25609,500
    let s_t12 = executar(&[
        "ensecadeira".to_owned(),
        proj_duas.to_string_lossy().into_owned(),
        "Ensecadeira Jusante".to_owned(),
    ]);
    assert_eq!(s_t12.codigo, 0, "stderr: {}", s_t12.stderr);
    let total_t12 = s_t12.stdout.lines().last().unwrap();
    assert!(total_t12.starts_with("TOTAL;;Semissoma;"));
    assert!(total_t12.contains(";25609,500;25609,500;"));

    let _ = fs::remove_dir_all(&dir);
}

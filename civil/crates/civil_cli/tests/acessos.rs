//! Testes dos acessos em `civil_cli` (T1 a T7).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};

use civil_cli::formato::ler_numero;
use civil_cli::projeto::{Projeto, RAIO_MINIMO_PADRAO, RAMPA_MAXIMA_PADRAO, TipoProjeto};
use civil_cli::{hidraulica_do_projeto, volumes_do_projeto};

fn dados_acessos() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/dados/acessos"))
}

fn ler_acesso(nome_txt: &str, extra: &str) -> Projeto {
    let pasta = dados_acessos();
    let mut texto = std::fs::read_to_string(pasta.join(nome_txt)).unwrap();
    if !texto.ends_with('\n') {
        texto.push('\n');
    }
    texto.push_str("tipo = acesso\n");
    texto.push_str(extra);
    Projeto::ler(&texto, pasta).unwrap()
}

fn coluna_total(csv: &str, col: usize) -> f64 {
    let ultima = csv.lines().last().unwrap();
    let celulas: Vec<&str> = ultima.split(';').collect();
    assert_eq!(celulas[0], "TOTAL", "{ultima}");
    ler_numero(celulas[col]).unwrap()
}

fn coluna_estaca_0(csv: &str, col: usize) -> f64 {
    let linha = csv.lines().nth(1).unwrap();
    let celulas: Vec<&str> = linha.split(';').collect();
    ler_numero(celulas[col]).unwrap()
}

fn assert_proximo(medido: f64, esperado: f64, tol: f64, rotulo: &str) {
    assert!(
        (medido - esperado).abs() <= tol,
        "{rotulo}: medido {medido:.6}, esperado {esperado:.6} (±{tol})"
    );
}

#[test]
fn t1_aterro_exato_e_sem_margem_sem_contencao() {
    let p = ler_acesso("aterro.txt", "");
    assert_eq!(p.tipo, TipoProjeto::Acesso);
    let corpo = volumes_do_projeto(&p).unwrap();
    // Colunas CSV: 2=corte_total_m2, 3=corte_solo_m2, 4=corte_rocha_m2, 5=aterro_m2, 6=revestimento_m2
    // 12=corte_total_acum_m3, 13=corte_solo_acum_m3, 14=corte_rocha_acum_m3, 15=aterro_acum_m3, 16=rev_acum_m3
    assert_proximo(
        coluna_estaca_0(&corpo.csv, 5),
        18.000,
        0.001,
        "T1 area aterro",
    );
    assert_proximo(
        coluna_total(&corpo.csv, 15),
        1800.000,
        0.001,
        "T1 vol aterro",
    );
    assert_proximo(coluna_total(&corpo.csv, 12), 0.000, 0.001, "T1 vol corte");
    assert!(
        !corpo
            .avisos
            .iter()
            .any(|a| a.contains("margem sem contenção")),
        "em acesso não deve sair 'margem sem contenção': {:?}",
        corpo.avisos
    );
}

#[test]
fn t2_corte_solo_exato() {
    let p = ler_acesso("corte.txt", "");
    let corpo = volumes_do_projeto(&p).unwrap();
    assert_proximo(
        coluna_estaca_0(&corpo.csv, 3),
        16.000,
        0.001,
        "T2 area corte solo",
    );
    assert_proximo(
        coluna_total(&corpo.csv, 12),
        1600.000,
        0.001,
        "T2 vol corte",
    );
    assert_proximo(
        coluna_total(&corpo.csv, 13),
        1600.000,
        0.001,
        "T2 vol corte solo",
    );
}

#[test]
fn t3_meia_encosta_exato() {
    let p = ler_acesso("meia.txt", "");
    let corpo = volumes_do_projeto(&p).unwrap();
    assert_proximo(
        coluna_estaca_0(&corpo.csv, 2),
        1.125,
        0.001,
        "T3 area corte",
    );
    assert_proximo(
        coluna_estaca_0(&corpo.csv, 5),
        1.285714,
        0.001,
        "T3 area aterro",
    );
    assert_proximo(coluna_total(&corpo.csv, 12), 112.500, 0.001, "T3 vol corte");
    assert_proximo(
        coluna_total(&corpo.csv, 15),
        128.571,
        0.001,
        "T3 vol aterro",
    );
}

#[test]
fn t4_rocha_exato() {
    let p = ler_acesso("rocha.txt", "");
    let corpo = volumes_do_projeto(&p).unwrap();
    assert_proximo(
        coluna_estaca_0(&corpo.csv, 2),
        14.500,
        0.001,
        "T4 area corte total",
    );
    assert_proximo(coluna_estaca_0(&corpo.csv, 3), 8.000, 0.001, "T4 area solo");
    assert_proximo(
        coluna_estaca_0(&corpo.csv, 4),
        6.500,
        0.001,
        "T4 area rocha",
    );
    assert_proximo(
        coluna_total(&corpo.csv, 12),
        1450.000,
        0.001,
        "T4 vol corte total",
    );
}

#[test]
fn t5_revestimento_em_corte_exato() {
    let p = ler_acesso("rev.txt", "");
    let corpo = volumes_do_projeto(&p).unwrap();
    assert_proximo(
        coluna_estaca_0(&corpo.csv, 2),
        17.200,
        0.001,
        "T5 area corte",
    );
    assert_proximo(coluna_estaca_0(&corpo.csv, 6), 1.200, 0.001, "T5 area rev");
    assert_proximo(coluna_total(&corpo.csv, 16), 120.000, 0.001, "T5 vol rev");
}

#[test]
fn t6_revestimento_em_aterro_exato() {
    let p = ler_acesso("reva.txt", "");
    let corpo = volumes_do_projeto(&p).unwrap();
    assert_proximo(
        coluna_estaca_0(&corpo.csv, 5),
        16.800,
        0.001,
        "T6 area aterro",
    );
    assert_proximo(coluna_estaca_0(&corpo.csv, 6), 1.200, 0.001, "T6 area rev");
}

#[test]
fn t7_avisos_rampa_subida_descida_e_raio_minimo() {
    let pasta = std::env::temp_dir().join(format!("trsul-t7-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&pasta);
    std::fs::create_dir_all(&pasta).unwrap();

    // Superfície plana 0..200 em X, -50..50 em Y, cota 0; eixo com reta + arco de raio 20 m;
    // perfil subindo de 0 a 15 m em 100 m (15,0%) e depois descendo de 15 a 0 m em 100 m (15,0%).
    let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<LandXML xmlns="http://www.landxml.org/schema/LandXML-1.2" version="1.2">
  <Units><Metric areaUnit="squareMeter" linearUnit="meter" volumeUnit="cubicMeter" temperatureUnit="celsius" pressureUnit="milliBars" angularUnit="decimal degrees"/></Units>
  <Surfaces>
    <Surface name="TOPOGRAFIA">
      <Definition surfType="TIN">
        <Pnts>
          <P id="1">-100 -100 0</P>
          <P id="2">300 -100 0</P>
          <P id="3">300 300 0</P>
          <P id="4">-100 300 0</P>
        </Pnts>
        <Faces>
          <F>1 2 3</F>
          <F>1 3 4</F>
        </Faces>
      </Definition>
    </Surface>
  </Surfaces>
  <Alignments>
    <Alignment name="Eixo" length="200" staStart="0">
      <CoordGeom>
        <Curve rot="ccw" radius="20" length="31.41592653589793">
          <Start>0 0</Start>
          <Center>20 0</Center>
          <End>20 20</End>
        </Curve>
        <Line length="100" dir="0">
          <Start>20 20</Start>
          <End>120 20</End>
        </Line>
      </CoordGeom>
      <Profile>
        <ProfAlign name="Greide">
          <PVI>0 0</PVI>
          <PVI>31.41592653589793 4.71238898</PVI>
          <PVI>131.41592653589793 -10.28761102</PVI>
        </ProfAlign>
      </Profile>
    </Alignment>
  </Alignments>
</LandXML>
"#;
    let xml_path = pasta.join("t7.xml");
    std::fs::write(&xml_path, xml).unwrap();

    let texto = format!(
        "tipo = acesso\n\
         nome = Acesso T7\n\
         landxml = {}\n\
         superficie.terreno = TOPOGRAFIA\n\
         estacas.intervalo = 20\n\
         secao.largura_fundo = 6\n\
         secao.talude_solo = 1\n\
         secao.talude_aterro = 1,5\n\
         acesso.rampa_maxima = 12\n\
         acesso.raio_minimo = 25\n",
        xml_path.display()
    );
    let p = Projeto::ler(&texto, &pasta).unwrap();
    let corpo = volumes_do_projeto(&p).unwrap();

    // Primeiro trecho sobe 15,0% (0 a 4,712 m em 31,416 m)
    assert!(
        corpo
            .avisos
            .iter()
            .any(|a| a.contains("15,0%") && a.contains("E 0+0,000") && a.contains("E 1+11,416")),
        "faltou aviso de rampa de subida 15,0%: {:?}",
        corpo.avisos
    );
    // Segundo trecho desce 15,0% (garante que |Δcota| é usado)
    assert!(
        corpo
            .avisos
            .iter()
            .any(|a| a.contains("15,0%") && a.contains("E 1+11,416") && a.contains("E 6+11,416")),
        "faltou aviso de rampa descendente 15,0%: {:?}",
        corpo.avisos
    );
    // Curva na estaca E 0+0,000 com raio 20,000 m abaixo de 25,000 m
    assert!(
        corpo
            .avisos
            .iter()
            .any(|a| a.contains("raio") && a.contains("20,000") && a.contains("E 0+0,000")),
        "faltou aviso de raio mínimo: {:?}",
        corpo.avisos
    );

    // Também testa quando raio está entre rampa_maxima (12) e raio_minimo (25), ex: raio = 20 e rampa_maxima = 12.
    // Se comparar raio com rampa_maxima (mutante 3), 20 < 12 seria falso e não emitiria aviso!

    let _ = std::fs::remove_dir_all(&pasta);
}

#[test]
fn hidraulica_recusa_acesso() {
    let p = ler_acesso("aterro.txt", "");
    let erro = hidraulica_do_projeto(&p).unwrap_err();
    assert_eq!(erro.mensagem, "acesso não tem hidráulica");
}

#[test]
fn projeto_chaves_acesso_padroes_e_validacao() {
    let pasta = dados_acessos();
    let base = std::fs::read_to_string(pasta.join("aterro.txt")).unwrap();
    let p = Projeto::ler(&base, pasta).unwrap();
    assert_eq!(p.tipo, TipoProjeto::Canal);
    assert!(p.nome.is_none());
    assert!((p.rampa_maxima - RAMPA_MAXIMA_PADRAO).abs() < 1e-12);
    assert!((p.raio_minimo - RAIO_MINIMO_PADRAO).abs() < 1e-12);

    // Canal aceita e ignora nome e acesso.*
    let canal_com_chaves = format!(
        "{base}\nnome = Canal Principal\ntipo = canal\nacesso.rampa_maxima = 8\nacesso.raio_minimo = 30\n"
    );
    let p_canal = Projeto::ler(&canal_com_chaves, pasta).unwrap();
    assert_eq!(p_canal.tipo, TipoProjeto::Canal);
    assert_eq!(p_canal.nome.as_deref(), Some("Canal Principal"));

    // Rampa > 100 é erro
    let rampa_101 = format!("{base}\ntipo = acesso\nacesso.rampa_maxima = 101\n");
    assert!(Projeto::ler(&rampa_101, pasta).is_err());

    // Rampa <= 0 é erro
    let rampa_0 = format!("{base}\ntipo = acesso\nacesso.rampa_maxima = 0\n");
    assert!(Projeto::ler(&rampa_0, pasta).is_err());

    // Raio <= 0 é erro
    let raio_0 = format!("{base}\ntipo = acesso\nacesso.raio_minimo = 0\n");
    assert!(Projeto::ler(&raio_0, pasta).is_err());

    // Tipo inválido é erro
    let tipo_err = format!("{base}\ntipo = ponte\n");
    assert!(Projeto::ler(&tipo_err, pasta).is_err());
}

/// Superfície plana (cota 0) cobrindo 0..200 em X e -50..50 em Y, como no t7.
const SUPERFICIE_PLANA: &str = r#"  <Surfaces>
    <Surface name="TOPOGRAFIA">
      <Definition surfType="TIN">
        <Pnts>
          <P id="1">-100 -100 0</P>
          <P id="2">300 -100 0</P>
          <P id="3">300 300 0</P>
          <P id="4">-100 300 0</P>
        </Pnts>
        <Faces>
          <F>1 2 3</F>
          <F>1 3 4</F>
        </Faces>
      </Definition>
    </Surface>
  </Surfaces>"#;

/// LandXML com a superfície plana e o alinhamento dado.
fn landxml_com(alinhamento: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <LandXML xmlns=\"http://www.landxml.org/schema/LandXML-1.2\" version=\"1.2\">\n\
         <Units><Metric areaUnit=\"squareMeter\" linearUnit=\"meter\" volumeUnit=\"cubicMeter\" temperatureUnit=\"celsius\" pressureUnit=\"milliBars\" angularUnit=\"decimal degrees\"/></Units>\n\
         {SUPERFICIE_PLANA}\n\
         <Alignments>\n{alinhamento}\n</Alignments>\n\
         </LandXML>\n"
    )
}

/// Eixo reta de 200 m (estacas 0 a 200), perfil com PVIs (0;0), (100;12), (200;0): 12,0% nos dois trechos.
fn alinhamento_reta_200() -> String {
    "<Alignment name=\"Eixo\" length=\"200\" staStart=\"0\">\n\
     <CoordGeom><Line length=\"200\" dir=\"0\"><Start>0 0</Start><End>200 0</End></Line></CoordGeom>\n\
     <Profile><ProfAlign name=\"Greide\"><PVI>0 0</PVI><PVI>100 12</PVI><PVI>200 0</PVI></ProfAlign></Profile>\n\
     </Alignment>"
        .to_owned()
}

/// Arco de raio 25 m (centro a 25 m do início, 90°) seguido de reta de 100 m; perfil plano.
fn alinhamento_arco_25() -> String {
    "<Alignment name=\"Eixo\" length=\"139.26990816987241\" staStart=\"0\">\n\
     <CoordGeom>\n\
     <Curve rot=\"ccw\" radius=\"25\" length=\"39.26990816987241\"><Start>0 0</Start><Center>25 0</Center><End>25 25</End></Curve>\n\
     <Line length=\"100\" dir=\"0\"><Start>25 25</Start><End>125 25</End></Line>\n\
     </CoordGeom>\n\
     <Profile><ProfAlign name=\"Greide\"><PVI>0 0</PVI><PVI>139.26990816987241 0</PVI></ProfAlign></Profile>\n\
     </Alignment>"
        .to_owned()
}

/// Mesmo eixo do t7: arco de raio 20 m no início e reta; perfil subindo e descendo 15,0%.
fn alinhamento_do_t7() -> String {
    "<Alignment name=\"Eixo\" length=\"200\" staStart=\"0\">\n\
     <CoordGeom>\n\
     <Curve rot=\"ccw\" radius=\"20\" length=\"31.41592653589793\"><Start>0 0</Start><Center>20 0</Center><End>20 20</End></Curve>\n\
     <Line length=\"100\" dir=\"0\"><Start>20 20</Start><End>120 20</End></Line>\n\
     </CoordGeom>\n\
     <Profile><ProfAlign name=\"Greide\"><PVI>0 0</PVI><PVI>31.41592653589793 4.71238898</PVI><PVI>131.41592653589793 -10.28761102</PVI></ProfAlign></Profile>\n\
     </Alignment>"
        .to_owned()
}

/// Grava o LandXML numa pasta temporária própria do teste; devolve (pasta, caminho do XML).
fn pasta_e_xml(nome: &str, xml: &str) -> (PathBuf, PathBuf) {
    let pasta = std::env::temp_dir().join(format!("trsul-{nome}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&pasta);
    std::fs::create_dir_all(&pasta).unwrap();
    let arquivo = pasta.join("eixo.xml");
    std::fs::write(&arquivo, xml).unwrap();
    (pasta, arquivo)
}

/// Texto de projeto de acesso sobre o XML dado, com `extra` no fim.
fn texto_de_acesso(xml: &Path, extra: &str) -> String {
    format!(
        "tipo = acesso\n\
         nome = Acesso I7\n\
         landxml = {}\n\
         superficie.terreno = TOPOGRAFIA\n\
         estacas.intervalo = 20\n\
         secao.largura_fundo = 6\n\
         secao.talude_solo = 1\n\
         secao.talude_aterro = 1,5\n\
         {extra}",
        xml.display()
    )
}

fn avisos_de(texto: &str, pasta: &Path) -> Vec<String> {
    let p = Projeto::ler(texto, pasta).unwrap();
    volumes_do_projeto(&p).unwrap().avisos
}

#[test]
fn rampa_exatamente_na_maxima_nao_avisa() {
    // 12,0% nos dois trechos com rampa máxima de 12: o limite é permitido (R1).
    let (pasta, xml) = pasta_e_xml("r1", &landxml_com(&alinhamento_reta_200()));
    let avisos = avisos_de(&texto_de_acesso(&xml, "acesso.rampa_maxima = 12\n"), &pasta);
    assert!(
        !avisos.iter().any(|a| a.contains("acima da máxima")),
        "{avisos:?}"
    );
    let _ = std::fs::remove_dir_all(&pasta);
}

#[test]
fn raio_exatamente_no_minimo_nao_avisa() {
    // Arco de raio 25 com raio mínimo 25: o limite é permitido (R2).
    let (pasta, xml) = pasta_e_xml("r2", &landxml_com(&alinhamento_arco_25()));
    let avisos = avisos_de(&texto_de_acesso(&xml, "acesso.raio_minimo = 25\n"), &pasta);
    assert!(
        !avisos.iter().any(|a| a.contains("abaixo do mínimo")),
        "{avisos:?}"
    );
    let _ = std::fs::remove_dir_all(&pasta);
}

#[test]
fn t1_sem_aviso_de_rampa_nem_de_raio() {
    // T1 é reta e plana: nenhum aviso de rampa nem de raio (R8).
    let p = ler_acesso("aterro.txt", "");
    let avisos = volumes_do_projeto(&p).unwrap().avisos;
    assert!(
        !avisos
            .iter()
            .any(|a| a.contains("acima da máxima") || a.contains("abaixo do mínimo")),
        "{avisos:?}"
    );
}

#[test]
fn canal_com_rampa_de_15_por_cento_nao_avisa() {
    // Mesmo eixo do t7 (rampa de 15%, raio 20), mas sem `tipo = acesso`: canal não recebe os avisos (R7).
    let (pasta, xml) = pasta_e_xml("r7", &landxml_com(&alinhamento_do_t7()));
    let texto = format!(
        "nome = Canal I7\n\
         landxml = {}\n\
         superficie.terreno = TOPOGRAFIA\n\
         estacas.intervalo = 20\n\
         secao.largura_fundo = 6\n\
         secao.talude_solo = 1\n\
         secao.talude_aterro = 1,5\n",
        xml.display()
    );
    let avisos = avisos_de(&texto, &pasta);
    assert!(
        !avisos
            .iter()
            .any(|a| a.contains("acima da máxima") || a.contains("abaixo do mínimo")),
        "{avisos:?}"
    );
    let _ = std::fs::remove_dir_all(&pasta);
}

#[test]
fn t7_um_aviso_por_trecho() {
    // Dois trechos de 15,0% (um aviso cada) e uma curva de raio 20 (um aviso).
    let (pasta, xml) = pasta_e_xml("t7-conta", &landxml_com(&alinhamento_do_t7()));
    let avisos = avisos_de(
        &texto_de_acesso(&xml, "acesso.rampa_maxima = 12\nacesso.raio_minimo = 25\n"),
        &pasta,
    );
    let rampas = avisos
        .iter()
        .filter(|a| a.contains("acima da máxima"))
        .count();
    let raios = avisos
        .iter()
        .filter(|a| a.contains("abaixo do mínimo"))
        .count();
    assert_eq!(rampas, 2, "{avisos:?}");
    assert_eq!(raios, 1, "{avisos:?}");
    let _ = std::fs::remove_dir_all(&pasta);
}

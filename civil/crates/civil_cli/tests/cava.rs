//! Testes de integração do subcomando `trsul-civil cava` (C1, C2, C14, conferência por
//! fatias, colagem de terreno final, exportação CSV/XML e erros de entrada).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use civil_base::{Origem, Ponto2, Ponto3, tol};
use civil_cli::{CavaDefinicao, calcular_cava_definicao, executar};
use civil_landxml::{Carimbo, Exportacao, SuperficieExportada, escrever};
use civil_superficie::Tin;

static CONTADOR: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn novo(nome: &str) -> Self {
        let id = CONTADOR.fetch_add(1, Ordering::Relaxed);
        let p =
            std::env::temp_dir().join(format!("trsul-cli-cava-{nome}-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }

    fn escrever(&self, nome: &str, conteudo: &str) -> PathBuf {
        let p = self.0.join(nome);
        fs::write(&p, conteudo).unwrap();
        p
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| (*x).to_owned()).collect()
}

const C1_TEXTO: &str = "\
# Cava C1: 20 x 10 x 5 m, talude 1:1, terreno plano em 0
terreno.cota = 0,0
talude.solo = 1,0
passo = 2,0
flecha = 0,05

patamar.1.nome = cava
patamar.1.cota = -5,0
patamar.1.vertice = 0,0; 0,0
patamar.1.vertice = 0,0; 20,0
patamar.1.vertice = 10,0; 20,0
patamar.1.vertice = 10,0; 0,0
";

#[test]
fn c1_gabarito_csv_e_conferencia_por_fatias() {
    let dir = TempDir::novo("c1");
    let arq = dir.escrever("c1.cava", C1_TEXTO);
    let csv_out = dir.0.join("saida.csv");
    let xml_out = dir.0.join("cava.xml");
    let tf_out = dir.0.join("terreno_final.xml");

    let saida = executar(&s(&[
        "cava",
        arq.to_str().unwrap(),
        "--saida-csv",
        csv_out.to_str().unwrap(),
        "--saida-xml",
        xml_out.to_str().unwrap(),
        "--terreno-final",
        tf_out.to_str().unwrap(),
        "--passo-conferencia",
        "0,5",
    ]));

    assert_eq!(saida.codigo, 0, "stderr: {}", saida.stderr);
    assert!(
        !saida.stderr.contains("conferência por fatias"),
        "não devia avisar divergência: {}",
        saida.stderr
    );
    // medido com o leque de 3° (16/12/2026); antes, leque pela flecha 0,05: 1879,410
    assert!(
        saida.stdout.contains("corte_total;1880,840\n"),
        "{}",
        saida.stdout
    );
    // medido com o leque de 3° (16/12/2026); antes, leque pela flecha 0,05: 1879,410
    assert!(
        saida.stdout.contains("corte_solo;1880,840\n"),
        "{}",
        saida.stdout
    );
    assert!(
        saida.stdout.contains("corte_rocha;0,000\n"),
        "{}",
        saida.stdout
    );
    assert!(
        saida.stdout.contains("acima_do_terreno;0,000\n"),
        "{}",
        saida.stdout
    );
    assert!(
        saida.stdout.contains("regularizacao_total;0,000\n"),
        "{}",
        saida.stdout
    );
    assert!(
        saida
            .stdout
            .contains("cava;-5,000;0,000;-5,000;200,000;0,000\n")
    );

    let csv_lido = fs::read_to_string(&csv_out).unwrap();
    assert_eq!(csv_lido, saida.stdout);

    let xml_lido = fs::read_to_string(&xml_out).unwrap();
    assert!(xml_lido.contains("cava - TRSul escavação"));
    assert!(!xml_lido.contains("cava - TRSul terreno final"));

    let tf_lido = fs::read_to_string(&tf_out).unwrap();
    assert!(tf_lido.contains("cava - TRSul terreno final"));
    assert!(tf_lido.contains("cava - TRSul escavação"));

    let parsed_tf = civil_landxml::ler_tolerante(&tf_lido, None).unwrap();
    assert_eq!(parsed_tf.superficies.len(), 2);
}

#[test]
fn c1_conferencia_fatias_dentro_de_meio_porcento_e_aviso_grosseiro() {
    let def = CavaDefinicao::ler(C1_TEXTO, PathBuf::from(".").as_path()).unwrap();
    let fino = calcular_cava_definicao(&def, 0.5).unwrap();
    assert!(
        !fino.conferencia.excede_tolerancia,
        "dif = {:.6}, vol_fatias = {:.6}, corte_tin = {:.6}",
        fino.conferencia.diferenca_relativa,
        fino.conferencia.volume_fatias_m3,
        fino.relatorio.volumes.corte_total
    );
    assert!(fino.conferencia.diferenca_relativa <= tol::RELATIVA_METODOS);

    let grosso = calcular_cava_definicao(&def, 2.0).unwrap();
    assert!(grosso.conferencia.excede_tolerancia);
    assert!(
        grosso
            .avisos
            .iter()
            .any(|a| a.contains("conferência por fatias")),
        "{:?}",
        grosso.avisos
    );
}

#[test]
fn c2_dois_patamares() {
    let dir = TempDir::novo("c2");
    let texto = "\
terreno.cota = 0.0
talude.solo = 1.0

patamar.1.nome = fundo
patamar.1.cota = -5.0
patamar.1.vertice = 0.0, 0.0
patamar.1.vertice = 0.0, 14.0
patamar.1.vertice = 10.0, 14.0
patamar.1.vertice = 10.0, 0.0

patamar.2.nome = raso
patamar.2.cota = -3.0
patamar.2.vertice = 0.0, 10.0
patamar.2.vertice = 0.0, 24.0
patamar.2.vertice = 10.0, 24.0
patamar.2.vertice = 10.0, 10.0
";
    let arq = dir.escrever("c2.cava", texto);
    let saida = executar(&s(&["cava", arq.to_str().unwrap()]));
    assert_eq!(saida.codigo, 0, "stderr: {}", saida.stderr);
    assert!(
        saida
            .stdout
            .contains("fundo;-5,000;0,000;-5,000;140,000;0,000\n")
    );
    assert!(
        saida
            .stdout
            .contains("raso;-3,000;0,000;-3,000;140,000;0,000\n")
    );
}

#[test]
fn c14_regularizacao() {
    let dir = TempDir::novo("c14");
    let texto = "\
terreno.cota = 0,0
talude.solo = 1,0

patamar.1.nome = reg
patamar.1.cota = -5,0
patamar.1.regularizacao = 0,20
patamar.1.vertice = 0,0; 0,0
patamar.1.vertice = 0,0; 20,0
patamar.1.vertice = 10,0; 20,0
patamar.1.vertice = 10,0; 0,0
";
    let arq = dir.escrever("c14.cava", texto);
    let saida = executar(&s(&[
        "cava",
        arq.to_str().unwrap(),
        "--passo-conferencia",
        "0,5",
    ]));
    assert_eq!(saida.codigo, 0, "stderr: {}", saida.stderr);
    // medido com o leque de 3° (16/12/2026); antes, leque pela flecha 0,05: 1996,768
    assert!(
        saida.stdout.contains("corte_total;1998,377\n"),
        "{}",
        saida.stdout
    );
    assert!(
        saida.stdout.contains("regularizacao_total;40,000\n"),
        "{}",
        saida.stdout
    );
    assert!(
        saida
            .stdout
            .contains("reg;-5,000;0,200;-5,200;200,000;40,000\n"),
        "{}",
        saida.stdout
    );
}

#[test]
fn cava_com_landxml_sintetico() {
    let xml = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/dados/sintetico.xml");
    let dir = TempDir::novo("xml");
    let texto = format!(
        "\
landxml = {xml}
superficie.terreno = TOPOGRAFIA
superficie.rocha = Rocha
talude.solo = 1,0
talude.rocha = 0,25

patamar.1.nome = p1
patamar.1.cota = 10,0
patamar.1.vertice = 7000010,0; 500030,0
patamar.1.vertice = 7000010,0; 500050,0
patamar.1.vertice = 7000020,0; 500050,0
patamar.1.vertice = 7000020,0; 500030,0
"
    );
    let arq = dir.escrever("xml.cava", &texto);
    let saida = executar(&s(&["cava", arq.to_str().unwrap()]));
    assert_eq!(saida.codigo, 0, "stderr: {}", saida.stderr);
    assert!(saida.stdout.contains("corte_total;"), "{}", saida.stdout);
}

#[test]
fn erros_de_entrada_e_uso() {
    let dir = TempDir::novo("erros");

    // Sem arquivo
    let s1 = executar(&s(&["cava"]));
    assert_eq!(s1.codigo, 2);

    // Flag desconhecida
    let s2 = executar(&s(&["cava", "x.cava", "--invalida"]));
    assert_eq!(s2.codigo, 2);

    // Passo inválido
    let s3 = executar(&s(&["cava", "x.cava", "--passo-conferencia", "0"]));
    assert_eq!(s3.codigo, 2);

    // Arquivo inexistente
    let s4 = executar(&s(&[
        "cava",
        dir.0.join("nao_existe.cava").to_str().unwrap(),
    ]));
    assert_eq!(s4.codigo, 1);

    // Chave desconhecida
    let bad1 = dir.escrever("bad1.cava", "chave_ruim = 1\n");
    let s5 = executar(&s(&["cava", bad1.to_str().unwrap()]));
    assert_eq!(s5.codigo, 1);
    assert!(s5.stderr.contains("chave desconhecida"), "{}", s5.stderr);

    // Menos de 3 vértices
    let bad2 = dir.escrever(
        "bad2.cava",
        "\
terreno.cota = 0
talude.solo = 1
patamar.1.cota = -5
patamar.1.vertice = 0, 0
patamar.1.vertice = 0, 10
",
    );
    let s6 = executar(&s(&["cava", bad2.to_str().unwrap()]));
    assert_eq!(s6.codigo, 1);
    assert!(s6.stderr.contains("pelo menos 3 vértices"), "{}", s6.stderr);
}

/// Grava um LandXML com uma superfície `nome` (malha `tin`) e devolve o caminho.
fn terreno_xml(dir: &TempDir, nome: &str, tin: &Tin) -> PathBuf {
    let origem = Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap();
    let exportacao = Exportacao {
        origem,
        projeto: "teste cava",
        carimbo: Carimbo::de_segundos_unix(0),
        superficies: vec![SuperficieExportada { nome, tin }],
        alinhamentos: Vec::new(),
    };
    let xml = escrever(&exportacao).unwrap();
    dir.escrever("terreno.xml", &xml)
}

/// Terreno retangular de `x0..x1` por `y0..y1`, em dois triângulos, com cota `z(x, y)`.
fn tin_retangulo(x0: f64, y0: f64, x1: f64, y1: f64, z: impl Fn(f64, f64) -> f64) -> Tin {
    let pts = [
        Ponto3::novo(x0, y0, z(x0, y0)),
        Ponto3::novo(x1, y0, z(x1, y0)),
        Ponto3::novo(x1, y1, z(x1, y1)),
        Ponto3::novo(x0, y1, z(x0, y1)),
    ];
    Tin::de_triangulos(
        Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap(),
        &pts,
        &[[0, 1, 2], [0, 2, 3]],
    )
    .unwrap()
    .0
}

const PATAMAR_C1: &str = "\
patamar.1.cota = -5,0
patamar.1.vertice = 0,0; 0,0
patamar.1.vertice = 0,0; 20,0
patamar.1.vertice = 10,0; 20,0
patamar.1.vertice = 10,0; 0,0
";

#[test]
fn nome_de_patamar_repetido_e_erro_de_dados() {
    let dir = TempDir::novo("nome-rep");
    let explicito = dir.escrever(
        "rep.cava",
        &format!(
            "terreno.cota = 0,0\ntalude.solo = 1,0\n\npatamar.1.nome = fundo\n{PATAMAR_C1}\npatamar.2.nome = fundo\npatamar.2.cota = -3,0\npatamar.2.vertice = 0,0; 0,0\npatamar.2.vertice = 0,0; 20,0\npatamar.2.vertice = 10,0; 20,0\npatamar.2.vertice = 10,0; 0,0\n"
        ),
    );
    let s1 = executar(&s(&["cava", explicito.to_str().unwrap()]));
    assert_eq!(s1.codigo, 1, "stdout: {}", s1.stdout);
    assert!(
        s1.stderr
            .contains("nome de patamar repetido: «fundo» (patamar.1 e patamar.2)"),
        "{}",
        s1.stderr
    );

    // Nome automático («patamar 2») colide com o nome dado ao patamar 1.
    let automatico = dir.escrever(
        "auto.cava",
        &format!(
            "terreno.cota = 0,0\ntalude.solo = 1,0\n\npatamar.1.nome = patamar 2\n{PATAMAR_C1}\npatamar.2.cota = -3,0\npatamar.2.vertice = 0,0; 0,0\npatamar.2.vertice = 0,0; 20,0\npatamar.2.vertice = 10,0; 20,0\npatamar.2.vertice = 10,0; 0,0\n"
        ),
    );
    let s2 = executar(&s(&["cava", automatico.to_str().unwrap()]));
    assert_eq!(s2.codigo, 1, "stdout: {}", s2.stdout);
    assert!(
        s2.stderr
            .contains("nome de patamar repetido: «patamar 2» (patamar.1 e patamar.2)"),
        "{}",
        s2.stderr
    );
}

#[test]
fn erro_de_talude_que_nao_fecha_traz_o_nome_do_patamar() {
    let dir = TempDir::novo("talude-nao-fecha");
    let xml = terreno_xml(
        &dir,
        "TERRENO",
        &tin_retangulo(-300.0, -300.0, 300.0, 300.0, |x, _| 5.0 + x),
    );
    let texto = format!(
        "landxml = {}\nsuperficie.terreno = TERRENO\ntalude.solo = 1,0\n\npatamar.1.nome = rampa\npatamar.1.cota = 0,0\npatamar.1.vertice = 0,0; 0,0\npatamar.1.vertice = 0,0; 20,0\npatamar.1.vertice = 10,0; 20,0\npatamar.1.vertice = 10,0; 0,0\n",
        xml.display()
    );
    let arq = dir.escrever("nao_fecha.cava", &texto);
    let saida = executar(&s(&["cava", arq.to_str().unwrap()]));
    assert_eq!(saida.codigo, 1, "stdout: {}", saida.stdout);
    assert!(
        saida.stderr.contains("cálculo da cava:")
            && saida
                .stderr
                .contains("no patamar «rampa» (vértice/aresta 2)"),
        "{}",
        saida.stderr
    );
}

#[test]
fn regularizacao_negativa_e_erro() {
    let dir = TempDir::novo("reg-negativa");
    let texto = format!(
        "terreno.cota = 0,0\ntalude.solo = 1,0\n\npatamar.1.nome = cava\npatamar.1.regularizacao = -0,2\n{PATAMAR_C1}"
    );
    let arq = dir.escrever("reg_neg.cava", &texto);
    let saida = executar(&s(&["cava", arq.to_str().unwrap()]));
    assert_eq!(saida.codigo, 1, "stdout: {}", saida.stdout);
    assert!(
        saida.stderr.contains("no patamar «cava»"),
        "{}",
        saida.stderr
    );
}

/// Terreno em anel: quadrado de 0 a 200 com furo de 40 a 60 (cota 5), em oito triângulos.
fn tin_anel_com_furo() -> Tin {
    let pts = [
        Ponto3::novo(0.0, 0.0, 5.0),
        Ponto3::novo(200.0, 0.0, 5.0),
        Ponto3::novo(200.0, 200.0, 5.0),
        Ponto3::novo(0.0, 200.0, 5.0),
        Ponto3::novo(40.0, 40.0, 5.0),
        Ponto3::novo(60.0, 40.0, 5.0),
        Ponto3::novo(60.0, 60.0, 5.0),
        Ponto3::novo(40.0, 60.0, 5.0),
    ];
    let faces = [
        [0, 1, 5],
        [0, 5, 4],
        [1, 2, 6],
        [1, 6, 5],
        [2, 3, 7],
        [2, 7, 6],
        [3, 0, 4],
        [3, 4, 7],
    ];
    Tin::de_triangulos(Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap(), &pts, &faces)
        .unwrap()
        .0
}

#[test]
fn escavacao_sobre_vazio_do_terreno_avisa_e_confere() {
    // A escavação (30 a 120 em x, 30 a 70 em y; fundo na cota -5) cobre o furo do terreno: a área
    // ali fica fora do terreno e sai o aviso. Na fatia y = 50 o furo (40 a 60) não tem vértice
    // interno, então só a guarda de ponto médio da conferência o deixa fora da área.
    let dir = TempDir::novo("furo");
    let xml = terreno_xml(&dir, "TERRENO", &tin_anel_com_furo());
    let texto = format!(
        "landxml = {}\nsuperficie.terreno = TERRENO\ntalude.solo = 1,0\n\npatamar.1.nome = cava\npatamar.1.cota = -5,0\npatamar.1.vertice = 30,0; 30,0\npatamar.1.vertice = 30,0; 120,0\npatamar.1.vertice = 70,0; 120,0\npatamar.1.vertice = 70,0; 30,0\n",
        xml.display()
    );
    let arq = dir.escrever("furo.cava", &texto);
    let saida = executar(&s(&["cava", arq.to_str().unwrap()]));
    assert_eq!(saida.codigo, 0, "stderr: {}", saida.stderr);
    assert!(
        saida
            .stderr
            .contains("superfície de escavação fora do terreno em"),
        "{}",
        saida.stderr
    );

    let def = CavaDefinicao::ler(&texto, dir.0.as_path()).unwrap();
    let res = calcular_cava_definicao(&def, 0.5).unwrap();
    assert!(
        !res.conferencia.excede_tolerancia,
        "dif = {:.6}, vol_fatias = {:.6}, corte_tin = {:.6}",
        res.conferencia.diferenca_relativa,
        res.conferencia.volume_fatias_m3,
        res.relatorio.volumes.corte_total
    );
}

#[test]
fn aviso_acima_do_terreno_sai_uma_vez_por_patamar_com_o_nome() {
    let dir = TempDir::novo("p1-agregado");
    let xml = terreno_xml(
        &dir,
        "TERRENO",
        &tin_retangulo(-50.0, -50.0, 80.0, 80.0, |x, _| -3.0 + 0.5 * x),
    );
    let texto = format!(
        "landxml = {}\nsuperficie.terreno = TERRENO\ntalude.solo = 1,0\npasso = 2,0\n\npatamar.1.nome = cava\npatamar.1.cota = 0,0\npatamar.1.vertice = 0,0; 0,0\npatamar.1.vertice = 0,0; 20,0\npatamar.1.vertice = 10,0; 20,0\npatamar.1.vertice = 10,0; 0,0\n",
        xml.display()
    );
    let arq = dir.escrever("p1.cava", &texto);
    let saida = executar(&s(&["cava", arq.to_str().unwrap()]));
    assert_eq!(saida.codigo, 0, "stderr: {}", saida.stderr);
    let avisos: Vec<&str> = saida
        .stderr
        .lines()
        .filter(|l| l.contains("talude não montado"))
        .collect();
    assert_eq!(avisos.len(), 1, "{}", saida.stderr);
    assert!(
        avisos[0].contains("patamar «cava» acima do terreno em 12 raio(s): talude não montado"),
        "{}",
        avisos[0]
    );
}

#[test]
fn conferencia_por_fatias_no_c5_e_volume_gravado() {
    let dir = TempDir::novo("c5-fatias");
    let xml = terreno_xml(
        &dir,
        "TERRENO",
        &tin_retangulo(-50.0, -50.0, 80.0, 80.0, |x, _| 5.0 + 0.1 * x),
    );
    let texto = format!(
        "landxml = {}\nsuperficie.terreno = TERRENO\ntalude.solo = 1,0\npasso = 5,0\n\npatamar.1.nome = c5\npatamar.1.cota = 0,0\npatamar.1.vertice = 0,0; 0,0\npatamar.1.vertice = 0,0; 20,0\npatamar.1.vertice = 10,0; 20,0\npatamar.1.vertice = 10,0; 0,0\n",
        xml.display()
    );
    let def = CavaDefinicao::ler(&texto, dir.0.as_path()).unwrap();
    let res = calcular_cava_definicao(&def, 0.5).unwrap();
    assert!(res.conferencia.diferenca_relativa < 0.005);
    // medido com o leque de 3° (16/12/2026); antes, leque pela flecha 0,05: 2574,4021478914838
    let gravado = 2576.3415555304;
    assert!(
        (res.conferencia.volume_fatias_m3 - gravado).abs() <= 1e-9 * gravado,
        "volume por fatias = {:.10}",
        res.conferencia.volume_fatias_m3
    );
}

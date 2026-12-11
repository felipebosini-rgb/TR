//! Testes de integração do subcomando `trsul-civil cava` (C1, C2, C14, conferência por
//! fatias, colagem de terreno final, exportação CSV/XML e erros de entrada).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use civil_base::tol;
use civil_cli::{CavaDefinicao, calcular_cava_definicao, executar};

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
    assert!(
        saida.stdout.contains("corte_total;1879,410\n"),
        "{}",
        saida.stdout
    );
    assert!(
        saida.stdout.contains("corte_solo;1879,410\n"),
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
    assert!(
        saida.stdout.contains("corte_total;1996,768\n"),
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

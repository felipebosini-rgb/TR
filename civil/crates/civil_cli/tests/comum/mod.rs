//! Apoio dos testes: gerador de LandXML sintético (semente fixa), leitura e gravação dos
//! arquivos de `tests/dados/` e comparação com os arquivos esperados.
//!
//! Os arquivos de `tests/dados/` são gerados por este código. Para regerar (só quando a
//! mudança for intencional, e depois de conferir o resultado à mão), rode:
//! `CIVIL_CLI_REGERAR=1 cargo test -p civil_cli`.
#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

/// Variável de ambiente que manda regerar os arquivos de `tests/dados/`.
pub const VARIAVEL_REGERAR: &str = "CIVIL_CLI_REGERAR";

/// Origem do desenho nos arquivos sintéticos: leste e norte (UTM típico).
pub const LESTE0: f64 = 500_000.0;
/// Norte da origem do desenho nos arquivos sintéticos.
pub const NORTE0: f64 = 7_000_000.0;

pub fn pasta_dados() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/dados")
}

pub fn caminho_dados(nome: &str) -> String {
    pasta_dados().join(nome).to_string_lossy().into_owned()
}

/// Com `CIVIL_CLI_REGERAR` definida, grava `texto` em `tests/dados/<nome>`; senão confere que o
/// arquivo existente é idêntico.
pub fn conferir_ou_gravar(nome: &str, texto: &str) {
    let caminho = pasta_dados().join(nome);
    if std::env::var_os(VARIAVEL_REGERAR).is_some() {
        fs::write(&caminho, texto).unwrap();
        return;
    }
    let atual = fs::read_to_string(&caminho).unwrap_or_else(|e| {
        panic!("falta {nome} ({e}); gere com {VARIAVEL_REGERAR}=1 cargo test -p civil_cli")
    });
    assert!(
        atual == texto,
        "{nome} difere do esperado; se a mudança é intencional, regere com \
         {VARIAVEL_REGERAR}=1 cargo test -p civil_cli e confira o resultado"
    );
}

/// Gerador congruencial linear de 64 bits (semente fixa: dados sempre iguais).
pub struct Lcg(u64);

impl Lcg {
    pub fn novo(semente: u64) -> Self {
        Lcg(semente)
    }

    /// Próximo valor em `[0, 1)`.
    pub fn proximo(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / 9_007_199_254_740_992.0
    }
}

/// `Surface` do LandXML sobre uma grade `xs` × `ys` (coordenadas relativas à origem do
/// desenho, x = leste, y = norte), com a cota `z(x, y)`. Cada célula vira dois triângulos.
pub fn xml_superficie(
    nome: &str,
    xs: &[f64],
    ys: &[f64],
    mut z: impl FnMut(f64, f64) -> f64,
) -> String {
    let mut t = format!("<Surface name=\"{nome}\"><Definition surfType=\"TIN\"><Pnts>\n");
    for (j, &y) in ys.iter().enumerate() {
        for (i, &x) in xs.iter().enumerate() {
            let id = j * xs.len() + i + 1;
            // LandXML escreve "norte leste cota".
            writeln!(
                t,
                "<P id=\"{id}\">{:.4} {:.4} {:.4}</P>",
                NORTE0 + y,
                LESTE0 + x,
                z(x, y)
            )
            .unwrap();
        }
    }
    t.push_str("</Pnts><Faces>\n");
    let n = xs.len();
    for j in 0..ys.len() - 1 {
        for i in 0..n - 1 {
            let a = j * n + i + 1;
            writeln!(t, "<F>{} {} {}</F>", a, a + 1, a + n + 1).unwrap();
            writeln!(t, "<F>{} {} {}</F>", a, a + n + 1, a + n).unwrap();
        }
    }
    t.push_str("</Faces></Definition></Surface>\n");
    t
}

/// Ponto de planta no texto do LandXML ("norte leste").
pub fn ponto_xml(x: f64, y: f64) -> String {
    format!("{:.6} {:.6}", NORTE0 + y, LESTE0 + x)
}

/// Grade com passo `passo` de `de` até `ate` (inclusive).
pub fn passos(de: f64, ate: f64, passo: f64) -> Vec<f64> {
    let n = ((ate - de) / passo).round() as usize;
    (0..=n).map(|i| de + passo * i as f64).collect()
}

/// Arquivo LandXML com as superfícies e os alinhamentos dados.
pub fn xml_arquivo(superficies: &[String], alinhamentos: &[String]) -> String {
    let mut t = String::from(
        "<?xml version=\"1.0\"?>\n<LandXML xmlns=\"http://www.landxml.org/schema/LandXML-1.2\" \
         version=\"1.2\">\n<Units><Metric areaUnit=\"squareMeter\" linearUnit=\"meter\" \
         volumeUnit=\"cubicMeter\"/></Units>\n<Surfaces>\n",
    );
    for s in superficies {
        t.push_str(s);
    }
    t.push_str("</Surfaces>\n<Alignments>\n");
    for a in alinhamentos {
        t.push_str(a);
    }
    t.push_str("</Alignments>\n</LandXML>\n");
    t
}

/// Executa o binário `trsul-civil` com os argumentos dados.
pub fn rodar_binario(args: &[&str]) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_trsul-civil"))
        .args(args)
        .output()
        .unwrap()
}

pub fn texto(saida: &[u8]) -> String {
    String::from_utf8(saida.to_vec()).unwrap()
}

/// Divide uma linha de CSV (separador `;`).
pub fn celulas(linha: &str) -> Vec<&str> {
    linha.split(';').collect()
}

/// Lê um número do CSV (vírgula decimal).
pub fn numero(celula: &str) -> f64 {
    celula.replace(',', ".").parse().unwrap()
}

/// Pasta temporária única por teste (processo e nome), apagada quando sai de escopo.
pub struct PastaTemporaria {
    pasta: PathBuf,
}

impl PastaTemporaria {
    /// Cria (vazia) `temp_dir/trsul-civil-teste-<processo>-<nome>`.
    pub fn nova(nome: &str) -> Self {
        let pasta =
            std::env::temp_dir().join(format!("trsul-civil-teste-{}-{nome}", std::process::id()));
        let _ = fs::remove_dir_all(&pasta);
        fs::create_dir_all(&pasta).unwrap();
        PastaTemporaria { pasta }
    }

    /// Caminho de um arquivo da pasta.
    pub fn caminho(&self, arquivo: &str) -> String {
        self.pasta.join(arquivo).to_string_lossy().into_owned()
    }

    /// Grava um arquivo na pasta e devolve o caminho.
    pub fn grava(&self, arquivo: &str, texto: &str) -> String {
        let caminho = self.caminho(arquivo);
        fs::write(&caminho, texto).unwrap();
        caminho
    }
}

impl Drop for PastaTemporaria {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.pasta);
    }
}

/// Um `projeto.txt` numa pasta temporária que some junto com este valor. Os caminhos do texto
/// devem ser absolutos (ou relativos à pasta temporária).
pub struct ProjetoTemporario {
    pasta: PastaTemporaria,
    /// Caminho do `projeto.txt`.
    pub caminho: String,
}

impl ProjetoTemporario {
    /// Grava outro arquivo na mesma pasta (por exemplo o LandXML) e devolve o caminho.
    pub fn grava(&self, arquivo: &str, texto: &str) -> String {
        self.pasta.grava(arquivo, texto)
    }
}

/// Grava um `projeto.txt` temporário (pasta única por teste) e devolve o guarda.
pub fn projeto_temporario(nome: &str, texto: &str) -> ProjetoTemporario {
    let pasta = PastaTemporaria::nova(nome);
    let caminho = pasta.grava("projeto.txt", texto);
    ProjetoTemporario { pasta, caminho }
}

/// Vazão (m³/s) de Manning num trapézio de fundo `b`, taludes `m1` e `m2` (H por V), com
/// lâmina `y`, rugosidade `n` e declividade `s`: Q = (1/n)·A·R^(2/3)·√S.
pub fn manning_trapezio(b: f64, m1: f64, m2: f64, y: f64, n: f64, s: f64) -> f64 {
    let area = y * (b + 0.5 * (m1 + m2) * y);
    let perimetro = b + y * ((1.0 + m1 * m1).sqrt() + (1.0 + m2 * m2).sqrt());
    area * (area / perimetro).powf(2.0 / 3.0) * s.sqrt() / n
}

/// Profundidade normal por bisseção (independente da crate de hidráulica).
pub fn profundidade_normal(b: f64, m1: f64, m2: f64, q: f64, n: f64, s: f64) -> f64 {
    let (mut a, mut c) = (0.0_f64, 100.0_f64);
    for _ in 0..200 {
        let meio = 0.5 * (a + c);
        if manning_trapezio(b, m1, m2, meio, n, s) < q {
            a = meio;
        } else {
            c = meio;
        }
    }
    0.5 * (a + c)
}

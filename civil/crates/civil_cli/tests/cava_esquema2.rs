//! Cava no esquema 2 (civil_cli): ida e volta do texto (E1), erros do esquema 2 (E3), `fonte =
//! desenho` na CLI (E4), superfícies prontas (E5), arco = cordas (E6) e a borda externa da malha
//! de uma cava (B1, B2). B1 e B2 ficam aqui porque precisam de `calcular_cava` (civil_secao).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use civil_base::{Material, Origem, Ponto2, Ponto3, Talude, TipoTalude};
use civil_cli::{
    CavaDefinicao, CorteDaCava, FonteSuperficieCava, calcular_cava_com_superficies,
    calcular_cava_definicao, executar,
};
use civil_secao::{ParametrosLado, Patamar, VerticePolilinha, cordas_da_polilinha};
use civil_superficie::{Tin, bordas_externas};

static CONTADOR: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn novo(nome: &str) -> Self {
        let id = CONTADOR.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!(
            "trsul-cli-cava2-{nome}-{}-{id}",
            std::process::id()
        ));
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

fn ler(texto: &str) -> CavaDefinicao {
    CavaDefinicao::ler(texto, Path::new(".")).unwrap()
}

fn erro_de(texto: &str) -> String {
    CavaDefinicao::ler(texto, Path::new("."))
        .expect_err("a definição devia ser recusada")
        .mensagem
}

/// Um patamar válido, para os textos de erro que só são checados depois dele.
const PATAMAR_BASE: &str = "patamar.1.cota = -5\npatamar.1.vertice = 0; 0\n\
patamar.1.vertice = 0; 20\npatamar.1.vertice = 10; 20\n";

fn bits(v: f64) -> u64 {
    v.to_bits()
}

fn mesma_fonte(a: &FonteSuperficieCava, b: &FonteSuperficieCava) -> bool {
    match (a, b) {
        (FonteSuperficieCava::Desenho { nome: x }, FonteSuperficieCava::Desenho { nome: y }) => {
            x == y
        }
        (
            FonteSuperficieCava::LandXml {
                arquivo: a1,
                nome: n1,
            },
            FonteSuperficieCava::LandXml {
                arquivo: a2,
                nome: n2,
            },
        ) => a1 == a2 && n1 == n2,
        (FonteSuperficieCava::Plano { cota: c1 }, FonteSuperficieCava::Plano { cota: c2 }) => {
            bits(*c1) == bits(*c2)
        }
        _ => false,
    }
}

/// Mesmo tipo, mesmo material e mesma razão H:V (esta bit a bit).
fn mesmo_talude_de(a: &Talude, b: &Talude) -> bool {
    a.tipo() == b.tipo() && a.material() == b.material() && bits(a.h_por_v()) == bits(b.h_por_v())
}

fn mesmo_talude(a: &ParametrosLado, b: &ParametrosLado) -> bool {
    mesmo_talude_de(&a.talude_rocha, &b.talude_rocha)
        && mesmo_talude_de(&a.talude_solo, &b.talude_solo)
        && mesmo_talude_de(&a.talude_aterro, &b.talude_aterro)
        && bits(a.bermas_rocha.altura) == bits(b.bermas_rocha.altura)
        && bits(a.bermas_rocha.largura) == bits(b.bermas_rocha.largura)
        && bits(a.bermas_solo.altura) == bits(b.bermas_solo.altura)
        && bits(a.bermas_solo.largura) == bits(b.bermas_solo.largura)
        && bits(a.largura_transicao) == bits(b.largura_transicao)
}

/// Igualdade campo a campo da definição, com os números comparados bit a bit. Não compara
/// `esquema` (a ida e volta grava sempre o esquema 2) nem `avisos`.
fn mesma_definicao(a: &CavaDefinicao, b: &CavaDefinicao) -> bool {
    let rocha_ok = match (&a.rocha, &b.rocha) {
        (None, None) => true,
        (Some(x), Some(y)) => mesma_fonte(x, y),
        _ => false,
    };
    let patamares_ok = a.patamares.len() == b.patamares.len()
        && a.patamares.iter().zip(&b.patamares).all(|(p, q)| {
            p.nome == q.nome
                && bits(p.cota) == bits(q.cota)
                && bits(p.regularizacao) == bits(q.regularizacao)
                && p.contorno.len() == q.contorno.len()
                && p.contorno
                    .iter()
                    .zip(&q.contorno)
                    .all(|(u, w)| bits(u.x) == bits(w.x) && bits(u.y) == bits(w.y))
        });
    let cortes_ok = a.cortes.len() == b.cortes.len()
        && a.cortes.iter().zip(&b.cortes).all(|(c, d)| {
            c.nome == d.nome
                && c.linha == d.linha
                && c.vertices.len() == d.vertices.len()
                && c.vertices
                    .iter()
                    .zip(&d.vertices)
                    .all(|(u, w)| bits(u.x) == bits(w.x) && bits(u.y) == bits(w.y))
        });
    a.nome == b.nome
        && mesma_fonte(&a.terreno, &b.terreno)
        && rocha_ok
        && bits(a.parametros.passo) == bits(b.parametros.passo)
        && bits(a.parametros.flecha) == bits(b.parametros.flecha)
        && bits(a.parametros.angulo_leque) == bits(b.parametros.angulo_leque)
        && bits(a.parametros.faixa_busca) == bits(b.parametros.faixa_busca)
        && mesmo_talude(&a.parametros.talude, &b.parametros.talude)
        && patamares_ok
        && a.polilinhas == b.polilinhas
        && cortes_ok
}

/// Terreno retangular de `x0..x1` por `y0..y1` em dois triângulos, com cota `z`.
fn tin_plano(x0: f64, y0: f64, x1: f64, y1: f64, z: f64) -> Tin {
    let pts = [
        Ponto3::novo(x0, y0, z),
        Ponto3::novo(x1, y0, z),
        Ponto3::novo(x1, y1, z),
        Ponto3::novo(x0, y1, z),
    ];
    Tin::de_triangulos(
        Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap(),
        &pts,
        &[[0, 1, 2], [0, 2, 3]],
    )
    .unwrap()
    .0
}

fn area_planta(laco: &[Ponto3]) -> f64 {
    let n = laco.len();
    let soma: f64 = (0..n)
        .map(|i| {
            let a = laco[i];
            let b = laco[(i + 1) % n];
            a.x * b.y - b.x * a.y
        })
        .sum();
    0.5 * soma.abs()
}

/// Cava C1 (retângulo 20 x 10, cota −5, terreno 0, talude 1:1, passo 2) do gabarito R1.
const C1: &str = "\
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

const E1_TEXTO: &str = "\
esquema = 2
nome = Casa de força
fonte = desenho
superficie.terreno = TN
superficie.rocha = Topo rocha
talude.solo = 1,25
talude.rocha = 0,5
talude.aterro = 2,25
berma.solo.altura = 2,0
berma.solo.largura = 3,0
berma.rocha.altura = 1,5
berma.rocha.largura = 4,0
largura_transicao = 0,123456789012345
passo = 2,5
flecha = 0,07
faixa_busca = 350

patamar.1.nome = fundo
patamar.1.cota = -5,0
patamar.1.regularizacao = 0,10
patamar.1.polilinha = 2a4
patamar.1.vertice = 7000000,123456789; 500000,987654321
patamar.1.vertice = 7000000,123456789; 500020,000000001
patamar.1.vertice = 7000010,000000002; 500020,000000001
patamar.1.vertice = 7000010,000000002; 500000,987654321
patamar.2.nome = meio
patamar.2.cota = -2,25
patamar.2.polilinha = 3F1
patamar.2.vertice = 7000002,5; 500002,5
patamar.2.vertice = 7000002,5; 500012,5
patamar.2.vertice = 7000007,5; 500012,5

corte.1.nome = A
corte.1.linha = 3f1
corte.1.vertice = 7000000; 500000
corte.1.vertice = 7000010; 500020
corte.2.nome = B
corte.2.vertice = 7000005,25; 500000
corte.2.vertice = 7000005,25; 500020
corte.2.vertice = 7000007,75; 500020
";

#[test]
fn e1_ida_e_volta_do_esquema_2_com_desenho_rocha_polilinhas_e_cortes() {
    let d = ler(E1_TEXTO);
    assert_eq!(d.esquema, 2);
    assert_eq!(
        d.polilinhas.get(1).cloned().flatten().as_deref(),
        Some("3F1")
    );
    let texto = d.escrever().unwrap();
    // número com vírgula e as casas que o f64 pede
    assert!(texto.contains("regularizacao = 0,1\n"), "{texto}");
    assert!(
        texto.contains("largura_transicao = 0,123456789012345\n"),
        "{texto}"
    );
    let d2 = ler(&texto);
    assert!(mesma_definicao(&d, &d2), "texto escrito:\n{texto}");
    assert_eq!(
        d2.escrever().unwrap(),
        texto,
        "a segunda escrita é igual à primeira"
    );
}

#[test]
fn e1_ida_e_volta_com_landxml_caminho_absoluto_e_rocha_plano() {
    let dir = TempDir::novo("e1-landxml");
    let arq = dir.0.join("terreno.xml");
    let texto = format!(
        "esquema = 2\nfonte = landxml\nlandxml = {}\nsuperficie.terreno = TN\nrocha.cota = -20,5\n\
         talude.solo = 1,0\ntalude.rocha = 0,25\npatamar.1.cota = -5\n\
         patamar.1.vertice = 0; 0\npatamar.1.vertice = 0; 20\npatamar.1.vertice = 10; 20\n",
        arq.display()
    );
    let d = ler(&texto);
    let d2 = ler(&d.escrever().unwrap());
    assert!(mesma_definicao(&d, &d2));
}

#[test]
fn e1_definicao_do_esquema_1_volta_como_esquema_2_com_os_mesmos_campos() {
    let d = ler(C1);
    assert_eq!(d.esquema, 1);
    let d2 = ler(&d.escrever().unwrap());
    assert_eq!(d2.esquema, 2);
    assert!(mesma_definicao(&d, &d2));
}

#[test]
fn e1_fonte_plano_com_rocha_plano_volta_igual() {
    let texto = "esquema = 2\nfonte = plano\nterreno.cota = 0\nrocha.cota = -20\ntalude.solo = 1\n\
                 talude.rocha = 0,25\npatamar.1.cota = -5\npatamar.1.vertice = 0; 0\npatamar.1.vertice = 0; 20\n\
                 patamar.1.vertice = 10; 20\n";
    let d = ler(texto);
    assert!(mesma_definicao(&d, &ler(&d.escrever().unwrap())));
}

#[test]
fn e3_polilinha_sem_esquema_2_cita_a_linha() {
    let msg = erro_de(
        "terreno.cota = 0\ntalude.solo = 1\npatamar.1.cota = -5\npatamar.1.polilinha = 2A4\n\
         patamar.1.vertice = 0; 0\npatamar.1.vertice = 0; 20\npatamar.1.vertice = 10; 20\n",
    );
    assert_eq!(msg, "linha 4: `patamar.1.polilinha` exige `esquema = 2`");
}

#[test]
fn e3_nome_e_corte_sem_esquema_2_citam_a_linha() {
    let msg = erro_de(&format!("nome = Cava\nterreno.cota = 0\n{PATAMAR_BASE}"));
    assert_eq!(msg, "linha 1: `nome` exige `esquema = 2`");
    let msg = erro_de(&format!(
        "terreno.cota = 0\ncorte.1.nome = A\n{PATAMAR_BASE}"
    ));
    assert_eq!(msg, "linha 2: `corte.1.nome` exige `esquema = 2`");
}

#[test]
fn e3_fonte_desenho_com_landxml_cita_a_linha() {
    let msg = erro_de(&format!(
        "esquema = 2\nfonte = desenho\nlandxml = x.xml\nsuperficie.terreno = TN\ntalude.solo = 1\n{PATAMAR_BASE}"
    ));
    assert_eq!(msg, "linha 3: `fonte = desenho` proíbe `landxml`");
}

#[test]
fn e3_fonte_desenho_sem_superficie_terreno_e_fonte_invalida() {
    let msg = erro_de(&format!(
        "esquema = 2\nfonte = desenho\ntalude.solo = 1\n{PATAMAR_BASE}"
    ));
    assert_eq!(msg, "linha 2: `fonte = desenho` exige `superficie.terreno`");
    let msg = erro_de("esquema = 2\nfonte = outra\n");
    assert!(msg.contains("linha 2"), "{msg}");
    let msg = erro_de("esquema = 3\n");
    assert!(msg.contains("linha 1") && msg.contains("1` ou `2"), "{msg}");
}

#[test]
fn e3_handle_invalido_cita_a_linha_e_aceita_16_digitos() {
    let base = "esquema = 2\nterreno.cota = 0\ntalude.solo = 1\npatamar.1.cota = -5\n\
                patamar.1.vertice = 0; 0\npatamar.1.vertice = 0; 20\npatamar.1.vertice = 10; 20\n";
    let msg = erro_de(&format!("{base}patamar.1.polilinha = XYZ\n"));
    assert!(
        msg.starts_with("linha 8: `patamar.1.polilinha` deve ser um handle"),
        "{msg}"
    );
    let msg = erro_de(&format!("{base}patamar.1.polilinha = 12345678901234567\n"));
    assert!(msg.starts_with("linha 8:"), "{msg}");
    // 16 dígitos é o máximo e vale
    let d = ler(&format!("{base}patamar.1.polilinha = fffffffffffffffe\n"));
    assert_eq!(
        d.polilinhas.first().cloned().flatten().as_deref(),
        Some("FFFFFFFFFFFFFFFE")
    );
}

#[test]
fn e3_corte_com_um_vertice_cita_o_nome() {
    let msg = erro_de(
        "esquema = 2\nterreno.cota = 0\ntalude.solo = 1\npatamar.1.cota = -5\n\
         patamar.1.vertice = 0; 0\npatamar.1.vertice = 0; 20\npatamar.1.vertice = 10; 20\n\
         corte.1.nome = A\ncorte.1.vertice = 1; 1\n",
    );
    assert_eq!(
        msg,
        "corte 1: são necessários pelo menos 2 vértices (`corte.1.vertice`)"
    );
}

#[test]
fn e3_nome_de_corte_repetido_e_recusado() {
    let msg = erro_de(
        "esquema = 2\nterreno.cota = 0\ntalude.solo = 1\npatamar.1.cota = -5\n\
         patamar.1.vertice = 0; 0\npatamar.1.vertice = 0; 20\npatamar.1.vertice = 10; 20\n\
         corte.1.nome = A\ncorte.1.vertice = 1; 1\ncorte.1.vertice = 2; 2\n\
         corte.2.nome = A\ncorte.2.vertice = 1; 1\ncorte.2.vertice = 2; 2\n",
    );
    assert_eq!(msg, "nome de corte repetido: «A» (corte.1 e corte.2)");
}

#[test]
fn e3_cortes_com_lacuna_sao_recusados() {
    let msg = erro_de(
        "esquema = 2\nterreno.cota = 0\ntalude.solo = 1\npatamar.1.cota = -5\n\
         patamar.1.vertice = 0; 0\npatamar.1.vertice = 0; 20\npatamar.1.vertice = 10; 20\n\
         corte.2.nome = B\ncorte.2.vertice = 1; 1\ncorte.2.vertice = 2; 2\n",
    );
    assert!(
        msg.contains("esperado `corte.1`, encontrado `corte.2`"),
        "{msg}"
    );
}

#[test]
fn e4_fonte_desenho_na_cli_sai_com_erro_de_dados() {
    let dir = TempDir::novo("e4");
    let texto = "esquema = 2\nfonte = desenho\nsuperficie.terreno = TN\ntalude.solo = 1\n\
                 patamar.1.cota = -5\npatamar.1.vertice = 0; 0\npatamar.1.vertice = 0; 20\n\
                 patamar.1.vertice = 10; 20\n";
    let arq = dir.escrever("desenho.cava", texto);
    let saida = executar(&s(&["cava", arq.to_str().unwrap()]));
    assert_eq!(saida.codigo, 1);
    assert!(
        saida
            .stderr
            .contains("`fonte = desenho` só vale dentro do CAD (TRS_CAVA)"),
        "stderr: {}",
        saida.stderr
    );
}

#[test]
fn e5_superficies_prontas_dao_o_gabarito_do_c1() {
    let def = ler(C1);
    let terreno = tin_plano(-250.0, -250.0, 270.0, 270.0, 0.0);
    let res = calcular_cava_com_superficies(&def, terreno, None, 2.0).unwrap();
    // medido com o leque de 3° (16/12/2026); antes, leque pela flecha 0,05: 1879,410
    assert!((res.relatorio.volumes.corte_total - 1_880.839_890_607_359).abs() <= 0.001);
    // o mesmo caminho pela leitura do terreno plano dá o mesmo volume
    let pelo_arquivo = calcular_cava_definicao(&def, 2.0).unwrap();
    assert!(
        (res.relatorio.volumes.corte_total - pelo_arquivo.relatorio.volumes.corte_total).abs()
            <= 1e-6
    );
}

/// Os 15 vértices de A1 (retângulo 20 x 10 com semicírculo para fora no lado x = 20), já em
/// cordas, digitados como `N; E` e gerados em Python com 12 casas decimais.
const ARCO_DIGITADO: &str = "\
patamar.1.vertice = 0.000000000000; 0.000000000000
patamar.1.vertice = 0.000000000000; 20.000000000000
patamar.1.vertice = 0.170370868555; 21.294095225513
patamar.1.vertice = 0.669872981078; 22.500000000000
patamar.1.vertice = 1.464466094067; 23.535533905933
patamar.1.vertice = 2.500000000000; 24.330127018922
patamar.1.vertice = 3.705904774487; 24.829629131445
patamar.1.vertice = 5.000000000000; 25.000000000000
patamar.1.vertice = 6.294095225513; 24.829629131445
patamar.1.vertice = 7.500000000000; 24.330127018922
patamar.1.vertice = 8.535533905933; 23.535533905933
patamar.1.vertice = 9.330127018922; 22.500000000000
patamar.1.vertice = 9.829629131445; 21.294095225513
patamar.1.vertice = 10.000000000000; 20.000000000000
patamar.1.vertice = 10.000000000000; 0.000000000000
";

#[test]
fn e6_arco_convertido_em_cordas_da_o_mesmo_volume_que_o_poligono_digitado() {
    let cabecalho = "terreno.cota = 0\ntalude.solo = 1\npasso = 2\nflecha = 0,05\n\
                     patamar.1.nome = cava\npatamar.1.cota = -5\n";
    // o retângulo com o lado x = 20 em arco (bulge 1), convertido pela mesma função da leitura
    let vs = [
        VerticePolilinha {
            ponto: Ponto2::novo(0.0, 0.0),
            bulge: 0.0,
        },
        VerticePolilinha {
            ponto: Ponto2::novo(20.0, 0.0),
            bulge: 1.0,
        },
        VerticePolilinha {
            ponto: Ponto2::novo(20.0, 10.0),
            bulge: 0.0,
        },
        VerticePolilinha {
            ponto: Ponto2::novo(0.0, 10.0),
            bulge: 0.0,
        },
    ];
    let arco = cordas_da_polilinha(&vs, true, 0.05).unwrap();
    assert_eq!(arco.len(), 15);
    let mut def_arco = ler(&format!(
        "{cabecalho}patamar.1.vertice = 0; 0\npatamar.1.vertice = 0; 20\npatamar.1.vertice = 10; 20\n"
    ));
    def_arco.patamares = vec![Patamar::novo("cava", arco, -5.0)];
    let def_digitado = ler(&format!("{cabecalho}{ARCO_DIGITADO}"));
    assert_eq!(def_digitado.patamares[0].contorno.len(), 15);

    let a = calcular_cava_definicao(&def_arco, 2.0).unwrap();
    let b = calcular_cava_definicao(&def_digitado, 2.0).unwrap();
    let va = a.relatorio.volumes.corte_total;
    let vb = b.relatorio.volumes.corte_total;
    assert!(
        (va - vb).abs() <= 1e-9 * vb.abs(),
        "arco {va} digitado {vb}"
    );
}

#[test]
fn b1_borda_externa_do_c1_e_um_laco_de_area_577() {
    let res = calcular_cava_definicao(&ler(C1), 2.0).unwrap();
    let laços = bordas_externas(res.cava.escavacao()).expect("sem junção na borda");
    assert_eq!(laços.len(), 1);
    let area = area_planta(&laços[0]);
    // medido com o leque de 3° (16/12/2026); antes, leque pela flecha 0,05: 577,645713530756
    // (conta à mão em 577,6457135307562), com ±1e-6
    assert!((area - 578.503_934_364_416).abs() <= 1e-6, "área {area}");
}

#[test]
fn b2_dois_patamares_separados_dao_dois_lacos_de_mesma_area() {
    let texto = "\
terreno.cota = 0
talude.solo = 1,0
passo = 2,0
patamar.1.nome = a
patamar.1.cota = -5,0
patamar.1.vertice = 0,0; 0,0
patamar.1.vertice = 0,0; 20,0
patamar.1.vertice = 10,0; 20,0
patamar.1.vertice = 10,0; 0,0
patamar.2.nome = b
patamar.2.cota = -5,0
patamar.2.vertice = 0,0; 100,0
patamar.2.vertice = 0,0; 120,0
patamar.2.vertice = 10,0; 120,0
patamar.2.vertice = 10,0; 100,0
";
    let res = calcular_cava_definicao(&ler(texto), 2.0).unwrap();
    let laços = bordas_externas(res.cava.escavacao()).expect("sem junção na borda");
    assert_eq!(laços.len(), 2);
    let (a1, a2) = (area_planta(&laços[0]), area_planta(&laços[1]));
    assert!((a1 - a2).abs() <= 1e-6 * a1.abs(), "{a1} e {a2}");
}

#[test]
fn e1_campos_fora_do_padrao_conferem_com_valores_literais() {
    let d = ler(E1_TEXTO);
    assert_eq!(d.esquema, 2);
    assert_eq!(d.nome.as_deref(), Some("Casa de força"));
    assert!(matches!(&d.terreno, FonteSuperficieCava::Desenho { nome } if nome == "TN"));
    assert!(matches!(
        &d.rocha,
        Some(FonteSuperficieCava::Desenho { nome }) if nome == "Topo rocha"
    ));
    let p = &d.parametros;
    assert_eq!(bits(p.passo), bits(2.5));
    assert_eq!(bits(p.flecha), bits(0.07));
    assert_eq!(bits(p.faixa_busca), bits(350.0));
    let t = &p.talude;
    assert_eq!(bits(t.talude_solo.h_por_v()), bits(1.25));
    assert_eq!(bits(t.talude_rocha.h_por_v()), bits(0.5));
    assert_eq!(bits(t.talude_aterro.h_por_v()), bits(2.25));
    assert_eq!(bits(t.bermas_solo.altura), bits(2.0));
    assert_eq!(bits(t.bermas_solo.largura), bits(3.0));
    assert_eq!(bits(t.bermas_rocha.altura), bits(1.5));
    assert_eq!(bits(t.bermas_rocha.largura), bits(4.0));
    assert_eq!(bits(t.largura_transicao), bits(0.123_456_789_012_345));
    // patamares: nome, cota, regularização e contorno (x = E, y = N)
    assert_eq!(d.patamares.len(), 2);
    let fundo = &d.patamares[0];
    assert_eq!(fundo.nome, "fundo");
    assert_eq!(bits(fundo.cota), bits(-5.0));
    assert_eq!(bits(fundo.regularizacao), bits(0.1));
    assert_eq!(fundo.contorno.len(), 4);
    assert_eq!(bits(fundo.contorno[0].x), bits(500_000.987_654_321));
    assert_eq!(bits(fundo.contorno[0].y), bits(7_000_000.123_456_789));
    assert_eq!(bits(fundo.contorno[1].x), bits(500_020.000_000_001));
    assert_eq!(bits(fundo.contorno[2].y), bits(7_000_010.000_000_002));
    let meio = &d.patamares[1];
    assert_eq!(meio.nome, "meio");
    assert_eq!(bits(meio.cota), bits(-2.25));
    assert_eq!(bits(meio.regularizacao), bits(0.0));
    assert_eq!(meio.contorno.len(), 3);
    assert_eq!(bits(meio.contorno[2].x), bits(500_012.5));
    assert_eq!(bits(meio.contorno[2].y), bits(7_000_007.5));
    // handles: «2a4» gravado em maiúsculas; a linha do corte também
    assert_eq!(
        d.polilinhas,
        vec![Some("2A4".to_owned()), Some("3F1".to_owned())]
    );
    // cortes: A com linha e 2 vértices; B sem linha e 3 vértices
    assert_eq!(d.cortes.len(), 2);
    let a = &d.cortes[0];
    assert_eq!(a.nome, "A");
    assert_eq!(a.linha.as_deref(), Some("3F1"));
    assert_eq!(a.vertices.len(), 2);
    assert_eq!(bits(a.vertices[1].x), bits(500_020.0));
    assert_eq!(bits(a.vertices[1].y), bits(7_000_010.0));
    let b = &d.cortes[1];
    assert_eq!(b.nome, "B");
    assert_eq!(b.linha, None);
    assert_eq!(b.vertices.len(), 3);
    assert_eq!(bits(b.vertices[2].y), bits(7_000_007.75));
}

#[test]
fn e1_escrever_grava_cada_chave_esperada() {
    let texto = ler(E1_TEXTO).escrever().unwrap();
    let esperadas = [
        "esquema = 2\n",
        "nome = Casa de força\n",
        "fonte = desenho\n",
        "superficie.terreno = TN\n",
        "superficie.rocha = Topo rocha\n",
        "talude.solo = 1,25\n",
        "talude.rocha = 0,5\n",
        "talude.aterro = 2,25\n",
        "berma.solo.altura = 2\n",
        "berma.solo.largura = 3\n",
        "berma.rocha.altura = 1,5\n",
        "berma.rocha.largura = 4\n",
        "largura_transicao = 0,123456789012345\n",
        "passo = 2,5\n",
        "flecha = 0,07\n",
        "faixa_busca = 350\n",
        "patamar.1.nome = fundo\n",
        "patamar.1.cota = -5\n",
        "patamar.1.regularizacao = 0,1\n",
        "patamar.1.polilinha = 2A4\n",
        "patamar.1.vertice = 7000000,123456789; 500000,987654321\n",
        "patamar.2.nome = meio\n",
        "patamar.2.cota = -2,25\n",
        "patamar.2.polilinha = 3F1\n",
        "corte.1.nome = A\n",
        "corte.1.linha = 3F1\n",
        "corte.1.vertice = 7000000; 500000\n",
        "corte.2.nome = B\n",
        "corte.2.vertice = 7000005,25; 500000\n",
    ];
    for linha in esperadas {
        assert!(texto.contains(linha), "falta «{linha}» no texto:\n{texto}");
    }
    assert!(
        !texto.contains("landxml ="),
        "terreno do desenho não tem LandXML"
    );
}

#[test]
fn e1_landxml_com_caminho_absoluto_campo_a_campo() {
    let dir = TempDir::novo("e1-lx");
    let caminho = dir.0.join("terreno.xml").display().to_string();
    let texto = format!(
        "esquema = 2\nnome = Cava LX\nfonte = landxml\nlandxml = {caminho}\n\
         superficie.terreno = TN-LX\nsuperficie.rocha = Rocha LX\ntalude.solo = 1,5\n\
         talude.rocha = 0,25\ntalude.aterro = 1,75\nberma.solo.altura = 1\nberma.solo.largura = 2\n\
         passo = 1,5\nflecha = 0,03\nfaixa_busca = 120\n\n\
         patamar.1.nome = Cava LX\npatamar.1.cota = -3,5\n\
         patamar.1.vertice = 0; 0\npatamar.1.vertice = 0; 20\npatamar.1.vertice = 10; 20\n"
    );
    let d = ler(&texto);
    assert_eq!(d.nome.as_deref(), Some("Cava LX"));
    match &d.terreno {
        FonteSuperficieCava::LandXml { arquivo, nome } => {
            assert_eq!(arquivo.display().to_string(), caminho);
            assert_eq!(nome, "TN-LX");
        }
        outra => panic!("terreno deveria ser LandXML, veio {outra:?}"),
    }
    match &d.rocha {
        Some(FonteSuperficieCava::LandXml { arquivo, nome }) => {
            assert_eq!(arquivo.display().to_string(), caminho);
            assert_eq!(nome, "Rocha LX");
        }
        outra => panic!("rocha deveria ser LandXML, veio {outra:?}"),
    }
    assert_eq!(bits(d.parametros.talude.talude_solo.h_por_v()), bits(1.5));
    assert_eq!(bits(d.parametros.talude.talude_rocha.h_por_v()), bits(0.25));
    assert_eq!(
        bits(d.parametros.talude.talude_aterro.h_por_v()),
        bits(1.75)
    );
    assert_eq!(bits(d.parametros.talude.bermas_solo.largura), bits(2.0));
    assert_eq!(bits(d.parametros.passo), bits(1.5));
    assert_eq!(bits(d.parametros.flecha), bits(0.03));
    assert_eq!(bits(d.parametros.faixa_busca), bits(120.0));
    assert_eq!(bits(d.patamares[0].cota), bits(-3.5));
    let escrito = d.escrever().unwrap();
    assert!(
        escrito.contains(&format!("landxml = {caminho}\n")),
        "{escrito}"
    );
    assert!(
        escrito.contains("superficie.rocha = Rocha LX\n"),
        "{escrito}"
    );
    assert!(mesma_definicao(&d, &ler(&escrito)));
}

#[test]
fn e1_plano_por_cota_campo_a_campo() {
    let texto = "esquema = 2\nnome = Plano\nfonte = plano\nterreno.cota = 12,5\nrocha.cota = -20\n\
                 talude.solo = 1\ntalude.rocha = 0,25\ntalude.aterro = 2\nberma.rocha.altura = 2\n\
                 berma.rocha.largura = 2,5\npasso = 2\nflecha = 0,04\nfaixa_busca = 300\n\n\
                 patamar.1.nome = P um\npatamar.1.cota = -5\npatamar.1.regularizacao = 0,3\n\
                 patamar.1.vertice = 1; 2\npatamar.1.vertice = 3; 4\npatamar.1.vertice = 5; 6\n\n\
                 corte.1.nome = Corte um\ncorte.1.vertice = 1; 2\ncorte.1.vertice = 3; 4\n";
    let d = ler(texto);
    assert!(matches!(
        &d.terreno,
        FonteSuperficieCava::Plano { cota } if bits(*cota) == bits(12.5)
    ));
    assert!(matches!(
        &d.rocha,
        Some(FonteSuperficieCava::Plano { cota }) if bits(*cota) == bits(-20.0)
    ));
    assert_eq!(bits(d.parametros.talude.talude_aterro.h_por_v()), bits(2.0));
    assert_eq!(bits(d.parametros.talude.bermas_rocha.altura), bits(2.0));
    assert_eq!(bits(d.parametros.talude.bermas_rocha.largura), bits(2.5));
    assert_eq!(bits(d.parametros.faixa_busca), bits(300.0));
    assert_eq!(d.patamares[0].nome, "P um");
    assert_eq!(bits(d.patamares[0].regularizacao), bits(0.3));
    // vértice «3; 4» é N = 3, E = 4
    assert_eq!(bits(d.patamares[0].contorno[1].x), bits(4.0));
    assert_eq!(bits(d.patamares[0].contorno[1].y), bits(3.0));
    assert_eq!(d.cortes[0].nome, "Corte um");
    let escrito = d.escrever().unwrap();
    for linha in [
        "fonte = plano\n",
        "terreno.cota = 12,5\n",
        "rocha.cota = -20\n",
        "corte.1.nome = Corte um\n",
        "patamar.1.nome = P um\n",
    ] {
        assert!(escrito.contains(linha), "falta «{linha}»:\n{escrito}");
    }
    assert!(mesma_definicao(&d, &ler(&escrito)));
}

// ---- recusas do `escrever` (P2): uma por caso, conferindo um trecho da mensagem ----

/// Definição mínima válida (terreno por cota, um patamar), para trocar um campo por vez.
const MINIMA: &str = "esquema = 2\nterreno.cota = 0\ntalude.solo = 1\n";

fn def_minima() -> CavaDefinicao {
    ler(&format!("{MINIMA}{PATAMAR_BASE}"))
}

fn recusa(d: &CavaDefinicao) -> String {
    d.escrever()
        .expect_err("o escrever devia recusar a definição")
        .mensagem
}

#[test]
fn escrever_recusa_desenho_com_rocha_por_cota() {
    let mut d = def_minima();
    d.terreno = FonteSuperficieCava::Desenho { nome: "TN".into() };
    d.rocha = Some(FonteSuperficieCava::Plano { cota: -20.0 });
    let m = recusa(&d);
    assert!(m.contains("`fonte = desenho` proíbe `rocha.cota`"), "{m}");
}

#[test]
fn escrever_recusa_plano_com_rocha_do_desenho() {
    let mut d = def_minima();
    d.rocha = Some(FonteSuperficieCava::Desenho {
        nome: "Rocha".into(),
    });
    let m = recusa(&d);
    assert!(
        m.contains("`fonte = plano` proíbe `superficie.rocha`"),
        "{m}"
    );
}

#[test]
fn escrever_recusa_plano_com_rocha_de_landxml() {
    let mut d = def_minima();
    d.rocha = Some(FonteSuperficieCava::LandXml {
        arquivo: PathBuf::from("/tmp/x.xml"),
        nome: "Rocha".into(),
    });
    let m = recusa(&d);
    assert!(m.contains("`fonte = plano` proíbe `landxml`"), "{m}");
}

#[test]
fn escrever_recusa_desenho_com_rocha_de_landxml() {
    let mut d = def_minima();
    d.terreno = FonteSuperficieCava::Desenho { nome: "TN".into() };
    d.rocha = Some(FonteSuperficieCava::LandXml {
        arquivo: PathBuf::from("/tmp/x.xml"),
        nome: "Rocha".into(),
    });
    let m = recusa(&d);
    assert!(m.contains("`fonte = desenho` proíbe `landxml`"), "{m}");
}

#[test]
fn escrever_recusa_landxml_com_rocha_do_desenho() {
    let mut d = def_minima();
    d.terreno = FonteSuperficieCava::LandXml {
        arquivo: PathBuf::from("/tmp/x.xml"),
        nome: "TN".into(),
    };
    d.rocha = Some(FonteSuperficieCava::Desenho {
        nome: "Rocha".into(),
    });
    let m = recusa(&d);
    assert!(
        m.contains("`superficie.rocha` do desenho não combina"),
        "{m}"
    );
}

#[test]
fn escrever_recusa_terreno_e_rocha_em_landxml_diferentes() {
    let mut d = def_minima();
    d.terreno = FonteSuperficieCava::LandXml {
        arquivo: PathBuf::from("/tmp/a.xml"),
        nome: "TN".into(),
    };
    d.rocha = Some(FonteSuperficieCava::LandXml {
        arquivo: PathBuf::from("/tmp/b.xml"),
        nome: "Rocha".into(),
    });
    let m = recusa(&d);
    assert!(m.contains("LandXML diferentes"), "{m}");
    assert!(m.contains("/tmp/a.xml") && m.contains("/tmp/b.xml"), "{m}");
}

#[test]
fn escrever_recusa_nome_da_cava_com_quebra_de_linha() {
    let mut d = def_minima();
    d.nome = Some("x\nlandxml = y".into());
    let m = recusa(&d);
    assert!(
        m.contains("`nome` da cava não pode ter quebra de linha"),
        "{m}"
    );
}

#[test]
fn escrever_recusa_nome_da_cava_com_retorno_de_carro() {
    let mut d = def_minima();
    d.nome = Some("a\rb".into());
    let m = recusa(&d);
    assert!(m.contains("quebra de linha"), "{m}");
}

#[test]
fn escrever_recusa_nome_da_cava_vazio() {
    let mut d = def_minima();
    d.nome = Some(String::new());
    let m = recusa(&d);
    assert!(m.contains("`nome` da cava não pode ser vazio"), "{m}");
}

#[test]
fn escrever_recusa_nome_com_espaco_nas_pontas() {
    let mut d = def_minima();
    d.nome = Some(" cava ".into());
    let m = recusa(&d);
    assert!(
        m.contains("`nome` da cava não pode ter espaço no começo ou no fim"),
        "{m}"
    );
}

#[test]
fn escrever_recusa_nome_de_patamar_com_retorno_de_carro() {
    let mut d = def_minima();
    d.patamares[0].nome = "fundo\r".into();
    let m = recusa(&d);
    assert!(
        m.contains("`patamar.1.nome` não pode ter quebra de linha"),
        "{m}"
    );
}

#[test]
fn escrever_recusa_nome_de_corte_vazio() {
    let mut d = def_minima();
    d.cortes.push(CorteDaCava {
        nome: String::new(),
        linha: None,
        vertices: vec![Ponto2::novo(0.0, 0.0), Ponto2::novo(1.0, 1.0)],
    });
    let m = recusa(&d);
    assert!(m.contains("`corte.1.nome` não pode ser vazio"), "{m}");
}

#[test]
fn escrever_recusa_nome_de_superficie_do_desenho_com_espaco() {
    let mut d = def_minima();
    d.terreno = FonteSuperficieCava::Desenho { nome: "TN ".into() };
    let m = recusa(&d);
    assert!(m.contains("`superficie.terreno`"), "{m}");
    assert!(m.contains("espaço no começo ou no fim"), "{m}");
}

#[test]
fn escrever_recusa_handle_em_minusculas() {
    let mut d = def_minima();
    d.polilinhas = vec![Some("abc".into())];
    let m = recusa(&d);
    assert!(
        m.contains(
            "`patamar.1.polilinha` deve ser um handle hexadecimal de 1 a 16 dígitos, em maiúsculas"
        ),
        "{m}"
    );
}

#[test]
fn escrever_recusa_handle_com_17_digitos() {
    let mut d = def_minima();
    d.polilinhas = vec![Some("1".repeat(17))];
    let m = recusa(&d);
    assert!(m.contains("1 a 16 dígitos"), "{m}");
}

#[test]
fn escrever_recusa_handle_de_linha_do_corte_que_nao_e_hexadecimal() {
    let mut d = def_minima();
    d.cortes.push(CorteDaCava {
        nome: "A".into(),
        linha: Some("XYZ".into()),
        vertices: vec![Ponto2::novo(0.0, 0.0), Ponto2::novo(1.0, 1.0)],
    });
    let m = recusa(&d);
    assert!(m.contains("`corte.1.linha` deve ser um handle"), "{m}");
}

#[test]
fn escrever_recusa_corte_com_um_vertice() {
    let mut d = def_minima();
    d.cortes.push(CorteDaCava {
        nome: "A".into(),
        linha: None,
        vertices: vec![Ponto2::novo(0.0, 0.0)],
    });
    let m = recusa(&d);
    assert!(
        m.contains("corte 1: são necessários pelo menos 2 vértices"),
        "{m}"
    );
}

#[test]
fn escrever_recusa_nome_de_corte_repetido() {
    let mut d = def_minima();
    let c = CorteDaCava {
        nome: "A".into(),
        linha: None,
        vertices: vec![Ponto2::novo(0.0, 0.0), Ponto2::novo(1.0, 1.0)],
    };
    d.cortes = vec![c.clone(), c];
    let m = recusa(&d);
    assert!(m.contains("nome de corte repetido: «A»"), "{m}");
}

#[test]
fn escrever_recusa_nome_de_patamar_repetido() {
    let mut d = def_minima();
    let copia = d.patamares[0].clone();
    d.patamares.push(copia);
    d.polilinhas.push(None);
    let m = recusa(&d);
    assert!(m.contains("nome de patamar repetido"), "{m}");
}

#[test]
fn escrever_recusa_handles_de_polilinha_diferentes_dos_patamares() {
    let mut d = def_minima();
    d.polilinhas = vec![None, None];
    let m = recusa(&d);
    assert!(m.contains("um por patamar"), "{m}");
}

#[test]
fn escrever_recusa_numero_nao_finito() {
    let mut d = def_minima();
    d.patamares[0].cota = f64::NAN;
    let m = recusa(&d);
    assert!(m.contains("`patamar.1.cota` não é um número finito"), "{m}");
}

#[test]
fn escrever_recusa_patamar_com_menos_de_tres_vertices() {
    let mut d = def_minima();
    d.patamares[0].contorno.truncate(2);
    let m = recusa(&d);
    assert!(
        m.contains("patamar 1: são necessários pelo menos 3 vértices"),
        "{m}"
    );
}

#[test]
fn escrever_recusa_berma_so_com_altura() {
    let mut d = def_minima();
    d.parametros.talude.bermas_rocha.altura = 2.0;
    let m = recusa(&d);
    assert!(
        m.contains("`berma.rocha.altura` e `berma.rocha.largura` devem ser informadas juntas"),
        "{m}"
    );
}

#[test]
fn escrever_recusa_caminho_de_landxml_com_espaco_nas_pontas() {
    let mut d = def_minima();
    d.terreno = FonteSuperficieCava::LandXml {
        arquivo: PathBuf::from(" /tmp/x.xml"),
        nome: "TN".into(),
    };
    let m = recusa(&d);
    assert!(
        m.contains("o caminho do LandXML não pode ter espaço"),
        "{m}"
    );
}

/// Troca um campo da definição por um valor (usada na tabela de números não finitos).
type Ajuste = fn(&mut CavaDefinicao, f64);

/// Corte de dois vértices, o primeiro em `(x, y)`.
fn corte_com_vertice(x: f64, y: f64) -> CorteDaCava {
    CorteDaCava {
        nome: "A".into(),
        linha: None,
        vertices: vec![Ponto2::novo(x, y), Ponto2::novo(1.0, 1.0)],
    }
}

#[test]
fn escrever_recusa_cada_numero_nao_finito_com_o_campo_na_mensagem() {
    // V9 (±inf aceito), V10 (vértice), V18 (passo) e V19 (cota de plano). NaN, +inf e −inf em
    // cada campo numérico que `escrever` confere com `finito`. Os taludes não entram: `Talude`
    // já recusa valor não finito ao ser criado.
    let campos: [(&str, Ajuste); 16] = [
        ("passo", |d, v| d.parametros.passo = v),
        ("flecha", |d, v| d.parametros.flecha = v),
        ("faixa_busca", |d, v| d.parametros.faixa_busca = v),
        ("largura_transicao", |d, v| {
            d.parametros.talude.largura_transicao = v
        }),
        ("berma.solo.altura", |d, v| {
            d.parametros.talude.bermas_solo.altura = v
        }),
        ("berma.solo.largura", |d, v| {
            d.parametros.talude.bermas_solo.largura = v
        }),
        ("berma.rocha.altura", |d, v| {
            d.parametros.talude.bermas_rocha.altura = v
        }),
        ("berma.rocha.largura", |d, v| {
            d.parametros.talude.bermas_rocha.largura = v
        }),
        ("terreno.cota", |d, v| {
            d.terreno = FonteSuperficieCava::Plano { cota: v }
        }),
        ("rocha.cota", |d, v| {
            d.rocha = Some(FonteSuperficieCava::Plano { cota: v })
        }),
        ("patamar.1.cota", |d, v| d.patamares[0].cota = v),
        ("patamar.1.regularizacao", |d, v| {
            d.patamares[0].regularizacao = v
        }),
        ("patamar.1.vertice", |d, v| d.patamares[0].contorno[0].x = v),
        ("patamar.1.vertice", |d, v| d.patamares[0].contorno[0].y = v),
        ("corte.1.vertice", |d, v| {
            d.cortes = vec![corte_com_vertice(v, 0.0)]
        }),
        ("corte.1.vertice", |d, v| {
            d.cortes = vec![corte_com_vertice(0.0, v)]
        }),
    ];
    for (campo, ajusta) in campos {
        for valor in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut d = def_minima();
            ajusta(&mut d, valor);
            let m = recusa(&d);
            assert!(
                m.contains(&format!("`{campo}` não é um número finito")),
                "{campo} = {valor}: {m}"
            );
        }
    }
}

#[test]
fn escrever_recusa_handle_vazio() {
    // V5: `Some("")` saía como `patamar.1.polilinha = ` e a releitura recusava
    let mut d = def_minima();
    d.polilinhas = vec![Some(String::new())];
    let m = recusa(&d);
    assert!(
        m.contains(
            "`patamar.1.polilinha` deve ser um handle hexadecimal de 1 a 16 dígitos, em maiúsculas"
        ),
        "{m}"
    );
}

#[test]
fn escrever_recusa_menos_handles_que_patamares() {
    // V11: sem nenhum handle, a lista saía vazia e relia como `[None]`
    let mut d = def_minima();
    d.polilinhas = Vec::new();
    let m = recusa(&d);
    assert!(
        m.contains("há 0 handle(s) de polilinha para 1 patamar(es): um por patamar"),
        "{m}"
    );
}

#[test]
fn escrever_recusa_berma_do_solo_so_com_altura_ou_so_com_largura() {
    // V12: a regra da berma só valia para a rocha
    let mut d = def_minima();
    d.parametros.talude.bermas_solo.altura = 2.0;
    let m = recusa(&d);
    assert!(
        m.contains("`berma.solo.altura` e `berma.solo.largura` devem ser informadas juntas"),
        "{m}"
    );
    let mut d = def_minima();
    d.parametros.talude.bermas_solo.largura = 2.0;
    let m = recusa(&d);
    assert!(
        m.contains("`berma.solo.altura` e `berma.solo.largura` devem ser informadas juntas"),
        "{m}"
    );
}

#[test]
fn escrever_recusa_rocha_com_nome_com_espaco_ou_cota_nao_finita() {
    // V13: a rocha não passava pela validação do terreno
    let mut d = def_minima();
    d.terreno = FonteSuperficieCava::Desenho { nome: "TN".into() };
    d.rocha = Some(FonteSuperficieCava::Desenho {
        nome: " Rocha".into(),
    });
    let m = recusa(&d);
    assert!(
        m.contains("o nome de `superficie.rocha` não pode ter espaço no começo ou no fim"),
        "{m}"
    );
    let mut d = def_minima();
    d.rocha = Some(FonteSuperficieCava::Plano { cota: f64::NAN });
    let m = recusa(&d);
    assert!(m.contains("`rocha.cota` não é um número finito"), "{m}");
}

/// Campo de talude de uma definição, pelo nome que a mensagem de `escrever` usa.
fn talude_do_campo<'a>(d: &'a mut CavaDefinicao, campo: &str) -> &'a mut Talude {
    match campo {
        "talude.solo" => &mut d.parametros.talude.talude_solo,
        "talude.rocha" => &mut d.parametros.talude.talude_rocha,
        _ => &mut d.parametros.talude.talude_aterro,
    }
}

#[test]
fn escrever_recusa_talude_com_tipo_ou_material_que_ler_nao_monta() {
    // `ler` monta talude.solo como corte em solo, talude.rocha como corte em rocha e
    // talude.aterro como aterro em solo. Cada talude com as 3 outras combinações: 9 casos (N1).
    let montados = [
        ("talude.solo", TipoTalude::Corte, Material::Solo),
        ("talude.rocha", TipoTalude::Corte, Material::Rocha),
        ("talude.aterro", TipoTalude::Aterro, Material::Solo),
    ];
    let combinacoes = [
        (TipoTalude::Corte, Material::Solo),
        (TipoTalude::Corte, Material::Rocha),
        (TipoTalude::Aterro, Material::Solo),
        (TipoTalude::Aterro, Material::Rocha),
    ];
    let mut casos = 0;
    for (campo, tipo_ok, material_ok) in montados {
        for (tipo, material) in combinacoes {
            if tipo == tipo_ok && material == material_ok {
                continue;
            }
            let mut d = def_minima();
            *talude_do_campo(&mut d, campo) = Talude::novo(1.0, tipo, material).unwrap();
            let m = recusa(&d);
            assert!(
                m.contains(&format!("`{campo}` deve ser")),
                "{campo} {tipo:?} {material:?}: {m}"
            );
            casos += 1;
        }
    }
    assert_eq!(casos, 9);
}

#[test]
fn escrever_recusa_talude_solo_como_aterro_e_cita_o_talude() {
    let mut d = def_minima();
    d.parametros.talude.talude_solo =
        Talude::novo(1.0, TipoTalude::Aterro, Material::Solo).unwrap();
    let m = recusa(&d);
    assert_eq!(
        m,
        "`talude.solo` deve ser corte em solo: o texto guarda só a razão H:V, e `ler` monta esse talude assim"
    );
}

#[test]
fn escrever_aceita_taludes_com_o_tipo_e_o_material_que_ler_monta() {
    let mut d = def_minima();
    d.parametros.talude.talude_solo = Talude::novo(1.5, TipoTalude::Corte, Material::Solo).unwrap();
    d.parametros.talude.talude_rocha =
        Talude::novo(0.25, TipoTalude::Corte, Material::Rocha).unwrap();
    d.parametros.talude.talude_aterro =
        Talude::novo(2.0, TipoTalude::Aterro, Material::Solo).unwrap();
    let texto = d.escrever().unwrap();
    assert!(texto.contains("talude.solo = 1,5\n"), "{texto}");
    let volta = ler(&texto);
    assert!(mesma_definicao(&d, &volta), "texto:\n{texto}");
    assert_eq!(volta.escrever().unwrap(), texto);
}

// ---- leitor: T8, L1 e L7 ----

#[test]
fn fonte_desenho_com_rocha_cota_cita_a_linha() {
    let msg = erro_de(&format!(
        "esquema = 2\nfonte = desenho\nsuperficie.terreno = TN\nrocha.cota = -20\ntalude.solo = 1\n{PATAMAR_BASE}"
    ));
    assert_eq!(msg, "linha 4: `fonte = desenho` proíbe `rocha.cota`");
}

#[test]
fn fonte_desenho_com_terreno_cota_cita_a_linha() {
    let msg = erro_de(&format!(
        "esquema = 2\nfonte = desenho\nsuperficie.terreno = TN\nterreno.cota = 0\ntalude.solo = 1\n{PATAMAR_BASE}"
    ));
    assert_eq!(msg, "linha 4: `fonte = desenho` proíbe `terreno.cota`");
}

#[test]
fn erro_de_esquema_2_em_arquivo_com_varias_chaves_cita_a_primeira() {
    // `nome` na linha 2 e `patamar.1.polilinha` na linha 6, ambos sem esquema = 2: cita a 2
    let msg = erro_de(&format!(
        "terreno.cota = 0\nnome = Cava\ntalude.solo = 1\n{PATAMAR_BASE}patamar.1.polilinha = 2A4\n"
    ));
    assert_eq!(msg, "linha 2: `nome` exige `esquema = 2`");
}

#[test]
fn chave_de_polilinha_repetida_no_mesmo_patamar_e_recusada() {
    let msg = erro_de(
        "esquema = 2\nterreno.cota = 0\ntalude.solo = 1\npatamar.1.cota = -5\n\
         patamar.1.polilinha = 2A4\npatamar.1.polilinha = 2A5\n\
         patamar.1.vertice = 0; 0\npatamar.1.vertice = 0; 20\npatamar.1.vertice = 10; 20\n",
    );
    assert_eq!(msg, "linha 6: chave repetida `patamar.1.polilinha`");
}

// ---- T12: rocha por cota pelo caminho da definição, contra as superfícies prontas ----

#[test]
fn t12_rocha_por_cota_pelo_caminho_da_definicao_bate_com_as_superficies_prontas() {
    // terreno plano 5, rocha plana 1, patamar de cota 0 (20 x 10), talude solo 1,5, rocha 0,25,
    // transição 1. Os limites das superfícies são os de `carregar_superficies`: patamar ± (50 +
    // faixa de busca 200) = x de −250 a 270 e y de −250 a 260.
    let texto = "\
terreno.cota = 5
rocha.cota = 1
talude.solo = 1,5
talude.rocha = 0,25
largura_transicao = 1
passo = 2
flecha = 0,05
patamar.1.nome = a
patamar.1.cota = 0
patamar.1.vertice = 0; 0
patamar.1.vertice = 0; 20
patamar.1.vertice = 10; 20
patamar.1.vertice = 10; 0
";
    let def = ler(texto);
    let pelo_caminho = calcular_cava_definicao(&def, 2.0).unwrap();
    let terreno = tin_plano(-250.0, -250.0, 270.0, 260.0, 5.0);
    let rocha = tin_plano(-250.0, -250.0, 270.0, 260.0, 1.0);
    let prontas = calcular_cava_com_superficies(&def, terreno, Some(rocha), 2.0).unwrap();
    let (a, b) = (&pelo_caminho.relatorio.volumes, &prontas.relatorio.volumes);
    assert!(a.corte_rocha > 0.0, "a rocha tem de cortar a escavação");
    // valor medido na rodada 3 (rocha plana, cota 1): corte de rocha 207,56490193907067
    // medido com o leque de 3° (16/12/2026); antes, leque pela flecha 0,05: o valor da rodada 3
    assert!(
        (a.corte_rocha - 207.565_419_945_303_72).abs() <= 1e-6,
        "rocha {}",
        a.corte_rocha
    );
    assert!((a.corte_rocha - b.corte_rocha).abs() <= 1e-9 * b.corte_rocha.abs());
    assert!((a.corte_total - b.corte_total).abs() <= 1e-9 * b.corte_total.abs());
    assert_eq!(pelo_caminho.csv, prontas.csv);
}

/// Texto mínimo de uma cava com o `angulo_leque` dado (o patamar é o de `PATAMAR_BASE`).
fn texto_com_angulo(valor: &str) -> String {
    format!(
        "esquema = 2\nterreno.cota = 0\ntalude.solo = 1\nangulo_leque = {valor}\n{PATAMAR_BASE}"
    )
}

#[test]
fn angulo_leque_ida_e_volta_preserva_os_bits() {
    // O campo novo vai ao texto logo depois da flecha: ida e volta com 1,5 devolve o mesmo f64.
    let texto = E1_TEXTO.replace("flecha = 0,07\n", "flecha = 0,07\nangulo_leque = 1,5\n");
    let def = ler(&texto);
    assert_eq!(bits(def.parametros.angulo_leque), bits(1.5));
    let escrito = def.escrever().unwrap();
    assert!(
        escrito.contains("flecha = 0,07\nangulo_leque = 1,5\n"),
        "a chave não saiu depois da flecha:\n{escrito}"
    );
    let volta = ler(&escrito);
    assert!(mesma_definicao(&def, &volta));
    assert_eq!(bits(volta.parametros.angulo_leque), bits(1.5));
}

#[test]
fn angulo_leque_sem_a_chave_le_3_graus() {
    // Definição antiga, sem a chave: abre com o padrão de 3 graus, e a regravação já o traz.
    let def = ler(E1_TEXTO);
    assert_eq!(bits(def.parametros.angulo_leque), bits(3.0));
    assert!(def.escrever().unwrap().contains("angulo_leque = 3\n"));
}

#[test]
fn angulo_leque_fora_de_0_a_45_graus_e_recusado_na_leitura() {
    for valor in ["0", "-1", "46"] {
        let m = erro_de(&texto_com_angulo(valor));
        assert!(
            m.contains("`angulo_leque`") && m.contains("fora de (0, 45] graus"),
            "valor {valor}: {m}"
        );
        assert!(m.starts_with("linha 4:"), "valor {valor}: {m}");
    }
    let m = erro_de(&texto_com_angulo("NaN"));
    assert!(m.contains("`angulo_leque` inválido"), "{m}");
    // Os limites são aceitos: 45 (o teto) e 0,5 (fino, com vírgula decimal).
    assert_eq!(
        bits(ler(&texto_com_angulo("45")).parametros.angulo_leque),
        bits(45.0)
    );
    assert_eq!(
        bits(ler(&texto_com_angulo("0,5")).parametros.angulo_leque),
        bits(0.5)
    );
}

#[test]
fn escrever_recusa_angulo_leque_fora_da_faixa_e_nao_finito() {
    let mut d = def_minima();
    d.parametros.angulo_leque = 0.0;
    assert!(recusa(&d).contains("`angulo_leque` fora de (0, 45] graus"));
    d.parametros.angulo_leque = 46.0;
    assert!(recusa(&d).contains("`angulo_leque` fora de (0, 45] graus"));
    d.parametros.angulo_leque = f64::NAN;
    assert!(recusa(&d).contains("`angulo_leque` não é um número finito"));
}

//! Testes do subcomando `comparar` (Parte 6 — Metade A):
//! C1 iguais, C2 degrau, C3 parcial, C4 cunha, C5 veredito (e fronteira exata 0,1%) e C6 erros.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

mod comum;

use std::collections::HashMap;

use civil_cli::{PASSO_PADRAO, VereditoComparacao, comparar, comparar_arquivos, executar};
use comum::{
    LESTE0, NORTE0, PastaTemporaria, caminho_dados, celulas, numero, rodar_binario, texto,
    xml_arquivo, xml_superficie,
};

/// Converte o CSV `grandeza;valor;unidade` em mapa `grandeza -> (valor, unidade)`.
fn ler_csv(csv: &str) -> HashMap<String, (String, String)> {
    let mut linhas = csv.lines();
    assert_eq!(linhas.next(), Some("grandeza;valor;unidade"));
    let mut mapa = HashMap::new();
    for l in linhas {
        let c = celulas(l);
        assert_eq!(c.len(), 3, "linha inesperada: {l:?}");
        mapa.insert(c[0].to_owned(), (c[1].to_owned(), c[2].to_owned()));
    }
    mapa
}

/// Grava um LandXML com duas superfícies planas ou inclinadas na pasta temporária.
fn gravar_xml(pasta: &PastaTemporaria, nome_arquivo: &str, superficies: &[String]) -> String {
    pasta.grava(nome_arquivo, &xml_arquivo(superficies, &[]))
}

#[test]
fn c1_iguais() {
    let prisma = caminho_dados("prisma.xml");
    let (r, avisos) = comparar_arquivos(
        &prisma,
        "TOPOGRAFIA",
        &prisma,
        "TOPOGRAFIA",
        PASSO_PADRAO,
        None,
    )
    .unwrap();
    assert!(avisos.is_empty(), "avisos inesperados: {avisos:?}");
    // prisma.xml: TOPOGRAFIA cobre [-50, 50] x [-30, 130] = 100 x 160 = 16000 m²
    assert!(
        (r.area_comum - 16_000.0).abs() <= 1e-9,
        "area={}",
        r.area_comum
    );
    assert!(
        r.volume_b_acima_a.abs() <= 1e-9,
        "acima={}",
        r.volume_b_acima_a
    );
    assert!(
        r.volume_b_abaixo_a.abs() <= 1e-9,
        "abaixo={}",
        r.volume_b_abaixo_a
    );
    assert!(
        r.diferenca_maxima.abs() <= 1e-9,
        "max={}",
        r.diferenca_maxima
    );
    assert!(
        r.diferenca_minima.abs() <= 1e-9,
        "min={}",
        r.diferenca_minima
    );
    assert!(
        r.diferenca_media.abs() <= 1e-9,
        "media={}",
        r.diferenca_media
    );
    assert!(r.diferenca_rms.abs() <= 1e-9, "rms={}", r.diferenca_rms);
    assert!(r.veredito.is_none());

    let corpo = comparar(
        &prisma,
        "TOPOGRAFIA",
        &prisma,
        "TOPOGRAFIA",
        PASSO_PADRAO,
        None,
    )
    .unwrap();
    let mapa = ler_csv(&corpo.csv);
    assert_eq!(
        mapa["area_comum"],
        ("16000,000".to_owned(), "m2".to_owned())
    );
    assert_eq!(
        mapa["volume_b_acima_a"],
        ("0,000".to_owned(), "m3".to_owned())
    );
    assert_eq!(
        mapa["volume_b_abaixo_a"],
        ("0,000".to_owned(), "m3".to_owned())
    );
    assert_eq!(
        mapa["diferenca_maxima"],
        ("0,000".to_owned(), "m".to_owned())
    );
    assert_eq!(
        mapa["diferenca_minima"],
        ("0,000".to_owned(), "m".to_owned())
    );
    assert_eq!(
        mapa["diferenca_media"],
        ("0,000".to_owned(), "m".to_owned())
    );
    assert_eq!(mapa["diferenca_rms"], ("0,000".to_owned(), "m".to_owned()));
    assert!(!mapa.contains_key("veredito"));
}

#[test]
fn c2_degrau() {
    let pasta = PastaTemporaria::nova("comparar_c2");
    let sup_a = xml_superficie("A", &[0.0, 100.0], &[0.0, 100.0], |_, _| 0.0);
    let sup_b = xml_superficie("B", &[0.0, 100.0], &[0.0, 100.0], |_, _| 0.010);
    let xml = gravar_xml(&pasta, "degrau.xml", &[sup_a, sup_b]);

    let (r, _) = comparar_arquivos(&xml, "A", &xml, "B", PASSO_PADRAO, None).unwrap();
    assert!(
        (r.area_comum - 10_000.0).abs() <= 1e-6,
        "area={}",
        r.area_comum
    );
    assert!(
        (r.volume_b_acima_a - 100.0).abs() <= 1e-6,
        "acima={}",
        r.volume_b_acima_a
    );
    assert!(
        r.volume_b_abaixo_a.abs() <= 1e-6,
        "abaixo={}",
        r.volume_b_abaixo_a
    );
    assert!(
        (r.diferenca_maxima - 0.010).abs() <= 1e-6,
        "max={}",
        r.diferenca_maxima
    );
    assert!(
        (r.diferenca_minima - 0.010).abs() <= 1e-6,
        "min={}",
        r.diferenca_minima
    );
    assert!(
        (r.diferenca_media - 0.010).abs() <= 1e-6,
        "media={}",
        r.diferenca_media
    );
    assert!(
        (r.diferenca_rms - 0.010).abs() <= 1e-6,
        "rms={}",
        r.diferenca_rms
    );

    let saida = executar(&[
        "comparar".to_owned(),
        xml.clone(),
        "A".to_owned(),
        xml,
        "B".to_owned(),
    ]);
    assert_eq!(saida.codigo, 0, "stderr={}", saida.stderr);
    let mapa = ler_csv(&saida.stdout);
    assert_eq!(mapa["area_comum"].0, "10000,000");
    assert_eq!(mapa["volume_b_acima_a"].0, "100,000");
    assert_eq!(mapa["volume_b_abaixo_a"].0, "0,000");
    assert_eq!(mapa["diferenca_maxima"].0, "0,010");
    assert_eq!(mapa["diferenca_minima"].0, "0,010");
    assert_eq!(mapa["diferenca_media"].0, "0,010");
    assert_eq!(mapa["diferenca_rms"].0, "0,010");
}

#[test]
fn c3_parcial() {
    let pasta = PastaTemporaria::nova("comparar_c3");
    let sup_a = xml_superficie("A", &[0.0, 100.0], &[0.0, 100.0], |_, _| 0.0);
    let sup_b = xml_superficie("B", &[0.0, 50.0], &[0.0, 100.0], |_, _| 0.020);
    let xml = gravar_xml(&pasta, "parcial.xml", &[sup_a, sup_b]);

    let (r, _) = comparar_arquivos(&xml, "A", &xml, "B", PASSO_PADRAO, None).unwrap();
    assert!(
        (r.area_comum - 5_000.0).abs() <= 1e-6,
        "area={}",
        r.area_comum
    );
    assert!(
        (r.volume_b_acima_a - 100.0).abs() <= 1e-6,
        "acima={}",
        r.volume_b_acima_a
    );
    assert!(
        r.volume_b_abaixo_a.abs() <= 1e-6,
        "abaixo={}",
        r.volume_b_abaixo_a
    );
    assert!(
        (r.diferenca_maxima - 0.020).abs() <= 1e-6,
        "max={}",
        r.diferenca_maxima
    );
    assert!(
        (r.diferenca_media - 0.020).abs() <= 1e-6,
        "media={}",
        r.diferenca_media
    );

    let corpo = comparar(&xml, "A", &xml, "B", PASSO_PADRAO, None).unwrap();
    let mapa = ler_csv(&corpo.csv);
    assert_eq!(mapa["area_comum"].0, "5000,000");
    assert_eq!(mapa["volume_b_acima_a"].0, "100,000");
    assert_eq!(mapa["volume_b_abaixo_a"].0, "0,000");
}

#[test]
fn c4_cunha() {
    let pasta = PastaTemporaria::nova("comparar_c4");
    let sup_a = xml_superficie("A", &[0.0, 100.0], &[0.0, 100.0], |_, _| 0.0);
    // B sobe linearmente de 0 a 1 m ao longo de x ∈ [0, 100], largura 100 m em y ∈ [0, 100].
    let sup_b = xml_superficie("B", &[0.0, 100.0], &[0.0, 100.0], |x, _| x / 100.0);
    let xml = gravar_xml(&pasta, "cunha.xml", &[sup_a, sup_b]);

    let (r, _) = comparar_arquivos(&xml, "A", &xml, "B", PASSO_PADRAO, None).unwrap();
    assert!(
        (r.area_comum - 10_000.0).abs() <= 1e-6,
        "area={}",
        r.area_comum
    );
    assert!(
        (r.volume_b_acima_a - 5_000.0).abs() <= 1e-6,
        "acima={}",
        r.volume_b_acima_a
    );
    assert!(
        r.volume_b_abaixo_a.abs() <= 1e-6,
        "abaixo={}",
        r.volume_b_abaixo_a
    );
    assert!(
        (r.diferenca_maxima - 1.0).abs() <= 1e-6,
        "max={}",
        r.diferenca_maxima
    );
    assert!(
        r.diferenca_minima.abs() <= 1e-6,
        "min={}",
        r.diferenca_minima
    );
    assert!(
        (r.diferenca_media - 0.5).abs() <= 0.01,
        "media={}",
        r.diferenca_media
    );
    // RMS teórica da rampa linear [0, 1] contínua = 1/√3 ≈ 0,57735; na grade 0..=100 ≈ 0,58023
    assert!(
        (r.diferenca_rms - (1.0_f64 / 3.0).sqrt()).abs() <= 0.01,
        "rms={}",
        r.diferenca_rms
    );
    // Ponto da maior diferença em módulo fica na borda x = 100 (LESTE0 + 100), y ∈ [NORTE0, NORTE0 + 100]
    assert!(
        (r.ponto_maior_diferenca_leste - (LESTE0 + 100.0)).abs() <= 1e-6,
        "E={}",
        r.ponto_maior_diferenca_leste
    );
    assert!(
        r.ponto_maior_diferenca_norte >= NORTE0 - 1e-6
            && r.ponto_maior_diferenca_norte <= NORTE0 + 100.0 + 1e-6,
        "N={}",
        r.ponto_maior_diferenca_norte
    );
}

#[test]
fn c5_veredito() {
    let pasta = PastaTemporaria::nova("comparar_c5");
    let sup_a = xml_superficie("A", &[0.0, 100.0], &[0.0, 100.0], |_, _| 0.0);
    let sup_b = xml_superficie("B", &[0.0, 100.0], &[0.0, 100.0], |_, _| 0.010);
    let xml = gravar_xml(&pasta, "degrau.xml", &[sup_a, sup_b]);

    // 100 / 200000 = 0,050% -> dentro
    let saida_dentro = rodar_binario(&[
        "comparar",
        &xml,
        "A",
        &xml,
        "B",
        "--volume-referencia",
        "200000",
    ]);
    assert_eq!(
        saida_dentro.status.code(),
        Some(0),
        "stderr={}",
        texto(&saida_dentro.stderr)
    );
    let mapa_dentro = ler_csv(&texto(&saida_dentro.stdout));
    assert_eq!(
        mapa_dentro["diferenca_volume_pct"],
        ("0,050".to_owned(), "%".to_owned())
    );
    assert_eq!(
        mapa_dentro["veredito"],
        ("dentro".to_owned(), String::new())
    );

    // 100 / 50000 = 0,200% -> fora
    let saida_fora = rodar_binario(&[
        "comparar",
        &xml,
        "A",
        &xml,
        "B",
        "--volume-referencia",
        "50000",
    ]);
    assert_eq!(
        saida_fora.status.code(),
        Some(0),
        "stderr={}",
        texto(&saida_fora.stderr)
    );
    let mapa_fora = ler_csv(&texto(&saida_fora.stdout));
    assert_eq!(
        mapa_fora["diferenca_volume_pct"],
        ("0,200".to_owned(), "%".to_owned())
    );
    assert_eq!(mapa_fora["veredito"], ("fora".to_owned(), String::new()));

    // Fronteira exata D5: 100 / 100000 = 0,100% -> dentro (<= 0,1%, nunca <)
    let (r_borda, _) =
        comparar_arquivos(&xml, "A", &xml, "B", PASSO_PADRAO, Some(100_000.0)).unwrap();
    assert!((r_borda.diferenca_volume_pct.unwrap() - 0.1).abs() <= 1e-12);
    assert_eq!(r_borda.veredito, Some(VereditoComparacao::Dentro));
    let saida_borda = executar(&[
        "comparar".to_owned(),
        xml.clone(),
        "A".to_owned(),
        xml,
        "B".to_owned(),
        "--volume-referencia=100000".to_owned(),
    ]);
    assert_eq!(saida_borda.codigo, 0);
    let mapa_borda = ler_csv(&saida_borda.stdout);
    assert_eq!(mapa_borda["diferenca_volume_pct"].0, "0,100");
    assert_eq!(mapa_borda["veredito"].0, "dentro");
    assert!((numero(&mapa_borda["diferenca_volume_pct"].0) - 0.1).abs() <= 1e-9);
}

#[test]
fn c6_erros() {
    let prisma = caminho_dados("prisma.xml");

    // 1) Nome de superfície errado: lista as existentes no arquivo
    let s1 = executar(&[
        "comparar".to_owned(),
        prisma.clone(),
        "INEXISTENTE".to_owned(),
        prisma.clone(),
        "TOPOGRAFIA".to_owned(),
    ]);
    assert_eq!(s1.codigo, 1);
    assert!(s1.stdout.is_empty());
    assert!(s1.stderr.contains("INEXISTENTE"), "{}", s1.stderr);
    assert!(s1.stderr.contains("TOPOGRAFIA"), "{}", s1.stderr);
    assert!(s1.stderr.contains("Rocha"), "{}", s1.stderr);

    // 2) Superfícies sem sobreposição
    let pasta = PastaTemporaria::nova("comparar_c6");
    let sup_a = xml_superficie("A", &[0.0, 50.0], &[0.0, 50.0], |_, _| 0.0);
    let sup_b = xml_superficie("B", &[100.0, 150.0], &[0.0, 50.0], |_, _| 1.0);
    let xml_disj = gravar_xml(&pasta, "disjuntas.xml", &[sup_a, sup_b]);
    let s2 = executar(&[
        "comparar".to_owned(),
        xml_disj.clone(),
        "A".to_owned(),
        xml_disj,
        "B".to_owned(),
    ]);
    assert_eq!(s2.codigo, 1);
    assert!(s2.stdout.is_empty());
    assert!(s2.stderr.contains("não se sobrepõem"), "{}", s2.stderr);

    // 3) --passo 0 e --passo negativo
    let s3 = executar(&[
        "comparar".to_owned(),
        prisma.clone(),
        "TOPOGRAFIA".to_owned(),
        prisma.clone(),
        "TOPOGRAFIA".to_owned(),
        "--passo".to_owned(),
        "0".to_owned(),
    ]);
    assert_eq!(s3.codigo, 1);
    assert!(s3.stderr.contains("--passo"), "{}", s3.stderr);

    let s3b = executar(&[
        "comparar".to_owned(),
        prisma.clone(),
        "TOPOGRAFIA".to_owned(),
        prisma.clone(),
        "TOPOGRAFIA".to_owned(),
        "--passo".to_owned(),
        "-2".to_owned(),
    ]);
    assert_eq!(s3b.codigo, 1);
    assert!(s3b.stderr.contains("--passo"), "{}", s3b.stderr);

    // 4) --volume-referencia <= 0
    let s4 = executar(&[
        "comparar".to_owned(),
        prisma.clone(),
        "TOPOGRAFIA".to_owned(),
        prisma.clone(),
        "TOPOGRAFIA".to_owned(),
        "--volume-referencia".to_owned(),
        "0".to_owned(),
    ]);
    assert_eq!(s4.codigo, 1);
    assert!(s4.stderr.contains("--volume-referencia"), "{}", s4.stderr);

    // 5) Uso errado (poucos argumentos / opção desconhecida) -> código 2
    let s5 = executar(&["comparar".to_owned(), prisma.clone()]);
    assert_eq!(s5.codigo, 2);
    assert!(
        s5.stderr.contains("uso: trsul-civil comparar"),
        "{}",
        s5.stderr
    );

    let s6 = executar(&[
        "comparar".to_owned(),
        prisma.clone(),
        "TOPOGRAFIA".to_owned(),
        prisma,
        "TOPOGRAFIA".to_owned(),
        "--desconhecida".to_owned(),
    ]);
    assert_eq!(s6.codigo, 2);
    assert!(s6.stderr.contains("desconhecida"), "{}", s6.stderr);
}

/// C7: B abaixo de A em parte da área (A plana z = 0; B = 0,2 − x/100; 100 × 100 m). Confere os
/// dois volumes, as diferenças dos dois lados, o ponto da maior diferença em módulo (negativo),
/// a porcentagem com as duas parcelas e o veredito.
#[test]
fn c7_b_abaixo_de_a() {
    let pasta = PastaTemporaria::nova("comparar_c7");
    let sup_a = xml_superficie("A", &[0.0, 100.0], &[0.0, 100.0], |_, _| 0.0);
    let sup_b = xml_superficie("B", &[0.0, 100.0], &[0.0, 100.0], |x, _| 0.2 - x / 100.0);
    let xml = gravar_xml(&pasta, "cruzamento.xml", &[sup_a, sup_b]);

    let (r, avisos) =
        comparar_arquivos(&xml, "A", &xml, "B", PASSO_PADRAO, Some(1_000_000.0)).unwrap();
    assert!(avisos.is_empty(), "avisos inesperados: {avisos:?}");
    assert!(
        (r.area_comum - 10_000.0).abs() <= 1e-6,
        "area={}",
        r.area_comum
    );
    assert!(
        (r.volume_b_acima_a - 200.0).abs() <= 1e-6,
        "acima={}",
        r.volume_b_acima_a
    );
    assert!(
        (r.volume_b_abaixo_a - 3_200.0).abs() <= 1e-6,
        "abaixo={}",
        r.volume_b_abaixo_a
    );
    assert!(
        (r.diferenca_maxima - 0.2).abs() <= 1e-9,
        "max={}",
        r.diferenca_maxima
    );
    assert!(
        (r.diferenca_minima + 0.8).abs() <= 1e-9,
        "min={}",
        r.diferenca_minima
    );
    assert!(
        (r.ponto_maior_diferenca_leste - (LESTE0 + 100.0)).abs() <= 1e-6,
        "leste={}",
        r.ponto_maior_diferenca_leste
    );
    // Empate ao longo da borda x = 100: o negativo é igual em todo y, então qualquer y vale.
    // A faixa absorve o desempate e o ruído de ponto flutuante na interpolação.
    assert!(
        r.ponto_maior_diferenca_norte >= NORTE0 - 1e-6
            && r.ponto_maior_diferenca_norte <= NORTE0 + 100.0 + 1e-6,
        "norte={}",
        r.ponto_maior_diferenca_norte
    );
    assert_eq!(r.pontos_grade, 10_201);
    let pct = r.diferenca_volume_pct.unwrap();
    assert!((pct - 0.34).abs() <= 1e-9, "pct={pct}");
    assert_eq!(r.veredito, Some(VereditoComparacao::Fora));

    let saida = executar(&[
        "comparar".to_owned(),
        xml.clone(),
        "A".to_owned(),
        xml,
        "B".to_owned(),
        "--volume-referencia".to_owned(),
        "1000000".to_owned(),
    ]);
    assert_eq!(saida.codigo, 0, "stderr={}", saida.stderr);
    let mapa = ler_csv(&saida.stdout);
    assert_eq!(mapa["volume_b_acima_a"].0, "200,000");
    assert_eq!(mapa["volume_b_abaixo_a"].0, "3200,000");
    assert_eq!(mapa["veredito"].0, "fora");
}

/// C8: A e B em arquivos diferentes, com origens diferentes. A plana z = 0 em x de 0 a 100; B =
/// x/100 em x de 30 a 130 (na sua própria origem). A área comum é x de 30 a 100.
#[test]
fn c8_dois_arquivos() {
    let pasta = PastaTemporaria::nova("comparar_c8");
    let sup_a = xml_superficie("A", &[0.0, 100.0], &[0.0, 100.0], |_, _| 0.0);
    let sup_b = xml_superficie("B", &[30.0, 130.0], &[0.0, 100.0], |x, _| x / 100.0);
    let a = gravar_xml(&pasta, "a.xml", &[sup_a]);
    let b = gravar_xml(&pasta, "b.xml", &[sup_b]);

    let (r, avisos) = comparar_arquivos(&a, "A", &b, "B", PASSO_PADRAO, None).unwrap();
    assert!(avisos.is_empty(), "avisos inesperados: {avisos:?}");
    assert!(
        (r.area_comum - 7_000.0).abs() <= 1e-6,
        "area={}",
        r.area_comum
    );
    assert!(
        (r.volume_b_acima_a - 4_550.0).abs() <= 1e-6,
        "acima={}",
        r.volume_b_acima_a
    );
    assert!(
        r.volume_b_abaixo_a.abs() <= 1e-6,
        "abaixo={}",
        r.volume_b_abaixo_a
    );
    assert!(
        (r.diferenca_maxima - 1.0).abs() <= 1e-9,
        "max={}",
        r.diferenca_maxima
    );
    assert!(
        (r.diferenca_minima - 0.3).abs() <= 1e-9,
        "min={}",
        r.diferenca_minima
    );
    assert!(
        (r.ponto_maior_diferenca_leste - (LESTE0 + 100.0)).abs() <= 1e-6,
        "leste={}",
        r.ponto_maior_diferenca_leste
    );
    assert_eq!(r.pontos_grade, 7_171);
    assert!(r.veredito.is_none());

    let saida = executar(&["comparar".to_owned(), a, "A".to_owned(), b, "B".to_owned()]);
    assert_eq!(saida.codigo, 0, "stderr={}", saida.stderr);
    let mapa = ler_csv(&saida.stdout);
    assert_eq!(mapa["area_comum"].0, "7000,000");
    assert_eq!(mapa["volume_b_acima_a"].0, "4550,000");
    assert_eq!(mapa["diferenca_maxima"].0, "1,000");
}

#[test]
fn ajuda_cita_comparar() {
    let saida = executar(&["ajuda".to_owned()]);
    assert_eq!(saida.codigo, 0);
    assert!(
        saida.stdout.contains("trsul-civil comparar"),
        "{}",
        saida.stdout
    );
}

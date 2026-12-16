//! Comando `superficies` (volume entre superfícies, TIN): CSV de totais lado a lado com a
//! semissoma, sem NaN, formato de número, uso errado, ajuda e o binário.
//!
//! As contas à mão do prisma estão em `tests/prisma.rs`; aqui só se confere o que o comando
//! escreve.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

mod comum;

use civil_cli::executar;
use comum::*;

/// CSV esperado do prisma (valores à mão em `tests/prisma.rs` e na revisão 1).
const CSV_PRISMA: &str = "grandeza;semissoma_m3;tin_bruto_m3;cunha_m3;tin_descontado_m3;diferenca_pct\n\
corte_total;5167,000;5166,667;0,000;5166,667;-0,006\n\
corte_solo;3150,000;3150,000;0,000;3150,000;0,000\n\
corte_rocha;2017,000;2016,667;0,000;2016,667;-0,017\n\
aterro;0,000;0,000;;0,000;\n\
revestimento;0,000;;;;\n";

/// A linha do CSV cuja primeira célula é `grandeza`.
fn linha<'a>(csv: &'a str, grandeza: &str) -> Vec<&'a str> {
    let l = csv
        .lines()
        .find(|l| l.split(';').next() == Some(grandeza))
        .unwrap();
    celulas(l)
}

/// Número com vírgula decimal e exatamente três casas (sinal opcional, sem separador de
/// milhar).
fn e_numero_com_tres_casas(c: &str) -> bool {
    let sem_sinal = c.strip_prefix('-').unwrap_or(c);
    match sem_sinal.split_once(',') {
        Some((inteiro, casas)) => {
            !inteiro.is_empty()
                && inteiro.chars().all(|ch| ch.is_ascii_digit())
                && casas.len() == 3
                && casas.chars().all(|ch| ch.is_ascii_digit())
        }
        None => false,
    }
}

#[test]
fn prisma_superficies_bate_com_a_semissoma() {
    // A TIN do prisma é exata: as faces são planas e os vértices andam linearmente em s. O erro
    // de 1/3 m³ na rocha é da semissoma, não da TIN: a regra do trapézio sobre uma área
    // quadrática em h (A_r = 4h + h²/2) erra L·Δ²·A''/12 = 100·20²·1e-4/12 = 1/3 m³. Solo: a área
    // é linear em h, então os dois métodos dão 3150.
    let saida = executar(&["superficies".to_owned(), caminho_dados("prisma.txt")]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    assert_eq!(saida.stdout, CSV_PRISMA);
}

#[test]
fn sintetico_superficies_csv_e_avisos_fixos() {
    let saida = executar(&["superficies".to_owned(), caminho_dados("sintetico.txt")]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    conferir_ou_gravar("esperado_superficies.csv", &saida.stdout);
    // Rodada 2 (ligação lance a lance do canal). Oráculo do main, com estacas a cada 0,2 m: corte
    // total 18009,519 e rocha 5604,136. Agora: corte total TIN bruto 17987,623 (−0,12%, pelas cordas
    // da curva; antes 18400,037, +2,17%), rocha 5596,017 (−0,145%), aterro 0,142 (antes 0,416).
    assert_eq!(linha(&saida.stdout, "corte_total")[2], "17987,623");
    assert_eq!(linha(&saida.stdout, "corte_rocha")[2], "5596,017");
    assert_eq!(linha(&saida.stdout, "aterro")[2], "0,142");
    // Os avisos de diferença entre métodos, com vírgula decimal. Com o limite de 0,5%
    // (`tol::RELATIVA_METODOS`), a rocha (−0,464%) não avisa mais; o solo (−2,306%) avisa.
    for aviso in [
        "aviso: corte total: entre superfícies (descontado) difere da semissoma em -1,741%",
        "aviso: corte em solo: entre superfícies (descontado) difere da semissoma em -2,306%",
    ] {
        assert!(saida.stderr.lines().any(|l| l == aviso), "{}", saida.stderr);
    }
    assert!(
        !saida.stderr.contains("corte em rocha: entre superfícies"),
        "{}",
        saida.stderr
    );
    // Semissoma nula em aterro não avisa mais por 0,416 m³ (regra do limite, item 5).
    assert!(
        !saida.stderr.contains("aterro: semissoma nula"),
        "{}",
        saida.stderr
    );
}

#[test]
fn aterro_sem_rocha_um_so_aviso_e_corte_exato() {
    // Sem rocha: T = 10 − 0,1s e fundo = 4 − 0,02s, então a altura é h = 6 − 0,08s. Corte =
    // (1/0,08)·∫₀⁶ (4h + h²) dh = 12,5·144 = 1800 m³, exato, e o tin_bruto do corte total é
    // esse. O stderr inteiro é conferido, texto por texto: nove avisos, e o de falta de rocha
    // sai uma vez só (vem do corredor, não do volume).
    // Aterro: a TIN dá 166,667 m³ e a semissoma 198,400 m³: (166,667 − 198,400)/198,400 = −15,995%.
    // O valor antigo, 169,067 m³ (−14,785%), era o defeito da ligação entre seções com número de
    // bermas diferente; com estacas a cada 1 m o main dá 166,667. Faixa aceita: −15,995 ±0,002.
    let saida = executar(&["superficies".to_owned(), caminho_dados("aterro.txt")]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    assert_eq!(
        saida.stderr,
        "aviso: sem superfície de rocha (`superficie.rocha`): todo o corte é solo\n\
aviso: estaca E 4+0,000: margem sem contenção (lado esquerdo)\n\
aviso: estaca E 4+0,000: margem sem contenção (lado direito)\n\
aviso: estaca E 5+0,000: margem sem contenção (lado esquerdo)\n\
aviso: estaca E 5+0,000: margem sem contenção (lado direito)\n\
aviso: sem revestimento: área de revestimento nula\n\
aviso: corte total: entre superfícies (descontado) difere da semissoma em -2,089%\n\
aviso: corte em solo: entre superfícies (descontado) difere da semissoma em -2,089%\n\
aviso: aterro: entre superfícies (descontado) difere da semissoma em -15,995%\n"
    );
    assert_eq!(linha(&saida.stdout, "corte_total")[2], "1800,000");
}

#[test]
fn sintetico_superficies_roda_sem_nan() {
    let saida = executar(&["superficies".to_owned(), caminho_dados("sintetico.txt")]);
    assert_eq!(saida.codigo, 0, "{}", saida.stderr);
    assert!(!saida.stdout.contains("NaN"), "{}", saida.stdout);
    assert!(!saida.stdout.contains("inf"), "{}", saida.stdout);
    for l in saida.stdout.lines().skip(1) {
        for c in celulas(l).iter().skip(1).filter(|c| !c.is_empty()) {
            assert!(e_numero_com_tres_casas(c), "célula «{c}» em «{l}»");
        }
    }
    // O sintético tem revestimento, então há cunha na corte total.
    let cunha_total = numero(linha(&saida.stdout, "corte_total")[3]);
    assert!(cunha_total > 0.0, "{cunha_total}");
    assert!(
        saida
            .stderr
            .lines()
            .any(|l| l.starts_with("aviso: revestimento só na semissoma")),
        "{}",
        saida.stderr
    );
}

#[test]
fn superficies_com_dois_argumentos_e_uso_errado() {
    let saida = executar(&["superficies".to_owned(), "a".to_owned(), "b".to_owned()]);
    assert_eq!(saida.codigo, 2);
    assert!(saida.stdout.is_empty());
    assert!(
        saida.stderr.contains("leva exatamente um argumento"),
        "{}",
        saida.stderr
    );
    assert!(
        saida
            .stderr
            .contains(
                "uso: trsul-civil <sumario|volumes|superficies|hidraulica|exportar|ficha|ensecadeira|barragem|cava|bim|ferros|ajuda> [ARQUIVO]"
            ),
        "{}",
        saida.stderr
    );
}

#[test]
fn ajuda_cita_superficies() {
    let saida = executar(&["ajuda".to_owned()]);
    assert_eq!(saida.codigo, 0);
    assert!(
        saida.stdout.contains("superficies PROJETO.txt"),
        "{}",
        saida.stdout
    );
}

#[test]
fn binario_superficies() {
    let caminho = caminho_dados("prisma.txt");
    let s = rodar_binario(&["superficies", &caminho]);
    assert_eq!(s.status.code(), Some(0));
    let pela_biblioteca = executar(&["superficies".to_owned(), caminho.clone()]);
    assert_eq!(texto(&s.stdout), pela_biblioteca.stdout);
    assert_eq!(texto(&s.stderr), pela_biblioteca.stderr);
}

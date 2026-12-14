//! Corte da cava por polilinha (`cortar_cava`): K1 a K3 do briefing da Parte D1, e os erros de
//! entrada.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::path::Path;

use civil_base::{Origem, Ponto2, Ponto3};
use civil_cli::{
    CavaDefinicao, ResultadoCava, calcular_cava_com_superficies, calcular_cava_definicao,
    cortar_cava,
};
use civil_superficie::{Polilinha2, Tin};

/// Cava C1 do teste do plugin: N 0 a 10, E 0 a 20, cota −5, terreno 0, talude 1:1, passo 2.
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

fn c1() -> ResultadoCava {
    let def = CavaDefinicao::ler(C1, Path::new(".")).unwrap();
    calcular_cava_definicao(&def, 2.0).unwrap()
}

/// Ponto de corte em `(E, N)`.
fn en(e: f64, n: f64) -> Ponto2 {
    Ponto2::novo(e, n)
}

/// Cota do perfil (lista de polilinhas `x` = distância, `y` = cota) em `x`, por interpolação.
fn cota_em(perfis: &[Polilinha2], x: f64) -> Option<f64> {
    for linha in perfis {
        for par in linha.windows(2) {
            if let [a, b] = par
                && x >= a.x - 1e-9
                && x <= b.x + 1e-9
            {
                let dx = b.x - a.x;
                if dx <= 1e-12 {
                    return Some(a.y);
                }
                return Some(a.y + (b.y - a.y) * (x - a.x) / dx);
            }
        }
    }
    None
}

fn perto(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6
}

#[test]
fn k1_corte_reto_atravessa_a_cava_inteira() {
    let res = c1();
    let c = cortar_cava(&res, &[en(-10.0, 5.0), en(30.0, 5.0)]).unwrap();
    assert!(perto(c.comprimento, 40.0));
    assert!(perto(c.area_corte, 125.0), "área {}", c.area_corte);
    // escavação: talude de 5 m, fundo de 20 m, talude de 5 m, de x = 5 a 35
    assert!(perto(cota_em(&c.escavacao, 5.0).unwrap(), 0.0));
    assert!(perto(cota_em(&c.escavacao, 7.5).unwrap(), -2.5));
    assert!(perto(cota_em(&c.escavacao, 10.0).unwrap(), -5.0));
    assert!(perto(cota_em(&c.escavacao, 30.0).unwrap(), -5.0));
    assert!(perto(cota_em(&c.escavacao, 35.0).unwrap(), 0.0));
    // terreno plano em 0 ao longo do corte inteiro (de x = 0 a 40)
    assert!(perto(cota_em(&c.terreno, 20.0).unwrap(), 0.0));
    assert!(c.rocha.is_empty());
}

#[test]
fn k2_corte_quebrado_soma_as_duas_partes_sem_emendar() {
    let res = c1();
    let c = cortar_cava(&res, &[en(-10.0, 5.0), en(10.0, 5.0), en(10.0, 20.0)]).unwrap();
    assert!(perto(c.comprimento, 35.0), "comprimento {}", c.comprimento);
    // fundo em −5 de x = 10 a 25; sobe a 0 em x = 30
    assert!(perto(cota_em(&c.escavacao, 5.0).unwrap(), 0.0));
    assert!(perto(cota_em(&c.escavacao, 10.0).unwrap(), -5.0));
    assert!(perto(cota_em(&c.escavacao, 25.0).unwrap(), -5.0));
    assert!(perto(cota_em(&c.escavacao, 30.0).unwrap(), 0.0));
    assert!(perto(c.area_corte, 100.0), "área {}", c.area_corte);
    // os perfis dos dois trechos ficam em listas separadas
    assert!(c.escavacao.len() >= 2);
}

#[test]
fn k3_corte_fora_da_cava_e_do_terreno_da_listas_vazias_e_area_zero() {
    let res = c1();
    let c = cortar_cava(&res, &[en(500.0, 5.0), en(510.0, 5.0)]).unwrap();
    assert!(c.terreno.is_empty());
    assert!(c.escavacao.is_empty());
    assert!(c.rocha.is_empty());
    assert!(perto(c.area_corte, 0.0));
    assert!(perto(c.comprimento, 10.0));
}

#[test]
fn corte_com_um_vertice_e_erro_de_dados_com_mensagem() {
    let res = c1();
    let e = cortar_cava(&res, &[en(0.0, 5.0)]).err().unwrap();
    assert_eq!(e.codigo, 1);
    assert_eq!(e.mensagem, "corte: são necessários pelo menos 2 vértices");
}

#[test]
fn trecho_de_exatos_tolerancia_e_pulado_sem_derrubar_o_corte() {
    // o trecho (0; 5) → (1e-4; 5) tem comprimento igual a tol::COMPRIMENTO: sai; o corte segue
    // com (−10 → 0) e (1e-4 → 30). Comprimento = 10 + 29,9999; área = 125 − 5e-4 (a faixa de
    // 0 a 1e-4 de x, onde a escavação tem 5 m de fundo).
    let res = c1();
    let c = cortar_cava(
        &res,
        &[en(-10.0, 5.0), en(0.0, 5.0), en(1e-4, 5.0), en(30.0, 5.0)],
    )
    .unwrap();
    assert!(
        perto(c.comprimento, 39.9999),
        "comprimento {}",
        c.comprimento
    );
    assert!(
        (c.area_corte - 125.0).abs() <= 1e-3,
        "área {}",
        c.area_corte
    );
    // valor medido: 124,9995 (125 − 5 m de fundo × 1e-4 m de trecho pulado)
    assert!(
        (c.area_corte - 124.9995).abs() <= 1e-6,
        "área {}",
        c.area_corte
    );
}

#[test]
fn so_trecho_de_tolerancia_e_corte_sem_comprimento() {
    let res = c1();
    let e = cortar_cava(&res, &[en(0.0, 5.0), en(1e-4, 5.0)])
        .err()
        .unwrap();
    assert_eq!(e.codigo, 1);
    assert_eq!(e.mensagem, "corte sem comprimento");
}

#[test]
fn trecho_logo_acima_da_tolerancia_entra_no_corte() {
    // trecho de 1,0001e-4 (acima de tol::COMPRIMENTO) não é pulado: o corte K1 com ele no meio
    // é o corte reto inteiro, de comprimento 40 e área 125. Se fosse pulado, daria 39,9999.
    let res = c1();
    let c = cortar_cava(
        &res,
        &[
            en(-10.0, 5.0),
            en(0.0, 5.0),
            en(1.0001e-4, 5.0),
            en(30.0, 5.0),
        ],
    )
    .unwrap();
    assert!(perto(c.comprimento, 40.0), "comprimento {}", c.comprimento);
    assert!(perto(c.area_corte, 125.0), "área {}", c.area_corte);
    // o trecho sozinho: comprimento 1,0001e-4 e área 5 m de fundo × 1,0001e-4 = 5,0005e-4
    let s = cortar_cava(&res, &[en(0.0, 5.0), en(1.0001e-4, 5.0)]).unwrap();
    assert!(
        (s.comprimento - 1.0001e-4).abs() <= 1e-12,
        "comprimento {}",
        s.comprimento
    );
    assert!(
        (s.area_corte - 5.0005e-4).abs() <= 1e-9,
        "área {}",
        s.area_corte
    );
}

/// Terreno plano de cota `z` no retângulo `E e.0–e.1`, `N n.0–n.1`, com a origem `(ox, oy)`
/// da superfície (diferente de zero, como a UTM do desenho). `Tin::de_triangulos` recebe os
/// pontos em global e subtrai a origem.
fn plano_com_origem(ox: f64, oy: f64, e: (f64, f64), n: (f64, f64), z: f64) -> Tin {
    let pts = [
        Ponto3::novo(e.0, n.0, z),
        Ponto3::novo(e.1, n.0, z),
        Ponto3::novo(e.1, n.1, z),
        Ponto3::novo(e.0, n.1, z),
    ];
    Tin::de_triangulos(
        Origem::nova(Ponto2::novo(ox, oy)).unwrap(),
        &pts,
        &[[0, 1, 2], [0, 2, 3]],
    )
    .unwrap()
    .0
}

/// C1 em UTM (patamar em (500000; 7000000) + C1) com rocha plana de cota −20, de origem
/// diferente da do terreno (T2). A rocha não muda a escavação: fica abaixo do fundo (−5).
fn c1_utm_com_rocha() -> ResultadoCava {
    // rocha de origem (499900; 7000050), cobre E 499900–500100 e N 6999900–7000200
    let rocha = plano_com_origem(
        499_900.0,
        7_000_050.0,
        (499_900.0, 500_100.0),
        (6_999_900.0, 7_000_200.0),
        -20.0,
    );
    c1_utm_com_rocha_de(rocha)
}

/// Rocha inclinada em N, cota = −20 + (N − 6 999 900) / 100 (−20 em N 6 999 900 e −17 em
/// N 7 000 200), com a origem e o retângulo da rocha do T2.
fn rocha_inclinada_em_utm() -> Tin {
    let pts = [
        Ponto3::novo(499_900.0, 6_999_900.0, -20.0),
        Ponto3::novo(500_100.0, 6_999_900.0, -20.0),
        Ponto3::novo(500_100.0, 7_000_200.0, -17.0),
        Ponto3::novo(499_900.0, 7_000_200.0, -17.0),
    ];
    Tin::de_triangulos(
        Origem::nova(Ponto2::novo(499_900.0, 7_000_050.0)).unwrap(),
        &pts,
        &[[0, 1, 2], [0, 2, 3]],
    )
    .unwrap()
    .0
}

/// C1 em UTM com a rocha dada e terreno plano de cota 0, com origem própria (500000; 7000000).
fn c1_utm_com_rocha_de(rocha: Tin) -> ResultadoCava {
    let texto = "\
terreno.cota = 0,0
rocha.cota = -20,0
talude.solo = 1,0
talude.rocha = 0,5
passo = 2,0
flecha = 0,05

patamar.1.nome = cava
patamar.1.cota = -5,0
patamar.1.vertice = 7000000,0; 500000,0
patamar.1.vertice = 7000000,0; 500020,0
patamar.1.vertice = 7000010,0; 500020,0
patamar.1.vertice = 7000010,0; 500000,0
";
    let def = CavaDefinicao::ler(texto, Path::new(".")).unwrap();
    let terreno = plano_com_origem(
        500_000.0,
        7_000_000.0,
        (499_700.0, 500_300.0),
        (6_999_700.0, 7_000_300.0),
        0.0,
    );
    calcular_cava_com_superficies(&def, terreno, Some(rocha), 2.0).unwrap()
}

/// Maior `x` (distância ao longo do corte) de todos os perfis de uma lista.
fn x_maximo(perfis: &[Polilinha2]) -> f64 {
    perfis
        .iter()
        .flatten()
        .map(|p| p.x)
        .fold(f64::NEG_INFINITY, f64::max)
}

#[test]
fn t2_k1_em_utm_com_rocha_da_a_mesma_area_e_a_rocha_no_perfil() {
    let res = c1_utm_com_rocha();
    // corte reto de E 499990 a 500030, em N 7000005 (C1: −10 a 30 em E, N 5)
    let c = cortar_cava(
        &res,
        &[en(499_990.0, 7_000_005.0), en(500_030.0, 7_000_005.0)],
    )
    .unwrap();
    assert!(perto(c.comprimento, 40.0), "comprimento {}", c.comprimento);
    assert!(perto(c.area_corte, 125.0), "área {}", c.area_corte);
    assert!(perto(cota_em(&c.escavacao, 5.0).unwrap(), 0.0));
    assert!(perto(cota_em(&c.escavacao, 7.5).unwrap(), -2.5));
    assert!(perto(cota_em(&c.escavacao, 10.0).unwrap(), -5.0));
    assert!(perto(cota_em(&c.escavacao, 35.0).unwrap(), 0.0));
    // a rocha (cota −20) cobre o corte inteiro: perfil de x = 0 a 40
    assert!(!c.rocha.is_empty());
    assert!(perto(cota_em(&c.rocha, 0.0).unwrap(), -20.0));
    assert!(perto(cota_em(&c.rocha, 40.0).unwrap(), -20.0));
    assert!(
        perto(x_maximo(&c.rocha), 40.0),
        "x máximo {}",
        x_maximo(&c.rocha)
    );
    // o terreno continua em 0
    assert!(perto(cota_em(&c.terreno, 20.0).unwrap(), 0.0));
}

#[test]
fn t2_k2_em_utm_com_rocha_soma_os_dois_trechos_e_a_rocha_segue_o_x_acumulado() {
    let res = c1_utm_com_rocha();
    // K2 em UTM: (E 499990; N 7000005) → (E 500010; N 7000005) → (E 500010; N 7000020)
    let c = cortar_cava(
        &res,
        &[
            en(499_990.0, 7_000_005.0),
            en(500_010.0, 7_000_005.0),
            en(500_010.0, 7_000_020.0),
        ],
    )
    .unwrap();
    assert!(perto(c.comprimento, 35.0), "comprimento {}", c.comprimento);
    assert!(perto(c.area_corte, 100.0), "área {}", c.area_corte);
    assert!(perto(cota_em(&c.escavacao, 5.0).unwrap(), 0.0));
    assert!(perto(cota_em(&c.escavacao, 10.0).unwrap(), -5.0));
    assert!(perto(cota_em(&c.escavacao, 25.0).unwrap(), -5.0));
    assert!(perto(cota_em(&c.escavacao, 30.0).unwrap(), 0.0));
    // rocha: o 1º trecho dá x de 0 a 20; o 2º trecho dá x de 20 a 35, com a cota −20 e não
    // a do terreno (0) nem recomeçando em 0
    assert!(perto(cota_em(&c.rocha, 10.0).unwrap(), -20.0));
    assert!(perto(cota_em(&c.rocha, 27.0).unwrap(), -20.0));
    assert!(
        perto(x_maximo(&c.rocha), 35.0),
        "x máximo {}",
        x_maximo(&c.rocha)
    );
}

#[test]
fn t2_rocha_inclinada_em_utm_confere_a_cota_no_segundo_trecho() {
    // K2 em UTM com a rocha inclinada: o 1º trecho tem N = 7 000 005 (cota −18,95) e o 2º sobe
    // de N 7 000 005 a 7 000 020. Valores de conta independente (python3 -I, interpolação no
    // plano da rocha ao longo do corte): x = 0 e 10 → −18,95; x = 21 → −18,94; x = 27 → −18,88;
    // x = 34 → −18,81; x = 35 → −18,80. Se a rocha fosse cortada de b para a (P1d), x = 21 e 34
    // dariam −18,81 e −18,94.
    let res = c1_utm_com_rocha_de(rocha_inclinada_em_utm());
    let c = cortar_cava(
        &res,
        &[
            en(499_990.0, 7_000_005.0),
            en(500_010.0, 7_000_005.0),
            en(500_010.0, 7_000_020.0),
        ],
    )
    .unwrap();
    assert!(perto(c.comprimento, 35.0), "comprimento {}", c.comprimento);
    assert!(perto(cota_em(&c.rocha, 0.0).unwrap(), -18.95));
    assert!(perto(cota_em(&c.rocha, 10.0).unwrap(), -18.95));
    assert!(
        perto(cota_em(&c.rocha, 21.0).unwrap(), -18.94),
        "x 21: {:?}",
        cota_em(&c.rocha, 21.0)
    );
    assert!(
        perto(cota_em(&c.rocha, 27.0).unwrap(), -18.88),
        "x 27: {:?}",
        cota_em(&c.rocha, 27.0)
    );
    assert!(
        perto(cota_em(&c.rocha, 34.0).unwrap(), -18.81),
        "x 34: {:?}",
        cota_em(&c.rocha, 34.0)
    );
    assert!(
        perto(x_maximo(&c.rocha), 35.0),
        "x máximo {}",
        x_maximo(&c.rocha)
    );
}

#[test]
fn corte_sem_comprimento_e_erro_de_dados() {
    let res = c1();
    let e = cortar_cava(&res, &[en(5.0, 5.0), en(5.0, 5.0)])
        .err()
        .unwrap();
    assert_eq!(e.codigo, 1);
    assert_eq!(e.mensagem, "corte sem comprimento");
}

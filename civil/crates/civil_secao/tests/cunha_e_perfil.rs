//! Cunha da superfície de escavação (decisão do diretor sobre o achado 9) e trechos de
//! rocha sobrepostos (achado 7), com o resultado esperado à mão no comentário.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use civil_base::{ErroCivil, Invalida, Material, Ponto2, Talude, TipoTalude};
use civil_secao::{
    Bermas, FAIXA_PADRAO, Lado, ParametrosLado, PerfilTransversal, Revestimento, SecaoTipoCanal,
};

fn p(x: f64, y: f64) -> Ponto2 {
    Ponto2::novo(x, y)
}

fn lado(h: f64) -> ParametrosLado {
    ParametrosLado {
        talude_rocha: Talude::novo(0.5, TipoTalude::Corte, Material::Rocha).unwrap(),
        bermas_rocha: Bermas::NENHUMA,
        largura_transicao: 0.0,
        talude_solo: Talude::novo(h, TipoTalude::Corte, Material::Solo).unwrap(),
        bermas_solo: Bermas::NENHUMA,
        talude_aterro: Talude::novo(2.0, TipoTalude::Aterro, Material::Solo).unwrap(),
    }
}

fn rev(h: f64) -> Option<Revestimento> {
    Some(Revestimento {
        espessura_fundo: 0.5,
        espessura_taludes: 0.5,
        altura: h,
        material: "concreto".into(),
    })
}

fn plano(z: f64) -> Vec<Ponto2> {
    vec![p(-300.0, z), p(300.0, z)]
}

fn perto(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-6, "esperado {b}, obtido {a}");
}

#[test]
fn cunha_a_45_graus() {
    // Talude 1:1, revestimento 0,5 até 3, terreno 5. Topo do revestimento: H = (5 + k; 3)
    // e Q = (5; 3) (k = 0,5·√2). A envoltória sobe na vertical em x = 5 + k até a face
    // (5 + k; 3 + k): triângulo de catetos k, área k²/2 = e²/sen 2θ = 0,25 por lado.
    let s = SecaoTipoCanal::nova(4.0, lado(1.0), lado(1.0), rev(3.0), FAIXA_PADRAO)
        .unwrap()
        .montar(&PerfilTransversal::novo(plano(5.0), vec![]).unwrap(), 0.0)
        .unwrap();
    perto(s.area_cunha_tin(Lado::Direito), 0.25);
    perto(s.area_cunha_tin(Lado::Esquerdo), 0.25);
    perto(s.area_cunha_tin_total(), 0.5);
}

#[test]
fn cunha_com_talude_vertical() {
    // Talude vertical, revestimento 0,5 até 3, terreno 5: a envoltória sobe em x = 2,5 de
    // 3 até o terreno (5). Cunha = e·(T − cota do topo) = 0,5·2 = 1,0 por lado.
    let s = SecaoTipoCanal::nova(4.0, lado(0.0), lado(0.0), rev(3.0), FAIXA_PADRAO)
        .unwrap()
        .montar(&PerfilTransversal::novo(plano(5.0), vec![]).unwrap(), 0.0)
        .unwrap();
    perto(s.area_cunha_tin(Lado::Direito), 1.0);
    perto(s.area_cunha_tin_total(), 2.0);
    let l = s.linha_de_superficie(Lado::Direito);
    let u = l[l.len() - 1];
    perto(u.x, 2.5);
    perto(u.y, 5.0);
}

#[test]
fn cunha_na_encosta_termina_no_terreno() {
    // Encosta do teste de correções (T = 3,1 até |x| = 5,1, depois desce 1:1). E termina a
    // paralela em X (sobre T), segue T até A = (5,2; 3), volta a Q = (5; 3) e sobe a face até
    // o pé (5,1; 3,1). A envoltória termina em X, sobre o terreno; a cunha é o triângulo
    // Q, A, pé: 0,2·0,1/2 = 0,01 por lado.
    let t = vec![
        p(-300.0, 3.1 - 294.9),
        p(-5.1, 3.1),
        p(5.1, 3.1),
        p(300.0, 3.1 - 294.9),
    ];
    let s = SecaoTipoCanal::nova(4.0, lado(1.0), lado(1.0), rev(3.0), FAIXA_PADRAO)
        .unwrap()
        .montar(&PerfilTransversal::novo(t, vec![]).unwrap(), 0.0)
        .unwrap();
    perto(s.area_cunha_tin(Lado::Direito), 0.01);
    let k = 0.5 * 2.0_f64.sqrt();
    let l = s.linha_de_superficie(Lado::Direito);
    let u = l[l.len() - 1];
    perto(u.x, (10.2 + k) / 2.0);
    perto(u.y, 3.1 - k / 2.0);
}

#[test]
fn sem_revestimento_nao_ha_cunha() {
    let s = SecaoTipoCanal::nova(4.0, lado(1.0), lado(1.0), None, FAIXA_PADRAO)
        .unwrap()
        .montar(&PerfilTransversal::novo(plano(5.0), vec![]).unwrap(), 0.0)
        .unwrap();
    perto(s.area_cunha_tin_total(), 0.0);
}

#[test]
fn trechos_de_rocha_sobrepostos_sao_rejeitados() {
    // Dois trechos que se sobrepõem em x ∈ [−1, 1], ou duplicados: a rocha seria somada
    // duas vezes. Erro de entrada.
    let sobrepostos = vec![
        vec![p(-300.0, 2.0), p(1.0, 2.0)],
        vec![p(-1.0, 2.0), p(300.0, 2.0)],
    ];
    assert_eq!(
        PerfilTransversal::novo(plano(5.0), sobrepostos).unwrap_err(),
        ErroCivil::EntradaInvalida(Invalida::TrechosSobrepostos)
    );
    let duplicados = vec![plano(2.0), plano(2.0)];
    assert_eq!(
        PerfilTransversal::novo(plano(5.0), duplicados).unwrap_err(),
        ErroCivil::EntradaInvalida(Invalida::TrechosSobrepostos)
    );
    // encostados (fim de um = início do outro) e fora de ordem: aceitos
    let encostados = vec![
        vec![p(0.0, 2.0), p(300.0, 2.0)],
        vec![p(-300.0, 2.0), p(0.0, 2.0)],
    ];
    assert!(PerfilTransversal::novo(plano(5.0), encostados).is_ok());
}

// ---------------------------------------------------------------------------------------
// Cunha por material (passo 3C2, parte B): a parte da cunha que está em rocha.
// ---------------------------------------------------------------------------------------

/// Lado com talude 1:1 em rocha e em solo: a face é a mesma reta qualquer que seja o regime,
/// então a cunha total não depende da cota da rocha.
fn lado_1_por_1() -> ParametrosLado {
    ParametrosLado {
        talude_rocha: Talude::novo(1.0, TipoTalude::Corte, Material::Rocha).unwrap(),
        ..lado(1.0)
    }
}

/// Seção da cunha a 45° (b = 4, talude 1:1, revestimento 0,5 até 3, terreno em 5, fundo em 0)
/// com os trechos de rocha `rochas` (cada um uma polilinha em planta).
fn cunha_com_rochas(rochas: Vec<Vec<Ponto2>>) -> civil_secao::SecaoCalculada {
    SecaoTipoCanal::nova(4.0, lado_1_por_1(), lado_1_por_1(), rev(3.0), FAIXA_PADRAO)
        .unwrap()
        .montar(&PerfilTransversal::novo(plano(5.0), rochas).unwrap(), 0.0)
        .unwrap()
}

/// Seção da cunha com a rocha horizontal na cota `zr` (limitada ao terreno pela seção).
fn cunha_com_rocha_em(zr: f64) -> civil_secao::SecaoCalculada {
    cunha_com_rochas(vec![plano(zr)])
}

#[test]
fn cunha_toda_em_rocha() {
    // Rocha em 4,5, acima do topo da cunha (3 + k = 3,707, k = 0,5·√2) e abaixo do terreno:
    // a cunha (triângulo Q = (5; 3), H = (5 + k; 3), (5 + k; 3 + k), área k²/2 = 0,25) está
    // toda em rocha: rocha = total = 0,25 por lado; solo = 0.
    let s = cunha_com_rocha_em(4.5);
    for l in [Lado::Esquerdo, Lado::Direito] {
        perto(s.area_cunha_tin(l), 0.25);
        perto(s.area_cunha_tin_rocha(l), 0.25);
    }
    // Rocha acima do terreno (em 8): limitada a T, a cunha continua toda em rocha.
    let s = cunha_com_rocha_em(8.0);
    perto(s.area_cunha_tin_rocha(Lado::Direito), 0.25);
}

#[test]
fn cunha_toda_em_solo() {
    // Rocha em −1, abaixo do fundo de E (−0,5): nada da cunha em rocha. Sem rocha: 0 também.
    let s = cunha_com_rocha_em(-1.0);
    for l in [Lado::Esquerdo, Lado::Direito] {
        perto(s.area_cunha_tin(l), 0.25);
        perto(s.area_cunha_tin_rocha(l), 0.0);
    }
    let s = SecaoTipoCanal::nova(4.0, lado(1.0), lado(1.0), rev(3.0), FAIXA_PADRAO)
        .unwrap()
        .montar(&PerfilTransversal::novo(plano(5.0), vec![]).unwrap(), 0.0)
        .unwrap();
    perto(s.area_cunha_tin_rocha(Lado::Direito), 0.0);
    perto(s.area_cunha_tin_rocha(Lado::Esquerdo), 0.0);
}

#[test]
fn rocha_cortando_a_cunha_no_meio() {
    // Rocha em 3 + k/2. Na altura u acima de 3 (0 ≤ u ≤ k) a cunha vai da face (x = 5 + u)
    // até a vertical da envoltória (x = 5 + k): largura k − u. Parte abaixo da rocha:
    // ∫₀^{k/2} (k − u) du = k²/2 − k²/8 = 3k²/8 = 3 · 0,5/8 = 0,1875 por lado; solo =
    // 0,25 − 0,1875 = 0,0625.
    let k = 0.5 * 2.0_f64.sqrt();
    let s = cunha_com_rocha_em(3.0 + 0.5 * k);
    for l in [Lado::Esquerdo, Lado::Direito] {
        perto(s.area_cunha_tin(l), 0.25);
        perto(s.area_cunha_tin_rocha(l), 0.1875);
        perto(s.area_cunha_tin(l) - s.area_cunha_tin_rocha(l), 0.0625);
    }
}

#[test]
fn rocha_inclinada_lados_diferentes() {
    // Rocha R(x) = 3,35 + 0,3x (x à direita do eixo, de −300 a 300). k = 0,5·√2 = 0,7071.
    // Cunha direita: x ∈ [5; 5 + k], z ∈ [3; x − 2]. R(5) = 4,85 > 3 + k = 3,707, logo a cunha
    // inteira fica abaixo de R e toda em rocha: 0,25.
    // Cunha esquerda: x ∈ [−5 − k; −5]. R(−5) = 1,85 < 3, logo nada dela está em rocha: 0.
    // O total dos dois lados continua 0,25 por lado (a cunha não depende da rocha).
    let s = cunha_com_rochas(vec![vec![p(-300.0, 3.35 - 90.0), p(300.0, 3.35 + 90.0)]]);
    perto(s.area_cunha_tin(Lado::Direito), 0.25);
    perto(s.area_cunha_tin(Lado::Esquerdo), 0.25);
    perto(s.area_cunha_tin_rocha(Lado::Direito), 0.25);
    perto(s.area_cunha_tin_rocha(Lado::Esquerdo), 0.0);
}

#[test]
fn dois_trechos_de_rocha() {
    // Rocha em dois trechos na cota 4,5 (acima do topo da cunha, 3,707): de −300 a −1, e de 1
    // a 300. A cunha direita (x ∈ [5; 5 + k]) está no segundo trecho e a esquerda (x ∈
    // [−5 − k; −5]) no primeiro. Cada uma fica toda em rocha, cada uma num trecho: 0,25 e 0,25.
    // Mata o bug de só considerar o primeiro trecho.
    let s = cunha_com_rochas(vec![
        vec![p(-300.0, 4.5), p(-1.0, 4.5)],
        vec![p(1.0, 4.5), p(300.0, 4.5)],
    ]);
    perto(s.area_cunha_tin_rocha(Lado::Direito), 0.25);
    perto(s.area_cunha_tin_rocha(Lado::Esquerdo), 0.25);
}

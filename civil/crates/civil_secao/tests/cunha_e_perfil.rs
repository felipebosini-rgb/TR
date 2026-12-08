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

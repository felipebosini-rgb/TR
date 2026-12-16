//! Cava em terreno íngreme, ligação por lance (rodada 2 do briefing 1 da parte 1): I1, I2, I3 e I8
//! (volume de corte). Cada caso confere o valor medido nesta rodada com tolerância relativa 1e-6 e,
//! também, a faixa do oráculo (regra 7 do briefing). Cava `I`: retângulo (0,0)-(20,10), cota 0,
//! talude H:V 1 em solo e rocha, bermas de solo 2 x 1, passo 2, flecha 0,002, faixa 200.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::float_cmp
)]

use civil_base::{Material, Origem, Ponto2, Ponto3, Talude, TipoTalude};
use civil_secao::{
    ANGULO_LEQUE_PADRAO, Bermas, ParametrosCava, ParametrosLado, Patamar, calcular_cava,
};
use civil_superficie::{Tin, VolumesEntreSuperficies};
use civil_volume::volume_da_cava;

fn terreno(z: impl Fn(f64, f64) -> f64) -> Tin {
    let f = |x: f64, y: f64| Ponto3::novo(x, y, z(x, y));
    let pts = [
        f(-100.0, -100.0),
        f(150.0, -100.0),
        f(150.0, 150.0),
        f(-100.0, 150.0),
    ];
    Tin::de_triangulos(
        Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap(),
        &pts,
        &[[0, 1, 2], [0, 2, 3]],
    )
    .unwrap()
    .0
}

fn lado_i() -> ParametrosLado {
    ParametrosLado {
        talude_rocha: Talude::novo(1.0, TipoTalude::Corte, Material::Rocha).unwrap(),
        bermas_rocha: Bermas::NENHUMA,
        largura_transicao: 0.0,
        talude_solo: Talude::novo(1.0, TipoTalude::Corte, Material::Solo).unwrap(),
        bermas_solo: Bermas {
            altura: 2.0,
            largura: 1.0,
        },
        talude_aterro: Talude::novo(1.5, TipoTalude::Aterro, Material::Solo).unwrap(),
    }
}

fn volumes_i(terr: &Tin, rocha: Option<&Tin>) -> VolumesEntreSuperficies {
    volumes_com(lado_i(), terr, rocha, 1.0)
}

/// Volumes da cava `I` com os parâmetros laterais e o ângulo do leque dados (mesma caixa, passo e flecha de `volumes_i`).
fn volumes_com(
    lado: ParametrosLado,
    terr: &Tin,
    rocha: Option<&Tin>,
    angulo: f64,
) -> VolumesEntreSuperficies {
    let contorno = vec![
        Ponto2::novo(0.0, 0.0),
        Ponto2::novo(20.0, 0.0),
        Ponto2::novo(20.0, 10.0),
        Ponto2::novo(0.0, 10.0),
    ];
    let pats = [Patamar::novo("i", contorno, 0.0)];
    let mut par = ParametrosCava::com_talude(lado);
    par.passo = 2.0;
    par.flecha = 0.002;
    par.angulo_leque = angulo;
    let cava = calcular_cava(&pats, terr, rocha, &par).unwrap();
    volume_da_cava(&cava, terr, rocha).unwrap().volumes
}

/// Confere `medido` com `esperado` a 1e-6 relativo (folga absoluta mínima 1e-6).
fn confere_medido(caso: &str, medido: f64, esperado: f64) {
    let folga = (1e-6 * esperado.abs()).max(1e-6);
    assert!(
        (medido - esperado).abs() <= folga,
        "{caso}: medido {medido} esperado {esperado} (folga {folga})"
    );
}

/// Confere `medido` com a faixa do oráculo `oraculo ± faixa`.
fn confere_faixa(caso: &str, medido: f64, oraculo: f64, faixa: f64) {
    assert!(
        (medido - oraculo).abs() <= faixa,
        "{caso}: medido {medido} fora de {oraculo} ± {faixa}"
    );
}

/// I1: gx 0,3, gy 0,1, ângulo do leque fino (1°). Antigo (flecha 0,002, sem ângulo) 5996,825887412201; novo
/// medido em 16/12/2026 com 1°: 5997,022765402302. Oráculo 5997,199 ± 3,0.
#[test]
fn i1_volume_encosta() {
    let v = volumes_i(&terreno(|x, y| 3.0 + 0.3 * x + 0.1 * y), None);
    confere_medido("I1 corte_total", v.corte_total, 5997.022765402302);
    confere_faixa("I1 corte_total", v.corte_total, 5997.199, 3.0);
}

/// I1 com o ângulo padrão (3°): mesmo terreno, flecha 0,002 (que não entra no leque). Medido em 16/12/2026:
/// 5995,726435690944 (3°: 30 passos por canto de 90°). Oráculo 5997,199 ± 3,0.
#[test]
fn i1_volume_encosta_angulo_padrao_3() {
    let v = volumes_com(
        lado_i(),
        &terreno(|x, y| 3.0 + 0.3 * x + 0.1 * y),
        None,
        ANGULO_LEQUE_PADRAO,
    );
    confere_medido("I1 3° corte_total", v.corte_total, 5995.726435690944);
    confere_faixa("I1 3° corte_total", v.corte_total, 5997.199, 3.0);
}

/// I2: gx 0,5, gy 0,1, ângulo 1°. Antigo 28914,390217103322; novo medido em 16/12/2026 com 1°: 28763,433207644597. Oráculo corrigido
/// (grade x ∈ [−60, 120), y ∈ [−60, 80), h 0,02) 28766,251 ± 14,4.
#[test]
fn i2_volume_encosta_forte() {
    let v = volumes_i(&terreno(|x, y| 3.0 + 0.5 * x + 0.1 * y), None);
    confere_medido("I2 corte_total", v.corte_total, 28763.433207644597);
    confere_faixa("I2 corte_total", v.corte_total, 28766.251, 14.4);
}

/// I3: terreno plano z = 3, ângulo fino (1°). Antigo (flecha 0,002, sem ângulo) 977,0928896469851; medido em
/// 16/12/2026 com 1°: 977,1214973806655. Oráculo 977,124 ± 0,5.
#[test]
fn i3_terreno_plano_fino() {
    let v = volumes_i(&terreno(|_, _| 3.0), None);
    confere_medido("I3 corte_total", v.corte_total, 977.1214973806655);
    confere_faixa("I3 corte_total", v.corte_total, 977.124, 0.5);
}

/// I3 com o ângulo padrão (3°): medido em 16/12/2026, 977,1023606186495. Oráculo 977,124 ± 0,5.
#[test]
fn i3_terreno_plano_angulo_padrao_3() {
    let v = volumes_com(lado_i(), &terreno(|_, _| 3.0), None, ANGULO_LEQUE_PADRAO);
    confere_medido("I3 3° corte_total", v.corte_total, 977.1023606186495);
    confere_faixa("I3 3° corte_total", v.corte_total, 977.124, 0.5);
}

/// I8: terreno de I1 (gx 0,3, gy 0,1) com rocha TIN plana z = −2 + 0,3·x (mesma caixa; rocha 1:1,
/// igual ao solo), ângulo 1°. Antigo (rodada 2, terreno plano z = 3): 935,0049364302739; antigo neste terreno
/// 4530,929286168332. Medido em 16/12/2026 (bisseção de 60 passos): total 4525,816200600632, rocha
/// 505,18350503629364. Oráculo independente do revisor 4526,548 ± 2,3.
#[test]
fn i8_rocha_que_aparece_perto_do_oraculo() {
    let rocha = terreno(|x, _| -2.0 + 0.3 * x);
    let v = volumes_i(&terreno(|x, y| 3.0 + 0.3 * x + 0.1 * y), Some(&rocha));
    confere_medido("I8 corte_total", v.corte_total, 4525.816200600632);
    confere_faixa("I8 corte_total", v.corte_total, 4526.548, 2.3);
    confere_medido("I8 corte_rocha", v.corte_rocha, 505.18350503629364);
}

/// Talude de rocha 1:4 com transição de 0,5 m (I9): a rocha muda a assinatura dos raios sem prefixo.
fn lado_rocha_com_transicao() -> ParametrosLado {
    ParametrosLado {
        talude_rocha: Talude::novo(0.25, TipoTalude::Corte, Material::Rocha).unwrap(),
        largura_transicao: 0.5,
        ..lado_i()
    }
}

/// I9: mudança no meio. Terreno de I1 (gx 0,3, gy 0,1), rocha TIN z = −2 + 0,3·x, talude de rocha
/// H:V 0,25 e transição 0,5: a assinatura muda sem prefixo ao longo das arestas. Trava o volume a
/// 1e-6 relativo (mata A17 e A18 do revisor), com ângulo 1°. Medido em 16/12/2026: total 3430,7091743413216,
/// rocha 309,0588305187266.
#[test]
fn i9_mudanca_no_meio_com_rocha_1_4_e_transicao() {
    let rocha = terreno(|x, _| -2.0 + 0.3 * x);
    let v = volumes_com(
        lado_rocha_com_transicao(),
        &terreno(|x, y| 3.0 + 0.3 * x + 0.1 * y),
        Some(&rocha),
        1.0,
    );
    confere_medido("I9 corte_total", v.corte_total, 3430.7091743413216);
    confere_medido("I9 corte_rocha", v.corte_rocha, 309.0588305187266);
}

/// TIN em grade como a sonda do diretor (`Terr::tin`): 481 x 421 pontos de 0,5 m a partir de (−80, −80).
fn tin_grade(z: impl Fn(f64, f64) -> f64) -> Tin {
    let (x0, y0, h, nx, ny) = (-80.0, -80.0, 0.5, 481_usize, 421_usize);
    let mut pts = Vec::with_capacity(nx * ny);
    for j in 0..ny {
        for i in 0..nx {
            let x = x0 + h * i as f64;
            let y = y0 + h * j as f64;
            pts.push(Ponto3::novo(x, y, z(x, y)));
        }
    }
    let mut faces: Vec<[u32; 3]> = Vec::new();
    for j in 0..ny - 1 {
        for i in 0..nx - 1 {
            let a = (j * nx + i) as u32;
            let b = a + 1;
            let c = a + nx as u32 + 1;
            let d = a + nx as u32;
            faces.push([a, b, c]);
            faces.push([a, c, d]);
        }
    }
    Tin::de_triangulos(Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap(), &pts, &faces)
        .unwrap()
        .0
}

/// TIN plano de dois triângulos sobre a caixa (−150, −150)-(250, 250), como a sonda.
fn tin_plano_sonda(z: impl Fn(f64, f64) -> f64) -> Tin {
    let f = |x: f64, y: f64| Ponto3::novo(x, y, z(x, y));
    let pts = [
        f(-150.0, -150.0),
        f(250.0, -150.0),
        f(250.0, 250.0),
        f(-150.0, 250.0),
    ];
    Tin::de_triangulos(
        Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap(),
        &pts,
        &[[0, 1, 2], [0, 2, 3]],
    )
    .unwrap()
    .0
}

/// Volumes de uma cava de vários patamares com o talude de I, passo 2 e flecha dada.
fn volumes_patamares(pats: &[Patamar], terr: &Tin, flecha: f64) -> VolumesEntreSuperficies {
    volumes_patamares_angulo(pats, terr, flecha, ANGULO_LEQUE_PADRAO)
}

/// Volumes de uma cava de vários patamares com o talude de I, passo 2, flecha e ângulo do leque dados.
fn volumes_patamares_angulo(
    pats: &[Patamar],
    terr: &Tin,
    flecha: f64,
    angulo: f64,
) -> VolumesEntreSuperficies {
    let mut par = ParametrosCava::com_talude(lado_i());
    par.passo = 2.0;
    par.flecha = flecha;
    par.angulo_leque = angulo;
    let cava = calcular_cava(pats, terr, None, &par).unwrap();
    volume_da_cava(&cava, terr, None).unwrap().volumes
}

fn ret_pats(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Ponto2> {
    vec![
        Ponto2::novo(x0, y0),
        Ponto2::novo(x1, y0),
        Ponto2::novo(x1, y1),
        Ponto2::novo(x0, y1),
    ]
}

/// D8 (a): dois patamares (ret 0,0-20,10 cota 0 e ret 24,−2-40,12 cota 2), terreno ondulado
/// z = 3 + 0,3·x − 0,2·y + sen(x/4)·cos(y/5), TIN de 0,5 m. Antes: AreaInconsistente. Sonda com flecha 0,002 (antes de 16/12/2026): 16052,515186; com
/// ângulo 3° (padrão), medido em 16/12/2026: 16049,815854631335 (−2,70 m³), dentro de ±0,05%.
#[test]
fn d8_dois_patamares_ondulado_0_3_menos_0_2_sem_area_inconsistente() {
    let t = tin_grade(|x, y| 3.0 + 0.3 * x - 0.2 * y + (x / 4.0).sin() * (y / 5.0).cos());
    let pats = [
        Patamar::novo("s", ret_pats(0.0, 0.0, 20.0, 10.0), 0.0),
        Patamar::novo("e0", ret_pats(24.0, -2.0, 40.0, 12.0), 2.0),
    ];
    let v = volumes_patamares(&pats, &t, 0.002);
    confere_faixa(
        "D8a corte_total",
        v.corte_total,
        16052.515186,
        16052.515186 * 0.0005,
    );
}

/// D8 (b): mesmo desenho, terreno ondulado z = 3 + 0,35·x − 0,2·y + sen(x/4)·cos(y/5). Sonda com flecha 0,002: 25100,797974; com ângulo 3° (padrão),
/// medido em 16/12/2026: 25097,036864438207 (−3,76 m³), dentro de ±0,05%.
#[test]
fn d8_dois_patamares_ondulado_0_35_menos_0_2_sem_area_inconsistente() {
    let t = tin_grade(|x, y| 3.0 + 0.35 * x - 0.2 * y + (x / 4.0).sin() * (y / 5.0).cos());
    let pats = [
        Patamar::novo("s", ret_pats(0.0, 0.0, 20.0, 10.0), 0.0),
        Patamar::novo("e0", ret_pats(24.0, -2.0, 40.0, 12.0), 2.0),
    ];
    let v = volumes_patamares(&pats, &t, 0.002);
    confere_faixa(
        "D8b corte_total",
        v.corte_total,
        25100.797974,
        25100.797974 * 0.0005,
    );
}

/// D8 (c): L (cota 0) com retângulo 14,14-26,24 (cota 1), terreno plano z = 3 + 0,45·x + 0,15·y.
/// Sonda com flecha 0,002: 46230,262694; com ângulo 3° (padrão), medido em 16/12/2026: 46227,3539242211
/// (−2,91 m³), dentro de ±0,05%.
#[test]
fn d8_l_com_retangulo_acima_plano_sem_area_inconsistente() {
    let t = tin_plano_sonda(|x, y| 3.0 + 0.45 * x + 0.15 * y);
    let l = vec![
        Ponto2::novo(0.0, 0.0),
        Ponto2::novo(20.0, 0.0),
        Ponto2::novo(20.0, 10.0),
        Ponto2::novo(10.0, 10.0),
        Ponto2::novo(10.0, 20.0),
        Ponto2::novo(0.0, 20.0),
    ];
    let pats = [
        Patamar::novo("s", l, 0.0),
        Patamar::novo("e0", ret_pats(14.0, 14.0, 26.0, 24.0), 1.0),
    ];
    let v = volumes_patamares(&pats, &t, 0.002);
    confere_faixa(
        "D8c corte_total",
        v.corte_total,
        46230.262694,
        46230.262694 * 0.0005,
    );
}

/// B07: raio vazio no meio de uma aresta (vale). Retângulo 20 x 10, terreno z = −1 + 0,4·|x − 10|
/// (TIN de 0,5 m), ângulo do leque fino (1°). Com a ponte (mutante B07), o corte vai a 695,859 e a área a
/// 624,58; a asserção `corte_total < 695,859 − 0,2` pega a ponte com folga de 0,2 m³.
/// Medido em 16/12/2026 com 1°: corte 695,5593357971067, área 615,0239345257235 (faixas ±0,05 e ±0,1).
/// Antes (leque pela flecha 0,002): corte 695,4988409285123, área 614,9751031089116. Com 3°, o corte
/// é 695,4426217816688 (fora desta faixa; por isso o teste usa 1°).
#[test]
fn b07_raio_vazio_no_meio_da_aresta_nao_faz_ponte() {
    let t = tin_grade(|x, _| -1.0 + 0.4 * (x - 10.0).abs());
    let pats = [Patamar::novo("s", ret_pats(0.0, 0.0, 20.0, 10.0), 0.0)];
    let v = volumes_patamares_angulo(&pats, &t, 0.002, 1.0);
    confere_faixa("B07 corte_total", v.corte_total, 695.5593357971067, 0.05);
    confere_faixa(
        "B07 area_escavacao",
        v.area_escavacao,
        615.0239345257235,
        0.1,
    );
    assert!(
        v.corte_total < 695.859 - 0.2,
        "B07: corte {} chegou à ponte (695,859)",
        v.corte_total
    );
}

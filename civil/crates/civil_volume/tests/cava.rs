//! Testes de integração de volume da cava (`volume_da_cava`): C1 a C14.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::time::Instant;

use civil_base::{Material, Origem, Ponto2, Ponto3, Talude, TipoTalude, tol};
use civil_secao::{Bermas, ParametrosCava, ParametrosLado, Patamar, calcular_cava};
use civil_superficie::Tin;
use civil_volume::{AvisoVolumeCava, volume_da_cava};

fn origem_zero() -> Origem {
    Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap()
}

fn p(x: f64, y: f64) -> Ponto2 {
    Ponto2::novo(x, y)
}

fn terreno_func(x0: f64, y0: f64, x1: f64, y1: f64, z: impl Fn(f64, f64) -> f64) -> Tin {
    let pts = [
        Ponto3::novo(x0, y0, z(x0, y0)),
        Ponto3::novo(x1, y0, z(x1, y0)),
        Ponto3::novo(x1, y1, z(x1, y1)),
        Ponto3::novo(x0, y1, z(x0, y1)),
    ];
    Tin::de_triangulos(origem_zero(), &pts, &[[0, 1, 2], [0, 2, 3]])
        .unwrap()
        .0
}

fn terreno_plano(x0: f64, y0: f64, x1: f64, y1: f64, z: f64) -> Tin {
    terreno_func(x0, y0, x1, y1, |_, _| z)
}

fn talude_padrao(h_solo: f64, h_rocha: f64) -> ParametrosLado {
    ParametrosLado {
        talude_rocha: Talude::novo(h_rocha, TipoTalude::Corte, Material::Rocha).unwrap(),
        bermas_rocha: Bermas::NENHUMA,
        largura_transicao: 0.0,
        talude_solo: Talude::novo(h_solo, TipoTalude::Corte, Material::Solo).unwrap(),
        bermas_solo: Bermas::NENHUMA,
        talude_aterro: Talude::novo(1.5, TipoTalude::Aterro, Material::Solo).unwrap(),
    }
}

fn ret(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Ponto2> {
    vec![p(x0, y0), p(x1, y0), p(x1, y1), p(x0, y1)]
}

/// Leque de 3° (padrão), 16/12/2026; antes, com flecha 0,05: 1879,409523.
#[test]
fn c1_gabarito_20_10_5_talude_1_para_1() {
    let terreno = terreno_plano(-50.0, -50.0, 70.0, 60.0, 0.0);
    let pat = Patamar::novo("cava", ret(0.0, 0.0, 20.0, 10.0), -5.0);
    let par = ParametrosCava::com_talude(talude_padrao(1.0, 1.0));
    let cava = calcular_cava(&[pat], &terreno, None, &par).unwrap();
    let rel = volume_da_cava(&cava, &terreno, None).unwrap();

    assert!(
        (rel.volumes.corte_total - 1880.8398906073596).abs() <= 1e-5,
        "C1 = {:.6}",
        rel.volumes.corte_total
    );
    assert!(rel.avisos.contains(&AvisoVolumeCava::SemRocha));
}

#[test]
fn c1b_gabarito_leque_fino() {
    let terreno = terreno_plano(-50.0, -50.0, 70.0, 60.0, 0.0);
    let pat = Patamar::novo("cava", ret(0.0, 0.0, 20.0, 10.0), -5.0);
    let mut par = ParametrosCava::com_talude(talude_padrao(1.0, 1.0));
    par.flecha = 0.0005;
    par.angulo_leque = 1.0;
    let cava = calcular_cava(&[pat], &terreno, None, &par).unwrap();
    let rel = volume_da_cava(&cava, &terreno, None).unwrap();

    assert!(
        (rel.volumes.corte_total - 1880.8930482796263).abs() <= 1e-5,
        "C1b = {:.6}",
        rel.volumes.corte_total
    );
}

#[test]
fn c2_e_c2b_dois_patamares_e_ordem_invariante() {
    let terreno = terreno_plano(-50.0, -50.0, 80.0, 70.0, 0.0);
    let p1 = Patamar::novo("fundo", ret(0.0, 0.0, 14.0, 10.0), -5.0);
    let p2 = Patamar::novo("raso", ret(10.0, 0.0, 24.0, 10.0), -3.0);
    let par = ParametrosCava::com_talude(talude_padrao(1.0, 1.0));

    let c_ab = calcular_cava(&[p1.clone(), p2.clone()], &terreno, None, &par).unwrap();
    let r_ab = volume_da_cava(&c_ab, &terreno, None).unwrap();

    let c_ba = calcular_cava(&[p2, p1], &terreno, None, &par).unwrap();
    let r_ba = volume_da_cava(&c_ba, &terreno, None).unwrap();

    assert!(r_ab.volumes.corte_total > 0.0);
    assert!(
        (r_ab.volumes.corte_total - r_ba.volumes.corte_total).abs() <= 1e-4,
        "C2 vs C2b: {} vs {}",
        r_ab.volumes.corte_total,
        r_ba.volumes.corte_total
    );
}

#[test]
fn c3_rocha_vertical() {
    let terreno = terreno_plano(-50.0, -50.0, 70.0, 60.0, 0.0);
    let rocha = terreno_plano(-50.0, -50.0, 70.0, 60.0, -3.5);
    let pat = Patamar::novo("cava", ret(0.0, 0.0, 20.0, 10.0), -5.5);
    let par = ParametrosCava::com_talude(talude_padrao(1.0, 0.0));
    let cava = calcular_cava(&[pat], &terreno, Some(&rocha), &par).unwrap();
    let rel = volume_da_cava(&cava, &terreno, Some(&rocha)).unwrap();

    assert!(
        (rel.volumes.corte_rocha - 400.060).abs() <= 0.1,
        "C3 rocha = {:.6}",
        rel.volumes.corte_rocha
    );
    assert!(
        (rel.volumes.corte_total - (rel.volumes.corte_solo + rel.volumes.corte_rocha)).abs()
            <= tol::VOLUME
    );
    assert!(rel.volumes.corte_total > rel.volumes.corte_rocha);
}

#[test]
fn c4_contorno_em_l() {
    let terreno = terreno_plano(-50.0, -50.0, 80.0, 80.0, 0.0);
    let pat = Patamar::novo(
        "L",
        vec![
            p(0.0, 0.0),
            p(20.0, 0.0),
            p(20.0, 10.0),
            p(10.0, 10.0),
            p(10.0, 20.0),
            p(0.0, 20.0),
        ],
        -5.0,
    );
    let par = ParametrosCava::com_talude(talude_padrao(1.0, 0.5));
    let cava = calcular_cava(&[pat], &terreno, None, &par).unwrap();
    let rel = volume_da_cava(&cava, &terreno, None).unwrap();

    // Fundo = 300 m² * 5 m = 1500 m³, mais taludes
    assert!(rel.volumes.corte_total > 1500.0);
    assert!((rel.volumes.corte_solo - rel.volumes.corte_total).abs() <= tol::VOLUME);
}

#[test]
fn c5_terreno_inclinado() {
    let terreno = terreno_func(-50.0, -50.0, 80.0, 80.0, |x, y| 0.1 * x + 0.05 * y);
    let pat = Patamar::novo("incl", ret(0.0, 0.0, 20.0, 10.0), -5.0);
    let par = ParametrosCava::com_talude(talude_padrao(1.0, 0.5));
    let cava = calcular_cava(&[pat], &terreno, None, &par).unwrap();
    let rel = volume_da_cava(&cava, &terreno, None).unwrap();

    assert!(rel.volumes.corte_total > 1879.409523);
    assert!(rel.volumes.aterro <= tol::VOLUME);
}

#[test]
fn c6_poco_fundo() {
    let terreno = terreno_plano(-50.0, -50.0, 70.0, 60.0, 0.0);
    let pat = Patamar::novo("poco", ret(0.0, 0.0, 6.0, 6.0), -8.0);
    let par = ParametrosCava::com_talude(talude_padrao(0.5, 0.5));
    let cava = calcular_cava(&[pat], &terreno, None, &par).unwrap();
    let rel = volume_da_cava(&cava, &terreno, None).unwrap();

    // Fundo = 36 * 8 = 288 m³, 4 lados = 4 * 6 * (4 * 8 / 2) = 384 m³, cantos R=4 -> ~800-1000 m³
    assert!(rel.volumes.corte_total > 672.0);
}

#[test]
fn c7_bermas_em_solo() {
    let terreno = terreno_plano(-80.0, -80.0, 100.0, 90.0, 0.0);
    let pat = Patamar::novo("bermas", ret(0.0, 0.0, 20.0, 10.0), -6.0);
    let mut lado = talude_padrao(1.0, 0.5);
    lado.bermas_solo = Bermas {
        altura: 3.0,
        largura: 2.0,
    };
    let par = ParametrosCava::com_talude(lado);
    let cava = calcular_cava(&[pat], &terreno, None, &par).unwrap();
    let rel = volume_da_cava(&cava, &terreno, None).unwrap();

    let par_sem = ParametrosCava::com_talude(talude_padrao(1.0, 0.5));
    let cava_sem = calcular_cava(
        &[Patamar::novo("sem", ret(0.0, 0.0, 20.0, 10.0), -6.0)],
        &terreno,
        None,
        &par_sem,
    )
    .unwrap();
    let rel_sem = volume_da_cava(&cava_sem, &terreno, None).unwrap();

    // Bermas aumentam o volume escavado
    assert!(rel.volumes.corte_total > rel_sem.volumes.corte_total);
}

#[test]
fn c8_rocha_inclinada() {
    let terreno = terreno_plano(-50.0, -50.0, 80.0, 80.0, 0.0);
    let rocha = terreno_func(-50.0, -50.0, 80.0, 80.0, |x, _| -3.0 + 0.05 * x);
    let pat = Patamar::novo("cava", ret(0.0, 0.0, 20.0, 10.0), -5.0);
    let par = ParametrosCava::com_talude(talude_padrao(1.0, 0.25));
    let cava = calcular_cava(&[pat], &terreno, Some(&rocha), &par).unwrap();
    let rel = volume_da_cava(&cava, &terreno, Some(&rocha)).unwrap();

    assert!(rel.volumes.corte_rocha > 0.0);
    assert!(rel.volumes.corte_solo > 0.0);
    assert!(
        (rel.volumes.corte_total - (rel.volumes.corte_solo + rel.volumes.corte_rocha)).abs()
            <= tol::VOLUME
    );
}

#[test]
fn c9_volume_acima_do_terreno() {
    let terreno = terreno_plano(-50.0, -50.0, 70.0, 60.0, 0.0);
    let pat = Patamar::novo("alto", ret(0.0, 0.0, 10.0, 10.0), 3.0);
    let par = ParametrosCava::com_talude(talude_padrao(1.0, 0.5));
    let cava = calcular_cava(&[pat], &terreno, None, &par).unwrap();
    let rel = volume_da_cava(&cava, &terreno, None).unwrap();

    assert!(rel.volumes.corte_total <= tol::VOLUME);
    assert!((rel.volumes.aterro - 300.0).abs() <= tol::VOLUME);
    assert!(rel.avisos.contains(&AvisoVolumeCava::PatamarAcimaDoTerreno));
}

#[test]
fn c10_terreno_duas_aguas() {
    // Terreno em duas águas com cumeeira em x = 10
    let pts = [
        Ponto3::novo(-50.0, -50.0, 0.0),
        Ponto3::novo(10.0, -50.0, 3.0),
        Ponto3::novo(70.0, -50.0, 0.0),
        Ponto3::novo(-50.0, 60.0, 0.0),
        Ponto3::novo(10.0, 60.0, 3.0),
        Ponto3::novo(70.0, 60.0, 0.0),
    ];
    let faces = [[0, 1, 4], [0, 4, 3], [1, 2, 5], [1, 5, 4]];
    let terreno = Tin::de_triangulos(origem_zero(), &pts, &faces).unwrap().0;

    let pat = Patamar::novo("cava", ret(0.0, 0.0, 20.0, 10.0), -4.0);
    let par = ParametrosCava::com_talude(talude_padrao(1.0, 0.5));
    let cava = calcular_cava(&[pat], &terreno, None, &par).unwrap();
    let rel = volume_da_cava(&cava, &terreno, None).unwrap();

    assert!(rel.volumes.corte_total > 0.0);
    assert!(rel.volumes.aterro <= tol::VOLUME);
}

#[test]
fn c11_tres_patamares_tempo_debug_menor_que_10s() {
    let terreno = terreno_plano(-60.0, -60.0, 100.0, 100.0, 0.0);
    let rocha = terreno_plano(-60.0, -60.0, 100.0, 100.0, -3.5);
    let p1 = Patamar::novo("p1", ret(0.0, 0.0, 12.0, 10.0), -5.0);
    let p2 = Patamar::novo("p2", ret(10.0, 2.0, 22.0, 12.0), -4.0);
    let p3 = Patamar::novo("p3", ret(18.0, 4.0, 30.0, 14.0), -3.0);
    let par = ParametrosCava::com_talude(talude_padrao(1.0, 0.5));

    let inicio = Instant::now();
    let cava = calcular_cava(&[p1, p2, p3], &terreno, Some(&rocha), &par).unwrap();
    let rel = volume_da_cava(&cava, &terreno, Some(&rocha)).unwrap();
    let dur = inicio.elapsed().as_secs_f64();

    assert!(dur <= 10.0, "C11 demorou {dur:.3} s (> 10 s)");
    assert!(rel.volumes.corte_rocha > 0.0);
    assert!(
        (rel.volumes.corte_total - (rel.volumes.corte_solo + rel.volumes.corte_rocha)).abs()
            <= tol::VOLUME
    );
}

#[test]
fn c12_contorno_em_u_com_rocha() {
    let terreno = terreno_plano(-50.0, -50.0, 80.0, 80.0, 0.0);
    let rocha = terreno_plano(-50.0, -50.0, 80.0, 80.0, -3.0);
    let u = Patamar::novo(
        "U",
        vec![
            p(0.0, 0.0),
            p(30.0, 0.0),
            p(30.0, 20.0),
            p(20.0, 20.0),
            p(20.0, 10.0),
            p(10.0, 10.0),
            p(10.0, 20.0),
            p(0.0, 20.0),
        ],
        -5.0,
    );
    let par = ParametrosCava::com_talude(talude_padrao(1.0, 0.5));
    let cava = calcular_cava(&[u], &terreno, Some(&rocha), &par).unwrap();
    let rel = volume_da_cava(&cava, &terreno, Some(&rocha)).unwrap();

    assert!(rel.volumes.corte_rocha > 0.0);
    assert!(rel.volumes.corte_solo > 0.0);
    assert!(
        (rel.volumes.corte_total - (rel.volumes.corte_solo + rel.volumes.corte_rocha)).abs()
            <= tol::VOLUME
    );
}

#[test]
fn c13_contorno_em_l_com_rocha() {
    let terreno = terreno_plano(-50.0, -50.0, 80.0, 80.0, 0.0);
    let rocha = terreno_plano(-50.0, -50.0, 80.0, 80.0, -3.0);
    let l = Patamar::novo(
        "L",
        vec![
            p(0.0, 0.0),
            p(20.0, 0.0),
            p(20.0, 10.0),
            p(10.0, 10.0),
            p(10.0, 20.0),
            p(0.0, 20.0),
        ],
        -5.0,
    );
    let par = ParametrosCava::com_talude(talude_padrao(1.0, 0.5));
    let cava = calcular_cava(&[l], &terreno, Some(&rocha), &par).unwrap();
    let rel = volume_da_cava(&cava, &terreno, Some(&rocha)).unwrap();

    assert!(rel.volumes.corte_rocha > 0.0);
    assert!(rel.volumes.corte_solo > 0.0);
    assert!(
        (rel.volumes.corte_total - (rel.volumes.corte_solo + rel.volumes.corte_rocha)).abs()
            <= tol::VOLUME
    );
}

/// Leque de 3° (padrão), 16/12/2026; antes, com flecha 0,05: 1996,768113.
#[test]
fn c14_regularizacao_do_patamar() {
    let terreno = terreno_plano(-50.0, -50.0, 70.0, 60.0, 0.0);
    let pat = Patamar::novo("reg", ret(0.0, 0.0, 20.0, 10.0), -5.0).com_regularizacao(0.20);
    let par = ParametrosCava::com_talude(talude_padrao(1.0, 1.0));
    let cava = calcular_cava(&[pat], &terreno, None, &par).unwrap();
    let rel = volume_da_cava(&cava, &terreno, None).unwrap();

    assert!(
        (rel.volumes.corte_total - 1998.377082708157).abs() <= 1e-5,
        "C14 = {:.6}",
        rel.volumes.corte_total
    );
    assert!((cava.regularizacoes()[0].cota_fundo - (-5.20)).abs() <= tol::COMPRIMENTO);
}

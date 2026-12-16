//! Gabarito numérico da cava (revisão R1): casos C2 a C16 e P1, P6 com o número medido
//! pela sonda do revisor. Cada caso confere `corte_total`, `corte_rocha` e `area_escavacao`
//! com tolerância relativa 1e-6 (folga absoluta mínima 1e-6), salvo os casos de giro (C16).
//! Valores medidos com o leque de 3°, 16/12/2026; antes, flecha 0,05 (ver o comentário de cada constante).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use civil_base::{Material, Origem, Ponto2, Ponto3, Talude, TipoTalude};
use civil_secao::{Bermas, ParametrosCava, ParametrosLado, Patamar, calcular_cava};
use civil_superficie::{Tin, VolumesEntreSuperficies};
use civil_volume::volume_da_cava;

fn o() -> Origem {
    Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap()
}

fn p(x: f64, y: f64) -> Ponto2 {
    Ponto2::novo(x, y)
}

/// Terreno plano (ou com caimento em x) de -1000 a 1000, em dois triângulos.
fn plano(z0: f64, gx: f64) -> Tin {
    let l = 1000.0;
    let f = |x: f64, y: f64| Ponto3::novo(x, y, z0 + gx * x);
    let pts = [f(-l, -l), f(l, -l), f(l, l), f(-l, l)];
    Tin::de_triangulos(o(), &pts, &[[0, 1, 2], [0, 2, 3]])
        .unwrap()
        .0
}

/// Duas águas com cumeeira em `x = xc` (cota 8 - 0,2·|x - xc|), quatro triângulos.
fn cumeeira(xc: f64) -> Tin {
    let l = 1000.0;
    let f = |x: f64, y: f64| Ponto3::novo(x, y, 8.0 - 0.2 * (x - xc).abs());
    let pts = [f(-l, -l), f(xc, -l), f(xc, l), f(-l, l), f(l, -l), f(l, l)];
    Tin::de_triangulos(o(), &pts, &[[0, 1, 2], [0, 2, 3], [1, 4, 5], [1, 5, 2]])
        .unwrap()
        .0
}

/// Solo `m_solo`:1, rocha `m_rocha`:1, transição, bermas `(altura, largura)` no solo.
fn tal(m_solo: f64, m_rocha: f64, trans: f64, bs: (f64, f64)) -> ParametrosLado {
    ParametrosLado {
        talude_rocha: Talude::novo(m_rocha, TipoTalude::Corte, Material::Rocha).unwrap(),
        bermas_rocha: Bermas::NENHUMA,
        largura_transicao: trans,
        talude_solo: Talude::novo(m_solo, TipoTalude::Corte, Material::Solo).unwrap(),
        bermas_solo: Bermas {
            altura: bs.0,
            largura: bs.1,
        },
        talude_aterro: Talude::novo(1.5, TipoTalude::Aterro, Material::Solo).unwrap(),
    }
}

fn ret(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Ponto2> {
    vec![p(x0, y0), p(x1, y0), p(x1, y1), p(x0, y1)]
}

fn pat(nome: &str, contorno: Vec<Ponto2>, cota: f64) -> Patamar {
    Patamar::novo(nome, contorno, cota)
}

/// Contorno em L (20 x 20 com recorte de 10 x 10).
fn contorno_l() -> Vec<Ponto2> {
    vec![
        p(0.0, 0.0),
        p(20.0, 0.0),
        p(20.0, 10.0),
        p(10.0, 10.0),
        p(10.0, 20.0),
        p(0.0, 20.0),
    ]
}

/// Contorno em U (30 x 20 com recorte central).
fn contorno_u() -> Vec<Ponto2> {
    vec![
        p(0.0, 0.0),
        p(30.0, 0.0),
        p(30.0, 20.0),
        p(22.0, 20.0),
        p(22.0, 8.0),
        p(8.0, 8.0),
        p(8.0, 20.0),
        p(0.0, 20.0),
    ]
}

/// Giro de 133,7° na origem e deslocamento (37,3; -12,1).
fn girar(c: &[Ponto2]) -> Vec<Ponto2> {
    let a = 133.7f64.to_radians();
    c.iter()
        .map(|q| {
            p(
                q.x * a.cos() - q.y * a.sin() + 37.3,
                q.x * a.sin() + q.y * a.cos() - 12.1,
            )
        })
        .collect()
}

/// Calcula a cava com o ângulo do leque padrão (3°) e devolve os volumes integrados.
fn volumes(
    patamares: Vec<Patamar>,
    terreno: &Tin,
    rocha: Option<&Tin>,
    lado: ParametrosLado,
    passo: f64,
) -> VolumesEntreSuperficies {
    let mut par = ParametrosCava::com_talude(lado);
    par.passo = passo;
    let cava = calcular_cava(&patamares, terreno, rocha, &par).unwrap();
    volume_da_cava(&cava, terreno, rocha).unwrap().volumes
}

fn perto(caso: &str, grandeza: &str, medido: f64, esperado: f64, folga_rel: f64) {
    let folga = (folga_rel * esperado.abs()).max(1e-6);
    assert!(
        (medido - esperado).abs() <= folga,
        "{caso} {grandeza}: medido {medido} esperado {esperado} (folga {folga})"
    );
}

/// Confere total, rocha e área contra os valores medidos, com tolerância relativa 1e-6.
fn confere(caso: &str, v: &VolumesEntreSuperficies, esperado: (f64, f64, f64)) {
    perto(caso, "corte_total", v.corte_total, esperado.0, 1e-6);
    perto(caso, "corte_rocha", v.corte_rocha, esperado.1, 1e-6);
    perto(caso, "area_escavacao", v.area_escavacao, esperado.2, 1e-6);
}

/// Valores medidos com o leque de 3° (16/12/2026); antes, com flecha 0,05 (main 8749e62, sonda do revisor):
/// (corte_total, corte_rocha, area_escavacao).
const C2: (f64, f64, f64) = (1440.6111317914367, 0.0, 504.55441443041445);
const C4: (f64, f64, f64) = (2621.883196592533, 0.0, 773.1299179555197);
const C5: (f64, f64, f64) = (2575.8955371068837, 0.0, 686.043572374743);
const C6: (f64, f64, f64) = (970.6351693700607, 0.0, 408.2614163711897);
const C7: (f64, f64, f64) = (2233.8855560921183, 0.0, 773.8677113542549);
// C8 com ligação por lance (cava íngreme, 15/12): antigo 1891,5944280533572, oráculo 1893,087 (h 0,05).
const C8: (f64, f64, f64) = (1893.034557084501, 436.124280674564, 676.8396605436966);
const C10: (f64, f64, f64) = (2866.244748344772, 0.0, 669.7890408390524);
const C11: (f64, f64, f64) = (1413.533436323481, 161.4707923153999, 554.6747804209119);
const C12: (f64, f64, f64) = (3409.3622823423966, 683.0655634730999, 1026.3756121216336);
const C13: (f64, f64, f64) = (2338.704679729775, 472.7056778942499, 705.9900934346947);
const C14: (f64, f64, f64) = (1998.377082708157, 0.0, 596.9098554085521);
const C15_PASSO_5: (f64, f64, f64) = (2840.551145329548, 0.0, 665.1163320698487);
const C15_PASSO_2: (f64, f64, f64) = (2840.9404130628823, 0.0, 667.2363320698488);
// Leque de 3°, 16/12/2026. Antes, com flecha 0,05: passo 5 2839,063718027753 (área 664,3738981173011);
// passo 2 2839,4529857610873 (área 666,4938981173012); passo 0,5 2840,8633702184015 (área 667,526572020351).
const C15_PASSO_0_5: (f64, f64, f64) = (2840.9621117295487, 0.0, 667.5763320698487);
// Leque de 3°, 16/12/2026. Antes, com flecha 0,05: 1651,0412695061002 (área 627,5891155026143).
const P1: (f64, f64, f64) = (1653.2207949904785, 0.0, 628.5231978530622);
const P1_ATERRO: f64 = 89.99999999999994;
const P6: (f64, f64, f64) = (1660.3793523729653, 240.04224900941475, 554.0611968605589);

#[test]
fn c2_dois_patamares_gabarito() {
    let t5 = plano(5.0, 0.0);
    let pats = vec![
        pat("a", ret(0.0, 0.0, 10.0, 10.0), 0.0),
        pat("b", ret(10.0, 0.0, 20.0, 10.0), 2.0),
    ];
    let v = volumes(pats, &t5, None, tal(1.0, 1.0, 0.0, (0.0, 0.0)), 5.0);
    confere("C2", &v, C2);
}

#[test]
fn c2b_patamares_invertidos_igual_ao_c2() {
    let t5 = plano(5.0, 0.0);
    let pats = vec![
        pat("b", ret(10.0, 0.0, 20.0, 10.0), 2.0),
        pat("a", ret(0.0, 0.0, 10.0, 10.0), 0.0),
    ];
    let v = volumes(pats, &t5, None, tal(1.0, 1.0, 0.0, (0.0, 0.0)), 5.0);
    confere("C2b", &v, C2);
}

#[test]
fn c4_contorno_em_l_gabarito() {
    let t5 = plano(5.0, 0.0);
    let pats = vec![pat("L", contorno_l(), 0.0)];
    let v = volumes(pats, &t5, None, tal(1.0, 1.0, 0.0, (0.0, 0.0)), 5.0);
    confere("C4", &v, C4);
}

#[test]
fn c19_contorno_em_l_horario_igual_ao_c4() {
    let t5 = plano(5.0, 0.0);
    let mut horario = contorno_l();
    horario.reverse();
    let pats = vec![pat("L", horario, 0.0)];
    let v = volumes(pats, &t5, None, tal(1.0, 1.0, 0.0, (0.0, 0.0)), 5.0);
    confere("C19", &v, C4);
}

#[test]
fn c5_terreno_inclinado_gabarito() {
    let terreno = plano(5.0, 0.1);
    let pats = vec![pat("a", ret(0.0, 0.0, 20.0, 10.0), 0.0)];
    let v = volumes(pats, &terreno, None, tal(1.0, 1.0, 0.0, (0.0, 0.0)), 5.0);
    confere("C5", &v, C5);
}

#[test]
fn c6_dois_patamares_sobrepostos_gabarito() {
    let t5 = plano(5.0, 0.0);
    let pats = vec![
        pat("a", ret(0.0, 0.0, 20.0, 10.0), 2.0),
        pat("b", ret(8.0, 3.0, 12.0, 7.0), 0.0),
    ];
    let v = volumes(pats, &t5, None, tal(1.0, 1.0, 0.0, (0.0, 0.0)), 5.0);
    confere("C6", &v, C6);
}

#[test]
fn c7_bermas_de_solo_gabarito() {
    let t5 = plano(5.0, 0.0);
    let pats = vec![pat("a", ret(0.0, 0.0, 20.0, 10.0), 0.0)];
    let v = volumes(pats, &t5, None, tal(1.0, 1.0, 0.0, (2.0, 1.0)), 5.0);
    confere("C7", &v, C7);
}

#[test]
fn c8_rocha_inclinada_gabarito() {
    let terreno = plano(5.0, 0.0);
    let rocha = plano(1.0, 0.1);
    let pats = vec![pat("a", ret(0.0, 0.0, 20.0, 10.0), 0.0)];
    let v = volumes(
        pats,
        &terreno,
        Some(&rocha),
        tal(1.5, 0.25, 1.0, (0.0, 0.0)),
        2.0,
    );
    confere("C8", &v, C8);
}

#[test]
fn c10_terreno_cumeeira_gabarito() {
    let terreno = cumeeira(10.0);
    let pats = vec![pat("a", ret(0.0, 0.0, 20.0, 10.0), 0.0)];
    let v = volumes(pats, &terreno, None, tal(1.0, 1.0, 0.0, (0.0, 0.0)), 5.0);
    confere("C10", &v, C10);
}

#[test]
fn c11_tres_patamares_com_rocha_gabarito() {
    let t5 = plano(5.0, 0.0);
    let r15 = plano(1.5, 0.0);
    let pats = vec![
        pat("a", ret(0.0, 0.0, 10.0, 10.0), 0.0),
        pat("b", ret(10.0, 0.0, 20.0, 10.0), 2.0),
        pat("c", ret(4.0, 10.0, 16.0, 18.0), 3.5),
    ];
    let v = volumes(pats, &t5, Some(&r15), tal(1.0, 0.25, 0.5, (0.0, 0.0)), 5.0);
    confere("C11", &v, C11);
}

#[test]
fn c12_contorno_em_u_com_rocha_gabarito() {
    let t5 = plano(5.0, 0.0);
    let r15 = plano(1.5, 0.0);
    let pats = vec![pat("U", contorno_u(), 0.0)];
    let v = volumes(pats, &t5, Some(&r15), tal(1.0, 0.25, 0.5, (0.0, 0.0)), 5.0);
    confere("C12", &v, C12);
}

#[test]
fn c13_contorno_em_l_com_rocha_gabarito() {
    let t5 = plano(5.0, 0.0);
    let r15 = plano(1.5, 0.0);
    let pats = vec![pat("L", contorno_l(), 0.0)];
    let v = volumes(pats, &t5, Some(&r15), tal(1.0, 0.25, 0.5, (0.0, 0.0)), 5.0);
    confere("C13", &v, C13);
}

#[test]
fn c14_regularizacao_gabarito() {
    let t5 = plano(5.0, 0.0);
    let pats = vec![pat("a", ret(0.0, 0.0, 20.0, 10.0), 0.0).com_regularizacao(0.2)];
    let v = volumes(pats, &t5, None, tal(1.0, 1.0, 0.0, (0.0, 0.0)), 5.0);
    confere("C14", &v, C14);
}

#[test]
fn c15_cumeeira_em_7_3_com_tres_passos() {
    let terreno = cumeeira(7.3);
    let casos = [(5.0, C15_PASSO_5), (2.0, C15_PASSO_2), (0.5, C15_PASSO_0_5)];
    for (passo, esperado) in casos {
        let pats = vec![pat("a", ret(0.0, 0.0, 20.0, 10.0), 0.0)];
        let v = volumes(pats, &terreno, None, tal(1.0, 1.0, 0.0, (0.0, 0.0)), passo);
        confere(&format!("C15 passo {passo}"), &v, esperado);
    }
}

#[test]
fn c16_contornos_girados_iguais_aos_sem_giro() {
    let t5 = plano(5.0, 0.0);
    let r15 = plano(1.5, 0.0);
    let rp = || tal(1.0, 0.25, 0.5, (0.0, 0.0));

    let c11 = vec![
        pat("a", girar(&ret(0.0, 0.0, 10.0, 10.0)), 0.0),
        pat("b", girar(&ret(10.0, 0.0, 20.0, 10.0)), 2.0),
        pat("c", girar(&ret(4.0, 10.0, 16.0, 18.0)), 3.5),
    ];
    let v11 = volumes(c11, &t5, Some(&r15), rp(), 5.0);
    let v12 = volumes(
        vec![pat("U", girar(&contorno_u()), 0.0)],
        &t5,
        Some(&r15),
        rp(),
        5.0,
    );
    let v13 = volumes(
        vec![pat("L", girar(&contorno_l()), 0.0)],
        &t5,
        Some(&r15),
        rp(),
        5.0,
    );

    for (caso, v, esperado) in [
        ("C16-C11", v11, C11),
        ("C16-C12", v12, C12),
        ("C16-C13", v13, C13),
    ] {
        for (grandeza, medido, esp) in [
            ("corte_total", v.corte_total, esperado.0),
            ("corte_rocha", v.corte_rocha, esperado.1),
            ("area_escavacao", v.area_escavacao, esperado.2),
        ] {
            assert!(
                (medido - esp).abs() <= 1e-4,
                "{caso} {grandeza}: medido {medido} esperado {esp} (folga absoluta 1e-4)"
            );
        }
    }
}

#[test]
fn p1_patamar_parcialmente_acima_do_terreno_gabarito() {
    let terreno = plano(-3.0, 0.5);
    let pats = vec![pat("a", ret(0.0, 0.0, 20.0, 10.0), 0.0)];
    let v = volumes(pats, &terreno, None, tal(1.0, 1.0, 0.0, (0.0, 0.0)), 2.0);
    perto("P1", "corte_total", v.corte_total, P1.0, 1e-6);
    perto("P1", "area_escavacao", v.area_escavacao, P1.2, 1e-6);
    perto("P1", "aterro", v.aterro, P1_ATERRO, 1e-6);
}

#[test]
fn p6_patamares_sobrepostos_com_rocha_gabarito() {
    let terreno = plano(5.0, 0.0);
    let rocha = plano(1.5, 0.0);
    let pats = vec![
        pat("a", ret(0.0, 0.0, 12.0, 10.0), 0.0),
        pat("b", ret(8.0, 4.0, 20.0, 14.0), 1.0),
    ];
    let v = volumes(
        pats,
        &terreno,
        Some(&rocha),
        tal(1.0, 0.25, 0.5, (0.0, 0.0)),
        2.0,
    );
    confere("P6", &v, P6);
}

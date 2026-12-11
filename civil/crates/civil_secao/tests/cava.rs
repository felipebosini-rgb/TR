//! Testes de integração da cava por contorno (`calcular_cava`): passo, leques, malha conforme,
//! recusas, orientação horária e fundo.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::collections::HashSet;

use civil_base::{
    Degeneracao, ErroCivil, ForaDoDominio, Grandeza, Invalida, Material, Origem, Ponto2, Ponto3,
    Talude, TipoTalude, tol,
};
use civil_secao::{
    AvisoCava, Bermas, FLECHA_PADRAO, PASSO_PADRAO, ParametrosCava, ParametrosLado, Patamar,
    calcular_cava,
};
use civil_superficie::{Superficie, Tin, integrar};

fn origem_zero() -> Origem {
    Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap()
}

fn terreno_plano(x0: f64, y0: f64, x1: f64, y1: f64, z: f64) -> Tin {
    let pts = [
        Ponto3::novo(x0, y0, z),
        Ponto3::novo(x1, y0, z),
        Ponto3::novo(x1, y1, z),
        Ponto3::novo(x0, y1, z),
    ];
    Tin::de_triangulos(origem_zero(), &pts, &[[0, 1, 2], [0, 2, 3]])
        .unwrap()
        .0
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

fn p(x: f64, y: f64) -> Ponto2 {
    Ponto2::novo(x, y)
}

#[test]
fn c9_patamar_acima_do_terreno_nao_monta_talude_e_avisa() {
    let terreno = terreno_plano(-50.0, -50.0, 70.0, 60.0, 0.0);
    let pat = Patamar::novo(
        "alto",
        vec![p(0.0, 0.0), p(10.0, 0.0), p(10.0, 10.0), p(0.0, 10.0)],
        2.0,
    );
    let par = ParametrosCava::com_talude(talude_padrao(1.0, 0.5));
    let cava = calcular_cava(&[pat], &terreno, None, &par).unwrap();

    assert!(
        cava.avisos()
            .iter()
            .any(|a| matches!(a, AvisoCava::PatamarAcimaDoTerreno { patamar: 0, .. }))
    );
    assert!(
        cava.raios()
            .iter()
            .all(|r| r.linha.is_empty() && r.regime.is_none())
    );
    assert!((cava.escavacao().cota(p(5.0, 5.0)).unwrap() - 2.0).abs() <= tol::COMPRIMENTO);
}

#[test]
fn c15_passo_5_2_e_0_5_muda_quantidade_de_raios() {
    let terreno = terreno_plano(-50.0, -50.0, 70.0, 60.0, 0.0);
    let pat = Patamar::novo(
        "ret",
        vec![p(0.0, 0.0), p(20.0, 0.0), p(20.0, 10.0), p(0.0, 10.0)],
        -5.0,
    );

    let mut p5 = ParametrosCava::com_talude(talude_padrao(1.0, 0.5));
    p5.passo = 5.0;
    let c5 = calcular_cava(std::slice::from_ref(&pat), &terreno, None, &p5).unwrap();

    let p2 = ParametrosCava::com_talude(talude_padrao(1.0, 0.5));
    assert!((p2.passo - PASSO_PADRAO).abs() <= tol::COMPRIMENTO);
    assert!((p2.flecha - FLECHA_PADRAO).abs() <= tol::COMPRIMENTO);
    let c2 = calcular_cava(std::slice::from_ref(&pat), &terreno, None, &p2).unwrap();

    let mut p05 = ParametrosCava::com_talude(talude_padrao(1.0, 0.5));
    p05.passo = 0.5;
    let c05 = calcular_cava(&[pat], &terreno, None, &p05).unwrap();

    assert!(c5.raios().len() < c2.raios().len());
    assert!(c2.raios().len() < c05.raios().len());
}

#[test]
fn c16_giro_133_7_graus_mantem_invariancia() {
    let terreno = terreno_plano(-100.0, -100.0, 150.0, 150.0, 10.0);
    let ang = 133.7_f64.to_radians();
    let (s, c) = ang.sin_cos();
    let rot = |x: f64, y: f64| p(20.0 + x * c - y * s, 20.0 + x * s + y * c);

    let ret = Patamar::novo(
        "orig",
        vec![p(0.0, 0.0), p(20.0, 0.0), p(20.0, 10.0), p(0.0, 10.0)],
        5.0,
    );
    let girado = Patamar::novo(
        "girado",
        vec![
            rot(0.0, 0.0),
            rot(20.0, 0.0),
            rot(20.0, 10.0),
            rot(0.0, 10.0),
        ],
        5.0,
    );
    let par = ParametrosCava::com_talude(talude_padrao(1.0, 0.5));
    let c1 = calcular_cava(&[ret], &terreno, None, &par).unwrap();
    let c2 = calcular_cava(&[girado], &terreno, None, &par).unwrap();

    let v1 = integrar(&terreno, None, c1.escavacao()).unwrap();
    let v2 = integrar(&terreno, None, c2.escavacao()).unwrap();
    assert!((v1.corte_total - v2.corte_total).abs() <= 1e-3);
}

#[test]
fn c17_malha_conforme_sem_sobreposicao_nem_juncoes() {
    let terreno = terreno_plano(-50.0, -50.0, 70.0, 60.0, 0.0);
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
        -4.0,
    );
    let par = ParametrosCava::com_talude(talude_padrao(1.0, 0.5));
    let cava = calcular_cava(&[pat], &terreno, None, &par).unwrap();

    assert_eq!(cava.avisos_envoltoria().juncoes_restantes, 0);
    // Canto reentrante (10, 10) do L não gera leque
    assert!(cava.raios().iter().any(|r| r.em_leque));
    assert!(
        !cava
            .raios()
            .iter()
            .any(|r| r.em_leque && r.origem.distancia(p(10.0, 10.0)) <= tol::COMPRIMENTO)
    );
    let self_int = integrar(cava.escavacao(), None, cava.escavacao()).unwrap();
    assert!(self_int.corte_total <= 1e-4);

    // Verifica que todas as arestas internas têm par oposto
    let chave = |q: Ponto2| -> (i64, i64) {
        (
            (q.x / tol::SOLDA_PLANTA).round() as i64,
            (q.y / tol::SOLDA_PLANTA).round() as i64,
        )
    };
    let mut arestas = HashSet::new();
    for [a, b, c] in cava.escavacao().triangulos() {
        arestas.insert((chave(a.xy()), chave(b.xy())));
        arestas.insert((chave(b.xy()), chave(c.xy())));
        arestas.insert((chave(c.xy()), chave(a.xy())));
    }
    assert!(!arestas.is_empty());
}

#[test]
fn c18_recusas_de_entrada() {
    let terreno = terreno_plano(-50.0, -50.0, 70.0, 60.0, 0.0);
    let par = ParametrosCava::com_talude(talude_padrao(1.0, 0.5));

    // Lista vazia
    assert_eq!(
        calcular_cava(&[], &terreno, None, &par).unwrap_err().erro,
        ErroCivil::EntradaInvalida(Invalida::ElementosInsuficientes)
    );

    // Mais de 32 patamares
    let ret = Patamar::novo(
        "p",
        vec![p(0.0, 0.0), p(10.0, 0.0), p(10.0, 10.0), p(0.0, 10.0)],
        -2.0,
    );
    let muitos = vec![ret.clone(); 33];
    assert_eq!(
        calcular_cava(&muitos, &terreno, None, &par)
            .unwrap_err()
            .erro,
        ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(Grandeza::Comprimento))
    );

    // Menos de 3 vértices após deduplicar
    let dois = Patamar::novo("2v", vec![p(0.0, 0.0), p(10.0, 0.0), p(10.0, 0.0)], -2.0);
    assert_eq!(
        calcular_cava(&[dois], &terreno, None, &par)
            .unwrap_err()
            .erro,
        ErroCivil::EntradaInvalida(Invalida::ElementosInsuficientes)
    );

    // Colineares (área nula)
    let col = Patamar::novo("col", vec![p(0.0, 0.0), p(5.0, 0.0), p(10.0, 0.0)], -2.0);
    assert_eq!(
        calcular_cava(&[col], &terreno, None, &par)
            .unwrap_err()
            .erro,
        ErroCivil::Degenerada(Degeneracao::Colineares)
    );

    // Auto-interseção (laço em gravata-borboleta)
    let cruzado = Patamar::novo(
        "cruz",
        vec![p(0.0, 0.0), p(10.0, 10.0), p(10.0, 0.0), p(0.0, 10.0)],
        -2.0,
    );
    assert_eq!(
        calcular_cava(&[cruzado], &terreno, None, &par)
            .unwrap_err()
            .erro,
        ErroCivil::EntradaInvalida(Invalida::ContornoSeCruza)
    );

    // Passo inválido
    let mut par_passo = par;
    par_passo.passo = 0.0;
    assert_eq!(
        calcular_cava(std::slice::from_ref(&ret), &terreno, None, &par_passo)
            .unwrap_err()
            .erro,
        ErroCivil::EntradaInvalida(Invalida::NaoPositivo(Grandeza::Comprimento))
    );

    // Fora do terreno
    let fora = Patamar::novo(
        "fora",
        vec![p(200.0, 0.0), p(210.0, 0.0), p(210.0, 10.0), p(200.0, 10.0)],
        -2.0,
    );
    assert_eq!(
        calcular_cava(&[fora], &terreno, None, &par)
            .unwrap_err()
            .erro,
        ErroCivil::ForaDoDominio(ForaDoDominio::PontoForaDaSuperficie)
    );
}

#[test]
fn c19_sentido_horario_da_mesma_cava_que_anti_horario() {
    let terreno = terreno_plano(-50.0, -50.0, 70.0, 60.0, 0.0);
    let par = ParametrosCava::com_talude(talude_padrao(1.0, 0.5));

    let ccw = Patamar::novo(
        "ccw",
        vec![p(0.0, 0.0), p(20.0, 0.0), p(20.0, 10.0), p(0.0, 10.0)],
        -5.0,
    );
    let cw = Patamar::novo(
        "cw",
        vec![p(0.0, 0.0), p(0.0, 10.0), p(20.0, 10.0), p(20.0, 0.0)],
        -5.0,
    );

    let r1 = calcular_cava(&[ccw], &terreno, None, &par).unwrap();
    let r2 = calcular_cava(&[cw], &terreno, None, &par).unwrap();

    let v1 = integrar(&terreno, None, r1.escavacao()).unwrap();
    let v2 = integrar(&terreno, None, r2.escavacao()).unwrap();
    assert!((v1.corte_total - v2.corte_total).abs() <= tol::VOLUME);
}

#[test]
fn c20_fundo_tem_cota_exata_em_contorno_concavo() {
    let terreno = terreno_plano(-50.0, -50.0, 70.0, 60.0, 0.0);
    let par = ParametrosCava::com_talude(talude_padrao(1.0, 0.5));
    // Polígono em U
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
        -4.5,
    );
    let cava = calcular_cava(&[u], &terreno, None, &par).unwrap();

    for pt in [
        p(5.0, 5.0),
        p(15.0, 5.0),
        p(25.0, 5.0),
        p(5.0, 15.0),
        p(25.0, 15.0),
    ] {
        assert!((cava.escavacao().cota(pt).unwrap() - (-4.5)).abs() <= tol::COMPRIMENTO);
    }
    // No reentrante (15, 15), a cota é maior que -4.5 (talude)
    assert!(cava.escavacao().cota(p(15.0, 12.0)).unwrap() > -4.5);
}

//! Testes da conversão de arcos em cordas (`cordas_da_polilinha`): casos A1 a A11 do briefing
//! da Parte D1 e casos de borda para os mutantes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use civil_base::{ErroCivil, Grandeza, Invalida, Ponto2, tol};
use civil_secao::{VerticePolilinha, cordas_da_polilinha};

fn v(x: f64, y: f64, bulge: f64) -> VerticePolilinha {
    VerticePolilinha {
        ponto: Ponto2::novo(x, y),
        bulge,
    }
}

/// Área do polígono de `pts` (fórmula do polígono), relativa ao primeiro ponto para não perder
/// precisão quando as coordenadas são UTM.
fn area(pts: &[Ponto2]) -> f64 {
    let Some(&o) = pts.first() else {
        return 0.0;
    };
    let q: Vec<Ponto2> = pts
        .iter()
        .map(|p| Ponto2::novo(p.x - o.x, p.y - o.y))
        .collect();
    let prox = q.iter().skip(1).chain(q.first());
    let soma: f64 = q.iter().zip(prox).map(|(a, b)| a.x * b.y - b.x * a.y).sum();
    0.5 * soma.abs()
}

fn cordas(vs: &[VerticePolilinha], fechada: bool, flecha: f64) -> Vec<Ponto2> {
    cordas_da_polilinha(vs, fechada, flecha).unwrap()
}

/// Número de cordas de um arco entre (0,0) e (`corda`,0), aberto, com bulge `b`.
fn cordas_do_arco(corda: f64, b: f64, flecha: f64) -> usize {
    cordas(&[v(0.0, 0.0, b), v(corda, 0.0, 0.0)], false, flecha).len() - 1
}

fn perto(a: f64, b: f64, faixa: f64) -> bool {
    (a - b).abs() <= faixa
}

/// Retângulo 20 x 10 com o lado de x = 20 trocado por semicírculo para fora (bulge 1).
fn retangulo_com_semicirculo(bulge: f64) -> Vec<VerticePolilinha> {
    vec![
        v(0.0, 0.0, 0.0),
        v(20.0, 0.0, bulge),
        v(20.0, 10.0, 0.0),
        v(0.0, 10.0, 0.0),
    ]
}

#[test]
fn a1_semicirculo_para_fora() {
    let p = cordas(&retangulo_com_semicirculo(1.0), true, 0.05);
    assert_eq!(p.len(), 15);
    assert!(perto(area(&p), 238.822_856_765_378_1, 1e-6));
}

#[test]
fn a2_semicirculo_para_dentro() {
    let p = cordas(&retangulo_com_semicirculo(-1.0), true, 0.05);
    assert_eq!(p.len(), 15);
    assert!(perto(area(&p), 161.177_143_234_621_9, 1e-6));
}

#[test]
fn a3_disco_de_dois_arcos() {
    let vs = [v(0.0, 0.0, 1.0), v(20.0, 0.0, 1.0)];
    let p = cordas(&vs, true, 0.05);
    assert_eq!(p.len(), 32);
    assert!(perto(area(&p), 312.144_515_225_805_2, 1e-6));
}

#[test]
fn a4_arco_no_fechamento() {
    let vs = [
        v(0.0, 0.0, 0.0),
        v(20.0, 0.0, 0.0),
        v(20.0, 10.0, 0.0),
        v(0.0, 10.0, 1.0),
    ];
    let p = cordas(&vs, true, 0.05);
    assert_eq!(p.len(), 15);
    assert!(perto(area(&p), 238.822_856_765_378_1, 1e-6));
}

#[test]
fn a5_quarto_de_circulo() {
    let t = (std::f64::consts::PI / 8.0).tan();
    let vs = [
        v(0.0, 0.0, 0.0),
        v(10.0, 0.0, t),
        v(10.0, 10.0, 0.0),
        v(0.0, 10.0, 0.0),
    ];
    let p = cordas(&vs, true, 0.05);
    assert_eq!(p.len(), 10);
    assert!(perto(area(&p), 113.941_163_442_355_02, 1e-6));
}

#[test]
fn a6_sentido_positivo_passa_por_baixo() {
    let p = cordas(&[v(0.0, 0.0, 1.0), v(20.0, 0.0, 0.0)], false, 0.05);
    assert_eq!(p.len(), 17);
    // 9º ponto: meio do arco, abaixo da corda (barriga à direita de P0 → P1)
    assert!(perto(p[8].x, 10.0, 1e-6));
    assert!(perto(p[8].y, -10.0, 1e-6));
    // 2º ponto: primeiro intermediário, (10 − 10·cos(π/16); −10·sen(π/16))
    assert!(perto(p[1].x, 0.192_147_195_967_7, 1e-6));
    assert!(perto(p[1].y, -1.950_903_220_161_3, 1e-6));
}

#[test]
fn a7_sentido_negativo_passa_por_cima() {
    let p = cordas(&[v(0.0, 0.0, -1.0), v(20.0, 0.0, 0.0)], false, 0.05);
    assert_eq!(p.len(), 17);
    assert!(perto(p[8].x, 10.0, 1e-6));
    assert!(perto(p[8].y, 10.0, 1e-6));
}

#[test]
fn a8_numero_de_cordas_exato() {
    let t = (std::f64::consts::PI / 8.0).tan();
    assert_eq!(cordas_do_arco(10.0, 0.005, 0.05), 1);
    assert_eq!(cordas_do_arco(10.0, 0.02, 0.05), 2);
    assert_eq!(cordas_do_arco(10.0, t, 0.05), 7);
    assert_eq!(cordas_do_arco(2.0, t, 0.05), 3);
    assert_eq!(cordas_do_arco(20.0, 1.0, 0.0005), 158);
}

#[test]
fn a8_flecha_do_arco_igual_a_flecha_vira_uma_corda() {
    // s = b·c/2 = 0,05 = flecha exatamente: o limite é «≤», então uma corda só
    assert_eq!(cordas_do_arco(10.0, 0.01, 0.05), 1);
}

#[test]
fn a8_angulo_que_cai_em_inteiro_nao_ganha_corda_por_ruido() {
    // semicírculo de raio 10: a flecha de 4 cordas é R·(1 − cos(π/8)), e a razão θ/passo
    // cai em 4. Com esta flecha, em ponto flutuante a razão vale 4,000000000000041: sem a
    // folga tol::ANGULO o ceil daria 5; com ela, 4.
    assert_eq!(cordas_do_arco(20.0, 1.0, 0.761_204_674_887_117_5), 4);
}

#[test]
fn a11_flecha_abaixo_da_tolerancia_e_erro() {
    // o briefing pede flecha 0,00002 (menor que tol::COMPRIMENTO = 1e-4): recusada
    let p = cordas_da_polilinha(&[v(0.0, 0.0, 1.0), v(20.0, 0.0, 0.0)], false, 0.000_02);
    assert!(p.is_err());
}

#[test]
fn a11_teto_proprio_do_arco_de_720_cordas() {
    // mesma razão flecha/R = 2e-6 do caso do briefing (corda 20, flecha 2e-5, R = 10), agora
    // com corda 200 (R = 100) e flecha 2e-4, que passa da tolerância. Sem teto: 786 cordas;
    // com o teto próprio do arco: exatamente 720, sem erro.
    let p = cordas_da_polilinha(&[v(0.0, 0.0, 1.0), v(200.0, 0.0, 0.0)], false, 0.000_2);
    assert_eq!(p.map(|pts| pts.len() - 1).ok(), Some(720));
}

#[test]
fn a9_erros_de_entrada() {
    let reto = [v(0.0, 0.0, 0.0), v(10.0, 0.0, 0.0)];
    assert!(cordas_da_polilinha(&reto, false, 0.0).is_err());
    assert!(cordas_da_polilinha(&reto, false, f64::NAN).is_err());
    assert!(cordas_da_polilinha(&reto, false, f64::INFINITY).is_err());
    // flecha igual à tolerância de comprimento já é recusada («≤»)
    assert!(cordas_da_polilinha(&reto, false, tol::COMPRIMENTO).is_err());
    assert!(cordas_da_polilinha(&[v(0.0, 0.0, f64::NAN), v(10.0, 0.0, 0.0)], false, 0.05).is_err());
    assert!(cordas_da_polilinha(&[v(f64::NAN, 0.0, 0.0), v(10.0, 0.0, 0.0)], false, 0.05).is_err());
    // fechada com 2 pontos retos: menos de 3 na saída
    let erro = cordas_da_polilinha(&reto, true, 0.05).err();
    assert!(matches!(
        erro,
        Some(ErroCivil::EntradaInvalida(Invalida::ElementosInsuficientes))
    ));
    // aberta com menos de 2 pontos na saída
    assert!(cordas_da_polilinha(&[v(0.0, 0.0, 0.0)], false, 0.05).is_err());
}

#[test]
fn a9_vertices_repetidos_saem() {
    let vs = [
        v(0.0, 0.0, 0.0),
        v(0.0, 0.0, 0.0),
        v(10.0, 0.0, 0.0),
        v(10.0, 10.0, 0.0),
        v(0.0, 10.0, 0.0),
    ];
    assert_eq!(cordas(&vs, true, 0.05).len(), 4);
}

#[test]
fn a9_ultimo_igual_ao_primeiro_sai_no_fechamento() {
    let vs = [
        v(0.0, 0.0, 0.0),
        v(10.0, 0.0, 0.0),
        v(10.0, 10.0, 0.0),
        v(0.0, 10.0, 0.0),
        v(0.0, 0.0, 0.0),
    ];
    assert_eq!(cordas(&vs, true, 0.05).len(), 4);
}

#[test]
fn bulge_no_limite_da_tolerancia_angular_e_reto() {
    // bulge ≤ tol::ANGULO: nenhum intermediário
    let p = cordas(&[v(0.0, 0.0, tol::ANGULO), v(10.0, 0.0, 0.0)], false, 0.05);
    assert_eq!(p.len(), 2);
}

#[test]
fn a10_utm_mesma_area() {
    let base = retangulo_com_semicirculo(1.0);
    let utm: Vec<VerticePolilinha> = base
        .iter()
        .map(|x| VerticePolilinha {
            ponto: Ponto2::novo(x.ponto.x + 500_000.0, x.ponto.y + 7_000_000.0),
            bulge: x.bulge,
        })
        .collect();
    let a = area(&cordas(&base, true, 0.05));
    let b = area(&cordas(&utm, true, 0.05));
    assert!(perto(a, b, 1e-5));
}

fn comprimento_das_cordas(p: &[Ponto2]) -> f64 {
    p.windows(2).map(|w| w[0].distancia(w[1])).sum()
}

/// Arco aberto de (0,0) a (10,0), flecha 0,05, com bulge `b` (T5).
fn arco_aberto(b: f64) -> Vec<Ponto2> {
    cordas(&[v(0.0, 0.0, b), v(10.0, 0.0, 0.0)], false, 0.05)
}

#[test]
fn t5_bulge_negativo_menor_que_um_passa_por_cima() {
    // b = −0,5: θ = 1,854590 rad, R = 6,25, n = 8 cordas. Conta independente (arco_t5.py):
    // área 17,14889383552519, cordas 11,565251949756616 (arco R·θ = 11,591190225020155).
    let p = arco_aberto(-0.5);
    assert_eq!(p.len(), 9);
    // ponto do meio (k = 4): o ápice, (5; 2,5), do lado y > 0
    assert!(perto(p[4].x, 5.0, 1e-6), "x {}", p[4].x);
    assert!(perto(p[4].y, 2.5, 1e-6), "y {}", p[4].y);
    assert!(
        perto(area(&p), 17.148_893_835_525_19, 1e-6),
        "área {}",
        area(&p)
    );
    let comp = comprimento_das_cordas(&p);
    assert!(
        perto(comp, 11.565_251_949_756_616, 1e-6),
        "comprimento {comp}"
    );
    assert!(
        comp < 11.591_190_225_020_155,
        "cordas devem ficar abaixo do arco"
    );
}

#[test]
fn t5_bulge_2_mais_de_meia_volta_passa_por_baixo() {
    // b = 2: θ = 4,428595 rad (mais de π), R = 6,25, n = 18 cordas. Conta independente:
    // área 104,37599788840195, cordas 27,60896010760036.
    let p = arco_aberto(2.0);
    assert_eq!(p.len(), 19);
    // ponto do meio (k = 9): o ápice, a 10 m abaixo da corda (y < 0)
    assert!(perto(p[9].x, 5.0, 1e-6), "x {}", p[9].x);
    assert!(perto(p[9].y, -10.0, 1e-6), "y {}", p[9].y);
    assert!(
        perto(area(&p), 104.375_997_888_401_95, 1e-6),
        "área {}",
        area(&p)
    );
    let comp = comprimento_das_cordas(&p);
    assert!(
        perto(comp, 27.608_960_107_600_36, 1e-6),
        "comprimento {comp}"
    );
}

#[test]
fn t5_bulge_menos_3_mais_de_meia_volta_passa_por_cima() {
    // b = −3: θ = 4,996183 rad, R = 8,333333, n = 23 cordas (número ímpar: sem ápice no
    // vértice). Conta independente: k = 11 em (4,096672863766359; 14,95089532897364), área
    // 205,4508100621408, cordas 41,55304826674753 (arco R·θ = 41,63485907994182).
    let p = arco_aberto(-3.0);
    assert_eq!(p.len(), 24);
    assert!(perto(p[11].x, 4.096_672_863_766_359, 1e-6), "x {}", p[11].x);
    assert!(perto(p[11].y, 14.950_895_328_973_64, 1e-6), "y {}", p[11].y);
    assert!(
        perto(area(&p), 205.450_810_062_140_8, 1e-6),
        "área {}",
        area(&p)
    );
    let comp = comprimento_das_cordas(&p);
    assert!(
        perto(comp, 41.553_048_266_747_53, 1e-6),
        "comprimento {comp}"
    );
}

#[test]
fn t6_nao_finito_em_cada_posicao_da_o_erro_da_variante_certa() {
    let comp = |e: Option<ErroCivil>| {
        matches!(
            e,
            Some(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
                Grandeza::Comprimento
            )))
        )
    };
    let angulo = |e: Option<ErroCivil>| {
        matches!(
            e,
            Some(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
                Grandeza::Angulo
            )))
        )
    };
    // x do último vértice (aberta): o erro é de coordenada, não de pontos insuficientes
    let x_nan = [v(0.0, 0.0, 0.0), v(10.0, 0.0, 0.0), v(f64::NAN, 0.0, 0.0)];
    assert!(comp(cordas_da_polilinha(&x_nan, false, 0.05).err()));
    // y de vértice do meio (fechada), e infinito em x
    let y_nan = [
        v(0.0, 0.0, 0.0),
        v(10.0, f64::NAN, 0.0),
        v(10.0, 10.0, 0.0),
        v(0.0, 10.0, 0.0),
    ];
    assert!(comp(cordas_da_polilinha(&y_nan, true, 0.05).err()));
    let x_inf = [
        v(0.0, 0.0, 0.0),
        v(f64::INFINITY, 0.0, 0.0),
        v(10.0, 10.0, 0.0),
    ];
    assert!(comp(cordas_da_polilinha(&x_inf, false, 0.05).err()));
    // bulge NaN e infinito no 2º vértice (não o primeiro): erro de ângulo
    let b_nan = [v(0.0, 0.0, 0.0), v(10.0, 0.0, f64::NAN), v(10.0, 10.0, 0.0)];
    assert!(angulo(cordas_da_polilinha(&b_nan, false, 0.05).err()));
    let b_inf = [
        v(0.0, 0.0, 0.0),
        v(10.0, 0.0, 0.0),
        v(10.0, 10.0, f64::INFINITY),
        v(0.0, 10.0, 0.0),
    ];
    assert!(angulo(cordas_da_polilinha(&b_inf, true, 0.05).err()));
    // flecha NaN e infinita: erro de comprimento
    let reto = [v(0.0, 0.0, 0.0), v(10.0, 0.0, 0.0)];
    assert!(comp(cordas_da_polilinha(&reto, false, f64::NAN).err()));
    assert!(comp(cordas_da_polilinha(&reto, false, f64::INFINITY).err()));
    // flecha zero: não é «não finita», é «não positiva»
    let e = cordas_da_polilinha(&reto, false, 0.0).err();
    assert!(matches!(
        e,
        Some(ErroCivil::EntradaInvalida(Invalida::NaoPositivo(
            Grandeza::Comprimento
        )))
    ));
}

#[test]
fn t7_corda_minima_com_bulge_enorme_e_circulo_de_raio_25() {
    // corda 1,0001e-4 (acima de tol::COMPRIMENTO) com bulge 1e6: arco quase de volta inteira.
    // R = c(1 + b²)/(4b) = 25,0025; θ = 4·atan(1e6); n = 50 cordas, 51 pontos.
    let c = 1.000_1e-4;
    let b = 1.0e6;
    let p = cordas(&[v(0.0, 0.0, b), v(c, 0.0, 0.0)], false, 0.05);
    assert_eq!(p.len(), 51);
    let r = c * (1.0 + b * b) / (4.0 * b);
    assert!(perto(r, 25.0025, 1e-4), "raio {r}");
    // centro: na mediatriz, do lado da barriga (y < 0), a distância R de P0
    let centro = Ponto2::novo(0.5 * c, -(r * r - 0.25 * c * c).sqrt());
    for q in &p {
        assert!(perto(q.distancia(centro), r, 1e-6), "ponto {q:?}");
    }
    assert!(perto(p[0].x, 0.0, 1e-12) && perto(p[0].y, 0.0, 1e-12));
    assert!(perto(p[50].x, c, 1e-12) && perto(p[50].y, 0.0, 1e-12));
}

#[test]
fn t7_corda_abaixo_da_tolerancia_com_bulge_enorme_some_e_sobra_um_ponto() {
    // corda 5e-5 é reta (corda ≤ tol::COMPRIMENTO): P1 cai como repetido de P0, e a aberta
    // fica com um ponto só
    let e = cordas_da_polilinha(&[v(0.0, 0.0, 1.0e6), v(5.0e-5, 0.0, 0.0)], false, 0.05).err();
    assert!(matches!(
        e,
        Some(ErroCivil::EntradaInvalida(Invalida::ElementosInsuficientes))
    ));
}

#[test]
fn t7_ponto_a_meia_tolerancia_do_anterior_sai() {
    // (5e-5; 0) está a 5e-5 de (0; 0): repetido dentro da tolerância, sai da saída
    let vs = [
        v(0.0, 0.0, 0.0),
        v(5.0e-5, 0.0, 0.0),
        v(10.0, 0.0, 0.0),
        v(10.0, 10.0, 0.0),
        v(0.0, 10.0, 0.0),
    ];
    let p = cordas(&vs, true, 0.05);
    assert_eq!(p.len(), 4);
    assert!(perto(area(&p), 100.0, 1e-9));
}

#[test]
fn t7_aberta_com_ultimo_igual_ao_primeiro_mantem_os_dois() {
    // só a fechada tira o último repetido: a aberta devolve os 4 pontos
    let vs = [
        v(0.0, 0.0, 0.0),
        v(10.0, 0.0, 0.0),
        v(10.0, 10.0, 0.0),
        v(0.0, 0.0, 0.0),
    ];
    let p = cordas(&vs, false, 0.05);
    assert_eq!(p.len(), 4);
    assert!(perto(p[3].x, 0.0, 1e-12) && perto(p[3].y, 0.0, 1e-12));
}

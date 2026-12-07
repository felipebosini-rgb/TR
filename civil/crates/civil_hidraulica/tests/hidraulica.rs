//! Testes de integração da `civil_hidraulica`: exemplo de livro, soluções fechadas,
//! tabela do canal e circuito, usando só a API pública.

use civil_base::constantes::GRAVIDADE;
use civil_base::{ErroCivil, Estaca};
use civil_hidraulica::{
    Aviso, Canal, Circuito, CircularPlena, Elemento, Formula, PerdaDeCarga, PerdaLocalizada,
    Regime, Retangular, SecaoMolhada, Trapezoidal, TrechoDeCanalUniforme, TrechoDeConduto,
    TrechoDoCanal, profundidade_critica, tabela_do_canal,
};

/// Diferença relativa máxima entre `a` e `b`.
fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / a.abs().max(b.abs())
}

const PE: f64 = 0.3048; // m por pé (definição exata)

/// Livro: V. T. Chow (1959), "Open-Channel Hydraulics", McGraw-Hill, Exemplo 6-2: canal
/// trapezoidal com b = 20 ft, taludes 2H:1V, n = 0,025, S = 0,0016 e Q = 400 cfs; a
/// profundidade normal é y ≈ 3,36 ft.
///
/// Conversão para SI: b = 20 · 0,3048 = 6,096 m; Q = 400 · 0,3048³ = 11,3267 m³/s.
/// O livro usa 1,49 na fórmula de Manning em unidades inglesas: com 1,49 a profundidade normal
/// dá 3,356 ft; com o valor exato 1,486 (= 1 / 0,3048^(1/3) = 1,48587, equivalente ao fator 1
/// do SI) dá 3,361 ft. Os dois arredondam a 3,36 ft e cabem em ±0,005 ft, que é a tolerância
/// do teste. O programa usa SI (fator 1), isto é, o caso exato (3,361 ft).
///
/// Conta (SI): AR^(2/3) = Qn/√S = 11,3267 · 0,025 / 0,04 = 7,0792 m^(8/3); com y = 1,0245 m
/// (3,361 ft): A = y(b + 2y) = 1,0245 · 8,1450 = 8,344 m² (89,8 ft²); P = b + 2y√5 = 10,677 m;
/// R = 0,7815 m; AR^(2/3) = 8,344 · 0,8484 = 7,079. Confere.
///
/// O número do livro (3,36 ft) vem do enunciado da tarefa; o livro não estava à mão para
/// conferir.
#[test]
fn chow_exemplo_6_2_trapezoidal() {
    let secao = Trapezoidal::nova(20.0 * PE, 2.0, 2.0, 5.0).unwrap();
    let canal = Canal::novo(secao, 0.025, 0.0016).unwrap();
    let q = 400.0 * PE * PE * PE;
    let yn = canal.profundidade_normal(q).unwrap();
    let yn_pes = yn / PE;
    assert!((yn_pes - 3.36).abs() <= 0.005, "yn = {yn_pes} ft");
    // Ida e volta.
    assert!(rel(canal.vazao(yn), q) < 1e-6);
    // A conta à mão do comentário.
    let a = yn * (20.0 * PE + 2.0 * yn);
    assert!((a / (PE * PE) - 89.8).abs() < 0.1);
    assert!((canal.velocidade(q, yn).unwrap() / PE - 4.45).abs() < 0.01);
}

/// Retangular muito larga: R tende a y e Q por metro de largura é q = y^(5/3)·√S / n, logo
/// y = (q·n/√S)^(3/5). Resposta fechada (não é exemplo de livro).
#[test]
fn retangular_muito_larga_tem_resposta_fechada() {
    let (n, s, largura, altura) = (0.015, 0.0004, 1.0e6, 5.0);
    let canal = Canal::novo(Retangular::nova(largura, altura).unwrap(), n, s).unwrap();
    let q_por_metro = 2.0;
    let q = q_por_metro * largura;
    let esperado = (q_por_metro * n / s.sqrt()).powf(0.6);
    let yn = canal.profundidade_normal(q).unwrap();
    // R = b·y/(b + 2y) difere de y por 2y/b ~ 1e-6.
    assert!(
        rel(yn, esperado) < 1.0e-5,
        "yn = {yn}, esperado = {esperado}"
    );
}

/// Triangular simétrica (talude z): A = z y², P = 2 y √(1+z²), R = z y /(2√(1+z²)),
/// Q = (1/n) · z y² · R^(2/3) · √S, então
/// y = [ Q n / (√S · z · (z / (2√(1+z²)))^(2/3)) ]^(3/8). Resposta fechada.
#[test]
fn triangular_tem_resposta_fechada() {
    let (z, n, s, q) = (2.0_f64, 0.02, 0.005, 3.0);
    let canal = Canal::novo(Trapezoidal::nova(0.0, z, z, 5.0).unwrap(), n, s).unwrap();
    let fator = z * (z / (2.0 * (1.0 + z * z).sqrt())).powf(2.0 / 3.0);
    let esperado = (q * n / (s.sqrt() * fator)).powf(3.0 / 8.0);
    let yn = canal.profundidade_normal(q).unwrap();
    assert!(
        rel(yn, esperado) < 1.0e-8,
        "yn = {yn}, esperado = {esperado}"
    );
}

/// Retangular: yc = (q²/(g b²))^(1/3), Froude 1 em yc e energia mínima 1,5·yc.
#[test]
fn retangular_critica_fechada_froude_um_e_energia_minima() {
    let (b, q) = (4.0, 12.0);
    let canal = Canal::novo(Retangular::nova(b, 4.0).unwrap(), 0.014, 0.001).unwrap();
    let esperado = (q * q / (GRAVIDADE * b * b)).powf(1.0 / 3.0);
    let yc = canal.profundidade_critica(q).unwrap();
    assert!(
        rel(yc, esperado) < 1.0e-8,
        "yc = {yc}, esperado = {esperado}"
    );
    assert!((canal.froude(q, yc).unwrap() - 1.0).abs() < 1.0e-6);
    assert!(rel(canal.energia_especifica(q, yc).unwrap(), 1.5 * esperado) < 1.0e-8);
    // A função livre dá o mesmo valor.
    let livre = profundidade_critica(&Retangular::nova(b, 4.0).unwrap(), q).unwrap();
    assert!(rel(livre, yc) < 1.0e-15);
}

/// Retangular com número literal que depende de g: b = 4 m, Q = 12 m³/s dá
/// yc = (144 / (9,80665 · 16))^(1/3) = 0,971793 m. O valor esperado é um número fixo, não
/// recalculado com `GRAVIDADE`: se a constante mudar, o teste acusa.
#[test]
fn retangular_critica_valor_literal() {
    let canal = Canal::novo(Retangular::nova(4.0, 4.0).unwrap(), 0.014, 0.001).unwrap();
    let yc = canal.profundidade_critica(12.0).unwrap();
    assert!((yc - 0.971_793).abs() <= 1.0e-6, "yc = {yc}");
}

/// Triangular: Q²·T/(g·A³) = 1 com A = z y² e T = 2 z y dá yc = (2 Q² / (g z²))^(1/5).
#[test]
fn triangular_critica_fechada() {
    let (z, q) = (1.5_f64, 5.0);
    let secao = Trapezoidal::nova(0.0, z, z, 6.0).unwrap();
    let esperado = (2.0 * q * q / (GRAVIDADE * z * z)).powf(0.2);
    let yc = profundidade_critica(&secao, q).unwrap();
    assert!(
        rel(yc, esperado) < 1.0e-8,
        "yc = {yc}, esperado = {esperado}"
    );
}

/// Trapezoidal assimétrico: Froude 1 na crítica, e a crítica separa os regimes.
#[test]
fn trapezoidal_assimetrico_froude_um_na_critica() {
    let secao = Trapezoidal::nova(3.0, 1.0, 2.5, 5.0).unwrap();
    let canal = Canal::novo(secao, 0.02, 0.003).unwrap();
    for q in [0.5, 4.0, 20.0, 60.0] {
        let yc = canal.profundidade_critica(q).unwrap();
        assert!(
            (canal.froude(q, yc).unwrap() - 1.0).abs() < 1.0e-6,
            "q = {q}"
        );
        assert!(canal.froude(q, 0.5 * yc).unwrap() > 1.0);
        assert!(canal.froude(q, 1.1 * yc).unwrap() < 1.0);
    }
}

/// Crítica acima da altura máxima: erro na função, `None` no estado.
#[test]
fn critica_fora_da_secao() {
    let secao = Retangular::nova(1.0, 0.5).unwrap();
    // yc = (q²/g)^(1/3) > 0,5 para q > 0,5^1,5 · √g ≈ 1,107.
    assert_eq!(
        profundidade_critica(&secao, 2.0).unwrap_err(),
        ErroCivil::AcimaDaCapacidade
    );
    assert!(profundidade_critica(&secao, 1.0).is_ok());
}

/// Fluxo ponta a ponta: tabela do canal de desvio com três rampas; a do meio não comporta a
/// vazão e vira `ForaDoAlcance` sem afetar as outras.
#[test]
fn tabela_do_canal_de_desvio() {
    let normal = Trapezoidal::nova(6.0, 1.5, 1.5, 4.0).unwrap();
    let baixa = Trapezoidal::nova(6.0, 1.5, 1.5, 0.3).unwrap();
    let trecho = |ini: f64, fim: f64, decl: f64, secao: Trapezoidal| TrechoDoCanal {
        estaca_inicio: Estaca(ini),
        estaca_fim: Estaca(fim),
        declividade: decl,
        n: 0.03,
        secao,
    };
    let trechos = [
        trecho(0.0, 120.0, 0.0010, normal),
        trecho(120.0, 200.0, 0.0010, baixa),
        trecho(200.0, 340.0, 0.0040, normal),
    ];
    let q = 25.0;
    let t = tabela_do_canal(&trechos, q);
    assert_eq!(t.len(), 3);
    let a = t[0].resultado.unwrap();
    let c = t[2].resultado.unwrap();
    assert_eq!(t[1].resultado.unwrap_err(), ErroCivil::ForaDoAlcance);
    // Declive maior: lâmina menor, velocidade e Froude maiores.
    assert!(c.profundidade_normal < a.profundidade_normal);
    assert!(c.velocidade > a.velocidade);
    assert!(c.froude > a.froude);
    // Cada linha confere com o cálculo direto no canal.
    let direto = Canal::novo(normal, 0.03, 0.0010)
        .unwrap()
        .estado(q)
        .unwrap();
    assert!(rel(a.profundidade_normal, direto.profundidade_normal) < 1.0e-12);
    assert!((t[0].perda.unwrap() - 0.12).abs() < 1.0e-12);
    assert!((t[2].perda.unwrap() - 0.56).abs() < 1.0e-12);
    assert!((t[0].comprimento - 120.0).abs() < 1.0e-12);
    assert!(a.regime == Regime::Subcritico);
    assert!((a.folga - (4.0 - a.profundidade_normal)).abs() < 1.0e-12);
}

/// Circuito de adução: grade, canal, adutora de aço (Darcy) e curva. A soma das perdas é o
/// total, e queda líquida negativa dá aviso em vez de erro.
#[test]
fn circuito_de_aducao() {
    let mut circuito = Circuito::novo();
    circuito.adicionar(Elemento::Localizada(
        PerdaLocalizada::nova("grade", 0.25, 6.0).unwrap(),
    ));
    let canal = Canal::novo(
        Trapezoidal::nova(3.0, 1.0, 1.0, 3.0).unwrap(),
        0.025,
        0.0005,
    )
    .unwrap();
    circuito.adicionar(Elemento::canal(
        TrechoDeCanalUniforme::novo("canal de adução", canal, 400.0).unwrap(),
    ));
    let tubo = CircularPlena::nova(1.4).unwrap();
    circuito.adicionar(Elemento::Conduto(
        TrechoDeConduto::novo(
            "conduto forçado",
            tubo,
            350.0,
            Formula::darcy(4.5e-5).unwrap(),
        )
        .unwrap(),
    ));
    circuito.adicionar(Elemento::Localizada(
        PerdaLocalizada::nova("curva", 0.3, tubo.area()).unwrap(),
    ));
    let q = 4.0;
    let r = circuito.calcular(q, 60.0).unwrap();
    assert_eq!(r.perdas.len(), 4);
    let soma: f64 = r.perdas.iter().map(|p| p.valor).sum();
    assert!(rel(r.total, soma) < 1.0e-12);
    assert!(rel(r.queda_liquida, 60.0 - soma) < 1.0e-12);
    assert!(r.queda_liquida > 0.0 && r.avisos.is_empty());
    assert!((r.perdas[1].valor - 0.0005 * 400.0).abs() < 1.0e-12);
    // O mesmo circuito com queda bruta pequena: aviso, não erro.
    let pouca = circuito.calcular(q, 0.2).unwrap();
    assert!(pouca.queda_liquida < 0.0);
    assert_eq!(pouca.avisos, [Aviso::QuedaLiquidaNegativa]);
    // Elemento a elemento pela trait.
    for (p, e) in r.perdas.iter().zip(circuito.elementos()) {
        assert!(rel(p.valor, e.perda(q).unwrap()) < 1.0e-12);
    }
}

/// O canal aceita a seção por valor, por referência ou em caixa (`Box<dyn SecaoMolhada>`):
/// o adaptador do plugin pode usar qualquer uma.
#[test]
fn secao_por_referencia_e_caixa() {
    let s = Trapezoidal::nova(2.0, 1.0, 1.0, 3.0).unwrap();
    let por_ref = Canal::novo(&s, 0.02, 0.001).unwrap();
    let em_caixa = Canal::novo(Box::new(s) as Box<dyn SecaoMolhada>, 0.02, 0.001).unwrap();
    let direto = Canal::novo(s, 0.02, 0.001).unwrap();
    let q = 3.0;
    let y = direto.profundidade_normal(q).unwrap();
    assert!(rel(por_ref.profundidade_normal(q).unwrap(), y) < 1.0e-15);
    assert!(rel(em_caixa.profundidade_normal(q).unwrap(), y) < 1.0e-15);
}

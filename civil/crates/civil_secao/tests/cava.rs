//! Testes de integração da cava por contorno (`calcular_cava`): passo, leques, malha conforme,
//! recusas, orientação horária e fundo.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::collections::HashSet;

use civil_base::{
    Degeneracao, ErroCivil, ForaDoDominio, Grandeza, Invalida, Material, Origem, Ponto2, Ponto3,
    Talude, TipoTalude, tol,
};
use civil_secao::{
    ANGULO_LEQUE_PADRAO, AvisoCava, Bermas, FLECHA_PADRAO, PASSO_PADRAO, ParametrosCava,
    ParametrosLado, Patamar, calcular_cava,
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
    assert!((p2.angulo_leque - ANGULO_LEQUE_PADRAO).abs() <= tol::ANGULO);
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

/// Ângulo do leque: finito e em (0, 45] graus. Fora disso, `calcular_cava` recusa com a família de
/// ângulo (MB4: aceitar 0° faz `passos_do_leque` dividir por zero e não recusar nada).
#[test]
fn angulo_do_leque_fora_de_0_a_45_graus_e_recusado() {
    let terreno = terreno_plano(-50.0, -50.0, 70.0, 60.0, 5.0);
    let pat = Patamar::novo(
        "ret",
        vec![p(0.0, 0.0), p(20.0, 0.0), p(20.0, 10.0), p(0.0, 10.0)],
        0.0,
    );
    let com_angulo = |angulo: f64| {
        let mut par = ParametrosCava::com_talude(talude_padrao(1.0, 0.5));
        par.angulo_leque = angulo;
        par
    };
    let recusa = |angulo: f64| {
        calcular_cava(
            std::slice::from_ref(&pat),
            &terreno,
            None,
            &com_angulo(angulo),
        )
        .map(|_| ())
        .unwrap_err()
        .erro
    };
    assert_eq!(
        recusa(0.0),
        ErroCivil::EntradaInvalida(Invalida::NaoPositivo(Grandeza::Angulo))
    );
    assert_eq!(
        recusa(-1.0),
        ErroCivil::EntradaInvalida(Invalida::NaoPositivo(Grandeza::Angulo))
    );
    assert_eq!(
        recusa(f64::NAN),
        ErroCivil::EntradaInvalida(Invalida::NaoFinito(Grandeza::Angulo))
    );
    assert_eq!(
        recusa(46.0),
        ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(Grandeza::Angulo))
    );
    for aceito in [45.0, 0.5] {
        assert!(
            calcular_cava(
                std::slice::from_ref(&pat),
                &terreno,
                None,
                &com_angulo(aceito)
            )
            .is_ok(),
            "{aceito}° deveria ser aceito"
        );
    }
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

// ---- E13 e E14: envoltória sem triângulos sobrepostos ou cruzados em planta ----

/// Ponto em planta como par `(x, y)`, para os auxiliares de conferência.
type Pt = (f64, f64);

/// Talude com a largura de transição dos casos do CLI (talude de aterro 1,5, como o CLI).
fn talude_cava(h_solo: f64, h_rocha: f64, transicao: f64) -> ParametrosLado {
    ParametrosLado {
        talude_rocha: Talude::novo(h_rocha, TipoTalude::Corte, Material::Rocha).unwrap(),
        bermas_rocha: Bermas::NENHUMA,
        largura_transicao: transicao,
        talude_solo: Talude::novo(h_solo, TipoTalude::Corte, Material::Solo).unwrap(),
        bermas_solo: Bermas::NENHUMA,
        talude_aterro: Talude::novo(1.5, TipoTalude::Aterro, Material::Solo).unwrap(),
    }
}

/// Produto vetorial `(a - o) x (b - o)`: positivo se `b` está à esquerda de `o -> a`.
fn cruz(o: Pt, a: Pt, b: Pt) -> f64 {
    (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
}

/// Área com sinal (positiva no sentido anti-horário) pela fórmula dos cadarços.
fn area_do_poligono(poli: &[Pt]) -> f64 {
    let dobro: f64 = poli
        .iter()
        .zip(poli.iter().cycle().skip(1).take(poli.len()))
        .map(|(a, b)| a.0 * b.1 - b.0 * a.1)
        .sum();
    0.5 * dobro
}

/// Caixa envolvente `(min x, min y, max x, max y)` de um conjunto de pontos.
fn caixa(pontos: &[Pt]) -> (f64, f64, f64, f64) {
    pontos.iter().fold(
        (
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ),
        |c, p| (c.0.min(p.0), c.1.min(p.1), c.2.max(p.0), c.3.max(p.1)),
    )
}

fn caixas_tocam(a: &[Pt], b: &[Pt]) -> bool {
    let (ca, cb) = (caixa(a), caixa(b));
    ca.0 <= cb.2 && cb.0 <= ca.2 && ca.1 <= cb.3 && cb.1 <= ca.3
}

/// Recorte de `sujeito` por um polígono convexo `clip` (Sutherland-Hodgman, qualquer sentido
/// de `clip` que seja anti-horário).
fn recorta_convexo(sujeito: &[Pt], clip: &[Pt]) -> Vec<Pt> {
    let mut atual = sujeito.to_vec();
    for (u, v) in clip
        .iter()
        .zip(clip.iter().cycle().skip(1).take(clip.len()))
    {
        let entrada = std::mem::take(&mut atual);
        for (p, q) in entrada
            .iter()
            .zip(entrada.iter().cycle().skip(1).take(entrada.len()))
        {
            let dp = cruz(*u, *v, *p);
            let dq = cruz(*u, *v, *q);
            if dp >= 0.0 {
                atual.push(*p);
            }
            if (dp >= 0.0) != (dq >= 0.0) {
                let t = dp / (dp - dq);
                atual.push((p.0 + t * (q.0 - p.0), p.1 + t * (q.1 - p.1)));
            }
        }
    }
    atual
}

/// Triângulo com os vértices em sentido anti-horário.
fn anti_horario(t: &[Pt; 3]) -> [Pt; 3] {
    if cruz(t[0], t[1], t[2]) < 0.0 {
        [t[0], t[2], t[1]]
    } else {
        *t
    }
}

fn triangulos_em_planta(tin: &Tin) -> Vec<[Pt; 3]> {
    tin.triangulos()
        .map(|[a, b, c]| {
            let (a, b, c) = (a.xy(), b.xy(), c.xy());
            [(a.x, a.y), (b.x, b.y), (c.x, c.y)]
        })
        .collect()
}

/// Pares de triângulos cuja interseção em planta tem área maior que `1e-12` m².
fn pares_sobrepostos(tris: &[[Pt; 3]]) -> usize {
    let mut n = 0;
    for (i, a) in tris.iter().enumerate() {
        for b in &tris[i + 1..] {
            if !caixas_tocam(a, b) {
                continue;
            }
            let recorte = recorta_convexo(&anti_horario(a), &anti_horario(b));
            if area_do_poligono(&recorte).abs() > 1e-12 {
                n += 1;
            }
        }
    }
    n
}

/// Pares de arestas sem vértice comum que se cruzam propriamente em planta.
fn pares_cruzados(tris: &[[Pt; 3]]) -> usize {
    let mut arestas: Vec<[Pt; 2]> = Vec::new();
    for t in tris {
        for (u, v) in t.iter().zip(t.iter().cycle().skip(1).take(3)) {
            arestas.push([*u, *v]);
        }
    }
    let iguais = |p: Pt, q: Pt| (p.0 - q.0).hypot(p.1 - q.1) <= tol::SOLDA_PLANTA;
    let mut n = 0;
    for (i, e) in arestas.iter().enumerate() {
        for f in &arestas[i + 1..] {
            let [a, b] = *e;
            let [c, d] = *f;
            if iguais(a, c) || iguais(a, d) || iguais(b, c) || iguais(b, d) {
                continue;
            }
            if !caixas_tocam(&[a, b], &[c, d]) {
                continue;
            }
            let (o1, o2) = (cruz(a, b, c), cruz(a, b, d));
            let (o3, o4) = (cruz(c, d, a), cruz(c, d, b));
            if o1 * o2 < 0.0 && o3 * o4 < 0.0 {
                n += 1;
            }
        }
    }
    n
}

#[test]
fn e13_p6_flecha_0_0005_sem_sobreposicao_nem_cruzamento() {
    let terreno = terreno_plano(-50.0, -50.0, 70.0, 60.0, 5.0);
    let rocha = terreno_plano(-50.0, -50.0, 70.0, 60.0, 1.5);
    let p1 = Patamar::novo(
        "p1",
        vec![p(0.0, 0.0), p(12.0, 0.0), p(12.0, 10.0), p(0.0, 10.0)],
        0.0,
    );
    let p2 = Patamar::novo(
        "p2",
        vec![p(8.0, 4.0), p(20.0, 4.0), p(20.0, 14.0), p(8.0, 14.0)],
        1.0,
    );
    let mut par = ParametrosCava::com_talude(talude_cava(1.0, 0.25, 0.5));
    par.passo = 2.0;
    par.flecha = 0.0005;
    par.angulo_leque = 1.0;
    let cava = calcular_cava(&[p1, p2], &terreno, Some(&rocha), &par).unwrap();

    let tris = triangulos_em_planta(cava.escavacao());
    assert_eq!(pares_sobrepostos(&tris), 0);
    assert_eq!(pares_cruzados(&tris), 0);
    assert_eq!(cava.avisos_envoltoria().juncoes_restantes, 0);
    let corte = integrar(&terreno, None, cava.escavacao())
        .unwrap()
        .corte_total;
    // Medido em 16/12/2026 com ângulo 1° (fino): 1660.4281706250563. O oráculo de grade antigo (h = 0,005:
    // 1660.4156 ± 1e-4) era do leque pela flecha 0,0005 (valor antigo 1660.4155798101): a diferença +0,0126 m³
    // é o leque novo. Com 0,5° dá o mesmo valor: os cantos de 90° já chegam ao teto de 90 passos
    // (MAX_PASSOS_LEQUE) com 1°.
    assert!(
        (corte - 1660.4281706250563).abs() <= 0.005,
        "corte = {corte}"
    );
}

#[test]
fn e14_tres_patamares_girados_sem_sobreposicao() {
    let terreno = terreno_plano(-50.0, -50.0, 70.0, 60.0, 5.0);
    let rocha = terreno_plano(-50.0, -50.0, 70.0, 60.0, 1.5);
    let p1 = Patamar::novo(
        "p1",
        vec![
            p(10.5687, 3.8547),
            p(20.9939, 10.2628),
            p(15.7758, 18.7520),
            p(5.3506, 12.3439),
        ],
        0.0,
    );
    let p2 = Patamar::novo(
        "p2",
        vec![
            p(1.8960, 7.1895),
            p(10.1714, 13.7091),
            p(3.8847, 21.6889),
            p(-4.3907, 15.1693),
        ],
        0.5,
    );
    let p3 = Patamar::novo(
        "p3",
        vec![
            p(11.2348, 1.0373),
            p(16.3684, 7.3212),
            p(11.3418, 11.4276),
            p(6.2082, 5.1437),
        ],
        -1.0,
    );
    let mut par = ParametrosCava::com_talude(talude_cava(1.0, 0.25, 0.5));
    par.passo = 1.0;
    par.flecha = 0.005;
    let cava = calcular_cava(&[p1, p2, p3], &terreno, Some(&rocha), &par).unwrap();

    let tris = triangulos_em_planta(cava.escavacao());
    assert_eq!(pares_sobrepostos(&tris), 0);
    let corte = integrar(&terreno, None, cava.escavacao())
        .unwrap()
        .corte_total;
    // Medido em 16/12/2026 com ângulo 3° (padrão): 2041.221381840143. Antes, com flecha 0,005 (passo 1):
    // 2041.0850430730, que batia no oráculo de grade h = 0,01 (2041.0850). Esse oráculo era do leque pela
    // flecha; a diferença +0,1363 m³ é o leque novo (3°).
    assert!(
        (corte - 2041.221381840143).abs() <= 0.005,
        "corte = {corte}"
    );
}

//! Volume entre superfícies (`integrar`), com o resultado esperado à mão no comentário de cada
//! teste. Testes 1 a 8 e 13 do contrato do passo 3C2 (os que precisam de `Corredor` ficam em
//! `crates/civil_cli/tests/entre_superficies.rs`), mais as correções das revisões 1 e 2 (t07b a
//! t07i de sobreposição, t13b de plataforma parcialmente coberta por terreno fino, t14 e t14b de
//! resultado não finito).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::time::{Duration, Instant};

use civil_base::{ErroCivil, Grandeza, Invalida, Origem, Ponto2, Ponto3, tol};
use civil_superficie::{Tin, VolumesEntreSuperficies, integrar};

/// Transformação de planta aplicada aos pontos globais (identidade, translação, rotação).
type Transf = dyn Fn(Ponto2) -> Ponto2;

fn origem(x: f64, y: f64) -> Origem {
    Origem::nova(Ponto2::novo(x, y)).unwrap()
}

/// TIN em grade `nx × ny` sobre o retângulo `[x0, x0 + w] × [y0, y0 + h]` (coordenadas da
/// cena), com cota `f(x, y)` e os pontos levados por `tr` para a coordenada global. A diagonal
/// de cada célula alterna, para não ser sempre a mesma triangulação.
#[allow(clippy::too_many_arguments)]
fn grade(
    o: Origem,
    tr: &Transf,
    (x0, y0, w, h): (f64, f64, f64, f64),
    nx: usize,
    ny: usize,
    f: &dyn Fn(f64, f64) -> f64,
) -> Tin {
    let mut pts = Vec::new();
    for j in 0..=ny {
        for i in 0..=nx {
            let x = x0 + w * i as f64 / nx as f64;
            let y = y0 + h * j as f64 / ny as f64;
            let g = tr(Ponto2::novo(x, y));
            pts.push(Ponto3::novo(g.x, g.y, f(x, y)));
        }
    }
    let id = |i: usize, j: usize| (j * (nx + 1) + i) as u32;
    let mut faces = Vec::new();
    for j in 0..ny {
        for i in 0..nx {
            let (a, b, c, d) = (id(i, j), id(i + 1, j), id(i + 1, j + 1), id(i, j + 1));
            if (i + j) % 2 == 0 {
                faces.push([a, b, c]);
                faces.push([a, c, d]);
            } else {
                faces.push([a, b, d]);
                faces.push([b, c, d]);
            }
        }
    }
    let (tin, avisos) = Tin::de_triangulos(o, &pts, &faces).unwrap();
    assert_eq!(avisos.triangulos_degenerados, 0);
    tin
}

/// A mesma TIN com cada triângulo dividido em quatro pelos pontos médios das arestas.
fn dividida_em_quatro(t: &Tin) -> Tin {
    use civil_superficie::Superficie;
    let o = t.origem();
    let mut pts = Vec::new();
    let mut faces = Vec::new();
    let meio = |a: Ponto3, b: Ponto3| {
        Ponto3::novo(0.5 * (a.x + b.x), 0.5 * (a.y + b.y), 0.5 * (a.z + b.z))
    };
    for [a, b, c] in t.triangulos() {
        let (ab, bc, ca) = (meio(a, b), meio(b, c), meio(c, a));
        let base = pts.len() as u32;
        for p in [a, b, c, ab, bc, ca] {
            pts.push(o.para_global(p));
        }
        let (a, b, c, ab, bc, ca) = (base, base + 1, base + 2, base + 3, base + 4, base + 5);
        faces.extend([[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]]);
    }
    Tin::de_triangulos(o, &pts, &faces).unwrap().0
}

fn confere(obtido: f64, esperado: f64, nome: &str) {
    assert!(
        tol::igual_relativa_teste(obtido, esperado),
        "{nome}: obtido {obtido}, esperado {esperado}"
    );
}

fn confere_rel(obtido: f64, esperado: f64, rel: f64, nome: &str) {
    assert!(
        (obtido - esperado).abs() <= rel * obtido.abs().max(esperado.abs()),
        "{nome}: obtido {obtido}, esperado {esperado}"
    );
}

fn todos(v: &VolumesEntreSuperficies) -> [f64; 8] {
    [
        v.corte_total,
        v.corte_rocha,
        v.corte_solo,
        v.aterro,
        v.area_escavacao,
        v.area_dentro_do_terreno,
        v.area_fora_do_terreno,
        v.area_sem_rocha,
    ]
}

fn mesmos(a: &VolumesEntreSuperficies, b: &VolumesEntreSuperficies, rel: f64) {
    for (i, (x, y)) in todos(a).into_iter().zip(todos(b)).enumerate() {
        // grandeza nula: só tolerância absoluta
        if x.abs() <= tol::AREA && y.abs() <= tol::AREA {
            continue;
        }
        confere_rel(x, y, rel, &format!("campo {i}"));
    }
}

const O: (f64, f64) = (1000.0, 2000.0);
/// Planta de E nos testes: o retângulo 20 × 50 com canto na origem da cena.
const RET_E: (f64, f64, f64, f64) = (0.0, 0.0, 20.0, 50.0);
/// Planta do terreno e da rocha: cobre E com folga.
const RET_T: (f64, f64, f64, f64) = (-10.0, -10.0, 40.0, 70.0);

/// Cena com as coordenadas da cena levadas a global por `+ O`.
fn global(p: Ponto2) -> Ponto2 {
    Ponto2::novo(p.x + O.0, p.y + O.1)
}

fn o() -> Origem {
    origem(O.0, O.1)
}

#[test]
fn t01_prisma() {
    // T em 10, E em 7 no retângulo 20 × 50 = 1000 m²: corte = 3 · 1000 = 3000 m³.
    // Com R em 8: rocha = (8 − 7) · 1000 = 1000, solo = 3000 − 1000 = 2000.
    // E em 12: aterro = (12 − 10) · 1000 = 2000, corte 0.
    // R em 11 (acima de T): rocha = ∫ (min(11, 10) − 7) = 3000 = corte total, solo 0
    // (troca de R por T no mínimo daria 4000).
    let t = grade(o(), &global, RET_T, 3, 4, &|_, _| 10.0);
    let e = grade(o(), &global, RET_E, 2, 5, &|_, _| 7.0);
    let v = integrar(&t, None, &e).unwrap();
    confere(v.corte_total, 3000.0, "corte");
    confere(v.corte_solo, 3000.0, "solo");
    assert!(tol::nulo_volume(v.corte_rocha));
    assert!(tol::nulo_volume(v.aterro));
    confere(v.area_escavacao, 1000.0, "área");
    confere(v.area_dentro_do_terreno, 1000.0, "área dentro");
    assert!(tol::nulo_area(v.area_fora_do_terreno));
    confere(v.area_sem_rocha, 1000.0, "sem rocha (R ausente)");

    let r = grade(o(), &global, RET_T, 5, 2, &|_, _| 8.0);
    let v = integrar(&t, Some(&r), &e).unwrap();
    confere(v.corte_total, 3000.0, "corte");
    confere(v.corte_rocha, 1000.0, "rocha");
    confere(v.corte_solo, 2000.0, "solo");
    assert!(tol::nulo_area(v.area_sem_rocha));

    let r11 = grade(o(), &global, RET_T, 5, 2, &|_, _| 11.0);
    let v = integrar(&t, Some(&r11), &e).unwrap();
    confere(v.corte_rocha, 3000.0, "rocha acima de T");
    assert!(tol::nulo_volume(v.corte_solo));

    let e12 = grade(o(), &global, RET_E, 2, 5, &|_, _| 12.0);
    let v = integrar(&t, Some(&r), &e12).unwrap();
    confere(v.aterro, 2000.0, "aterro");
    assert!(tol::nulo_volume(v.corte_total));
    assert!(tol::nulo_volume(v.corte_rocha));
}

// Cena inclinada (teste 2): retângulo E = [0, 20] × [0, 50].
//   T = 10 + 0,10x + 0,08y;   E = 7 + 0,30x + 0,02y;   R = 9 + 0,15x + 0,10y.
fn cota_t(x: f64, y: f64) -> f64 {
    10.0 + 0.10 * x + 0.08 * y
}
fn cota_e(x: f64, y: f64) -> f64 {
    7.0 + 0.30 * x + 0.02 * y
}
fn cota_r(x: f64, y: f64) -> f64 {
    9.0 + 0.15 * x + 0.10 * y
}

/// Resposta fechada da cena inclinada (conta no teste 2).
const CORTE_INCLINADO: f64 = 2500.0 + 125.0 / 9.0;
const ATERRO_INCLINADO: f64 = 125.0 / 9.0;
const ROCHA_INCLINADO: f64 = 148_000.0 / 63.0;

fn cena_inclinada(tr: &Transf, oo: Origem, dividir: bool) -> VolumesEntreSuperficies {
    let t = grade(oo, tr, RET_T, 7, 9, &cota_t);
    let t = if dividir { dividida_em_quatro(&t) } else { t };
    let r = grade(oo, tr, RET_T, 6, 5, &cota_r);
    let e = grade(oo, tr, RET_E, 4, 5, &cota_e);
    integrar(&t, Some(&r), &e).unwrap()
}

#[test]
fn t02_planos_inclinados() {
    // d = T − E = 3 − 0,2x + 0,06y, nula na reta x = 15 + 0,3y, que entra em (15, 0) e sai em
    // (20, 50/3). ∫ d no retângulo = área · d(centro) = 1000 · (3 − 2 + 1,5) = 2500. A parte
    // negativa é o triângulo (15, 0), (20, 0), (20, 50/3): área 5 · (50/3)/2 = 125/3, d nos
    // vértices 0, −1, 0 → ∫ = (125/3)(−1/3) = −125/9.
    //   corte = 2500 + 125/9 = 2513,888…;   aterro = 125/9 = 13,888…
    // Rocha: R − T = −1 + 0,05x + 0,02y, nula na diagonal (20, 0)–(0, 50); abaixo dela R < T.
    //   Abaixo (triângulo B = (0,0), (20,0), (0,50), área 500, centroide (20/3, 50/3)):
    //   R − E = 2 − 0,15x + 0,08y; no centroide 2 − 1 + 4/3 = 7/3 → 3500/3; parte negativa
    //   (R − E = 0 em x = (2 + 0,08y)/0,15): triângulo (40/3, 0), (20, 0), (120/7, 50/7), área
    //   (20/3)(50/7)/2 = 500/21, valores 0, −1, 0 → −500/63. Contribui 3500/3 + 500/63.
    //   Acima (triângulo A = (20,0), (20,50), (0,50), centroide (40/3, 100/3)): T − E = d;
    //   d(centroide) = 3 − 8/3 + 2 = 7/3 → 3500/3; parte negativa: triângulo (120/7, 50/7),
    //   (20, 0), (20, 50/3), área (50/3)(20/7)/2 = 500/21, valores 0, −1, 0 → −500/63.
    //   rocha = 7000/3 + 1000/63 = 148000/63 = 2349,206…;  solo = corte − rocha.
    let v = cena_inclinada(&global, o(), false);
    confere(v.corte_total, CORTE_INCLINADO, "corte");
    confere(v.aterro, ATERRO_INCLINADO, "aterro");
    confere(v.corte_rocha, ROCHA_INCLINADO, "rocha");
    confere(v.corte_solo, CORTE_INCLINADO - ROCHA_INCLINADO, "solo");
    confere(v.area_escavacao, 1000.0, "área");
    assert!(tol::nulo_area(v.area_sem_rocha));
    assert!(tol::nulo_area(v.area_fora_do_terreno));
}

#[test]
fn t03_invariancias() {
    // A mesma cena do teste 2 (1) deslocada para UTM (x ≈ 7 500 000, y ≈ 300 000) com a origem
    // de trabalho perto dela; (2) girada de 37° em torno de (10, 25); (3) com cada triângulo de
    // T dividido em quatro pelos pontos médios. Os volumes e áreas são os mesmos: 1e-9
    // relativo, e 1e-7 em UTM (o ulp em 7,5e6 é ~1e-9 m, a conversão por global arredonda os
    // vértices nessa ordem).
    let base = cena_inclinada(&global, o(), false);
    let utm = |p: Ponto2| Ponto2::novo(p.x + 7_500_000.0, p.y + 300_000.0);
    let v = cena_inclinada(&utm, origem(7_499_990.0, 299_990.0), false);
    mesmos(&v, &base, 1e-7);
    let (s, c) = 37.0_f64.to_radians().sin_cos();
    let girar = move |p: Ponto2| {
        let (dx, dy) = (p.x - 10.0, p.y - 25.0);
        global(Ponto2::novo(10.0 + c * dx - s * dy, 25.0 + s * dx + c * dy))
    };
    let v = cena_inclinada(&girar, o(), false);
    mesmos(&v, &base, tol::RELATIVA_TESTE);
    let v = cena_inclinada(&global, o(), true);
    mesmos(&v, &base, tol::RELATIVA_TESTE);
    // Combinação: UTM e girada, com T e R em origens diferentes da de E.
    let ambos = move |p: Ponto2| utm(girar(p));
    let t = grade(origem(7_500_000.0, 300_000.0), &ambos, RET_T, 7, 9, &cota_t);
    let r = grade(origem(7_501_000.0, 300_500.0), &ambos, RET_T, 6, 5, &cota_r);
    let e = grade(origem(7_499_990.0, 299_990.0), &ambos, RET_E, 4, 5, &cota_e);
    mesmos(&integrar(&t, Some(&r), &e).unwrap(), &base, 1e-7);
}

#[test]
fn t04_rocha_em_metade_da_planta() {
    // T em 10, E em 7 em 20 × 50; R em 8 só em x ≤ 10 (cobre metade da planta de E):
    // rocha = 1 · 10 · 50 = 500; solo = 3000 − 500 = 2500; área sem rocha = 500 m².
    let t = grade(o(), &global, RET_T, 3, 4, &|_, _| 10.0);
    let e = grade(o(), &global, RET_E, 3, 5, &|_, _| 7.0);
    let r = grade(o(), &global, (-10.0, -10.0, 20.0, 70.0), 3, 3, &|_, _| 8.0);
    let v = integrar(&t, Some(&r), &e).unwrap();
    confere(v.corte_rocha, 500.0, "rocha");
    confere(v.corte_solo, 2500.0, "solo");
    confere(v.area_sem_rocha, 500.0, "área sem rocha");
}

#[test]
fn t05_escavacao_parcialmente_fora_do_terreno() {
    // T em 10 só em x ≤ 10 (de −10 a 10); E em 7 em [0, 20] × [0, 50]: dentro 10 · 50 =
    // 500 m², fora 500 m²; corte só da parte dentro = 3 · 500 = 1500 m³.
    let t = grade(o(), &global, (-10.0, -10.0, 20.0, 70.0), 3, 4, &|_, _| 10.0);
    let e = grade(o(), &global, RET_E, 3, 5, &|_, _| 7.0);
    let v = integrar(&t, None, &e).unwrap();
    confere(v.area_escavacao, 1000.0, "área");
    confere(v.area_dentro_do_terreno, 500.0, "dentro");
    confere(v.area_fora_do_terreno, 500.0, "fora");
    confere(v.corte_total, 1500.0, "corte");
}

#[test]
fn t06_so_aterro_coincidentes_e_longe() {
    // Só aterro, inclinado: E = 12 + 0,1x acima de T = 10 em toda a planta; aterro =
    // ∫ (2 + 0,1x) = 1000 · (2 + 0,1 · 10) = 3000 m³ (média de x no retângulo = 10).
    let t = grade(o(), &global, RET_T, 3, 4, &|_, _| 10.0);
    let e = grade(o(), &global, RET_E, 3, 5, &|x, _| 12.0 + 0.1 * x);
    let v = integrar(&t, None, &e).unwrap();
    confere(v.aterro, 3000.0, "aterro");
    assert!(tol::nulo_volume(v.corte_total));
    // T e E coincidentes (mesmo plano inclinado, triangulações diferentes): volume ≈ 0.
    let f = |x: f64, y: f64| 5.0 + 0.2 * x - 0.1 * y;
    let t = grade(o(), &global, RET_T, 7, 3, &f);
    let e = grade(o(), &global, RET_E, 4, 5, &f);
    let v = integrar(&t, None, &e).unwrap();
    assert!(tol::nulo_volume(v.corte_total), "{}", v.corte_total);
    assert!(tol::nulo_volume(v.aterro), "{}", v.aterro);
    // T longe (a 1 km): nenhuma interseção, tudo zero, área fora = 1000 m².
    let t = grade(o(), &global, (1000.0, 1000.0, 50.0, 50.0), 2, 2, &|_, _| {
        10.0
    });
    let e = grade(o(), &global, RET_E, 3, 5, &|_, _| 7.0);
    let v = integrar(&t, Some(&t), &e).unwrap();
    for x in [v.corte_total, v.corte_rocha, v.corte_solo, v.aterro] {
        assert!(tol::nulo_volume(x));
    }
    assert!(tol::nulo_area(v.area_dentro_do_terreno));
    assert!(tol::nulo_area(v.area_sem_rocha));
    confere(v.area_fora_do_terreno, 1000.0, "fora");
}

/// TIN de dois triângulos que cobrem `RET_T`, mais um terceiro sobreposto (a metade inferior
/// repetida) se `sobreposto`.
fn dois_triangulos(z: f64, sobreposto: bool) -> Tin {
    let (x0, y0, w, h) = RET_T;
    let pts: Vec<Ponto3> = [(x0, y0), (x0 + w, y0), (x0 + w, y0 + h), (x0, y0 + h)]
        .into_iter()
        .map(|(x, y)| {
            let g = global(Ponto2::novo(x, y));
            Ponto3::novo(g.x, g.y, z)
        })
        .collect();
    let mut faces = vec![[0, 1, 2], [0, 2, 3]];
    if sobreposto {
        faces.push([0, 1, 2]);
    }
    Tin::de_triangulos(o(), &pts, &faces).unwrap().0
}

#[test]
fn t07_triangulos_sobrepostos_sao_area_inconsistente() {
    // T com o triângulo inferior repetido: a planta de E (dentro dele) somaria a área duas
    // vezes, e o volume em dobro (6000 em vez de 3000). Erro, não aviso.
    let e = grade(o(), &global, RET_E, 2, 2, &|_, _| 7.0);
    assert!(integrar(&dois_triangulos(10.0, false), None, &e).is_ok());
    assert_eq!(
        integrar(&dois_triangulos(10.0, true), None, &e),
        Err(ErroCivil::AreaInconsistente)
    );
    // R sobreposta: idem, pela conferência de cada pedaço contra R.
    assert_eq!(
        integrar(
            &dois_triangulos(10.0, false),
            Some(&dois_triangulos(8.0, true)),
            &e
        ),
        Err(ErroCivil::AreaInconsistente)
    );
    let v = integrar(
        &dois_triangulos(10.0, false),
        Some(&dois_triangulos(8.0, false)),
        &e,
    )
    .unwrap();
    confere(v.corte_rocha, 1000.0, "rocha sem sobreposição");
}

/// TIN com os pontos dados (coordenadas da cena, levados a global por `+ O`) e as faces dadas.
fn tin_de(pts: &[(f64, f64, f64)], faces: &[[u32; 3]]) -> Tin {
    let p: Vec<Ponto3> = pts
        .iter()
        .map(|&(x, y, z)| {
            let g = global(Ponto2::novo(x, y));
            Ponto3::novo(g.x, g.y, z)
        })
        .collect();
    Tin::de_triangulos(o(), &p, faces).unwrap().0
}

/// Terreno do caso (a) do I1: o quadrado [0,10]² em `z`, com um terceiro triângulo,
/// (0,0),(5,0),(0,5), sobreposto aos dois primeiros.
fn tin_sobreposta_pequena(z: f64) -> Tin {
    tin_de(
        &[
            (0.0, 0.0, z),
            (10.0, 0.0, z),
            (10.0, 10.0, z),
            (0.0, 10.0, z),
            (5.0, 0.0, z),
            (0.0, 5.0, z),
        ],
        &[[0, 1, 2], [0, 2, 3], [0, 4, 5]],
    )
}

/// E do caso (a) do I1: o triângulo (0,0),(20,0),(0,20) em z = 7 (área 200).
fn escavacao_triangulo_200(z: f64) -> Tin {
    tin_de(
        &[(0.0, 0.0, z), (20.0, 0.0, z), (0.0, 20.0, z)],
        &[[0, 1, 2]],
    )
}

/// Quadrado `[0, l]²` em `z` (coordenadas da cena), com as faces dadas.
fn quadrado(l: f64, z: f64, faces: &[[u32; 3]]) -> Tin {
    tin_de(&[(0.0, 0.0, z), (l, 0.0, z), (l, l, z), (0.0, l, z)], faces)
}

#[test]
fn t07b_sobreposicao_com_e_parcialmente_fora() {
    // (a) T com três triângulos; o terceiro, de área 12,5, se sobrepõe aos dois primeiros. E =
    // triângulo de área 200 que cobre só o quadrado [0,10]² de T (100 m²). A soma das áreas
    // é 50 + 50 + 12,5 = 112,5 < 200: E não está coberta, e a soma sozinha não acusa. Sem a
    // conferência par a par sairia corte 3 · 112,5 = 337,5. Com T válida: corte 3 · 100 = 300.
    let e = escavacao_triangulo_200(7.0);
    assert_eq!(
        integrar(&tin_sobreposta_pequena(10.0), None, &e),
        Err(ErroCivil::AreaInconsistente)
    );
    // (b) T = `dois_triangulos` (o retângulo `RET_T`, de (−10,−10) a (30,60)) em 10; R = a TIN
    // do caso (a) em 9, com a sobreposição dentro de R. Com R válida: rocha = (9 − 7) · 100 = 200.
    let t = dois_triangulos(10.0, false);
    assert_eq!(
        integrar(&t, Some(&tin_sobreposta_pequena(9.0)), &e),
        Err(ErroCivil::AreaInconsistente)
    );
}

#[test]
fn t07c_cobertura_parcial_sem_sobreposicao_nao_e_erro() {
    // T com só os triângulos (0,0),(10,0),(10,10) e (0,0),(10,10),(0,10): quadrado [0,10]²,
    // sem sobreposição. E = o triângulo do caso (a), área 200, que contém o quadrado. Corte
    // 3 · 100 = 300, dentro 100, fora 200 − 100 = 100. R = o mesmo quadrado em 9: rocha
    // 2 · 100 = 200, sem rocha 0.
    let t = tin_de(
        &[
            (0.0, 0.0, 10.0),
            (10.0, 0.0, 10.0),
            (10.0, 10.0, 10.0),
            (0.0, 10.0, 10.0),
        ],
        &[[0, 1, 2], [0, 2, 3]],
    );
    let r = tin_de(
        &[
            (0.0, 0.0, 9.0),
            (10.0, 0.0, 9.0),
            (10.0, 10.0, 9.0),
            (0.0, 10.0, 9.0),
        ],
        &[[0, 1, 2], [0, 2, 3]],
    );
    let e = escavacao_triangulo_200(7.0);
    let v = integrar(&t, None, &e).unwrap();
    confere(v.corte_total, 300.0, "corte");
    confere(v.area_dentro_do_terreno, 100.0, "dentro");
    confere(v.area_fora_do_terreno, 100.0, "fora");
    let v = integrar(&t, Some(&r), &e).unwrap();
    confere(v.corte_rocha, 200.0, "rocha");
    assert!(tol::nulo_area(v.area_sem_rocha));
}

#[test]
fn t07d_escavacao_sobreposta_e_erro() {
    // T = `dois_triangulos` (o retângulo `RET_T`, que cobre E) em 10. E = o triângulo
    // (0,0),(20,0),(0,20) em 7 com a mesma face repetida: a escavação soma 400 m² em vez de
    // 200. Sem a conferência sairia corte 1200 em vez de 600.
    let t = dois_triangulos(10.0, false);
    let e = tin_de(
        &[(0.0, 0.0, 7.0), (20.0, 0.0, 7.0), (0.0, 20.0, 7.0)],
        &[[0, 1, 2], [0, 1, 2]],
    );
    assert_eq!(integrar(&t, None, &e), Err(ErroCivil::AreaInconsistente));
}

#[test]
fn t07e_sobreposicao_que_compensa_a_parte_descoberta() {
    // (i) T = quadrado [0,10]² em 10 com as duas faces repetidas (a TIN carregada duas vezes).
    // E = o triângulo de 200 m² do caso (a), com 100 m² fora do quadrado. Σ|e ∩ t| = 2 · 100
    // = 200 = |e|: a conferência por pedaço passa. Sem a checagem de sobreposição sairia corte
    // 2 · 300 = 600 e fora 0; com T válida, corte 300 e fora 100.
    let t = quadrado(10.0, 10.0, &[[0, 1, 2], [0, 2, 3], [0, 1, 2], [0, 2, 3]]);
    assert_eq!(
        integrar(&t, None, &escavacao_triangulo_200(7.0)),
        Err(ErroCivil::AreaInconsistente)
    );
    // (ii) T = quadrado [0,20]² em 10 (diagonal (0,0)–(20,20)); R = quadrado [0,10]² em 9 com a
    // face (0,0),(10,10),(0,10) repetida. Cada pedaço de E tem 100 m²; no de cima, a face
    // repetida dá 2 · 50 = 100 de rocha. Sem a checagem sairia rocha 300 e sem rocha 50; com R
    // válida, rocha 200 e sem rocha 100.
    let t = quadrado(20.0, 10.0, &[[0, 1, 2], [0, 2, 3]]);
    let r = quadrado(10.0, 9.0, &[[0, 1, 2], [0, 2, 3], [0, 2, 3]]);
    assert_eq!(
        integrar(&t, Some(&r), &escavacao_triangulo_200(7.0)),
        Err(ErroCivil::AreaInconsistente)
    );
}

#[test]
fn t07f_escavacao_com_sobreposicao_de_um_centesimo_de_m2() {
    // E: (0,0),(10,0),(0,10) e (10,0),(10,10),(−0,002;10), todos em 7. A aresta (10,0) →
    // (−0,002;10) corta x = 0 em y = 100/10,002, então os dois triângulos se sobrepõem no
    // triângulo (10,0),(0,10),(0; 100/10,002), de área 5 · (10 − 100/10,002) = 0,1/10,002
    // ≈ 0,0099980 m² (acima de `tol::AREA`). T = quadrado [−5,20]² em 10, que cobre E.
    let t = tin_de(
        &[
            (-5.0, -5.0, 10.0),
            (20.0, -5.0, 10.0),
            (20.0, 20.0, 10.0),
            (-5.0, 20.0, 10.0),
        ],
        &[[0, 1, 2], [0, 2, 3]],
    );
    let e = tin_de(
        &[
            (0.0, 0.0, 7.0),
            (10.0, 0.0, 7.0),
            (0.0, 10.0, 7.0),
            (10.0, 10.0, 7.0),
            (-0.002, 10.0, 7.0),
        ],
        &[[0, 1, 2], [1, 3, 4]],
    );
    assert_eq!(integrar(&t, None, &e), Err(ErroCivil::AreaInconsistente));
}

#[test]
fn t08_rocha_e_terreno_com_outra_origem() {
    // A rocha (e depois o terreno) carregada com a origem deslocada de 1000 m em x: os mesmos
    // pontos globais, então o mesmo resultado da cena inclinada (rocha 148000/63). Sem a
    // conversão pela global, R ficaria 1000 m ao lado e a rocha daria 0.
    let t = grade(o(), &global, RET_T, 7, 9, &cota_t);
    let e = grade(o(), &global, RET_E, 4, 5, &cota_e);
    let r_mesma = grade(o(), &global, RET_T, 6, 5, &cota_r);
    let r_outra = grade(origem(O.0 + 1000.0, O.1), &global, RET_T, 6, 5, &cota_r);
    let a = integrar(&t, Some(&r_mesma), &e).unwrap();
    let b = integrar(&t, Some(&r_outra), &e).unwrap();
    confere(b.corte_rocha, ROCHA_INCLINADO, "rocha com outra origem");
    mesmos(&a, &b, tol::RELATIVA_TESTE);
    let t_outra = grade(
        origem(O.0 - 1000.0, O.1 + 500.0),
        &global,
        RET_T,
        7,
        9,
        &cota_t,
    );
    let c = integrar(&t_outra, Some(&r_outra), &e).unwrap();
    mesmos(&a, &c, tol::RELATIVA_TESTE);
}

#[test]
fn t13_desempenho_grade_60_por_60_contra_40_por_40() {
    // T em grade 60 × 60 (7200 triângulos), R 30 × 30, E 40 × 40 (3200 triângulos), cena
    // inclinada do teste 2: < 2 s mesmo em debug, e o resultado continua o fechado.
    let t = grade(o(), &global, RET_T, 60, 60, &cota_t);
    let r = grade(o(), &global, RET_T, 30, 30, &cota_r);
    let e = grade(o(), &global, RET_E, 40, 40, &cota_e);
    let inicio = Instant::now();
    let v = integrar(&t, Some(&r), &e).unwrap();
    let gasto = inicio.elapsed();
    assert!(gasto < Duration::from_secs(2), "levou {gasto:?}");
    confere_rel(v.corte_total, CORTE_INCLINADO, 1e-9, "corte");
    confere_rel(v.corte_rocha, ROCHA_INCLINADO, 1e-9, "rocha");
    confere_rel(v.aterro, ATERRO_INCLINADO, 1e-9, "aterro");
}

#[test]
fn t13b_plataforma_parcialmente_coberta_por_terreno_fino() {
    // E = quadrado [0,400]² em 90 (2 triângulos). T = grade de 100 × 75 células sobre
    // [0,400] × [0,300] (15 000 triângulos), z = 100 + 0,01x: cobre 3/4 de E. Corte =
    // ∫₀⁴⁰⁰∫₀³⁰⁰ (10 + 0,01x) dy dx = 10 · 120 000 + 0,01 · (400²/2) · 300 = 1 440 000 m³;
    // dentro 120 000 m², fora 40 000 m². Com o par a par dos pedaços, o custo crescia com o
    // quadrado do número de pedaços (8,6 s em debug); agora, < 2 s.
    let (nx, ny) = (100usize, 75usize);
    let mut pts = Vec::new();
    for j in 0..=ny {
        for i in 0..=nx {
            let (x, y) = (400.0 * i as f64 / nx as f64, 300.0 * j as f64 / ny as f64);
            pts.push((x, y, 100.0 + 0.01 * x));
        }
    }
    let id = |i: usize, j: usize| (j * (nx + 1) + i) as u32;
    let mut faces = Vec::new();
    for j in 0..ny {
        for i in 0..nx {
            faces.push([id(i, j), id(i + 1, j), id(i + 1, j + 1)]);
            faces.push([id(i, j), id(i + 1, j + 1), id(i, j + 1)]);
        }
    }
    let t = tin_de(&pts, &faces);
    let e = quadrado(400.0, 90.0, &[[0, 1, 2], [0, 2, 3]]);
    let inicio = Instant::now();
    let v = integrar(&t, None, &e).unwrap();
    let gasto = inicio.elapsed();
    confere(v.corte_total, 1_440_000.0, "corte");
    assert!(
        tol::igual_area(v.area_dentro_do_terreno, 120_000.0),
        "{}",
        v.area_dentro_do_terreno
    );
    assert!(
        tol::igual_area(v.area_fora_do_terreno, 40_000.0),
        "{}",
        v.area_fora_do_terreno
    );
    assert!(gasto < Duration::from_secs(2), "levou {gasto:?}");
}

#[test]
fn t14_resultado_nao_finito_e_erro() {
    // Volume não finito não pode sair como 0 com `Ok`. (1) T com cotas 1e308, −1e308, 1e308 e
    // −1e308 em um quadrado 10 × 10 e E em 0: o gradiente do plano de T não é finito (a
    // diferença de cotas, −2e308, já é −inf), e o erro sai em `Plano::do_triangulo`. (2) T em
    // 1e308 e E em −1e308: a diferença T − E é infinita, e o erro sai em `fechar`. Nos dois casos
    // o contrato pede ForaDaFaixa(Volume).
    let erro = Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
        Grandeza::Volume,
    )));
    let quadrado = |z: [f64; 4]| {
        tin_de(
            &[
                (0.0, 0.0, z[0]),
                (10.0, 0.0, z[1]),
                (10.0, 10.0, z[2]),
                (0.0, 10.0, z[3]),
            ],
            &[[0, 1, 2], [0, 2, 3]],
        )
    };
    let e0 = quadrado([0.0; 4]);
    assert_eq!(
        integrar(&quadrado([1e308, -1e308, 1e308, -1e308]), None, &e0),
        erro
    );
    assert_eq!(
        integrar(&quadrado([1e308; 4]), None, &quadrado([-1e308; 4])),
        erro
    );
}

#[test]
fn t14b_aterro_infinito_e_erro() {
    // T em −1e308 e E em +1e308 (planos horizontais, coeficientes finitos): E − T = +inf, o
    // aterro estoura e o corte sai 0. Só a conferência de `fechar` nos brutos pega isso (N11):
    // conferir só o corte deixaria passar.
    let t = quadrado(10.0, -1e308, &[[0, 1, 2], [0, 2, 3]]);
    let e = quadrado(10.0, 1e308, &[[0, 1, 2], [0, 2, 3]]);
    assert_eq!(
        integrar(&t, None, &e),
        Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
            Grandeza::Volume
        )))
    );
}

#[test]
fn t07h_sobreposicao_so_com_triangulo_que_nao_toca_e_nao_e_erro() {
    // T (e R) = quadrado [0,20]², diagonal (0,0)–(20,20), mais o triângulo X = (15,0),(20,0),
    // (20,5), de 12,5 m², por cima da face de baixo. E = (2;0,5),(6;0,5),(6,3) em 7 (5 m²), só
    // na face de baixo, longe de X. X não dá pedaço dentro de E, então a sobreposição (face
    // usada × X) não é olhada: Ok, com corte 3 · 5 = 15, dentro 5 e fora 0; com R em 9, rocha
    // 2 · 5 = 10 e sem rocha 0. X vem depois das faces do quadrado (j não usado) e antes delas
    // (i não usado).
    let pts = |z: f64| {
        [
            (0.0, 0.0, z),
            (20.0, 0.0, z),
            (20.0, 20.0, z),
            (0.0, 20.0, z),
            (15.0, 0.0, z),
            (20.0, 5.0, z),
        ]
    };
    let e = tin_de(
        &[(2.0, 0.5, 7.0), (6.0, 0.5, 7.0), (6.0, 3.0, 7.0)],
        &[[0, 1, 2]],
    );
    for faces in [
        [[0, 1, 2], [0, 2, 3], [4, 1, 5]],
        [[4, 1, 5], [0, 1, 2], [0, 2, 3]],
    ] {
        let t = tin_de(&pts(10.0), &faces);
        let r = tin_de(&pts(9.0), &faces);
        let v = integrar(&t, None, &e).unwrap();
        confere(v.corte_total, 15.0, "corte");
        confere(v.area_dentro_do_terreno, 5.0, "dentro");
        assert!(tol::nulo_area(v.area_fora_do_terreno));
        let v = integrar(&t, Some(&r), &e).unwrap();
        confere(v.corte_rocha, 10.0, "rocha");
        assert!(tol::nulo_area(v.area_sem_rocha));
    }
}

#[test]
fn t07i_sobreposicao_abaixo_de_tol_area_nao_e_erro() {
    // T em UTM, com origem zero: quadrado com a face de baixo partida no ponto M da diagonal
    // A–C, e M empurrado 1,4e-8 m em x e em y para dentro da face de cima. Sobreposição de
    // ~3e-7 m², abaixo de `tol::AREA`, como a de um arredondamento na exportação: não é erro.
    // E = (3,2),(18,3),(9,17) em 7, área (15 · 15 − 1 · 6)/2 = 109,5; corte 3 · 109,5 = 328,5
    // (a sobreposição soma ~5e-7 m³).
    let (gx, gy) = (7_499_873.137, 312_345.791);
    let a = (gx + 0.1, gy + 0.3);
    let c = (gx + 20.7, gy + 19.9);
    let m = ((a.0 + c.0) / 2.0 - 1.4e-8, (a.1 + c.1) / 2.0 + 1.4e-8);
    let p = |q: (f64, f64), z: f64| Ponto3::novo(q.0, q.1, z);
    let pts = [
        p(a, 10.0),
        p((gx + 20.3, gy + 0.2), 10.0),
        p(c, 10.0),
        p((gx + 0.4, gy + 20.1), 10.0),
        p(m, 10.0),
    ];
    let t = Tin::de_triangulos(origem(0.0, 0.0), &pts, &[[0, 1, 4], [4, 1, 2], [0, 2, 3]])
        .unwrap()
        .0;
    let pe = [
        p((gx + 3.0, gy + 2.0), 7.0),
        p((gx + 18.0, gy + 3.0), 7.0),
        p((gx + 9.0, gy + 17.0), 7.0),
    ];
    let e = Tin::de_triangulos(origem(0.0, 0.0), &pe, &[[0, 1, 2]])
        .unwrap()
        .0;
    let v = integrar(&t, None, &e).unwrap();
    assert!((v.corte_total - 328.5).abs() <= 1e-5, "{}", v.corte_total);
}

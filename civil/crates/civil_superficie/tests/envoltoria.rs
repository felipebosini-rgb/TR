//! Testes de integração da envoltória inferior.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::collections::HashSet;
use std::time::Instant;

use civil_base::{Degeneracao, ErroCivil, Grandeza, Invalida, Origem, Ponto2, Ponto3, tol};
use civil_superficie::{Superficie, envoltoria_inferior, integrar};

fn origem_zero() -> Origem {
    Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap()
}

fn tri(a: (f64, f64, f64), b: (f64, f64, f64), c: (f64, f64, f64)) -> [Ponto3; 3] {
    [
        Ponto3::novo(a.0, a.1, a.2),
        Ponto3::novo(b.0, b.1, b.2),
        Ponto3::novo(c.0, c.1, c.2),
    ]
}

fn quadrado_tris(
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    z: impl Fn(f64, f64) -> f64,
) -> [[Ponto3; 3]; 2] {
    [
        tri(
            (x0, y0, z(x0, y0)),
            (x1, y0, z(x1, y0)),
            (x1, y1, z(x1, y1)),
        ),
        tri(
            (x0, y0, z(x0, y0)),
            (x1, y1, z(x1, y1)),
            (x0, y1, z(x0, y1)),
        ),
    ]
}

fn sem_sobreposicao(tin: &civil_superficie::Tin) {
    let v = integrar(tin, None, tin).expect("malha resultante não pode ter sobreposição");
    assert!(v.corte_total <= 1e-4, "corte_total = {}", v.corte_total);
    assert!(v.aterro <= 1e-4);
}

fn cota_exata_no_triangulo(t: &[Ponto3; 3], p: Ponto2) -> Option<f64> {
    let [a, b, c] = *t;
    let ab = b.xy() - a.xy();
    let ac = c.xy() - a.xy();
    let det = ab.vetorial(ac);
    if det.abs() <= tol::AREA {
        return None;
    }
    let (a0, b0, c0) = if det > 0.0 { (a, b, c) } else { (a, c, b) };
    let e0 = (b0.xy() - a0.xy()).vetorial(p - a0.xy());
    let e1 = (c0.xy() - b0.xy()).vetorial(p - b0.xy());
    let e2 = (a0.xy() - c0.xy()).vetorial(p - c0.xy());
    if e0 < -tol::SOLDA_PLANTA || e1 < -tol::SOLDA_PLANTA || e2 < -tol::SOLDA_PLANTA {
        return None;
    }
    let det_ccw = (b0.xy() - a0.xy()).vetorial(c0.xy() - a0.xy());
    let l1 = (p - a0.xy()).vetorial(c0.xy() - a0.xy()) / det_ccw;
    let l2 = (b0.xy() - a0.xy()).vetorial(p - a0.xy()) / det_ccw;
    let l0 = 1.0 - l1 - l2;
    Some(l0 * a0.z + l1 * b0.z + l2 * c0.z)
}

fn min_z_esperado(tris: &[[Ponto3; 3]], p: Ponto2) -> Option<f64> {
    let mut best: Option<f64> = None;
    for t in tris {
        if let Some(z) = cota_exata_no_triangulo(t, p) {
            best = Some(match best {
                Some(b) => b.min(z),
                None => z,
            });
        }
    }
    best
}

struct Lcg(u64);

impl Lcg {
    fn next_u64(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0
    }

    fn next_f64(&mut self, min: f64, max: f64) -> f64 {
        let u = (self.next_u64() >> 11) as f64 / ((1_u64 << 53) as f64);
        min + u * (max - min)
    }
}

#[test]
fn e1_degrau_150_250() {
    let mut tris = Vec::new();
    tris.extend(quadrado_tris(0.0, 0.0, 20.0, 20.0, |_, _| 250.0));
    tris.extend(quadrado_tris(5.0, 5.0, 15.0, 15.0, |_, _| 150.0));

    let (tin, av) = envoltoria_inferior(origem_zero(), &tris).unwrap();
    sem_sobreposicao(&tin);
    assert_eq!(av.juncoes_restantes, 0);

    for ix in 5..=15 {
        for iy in 5..=15 {
            let p = Ponto2::novo(ix as f64, iy as f64);
            let z = tin.cota(p).unwrap();
            assert!(
                (z - 150.0).abs() <= tol::COMPRIMENTO,
                "em {p:?}: {z} != 150"
            );
        }
    }
    for (x, y) in [(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)] {
        let z = tin.cota(Ponto2::novo(x, y)).unwrap();
        assert!(
            (z - 250.0).abs() <= tol::COMPRIMENTO,
            "em ({x}, {y}): {z} != 250"
        );
    }
}

#[test]
fn e2_planos_cruzados_100_150() {
    let mut tris = Vec::new();
    tris.extend(quadrado_tris(0.0, 0.0, 20.0, 20.0, |x, _| 100.0 + 2.5 * x));
    tris.extend(quadrado_tris(0.0, 0.0, 20.0, 20.0, |x, _| 150.0 - 2.5 * x));

    let (tin, av) = envoltoria_inferior(origem_zero(), &tris).unwrap();
    sem_sobreposicao(&tin);
    assert_eq!(av.juncoes_restantes, 0);

    for ix in 0..=40 {
        for iy in 0..=40 {
            let x = ix as f64 * 0.5;
            let y = iy as f64 * 0.5;
            let esperado = (100.0 + 2.5 * x).min(150.0 - 2.5 * x);
            let z = tin.cota(Ponto2::novo(x, y)).unwrap();
            assert!(
                (z - esperado).abs() <= tol::COMPRIMENTO,
                "em ({x}, {y}): {z} != {esperado}"
            );
        }
    }
}

#[test]
fn e3_empate_total_100_100() {
    let mut tris = Vec::new();
    tris.extend(quadrado_tris(0.0, 0.0, 10.0, 10.0, |_, _| 100.0));
    tris.extend(quadrado_tris(0.0, 0.0, 10.0, 10.0, |_, _| 100.0));

    let (tin, av) = envoltoria_inferior(origem_zero(), &tris).unwrap();
    sem_sobreposicao(&tin);
    assert_eq!(av.juncoes_restantes, 0);
    assert_eq!(tin.numero_de_triangulos(), 2);
    assert!((tin.cota(Ponto2::novo(5.0, 5.0)).unwrap() - 100.0).abs() <= tol::COMPRIMENTO);
}

#[test]
fn e4_empate_parcial_150_150() {
    let mut tris = Vec::new();
    tris.extend(quadrado_tris(0.0, 0.0, 10.0, 10.0, |_, _| 150.0));
    tris.extend(quadrado_tris(5.0, 5.0, 15.0, 15.0, |_, _| 150.0));

    let (tin, av) = envoltoria_inferior(origem_zero(), &tris).unwrap();
    sem_sobreposicao(&tin);
    assert_eq!(av.juncoes_restantes, 0);

    for p in [
        Ponto2::novo(2.0, 2.0),
        Ponto2::novo(7.5, 7.5),
        Ponto2::novo(12.0, 12.0),
    ] {
        assert!((tin.cota(p).unwrap() - 150.0).abs() <= tol::COMPRIMENTO);
    }
    assert!(tin.cota(Ponto2::novo(2.0, 12.0)).is_none());
}

#[test]
fn e5_tres_camadas_100_100() {
    let mut tris = Vec::new();
    // Camada 1: plano inclinado em x
    tris.extend(quadrado_tris(0.0, 0.0, 10.0, 10.0, |x, _| 100.0 + x));
    // Camada 2: plano inclinado em y
    tris.extend(quadrado_tris(0.0, 0.0, 10.0, 10.0, |_, y| 100.0 + y));
    // Camada 3: pirâmide/plano oposto
    tris.extend(quadrado_tris(0.0, 0.0, 10.0, 10.0, |x, y| 115.0 - x - y));

    let (tin, av) = envoltoria_inferior(origem_zero(), &tris).unwrap();
    sem_sobreposicao(&tin);
    assert_eq!(av.juncoes_restantes, 0);

    for ix in 0..=20 {
        for iy in 0..=20 {
            let x = ix as f64 * 0.5;
            let y = iy as f64 * 0.5;
            let esperado = (100.0 + x).min(100.0 + y).min(115.0 - x - y);
            let z = tin.cota(Ponto2::novo(x, y)).unwrap();
            assert!(
                (z - esperado).abs() <= tol::COMPRIMENTO,
                "em ({x}, {y}): {z} != {esperado}"
            );
        }
    }
}

#[test]
fn e6_giro_33_3_e_deslocamento() {
    let ang = 33.3_f64.to_radians();
    let (s, c) = ang.sin_cos();
    let ox = 500_000.0;
    let oy = 7_000_000.0;
    let origem = Origem::nova(Ponto2::novo(ox, oy)).unwrap();

    let rot = |x: f64, y: f64, z: f64| -> Ponto3 {
        Ponto3::novo(ox + x * c - y * s, oy + x * s + y * c, z)
    };

    let t1 = [
        rot(0.0, 0.0, 10.0),
        rot(20.0, 0.0, 20.0),
        rot(10.0, 20.0, 15.0),
    ];
    let t2 = [
        rot(0.0, 0.0, 20.0),
        rot(20.0, 0.0, 10.0),
        rot(10.0, 20.0, 12.0),
    ];
    let tris = vec![t1, t2];

    let (tin, av) = envoltoria_inferior(origem, &tris).unwrap();
    sem_sobreposicao(&tin);
    assert_eq!(av.juncoes_restantes, 0);

    let local_tris: Vec<[Ponto3; 3]> = tris
        .iter()
        .map(|&[a, b, c]| {
            [
                origem.para_local(a),
                origem.para_local(b),
                origem.para_local(c),
            ]
        })
        .collect();
    for ix in 1..20 {
        for iy in 1..20 {
            let p_glob = rot(ix as f64, iy as f64, 0.0);
            let p_loc = origem.para_local2(p_glob.xy());
            if let Some(esp) = min_z_esperado(&local_tris, p_loc) {
                let z = tin.cota(p_loc).unwrap();
                assert!((z - esp).abs() <= tol::COMPRIMENTO);
            }
        }
    }
}

#[test]
fn e7_ordem_invertida() {
    // O 2º quadrado cobre [0, 20]² (antes [2, 18]²): com [2, 18]² a sopa tinha uma parede vertical
    // de 0,23 m na borda dele, que uma TIN conforme não representa; a rampa então dependia da
    // sopa vizinha e da ordem de entrada. Com os três planos cobrindo o quadrado inteiro, a
    // envoltória é contínua e a asserção mede só a ordem de entrada. A versão com a parede fica
    // em `e7b_parede_vertical_so_longe_da_borda` (regra do degrau, malha.rs passo e).
    let mut tris = Vec::new();
    tris.extend(quadrado_tris(0.0, 0.0, 20.0, 20.0, |x, y| {
        10.0 + 0.3 * x + 0.1 * y
    }));
    tris.extend(quadrado_tris(0.0, 0.0, 20.0, 20.0, |x, y| {
        18.0 - 0.2 * x - 0.2 * y
    }));
    tris.extend(quadrado_tris(0.0, 0.0, 20.0, 20.0, |_, _| 13.5));

    let mut inv = tris.clone();
    inv.reverse();

    let (t1, _) = envoltoria_inferior(origem_zero(), &tris).unwrap();
    let (t2, _) = envoltoria_inferior(origem_zero(), &inv).unwrap();
    sem_sobreposicao(&t1);
    sem_sobreposicao(&t2);

    for ix in 1..20 {
        for iy in 1..20 {
            let p = Ponto2::novo(ix as f64, iy as f64);
            let z1 = t1.cota(p).unwrap();
            let z2 = t2.cota(p).unwrap();
            assert!(
                (z1 - z2).abs() <= tol::COMPRIMENTO,
                "em {p:?}: {z1} != {z2}"
            );
        }
    }
}

/// Distância de `p` à borda do quadrado [lo, hi]² (dentro), ou ao quadrado (fora).
fn distancia_a_borda_do_quadrado(p: Ponto2, lo: f64, hi: f64) -> f64 {
    let dentro = (lo..=hi).contains(&p.x) && (lo..=hi).contains(&p.y);
    if dentro {
        (p.x - lo).min(hi - p.x).min(p.y - lo).min(hi - p.y)
    } else {
        let dx = (lo - p.x).max(0.0).max(p.x - hi);
        let dy = (lo - p.y).max(0.0).max(p.y - hi);
        dx.hypot(dy)
    }
}

#[test]
fn e7b_parede_vertical_so_longe_da_borda() {
    // E7 com o 2º quadrado em [2, 18]²: a sua borda é um degrau vertical de 0,23 m (o plano de
    // fora vale 13,5 e o quadrado vale 13,267 em (5,667; 18)). Uma TIN conforme não representa
    // parede: a rampa cai nos triângulos vizinhos da sopa, e esses mudam com a ordem de entrada
    // (diferença de 0,10 a 0,12 m em (3; 19)). Por isso a igualdade das duas ordens só vale longe
    // da borda, a mais de 3 m. Dentro de [0, 20]² (a sopa) nenhum ponto de [2, 18]² fica a mais de
    // 3 m de fora da borda, então a faixa de fora é vazia nesta grade.
    let mut tris = Vec::new();
    tris.extend(quadrado_tris(0.0, 0.0, 20.0, 20.0, |x, y| {
        10.0 + 0.3 * x + 0.1 * y
    }));
    tris.extend(quadrado_tris(2.0, 2.0, 18.0, 18.0, |x, y| {
        18.0 - 0.2 * x - 0.2 * y
    }));
    tris.extend(quadrado_tris(0.0, 0.0, 20.0, 20.0, |_, _| 13.5));

    let mut inv = tris.clone();
    inv.reverse();

    let (t1, _) = envoltoria_inferior(origem_zero(), &tris).unwrap();
    let (t2, _) = envoltoria_inferior(origem_zero(), &inv).unwrap();
    sem_sobreposicao(&t1);
    sem_sobreposicao(&t2);
    conforme(&t1).unwrap();
    conforme(&t2).unwrap();

    let mut longe = 0;
    for ix in 1..20 {
        for iy in 1..20 {
            let p = Ponto2::novo(ix as f64, iy as f64);
            if distancia_a_borda_do_quadrado(p, 2.0, 18.0) <= 3.0 {
                continue;
            }
            longe += 1;
            let z1 = t1.cota(p).unwrap();
            let z2 = t2.cota(p).unwrap();
            assert!(
                (z1 - z2).abs() <= tol::COMPRIMENTO,
                "em {p:?}: {z1} != {z2}"
            );
        }
    }
    assert!(longe > 0);
}

#[test]
fn e8_30_sementes_lcg_40_triangulos() {
    for seed in 1..=30_u64 {
        let mut rng = Lcg(seed * 987_654_321 + 12345);
        let mut tris = Vec::with_capacity(40);
        for _ in 0..40 {
            let cx = rng.next_f64(0.0, 40.0);
            let cy = rng.next_f64(0.0, 40.0);
            let mut pts = [Ponto3::novo(0.0, 0.0, 0.0); 3];
            for slot in &mut pts {
                *slot = Ponto3::novo(
                    cx + rng.next_f64(-10.0, 10.0),
                    cy + rng.next_f64(-10.0, 10.0),
                    rng.next_f64(0.0, 20.0),
                );
            }
            tris.push(pts);
        }

        let (tin, _) = envoltoria_inferior(origem_zero(), &tris).unwrap();
        sem_sobreposicao(&tin);

        for ix in 0..=8 {
            for iy in 0..=8 {
                let p = Ponto2::novo(ix as f64 * 5.0, iy as f64 * 5.0);
                if let Some(z) = tin.cota(p) {
                    assert!(z.is_finite(), "seed {seed} em {p:?}: cota não finita");
                }
            }
        }
    }
}

#[test]
fn e9_custo_2000_triangulos() {
    let mut tris = Vec::with_capacity(2000);
    // Grade 20x25 = 500 quadrados * 2 tris = 1000 tris por camada, 2 camadas = 2000 tris
    for i in 0..20 {
        for j in 0..25 {
            let x0 = i as f64 * 2.0;
            let y0 = j as f64 * 2.0;
            tris.extend(quadrado_tris(x0, y0, x0 + 2.0, y0 + 2.0, |x, y| {
                100.0 + 0.1 * x - 0.05 * y
            }));
            tris.extend(quadrado_tris(
                x0 + 0.3,
                y0 + 0.3,
                x0 + 2.3,
                y0 + 2.3,
                |x, y| 102.0 - 0.05 * x + 0.1 * y,
            ));
        }
    }
    assert_eq!(tris.len(), 2000);

    let inicio = Instant::now();
    let (tin, _av) = envoltoria_inferior(origem_zero(), &tris).unwrap();
    let dur = inicio.elapsed();
    eprintln!(
        "E9 2000 triângulos: {:.3} s ({} tris finais)",
        dur.as_secs_f64(),
        tin.numero_de_triangulos()
    );
    if !cfg!(debug_assertions) {
        assert!(
            dur.as_secs_f64() <= 5.0,
            "E9 demorou {:.3} s (> 5 s)",
            dur.as_secs_f64()
        );
    }
    sem_sobreposicao(&tin);
}

#[test]
fn e10_malha_conforme_sem_juncoes_ou_vertices_no_interior() {
    let mut tris = Vec::new();
    tris.extend(quadrado_tris(0.0, 0.0, 20.0, 20.0, |_, _| 20.0));
    tris.extend(quadrado_tris(5.0, 5.0, 15.0, 15.0, |_, _| 10.0));

    let (tin, av) = envoltoria_inferior(origem_zero(), &tris).unwrap();
    assert_eq!(av.juncoes_restantes, 0);
    sem_sobreposicao(&tin);

    let malha: Vec<[Ponto3; 3]> = tin.triangulos().collect();
    let chave = |p: Ponto2| -> (i64, i64) {
        (
            (p.x / tol::SOLDA_PLANTA).round() as i64,
            (p.y / tol::SOLDA_PLANTA).round() as i64,
        )
    };
    let mut vertices: Vec<Ponto2> = Vec::new();
    let mut vistos: HashSet<(i64, i64)> = HashSet::new();
    let mut arestas: Vec<(Ponto2, Ponto2)> = Vec::new();
    for &[a, b, c] in &malha {
        for p in [a.xy(), b.xy(), c.xy()] {
            if vistos.insert(chave(p)) {
                vertices.push(p);
            }
        }
        arestas.push((a.xy(), b.xy()));
        arestas.push((b.xy(), c.xy()));
        arestas.push((c.xy(), a.xy()));
    }

    let mut vertices_no_interior = 0_usize;
    for (u, v) in &arestas {
        let e = *v - *u;
        let len = u.distancia(*v);
        if len <= tol::SOLDA_PLANTA {
            continue;
        }
        let eps = tol::SOLDA_PLANTA / len;
        for &p in &vertices {
            if chave(p) == chave(*u) || chave(p) == chave(*v) {
                continue;
            }
            let w = p - *u;
            let t = w.escalar(e) / (len * len);
            let dist = e.vetorial(w).abs() / len;
            if dist <= tol::SOLDA_PLANTA * 10.0 && t > eps && t < 1.0 - eps {
                vertices_no_interior += 1;
            }
        }
    }
    assert_eq!(vertices_no_interior, 0);
}

#[test]
fn e11_aresta_nula_75_125_45_graus() {
    let ang = 45.0_f64.to_radians();
    let (s, c) = ang.sin_cos();
    let rot = |x: f64, y: f64, z: f64| -> Ponto3 { Ponto3::novo(x * c - y * s, x * s + y * c, z) };
    // Dois retângulos girados a 45° compartilhando diagonal/vértice e cruzando cotas 75 e 125
    let tris = vec![
        [
            rot(0.0, 0.0, 75.0),
            rot(10.0, 0.0, 125.0),
            rot(10.0, 10.0, 75.0),
        ],
        [
            rot(0.0, 0.0, 75.0),
            rot(10.0, 10.0, 75.0),
            rot(0.0, 10.0, 125.0),
        ],
        [
            rot(0.0, 0.0, 125.0),
            rot(10.0, 0.0, 75.0),
            rot(10.0, 10.0, 125.0),
        ],
        [
            rot(0.0, 0.0, 125.0),
            rot(10.0, 10.0, 125.0),
            rot(0.0, 10.0, 75.0),
        ],
    ];

    let (tin, av) = envoltoria_inferior(origem_zero(), &tris).unwrap();
    sem_sobreposicao(&tin);
    assert_eq!(av.juncoes_restantes, 0);

    for ix in 1..10 {
        for iy in 1..10 {
            let p = rot(ix as f64, iy as f64, 0.0).xy();
            let esp = min_z_esperado(&tris, p).unwrap();
            let z = tin.cota(p).unwrap();
            assert!((z - esp).abs() <= tol::COMPRIMENTO);
        }
    }
}

#[test]
fn e12_entradas_ruins() {
    assert_eq!(
        envoltoria_inferior(origem_zero(), &[]).unwrap_err(),
        ErroCivil::Degenerada(Degeneracao::SuperficieVazia)
    );

    let degen = vec![tri((0.0, 0.0, 1.0), (5.0, 0.0, 2.0), (10.0, 0.0, 3.0))];
    assert_eq!(
        envoltoria_inferior(origem_zero(), &degen).unwrap_err(),
        ErroCivil::Degenerada(Degeneracao::SuperficieVazia)
    );

    let nan = vec![tri((0.0, 0.0, f64::NAN), (1.0, 0.0, 0.0), (0.0, 1.0, 0.0))];
    assert_eq!(
        envoltoria_inferior(origem_zero(), &nan).unwrap_err(),
        ErroCivil::EntradaInvalida(Invalida::NaoFinito(Grandeza::Comprimento))
    );

    let inf = vec![tri(
        (f64::INFINITY, 0.0, 0.0),
        (1.0, 0.0, 0.0),
        (0.0, 1.0, 0.0),
    )];
    assert_eq!(
        envoltoria_inferior(origem_zero(), &inf).unwrap_err(),
        ErroCivil::EntradaInvalida(Invalida::NaoFinito(Grandeza::Comprimento))
    );

    let orig_longe = Origem::nova(Ponto2::novo(-f64::MAX / 2.0, 0.0)).unwrap();
    let estouro = vec![tri(
        (f64::MAX / 1.5, 0.0, 0.0),
        (f64::MAX / 1.5 + 1.0, 0.0, 0.0),
        (f64::MAX / 1.5, 1.0, 0.0),
    )];
    assert_eq!(
        envoltoria_inferior(orig_longe, &estouro).unwrap_err(),
        ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(Grandeza::Comprimento))
    );
}

/// Pares de triângulos (em planta) cuja interseção tem área maior que `1e-12` m² (recorte
/// convexo de Sutherland-Hodgman; o auxiliar é o mesmo do teste de `civil_secao`).
/// Conformidade (como o verificador de `malha.rs`): pontos de mesma planta com a mesma cota;
/// triângulo com área2 acima de `tol::FORMA_TRIANGULO` vezes o maior lado²; aresta dirigida única;
/// nenhuma aresta sem par com ponto da malha a até `tol::SOLDA_PLANTA` do seu interior.
fn conforme(tin: &civil_superficie::Tin) -> Result<(), String> {
    type Bits = (u64, u64);
    let bits = |p: Ponto2| (p.x.to_bits(), p.y.to_bits());
    let mut cota_de: std::collections::HashMap<Bits, u64> = Default::default();
    let mut dirigidas: HashSet<(Bits, Bits)> = HashSet::new();
    let mut arestas: Vec<(Ponto2, Ponto2)> = Vec::new();
    let mut pontos: Vec<Ponto2> = Vec::new();
    for t in tin.triangulos() {
        let [a, b, c] = t;
        let (pa, pb, pc) = (a.xy(), b.xy(), c.xy());
        let dobro = (pb.x - pa.x) * (pc.y - pa.y) - (pb.y - pa.y) * (pc.x - pa.x);
        let d2 = |p: Ponto2, q: Ponto2| (q.x - p.x).powi(2) + (q.y - p.y).powi(2);
        let maior2 = d2(pa, pb).max(d2(pb, pc)).max(d2(pc, pa));
        if dobro.is_nan() || dobro <= tol::FORMA_TRIANGULO * maior2 {
            return Err(format!("triângulo degenerado ou horário: {t:?}"));
        }
        for p in t {
            match cota_de.get(&bits(p.xy())) {
                Some(&z) if z != p.z.to_bits() => {
                    return Err(format!("mesma planta, cotas diferentes: {p:?}"));
                }
                Some(_) => {}
                None => {
                    cota_de.insert(bits(p.xy()), p.z.to_bits());
                    pontos.push(p.xy());
                }
            }
        }
        for (u, v) in [(pa, pb), (pb, pc), (pc, pa)] {
            if !dirigidas.insert((bits(u), bits(v))) {
                return Err(format!("aresta dirigida repetida: {u:?} -> {v:?}"));
            }
            arestas.push((u, v));
        }
    }
    for &(u, v) in &arestas {
        if dirigidas.contains(&(bits(v), bits(u))) {
            continue;
        }
        let (ex, ey) = (v.x - u.x, v.y - u.y);
        let l2 = ex * ex + ey * ey;
        for &p in &pontos {
            if bits(p) == bits(u) || bits(p) == bits(v) {
                continue;
            }
            let s = ((p.x - u.x) * ex + (p.y - u.y) * ey) / l2;
            if s <= 0.0 || s >= 1.0 {
                continue;
            }
            let (px, py) = (u.x + s * ex - p.x, u.y + s * ey - p.y);
            if (px * px + py * py).sqrt() <= tol::SOLDA_PLANTA {
                return Err(format!(
                    "aresta sem par com ponto no interior: {u:?} -> {v:?}"
                ));
            }
        }
    }
    Ok(())
}

fn pares_sobrepostos_em_planta(tin: &civil_superficie::Tin) -> usize {
    type Pt = (f64, f64);
    fn cruz(o: Pt, a: Pt, b: Pt) -> f64 {
        (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
    }
    fn area(poli: &[Pt]) -> f64 {
        let dobro: f64 = poli
            .iter()
            .zip(poli.iter().cycle().skip(1).take(poli.len()))
            .map(|(a, b)| a.0 * b.1 - b.0 * a.1)
            .sum();
        0.5 * dobro
    }
    fn recorta(sujeito: &[Pt], clip: &[Pt]) -> Vec<Pt> {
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
    fn ccw(t: [Pt; 3]) -> [Pt; 3] {
        if cruz(t[0], t[1], t[2]) < 0.0 {
            [t[0], t[2], t[1]]
        } else {
            t
        }
    }
    let tris: Vec<[Pt; 3]> = tin
        .triangulos()
        .map(|[a, b, c]| {
            let (a, b, c) = (a.xy(), b.xy(), c.xy());
            [(a.x, a.y), (b.x, b.y), (c.x, c.y)]
        })
        .collect();
    let mut n = 0;
    for (i, a) in tris.iter().enumerate() {
        for b in &tris[i + 1..] {
            let recorte = recorta(&ccw(*a), &ccw(*b));
            if recorte.len() >= 3 && area(&recorte).abs() > 1e-12 {
                n += 1;
            }
        }
    }
    n
}

#[test]
fn e17_cunha_plana_de_2_5e_menos_11_m2_nao_sobrepoe() {
    // `t` (z = 10) entra em `u` (z = 0) por uma ponta de área ~2,5e-11 m²: a área do recorte
    // fica entre `tol::AREA_INTERSECAO` e `tol::AREA`, e o par tem de ser resolvido.
    let t = tri((0.0, 0.0, 10.0), (10.0, 0.0, 10.0), (0.0, 10.0, 10.0));
    let u = tri((5.0, 4.99999, 0.0), (15.0, 15.0, 0.0), (5.0, 15.0, 0.0));
    let (tin, av) = envoltoria_inferior(origem_zero(), &[t, u]).unwrap();
    assert_eq!(pares_sobrepostos_em_planta(&tin), 0);
    conforme(&tin).unwrap();
    // O degrau da regra (passo e) corta a aresta de `t` que chegou antes: dois pontos mudam de cota.
    assert_eq!(av.degraus, 2);
    // Dentro da cunha vence `u` (cota 0).
    let na_cunha = tin.cota(Ponto2::novo(5.000_001_7, 4.999_995)).unwrap();
    assert!(
        (na_cunha - 0.0).abs() <= tol::COMPRIMENTO,
        "cunha: {na_cunha}"
    );
    // Longe da cunha a parede de `u` não tem largura numa TIN: a rampa vai para o lado de `t` (a
    // aresta de `t` que chegou antes sai pela regra do degrau, malha.rs passo e). Em (1; 1) cai na
    // aresta (0; 0; 10)-(5; 5; 0), então a cota é 8, não 10.
    let longe = tin.cota(Ponto2::novo(1.0, 1.0)).unwrap();
    assert!((7.9..=8.1).contains(&longe), "longe: {longe}");
}

#[test]
fn e18_cunha_de_planos_cruzados_3e_menos_12_m2_nao_sobrepoe() {
    // `u` (z = 10 + 1e4 · (y - 4,9999925)) cruza o plano de `t` (z = 10) dentro da cunha: o
    // recorte com planos cruzados tem área ~3,1e-12 m², entre `tol::AREA_INTERSECAO` e `tol::AREA`.
    let t = tri((0.0, 0.0, 10.0), (10.0, 0.0, 10.0), (0.0, 10.0, 10.0));
    let z_u = |y: f64| 10.0 + 1.0e4 * (y - 4.999_992_5);
    let u = tri(
        (5.0, 4.99999, z_u(4.99999)),
        (15.0, 15.0, z_u(15.0)),
        (5.0, 15.0, z_u(15.0)),
    );
    let (tin, _) = envoltoria_inferior(origem_zero(), &[t, u]).unwrap();
    assert_eq!(pares_sobrepostos_em_planta(&tin), 0);
}

#[test]
fn triangulo_de_entrada_entre_os_limiares_sai_da_malha() {
    // Triângulo de 5e-7 m² (entre `tol::AREA_INTERSECAO` e `tol::AREA`), dentro do quadrado de
    // z = 1, com z = 0. O filtro de entrada (`tol::AREA`) tem de descartá-lo: se ele entrasse,
    // a malha teria mais triângulos e a cota do centro dele seria 0, não 1.
    let quadrado = quadrado_tris(0.0, 0.0, 10.0, 10.0, |_, _| 1.0);
    let pequeno = tri((2.0, 2.0, 0.0), (2.001, 2.0, 0.0), (2.0, 2.001, 0.0));
    let mut entrada = quadrado.to_vec();
    entrada.push(pequeno);
    let (tin, _) = envoltoria_inferior(origem_zero(), &entrada).unwrap();
    assert_eq!(tin.triangulos().count(), 2);
    let cota = tin.cota(Ponto2::novo(2.0003, 2.0003)).unwrap();
    assert!((cota - 1.0).abs() <= tol::COMPRIMENTO, "cota = {cota}");
    // Sozinho, o pequeno não deixa superfície nenhuma.
    assert_eq!(
        envoltoria_inferior(origem_zero(), &[pequeno]).unwrap_err(),
        ErroCivil::Degenerada(Degeneracao::SuperficieVazia)
    );
}

/// M1 de `malha.rs`: quadrado [0,2]², z = x, com junção em T (o ponto (1; 1) no meio da aresta
/// (1,0)-(1,2) da metade esquerda).
fn junção_em_t(dx: f64, dy: f64) -> Vec<[Ponto3; 3]> {
    let p = |x: f64, y: f64| Ponto3::novo(x + dx, y + dy, x);
    vec![
        [p(0.0, 0.0), p(1.0, 0.0), p(1.0, 2.0)],
        [p(0.0, 0.0), p(1.0, 2.0), p(0.0, 2.0)],
        [p(1.0, 0.0), p(2.0, 0.0), p(1.0, 1.0)],
        [p(2.0, 0.0), p(2.0, 2.0), p(1.0, 1.0)],
        [p(2.0, 2.0), p(1.0, 2.0), p(1.0, 1.0)],
    ]
}

fn area_da_tin(tin: &civil_superficie::Tin) -> f64 {
    tin.triangulos()
        .map(|[a, b, c]| 0.5 * (b.xy() - a.xy()).vetorial(c.xy() - a.xy()).abs())
        .sum()
}

#[test]
fn e19_junção_em_t_e_utm_pela_envoltoria() {
    // E19 (briefing v2): M1 e M7 pela envoltória. M7 é o M1 deslocado de (500 000; 7 400 000),
    // com origem zero e com origem no canto. Cada caso: `conforme`, área 4 e cota igual ao x local.
    let utm = (500_000.0, 7_400_000.0);
    let canto = Origem::nova(Ponto2::novo(utm.0, utm.1)).unwrap();
    let casos = [
        ("M1", origem_zero(), (0.0, 0.0), 1e-12),
        ("M7 origem zero", origem_zero(), utm, 1e-6),
        ("M7 origem no canto", canto, utm, 1e-6),
    ];
    for (nome, origem, (ox, oy), tolerancia) in casos {
        let tris = junção_em_t(ox, oy);
        let (tin, av) = envoltoria_inferior(origem, &tris).unwrap();
        conforme(&tin).unwrap_or_else(|e| panic!("{nome} não é conforme: {e}"));
        assert_eq!(av.juncoes_restantes, 0, "{nome}");
        assert_eq!(tin.numero_de_triangulos(), 6, "{nome}");
        assert!(
            (area_da_tin(&tin) - 4.0).abs() <= tolerancia,
            "{nome}: área"
        );
        for (x, y) in [(0.3, 1.1), (1.0, 1.0), (1.5, 0.4)] {
            let p_local = origem.para_local2(Ponto2::novo(x + ox, y + oy));
            let z = tin.cota(p_local).unwrap();
            assert!(
                (z - x).abs() <= tolerancia,
                "{nome}: cota em ({x}; {y}) = {z}"
            );
        }
    }
}

/// M6 de `malha.rs` pela envoltória: dois triângulos coplanares (z = x + y) que se cruzam. A
/// envoltória corta o triângulo de cima (`triangulos_cortados = 1`) e depois conforma; o total de
/// `juncoes_resolvidas` medido é 2.
/// este caso não tem cruzamento de arestas, então o 2 são só partições; o X7 da envoltória é o E21.
#[test]
fn e20_juncoes_resolvidas_da_envoltoria_no_cruzamento_de_m6() {
    let z = |x: f64, y: f64| x + y;
    let p = |x: f64, y: f64| Ponto3::novo(x, y, z(x, y));
    let tris = [
        [p(0.0, 0.0), p(4.0, 0.0), p(0.0, 4.0)],
        [p(1.0, -1.0), p(3.0, 1.0), p(1.0, 3.0)],
    ];
    let (tin, av) = envoltoria_inferior(origem_zero(), &tris).unwrap();
    conforme(&tin).unwrap();
    assert_eq!(av.juncoes_resolvidas, 2, "{av:?}");
}

/// Lê uma sopa de `tests/dados` (uma `TRI [(x, y, z), (x, y, z), (x, y, z)]` por linha; o resto é ignorado).
fn sopa_do_arquivo(texto: &str) -> Vec<[Ponto3; 3]> {
    texto
        .lines()
        .filter(|l| l.starts_with("TRI"))
        .map(|l| {
            let limpo = l.replace(['T', 'R', 'I', '[', ']', '(', ')'], "");
            let v: Vec<f64> = limpo
                .split(',')
                .map(|s| s.trim().parse::<f64>().unwrap())
                .collect();
            [
                Ponto3::novo(v[0], v[1], v[2]),
                Ponto3::novo(v[3], v[4], v[5]),
                Ponto3::novo(v[6], v[7], v[8]),
            ]
        })
        .collect()
}

/// E21 (achado 1b da revisão Opus 3, o X7 da envoltória): a sopa `sopa_r1_degrau_rodada2.txt` pela
/// envoltória tem partições e cruzamentos; `juncoes_resolvidas` medido é 66. Um contador que deixe de
/// somar os cruzamentos dá 64 (medido pelo revisor).
#[test]
fn e21_juncoes_resolvidas_da_envoltoria_com_cruzamentos_da_sopa_r1() {
    let tris = sopa_do_arquivo(include_str!("dados/sopa_r1_degrau_rodada2.txt"));
    let (tin, av) = envoltoria_inferior(origem_zero(), &tris).unwrap();
    conforme(&tin).unwrap();
    assert_eq!(av.juncoes_resolvidas, 66, "{av:?}");
}

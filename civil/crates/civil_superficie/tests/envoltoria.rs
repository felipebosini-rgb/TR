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
    let (tin, _) = envoltoria_inferior(origem_zero(), &[t, u]).unwrap();
    assert_eq!(pares_sobrepostos_em_planta(&tin), 0);
    // Dentro da cunha vence `u` (cota 0); longe dela, `t` (cota 10).
    let na_cunha = tin.cota(Ponto2::novo(5.000_001_7, 4.999_995)).unwrap();
    assert!(
        (na_cunha - 0.0).abs() <= tol::COMPRIMENTO,
        "cunha: {na_cunha}"
    );
    let longe = tin.cota(Ponto2::novo(1.0, 1.0)).unwrap();
    assert!((longe - 10.0).abs() <= tol::COMPRIMENTO, "longe: {longe}");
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

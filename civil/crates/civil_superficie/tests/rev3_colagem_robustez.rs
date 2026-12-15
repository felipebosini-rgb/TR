//! Revisão 3 (Opus): robustez da colagem com escavação de verdade, girada e em UTM.
//! Colar como arquivo novo em `civil/crates/civil_superficie/tests/rev3_colagem_robustez.rs`.
//!
//! A escavação do corredor tem os pontos de topo (onde o talude encontra o terreno) EM CIMA das
//! arestas do terreno: é ali que o arredondamento cria pares de pontos quase iguais, faces de
//! índice repetido e junções em T. Os casos imitam isso: terreno em grade de 5 m com diagonal,
//! escavação em faixa com os pontos de topo nas linhas da grade, tudo girado e em coordenadas UTM.
//! Para cada caso o terreno final tem de ser uma malha conforme: nenhuma junção em T, nenhuma
//! aresta orientada repetida, contorno EXTERNO igual ao do terreno (400 m), área igual (furos só
//! dos pedaços descartados, abaixo de `tol::AREA` cada) e sem sobreposição (o `integrar` aceita).
//!
//! Código atual (rodada 11 da D): falha nos 100 casos (em todos a `Tin` descarta faces
//! degeneradas depois das junções; em 94 sobram fendas de 10 a 52 m e de 1 a 9 junções, e o
//! `juncoes_restantes` às vezes diz 0). Com a correção 1 da revisão 3 (filtro de faces degeneradas
//! antes das junções e `tol::SOLDA_PLANTA = 1e-7`): passa nos 100 casos. O G12 novo passa nos dois.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::collections::HashSet;

use civil_base::{Origem, Ponto2, Ponto3, tol};
use civil_superficie::{Superficie, Tin, colar, integrar};

/// Gerador congruencial (sem dependência): números em [0, 1).
struct Lcg(u64);
impl Lcg {
    fn proximo(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

const E0: f64 = 500_000.0;
const N0: f64 = 7_000_000.0;

/// Gira `(x, y)` de `ang` em torno da origem local e soma o deslocamento UTM.
fn utm(x: f64, y: f64, ang: f64) -> (f64, f64) {
    let (s, c) = ang.sin_cos();
    (E0 + c * x - s * y, N0 + s * x + c * y)
}

/// Inverso de `utm` (para achar o contorno do terreno).
fn local(e: f64, n: f64, ang: f64) -> (f64, f64) {
    let (s, c) = ang.sin_cos();
    let (dx, dy) = (e - E0, n - N0);
    (c * dx + s * dy, -s * dx + c * dy)
}

/// Terreno: grade de `n × n` células de 5 m com diagonal, cota z = 100 + 0,05 x + 0,02 y.
fn terreno(n: usize, ang: f64, o: Origem) -> Tin {
    let mut pontos = Vec::new();
    for j in 0..=n {
        for i in 0..=n {
            let (x, y) = (5.0 * i as f64, 5.0 * j as f64);
            let (e, nn) = utm(x, y, ang);
            pontos.push(Ponto3::novo(e, nn, 100.0 + 0.05 * x + 0.02 * y));
        }
    }
    let id = |i: usize, j: usize| (j * (n + 1) + i) as u32;
    let mut faces = Vec::new();
    for j in 0..n {
        for i in 0..n {
            faces.push([id(i, j), id(i + 1, j), id(i + 1, j + 1)]);
            faces.push([id(i, j), id(i + 1, j + 1), id(i, j + 1)]);
        }
    }
    Tin::de_triangulos(o, &pontos, &faces).unwrap().0
}

/// Escavação em faixa de x = 5·i0 a x = 5·i1: em cada linha da grade x = 5i, topo esquerdo e
/// direito em y sorteado (em cima da aresta vertical do terreno) e dois pontos de fundo.
fn escavacao(i0: usize, i1: usize, ang: f64, o: Origem, r: &mut Lcg) -> Tin {
    let mut pontos = Vec::new();
    for i in i0..=i1 {
        let x = 5.0 * i as f64;
        let yc = 50.0 + 6.0 * (r.proximo() - 0.5);
        let topo_d = yc - 8.0 - 3.0 * r.proximo();
        let fundo_d = yc - 2.0;
        let fundo_e = yc + 2.0;
        let topo_e = yc + 8.0 + 3.0 * r.proximo();
        let zt = |y: f64| 100.0 + 0.05 * x + 0.02 * y;
        for (y, z) in [
            (topo_d, zt(topo_d)),
            (fundo_d, 95.0),
            (fundo_e, 95.0),
            (topo_e, zt(topo_e)),
        ] {
            let (e, n) = utm(x, y, ang);
            pontos.push(Ponto3::novo(e, n, z));
        }
    }
    let mut faces = Vec::new();
    for k in 0..(i1 - i0) as u32 {
        for m in 0..3u32 {
            let (a, b) = (4 * k + m, 4 * k + m + 1);
            let (c, d) = (4 * (k + 1) + m, 4 * (k + 1) + m + 1);
            faces.push([a, c, d]);
            faces.push([a, d, b]);
        }
    }
    Tin::de_triangulos(o, &pontos, &faces).unwrap().0
}

fn chave(p: Ponto2) -> (u64, u64) {
    (p.x.to_bits(), p.y.to_bits())
}

/// Medidas da malha colada (coordenadas globais).
struct Medida {
    /// Pares (aresta sem par, vértice no interior dela a até 1e-7 m).
    juncoes: usize,
    /// Arestas orientadas que aparecem mais de uma vez.
    repetidas: usize,
    /// Soma das arestas sem par sobre o contorno do terreno (o quadrado de 100 m).
    contorno_externo: f64,
    /// Soma das arestas sem par fora do contorno (furos).
    contorno_de_furos: f64,
    /// Área em planta.
    area: f64,
}

fn medir(t: &Tin, ang: f64) -> Medida {
    let o = t.origem();
    let tri: Vec<[Ponto2; 3]> = t
        .triangulos()
        .map(|v| v.map(|p| o.para_global2(p.xy())))
        .collect();
    let arestas: Vec<(Ponto2, Ponto2)> = tri
        .iter()
        .flat_map(|&[a, b, c]| [(a, b), (b, c), (c, a)])
        .collect();
    let mut vistas = HashSet::new();
    let mut repetidas = 0;
    for &(a, b) in &arestas {
        if !vistas.insert((chave(a), chave(b))) {
            repetidas += 1;
        }
    }
    let sem_par: Vec<(Ponto2, Ponto2)> = arestas
        .iter()
        .copied()
        .filter(|(a, b)| !vistas.contains(&(chave(*b), chave(*a))))
        .collect();
    let vertices: HashSet<(u64, u64)> = tri.iter().flatten().map(|p| chave(*p)).collect();
    let vertices: Vec<Ponto2> = vertices
        .into_iter()
        .map(|(x, y)| Ponto2::novo(f64::from_bits(x), f64::from_bits(y)))
        .collect();
    let mut juncoes = 0;
    for &(a, b) in &sem_par {
        let (ex, ey) = (b.x - a.x, b.y - a.y);
        let l2 = ex * ex + ey * ey;
        for &v in &vertices {
            if chave(v) == chave(a) || chave(v) == chave(b) {
                continue;
            }
            let s = ((v.x - a.x) * ex + (v.y - a.y) * ey) / l2;
            if s <= 1e-9 || s >= 1.0 - 1e-9 {
                continue;
            }
            let d = ((v.x - a.x) * ey - (v.y - a.y) * ex).abs() / l2.sqrt();
            if d <= 1e-7 {
                juncoes += 1;
            }
        }
    }
    let no_contorno = |p: Ponto2| {
        let (x, y) = local(p.x, p.y, ang);
        x.abs() <= 1e-6 || (x - 100.0).abs() <= 1e-6 || y.abs() <= 1e-6 || (y - 100.0).abs() <= 1e-6
    };
    let (mut contorno_externo, mut contorno_de_furos) = (0.0, 0.0);
    for &(a, b) in &sem_par {
        let meio = Ponto2::novo(0.5 * (a.x + b.x), 0.5 * (a.y + b.y));
        if no_contorno(a) && no_contorno(b) && no_contorno(meio) {
            contorno_externo += a.distancia(b);
        } else {
            contorno_de_furos += a.distancia(b);
        }
    }
    let area = tri
        .iter()
        .map(|[a, b, c]| 0.5 * ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs())
        .sum();
    Medida {
        juncoes,
        repetidas,
        contorno_externo,
        contorno_de_furos,
        area,
    }
}

#[test]
fn rev3_escavacao_com_topo_nas_arestas_do_terreno_da_malha_conforme() {
    let mut r = Lcg(20261209);
    let mut falhas = Vec::new();
    let casos = 100;
    // `triangulos_degenerados` somado nos casos: antes 0 (o teste da base exigia `AvisosTin::default()`);
    // depois, faces de sopa descartadas por forma (`tol::FORMA_TRIANGULO`), medidas: 1442 em 100 casos
    // (mínimo 9, máximo 24 por caso). A área perdida já está coberta pela conta de área abaixo.
    let mut degenerados = 0;
    for caso in 0..casos {
        let ang = r.proximo() * std::f64::consts::TAU;
        // origem local longe dos pontos, como no `exportar` (a do terreno é o 1º ponto dele)
        let o = Origem::nova(Ponto2::novo(E0, N0)).unwrap();
        let base = terreno(20, ang, o);
        let sobre = escavacao(3, 16, ang, o, &mut r);
        let (colada, av) = colar(&base, &sobre).unwrap();
        let m = medir(&colada, ang);
        let sem_sobreposicao = integrar(&base, None, &colada).is_ok();
        degenerados += av.tin.triangulos_degenerados;
        let ok = av.juncoes_restantes == 0
            && m.juncoes == 0
            && m.repetidas == 0
            && (m.contorno_externo - 400.0).abs() <= 1e-6
            // furos só dos pedaços descartados (cada um com área até tol::AREA)
            && m.area <= 10_000.0 + 1e-6
            && 10_000.0 - m.area <= tol::AREA * (av.pedacos_descartados as f64 + 1.0)
            && sem_sobreposicao
            // nenhuma face chega invertida ou com índice inexistente à `Tin`. As degeneradas
            // (`triangulos_degenerados`) são contadas à parte, abaixo: a malha refeita as descarta
            // por forma (`tol::FORMA_TRIANGULO`) antes da `Tin`.
            && av.tin.faces_reorientadas == 0
            && av.tin.faces_com_indice_inexistente == 0;
        if !ok {
            falhas.push(format!(
                "caso {caso} (ângulo {ang:.6}): restantes {} junções {} repetidas {} contorno \
                 externo {:.9} furos {:.3e} área {:.9} integrar {sem_sobreposicao} {av:?}",
                av.juncoes_restantes,
                m.juncoes,
                m.repetidas,
                m.contorno_externo,
                m.contorno_de_furos,
                m.area
            ));
        }
    }
    assert!(
        falhas.is_empty(),
        "{} de {casos}:\n{}",
        falhas.len(),
        falhas.join("\n")
    );
    assert_eq!(
        degenerados, 1442,
        "triangulos_degenerados somados (antes 0)"
    );
}

#[test]
fn rev3_g12_faixa_minuscula_acima_da_solda() {
    // Substitui o G12 se `tol::SOLDA_PLANTA` passar a 1e-7 (correção 2 da revisão 3): a faixa de
    // sobreposição tem de ficar ACIMA da solda (2e-7 m) e com área abaixo de tol::AREA
    // (2e-7 × 4 m = 8e-7 m²). Área da sobre: 4 × (30 + 2e-7) / 2 = 60 + 4e-7;
    // união = 10000 + 60 + 4e-7 − 8e-7.
    let o = Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap();
    let base = Tin::de_triangulos(
        o,
        &[
            Ponto3::novo(0.0, 0.0, 100.0),
            Ponto3::novo(100.0, 0.0, 100.0),
            Ponto3::novo(100.0, 100.0, 100.0),
            Ponto3::novo(0.0, 100.0, 100.0),
        ],
        &[[0, 1, 2], [0, 2, 3]],
    )
    .unwrap()
    .0;
    let x = 100.0 - 2e-7;
    let pontos = [
        Ponto3::novo(x, 48.0, 50.0),
        Ponto3::novo(130.0, 50.0, 50.0),
        Ponto3::novo(x, 52.0, 50.0),
    ];
    let sobre = Tin::de_triangulos(o, &pontos, &[[0, 1, 2]]).unwrap().0;
    let (colada, av) = colar(&base, &sobre).unwrap();
    assert_eq!(av.triangulos_cortados, 1);
    let area: f64 = colada
        .triangulos()
        .map(|[a, b, c]| 0.5 * ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs())
        .sum();
    let uniao = 10_000.0 + 60.0 - 4e-7;
    assert!((area - uniao).abs() <= 1e-8, "{}", area - uniao);
    assert!(integrar(&base, None, &colada).is_ok());
}

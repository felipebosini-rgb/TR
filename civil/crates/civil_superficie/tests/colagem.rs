//! Colagem de superfície sobre superfície (`colar`): recorte, ajuste na borda, origem, sobreposição e
//! triângulo que só encosta na base. Os números esperados estão no comentário de cada teste.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::collections::HashSet;

use civil_base::{ErroCivil, Origem, Ponto2, Ponto3, tol};
use civil_superficie::{AvisosTin, Superficie, Tin, colar, integrar};

fn origem(x: f64, y: f64) -> Origem {
    Origem::nova(Ponto2::novo(x, y)).unwrap()
}

/// Quadrado de lado `lado` com canto em (`x0`, `y0`) e cota `z` (dois triângulos), com os
/// pontos em coordenada global e a origem `o`.
fn quadrado(x0: f64, y0: f64, lado: f64, z: f64, o: Origem) -> Tin {
    let pontos = [
        Ponto3::novo(x0, y0, z),
        Ponto3::novo(x0 + lado, y0, z),
        Ponto3::novo(x0 + lado, y0 + lado, z),
        Ponto3::novo(x0, y0 + lado, z),
    ];
    Tin::de_triangulos(o, &pontos, &[[0, 1, 2], [0, 2, 3]])
        .unwrap()
        .0
}

/// Área em planta de todos os triângulos da superfície.
fn area(t: &Tin) -> f64 {
    t.triangulos()
        .map(|[a, b, c]| 0.5 * ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs())
        .sum()
}

/// Cota local da superfície no ponto `(x, y)` (que tem de estar dentro dela).
fn cota_local(t: &Tin, x: f64, y: f64) -> f64 {
    t.cota(Ponto2::novo(x, y))
        .expect("ponto dentro da superfície")
}

#[test]
fn g1_recorte_no_meio_da_base() {
    // base: quadrado 100 m em cota 100; sobre: quadrado 20 m em (40, 40) em cota 90.
    // Área: 10000 da base − 400 coberto pela sobre + 400 da sobre = 10000. Dentro do quadrado
    // da sobre (e na borda) a cota é 90; os vértices da base, 100. Os pontos entre eles caem em
    // pedaços recortados (rampa da borda), sem valor fixo.
    let o = origem(0.0, 0.0);
    let base = quadrado(0.0, 0.0, 100.0, 100.0, o);
    let sobre = quadrado(40.0, 40.0, 20.0, 90.0, o);
    let (colada, av) = colar(&base, &sobre).unwrap();
    assert!((area(&colada) - 10000.0).abs() <= 1e-6);
    assert!((cota_local(&colada, 50.0, 50.0) - 90.0).abs() <= 1e-9);
    assert!((cota_local(&colada, 0.0, 0.0) - 100.0).abs() <= 1e-9);
    assert!((cota_local(&colada, 100.0, 100.0) - 100.0).abs() <= 1e-9);
    assert!((cota_local(&colada, 41.0, 59.0) - 90.0).abs() <= 1e-9);
    assert_eq!(av.triangulos_cortados, 2);
    assert_eq!(av.pontos_ajustados_na_borda, 4);
    // corte: (100 − 90) m × 400 m² = 4000 m³; a escavação ocupa 10000 m² em planta. A escavação
    // (sobre) contra a base dá esses 4000 m³ exatos.
    let v_escavacao = integrar(&base, None, &sobre).unwrap();
    assert!((v_escavacao.corte_total - 4000.0).abs() <= 1e-6);
    // O terreno final contra a base depende da rampa da borda: os pedaços da base em volta
    // descem de 100 (cantos) a 90 (borda). Conta pelas 12 faces: 400 m² × 10 = 4000 dentro;
    // no anel, 6000 m² de faces com 1 vértice na borda × 10/3 = 20000 e 1600 m² de faces com 2
    // vértices na borda × 20/3 = 32000/3; total 104000/3 (34666,666666667 m³). (Os 32000 da
    // Parte D, rodada 3, eram anteriores ao resolvedor de junções em T: sem os pontos (60, 40)
    // e (40, 60) inseridos nas arestas da base, faltavam 8000/3.) Não há aterro.
    let v = integrar(&base, None, &colada).unwrap();
    assert!(
        (v.corte_total - 104_000.0 / 3.0).abs() <= 1e-6,
        "{}",
        v.corte_total
    );
    assert!(v.aterro.abs() <= 1e-6);
    assert!((v.area_escavacao - 10000.0).abs() <= 1e-6);
    // G7: a colada não tem triângulos sobrepostos
    assert!(integrar(&colada, None, &colada).is_ok());
}

#[test]
fn g13_sem_dois_pontos_na_mesma_planta_com_cotas_diferentes() {
    // mesmo caso do G1: base em cota 100, sobre (40..60)² em cota 90. A borda leva a cota da
    // escavação, então nenhum par de vértices tem o mesmo (x, y) com cota diferente (o LandXML
    // recusa isso). Em (40, 50) e (60, 60), na borda da sobre, a cota é 90.
    let o = origem(0.0, 0.0);
    let base = quadrado(0.0, 0.0, 100.0, 100.0, o);
    let sobre = quadrado(40.0, 40.0, 20.0, 90.0, o);
    let (colada, _) = colar(&base, &sobre).unwrap();
    let vertices: Vec<Ponto3> = colada.triangulos().flatten().collect();
    for (i, a) in vertices.iter().enumerate() {
        for b in &vertices[i + 1..] {
            let mesma_planta = a.x.to_bits() == b.x.to_bits() && a.y.to_bits() == b.y.to_bits();
            let cota_diferente = a.z.to_bits() != b.z.to_bits();
            assert!(!(mesma_planta && cota_diferente), "{a:?} e {b:?}");
        }
    }
    assert!((cota_local(&colada, 40.0, 50.0) - 90.0).abs() <= 1e-9);
    assert!((cota_local(&colada, 60.0, 60.0) - 90.0).abs() <= 1e-9);
}

#[test]
fn g2_parte_da_escavacao_fora_da_base() {
    // sobre (90..110, 40..60) em cota 90: metade dela cai fora da base (x > 100).
    // Área: 10000 da base − 200 coberto pela sobre + 400 da sobre = 10200.
    let o = origem(0.0, 0.0);
    let base = quadrado(0.0, 0.0, 100.0, 100.0, o);
    let sobre = quadrado(90.0, 40.0, 20.0, 90.0, o);
    let (colada, av) = colar(&base, &sobre).unwrap();
    assert!((area(&colada) - 10200.0).abs() <= 1e-6);
    // só o triângulo de baixo da base toca a sobre; o de cima (y ≥ x) não
    assert_eq!(av.triangulos_cortados, 1);
    assert_eq!(av.pontos_ajustados_na_borda, 4);
    assert!((cota_local(&colada, 105.0, 50.0) - 90.0).abs() <= 1e-9);
    assert!((cota_local(&colada, 95.0, 50.0) - 90.0).abs() <= 1e-9);
    assert!((cota_local(&colada, 50.0, 50.0) - 100.0).abs() <= 1e-9);
    assert!(integrar(&colada, None, &colada).is_ok());
}

#[test]
fn g3_sem_degrau_quando_a_cota_e_a_mesma() {
    // sobre em cota 100, igual à base: nenhum vértice de borda tem degrau.
    let o = origem(0.0, 0.0);
    let base = quadrado(0.0, 0.0, 100.0, 100.0, o);
    let sobre = quadrado(40.0, 40.0, 20.0, 100.0, o);
    let (colada, av) = colar(&base, &sobre).unwrap();
    assert_eq!(av.pontos_ajustados_na_borda, 0);
    for (x, y) in [(10.0, 10.0), (50.0, 50.0), (40.0, 40.0), (60.0, 60.0)] {
        assert!(
            (cota_local(&colada, x, y) - 100.0).abs() <= 1e-9,
            "({x}, {y})"
        );
    }
}

#[test]
fn g4_origens_diferentes() {
    // base na origem (1000, 1000), sobre na origem (1040, 1040): a colada fica na origem da sobre.
    let base = quadrado(1000.0, 1000.0, 100.0, 100.0, origem(1000.0, 1000.0));
    let sobre = quadrado(1040.0, 1040.0, 20.0, 90.0, origem(1040.0, 1040.0));
    let (colada, _) = colar(&base, &sobre).unwrap();
    let op = colada.origem().ponto();
    assert_eq!(op.x.to_bits(), 1040.0_f64.to_bits());
    assert_eq!(op.y.to_bits(), 1040.0_f64.to_bits());
    // (10, 10) local = (1050, 1050) global: dentro da sobre
    assert!((cota_local(&colada, 10.0, 10.0) - 90.0).abs() <= 1e-9);
    // (−40, −40) local = (1000, 1000) global: vértice da base, cota da base (o ponto (−30, −30)
    // cai num pedaço recortado, rampa até a borda da sobre, sem valor fixo)
    assert!((cota_local(&colada, -40.0, -40.0) - 100.0).abs() <= 1e-9);
}

#[test]
fn g5_sobreposicao_na_sobre_e_erro() {
    // o mesmo triângulo duas vezes: a sobre tem áreas que se sobrepõem
    let o = origem(0.0, 0.0);
    let base = quadrado(0.0, 0.0, 100.0, 100.0, o);
    let pontos = [
        Ponto3::novo(40.0, 40.0, 90.0),
        Ponto3::novo(60.0, 40.0, 90.0),
        Ponto3::novo(60.0, 60.0, 90.0),
    ];
    let sobre = Tin::de_triangulos(o, &pontos, &[[0, 1, 2], [0, 1, 2]])
        .unwrap()
        .0;
    assert!(matches!(
        colar(&base, &sobre),
        Err(ErroCivil::AreaInconsistente)
    ));
}

#[test]
fn g6_nada_em_comum() {
    // sobre longe da base: nenhum triângulo da base é cortado; área é a soma das duas.
    let o = origem(0.0, 0.0);
    let base = quadrado(0.0, 0.0, 100.0, 100.0, o);
    let sobre = quadrado(500.0, 500.0, 10.0, 0.0, o);
    let (colada, av) = colar(&base, &sobre).unwrap();
    assert_eq!(av.triangulos_cortados, 0);
    assert!((area(&colada) - 10100.0).abs() <= 1e-6);
}

#[test]
fn g8_so_encosta_na_base() {
    // triângulo da sobre (100,30)-(130,50)-(100,70), em cota 50, com um lado sobre a borda x = 100
    // da base: não há recorte, a área é 10000 + 600 = 10600. Os vértices (100,30) e (100,70) caem
    // na aresta de borda (100,0)-(100,100) do triângulo (0,0),(100,0),(100,100): a aresta é
    // dividida neles (junção em T resolvida), e esse triângulo vira 3. Conta: 3 (base, o da
    // borda dividido) + 1 (base, o outro) + 1 (sobre) = 5 triângulos (antes, sem a junção: 3).
    let o = origem(0.0, 0.0);
    let base = quadrado(0.0, 0.0, 100.0, 100.0, o);
    let pontos = [
        Ponto3::novo(100.0, 30.0, 50.0),
        Ponto3::novo(130.0, 50.0, 50.0),
        Ponto3::novo(100.0, 70.0, 50.0),
    ];
    let sobre = Tin::de_triangulos(o, &pontos, &[[0, 1, 2]]).unwrap().0;
    let (colada, av) = colar(&base, &sobre).unwrap();
    assert_eq!(av.triangulos_cortados, 0);
    assert_eq!(colada.numero_de_triangulos(), 5);
    assert!((area(&colada) - 10600.0).abs() <= 1e-6);
    assert_eq!(av.pontos_ajustados_na_borda, 0);
}

#[test]
fn g12_sobreposicao_minuscula_e_recortada() {
    // a sobre invade a base numa faixa de 2e-7 m × 4 m (8e-7 m², menos que tol::AREA): a faixa
    // tem de sair da base, senão o terreno final fica com área dobrada ali. A faixa fica acima
    // da solda (tol::SOLDA_PLANTA = 1e-7 m).
    // Área da sobre: 4 × (30 + 2e-7) / 2 = 60 + 4e-7; união = 10000 + 60 + 4e-7 − 8e-7.
    let o = origem(0.0, 0.0);
    let base = quadrado(0.0, 0.0, 100.0, 100.0, o);
    let x = 100.0 - 2e-7;
    let pontos = [
        Ponto3::novo(x, 48.0, 50.0),
        Ponto3::novo(130.0, 50.0, 50.0),
        Ponto3::novo(x, 52.0, 50.0),
    ];
    let sobre = Tin::de_triangulos(o, &pontos, &[[0, 1, 2]]).unwrap().0;
    let (colada, av) = colar(&base, &sobre).unwrap();
    assert_eq!(av.triangulos_cortados, 1);
    let uniao = 10_000.0 + 60.0 - 4e-7;
    assert!(
        (area(&colada) - uniao).abs() <= 1e-8,
        "{}",
        area(&colada) - uniao
    );
    assert!(integrar(&base, None, &colada).is_ok());
}

#[test]
fn g1b_recorte_limpo_sem_lasca_nem_face_ruim() {
    // os pedaços de G1 têm lados inteiros: nenhum descartado e nenhuma face nula ou invertida
    // chega à montagem da TIN
    let o = origem(0.0, 0.0);
    let base = quadrado(0.0, 0.0, 100.0, 100.0, o);
    let sobre = quadrado(40.0, 40.0, 20.0, 90.0, o);
    let (_, av) = colar(&base, &sobre).unwrap();
    assert_eq!(av.pedacos_descartados, 0);
    assert_eq!(av.tin, AvisosTin::default());
}

#[test]
fn g9_limiar_do_ajuste_e_cota_da_borda() {
    // sobre 5e-5 m acima da base (menos que tol::COMPRIMENTO): não há ajuste. Os vértices de
    // borda têm a cota da sobre (100,00005), como no Paste Surface; os pontos fora da sobre
    // caem em pedaços recortados, sem valor fixo: ficam entre as duas cotas.
    let o = origem(0.0, 0.0);
    let base = quadrado(0.0, 0.0, 100.0, 100.0, o);
    let sobre = quadrado(40.0, 40.0, 20.0, 100.00005, o);
    let (colada, av) = colar(&base, &sobre).unwrap();
    assert_eq!(av.pontos_ajustados_na_borda, 0);
    for (x, y) in [
        (40.0, 40.0),
        (60.0, 40.0),
        (60.0, 60.0),
        (40.0, 60.0),
        (50.0, 50.0),
    ] {
        assert!(
            (cota_local(&colada, x, y) - 100.00005).abs() <= 1e-9,
            "({x}, {y})"
        );
    }
    for (x, y) in [
        (39.5, 50.0),
        (50.0, 39.5),
        (60.5, 50.0),
        (50.0, 60.5),
        (39.9, 59.9),
    ] {
        let z = cota_local(&colada, x, y);
        assert!(
            (100.0 - 1e-9..=100.00005 + 1e-9).contains(&z),
            "({x}, {y}) {z}"
        );
    }
    // triângulo da base que a sobre não toca (y ≥ x, fora de (40..60, 10..30)): cota da base
    let sobre_baixa = quadrado(40.0, 10.0, 20.0, 100.00005, o);
    let (colada_baixa, _) = colar(&base, &sobre_baixa).unwrap();
    assert!((cota_local(&colada_baixa, 10.0, 90.0) - 100.0).abs() <= 1e-9);
    // 0,5 m abaixo (mais que tol::COMPRIMENTO, menos que 1 m): os 4 cantos são degrau
    let sobre = quadrado(40.0, 40.0, 20.0, 99.5, o);
    let (_, av) = colar(&base, &sobre).unwrap();
    assert_eq!(av.pontos_ajustados_na_borda, 4);
}

#[test]
fn g10_base_inclinada_fora_da_sobre_fica_no_plano() {
    // base no plano z = 100 + 0,1 x + 0,2 y; fora da sobre a colada repete o plano
    let o = origem(0.0, 0.0);
    let z = |x: f64, y: f64| 100.0 + 0.1 * x + 0.2 * y;
    let pontos = [
        Ponto3::novo(0.0, 0.0, z(0.0, 0.0)),
        Ponto3::novo(100.0, 0.0, z(100.0, 0.0)),
        Ponto3::novo(100.0, 100.0, z(100.0, 100.0)),
        Ponto3::novo(0.0, 100.0, z(0.0, 100.0)),
    ];
    let base = Tin::de_triangulos(o, &pontos, &[[0, 1, 2], [0, 2, 3]])
        .unwrap()
        .0;
    let sobre = quadrado(40.0, 40.0, 20.0, 90.0, o);
    let (colada, _) = colar(&base, &sobre).unwrap();
    // os vértices da base seguem o plano (a sobre não os cobre)
    for (x, y) in [(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)] {
        assert!(
            (cota_local(&colada, x, y) - z(x, y)).abs() <= 1e-9,
            "({x}, {y})"
        );
    }
    // pontos perto da sobre caem em pedaços recortados (os dois triângulos da base são cortados):
    // entre a cota da sobre (90) e o maior vértice da base (z(100, 100) = 130), sem valor fixo
    for (x, y) in [(39.5, 50.0), (50.0, 39.9), (60.1, 41.0), (45.0, 60.2)] {
        let zc = cota_local(&colada, x, y);
        assert!(
            (90.0 - 1e-9..=z(100.0, 100.0) + 1e-9).contains(&zc),
            "({x}, {y}) {zc}"
        );
    }
}

#[test]
fn g11_lasca_descartada_e_contada() {
    // a sobre começa 1e-9 m acima da borda de baixo da base: a faixa de 1e-9 m × ~100 m entre
    // as duas (≈ 1e-7 m², menos que tol::AREA) sai como pedaço descartado e não chega à TIN
    let o = origem(0.0, 0.0);
    let base = quadrado(0.0, 0.0, 100.0, 100.0, o);
    let sobre = quadrado(40.0, 1e-9, 20.0, 90.0, o);
    let (colada, av) = colar(&base, &sobre).unwrap();
    assert!(av.pedacos_descartados >= 1, "{av:?}");
    assert_eq!(av.tin, AvisosTin::default());
    let perda = 10000.0 - area(&colada);
    assert!((0.0..=1e-6).contains(&perda), "{perda}");
}

/// Chave de planta exata de um ponto (bits de x e y).
type Chave = (u64, u64);

fn chave(p: Ponto2) -> Chave {
    (p.x.to_bits(), p.y.to_bits())
}

/// Arestas orientadas `(a, b)` de todos os triângulos, em planta.
fn arestas_da_tin(t: &Tin) -> Vec<(Ponto2, Ponto2)> {
    t.triangulos()
        .flat_map(|[a, b, c]| [(a.xy(), b.xy()), (b.xy(), c.xy()), (c.xy(), a.xy())])
        .collect()
}

/// Quantos vértices da superfície caem no interior de uma aresta: a até `tol::COMPRIMENTO` do
/// segmento e longe das pontas (é a junção em T que o LandXML recusa).
fn vertices_no_interior(t: &Tin, arestas: &[(Ponto2, Ponto2)]) -> usize {
    let vertices: Vec<Ponto2> = t.triangulos().flatten().map(|p| p.xy()).collect();
    let mut n = 0;
    for &(a, b) in arestas {
        let (ex, ey) = (b.x - a.x, b.y - a.y);
        let comprimento2 = ex * ex + ey * ey;
        for &v in &vertices {
            if v.distancia(a) <= tol::COMPRIMENTO || v.distancia(b) <= tol::COMPRIMENTO {
                continue;
            }
            let s = (((v.x - a.x) * ex + (v.y - a.y) * ey) / comprimento2).clamp(0.0, 1.0);
            let q = Ponto2::novo(a.x + ex * s, a.y + ey * s);
            if v.distancia(q) <= tol::COMPRIMENTO {
                n += 1;
            }
        }
    }
    n
}

/// Confere a malha colada: nenhum vértice no interior de aresta; cada aresta orientada aparece
/// uma só vez; as arestas sem par (contorno externo) somam `perimetro`.
fn malha_conforme_com_contorno(colada: &Tin, perimetro: f64) {
    let arestas = arestas_da_tin(colada);
    assert_eq!(vertices_no_interior(colada, &arestas), 0, "junção em T");
    let mut vistas = HashSet::new();
    for &(a, b) in &arestas {
        assert!(
            vistas.insert((chave(a), chave(b))),
            "aresta repetida em {a:?}-{b:?}"
        );
    }
    let contorno: f64 = arestas
        .iter()
        .filter(|(a, b)| !vistas.contains(&(chave(*b), chave(*a))))
        .map(|(a, b)| a.distancia(*b))
        .sum();
    assert!(
        (contorno - perimetro).abs() <= 1e-6,
        "contorno {contorno} contra {perimetro}"
    );
}

#[test]
fn g14_g1_sem_juncao_em_t_e_contorno_do_perimetro_da_base() {
    // base quadrado 100 m (perímetro 400); sobre (40..60)² no meio: o contorno externo é o da base.
    let o = origem(0.0, 0.0);
    let base = quadrado(0.0, 0.0, 100.0, 100.0, o);
    let sobre = quadrado(40.0, 40.0, 20.0, 90.0, o);
    let (colada, av) = colar(&base, &sobre).unwrap();
    malha_conforme_com_contorno(&colada, 400.0);
    assert_eq!(av.juncoes_restantes, 0);
    assert_eq!(av.tin, AvisosTin::default());
    assert!((area(&colada) - 10000.0).abs() <= 1e-6);
}

#[test]
fn g14_g2_sem_juncao_em_t_e_contorno_da_uniao() {
    // sobre (90..110, 40..60) sai da base pela borda x = 100. O contorno da união é: 400 da base
    // − 20 (borda x = 100 entre y 40 e 60) + 10 + 20 + 10 da sobre fora da base = 420 m.
    let o = origem(0.0, 0.0);
    let base = quadrado(0.0, 0.0, 100.0, 100.0, o);
    let sobre = quadrado(90.0, 40.0, 20.0, 90.0, o);
    let (colada, av) = colar(&base, &sobre).unwrap();
    malha_conforme_com_contorno(&colada, 420.0);
    assert_eq!(av.juncoes_restantes, 0);
    assert_eq!(av.tin, AvisosTin::default());
    assert!((area(&colada) - 10200.0).abs() <= 1e-6);
}

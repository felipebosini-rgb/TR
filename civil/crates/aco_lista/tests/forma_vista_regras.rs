//! Regras pontuais da vista da peça (Parte 2A, parte 2): planos no limite (T4), área do corte
//! (T1), caimento (T11), lado alto e largura (T13), entrada inválida, norte e o tempo em peça grande
//! (ignorado; rodar com `--release --ignored`).
#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr
)]

mod forma_vista_comum;

// Cada teste usa só parte do auxiliar.
#[allow(dead_code)]
#[path = "forma_vista_comum/ajuda.rs"]
mod ajuda;

use std::f64::consts::PI;
use std::time::Instant;

use aco_lista::forma_vista::{
    ErroFormaVista, MalhaForma, PecaForma, PedidoDeVista, Referencial, SuperficieFace,
};
use ajuda::{dist_seg, gira_malha, maior_distancia, malha_de};
use forma_vista_comum as comum;

/// Referencial identidade (X, Y e Z da peça).
fn identidade() -> Referencial {
    Referencial {
        e0: [1.0, 0.0, 0.0],
        e1: [0.0, 1.0, 0.0],
        e2: [0.0, 0.0, 1.0],
        frente: None,
    }
}

/// Pedido sem plano de corte.
fn vista_de(olhar: [f64; 3], ocultas: bool) -> PedidoDeVista {
    PedidoDeVista {
        olhar,
        plano: None,
        ocultas,
    }
}

/// Acrescenta uma caixa `lo..hi` (seis faces planas, normais para fora, dois triângulos por face).
/// Vértices 0..8 (na ordem das faces abaixo): 0 = (x0,y0,z0), 1 = (x1,y0,z0), 2 = (x1,y1,z0),
/// 3 = (x0,y1,z0), e 4..8 são os mesmos quatro no topo (z1).
fn acrescenta_caixa(m: &mut MalhaForma, lo: [f64; 3], hi: [f64; 3]) {
    let b = m.vertices.len();
    let x_alto = [false, true, true, false, false, true, true, false];
    let y_alto = [false, false, true, true, false, false, true, true];
    let z_alto = [false, false, false, false, true, true, true, true];
    for k in 0..8usize {
        m.vertices.push([
            if x_alto[k] { hi[0] } else { lo[0] },
            if y_alto[k] { hi[1] } else { lo[1] },
            if z_alto[k] { hi[2] } else { lo[2] },
        ]);
    }
    // Faces: z0, z1, y0, y1, x0, x1, com os triângulos de cada uma (já virados para fora).
    // (dois triângulos, um ponto da face, a normal para fora)
    type Face = ([[usize; 3]; 2], [f64; 3], [f64; 3]);
    let faces: [Face; 6] = [
        ([[0, 2, 1], [0, 3, 2]], lo, [0.0, 0.0, -1.0]),
        (
            [[4, 5, 6], [4, 6, 7]],
            [lo[0], lo[1], hi[2]],
            [0.0, 0.0, 1.0],
        ),
        ([[0, 1, 5], [0, 5, 4]], lo, [0.0, -1.0, 0.0]),
        (
            [[3, 7, 6], [3, 6, 2]],
            [lo[0], hi[1], lo[2]],
            [0.0, 1.0, 0.0],
        ),
        ([[0, 4, 7], [0, 7, 3]], lo, [-1.0, 0.0, 0.0]),
        (
            [[1, 2, 6], [1, 6, 5]],
            [hi[0], lo[1], lo[2]],
            [1.0, 0.0, 0.0],
        ),
    ];
    let f0 = m.superficies.len();
    for (k, (tris, ponto, normal)) in faces.iter().enumerate() {
        m.superficies.push(SuperficieFace::Plano {
            ponto: *ponto,
            normal: *normal,
        });
        for t in tris {
            m.triangulos.push([b + t[0], b + t[1], b + t[2]]);
            m.face_do_triangulo.push(f0 + k);
        }
    }
}

/// Uma caixa sozinha.
fn caixa(lo: [f64; 3], hi: [f64; 3]) -> MalhaForma {
    let mut m = MalhaForma {
        vertices: Vec::new(),
        triangulos: Vec::new(),
        face_do_triangulo: Vec::new(),
        superficies: Vec::new(),
    };
    acrescenta_caixa(&mut m, lo, hi);
    m
}

/// Área do corte em `plano` (coordenada do arquivo), olhando por `olhar`.
fn area_do_corte(pc: &PecaForma, olhar: [f64; 3], plano: f64) -> f64 {
    let local = pc.plano_local(olhar, plano).expect("olhar e plano válidos");
    let pedido = PedidoDeVista {
        olhar,
        plano: Some(local),
        ocultas: false,
    };
    pc.vista(&identidade(), &pedido)
        .expect("vista com corte")
        .area_m2
        .expect("corte tem área")
}

/// Área do corte da tomada: 49,08 m² pelo eixo (x = 4,00) e 24,96 m² pela ranhura (y = 1,75).
#[test]
fn area_tomada() {
    let arq = comum::carregar("tomada");
    let pc = PecaForma::nova(&malha_de(&arq)).expect("malha da tomada");
    let eixo = area_do_corte(&pc, [1.0, 0.0, 0.0], 4.0);
    assert!((eixo - 49.080).abs() <= 0.001, "eixo: {eixo}");
    let ranhura = area_do_corte(&pc, [0.0, 1.0, 0.0], 1.75);
    assert!((ranhura - 24.960).abs() <= 0.001, "ranhura: {ranhura}");
}

/// Caixa 2 × 1 × 1 cortada por x: plano na face de cá, na de lá, depois da de lá e um pouco antes
/// da de cá. A área segue a T4 do protótipo (1, 0, 0 e 1).
#[test]
fn planos_no_limite() {
    let pc = PecaForma::nova(&caixa([0.0, 0.0, 0.0], [2.0, 1.0, 1.0])).expect("caixa");
    for (plano, esperado) in [(0.0, 1.0), (2.000001, 0.0), (2.0, 0.0), (-4e-7, 1.0)] {
        let area = area_do_corte(&pc, [1.0, 0.0, 0.0], plano);
        assert!(
            (area - esperado).abs() <= 1e-9,
            "plano {plano}: área {area}, esperado {esperado}"
        );
    }
}

/// Caimento de 0,5 % desenha a quebra em x = 4 da planta; o de 0,1 % não (T11). Confere com o
/// dourado: `caimento_05` tem a linha `v 4 … 4 …`, `caimento_01` não.
#[test]
fn caimento() {
    for (nome, quebra) in [("caimento_05", true), ("caimento_01", false)] {
        let arq = comum::carregar(nome);
        let gold = arq.referencial.as_ref().expect("REF");
        let planta = arq
            .vistas
            .iter()
            .find(|v| v.nome == "planta")
            .expect("vista planta");
        let pc = PecaForma::nova(&malha_de(&arq)).expect("malha");
        let nossa = pc
            .vista(&ajuda::referencial_de(gold), &vista_de(planta.olhar, true))
            .expect("planta");
        let tem = nossa
            .visiveis
            .iter()
            .any(|s| (s[0][0].abs() - 4.0).abs() < 1e-6 && (s[1][0].abs() - 4.0).abs() < 1e-6);
        assert_eq!(tem, quebra, "{nome}: quebra em |x| = 4 na planta");
    }
}

/// Lado alto do tronco de cone girado, na vista de perfil (A6): as linhas inteiras dão
/// (largura, lado alto) = {(2,1), (2,0), (1,-1)}. Largura em decímetro, como no protótipo.
#[test]
fn lado_alto() {
    let arq = comum::carregar("cilindro_cone");
    let pc = PecaForma::nova(&gira_malha(&malha_de(&arq), 37.437, [0.0; 3])).expect("malha");
    let v = pc
        .vista(&identidade(), &vista_de([0.0, 1.0, 0.0], true))
        .expect("perfil");
    let lados: Vec<(f64, i8)> = v
        .linhas
        .iter()
        .filter(|l| (l.a[1] - l.b[1]).abs() < 1e-6)
        .map(|l| (((l.b[0] - l.a[0]) * 10.0).round() / 10.0, l.alto))
        .collect();
    let esperado = [(2.0, 1), (2.0, 0), (1.0, -1)];
    let contem =
        |c: &[(f64, i8)], x: (f64, i8)| c.iter().any(|y| y.1 == x.1 && (y.0 - x.0).abs() < 1e-9);
    let igual =
        lados.iter().all(|x| contem(&esperado, *x)) && esperado.iter().all(|x| contem(&lados, *x));
    assert!(igual, "lados: {lados:?}");
}

/// Cilindro girado e deslocado: a largura medida de fora é 2 m (2 µm), quatro linhas visíveis e
/// nenhuma oculta (T13).
#[test]
fn largura_do_cilindro() {
    let base = malha_de(&comum::carregar("cilindro"));
    for graus in [0.0, 11.3, 37.437] {
        let pc = PecaForma::nova(&gira_malha(&base, graus, [0.0123, 0.0047, 0.0])).expect("malha");
        let v = pc
            .vista(&identidade(), &vista_de([0.0, 1.0, 0.0], true))
            .expect("vista");
        let xs: Vec<f64> = v.visiveis.iter().flat_map(|s| [s[0][0], s[1][0]]).collect();
        let lo = xs.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        assert!(
            (hi - lo - 2.0).abs() <= 2e-6,
            "giro {graus}: largura {}",
            hi - lo
        );
        assert_eq!(v.visiveis.len(), 4, "giro {graus}: linhas visíveis");
        assert!(v.ocultas.is_empty(), "giro {graus}: ocultas");
    }
}

/// Pedido sem linha oculta devolve nenhuma oculta nem cadeia; com ela, a caixa vista de lado tem.
#[test]
fn sem_ocultas() {
    let pc = PecaForma::nova(&caixa([0.0, 0.0, 0.0], [2.0, 1.0, 1.0])).expect("caixa");
    let sem = pc
        .vista(&identidade(), &vista_de([0.6, 0.64, -0.48], false))
        .expect("vista sem ocultas");
    assert!(sem.ocultas.is_empty() && sem.cadeias_ocultas.is_empty());
    let com = pc
        .vista(&identidade(), &vista_de([0.6, 0.64, -0.48], true))
        .expect("vista com ocultas");
    assert!(
        !com.ocultas.is_empty(),
        "a caixa oblíqua tem arestas ocultas"
    );
}

/// Olhar zero, com NaN ou infinito: `OlharInvalido`; plano infinito ou NaN: erro.
#[test]
fn olhar_invalido() {
    let pc = PecaForma::nova(&caixa([0.0, 0.0, 0.0], [2.0, 1.0, 1.0])).expect("caixa");
    for olhar in [
        [0.0, 0.0, 0.0],
        [f64::NAN, 0.0, 0.0],
        [f64::INFINITY, 0.0, 0.0],
    ] {
        assert!(
            matches!(
                pc.vista(&identidade(), &vista_de(olhar, true)),
                Err(ErroFormaVista::OlharInvalido)
            ),
            "olhar {olhar:?}"
        );
    }
    for plano in [f64::INFINITY, f64::NAN] {
        let pedido = PedidoDeVista {
            olhar: [1.0, 0.0, 0.0],
            plano: Some(plano),
            ocultas: true,
        };
        assert!(pc.vista(&identidade(), &pedido).is_err(), "plano {plano}");
        assert!(
            pc.plano_local([1.0, 0.0, 0.0], plano).is_err(),
            "plano_local {plano}"
        );
    }
}

/// Olhar com módulo diferente de 1 dá a mesma vista que o unitário (a peça normaliza).
#[test]
fn olhar_nao_unitario() {
    let pc = PecaForma::nova(&malha_de(&comum::carregar("ancora"))).expect("âncora");
    let a = pc
        .vista(&identidade(), &vista_de([0.0, 1.0, 0.0], true))
        .expect("unitário");
    let b = pc
        .vista(&identidade(), &vista_de([0.0, 5.0, 0.0], true))
        .expect("cinco");
    assert_eq!(a.visiveis.len(), b.visiveis.len());
    assert_eq!(a.ocultas.len(), b.ocultas.len());
    assert_eq!(a.linhas.len(), b.linhas.len());
    let d = maior_distancia(&a.visiveis, &b.visiveis, dist_seg);
    assert!(d <= 1e-9, "distância {d}");
}

/// Norte da planta: `[e0.y, e1.y]`. Com e0 = (0,1,0) e e1 = (-1,0,0), dá [1, 0].
#[test]
fn norte() {
    let r = Referencial {
        e0: [0.0, 1.0, 0.0],
        e1: [-1.0, 0.0, 0.0],
        e2: [0.0, 0.0, 1.0],
        frente: None,
    };
    let n = r.norte_na_planta();
    assert!(
        (n[0] - 1.0).abs() < 1e-12 && n[1].abs() < 1e-12,
        "norte {n:?}"
    );
}

/// Esfera de raio 5 (ring grid 224 × 224) e toro R = 3, r = 1 (224 × 224), ambos em cerca de 100 mil
/// triângulos, mais 8000 caixas de 0,1 m (96 mil triângulos). Mede a montagem e a vista com olhar
/// obliquo; corte no meio confere a área (π·25 para a esfera, 2π para o toro, no plano x = 0).
/// Cada vista tem de sair em até 5 s. Ignorado por padrão: `cargo test --release -- --ignored tempo`.
#[test]
#[ignore]
fn tempo() {
    let esfera = esfera_malha(224, 224, 5.0);
    let toro = toro_malha(224, 224, 3.0, 1.0);
    let mut grade = MalhaForma {
        vertices: Vec::new(),
        triangulos: Vec::new(),
        face_do_triangulo: Vec::new(),
        superficies: Vec::new(),
    };
    for ix in 0..20 {
        for iy in 0..20 {
            for iz in 0..20 {
                let lo = [0.3 * ix as f64, 0.3 * iy as f64, 0.3 * iz as f64];
                let hi = [lo[0] + 0.1, lo[1] + 0.1, lo[2] + 0.1];
                acrescenta_caixa(&mut grade, lo, hi);
            }
        }
    }
    let obliquo = [0.6, 0.64, -0.48];
    for (nome, malha, plano_corte, esperado) in [
        ("esfera", esfera, Some(0.0), Some(PI * 25.0)),
        ("toro", toro, Some(0.0), Some(2.0 * PI)),
        ("caixas", grade, None, None),
    ] {
        let triangulos = malha.triangulos.len();
        let t0 = Instant::now();
        let pc = PecaForma::nova(&malha).expect("malha grande");
        let t_nova = t0.elapsed();
        let t1 = Instant::now();
        let v = pc
            .vista(&identidade(), &vista_de(obliquo, true))
            .expect("vista oblíqua");
        let t_vista = t1.elapsed();
        assert!(t_vista.as_secs_f64() <= 5.0, "{nome}: vista em {t_vista:?}");
        eprintln!(
            "{nome}: {triangulos} triângulos, nova {t_nova:?}, vista oblíqua {t_vista:?}, {} visíveis",
            v.visiveis.len()
        );
        if let (Some(p), Some(e)) = (plano_corte, esperado) {
            let t2 = Instant::now();
            let area = area_do_corte(&pc, [1.0, 0.0, 0.0], p);
            let t_corte = t2.elapsed();
            eprintln!("{nome}: corte em x = {p}: área {area:.4} (esperado {e:.4}) em {t_corte:?}");
            assert!(
                (area - e).abs() <= 0.01 * e,
                "{nome}: área {area} contra {e}"
            );
        }
    }
}

/// Esfera com ring grid: polos como vértices únicos, sem triângulo degenerado.
fn esfera_malha(n: usize, m: usize, r: f64) -> MalhaForma {
    let mut vertices = vec![[0.0, 0.0, r]];
    for i in 1..n {
        let th = PI * i as f64 / n as f64;
        for j in 0..m {
            let ph = 2.0 * PI * j as f64 / m as f64;
            vertices.push([
                r * th.sin() * ph.cos(),
                r * th.sin() * ph.sin(),
                r * th.cos(),
            ]);
        }
    }
    let sul = vertices.len();
    vertices.push([0.0, 0.0, -r]);
    let anel = |i: usize, j: usize| 1 + (i - 1) * m + (j % m);
    let mut tri: Vec<[usize; 3]> = Vec::new();
    for j in 0..m {
        tri.push([0, anel(1, j), anel(1, j + 1)]);
    }
    for i in 1..n - 1 {
        for j in 0..m {
            let (a, b, c, d) = (
                anel(i, j),
                anel(i, j + 1),
                anel(i + 1, j),
                anel(i + 1, j + 1),
            );
            tri.push([a, c, b]);
            tri.push([b, c, d]);
        }
    }
    for j in 0..m {
        tri.push([sul, anel(n - 1, j + 1), anel(n - 1, j)]);
    }
    let nt = tri.len();
    MalhaForma {
        vertices,
        triangulos: tri,
        face_do_triangulo: vec![0; nt],
        superficies: vec![SuperficieFace::Esfera {
            centro: [0.0, 0.0, 0.0],
            raio: r,
        }],
    }
}

/// Toro com eixo Z: `n` voltas em torno do eixo, `m` em torno do tubo.
fn toro_malha(n: usize, m: usize, rm: f64, rt: f64) -> MalhaForma {
    let mut vertices = Vec::with_capacity(n * m);
    for i in 0..n {
        let u = 2.0 * PI * i as f64 / n as f64;
        for j in 0..m {
            let v = 2.0 * PI * j as f64 / m as f64;
            let raio = rm + rt * v.cos();
            vertices.push([raio * u.cos(), raio * u.sin(), rt * v.sin()]);
        }
    }
    let idx = |i: usize, j: usize| (i % n) * m + (j % m);
    let mut tri: Vec<[usize; 3]> = Vec::with_capacity(2 * n * m);
    for i in 0..n {
        for j in 0..m {
            let (a, b, c, d) = (idx(i, j), idx(i + 1, j), idx(i, j + 1), idx(i + 1, j + 1));
            tri.push([a, b, d]);
            tri.push([a, d, c]);
        }
    }
    let nt = tri.len();
    MalhaForma {
        vertices,
        triangulos: tri,
        face_do_triangulo: vec![0; nt],
        superficies: vec![SuperficieFace::Toro {
            centro: [0.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
            raio_maior: rm,
            raio_menor: rt,
        }],
    }
}

/// Cunha da T4 do protótipo: triângulo (x, z) = (0,0), (6,0), (0,3) extrudado em y de 0 a 4.
fn cunha_malha() -> MalhaForma {
    let vertices = vec![
        [0.0, 0.0, 0.0],
        [6.0, 0.0, 0.0],
        [0.0, 0.0, 3.0],
        [0.0, 4.0, 0.0],
        [6.0, 4.0, 0.0],
        [0.0, 4.0, 3.0],
    ];
    // Triângulos orientados para fora; a face de cada um: 0 tampa y0, 1 tampa y1, 2 face x0,
    // 3 hipotenusa, 4 base z0.
    let triangulos = vec![
        [0, 1, 2],
        [3, 5, 4],
        [0, 2, 5],
        [0, 5, 3],
        [1, 4, 5],
        [1, 5, 2],
        [0, 4, 1],
        [0, 3, 4],
    ];
    let face_do_triangulo = vec![0, 1, 2, 2, 3, 3, 4, 4];
    let superficies = vec![
        SuperficieFace::Plano {
            ponto: [0.0, 0.0, 0.0],
            normal: [0.0, -1.0, 0.0],
        },
        SuperficieFace::Plano {
            ponto: [0.0, 4.0, 0.0],
            normal: [0.0, 1.0, 0.0],
        },
        SuperficieFace::Plano {
            ponto: [0.0, 0.0, 0.0],
            normal: [-1.0, 0.0, 0.0],
        },
        SuperficieFace::Plano {
            ponto: [6.0, 0.0, 0.0],
            normal: [1.0, 0.0, 2.0],
        },
        SuperficieFace::Plano {
            ponto: [0.0, 0.0, 0.0],
            normal: [0.0, 0.0, -1.0],
        },
    ];
    MalhaForma {
        vertices,
        triangulos,
        face_do_triangulo,
        superficies,
    }
}

/// T4 da cunha: plano na aresta da ponta (x = 6) dá área 0; plano na face vertical (x = 0) dá 12.
#[test]
fn planos_na_cunha() {
    let pc = PecaForma::nova(&cunha_malha()).expect("cunha");
    let na_ponta = area_do_corte(&pc, [1.0, 0.0, 0.0], 6.0);
    assert!(na_ponta.abs() <= 1e-9, "aresta da ponta: {na_ponta}");
    let na_face = area_do_corte(&pc, [1.0, 0.0, 0.0], 0.0);
    assert!((na_face - 12.0).abs() <= 1e-9, "face vertical: {na_face}");
}

/// Plano em coordenadas de UTM: a peça tem origem própria (`floor(min)`), e o plano do arquivo tem
/// de virar o plano local por `plano_local`. Caixa de 2 × 1 × 1 com canto em (712345,5; 7012345,5;
/// 800,5): plano global x = 712346,5 corta a metade, área 1 m².
#[test]
fn plano_local_com_origem() {
    let mut m = MalhaForma {
        vertices: Vec::new(),
        triangulos: Vec::new(),
        face_do_triangulo: Vec::new(),
        superficies: Vec::new(),
    };
    acrescenta_caixa(
        &mut m,
        [712345.5, 7012345.5, 800.5],
        [712347.5, 7012346.5, 801.5],
    );
    let pc = PecaForma::nova(&m).expect("caixa em UTM");
    let local = pc
        .plano_local([1.0, 0.0, 0.0], 712346.5)
        .expect("plano válido");
    assert!(
        (local - 1.5).abs() <= 1e-6,
        "plano local {local}, esperado 1,5"
    );
    let area = area_do_corte(&pc, [1.0, 0.0, 0.0], 712346.5);
    assert!((area - 1.0).abs() <= 1e-9, "área {area}");
}

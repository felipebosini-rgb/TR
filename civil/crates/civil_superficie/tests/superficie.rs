//! Testes de integração da `civil_superficie`, só pela API pública.
// As funções auxiliares ficam fora de `#[test]`, onde o `clippy.toml` não isenta estes lints.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use civil_base::{Degeneracao, ErroCivil, Grandeza, Invalida, Origem, Ponto2, Ponto3, tol};
use civil_superficie::{Superficie, Tin};

const A: f64 = 100.0;
const B: f64 = 0.3;
const C: f64 = -0.2;
const PASSO: f64 = 10.0;
const N: u32 = 6; // 6 x 6 quadrados de 10 m: x e y em 0..=60

/// Plano em coordenada local.
fn plano(x: f64, y: f64) -> f64 {
    A + B * x + C * y
}

fn p2(x: f64, y: f64) -> Ponto2 {
    Ponto2::novo(x, y)
}

struct Malha {
    pontos: Vec<Ponto3>,
    faces: Vec<[u32; 3]>,
}

/// Malha regular sobre o plano; `buraco` diz se o quadrado (ix, iy) fica sem faces.
/// A diagonal de cada quadrado liga (ix, iy) a (ix+1, iy+1). Coordenada global =
/// local + `desloc`.
fn malha(desloc: (f64, f64), buraco: impl Fn(u32, u32) -> bool) -> Malha {
    let mut pontos = Vec::new();
    for iy in 0..=N {
        for ix in 0..=N {
            let (x, y) = (f64::from(ix) * PASSO, f64::from(iy) * PASSO);
            pontos.push(Ponto3::novo(x + desloc.0, y + desloc.1, plano(x, y)));
        }
    }
    let id = |ix: u32, iy: u32| iy * (N + 1) + ix;
    let mut faces = Vec::new();
    for iy in 0..N {
        for ix in 0..N {
            if buraco(ix, iy) {
                continue;
            }
            faces.push([id(ix, iy), id(ix + 1, iy), id(ix + 1, iy + 1)]);
            faces.push([id(ix, iy), id(ix + 1, iy + 1), id(ix, iy + 1)]);
        }
    }
    Malha { pontos, faces }
}

fn origem(x: f64, y: f64) -> Origem {
    Origem::nova(p2(x, y)).unwrap()
}

fn tin_de(m: &Malha, desloc: (f64, f64)) -> (Tin, civil_superficie::AvisosTin) {
    Tin::de_triangulos(origem(desloc.0, desloc.1), &m.pontos, &m.faces).unwrap()
}

fn tin_plano() -> Tin {
    tin_de(&malha((0.0, 0.0), |_, _| false), (0.0, 0.0)).0
}

/// Furo de 20 x 20 m em x, y de 20 a 40.
fn tin_com_buraco() -> Tin {
    let m = malha((0.0, 0.0), |ix, iy| {
        (2..=3).contains(&ix) && (2..=3).contains(&iy)
    });
    tin_de(&m, (0.0, 0.0)).0
}

fn confere_cota(tin: &Tin, x: f64, y: f64) {
    let c = tin.cota(p2(x, y));
    assert!(
        c.is_some_and(|z| tol::igual_comprimento(z, plano(x, y))),
        "cota em ({x}, {y}) = {c:?}, esperado {}",
        plano(x, y)
    );
}

/// O perfil bate com o plano e tem distâncias estritamente crescentes.
fn confere_perfil(linha: &[Ponto2], a: Ponto2, b: Ponto2) {
    let comp = a.distancia(b);
    for p in linha {
        let t = p.x / comp;
        let (x, y) = (a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
        assert!(
            tol::igual_comprimento(p.y, plano(x, y)),
            "cota do perfil em s={} é {}, plano dá {}",
            p.x,
            p.y,
            plano(x, y)
        );
    }
    for par in linha.windows(2) {
        assert!(
            par[1].x - par[0].x > tol::COMPRIMENTO,
            "pontos duplicados ou fora de ordem"
        );
    }
}

#[test]
fn cota_exata_em_ponto_interno_vertice_e_aresta() {
    let tin = tin_plano();
    assert_eq!(tin.numero_de_triangulos(), (N * N * 2) as usize);
    // internos
    for (x, y) in [
        (3.3, 4.1),
        (17.77, 52.01),
        (59.9, 0.1),
        (31.0, 29.0),
        (12.5, 12.4),
    ] {
        confere_cota(&tin, x, y);
    }
    // vértices
    for (x, y) in [
        (0.0, 0.0),
        (60.0, 60.0),
        (30.0, 20.0),
        (0.0, 60.0),
        (60.0, 0.0),
    ] {
        confere_cota(&tin, x, y);
    }
    // arestas: de grade, de borda e diagonais
    for (x, y) in [
        (15.0, 20.0),
        (30.0, 33.3),
        (0.0, 22.0),
        (60.0, 41.0),
        (25.0, 25.0),
        (42.0, 42.0),
    ] {
        confere_cota(&tin, x, y);
    }
}

#[test]
fn cota_fora_da_superficie_e_none() {
    let tin = tin_plano();
    for (x, y) in [
        (-1.0, 30.0),
        (61.0, 30.0),
        (30.0, -0.5),
        (30.0, 60.5),
        (-1.0e6, 1.0e6),
    ] {
        assert!(
            tin.cota(p2(x, y)).is_none(),
            "({x}, {y}) deveria estar fora"
        );
    }
    assert!(tin.cota(p2(f64::NAN, 1.0)).is_none());
    assert!(tin.cota(p2(1.0, f64::INFINITY)).is_none());
}

#[test]
fn cota_no_buraco_e_none_e_na_borda_do_buraco_responde() {
    let tin = tin_com_buraco();
    assert!(tin.cota(p2(30.0, 30.0)).is_none());
    assert!(tin.cota(p2(25.0, 35.0)).is_none());
    confere_cota(&tin, 10.0, 10.0);
    confere_cota(&tin, 50.0, 50.0);
    confere_cota(&tin, 19.0, 30.0);
    confere_cota(&tin, 41.0, 30.0);
    // borda do buraco: vértice e aresta ficam nos triângulos vizinhos
    confere_cota(&tin, 20.0, 20.0);
    confere_cota(&tin, 20.0, 30.0);
    confere_cota(&tin, 30.0, 40.0);
}

#[test]
fn limite_e_origem() {
    let tin = tin_plano();
    let lim = tin.limite().unwrap();
    assert!(lim.min().coincide(p2(0.0, 0.0)));
    assert!(lim.max().coincide(p2(60.0, 60.0)));
    assert!(tin.origem().ponto().coincide(p2(0.0, 0.0)));
    assert_eq!(tin.triangulos().count(), tin.numero_de_triangulos());
}

#[test]
fn cortar_em_diagonal() {
    let tin = tin_plano();
    let (a, b) = (p2(2.0, 38.0), p2(57.0, 9.0));
    let r = tin.cortar(a, b).unwrap();
    assert_eq!(r.len(), 1);
    let linha = &r[0];
    // cruza 5 linhas x, 3 linhas y e 8 diagonais, mais as 2 pontas: 18 vértices
    assert_eq!(linha.len(), 18, "vértices: {}", linha.len());
    assert!(tol::igual_comprimento(linha[0].x, 0.0));
    assert!(tol::igual_comprimento(
        linha[linha.len() - 1].x,
        a.distancia(b)
    ));
    confere_perfil(linha, a, b);
}

#[test]
fn cortar_passando_por_vertice() {
    let tin = tin_plano();
    // y = 2 (x - 5) passa por (10, 10) e (20, 30)
    let (a, b) = (p2(5.0, 0.0), p2(15.0, 20.0));
    let r = tin.cortar(a, b).unwrap();
    assert_eq!(r.len(), 1);
    confere_perfil(&r[0], a, b);
    let s_vertice = a.distancia(p2(10.0, 10.0));
    assert!(
        r[0].iter().any(|p| tol::igual_comprimento(p.x, s_vertice)
            && tol::igual_comprimento(p.y, plano(10.0, 10.0))),
        "faltou o vértice no perfil: {:?}",
        r[0]
    );
}

#[test]
fn cortar_ao_longo_de_uma_aresta() {
    let tin = tin_plano();
    // sobre a linha y = 10 (arestas) e sobre a diagonal y = x (arestas)
    for (a, b) in [
        (p2(0.0, 10.0), p2(60.0, 10.0)),
        (p2(0.0, 0.0), p2(60.0, 60.0)),
    ] {
        let r = tin.cortar(a, b).unwrap();
        assert_eq!(r.len(), 1, "{r:?}");
        let linha = &r[0];
        assert!(tol::igual_comprimento(linha[0].x, 0.0));
        assert!(tol::igual_comprimento(
            linha[linha.len() - 1].x,
            a.distancia(b)
        ));
        confere_perfil(linha, a, b);
    }
}

#[test]
fn cortar_atravessando_o_buraco_da_dois_trechos() {
    let tin = tin_com_buraco();
    let (a, b) = (p2(0.0, 25.0), p2(60.0, 25.0));
    let r = tin.cortar(a, b).unwrap();
    assert_eq!(r.len(), 2, "{r:?}");
    let (t1, t2) = (&r[0], &r[1]);
    assert!(tol::igual_comprimento(t1[0].x, 0.0));
    assert!(tol::igual_comprimento(t1[t1.len() - 1].x, 20.0));
    assert!(tol::igual_comprimento(t2[0].x, 40.0));
    assert!(tol::igual_comprimento(t2[t2.len() - 1].x, 60.0));
    confere_perfil(t1, a, b);
    confere_perfil(t2, a, b);
    // Passando por dentro do buraco ao longo de uma linha de grade interna ao buraco.
    let r = tin.cortar(p2(0.0, 30.0), p2(60.0, 30.0)).unwrap();
    assert_eq!(r.len(), 2, "{r:?}");
}

#[test]
fn cortar_saindo_da_superficie() {
    let tin = tin_plano();
    let (a, b) = (p2(-10.0, 5.0), p2(70.0, 5.0));
    let r = tin.cortar(a, b).unwrap();
    assert_eq!(r.len(), 1);
    assert!(tol::igual_comprimento(r[0][0].x, 10.0));
    assert!(tol::igual_comprimento(r[0][r[0].len() - 1].x, 70.0));
    confere_perfil(&r[0], a, b);
    // só a ponta final fora
    let (a, b) = (p2(30.0, 30.0), p2(80.0, 30.0));
    let r = tin.cortar(a, b).unwrap();
    assert_eq!(r.len(), 1);
    assert!(tol::igual_comprimento(r[0][0].x, 0.0));
    assert!(tol::igual_comprimento(r[0][r[0].len() - 1].x, 30.0));
    confere_perfil(&r[0], a, b);
}

#[test]
fn cortar_inteiramente_fora_da_lista_vazia() {
    let tin = tin_plano();
    assert_eq!(
        tin.cortar(p2(-50.0, -50.0), p2(-10.0, -10.0))
            .unwrap()
            .len(),
        0
    );
    assert_eq!(tin.cortar(p2(70.0, 0.0), p2(70.0, 60.0)).unwrap().len(), 0);
    assert_eq!(tin.cortar(p2(-5.0, 61.0), p2(65.0, 61.0)).unwrap().len(), 0);
    // fora da caixa mas dentro do canto cortado pelo buraco: dentro do buraco
    let tin = tin_com_buraco();
    assert_eq!(tin.cortar(p2(25.0, 25.0), p2(35.0, 35.0)).unwrap().len(), 0);
}

#[test]
fn cortar_so_tocando_um_vertice_nao_gera_trecho_de_um_ponto() {
    let tin = tin_plano();
    // toca só o canto (60, 60) por fora, vindo de fora
    let r = tin.cortar(p2(60.0, 60.0), p2(70.0, 70.0)).unwrap();
    for linha in &r {
        assert!(linha.len() >= 2);
    }
    let r = tin.cortar(p2(50.0, 70.0), p2(70.0, 50.0)).unwrap();
    for linha in &r {
        assert!(linha.len() >= 2);
    }
}

#[test]
fn cortar_vertical_e_segmento_curto() {
    let tin = tin_plano();
    let (a, b) = (p2(25.0, -5.0), p2(25.0, 65.0));
    let r = tin.cortar(a, b).unwrap();
    assert_eq!(r.len(), 1);
    assert!(tol::igual_comprimento(r[0][0].x, 5.0));
    confere_perfil(&r[0], a, b);
    // segmento só um pouco maior que a tolerância, dentro de um triângulo
    let (a, b) = (p2(13.0, 7.0), p2(13.0 + 3.0 * tol::COMPRIMENTO, 7.0));
    let r = tin.cortar(a, b).unwrap();
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].len(), 2);
}

#[test]
fn degenerados_da_carga() {
    let o = origem(0.0, 0.0);
    let vazio = ErroCivil::Degenerada(Degeneracao::SuperficieVazia);
    // listas vazias
    assert_eq!(Tin::de_triangulos(o, &[], &[]).err(), Some(vazio));
    let m = malha((0.0, 0.0), |_, _| false);
    assert_eq!(Tin::de_triangulos(o, &m.pontos, &[]).err(), Some(vazio));
    // todos colineares
    let colineares: Vec<Ponto3> = (0..5)
        .map(|i| Ponto3::novo(f64::from(i), f64::from(i) * 2.0, 1.0))
        .collect();
    let r = Tin::de_triangulos(o, &colineares, &[[0, 1, 2], [1, 2, 3], [2, 3, 4]]);
    assert_eq!(r.err(), Some(vazio));
    // vértice repetido
    let pts = [
        Ponto3::novo(0.0, 0.0, 0.0),
        Ponto3::novo(5.0, 0.0, 0.0),
        Ponto3::novo(0.0, 5.0, 0.0),
    ];
    assert_eq!(Tin::de_triangulos(o, &pts, &[[0, 0, 1]]).err(), Some(vazio));
    // triângulo fino com área abaixo de tol::AREA
    let fino = [
        Ponto3::novo(0.0, 0.0, 0.0),
        Ponto3::novo(10.0, 0.0, 0.0),
        Ponto3::novo(5.0, 1.0e-7, 0.0),
    ];
    assert_eq!(
        Tin::de_triangulos(o, &fino, &[[0, 1, 2]]).err(),
        Some(vazio)
    );
}

#[test]
fn indice_inexistente_e_degenerado_sao_contados() {
    let o = origem(0.0, 0.0);
    let pts = [
        Ponto3::novo(0.0, 0.0, 0.0),
        Ponto3::novo(5.0, 0.0, 0.0),
        Ponto3::novo(0.0, 5.0, 0.0),
        Ponto3::novo(10.0, 0.0, 0.0),
    ];
    let faces = [[0, 1, 2], [0, 1, 9], [u32::MAX, 0, 1], [0, 1, 3], [1, 1, 2]];
    let (tin, avisos) = Tin::de_triangulos(o, &pts, &faces).unwrap();
    assert_eq!(tin.numero_de_triangulos(), 1);
    assert_eq!(avisos.faces_com_indice_inexistente, 2);
    assert_eq!(avisos.triangulos_degenerados, 2);
    assert_eq!(avisos.faces_reorientadas, 0);
}

#[test]
fn ponto_nao_finito_e_rejeitado() {
    let o = origem(0.0, 0.0);
    let esperado = ErroCivil::EntradaInvalida(Invalida::NaoFinito(Grandeza::Comprimento));
    for ruim in [
        Ponto3::novo(f64::NAN, 0.0, 0.0),
        Ponto3::novo(0.0, f64::INFINITY, 0.0),
        Ponto3::novo(0.0, 0.0, f64::NAN),
    ] {
        let pts = [
            Ponto3::novo(0.0, 0.0, 0.0),
            Ponto3::novo(5.0, 0.0, 0.0),
            Ponto3::novo(0.0, 5.0, 0.0),
            ruim,
        ];
        assert_eq!(
            Tin::de_triangulos(o, &pts, &[[0, 1, 2]]).err(),
            Some(esperado)
        );
    }
}

#[test]
fn segmento_nulo_e_nao_finito_no_corte() {
    let tin = tin_plano();
    let nulo = ErroCivil::Degenerada(Degeneracao::SegmentoNulo);
    assert_eq!(tin.cortar(p2(5.0, 5.0), p2(5.0, 5.0)).err(), Some(nulo));
    assert_eq!(
        tin.cortar(p2(5.0, 5.0), p2(5.0 + tol::COMPRIMENTO / 2.0, 5.0))
            .err(),
        Some(nulo)
    );
    let nf = ErroCivil::EntradaInvalida(Invalida::NaoFinito(Grandeza::Comprimento));
    assert_eq!(tin.cortar(p2(f64::NAN, 5.0), p2(1.0, 1.0)).err(), Some(nf));
    assert_eq!(
        tin.cortar(p2(1.0, 1.0), p2(f64::INFINITY, 1.0)).err(),
        Some(nf)
    );
}

#[test]
fn invariancia_ao_deslocamento_utm() {
    let desloc = (500_000.0, 7_000_000.0);
    let local = tin_plano();
    let (utm, avisos) = tin_de(&malha(desloc, |_, _| false), desloc);
    assert_eq!(avisos, civil_superficie::AvisosTin::default());
    assert!(utm.origem().ponto().coincide(p2(desloc.0, desloc.1)));
    for i in 0..=24 {
        for j in 0..=24 {
            let (x, y) = (f64::from(i) * 2.5 + 0.13, f64::from(j) * 2.5 + 0.07);
            let (a, b) = (local.cota(p2(x, y)), utm.cota(p2(x, y)));
            match (a, b) {
                (Some(a), Some(b)) => {
                    assert!(tol::igual_comprimento(a, b), "({x}, {y}): {a} x {b}")
                }
                (a, b) => assert_eq!(a.is_some(), b.is_some(), "({x}, {y})"),
            }
        }
    }
    // consulta global convertida pela origem da Tin
    let global = p2(desloc.0 + 12.3, desloc.1 + 45.6);
    let l = utm.origem().para_local2(global);
    assert!(
        utm.cota(l)
            .is_some_and(|z| tol::igual_comprimento(z, plano(12.3, 45.6)))
    );
    // corte
    let (a, b) = (p2(1.0, 1.0), p2(59.0, 53.0));
    let (ra, rb) = (local.cortar(a, b).unwrap(), utm.cortar(a, b).unwrap());
    assert_eq!(ra.len(), rb.len());
    for (la, lb) in ra.iter().zip(&rb) {
        assert_eq!(la.len(), lb.len());
        for (pa, pb) in la.iter().zip(lb) {
            assert!(tol::igual_comprimento(pa.x, pb.x) && tol::igual_comprimento(pa.y, pb.y));
        }
    }
}

#[test]
fn face_horaria_vira_anti_horaria() {
    let o = origem(0.0, 0.0);
    let pts = [
        Ponto3::novo(0.0, 0.0, 1.0),
        Ponto3::novo(10.0, 0.0, 2.0),
        Ponto3::novo(0.0, 10.0, 3.0),
    ];
    // [0, 2, 1] é horária
    let (tin, avisos) = Tin::de_triangulos(o, &pts, &[[0, 2, 1]]).unwrap();
    assert_eq!(avisos.faces_reorientadas, 1);
    for [a, b, c] in tin.triangulos() {
        let dobro = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
        assert!(dobro > 0.0);
    }
    // cota continua certa depois de inverter: z = 1 + 0.1 x + 0.2 y
    assert!(
        tin.cota(p2(2.0, 3.0))
            .is_some_and(|z| tol::igual_comprimento(z, 1.0 + 0.2 + 0.6))
    );
}

#[test]
fn triangulo_gigante_e_lados_minusculos_nao_estouram() {
    let o = origem(0.0, 0.0);
    // um triângulo de 1e6 m ao lado de um de 1 cm: poucas células, consulta funciona
    let pts = [
        Ponto3::novo(0.0, 0.0, 10.0),
        Ponto3::novo(1.0e6, 0.0, 10.0),
        Ponto3::novo(0.0, 1.0e6, 10.0),
        Ponto3::novo(10.0, 10.0, 5.0),
        Ponto3::novo(10.01, 10.0, 5.0),
        Ponto3::novo(10.0, 10.01, 5.0),
    ];
    let (tin, _) = Tin::de_triangulos(o, &pts, &[[0, 1, 2], [3, 4, 5]]).unwrap();
    assert!(
        tin.cota(p2(1000.0, 1000.0))
            .is_some_and(|z| tol::igual_comprimento(z, 10.0))
    );
    assert!(tin.cota(p2(9.0e5, 9.0e5)).is_none());
    assert!(tin.cortar(p2(0.0, 0.0), p2(2.0e5, 2.0e5)).unwrap().len() == 1);
    // muitos triângulos minúsculos em extensão pequena
    let mut pontos = Vec::new();
    let mut faces = Vec::new();
    for i in 0..300u32 {
        let x = f64::from(i) * 0.02;
        let k = u32::try_from(pontos.len()).unwrap();
        pontos.push(Ponto3::novo(x, 0.0, 1.0));
        pontos.push(Ponto3::novo(x + 0.02, 0.0, 1.0));
        pontos.push(Ponto3::novo(x, 0.02, 1.0));
        faces.push([k, k + 1, k + 2]);
    }
    let (tin, _) = Tin::de_triangulos(o, &pontos, &faces).unwrap();
    assert_eq!(tin.numero_de_triangulos(), 300);
    assert!(tin.cota(p2(1.0, 0.005)).is_some());
}

#[test]
fn perfil_de_superficie_irregular_concorda_com_a_cota() {
    // cotas de vértice sem relação com um plano: o perfil é linear entre vértices
    let mut m = malha((0.0, 0.0), |_, _| false);
    for (i, p) in m.pontos.iter_mut().enumerate() {
        p.z = 50.0 + ((i * 37) % 11) as f64;
    }
    let (tin, _) = tin_de(&m, (0.0, 0.0));
    for (a, b) in [
        (p2(2.0, 38.0), p2(57.0, 9.0)),
        (p2(-5.0, 3.0), p2(66.0, 58.0)),
        (p2(0.0, 0.0), p2(60.0, 60.0)),
        (p2(33.0, -4.0), p2(31.0, 70.0)),
    ] {
        let r = tin.cortar(a, b).unwrap();
        assert_eq!(r.len(), 1);
        let comp = a.distancia(b);
        for par in r[0].windows(2) {
            let s = 0.5 * (par[0].x + par[1].x);
            let t = s / comp;
            let meio = p2(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
            let esperado = 0.5 * (par[0].y + par[1].y);
            assert!(
                tin.cota(meio)
                    .is_some_and(|z| tol::igual_comprimento(z, esperado)),
                "meio de {par:?}: {:?} x {esperado}",
                tin.cota(meio)
            );
        }
        for p in &r[0] {
            let t = p.x / comp;
            let q = p2(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
            assert!(tin.cota(q).is_some_and(|z| tol::igual_comprimento(z, p.y)));
        }
    }
}

// ---------------------------------------------------------------------------------
// Achados da revisão 2.
// ---------------------------------------------------------------------------------

fn p3(x: f64, y: f64, z: f64) -> Ponto3 {
    Ponto3::novo(x, y, z)
}

/// Agulha (ângulo de 1e-5 rad na ponta) carregada antes de um triângulo normal com z = 0
/// que contém (-10, 0): a folga da agulha não pode roubar o ponto do triângulo normal.
#[test]
fn folga_na_ponta_de_agulha_nao_extrapola() {
    let pts = [
        p3(0.0, 0.0, 0.0),
        p3(100.0, 0.0, 10.0),
        p3(100.0, 0.001, 0.0),
        p3(-20.0, -5.0, 0.0),
        p3(-1.0, -5.0, 0.0),
        p3(-10.0, 5.0, 0.0),
    ];
    let (tin, _) = Tin::de_triangulos(origem(0.0, 0.0), &pts, &[[0, 1, 2], [3, 4, 5]]).unwrap();
    assert_eq!(tin.cota(p2(-10.0, 0.0)), Some(0.0));
    // só a agulha: 0,5 m antes da ponta está bem fora (a folga é de 1e-4 m, euclidiana)
    let (so_agulha, _) = Tin::de_triangulos(origem(0.0, 0.0), &pts[..3], &[[0, 1, 2]]).unwrap();
    assert_eq!(so_agulha.cota(p2(-0.5, 0.0)), None);
    assert_eq!(so_agulha.cota(p2(-0.001, 0.0)), None);
    assert!(so_agulha.cota(p2(-0.5 * tol::COMPRIMENTO, 0.0)).is_some());
}

/// Agulha com ângulo menor que `tol::ANGULO`: o corte ao longo do lado não passa da ponta.
#[test]
fn cortar_agulha_com_angulo_menor_que_a_tolerancia() {
    let pts = [
        p3(0.0, 0.0, 0.0),
        p3(100.0, 0.0, 10.0),
        p3(100.0, 2.5e-8, 0.0),
    ];
    let (tin, _) = Tin::de_triangulos(origem(0.0, 0.0), &pts, &[[0, 1, 2]]).unwrap();
    let r = tin.cortar(p2(-50.0, 0.0), p2(50.0, 0.0)).unwrap();
    assert_eq!(r.len(), 1);
    let linha = &r[0];
    assert_eq!(linha.len(), 2);
    // a ponta da agulha (0, 0) fica no meio do segmento: o trecho começa em 50 m
    assert!(tol::igual_comprimento(linha[0].x, 50.0), "{linha:?}");
    assert!(tol::igual_comprimento(linha[0].y, 0.0), "{linha:?}");
    assert!(tol::igual_comprimento(linha[1].x, 100.0), "{linha:?}");
    assert!(tol::igual_comprimento(linha[1].y, 5.0), "{linha:?}");
}

/// Agulha com a ponta perto de `b` (corte no sentido inverso, de `x = 50` para `x = -50`):
/// o atalho deixaria o trecho passar da ponta (0, 0) até a outra ponta do segmento, e a
/// conferência só da ponta `t0` não pega isso (a ponta `t1` é a que passa).
#[test]
fn cortar_agulha_no_sentido_inverso_nao_passa_da_ponta() {
    let pts = [
        p3(0.0, 0.0, 0.0),
        p3(100.0, 0.0, 10.0),
        p3(100.0, 2.5e-8, 0.0),
    ];
    let (tin, _) = Tin::de_triangulos(origem(0.0, 0.0), &pts, &[[0, 1, 2]]).unwrap();
    for (a, b, s_fim) in [
        (p2(50.0, 0.0), p2(-50.0, 0.0), 50.0),
        (p2(150.0, 0.0), p2(-50.0, 0.0), 150.0),
    ] {
        let r = tin.cortar(a, b).unwrap();
        assert_eq!(r.len(), 1, "{a:?}-{b:?}: {r:?}");
        let linha = &r[0];
        assert_eq!(linha.len(), 2, "{a:?}-{b:?}: {linha:?}");
        assert!(tol::igual_comprimento(linha[1].x, s_fim), "{linha:?}");
        assert!(tol::igual_comprimento(linha[1].y, 0.0), "{linha:?}");
        // do lado de `b`, o trecho termina na ponta, que está a `s_fim` de `a`; em
        // 150 -> -50 ele começa em x = 100 (s = 50) com cota 10
        let (s_ini, z_ini) = if a.x > 100.0 {
            (50.0, 10.0)
        } else {
            (0.0, 5.0)
        };
        assert!(tol::igual_comprimento(linha[0].x, s_ini), "{linha:?}");
        assert!(tol::igual_comprimento(linha[0].y, z_ini), "{linha:?}");
    }
}

/// Lascas (triângulo de 100 m de comprimento e altura `h`) com o ponto ou o corte deslocado
/// de 5e-5 e 9e-5 abaixo da aresta longa: a cota vem do ponto mais próximo do triângulo
/// (aqui, sobre a aresta), nunca da extrapolação do plano.
#[test]
fn lasca_deslocada_nao_extrapola_o_plano() {
    for h in [1e-2, 1e-3, 1e-5, 2.5e-8] {
        let pts = [p3(0.0, 0.0, 0.0), p3(100.0, 0.0, 10.0), p3(100.0, h, 0.0)];
        let (tin, _) = Tin::de_triangulos(origem(0.0, 0.0), &pts, &[[0, 1, 2]]).unwrap();
        for dy in [5e-5, 9e-5] {
            for x in [0.5, 10.0, 50.0, 99.5] {
                let z = tin.cota(p2(x, -dy)).unwrap();
                assert!((0.0..=10.0).contains(&z), "h={h} dy={dy} x={x}: {z}");
                assert!(
                    tol::igual_comprimento(z, 0.1 * x),
                    "h={h} dy={dy} x={x}: cota {z}"
                );
            }
            // segmento curto (-50) e longo (-5000): o intervalo inicial de `t` é muito maior
            // que o trecho útil no longo, e o corte tem de resolvê-lo igualmente
            for xa in [-50.0, -5000.0] {
                let r = tin.cortar(p2(xa, -dy), p2(150.0, -dy)).unwrap();
                assert_eq!(r.len(), 1, "h={h} dy={dy} xa={xa}: {r:?}");
                let linha = &r[0];
                for v in linha {
                    assert!((0.0..=10.0).contains(&v.y), "h={h} dy={dy}: {v:?}");
                    // s = x - xa; no trecho a cota é 0,1 x (ponto mais próximo, sobre a aresta)
                    assert!(
                        tol::igual_comprimento(v.y, 0.1 * (v.x + xa)),
                        "h={h} dy={dy} xa={xa}: {v:?}"
                    );
                }
                // o trecho só cobre o que está a no máximo `tol::COMPRIMENTO` do triângulo
                let (primeiro, ultimo) = (linha[0], linha[linha.len() - 1]);
                let (s_ini, s_fim) = (-xa, 100.0 - xa);
                assert!(
                    primeiro.x >= s_ini - tol::COMPRIMENTO,
                    "h={h} dy={dy} xa={xa}: {linha:?}"
                );
                assert!(
                    primeiro.x <= s_ini + tol::COMPRIMENTO,
                    "h={h} dy={dy} xa={xa}: {linha:?}"
                );
                assert!(
                    ultimo.x <= s_fim + tol::COMPRIMENTO,
                    "h={h} dy={dy} xa={xa}: {linha:?}"
                );
                assert!(
                    ultimo.x >= s_fim - tol::COMPRIMENTO,
                    "h={h} dy={dy} xa={xa}: {linha:?}"
                );
            }
        }
    }
}

/// Propriedade: em triângulos aleatórios (muitos em lasca), toda cota devolvida, por ponto
/// ou pelo corte, fica entre a menor e a maior cota dos vértices do triângulo.
#[test]
fn cota_e_corte_ficam_entre_as_cotas_dos_vertices() {
    let mut g = Lcg(7);
    let o = origem(0.0, 0.0);
    let mut respondidas = 0;
    for _ in 0..1500 {
        let comp = 1.0 + g.f() * 200.0;
        let h = 10.0_f64.powf(-8.0 + g.f() * 6.0);
        let ang = g.f() * std::f64::consts::TAU;
        let (c, s) = (ang.cos(), ang.sin());
        let gira = |x: f64, y: f64, z: f64| p3(x * c - y * s, x * s + y * c, z);
        let pts = [
            gira(0.0, 0.0, g.f() * 100.0),
            gira(comp, 0.0, g.f() * 100.0),
            gira(comp * g.f(), h, g.f() * 100.0),
        ];
        let Ok((tin, _)) = Tin::de_triangulos(o, &pts, &[[0, 1, 2]]) else {
            continue;
        };
        let zmin = pts.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
        let zmax = pts.iter().map(|p| p.z).fold(f64::NEG_INFINITY, f64::max);
        let dentro = |z: f64| z >= zmin && z <= zmax;
        for _ in 0..12 {
            let x = comp * (g.f() * 1.2 - 0.1);
            let y = (g.f() * 2.0 - 1.0) * 9e-5 + h * g.f();
            let p = p2(x * c - y * s, x * s + y * c);
            if let Some(z) = tin.cota(p) {
                respondidas += 1;
                assert!(
                    dentro(z),
                    "cota {z} fora de [{zmin}, {zmax}] em {p:?}, h={h}"
                );
            }
        }
        for _ in 0..4 {
            let y = (g.f() * 2.0 - 1.0) * 9e-5 + h * g.f();
            let (xa, xb) = (-0.2 * comp, 1.2 * comp);
            let a = p2(xa * c - y * s, xa * s + y * c);
            let b = p2(xb * c - y * s, xb * s + y * c);
            for linha in tin.cortar(a, b).unwrap() {
                for v in linha {
                    assert!(dentro(v.y), "corte {v:?} fora de [{zmin}, {zmax}], h={h}");
                }
            }
        }
    }
    assert!(respondidas > 5000, "poucas respostas: {respondidas}");
}

/// Gerador congruencial simples, determinístico (sem crate externa).
struct Lcg(u64);

impl Lcg {
    fn f(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 11) as f64) / ((1u64 << 53) as f64)
    }
}

/// Malha 30 x 30 com jitter, buracos, faces horárias e deslocada em UTM: a célula do
/// índice é bem menor que os cortes, que cruzam muitas células em ângulos variados.
#[test]
fn cortes_longos_em_malha_grande_concordam_com_a_cota() {
    let mut g = Lcg(42);
    let n = 30u32;
    let (ox, oy) = (500_000.0, 7_000_000.0);
    let mut pts = Vec::new();
    for iy in 0..=n {
        for ix in 0..=n {
            let jx = if ix == 0 || ix == n {
                0.0
            } else {
                (g.f() - 0.5) * 6.0
            };
            let jy = if iy == 0 || iy == n {
                0.0
            } else {
                (g.f() - 0.5) * 6.0
            };
            let (x, y) = (f64::from(ix) * 10.0 + jx, f64::from(iy) * 10.0 + jy);
            pts.push(p3(x + ox, y + oy, 100.0 + g.f() * 50.0));
        }
    }
    let id = |ix: u32, iy: u32| iy * (n + 1) + ix;
    let mut faces = Vec::new();
    for iy in 0..n {
        for ix in 0..n {
            if (ix / 5 + iy / 7) % 4 == 3 {
                continue;
            }
            faces.push([id(ix, iy), id(ix + 1, iy), id(ix + 1, iy + 1)]);
            faces.push([id(ix, iy + 1), id(ix + 1, iy + 1), id(ix, iy)]); // horária
        }
    }
    let (tin, avisos) = Tin::de_triangulos(origem(ox, oy), &pts, &faces).unwrap();
    assert!(avisos.faces_reorientadas > 0);

    let mut cortes_com_trecho = 0;
    for _ in 0..300 {
        let a = p2(g.f() * 320.0 - 10.0, g.f() * 320.0 - 10.0);
        let b = p2(g.f() * 320.0 - 10.0, g.f() * 320.0 - 10.0);
        let comp = a.distancia(b);
        if comp < 80.0 {
            continue;
        }
        let em = |s: f64| p2(a.x + (b.x - a.x) * s / comp, a.y + (b.y - a.y) * s / comp);
        let r = tin.cortar(a, b).unwrap();
        cortes_com_trecho += usize::from(!r.is_empty());
        // cada ponto do corte concorda com a cota
        for linha in &r {
            for p in linha {
                let z = tin.cota(em(p.x));
                assert!(
                    z.is_some_and(|z| tol::igual_comprimento(z, p.y)),
                    "ponto {p:?} do corte {a:?}-{b:?}: cota {z:?}"
                );
            }
            for par in linha.windows(2) {
                assert!(par[1].x > par[0].x);
            }
        }
        // cada amostra de cota cai dentro de algum trecho, com a mesma cota
        for k in 0..=600 {
            let s = comp * f64::from(k) / 600.0;
            let perto_de_ponta = r
                .iter()
                .any(|l| l.iter().any(|v| (v.x - s).abs() < 10.0 * tol::COMPRIMENTO));
            let achada = r.iter().find_map(|l| {
                l.windows(2).find_map(|w| {
                    (s >= w[0].x - tol::COMPRIMENTO && s <= w[1].x + tol::COMPRIMENTO).then(|| {
                        let t = ((s - w[0].x) / (w[1].x - w[0].x)).clamp(0.0, 1.0);
                        w[0].y + t * (w[1].y - w[0].y)
                    })
                })
            });
            match (tin.cota(em(s)), achada) {
                (Some(z), Some(zc)) => {
                    // a cota é linear no trecho entre cruzamentos de aresta
                    assert!(
                        tol::igual_comprimento(z, zc),
                        "s={s} em {a:?}-{b:?}: cota {z}, trecho {zc}"
                    );
                }
                (Some(z), None) => {
                    assert!(
                        perto_de_ponta,
                        "cota {z} em s={s} fora dos trechos de {a:?}-{b:?}"
                    );
                }
                (None, Some(_)) => {
                    assert!(perto_de_ponta, "trecho cobre s={s} sem cota em {a:?}-{b:?}");
                }
                (None, None) => {}
            }
        }
    }
    assert!(
        cortes_com_trecho > 50,
        "poucos cortes úteis: {cortes_com_trecho}"
    );
}

/// A folga de `tol::COMPRIMENTO` vale em `cota` (índice e teste de pertinência).
#[test]
fn cota_tem_folga_de_tolerancia_e_nao_mais_que_isso() {
    let pts = [p3(0.0, 0.0, 5.0), p3(10.0, 0.0, 5.0), p3(0.0, 10.0, 5.0)];
    let (tin, _) = Tin::de_triangulos(origem(0.0, 0.0), &pts, &[[0, 1, 2]]).unwrap();
    // 5e-5 abaixo da aresta y = 0 (menos que 1e-4): ainda responde
    assert_eq!(tin.cota(p2(3.0, -5.0e-5)), Some(5.0));
    // 2e-4 abaixo da aresta y = 0: fora
    assert_eq!(tin.cota(p2(3.0, -2.0e-4)), None);
    // folga também a oeste e na hipotenusa (distância perpendicular de 5e-5)
    assert_eq!(tin.cota(p2(-5.0e-5, 3.0)), Some(5.0));
    assert_eq!(tin.cota(p2(-2.0e-4, 3.0)), None);
    let d = 5.0e-5 / 2.0_f64.sqrt();
    assert_eq!(tin.cota(p2(5.0 + d, 5.0 + d)), Some(5.0));
    let d = 2.0e-4 / 2.0_f64.sqrt();
    assert_eq!(tin.cota(p2(5.0 + d, 5.0 + d)), None);
}

/// Coordenada ou área que estoura `f64` é fora da faixa, não superfície degenerada.
#[test]
fn coordenada_enorme_e_fora_da_faixa() {
    let fora = ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(Grandeza::Comprimento));
    let pts = [p3(0.0, 0.0, 0.0), p3(1e300, 0.0, 0.0), p3(0.0, 1e300, 0.0)];
    assert_eq!(
        Tin::de_triangulos(origem(0.0, 0.0), &pts, &[[0, 1, 2]]).err(),
        Some(fora)
    );
    // coordenada local que estoura ao subtrair a origem
    let pts = [p3(-1.0e308, 0.0, 0.0), p3(5.0, 0.0, 0.0), p3(0.0, 5.0, 0.0)];
    let o = origem(1.0e308, 0.0);
    assert_eq!(Tin::de_triangulos(o, &pts, &[[0, 1, 2]]).err(), Some(fora));
    // entrada não finita continua sendo NaoFinito
    let nan = [p3(f64::NAN, 0.0, 0.0), p3(5.0, 0.0, 0.0), p3(0.0, 5.0, 0.0)];
    assert_eq!(
        Tin::de_triangulos(origem(0.0, 0.0), &nan, &[[0, 1, 2]]).err(),
        Some(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
            Grandeza::Comprimento
        )))
    );
}

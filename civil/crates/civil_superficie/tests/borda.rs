//! Testes da borda externa da malha (`bordas_externas`): casos B3 e B4 do briefing da Parte D1
//! e ordem dos laços. Os casos com cava (B1, B2) ficam em `civil_cli/tests/cava_esquema2.rs`,
//! porque precisam de `calcular_cava`, que `civil_superficie` não enxerga.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use civil_base::{Origem, Ponto2, Ponto3};
use civil_superficie::{Tin, bordas_externas};

fn tin(pontos: &[(f64, f64)], faces: &[[u32; 3]]) -> Tin {
    let origem = Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap();
    let p3: Vec<Ponto3> = pontos
        .iter()
        .map(|&(x, y)| Ponto3::novo(x, y, 0.0))
        .collect();
    Tin::de_triangulos(origem, &p3, faces).unwrap().0
}

fn area_do_laco(laco: &[Ponto3]) -> f64 {
    let n = laco.len();
    let soma: f64 = (0..n)
        .map(|i| {
            let a = laco[i];
            let b = laco[(i + 1) % n];
            a.x * b.y - b.x * a.y
        })
        .sum();
    0.5 * soma.abs()
}

// índices: 0 A(0,0)  1 B(2,0)  2 M(1,0)  3 T(1,1)  4 D(1,-1)  5 L(-1,0)  6 R(3,0)
const JUNCAO_EM_T: [(f64, f64); 7] = [
    (0.0, 0.0),
    (2.0, 0.0),
    (1.0, 0.0),
    (1.0, 1.0),
    (1.0, -1.0),
    (-1.0, 0.0),
    (3.0, 0.0),
];

#[test]
fn b3_juncao_em_t_interna_da_um_laco_so_e_descarta_o_colinear() {
    // M é a junção em T na aresta AB; ABT, ADM, MDB, LAT, LDA, BRT, DRB
    let faces = [
        [0, 1, 3],
        [0, 4, 2],
        [2, 4, 1],
        [5, 0, 3],
        [5, 4, 0],
        [1, 6, 3],
        [4, 6, 1],
    ];
    let t = tin(&JUNCAO_EM_T, &faces);
    let laços = bordas_externas(&t).expect("junção interna não é recusada");
    assert_eq!(laços.len(), 1, "o laço A-B-M de área nula sai");
    let laco = &laços[0];
    assert_eq!(laco.len(), 4);
    // começa no vértice de menor (x, y): L(−1, 0)
    assert!((laco[0].x - -1.0).abs() <= 1e-9);
    assert!(laco[0].y.abs() <= 1e-9);
    assert!((area_do_laco(laco) - 4.0).abs() <= 1e-9);
    // o laço é L, D, R, T nessa ordem
    assert!((laco[1].x - 1.0).abs() <= 1e-9 && (laco[1].y + 1.0).abs() <= 1e-9);
    assert!((laco[2].x - 3.0).abs() <= 1e-9 && laco[2].y.abs() <= 1e-9);
    assert!((laco[3].x - 1.0).abs() <= 1e-9 && (laco[3].y - 1.0).abs() <= 1e-9);
}

#[test]
fn b4_junca_encostada_na_borda_devolve_none() {
    // só ABT, ADM e MDB: A e B ficam na borda com duas arestas saindo
    let faces = [[0, 1, 3], [0, 4, 2], [2, 4, 1]];
    let t = tin(&JUNCAO_EM_T, &faces);
    assert!(bordas_externas(&t).is_none());
}

#[test]
fn quadrado_de_dois_triangulos_tem_um_laco_de_quatro_vertices() {
    let pontos = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
    let t = tin(&pontos, &[[0, 1, 2], [0, 2, 3]]);
    let laços = bordas_externas(&t).unwrap();
    assert_eq!(laços.len(), 1);
    assert_eq!(laços[0].len(), 4);
    assert!((area_do_laco(&laços[0]) - 1.0).abs() <= 1e-9);
}

#[test]
fn dois_laços_separados_saem_ordenados_pelo_primeiro_ponto() {
    // quadrado em x 0..1 e quadrado em x −5..−4, com os triângulos do primeiro na frente
    let pontos = [
        (0.0, 0.0),
        (1.0, 0.0),
        (1.0, 1.0),
        (0.0, 1.0),
        (-5.0, 0.0),
        (-4.0, 0.0),
        (-4.0, 1.0),
        (-5.0, 1.0),
    ];
    let t = tin(&pontos, &[[0, 1, 2], [0, 2, 3], [4, 5, 6], [4, 6, 7]]);
    let laços = bordas_externas(&t).unwrap();
    assert_eq!(laços.len(), 2);
    assert!(
        (laços[0][0].x + 5.0).abs() <= 1e-9,
        "o de x −5 vem primeiro"
    );
    assert!((laços[1][0].x - 0.0).abs() <= 1e-9);
    assert!((area_do_laco(&laços[0]) - 1.0).abs() <= 1e-9);
    assert!((area_do_laco(&laços[1]) - 1.0).abs() <= 1e-9);
}

#[test]
fn laço_comeca_no_menor_xy_mesmo_quando_o_triangulo_comeca_em_outro_vertice() {
    // o vértice (0, 0) é o menor (x, y), mas entra no meio da lista de faces
    let pontos = [(1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (0.0, 0.0)];
    let t = tin(&pontos, &[[1, 2, 3], [1, 3, 0]]);
    let laços = bordas_externas(&t).unwrap();
    assert_eq!(laços.len(), 1);
    assert!(laços[0][0].x.abs() <= 1e-9 && laços[0][0].y.abs() <= 1e-9);
}

/// Área com sinal do laço: positiva no anti-horário, negativa no horário.
fn area_assinada(laco: &[Ponto3]) -> f64 {
    let n = laco.len();
    let soma: f64 = (0..n)
        .map(|i| {
            let a = laco[i];
            let b = laco[(i + 1) % n];
            a.x * b.y - b.x * a.y
        })
        .sum();
    0.5 * soma
}

/// Anel quadrado 3 x 3 com furo 1 x 1 no centro, em 8 triângulos (T11). Índices: 0 (0,0),
/// 1 (3,0), 2 (3,3), 3 (0,3) externos; 4 (1,1), 5 (2,1), 6 (2,2), 7 (1,2) do furo.
fn anel_com_furo(origem: Ponto2) -> Tin {
    let pontos = [
        (0.0, 0.0),
        (3.0, 0.0),
        (3.0, 3.0),
        (0.0, 3.0),
        (1.0, 1.0),
        (2.0, 1.0),
        (2.0, 2.0),
        (1.0, 2.0),
    ];
    // `Tin::de_triangulos` recebe global: o anel local é deslocado pela origem
    let p3: Vec<Ponto3> = pontos
        .iter()
        .map(|&(x, y)| Ponto3::novo(origem.x + x, origem.y + y, 0.0))
        .collect();
    let faces = [
        [0, 1, 5],
        [0, 5, 4],
        [1, 2, 6],
        [1, 6, 5],
        [2, 3, 7],
        [2, 7, 6],
        [3, 0, 4],
        [3, 4, 7],
    ];
    Tin::de_triangulos(Origem::nova(origem).unwrap(), &p3, &faces)
        .unwrap()
        .0
}

#[test]
fn t11_malha_com_furo_da_dois_lacos_externo_anti_horario_e_furo_horario() {
    let laços = bordas_externas(&anel_com_furo(Ponto2::novo(0.0, 0.0))).expect("anel sem junção");
    assert_eq!(laços.len(), 2);
    // o externo começa em (0,0), é anti-horário e tem área 9
    assert!(laços[0][0].x.abs() <= 1e-9 && laços[0][0].y.abs() <= 1e-9);
    assert!((area_assinada(&laços[0]) - 9.0).abs() <= 1e-9);
    // o furo começa em (1,1), é horário e tem área −1
    assert!((laços[1][0].x - 1.0).abs() <= 1e-9 && (laços[1][0].y - 1.0).abs() <= 1e-9);
    assert!((area_assinada(&laços[1]) + 1.0).abs() <= 1e-9);
    assert_eq!(laços[0].len(), 4);
    assert_eq!(laços[1].len(), 4);
}

#[test]
fn t11_malha_com_furo_com_origem_utm_da_os_mesmos_lacos() {
    let laços = bordas_externas(&anel_com_furo(Ponto2::novo(500_000.0, 7_000_000.0)))
        .expect("anel sem junção");
    assert_eq!(laços.len(), 2);
    assert!((area_assinada(&laços[0]) - 9.0).abs() <= 1e-9);
    assert!((area_assinada(&laços[1]) + 1.0).abs() <= 1e-9);
}

#[test]
fn t11_dois_triangulos_que_se_tocam_so_num_vertice_devolvem_none() {
    // (0,0) é o único ponto em comum: duas arestas de borda saem dele
    let pontos = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)];
    let t = tin(&pontos, &[[0, 1, 2], [0, 3, 4]]);
    assert!(bordas_externas(&t).is_none());
}

#[test]
fn t11_zero_positivo_e_negativo_no_mesmo_ponto_devolvem_none() {
    // a chave é feita dos bits: (−0,0; 0) do 2º triângulo não é o (0,0) do 1º
    let origem = Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap();
    let p3 = [
        Ponto3::novo(0.0, 0.0, 0.0),
        Ponto3::novo(1.0, 0.0, 0.0),
        Ponto3::novo(1.0, 1.0, 0.0),
        Ponto3::novo(0.0, 1.0, 0.0),
        Ponto3::novo(-0.0, 0.0, 0.0),
    ];
    let t = Tin::de_triangulos(origem, &p3, &[[0, 1, 2], [4, 2, 3]])
        .unwrap()
        .0;
    assert!(bordas_externas(&t).is_none());
}

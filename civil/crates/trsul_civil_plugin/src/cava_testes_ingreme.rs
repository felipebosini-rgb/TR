//! Testes de aceite pela base real das escavações da rodada 4 (cava íngreme, malha CDT): ligação
//! por lance sem o filtro `vertice_escondido`. Quatro casos da sonda do diretor (BASE=OK nos quatro):
//! L com rampa 0,4 e 0,1 (flecha 0,002), LAGUDO 0,4 e −0,2 (flecha 0,002), DUPLO com terreno
//! ondulado 0,3 e −0,2 (amplitude 1), DUPLO_L plano 0,45 e 0,15. Parâmetros de `base()` da sonda:
//! passo 2, flecha 0,002, talude de I (H:V 1 em solo e rocha), bermas 2 x 1, transição 0, aterro 1,5.

use std::collections::HashMap;

use civil_base::{Material, Origem, Ponto2, Ponto3, Talude, TipoTalude};
use civil_cli::terreno_final_da_cava;
use civil_secao::{Bermas, ParametrosCava, ParametrosLado, Patamar, calcular_cava};
use civil_superficie::{Superficie, Tin};
use ocs_plugin_api::host::document::classes::civil::create::add_tin_surface_from_triangles;
use ocs_plugin_api::host::document::types::Vector3;

use crate::teste_host::FakeHost;

/// Passa a superfície pela base: vértices de planta única em coordenada global, faces na mesma
/// ordem. A base tem de aceitar sem erro (mesmo caminho do LANDXMLIMPORT).
fn aceita_pela_base(tin: &Tin, rotulo: &str) {
    let origem = tin.origem();
    let mut indices: HashMap<(u64, u64), usize> = HashMap::new();
    let mut vertices: Vec<Vector3> = Vec::new();
    let mut faces: Vec<[usize; 3]> = Vec::new();
    for triangulo in tin.triangulos() {
        let mut face = [0_usize; 3];
        for (k, local) in triangulo.iter().enumerate() {
            let g = origem.para_global(*local);
            let proximo = vertices.len();
            let i = *indices
                .entry((g.x.to_bits(), g.y.to_bits()))
                .or_insert(proximo);
            if i == proximo {
                vertices.push(Vector3::new(g.x, g.y, g.z));
            }
            face[k] = i;
        }
        faces.push(face);
    }
    let ocultos = vec![false; faces.len()];
    let mut h = FakeHost::default();
    let resultado =
        add_tin_surface_from_triangles(&mut h.doc, rotulo, &vertices, &faces, &ocultos, None);
    assert!(resultado.is_ok(), "{rotulo}: {:?}", resultado.err());
}

/// Talude de I (sonda `lado()` com hs = hr = 1, bermas 2 x 1, sem transição).
fn lado_i() -> ParametrosLado {
    ParametrosLado {
        talude_rocha: Talude::novo(1.0, TipoTalude::Corte, Material::Rocha).unwrap(),
        bermas_rocha: Bermas::NENHUMA,
        largura_transicao: 0.0,
        talude_solo: Talude::novo(1.0, TipoTalude::Corte, Material::Solo).unwrap(),
        bermas_solo: Bermas {
            altura: 2.0,
            largura: 1.0,
        },
        talude_aterro: Talude::novo(1.5, TipoTalude::Aterro, Material::Solo).unwrap(),
    }
}

/// TIN plano de dois triângulos sobre (−150, −150)-(250, 250) com z = 3 + gx·x + gy·y (`Terr::tin`).
fn tin_plano(gx: f64, gy: f64) -> Tin {
    tin_plano_z0(3.0, gx, gy)
}

/// Como `tin_plano`, com a cota de base `z0` (a sonda usa `SONDA_Z0`).
fn tin_plano_z0(z0: f64, gx: f64, gy: f64) -> Tin {
    let f = |x: f64, y: f64| Ponto3::novo(x, y, z0 + gx * x + gy * y);
    let pts = [
        f(-150.0, -150.0),
        f(250.0, -150.0),
        f(250.0, 250.0),
        f(-150.0, 250.0),
    ];
    Tin::de_triangulos(
        Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap(),
        &pts,
        &[[0, 1, 2], [0, 2, 3]],
    )
    .unwrap()
    .0
}

/// TIN em grade de 0,5 m a partir de (−80, −80), 481 x 421 pontos, com a ondulação da sonda
/// (`Terr::Onda`: 3 + gx·x + gy·y + amp·sen(x/4)·cos(y/5)).
fn tin_onda(gx: f64, gy: f64, amp: f64) -> Tin {
    let (x0, y0, h, nx, ny) = (-80.0, -80.0, 0.5, 481_usize, 421_usize);
    let mut pts = Vec::with_capacity(nx * ny);
    for j in 0..ny {
        for i in 0..nx {
            let x = x0 + h * i as f64;
            let y = y0 + h * j as f64;
            let z = 3.0 + gx * x + gy * y + amp * (x / 4.0).sin() * (y / 5.0).cos();
            pts.push(Ponto3::novo(x, y, z));
        }
    }
    let mut faces: Vec<[u32; 3]> = Vec::new();
    for j in 0..ny - 1 {
        for i in 0..nx - 1 {
            let a = (j * nx + i) as u32;
            let b = a + 1;
            let c = a + nx as u32 + 1;
            let d = a + nx as u32;
            faces.push([a, b, c]);
            faces.push([a, c, d]);
        }
    }
    Tin::de_triangulos(Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap(), &pts, &faces)
        .unwrap()
        .0
}

fn ret(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Ponto2> {
    vec![
        Ponto2::novo(x0, y0),
        Ponto2::novo(x1, y0),
        Ponto2::novo(x1, y1),
        Ponto2::novo(x0, y1),
    ]
}

fn l_contorno() -> Vec<Ponto2> {
    [
        (0.0, 0.0),
        (20.0, 0.0),
        (20.0, 10.0),
        (10.0, 10.0),
        (10.0, 20.0),
        (0.0, 20.0),
    ]
    .iter()
    .map(|&(x, y)| Ponto2::novo(x, y))
    .collect()
}

/// Calcula a escavação e exige que a base a aceite.
fn escavacao_aceita(rotulo: &str, pats: &[Patamar], terreno: &Tin, flecha: f64) {
    let mut par = ParametrosCava::com_talude(lado_i());
    par.passo = 2.0;
    par.flecha = flecha;
    let cava = calcular_cava(pats, terreno, None, &par).unwrap();
    aceita_pela_base(cava.escavacao(), rotulo);
}

/// Base real, L com rampa 0,4 e 0,1 e flecha 0,002 (`d1_l_com_flecha_fina` da sonda): BASE=OK.
#[test]
fn ingreme_l_0_4_0_1_fl_0_002_aceita_pela_base() {
    let pats = [Patamar::novo("l", l_contorno(), 0.0)];
    escavacao_aceita("L 0,4 0,1 fl 0,002", &pats, &tin_plano(0.4, 0.1), 0.002);
}

/// Base real, LAGUDO (canto côncavo raso) com rampa 0,4 e −0,2 e flecha 0,002: BASE=OK.
#[test]
fn ingreme_lagudo_0_4_menos_0_2_fl_0_002_aceita_pela_base() {
    let lagudo = vec![
        Ponto2::novo(0.0, 0.0),
        Ponto2::novo(20.0, 0.0),
        Ponto2::novo(20.0, 10.0),
        Ponto2::novo(12.0, 10.0),
        Ponto2::novo(4.0, 22.0),
        Ponto2::novo(0.0, 20.0),
    ];
    let pats = [Patamar::novo("g", lagudo, 0.0)];
    escavacao_aceita(
        "LAGUDO 0,4 -0,2 fl 0,002",
        &pats,
        &tin_plano(0.4, -0.2),
        0.002,
    );
}

/// Base real, DUPLO (dois patamares: ret 0,0-20,10 cota 0 e ret 24,−2-40,12 cota 2) com terreno
/// ondulado 0,3 e −0,2 e amplitude 1 (TIN de 0,5 m): BASE=OK.
#[test]
fn ingreme_duplo_onda_0_3_menos_0_2_aceita_pela_base() {
    let pats = [
        Patamar::novo("s", ret(0.0, 0.0, 20.0, 10.0), 0.0),
        Patamar::novo("e0", ret(24.0, -2.0, 40.0, 12.0), 2.0),
    ];
    escavacao_aceita(
        "DUPLO Onda 0,3 -0,2",
        &pats,
        &tin_onda(0.3, -0.2, 1.0),
        0.002,
    );
}

/// Base real, DUPLO_L (L cota 0 e ret 14,14-26,24 cota 1) com terreno plano 0,45 e 0,15: BASE=OK.
#[test]
fn ingreme_duplo_l_plano_0_45_0_15_aceita_pela_base() {
    let pats = [
        Patamar::novo("s", l_contorno(), 0.0),
        Patamar::novo("e0", ret(14.0, 14.0, 26.0, 24.0), 1.0),
    ];
    escavacao_aceita(
        "DUPLO_L plano 0,45 0,15",
        &pats,
        &tin_plano(0.45, 0.15),
        0.002,
    );
}

/// Terreno final na base real (D14, revisão 3): I1 0,1 −0,2, flecha 0,05, terreno plano com z0 =
/// 3,0000005 (o afloramento cai a menos de `tol::COMPRIMENTO` de um raio regular). A escavação e o
/// terreno final colado têm de ser aceitos pela base. A r4 recusava o final («triangles overlap»);
/// a versão antiga aceitava.
#[test]
fn ingreme_i1_terreno_final_z0_quase_redondo_aceito_pela_base() {
    let terreno = tin_plano_z0(3.000_000_5, 0.1, -0.2);
    let pats = [Patamar::novo("i1", ret(0.0, 0.0, 20.0, 10.0), 0.0)];
    let mut par = ParametrosCava::com_talude(lado_i());
    par.passo = 2.0;
    par.flecha = 0.05;
    let cava = calcular_cava(&pats, &terreno, None, &par).unwrap();
    aceita_pela_base(cava.escavacao(), "I1 0,1 -0,2 fl 0,05 escavação");
    let (final_colado, _) = terreno_final_da_cava(&terreno, &cava).unwrap();
    aceita_pela_base(&final_colado, "I1 0,1 -0,2 fl 0,05 terreno final");
}

/// Contorno do U da sonda (`casos()` de `main.rs`): 30 × 20 m, com o entalhe de (10, 10) a (20, 20).
fn u_contorno() -> Vec<Ponto2> {
    [
        (0.0, 0.0),
        (30.0, 0.0),
        (30.0, 20.0),
        (20.0, 20.0),
        (20.0, 10.0),
        (10.0, 10.0),
        (10.0, 20.0),
        (0.0, 20.0),
    ]
    .iter()
    .map(|&(x, y)| Ponto2::novo(x, y))
    .collect()
}

/// Terreno final na base real, lado SEM o rótulo (D18, revisão 4): U 0,5 0,1, flecha 0,05, terreno plano
/// com z0 = 2,9999997 (o afloramento cai a menos de `tol::COMPRIMENTO` do regular que não tem o rótulo).
/// Escavação e terreno final colado têm de ser aceitos pela base. Antes do D18 o R- ficava a 1 µm do
/// regular de fora e a base recusava o final («triangles overlap»), em 3 de 240 casos da lasca.
#[test]
fn ingreme_u_terreno_final_z0_lado_sem_rotulo_aceito_pela_base() {
    let terreno = tin_plano_z0(2.999_999_7, 0.5, 0.1);
    let pats = [Patamar::novo("u", u_contorno(), 0.0)];
    let mut par = ParametrosCava::com_talude(lado_i());
    par.passo = 2.0;
    par.flecha = 0.05;
    let cava = calcular_cava(&pats, &terreno, None, &par).unwrap();
    aceita_pela_base(cava.escavacao(), "U 0,5 0,1 fl 0,05 escavação");
    let (final_colado, _) = terreno_final_da_cava(&terreno, &cava).unwrap();
    aceita_pela_base(&final_colado, "U 0,5 0,1 fl 0,05 terreno final");
}

/// Terreno final na base real, lado SEM o rótulo, caso que a sonda recusa sem o D18 (`lasca.sh`, Parte 1b
/// rodada 4): I1 0,5 −0,2, flecha 0,05, terreno plano com z0 = 2,9999993. Sem o afastamento de
/// `encosta_no_regular`, a colagem do terreno final tem arestas de 1 µm e a base recusa («triangles overlap»).
#[test]
fn ingreme_i1_0_5_menos_0_2_z0_2_9999993_lado_sem_rotulo_aceito_pela_base() {
    let terreno = tin_plano_z0(2.999_999_3, 0.5, -0.2);
    let pats = [Patamar::novo("i1", ret(0.0, 0.0, 20.0, 10.0), 0.0)];
    let mut par = ParametrosCava::com_talude(lado_i());
    par.passo = 2.0;
    par.flecha = 0.05;
    let cava = calcular_cava(&pats, &terreno, None, &par).unwrap();
    aceita_pela_base(
        cava.escavacao(),
        "I1 0,5 -0,2 fl 0,05 z0 2,9999993 escavação",
    );
    let (final_colado, _) = terreno_final_da_cava(&terreno, &cava).unwrap();
    aceita_pela_base(
        &final_colado,
        "I1 0,5 -0,2 fl 0,05 z0 2,9999993 terreno final",
    );
}

//! Teste de aceite da base da envoltória sem triângulos sobrepostos (E16): a escavação do caso
//! P6 (flecha 0,0005), levada a pontos globais únicos e faces, é aceita por
//! `add_tin_surface_from_triangles`, a mesma função que recusava o P6 antigo com «the triangles
//! overlap».

use std::collections::HashMap;

use civil_base::{Material, Origem, Ponto2, Ponto3, Talude, TipoTalude};
use civil_secao::{Bermas, ParametrosCava, ParametrosLado, Patamar, calcular_cava};
use civil_superficie::{Superficie, Tin};
use ocs_plugin_api::host::document::classes::civil::create::add_tin_surface_from_triangles;
use ocs_plugin_api::host::document::types::Vector3;

use crate::teste_host::FakeHost;

/// Terreno plano `z` cobrindo `[-50, 70] x [-50, 60]`, na origem zero.
fn terreno_plano(z: f64) -> Tin {
    let origem = Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap();
    let pontos = [
        Ponto3::novo(-50.0, -50.0, z),
        Ponto3::novo(70.0, -50.0, z),
        Ponto3::novo(70.0, 60.0, z),
        Ponto3::novo(-50.0, 60.0, z),
    ];
    Tin::de_triangulos(origem, &pontos, &[[0, 1, 2], [0, 2, 3]])
        .unwrap()
        .0
}

fn p(x: f64, y: f64) -> Ponto2 {
    Ponto2::novo(x, y)
}

#[test]
fn e16_escavacao_do_p6_com_flecha_0_0005_e_aceita_pela_base() {
    let terreno = terreno_plano(5.0);
    let rocha = terreno_plano(1.5);
    let talude = ParametrosLado {
        talude_rocha: Talude::novo(0.25, TipoTalude::Corte, Material::Rocha).unwrap(),
        bermas_rocha: Bermas::NENHUMA,
        largura_transicao: 0.5,
        talude_solo: Talude::novo(1.0, TipoTalude::Corte, Material::Solo).unwrap(),
        bermas_solo: Bermas::NENHUMA,
        talude_aterro: Talude::novo(1.5, TipoTalude::Aterro, Material::Solo).unwrap(),
    };
    let mut par = ParametrosCava::com_talude(talude);
    par.passo = 2.0;
    par.flecha = 0.0005;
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
    let cava = calcular_cava(&[p1, p2], &terreno, Some(&rocha), &par).unwrap();

    // Pontos globais únicos (um índice por par de bits de x e y), faces na mesma ordem.
    let escavacao = cava.escavacao();
    let origem = escavacao.origem();
    let mut indices: HashMap<(u64, u64), usize> = HashMap::new();
    let mut vertices: Vec<Vector3> = Vec::new();
    let mut faces: Vec<[usize; 3]> = Vec::new();
    for triangulo in escavacao.triangulos() {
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
        add_tin_surface_from_triangles(&mut h.doc, "Cava P6", &vertices, &faces, &ocultos, None);
    assert!(resultado.is_ok(), "{:?}", resultado.err());
}

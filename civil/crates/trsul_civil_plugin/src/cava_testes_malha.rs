//! Testes de aceite pela base da malha refeita da cava (A1–A8 do briefing v2, e A9 da 5C: as sopas
//! s3723 e s213 pela base real): os sete casos `.cava` de `tests/dados/cava_malha/`, com o corte
//! total de seis deles, e a cava UTM de três
//! patamares girados (A8). A escavação e o terreno final de cada caso passam por
//! `add_tin_surface_from_triangles`, a função que o LANDXMLIMPORT usa para recusar superfície.

use std::collections::HashMap;
use std::path::Path;

use civil_base::{Material, Origem, Ponto2, Ponto3, Talude, TipoTalude};
use civil_cli::{
    CavaDefinicao, PASSO_CONFERENCIA_PADRAO, ResultadoCava, calcular_cava_definicao,
    terreno_final_da_cava,
};
use civil_secao::{Bermas, ParametrosCava, ParametrosLado, Patamar, calcular_cava};
use civil_superficie::{Superficie, Tin, colar};
use ocs_plugin_api::host::document::classes::civil::create::add_tin_surface_from_triangles;
use ocs_plugin_api::host::document::types::Vector3;

use crate::teste_host::FakeHost;

const C_23_1: &str = include_str!("../tests/dados/cava_malha/c_23_1.cava");
const C_23_15: &str = include_str!("../tests/dados/cava_malha/c_23_15.cava");
const C_23_7: &str = include_str!("../tests/dados/cava_malha/c_23_7.cava");
const C_41_1: &str = include_str!("../tests/dados/cava_malha/c_41_1.cava");
const C_41_22: &str = include_str!("../tests/dados/cava_malha/c_41_22.cava");
const C_41_29: &str = include_str!("../tests/dados/cava_malha/c_41_29.cava");
const AREA_INCONSISTENTE: &str =
    include_str!("../tests/dados/cava_malha/area_inconsistente_g0.3_local_0.005.cava");

/// Tolerância do corte total, em m³ (briefing v2, A1–A6).
const TOLERANCIA_CORTE: f64 = 0.01;

/// Passa a superfície pela base: vértices de planta única em coordenada global, faces na mesma
/// ordem (o mesmo caminho do E16). A base tem de aceitar sem erro.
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

/// Calcula o caso `.cava` e exige a escavação e o terreno final aceitos pela base.
fn caso_cava(rotulo: &str, texto: &str) -> ResultadoCava {
    let def = CavaDefinicao::ler(texto, Path::new(".")).unwrap();
    let res = calcular_cava_definicao(&def, PASSO_CONFERENCIA_PADRAO).unwrap();
    aceita_pela_base(res.cava.escavacao(), &format!("{rotulo} escavação"));
    let (terreno_final, _) = terreno_final_da_cava(&res.terreno, &res.cava).unwrap();
    aceita_pela_base(&terreno_final, &format!("{rotulo} terreno final"));
    res
}

/// Caso `.cava` com corte total conhecido (±0,01 m³).
fn caso_com_corte(rotulo: &str, texto: &str, corte_esperado: f64) {
    let res = caso_cava(rotulo, texto);
    let corte = res.relatorio.volumes.corte_total;
    assert!(
        (corte - corte_esperado).abs() <= TOLERANCIA_CORTE,
        "{rotulo}: corte total {corte} != {corte_esperado}"
    );
}

#[test]
fn a1_c_23_1_corte_e_aceite_pela_base() {
    // medido com o leque de 3° (16/12/2026); antes, leque pela flecha 0,05: 1488,994
    caso_com_corte("c_23_1", C_23_1, 1488.9666620839218);
}

// Parte 1b: leque a no máximo `passo`, +0,1012% (antes 1259,162).
#[test]
fn a2_c_23_15_corte_e_aceite_pela_base() {
    // medido com o leque de 3° (16/12/2026); antes, leque pela flecha 0,05: 1260,436078289209
    caso_com_corte("c_23_15", C_23_15, 1260.6299795262312);
}

#[test]
fn a3_c_23_7_corte_e_aceite_pela_base() {
    // medido com o leque de 3° (16/12/2026); antes, leque pela flecha 0,05: 1905,663
    caso_com_corte("c_23_7", C_23_7, 1905.8329991928044);
}

// Parte 1b: leque a no máximo `passo`, +0,1006% (antes 1603,972).
#[test]
fn a4_c_41_1_corte_e_aceite_pela_base() {
    // medido com o leque de 3° (16/12/2026); antes, leque pela flecha 0,05: 1605,5853282485396
    caso_com_corte("c_41_1", C_41_1, 1605.9029376440117);
}

#[test]
fn a5_c_41_22_corte_e_aceite_pela_base() {
    // medido com o leque de 3° (16/12/2026); antes, leque pela flecha 0,05: 2644,179
    caso_com_corte("c_41_22", C_41_22, 2644.0572470358425);
}

#[test]
fn a6_c_41_29_corte_e_aceite_pela_base() {
    // medido com o leque de 3° (16/12/2026); antes, leque pela flecha 0,05: 1296,246
    caso_com_corte("c_41_29", C_41_29, 1296.1866196116446);
}

/// Sem corte de referência: o caso calcula e as duas superfícies passam. Se der erro de cálculo,
/// o teste cai aqui e o caso vai para o relatório (regra 7 do briefing v2, parar).
#[test]
fn a7_area_inconsistente_calcula_e_aceita_pela_base() {
    let res = caso_cava("area_inconsistente", AREA_INCONSISTENTE);
    assert!(res.relatorio.volumes.corte_total.is_finite());
}

/// Lado de talude do caso UTM (o mesmo do E16 e do harness do revisor).
fn lado_utm() -> ParametrosLado {
    ParametrosLado {
        talude_rocha: Talude::novo(0.25, TipoTalude::Corte, Material::Rocha).unwrap(),
        bermas_rocha: Bermas::NENHUMA,
        largura_transicao: 0.5,
        talude_solo: Talude::novo(1.0, TipoTalude::Corte, Material::Solo).unwrap(),
        bermas_solo: Bermas::NENHUMA,
        talude_aterro: Talude::novo(1.5, TipoTalude::Aterro, Material::Solo).unwrap(),
    }
}

/// Terreno ou rocha plana `z` cobrindo `[x0, x1] x [y0, y1]` (globais), na `origem`.
fn plano_global(origem: Origem, z: f64, (x0, y0, x1, y1): (f64, f64, f64, f64)) -> Tin {
    let pts = [
        Ponto3::novo(x0, y0, z),
        Ponto3::novo(x1, y0, z),
        Ponto3::novo(x1, y1, z),
        Ponto3::novo(x0, y1, z),
    ];
    Tin::de_triangulos(origem, &pts, &[[0, 1, 2], [0, 2, 3]])
        .unwrap()
        .0
}

/// A8: três patamares girados em escala 0,3, deslocados de (500 000; 7 400 000), como o harness
/// `cava-lances/rev-1/harness/main.rs` (ângulos em radianos, patamares com cotas 0, 1 e −1). Flecha
/// 0,0005 e passo 2. A escavação tem de passar pela base na `origem` dada.
fn cava_utm_aceita_pela_base(origem: Origem, rotulo: &str) {
    const ESCALA: f64 = 0.3;
    const DX: f64 = 500_000.0;
    const DY: f64 = 7_400_000.0;
    // (cota, (x0, y0), largura, altura, ângulo) como no harness.
    type Patamar8 = (f64, (f64, f64), f64, f64, f64);
    let pats: [Patamar8; 3] = [
        (0.0, (0.0, 0.0), 180.0, 110.0, 0.3),
        (1.0, (90.0, 40.0), 150.0, 100.0, -0.2),
        (-1.0, (40.0, -30.0), 60.0, 50.0, 0.9),
    ];
    let mut patamares = Vec::new();
    let (mut xmin, mut ymin, mut xmax, mut ymax) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for (k, (z, (x0, y0), w, h, ang)) in pats.iter().enumerate() {
        let (c, s) = (ang.cos(), ang.sin());
        let mut vertices = Vec::new();
        for (u, w2) in [(0.0, 0.0), (*w, 0.0), (*w, *h), (0.0, *h)] {
            let (u, w2) = (u * ESCALA, w2 * ESCALA);
            let g = Ponto2::novo(
                x0 * ESCALA + c * u - s * w2 + DX,
                y0 * ESCALA + s * u + c * w2 + DY,
            );
            xmin = xmin.min(g.x);
            ymin = ymin.min(g.y);
            xmax = xmax.max(g.x);
            ymax = ymax.max(g.y);
            vertices.push(origem.para_local2(g));
        }
        patamares.push(Patamar::novo(format!("p{}", k + 1), vertices, *z));
    }
    let m = 200.0;
    let limites = (xmin - m, ymin - m, xmax + m, ymax + m);
    let terreno = plano_global(origem, 5.0, limites);
    let rocha = plano_global(origem, 1.5, limites);

    let mut par = ParametrosCava::com_talude(lado_utm());
    par.passo = 2.0;
    par.flecha = 0.0005;
    let cava = calcular_cava(&patamares, &terreno, Some(&rocha), &par).unwrap();
    aceita_pela_base(cava.escavacao(), &format!("A8 {rotulo} escavação"));
}

#[test]
fn a8_cava_utm_com_origem_zero_e_aceita_pela_base() {
    cava_utm_aceita_pela_base(Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap(), "origem zero");
}

#[test]
fn a8_cava_utm_com_origem_no_deslocamento_e_aceita_pela_base() {
    cava_utm_aceita_pela_base(
        Origem::nova(Ponto2::novo(500_000.0, 7_400_000.0)).unwrap(),
        "origem no deslocamento",
    );
}

const SOPA_S3723: &str = include_str!("../tests/dados/cava_malha/sopa_s3723_utm_invertido.txt");
const SOPA_S213: &str = include_str!("../tests/dados/cava_malha/sopa_s213_utm.txt");

/// Triângulos de um `.txt` de sopa: `TRI [(x, y, z), (x, y, z), (x, y, z)]` por linha.
fn sopa_de(texto: &str) -> Vec<[Ponto3; 3]> {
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

/// A sopa como `Tin` de origem zero, cada triângulo com os próprios três vértices (a sopa tem
/// sobreposições; o `Tin` só guarda os índices).
fn tin_da_sopa(texto: &str) -> Tin {
    let origem = Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap();
    let tris = sopa_de(texto);
    let pontos: Vec<Ponto3> = tris.iter().flatten().copied().collect();
    let faces: Vec<[u32; 3]> = (0..tris.len() as u32)
        .map(|t| [3 * t, 3 * t + 1, 3 * t + 2])
        .collect();
    Tin::de_triangulos(origem, &pontos, &faces).unwrap().0
}

/// A9: as sopas UTM s3723 (M10) e s213 (sonda de robustez, semente 213) como base de `colar`, com
/// uma escavação pequena no canto de máximo da sopa (fora dela, para não mudar a âncora: a âncora é
/// o mínimo de x e de y da soma, e a escavação fica acima e à direita). Assim a sopa crua chega à
/// malha refeita sem ser cortada, como na M10, e a saída tem de ser aceita pela base real. Quem mostra
/// a recusa sem o encaixe do vértice novo é a s213: a volta da âncora descarta um triângulo e deixa um
/// furo que a base recusa («the triangles overlap: their boundary cannot be filled»). A s3723 só cai
/// no M10 (passa pelo `colar` mesmo sem o encaixe). A base sobreposta é proposital: `colar` não corta
/// a base contra ela mesma. `juncoes_resolvidas > 0` confirma que houve partição ou cruzamento. Pela
/// envoltória, a mesma sopa é cortada antes e o caso não aparece (medido: passa mesmo sem o encaixe).
#[test]
fn a9_sopas_s3723_e_s213_utm_sao_aceitas_pela_base_real() {
    let origem = Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap();
    for (rotulo, texto) in [("s3723", SOPA_S3723), ("s213", SOPA_S213)] {
        let tris = sopa_de(texto);
        let (mx, my) = tris
            .iter()
            .flatten()
            .fold((f64::MIN, f64::MIN), |(a, b), p| (a.max(p.x), b.max(p.y)));
        let (x0, y0) = (mx + 100.0, my + 100.0);
        let escavacao = Tin::de_triangulos(
            origem,
            &[
                Ponto3::novo(x0, y0, 1.0),
                Ponto3::novo(x0 + 1.0, y0, 1.0),
                Ponto3::novo(x0, y0 + 1.0, 1.0),
            ],
            &[[0, 1, 2]],
        )
        .unwrap()
        .0;
        let (tin, av) = colar(&tin_da_sopa(texto), &escavacao).unwrap();
        assert!(av.juncoes_resolvidas > 0, "{rotulo}: {av:?}");
        aceita_pela_base(&tin, rotulo);
    }
}

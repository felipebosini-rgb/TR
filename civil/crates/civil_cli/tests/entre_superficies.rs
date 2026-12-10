//! Volume entre superfícies sobre um `Corredor` real (testes 3 — cena de corredor —, 9, 10, 11
//! e 12 do contrato do passo 3C2). Ficam aqui porque montar o corredor exige
//! `civil_alinhamento`, que `civil_volume` não pode usar. Resultado esperado à mão no
//! comentário de cada teste.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::f64::consts::FRAC_PI_2;

use civil_alinhamento::{EixoPlanta, ElementoPlanta, PerfilProjeto, Piv, estacas_de_calculo};
use civil_base::{Estaca, Material, Origem, Ponto2, Ponto3, Talude, TipoTalude, tol};
use civil_secao::{Bermas, Corredor, ParametrosLado, Revestimento, SecaoTipoCanal};
use civil_superficie::Tin;
use civil_volume::{
    AvisoEntreSuperficies, EntradaVolume, MetodoDeVolume, RelatorioEntreSuperficies,
    RelatorioVolume, SemissomaPorEstaca, entre_superficies,
};

fn origem() -> Origem {
    Origem::nova(Ponto2::novo(500_000.0, 7_000_000.0)).unwrap()
}

/// TIN em grade `n × n` sobre o quadrado de lado `2·meio` centrado na origem local, com cota
/// `f(x, y)` (coordenadas da cena) e os pontos levados à global por `tr`.
fn tin_em_grade(
    o: Origem,
    tr: &dyn Fn(Ponto2) -> Ponto2,
    meio: f64,
    n: usize,
    f: &dyn Fn(f64, f64) -> f64,
) -> Tin {
    let mut pts = Vec::new();
    for j in 0..=n {
        for i in 0..=n {
            let x = -meio + 2.0 * meio * i as f64 / n as f64;
            let y = -meio + 2.0 * meio * j as f64 / n as f64;
            let g = tr(Ponto2::novo(x, y));
            pts.push(Ponto3::novo(g.x, g.y, f(x, y)));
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
    Tin::de_triangulos(o, &pts, &faces).unwrap().0
}

/// Plano horizontal na cota `z`, com a origem padrão (cena = local).
fn plano(meio: f64, z: f64) -> Tin {
    let o = origem();
    tin_em_grade(o, &|p| o.para_global2(p), meio, 2, &|_, _| z)
}

fn lado(h_rocha: f64) -> ParametrosLado {
    ParametrosLado {
        talude_rocha: Talude::novo(h_rocha, TipoTalude::Corte, Material::Rocha).unwrap(),
        bermas_rocha: Bermas::NENHUMA,
        largura_transicao: 0.0,
        talude_solo: Talude::novo(1.0, TipoTalude::Corte, Material::Solo).unwrap(),
        bermas_solo: Bermas::NENHUMA,
        talude_aterro: Talude::novo(2.0, TipoTalude::Aterro, Material::Solo).unwrap(),
    }
}

fn revestimento() -> Revestimento {
    Revestimento {
        espessura_fundo: 0.5,
        espessura_taludes: 0.5,
        altura: 3.0,
        material: "concreto".to_owned(),
    }
}

fn perfil_horizontal(fim: f64, cota: f64) -> PerfilProjeto {
    PerfilProjeto::novo(vec![
        Piv {
            estaca: Estaca(0.0),
            cota,
            curva: None,
        },
        Piv {
            estaca: Estaca(fim),
            cota,
            curva: None,
        },
    ])
    .unwrap()
}

fn reta(a: Ponto2, b: Ponto2) -> EixoPlanta {
    EixoPlanta::novo(Estaca(0.0), vec![ElementoPlanta::Reta { a, b }])
        .unwrap()
        .0
}

fn confere(obtido: f64, esperado: f64, nome: &str) {
    assert!(
        tol::igual_relativa_teste(obtido, esperado),
        "{nome}: obtido {obtido}, esperado {esperado}"
    );
}

/// Folga, em m³, dos casos com a parede de 1 mm que a TIN dá ao trecho vertical
/// (`tol::DEGRAU_TIN`): t10, t11 e t15.
const FOLGA_TIN: f64 = 1e-3;
/// Folga do t14: além da parede de 1 mm, a triangulação da tira entre estacas dá 1/150 m³ a
/// mais (conta no próprio teste).
const FOLGA_T14: f64 = 1e-2;

/// Igualdade com folga absoluta, em m³, para volumes com a parede de 1 mm da TIN.
fn confere_com_folga(obtido: f64, esperado: f64, folga: f64, nome: &str) {
    assert!(
        (obtido - esperado).abs() <= folga,
        "{nome}: obtido {obtido}, esperado {esperado} (folga {folga})"
    );
}

fn semissoma(c: &Corredor) -> RelatorioVolume {
    SemissomaPorEstaca
        .calcular(&EntradaVolume::do_corredor(c).unwrap())
        .unwrap()
}

/// Corredor reto de 100 m para o norte (do ponto local (0, 0)), fundo na cota `fundo`,
/// b = 4, estacas a cada 20 m.
fn corredor_reto(
    terreno: &Tin,
    rocha: Option<&Tin>,
    fundo: f64,
    h_rocha: f64,
    rev: Option<Revestimento>,
) -> Corredor {
    let eixo = reta(Ponto2::novo(0.0, 0.0), Ponto2::novo(0.0, 100.0));
    let perfil = perfil_horizontal(100.0, fundo);
    let secao = SecaoTipoCanal::nova(4.0, lado(h_rocha), lado(h_rocha), rev, 100.0).unwrap();
    let estacas = estacas_de_calculo(&eixo, &perfil, 20.0).unwrap();
    Corredor::calcular(&eixo, &perfil, terreno, rocha, &secao, &estacas).unwrap()
}

fn relatorio(c: &Corredor, t: &Tin, r: Option<&Tin>) -> RelatorioEntreSuperficies {
    entre_superficies(c, t, r, &semissoma(c)).unwrap()
}

#[test]
fn t09_reto_sem_revestimento_tin_igual_a_semissoma() {
    // Terreno em 10, fundo em 4, b = 4, talude 1:1: seção de 6·4 + 6² = 60 m², eixo de 100 m:
    // semissoma = 6000 m³. A TIN de escavação entre seções iguais é um prisma exato: bruto =
    // 6000 m³, cunha 0 (sem revestimento), descontado = bruto.
    let t = plano(300.0, 10.0);
    let c = corredor_reto(&t, None, 4.0, 0.5, None);
    let r = relatorio(&c, &t, None);
    confere(r.semissoma.corte_total, 6000.0, "semissoma");
    confere(r.bruto.corte_total, 6000.0, "bruto");
    confere(r.bruto.corte_solo, 6000.0, "bruto solo");
    confere(
        r.descontado.corte_total,
        r.semissoma.corte_total,
        "descontado",
    );
    assert!(tol::nulo_volume(r.cunha.corte_total));
    assert!(tol::nulo_volume(r.bruto.aterro));
    assert_eq!(
        r.diferenca_relativa()[0].map(|x| x.abs() <= 1e-9),
        Some(true)
    );
    assert_eq!(r.diferenca_relativa()[2], None); // rocha nula na semissoma
    assert_eq!(r.diferenca_relativa()[3], None); // aterro nulo na semissoma
    assert_eq!(r.avisos, vec![AvisoEntreSuperficies::SemRocha]);

    // Aterro: fundo em 12 sobre terreno em 10 (H = 2), talude 2:1: trapézio de bases 4 e
    // 4 + 2·(2·2) = 12, altura 2: 16 m²; 100 m → 1600 m³ de aterro, pelos dois métodos.
    let c = corredor_reto(&t, None, 12.0, 0.5, None);
    let r = relatorio(&c, &t, None);
    confere(r.semissoma.aterro, 1600.0, "semissoma aterro");
    confere(r.bruto.aterro, 1600.0, "bruto aterro");
    confere(r.descontado.aterro, 1600.0, "descontado aterro");
    assert!(tol::nulo_volume(r.bruto.corte_total));
}

#[test]
fn t10_reto_com_revestimento_bruto_menos_cunha_igual_a_semissoma() {
    // Terreno em 10, fundo em 4, revestimento 0,5 até 3 m (topo em 7), talude 1:1 (θ = 45°):
    // cunha por lado = e²/sen 2θ = 0,25/1 = 0,25 m²; volume da cunha = 0,25 · 2 lados · 100 m
    // = 50 m³. A TIN (envoltória inferior) conta a seção mais a cunha, então bruto − cunha =
    // semissoma (área oficial × 100 m), exato com seção constante. Mais a parede de 1 mm do
    // trecho vertical 7 → 10 (h = 3, tol::DEGRAU_TIN): 2 lados · ½ · 0,001 · 3 · 100 = 0,30 m³,
    // que é do solo e entra no bruto e no descontado.
    let t = plano(300.0, 10.0);
    let c = corredor_reto(&t, None, 4.0, 0.5, Some(revestimento()));
    let r = relatorio(&c, &t, None);
    confere(r.cunha.corte_total, 50.0, "cunha");
    confere(r.cunha.corte_solo, 50.0, "cunha solo");
    assert!(tol::nulo_volume(r.cunha.corte_rocha));
    confere_com_folga(
        r.bruto.corte_total,
        r.semissoma.corte_total + 50.0 + 0.3,
        FOLGA_TIN,
        "bruto",
    );
    confere_com_folga(
        r.descontado.corte_total,
        r.semissoma.corte_total + 0.3,
        FOLGA_TIN,
        "descontado",
    );
    confere_com_folga(
        r.descontado.corte_solo,
        r.semissoma.corte_solo + 0.3,
        FOLGA_TIN,
        "descontado solo",
    );
    assert!(tol::nulo_volume(r.descontado.revestimento));
    assert!(r.semissoma.revestimento > 0.0);
    assert!(
        r.avisos
            .contains(&AvisoEntreSuperficies::RevestimentoSoNaSemissoma)
    );
    assert!(
        !r.avisos
            .iter()
            .any(|a| matches!(a, AvisoEntreSuperficies::MetodosDivergem { .. }))
    );
}

#[test]
fn t11_cunha_em_rocha_sai_da_coluna_rocha() {
    // Mesmo canal, com rocha horizontal em 9 (acima do topo do revestimento, 7, e abaixo do
    // terreno, 10). O talude em rocha é 0,5 H:1 V (tg θ = 2, sen 2θ = 2·2/(1 + 4) = 0,8): a
    // cunha, toda em rocha, vale e²/sen 2θ = 0,25/0,8 = 0,3125 m² por lado; volume =
    // 0,3125 · 2 · 100 = 62,5 m³, todo na coluna rocha. Descontado = semissoma por material.
    let t = plano(300.0, 10.0);
    let rocha = plano(300.0, 9.0);
    let c = corredor_reto(&t, Some(&rocha), 4.0, 0.5, Some(revestimento()));
    let r = relatorio(&c, &t, Some(&rocha));
    // Parede de 1 mm do trecho vertical 7 → 10 da TIN (tol::DEGRAU_TIN): em rocha, 7 → 9 (h = 2),
    // 2 · ½ · 0,001 · 2 · 100 = 0,20 m³. O trecho 9 → 10 (acima da rocha) não é parede: a linha
    // ali é o talude de solo 1:1, sem trecho vertical; então o total é +0,20 m³ e o solo, 0.
    confere(r.cunha.corte_total, 62.5, "cunha");
    confere(r.cunha.corte_rocha, 62.5, "cunha rocha");
    assert!(tol::nulo_volume(r.cunha.corte_solo));
    confere_com_folga(
        r.descontado.corte_rocha,
        r.semissoma.corte_rocha + 0.2,
        FOLGA_TIN,
        "rocha",
    );
    confere(r.descontado.corte_solo, r.semissoma.corte_solo, "solo");
    confere_com_folga(
        r.descontado.corte_total,
        r.semissoma.corte_total + 0.2,
        FOLGA_TIN,
        "total",
    );
    confere(
        r.bruto.corte_solo,
        r.semissoma.corte_solo,
        "solo bruto (cunha fora do solo)",
    );
    assert!(!r.avisos.contains(&AvisoEntreSuperficies::SemRocha));
    assert!(
        !r.avisos
            .iter()
            .any(|a| matches!(a, AvisoEntreSuperficies::AreaSemRocha { .. }))
    );
}

#[test]
fn t12_eixo_em_arco_pappus() {
    // Quarto de circunferência de raio R = 100 (comprimento 50π = 157,08 m), terreno em 10,
    // fundo em 4, seção de 60 m² simétrica: o centroide da seção fica no eixo (ρ̄ = R). Pappus:
    // V = A · ρ̄ · θ = 60 · 100 · π/2 = 9424,78 m³.
    //
    // A TIN liga seções radiais por cordas: cada ponto (ρ, z) da seção vai ao ponto
    // correspondente da seção seguinte por uma reta (as faces são trapézios planos, porque as
    // cordas de mesma cota são paralelas). Entre dois planos radiais a Δ, esse sólido tem
    // volume sen Δ · A · ρ̄ (no lugar de Δ · A · ρ̄): erro de corda relativo 1 − sen Δ/Δ ≈
    // Δ²/6. Com estacas a cada 10 m, Δ ≤ 0,1 rad: erro ≤ 0,01/6 = 1,67e-3. O teste confere
    // (1) a fórmula das cordas, Σ sen Δᵢ · 60 · 100, em 1e-9, e (2) Pappus dentro de 1,7e-3.
    let eixo = EixoPlanta::novo(
        Estaca(0.0),
        vec![ElementoPlanta::Arco {
            inicio: Ponto2::novo(0.0, 0.0),
            centro: Ponto2::novo(100.0, 0.0),
            fim: Ponto2::novo(100.0, 100.0),
            horario: true,
        }],
    )
    .unwrap()
    .0;
    let comprimento = 100.0 * FRAC_PI_2;
    let perfil = perfil_horizontal(comprimento, 4.0);
    let secao = SecaoTipoCanal::nova(4.0, lado(0.5), lado(0.5), None, 100.0).unwrap();
    let estacas = estacas_de_calculo(&eixo, &perfil, 10.0).unwrap();
    let t = plano(400.0, 10.0);
    let c = Corredor::calcular(&eixo, &perfil, &t, None, &secao, &estacas).unwrap();
    let r = relatorio(&c, &t, None);
    let cordas: f64 = estacas
        .windows(2)
        .map(|p| ((p[1].metros() - p[0].metros()) / 100.0).sin())
        .sum();
    confere(
        r.bruto.corte_total,
        60.0 * 100.0 * cordas,
        "fórmula das cordas",
    );
    let pappus = 60.0 * 100.0 * FRAC_PI_2;
    let erro = (r.bruto.corte_total - pappus).abs() / pappus;
    assert!(erro <= 1.7e-3, "erro de corda {erro}");
    assert!(
        erro > 1.0e-4,
        "a TIN tem de ficar abaixo de Pappus pela corda"
    );
    // A semissoma usa o comprimento do eixo (= Pappus aqui); a diferença de 1,7e-3 está dentro
    // da tolerância entre métodos (5e-3): sem aviso.
    confere(r.semissoma.corte_total, pappus, "semissoma");
    assert!(
        !r.avisos
            .iter()
            .any(|a| matches!(a, AvisoEntreSuperficies::MetodosDivergem { .. }))
    );
}

/// Lado com talude vertical em rocha e em solo, sem bermas, transição 0 e aterro 2:1.
fn lado_vertical() -> ParametrosLado {
    ParametrosLado {
        talude_rocha: Talude::novo(0.0, TipoTalude::Corte, Material::Rocha).unwrap(),
        bermas_rocha: Bermas::NENHUMA,
        largura_transicao: 0.0,
        talude_solo: Talude::novo(0.0, TipoTalude::Corte, Material::Solo).unwrap(),
        bermas_solo: Bermas::NENHUMA,
        talude_aterro: Talude::novo(2.0, TipoTalude::Aterro, Material::Solo).unwrap(),
    }
}

#[test]
fn t14_cunha_variavel_entre_estacas() {
    // Eixo reto para o norte (y), 0 a 100, estacas a cada 20, b = 4, talude vertical, fundo 4,
    // revestimento 0,5 até 3 (topo em 7). Terreno T = 10 + 0,02y; rocha R = 7,5 + 0,01y + 0,1x.
    // Cunha por lado = coluna x ∈ [2; 2,5] de 7 até T: 0,5·(T − 7) = 0,5·(3 + 0,02y).
    // Volume dos dois lados = ∫₀¹⁰⁰ (3 + 0,02y) dy = 300 + 100 = 400 m³ (exato: linear).
    // Parte em rocha: lado direito ∫₂^2,5 (R − 7) dx = 0,5·(0,5 + 0,01y) + 0,1125; lado
    // esquerdo 0,5·(0,5 + 0,01y) − 0,1125; soma (0,5 + 0,01y), ∫₀¹⁰⁰ = 50 + 50 = 100 m³.
    // Solo = 400 − 100 = 300 m³. Mutantes: retângulo à esquerda da cunha (M29) daria 380; o
    // retângulo na rocha (M30) daria 90; a rocha do lado direito em dobro (M31) daria 122,5.
    let o = origem();
    let t = tin_em_grade(o, &|p| o.para_global2(p), 300.0, 60, &|_, y| {
        10.0 + 0.02 * y
    });
    let rocha = tin_em_grade(o, &|p| o.para_global2(p), 300.0, 60, &|x, y| {
        7.5 + 0.01 * y + 0.1 * x
    });
    let eixo = reta(Ponto2::novo(0.0, 0.0), Ponto2::novo(0.0, 100.0));
    let perfil = perfil_horizontal(100.0, 4.0);
    let secao = SecaoTipoCanal::nova(
        4.0,
        lado_vertical(),
        lado_vertical(),
        Some(revestimento()),
        100.0,
    )
    .unwrap();
    let estacas = estacas_de_calculo(&eixo, &perfil, 20.0).unwrap();
    let c = Corredor::calcular(&eixo, &perfil, &t, Some(&rocha), &secao, &estacas).unwrap();
    let r = relatorio(&c, &t, Some(&rocha));
    confere(r.cunha.corte_total, 400.0, "cunha total");
    confere(r.cunha.corte_rocha, 100.0, "cunha rocha");
    confere(r.cunha.corte_solo, 300.0, "cunha solo");
    // Parede de 1 mm da TIN (tol::DEGRAU_TIN) nos trechos verticais do talude e do revestimento:
    // 3,5 → 7 e 7 → T, a cada x = 2 (um lado). Nos dois lados, 2 · ½ · 0,001 · média(T − 3,5) ·
    // 100 = 0,75 m³ (média(T − 3,5) = 7,5). A TIN liga as seções por diagonais entre estacas, e
    // isso dá mais 1/150 m³ (≈ 0,0067) ao total: a folga do teste é 1e-2.
    // A repartição solo/rocha não é prevista: a tira de 1 mm é um triângulo (largura 0 numa
    // ponta, 1 mm na outra) e o lado que anda muda de um lado para o outro, então a divisão não
    // segue a altura da parede (medido: rocha +0,275, solo +0,481). Confere-se só que cada
    // material fica entre 0 e o total, e que a soma dos dois é o total.
    confere_com_folga(
        r.descontado.corte_total,
        r.semissoma.corte_total + 0.75,
        FOLGA_T14,
        "descontado total",
    );
    let delta_rocha = r.descontado.corte_rocha - r.semissoma.corte_rocha;
    let delta_solo = r.descontado.corte_solo - r.semissoma.corte_solo;
    let delta_total = r.descontado.corte_total - r.semissoma.corte_total;
    assert!(
        (delta_rocha + delta_solo - delta_total).abs() <= 1e-6,
        "rocha {delta_rocha} + solo {delta_solo} != total {delta_total}"
    );
    assert!(
        (0.0..=0.75).contains(&delta_rocha),
        "delta rocha {delta_rocha}"
    );
    assert!(
        (0.0..=0.75).contains(&delta_solo),
        "delta solo {delta_solo}"
    );
}

#[test]
fn t15_rocha_com_outra_origem_so_em_y() {
    // Como t11, com a rocha (horizontal, em 9) carregada com origem (500 000; 7 001 000), que
    // difere da origem do terreno só em y (1000 m). Mesma rocha geométrica, então a cunha em
    // rocha é 62,5 (como t11) e o descontado em rocha é a semissoma em rocha. Mata o bug de
    // converter a origem só em x.
    let t = plano(300.0, 10.0);
    let o = origem();
    let o2 = Origem::nova(Ponto2::novo(500_000.0, 7_001_000.0)).unwrap();
    let rocha = tin_em_grade(o2, &|p| o.para_global2(p), 300.0, 2, &|_, _| 9.0);
    let c = corredor_reto(&t, Some(&rocha), 4.0, 0.5, Some(revestimento()));
    let r = relatorio(&c, &t, Some(&rocha));
    confere(r.cunha.corte_rocha, 62.5, "cunha rocha");
    // Parede de 1 mm em rocha (7 → 9, h = 2): +0,20 m³ (como t11).
    confere_com_folga(
        r.descontado.corte_rocha,
        r.semissoma.corte_rocha + 0.2,
        FOLGA_TIN,
        "rocha",
    );
}

/// Cena de corredor para as invariâncias: terreno inclinado z = 10 + 0,01u + 0,02v (u, v da
/// cena), eixo reto de (0, 0) a (0, 100) da cena, revestimento, rocha inclinada; tudo levado
/// por `tr` (cena → global) e com as origens dadas.
fn cena_de_corredor(
    tr: &dyn Fn(Ponto2) -> Ponto2,
    o_terreno: Origem,
    o_rocha: Origem,
) -> RelatorioEntreSuperficies {
    let t = tin_em_grade(o_terreno, tr, 300.0, 6, &|u, v| 10.0 + 0.01 * u + 0.02 * v);
    let rocha = tin_em_grade(o_rocha, tr, 300.0, 5, &|u, v| 8.0 - 0.01 * u + 0.025 * v);
    let local = |p: Ponto2| o_terreno.para_local2(tr(p));
    let eixo = reta(
        local(Ponto2::novo(0.0, 0.0)),
        local(Ponto2::novo(0.0, 100.0)),
    );
    let perfil = perfil_horizontal(100.0, 4.0);
    let secao =
        SecaoTipoCanal::nova(4.0, lado(0.5), lado(0.5), Some(revestimento()), 100.0).unwrap();
    let estacas = estacas_de_calculo(&eixo, &perfil, 20.0).unwrap();
    let c = Corredor::calcular(&eixo, &perfil, &t, Some(&rocha), &secao, &estacas).unwrap();
    relatorio(&c, &t, Some(&rocha))
}

fn mesmos(a: &RelatorioEntreSuperficies, b: &RelatorioEntreSuperficies, rel: f64) {
    let lista = |r: &RelatorioEntreSuperficies| {
        [
            r.bruto.corte_total,
            r.bruto.corte_rocha,
            r.bruto.corte_solo,
            r.bruto.aterro,
            r.bruto.area_escavacao,
            r.cunha.corte_total,
            r.cunha.corte_rocha,
            r.descontado.corte_total,
            r.semissoma.corte_total,
        ]
    };
    for (i, (x, y)) in lista(a).into_iter().zip(lista(b)).enumerate() {
        assert!(
            (x - y).abs() <= rel * x.abs().max(y.abs()) || (x.abs() <= 1e-9 && y.abs() <= 1e-9),
            "campo {i}: {x} contra {y}"
        );
    }
}

#[test]
fn t03_invariancias_na_cena_de_corredor() {
    // A cena do corredor (terreno e rocha inclinados, revestimento) deslocada para UTM
    // (x ≈ 7 500 000, y ≈ 300 000), girada de 37° em torno de (0, 0) da cena, e com a rocha em
    // outra origem: os mesmos volumes (1e-9 relativo; UTM: 1e-7). A rocha corta a cunha e o
    // canal (cota 8 − 0,01u + 0,025v contra o fundo em 4 e o topo do revestimento em 7).
    let o = origem();
    let base = cena_de_corredor(&|p| o.para_global2(p), o, o);
    assert!(base.bruto.corte_rocha > 0.0 && base.bruto.corte_solo > 0.0);
    assert!(base.cunha.corte_total > 0.0);
    let (s, c) = 37.0_f64.to_radians().sin_cos();
    let girar = move |p: Ponto2| Ponto2::novo(c * p.x - s * p.y, s * p.x + c * p.y);
    let girada = cena_de_corredor(&|p| o.para_global2(girar(p)), o, o);
    mesmos(&girada, &base, tol::RELATIVA_TESTE);
    let outra = Origem::nova(Ponto2::novo(501_000.0, 7_000_000.0)).unwrap();
    let rocha_outra = cena_de_corredor(&|p| o.para_global2(p), o, outra);
    mesmos(&rocha_outra, &base, tol::RELATIVA_TESTE);
    let utm = Origem::nova(Ponto2::novo(7_500_000.0, 300_000.0)).unwrap();
    let utm_rocha = Origem::nova(Ponto2::novo(7_499_000.0, 300_200.0)).unwrap();
    let em_utm = cena_de_corredor(&|p| utm.para_global2(girar(p)), utm, utm_rocha);
    mesmos(&em_utm, &base, 1e-7);
}

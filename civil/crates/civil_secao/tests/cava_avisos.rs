//! Avisos agregados por patamar da cava (`AvisoCava`): um aviso por tipo e por patamar,
//! com a quantidade de raios que deram aquele aviso, e o texto de cada aviso.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use civil_base::{Material, Origem, Ponto2, Ponto3, Talude, TipoTalude};
use civil_secao::{AvisoCava, Bermas, ParametrosCava, ParametrosLado, Patamar, calcular_cava};
use civil_superficie::Tin;

fn origem_zero() -> Origem {
    Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap()
}

fn p(x: f64, y: f64) -> Ponto2 {
    Ponto2::novo(x, y)
}

fn terreno_func(x0: f64, y0: f64, x1: f64, y1: f64, z: impl Fn(f64, f64) -> f64) -> Tin {
    let pts = [
        Ponto3::novo(x0, y0, z(x0, y0)),
        Ponto3::novo(x1, y0, z(x1, y0)),
        Ponto3::novo(x1, y1, z(x1, y1)),
        Ponto3::novo(x0, y1, z(x0, y1)),
    ];
    Tin::de_triangulos(origem_zero(), &pts, &[[0, 1, 2], [0, 2, 3]])
        .unwrap()
        .0
}

fn talude_1_para_1() -> ParametrosLado {
    ParametrosLado {
        talude_rocha: Talude::novo(1.0, TipoTalude::Corte, Material::Rocha).unwrap(),
        bermas_rocha: Bermas::NENHUMA,
        largura_transicao: 0.0,
        talude_solo: Talude::novo(1.0, TipoTalude::Corte, Material::Solo).unwrap(),
        bermas_solo: Bermas::NENHUMA,
        talude_aterro: Talude::novo(1.5, TipoTalude::Aterro, Material::Solo).unwrap(),
    }
}

fn ret(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Ponto2> {
    vec![p(x0, y0), p(x1, y0), p(x1, y1), p(x0, y1)]
}

#[test]
fn avisos_acima_do_terreno_saem_um_por_patamar_com_a_contagem_de_raios() {
    // Dois patamares inteiros acima do terreno (cota 0): um aviso para cada, na ordem dos patamares.
    let terreno = terreno_func(-50.0, -50.0, 70.0, 60.0, |_, _| 0.0);
    let pats = vec![
        Patamar::novo("a", ret(0.0, 0.0, 10.0, 10.0), 2.0),
        Patamar::novo("b", ret(20.0, 0.0, 30.0, 10.0), 3.0),
    ];
    let par = ParametrosCava::com_talude(talude_1_para_1());
    let cava = calcular_cava(&pats, &terreno, None, &par).unwrap();

    let raios_do = |k: usize| cava.raios().iter().filter(|r| r.patamar == k).count();
    let esperados = [
        AvisoCava::PatamarAcimaDoTerreno {
            patamar: 0,
            raios: raios_do(0),
        },
        AvisoCava::PatamarAcimaDoTerreno {
            patamar: 1,
            raios: raios_do(1),
        },
    ];
    assert_eq!(cava.avisos(), &esperados);
    assert!(raios_do(0) > 1 && raios_do(1) > 1);
}

#[test]
fn aviso_acima_do_terreno_parcial_conta_so_os_raios_acima() {
    // Terreno z = -3 + 0,5x: o patamar (cota 0) fica acima do terreno só em x < 6.
    let terreno = terreno_func(-50.0, -50.0, 80.0, 80.0, |x, _| -3.0 + 0.5 * x);
    let pats = vec![Patamar::novo("a", ret(0.0, 0.0, 20.0, 10.0), 0.0)];
    let mut par = ParametrosCava::com_talude(talude_1_para_1());
    par.passo = 2.0;
    let cava = calcular_cava(&pats, &terreno, None, &par).unwrap();

    let acima = cava.raios().iter().filter(|r| r.regime.is_none()).count();
    let avisos: Vec<AvisoCava> = cava
        .avisos()
        .iter()
        .copied()
        .filter(|a| matches!(a, AvisoCava::PatamarAcimaDoTerreno { .. }))
        .collect();
    assert_eq!(
        avisos,
        vec![AvisoCava::PatamarAcimaDoTerreno {
            patamar: 0,
            raios: acima
        }]
    );
    assert_eq!(acima, 12);
}

#[test]
fn texto_dos_avisos_de_patamar_com_contagem() {
    let a = AvisoCava::PatamarAcimaDoTerreno {
        patamar: 0,
        raios: 12,
    };
    assert_eq!(
        a.to_string(),
        "patamar 1 acima do terreno em 12 raio(s): talude não montado"
    );
    let b = AvisoCava::RochaAcimaDoTaludeEmSolo {
        patamar: 1,
        raios: 3,
    };
    assert_eq!(
        b.to_string(),
        "rocha acima do talude em solo no patamar 2 em 3 raio(s)"
    );
    let c = AvisoCava::FimDaCoberturaDaRocha {
        patamar: 0,
        raios: 1,
    };
    assert_eq!(
        c.to_string(),
        "fim da cobertura da rocha no patamar 1 em 1 raio(s)"
    );
}

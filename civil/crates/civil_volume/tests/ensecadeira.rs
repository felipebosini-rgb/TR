//! Testes unitários/integração de `civil_volume` para ensecadeira:
//! - T11 (semissoma em prisma reto de 100 m com áreas da seção T2);
//! - T12 (semissoma com crista inclinada de 10 a 11 em 100 m);
//! - Limpeza, trincheira, avisos (`UmaEstacaSo`, `DistanciaGrande`) e validações.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use civil_base::{ErroCivil, Estaca, Grandeza, Invalida, Ponto2};
use civil_secao::{
    CristaEnsecadeira, ParametrosEnsecadeira, PerfilTransversal, SecaoTipoEnsecadeira,
    TrincheiraEnsecadeira, ZonaEnsecadeira,
};
use civil_volume::{
    AreasSecaoEnsecadeira, AvisoVolume, EntradaVolumeEnsecadeira, MetodoVolume, SemissomaPorEstaca,
};

const TOL: f64 = 1e-6;

fn p(x: f64, y: f64) -> Ponto2 {
    Ponto2::novo(x, y)
}

fn perto(medido: f64, esperado: f64, rotulo: &str) {
    assert!(
        (medido - esperado).abs() <= TOL,
        "{rotulo}: medido = {medido:.9}, esperado = {esperado:.9}, diff = {:.3e}",
        (medido - esperado).abs()
    );
}

#[test]
fn t11_semissoma_prisma_reto_100m_secao_t2() {
    let tipo = SecaoTipoEnsecadeira::nova(ParametrosEnsecadeira {
        nome: "Ensecadeira T11".to_string(),
        crista: CristaEnsecadeira::CotaFixa(10.0),
        largura_crista: 6.0,
        afastamento_crista: 0.0,
        talude_montante: 2.0,
        talude_jusante: 1.5,
        material_casca: "enrocamento".to_string(),
        zonas: vec![ZonaEnsecadeira {
            nome: "nucleo".to_string(),
            material: "nucleo".to_string(),
            afastamento: 0.0,
            largura_topo: 3.0,
            rebaixo_topo: 0.0,
            talude_montante: 0.5,
            talude_jusante: 0.5,
        }],
        espessura_limpeza: 0.0,
        trincheira: None,
        faixa_busca: 200.0,
    })
    .unwrap();
    let perf = PerfilTransversal::novo(
        vec![p(-200.0, 0.0), p(200.0, 0.0)],
        vec![vec![p(-200.0, -3.5), p(200.0, -3.5)]],
    )
    .unwrap();

    let sec = tipo.montar(&perf, 10.0).unwrap();
    let materiais: Vec<String> = sec
        .areas_materiais()
        .iter()
        .map(|a| a.material.clone())
        .collect();
    let areas = AreasSecaoEnsecadeira {
        materiais: sec.areas_materiais().iter().map(|a| a.area).collect(),
        limpeza: sec.area_limpeza(),
        trincheira: sec.area_trincheira(),
    };

    let secoes: Vec<_> = [0.0, 20.0, 40.0, 60.0, 80.0, 100.0]
        .into_iter()
        .map(|s| (Estaca(s), areas.clone()))
        .collect();

    let entrada = EntradaVolumeEnsecadeira::nova(materiais, secoes).unwrap();
    let relatorio = SemissomaPorEstaca.calcular_ensecadeira(&entrada).unwrap();

    assert_eq!(relatorio.metodo, MetodoVolume::Semissoma);
    assert!(relatorio.avisos.is_empty());
    perto(relatorio.total_material("nucleo"), 8_000.0, "T11 núcleo");
    perto(
        relatorio.total_material("enrocamento"),
        15_500.0,
        "T11 casca",
    );
    perto(relatorio.total_aterro(), 23_500.0, "T11 aterro total");
    perto(relatorio.total_limpeza(), 0.0, "T11 limpeza");
    perto(relatorio.total_trincheira(), 0.0, "T11 trincheira");
}

#[test]
fn t12_semissoma_perfil_inclinado_10_a_11_em_100m() {
    let tipo = SecaoTipoEnsecadeira::nova(ParametrosEnsecadeira {
        nome: "Ensecadeira T12".to_string(),
        crista: CristaEnsecadeira::Perfil("CristaInclinada".to_string()),
        largura_crista: 6.0,
        afastamento_crista: 0.0,
        talude_montante: 2.0,
        talude_jusante: 1.5,
        material_casca: "enrocamento".to_string(),
        zonas: vec![],
        espessura_limpeza: 0.0,
        trincheira: None,
        faixa_busca: 200.0,
    })
    .unwrap();
    let perf = PerfilTransversal::novo(vec![p(-200.0, 0.0), p(200.0, 0.0)], vec![]).unwrap();

    let mut secoes = Vec::new();
    let mut soma_trapezios = 0.0;
    let mut anterior: Option<(f64, f64)> = None;
    for s in [0.0, 20.0, 40.0, 60.0, 80.0, 100.0] {
        let h = 10.0 + 0.01 * s;
        let sec = tipo.montar(&perf, h).unwrap();
        let a_esp = 6.0 * h + 1.75 * h * h;
        let a_med = sec.area_material("enrocamento");
        perto(a_med, a_esp, &format!("T12 área estaca {s}"));
        if let Some((s_ant, a_ant)) = anterior {
            soma_trapezios += 0.5 * (a_ant + a_esp) * (s - s_ant);
        }
        anterior = Some((s, a_esp));
        secoes.push((
            Estaca(s),
            AreasSecaoEnsecadeira {
                materiais: vec![a_med],
                limpeza: 0.0,
                trincheira: 0.0,
            },
        ));
    }

    let entrada = EntradaVolumeEnsecadeira::nova(vec!["enrocamento".to_string()], secoes).unwrap();
    let relatorio = SemissomaPorEstaca.calcular_ensecadeira(&entrada).unwrap();

    assert_eq!(relatorio.metodo, MetodoVolume::Semissoma);
    perto(
        relatorio.total_material("enrocamento"),
        soma_trapezios,
        "T12 semissoma vs trapézios",
    );
    perto(
        relatorio.total_material("enrocamento"),
        25_609.5,
        "T12 volume esperado",
    );
}

#[test]
fn volumes_com_limpeza_trincheira_e_avisos() {
    let tipo = SecaoTipoEnsecadeira::nova(ParametrosEnsecadeira {
        nome: "Ensecadeira T5".to_string(),
        crista: CristaEnsecadeira::CotaFixa(10.0),
        largura_crista: 6.0,
        afastamento_crista: 0.0,
        talude_montante: 2.0,
        talude_jusante: 1.5,
        material_casca: "enrocamento".to_string(),
        zonas: vec![ZonaEnsecadeira {
            nome: "nucleo".to_string(),
            material: "nucleo".to_string(),
            afastamento: 0.0,
            largura_topo: 3.0,
            rebaixo_topo: 0.0,
            talude_montante: 0.5,
            talude_jusante: 0.5,
        }],
        espessura_limpeza: 0.5,
        trincheira: Some(TrincheiraEnsecadeira {
            largura_fundo: 4.0,
            talude: 1.0,
            afastamento: 0.0,
            material: "nucleo".to_string(),
        }),
        faixa_busca: 200.0,
    })
    .unwrap();
    let perf = PerfilTransversal::novo(
        vec![p(-200.0, 0.0), p(200.0, 0.0)],
        vec![vec![p(-200.0, -3.5), p(200.0, -3.5)]],
    )
    .unwrap();
    let sec = tipo.montar(&perf, 10.0).unwrap();
    let areas = AreasSecaoEnsecadeira {
        materiais: vec![
            sec.area_material("nucleo"),
            sec.area_material("enrocamento"),
        ],
        limpeza: sec.area_limpeza(),
        trincheira: sec.area_trincheira(),
    };
    let mats = vec!["nucleo".to_string(), "enrocamento".to_string()];

    // Uma estaca só -> aviso UmaEstacaSo e volumes 0
    let uma =
        EntradaVolumeEnsecadeira::nova(mats.clone(), vec![(Estaca(0.0), areas.clone())]).unwrap();
    let rel_uma = SemissomaPorEstaca.calcular_ensecadeira(&uma).unwrap();
    assert!(matches!(
        rel_uma.avisos.as_slice(),
        [AvisoVolume::UmaEstacaSo]
    ));
    perto(rel_uma.total_aterro(), 0.0, "uma estaca só");

    // Vão grande -> aviso DistanciaGrande (distâncias: 10, 10, 100; mediana = 10; 100 > 4*10)
    let vao = EntradaVolumeEnsecadeira::nova(
        mats,
        vec![
            (Estaca(0.0), areas.clone()),
            (Estaca(10.0), areas.clone()),
            (Estaca(20.0), areas.clone()),
            (Estaca(120.0), areas),
        ],
    )
    .unwrap();
    let rel_vao = SemissomaPorEstaca.calcular_ensecadeira(&vao).unwrap();
    assert!(rel_vao
        .avisos
        .iter()
        .any(|a| matches!(a, AvisoVolume::DistanciaGrande { estaca } if (estaca.metros() - 120.0).abs() <= TOL)));
    perto(rel_vao.total_limpeza(), 21.375 * 120.0, "limpeza 120 m");
    perto(rel_vao.total_trincheira(), 21.0 * 120.0, "trincheira 120 m");
    perto(
        rel_vao.total_material("nucleo"),
        107.625 * 120.0,
        "núcleo 120 m",
    );

    // Entrada inválida: área negativa além da tolerância
    let err = EntradaVolumeEnsecadeira::nova(
        vec!["enrocamento".to_string()],
        vec![(
            Estaca(0.0),
            AreasSecaoEnsecadeira {
                materiais: vec![-1.0],
                limpeza: 0.0,
                trincheira: 0.0,
            },
        )],
    )
    .unwrap_err();
    assert_eq!(
        err,
        ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(Grandeza::Area))
    );
}

//! Testes de integração de volumes de barragem de aterro em `civil_volume`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use civil_base::{Estaca, Ponto2, tol};
use civil_secao::{
    BORDA_LIVRE_MIN_PADRAO, BermaTalude, CristaEnsecadeira, LadoBarragem, ParametrosBarragemAterro,
    PerfilTransversal, ProtecaoTalude, SecaoTipoBarragemAterro, TapeteDrenante,
    TrincheiraEnsecadeira, ZonaEnsecadeira, ZonaPolilinha,
};
use civil_volume::{AreasSecaoBarragemAterro, EntradaVolumeBarragemAterro, SemissomaPorEstaca};

#[test]
fn volume_barragem_conserva_soma_por_100m() {
    let perfil = PerfilTransversal::novo(
        vec![Ponto2::novo(-250.0, 0.0), Ponto2::novo(250.0, 0.0)],
        vec![vec![Ponto2::novo(-250.0, -3.5), Ponto2::novo(250.0, -3.5)]],
    )
    .unwrap();

    let secao_tipo = SecaoTipoBarragemAterro::nova(ParametrosBarragemAterro {
        nome: "Barragem Principal".to_owned(),
        crista: CristaEnsecadeira::CotaFixa(10.0),
        largura_crista: 6.0,
        afastamento_crista: 0.0,
        talude_montante: 2.0,
        talude_jusante: 1.5,
        material_casca: "enrocamento".to_owned(),
        zonas: vec![ZonaEnsecadeira {
            nome: "nucleo".to_owned(),
            material: "argila".to_owned(),
            afastamento: 0.0,
            largura_topo: 3.0,
            rebaixo_topo: 0.5,
            talude_montante: 0.5,
            talude_jusante: 0.5,
        }],
        zonas_polilinha: vec![ZonaPolilinha {
            nome: "filtro".to_owned(),
            material: "areia".to_owned(),
            pontos_xz: vec![
                Ponto2::novo(1.5, 0.0),
                Ponto2::novo(1.5, 9.5),
                Ponto2::novo(3.0, 9.5),
                Ponto2::novo(3.0, 0.0),
            ],
        }],
        espessura_limpeza: 0.5,
        trincheira: Some(TrincheiraEnsecadeira {
            largura_fundo: 4.0,
            talude: 1.0,
            afastamento: 0.0,
            material: "argila".to_owned(),
        }),
        bermas: vec![BermaTalude {
            lado: LadoBarragem::Jusante,
            cota: 5.0,
            largura: 3.0,
        }],
        protecoes: vec![ProtecaoTalude {
            lado: LadoBarragem::Montante,
            espessura: 0.8,
            cota_minima: 2.0,
            material: "rip_rap".to_owned(),
        }],
        tapete: Some(TapeteDrenante {
            x_inicio: 3.0,
            x_fim: 15.0,
            espessura: 0.6,
            material: "brita".to_owned(),
        }),
        na_max: Some(8.0),
        borda_livre_min: BORDA_LIVRE_MIN_PADRAO,
        faixa_busca: 200.0,
    })
    .unwrap();

    let sec = secao_tipo.montar_cota_fixa(&perfil).unwrap();
    let materiais: Vec<String> = sec
        .areas_materiais()
        .iter()
        .map(|a| a.material.clone())
        .collect();
    let areas = AreasSecaoBarragemAterro {
        materiais: sec.areas_materiais().iter().map(|a| a.area).collect(),
        limpeza: sec.area_limpeza(),
        trincheira: sec.area_trincheira(),
        tapete: sec.area_tapete(),
        protecao_montante: sec.area_protecao_montante(),
        protecao_jusante: sec.area_protecao_jusante(),
        casca: sec.area_casca(),
    };

    let entrada = EntradaVolumeBarragemAterro::nova(
        materiais,
        vec![
            (Estaca(0.0), areas.clone()),
            (Estaca(50.0), areas.clone()),
            (Estaca(100.0), areas),
        ],
    )
    .unwrap();
    let rel = SemissomaPorEstaca
        .calcular_barragem_aterro(&entrada)
        .unwrap();

    assert!((rel.total_limpeza() - sec.area_limpeza() * 100.0).abs() <= tol::VOLUME);
    assert!((rel.total_trincheira() - sec.area_trincheira() * 100.0).abs() <= tol::VOLUME);
    assert!((rel.total_tapete() - sec.area_tapete() * 100.0).abs() <= tol::VOLUME);
    assert!(
        (rel.total_protecao_montante() - sec.area_protecao_montante() * 100.0).abs() <= tol::VOLUME
    );
    assert!((rel.total_casca() - sec.area_casca() * 100.0).abs() <= tol::VOLUME);
    assert!((rel.total_aterro() - sec.area_aterro_total() * 100.0).abs() <= tol::VOLUME);
    assert!(
        (rel.total_material("areia") - sec.area_material("areia") * 100.0).abs() <= tol::VOLUME
    );
}

#[test]
fn a9_volume_por_categoria() {
    // Conta a mao: materiais 0,5x(10+20)x10 = 150; tapete 0,5x(2+4)x10 = 30;
    // prot. montante 0,5x(1+1)x10 = 10; prot. jusante 0,5x(1+3)x10 = 20; casca 150.
    let area =
        |material: f64, tapete: f64, pm: f64, pj: f64, casca: f64| AreasSecaoBarragemAterro {
            materiais: vec![material],
            limpeza: 0.0,
            trincheira: 0.0,
            tapete,
            protecao_montante: pm,
            protecao_jusante: pj,
            casca,
        };
    let entrada = EntradaVolumeBarragemAterro::nova(
        vec!["casca".to_owned()],
        vec![
            (Estaca(0.0), area(10.0, 2.0, 1.0, 1.0, 10.0)),
            (Estaca(10.0), area(20.0, 4.0, 1.0, 3.0, 20.0)),
        ],
    )
    .unwrap();
    let rel = SemissomaPorEstaca
        .calcular_barragem_aterro(&entrada)
        .unwrap();
    assert!((rel.total_material("casca") - 150.0).abs() <= 1e-9);
    assert!((rel.total_tapete() - 30.0).abs() <= 1e-9);
    assert!((rel.total_protecao_montante() - 10.0).abs() <= 1e-9);
    assert!((rel.total_protecao_jusante() - 20.0).abs() <= 1e-9);
    assert!((rel.total_casca() - 150.0).abs() <= 1e-9);
}

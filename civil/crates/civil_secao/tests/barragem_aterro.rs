//! Testes de integração da barragem de aterro em `civil_secao`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use civil_alinhamento::{EixoPlanta, ElementoPlanta};
use civil_base::{ErroCivil, Estaca, Invalida, Origem, Ponto2, Ponto3, tol};
use civil_secao::{
    AvisoBarragemAterro, BORDA_LIVRE_MIN_PADRAO, BermaTalude, CorredorBarragemAterro,
    CristaEnsecadeira, LadoBarragem, ParametrosBarragemAterro, ParametrosEnsecadeira,
    PerfilTransversal, ProtecaoTalude, SecaoTipoBarragemAterro, SecaoTipoEnsecadeira,
    TapeteDrenante, TrincheiraEnsecadeira, ZonaEnsecadeira, ZonaPolilinha,
};
use civil_superficie::Tin;

fn perfil_plano(z_terreno: f64, z_rocha: Option<f64>) -> PerfilTransversal {
    let terreno = vec![
        Ponto2::novo(-80.0, z_terreno),
        Ponto2::novo(80.0, z_terreno),
    ];
    let rocha = match z_rocha {
        Some(zr) => vec![vec![Ponto2::novo(-80.0, zr), Ponto2::novo(80.0, zr)]],
        None => Vec::new(),
    };
    PerfilTransversal::novo(terreno, rocha).unwrap()
}

fn params_base_t1() -> ParametrosBarragemAterro {
    ParametrosBarragemAterro {
        nome: "barragem_t1".to_owned(),
        crista: CristaEnsecadeira::CotaFixa(10.0),
        largura_crista: 6.0,
        afastamento_crista: 0.0,
        talude_montante: 2.0,
        talude_jusante: 1.5,
        material_casca: "enrocamento".to_owned(),
        zonas: Vec::new(),
        zonas_polilinha: Vec::new(),
        espessura_limpeza: 0.0,
        trincheira: None,
        bermas: Vec::new(),
        protecoes: Vec::new(),
        tapete: None,
        na_max: None,
        borda_livre_min: BORDA_LIVRE_MIN_PADRAO,
        faixa_busca: 200.0,
    }
}

#[test]
fn regressao_t1_identica_a_ensecadeira() {
    let perfil = perfil_plano(0.0, Some(-3.5));

    let ens = SecaoTipoEnsecadeira::nova(ParametrosEnsecadeira {
        nome: "ens_t1".to_owned(),
        crista: CristaEnsecadeira::CotaFixa(10.0),
        largura_crista: 6.0,
        afastamento_crista: 0.0,
        talude_montante: 2.0,
        talude_jusante: 1.5,
        material_casca: "enrocamento".to_owned(),
        zonas: Vec::new(),
        espessura_limpeza: 0.0,
        trincheira: None,
        faixa_busca: 200.0,
    })
    .unwrap();
    let se = ens.montar_cota_fixa(&perfil).unwrap();

    let bar = SecaoTipoBarragemAterro::nova(params_base_t1()).unwrap();
    let sb = bar.montar_cota_fixa(&perfil).unwrap();

    assert!(!sb.vazia());
    assert!((se.area_aterro_total() - 235.0).abs() <= 1e-9);
    assert!((sb.area_aterro_total() - 235.0).abs() <= 1e-9);
    assert!((sb.area_aterro_total() - se.area_aterro_total()).abs() <= 1e-12);
    assert!((sb.area_macico_total() - se.area_aterro_total()).abs() <= 1e-12);
    assert!((sb.area_casca() - se.area_material("enrocamento")).abs() <= 1e-12);
    assert!((sb.area_limpeza() - se.area_limpeza()).abs() <= 1e-12);
    assert!((sb.area_trincheira() - se.area_trincheira()).abs() <= 1e-12);
    assert!(sb.avisos().is_empty());
}

#[test]
fn gabarito_berma_3m_cota_5_leva_t1_para_250_m2() {
    let perfil = perfil_plano(0.0, Some(-3.5));
    let mut p = params_base_t1();
    p.bermas.push(BermaTalude {
        lado: LadoBarragem::Jusante,
        cota: 5.0,
        largura: 3.0,
    });
    let bar = SecaoTipoBarragemAterro::nova(p).unwrap();
    let sec = bar.montar_cota_fixa(&perfil).unwrap();

    // 235,000 + 3,0 * 5,0 = 250,000 m²
    assert!(
        (sec.area_aterro_total() - 250.0).abs() <= 1e-6,
        "esperado 250,000 m², obtido {}",
        sec.area_aterro_total()
    );
    assert!((sec.area_macico_total() - 250.0).abs() <= 1e-6);
    assert!((sec.pe_montante().unwrap().x - (-23.0)).abs() <= tol::COMPRIMENTO);
    assert!((sec.pe_jusante().unwrap().x - 21.0).abs() <= tol::COMPRIMENTO);
}

#[test]
fn barragem_completa_polilinha_tapete_protecao_conservacao_e_borda_livre() {
    let perfil = perfil_plano(0.0, Some(-3.5));

    let mut p = params_base_t1();
    p.espessura_limpeza = 0.5;
    p.zonas.push(ZonaEnsecadeira {
        nome: "nucleo".to_owned(),
        material: "argila".to_owned(),
        afastamento: 0.0,
        largura_topo: 3.0,
        rebaixo_topo: 0.5,
        talude_montante: 0.5,
        talude_jusante: 0.5,
    });
    p.zonas_polilinha.push(ZonaPolilinha {
        nome: "filtro_chamine".to_owned(),
        material: "areia_filtro".to_owned(),
        pontos_xz: vec![
            Ponto2::novo(1.5, 0.0),
            Ponto2::novo(1.5, 9.5),
            Ponto2::novo(3.0, 9.5),
            Ponto2::novo(3.0, 0.0),
        ],
    });
    p.trincheira = Some(TrincheiraEnsecadeira {
        largura_fundo: 4.0,
        talude: 1.0,
        afastamento: 0.0,
        material: "argila".to_owned(),
    });
    p.bermas.push(BermaTalude {
        lado: LadoBarragem::Jusante,
        cota: 5.0,
        largura: 3.0,
    });
    p.protecoes.push(ProtecaoTalude {
        lado: LadoBarragem::Montante,
        espessura_vertical: 0.8,
        cota_minima: 2.0,
        material: "rip_rap".to_owned(),
    });
    p.tapete = Some(TapeteDrenante {
        x_inicio: 3.0,
        x_fim: 15.0,
        espessura: 0.6,
        material: "brita_dreno".to_owned(),
    });
    p.na_max = Some(9.0);
    p.borda_livre_min = 1.5;

    let bar = SecaoTipoBarragemAterro::nova(p.clone()).unwrap();
    let sec = bar.montar_cota_fixa(&perfil).unwrap();

    // Conservação da soma acima da linha de limpeza:
    // tapete + nucleo + filtro + protecao_m + protecao_j + casca == area_macico_total
    let a_tapete = sec.area_tapete();
    let a_filtro = sec.area_material("areia_filtro");
    let a_prot_m = sec.area_protecao_montante();
    let a_prot_j = sec.area_protecao_jusante();
    let a_casca = sec.area_casca();
    let a_nucleo_e_tr = sec.area_material("argila");
    let a_trincheira = sec.area_trincheira();
    let a_nucleo = a_nucleo_e_tr - a_trincheira;

    assert!(sec.area_limpeza() > 0.0);
    assert!(a_trincheira > 0.0);
    assert!(a_tapete > 0.0);
    assert!(a_nucleo > 0.0);
    assert!(a_filtro > 0.0);
    assert!(a_prot_m > 0.0);
    assert!((a_prot_j - 0.0).abs() <= 1e-12);
    assert!(a_casca > 0.0);

    let soma_macico = a_tapete + a_nucleo + a_filtro + a_prot_m + a_prot_j + a_casca;
    assert!(
        (soma_macico - sec.area_macico_total()).abs() <= tol::AREA,
        "soma={soma_macico}, area_macico_total={}",
        sec.area_macico_total()
    );
    assert!(
        (sec.area_aterro_total() - (sec.area_macico_total() + a_trincheira)).abs() <= tol::AREA
    );

    // Borda livre: 10.0 - 9.0 = 1.0 < 1.5 -> deve disparar aviso
    assert_eq!(sec.borda_livre(), Some(1.0));
    assert!(sec.avisos().iter().any(|a| matches!(
        a,
        AvisoBarragemAterro::BordaLivreInsuficiente {
            borda_livre,
            minima
        } if (*borda_livre - 1.0).abs() <= 1e-9 && (*minima - 1.5).abs() <= 1e-9
    )));

    // Com NA máximo = 8.0 (borda livre = 2.0 >= 1.5) -> sem aviso de borda livre
    p.na_max = Some(8.0);
    let bar_ok = SecaoTipoBarragemAterro::nova(p).unwrap();
    let sec_ok = bar_ok.montar_cota_fixa(&perfil).unwrap();
    assert_eq!(sec_ok.borda_livre(), Some(2.0));
    assert!(
        !sec_ok
            .avisos()
            .iter()
            .any(|a| matches!(a, AvisoBarragemAterro::BordaLivreInsuficiente { .. }))
    );
}

#[test]
fn validacoes_e_corredor_barragem() {
    // Berma com largura zero deve falhar
    let mut p_bad = params_base_t1();
    p_bad.bermas.push(BermaTalude {
        lado: LadoBarragem::Montante,
        cota: 5.0,
        largura: 0.0,
    });
    assert!(matches!(
        SecaoTipoBarragemAterro::nova(p_bad),
        Err(ErroCivil::EntradaInvalida(Invalida::NaoPositivo(_)))
    ));

    // Tapete com x_fim <= x_inicio deve falhar
    let mut p_tap = params_base_t1();
    p_tap.tapete = Some(TapeteDrenante {
        x_inicio: 5.0,
        x_fim: 5.0,
        espessura: 0.5,
        material: "areia".to_owned(),
    });
    assert!(matches!(
        SecaoTipoBarragemAterro::nova(p_tap),
        Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(_)))
    ));

    // Corredor ao longo de eixo reto
    let (eixo, _) = EixoPlanta::novo(
        Estaca(0.0),
        vec![ElementoPlanta::Reta {
            a: Ponto2::novo(0.0, 0.0),
            b: Ponto2::novo(0.0, 40.0),
        }],
    )
    .unwrap();
    let o = Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap();
    let pts_t = vec![
        Ponto3::novo(-250.0, -50.0, 0.0),
        Ponto3::novo(250.0, -50.0, 0.0),
        Ponto3::novo(250.0, 100.0, 0.0),
        Ponto3::novo(-250.0, 100.0, 0.0),
    ];
    let tris = vec![[0, 1, 2], [0, 2, 3]];
    let tin_t = Tin::de_triangulos(o, &pts_t, &tris).unwrap().0;

    let mut p = params_base_t1();
    p.bermas.push(BermaTalude {
        lado: LadoBarragem::Jusante,
        cota: 5.0,
        largura: 3.0,
    });
    let bar = SecaoTipoBarragemAterro::nova(p).unwrap();
    let corredor = CorredorBarragemAterro::calcular(
        &eixo,
        None::<&civil_alinhamento::PerfilProjeto>,
        &tin_t,
        None,
        &bar,
        &[Estaca(0.0), Estaca(20.0), Estaca(40.0)],
    )
    .unwrap();
    assert_eq!(corredor.secoes().len(), 3);
    for s in corredor.secoes() {
        assert!((s.secao.area_aterro_total() - 250.0).abs() <= 1e-6);
    }
}

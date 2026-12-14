//! Testes de integração da barragem de aterro em `civil_secao`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use civil_alinhamento::{EixoPlanta, ElementoPlanta, PerfilProjeto, Piv};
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
        espessura: 0.8,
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

fn perfil_amplo(z_terreno: f64, rocha: Option<(f64, f64)>) -> PerfilTransversal {
    let terreno = vec![
        Ponto2::novo(-100.0, z_terreno),
        Ponto2::novo(100.0, z_terreno),
    ];
    let rochas = match rocha {
        Some((za, zb)) => vec![vec![Ponto2::novo(-100.0, za), Ponto2::novo(100.0, zb)]],
        None => Vec::new(),
    };
    PerfilTransversal::novo(terreno, rochas).unwrap()
}

fn polilinha(nome: &str, material: &str, pts: &[(f64, f64)]) -> ZonaPolilinha {
    ZonaPolilinha {
        nome: nome.to_owned(),
        material: material.to_owned(),
        pontos_xz: pts.iter().map(|&(x, z)| Ponto2::novo(x, z)).collect(),
    }
}

fn tapete(x_inicio: f64, x_fim: f64, espessura: f64, material: &str) -> TapeteDrenante {
    TapeteDrenante {
        x_inicio,
        x_fim,
        espessura,
        material: material.to_owned(),
    }
}

#[test]
fn a1_tapete_com_quebra_de_zl_no_talude() {
    // Conta a mao: tapete = 0,5x12 + 0,5x8,75 + 0,5x0,75x0,5 = 10,5625 m2.
    let perfil = perfil_amplo(0.0, Some((2.3, -3.7)));
    let mut p = params_base_t1();
    p.espessura_limpeza = 1.0;
    p.tapete = Some(tapete(-2.0, 30.0, 0.5, "dreno"));
    let sec = SecaoTipoBarragemAterro::nova(p)
        .unwrap()
        .montar_cota_fixa(&perfil)
        .unwrap();
    assert!(
        (sec.area_tapete() - 10.5625).abs() <= 1e-9,
        "tapete = {:.12}",
        sec.area_tapete()
    );
    assert!(
        (sec.area_casca() - 249.852_594_339_623).abs() <= 1e-6,
        "casca = {:.12}",
        sec.area_casca()
    );
    assert!((sec.pe_jusante().unwrap().x - 19.5).abs() <= 1e-9);
}

#[test]
fn a2_berma_de_montante() {
    let perfil = perfil_plano(0.0, Some(-3.5));
    let mut p = params_base_t1();
    p.bermas.push(BermaTalude {
        lado: LadoBarragem::Montante,
        cota: 5.0,
        largura: 4.0,
    });
    let sec = SecaoTipoBarragemAterro::nova(p)
        .unwrap()
        .montar_cota_fixa(&perfil)
        .unwrap();
    // 235 + 4 x 5 = 255 m2; pe de montante: -3 - 2x10 (ate cota 5) - 4 - 2x5 = -27
    assert!((sec.area_aterro_total() - 255.0).abs() <= 1e-9);
    assert!((sec.pe_montante().unwrap().x - (-27.0)).abs() <= 1e-9);
}

#[test]
fn a3a_tapete_dentro_do_macico() {
    let perfil = perfil_plano(0.0, Some(-3.5));
    let mut p = params_base_t1();
    p.tapete = Some(tapete(3.0, 15.0, 0.5, "dreno"));
    let sec = SecaoTipoBarragemAterro::nova(p)
        .unwrap()
        .montar_cota_fixa(&perfil)
        .unwrap();
    assert!((sec.area_tapete() - 6.0).abs() <= 1e-9);
    assert!((sec.area_casca() - 229.0).abs() <= 1e-9);
}

#[test]
fn a3b_tapete_cortado_pelo_talude() {
    // 0,5x14,25 + 0,5x0,75x0,5 = 7,3125 m2
    let perfil = perfil_plano(0.0, Some(-3.5));
    let mut p = params_base_t1();
    p.tapete = Some(tapete(3.0, 20.0, 0.5, "dreno"));
    let sec = SecaoTipoBarragemAterro::nova(p)
        .unwrap()
        .montar_cota_fixa(&perfil)
        .unwrap();
    assert!((sec.area_tapete() - 7.3125).abs() <= 1e-9);
    assert!((sec.area_casca() - 227.6875).abs() <= 1e-9);
}

#[test]
fn a4a_polilinha_inclinada() {
    // Triangulo: base 4, altura 8 -> 16 m2
    let perfil = perfil_plano(0.0, Some(-3.5));
    let mut p = params_base_t1();
    p.zonas_polilinha
        .push(polilinha("filtro", "filtro", &[(-2.0, 0.0), (2.0, 8.0)]));
    let sec = SecaoTipoBarragemAterro::nova(p)
        .unwrap()
        .montar_cota_fixa(&perfil)
        .unwrap();
    assert!((sec.area_material("filtro") - 16.0).abs() <= 1e-9);
    assert!((sec.area_casca() - 219.0).abs() <= 1e-9);
}

#[test]
fn a4b_polilinha_cortada_pelo_talude() {
    // 46,08 + 21,12 = 67,2 m2
    let perfil = perfil_plano(0.0, Some(-3.5));
    let mut p = params_base_t1();
    p.zonas_polilinha
        .push(polilinha("filtro", "filtro", &[(-6.0, 0.0), (6.0, 12.0)]));
    let sec = SecaoTipoBarragemAterro::nova(p)
        .unwrap()
        .montar_cota_fixa(&perfil)
        .unwrap();
    assert!((sec.area_material("filtro") - 67.2).abs() <= 1e-9);
    assert!((sec.area_casca() - 167.8).abs() <= 1e-9);
}

#[test]
fn a4c_polilinha_digitada_da_direita_para_a_esquerda() {
    let perfil = perfil_plano(0.0, Some(-3.5));
    let mut p = params_base_t1();
    p.zonas_polilinha
        .push(polilinha("filtro", "filtro", &[(2.0, 8.0), (-2.0, 0.0)]));
    let sec = SecaoTipoBarragemAterro::nova(p)
        .unwrap()
        .montar_cota_fixa(&perfil)
        .unwrap();
    assert!((sec.area_material("filtro") - 16.0).abs() <= 1e-9);
}

#[test]
fn a4d_polilinha_fechada_recusada() {
    let mut p = params_base_t1();
    p.zonas_polilinha.push(polilinha(
        "filtro",
        "filtro",
        &[(2.0, 0.0), (3.0, 0.0), (7.0, 8.0), (6.0, 8.0)],
    ));
    assert!(matches!(
        SecaoTipoBarragemAterro::nova(p),
        Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(_)))
    ));
}

#[test]
fn a4e_chamine_vertical_aceita() {
    let mut p = params_base_t1();
    p.zonas_polilinha.push(polilinha(
        "chamine",
        "filtro",
        &[(1.5, 0.0), (1.5, 9.5), (3.0, 9.5), (3.0, 0.0)],
    ));
    assert!(SecaoTipoBarragemAterro::nova(p).is_ok());
}

#[test]
fn a5_borda_livre_na_igualdade_nao_avisa() {
    let perfil = perfil_plano(0.0, Some(-3.5));
    let mut p = params_base_t1();
    p.na_max = Some(8.5);
    p.borda_livre_min = 1.5;
    let sec = SecaoTipoBarragemAterro::nova(p)
        .unwrap()
        .montar_cota_fixa(&perfil)
        .unwrap();
    assert_eq!(sec.borda_livre(), Some(1.5));
    assert!(
        !sec.avisos()
            .iter()
            .any(|a| matches!(a, AvisoBarragemAterro::BordaLivreInsuficiente { .. }))
    );
}

#[test]
fn a6_contorno_externo_com_berma() {
    let perfil = perfil_plano(0.0, Some(-3.5));
    let mut p = params_base_t1();
    p.bermas.push(BermaTalude {
        lado: LadoBarragem::Jusante,
        cota: 5.0,
        largura: 3.0,
    });
    let sec = SecaoTipoBarragemAterro::nova(p)
        .unwrap()
        .montar_cota_fixa(&perfil)
        .unwrap();
    let esperado = [
        (-23.0, 0.0),
        (-3.0, 10.0),
        (3.0, 10.0),
        (10.5, 5.0),
        (13.5, 5.0),
        (21.0, 0.0),
    ];
    let obtido = sec.contorno_externo();
    assert_eq!(obtido.len(), esperado.len());
    for (o, (ex, ez)) in obtido.iter().zip(esperado) {
        assert!((o.x - ex).abs() <= 1e-9, "x {} != {ex}", o.x);
        assert!((o.y - ez).abs() <= 1e-9, "z {} != {ez}", o.y);
    }
}

#[test]
fn a7_corredor_com_crista_por_perfil() {
    let (eixo, _) = EixoPlanta::novo(
        Estaca(0.0),
        vec![ElementoPlanta::Reta {
            a: Ponto2::novo(0.0, 0.0),
            b: Ponto2::novo(0.0, 40.0),
        }],
    )
    .unwrap();
    let pts_t = vec![
        Ponto3::novo(-250.0, -50.0, 0.0),
        Ponto3::novo(250.0, -50.0, 0.0),
        Ponto3::novo(250.0, 100.0, 0.0),
        Ponto3::novo(-250.0, 100.0, 0.0),
    ];
    let tin_t = Tin::de_triangulos(
        Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap(),
        &pts_t,
        &[[0, 1, 2], [0, 2, 3]],
    )
    .unwrap()
    .0;
    let perfil_proj = PerfilProjeto::novo(vec![
        Piv {
            estaca: Estaca(0.0),
            cota: 10.0,
            curva: None,
        },
        Piv {
            estaca: Estaca(40.0),
            cota: 12.0,
            curva: None,
        },
    ])
    .unwrap();
    let mut p = params_base_t1();
    p.crista = CristaEnsecadeira::Perfil("crista".to_owned());
    let bar = SecaoTipoBarragemAterro::nova(p).unwrap();
    let corredor = CorredorBarragemAterro::calcular(
        &eixo,
        Some(&perfil_proj),
        &tin_t,
        None,
        &bar,
        &[Estaca(0.0), Estaca(20.0), Estaca(40.0)],
    )
    .unwrap();
    let areas: Vec<f64> = corredor
        .secoes()
        .iter()
        .map(|s| s.secao.area_aterro_total())
        .collect();
    // Trapezio com crista 6 m: cota 10 -> 235; 11 -> 277,75; 12 -> 324
    assert_eq!(areas.len(), 3);
    assert!((areas[0] - 235.0).abs() <= 1e-6, "{}", areas[0]);
    assert!((areas[1] - 277.75).abs() <= 1e-6, "{}", areas[1]);
    assert!((areas[2] - 324.0).abs() <= 1e-6, "{}", areas[2]);
}

#[test]
fn a8_bermas_limite_e_sobreposicao() {
    let mut p_lim = params_base_t1();
    for k in 1..=7 {
        p_lim.bermas.push(BermaTalude {
            lado: LadoBarragem::Jusante,
            cota: f64::from(k),
            largura: 1.0,
        });
    }
    assert!(matches!(
        SecaoTipoBarragemAterro::nova(p_lim),
        Err(ErroCivil::EntradaInvalida(Invalida::LimiteExcedido))
    ));

    let mut p_sob = params_base_t1();
    for _ in 0..2 {
        p_sob.bermas.push(BermaTalude {
            lado: LadoBarragem::Jusante,
            cota: 5.0,
            largura: 1.0,
        });
    }
    assert!(matches!(
        SecaoTipoBarragemAterro::nova(p_sob),
        Err(ErroCivil::EntradaInvalida(Invalida::TrechosSobrepostos))
    ));

    let perfil = perfil_plano(0.0, Some(-3.5));
    let mut p_crista = params_base_t1();
    p_crista.bermas.push(BermaTalude {
        lado: LadoBarragem::Jusante,
        cota: 10.0,
        largura: 3.0,
    });
    let sec = SecaoTipoBarragemAterro::nova(p_crista)
        .unwrap()
        .montar_cota_fixa(&perfil)
        .unwrap();
    assert!((sec.area_aterro_total() - 235.0).abs() <= 1e-9);
    assert!(sec.avisos().iter().any(|a| matches!(
        a,
        AvisoBarragemAterro::BermaNaCristaOuAcima {
            lado: LadoBarragem::Jusante,
            cota
        } if (*cota - 10.0).abs() <= 1e-12
    )));
}

#[test]
fn a10_protecao_com_espessura_zero_recusada() {
    let mut p = params_base_t1();
    p.protecoes.push(ProtecaoTalude {
        lado: LadoBarragem::Montante,
        espessura: 0.0,
        cota_minima: 2.0,
        material: "rip_rap".to_owned(),
    });
    assert!(matches!(
        SecaoTipoBarragemAterro::nova(p),
        Err(ErroCivil::EntradaInvalida(Invalida::NaoPositivo(_)))
    ));
}

#[test]
fn a4f_polilinha_curta_nos_dois_sentidos() {
    // Triangulo de base 0,8 e altura 8 -> 3,2 m2, digitado para cima e para baixo.
    let perfil = perfil_plano(0.0, Some(-3.5));
    for pts in [[(-0.4, 0.0), (0.4, 8.0)], [(0.4, 8.0), (-0.4, 0.0)]] {
        let mut p = params_base_t1();
        p.zonas_polilinha.push(polilinha("curta", "filtro", &pts));
        let sec = SecaoTipoBarragemAterro::nova(p)
            .unwrap()
            .montar_cota_fixa(&perfil)
            .unwrap();
        assert!((sec.area_material("filtro") - 3.2).abs() <= 1e-9);
    }
}

#[test]
fn a4g_trecho_vertical_no_meio_recusado() {
    let mut p = params_base_t1();
    p.zonas_polilinha.push(polilinha(
        "meio",
        "filtro",
        &[(0.0, 0.0), (2.0, 2.0), (2.0, 4.0), (4.0, 6.0)],
    ));
    assert!(matches!(
        SecaoTipoBarragemAterro::nova(p),
        Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(_)))
    ));
}

#[test]
fn a8b_seis_bermas_por_lado_aceitas() {
    let mut p = params_base_t1();
    for k in 1..=6 {
        p.bermas.push(BermaTalude {
            lado: LadoBarragem::Jusante,
            cota: f64::from(k),
            largura: 1.0,
        });
    }
    assert!(SecaoTipoBarragemAterro::nova(p).is_ok());
}

#[test]
fn a3c_inicio_do_tapete_com_quebra_no_primeiro_metro() {
    // Berma de montante na cota 9,25 cria quina em x = -4,5, dentro do primeiro metro do tapete
    // (x de -5 a 15). Conta a mao: 0,5 x 20 = 10,0 m2, tapete inteiro dentro do macico.
    let perfil = perfil_plano(0.0, Some(-3.5));
    let mut p = params_base_t1();
    p.bermas.push(BermaTalude {
        lado: LadoBarragem::Montante,
        cota: 9.25,
        largura: 1.0,
    });
    p.tapete = Some(tapete(-5.0, 15.0, 0.5, "dreno"));
    let sec = SecaoTipoBarragemAterro::nova(p)
        .unwrap()
        .montar_cota_fixa(&perfil)
        .unwrap();
    assert!(
        (sec.area_tapete() - 10.0).abs() <= 1e-9,
        "{}",
        sec.area_tapete()
    );
}

// ---------------------------------------------------------------------------
// Parte B: proteção com espessura perpendicular à face, linha interna com juntas em
// quina, prioridade sobre tapete e zonas, no máximo 1 por lado. Números do protótipo
// `prot_perp.py` (conta à mão nos comentários de cada caso).
// ---------------------------------------------------------------------------

fn protecao(
    lado: LadoBarragem,
    espessura: f64,
    cota_minima: f64,
    material: &str,
) -> ProtecaoTalude {
    ProtecaoTalude {
        lado,
        espessura,
        cota_minima,
        material: material.to_owned(),
    }
}

fn montar_t1(
    p: ParametrosBarragemAterro,
    perfil: &PerfilTransversal,
) -> civil_secao::SecaoBarragemAterro {
    SecaoTipoBarragemAterro::nova(p)
        .unwrap()
        .montar_cota_fixa(perfil)
        .unwrap()
}

#[test]
fn b1_protecao_jusante_perpendicular_simples() {
    // 0,6 * sqrt(3,25) / 1,5 = 0,7211103 de espessura vertical, x 12 m de talude.
    let perfil = perfil_plano(0.0, None);
    let mut p = params_base_t1();
    p.protecoes
        .push(protecao(LadoBarragem::Jusante, 0.6, 2.0, "grama"));
    let sec = montar_t1(p, &perfil);
    assert!((sec.area_protecao_jusante() - 8.653323061).abs() <= 1e-6);
    assert!((sec.area_casca() - 226.346676939).abs() <= 1e-6);
}

#[test]
fn b2_protecao_montante_ate_o_pe() {
    // sqrt(5)/2 = 1,118034; 17,764 * 1,118 + 0,5 * 2,236 * 1,118.
    let perfil = perfil_plano(0.0, None);
    let mut p = params_base_t1();
    p.protecoes
        .push(protecao(LadoBarragem::Montante, 1.0, 0.0, "rip_rap"));
    let sec = montar_t1(p, &perfil);
    assert!((sec.area_protecao_montante() - 21.110679775).abs() <= 1e-6);
    assert!((sec.area_casca() - 213.889320225).abs() <= 1e-6);
}

#[test]
fn b3_protecao_jusante_com_berma_juntas_em_quina() {
    let perfil = perfil_plano(0.0, None);
    let mut p = params_base_t1();
    p.bermas.push(BermaTalude {
        lado: LadoBarragem::Jusante,
        cota: 5.0,
        largura: 3.0,
    });
    p.protecoes
        .push(protecao(LadoBarragem::Jusante, 0.5, 0.0, "grama"));
    let sec = montar_t1(p, &perfil);
    assert!((sec.area_protecao_jusante() - 10.243044855).abs() <= 1e-6);
    assert!((sec.area_aterro_total() - 250.0).abs() <= 1e-6);
}

#[test]
fn b4_protecao_ganha_da_zona_por_medidas() {
    // Zona homogênea que enche o maciço: a proteção de montante continua com 21,11 m2.
    let perfil = perfil_plano(0.0, None);
    let mut p = params_base_t1();
    p.zonas.push(ZonaEnsecadeira {
        nome: "aterro".to_owned(),
        material: "aterro".to_owned(),
        afastamento: 0.0,
        largura_topo: 6.0,
        rebaixo_topo: 0.0,
        talude_montante: 2.0,
        talude_jusante: 1.5,
    });
    p.protecoes
        .push(protecao(LadoBarragem::Montante, 1.0, 0.0, "rip_rap"));
    let sec = montar_t1(p, &perfil);
    assert!((sec.area_protecao_montante() - 21.110679775).abs() <= 1e-6);
    assert!((sec.area_material("aterro") - 213.889320225).abs() <= 1e-6);
    assert!(sec.area_casca().abs() <= 1e-6);
}

#[test]
fn b5_protecao_ganha_do_tapete() {
    let perfil = perfil_plano(0.0, None);
    let mut p = params_base_t1();
    p.tapete = Some(tapete(3.0, 20.0, 0.5, "tapete"));
    p.protecoes
        .push(protecao(LadoBarragem::Jusante, 0.6, 0.0, "grama"));
    let sec = montar_t1(p, &perfil);
    assert!((sec.area_protecao_jusante() - 10.426653826).abs() <= 1e-6);
    assert!((sec.area_tapete() - 6.771667309).abs() <= 1e-6);
    assert!((sec.area_casca() - 217.801678865).abs() <= 1e-6);
}

#[test]
fn b6_dois_lados_com_berma_e_cotas_minimas() {
    let perfil = perfil_plano(0.0, None);
    let mut p = params_base_t1();
    p.bermas.push(BermaTalude {
        lado: LadoBarragem::Montante,
        cota: 5.0,
        largura: 4.0,
    });
    p.protecoes
        .push(protecao(LadoBarragem::Montante, 1.0, 4.0, "rip_rap"));
    p.protecoes
        .push(protecao(LadoBarragem::Jusante, 0.6, 2.0, "grama"));
    let sec = montar_t1(p, &perfil);
    assert!((sec.area_protecao_montante() - 17.416407865).abs() <= 1e-6);
    assert!((sec.area_protecao_jusante() - 8.653323061).abs() <= 1e-6);
    assert!((sec.area_aterro_total() - 255.0).abs() <= 1e-6);
}

#[test]
fn b7_duas_protecoes_no_mesmo_lado_recusadas() {
    let mut p = params_base_t1();
    p.protecoes
        .push(protecao(LadoBarragem::Jusante, 0.6, 2.0, "grama"));
    p.protecoes
        .push(protecao(LadoBarragem::Jusante, 0.4, 0.0, "grama"));
    assert!(matches!(
        SecaoTipoBarragemAterro::nova(p),
        Err(ErroCivil::EntradaInvalida(Invalida::LimiteExcedido))
    ));
}

#[test]
fn b8_conservacao_com_protecao_ganhando_do_tapete_e_dois_lados() {
    let perfil = perfil_plano(0.0, None);

    let mut p5 = params_base_t1();
    p5.tapete = Some(tapete(3.0, 20.0, 0.5, "tapete"));
    p5.protecoes
        .push(protecao(LadoBarragem::Jusante, 0.6, 0.0, "grama"));
    let s5 = montar_t1(p5, &perfil);
    let soma5 = s5.area_material("tapete") + s5.area_material("grama") + s5.area_casca();
    assert!((soma5 - s5.area_macico_total()).abs() <= tol::AREA);

    let mut p6 = params_base_t1();
    p6.bermas.push(BermaTalude {
        lado: LadoBarragem::Montante,
        cota: 5.0,
        largura: 4.0,
    });
    p6.protecoes
        .push(protecao(LadoBarragem::Montante, 1.0, 4.0, "rip_rap"));
    p6.protecoes
        .push(protecao(LadoBarragem::Jusante, 0.6, 2.0, "grama"));
    let s6 = montar_t1(p6, &perfil);
    let soma6 = s6.area_material("rip_rap") + s6.area_material("grama") + s6.area_casca();
    assert!((soma6 - s6.area_macico_total()).abs() <= tol::AREA);
}

#[test]
fn b10_linha_interna_nao_monotona_recusada() {
    // Talude de montante 1,5, berma de 1 m na cota 9 e proteção de 6 m: a linha interna faz
    // uma quina para trás (x decrescente). Ramo defensivo: erro, sem seção. Sem a proteção,
    // a mesma geometria monta.
    let perfil = perfil_plano(0.0, None);
    let mut p = params_base_t1();
    p.talude_montante = 1.5;
    p.bermas.push(BermaTalude {
        lado: LadoBarragem::Montante,
        cota: 9.0,
        largura: 1.0,
    });
    let mut com_protecao = p.clone();
    com_protecao
        .protecoes
        .push(protecao(LadoBarragem::Montante, 6.0, 0.0, "rip_rap"));

    let bar = SecaoTipoBarragemAterro::nova(com_protecao).unwrap();
    match bar.montar_cota_fixa(&perfil) {
        Err(e) => assert!(matches!(
            e.erro,
            ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(_))
        )),
        Ok(_) => panic!("esperava erro com a linha interna não monotônica"),
    }

    let sem_protecao = SecaoTipoBarragemAterro::nova(p).unwrap();
    assert!(sem_protecao.montar_cota_fixa(&perfil).is_ok());
}

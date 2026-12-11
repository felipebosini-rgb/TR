#![allow(missing_docs)]

use std::f64::consts::PI;

use civil_base::{constantes::GRAVIDADE, tol};
use civil_bim::{
    ElementoBim, ErroBim, MalhaBim, MaterialConcreto, ProjetoBim, TipoElementoBim, VersaoIfc,
    exportar_ifc, gerar_malha, resumir_projeto, volume_malha_fechada,
};

fn mat_c30() -> MaterialConcreto {
    MaterialConcreto::padrao()
}

fn assert_vol_igual(calculado: f64, esperado: f64, contexto: &str) {
    assert!(
        tol::igual_volume(calculado, esperado),
        "{contexto}: volume calculado={calculado}, esperado={esperado}"
    );
}

fn assert_area_igual(calculado: f64, esperado: f64, contexto: &str) {
    assert!(
        tol::igual_area(calculado, esperado),
        "{contexto}: área calculada={calculado}, esperada={esperado}"
    );
}

fn assert_comp_igual(calculado: f64, esperado: f64, contexto: &str) {
    assert!(
        tol::igual_comprimento(calculado, esperado),
        "{contexto}: comprimento calculado={calculado}, esperado={esperado}"
    );
}

fn todos_os_8_elementos() -> Vec<ElementoBim> {
    vec![
        ElementoBim::PilarRetangular {
            id: "P1".to_owned(),
            pavimento: "Térreo".to_owned(),
            base: [10.0, 20.0, 0.0],
            largura: 0.4,
            profundidade: 0.6,
            altura: 3.0,
            rotacao_rad: PI / 4.0,
            material: mat_c30(),
        },
        ElementoBim::PilarCircular {
            id: "P2".to_owned(),
            pavimento: "Térreo".to_owned(),
            base: [15.0, 20.0, 0.0],
            diametro: 0.5,
            altura: 3.2,
            material: mat_c30(),
        },
        ElementoBim::VigaRetangular {
            id: "V1".to_owned(),
            pavimento: "1º Pavimento".to_owned(),
            inicio: [0.0, 0.0, 3.0],
            fim: [6.0, 8.0, 3.0],
            largura: 0.25,
            altura: 0.6,
            material: mat_c30(),
        },
        ElementoBim::VigaT {
            id: "VT1".to_owned(),
            pavimento: "1º Pavimento".to_owned(),
            inicio: [0.0, 5.0, 3.0],
            fim: [8.0, 5.0, 4.0],
            largura_mesa: 0.8,
            espessura_mesa: 0.15,
            largura_alma: 0.25,
            altura_total: 0.75,
            material: mat_c30(),
        },
        ElementoBim::LajeMacica {
            id: "L1".to_owned(),
            pavimento: "1º Pavimento".to_owned(),
            contorno_xy: vec![
                [0.0, 0.0],
                [10.0, 0.0],
                [10.0, 4.0],
                [4.0, 4.0],
                [4.0, 8.0],
                [0.0, 8.0],
            ],
            cota_topo: 3.15,
            espessura: 0.15,
            material: mat_c30(),
        },
        ElementoBim::SapataIsolada {
            id: "S1".to_owned(),
            pavimento: "Fundação".to_owned(),
            centro_base: [10.0, 20.0, -1.5],
            largura_x: 2.0,
            largura_y: 1.6,
            altura_base: 0.4,
            altura_pescoco: 0.6,
            topo_x: 0.6,
            topo_y: 0.8,
            material: mat_c30(),
        },
        ElementoBim::MuroArrimo {
            id: "M1".to_owned(),
            pavimento: "Fundação".to_owned(),
            inicio: [0.0, 0.0, -2.0],
            fim: [12.0, 0.0, -2.0],
            espessura_base: 0.5,
            espessura_topo: 0.25,
            altura: 3.0,
            largura_sapata: 1.8,
            espessura_sapata: 0.4,
            material: mat_c30(),
        },
        ElementoBim::BueiroCelular {
            id: "BC1".to_owned(),
            pavimento: "Fundação".to_owned(),
            inicio: [20.0, 0.0, -3.0],
            fim: [20.0, 15.0, -3.0],
            celulas: 2,
            largura_interna: 2.0,
            altura_interna: 1.5,
            espessura_parede: 0.25,
            espessura_laje: 0.3,
            material: mat_c30(),
        },
    ]
}

#[test]
fn malha_bate_com_volume_analitico_para_todos_os_elementos() -> Result<(), ErroBim> {
    for el in todos_os_8_elementos() {
        let q = el.quantitativo()?;
        let malha = gerar_malha(&el)?;
        let vol_malha = volume_malha_fechada(&malha)?;
        assert!(
            vol_malha > 0.0,
            "volume da malha deve ser positivo: {}",
            q.id
        );

        if matches!(el, ElementoBim::PilarCircular { .. }) {
            let rel = (vol_malha - q.volume_m3).abs() / q.volume_m3;
            assert!(
                tol::dentro_relativa_metodos(rel),
                "{}: diferença relativa da aproximação poligonal {rel} excedeu RELATIVA_METODOS",
                q.id
            );
        } else {
            assert_vol_igual(vol_malha, q.volume_m3, &q.id);
        }
    }
    Ok(())
}

#[test]
fn quantitativos_analiticos_conferem_com_formulas_manuais() -> Result<(), ErroBim> {
    let els = todos_os_8_elementos();

    // P1: 0.4 * 0.6 * 3.0 = 0.72 m³, forma = 2*(0.4+0.6)*3.0 = 6.0 m²
    let p1 = els.first().ok_or(ErroBim::ProjetoVazio)?.quantitativo()?;
    assert_vol_igual(p1.volume_m3, 0.72, "P1");
    assert_area_igual(p1.area_forma_m2, 6.0, "P1");
    assert_vol_igual(p1.peso_kn, 0.72 * 25.0, "P1 peso_kn");
    assert_vol_igual(p1.peso_ton, (0.72 * 25.0) / GRAVIDADE, "P1 peso_ton");
    // Rotação de 45 graus em torno de [10, 20]:半diagonal = hypot(0.2, 0.3)
    let diag = 0.2_f64.hypot(0.3);
    assert!(p1.aabb_min[0] <= 10.0 - diag * 0.5);
    assert!(p1.aabb_max[0] >= 10.0 + diag * 0.5);

    // P2: pi * 0.25^2 * 3.2
    let p2 = els.get(1).ok_or(ErroBim::ProjetoVazio)?.quantitativo()?;
    assert_vol_igual(p2.volume_m3, PI * 0.25 * 0.25 * 3.2, "P2");
    assert_area_igual(p2.area_forma_m2, PI * 0.5 * 3.2, "P2");

    // V1: L = 10.0 m, 0.25 * 0.6 * 10 = 1.5 m³, forma = (0.25 + 1.2) * 10 = 14.5 m²
    let v1 = els.get(2).ok_or(ErroBim::ProjetoVazio)?.quantitativo()?;
    assert_vol_igual(v1.volume_m3, 1.5, "V1");
    assert_area_igual(v1.area_forma_m2, 14.5, "V1");

    // VT1: L = hypot(8, 1) = sqrt(65), A = 0.8*0.15 + 0.25*0.6 = 0.12 + 0.15 = 0.27 m²
    let vt1 = els.get(3).ok_or(ErroBim::ProjetoVazio)?.quantitativo()?;
    let comp_vt1 = 8.0_f64.hypot(1.0);
    assert_vol_igual(vt1.volume_m3, 0.27 * comp_vt1, "VT1");
    assert_area_igual(vt1.area_forma_m2, (0.8 + 1.5) * comp_vt1, "VT1");

    // L1: L em planta = 10*4 + 4*4 = 56 m², perim = 10+4+6+4+4+8 = 36 m
    let l1 = els.get(4).ok_or(ErroBim::ProjetoVazio)?.quantitativo()?;
    assert_vol_igual(l1.volume_m3, 56.0 * 0.15, "L1");
    assert_area_igual(l1.area_forma_m2, 56.0 + 36.0 * 0.15, "L1");
    assert_comp_igual(l1.aabb_min[2], 3.0, "L1 z_min");
    assert_comp_igual(l1.aabb_max[2], 3.15, "L1 z_max");

    // S1: base 2.0*1.6*0.4 = 1.28; tronco h=0.6: (0.6/6)*(2*3.2 + 2*0.48 + 2.0*0.8 + 0.6*1.6)
    let s1 = els.get(5).ok_or(ErroBim::ProjetoVazio)?.quantitativo()?;
    let v_s1_esp = 1.28 + (0.6 / 6.0) * (2.0 * 3.2 + 2.0 * 0.48 + 2.0 * 0.8 + 0.6 * 1.6);
    assert_vol_igual(s1.volume_m3, v_s1_esp, "S1");

    // M1: L=12, A = 1.8*0.4 + 0.5*(0.5+0.25)*3.0 = 0.72 + 1.125 = 1.845 m²
    let m1 = els.get(6).ok_or(ErroBim::ProjetoVazio)?.quantitativo()?;
    assert_vol_igual(m1.volume_m3, 1.845 * 12.0, "M1");

    // BC1: L=15, 2 células 2.0x1.5, parede 0.25, laje 0.3
    // w_ext = 2*2.0 + 3*0.25 = 4.75; h_ext = 1.5 + 0.6 = 2.1
    // A = 4.75*2.1 - 2*2.0*1.5 = 9.975 - 6.0 = 3.975 m²
    let bc1 = els.get(7).ok_or(ErroBim::ProjetoVazio)?.quantitativo()?;
    assert_vol_igual(bc1.volume_m3, 3.975 * 15.0, "BC1");

    Ok(())
}

#[test]
fn laje_sentido_horario_funciona_igual() -> Result<(), ErroBim> {
    let laje_cw = ElementoBim::LajeMacica {
        id: "LCW".to_owned(),
        pavimento: "Cobertura".to_owned(),
        contorno_xy: vec![[0.0, 0.0], [0.0, 5.0], [4.0, 5.0], [4.0, 0.0]],
        cota_topo: 6.0,
        espessura: 0.2,
        material: mat_c30(),
    };
    let q = laje_cw.quantitativo()?;
    let malha = gerar_malha(&laje_cw)?;
    let vol_malha = volume_malha_fechada(&malha)?;
    assert_vol_igual(q.volume_m3, 4.0, "LCW analítico");
    assert_vol_igual(vol_malha, 4.0, "LCW malha");
    Ok(())
}

#[test]
fn resumo_agrega_tipos_e_pavimentos() -> Result<(), ErroBim> {
    let els = todos_os_8_elementos();
    let resumo = resumir_projeto(&els)?;
    assert_eq!(resumo.total_elementos, 8);
    assert_eq!(resumo.por_tipo.len(), 8);
    assert_eq!(resumo.por_pavimento.len(), 3);

    let soma_pav: f64 = resumo.por_pavimento.values().map(|g| g.volume_m3).sum();
    assert_vol_igual(soma_pav, resumo.volume_total_m3, "soma pavimentos");
    let soma_tipo: f64 = resumo.por_tipo.values().map(|g| g.volume_m3).sum();
    assert_vol_igual(soma_tipo, resumo.volume_total_m3, "soma tipos");
    assert_eq!(
        resumo
            .por_tipo
            .get(&TipoElementoBim::BueiroCelular)
            .map(|g| g.quantidade),
        Some(1)
    );
    Ok(())
}

#[test]
fn validacao_rejeita_entradas_invalidas_e_degeneradas() {
    let vazio = resumir_projeto(&[]);
    assert_eq!(vazio, Err(ErroBim::ProjetoVazio));

    let dup = resumir_projeto(&[
        ElementoBim::PilarCircular {
            id: "X".to_owned(),
            pavimento: "T".to_owned(),
            base: [0.0, 0.0, 0.0],
            diametro: 0.4,
            altura: 3.0,
            material: mat_c30(),
        },
        ElementoBim::PilarCircular {
            id: "X".to_owned(),
            pavimento: "T".to_owned(),
            base: [1.0, 0.0, 0.0],
            diametro: 0.4,
            altura: 3.0,
            material: mat_c30(),
        },
    ]);
    assert_eq!(dup, Err(ErroBim::IdDuplicado { id: "X".to_owned() }));

    let invalidos = [
        ElementoBim::PilarRetangular {
            id: "".to_owned(),
            pavimento: "T".to_owned(),
            base: [0.0, 0.0, 0.0],
            largura: 0.4,
            profundidade: 0.4,
            altura: 3.0,
            rotacao_rad: 0.0,
            material: mat_c30(),
        },
        ElementoBim::PilarCircular {
            id: "P".to_owned(),
            pavimento: "T".to_owned(),
            base: [0.0, 0.0, 0.0],
            diametro: -0.2,
            altura: 3.0,
            material: mat_c30(),
        },
        ElementoBim::VigaRetangular {
            id: "V".to_owned(),
            pavimento: "T".to_owned(),
            inicio: [1.0, 1.0, 1.0],
            fim: [1.0, 1.0, 1.0],
            largura: 0.2,
            altura: 0.5,
            material: mat_c30(),
        },
        ElementoBim::VigaT {
            id: "VT".to_owned(),
            pavimento: "T".to_owned(),
            inicio: [0.0, 0.0, 0.0],
            fim: [5.0, 0.0, 0.0],
            largura_mesa: 0.2,
            espessura_mesa: 0.15,
            largura_alma: 0.4,
            altura_total: 0.6,
            material: mat_c30(),
        },
        ElementoBim::LajeMacica {
            id: "L".to_owned(),
            pavimento: "T".to_owned(),
            contorno_xy: vec![[0.0, 0.0], [1.0, 0.0]],
            cota_topo: 3.0,
            espessura: 0.15,
            material: mat_c30(),
        },
        ElementoBim::LajeMacica {
            id: "LCOL".to_owned(),
            pavimento: "T".to_owned(),
            contorno_xy: vec![[0.0, 0.0], [2.0, 0.0], [5.0, 0.0]],
            cota_topo: 3.0,
            espessura: 0.15,
            material: mat_c30(),
        },
        ElementoBim::BueiroCelular {
            id: "BC".to_owned(),
            pavimento: "T".to_owned(),
            inicio: [0.0, 0.0, 0.0],
            fim: [5.0, 0.0, 0.0],
            celulas: 0,
            largura_interna: 2.0,
            altura_interna: 1.5,
            espessura_parede: 0.2,
            espessura_laje: 0.25,
            material: mat_c30(),
        },
        ElementoBim::SapataIsolada {
            id: "S".to_owned(),
            pavimento: "T".to_owned(),
            centro_base: [0.0, 0.0, 0.0],
            largura_x: f64::NAN,
            largura_y: 1.0,
            altura_base: 0.3,
            altura_pescoco: 0.4,
            topo_x: 0.4,
            topo_y: 0.4,
            material: mat_c30(),
        },
    ];
    for el in invalidos {
        assert!(el.validar().is_err(), "deveria falhar: {}", el.id());
    }

    let malha_vazia = MalhaBim {
        vertices: Vec::new(),
        faces_triangulares: Vec::new(),
    };
    assert!(volume_malha_fechada(&malha_vazia).is_err());
}

#[test]
fn exportacao_ifc4_e_ifc2x3_completa_e_deterministica() -> Result<(), ErroBim> {
    let projeto = ProjetoBim {
        nome: "UHE Exemplo".to_owned(),
        autor: "Engenharia TRSul".to_owned(),
        organizacao: "TRSul".to_owned(),
        elementos: todos_os_8_elementos(),
    };

    let ifc4_a = exportar_ifc(&projeto, VersaoIfc::Ifc4)?;
    let ifc4_b = exportar_ifc(&projeto, VersaoIfc::Ifc4)?;
    assert_eq!(ifc4_a, ifc4_b);
    assert!(ifc4_a.starts_with("ISO-10303-21;\n"));
    assert!(ifc4_a.trim_end().ends_with("END-ISO-10303-21;"));
    assert!(ifc4_a.contains("FILE_SCHEMA(('IFC4'));"));
    for marcador in [
        "IFCPROJECT(",
        "IFCUNITASSIGNMENT(",
        "IFCSITE(",
        "IFCBUILDING(",
        "IFCBUILDINGSTOREY(",
        "IFCCOLUMN(",
        "IFCBEAM(",
        "IFCSLAB(",
        "IFCFOOTING(",
        "IFCWALL(",
        "IFCCIVILELEMENT(",
        "IFCFACETEDBREP(",
        "Pset_TRSulQuantitativos",
        "VolumeConcreto_m3",
        "AreaForma_m2",
        "PesoProprio_kN",
        "Fck_MPa",
        "IFCRELDEFINESBYPROPERTIES(",
        "IFCRELCONTAINEDINSPATIALSTRUCTURE(",
    ] {
        assert!(ifc4_a.contains(marcador), "IFC4 sem {marcador}");
    }

    let ifc2x3 = exportar_ifc(&projeto, VersaoIfc::Ifc2x3)?;
    assert!(ifc2x3.contains("FILE_SCHEMA(('IFC2X3'));"));
    assert!(ifc2x3.contains("IFCBUILDINGELEMENTPROXY("));
    assert!(!ifc2x3.contains("IFCCIVILELEMENT("));
    Ok(())
}

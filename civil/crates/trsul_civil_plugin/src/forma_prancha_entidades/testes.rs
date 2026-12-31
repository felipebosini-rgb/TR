//! Testes das entidades da prancha de fôrma (a B2 põe o desenho no modelo e na folha). Os valores esperados saem da
//! conta à mão nos comentários, não da saída do programa.

use super::*;
use crate::teste_host::FakeHost;

/// Mapa de teste: inserção em UTM, escala 1:50, folha 2 (índice 1), canto (10, 20) mm, caixa (5, 6)-(45, 36) mm,
/// papel A3 (420 mm de largura).
fn mapa_de_teste() -> Mapa {
    Mapa {
        insercao: [650_000.0, 7_000_000.0],
        escala: 50.0,
        folha: 1,
        canto_mm: [10.0, 20.0],
        caixa_mm: [5.0, 6.0, 45.0, 36.0],
        largura_papel_mm: 420.0,
    }
}

#[test]
fn nome_do_estilo_de_cota_sem_ponto_nem_virgula() {
    assert_eq!(nome_do_estilo_de_cota(50.0), "TRS-FOR-50");
    assert_eq!(nome_do_estilo_de_cota(100.0), "TRS-FOR-100");
    assert_eq!(nome_do_estilo_de_cota(62.5), "TRS-FOR-62-5");
}

#[test]
fn ponto_do_modelo_segue_a_formula_do_contrato() {
    // x = 650 000 + (1 · (420 + 50) + 10 − 5 + p_x) · 50/1000; y = 7 000 000 + (20 − 6 + p_y) · 50/1000.
    // Canto da caixa (p = 5, 6): x = 650 000 + (470 + 10) · 0,05 = 650 024,0; y = 7 000 000 + 20 · 0,05 = 7 000 001,0.
    let m = mapa_de_teste();
    let p = m.ponto([5.0, 6.0]);
    assert!((p.x - 650_024.0).abs() < 1e-9, "x {}", p.x);
    assert!((p.y - 7_000_001.0).abs() < 1e-9, "y {}", p.y);
    // Canto de cima à direita da caixa (45, 36): x = 650 000 + (470 + 50) · 0,05 = 650 026,0;
    // y = 7 000 000 + (14 + 36) · 0,05 = 7 000 002,5.
    let q = m.ponto([45.0, 36.0]);
    assert!((q.x - 650_026.0).abs() < 1e-9, "x {}", q.x);
    assert!((q.y - 7_000_002.5).abs() < 1e-9, "y {}", q.y);
}

#[test]
fn centro_do_modelo_e_o_meio_da_caixa() {
    // Centro da caixa no desenho: (25, 21). x = 650 000 + (470 + 10 − 5 + 25) · 0,05 = 650 025,0;
    // y = 7 000 000 + (20 − 6 + 21) · 0,05 = 7 000 001,75.
    let c = mapa_de_teste().centro_do_modelo();
    assert!((c[0] - 650_025.0).abs() < 1e-9, "x {}", c[0]);
    assert!((c[1] - 7_000_001.75).abs() < 1e-9, "y {}", c[1]);
}

#[test]
fn penas_vao_para_as_camadas_for() {
    assert_eq!(camada_da_pena(Pena::Corte), "FOR_CORTE");
    assert_eq!(camada_da_pena(Pena::Visivel), "FOR_VISIVEL");
    assert_eq!(camada_da_pena(Pena::Letra), "FOR_LETRA");
    assert_eq!(camada_da_pena(Pena::Hachura), "FOR_HACHURA");
}

#[test]
fn camadas_for_tem_espessuras_do_contrato() {
    let esp = |n: &str| {
        CAMADAS_FORMA
            .iter()
            .find(|c| c.nome == n)
            .map(|c| c.espessura)
    };
    assert_eq!(esp("FOR_CORTE"), Some(70));
    assert_eq!(esp("FOR_VISIVEL"), Some(35));
    assert_eq!(esp("FOR_MARCA"), Some(35));
    assert_eq!(esp("FOR_LETRA"), Some(25));
    assert_eq!(esp("FOR_HACHURA"), Some(18));
    assert_eq!(esp("FOR_JANELA"), Some(18));
    let janela = CAMADAS_FORMA.iter().find(|c| c.nome == "FOR_JANELA");
    assert_eq!(janela.map(|c| c.plota), Some(false));
}

#[test]
fn texto_do_desenho_tem_altura_na_escala_do_modelo() {
    // Letra de 2,5 mm de papel a 1:50 vira 2,5 · 50 / 1000 = 0,125 m no modelo.
    let d = Desenho {
        id: "planta".into(),
        titulo: "PLANTA".into(),
        caixa_mm: [0.0, 0.0, 10.0, 10.0],
        elementos: vec![Elemento::Texto {
            ponto: [1.0, 1.0],
            altura: 2.5,
            vertical: false,
            ancora: AncoraForma::BaseEsquerda,
            valor: "A".into(),
            titulo: false,
        }],
        folha: 0,
        canto_mm: [0.0, 0.0],
    };
    let mapa = Mapa {
        insercao: [0.0, 0.0],
        escala: 50.0,
        folha: 0,
        canto_mm: [0.0, 0.0],
        caixa_mm: [0.0, 0.0, 10.0, 10.0],
        largura_papel_mm: 420.0,
    };
    let ents = entidades_do_modelo(&d, &mapa, 50.0);
    assert_eq!(ents.len(), 1);
    match ents.first() {
        Some(EntityType::Text(t)) => {
            assert!((t.height - 0.125).abs() < 1e-9, "altura {}", t.height);
            assert_eq!(t.style, ESTILO_TEXTO);
            assert_eq!(t.common.layer, "FOR_LETRA");
        }
        outra => panic!("esperava Text, veio {outra:?}"),
    }
}

#[test]
fn cota_leva_estilo_texto_imposto_e_linha() {
    // Cota horizontal de (0, 0) a (4, 0) mm de papel, linha de cota em y = −3 mm, meio em (2, −3).
    // Escala 1:50: a linha fica em y = (−3)·0,05 = −0,15 m no modelo, o meio sobe 0,1 mm de papel (0,005 m).
    let d = Desenho {
        id: "planta".into(),
        titulo: "PLANTA".into(),
        caixa_mm: [0.0, 0.0, 4.0, 4.0],
        elementos: vec![Elemento::Cota {
            eixo: 0,
            a: [0.0, 0.0],
            b: [4.0, 0.0],
            linha: -3.0,
            texto: "400".into(),
            meio: [2.0, -3.0],
        }],
        folha: 0,
        canto_mm: [0.0, 0.0],
    };
    let mapa = Mapa {
        insercao: [0.0, 0.0],
        escala: 50.0,
        folha: 0,
        canto_mm: [0.0, 0.0],
        caixa_mm: [0.0, 0.0, 4.0, 4.0],
        largura_papel_mm: 420.0,
    };
    let ents = entidades_do_modelo(&d, &mapa, 50.0);
    match ents.first() {
        Some(EntityType::Dimension(dim)) => {
            let base = dim.base();
            assert_eq!(base.style_name, "TRS-FOR-50");
            assert_eq!(base.user_text.as_deref(), Some("400"));
            assert!(base.text_user_positioned);
            assert!(
                (base.text_middle_point.x - 0.1).abs() < 1e-9,
                "x {}",
                base.text_middle_point.x
            );
            assert!(
                (base.text_middle_point.y - (-0.15 + 0.005)).abs() < 1e-9,
                "y {}",
                base.text_middle_point.y
            );
        }
        outra => panic!("esperava Dimension, veio {outra:?}"),
    }
}

#[test]
fn textos_do_papel_saem_na_altura_em_mm() {
    // A1: no papel 1 unidade é 1 mm. Letra de 2,5 mm e de 3,5 mm saem com essa altura, não com 1/1000 dela.
    let elementos = vec![
        Elemento::Texto {
            ponto: [1.0, 1.0],
            altura: 2.5,
            vertical: false,
            ancora: AncoraForma::BaseEsquerda,
            valor: "QUANT".into(),
            titulo: false,
        },
        Elemento::Texto {
            ponto: [1.0, 5.0],
            altura: 3.5,
            vertical: false,
            ancora: AncoraForma::BaseEsquerda,
            valor: "NOTAS".into(),
            titulo: false,
        },
    ];
    let ents = entidades_do_papel(&elementos, Handle::NULL, "P1");
    let alturas: Vec<f64> = ents
        .iter()
        .filter_map(|e| match e {
            EntityType::Text(t) => Some(t.height),
            _ => None,
        })
        .collect();
    assert_eq!(alturas.len(), 2, "{alturas:?}");
    assert!((alturas[0] - 2.5).abs() < 1e-12, "{alturas:?}");
    assert!((alturas[1] - 3.5).abs() < 1e-12, "{alturas:?}");
}

#[test]
fn estilo_de_cota_existe_para_a_escala_usada() {
    // A4: escala à mão (75 e 62,5) também ganha o seu estilo `TRS-FOR-<escala>`.
    let mut h = FakeHost::default();
    garantir_estilos_forma(&mut h, &[75.0, 62.5]).expect("estilos de cota");
    let nomes: Vec<&str> = h.estilos_de_cota.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(nomes, ["TRS-FOR-75", "TRS-FOR-62-5"]);
}

#[test]
fn tique_da_cota_tem_2_5_mm_de_ponta_a_ponta() {
    // A8: a base desenha o tique de DIMTSZ com 2·DIMTSZ de ponta a ponta (dimension_tess: tip ± s·u). Logo o
    // DIMTSZ é a meia largura: 1,25 mm para um traço de 2,5 mm.
    let mut h = FakeHost::default();
    garantir_estilos_forma(&mut h, &[50.0]).expect("estilos de cota");
    let (_, propriedades) = h.estilos_de_cota.first().cloned().unwrap_or_default();
    assert!(
        (2.0 * TIQUE_COTA_MM - 2.5).abs() < 1e-12,
        "tique {TIQUE_COTA_MM}"
    );
    assert!(propriedades.contains("\"dimtsz\":1.25"), "{propriedades}");
}

// Testes que matam os mutantes vivos da B2 (linhas, texto, hachura, cota, papel, camadas e estilos).

use ocs_plugin_api::host::document::entities::BoundaryEdge;
use ocs_plugin_api::host::document::{Layer, TextStyle};

/// Mapa de origem: folha 0, canto e caixa na origem, escala 1:50. Um ponto `p` do desenho cai em `p · 0,05` no modelo.
fn mapa_origem() -> Mapa {
    Mapa {
        insercao: [0.0, 0.0],
        escala: 50.0,
        folha: 0,
        canto_mm: [0.0, 0.0],
        caixa_mm: [0.0, 0.0, 100.0, 100.0],
        largura_papel_mm: 420.0,
    }
}

#[test]
fn linha_de_dois_pontos_aberta_sai_como_reta_levada() {
    // (10, 20) e (40, 20) mm vão a (0,5; 1,0) e (2,0; 1,0) m com escala 1:50.
    let e = Elemento::Linha {
        pena: Pena::Visivel,
        pontos: vec![[10.0, 20.0], [40.0, 20.0]],
        fechada: false,
    };
    let ents = entidades_do_elemento(&e, &mapa_origem(), 50.0, "", false);
    assert_eq!(ents.len(), 1);
    match ents.first() {
        Some(EntityType::Line(l)) => {
            assert!((l.start.x - 0.5).abs() < 1e-9, "{:?}", l.start);
            assert!((l.start.y - 1.0).abs() < 1e-9, "{:?}", l.start);
            assert!((l.end.x - 2.0).abs() < 1e-9, "{:?}", l.end);
            assert!((l.end.y - 1.0).abs() < 1e-9, "{:?}", l.end);
            assert_eq!(l.common.layer, "FOR_VISIVEL");
        }
        outra => panic!("esperava Line, veio {outra:?}"),
    }
}

#[test]
fn linha_de_dois_pontos_fechada_vira_polilinha_fechada() {
    let e = Elemento::Linha {
        pena: Pena::Corte,
        pontos: vec![[0.0, 0.0], [20.0, 0.0]],
        fechada: true,
    };
    match entidades_do_elemento(&e, &mapa_origem(), 50.0, "", false).first() {
        Some(EntityType::LwPolyline(p)) => {
            assert!(p.is_closed);
            assert_eq!(p.vertices.len(), 2);
            assert_eq!(p.common.layer, "FOR_CORTE");
        }
        outra => panic!("esperava LwPolyline, veio {outra:?}"),
    }
}

#[test]
fn linha_de_tres_pontos_aberta_vira_polilinha_aberta_com_os_tres() {
    let e = Elemento::Linha {
        pena: Pena::Visivel,
        pontos: vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0]],
        fechada: false,
    };
    let ents = entidades_do_elemento(&e, &mapa_origem(), 50.0, "", false);
    assert_eq!(ents.len(), 1);
    match ents.first() {
        Some(EntityType::LwPolyline(p)) => {
            assert!(!p.is_closed);
            assert_eq!(p.vertices.len(), 3);
        }
        outra => panic!("esperava LwPolyline, veio {outra:?}"),
    }
}

#[test]
fn traco_da_oculta_vai_ao_modelo_como_a_folha_o_deu() {
    // Quem corta a oculta em traços é a folha (T1: traço de k·2,2 mm, começando e acabando em traço). Cortar de novo
    // aqui encurtaria o traço esticado (2,6 mm não é 2,2 mm e mais nada) e partiria o traço que faz a curva.
    let traco = |pontos: Vec<[f64; 2]>| {
        let e = Elemento::Linha {
            pena: Pena::Oculta,
            pontos,
            fechada: false,
        };
        entidades_do_elemento(&e, &mapa_origem(), 50.0, "", false)
    };
    let reto = traco(vec![[10.0, 20.0], [12.6, 20.0]]);
    match reto.as_slice() {
        [EntityType::Line(l)] => {
            assert!((l.end.x - l.start.x - 2.6 * 0.05).abs() < 1e-9, "{l:?}");
            assert_eq!(l.common.layer, "FOR_OCULTA");
        }
        outra => panic!("esperava uma linha, veio {outra:?}"),
    }
    let curvo = traco(vec![[10.0, 20.0], [11.0, 20.1], [12.0, 20.4]]);
    assert!(
        matches!(curvo.as_slice(), [EntityType::LwPolyline(p)] if p.vertices.len() == 3),
        "{curvo:?}"
    );
}

#[test]
fn texto_gira_so_quando_e_vertical_ou_quando_a_folha_manda() {
    let gira = |vertical: bool, modo: bool| -> f64 {
        let e = Elemento::Texto {
            ponto: [1.0, 1.0],
            altura: 2.5,
            vertical,
            ancora: AncoraForma::BaseEsquerda,
            valor: "X".into(),
            titulo: false,
        };
        match entidades_do_elemento(&e, &mapa_origem(), 50.0, "", modo).first() {
            Some(EntityType::Text(t)) => t.rotation,
            outra => panic!("esperava Text, veio {outra:?}"),
        }
    };
    assert_eq!(gira(false, false), 0.0);
    assert!((gira(true, false) - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
    assert!((gira(false, true) - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
}

#[test]
fn ancora_do_texto_so_grava_ponto_de_alinhamento_fora_do_padrao() {
    let info = |a: AncoraForma| -> (bool, bool, bool) {
        let e = Elemento::Texto {
            ponto: [1.0, 1.0],
            altura: 2.5,
            vertical: false,
            ancora: a,
            valor: "X".into(),
            titulo: false,
        };
        match entidades_do_elemento(&e, &mapa_origem(), 50.0, "", false).first() {
            Some(EntityType::Text(t)) => (
                t.alignment_point.is_some(),
                matches!(t.horizontal_alignment, TextHorizontalAlignment::Left),
                matches!(t.vertical_alignment, TextVerticalAlignment::Baseline),
            ),
            outra => panic!("esperava Text, veio {outra:?}"),
        }
    };
    // Esquerda na base é o padrão: sem ponto de alinhamento, à esquerda e na base.
    assert_eq!(info(AncoraForma::BaseEsquerda), (false, true, true));
    // Centro na base: ponto de alinhamento, horizontal não é Left.
    assert_eq!(info(AncoraForma::BaseCentro), (true, false, true));
    // Centro no meio: ponto de alinhamento, nem Left nem na base.
    assert_eq!(info(AncoraForma::MeioCentro), (true, false, false));
}

#[test]
fn hachura_leva_contorno_e_furos_e_padrao_de_45_graus_no_passo_da_escala() {
    let e = Elemento::Hachura {
        fora: vec![[0.0, 0.0], [100.0, 0.0], [100.0, 100.0]],
        vazios: vec![vec![[10.0, 10.0], [20.0, 10.0], [20.0, 20.0]]],
    };
    let ents = entidades_do_elemento(&e, &mapa_origem(), 50.0, "", false);
    match ents.first() {
        Some(EntityType::Hatch(h)) => {
            // Passo de 2 mm de papel a 1:50 = 0,1 m; offset = (−0,1·√½, 0,1·√½).
            let linha = h.pattern.lines.first().expect("uma linha de padrão");
            let s = 0.1 * std::f64::consts::FRAC_1_SQRT_2;
            assert!((linha.offset.x + s).abs() < 1e-12, "{:?}", linha.offset);
            assert!((linha.offset.y - s).abs() < 1e-12, "{:?}", linha.offset);
            assert!((linha.angle - std::f64::consts::FRAC_PI_4).abs() < 1e-12);
            assert_eq!(h.paths.len(), 2);
            for (i, externo) in [(0usize, true), (1usize, false)] {
                let caminho = h.paths.get(i).expect("caminho");
                assert_eq!(caminho.flags.is_external(), externo, "caminho {i}");
                assert_eq!(caminho.edges.len(), 1, "caminho {i} sem aresta");
                match caminho.edges.first() {
                    Some(BoundaryEdge::Polyline(p)) => {
                        assert!(p.is_closed);
                        assert_eq!(p.vertices.len(), 3);
                    }
                    outra => panic!("esperava Polyline, veio {outra:?}"),
                }
            }
        }
        outra => panic!("esperava Hatch, veio {outra:?}"),
    }
}

#[test]
fn cota_horizontal_tem_linha_na_altura_pedida_e_texto_sem_giro() {
    // Segundo ponto (4, 2) mm vai a (0,2; 0,1) m. A linha em y = −3 mm vai a y = −0,15 m.
    let e = Elemento::Cota {
        eixo: 0,
        a: [0.0, 0.0],
        b: [4.0, 2.0],
        linha: -3.0,
        texto: "400".into(),
        meio: [2.0, -3.0],
    };
    match entidades_do_elemento(&e, &mapa_origem(), 50.0, "TRS-FOR-50", false).first() {
        Some(EntityType::Dimension(dim)) => {
            let Dimension::Linear(l) = dim.as_ref() else {
                panic!("esperava cota linear");
            };
            assert!(
                (l.definition_point.y - (-0.15)).abs() < 1e-9,
                "{:?}",
                l.definition_point
            );
            assert!(dim.base().text_rotation.abs() < 1e-12);
            assert_eq!(dim.base().style_name, "TRS-FOR-50");
        }
        outra => panic!("esperava Dimension, veio {outra:?}"),
    }
}

#[test]
fn cota_vertical_tem_linha_no_x_pedido_e_texto_girado() {
    // Segundo ponto (2, 4) mm vai a (0,1; 0,2) m. A linha em x = 7 mm vai a x = 0,35 m.
    let e = Elemento::Cota {
        eixo: 1,
        a: [0.0, 0.0],
        b: [2.0, 4.0],
        linha: 7.0,
        texto: "200".into(),
        meio: [1.0, 2.0],
    };
    match entidades_do_elemento(&e, &mapa_origem(), 50.0, "", false).first() {
        Some(EntityType::Dimension(dim)) => {
            let Dimension::Linear(l) = dim.as_ref() else {
                panic!("esperava cota linear");
            };
            assert!(
                (l.definition_point.x - 0.35).abs() < 1e-9,
                "{:?}",
                l.definition_point
            );
            assert!((dim.base().text_rotation - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
            // Meio (1, 2) mm em (0,05; 0,1) m; o texto girado se afasta da linha para a esquerda, 0,1 mm (0,005 m).
            let meio = dim.base().text_middle_point;
            assert!((meio.x - 0.045).abs() < 1e-9, "{meio:?}");
            assert!((meio.y - 0.1).abs() < 1e-9, "{meio:?}");
        }
        outra => panic!("esperava Dimension, veio {outra:?}"),
    }
}

#[test]
fn papel_mm_da_folha_em_mm_de_cada_formato() {
    assert_eq!(papel_mm(FormatoFolha::A1), [841.0, 594.0]);
    assert_eq!(papel_mm(FormatoFolha::A2), [594.0, 420.0]);
    assert_eq!(papel_mm(FormatoFolha::A3), [420.0, 297.0]);
}

#[test]
fn com_carimbo_do_desenho_devolve_as_entidades_com_a_camada_dada() {
    let ent = na_camada(
        EntityType::Line(Line::from_points(v3([0.0, 0.0]), v3([1.0, 0.0]))),
        "FOR_VISIVEL",
    );
    let saida = com_carimbo_do_desenho(vec![ent], Handle::NULL, "P1", "planta");
    assert_eq!(saida.len(), 1);
    assert_eq!(
        saida.first().map(|e| e.common().layer.as_str()),
        Some("FOR_VISIVEL")
    );
}

#[test]
fn garantir_camadas_cria_as_nove_for_com_cor_espessura_e_plota() {
    let mut h = FakeHost {
        cria_camadas: true,
        ..Default::default()
    };
    garantir_camadas_forma(&mut h);
    assert_eq!(h.configs_de_camada.len(), CAMADAS_FORMA.len());
    for (cfg, c) in h.configs_de_camada.iter().zip(CAMADAS_FORMA.iter()) {
        assert_eq!(cfg.name, c.nome);
        assert!(cfg.color.is_some(), "cor de {}", c.nome);
        assert!(cfg.lineweight.is_some(), "espessura de {}", c.nome);
        assert_eq!(cfg.plottable, Some(c.plota), "plota de {}", c.nome);
    }
}

#[test]
fn garantir_camadas_nao_recria_a_que_ja_existe_em_qualquer_caixa() {
    let mut h = FakeHost {
        cria_camadas: true,
        ..Default::default()
    };
    h.doc.layers.add_or_replace(Layer::new("for_corte"));
    garantir_camadas_forma(&mut h);
    assert!(
        !h.configs_de_camada
            .iter()
            .any(|c| c.name.eq_ignore_ascii_case("FOR_CORTE")),
        "{:?}",
        h.configs_de_camada
    );
    assert_eq!(h.configs_de_camada.len(), CAMADAS_FORMA.len() - 1);
}

#[test]
fn camada_forma_travada_so_conta_camada_for_travada() {
    let mut h = FakeHost::default();
    let mut outra = Layer::new("TEXTO");
    outra.flags.locked = true;
    h.doc.layers.add_or_replace(outra);
    assert_eq!(camada_forma_travada(&h), None);
    let mut letra = Layer::new("FOR_LETRA");
    letra.flags.locked = true;
    h.doc.layers.add_or_replace(letra);
    h.doc.layers.add_or_replace(Layer::new("FOR_CORTE"));
    assert_eq!(camada_forma_travada(&h), Some("FOR_LETRA".to_owned()));
}

#[test]
fn garantir_estilos_cria_o_texto_com_fonte_e_largura_e_nao_repete() {
    let mut h = FakeHost::default();
    garantir_estilos_forma(&mut h, &[]).expect("estilos");
    assert_eq!(h.estilos_criados, vec![ESTILO_TEXTO.to_owned()]);
    let cfg = h
        .configs_de_estilo_texto
        .first()
        .cloned()
        .unwrap_or_default();
    assert_eq!(cfg.name, ESTILO_TEXTO);
    assert_eq!(cfg.height, Some(0.0));
    assert_eq!(cfg.width_factor, Some(0.9));
    assert_eq!(cfg.font_file.as_deref(), Some("GOTHIC.TTF"));
}

#[test]
fn garantir_estilos_nao_cria_o_texto_que_ja_existe() {
    let mut h = FakeHost::default();
    h.doc
        .text_styles
        .add_or_replace(TextStyle::new(ESTILO_TEXTO));
    garantir_estilos_forma(&mut h, &[]).expect("estilos");
    assert!(h.estilos_criados.is_empty(), "{:?}", h.estilos_criados);
}

#[test]
fn ponto_de_uma_cota_vai_ao_modelo_pela_mesma_conta() {
    // Ponto (8, 10) mm da folha 1: x = 650 000 + (420 + 50 + 10 − 5 + 8)·0,05 = 650 024,15;
    // y = 7 000 000 + (20 − 6 + 10)·0,05 = 7 000 001,2.
    let p = mapa_de_teste().ponto([8.0, 10.0]);
    assert!((p.x - 650_024.15).abs() < 1e-9, "x {}", p.x);
    assert!((p.y - 7_000_001.2).abs() < 1e-9, "y {}", p.y);
}

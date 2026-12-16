//! Testes das cristas e dos pés no desenho da cava: P1 (L1 da 2A pelo `TRS_CAVA`, com as cotas reais
//! e as coordenadas globais), P2 (raios na camada própria e as quatro camadas passadas ao registro),
//! P3 (regravar não duplica cristas nem pés), P4 (raio antigo na `TRS-CAVA` sai no redesenho) e P5
//! (linhas abertas de patamares sobrepostos, o L2 da 2A, saem no desenho). Os testes usam o
//! `FakeHost` e o caminho da janela, como os de `cava_testes`.

use ocs_plugin_api::dialog::DialogValue;
use ocs_plugin_api::host::document::classes::civil::create::add_tin_surface_from_triangles;
use ocs_plugin_api::host::document::entities::{LwPolyline, Polyline3D};
use ocs_plugin_api::host::document::types::{Vector2, Vector3};
use ocs_plugin_api::host::{EntityType, ExtendedDataRecord, Handle, HostApi, XDataValue};

use crate::canal_escrita::APP_XDATA;
use crate::cava::{CAMADA_CAVA, CAMADA_CAVA_CRISTA, CAMADA_CAVA_PE, CAMADA_CAVA_RAIOS};
use crate::cava_janela::{PENDENTE_CONTORNOS, contexto_da_janela, contornos};
use crate::cava_testes::{
    cava_a_pela_pre_selecao, contar, existe, linha, linha_gravada, p1, terreno, trava, valores,
};
use crate::importar_landxml::guardar;
use crate::teste_host::FakeHost;

/// Origem UTM de teste (E, N): as coordenadas globais ficam longe da origem zero.
const E0: f64 = 650_000.0;
const N0: f64 = 7_000_000.0;

/// Superfície TIN plana, com o nome dado, cobrindo `[E0-50, E0+150] x [N0-50, N0+150]` na cota `z`.
fn superficie_plana(h: &mut FakeHost, nome: &str, z: f64) {
    let vertices = [
        Vector3::new(E0 - 50.0, N0 - 50.0, z),
        Vector3::new(E0 + 150.0, N0 - 50.0, z),
        Vector3::new(E0 + 150.0, N0 + 150.0, z),
        Vector3::new(E0 - 50.0, N0 + 150.0, z),
    ];
    add_tin_surface_from_triangles(
        &mut h.doc,
        nome,
        &vertices,
        &[[0, 1, 2], [0, 2, 3]],
        &[false, false],
        None,
    )
    .unwrap();
}

/// Retângulo fechado (E0, N0)-(E0+w, N0+h) com cota de elevação zero, como polilinha do desenho.
fn retangulo_utm(h: &mut FakeHost, w: f64, altura: f64) -> Handle {
    let mut p = LwPolyline::from_points(vec![
        Vector2::new(E0, N0),
        Vector2::new(E0 + w, N0),
        Vector2::new(E0 + w, N0 + altura),
        Vector2::new(E0, N0 + altura),
    ]);
    p.is_closed = true;
    p.elevation = 0.0;
    h.add_entity(EntityType::LwPolyline(p))
}

/// Um passo da janela com os campos dados sobrescritos em `taludes`. Terreno «TN» e, se existir,
/// rocha «ROCHA» (a lista de superfícies da janela decide os índices).
fn grava_com(
    h: &mut FakeHost,
    registro: Option<&str>,
    nome: &str,
    linhas: Vec<Vec<String>>,
    selecao: &[Handle],
    ajustes: &[(&str, &str)],
) {
    let ctx = contexto_da_janela(&*h, registro.map(str::to_owned), selecao).unwrap();
    let t = ctx.superficies.iter().position(|s| s == "TN").unwrap();
    let r = ctx
        .superficies
        .iter()
        .position(|s| s == "ROCHA")
        .map_or(0, |i| i + 1);
    let mut v = valores(nome, t, r, linhas, false);
    if let Some(DialogValue::Fields(taludes)) = v.get_mut("taludes") {
        for (campo, texto) in ajustes {
            taludes.insert((*campo).to_owned(), DialogValue::Text((*texto).to_owned()));
        }
    }
    guardar(&PENDENTE_CONTORNOS, Ok((v, ctx)));
    contornos(h);
}

/// `true` se a entidade tem o carimbo `TRSUL_CIVIL` com a classe dada (qualquer tipo de entidade).
fn e_da_classe(h: &FakeHost, handle: Handle, classe: &str) -> bool {
    matches!(
        h.read_record(handle, APP_XDATA).and_then(|r| r.values.first()),
        Some(XDataValue::String(c)) if c == classe
    )
}

/// Polilinhas 3D de uma classe do carimbo, com a camada e as posições dos vértices.
fn polilinhas_da_classe(h: &FakeHost, classe: &str) -> Vec<(String, Vec<Vector3>)> {
    h.doc
        .entities()
        .filter(|e| e_da_classe(h, e.common().handle, classe))
        .filter_map(|e| match e {
            EntityType::Polyline3D(p) => Some((
                e.common().layer.clone(),
                p.vertices.iter().map(|v| v.position).collect(),
            )),
            _ => None,
        })
        .collect()
}

/// Comprimento em planta de uma sequência de pontos (sem o fecho, que o chamador já põe).
fn comprimento_em_planta(pontos: &[Vector3]) -> f64 {
    pontos
        .windows(2)
        .map(|w| (w[1].x - w[0].x).hypot(w[1].y - w[0].y))
        .sum()
}

/// Camadas das entidades de uma classe (uma por entidade, qualquer tipo).
fn camadas_da_classe(h: &FakeHost, classe: &str) -> Vec<String> {
    h.doc
        .entities()
        .filter(|e| e_da_classe(h, e.common().handle, classe))
        .map(|e| e.common().layer.clone())
        .collect()
}

#[test]
fn p1_l1_da_2a_com_rocha_e_transicao_gera_crista_e_pe_na_cota_real() {
    let _t = trava();
    let mut h = FakeHost {
        importa_superficie: true,
        ..FakeHost::default()
    };
    superficie_plana(&mut h, "TN", 5.0);
    superficie_plana(&mut h, "ROCHA", 1.5);
    let patamar = retangulo_utm(&mut h, 12.0, 10.0);
    grava_com(
        &mut h,
        None,
        "Cava L1",
        vec![linha("S1", "patamar 1", "0", "0")],
        &[patamar],
        &[("talude.rocha", "0,25"), ("largura_transicao", "0,5")],
    );
    assert!(h.erros.is_empty(), "{:?}", h.erros);

    let cristas = polilinhas_da_classe(&h, "CAVA_CRISTA");
    let pes = polilinhas_da_classe(&h, "CAVA_PE");
    assert_eq!(cristas.len(), 1, "cristas: {cristas:?}");
    assert_eq!(pes.len(), 1, "pés: {pes:?}");
    assert_eq!(cristas[0].0, CAMADA_CAVA_CRISTA);
    assert_eq!(pes[0].0, CAMADA_CAVA_PE);

    let comprimentos = [
        // medido com o leque de 3° (16/12/2026); antes, leque pela flecha 0,05: 46,34947145996091
        (&cristas[0].1, 46.355_925_347_608_775),
        // medido com o leque de 3° (16/12/2026); antes, leque pela flecha 0,05: 49,48210007324218
        (&pes[0].1, 49.497_159_144_442_385),
    ];
    for (pontos, esperado) in comprimentos {
        // Polilinha 3D na cota real: z = 1,5 em todos os pontos (já em coordenada global).
        assert!(
            pontos.iter().all(|v| (v.z - 1.5).abs() <= 1e-6),
            "{pontos:?}"
        );
        // Coordenada global: o patamar está em (E0, N0)-(E0+12, N0+10); a linha fica perto dele.
        assert!(
            pontos.iter().all(|v| (E0 - 10.0..=E0 + 22.0).contains(&v.x)
                && (N0 - 10.0..=N0 + 20.0).contains(&v.y)),
            "fora da região global: {pontos:?}"
        );
        let medido = comprimento_em_planta(pontos);
        assert!(
            (medido - esperado).abs() <= 0.001,
            "comprimento {medido} (esperado {esperado})"
        );
    }
}

#[test]
fn p2_raios_na_camada_propria_e_contorno_e_encontro_na_tin_da_cava() {
    let _t = trava();
    let mut h = FakeHost {
        cria_camadas: true,
        ..FakeHost::default()
    };
    cava_a_pela_pre_selecao(&mut h);
    // As quatro camadas da cava são passadas ao registro de camadas (o `add_layer` do host).
    for camada in [
        CAMADA_CAVA,
        CAMADA_CAVA_RAIOS,
        CAMADA_CAVA_CRISTA,
        CAMADA_CAVA_PE,
    ] {
        assert!(
            h.camadas.contains(&(camada.to_owned(), false)),
            "camada {camada} fora do registro: {:?}",
            h.camadas
        );
    }
    let raios = camadas_da_classe(&h, "CAVA_RAIO");
    assert!(!raios.is_empty(), "a cava de teste deveria ter raios");
    assert!(
        raios.iter().all(|c| c == CAMADA_CAVA_RAIOS),
        "raios fora da camada própria: {raios:?}"
    );
    for classe in ["CAVA_CONTORNO", "CAVA_ENCONTRO"] {
        let camadas = camadas_da_classe(&h, classe);
        assert!(!camadas.is_empty(), "sem {classe}");
        assert!(
            camadas.iter().all(|c| c == CAMADA_CAVA),
            "{classe} fora da TRS-CAVA: {camadas:?}"
        );
    }
    assert!(camadas_da_classe(&h, "CAVA_CRISTA").is_empty());
    assert!(camadas_da_classe(&h, "CAVA_PE").is_empty());
}

#[test]
fn p3_regravar_cava_com_bermas_nao_duplica_cristas_nem_pes() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    h.importa_superficie = true;
    let patamar = p1(&mut h);
    let bermas = [("berma.solo.altura", "2"), ("berma.solo.largura", "1")];
    grava_com(
        &mut h,
        None,
        "Cava 3",
        vec![linha("S1", "patamar 1", "-5", "0")],
        &[patamar],
        &bermas,
    );
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let (cristas, pes) = (contar(&h, "CAVA_CRISTA"), contar(&h, "CAVA_PE"));
    assert!(cristas > 0 && pes > 0, "cristas {cristas}, pés {pes}");

    grava_com(
        &mut h,
        Some("CAVA_01"),
        "Cava 3",
        linha_gravada(),
        &[],
        &bermas,
    );
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(contar(&h, "CAVA_CRISTA"), cristas, "cristas duplicadas");
    assert_eq!(contar(&h, "CAVA_PE"), pes, "pés duplicados");
}

#[test]
fn p4_raio_antigo_na_tin_da_cava_sai_no_redesenho() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    // O que o main deixava: um CAVA_RAIO com o registro da cava, na camada TRS-CAVA.
    let mut antigo = Polyline3D::from_points(vec![
        Vector3::new(E0, N0, 0.0),
        Vector3::new(E0 + 1.0, N0, 0.0),
    ]);
    antigo.common.layer = CAMADA_CAVA.to_owned();
    let handle = h.add_entity(EntityType::Polyline3D(antigo));
    let mut registro = ExtendedDataRecord::new(APP_XDATA);
    registro.add_value(XDataValue::String("CAVA_RAIO".to_owned()));
    registro.add_value(XDataValue::Integer16(1));
    registro.add_value(XDataValue::String("CAVA_01".to_owned()));
    h.carimbos.insert((handle, APP_XDATA.to_owned()), registro);
    assert!(existe(&h, handle));

    grava_com(&mut h, Some("CAVA_01"), "Cava 1", linha_gravada(), &[], &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(!existe(&h, handle), "o raio antigo da TRS-CAVA devia sair");
    let raios = camadas_da_classe(&h, "CAVA_RAIO");
    assert!(!raios.is_empty() && raios.iter().all(|c| c == CAMADA_CAVA_RAIOS));
}

/// Polilinha fechada em coordenadas locais (somadas à origem E0, N0) com a elevação dada.
fn poli_utm(h: &mut FakeHost, pontos: &[(f64, f64)], elevacao: f64) -> Handle {
    let mut p = LwPolyline::from_points(
        pontos
            .iter()
            .map(|&(x, y)| Vector2::new(E0 + x, N0 + y))
            .collect(),
    );
    p.is_closed = true;
    p.elevation = elevacao;
    h.add_entity(EntityType::LwPolyline(p))
}

/// `true` se a polilinha é aberta: o primeiro ponto não coincide com o último.
fn aberta(pontos: &[Vector3]) -> bool {
    match (pontos.first(), pontos.last()) {
        (Some(a), Some(b)) => (a.x - b.x).hypot(a.y - b.y) > 1e-6,
        _ => false,
    }
}

/// P5 (M-1 da revisão): o L2 da 2A (dois patamares sobrepostos) pelo caminho do `TRS_CAVA`. Todas as
/// linhas desse caso são abertas; o desenho tem de levá-las com primeiro ponto ≠ último. As linhas
/// saem em `linhas_de_lance` na ordem do patamar, e as entidades são criadas nessa ordem: a primeira
/// crista e o primeiro pé são os do patamar 0 (comprimentos visíveis da 2A: 35,5121 e 36,8460).
#[test]
fn p5_linhas_abertas_de_patamares_sobrepostos_saem_no_desenho() {
    let _t = trava();
    let mut h = FakeHost {
        importa_superficie: true,
        ..FakeHost::default()
    };
    superficie_plana(&mut h, "TN", 5.0);
    superficie_plana(&mut h, "ROCHA", 1.5);
    let baixo = poli_utm(
        &mut h,
        &[(0.0, 0.0), (12.0, 0.0), (12.0, 10.0), (0.0, 10.0)],
        0.0,
    );
    let alto = poli_utm(
        &mut h,
        &[(8.0, 4.0), (20.0, 4.0), (20.0, 14.0), (8.0, 14.0)],
        1.0,
    );
    grava_com(
        &mut h,
        None,
        "Cava L2",
        vec![
            linha("S1", "patamar 1", "0", "0"),
            linha("S2", "patamar 2", "1", "0"),
        ],
        &[baixo, alto],
        &[("talude.rocha", "0,25"), ("largura_transicao", "0,5")],
    );
    assert!(h.erros.is_empty(), "{:?}", h.erros);

    let cristas = polilinhas_da_classe(&h, "CAVA_CRISTA");
    let pes = polilinhas_da_classe(&h, "CAVA_PE");
    assert_eq!(cristas.len(), 2, "cristas: {cristas:?}");
    assert_eq!(pes.len(), 2, "pés: {pes:?}");
    for (camada, pontos) in cristas.iter().chain(&pes) {
        assert!(
            aberta(pontos),
            "linha fechada onde o caso é aberto: {pontos:?}"
        );
        assert!(
            camada == CAMADA_CAVA_CRISTA || camada == CAMADA_CAVA_PE,
            "camada {camada}"
        );
    }
    assert!(cristas.iter().all(|(c, _)| c == CAMADA_CAVA_CRISTA));
    assert!(pes.iter().all(|(c, _)| c == CAMADA_CAVA_PE));

    let medidos = [
        // medido com o leque de 3° (16/12/2026); antes, leque pela flecha 0,05: 35,51210359497069
        (comprimento_em_planta(&cristas[0].1), 35.516_944_010_706_6),
        // medido com o leque de 3° (16/12/2026); antes, leque pela flecha 0,05: 36,845950054931635
        (comprimento_em_planta(&pes[0].1), 36.857_244_358_331_79),
    ];
    for (medido, esperado) in medidos {
        assert!(
            (medido - esperado).abs() <= 0.001,
            "patamar 0: {medido} (esperado {esperado})"
        );
    }
}

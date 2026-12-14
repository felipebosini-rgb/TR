//! Testes de `TRS_CAVASECAO` (D3, S1–S17 do briefing) com `FakeHost`: seleção (acumular, recusas,
//! limite), Enter sem seleção (redesenho, linha movida ou apagada), cortes substituídos, duas cavas,
//! seções antigas, cava regravada pelo `TRS_CAVA` (as seções e as marcas ficam), posição das células,
//! nomes dos cortes e um só grupo de desfazer.

use ocs_plugin_api::host::document::entities::{Circle, Line, LwPolyline};
use ocs_plugin_api::host::document::types::{Vector2, Vector3};
use ocs_plugin_api::host::{EntityType, Handle, HostApi, XDataValue};

use crate::cava::{CAMADA_CAVA, CAMADA_CAVA_SECOES};
use crate::cava_secao::{self, nome_do_corte};
use crate::cava_testes::*;
use crate::cava_testes_c::classe_de;
use crate::cava_testes_d::{cava_2_pela_pre_selecao, escolher_na_janela};
use crate::teste_host::{FakeHost, marcar};

/// Linha de `a` até `b` (E, N), sem carimbo.
pub(crate) fn reta(h: &mut FakeHost, a: (f64, f64), b: (f64, f64)) -> Handle {
    h.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(a.0, a.1, 0.0),
        Vector3::new(b.0, b.1, 0.0),
    )))
}

/// Polilinha aberta com os vértices dados (E, N), sem arcos.
fn poli_aberta(h: &mut FakeHost, pontos: &[(f64, f64)]) -> Handle {
    let mut p = LwPolyline::from_points(pontos.iter().map(|&(x, y)| Vector2::new(x, y)).collect());
    p.is_closed = false;
    h.add_entity(EntityType::LwPolyline(p))
}

/// Abre a seleção (a cava única), entrega o conjunto da ação e o Enter, e executa o comando interno.
pub(crate) fn selecionar_e_executar(h: &mut FakeHost, handles: &[Handle]) {
    cava_secao::despachar(h);
    if let Some(janela) = h.janela_aberta.as_mut() {
        let _ = janela.on_selection_complete(handles.to_vec());
        let _ = janela.on_enter();
    }
    cava_secao::executar(h);
}

/// Enter sem nenhuma seleção: o redesenho dos cortes gravados.
pub(crate) fn enter_sem_selecao(h: &mut FakeHost) {
    cava_secao::despachar(h);
    if let Some(janela) = h.janela_aberta.as_mut() {
        let _ = janela.on_enter();
    }
    cava_secao::executar(h);
}

/// Handles das entidades de seção (classe `CAVA_SECAO_*`, com carimbo) da cava `registro`, ordenados.
fn secoes_da(h: &FakeHost, registro: &str) -> Vec<Handle> {
    let mut v: Vec<Handle> = h
        .doc
        .entities()
        .map(|e| e.common().handle)
        .filter(|&hd| {
            h.read_record(hd, "TRSUL_CIVIL")
                .and_then(|r| r.values.first())
                .is_some_and(|c| matches!(c, XDataValue::String(s) if s.starts_with("CAVA_SECAO_")))
                && registro_da(h, hd).as_deref() == Some(registro)
        })
        .collect();
    v.sort_by_key(|hd| hd.value());
    v
}

/// Handles de todas as entidades de seção do desenho (qualquer cava, com ou sem registro).
fn todas_as_secoes(h: &FakeHost) -> Vec<Handle> {
    h.doc
        .entities()
        .map(|e| e.common().handle)
        .filter(|&hd| {
            h.read_record(hd, "TRSUL_CIVIL")
                .and_then(|r| r.values.first())
                .is_some_and(|c| matches!(c, XDataValue::String(s) if s.starts_with("CAVA_SECAO_")))
        })
        .collect()
}

/// Textos do desenho com o valor dado, na camada dada: handle e ponto de inserção.
pub(crate) fn textos(h: &FakeHost, valor: &str, camada: &str) -> Vec<(Handle, [f64; 3])> {
    h.doc
        .entities()
        .filter_map(|e| match e {
            EntityType::Text(t) if t.value == valor && e.common().layer == camada => Some((
                e.common().handle,
                [
                    t.insertion_point.x,
                    t.insertion_point.y,
                    t.insertion_point.z,
                ],
            )),
            _ => None,
        })
        .collect()
}

/// Vértices `(x, y)` das polilinhas leves com o carimbo `classe`.
pub(crate) fn pontos_da_classe(h: &FakeHost, classe: &str) -> Vec<Vec<(f64, f64)>> {
    h.doc
        .entities()
        .filter(|e| {
            h.read_record(e.common().handle, "TRSUL_CIVIL")
                .and_then(|r| r.values.first())
                .is_some_and(|v| matches!(v, XDataValue::String(s) if s == classe))
        })
        .filter_map(|e| match e {
            EntityType::LwPolyline(p) => Some(
                p.vertices
                    .iter()
                    .map(|v| (v.location.x, v.location.y))
                    .collect(),
            ),
            _ => None,
        })
        .collect()
}

/// Título de corte com a área dada, na camada das seções.
fn titulo_com(h: &FakeHost, corte: &str, area: &str) -> usize {
    textos(
        h,
        &format!("Corte {corte} – cava «Cava 1» – área de corte {area} m²"),
        CAMADA_CAVA_SECOES,
    )
    .len()
}

/// Lista de contagens por classe das seções e marcas (camadas `TRS-CAVA-SECOES` e `TRS-CAVA`).
fn contagens(h: &FakeHost) -> Vec<(&'static str, usize)> {
    [
        "CAVA_SECAO_QUADRO",
        "CAVA_SECAO_TITULO",
        "CAVA_SECAO_TERRENO",
        "CAVA_SECAO_ESCAVACAO",
        "CAVA_SECAO_MARCA",
    ]
    .iter()
    .map(|c| (*c, contar(h, c)))
    .collect()
}

#[test]
fn s1_k1_pelo_comando_desenha_o_corte_a() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let l = reta(&mut h, (-10.0, 5.0), (30.0, 5.0));
    selecionar_e_executar(&mut h, &[l]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        h.infos.iter().any(|i| i
            == "TRS_CAVASECAO: cava «Cava 1»: 1 corte(s) desenhado(s) na camada TRS-CAVA-SECOES"),
        "{:?}",
        h.infos
    );
    assert_eq!(titulo_com(&h, "A", "125,00"), 1);
    assert_eq!(contar(&h, "CAVA_SECAO_QUADRO"), 1);
    let xr = texto_do_registro(&h, "CAVA_01");
    assert!(xr.contains("corte.1.nome = A\n"), "{xr}");
    assert!(
        xr.contains(&format!("corte.1.linha = {:X}\n", l.value())),
        "{xr}"
    );
    assert_eq!(xr.matches("corte.1.vertice = ").count(), 2, "{xr}");
}

#[test]
fn s2_k2_polilinha_aberta_com_tres_vertices() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let p = poli_aberta(&mut h, &[(-10.0, 5.0), (10.0, 5.0), (10.0, 20.0)]);
    selecionar_e_executar(&mut h, &[p]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(titulo_com(&h, "A", "100,00"), 1);
    let xr = texto_do_registro(&h, "CAVA_01");
    assert_eq!(xr.matches("corte.1.vertice = ").count(), 3, "{xr}");
}

#[test]
fn s3_posicao_da_celula_ao_lado_da_escavacao() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let l = reta(&mut h, (-10.0, 5.0), (30.0, 5.0));
    selecionar_e_executar(&mut h, &[l]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let quadros = pontos_da_classe(&h, "CAVA_SECAO_QUADRO");
    assert_eq!(quadros.len(), 1);
    let q = &quadros[0];
    // Canto inferior esquerdo (E_max + 20, N_min) = (25 + 20, −5); largura 50; altura 13.
    assert!((q[0].0 - 45.0).abs() <= 0.01, "x do canto: {}", q[0].0);
    assert!((q[0].1 - (-5.0)).abs() <= 0.01, "y do canto: {}", q[0].1);
    assert!(
        (q[1].0 - q[0].0 - 50.0).abs() <= 1e-9,
        "largura: {}",
        q[1].0 - q[0].0
    );
    assert!(
        (q[3].1 - q[0].1 - 13.0).abs() <= 1e-9,
        "altura: {}",
        q[3].1 - q[0].1
    );
}

#[test]
fn s4_marcas_do_nome_nos_dois_extremos() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let l = reta(&mut h, (-10.0, 5.0), (30.0, 5.0));
    selecionar_e_executar(&mut h, &[l]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let marcas = textos(&h, "A", CAMADA_CAVA);
    assert_eq!(marcas.len(), 2, "{marcas:?}");
    let xs: Vec<f64> = marcas.iter().map(|(_, p)| p[0]).collect();
    assert!(xs.iter().any(|x| (x + 10.0).abs() <= 1e-9), "{xs:?}");
    assert!(xs.iter().any(|x| (x - 30.0).abs() <= 1e-9), "{xs:?}");
    for (hd, p) in &marcas {
        assert!((p[1] - 5.0).abs() <= 1e-9 && p[2].abs() <= 1e-9);
        assert_eq!(registro_da(&h, *hd).as_deref(), Some("CAVA_01"));
        assert_eq!(classe_de(&h, *hd).as_deref(), Some("CAVA_SECAO_MARCA"));
    }
}

#[test]
fn s5_selecao_acumula_sem_repetir_na_ordem() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let h1 = reta(&mut h, (-10.0, 5.0), (30.0, 5.0));
    let h2 = reta(&mut h, (-10.0, 8.0), (30.0, 8.0));
    let h3 = reta(&mut h, (-10.0, 11.0), (30.0, 11.0));
    cava_secao::despachar(&mut h);
    if let Some(janela) = h.janela_aberta.as_mut() {
        let _ = janela.on_selection_complete(vec![h1, h2]);
        let _ = janela.on_selection_complete(vec![h2, h3]);
        let _ = janela.on_enter();
    }
    cava_secao::executar(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let xr = texto_do_registro(&h, "CAVA_01");
    assert!(
        xr.contains(&format!("corte.1.linha = {:X}\n", h1.value())),
        "{xr}"
    );
    assert!(
        xr.contains(&format!("corte.2.linha = {:X}\n", h2.value())),
        "{xr}"
    );
    assert!(
        xr.contains(&format!("corte.3.linha = {:X}\n", h3.value())),
        "{xr}"
    );
    assert!(
        xr.contains("corte.3.nome = C\n") && !xr.contains("corte.4."),
        "{xr}"
    );
}

#[test]
fn s6_recusas_fechada_tipo_e_carimbo() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let fechada = poli_com(
        &mut h,
        &[(0.0, 0.0), (20.0, 0.0), (20.0, 10.0), (0.0, 10.0)],
        -5.0,
        &[],
    );
    let circulo = h.add_entity(EntityType::Circle(Circle {
        center: Vector3::new(5.0, 5.0, 0.0),
        radius: 2.0,
        ..Default::default()
    }));
    let carimbada = marcar(&mut h, "CAVA_CONTORNO");
    let l = reta(&mut h, (-10.0, 5.0), (30.0, 5.0));
    selecionar_e_executar(&mut h, &[fechada, circulo, carimbada, l]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let avisos: Vec<&String> = h
        .infos
        .iter()
        .filter(|i| i.contains("corte ignorado"))
        .collect();
    assert_eq!(avisos.len(), 2, "{avisos:?}");
    assert!(
        h.infos.iter().any(
            |i| i == "aviso: corte ignorado: polilinha fechada (use linha ou polilinha aberta)"
        ),
        "{:?}",
        h.infos
    );
    assert!(
        h.infos
            .iter()
            .any(|i| i == "aviso: corte ignorado: Circle (use linha ou polilinha aberta)"),
        "{:?}",
        h.infos
    );
    let xr = texto_do_registro(&h, "CAVA_01");
    assert!(
        xr.contains("corte.1.nome = A\n") && !xr.contains("corte.2."),
        "{xr}"
    );
}

#[test]
fn s7_so_invalidos_nao_muda_nada() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let fechada = poli_com(
        &mut h,
        &[(0.0, 0.0), (20.0, 0.0), (20.0, 10.0), (0.0, 10.0)],
        -5.0,
        &[],
    );
    let xr_antes = texto_do_registro(&h, "CAVA_01");
    let contagem_antes = h.doc.entities().count();
    h.sujo = false;
    selecionar_e_executar(&mut h, &[fechada]);
    assert_eq!(
        h.erros.last().map(String::as_str),
        Some("TRS_CAVASECAO: selecione ao menos uma linha")
    );
    assert_eq!(texto_do_registro(&h, "CAVA_01"), xr_antes);
    assert_eq!(h.doc.entities().count(), contagem_antes);
    assert!(!h.sujo, "a recusa não pode marcar o desenho como alterado");
}

#[test]
fn s8_redesenho_pelo_enter_sem_selecao_nao_duplica() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let l = reta(&mut h, (-10.0, 5.0), (30.0, 5.0));
    selecionar_e_executar(&mut h, &[l]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let antes = contagens(&h);
    let velhas = secoes_da(&h, "CAVA_01");
    enter_sem_selecao(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(contagens(&h), antes);
    for v in &velhas {
        assert!(!existe(&h, *v), "a seção antiga {v:?} sobrou");
    }
}

#[test]
fn s9_substituicao_troca_os_cortes_e_apaga_as_celulas_antigas() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let l = reta(&mut h, (-10.0, 5.0), (30.0, 5.0));
    selecionar_e_executar(&mut h, &[l]);
    let velhas = secoes_da(&h, "CAVA_01");
    let l2 = reta(&mut h, (-10.0, 20.0), (30.0, 20.0));
    let l3 = reta(&mut h, (-10.0, 30.0), (30.0, 30.0));
    selecionar_e_executar(&mut h, &[l2, l3]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let xr = texto_do_registro(&h, "CAVA_01");
    assert!(
        xr.contains("corte.1.nome = A\n")
            && xr.contains("corte.2.nome = B\n")
            && !xr.contains("corte.3."),
        "{xr}"
    );
    assert!(
        xr.contains(&format!("corte.1.linha = {:X}\n", l2.value())),
        "{xr}"
    );
    assert_eq!(contar(&h, "CAVA_SECAO_QUADRO"), 2);
    for v in &velhas {
        assert!(!existe(&h, *v), "célula antiga {v:?} sobrou");
    }
}

#[test]
fn s10_linha_movida_e_depois_apagada() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let l = reta(&mut h, (-10.0, 5.0), (30.0, 5.0));
    selecionar_e_executar(&mut h, &[l]);
    // Gira a linha para a vertical (5,−10)–(5,30): ela corta a cava inteira, e a área vira 75,00.
    if let Some(EntityType::Line(ln)) = h.doc.get_entity_mut(l) {
        ln.start = Vector3::new(5.0, -10.0, 0.0);
        ln.end = Vector3::new(5.0, 30.0, 0.0);
    }
    enter_sem_selecao(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let xr_depois_mover = texto_do_registro(&h, "CAVA_01");
    assert!(
        xr_depois_mover.contains("corte.1.vertice = -10; 5\n"),
        "{xr_depois_mover}"
    );
    assert!(
        xr_depois_mover.contains("corte.1.vertice = 30; 5\n"),
        "{xr_depois_mover}"
    );
    assert_eq!(titulo_com(&h, "A", "75,00"), 1);
    assert_eq!(titulo_com(&h, "A", "125,00"), 0);

    assert!(h.doc.remove_entity(l).is_some());
    h.infos.clear();
    enter_sem_selecao(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        h.infos
            .iter()
            .any(|i| i
                == "aviso: linha do corte «A» não existe mais; usando o último traçado gravado"),
        "{:?}",
        h.infos
    );
    assert_eq!(texto_do_registro(&h, "CAVA_01"), xr_depois_mover);
}

#[test]
fn s11_duas_cavas_redesenhar_uma_nao_mexe_na_outra() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    cava_2_pela_pre_selecao(&mut h);
    let l1 = reta(&mut h, (-10.0, 5.0), (30.0, 5.0));
    let l2 = reta(&mut h, (30.0, 42.0), (60.0, 42.0));

    cava_secao::despachar(&mut h);
    escolher_na_janela(&mut h, 0);
    cava_secao::selecionar_escolhida(&mut h);
    if let Some(janela) = h.janela_aberta.as_mut() {
        let _ = janela.on_selection_complete(vec![l1]);
        let _ = janela.on_enter();
    }
    cava_secao::executar(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);

    cava_secao::despachar(&mut h);
    escolher_na_janela(&mut h, 1);
    cava_secao::selecionar_escolhida(&mut h);
    if let Some(janela) = h.janela_aberta.as_mut() {
        let _ = janela.on_selection_complete(vec![l2]);
        let _ = janela.on_enter();
    }
    cava_secao::executar(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let c2_antes = secoes_da(&h, "CAVA_02");
    assert!(!c2_antes.is_empty());

    cava_secao::despachar(&mut h);
    escolher_na_janela(&mut h, 0);
    cava_secao::selecionar_escolhida(&mut h);
    if let Some(janela) = h.janela_aberta.as_mut() {
        let _ = janela.on_enter();
    }
    cava_secao::executar(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(
        secoes_da(&h, "CAVA_02"),
        c2_antes,
        "redesenhar a 1ª mexeu na 2ª"
    );
    assert!(!secoes_da(&h, "CAVA_01").is_empty());
}

#[test]
fn s12_secoes_antigas_somem_na_primeira_execucao() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let antiga = marcar(&mut h, "CAVA_SECAO_TERRENO");
    let l = reta(&mut h, (-10.0, 5.0), (30.0, 5.0));
    selecionar_e_executar(&mut h, &[l]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(!existe(&h, antiga), "a seção de carimbo antigo sobreviveu");
}

#[test]
fn s13_regravar_a_cava_pelo_trs_cava_mantem_secoes_e_marcas() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let l = reta(&mut h, (-10.0, 5.0), (30.0, 5.0));
    selecionar_e_executar(&mut h, &[l]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let antes = todas_as_secoes(&h);
    assert!(!antes.is_empty());
    grava_pela_janela(&mut h, Some("CAVA_01"), "Cava 1", linha_gravada(), &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let mut depois = todas_as_secoes(&h);
    let mut antes = antes;
    antes.sort_by_key(|hd| hd.value());
    depois.sort_by_key(|hd| hd.value());
    assert_eq!(depois, antes, "o TRS_CAVA apagou ou trocou seções e marcas");
    assert_eq!(textos(&h, "A", CAMADA_CAVA).len(), 2);
}

#[test]
fn s14_nomes_dos_cortes() {
    let nomes: Vec<String> = [0usize, 25, 26, 51, 52]
        .iter()
        .map(|i| nome_do_corte(*i))
        .collect();
    assert_eq!(nomes, vec!["A", "Z", "A1", "Z1", "A2"]);
}

#[test]
fn s15_limite_de_200_cortes() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let l = reta(&mut h, (-10.0, 5.0), (30.0, 5.0));
    selecionar_e_executar(&mut h, &[l]);
    let xr_antes = texto_do_registro(&h, "CAVA_01");
    let contagem_antes = h.doc.entities().count();
    let mut muitas = Vec::new();
    for i in 0..201 {
        let y = 100.0 + i as f64;
        muitas.push(reta(&mut h, (-10.0, y), (30.0, y)));
    }
    selecionar_e_executar(&mut h, &muitas);
    assert_eq!(
        h.erros.last().map(String::as_str),
        Some("TRS_CAVASECAO: no máximo 200 cortes por cava")
    );
    assert_eq!(texto_do_registro(&h, "CAVA_01"), xr_antes);
    assert_eq!(h.doc.entities().count(), contagem_antes + 201);
}

#[test]
fn s16_um_desfazer_cobre_xrecord_apagar_e_desenhar() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let l = reta(&mut h, (-10.0, 5.0), (30.0, 5.0));
    h.sequencia.clear();
    h.eventos.clear();
    selecionar_e_executar(&mut h, &[l]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let begins = h
        .sequencia
        .iter()
        .filter(|s| s.starts_with("begin:"))
        .count();
    assert_eq!(begins, 1, "{:?}", h.sequencia);
    assert!(h.sequencia.iter().any(|s| s == "end"));
    let ini = h
        .eventos
        .iter()
        .position(|e| e == "begin:TRSul: seções da cava");
    let fim = h.eventos.iter().position(|e| e == "end");
    let (Some(ini), Some(fim)) = (ini, fim) else {
        panic!("sem grupo de desfazer: {:?}", h.eventos);
    };
    assert!(
        h.eventos[ini..fim].iter().any(|e| e.contains("CAVA_01")),
        "{:?}",
        h.eventos
    );
    assert!(
        fim > ini + 1,
        "o grupo de desfazer ficou vazio: {:?}",
        h.eventos
    );
    assert!(
        h.eventos[ini..fim]
            .iter()
            .any(|e| e.starts_with("update_xrecord:CAVA_01")),
        "o XRecord regravado ficou fora do grupo: {:?}",
        h.eventos
    );
    // Cada inclusão e remoção (na ordem das chamadas) cai entre o begin e o end, e há inclusões.
    let ini_s = h
        .sequencia
        .iter()
        .position(|s| s == "begin:TRSul: seções da cava")
        .unwrap();
    let fim_s = h.sequencia[ini_s..]
        .iter()
        .position(|s| s == "end")
        .map(|p| p + ini_s)
        .unwrap();
    assert!(h.sequencia.iter().any(|s| s == "add"), "{:?}", h.sequencia);
    for (i, s) in h.sequencia.iter().enumerate() {
        if s == "add" || s == "remove" {
            assert!(
                i > ini_s && i < fim_s,
                "«{s}» fora do grupo de desfazer: {:?}",
                h.sequencia
            );
        }
    }
}

#[test]
fn s17_enter_sem_selecao_sem_cortes_gravados_da_erro() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    enter_sem_selecao(&mut h);
    assert_eq!(
        h.erros.last().map(String::as_str),
        Some("TRS_CAVASECAO: selecione ao menos uma linha")
    );
}

#[test]
fn s15b_exatamente_200_cortes_passam() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let muitas: Vec<Handle> = (0..200)
        .map(|i| {
            let y = 100.0 + i as f64;
            reta(&mut h, (-10.0, y), (30.0, y))
        })
        .collect();
    selecionar_e_executar(&mut h, &muitas);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let xr = texto_do_registro(&h, "CAVA_01");
    assert!(xr.contains("corte.200.nome = R7\n"), "{xr}");
}

#[test]
fn s18_celulas_dos_cortes_ficam_lado_a_lado() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let l1 = reta(&mut h, (-10.0, 5.0), (30.0, 5.0));
    let l2 = reta(&mut h, (-10.0, 20.0), (30.0, 20.0));
    selecionar_e_executar(&mut h, &[l1, l2]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let mut quadros = pontos_da_classe(&h, "CAVA_SECAO_QUADRO");
    quadros.sort_by(|a, b| a[0].0.total_cmp(&b[0].0));
    assert_eq!(quadros.len(), 2);
    // Passo = largura (50) + espaço (10): o segundo quadro começa 60 m depois do primeiro.
    let x1 = quadros[0][0].0;
    let x2 = quadros[1][0].0;
    assert!((x1 - 45.0).abs() <= 0.01, "x1 = {x1}");
    assert!((x2 - x1 - 60.0).abs() <= 0.01, "passo = {}", x2 - x1);
}

#[test]
fn s6b_linha_com_comprimento_igual_a_tolerancia_e_recusada() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let curta = reta(&mut h, (0.0, 0.0), (civil_base::tol::COMPRIMENTO, 0.0));
    selecionar_e_executar(&mut h, &[curta]);
    assert_eq!(
        h.erros.last().map(String::as_str),
        Some("TRS_CAVASECAO: selecione ao menos uma linha")
    );
    assert!(
        h.infos
            .iter()
            .any(|i| i == "aviso: corte ignorado: linha sem comprimento"),
        "{:?}",
        h.infos
    );
}

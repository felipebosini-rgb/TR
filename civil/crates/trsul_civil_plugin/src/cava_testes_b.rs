//! Continuação dos testes de `TRS_CAVA` (D2): gravação, vínculos, migração e validação.
//! Os helpers estão em `cava_testes`.

use std::collections::HashMap;

use ocs_plugin_api::dialog::{DialogControl, DialogValue};
use ocs_plugin_api::host::document::entities::Line;
use ocs_plugin_api::host::document::types::Vector3;
use ocs_plugin_api::host::{CommandStep, EntityType, HostApi, InteractiveCommand};

use crate::cava_contorno::{PegaContornos, contorno_da_polilinha};
use crate::cava_desenho::superficies_com_nome;
use crate::cava_janela::{
    JanelaEscolherCava, PENDENTE_CONTORNOS, abrir, contexto_da_janela, contornos, despachar,
    executar, padroes,
};
use crate::cava_registro::{
    atualizar_vinculos, aviso_polilinha_aberta, ler_cava, listar_cavas, proximo_registro,
    registro_de,
};
use crate::cava_testes::*;
use crate::cava_validacao::montar_pedido;
use crate::importar_landxml::guardar;
use crate::projeto_dwg::texto_para_entradas;
use crate::teste_host::{FakeHost, marcar};

#[test]
fn t13_redesenho_nao_duplica() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let total = h.doc.entities().count();
    let contornos_antes = contar(&h, "CAVA_CONTORNO");
    h.eventos.clear();
    grava_pela_janela(&mut h, Some("CAVA_01"), "Cava 1", linha_gravada(), &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(
        h.doc.entities().count(),
        total,
        "o redesenho não pode duplicar"
    );
    assert_eq!(contar(&h, "CAVA_CONTORNO"), contornos_antes);
    assert_eq!(contar(&h, "CAVA_CONTORNO"), 1);
    assert_eq!(superficies_com_nome(&h.doc, "Cava 1 - escavação").len(), 1);
    assert_eq!(
        h.eventos
            .iter()
            .filter(|e| *e == "begin:TRSul: cava")
            .count(),
        1
    );
    assert_eq!(h.eventos.iter().filter(|e| *e == "end").count(), 1);
}

#[test]
fn t14_duas_cavas_nao_se_misturam() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let p2h = p2(&mut h);
    h.selecao = vec![p2h];
    grava_pela_janela(
        &mut h,
        None,
        "Cava B",
        vec![linha("S1", "patamar 1", "-2", "0")],
        &[p2h],
    );
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(h.xrecords.contains_key("CAVA_02"));
    let de_b = do_registro(&h, "CAVA_02");
    assert!(!de_b.is_empty());
    let sup_b = superficies_com_nome(&h.doc, "Cava B - escavação");
    assert_eq!(sup_b.len(), 1);
    // Redesenha a cava A (sem refazer): as de B não podem sair nem mudar de handle.
    let de_a_antes = do_registro(&h, "CAVA_01");
    assert!(!de_a_antes.is_empty());
    grava_pela_janela(&mut h, Some("CAVA_01"), "Cava 1", linha_gravada(), &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let mut de_b_ord = de_b.clone();
    de_b_ord.sort_by_key(|h| h.value());
    let mut depois_b = do_registro(&h, "CAVA_02");
    depois_b.sort_by_key(|h| h.value());
    assert_eq!(depois_b, de_b_ord, "as entidades de B mudaram");
    assert!(de_b.iter().all(|&hd| existe(&h, hd)));
    assert_eq!(superficies_com_nome(&h.doc, "Cava B - escavação").len(), 1);
    // A foi refeita: as entidades antigas saíram e as novas têm o mesmo número.
    let de_a_depois = do_registro(&h, "CAVA_01");
    assert_eq!(de_a_depois.len(), de_a_antes.len());
    assert!(
        de_a_antes.iter().all(|&hd| !existe(&h, hd)),
        "a cava A não foi refeita"
    );
}

#[test]
fn t15_migracao_do_cava_antigo() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    let p = p1(&mut h);
    h.xrecords
        .insert("CAVA".to_owned(), texto_para_entradas(C1_ANTIGO).unwrap());
    let velha = marcar(&mut h, "CAVA_CONTORNO");
    h.selecao = vec![p];
    despachar(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(h.janelas, 1, "com cava antiga, a escolha abre primeiro");
    let cavas = listar_cavas(&h);
    assert_eq!(cavas, vec![("CAVA".to_owned(), "CAVA".to_owned())]);
    let modal = JanelaEscolherCava {
        cavas,
        selecao: vec![p],
    }
    .modal_dialog()
    .unwrap();
    let opcoes = modal
        .rows
        .iter()
        .flat_map(|r| r.controls.iter())
        .find_map(|c| match c {
            DialogControl::Choice { options, .. } => Some(options.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(opcoes, vec!["CAVA".to_owned(), "(nova cava)".to_owned()]);
    h.eventos.clear();
    grava_pela_janela(
        &mut h,
        Some("CAVA"),
        "Cava antiga",
        vec![linha("1", "cava", "-5", "0")],
        &[],
    );
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(h.xrecords.contains_key("CAVA_01"));
    assert!(!h.xrecords.contains_key("CAVA"));
    assert!(
        h.eventos.iter().any(|e| e == "delete_xrecord:CAVA"),
        "{:?}",
        h.eventos
    );
    assert!(!existe(&h, velha));
    assert_eq!(contar(&h, "CAVA_CONTORNO"), 1);
}

#[test]
fn t16_nome_repetido() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    h.eventos.clear();
    let ctx = contexto_da_janela(&h, None, &[]).unwrap();
    guardar(
        &PENDENTE_CONTORNOS,
        Ok((valores("cava 1", 0, 0, linha_gravada(), false), ctx)),
    );
    contornos(&mut h);
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("já existe uma cava chamada «Cava 1» (CAVA_01)")),
        "{:?}",
        h.erros
    );
    assert!(!h.eventos.iter().any(|e| e.starts_with("begin:")));
    assert!(!h.xrecords.contains_key("CAVA_02"));
}

#[test]
fn t17_superficies_geradas_fora_da_lista() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let ctx = contexto_da_janela(&h, None, &[]).unwrap();
    assert_eq!(ctx.superficies, vec!["TN".to_owned()]);
    // Só superfícies geradas: a cava 1 existe, mas não há terreno.
    let mut sem_terreno = FakeHost::default();
    tin(&mut sem_terreno, "Cava 1 - escavação");
    sem_terreno.xrecords.insert(
        "CAVA_01".to_owned(),
        texto_para_entradas(
            "esquema = 2\nnome = Cava 1\nfonte = desenho\nsuperficie.terreno = TN\n",
        )
        .unwrap(),
    );
    despachar(&mut sem_terreno);
    assert!(
        sem_terreno
            .erros
            .iter()
            .any(|e| e.contains("não tem superfície TIN de terreno")),
        "{:?}",
        sem_terreno.erros
    );
}

#[test]
fn t18_validacao() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    tin(&mut h, "ROCHA");
    let p = p1(&mut h);
    let q = p2(&mut h);
    h.selecao = vec![p, q];
    let ctx = contexto_da_janela(&h, None, &[p, q]).unwrap();
    // Terreno e rocha iguais (TN nos dois índices): tem de falhar por essa regra, com linha válida.
    let pos_tn = ctx.superficies.iter().position(|s| s == "TN").unwrap();
    let igual = valores(
        "Cava 1",
        pos_tn,
        pos_tn + 1,
        vec![linha("", "fundo", "-5", "0")],
        false,
    );
    assert!(
        erro_de(montar_pedido(&igual, &ctx, None, Vec::new()))
            .contains("o terreno e a rocha não podem ser a mesma superfície")
    );
    let err = |v: HashMap<String, DialogValue>| erro_de(montar_pedido(&v, &ctx, None, Vec::new()));
    assert!(
        err(valores(
            "Cava 1",
            0,
            0,
            vec![linha("", "fundo", "abc", "0")],
            false
        ))
        .contains("cota do patamar «fundo» inválida: «abc»")
    );
    assert!(
        err(valores(
            "Cava 1",
            0,
            0,
            vec![linha("", "fundo", "-5", "-1")],
            false
        ))
        .contains("não pode ser negativa")
    );
    assert!(
        err(valores(
            "Cava 1",
            0,
            0,
            vec![linha("9", "fundo", "-5", "0")],
            false
        ))
        .contains("referência «Nº» desconhecida")
    );
    assert!(
        err(valores(
            "Cava 1",
            0,
            0,
            vec![linha("S1", "a", "-5", "0"), linha("S1", "b", "-5", "0")],
            false
        ))
        .contains("aparece em duas linhas")
    );
    assert!(
        err(valores(
            "Cava 1",
            0,
            0,
            vec![linha("", "a", "-5", "0"), linha("", "a", "-5", "0")],
            false
        ))
        .contains("nome de patamar repetido")
    );
    let mut sem_tabela = valores("Cava 1", 0, 0, linha_gravada(), false);
    sem_tabela.remove("patamares");
    assert!(err(sem_tabela).contains("não devolveu a tabela de patamares"));
    let mut planos = valores("Cava 1", 0, 0, linha_gravada(), false);
    let ident = planos.remove("ident").unwrap();
    if let DialogValue::Fields(campos) = ident {
        for (k, v) in campos {
            planos.insert(k, v);
        }
    }
    assert!(err(planos).contains("não traz o grupo «ident» aninhado"));
    let feliz = valores("Cava 1", 0, 0, vec![linha("", "fundo", "-5", "0")], false);
    assert!(montar_pedido(&feliz, &ctx, None, Vec::new()).is_ok());
}

#[test]
fn t19_ordem_n_e() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    let p = poli_com(
        &mut h,
        &[(0.0, 0.0), (30.0, 0.0), (30.0, 10.0), (0.0, 10.0)],
        -5.0,
        &[],
    );
    h.selecao = vec![p];
    grava_pela_janela(
        &mut h,
        None,
        "Cava 1",
        vec![linha("S1", "patamar 1", "-5", "0")],
        &[p],
    );
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        texto_do_registro(&h, "CAVA_01").contains("patamar.1.vertice = 0; 30"),
        "{}",
        texto_do_registro(&h, "CAVA_01")
    );
    let def = ler_cava(&h, "CAVA_01").unwrap();
    assert!(
        def.patamares[0]
            .contorno
            .iter()
            .any(|q| (q.x - 30.0).abs() < 1e-9)
    );
}

#[test]
fn t20_renomear() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let total = h.doc.entities().count();
    assert_eq!(superficies_com_nome(&h.doc, "Cava 1 - escavação").len(), 1);
    grava_pela_janela(&mut h, Some("CAVA_01"), "Cava B", linha_gravada(), &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(superficies_com_nome(&h.doc, "Cava 1 - escavação").len(), 0);
    assert_eq!(superficies_com_nome(&h.doc, "Cava B - escavação").len(), 1);
    assert_eq!(
        h.doc.entities().count(),
        total,
        "renomear não pode duplicar"
    );
    assert!(h.xrecords.contains_key("CAVA_01"));
    assert!(!h.xrecords.contains_key("CAVA_02"));
}

#[test]
fn t21_cortes_preservados() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let texto = format!(
        "{}corte.1.nome = C1\ncorte.1.vertice = 0; 0\ncorte.1.vertice = 0; 10\n",
        texto_do_registro(&h, "CAVA_01")
    );
    h.xrecords
        .insert("CAVA_01".to_owned(), texto_para_entradas(&texto).unwrap());
    grava_pela_janela(&mut h, Some("CAVA_01"), "Cava 1", linha_gravada(), &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        texto_do_registro(&h, "CAVA_01").contains("corte.1.nome = C1"),
        "{}",
        texto_do_registro(&h, "CAVA_01")
    );
}

#[test]
fn t22_comandos_internos_sem_pendente() {
    let _t = trava();
    let mut h = FakeHost::default();
    executar(&mut h);
    abrir(&mut h);
    assert_eq!(h.erros.len(), 2, "{:?}", h.erros);
    assert!(
        h.erros.iter().all(|e| e.contains("comando interno")),
        "{:?}",
        h.erros
    );
    assert!(h.xrecords.is_empty());
}

#[test]
fn t23_falha_ao_gravar() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    let p = p1(&mut h);
    h.selecao = vec![p];
    h.importa_superficie = true;
    h.falha_create = true;
    grava_pela_janela(
        &mut h,
        None,
        "Cava 1",
        vec![linha("S1", "patamar 1", "-5", "0")],
        &[p],
    );
    assert!(!h.erros.is_empty());
    assert_eq!(contar(&h, "CAVA_CONTORNO"), 0);
    assert_eq!(contar(&h, "CAVA_MALHA"), 0);
    let begins = h.eventos.iter().filter(|e| e.starts_with("begin:")).count();
    let ends = h.eventos.iter().filter(|e| *e == "end").count();
    assert_eq!(begins, ends, "{:?}", h.eventos);
}

#[test]
fn t24_arco_em_doze_cordas() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    let p = poli_com(
        &mut h,
        &[(0.0, 0.0), (20.0, 0.0), (20.0, 10.0), (0.0, 10.0)],
        -5.0,
        &[(1, 1.0)],
    );
    h.selecao = vec![p];
    grava_pela_janela(
        &mut h,
        None,
        "Cava 1",
        vec![linha("S1", "patamar 1", "-5", "0")],
        &[p],
    );
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let def = ler_cava(&h, "CAVA_01").unwrap();
    assert_eq!(def.patamares[0].contorno.len(), 15);
    let ctx = contexto_da_janela(&h, Some("CAVA_01".to_owned()), &[]).unwrap();
    assert_eq!(ctx.linhas[0][4], "definido (4 vértices)");
}

#[test]
fn registro_de_formata_dois_digitos() {
    assert_eq!(registro_de(1), "CAVA_01");
    assert_eq!(registro_de(12), "CAVA_12");
}

#[test]
fn atualizar_vinculos_sem_mudanca_nao_marca_mudou() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let mut def = ler_cava(&h, "CAVA_01").unwrap();
    let (mudou, avisos) = atualizar_vinculos(&h.doc, &mut def, 0.05).unwrap();
    assert!(!mudou);
    assert!(avisos.is_empty(), "{avisos:?}");
}

#[test]
fn t06b_superficie_duplicada_e_recusada() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    let p = p1(&mut h);
    h.selecao = vec![p];
    h.duplica_superficie = true;
    grava_pela_janela(
        &mut h,
        None,
        "Cava 1",
        vec![linha("S1", "patamar 1", "-5", "0")],
        &[p],
    );
    assert!(
        h.infos.iter().any(|i| i.contains(AVISO_RECUSA)),
        "{:?}",
        h.infos
    );
    assert_eq!(superficies_com_nome(&h.doc, "Cava 1 - escavação").len(), 0);
    assert!(contar(&h, "CAVA_MALHA") > 0);
}

#[test]
fn t09b_clique_em_line_nao_grava_nada() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    let reta = h.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(10.0, 0.0, 0.0),
    )));
    let ctx = contexto_da_janela(&h, None, &[]).unwrap();
    let pedido = montar_pedido(
        &valores("Cava 1", 0, 0, vec![linha("", "fundo", "-5", "0")], false),
        &ctx,
        None,
        Vec::new(),
    )
    .unwrap();
    let mut pega = PegaContornos::new(pedido, vec![0]);
    assert!(matches!(
        pega.on_object_pick(reta, [0.0, 0.0, 0.0]),
        CommandStep::Dispatch(_)
    ));
    h.eventos.clear();
    executar(&mut h);
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("o contorno do patamar «fundo» é uma Line; use polilinha fechada")),
        "{:?}",
        h.erros
    );
    assert!(
        !h.eventos.iter().any(|e| e.starts_with("begin:")),
        "{:?}",
        h.eventos
    );
    assert!(h.xrecords.is_empty());
}

#[test]
fn proximo_registro_respeita_o_limite_de_99() {
    let mut h = FakeHost::default();
    for n in 1..=98 {
        h.xrecords.insert(registro_de(n), Vec::new());
    }
    assert_eq!(proximo_registro(&h).unwrap(), "CAVA_99");
    h.xrecords.insert("CAVA_99".to_owned(), Vec::new());
    assert!(erro_de(proximo_registro(&h)).contains("limite de 99 cavas atingido neste desenho"));
}

/// Desenho com TN e ROCHA e a cava gravada `CAVA_01`, de rocha `ROCHA` e dois patamares.
fn desenho_com_rocha(h: &mut FakeHost) {
    terreno(h);
    tin(h, "ROCHA");
    let texto = "esquema = 2\nnome = Dois\nfonte = desenho\nsuperficie.terreno = TN\n\
        superficie.rocha = ROCHA\ntalude.solo = 1\ntalude.rocha = 0,25\n\
        patamar.1.nome = a\npatamar.1.cota = -5\npatamar.1.vertice = 0; 0\n\
        patamar.1.vertice = 0; 6\npatamar.1.vertice = 4; 6\npatamar.1.vertice = 4; 0\n\
        patamar.2.nome = b\npatamar.2.cota = -2\npatamar.2.vertice = 0; 0\n\
        patamar.2.vertice = 0; 6\npatamar.2.vertice = 4; 6\npatamar.2.vertice = 4; 0\n";
    h.xrecords
        .insert("CAVA_01".to_owned(), texto_para_entradas(texto).unwrap());
}

#[test]
fn padroes_indica_terreno_e_rocha_pela_lista() {
    let mut h = FakeHost::default();
    desenho_com_rocha(&mut h);
    let ctx = contexto_da_janela(&h, Some("CAVA_01".to_owned()), &[]).unwrap();
    let pad = padroes(&ctx);
    let posicao = |nome: &str| ctx.superficies.iter().position(|s| s == nome).unwrap();
    assert_eq!(pad.terreno, posicao("TN"));
    assert_eq!(pad.rocha, posicao("ROCHA") + 1);
}

#[test]
fn montar_recusa_nome_vazio_tabela_vazia_e_referencia_fora_dos_gravados() {
    let mut h = FakeHost::default();
    desenho_com_rocha(&mut h);
    let antigo = ler_cava(&h, "CAVA_01").unwrap();
    let ctx = contexto_da_janela(&h, Some("CAVA_01".to_owned()), &[]).unwrap();
    let pos = |nome: &str| ctx.superficies.iter().position(|s| s == nome).unwrap();
    let (t, r) = (pos("TN"), pos("ROCHA") + 1);
    let ok = vec![linha("1", "a", "-5", "0"), linha("2", "b", "-2", "0")];
    assert!(
        montar_pedido(
            &valores("Dois", t, r, ok.clone(), false),
            &ctx,
            Some(antigo.clone()),
            Vec::new()
        )
        .is_ok()
    );
    assert!(
        erro_de(montar_pedido(
            &valores("   ", t, r, ok.clone(), false),
            &ctx,
            Some(antigo.clone()),
            Vec::new()
        ))
        .contains("preencha «Nome da cava»")
    );
    assert!(
        erro_de(montar_pedido(
            &valores("Dois", t, r, Vec::new(), false),
            &ctx,
            Some(antigo.clone()),
            Vec::new()
        ))
        .contains("informe ao menos um patamar")
    );
    let fora = vec![linha("3", "a", "-5", "0")];
    assert!(
        erro_de(montar_pedido(
            &valores("Dois", t, r, fora, false),
            &ctx,
            Some(antigo),
            Vec::new()
        ))
        .contains("referência «Nº» desconhecida")
    );
}

#[test]
fn listar_cavas_usa_o_nome_do_texto() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let p = poli_com(
        &mut h,
        &[(40.0, 40.0), (46.0, 40.0), (46.0, 44.0), (40.0, 44.0)],
        -2.0,
        &[],
    );
    grava_pela_janela(
        &mut h,
        None,
        "Cava B",
        vec![linha("S1", "patamar 1", "-2", "0")],
        &[p],
    );
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(
        listar_cavas(&h),
        vec![
            ("CAVA_01".to_owned(), "Cava 1".to_owned()),
            ("CAVA_02".to_owned(), "Cava B".to_owned()),
        ]
    );
}

#[test]
fn vinculo_com_polilinha_aberta_avisa_e_mantem_a_copia() {
    let _t = trava();
    let mut h = FakeHost::default();
    let p = cava_a_pela_pre_selecao(&mut h);
    if let Some(EntityType::LwPolyline(pl)) = h.doc.get_entity_mut(p) {
        pl.is_closed = false;
    }
    let mut def = ler_cava(&h, "CAVA_01").unwrap();
    let copia = def.patamares[0].contorno.clone();
    let (mudou, avisos) = atualizar_vinculos(&h.doc, &mut def, 0.05).unwrap();
    assert!(!mudou);
    assert_eq!(avisos, vec![aviso_polilinha_aberta("patamar 1")]);
    assert_eq!(def.patamares[0].contorno.len(), copia.len());
}

#[test]
fn padroes_terreno_que_sumiu_cai_no_primeiro_da_lista() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    let texto = "esquema = 2\nnome = Sumiu\nfonte = desenho\nsuperficie.terreno = SUMIU\n\
        talude.solo = 1\npatamar.1.nome = a\npatamar.1.cota = -5\npatamar.1.vertice = 0; 0\n\
        patamar.1.vertice = 0; 6\npatamar.1.vertice = 4; 6\npatamar.1.vertice = 4; 0\n";
    h.xrecords
        .insert("CAVA_01".to_owned(), texto_para_entradas(texto).unwrap());
    let ctx = contexto_da_janela(&h, Some("CAVA_01".to_owned()), &[]).unwrap();
    let pad = padroes(&ctx);
    assert_eq!(pad.terreno, 0);
    assert_eq!(pad.rocha, 0);
}

#[test]
fn contorno_inclui_o_arco_do_segmento_de_fechamento() {
    let mut h = FakeHost::default();
    let p = poli_com(
        &mut h,
        &[(0.0, 0.0), (20.0, 0.0), (20.0, 10.0), (0.0, 10.0)],
        -5.0,
        &[(3, 1.0)],
    );
    let (pontos, vertices) = contorno_da_polilinha(&h.doc, p, 0.05, "patamar 1").unwrap();
    assert_eq!(vertices, 4);
    assert_eq!(pontos.len(), 15, "o arco do fechamento tem de virar cordas");
}

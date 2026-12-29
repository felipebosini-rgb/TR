//! Testes sugeridos na revisão 4B (matam os mutantes vivos). Módulo irmão de `malha_editar` (`#[cfg(test)]
//! mod malha_testes;` em lib.rs), para alcançar `editar`, `EDICAO` e `JanelaEditarMalha`.
use crate::conjunto_apagar;
use crate::conjunto_dwg::{NOME_CONJUNTOS, id_do_carimbo, ler_registro};
use crate::conjunto_janela::{self, CampoJanela};
use crate::malha;
use crate::malha::testes::{laje_a1, pares_a1, pedido, poligono, total_de_barras, zs_das_barras};
use crate::malha_dwg;
use crate::malha_dwg::NOME_MALHAS;
use crate::malha_editar::*;
use crate::malha_plano::testes::{escolha, mapa, texto};
use crate::malha_plano::*;
use crate::teste_host::FakeHost;
use ocs_plugin_api::dialog::DialogControl;
use ocs_plugin_api::dialog::{DialogResponse, DialogValue};
use ocs_plugin_api::host::EntityType;
use ocs_plugin_api::host::XRecordEntry;
use ocs_plugin_api::host::document::entities::Circle;
use ocs_plugin_api::host::document::types::Vector3;
use ocs_plugin_api::host::{CommandStep, Handle, HostApi, InteractiveCommand};
use std::collections::BTreeSet;
use std::time::Instant;

type Pares = Vec<(&'static str, DialogValue)>;

fn a1() -> (FakeHost, Handle, Handle) {
    let mut h = FakeHost::default();
    let (c, a) = laje_a1(&mut h);
    malha::lancar(&mut h, &pedido(&pares_a1(), c, vec![a])).expect("lança");
    (h, c, a)
}
/// A1 em vista vertical, com R (0; 0), A (100; 200), B (100,6; 200,8) e cota 50.
fn vertical(extra: Pares) -> (FakeHost, Pares) {
    let mut h = FakeHost::default();
    let (c, a) = laje_a1(&mut h);
    let mut p = pares_a1();
    p.extend([(ID_PLANO, escolha(2)), (ID_COTA_REF, texto("50"))]);
    p.extend(extra);
    let mut ped = pedido(&p, c, vec![a]);
    ped.referencia = Some([[0.0; 3], [100.0, 200.0, 0.0], [100.6, 200.8, 0.0]]);
    malha::lancar(&mut h, &ped).expect("vertical");
    (h, p)
}
fn no_desenho(h: &FakeHost) -> usize {
    h.doc
        .entities()
        .filter(|e| id_do_carimbo(e).is_some())
        .count()
}
/// Vértices (arredondados) de todas as barras, em ordem fixa.
fn assina(h: &FakeHost) -> Vec<String> {
    let mut v: Vec<String> = h
        .doc
        .entities()
        .filter(|e| id_do_carimbo(e).is_some())
        .filter_map(|e| match e {
            EntityType::Polyline3D(p) => Some(
                p.vertices
                    .iter()
                    .map(|v| {
                        format!(
                            "{:.6} {:.6} {:.6}",
                            v.position.x, v.position.y, v.position.z
                        )
                    })
                    .collect(),
            ),
            _ => None,
        })
        .collect();
    v.sort();
    v
}
fn barra(h: &FakeHost) -> Handle {
    let mut hs: Vec<Handle> = h
        .doc
        .entities()
        .filter(|e| id_do_carimbo(e).is_some())
        .map(|e| e.common().handle)
        .collect();
    hs.sort();
    hs[0]
}
fn edicao(h: &FakeHost, pares: &Pares, aberturas: Vec<Handle>) -> Edicao {
    let mut e = edicao_da_janela(&dados_da_malha(h, barra(h)).expect("malha"), &mapa(pares));
    e.aberturas = aberturas;
    e
}
fn com(mais: Pares) -> Pares {
    let mut p = pares_a1();
    p.extend(mais);
    p
}

// H05, H06
#[test]
fn padroes_mostrados_na_janela() {
    let def = malha::janela_malha("t", &[], false);
    let padrao = |id: &str| {
        def.rows
            .iter()
            .flat_map(|r| r.controls.iter())
            .find_map(|c| match c {
                DialogControl::Choice {
                    id: i,
                    default_index,
                    options,
                    ..
                } if i == id => Some(options[*default_index].clone()),
                _ => None,
            })
    };
    assert_eq!(padrao(ID_BITOLA1).as_deref(), Some("Ø10 mm"));
    assert_eq!(padrao(ID_BITOLA2).as_deref(), Some("Ø10 mm"));
    assert_eq!(padrao(ID_FACES).as_deref(), Some("As duas faces"));
}
// H15
#[test]
fn massa_da_a1() {
    let mut h = FakeHost::default();
    let (c, a) = laje_a1(&mut h);
    let l = malha::lancar(&mut h, &pedido(&pares_a1(), c, vec![a])).expect("lança");
    assert!(l[0].contains("(N1 a N6), 451,80 kg;"), "{}", l[0]);
    assert_eq!(l.len(), 1);
    assert!(h.sujo); // R01
}
// H17, R08, R18: um grupo com o rótulo, uma linha só, mesmo id de malha
#[test]
fn edicao_e_um_grupo_e_mantem_a_linha() {
    let (mut h, _, a) = a1();
    h.sequencia.clear();
    h.sujo = false;
    let e = edicao(&h, &pares_a1(), vec![]);
    editar(&mut h, &e).expect("edita");
    let grupos: Vec<&String> = h
        .sequencia
        .iter()
        .filter(|s| s.starts_with("begin"))
        .collect();
    assert_eq!(grupos, ["begin:TRSul: editar malha"]);
    let l = malha_dwg::ler(&h).expect("lê").legiveis;
    assert_eq!(
        l.iter()
            .map(|m| (m.id, m.primeiro, m.ultimo))
            .collect::<Vec<_>>(),
        [(1, 17, 32)]
    );
    assert_eq!(l[0].aberturas, [a]);
    assert!(h.sujo);
}
// R02, R20, H16
#[test]
fn camada_travada_na_edicao_e_no_apagar_nao_muda_registro_nem_linha() {
    for parcial in [0usize, 20] {
        let (mut h, _, _) = a1();
        let (reg, x) = (ler_registro(&h).expect("r"), h.xrecords.clone());
        h.recusa_remocao_a_partir_de = Some(h.remocoes_pedidas + parcial);
        let e = edicao(&h, &pares_a1(), vec![]);
        let erro = editar(&mut h, &e).expect_err("recusa");
        assert!(
            erro.contains(&format!("recusou apagar {} barra(s)", 148 - parcial)),
            "{erro}"
        );
        assert_eq!(
            erro.contains("desfaça (undo)"),
            parcial > 0,
            "ACHADO M1: {erro}"
        );
        assert_eq!(
            (ler_registro(&h).expect("r"), &h.xrecords, no_desenho(&h)),
            (reg, &x, 148 - parcial)
        );
    }
}
#[test]
fn camada_travada_no_apagar_nao_muda_registro_nem_linha() {
    let (mut h, _, _) = a1();
    let x = h.xrecords.clone();
    h.recusa_remocao_a_partir_de = Some(h.remocoes_pedidas + 20);
    let erro = apagar_malhas(&mut h, &[1].into_iter().collect()).expect_err("recusa");
    assert!(
        erro.contains("recusou apagar 128") && erro.contains("20 barra(s) já saíram"),
        "{erro}"
    );
    assert_eq!(h.xrecords, x);
}
// R03
#[test]
fn criacao_recusada_no_lancamento_nao_deixa_nada() {
    let mut h = FakeHost::default();
    let (c, a) = laje_a1(&mut h);
    h.recusa_a_partir_de = Some(h.pedidas + 60);
    let erro = malha::lancar(&mut h, &pedido(&pares_a1(), c, vec![a])).expect_err("recusa");
    assert!(erro.contains("recusou"), "{erro}");
    assert_eq!(no_desenho(&h), 0);
    assert!(h.xrecords.is_empty(), "{:?}", h.xrecords.keys());
}
// R04, R05
#[test]
fn falha_de_cada_xrecord_na_edicao_tira_as_novas_e_volta_o_registro() {
    for nome in [NOME_CONJUNTOS, NOME_MALHAS] {
        let (mut h, _, _) = a1();
        let x = h.xrecords.clone();
        h.falha_update = Some(nome.to_owned());
        let e = edicao(&h, &pares_a1(), vec![]);
        let erro = editar(&mut h, &e).expect_err("falha");
        assert!(erro.contains("desfaça (undo)"), "{erro}");
        assert_eq!(no_desenho(&h), 0, "{nome}");
        assert_eq!(h.xrecords, x, "{nome}");
    }
}
// R06
#[test]
fn barras_de_conjunto_na_selecao_de_aberturas_saem_sem_aviso() {
    let (mut h, c, a) = a1();
    let b = barra(&h);
    let l = malha::lancar(&mut h, &pedido(&pares_a1(), c, vec![a, b])).expect("lança");
    assert_eq!(l.len(), 1);
    assert_eq!(malha_dwg::ler(&h).expect("lê").legiveis[1].aberturas, [a]);
}
// R07
#[test]
fn escolher_de_novo_sem_selecao_tira_as_aberturas_e_com_selecao_troca() {
    let (mut h, _, _) = a1();
    let p = com(vec![(ID_ABERTURAS, escolha(1))]);
    let e = edicao(&h, &p, vec![]);
    editar(&mut h, &e).expect("sem aberturas");
    assert_eq!(total_de_barras(&h), 116);
    assert!(
        malha_dwg::ler(&h).expect("lê").legiveis[0]
            .aberturas
            .is_empty()
    );
    let nova = poligono(
        &mut h,
        &[(2.0, 1.2), (3.2, 1.2), (3.2, 2.5), (2.0, 2.5)],
        0.0,
    );
    let e = edicao(&h, &p, vec![nova]);
    editar(&mut h, &e).expect("com abertura");
    assert_eq!(total_de_barras(&h), 148);
}
// R09, R10, R26
#[test]
fn edicao_sem_mudanca_da_as_mesmas_barras_na_vertical_e_na_planta() {
    let (mut h, p) = vertical(vec![]);
    let (s, r) = (
        assina(&h),
        malha_dwg::ler(&h).expect("lê").legiveis[0].referencia,
    );
    assert_eq!(s.len(), 148); // R26: com a abertura relativa a R
    let e = edicao(&h, &p, vec![]);
    editar(&mut h, &e).expect("vertical");
    assert_eq!(assina(&h), s);
    assert!(r.is_some());
    assert_eq!(malha_dwg::ler(&h).expect("lê").legiveis[0].referencia, r);
    let (mut h, _, _) = a1();
    let (s, z) = (assina(&h), zs_das_barras(&h));
    let e = edicao(&h, &pares_a1(), vec![]);
    editar(&mut h, &e).expect("planta"); // R11: a elevação 12,5 fica
    assert_eq!((assina(&h), zs_das_barras(&h)), (s, z));
}
// R26: R fora da origem, com abertura
#[test]
fn abertura_da_vista_vertical_e_relativa_a_r() {
    let mut h = FakeHost::default();
    let c = poligono(
        &mut h,
        &[(50.0, 30.0), (56.0, 30.0), (56.0, 34.0), (50.0, 34.0)],
        0.0,
    );
    let a = poligono(
        &mut h,
        &[(52.0, 31.2), (53.2, 31.2), (53.2, 32.5), (52.0, 32.5)],
        0.0,
    );
    let mut ped = pedido(
        &com(vec![(ID_PLANO, escolha(2)), (ID_COTA_REF, texto("50"))]),
        c,
        vec![a],
    );
    ped.referencia = Some([[50.0, 30.0, 0.0], [100.0, 200.0, 0.0], [100.6, 200.8, 0.0]]);
    malha::lancar(&mut h, &ped).expect("lança");
    let (origem, _) = vertical(vec![]);
    assert_eq!(assina(&h), assina(&origem));
}
// R12, R16, R17, R13, R14
#[test]
fn avisos_da_malha() {
    let lanca = |pts: &[(f64, f64)], ab: Option<&[(f64, f64)]>, p: Pares| {
        let mut h = FakeHost::default();
        let c = poligono(&mut h, pts, 0.0);
        let a = ab.map(|a| poligono(&mut h, a, 0.0)).into_iter().collect();
        malha::lancar(&mut h, &pedido(&p, c, a)).expect("lança")
    };
    let l = lanca(
        &[(0.0, 0.0), (6.0, 0.0), (4.0, 3.0), (0.0, 3.0)],
        Some(&[(8.0, 0.0), (9.0, 0.0), (9.0, 1.0)]),
        vec![(ID_MINIMO, texto("60"))],
    );
    assert_eq!(
        l[1..],
        [
            "6 trecho(s) menor(es) que 60 cm não armado(s)",
            "1 abertura(s) fora do contorno, sem efeito",
            "4 linha(s) sem barra"
        ]
    );
    let longa = [(0.0, 0.0), (20.0, 0.0), (20.0, 1.0), (0.0, 1.0)];
    let l = lanca(&longa, None, vec![]);
    assert_eq!(
        l[1..],
        ["TRS_MALHA: traspasse calculado com fck 25 MPa: Ø10 76 cm"]
    );
    let l = lanca(&longa, None, vec![(ID_TRASPASSE1, texto("0"))]);
    assert_eq!(
        l[1..],
        [
            "14 barra(s) com mais de 12 m: com traspasse 0 elas não emendam; deixe o campo vazio para o programa calcular"
        ]
    );
    let l = lanca(&longa, None, vec![(ID_TRASPASSE1, texto("60"))]);
    assert!(
        l[0].contains("7 linhas a cada 14,7 cm, 7 emenda(s) de 60 cm por face"),
        "{}",
        l[0]
    );
    assert_eq!(l.len(), 2, "{l:?}");
    assert!(
        l[1].starts_with("TRS_MALHA: aviso na direção 1: "),
        "{}",
        l[1]
    );
    assert!(l[1].contains("traspasse de 60 cm"), "{}", l[1]);
    assert!(l[1].contains("76 cm"), "{}", l[1]);
}
// R15, R32: emendas na mesma seção contam como coincidentes? O aviso sai no caso D25 (23,41 m).
#[test]
fn aviso_de_emendas_coincidentes_e_escolha_da_mesma_secao() {
    let mut h = FakeHost::default();
    let c = poligono(
        &mut h,
        &[(0.0, 0.0), (23.5, 0.0), (23.5, 1.0), (0.0, 1.0)],
        0.0,
    );
    let p = vec![
        (ID_BITOLA1, escolha(6)),
        (ID_TRASPASSE1, texto("60")),
        (ID_ESPACAMENTO2, texto("")),
    ];
    let l = malha::lancar(&mut h, &pedido(&p, c, vec![])).expect("lança");
    assert!(
        l.iter().any(|x| x.contains("emendas de barras vizinhas")),
        "{l:?}"
    );
    let e = |i| {
        escolhas_de(&mapa(&[(ID_EMENDAS, escolha(i))]), "x", false)
            .expect("ok")
            .alternadas
    };
    assert!(e(0) && !e(1));
}
// R19: a recusa sai antes do clique (precisa de `malha::guardar` pub(crate))
#[test]
fn mesma_referencia_com_linha_ilegivel_recusa_antes_do_clique() {
    let _t = crate::malha::testes::trava();
    let (mut h, _) = vertical(vec![]);
    let linha = ocs_plugin_api::host::XRecordEntry::string(1, "M|9|lixo".to_owned());
    h.xrecords.get_mut(NOME_MALHAS).expect("x").push(linha);
    let ped = pedido(&com(vec![(ID_PLANO, escolha(3))]), Handle::new(1), vec![]);
    malha::guardar(Instant::now(), Ok(ped));
    malha::despachar_contorno(&mut h);
    assert!(h.erros[0].contains("tem linha ilegível"), "{:?}", h.erros);
    assert_eq!(h.janelas, 0);
}
// R21
#[test]
fn circulo_como_abertura_da_o_mesmo_que_o_poligono_no_lugar_certo() {
    let mut h = FakeHost::default();
    let (c, _) = laje_a1(&mut h);
    let circ = h.doc.add_entity(EntityType::Circle(Circle {
        center: Vector3::new(3.0, 2.0, 0.0),
        radius: 0.4,
        ..Default::default()
    }));
    let p = vec![(ID_FACES, escolha(0)), (ID_ESPACAMENTO2, texto(""))];
    let l = malha::lancar(&mut h, &pedido(&p, c, vec![circ.expect("círculo")])).expect("lança");
    assert!(
        l[0].starts_with("TRS_MALHA: 34 barras em 16 conjuntos"),
        "{}",
        l[0]
    );
}
// R22, R23, R25
#[test]
fn cada_campo_vai_para_o_seu_lugar() {
    let e = escolhas_de(
        &mapa(&[
            (ID_EXTERNA, escolha(1)),
            (ID_PONTA_ABERTURA, escolha(1)),
            (ID_TRASPASSE2, texto("80")),
        ]),
        "x",
        false,
    )
    .expect("ok");
    assert!(e.externa_e_a_2 && e.dobra_abertura && !e.dobra_borda);
    assert_eq!(e.direcao_1.traspasse_cm, None);
    assert_eq!(e.direcao_2.and_then(|d| d.traspasse_cm), Some(80.0));
}
// R28, R29
#[test]
fn passos_da_edicao() {
    let (h, _, a) = a1();
    let dados = dados_da_malha(&h, barra(&h)).expect("malha");
    let mut j = JanelaEditarMalha { dados };
    let passo = |s: CommandStep| match s {
        CommandStep::Dispatch(c) => c,
        _ => String::new(),
    };
    let m = |i| DialogResponse::Submitted(mapa(&com(vec![(ID_ABERTURAS, escolha(i))])));
    assert_eq!(passo(j.on_dialog_response(m(0))), COMANDO_EXECUTAR_EDITAR);
    assert_eq!(passo(j.on_dialog_response(m(1))), COMANDO_ABERTURAS_EDITAR);
    let e = EDICAO.lock().expect("trava").take().expect("edição").1;
    let mut s = PegarAberturasEditar { edicao: e };
    s.on_selection_complete(vec![a, Handle::new(900), a]);
    assert_eq!(s.edicao.aberturas, [a, Handle::new(900)]);
}
// ACHADO A1: a escolha «Escolher de novo» não pode voltar como padrão da edição seguinte
#[test]
fn escolher_de_novo_nao_fica_guardado_na_malha() {
    let (mut h, _, a) = a1();
    let e = edicao(&h, &com(vec![(ID_ABERTURAS, escolha(1))]), vec![a]);
    editar(&mut h, &e).expect("edita");
    let campos = malha_dwg::ler(&h).expect("lê").legiveis[0].campos.clone();
    let guardado = campos.iter().find(|(k, _)| k == ID_ABERTURAS);
    assert!(
        matches!(guardado, None | Some((_, CampoJanela::Indice(0)))),
        "ACHADO A1: {guardado:?}"
    );
}
// ACHADO M2: a cota digitada na edição não vale; não pode ser guardada como se valesse
#[test]
fn cota_da_referencia_guardada_segue_a_do_lancamento() {
    let (mut h, mut p) = vertical(vec![]);
    let s = assina(&h);
    p.push((ID_COTA_REF, texto("60")));
    let e = edicao(&h, &p, vec![]);
    let r = editar(&mut h, &e);
    assert_eq!(assina(&h), s);
    let campos = malha_dwg::ler(&h).expect("lê").legiveis[0].campos.clone();
    let cota = campos.iter().find(|(k, _)| k == ID_COTA_REF).cloned();
    assert!(
        r.is_err() || cota != Some((ID_COTA_REF.into(), CampoJanela::Texto("60".into()))),
        "ACHADO M2: {cota:?}"
    );
}
// ACHADO B: malha sem conjunto (TRS_CONJUNTOAPAGAR em tudo) não dá referência
#[test]
fn referencia_de_malha_sem_conjuntos_nao_vale() {
    let (mut h, _) = vertical(vec![]);
    h.selecao = h
        .doc
        .entities()
        .filter(|e| id_do_carimbo(e).is_some())
        .map(|e| e.common().handle)
        .collect();
    conjunto_apagar::despachar(&mut h);
    assert_eq!(total_de_barras(&h), 0);
    assert!(
        crate::barra::ultima_do_desenho(&h).is_none(),
        "ACHADO: referência de malha apagada"
    );
}
// ACHADO B: perna digitada sem ponta dobrada não avisa
#[test]
fn perna_sem_dobra_nao_avisa() {
    let mut h = FakeHost::default();
    let (c, _) = laje_a1(&mut h);
    let l = malha::lancar(&mut h, &pedido(&[(ID_PERNA, texto("25"))], c, vec![])).expect("lança");
    assert_eq!(l.len(), 1, "ACHADO: {l:?}");
}
// R27, R31: passos do lançamento (usa o `PENDENTE`: trava comum com os testes de `malha.rs`)
#[test]
fn passos_do_lancamento() {
    let _t = crate::malha::testes::trava();
    let mut h = FakeHost::default();
    let (c, a) = laje_a1(&mut h);
    let passo = |s: CommandStep| match s {
        CommandStep::Dispatch(c) => c,
        _ => String::new(),
    };
    let r = malha::JanelaMalha {
        padroes: Vec::new(),
    }
    .on_dialog_response(DialogResponse::Submitted(mapa(&pares_a1())));
    assert_eq!(passo(r), malha::COMANDO_CONTORNO);
    malha::despachar_contorno(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let mut j = h.janela_aberta.take().expect("clique no contorno");
    assert_eq!(
        passo(j.on_object_pick(c, [0.0; 3])),
        malha::COMANDO_ABERTURAS
    );
    malha::despachar_aberturas(&mut h);
    let mut j = h.janela_aberta.take().expect("aberturas");
    j.on_selection_complete(vec![a]);
    assert_eq!(passo(j.on_enter()), malha::COMANDO_EXECUTAR);
    malha::executar(&mut h);
    assert_eq!((no_desenho(&h), h.erros.len()), (148, 0));
    let pedido = pedido(&[(ID_PLANO, escolha(2))], c, vec![]);
    let mut j = malha::PegarAberturas {
        pedido,
        escolhidas: BTreeSet::new(),
    };
    assert_eq!(passo(j.on_enter()), malha::COMANDO_REFERENCIA);
    malha::despachar_referencia(&mut h);
    let mut j = h.janela_aberta.take().expect("R, A, B");
    j.on_point([0.0; 3]);
    j.on_point([100.0, 200.0, 0.0]);
    assert_eq!(
        passo(j.on_point([100.6, 200.8, 0.0])),
        malha::COMANDO_EXECUTAR
    );
    malha::executar(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(malha_dwg::ler(&h).expect("lê").legiveis.len(), 2);
}

/// Malha vertical num contorno de 6 × 4 m em `x0`, com A em `a` e B = A + (0,6; 0,8), cota 50.
fn vertical_em(h: &mut FakeHost, x0: f64, a: [f64; 2]) -> Handle {
    let c = poligono(
        h,
        &[(x0, 0.0), (x0 + 6.0, 0.0), (x0 + 6.0, 4.0), (x0, 4.0)],
        0.0,
    );
    let mut ped = pedido(
        &com(vec![(ID_PLANO, escolha(2)), (ID_COTA_REF, texto("50"))]),
        c,
        vec![],
    );
    ped.referencia = Some([[0.0; 3], [a[0], a[1], 0.0], [a[0] + 0.6, a[1] + 0.8, 0.0]]);
    malha::lancar(h, &ped).expect("vertical");
    c
}
fn perto(x: f64, y: f64) -> bool {
    (x - y).abs() < 1e-9
}
/// Referência de A (x; y) da malha do contorno `c`.
fn ref_a_da_malha(h: &FakeHost, c: Handle) -> [f64; 2] {
    malha_dwg::ler(h)
        .expect("lê")
        .legiveis
        .iter()
        .find(|m| m.contorno == c)
        .and_then(|m| m.referencia)
        .expect("malha com referência")
        .a
}

// M3 (decisão do diretor): «mesma referência» é a do lançamento mais recente; editar a malha antiga não a muda.
#[test]
fn mesma_referencia_ignora_a_edicao_da_malha_antiga() {
    let mut h = FakeHost::default();
    let _c1 = vertical_em(&mut h, 0.0, [100.0, 200.0]);
    let _c2 = vertical_em(&mut h, 20.0, [900.0, 0.0]);
    // A barra de menor handle é a da malha 1: a edição dela dá ids novos, maiores que os da malha 2.
    let e = edicao(
        &h,
        &com(vec![(ID_PLANO, escolha(2)), (ID_COTA_REF, texto("50"))]),
        vec![],
    );
    editar(&mut h, &e).expect("edita a malha 1");
    let c3 = poligono(
        &mut h,
        &[(40.0, 0.0), (46.0, 0.0), (46.0, 4.0), (40.0, 4.0)],
        0.0,
    );
    let ped = pedido(
        &com(vec![(ID_PLANO, escolha(3)), (ID_COTA_REF, texto("50"))]),
        c3,
        vec![],
    );
    let l = malha::lancar(&mut h, &ped).expect("mesma referência");
    assert!(
        perto(ref_a_da_malha(&h, c3)[0], 900.0),
        "{:?}",
        ref_a_da_malha(&h, c3)
    );
    assert!(perto(ref_a_da_malha(&h, c3)[1], 0.0));
    assert!(
        l[0].ends_with("; referência A (900,000; 0,000), cota 50,000 m"),
        "{}",
        l[0]
    );
}

// M3: depois da malha, um TRS_BARRA com referência de id maior é a «mesma» do lançamento mais recente.
#[test]
fn mesma_referencia_depois_de_um_trs_barra_usa_o_barra() {
    let mut h = FakeHost::default();
    let _c1 = vertical_em(&mut h, 0.0, [100.0, 200.0]);
    let maior = malha_dwg::ler(&h).expect("lê").legiveis[0].ordem;
    let janela = conjunto_janela::DadosJanela {
        id: maior + 1,
        campos: Vec::new(),
        alvo: conjunto_janela::Alvo::Ponto([0.0; 3]),
        referencia: Some(crate::barra_contorno::Referencia {
            r: [0.0, 0.0],
            a: [900.0, 0.0],
            u: [1.0, 0.0],
            cota_m: 40.0,
        }),
        ancora: None,
    };
    h.xrecords.insert(
        conjunto_janela::NOME_JANELA.to_owned(),
        vec![
            XRecordEntry::int16(70, 1),
            XRecordEntry::string(1, janela.para_linha().expect("linha")),
        ],
    );
    let c2 = poligono(
        &mut h,
        &[(40.0, 0.0), (46.0, 0.0), (46.0, 4.0), (40.0, 4.0)],
        0.0,
    );
    let ped = pedido(
        &com(vec![(ID_PLANO, escolha(3)), (ID_COTA_REF, texto("50"))]),
        c2,
        vec![],
    );
    malha::lancar(&mut h, &ped).expect("mesma");
    assert!(perto(ref_a_da_malha(&h, c2)[0], 900.0));
}

// B3: traspasse digitado sem barra longa não mostra «0 emenda(s)».
#[test]
fn traspasse_sem_barra_longa_nao_mostra_emenda_zero() {
    let mut h = FakeHost::default();
    let (c, _) = laje_a1(&mut h);
    let l =
        malha::lancar(&mut h, &pedido(&[(ID_TRASPASSE1, texto("60"))], c, vec![])).expect("lança");
    assert!(!l[0].contains("emenda"), "{}", l[0]);
}

// B4: malha copiada (mesmo carimbo): editar pela cópia tira as barras da cópia também, e avisa.
#[test]
fn copia_da_malha_sai_junto_na_edicao_e_no_apagar() {
    let (mut h, _, _) = a1();
    let originais: Vec<EntityType> = h
        .doc
        .entities()
        .filter(|e| id_do_carimbo(e).is_some())
        .cloned()
        .collect();
    for mut e in originais {
        // Cópia de verdade: a base dá um handle novo; o `FakeHost` guardaria o mesmo, e a cópia sumiria por cima.
        e.as_entity_mut().set_handle(Handle::NULL);
        h.add_entity(e);
    }
    let e = edicao(&h, &pares_a1(), vec![]);
    let l = editar(&mut h, &e).expect("edita");
    assert!(
        l.iter()
            .any(|x| x.ends_with("saíram também 148 objeto(s) além do previsto (cópia da malha?)")),
        "{l:?}"
    );
    assert_eq!(total_de_barras(&h), 148);
    // Apagar: a cópia saiu com a malha; a mensagem diz quantas barras eram da cópia.
    let (mut h, _, _) = a1();
    let originais: Vec<EntityType> = h
        .doc
        .entities()
        .filter(|e| id_do_carimbo(e).is_some())
        .cloned()
        .collect();
    for mut e in originais {
        // Cópia de verdade: a base dá um handle novo; o `FakeHost` guardaria o mesmo, e a cópia sumiria por cima.
        e.as_entity_mut().set_handle(Handle::NULL);
        h.add_entity(e);
    }
    let msg = apagar_malhas(&mut h, &[1].into_iter().collect()).expect("apaga");
    assert!(
        msg.ends_with("; saíram também 148 objeto(s) além do previsto (cópia da malha?)"),
        "{msg}"
    );
}

// B6: na edição, abertura que não serve diz «nada mudou», não «nada foi criado».
#[test]
fn abertura_que_nao_serve_na_edicao_diz_nada_mudou() {
    use ocs_plugin_api::host::document::entities::LwPolyline;
    use ocs_plugin_api::host::document::types::Vector2;
    let (mut h, _, _) = a1();
    let mut aberta = LwPolyline::from_points(vec![
        Vector2::new(0.0, 0.0),
        Vector2::new(1.0, 0.0),
        Vector2::new(1.0, 1.0),
    ]);
    aberta.is_closed = false;
    let aberta = h.add_entity(EntityType::LwPolyline(aberta));
    let e = edicao(&h, &com(vec![(ID_ABERTURAS, escolha(1))]), vec![aberta]);
    let erro = editar(&mut h, &e).expect_err("abertura aberta");
    assert!(
        erro.contains("nada mudou") && !erro.contains("nada foi criado"),
        "{erro}"
    );
}

/// Copia todas as barras do desenho (handle novo, mesmo carimbo), como o COPY da base.
fn copia_barras(h: &mut FakeHost) {
    let barras: Vec<EntityType> = h
        .doc
        .entities()
        .filter(|e| id_do_carimbo(e).is_some())
        .cloned()
        .collect();
    for mut e in barras {
        e.as_entity_mut().set_handle(Handle::NULL);
        h.add_entity(e);
    }
}

// B4: a conta das copiadas é só da malha editada ou apagada, mesmo com outra malha no desenho.
#[test]
fn copiadas_contam_so_a_malha_do_comando() {
    let duas = || {
        let (mut h, _, _) = a1();
        copia_barras(&mut h);
        let c = poligono(
            &mut h,
            &[(20.0, 0.0), (26.0, 0.0), (26.0, 4.0), (20.0, 4.0)],
            12.5,
        );
        malha::lancar(&mut h, &pedido(&pares_a1(), c, vec![])).expect("malha 2");
        h
    };
    let aviso = "saíram também 148 objeto(s) além do previsto (cópia da malha?)";
    let mut h = duas();
    let e = edicao(&h, &pares_a1(), vec![]);
    let l = editar(&mut h, &e).expect("edita a malha 1");
    assert!(l.iter().any(|x| x == aviso), "{l:?}");
    let mut h = duas();
    h.sujo = false;
    let msg = apagar_malhas(&mut h, &[1].into_iter().collect()).expect("apaga a malha 1");
    assert!(msg.ends_with(&format!("; {aviso}")), "{msg}");
    assert!(h.sujo);
}

// Item 3: a mensagem leva A (não R), no lançamento e na edição; na planta não há referência.
#[test]
fn mensagem_da_vertical_termina_com_a_referencia_a() {
    let fim = "; referência A (100,000; 200,000), cota 50,000 m";
    let mut h = FakeHost::default();
    let (c, a) = laje_a1(&mut h);
    let p = com(vec![(ID_PLANO, escolha(2)), (ID_COTA_REF, texto("50"))]);
    let mut ped = pedido(&p, c, vec![a]);
    ped.referencia = Some([[1.0, 2.0, 0.0], [100.0, 200.0, 0.0], [100.6, 200.8, 0.0]]);
    let l = malha::lancar(&mut h, &ped).expect("vertical");
    assert!(l[0].ends_with(fim), "{}", l[0]);
    let e = edicao(&h, &p, vec![]);
    let l = editar(&mut h, &e).expect("edita");
    assert!(l[0].ends_with(fim), "{}", l[0]);
    let (mut h, _, _) = a1();
    let e = edicao(&h, &pares_a1(), vec![]);
    let l = editar(&mut h, &e).expect("edita a planta");
    assert!(!l[0].contains("referência"), "{}", l[0]);
}

// M2: a janela da edição mostra a cota que a malha usa, na «nova referência» e na «mesma referência».
#[test]
fn janela_da_edicao_mostra_a_cota_que_vale() {
    let cota = |h: &FakeHost, id: u32| {
        let dados = malha_dwg::ler(h)
            .expect("lê")
            .legiveis
            .into_iter()
            .find(|m| m.id == id)
            .expect("malha");
        let def = JanelaEditarMalha { dados }.modal_dialog().expect("janela");
        def.rows
            .iter()
            .flat_map(|r| r.controls.iter())
            .find_map(|c| match c {
                DialogControl::Text { id, default, .. } if id == ID_COTA_REF => {
                    Some(default.clone())
                }
                _ => None,
            })
            .expect("campo da cota")
    };
    let (mut h, p) = vertical(vec![(ID_COTA_REF, texto("50,25"))]);
    assert_eq!(cota(&h, 1), "50,25");
    let mut digitada = p.clone();
    digitada.push((ID_COTA_REF, texto("60")));
    let e = edicao(&h, &digitada, vec![]);
    editar(&mut h, &e).expect("edita");
    assert_eq!(cota(&h, 1), "50,25");
    let c = poligono(
        &mut h,
        &[(40.0, 0.0), (46.0, 0.0), (46.0, 4.0), (40.0, 4.0)],
        0.0,
    );
    let mesma = com(vec![(ID_PLANO, escolha(3)), (ID_COTA_REF, texto("0"))]);
    let mut ped = pedido(&mesma, c, vec![]);
    ped.campos = conjunto_janela::campos_do_mapa(&mapa(&mesma));
    malha::lancar(&mut h, &ped).expect("mesma");
    assert_eq!(cota(&h, 2), "50,25");
}

// M2: os campos guardados na edição ficam com a cota do lançamento.
#[test]
fn campos_da_edicao_guardam_a_cota_do_lancamento() {
    let (h, _) = vertical(vec![]);
    let mut dados = dados_da_malha(&h, barra(&h)).expect("malha");
    dados.campos = vec![(ID_COTA_REF.to_owned(), CampoJanela::Texto("50".to_owned()))];
    let e = edicao_da_janela(&dados, &mapa(&[(ID_COTA_REF, texto("60"))]));
    let cotas: Vec<&CampoJanela> = e
        .campos
        .iter()
        .filter(|(k, _)| k == ID_COTA_REF)
        .map(|(_, v)| v)
        .collect();
    assert_eq!(cotas, [&CampoJanela::Texto("50".to_owned())]);
}

// B2: ponta dobrada só nas aberturas também avisa. B6: no lançamento a mensagem segue «nada foi criado».
#[test]
fn dobra_so_na_abertura_avisa_e_lancamento_diz_nada_foi_criado() {
    let mut h = FakeHost::default();
    let (c, a) = laje_a1(&mut h);
    let pares = [(ID_PONTA_ABERTURA, escolha(1)), (ID_PERNA, texto("25"))];
    let l = malha::lancar(&mut h, &pedido(&pares, c, vec![a])).expect("lança");
    assert!(l.iter().any(|x| x.contains("passa do cobrimento")), "{l:?}");
    let sumiu = Handle::new(0xFFFF);
    let erro = malha::lancar(&mut h, &pedido(&pares_a1(), c, vec![sumiu])).expect_err("abertura");
    assert!(erro.ends_with("; nada foi criado"), "{erro}");
}

/// z6: a dica de desfazer da malha sai só quando algo mudou no desenho de fato (barra que ficou, ou registro que não
/// voltou). Sem isso, a mensagem termina em «nada mudou».
#[test]
fn z6_dica_de_desfazer_da_malha_so_com_mudanca_de_fato() {
    let mut h = FakeHost::default();
    let (c, a) = laje_a1(&mut h);
    h.recusa_entidades = true;
    let erro = malha::lancar(&mut h, &pedido(&pares_a1(), c, vec![a])).expect_err("recusa");
    assert!(
        erro.contains("recusou") && erro.ends_with("nada mudou") && !erro.contains("desfaça"),
        "{erro}"
    );
    let mut h = FakeHost::default();
    let (c, a) = laje_a1(&mut h);
    h.falha_create = true;
    let erro = malha::lancar(&mut h, &pedido(&pares_a1(), c, vec![a])).expect_err("falha");
    assert!(
        erro.ends_with("nada mudou") && !erro.contains("desfaça"),
        "{erro}"
    );
    for nome in [NOME_CONJUNTOS, NOME_MALHAS] {
        let (mut h, _, _) = a1();
        let c2 = poligono(
            &mut h,
            &[(10.0, 0.0), (16.0, 0.0), (16.0, 4.0), (10.0, 4.0)],
            12.5,
        );
        h.falha_update = Some(nome.to_owned());
        let erro = malha::lancar(&mut h, &pedido(&pares_a1(), c2, vec![])).expect_err("falha");
        assert!(
            erro.ends_with("nada mudou") && !erro.contains("desfaça"),
            "{nome}: {erro}"
        );
    }
    let (mut h, _, _) = a1();
    let c2 = poligono(
        &mut h,
        &[(10.0, 0.0), (16.0, 0.0), (16.0, 4.0), (10.0, 4.0)],
        12.5,
    );
    h.recusa_a_partir_de = Some(h.pedidas + 2);
    h.falha_remocao = true;
    let erro = malha::lancar(&mut h, &pedido(&pares_a1(), c2, vec![])).expect_err("barra que fica");
    assert!(erro.ends_with(malha::HINT_UNDO), "{erro}");
    let (mut h, _, _) = a1();
    let c2 = poligono(
        &mut h,
        &[(10.0, 0.0), (16.0, 0.0), (16.0, 4.0), (10.0, 4.0)],
        12.5,
    );
    h.eventos.clear();
    h.falha_update = Some(NOME_MALHAS.to_owned());
    h.falha_update_a_partir_de = Some((NOME_CONJUNTOS.to_owned(), 1));
    let erro = malha::lancar(&mut h, &pedido(&pares_a1(), c2, vec![])).expect_err("volta");
    assert!(
        erro.contains("o registro não voltou") && erro.ends_with(malha::HINT_UNDO),
        "{erro}"
    );
}

/// z7: apagar a malha sem barra no desenho, com o XRecord de conjuntos falhando, diz «nada mudou» e não suja o desenho.
/// Com a camada toda travada, também.
#[test]
fn z7_apagar_malha_sem_barra_no_desenho_ou_camada_travada_nao_suja() {
    let (mut h, _, _) = a1();
    let ids: Vec<u32> = ler_registro(&h)
        .expect("registro")
        .conjuntos
        .iter()
        .map(|c| c.id)
        .collect();
    let barras = crate::conjunto_dwg::handles_dos_conjuntos(&h, &ids);
    for barra in barras {
        h.doc.remove_entity(barra);
    }
    h.falha_update = Some(NOME_CONJUNTOS.to_owned());
    h.sujo = false;
    let erro = apagar_malhas(&mut h, &[1].into_iter().collect()).expect_err("falha");
    assert!(
        erro.ends_with("nada mudou") && !erro.contains("desfaça"),
        "{erro}"
    );
    assert!(!h.sujo);
    let (mut h, _, _) = a1();
    h.falha_remocao = true;
    h.sujo = false;
    let erro = apagar_malhas(&mut h, &[1].into_iter().collect()).expect_err("travada");
    assert!(
        erro.contains("nada mudou") && !erro.contains("desfaça"),
        "{erro}"
    );
    assert!(!h.sujo);
}

/// z9: apagar a malha sem barra no desenho, com o registro gravado e a linha que não grava: pede desfazer e suja o
/// desenho (o registro mudou).
#[test]
fn z9_apagar_com_registro_gravado_e_linha_que_falha_pede_desfazer() {
    let (mut h, _, _) = a1();
    let ids: Vec<u32> = ler_registro(&h)
        .expect("registro")
        .conjuntos
        .iter()
        .map(|c| c.id)
        .collect();
    let barras = crate::conjunto_dwg::handles_dos_conjuntos(&h, &ids);
    for barra in barras {
        h.doc.remove_entity(barra);
    }
    h.falha_update = Some(NOME_MALHAS.to_owned());
    h.sujo = false;
    let erro = apagar_malhas(&mut h, &[1].into_iter().collect()).expect_err("falha");
    assert!(erro.ends_with(malha::HINT_UNDO), "{erro}");
    assert!(h.sujo);
}

// Revisão da Parte 6E (Opus): ramos da dica de desfazer e do `set_dirty` da malha (u1 a u3).
// ---------------------------------------------------------------------------------------------------------------------

/// Na edição as barras antigas já saíram: a base que recusa as novas pede desfazer e o desenho fica sujo, mesmo sem
/// nenhuma barra criada.
#[test]
fn u1_edicao_com_as_barras_novas_recusadas_pede_desfazer_e_suja() {
    let (mut h, _, _) = a1();
    let e = edicao(&h, &pares_a1(), vec![]);
    h.recusa_entidades = true;
    h.sujo = false;
    let erro = editar(&mut h, &e).expect_err("recusa");
    assert!(
        erro.contains("recusou") && erro.ends_with(malha::HINT_UNDO),
        "{erro}"
    );
    assert_eq!(no_desenho(&h), 0);
    assert!(h.sujo, "as barras antigas saíram");
}

/// Registro ou linha que falham, com barras novas que não saem: elas ficaram, e a mensagem pede desfazer.
#[test]
fn u2_xrecord_que_falha_com_barras_novas_que_ficam_pede_desfazer() {
    for nome in [NOME_CONJUNTOS, NOME_MALHAS] {
        let (mut h, _, _) = a1();
        let c2 = poligono(
            &mut h,
            &[(10.0, 0.0), (16.0, 0.0), (16.0, 4.0), (10.0, 4.0)],
            12.5,
        );
        h.falha_update = Some(nome.to_owned());
        h.falha_remocao = true;
        let erro = malha::lancar(&mut h, &pedido(&pares_a1(), c2, vec![])).expect_err("falha");
        assert!(
            erro.contains("ficaram no desenho") && erro.ends_with(malha::HINT_UNDO),
            "{nome}: {erro}"
        );
    }
}

/// Apagar com as barras no desenho e o registro que não grava: as barras saíram, então pede desfazer e suja.
#[test]
fn u3_apagar_malha_com_barras_e_registro_que_falha_pede_desfazer_e_suja() {
    let (mut h, _, _) = a1();
    h.falha_update = Some(NOME_CONJUNTOS.to_owned());
    h.sujo = false;
    let erro = apagar_malhas(&mut h, &[1].into_iter().collect()).expect_err("falha");
    assert!(erro.ends_with(malha::HINT_UNDO), "{erro}");
    assert_eq!(no_desenho(&h), 0);
    assert!(h.sujo);
}

/// Retângulo de `l` × `c` m no plano (contorno da malha, elevação 0).
fn retangulo(l: f64, c: f64) -> Vec<(f64, f64)> {
    vec![(0.0, 0.0), (l, 0.0), (l, c), (0.0, c)]
}

/// Lança a malha do contorno `pts` com os pares: as mensagens (ou a recusa, que o teste espera em `erro_malha`).
fn lanca_malha(pts: &[(f64, f64)], pares: Pares) -> (FakeHost, Vec<String>) {
    let mut h = FakeHost::default();
    let c = poligono(&mut h, pts, 0.0);
    let l = malha::lancar(&mut h, &pedido(&pares, c, vec![])).expect("lança");
    (h, l)
}

/// Recusa do lançamento do contorno `pts` com os pares.
fn erro_malha(pts: &[(f64, f64)], pares: Pares) -> String {
    let mut h = FakeHost::default();
    let c = poligono(&mut h, pts, 0.0);
    malha::lancar(&mut h, &pedido(&pares, c, vec![])).expect_err("recusa")
}

/// Linha do traspasse calculado da malha com fck 25 e a bitola/traspasse de `texto`.
fn calculado_malha(texto: &str) -> String {
    format!("TRS_MALHA: traspasse calculado com fck 25 MPa: {texto}")
}

#[test]
fn malha_traspasse_calculado() {
    // Esp 30 (Boa): 15 × 4 dá 68 cm.
    let (_, l) = lanca_malha(&retangulo(15.0, 4.0), vec![]);
    assert!(l.contains(&calculado_malha("Ø10 68 cm")), "{l:?}");
    // Esp 40: a face de cima é Má (97) e a de baixo é Boa (68). Planta sobe (0) ou desce (1), faces contorno (0),
    // oposta (1) ou as duas (2).
    let com = |faces: usize, plano: usize| {
        vec![
            (ID_ESPESSURA, texto("40")),
            (ID_FACES, escolha(faces)),
            (ID_PLANO, escolha(plano)),
        ]
    };
    let (_, l) = lanca_malha(&retangulo(15.0, 4.0), com(2, 0));
    assert!(
        l.contains(&calculado_malha("Ø10 97 cm")),
        "duas faces: {l:?}"
    );
    let (_, l) = lanca_malha(&retangulo(15.0, 4.0), com(0, 0));
    assert!(
        l.contains(&calculado_malha("Ø10 68 cm")),
        "sobe, contorno: {l:?}"
    );
    let (_, l) = lanca_malha(&retangulo(15.0, 4.0), com(1, 0));
    assert!(
        l.contains(&calculado_malha("Ø10 97 cm")),
        "sobe, oposta: {l:?}"
    );
    let (_, l) = lanca_malha(&retangulo(15.0, 4.0), com(0, 1));
    assert!(
        l.contains(&calculado_malha("Ø10 97 cm")),
        "desce, contorno: {l:?}"
    );
    let (_, l) = lanca_malha(&retangulo(15.0, 4.0), com(1, 1));
    assert!(
        l.contains(&calculado_malha("Ø10 68 cm")),
        "desce, oposta: {l:?}"
    );
    // 20 × 4 com todas as emendas na mesma seção: 76 cm.
    let (_, l) = lanca_malha(&retangulo(20.0, 4.0), vec![(ID_EMENDAS, escolha(1))]);
    assert!(l.contains(&calculado_malha("Ø10 76 cm")), "{l:?}");
    // 20 × 1 (alternadas): 7 emendas de 76 cm por face, na mensagem final.
    let (_, l) = lanca_malha(&retangulo(20.0, 1.0), vec![]);
    assert!(l[0].contains("7 emenda(s) de 76 cm por face"), "{l:?}");
    // 15 × 15 com esp 30: 68 nas duas direções.
    let (_, l) = lanca_malha(&retangulo(15.0, 15.0), vec![]);
    assert!(l.contains(&calculado_malha("Ø10 68 cm")), "{l:?}");
}

#[test]
fn malha_digitado_e_zero() {
    // 15 × 15 com 60 só na direção 1: aviso só dela, e a direção 2 calcula 68.
    let (_, l) = lanca_malha(&retangulo(15.0, 15.0), vec![(ID_TRASPASSE1, texto("60"))]);
    let avisos: Vec<&String> = l
        .iter()
        .filter(|m| m.contains("aviso na direção"))
        .collect();
    assert_eq!(avisos.len(), 1, "{l:?}");
    assert!(
        avisos[0].starts_with("TRS_MALHA: aviso na direção 1: traspasse de 60 cm; o calculado para a barra na tensão máxima é 68 cm"),
        "{l:?}"
    );
    assert!(l.contains(&calculado_malha("Ø10 68 cm")), "{l:?}");
    // 60 nas duas: avisos nas duas, e nenhuma linha do calculado.
    let (_, l) = lanca_malha(
        &retangulo(15.0, 15.0),
        vec![(ID_TRASPASSE1, texto("60")), (ID_TRASPASSE2, texto("60"))],
    );
    assert_eq!(
        l.iter().filter(|m| m.contains("aviso na direção")).count(),
        2,
        "{l:?}"
    );
    assert!(
        !l.iter().any(|m| m.contains("traspasse calculado")),
        "{l:?}"
    );
    // 0 na direção 2: ela não emenda, e as barras longas avisam com a contagem.
    let (_, l) = lanca_malha(&retangulo(15.0, 15.0), vec![(ID_TRASPASSE2, texto("0"))]);
    assert!(
        l.iter()
            .any(|m| m
                .starts_with("202 barra(s) com mais de 12 m: com traspasse 0 elas não emendam")),
        "{l:?}"
    );
    // 20 × 1 com 76 (igual ao calculado): sem aviso.
    let (_, l) = lanca_malha(&retangulo(20.0, 1.0), vec![(ID_TRASPASSE1, texto("76"))]);
    assert_eq!(l.len(), 1, "{l:?}");
    // Ø40 com esp 50: a barra de 15 m fica inteira, com ou sem digitado; o aviso é só da direção 1.
    for valor in [None, Some("60"), Some("0")] {
        let mut pares = vec![(ID_BITOLA1, escolha(10)), (ID_ESPESSURA, texto("50"))];
        if let Some(v) = valor {
            pares.push((ID_TRASPASSE1, texto(v)));
        }
        let (h, l) = lanca_malha(&retangulo(15.0, 4.0), pares);
        let avisos: Vec<&String> = l
            .iter()
            .filter(|m| m.contains("aviso na direção"))
            .collect();
        assert_eq!(avisos.len(), 1, "{valor:?}: {l:?}");
        assert!(
            avisos[0].starts_with(
                "TRS_MALHA: aviso na direção 1: barra de Ø40 mm com mais de 12 m ficou inteira"
            ),
            "{l:?}"
        );
        assert_eq!(total_de_barras(&h), 256, "{valor:?}");
    }
}

#[test]
fn malha_calculado_que_nao_cabe() {
    // Ø32, esp 50, vazio: o calculado (310) não cabe em barras de 12 m, e nada é lançado.
    let erro = erro_malha(
        &retangulo(15.0, 4.0),
        vec![(ID_BITOLA1, escolha(9)), (ID_ESPESSURA, texto("50"))],
    );
    assert!(
        erro.contains("Ø32 mm é 310 cm e não cabe em barras de 12 m"),
        "{erro}"
    );
    // Com 60: o Ø32 sai com 60 e avisa que o calculado seria 310.
    let (_, l) = lanca_malha(
        &retangulo(15.0, 4.0),
        vec![
            (ID_BITOLA1, escolha(9)),
            (ID_ESPESSURA, texto("50")),
            (ID_TRASPASSE1, texto("60")),
        ],
    );
    assert!(
        l.contains(&"TRS_MALHA: aviso na direção 1: traspasse de 60 cm; o calculado para a barra na tensão máxima é 310 cm (NBR 6118, 9.5.2.2)".to_owned()),
        "{l:?}"
    );
    // Ø25 com esp 50: o calculado sai com 243 cm.
    let (_, l) = lanca_malha(
        &retangulo(15.0, 4.0),
        vec![(ID_BITOLA1, escolha(8)), (ID_ESPESSURA, texto("50"))],
    );
    assert!(l[0].contains("emenda(s) de 243 cm por face"), "{l:?}");
    // Digitado 1300 na direção 1 de 15 × 15: a recusa é do digitado.
    let erro = erro_malha(&retangulo(15.0, 15.0), vec![(ID_TRASPASSE1, texto("1300"))]);
    assert_eq!(
        erro,
        "TRS_MALHA: traspasse grande demais para barras de 12 m"
    );
}

/// Texto padrão de um campo `Text` da janela aberta (sem a deixar).
fn padrao_texto(janela: &dyn InteractiveCommand, id: &str) -> Option<String> {
    janela
        .modal_dialog()?
        .rows
        .iter()
        .flat_map(|linha| linha.controls.iter())
        .find_map(|controle| match controle {
            DialogControl::Text { id: i, default, .. } if i == id => Some(default.clone()),
            _ => None,
        })
}

/// Janela de `TRS_MALHA` que abre agora (o fck da última malha, o padrão do resto).
fn janela_do_lancamento(h: &mut FakeHost) -> Box<dyn InteractiveCommand> {
    malha::despachar(h);
    h.janela_aberta.take().expect("janela do lançamento")
}

/// Janela de edição da barra `handle`: o clique na barra e a janela com os valores guardados.
fn janela_da_edicao(h: &mut FakeHost, handle: Handle) -> Box<dyn InteractiveCommand> {
    despachar_editar(h);
    let mut pegar = h.janela_aberta.take().expect("clique na barra");
    let CommandStep::Dispatch(passo) = pegar.on_object_pick(handle, [0.0; 3]) else {
        panic!("o clique despacha a janela");
    };
    assert_eq!(passo, COMANDO_JANELA);
    despachar_janela(h);
    h.janela_aberta.take().expect("janela da edição")
}

/// Todas as barras da malha no desenho, por handle.
fn barras_ordenadas(h: &FakeHost) -> Vec<Handle> {
    let mut hs: Vec<Handle> = h
        .doc
        .entities()
        .filter(|e| id_do_carimbo(e).is_some())
        .map(|e| e.common().handle)
        .collect();
    hs.sort();
    hs
}

/// Tira o campo `fck` (com o valor dado) da linha guardada das malhas: é a malha de antes do fck.
fn tirar_fck_da_malha(h: &mut FakeHost, valor: &str) {
    for entrada in h.xrecords.get_mut(NOME_MALHAS).expect("malhas").iter_mut() {
        if let ocs_plugin_api::host::XRecordValue::String(linha) = &mut entrada.value {
            let chave = format!("fck=t:{valor}");
            *linha = linha
                .replace(&format!(";{chave}"), "")
                .replace(&format!("{chave};"), "")
                .replace(&chave, "");
        }
    }
}

/// Pedido com os campos guardados como a janela os guarda (os pares de texto, pelo id).
fn pedido_com_campos(pares: &[(&str, DialogValue)], contorno: Handle) -> malha::Pedido {
    let mut p = pedido(pares, contorno, vec![]);
    p.campos = pares
        .iter()
        .filter_map(|(id, valor)| match valor {
            DialogValue::Text(t) => Some(((*id).to_owned(), CampoJanela::Texto(t.clone()))),
            _ => None,
        })
        .collect();
    p
}

#[test]
fn malha_edicao_e_fck_lembrado() {
    use crate::traspasse_plano::ID_FCK;
    let pts_b: Vec<(f64, f64)> = retangulo(20.0, 4.0)
        .iter()
        .map(|(x, y)| (x + 30.0, *y))
        .collect();
    // Duas malhas: A (fck 30, traspasse 60 na direção 1) e B (fck 40), que é a de maior ordem.
    let mut h = FakeHost::default();
    let ca = poligono(&mut h, &retangulo(20.0, 4.0), 0.0);
    malha::lancar(
        &mut h,
        &pedido_com_campos(&[(ID_FCK, texto("30")), (ID_TRASPASSE1, texto("60"))], ca),
    )
    .expect("A");
    let cb = poligono(&mut h, &pts_b, 0.0);
    malha::lancar(&mut h, &pedido_com_campos(&[(ID_FCK, texto("40"))], cb)).expect("B");
    let barras = barras_ordenadas(&h);
    let barra_a = barras[0];
    // A janela nova abre com o fck da malha de maior ordem (40), e nada mais é lembrado.
    let janela = janela_do_lancamento(&mut h);
    assert_eq!(padrao_texto(janela.as_ref(), ID_FCK).as_deref(), Some("40"));
    assert_eq!(
        padrao_texto(janela.as_ref(), ID_TRASPASSE1).as_deref(),
        Some("")
    );
    // A edição de A mostra o que ela guardou: (30; 60; «»).
    let janela = janela_da_edicao(&mut h, barra_a);
    assert_eq!(padrao_texto(janela.as_ref(), ID_FCK).as_deref(), Some("30"));
    assert_eq!(
        padrao_texto(janela.as_ref(), ID_TRASPASSE1).as_deref(),
        Some("60")
    );
    assert_eq!(
        padrao_texto(janela.as_ref(), ID_TRASPASSE2).as_deref(),
        Some("")
    );
    // Editar A com fck 50 não muda o fck que a janela nova lembra (B, a de maior ordem).
    let e = edicao(&h, &vec![(ID_FCK, texto("50"))], vec![]);
    editar(&mut h, &e).expect("edita A");
    let janela = janela_do_lancamento(&mut h);
    assert_eq!(padrao_texto(janela.as_ref(), ID_FCK).as_deref(), Some("40"));
    // Malhas de antes do fck: sem a chave, o fck abre com 25 e o traspasse vazio vira 0 na edição.
    let mut h = FakeHost::default();
    let cc = poligono(&mut h, &retangulo(20.0, 4.0), 0.0);
    let vazio_dos_dois = [(ID_TRASPASSE1, texto("")), (ID_TRASPASSE2, texto(""))];
    let mut pares_c = vec![(ID_FCK, texto("30"))];
    pares_c.extend(vazio_dos_dois.clone());
    malha::lancar(&mut h, &pedido_com_campos(&pares_c, cc)).expect("C");
    tirar_fck_da_malha(&mut h, "30");
    let janela = janela_do_lancamento(&mut h);
    assert_eq!(padrao_texto(janela.as_ref(), ID_FCK).as_deref(), Some("25"));
    let barra_c = barras_ordenadas(&h)[0];
    let janela = janela_da_edicao(&mut h, barra_c);
    assert_eq!(padrao_texto(janela.as_ref(), ID_FCK).as_deref(), Some("25"));
    assert_eq!(
        padrao_texto(janela.as_ref(), ID_TRASPASSE1).as_deref(),
        Some("0")
    );
    assert_eq!(
        padrao_texto(janela.as_ref(), ID_TRASPASSE2).as_deref(),
        Some("0")
    );
    // A antiga com traspasse 1 de 60: a edição mostra (25; 60; 0).
    let mut h = FakeHost::default();
    let cd = poligono(&mut h, &retangulo(20.0, 4.0), 0.0);
    let mut pares_d = vec![(ID_FCK, texto("30")), (ID_TRASPASSE1, texto("60"))];
    pares_d.push((ID_TRASPASSE2, texto("")));
    malha::lancar(&mut h, &pedido_com_campos(&pares_d, cd)).expect("D");
    tirar_fck_da_malha(&mut h, "30");
    let barra_d = barras_ordenadas(&h)[0];
    let janela = janela_da_edicao(&mut h, barra_d);
    assert_eq!(padrao_texto(janela.as_ref(), ID_FCK).as_deref(), Some("25"));
    assert_eq!(
        padrao_texto(janela.as_ref(), ID_TRASPASSE1).as_deref(),
        Some("60")
    );
    assert_eq!(
        padrao_texto(janela.as_ref(), ID_TRASPASSE2).as_deref(),
        Some("0")
    );
    // Desenho vazio: a janela abre com 25.
    let mut vazio = FakeHost::default();
    let janela = janela_do_lancamento(&mut vazio);
    assert_eq!(padrao_texto(janela.as_ref(), ID_FCK).as_deref(), Some("25"));
}

#[test]
fn malha_traspasse_vertical_15_por_14() {
    // Vista vertical: o retângulo de 15 m ao longo de A→B e 14 m na perpendicular, com R na origem e A (100; 200).
    let (a, d, n) = ([100.0, 200.0], [0.6, 0.8], [-0.8, 0.6]);
    let pts: Vec<(f64, f64)> = [(0.0, 0.0), (15.0, 0.0), (15.0, 14.0), (0.0, 14.0)]
        .iter()
        .map(|(s, t)| (a[0] + s * d[0] + t * n[0], a[1] + s * d[1] + t * n[1]))
        .collect();
    let mut h = FakeHost::default();
    let c = poligono(&mut h, &pts, 0.0);
    let mut ped = pedido(
        &[(ID_PLANO, escolha(2)), (ID_COTA_REF, texto("50"))],
        c,
        vec![],
    );
    ped.referencia = Some([[0.0; 3], [a[0], a[1], 0.0], [a[0] + d[0], a[1] + d[1], 0.0]]);
    let l = malha::lancar(&mut h, &ped).expect("vertical 15 × 14");
    assert!(l.contains(&calculado_malha("Ø10 68 a 97 cm")), "{l:?}");
}

#[test]
fn malha_direcao_2_tem_a_aderencia_da_face() {
    // 15 × 15 com esp 40 nas duas faces (planta sobe): a face de cima é má, e as duas direções calculam 97, não 68.
    let (_, l) = lanca_malha(
        &retangulo(15.0, 15.0),
        vec![
            (ID_ESPESSURA, texto("40")),
            (ID_FACES, escolha(2)),
            (ID_PLANO, escolha(0)),
        ],
    );
    assert!(l.contains(&calculado_malha("Ø10 97 cm")), "{l:?}");
}

#[test]
fn malha_40_mm_com_zero_nao_avisa_barra_longa() {
    // Ø40 não emenda: com traspasse 0 a barra de 15 m fica inteira, e a linha de barra longa não aparece.
    let (_, l) = lanca_malha(
        &retangulo(15.0, 4.0),
        vec![
            (ID_BITOLA1, escolha(10)),
            (ID_ESPESSURA, texto("50")),
            (ID_TRASPASSE1, texto("0")),
        ],
    );
    assert!(
        !l.iter()
            .any(|m| m.contains("com traspasse 0 elas não emendam")),
        "{l:?}"
    );
}

#[test]
fn malha_linhas_inteiras_do_lancamento_e_da_edicao() {
    use crate::traspasse_plano::ID_FCK;
    // 20 × 4 m, Ø12,5 c/15 na direção 1, fck 30, esp 30: as mesmas medidas da A34 (e).
    let mut h = FakeHost::default();
    let c = poligono(&mut h, &retangulo(20.0, 4.0), 0.0);
    let pares = [(ID_FCK, texto("30")), (ID_BITOLA1, escolha(4))];
    let l = malha::lancar(&mut h, &pedido(&pares, c, vec![])).expect("lança");
    assert!(l[0].contains("27 emenda(s) de 76 cm por face"), "{l:?}");
    assert_eq!(
        l[1..],
        ["TRS_MALHA: traspasse calculado com fck 30 MPa: Ø12,5 76 cm"]
    );
    let mut pares = pares.to_vec();
    pares.push((ID_TRASPASSE1, texto("60")));
    let e = edicao(&h, &pares, vec![]);
    let l = editar(&mut h, &e).expect("edita");
    assert!(l[0].contains("27 emenda(s) de 60 cm por face"), "{l:?}");
    assert_eq!(
        l[1..],
        [
            "TRS_MALHAEDITAR: aviso na direção 1: traspasse de 60 cm; o calculado para a barra na tensão máxima é 76 cm (NBR 6118, 9.5.2.2)"
        ]
    );
}

#[test]
fn malha_vertical_diz_o_traspasse_de_cada_direcao() {
    // Vista vertical com o retângulo de 15 (horizontal) × 14 m (altura): direção 1 deitada, má; direção 2 em pé, boa.
    let mut h = FakeHost::default();
    let c = poligono(&mut h, &retangulo(15.0, 14.0), 0.0);
    let mut ped = pedido(
        &[(ID_PLANO, escolha(2)), (ID_COTA_REF, texto("50"))],
        c,
        vec![],
    );
    ped.referencia = Some([[0.0; 3], [100.0, 200.0, 0.0], [100.6, 200.8, 0.0]]);
    let l = malha::lancar(&mut h, &ped).expect("vertical");
    let (d1, d2) = l[0].split_once("direção 2:").expect("duas direções");
    assert!(
        d1.contains(" de 97 cm por face") && d2.contains(" de 68 cm por face"),
        "{l:?}"
    );
}

#[test]
fn malha_limite_ordem_e_bitola_dos_avisos() {
    // Cobrimento 5: 35 cm é boa, 36 é má.
    for (e, texto_cm) in [("35", "Ø10 68 cm"), ("36", "Ø10 97 cm")] {
        let (_, l) = lanca_malha(&retangulo(15.0, 4.0), vec![(ID_ESPESSURA, texto(e))]);
        assert!(l.contains(&calculado_malha(texto_cm)), "{e}: {l:?}");
    }
    // Ø40 na direção 1 e Ø10 com 0 na 2: a linha da barra longa conta só a direção 2 e vem antes do aviso da 1.
    let (_, l) = lanca_malha(
        &retangulo(15.0, 15.0),
        vec![
            (ID_BITOLA1, escolha(10)),
            (ID_ESPESSURA, texto("50")),
            (ID_TRASPASSE2, texto("0")),
        ],
    );
    assert_eq!(l.len(), 3, "{l:?}");
    assert!(
        l[1].contains("barra(s) com mais de 12 m: com traspasse 0"),
        "{l:?}"
    );
    assert!(
        l[2].starts_with("TRS_MALHA: aviso na direção 1: barra de Ø40 mm"),
        "{l:?}"
    );
}

#[test]
fn recusa_na_edicao_da_malha_leva_o_comando_dela() {
    let mut h = FakeHost::default();
    let c = poligono(&mut h, &retangulo(15.0, 4.0), 0.0);
    malha::lancar(&mut h, &pedido(&[], c, vec![])).expect("lança");
    let e = edicao(
        &h,
        &vec![(ID_BITOLA1, escolha(9)), (ID_ESPESSURA, texto("50"))],
        vec![],
    );
    let erro = editar(&mut h, &e).expect_err("não cabe");
    assert!(
        erro.starts_with("TRS_MALHAEDITAR: o traspasse calculado da barra de Ø32 mm é 310 cm"),
        "{erro}"
    );
}

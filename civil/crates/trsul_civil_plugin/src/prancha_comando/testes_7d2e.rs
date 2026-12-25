//! Testes de fluxo da 7D2e: pela porta da frente (comandos e janelas), com o `FakeHost`. Cobrem os mutantes que os
//! testes de unidade deixavam vivos (reuso do corte órfão, REFAZER depois de rearmar, armação ilegível, aviso de peça
//! do Revit que mudou no REFAZER, Automático com texto movido, opções de escala = `prever_corte`, renumeração do IFC).

use std::collections::HashMap;
use std::time::Instant;

use aco_lista::concreto::{PecaConcreto, SolidoConcreto};
use civil_bim::{ElementoBim, MaterialConcreto};
use ocs_plugin_api::dialog::{DialogControl, DialogResponse, DialogValue};
use ocs_plugin_api::host::{
    CommandStep, EntityType, Handle, HostApi, InteractiveCommand, XDataValue, XRecordValue,
};

use super::*;
use crate::armadura_concreto::gravar_concreto_dwg;
use crate::armadura_corte_comando::{insercao_e_movidas, ler_cortes, prever_corte};
use crate::bim::criar_elemento;
use crate::canal_escrita::APP_XDATA;
use crate::concreto_3d::{self, Parte};
use crate::prancha_desenho::testes::{mover_corte, mover_entidade};
use crate::teste_host::FakeHost;

fn trava() -> std::sync::MutexGuard<'static, ()> {
    crate::armar::testes::trava()
}

fn opc(i: usize) -> DialogValue {
    DialogValue::Choice {
        index: i,
        text: String::new(),
    }
}

/// Pilar BIM de 0,30 × 0,40 m com a base dada e a altura dada.
fn pilar_alt(id: &str, base: [f64; 3], altura: f64) -> ElementoBim {
    ElementoBim::PilarRetangular {
        id: id.to_owned(),
        pavimento: "Térreo".to_owned(),
        base,
        largura: 0.30,
        profundidade: 0.40,
        altura,
        rotacao_rad: 0.0,
        material: MaterialConcreto::padrao(),
    }
}

fn pilar(id: &str, base: [f64; 3]) -> ElementoBim {
    pilar_alt(id, base, 3.00)
}

/// Respostas padrão de uma janela (como a de quem aperta OK sem mexer).
fn padrao(janela: &dyn InteractiveCommand) -> HashMap<String, DialogValue> {
    let mut mapa = HashMap::new();
    let Some(def) = janela.modal_dialog() else {
        return mapa;
    };
    for linha in &def.rows {
        for controle in &linha.controls {
            match controle {
                DialogControl::Choice {
                    id,
                    options,
                    default_index,
                    ..
                } => {
                    mapa.insert(
                        id.clone(),
                        DialogValue::Choice {
                            index: *default_index,
                            text: options.get(*default_index).cloned().unwrap_or_default(),
                        },
                    );
                }
                DialogControl::Text { id, default, .. } => {
                    mapa.insert(id.clone(), DialogValue::Text(default.clone()));
                }
                DialogControl::Checkbox { id, default, .. } => {
                    mapa.insert(id.clone(), DialogValue::Bool(*default));
                }
                DialogControl::ListBox {
                    id,
                    options,
                    default_selected,
                    ..
                } => {
                    mapa.insert(
                        id.clone(),
                        DialogValue::MultiChoice {
                            indices: default_selected.clone(),
                            texts: default_selected
                                .iter()
                                .filter_map(|i| options.get(*i).cloned())
                                .collect(),
                        },
                    );
                }
                _ => {}
            }
        }
    }
    mapa
}

/// Responde a janela aberta com os padrões e os pares dados e roda o passo que ela pedir.
fn confirma(h: &mut FakeHost, pares: &[(&str, DialogValue)]) {
    let mut j = h
        .janela_aberta
        .take()
        .unwrap_or_else(|| panic!("sem janela: {:?}", h.erros));
    let mut mapa = padrao(j.as_ref());
    for (k, v) in pares {
        mapa.insert((*k).to_owned(), v.clone());
    }
    if let CommandStep::Dispatch(p) = j.on_dialog_response(DialogResponse::Submitted(mapa)) {
        assert!(crate::comandos::despachar(h, &p), "{p}");
    }
}

/// TRS_ARMAR no alvo, com os padrões (ou os pares).
fn arma(h: &mut FakeHost, alvo: Handle, pares: &[(&str, DialogValue)]) {
    crate::armar::guardar_alvo(Instant::now(), alvo);
    crate::armar::despachar_janela(h);
    confirma(h, pares);
}

fn cria_armada(h: &mut FakeHost, e: ElementoBim) -> Handle {
    let alvo = criar_elemento(h, e).expect("peça");
    arma(h, alvo, &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    alvo
}

/// TRS_ARMADURAPRANCHA com clique em `alvo`: abre a janela da peça.
fn clica(h: &mut FakeHost, alvo: Handle) {
    h.selecao.clear();
    despachar(h);
    let mut p = h.janela_aberta.take().expect("clique");
    let CommandStep::Dispatch(c) = p.on_object_pick(alvo, [0.0; 3]) else {
        panic!("clique não despachou")
    };
    assert!(crate::comandos::despachar(h, &c));
}

/// Clique na peça e a janela da peça com os padrões (ou os pares): cria a prancha.
fn prancha_de(h: &mut FakeHost, alvo: Handle, pares: &[(&str, DialogValue)]) {
    clica(h, alvo);
    confirma(h, pares);
}

/// REFAZER de todas as pranchas (com ou sem os cortes).
fn refaz_todas(h: &mut FakeHost, cortes: bool) {
    despachar_refazer(h);
    confirma(h, &[(ID_REFAZER_CORTES, DialogValue::Bool(cortes))]);
}

/// REFAZER de uma prancha pela janela de edição.
fn edita(h: &mut FakeHost, nome: &str, pares: &[(&str, DialogValue)]) {
    despachar_refazer(h);
    let i = ler_registro(h)
        .expect("registro")
        .pranchas
        .iter()
        .position(|p| p.nome == nome)
        .expect("prancha");
    confirma(h, &[(ID_PRANCHA, opc(i))]);
    confirma(h, pares);
}

fn limpa(h: &mut FakeHost) {
    h.infos.clear();
    h.erros.clear();
}

/// Todo o texto que a pessoa viu: mensagens e a janela aberta.
fn visto(h: &FakeHost) -> String {
    let janela = h
        .janela_aberta
        .as_ref()
        .and_then(|j| j.modal_dialog())
        .map(|d| format!("{d:?}"))
        .unwrap_or_default();
    format!("{:?} {:?} {janela}", h.infos, h.erros)
}

fn prisma(o: [f64; 3], m: [f64; 3]) -> SolidoConcreto {
    let [x0, y0, z0] = o;
    let [x1, y1, z1] = [o[0] + m[0], o[1] + m[1], o[2] + m[2]];
    let f = [
        [[x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0]],
        [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
        [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
        [[x0, y1, z0], [x1, y1, z0], [x1, y1, z1], [x0, y1, z1]],
        [[x0, y0, z0], [x0, y1, z0], [x0, y1, z1], [x0, y0, z1]],
        [[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]],
    ];
    f.iter().map(|q| vec![q.to_vec()]).collect()
}

fn peca_ifc(id: &str, nome: &str, solidos: Vec<SolidoConcreto>) -> PecaConcreto {
    PecaConcreto {
        id: id.into(),
        tipo: "pilar".into(),
        nome: nome.into(),
        solidos,
        aberturas: Vec::new(),
    }
}

fn grava_ifc(h: &mut FakeHost, pecas: &[PecaConcreto]) {
    gravar_concreto_dwg(h, pecas).expect("concreto");
    concreto_3d::despachar(h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
}

fn aresta(h: &FakeHost, id: &str, k: usize) -> Handle {
    h.doc
        .entities()
        .map(|e| e.common().handle)
        .find(|hd| {
            concreto_3d::carimbo_do_concreto(h, *hd)
                .is_some_and(|c| c.peca == id && c.parte == Parte::Solido(k))
        })
        .expect("aresta")
}

/// Texto de chamada do corte `corte` (o que a pessoa move).
fn texto_de_chamada(h: &FakeHost, corte: &str) -> Handle {
    h.doc
        .entities()
        .filter(|e| matches!(e, EntityType::Text(_)))
        .find(|e| {
            h.read_record(e.common().handle, APP_XDATA).is_some_and(|r| {
                matches!(r.values.first(), Some(XDataValue::String(c)) if c == crate::armadura_corte::CLASSE_CORTE_TEXTO)
                    && matches!(r.values.get(2), Some(XDataValue::String(n)) if n == corte)
            })
        })
        .expect("texto de chamada")
        .common()
        .handle
}

/// Troca a linha da armação de `peca` (texto com `trecho`) por uma que não se lê (tipo desconhecido).
fn torna_ilegivel(h: &mut FakeHost, trecho: &str) {
    let xr = h
        .xrecords
        .get_mut(crate::armar_dwg::NOME_PECAS)
        .expect("peças armadas");
    for e in xr.iter_mut() {
        if let XRecordValue::String(s) = &mut e.value
            && s.contains(trecho)
        {
            *s = s.replace("|pilar|", "|torre|");
        }
    }
}

/// Cota de cima do corte `nome` gravado, se ele é vertical.
fn cota_max_de(h: &FakeHost, nome: &str) -> Option<f64> {
    ler_cortes(h)
        .expect("cortes")
        .iter()
        .find(|c| c.nome == nome)
        .and_then(|c| c.cota_max)
}

fn insercao_de(h: &FakeHost, nome: &str) -> [f64; 2] {
    ler_cortes(h)
        .expect("cortes")
        .iter()
        .find(|c| c.nome == nome)
        .map(|c| c.insercao)
        .expect("corte gravado")
}

fn perto(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// R-F (7D2e): o corte órfão (prancha apagada) que a prancha nova reusa mantém a inserção que a pessoa deu.
#[test]
fn r_f_corte_orfao_reusado_mantem_a_insercao_movida() {
    let _t = trava();
    let mut h = FakeHost::default();
    let p1 = cria_armada(&mut h, pilar("P1", [10.0, 20.0, 0.0]));
    prancha_de(&mut h, p1, &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let inicial = insercao_de(&h, "P1 elevação");
    mover_corte(&mut h, "P1 elevação", 2.0, 0.0);
    refaz_todas(&mut h, true);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let movida = insercao_de(&h, "P1 elevação");
    assert!(
        perto(movida[0], inicial[0] + 2.0) && perto(movida[1], inicial[1]),
        "o refazer grava o deslocamento: {inicial:?} -> {movida:?}"
    );
    crate::prancha_desenho::apagar_prancha(&mut h, COMANDO_APAGAR, "P1");
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    limpa(&mut h);
    prancha_de(&mut h, p1, &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let reusada = insercao_de(&h, "P1 elevação");
    assert!(
        perto(reusada[0], movida[0]) && perto(reusada[1], movida[1]),
        "o órfão reusado mantém a posição: {movida:?} -> {reusada:?}"
    );
}

/// R-Q (7D2e): rearmar com outra altura e refazer grava o plano novo do corte (a cota de cima sobe com o pilar).
#[test]
fn r_q_refazer_depois_de_rearmar_com_altura_nova_grava_o_plano_novo() {
    let _t = trava();
    let mut h = FakeHost::default();
    let p1 = cria_armada(&mut h, pilar("P1", [10.0, 20.0, 0.0]));
    prancha_de(&mut h, p1, &[]);
    let antes = cota_max_de(&h, "P1 elevação").expect("cota de cima");
    cria_armada(&mut h, pilar_alt("P1", [10.0, 20.0, 0.0], 3.50));
    limpa(&mut h);
    refaz_todas(&mut h, true);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let depois = cota_max_de(&h, "P1 elevação").expect("cota de cima nova");
    assert!(
        depois > antes + 0.4,
        "o plano gravado é o novo: cota de cima {antes:.6} -> {depois:.6}"
    );
}

/// I9 (7D2e): armação ilegível para o REFAZER da prancha e o de «Todas» antes de mudar qualquer coisa.
#[test]
fn i9_refazer_com_armacao_ilegivel_para_sem_mudar_nada() {
    let _t = trava();
    let mut h = FakeHost::default();
    let p1 = cria_armada(&mut h, pilar("P1", [10.0, 20.0, 0.0]));
    let p2 = cria_armada(&mut h, pilar("P2", [50.0, 20.0, 0.0]));
    prancha_de(&mut h, p1, &[]);
    prancha_de(&mut h, p2, &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let entidades = h.doc.entities().count();
    let pranchas = format!("{:?}", ler_registro(&h).expect("registro"));
    torna_ilegivel(&mut h, "B:P1");
    limpa(&mut h);
    edita(
        &mut h,
        "P1",
        &[(ID_REFAZER_CORTES, DialogValue::Bool(true))],
    );
    assert!(
        h.erros.iter().any(|e| e.contains("não se lê")),
        "o REFAZER da P1 para com a mensagem: {:?}",
        h.erros
    );
    assert_eq!(h.doc.entities().count(), entidades, "nada muda no desenho");
    assert_eq!(
        format!("{:?}", ler_registro(&h).expect("registro")),
        pranchas
    );
    limpa(&mut h);
    refaz_todas(&mut h, true);
    assert!(
        h.erros.iter().any(|e| e.contains("não se lê")),
        "«Todas» para com a mensagem: {:?}",
        h.erros
    );
    assert_eq!(
        h.doc.entities().count(),
        entidades,
        "«Todas» não muda o desenho"
    );
    assert_eq!(
        format!("{:?}", ler_registro(&h).expect("registro")),
        pranchas
    );
}

/// I9 (7D2e): apagar a prancha com a armação ilegível funciona e avisa que não deu para conferir.
#[test]
fn i9_apagar_com_armacao_ilegivel_avisa_e_apaga() {
    let _t = trava();
    let mut h = FakeHost::default();
    let p1 = cria_armada(&mut h, pilar("P1", [10.0, 20.0, 0.0]));
    prancha_de(&mut h, p1, &[]);
    torna_ilegivel(&mut h, "B:P1");
    limpa(&mut h);
    crate::prancha_desenho::apagar_prancha(&mut h, COMANDO_APAGAR, "P1");
    assert!(
        h.infos.iter().any(|m| m.contains("não deu para conferir")),
        "{:?} {:?}",
        h.infos,
        h.erros
    );
    assert!(
        ler_registro(&h).expect("registro").pranchas.is_empty(),
        "a prancha some"
    );
}

/// I3 (7D2e): a peça do Revit que mudou desde a armação avisa também no REFAZER.
#[test]
fn i3_refazer_avisa_que_a_peca_do_revit_mudou() {
    let _t = trava();
    let mut h = FakeHost::default();
    let com = |largura: f64| {
        [peca_ifc(
            "#1",
            "Pilar A",
            vec![prisma([0.0, 0.0, 0.0], [largura, 0.3, 3.0])],
        )]
    };
    grava_ifc(&mut h, &com(0.3));
    let a = aresta(&h, "#1", 0);
    arma(&mut h, a, &[]);
    let a = aresta(&h, "#1", 0);
    prancha_de(&mut h, a, &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    grava_ifc(&mut h, &com(0.4));
    limpa(&mut h);
    refaz_todas(&mut h, true);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        visto(&h).contains("mudou desde a armação (prancha P1); rode TRS_ARMAR nela"),
        "o REFAZER avisa: {}",
        visto(&h)
    );
}

/// I7 (7D2e): texto movido com Automático sai em uma folha só. Com 4 m, os dois cortes cabem em UMA A3: a
/// etiqueta em pé do detalhe ao lado deixa a legenda da seção ao lado dela, e o bloco perde 3,78 mm. Com 9 m,
/// a seção é larga demais para A3 e sai em A2 ou A1. Nunca em duas A3.
#[test]
fn i7_automatico_com_texto_movido_sai_em_uma_folha_so() {
    let _t = trava();
    let esperados: [(f64, &[&str]); 2] = [
        (4.0, &["1 folha(s) A3, 2 corte(s)"]),
        (9.0, &["1 folha(s) A2", "1 folha(s) A1"]),
    ];
    for (dx, esperado) in esperados {
        let mut h = FakeHost::default();
        let p1 = cria_armada(&mut h, pilar("P1", [10.0, 20.0, 0.0]));
        prancha_de(&mut h, p1, &[]);
        let texto = texto_de_chamada(&h, "P1 seção");
        mover_entidade(&mut h, texto, dx, 0.0);
        limpa(&mut h);
        edita(
            &mut h,
            "P1",
            &[
                (ID_FORMATO, opc(0)),
                (ID_REFAZER_CORTES, DialogValue::Bool(true)),
            ],
        );
        assert!(h.erros.is_empty(), "texto movido {dx} m: {:?}", h.erros);
        let msg = format!("{:?}", h.infos);
        assert!(
            esperado.iter().any(|e| msg.contains(e)),
            "texto movido {dx} m: {msg}"
        );
    }
}

/// I7 (7D2e): as opções de escala de um corte (`opcoes_do_corte_movidas`) medem a mesma caixa que `prever_corte`,
/// com o texto movido e com o corte movido inteiro.
#[test]
fn i7_opcoes_do_corte_medem_o_que_o_refazer_desenha() {
    let _t = trava();
    for corte_inteiro in [false, true] {
        let mut h = FakeHost::default();
        let p1 = cria_armada(&mut h, pilar("P1", [10.0, 20.0, 0.0]));
        prancha_de(&mut h, p1, &[]);
        if corte_inteiro {
            mover_corte(&mut h, "P1 elevação", 4.0, 0.0);
        } else {
            let texto = texto_de_chamada(&h, "P1 elevação");
            mover_entidade(&mut h, texto, 4.0, 0.0);
        }
        let corte = ler_cortes(&h)
            .expect("cortes")
            .into_iter()
            .find(|c| c.nome == "P1 elevação")
            .expect("corte");
        let lista = crate::conjunto_dwg::ler_lista_completa(&h, "").expect("lista");
        let (pecas, _) = crate::armadura_concreto::pecas_do_desenho(&h).expect("peças");
        let (atual, movidas, _) = insercao_e_movidas(&h, &corte).expect("inserção");
        let escala = corte.escala;
        let opcoes = crate::prancha_peca::opcoes_do_corte_movidas(
            &atual,
            &[escala],
            &lista,
            &pecas,
            &movidas,
        )
        .expect("opções");
        let previsto = prever_corte(&h, &corte, &lista, &pecas).expect("previsto");
        let (caixa_previsto, _, _) =
            crate::prancha_desenho::medir(previsto.entidades.iter().map(|e| (e, false)));
        let caixa_previsto = caixa_previsto.expect("caixa do previsto");
        let caixa_opcao = opcoes.opcoes.first().expect("uma opção").caixa_desenho;
        for (a, b) in caixa_opcao.iter().zip(caixa_previsto.iter()) {
            assert!(
                (a - b).abs() < 1e-6,
                "corte movido inteiro = {corte_inteiro}: opção {caixa_opcao:?} e prever {caixa_previsto:?}"
            );
        }
    }
}

/// 7D2e (item 4): peça do Revit «Tipo:123456» armada e pranchada; o IFC volta com outros `#id` (mesmo nome, mesmo
/// sólido); TRS_ARMAR de novo na peça e REFAZER: a prancha segue a peça e o registro guarda a origem nova.
#[test]
fn renumeracao_do_ifc_pelo_fluxo_inteiro_casa_e_regrava_a_origem() {
    let _t = trava();
    let mut h = FakeHost::default();
    let com_id = |id: &str| {
        [peca_ifc(
            id,
            "Tipo:123456",
            vec![prisma([0.0, 0.0, 0.0], [0.3, 0.3, 3.0])],
        )]
    };
    grava_ifc(&mut h, &com_id("#10"));
    let a = aresta(&h, "#10", 0);
    arma(&mut h, a, &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let a = aresta(&h, "#10", 0);
    prancha_de(&mut h, a, &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let antes = ler_registro(&h).expect("registro").pranchas[0].peca.clone();
    // O IFC é reimportado: o mesmo elemento com outro #id.
    grava_ifc(&mut h, &com_id("#77"));
    let a = aresta(&h, "#77", 0);
    arma(&mut h, a, &[]);
    limpa(&mut h);
    refaz_todas(&mut h, true);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let depois = ler_registro(&h).expect("registro").pranchas[0].peca.clone();
    assert!(
        antes.is_some()
            && depois
                .as_ref()
                .is_some_and(|p| p.origem.texto().starts_with("#77")),
        "a prancha segue a peça renumerada: {antes:?} -> {depois:?}; {}",
        visto(&h)
    );
}

/// R-I (7D2e): o desenho recusa uma prancha de peça cujo corte `<prancha> <papel>` já está em OUTRA prancha, mesmo
/// que a janela não tenha visto (o registro do pedido é o que vale no desenho).
#[test]
fn r_i_desenho_recusa_corte_que_ja_esta_em_outra_prancha() {
    let _t = trava();
    let mut h = FakeHost::default();
    let p1 = cria_armada(&mut h, pilar("P1", [10.0, 20.0, 0.0]));
    let peca = crate::prancha_peca::peca_do_clique(&h, p1).expect("peça");
    let prancha_gravada =
        |nome: &str, cortes: Vec<String>| crate::prancha_registro::PranchaGravada {
            nome: nome.into(),
            formato: aco_lista::folha::FormatoFolha::A1,
            cortes,
            avulsas: false,
            titulo: String::new(),
            desenho: String::new(),
            data: String::new(),
            observacoes: String::new(),
            revisoes: Vec::new(),
            peca: None,
        };
    let registro = crate::prancha_registro::RegistroPranchas {
        pranchas: vec![
            prancha_gravada("P1", Vec::new()),
            prancha_gravada("P9", vec!["P1 elevação".to_owned()]),
        ],
        ..crate::prancha_registro::RegistroPranchas::default()
    };
    let pedido = crate::prancha_desenho::PedidoDesenho {
        registro,
        alvos: vec!["P1".to_owned()],
        refazer_cortes: false,
        pdf: false,
        automatico: Vec::new(),
        nova: Some(crate::prancha_desenho::NovaPeca {
            prancha: "P1".to_owned(),
            peca,
            escala: None,
        }),
    };
    crate::prancha_desenho::executar_pedido(&mut h, COMANDO_EXECUTAR, &pedido);
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("o corte P1 elevação já está na prancha P9")),
        "o desenho recusa o corte homônimo: {:?} {:?}",
        h.erros,
        h.infos
    );
    assert!(
        h.doc
            .entities()
            .all(|e| !matches!(e, EntityType::Viewport(_))),
        "nada foi desenhado"
    );
}

/// Laje de 0,20 m de espessura, `lx` × `ly` m, com a base em `x` (medição da pré-seleção).
fn laje_para_medida(id: &str, x: f64, lx: f64, ly: f64) -> ElementoBim {
    ElementoBim::LajeMacica {
        id: id.to_owned(),
        pavimento: "Térreo".to_owned(),
        contorno_xy: vec![[x, 0.0], [x + lx, 0.0], [x + lx, ly], [x, ly]],
        cota_topo: 3.0,
        espessura: 0.20,
        material: MaterialConcreto::padrao(),
    }
}

/// Medida (7D2e, item 3): pré-seleção com cerca de 9 000 barras no `FakeHost`. Ignorado no ci: rodar com
/// `--ignored` e anotar o tempo. Acima de 2 s em depuração é defeito.
#[test]
#[ignore = "medida de custo: rodar com --ignored"]
fn medida_pre_selecao_com_9000_barras() {
    let _t = trava();
    let mut h = FakeHost::default();
    let mut k = 0usize;
    let barras_de = |h: &FakeHost| -> u32 {
        crate::conjunto_dwg::ler_registro(h)
            .expect("registro")
            .conjuntos
            .iter()
            .map(|c| c.distribuicao.n)
            .sum()
    };
    let mut primeira = None;
    while barras_de(&h) < 9000 {
        let alvo = cria_armada(
            &mut h,
            laje_para_medida(&format!("L{k}"), 20.0 * k as f64, 12.0, 9.0),
        );
        primeira.get_or_insert(alvo);
        k += 1;
    }
    let reg = crate::conjunto_dwg::ler_registro(&h).expect("registro");
    let ids: Vec<u32> = reg.conjuntos.iter().map(|c| c.id).collect();
    let barras = crate::conjunto_dwg::handles_dos_conjuntos(&h, &ids);
    h.selecao = barras.clone();
    let t = Instant::now();
    let achada = crate::prancha_peca::peca_da_selecao(&h);
    let tempo = t.elapsed();
    assert!(
        tempo.as_secs_f64() < 2.0,
        "{} barras em {} lajes: pré-seleção em {tempo:?} (achada: {})",
        barras.len(),
        k,
        achada.is_some()
    );
}

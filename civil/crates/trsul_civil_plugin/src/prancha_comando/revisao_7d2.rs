//! Testes vermelhos da revisão Opus da 7D2: um por achado do relatório, pela porta da frente (comandos e janelas).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

use aco_lista::concreto::{PecaConcreto, SolidoConcreto};
use civil_bim::{ElementoBim, MaterialConcreto};
use ocs_plugin_api::dialog::{DialogControl, DialogResponse, DialogValue};
use ocs_plugin_api::host::document::entities::{Insert, Line};
use ocs_plugin_api::host::document::objects::ObjectType;
use ocs_plugin_api::host::document::types::Vector3;
use ocs_plugin_api::host::{
    CommandStep, EntityType, Handle, HostApi, InteractiveCommand, XDataValue,
};

use super::*;
use crate::armadura_concreto::gravar_concreto_dwg;
use crate::bim::criar_elemento;
use crate::canal_escrita::APP_XDATA;
use crate::concreto_3d::{self, Parte};
use crate::conjunto_dwg;
use crate::teste_host::FakeHost;

fn trava() -> std::sync::MutexGuard<'static, ()> {
    crate::armar::testes::trava()
}

fn txt(t: &str) -> DialogValue {
    DialogValue::Text(t.to_owned())
}

fn opc(i: usize) -> DialogValue {
    DialogValue::Choice {
        index: i,
        text: String::new(),
    }
}

fn pilar(id: &str, base: [f64; 3]) -> ElementoBim {
    ElementoBim::PilarRetangular {
        id: id.to_owned(),
        pavimento: "Térreo".to_owned(),
        base,
        largura: 0.30,
        profundidade: 0.40,
        altura: 3.00,
        rotacao_rad: 0.0,
        material: MaterialConcreto::padrao(),
    }
}

/// Respostas padrão de uma janela.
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

fn arma(h: &mut FakeHost, alvo: Handle, pares: &[(&str, DialogValue)]) {
    crate::armar::guardar_alvo(Instant::now(), alvo);
    crate::armar::despachar_janela(h);
    confirma(h, pares);
}

fn cria_armada(h: &mut FakeHost, e: ElementoBim, pares: &[(&str, DialogValue)]) -> Handle {
    let alvo = criar_elemento(h, e).expect("peça");
    arma(h, alvo, pares);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    alvo
}

/// `TRS_ARMADURAPRANCHA` com clique em `alvo`: abre a janela (ou dá o erro).
fn clica(h: &mut FakeHost, alvo: Handle) {
    h.selecao.clear();
    despachar(h);
    let mut p = h.janela_aberta.take().expect("clique");
    let CommandStep::Dispatch(c) = p.on_object_pick(alvo, [0.0; 3]) else {
        panic!("clique não despachou")
    };
    assert!(crate::comandos::despachar(h, &c));
}

fn prancha_de(h: &mut FakeHost, alvo: Handle, pares: &[(&str, DialogValue)]) {
    clica(h, alvo);
    confirma(h, pares);
}

/// REFAZER «Todas».
fn refaz_todas(h: &mut FakeHost, cortes: bool) {
    despachar_refazer(h);
    confirma(h, &[(ID_REFAZER_CORTES, DialogValue::Bool(cortes))]);
}

/// REFAZER de uma prancha (pela janela de edição), com os pares na janela de edição.
fn edita(h: &mut FakeHost, nome: &str, pares: &[(&str, DialogValue)]) {
    despachar_refazer(h);
    let i = ler_registro(h)
        .unwrap()
        .pranchas
        .iter()
        .position(|p| p.nome == nome)
        .unwrap();
    confirma(h, &[(ID_PRANCHA, opc(i))]);
    confirma(h, pares);
}

fn bloco(h: &FakeHost, layout: &str) -> Option<Handle> {
    h.doc.objects.values().find_map(|o| match o {
        ObjectType::Layout(l) if l.name == layout => Some(l.block_record),
        _ => None,
    })
}

fn layouts(h: &FakeHost) -> Vec<String> {
    let mut v: Vec<String> = h
        .doc
        .objects
        .values()
        .filter_map(|o| match o {
            ObjectType::Layout(l) if l.name.starts_with("TRS-ARM") => Some(l.name.clone()),
            _ => None,
        })
        .collect();
    v.sort();
    v
}

/// Textos da prancha `nome` no papel (x, y, texto).
fn textos_da(h: &FakeHost, nome: &str) -> Vec<(usize, f64, f64, String)> {
    let mut v = Vec::new();
    for (k, l) in layouts(h).iter().enumerate() {
        if !l.starts_with(&format!("TRS-ARM-{}-", slug(nome))) {
            continue;
        }
        let b = bloco(h, l).unwrap();
        for e in h.doc.entities().filter(|e| e.common().owner_handle == b) {
            if let EntityType::Text(t) = e {
                v.push((k, t.insertion_point.x, t.insertion_point.y, t.value.clone()));
            }
        }
    }
    v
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

/// Barras por N dos conjuntos vivos da armação de origem `texto` (oráculo: só o registro de conjuntos).
fn aco_da_origem(h: &FakeHost, texto: &str) -> BTreeMap<u32, u32> {
    let lido = crate::armar_dwg::ler(h).unwrap();
    let reg = conjunto_dwg::ler_registro(h).unwrap();
    let mut m = BTreeMap::new();
    if let Some(p) = lido
        .legiveis
        .iter()
        .filter(|p| p.origem.texto() == texto)
        .max_by_key(|p| p.ultimo)
    {
        for c in reg
            .conjuntos
            .iter()
            .filter(|c| p.primeiro <= c.id && c.id <= p.ultimo)
        {
            *m.entry(c.pos).or_insert(0) += c.distribuicao.n;
        }
    }
    m
}

/// Quantidades por N na lista de ferros do papel: linhas da tabela cujo 1º texto é o N e a coluna QUANT.
fn aco_do_papel(h: &FakeHost, nome: &str) -> BTreeMap<u32, u32> {
    let t = textos_da(h, nome);
    let mut m = BTreeMap::new();
    for (k, cx, cy, _) in t
        .iter()
        .filter(|(_, _, _, s)| s == "QUANT" || s == "QUANT.")
    {
        // Coluna do N: o cabeçalho «N» na mesma altura, à esquerda e mais perto.
        let Some((_, nx, _, _)) = t
            .iter()
            .filter(|(k2, x, y, s)| k2 == k && s == "POS." && (y - cy).abs() < 0.5 && x < cx)
            .max_by(|a, b| a.1.total_cmp(&b.1))
        else {
            continue;
        };
        for (_, _, y, s) in t
            .iter()
            .filter(|(k2, x, y, _)| k2 == k && (x - nx).abs() < 0.5 && y < cy)
        {
            let Some(Ok(n)) = s.strip_prefix('N').map(str::parse::<u32>) else {
                continue;
            };
            if let Some((_, _, _, q)) = t.iter().find(|(k2, x2, y2, q)| {
                k2 == k && (x2 - cx).abs() < 3.0 && (y2 - y).abs() < 0.3 && q.parse::<u32>().is_ok()
            }) {
                m.entry(n).or_insert_with(|| q.parse::<u32>().unwrap());
            }
        }
    }
    m
}

fn limpa(h: &mut FakeHost) {
    h.infos.clear();
    h.erros.clear();
    h.eventos.clear();
    h.sequencia.clear();
    h.sujo = false;
}

fn apaga_armacao(h: &mut FakeHost, alvo: Handle) {
    h.selecao = vec![alvo];
    crate::armar::despachar_apagar(h);
    h.selecao.clear();
}

fn linha(h: &mut FakeHost, a: [f64; 2], b: [f64; 2], dono: Handle) -> Handle {
    let mut l = EntityType::Line(Line::from_points(
        Vector3::new(a[0], a[1], 0.0),
        Vector3::new(b[0], b[1], 0.0),
    ));
    l.common_mut().owner_handle = dono;
    h.add_entity(l)
}

fn cria_bloco(h: &mut FakeHost, nome: &str) -> Handle {
    let mut br = ocs_plugin_api::host::document::tables::BlockRecord::new(nome);
    let hd = h.doc.allocate_handle();
    br.handle = hd;
    h.doc.block_records.add(br).expect("bloco");
    hd
}

fn move_ent(h: &mut FakeHost, handle: Handle, d: [f64; 2]) {
    use ocs_plugin_api::host::document::entities::BoundaryEdge;
    for e in h.doc.entities_mut().filter(|e| e.common().handle == handle) {
        match e {
            EntityType::Hatch(x) => {
                for b in x.paths.iter_mut().flat_map(|c| c.edges.iter_mut()) {
                    if let BoundaryEdge::CircularArc(a) = b {
                        a.center.x += d[0];
                        a.center.y += d[1];
                    }
                }
            }
            outra => outra
                .as_entity_mut()
                .translate(Vector3::new(d[0], d[1], 0.0)),
        }
    }
}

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

/// Todo o texto que a pessoa viu: mensagens e janela aberta.
fn visto(h: &FakeHost) -> String {
    let janela = h
        .janela_aberta
        .as_ref()
        .and_then(|j| j.modal_dialog())
        .map(|d| format!("{d:?}"))
        .unwrap_or_default();
    format!("{:?} {:?} {janela}", h.infos, h.erros)
}

/// B1: a prancha do sólido 0 não pode virar a do sólido 1 (mesmo elemento, mesmo nome) quando o 0 é desarmado.
#[test]
fn b1_prancha_do_revit_nao_troca_de_peca_com_o_mesmo_nome() {
    let _t = trava();
    let mut h = FakeHost::default();
    let solidos = vec![
        prisma([0.0, 0.0, 0.0], [0.3, 0.3, 3.0]),
        prisma([5.0, 0.0, 0.0], [0.3, 0.3, 3.0]),
    ];
    grava_ifc(&mut h, &[peca_ifc("#1", "Pilar X", solidos)]);
    let (a, b) = (aresta(&h, "#1", 0), aresta(&h, "#1", 1));
    arma(&mut h, a, &[]);
    arma(&mut h, b, &[("long_n", txt("4"))]);
    prancha_de(&mut h, a, &[]);
    assert_eq!(aco_do_papel(&h, "P1"), aco_da_origem(&h, "#1.0"));
    apaga_armacao(&mut h, a);
    limpa(&mut h);
    refaz_todas(&mut h, true);
    assert_eq!(
        aco_do_papel(&h, "P1"),
        BTreeMap::new(),
        "a prancha do sólido 0 mostra o aço do sólido 1: {:?}",
        h.infos
    );
    assert!(visto(&h).contains("não está mais armada"), "{:?}", h.infos);
}

/// B1: id de armação reaproveitado por outra peça com o mesmo nome não é a mesma peça.
#[test]
fn b1_id_reaproveitado_por_peca_de_mesmo_nome_nao_e_a_mesma() {
    let _t = trava();
    let mut h = FakeHost::default();
    let pecas = [
        peca_ifc("#1", "P1", vec![prisma([0.0, 0.0, 0.0], [0.3, 0.3, 3.0])]),
        peca_ifc("#2", "P1", vec![prisma([0.0, 0.0, 3.5], [0.3, 0.3, 3.0])]),
    ];
    grava_ifc(&mut h, &pecas);
    let (a, b) = (aresta(&h, "#1", 0), aresta(&h, "#2", 0));
    arma(&mut h, a, &[]);
    prancha_de(&mut h, a, &[]);
    apaga_armacao(&mut h, a);
    arma(&mut h, b, &[("long_n", txt("4"))]);
    limpa(&mut h);
    refaz_todas(&mut h, true);
    assert_eq!(
        aco_do_papel(&h, "P1"),
        BTreeMap::new(),
        "a prancha da peça #1 mostra o aço da #2: {:?}",
        h.infos
    );
}

/// I1: prancha recém-criada tem todos os cortes; nenhum aviso de corte que falta.
#[test]
fn i1_prancha_nova_nao_avisa_que_falta_corte() {
    let _t = trava();
    let mut h = FakeHost::default();
    let p1 = cria_armada(&mut h, pilar("P1", [10.0, 20.0, 0.0]), &[]);
    limpa(&mut h);
    prancha_de(&mut h, p1, &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let falsos: Vec<&String> = h
        .infos
        .iter()
        .filter(|m| m.contains("agora pede"))
        .collect();
    assert!(falsos.is_empty(), "{falsos:?}");
}

/// I2: o aviso da peça desarmada diz qual peça (BIM: o id, a prancha pode ter outro nome).
#[test]
fn i2_aviso_da_peca_desarmada_diz_o_nome_da_peca() {
    let _t = trava();
    let mut h = FakeHost::default();
    let p1 = cria_armada(&mut h, pilar("P1", [10.0, 20.0, 0.0]), &[]);
    let _p2 = cria_armada(&mut h, pilar("P2", [50.0, 20.0, 0.0]), &[]);
    prancha_de(&mut h, p1, &[(ID_NOME, txt("Folha A"))]);
    apaga_armacao(&mut h, p1);
    limpa(&mut h);
    refaz_todas(&mut h, true);
    assert!(
        visto(&h).contains("a peça P1 não está mais armada"),
        "{:?}",
        h.infos
    );
}

/// I3: peça do Revit que mudou depois de armada: a pessoa vê o aviso ao pedir a prancha.
#[test]
fn i3_peca_do_revit_que_mudou_avisa_ao_abrir_ou_criar_a_prancha() {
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
    grava_ifc(&mut h, &com(0.4));
    limpa(&mut h);
    let a = aresta(&h, "#1", 0);
    let achada = crate::prancha_peca::peca_do_clique(&h, a).expect("peça");
    assert!(achada.aviso.is_some(), "o cenário pede uma peça que mudou");
    clica(&mut h, a);
    let mut tudo = visto(&h);
    confirma(&mut h, &[]);
    tudo.push_str(&visto(&h));
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(tudo.contains("mudou"), "{tudo}");
}

/// I4: o título do selo traz o nome da PEÇA, também quando o nome padrão da prancha já está ocupado.
#[test]
fn i4_titulo_padrao_traz_o_nome_da_peca() {
    let _t = trava();
    let mut h = FakeHost::default();
    let p1 = cria_armada(&mut h, pilar("P1", [10.0, 20.0, 0.0]), &[]);
    let p2 = cria_armada(&mut h, pilar("P2", [30.0, 20.0, 0.0]), &[]);
    prancha_de(&mut h, p2, &[(ID_NOME, txt("P1"))]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    clica(&mut h, p1);
    let campos = padrao(h.janela_aberta.as_ref().expect("janela").as_ref());
    assert_eq!(campos[ID_TITULO], txt("ARMAÇÃO: PILAR P1"));
}

/// I5: nada foi gravado, nada há para desfazer (o U levaria a ação anterior da pessoa).
#[test]
fn i5_falha_antes_da_primeira_gravacao_nao_manda_desfazer() {
    let _t = trava();
    let mut h = FakeHost::default();
    let p1 = cria_armada(&mut h, pilar("P1", [10.0, 20.0, 0.0]), &[]);
    clica(&mut h, p1);
    limpa(&mut h);
    h.falha_create = true;
    let antes = h.xrecords.clone();
    confirma(&mut h, &[]);
    assert!(!h.erros.is_empty());
    assert!(antes == h.xrecords, "o cenário pede desenho sem mudança");
    assert!(!visto(&h).contains("desfaça"), "{:?}", h.erros);
    assert!(!h.sujo);
}

/// I6: o canto livre olha o modelo: a definição de um bloco não está no modelo.
#[test]
fn i6_canto_livre_ignora_definicao_de_bloco() {
    let _t = trava();
    let mut h = FakeHost::default();
    let _p = cria_armada(&mut h, pilar("P1", [10.0, 20.0, 0.0]), &[]);
    let antes = crate::prancha_peca::canto_livre(&h);
    let b = cria_bloco(&mut h, "PLANTA");
    linha(&mut h, [0.0, 0.0], [500.0, -300.0], b);
    let depois = crate::prancha_peca::canto_livre(&h);
    assert!(
        (depois[0] - antes[0]).abs() < 1e-9 && (depois[1] - antes[1]).abs() < 1e-9,
        "antes {antes:?}, depois {depois:?}"
    );
}

/// I6: o bloco inserido ocupa o tamanho dele, não um ponto.
#[test]
fn i6_canto_livre_passa_do_bloco_inserido() {
    let _t = trava();
    let mut h = FakeHost::default();
    let _p = cria_armada(&mut h, pilar("P1", [10.0, 20.0, 0.0]), &[]);
    let b = cria_bloco(&mut h, "PLANTA");
    linha(&mut h, [0.0, 0.0], [5.0, 4.0], b);
    h.add_entity(EntityType::Insert(Insert::new(
        "PLANTA",
        Vector3::new(11.0, 20.0, 0.0),
    )));
    let [x, _] = crate::prancha_peca::canto_livre(&h);
    assert!(x >= 16.0, "o bloco vai de x = 11 a 16; o canto deu x = {x}");
}

/// I7: em Automático, o texto de chamada movido entra na conta da folha.
#[test]
fn i7_automatico_conta_o_texto_movido() {
    let _t = trava();
    for dx in [4.0, 9.0] {
        let mut h = FakeHost::default();
        let p1 = cria_armada(&mut h, pilar("P1", [10.0, 20.0, 0.0]), &[]);
        prancha_de(&mut h, p1, &[]);
        let t = texto_de_chamada(&h, "P1 seção");
        move_ent(&mut h, t, [dx, 0.0]);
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
        assert_eq!(layouts(&h).len(), 1, "texto movido {dx} m: {:?}", h.infos);
    }
}

/// I8: a pré-seleção de muitas barras da mesma peça não relê o desenho inteiro por barra.
#[test]
fn i8_pre_selecao_grande_custa_como_poucos_cliques() {
    let _t = trava();
    let mut h = FakeHost::default();
    let p1 = cria_armada(
        &mut h,
        pilar("P1", [10.0, 20.0, 0.0]),
        &[("estribo_esp", txt("5"))],
    );
    let _p2 = cria_armada(
        &mut h,
        pilar("P2", [20.0, 20.0, 0.0]),
        &[("estribo_esp", txt("5"))],
    );
    let dados = crate::prancha_peca::peca_do_clique(&h, p1)
        .expect("peça")
        .dados;
    let ids: Vec<u32> = (dados.primeiro..=dados.ultimo).collect();
    let barras = conjunto_dwg::handles_dos_conjuntos(&h, &ids);
    assert!(barras.len() > 50, "{}", barras.len());
    let t = Instant::now();
    for _ in 0..5 {
        crate::prancha_peca::peca_do_clique(&h, barras[0]).expect("peça");
    }
    let cinco = t.elapsed();
    h.selecao = barras.clone();
    let t = Instant::now();
    assert!(crate::prancha_peca::peca_da_selecao(&h).is_some());
    let selecao = t.elapsed();
    assert!(
        selecao < cinco * 3,
        "{} barras: {selecao:?}; cinco cliques: {cinco:?}",
        barras.len()
    );
}

/// I9: armação que não se lê não é armação que não existe.
#[test]
fn i9_armacao_ilegivel_nao_vira_nao_esta_mais_armada() {
    let _t = trava();
    let mut h = FakeHost::default();
    let p1 = cria_armada(&mut h, pilar("P1", [10.0, 20.0, 0.0]), &[]);
    let _p2 = cria_armada(&mut h, pilar("P2", [50.0, 20.0, 0.0]), &[]);
    prancha_de(&mut h, p1, &[]);
    let xr = h
        .xrecords
        .get_mut(crate::armar_dwg::NOME_PECAS)
        .expect("peças");
    for e in xr.iter_mut() {
        if let ocs_plugin_api::host::XRecordValue::String(s) = &mut e.value
            && s.contains("B:P1")
        {
            *s = s.replace("|pilar|", "|torre|");
        }
    }
    limpa(&mut h);
    refaz_todas(&mut h, true);
    assert!(
        !visto(&h).contains("não está mais armada"),
        "as barras existem: {:?}",
        h.infos
    );
}

#[cfg(test)]
mod r2;

#[cfg(test)]
mod sorteio_r2;

#[cfg(test)]
mod testes_7f;

#[cfg(test)]
mod r3;

#[cfg(test)]
mod testes_7g;

#[cfg(test)]
mod sorteio_7g;

#[cfg(test)]
mod r4;

//! Testes do fluxo da prancha de fôrma (2C3) no `FakeHost`: as janelas e os passos internos, o erro que volta com os
//! campos, o cancelamento, e as mensagens de comando sem prancha. Os passos guardados são globais, então cada teste
//! trava `TRAVA`.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::*;
use crate::bim::APP_XDATA_BIM;
use crate::comandos::despachar as despachar_comando;
use crate::concreto_solido::testes_forma::{caixa_em_ordem, host_com};
use crate::forma_prancha_janela::{ACAO_CONTINUAR, TITULO_DESENHO, TITULO_SELO};
use crate::forma_prancha_registro::{gravar_registro_forma, ler_registro_forma};
use crate::teste_host::FakeHost;
use civil_bim::TipoElementoBim;
use ocs_plugin_api::dialog::{DialogControl, DialogResponse, DialogValue};
use ocs_plugin_api::host::document::entities::Line;
use ocs_plugin_api::host::document::types::Vector3;
use ocs_plugin_api::host::{CommandStep, EntityType, ExtendedDataRecord, Handle, XDataValue};

static TRAVA: Mutex<()> = Mutex::new(());

pub(crate) fn trava() -> MutexGuard<'static, ()> {
    TRAVA.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Host com o cubo de 1 m carimbado como a peça `B1` (o que TRS_CONCRETO deixa). Mesmo preparo de
/// `forma_prancha_desenho/testes.rs`.
fn host_com_peca() -> (FakeHost, Handle) {
    let (mut host, h) = host_com(&caixa_em_ordem());
    let mut reg = ExtendedDataRecord::new(APP_XDATA_BIM);
    reg.add_value(XDataValue::String("B1".to_owned()));
    reg.add_value(XDataValue::String(
        TipoElementoBim::SolidoLivre.rotulo().to_owned(),
    ));
    assert!(host.write_record(h, reg));
    let preparado = crate::concreto_solido::extrair(&mut host, h, true).expect("extrai o cubo");
    let assinatura = crate::concreto_registro::assinatura_do_handle(&host, h).expect("assinatura");
    let registro = crate::concreto_registro::Registro::novo(
        "B1", "Térreo", 30.0, true, h, assinatura, &preparado,
    );
    crate::concreto_registro::gravar(&mut host, &registro).expect("grava o concreto");
    (host, h)
}

/// Pega a janela aberta (a que o último comando deixou), ou falha.
fn janela(host: &mut FakeHost) -> Box<dyn InteractiveCommand> {
    host.janela_aberta.take().expect("uma janela aberta")
}

/// Resposta da janela de desenho: planta marcada, o corte `0` marcado, ação de continuar, escala digitada `escala`.
fn resposta_desenho(nome: &str, escala: &str) -> HashMap<String, DialogValue> {
    let mut m = HashMap::new();
    m.insert("nome".to_owned(), DialogValue::Text(nome.to_owned()));
    m.insert(
        "formato".to_owned(),
        DialogValue::Choice {
            index: 0,
            text: "Automático".to_owned(),
        },
    );
    m.insert("escala".to_owned(), DialogValue::Text(escala.to_owned()));
    m.insert("planta".to_owned(), DialogValue::Bool(true));
    m.insert("ocultas".to_owned(), DialogValue::Bool(true));
    m.insert("coordenadas".to_owned(), DialogValue::Bool(true));
    m.insert(
        "cortes".to_owned(),
        DialogValue::MultiChoice {
            indices: vec![0],
            texts: vec!["corte".to_owned()],
        },
    );
    m.insert(
        "acao".to_owned(),
        DialogValue::Choice {
            index: ACAO_CONTINUAR,
            text: "Continuar".to_owned(),
        },
    );
    m.insert("pdf".to_owned(), DialogValue::Bool(false));
    m
}

/// Resposta da janela de notas e selo, em branco (o que o usuário não preencheu).
fn resposta_selo() -> HashMap<String, DialogValue> {
    let mut m = HashMap::new();
    m.insert(
        "obra".to_owned(),
        DialogValue::Text("USINA TESTE".to_owned()),
    );
    m.insert("tolerancias".to_owned(), DialogValue::Text(String::new()));
    m
}

/// Passo que a janela pediu, como `Dispatch` (ou `None` se pediu outra coisa).
fn pedido_de(passo: CommandStep) -> Option<String> {
    match passo {
        CommandStep::Dispatch(cmd) => Some(cmd),
        _ => None,
    }
}

fn despachar_passo(host: &mut FakeHost, cmd: &str) {
    assert!(despachar_comando(host, cmd), "o comando {cmd} é do plugin");
}

fn contar_entidades(host: &FakeHost) -> usize {
    host.doc.entities().count()
}

// --- entrada e mensagens sem prancha ---

#[test]
fn sem_selecao_abre_a_escolha_do_solido_e_com_um_solido_abre_a_janela() {
    let _g = trava();
    let mut vazio = FakeHost::default();
    despachar(&mut vazio);
    assert!(
        vazio.janela_aberta.is_some(),
        "a escolha do sólido não abriu"
    );

    let (mut host, h) = host_com_peca();
    host.selecao = vec![h];
    despachar(&mut host);
    assert!(
        host.janela_aberta.is_some(),
        "a janela de desenho não abriu"
    );
    assert!(
        host.titulos.iter().any(|t| t == TITULO_DESENHO),
        "{:?}",
        host.titulos
    );
}

#[test]
fn interno_digitado_a_mao_da_a_mensagem_de_uso() {
    let _g = trava();
    let mut host = FakeHost::default();
    despachar_comando(&mut host, COMANDO_JANELA);
    assert!(
        host.erros
            .iter()
            .any(|e| e == "TRS_FORMAPRANCHA_JANELA é interno; use TRS_FORMAPRANCHA"),
        "{:?}",
        host.erros
    );
}

#[test]
fn refazer_e_apagar_sem_prancha_so_dao_a_mensagem() {
    let _g = trava();
    let mut host = FakeHost::default();
    despachar_comando(&mut host, COMANDO_REFAZER);
    assert!(
        host.erros
            .iter()
            .any(|e| e.contains("nenhuma prancha de fôrma no desenho; use TRS_FORMAPRANCHA")),
        "{:?}",
        host.erros
    );
    assert!(host.janela_aberta.is_none());
    let mut h2 = FakeHost::default();
    despachar_comando(&mut h2, COMANDO_APAGAR);
    assert!(
        h2.erros
            .iter()
            .any(|e| e.contains("nenhuma prancha de fôrma")),
        "{:?}",
        h2.erros
    );
    assert!(h2.janela_aberta.is_none());
}

// --- fluxo feliz: janela 1 → corte (sem) → janela 2 → desenho ---

#[test]
fn fluxo_completo_grava_a_prancha_e_so_o_fim_muda_o_desenho() {
    let _g = trava();
    let (mut host, h) = host_com_peca();
    host.selecao = vec![h];
    despachar(&mut host);

    // Janela 1: continuar → TRS_FORMAPRANCHA_JANELA → passo para a janela 2.
    let mut j1 = janela(&mut host);
    let cmd =
        pedido_de(j1.on_dialog_response(DialogResponse::Submitted(resposta_desenho("P1", ""))))
            .expect("a janela 1 pede o próximo passo");
    assert_eq!(cmd, COMANDO_SELO, "«Continuar» vai direto ao selo");
    despachar_passo(&mut host, &cmd);
    assert!(host.erros.is_empty(), "{:?}", host.erros);

    // Janela 2 (notas, cartela e selo) → executar.
    let mut j2 = janela(&mut host);
    let cmd2 = pedido_de(j2.on_dialog_response(DialogResponse::Submitted(resposta_selo())))
        .expect("a janela 2 pede o próximo passo");
    assert_eq!(cmd2, COMANDO_EXECUTAR);
    let antes = contar_entidades(&host);
    despachar_passo(&mut host, &cmd2);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(host.sujo, "o desenho deveria mudar no fim");
    assert!(
        contar_entidades(&host) > antes,
        "nenhuma entidade da prancha"
    );
    let registro = ler_registro_forma(&host).expect("registro");
    assert!(registro.pranchas.iter().any(|p| p.nome == "P1"));
    assert!(
        host.titulos.iter().any(|t| t == TITULO_SELO),
        "{:?}",
        host.titulos
    );
}

#[test]
fn escala_ruim_volta_a_janela_com_o_erro_e_os_campos() {
    let _g = trava();
    let (mut host, h) = host_com_peca();
    host.selecao = vec![h];
    despachar(&mut host);

    let mut j1 = janela(&mut host);
    let cmd =
        pedido_de(j1.on_dialog_response(DialogResponse::Submitted(resposta_desenho("P1", "abc"))))
            .expect("pede o passo");
    despachar_passo(&mut host, &cmd);
    assert!(
        host.erros.iter().any(|e| e.contains("não é número")),
        "{:?}",
        host.erros
    );
    // A janela reabre (com o erro) e nada foi gravado.
    assert!(host.janela_aberta.is_some(), "a janela não reabriu");
    assert!(!host.sujo, "um erro de escala não pode mudar o desenho");
}

#[test]
fn cancelar_a_janela_deixa_o_desenho_como_estava() {
    let _g = trava();
    let (mut host, h) = host_com_peca();
    host.selecao = vec![h];
    despachar(&mut host);
    let antes = contar_entidades(&host);

    let mut j1 = janela(&mut host);
    let passo = j1.on_dialog_response(DialogResponse::Cancelled);
    assert!(
        matches!(passo, CommandStep::Cancel),
        "cancelar a janela 1 deve encerrar o comando"
    );
    assert_eq!(contar_entidades(&host), antes);
    assert!(!host.sujo, "cancelar não pode sujar o desenho");
    assert!(host.erros.is_empty(), "{:?}", host.erros);
}

#[test]
fn passo_guardado_nao_serve_duas_vezes() {
    let _g = trava();
    let (mut host, h) = host_com_peca();
    host.selecao = vec![h];
    despachar(&mut host);
    let mut j1 = janela(&mut host);
    let cmd =
        pedido_de(j1.on_dialog_response(DialogResponse::Submitted(resposta_desenho("P1", ""))))
            .expect("pede o passo");
    despachar_passo(&mut host, &cmd);
    // O passo foi retirado: um segundo disparo do mesmo interno é o uso errado.
    despachar_passo(&mut host, &cmd);
    let esperado = format!("{cmd} é interno; use TRS_FORMAPRANCHA");
    assert!(host.erros.contains(&esperado), "{:?}", host.erros);
}

#[test]
fn janela_2_sem_resposta_nao_mexe_no_desenho() {
    // Enquanto a janela 2 não é respondida, o desenho não muda: a linha do usuário fica e nenhuma entidade da prancha
    // é criada.
    let _g = trava();
    let (mut host, h) = host_com_peca();
    host.selecao = vec![h];
    despachar(&mut host);
    let usuario = host.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(100.0, 100.0, 0.0),
        Vector3::new(120.0, 100.0, 0.0),
    )));
    let antes = contar_entidades(&host);
    let mut j1 = janela(&mut host);
    let cmd =
        pedido_de(j1.on_dialog_response(DialogResponse::Submitted(resposta_desenho("P1", ""))))
            .expect("pede o passo");
    despachar_passo(&mut host, &cmd);
    let _j2 = janela(&mut host);
    assert_eq!(contar_entidades(&host), antes);
    assert!(host.doc.get_entity(usuario).is_some());
    assert!(!host.sujo);
}

/// Cria a prancha `P1` pelo fluxo completo (janela 1 → selo → desenho) e devolve o host.
fn criar_p1() -> (FakeHost, Handle) {
    let (mut host, h) = host_com_peca();
    host.selecao = vec![h];
    despachar(&mut host);
    let mut j1 = janela(&mut host);
    let cmd =
        pedido_de(j1.on_dialog_response(DialogResponse::Submitted(resposta_desenho("P1", ""))))
            .expect("janela 1");
    despachar_passo(&mut host, &cmd);
    let mut j2 = janela(&mut host);
    let cmd2 = pedido_de(j2.on_dialog_response(DialogResponse::Submitted(resposta_selo())))
        .expect("janela 2");
    despachar_passo(&mut host, &cmd2);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    (host, h)
}

/// Resposta da janela de escolha de `TRS_FORMAPRANCHAREFAZER`: a prancha pelo nome (ou «Todas») e o PDF.
fn resposta_refazer(prancha: &str) -> HashMap<String, DialogValue> {
    let mut m = HashMap::new();
    m.insert(
        "prancha".to_owned(),
        DialogValue::Choice {
            index: 0,
            text: prancha.to_owned(),
        },
    );
    m.insert("pdf".to_owned(), DialogValue::Bool(false));
    m
}

#[test]
fn edicao_sem_mudar_nada_deixa_o_mesmo_registro() {
    let _g = trava();
    let (mut host, _) = criar_p1();
    let antes = ler_registro_forma(&host).expect("registro").pranchas;

    // Refazer → escolhe P1 → janela 1 (com os dados gravados) → selo → refazer.
    despachar_comando(&mut host, COMANDO_REFAZER);
    let mut escolha = janela(&mut host);
    let cmd =
        pedido_de(escolha.on_dialog_response(DialogResponse::Submitted(resposta_refazer("P1"))))
            .expect("escolha");
    assert_eq!(cmd, COMANDO_REFAZER_JANELA);
    despachar_passo(&mut host, &cmd);
    assert!(host.erros.is_empty(), "{:?}", host.erros);

    let mut j1 = janela(&mut host);
    let cmd1 =
        pedido_de(j1.on_dialog_response(DialogResponse::Submitted(resposta_desenho("P1", ""))))
            .expect("janela 1 da edição");
    despachar_passo(&mut host, &cmd1);
    let mut j2 = janela(&mut host);
    let cmd2 = pedido_de(j2.on_dialog_response(DialogResponse::Submitted(resposta_selo())))
        .expect("janela 2 da edição");
    assert_eq!(cmd2, COMANDO_EXECUTAR);
    despachar_passo(&mut host, &cmd2);
    assert!(host.erros.is_empty(), "{:?}", host.erros);

    let depois = ler_registro_forma(&host).expect("registro").pranchas;
    assert_eq!(
        depois, antes,
        "editar sem mudar nada não pode mudar o registro"
    );
}

#[test]
fn todas_com_prancha_de_peca_sumida_conta_o_erro_e_nao_para() {
    let _g = trava();
    let (mut host, _) = criar_p1();
    // A prancha passa a apontar para um concreto que não existe no desenho.
    let mut registro = ler_registro_forma(&host).expect("registro");
    for p in registro.pranchas.iter_mut() {
        p.concreto = "NAO_EXISTE".to_owned();
    }
    crate::forma_prancha_registro::gravar_registro_forma(&mut host, &registro)
        .expect("grava o registro alterado");

    despachar_comando(&mut host, COMANDO_REFAZER);
    let mut escolha = janela(&mut host);
    // «Todas» é a última opção.
    let cmd = pedido_de(escolha.on_dialog_response(DialogResponse::Submitted({
        let mut m = resposta_refazer("Todas");
        m.insert(
            "prancha".to_owned(),
            DialogValue::Choice {
                index: 1,
                text: "Todas".to_owned(),
            },
        );
        m
    })))
    .expect("escolha");
    assert_eq!(cmd, COMANDO_REFAZER_EXECUTAR);
    despachar_passo(&mut host, &cmd);
    assert!(
        host.infos
            .iter()
            .any(|m| m == "TRS_FORMAPRANCHAREFAZER: 0 refeita(s), 1 com erro"),
        "{:?}",
        host.infos
    );
}

/// Centro dos vértices da peça e o eixo horizontal `e1` (olhar da frontal): uma linha por esse centro, nesse eixo,
/// fica dentro da peça e alinhada a `e1`.
fn centro_e_eixo(host: &mut FakeHost, h: Handle) -> ([f64; 3], [f64; 3]) {
    let frente = forma_registro::garantir(host, h)
        .expect("forma")
        .peca
        .referencial()
        .e1;
    let g = geometria(host, h, [frente[0], frente[1]]).expect("geometria da peça");
    let n = g.vertices.len() as f64;
    let c = g.vertices.iter().fold([0.0; 3], |acc, v| {
        [acc[0] + v[0] / n, acc[1] + v[1] / n, acc[2] + v[2] / n]
    });
    (c, g.eixos[1])
}

/// Dois pontos de um corte vertical que passa pelo centro da peça, ao longo de `e1`.
fn corte_pelo_centro(host: &mut FakeHost, h: Handle) -> ([f64; 3], [f64; 3]) {
    let (c, e1) = centro_e_eixo(host, h);
    let a = [c[0] - 2.0 * e1[0], c[1] - 2.0 * e1[1], c[2]];
    let b = [c[0] + 2.0 * e1[0], c[1] + 2.0 * e1[1], c[2]];
    (a, b)
}

#[test]
fn acrescentar_vertical_alinhado_entra_marcado_e_repetido_so_marca_o_que_existe() {
    let _g = trava();
    let (mut host, h) = host_com_peca();
    let mut r = rascunho_novo(&mut host, h).expect("rascunho");
    // Sem as sugestões da peça: o corte pelo centro não pode coincidir com uma delas.
    r.cortes.clear();
    let mut campos = campos_de_rascunho(&r);
    let (a, b) = corte_pelo_centro(&mut host, h);
    let antes = r.cortes.len();
    let msgs = acrescentar(
        &mut host,
        &mut r,
        &mut campos,
        &PedidoDeCorte::Vertical { a, b },
    )
    .expect("corte vertical pela peça");
    assert_eq!(msgs, vec!["o corte foi alinhado à peça".to_owned()]);
    assert_eq!(r.cortes.len(), antes + 1, "o corte novo entra na lista");
    let novo = r.cortes.last().expect("corte novo");
    assert!(novo.marcado, "o corte acrescentado entra marcado");
    assert!(matches!(novo.origem, OrigemDoCorte::Acrescentado));
    assert!(novo.letra.is_some(), "o corte marcado ganha letra");
    assert!(campos.cortes.contains(&antes));
    // O mesmo corte outra vez não duplica: marca o que existe.
    let repetido = acrescentar(
        &mut host,
        &mut r,
        &mut campos,
        &PedidoDeCorte::Vertical { a, b },
    )
    .expect("mesmo corte");
    assert_eq!(
        repetido,
        vec![
            "o corte foi alinhado à peça".to_owned(),
            "esse corte já está na lista; marquei o que existe".to_owned(),
        ]
    );
    assert_eq!(r.cortes.len(), antes + 1);
    assert_eq!(
        campos.cortes.iter().filter(|&&i| i == antes).count(),
        1,
        "o corte repetido não entra duas vezes na escolha"
    );
}

#[test]
fn acrescentar_no_sentido_contrario_inverte_o_que_ja_existe() {
    let _g = trava();
    let (mut host, h) = host_com_peca();
    let mut r = rascunho_novo(&mut host, h).expect("rascunho");
    r.cortes.clear();
    let mut campos = campos_de_rascunho(&r);
    let (a, b) = corte_pelo_centro(&mut host, h);
    acrescentar(
        &mut host,
        &mut r,
        &mut campos,
        &PedidoDeCorte::Vertical { a, b },
    )
    .expect("corte vertical pela peça");
    let antes = r.cortes.len();
    let olhar_antes = r.cortes.first().expect("corte da lista").olhar;
    // Os mesmos dois pontos ao contrário: o mesmo plano, com o olhar para o outro lado.
    let msgs = acrescentar(
        &mut host,
        &mut r,
        &mut campos,
        &PedidoDeCorte::Vertical { a: b, b: a },
    )
    .expect("mesmo corte ao contrário");
    assert_eq!(
        msgs,
        vec![
            "o corte foi alinhado à peça".to_owned(),
            "o corte A-A já existia; o olhar foi invertido".to_owned(),
        ]
    );
    assert_eq!(r.cortes.len(), antes, "não entra corte novo");
    let existente = r.cortes.first().expect("corte da lista");
    assert!(existente.marcado);
    for (x, y) in existente.olhar.iter().zip(olhar_antes.iter()) {
        assert!(
            (x + y).abs() <= 1e-9,
            "o olhar foi para o sentido do clique"
        );
    }
    assert!(
        existente.letra.as_deref() == Some("A"),
        "o corte mantém a letra"
    );
}

/// Opções da lista «Cortes desta prancha» da janela aberta.
fn lista_de_cortes(janela: &dyn InteractiveCommand) -> Vec<String> {
    let dialogo = janela.modal_dialog().expect("janela");
    dialogo
        .rows
        .iter()
        .flat_map(|r| r.controls.iter())
        .find_map(|c| match c {
            DialogControl::ListBox { id, options, .. } if id == "cortes" => Some(options.clone()),
            _ => None,
        })
        .expect("lista de cortes")
}

#[test]
fn prancha_de_peca_que_deu_meia_volta_nao_diz_que_os_cortes_estao_invertidos() {
    // Peça simétrica que girou 180° em mais de uma vez: a frente e os cortes gravados giraram com ela, mas a frente que
    // a peça daria hoje (empate: a mais perto de -Y) é a de antes. O texto segue a frente da prancha, a do desenho.
    let _g = trava();
    let (mut host, _) = criar_p1();
    let mut registro = ler_registro_forma(&host).expect("registro");
    let prancha = registro.pranchas.first_mut().expect("P1");
    prancha.frente = [-prancha.frente[0], -prancha.frente[1]];
    for c in &mut prancha.cortes {
        // O cubo tem 1 m e o corte passa pelo meio: na meia volta o plano fica onde está, e só o olhar vira.
        c.olhar = c.olhar.map(|x| -x);
        c.plano = -c.plano;
    }
    gravar_registro_forma(&mut host, &registro).expect("grava");

    despachar_comando(&mut host, COMANDO_REFAZER);
    let mut escolha = janela(&mut host);
    let cmd =
        pedido_de(escolha.on_dialog_response(DialogResponse::Submitted(resposta_refazer("P1"))))
            .expect("escolha");
    despachar_passo(&mut host, &cmd);
    let lista = lista_de_cortes(janela(&mut host).as_ref());
    assert_eq!(
        lista,
        [
            "A-A: direção 1, a 0,50 m da borda, gravado",
            "direção 2, a 0,50 m da borda, sugerido",
            "horizontal na EL. 0,50, sugerido",
        ]
    );
}

#[test]
fn frente_que_nao_e_eixo_da_peca_da_o_referencial_da_peca() {
    let _g = trava();
    let (mut host, h) = host_com_peca();
    let pronta = forma_registro::garantir(&mut host, h).expect("forma");
    // O cubo girado (cosseno 0,8 e seno 0,6): nenhum eixo da peça é X ou Y do desenho.
    let gira = |v: [f64; 3]| [0.8 * v[0] - 0.6 * v[1], 0.6 * v[0] + 0.8 * v[1], v[2]];
    let mut malha = pronta.forma.malha.clone();
    for v in malha.vertices.iter_mut() {
        *v = gira(*v);
    }
    for f in malha.superficies.iter_mut() {
        if let aco_lista::forma_vista::SuperficieFace::Plano { ponto, normal } = f {
            (*ponto, *normal) = (gira(*ponto), gira(*normal));
        }
    }
    let pc = PecaForma::nova(&malha).expect("cubo girado");
    let da_peca = pc.referencial();
    let [x, y, _] = da_peca.e1;
    assert!(
        x.abs() > 0.5 && y.abs() > 0.5,
        "a peça está girada: {x} {y}"
    );
    // De frente, ao contrário e de lado: vale a frente da prancha.
    for f in [[x, y], [-x, -y], [-y, x]] {
        let r = referencial_da_prancha(&pc, f);
        assert!(
            (r.e1[0] - f[0]).abs() < 1e-12 && (r.e1[1] - f[1]).abs() < 1e-12,
            "{f:?}: {r:?}"
        );
    }
    // Torta (a peça mudou de forma): os eixos são os da peça.
    let r = referencial_da_prancha(&pc, [0.6 * x - 0.8 * y, 0.8 * x + 0.6 * y]);
    assert_eq!((r.e0, r.e1), (da_peca.e0, da_peca.e1));
}

#[test]
fn elevacao_de_um_corte_que_olha_para_cima_so_marca_o_que_existe() {
    // A elevação digitada não diz para que lado olhar: quem pôs o corte a olhar para cima não o perde.
    let _g = trava();
    let (mut host, h) = host_com_peca();
    let mut r = rascunho_novo(&mut host, h).expect("rascunho");
    r.cortes = vec![OpcaoDeCorte {
        letra: None,
        olhar: [0.0, 0.0, 1.0],
        plano: 0.4,
        origem: OrigemDoCorte::Gravado,
        marcado: false,
    }];
    let mut campos = campos_de_rascunho(&r);
    let msgs = acrescentar(
        &mut host,
        &mut r,
        &mut campos,
        &PedidoDeCorte::Horizontal {
            elevacao: "0,40".to_owned(),
        },
    )
    .expect("elevação da peça");
    assert_eq!(
        msgs,
        vec!["esse corte já está na lista; marquei o que existe".to_owned()]
    );
    let c = r.cortes.first().expect("corte");
    assert!(c.marcado && r.cortes.len() == 1);
    assert_eq!((c.olhar, c.plano), ([0.0, 0.0, 1.0], 0.4));
}

#[test]
fn clicar_ao_contrario_duas_vezes_volta_ao_corte_de_antes() {
    // Com o corte gravado, sugerido (desmarcado) e acrescentado: o olhar e o plano viram e voltam, e o corte marcado é
    // o que vai para a prancha.
    let _g = trava();
    let (mut host, h) = host_com_peca();
    for origem in [
        OrigemDoCorte::Gravado,
        OrigemDoCorte::Sugerido,
        OrigemDoCorte::Acrescentado,
    ] {
        let mut r = rascunho_novo(&mut host, h).expect("rascunho");
        let (a, b) = corte_pelo_centro(&mut host, h);
        let g = geometria(&mut host, h, r.prancha.frente).expect("geometria");
        let c = corte_vertical(a, b, g.eixos, &g.vertices).expect("corte");
        r.cortes = vec![OpcaoDeCorte {
            letra: None,
            olhar: c.olhar,
            plano: c.plano,
            origem,
            marcado: false,
        }];
        let mut campos = campos_de_rascunho(&r);
        for (p, q, vira) in [(b, a, true), (a, b, false)] {
            acrescentar(
                &mut host,
                &mut r,
                &mut campos,
                &PedidoDeCorte::Vertical { a: p, b: q },
            )
            .expect("clique");
            let sinal = if vira { -1.0 } else { 1.0 };
            let prancha = prancha_do_rascunho(&aplicar(&r, &campos)).expect("prancha");
            let [gravado] = prancha.cortes.as_slice() else {
                panic!("um corte só: {:?}", prancha.cortes);
            };
            assert_eq!(gravado.letra, "A", "{origem:?}");
            for k in 0..3 {
                assert!(
                    (gravado.olhar[k] - sinal * c.olhar[k]).abs() < 1e-12,
                    "{origem:?}"
                );
            }
            assert!(
                (gravado.plano - sinal * c.plano).abs() < 1e-12,
                "{origem:?}"
            );
        }
    }
}

/// O rascunho depois do OK da janela de desenho com `campos`.
fn aplicar(r: &Rascunho, campos: &CamposJanela) -> Rascunho {
    crate::forma_prancha_janela::aplicar_janela(r, campos, &[]).expect("OK da janela")
}

#[test]
fn pegar_solido_e_pegar_corte_dizem_o_que_pedem_e_desenham_so_com_dois_pontos() {
    let _g = trava();
    assert_eq!(PegarSolidoForma.prompt(), PROMPT_SOLIDO);
    assert!(PegarSolidoForma.needs_object_pick());

    let (mut host, h) = host_com_peca();
    let r = rascunho_novo(&mut host, h).expect("rascunho");
    let campos = campos_de_rascunho(&r);
    let mut cmd = PegarCorte {
        rascunho: r,
        campos,
        a: None,
    };
    assert_eq!(cmd.prompt(), format!("TRS_FORMAPRANCHA: {PROMPT_PRIMEIRO}"));
    assert!(cmd.on_cursor_move([1.0, 1.0, 0.0]).is_empty());
    assert!(matches!(
        cmd.on_point([0.0, 0.0, 0.0]),
        CommandStep::NeedPoint
    ));
    assert_eq!(cmd.prompt(), format!("TRS_FORMAPRANCHA: {PROMPT_SEGUNDO}"));
    assert_eq!(cmd.on_cursor_move([1.0, 1.0, 0.0]).len(), 1);
}

#[test]
fn passo_interno_do_alvo_abre_a_janela_do_desenho() {
    let _g = trava();
    let (mut host, h) = host_com_peca();
    guardar(&ALVO, h);
    despachar_passo(&mut host, COMANDO_ALVO);
    assert!(
        host.janela_aberta.is_some(),
        "o alvo guardado abre a janela"
    );
    assert!(
        host.titulos.iter().any(|t| t == TITULO_DESENHO),
        "{:?}",
        host.titulos
    );
}

#[test]
fn todas_com_a_prancha_certa_conta_a_refeita() {
    let _g = trava();
    let (mut host, _) = criar_p1();
    despachar_comando(&mut host, COMANDO_REFAZER);
    let mut escolha = janela(&mut host);
    let cmd = pedido_de(escolha.on_dialog_response(DialogResponse::Submitted({
        let mut m = resposta_refazer("Todas");
        m.insert(
            "prancha".to_owned(),
            DialogValue::Choice {
                index: 1,
                text: "Todas".to_owned(),
            },
        );
        m
    })))
    .expect("escolha");
    despachar_passo(&mut host, &cmd);
    assert!(
        host.infos
            .iter()
            .any(|m| m == "TRS_FORMAPRANCHAREFAZER: 1 refeita(s), 0 com erro"),
        "{:?}",
        host.infos
    );
}

#[test]
fn acrescentar_horizontal_so_pede_elevacao_dentro_da_peca() {
    let _g = trava();
    let (mut host, h) = host_com_peca();
    let mut r = rascunho_novo(&mut host, h).expect("rascunho");
    r.cortes.clear();
    let mut campos = campos_de_rascunho(&r);
    let (c, _) = centro_e_eixo(&mut host, h);
    let z = format!("{:.2}", c[2]).replace('.', ",");
    let antes = r.cortes.len();
    let msgs = acrescentar(
        &mut host,
        &mut r,
        &mut campos,
        &PedidoDeCorte::Horizontal { elevacao: z },
    )
    .expect("elevação do meio da peça");
    assert!(msgs.is_empty(), "{msgs:?}");
    assert_eq!(r.cortes.len(), antes + 1);
    let fora = acrescentar(
        &mut host,
        &mut r,
        &mut campos,
        &PedidoDeCorte::Horizontal {
            elevacao: "999".to_owned(),
        },
    )
    .expect_err("elevação fora da peça");
    assert!(fora.contains("está fora da peça"), "{fora}");
    assert_eq!(
        r.cortes.len(),
        antes + 1,
        "um pedido recusado não muda a lista"
    );
}

#[test]
fn clique_de_dois_pontos_volta_a_janela_com_o_corte_acrescentado() {
    let _g = trava();
    let (mut host, h) = host_com_peca();
    host.selecao = vec![h];
    despachar(&mut host);
    let (a, b) = corte_pelo_centro(&mut host, h);
    let mut j1 = janela(&mut host);
    let mut mapa = resposta_desenho("P1", "");
    mapa.insert(
        "acao".to_owned(),
        DialogValue::Choice {
            index: crate::forma_prancha_janela::ACAO_VERTICAL,
            text: "Vertical".to_owned(),
        },
    );
    let cmd = pedido_de(j1.on_dialog_response(DialogResponse::Submitted(mapa)))
        .expect("a janela pede o corte");
    assert_eq!(cmd, COMANDO_CORTE);
    despachar_passo(&mut host, &cmd);
    let mut clique = janela(&mut host);
    assert!(matches!(clique.on_point(a), CommandStep::NeedPoint));
    let volta = pedido_de(clique.on_point(b)).expect("o segundo ponto volta à janela");
    assert_eq!(volta, COMANDO_JANELA);
    despachar_passo(&mut host, &volta);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(
        host.infos
            .iter()
            .any(|m| m == "TRS_FORMAPRANCHA: o corte foi alinhado à peça"),
        "{:?}",
        host.infos
    );
    assert!(
        host.janela_aberta.is_some(),
        "a janela 1 reabriu com o corte"
    );
}

#[test]
fn nome_repetido_na_janela_de_criar_volta_com_erro() {
    let _g = trava();
    let (mut host, h) = criar_p1();
    host.selecao = vec![h];
    despachar(&mut host);
    let mut j1 = janela(&mut host);
    let cmd =
        pedido_de(j1.on_dialog_response(DialogResponse::Submitted(resposta_desenho("P1", ""))))
            .expect("pede o passo");
    despachar_passo(&mut host, &cmd);
    assert!(
        host.erros
            .iter()
            .any(|e| e.contains("já existe a prancha P1")),
        "{:?}",
        host.erros
    );
}

#[test]
fn apagar_pela_janela_tira_a_prancha_escolhida() {
    let _g = trava();
    let (mut host, _) = criar_p1();
    despachar_comando(&mut host, COMANDO_APAGAR);
    let mut j = janela(&mut host);
    let mut mapa = HashMap::new();
    mapa.insert(
        "prancha".to_owned(),
        DialogValue::Choice {
            index: 0,
            text: "P1".to_owned(),
        },
    );
    let cmd = pedido_de(j.on_dialog_response(DialogResponse::Submitted(mapa)))
        .expect("a janela pede o apagar");
    assert_eq!(cmd, COMANDO_APAGAR_EXECUTAR);
    despachar_passo(&mut host, &cmd);
    assert!(
        host.infos
            .iter()
            .any(|m| m == "TRS_FORMAPRANCHAAPAGAR: prancha P1 apagada"),
        "{:?}",
        host.infos
    );
    assert!(
        ler_registro_forma(&host)
            .expect("registro")
            .pranchas
            .is_empty()
    );
}

#[test]
fn pdf_so_vem_ligado_com_o_desenho_salvo() {
    let _g = trava();
    let mut host = FakeHost::default();
    assert!(!pdf_padrao(&host), "sem arquivo não há PDF por padrão");
    host.caminho = Some(std::path::PathBuf::from("/tmp/tr-forma.dwg"));
    assert!(pdf_padrao(&host), "com o desenho salvo o PDF vem ligado");
}

#[test]
fn avisos_do_rascunho_saem_uma_vez_e_se_esvaziam() {
    let _g = trava();
    let mut host = FakeHost::default();
    let mut avisos = vec!["escala 1:100".to_owned()];
    sair_avisos(&mut host, &mut avisos);
    assert!(avisos.is_empty());
    assert_eq!(host.infos, vec!["aviso: escala 1:100".to_owned()]);
}

#[test]
fn comando_novo_limpa_o_passo_guardado_do_anterior() {
    let _g = trava();
    let mut host = FakeHost::default();
    guardar_escolha("P1".to_owned(), false);
    // Um comando novo começa do zero: o passo guardado do anterior some.
    despachar(&mut host);
    despachar_refazer_janela(&mut host);
    assert!(
        host.erros
            .iter()
            .any(|e| e == "TRS_FORMAPRANCHAREFAZER_JANELA é interno; use TRS_FORMAPRANCHAREFAZER"),
        "{:?}",
        host.erros
    );
}

// --- revisão da 2C3 ---

/// Textos informativos da janela aberta.
fn textos_da_janela(janela: &dyn InteractiveCommand) -> Vec<String> {
    janela
        .modal_dialog()
        .expect("janela com formulário")
        .rows
        .into_iter()
        .flat_map(|linha| linha.controls)
        .filter_map(|c| match c {
            DialogControl::InfoText { text, .. } => Some(text),
            _ => None,
        })
        .collect()
}

/// Opção em que a escolha `id` da janela abre.
fn escolha_da_janela(janela: &dyn InteractiveCommand, qual: &str) -> Option<usize> {
    janela
        .modal_dialog()
        .expect("janela com formulário")
        .rows
        .into_iter()
        .flat_map(|linha| linha.controls)
        .find_map(|c| match c {
            DialogControl::Choice {
                id, default_index, ..
            } if id == qual => Some(default_index),
            _ => None,
        })
}

fn com_acao(mut mapa: HashMap<String, DialogValue>, acao: usize) -> HashMap<String, DialogValue> {
    mapa.insert(
        "acao".to_owned(),
        DialogValue::Choice {
            index: acao,
            text: String::new(),
        },
    );
    mapa
}

#[test]
fn janela_diz_o_nome_da_peca_e_nao_uma_peca_fixa() {
    let _g = trava();
    let (mut host, h) = host_com_peca();
    host.selecao = vec![h];
    despachar(&mut host);
    let textos = textos_da_janela(janela(&mut host).as_ref());
    assert!(
        textos.iter().any(|t| t.starts_with("Peça B1: 1,00 m³")),
        "{textos:?}"
    );
}

#[test]
fn erro_do_desenho_volta_a_janela_com_o_que_foi_digitado() {
    let _g = trava();
    let (mut host, h) = host_com_peca();
    host.selecao = vec![h];
    despachar(&mut host);
    let mut j1 = janela(&mut host);
    // 1:1 não cabe em folha nenhuma: só o planejamento, depois da janela 2, descobre.
    let cmd =
        pedido_de(j1.on_dialog_response(DialogResponse::Submitted(resposta_desenho("P7", "0,1"))))
            .expect("janela 1");
    despachar_passo(&mut host, &cmd);
    let mut j2 = janela(&mut host);
    let mut selo = resposta_selo();
    selo.insert("livre_1".to_owned(), DialogValue::Text("nota".to_owned()));
    let cmd2 = pedido_de(j2.on_dialog_response(DialogResponse::Submitted(selo))).expect("janela 2");
    despachar_passo(&mut host, &cmd2);
    assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
    assert!(!host.sujo, "nada mudou no desenho");

    let mut volta = janela(&mut host);
    let textos = textos_da_janela(volta.as_ref());
    assert!(
        textos
            .iter()
            .any(|t| t.starts_with("ERRO: a folha não sai")),
        "{textos:?}"
    );
    // Corrige a escala e termina: a nota e a obra digitadas antes continuam.
    let cmd =
        pedido_de(volta.on_dialog_response(DialogResponse::Submitted(resposta_desenho("P7", ""))))
            .expect("janela 1 de volta");
    despachar_passo(&mut host, &cmd);
    let j2 = janela(&mut host);
    let livre = j2
        .modal_dialog()
        .expect("janela 2")
        .rows
        .into_iter()
        .flat_map(|l| l.controls)
        .find_map(|c| match c {
            ocs_plugin_api::dialog::DialogControl::Text { id, default, .. } if id == "livre_1" => {
                Some(default)
            }
            _ => None,
        });
    assert_eq!(livre.as_deref(), Some("nota"));
}

#[test]
fn erro_no_corte_deixa_a_acao_escolhida_e_corte_feito_volta_a_continuar() {
    use crate::forma_prancha_janela::ACAO_HORIZONTAL;
    let _g = trava();
    let (mut host, h) = host_com_peca();
    host.selecao = vec![h];
    despachar(&mut host);
    let mut j1 = janela(&mut host);
    let mut mapa = com_acao(resposta_desenho("P1", ""), ACAO_HORIZONTAL);
    mapa.insert("elevacao".to_owned(), DialogValue::Text("abc".to_owned()));
    let cmd = pedido_de(j1.on_dialog_response(DialogResponse::Submitted(mapa.clone())))
        .expect("pede o corte");
    despachar_passo(&mut host, &cmd);
    let mut j1 = janela(&mut host);
    assert_eq!(
        escolha_da_janela(j1.as_ref(), "acao"),
        Some(ACAO_HORIZONTAL),
        "com erro, o OK seguinte tem de tentar o corte outra vez"
    );
    mapa.insert("elevacao".to_owned(), DialogValue::Text("0,5".to_owned()));
    let cmd =
        pedido_de(j1.on_dialog_response(DialogResponse::Submitted(mapa))).expect("pede o corte");
    despachar_passo(&mut host, &cmd);
    let j1 = janela(&mut host);
    assert_eq!(escolha_da_janela(j1.as_ref(), "acao"), Some(ACAO_CONTINUAR));
}

/// Janela 1 com a folha `TRS-FOR-P1-01` ativa, respondida com «Acrescentar corte vertical».
fn pedir_corte_com_a_folha_ativa(recusa: Option<&str>) -> FakeHost {
    use crate::forma_prancha_janela::ACAO_VERTICAL;
    let (mut host, h) = host_com_peca();
    host.selecao = vec![h];
    host.aba_ativa = Some("TRS-FOR-P1-01".to_owned());
    host.recusa_troca_para = recusa.map(str::to_owned);
    despachar(&mut host);
    let mut j1 = janela(&mut host);
    let mapa = com_acao(resposta_desenho("P1", ""), ACAO_VERTICAL);
    let cmd =
        pedido_de(j1.on_dialog_response(DialogResponse::Submitted(mapa))).expect("pede o corte");
    despachar_passo(&mut host, &cmd);
    host
}

#[test]
fn corte_por_clique_com_uma_folha_ativa_vai_para_o_model() {
    // Na folha, os pontos seriam do papel, e o corte sairia em outro lugar da peça.
    let _g = trava();
    let mut host = pedir_corte_com_a_folha_ativa(None);
    assert_eq!(host.trocas_de_aba, ["Model"]);
    assert!(
        host.infos.iter().any(|m| m
            == "TRS_FORMAPRANCHA: o corte se clica no Model; saí da folha TRS-FOR-P1-01"),
        "{:?}",
        host.infos
    );
    assert!(janela(&mut host).prompt().contains("1º ponto"));
}

#[test]
fn corte_por_clique_sem_conseguir_ir_ao_model_volta_a_janela() {
    let _g = trava();
    let mut host = pedir_corte_com_a_folha_ativa(Some("Model"));
    let textos = textos_da_janela(janela(&mut host).as_ref());
    assert!(
        textos
            .iter()
            .any(|t| t.starts_with("ERRO: a folha TRS-FOR-P1-01 está ativa")),
        "{textos:?}"
    );
}

#[test]
fn corte_por_clique_no_model_nao_troca_de_aba() {
    use crate::forma_prancha_janela::ACAO_VERTICAL;
    let _g = trava();
    let (mut host, h) = host_com_peca();
    host.selecao = vec![h];
    despachar(&mut host);
    let mut j1 = janela(&mut host);
    let mapa = com_acao(resposta_desenho("P1", ""), ACAO_VERTICAL);
    let cmd =
        pedido_de(j1.on_dialog_response(DialogResponse::Submitted(mapa))).expect("pede o corte");
    despachar_passo(&mut host, &cmd);
    assert!(host.trocas_de_aba.is_empty(), "{:?}", host.trocas_de_aba);
}

#[test]
fn erro_na_edicao_fala_do_comando_de_refazer() {
    let _g = trava();
    let (mut host, _) = criar_p1();
    despachar_comando(&mut host, COMANDO_REFAZER);
    let mut escolha = janela(&mut host);
    let cmd =
        pedido_de(escolha.on_dialog_response(DialogResponse::Submitted(resposta_refazer("P1"))))
            .expect("escolha");
    despachar_passo(&mut host, &cmd);
    let mut j1 = janela(&mut host);
    assert_eq!(j1.prompt(), COMANDO_REFAZER);
    let cmd =
        pedido_de(j1.on_dialog_response(DialogResponse::Submitted(resposta_desenho("P1", "abc"))))
            .expect("janela 1");
    despachar_passo(&mut host, &cmd);
    assert!(
        host.erros
            .iter()
            .all(|e| e.starts_with("TRS_FORMAPRANCHAREFAZER: ")),
        "{:?}",
        host.erros
    );
}

#[test]
fn selecao_que_nao_e_solido_pede_o_clique() {
    let _g = trava();
    let (mut host, _) = host_com_peca();
    let linha = host.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(100.0, 100.0, 0.0),
        Vector3::new(120.0, 100.0, 0.0),
    )));
    host.selecao = vec![linha];
    despachar(&mut host);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(janela(&mut host).prompt(), PROMPT_SOLIDO);
}

#[test]
fn janela_de_apagar_diz_que_os_desenhos_do_model_tambem_saem() {
    let _g = trava();
    let (mut host, _) = criar_p1();
    despachar_comando(&mut host, COMANDO_APAGAR);
    let textos = textos_da_janela(janela(&mut host).as_ref());
    assert!(
        textos
            .iter()
            .any(|t| t.contains("os desenhos dela no Model")),
        "{textos:?}"
    );
}

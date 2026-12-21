//! `TRS_ARMADURACORTE` e `TRS_ARMADURACORTEREFAZER` (Etapa 6B, Parte 2B-2): o corte de armaduras com
//! as chamadas no desenho, a partir da lista do XRecord `ARMADURAS`.
//!
//! `TRS_ARMADURACORTE` encadeia quatro passos por `Dispatch` (a janela modal só abre no início de um
//! comando): pontos A e B (com prévia), campos (`TRS_ARMADURACORTE_JANELA`), ponto de inserção
//! (`TRS_ARMADURACORTE_INSERIR`) e o desenho (`TRS_ARMADURACORTE_EXECUTAR`). O pedido passa de um
//! passo ao outro pelo estado `PENDENTE`, com a hora do último passo: vale `VALIDADE_PEDIDO` a partir
//! dali, não desde o primeiro clique.
//!
//! O desenho sai num grupo de desfazer, com o XRecord `ARMADURA_CORTES` (um `K|` por corte).
//! `TRS_ARMADURACORTEREFAZER` escolhe um corte (ou todos), guarda a posição dos textos movidos pelo
//! usuário, apaga o corte e o refaz com os parâmetros gravados. Cada texto movido volta à posição
//! dele, e a linha de chamada segue o texto. Se o usuário moveu o corte inteiro (o título saiu da
//! posição padrão), a inserção nova vai para o XRecord e os textos acompanham, sem contar como movidos.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use aco_lista::ListaDeFerros;
use civil_base::tol;
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue};
use ocs_plugin_api::host::{
    CommandStep, EntityType, Handle, HostApi, InteractiveCommand, PreviewWire, XDataValue,
};

use crate::armadura_3d::criar_em_lotes;
use crate::armadura_corte::{
    CLASSE_CORTE, CLASSE_CORTE_TEXTO, CamposCorte, CorteGravado, Montagem, camada_corte,
    cortes_para_entradas, desenhar_corte, entidades_do_corte, entradas_para_cortes, montar,
    nome_padrao, origem_do_carimbo_geometria, posicao_da_barra, seis_casas, validar_campos,
};
use crate::armaduras::{self, NOME_XRECORD};
use crate::canal_escrita::APP_XDATA;
use crate::projeto::vencido;
use crate::projeto_dwg::DICIONARIO;

/// Comando do usuário: pede os pontos A e B.
pub(crate) const COMANDO: &str = "TRS_ARMADURACORTE";
/// Passo interno: janela de campos (`modal_dialog`).
pub(crate) const COMANDO_JANELA: &str = "TRS_ARMADURACORTE_JANELA";
/// Passo interno: ponto de inserção do corte.
pub(crate) const COMANDO_INSERIR: &str = "TRS_ARMADURACORTE_INSERIR";
/// Passo interno: desenha o corte e grava o XRecord.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_ARMADURACORTE_EXECUTAR";
/// Comando do usuário: escolhe um corte (ou todos) e o refaz.
pub(crate) const COMANDO_REFAZER: &str = "TRS_ARMADURACORTEREFAZER";
/// Passo interno do refazer: refaz o corte escolhido.
pub(crate) const COMANDO_REFAZER_EXECUTAR: &str = "TRS_ARMADURACORTEREFAZER_EXECUTAR";

/// XRecord dos cortes gravados, no dicionário `TRSUL_CIVIL`.
const NOME_CORTES: &str = "ARMADURA_CORTES";
/// Entidades por chamada de `add_entities` e `remove_entities`.
const LOTE: usize = 5000;
/// Escolha da janela de refazer que vale para todos os cortes.
const TODOS: &str = "Todos";
const ROTULO_DESFAZER: &str = "TRSul: corte de armaduras";
const ROTULO_REFAZER: &str = "TRSul: refazer corte de armaduras";

const ID_NOME: &str = "nome";
const ID_TIPO: &str = "tipo";
const ID_PROFUNDIDADE: &str = "profundidade";
const ID_COTA_PLANTA: &str = "cota_planta";
const ID_COTA_MIN: &str = "cota_min";
const ID_COTA_MAX: &str = "cota_max";
const ID_ESCALA: &str = "escala";
const ID_CHAMADA: &str = "chamada";
const ID_CORTE: &str = "corte";

/// Pedido do `TRS_ARMADURACORTE` em montagem: os pontos e, conforme os passos andam, os campos e a
/// inserção.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Pedido {
    pub a: [f64; 3],
    pub b: [f64; 3],
    pub campos: Option<CamposCorte>,
    pub insercao: Option<[f64; 2]>,
}

static PENDENTE: Mutex<Option<(Instant, Pedido)>> = Mutex::new(None);
static PENDENTE_REFAZER: Mutex<Option<(Instant, String)>> = Mutex::new(None);

/// Validade de um passo digitado à mão (`_JANELA` e `_INSERIR`): um pedido mais velho que isso não vale.
/// Os passos encadeados renovam a hora, então em uso normal o pedido não vence.
const VALIDADE_DIGITADO: Duration = Duration::from_secs(300);

fn guardar(pedido: Pedido) {
    if let Ok(mut guarda) = PENDENTE.lock() {
        *guarda = Some((Instant::now(), pedido));
    }
}

/// Pedido guardado para um passo que pode ser digitado à mão, com a hora de quem pede (os testes passam
/// uma hora depois da validade). Mais velho que `VALIDADE_DIGITADO`, ele é tirado (consumido) e não vale.
fn pedido_digitado_em(agora: Instant) -> Option<Pedido> {
    let mut guarda = PENDENTE.lock().ok()?;
    let velho = guarda.as_ref().is_some_and(|(instante, _)| {
        agora.saturating_duration_since(*instante) > VALIDADE_DIGITADO
    });
    if velho {
        *guarda = None;
        return None;
    }
    guarda.as_ref().map(|(_, pedido)| pedido.clone())
}

/// Troca o que está guardado e renova a hora. `false` se não há pedido.
fn atualizar(alterar: impl FnOnce(&mut Pedido)) -> bool {
    let Ok(mut guarda) = PENDENTE.lock() else {
        return false;
    };
    match guarda.as_mut() {
        Some((instante, pedido)) => {
            *instante = Instant::now();
            alterar(pedido);
            true
        }
        None => false,
    }
}

/// Passo 1: pede os pontos A e B, com a prévia da linha de A até o cursor.
#[derive(Default)]
struct PontosCorte {
    a: Option<[f64; 3]>,
}

impl InteractiveCommand for PontosCorte {
    fn prompt(&self) -> String {
        match self.a {
            None => "Ponto A da linha de corte (planta: 1º canto da janela)".into(),
            Some(_) => "Ponto B (planta: canto oposto)".into(),
        }
    }

    fn on_point(&mut self, pt: [f64; 3]) -> CommandStep {
        match self.a {
            None => {
                self.a = Some(pt);
                CommandStep::NeedPoint
            }
            Some(a) => {
                guardar(Pedido {
                    a,
                    b: pt,
                    campos: None,
                    insercao: None,
                });
                CommandStep::Dispatch(COMANDO_JANELA.into())
            }
        }
    }

    fn on_cursor_move(&mut self, pt: [f64; 3]) -> Vec<PreviewWire> {
        match self.a {
            Some(a) => vec![PreviewWire::line(a, pt, None)],
            None => Vec::new(),
        }
    }
}

/// Abre `TRS_ARMADURACORTE`. Sem a lista `ARMADURAS` no desenho, só dá a mensagem.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    if let Err(motivo) = ler_lista(host) {
        host.push_error(&format!("{COMANDO}: {motivo}"));
        return;
    }
    host.start_interactive(Box::new(PontosCorte::default()));
}

/// Passo 2: a janela de campos. Os padrões saem da lista de cortes e da cota z de A.
pub(crate) fn despachar_janela(host: &mut dyn HostApi) {
    despachar_janela_em(host, Instant::now());
}

/// Corpo de `despachar_janela`, com a hora de quem pede.
fn despachar_janela_em(host: &mut dyn HostApi, agora: Instant) {
    let Some(pedido) = pedido_digitado_em(agora) else {
        host.push_error(&format!("{COMANDO_JANELA} é interno; use {COMANDO}"));
        return;
    };
    let cortes = match ler_cortes(host) {
        Ok(c) => c,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let [_, _, z_a] = pedido.a;
    let padrao = CamposCorte {
        nome: nome_padrao(&cortes),
        vertical: true,
        profundidade: "0,5".into(),
        cota_planta: format!("{z_a:.3}").replace('.', ","),
        cota_min: String::new(),
        cota_max: String::new(),
        escala: "50".into(),
        completa: false,
    };
    host.start_interactive(Box::new(JanelaCorte { padrao }));
}

/// Janela de `TRS_ARMADURACORTE_JANELA`: nome, tipo, profundidade, cota z, cotas, escala e chamada.
struct JanelaCorte {
    padrao: CamposCorte,
}

impl InteractiveCommand for JanelaCorte {
    fn prompt(&self) -> String {
        COMANDO_JANELA.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        let p = &self.padrao;
        Some(
            DialogDef::new("TRSul: corte de armaduras")
                .with_row(DialogRow::single(DialogControl::Text {
                    id: ID_NOME.into(),
                    label: "Nome".into(),
                    default: p.nome.clone(),
                }))
                .with_row(DialogRow::single(DialogControl::Choice {
                    id: ID_TIPO.into(),
                    label: "Tipo".into(),
                    options: vec![
                        "Vertical (linha A-B)".into(),
                        "Planta (janela A-B)".into(),
                    ],
                    default_index: if p.vertical { 0 } else { 1 },
                }))
                .with_row(DialogRow::single(DialogControl::Text {
                    id: ID_PROFUNDIDADE.into(),
                    label: "Profundidade (m)".into(),
                    default: p.profundidade.clone(),
                }))
                .with_row(DialogRow::single(DialogControl::Text {
                    id: ID_COTA_PLANTA.into(),
                    label: "Cota da planta z (m)".into(),
                    default: p.cota_planta.clone(),
                }))
                .with_row(DialogRow::single(DialogControl::Text {
                    id: ID_COTA_MIN.into(),
                    label: "Cota mínima (m)".into(),
                    default: p.cota_min.clone(),
                }))
                .with_row(DialogRow::single(DialogControl::Text {
                    id: ID_COTA_MAX.into(),
                    label: "Cota máxima (m)".into(),
                    default: p.cota_max.clone(),
                }))
                .with_row(DialogRow::single(DialogControl::Text {
                    id: ID_ESCALA.into(),
                    label: "Escala 1:".into(),
                    default: p.escala.clone(),
                }))
                .with_row(DialogRow::single(DialogControl::Choice {
                    id: ID_CHAMADA.into(),
                    label: "Chamada".into(),
                    options: vec![
                        "Curta (5N7)".into(),
                        "Completa (5 N7 Ø12.5 mm C/15 cm C=250 cm)".into(),
                    ],
                    default_index: if p.completa { 1 } else { 0 },
                }))
                .with_row(DialogRow::single(DialogControl::InfoText {
                    text: "Cotas vazias = sem limite (só valem no vertical). A cota z só vale na planta."
                        .into(),
                    align_h: None,
                })),
        )
    }

    fn on_dialog_response(&mut self, response: DialogResponse) -> CommandStep {
        match response {
            DialogResponse::Submitted(mapa) => {
                let campos = CamposCorte {
                    nome: texto_de(&mapa, ID_NOME),
                    vertical: indice_de(&mapa, ID_TIPO) == 0,
                    profundidade: texto_de(&mapa, ID_PROFUNDIDADE),
                    cota_planta: texto_de(&mapa, ID_COTA_PLANTA),
                    cota_min: texto_de(&mapa, ID_COTA_MIN),
                    cota_max: texto_de(&mapa, ID_COTA_MAX),
                    escala: texto_de(&mapa, ID_ESCALA),
                    completa: indice_de(&mapa, ID_CHAMADA) == 1,
                };
                atualizar(|p| p.campos = Some(campos));
                CommandStep::Dispatch(COMANDO_INSERIR.into())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

fn texto_de(mapa: &HashMap<String, DialogValue>, id: &str) -> String {
    match mapa.get(id) {
        Some(DialogValue::Text(s)) => s.clone(),
        _ => String::new(),
    }
}

fn indice_de(mapa: &HashMap<String, DialogValue>, id: &str) -> usize {
    match mapa.get(id) {
        Some(DialogValue::Choice { index, .. }) => *index,
        _ => 0,
    }
}

/// Passo 3: ponto de inserção do corte (canto inferior esquerdo).
struct InserirCorte;

impl InteractiveCommand for InserirCorte {
    fn prompt(&self) -> String {
        "Ponto de inserção do corte (canto inferior esquerdo)".into()
    }

    fn on_point(&mut self, pt: [f64; 3]) -> CommandStep {
        let [x, y, _] = pt;
        if atualizar(|p| p.insercao = Some([x, y])) {
            CommandStep::Dispatch(COMANDO_EXECUTAR.into())
        } else {
            CommandStep::Cancel
        }
    }
}

/// Abre o passo de inserção, se a janela de campos já guardou os campos.
pub(crate) fn despachar_inserir(host: &mut dyn HostApi) {
    despachar_inserir_em(host, Instant::now());
}

/// Corpo de `despachar_inserir`, com a hora de quem pede.
fn despachar_inserir_em(host: &mut dyn HostApi, agora: Instant) {
    if pedido_digitado_em(agora).is_some_and(|p| p.campos.is_some()) {
        host.start_interactive(Box::new(InserirCorte));
    } else {
        host.push_error(&format!("{COMANDO_INSERIR} é interno; use {COMANDO}"));
    }
}

/// Passo 4: desenha o corte com o pedido guardado. Sem pedido, ou com ele vencido, dá a mensagem e nada
/// mais; o pedido é consumido ao usar.
pub(crate) fn executar(host: &mut dyn HostApi) {
    let guardado = PENDENTE.lock().ok().and_then(|mut g| g.take());
    let Some((instante, pedido)) = guardado else {
        host.push_error(&format!("{COMANDO_EXECUTAR} é interno; use {COMANDO}"));
        return;
    };
    if vencido(instante, Instant::now()) {
        host.push_error(&format!(
            "{COMANDO}: o pedido venceu; use {COMANDO} de novo"
        ));
        return;
    }
    executar_corte_com(host, &pedido);
}

/// Valida o pedido, monta o corte e o cria num grupo de desfazer, com o XRecord `ARMADURA_CORTES`.
/// Nome repetido, janela sem área e cota só de um lado são erros: nada muda no desenho.
pub(crate) fn executar_corte_com(host: &mut dyn HostApi, pedido: &Pedido) {
    let (Some(campos), Some(insercao)) = (pedido.campos.as_ref(), pedido.insercao) else {
        host.push_error(&format!(
            "{COMANDO}: pedido incompleto; rode {COMANDO} de novo"
        ));
        return;
    };
    let corte = match validar_campos(campos, pedido.a, pedido.b, insercao) {
        Ok(c) => c,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let lista = match ler_lista(host) {
        Ok(l) => l,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let mut cortes = match ler_cortes(host) {
        Ok(c) => c,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    if cortes.iter().any(|c| c.nome == corte.nome) {
        host.push_error(&format!(
            "{COMANDO}: o corte {} já existe; use {COMANDO_REFAZER}",
            corte.nome
        ));
        return;
    }
    let montagem = match montar(&corte, &lista) {
        Ok(m) => m,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let entidades = entidades_do_corte(
        &corte.nome,
        &montagem.desenho,
        &BTreeMap::new(),
        &montagem.larguras,
    );
    let total = entidades.len();
    let existia = host.read_xrecord(DICIONARIO, NOME_CORTES).is_ok();
    let antes = cortes.clone();
    cortes.push(corte.clone());

    host.begin_undo_group(ROTULO_DESFAZER);
    // O XRecord vai antes das entidades: se a gravação falhar, nada é desenhado.
    if let Err(motivo) = gravar_cortes(host, &cortes) {
        host.end_undo_group();
        host.push_error(&format!("{COMANDO}: {motivo}"));
        return;
    }
    let criadas = criar_em_lotes(host, entidades);
    let erro = if criadas == total {
        None
    } else {
        let motivo = format!(
            "o desenho recusou {} de {} entidades",
            total.saturating_sub(criadas),
            total
        );
        // Só conta o que ficou: o XRecord volta à lista de antes.
        Some(match reverter_xrecord(host, existia, &antes) {
            Ok(()) => motivo,
            Err(falha) => format!("{motivo}; {falha}"),
        })
    };
    host.end_undo_group();
    if criadas > 0 {
        host.set_dirty();
    }
    if let Some(motivo) = erro {
        host.push_error(&format!("{COMANDO}: {motivo}"));
        return;
    }
    mensagens_do_corte(host, COMANDO, &corte.nome, "desenhado", &montagem);
}

/// Volta o XRecord de cortes à lista de antes; se ele ainda não existia, apaga-o.
fn reverter_xrecord(
    host: &mut dyn HostApi,
    existia: bool,
    antes: &[CorteGravado],
) -> Result<(), String> {
    if existia {
        gravar_cortes(host, antes)
    } else {
        host.delete_xrecord(DICIONARIO, NOME_CORTES)
            .map(|_| ())
            .map_err(|e| format!("não apagou o XRecord de cortes: {e}"))
    }
}

/// Mensagens de um corte desenhado ou refeito: o aviso de corte vazio e o resumo.
fn mensagens_do_corte(
    host: &mut dyn HostApi,
    comando: &str,
    nome: &str,
    verbo: &str,
    montagem: &Montagem,
) {
    if montagem.vazio {
        host.push_info(&format!("{comando}: nenhuma barra no corte {nome}"));
    }
    host.push_info(&format!(
        "{comando}: corte {nome} {verbo}: {} chamadas, {} pontos cortados",
        montagem.desenho.chamadas.len(),
        montagem.desenho.pontos.len()
    ));
}

/// Abre a janela de `TRS_ARMADURACORTEREFAZER`. Sem cortes gravados, só dá a mensagem.
pub(crate) fn despachar_refazer(host: &mut dyn HostApi) {
    let cortes = match ler_cortes(host) {
        Ok(c) => c,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO_REFAZER}: {motivo}"));
            return;
        }
    };
    if cortes.is_empty() {
        host.push_error(&format!(
            "{COMANDO_REFAZER}: nenhum corte gravado; use {COMANDO}"
        ));
        return;
    }
    let mut opcoes: Vec<String> = cortes.iter().map(|c| c.nome.clone()).collect();
    opcoes.push(TODOS.to_owned());
    host.start_interactive(Box::new(JanelaRefazer { opcoes }));
}

/// Janela de `TRS_ARMADURACORTEREFAZER`: a escolha do corte, com «Todos» no fim.
struct JanelaRefazer {
    opcoes: Vec<String>,
}

impl InteractiveCommand for JanelaRefazer {
    fn prompt(&self) -> String {
        COMANDO_REFAZER.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(
            DialogDef::new("TRSul: refazer corte de armaduras")
                .with_row(DialogRow::single(DialogControl::Choice {
                    id: ID_CORTE.into(),
                    label: "Corte".into(),
                    options: self.opcoes.clone(),
                    default_index: self.opcoes.len().saturating_sub(1),
                }))
                .with_row(DialogRow::single(DialogControl::InfoText {
                    text: "O corte volta aos parâmetros gravados; textos movidos ficam na posição."
                        .into(),
                    align_h: None,
                })),
        )
    }

    fn on_dialog_response(&mut self, response: DialogResponse) -> CommandStep {
        match response {
            DialogResponse::Submitted(mapa) => {
                let escolha = match mapa.get(ID_CORTE) {
                    Some(DialogValue::Choice { text, .. }) => text.clone(),
                    _ => TODOS.to_owned(),
                };
                if let Ok(mut guarda) = PENDENTE_REFAZER.lock() {
                    *guarda = Some((Instant::now(), escolha));
                }
                CommandStep::Dispatch(COMANDO_REFAZER_EXECUTAR.into())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

/// Executa o pedido de refazer guardado pela janela.
pub(crate) fn executar_refazer(host: &mut dyn HostApi) {
    let guardado = PENDENTE_REFAZER.lock().ok().and_then(|mut g| g.take());
    let Some((instante, escolha)) = guardado else {
        host.push_error(&format!(
            "{COMANDO_REFAZER_EXECUTAR} é interno; use {COMANDO_REFAZER}"
        ));
        return;
    };
    executar_refazer_com(host, &escolha, instante, Instant::now());
}

/// Corpo do refazer. `instante` é quando a janela pediu; `agora`, quando o executor roda.
fn executar_refazer_com(host: &mut dyn HostApi, escolha: &str, instante: Instant, agora: Instant) {
    if vencido(instante, agora) {
        host.push_error(&format!(
            "o pedido de {COMANDO_REFAZER} venceu; rode {COMANDO_REFAZER} de novo"
        ));
        return;
    }
    let cortes = match ler_cortes(host) {
        Ok(c) => c,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO_REFAZER}: {motivo}"));
            return;
        }
    };
    if cortes.is_empty() {
        host.push_error(&format!(
            "{COMANDO_REFAZER}: nenhum corte gravado; use {COMANDO}"
        ));
        return;
    }
    let lista = match ler_lista(host) {
        Ok(l) => l,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO_REFAZER}: {motivo}"));
            return;
        }
    };
    let alvos: Vec<CorteGravado> = if escolha == TODOS {
        cortes
    } else {
        cortes.into_iter().filter(|c| c.nome == escolha).collect()
    };
    if alvos.is_empty() {
        host.push_error(&format!(
            "{COMANDO_REFAZER}: o corte «{escolha}» não existe"
        ));
        return;
    }

    if let Err(motivo) = confere_desencontro(host, &alvos) {
        host.push_error(&format!("{COMANDO_REFAZER}: {motivo}"));
        return;
    }

    host.begin_undo_group(ROTULO_REFAZER);
    let mut resultado = Ok(());
    for corte in &alvos {
        if let Err(motivo) = refazer_um(host, corte, &lista) {
            resultado = Err(motivo);
            break;
        }
    }
    host.end_undo_group();
    host.set_dirty();
    if let Err(motivo) = resultado {
        host.push_error(&format!("{COMANDO_REFAZER}: {motivo}"));
    }
}

/// Recusa do corte cujas barras saíram do lugar de modos diferentes (`Desencontrado`).
fn mensagem_desencontro(nome: &str) -> String {
    format!(
        "as barras do corte {nome} saíram do lugar de modos diferentes (movidas uma a uma, giradas ou \
         copiadas); desfaça, apague as barras soltas ou a cópia inteira (com os textos e o título) ou \
         mova o corte inteiro, e refaça"
    )
}

/// Confere todos os alvos antes de refazer qualquer um: se algum está `Desencontrado`, recusa com a mensagem
/// de cada corte, e nada é gravado nem apagado.
fn confere_desencontro(host: &dyn HostApi, alvos: &[CorteGravado]) -> Result<(), String> {
    let recusados: Vec<String> = alvos
        .iter()
        .filter(|c| matches!(deslocamento_do_corte(host, c), Deslocamento::Desencontrado))
        .map(|c| mensagem_desencontro(&c.nome))
        .collect();
    if recusados.is_empty() {
        Ok(())
    } else {
        Err(recusados.join("; "))
    }
}

/// Refaz um corte. Primeiro recusa se alguma camada `ARM_CORTE_*` estiver travada, e recusa se as barras
/// saíram do lugar de modos diferentes (`Desencontrado`): nada é gravado nem apagado nesses dois casos.
/// Depois, o deslocamento do corte inteiro (`deslocamento_do_corte`): se ele existe, a inserção
/// nova (a gravada mais o deslocamento, com 6 casas) vai para o XRecord antes de apagar. Apaga o corte e o
/// desenha de novo, com os textos movidos na posição deles. Se o desenho for recusado, o XRecord volta à
/// inserção de antes. Só depois do desenho dar certo é que os avisos de deslocamento saem.
fn refazer_um(
    host: &mut dyn HostApi,
    corte: &CorteGravado,
    lista: &ListaDeFerros,
) -> Result<(), String> {
    if let Some(camada) = camada_travada(host) {
        return Err(format!("camada {camada} travada; destrave e refaça"));
    }
    let deslocamento = deslocamento_do_corte(host, corte);
    if matches!(deslocamento, Deslocamento::Desencontrado) {
        return Err(mensagem_desencontro(&corte.nome));
    }
    let delta = match deslocamento {
        Deslocamento::Corte(d) => Some(d),
        Deslocamento::Nenhum | Deslocamento::Desencontrado => None,
    };
    let [dx, dy] = delta.unwrap_or([0.0, 0.0]);
    let [ix, iy] = corte.insercao;
    let atual = CorteGravado {
        insercao: [seis_casas(ix + dx), seis_casas(iy + dy)],
        ..corte.clone()
    };
    let montagem = montar(&atual, lista)?;
    let antes = ler_cortes(host)?;
    if delta.is_some() {
        gravar_insercao(host, &atual)?;
    }
    let movidas = movidas_do_corte(host, &corte.nome, [dx, dy]);
    let entidades =
        entidades_do_corte(&corte.nome, &montagem.desenho, &movidas, &montagem.larguras);
    let desenhado = apagar_do_corte(host, &corte.nome)
        .map(|_| ())
        .and_then(|()| criar_corte(host, entidades, &corte.nome));
    if let Err(motivo) = desenhado {
        if delta.is_some() {
            return Err(match gravar_cortes(host, &antes) {
                Ok(()) => motivo,
                Err(falha) => format!("{motivo}; {falha}"),
            });
        }
        return Err(motivo);
    }
    if delta.is_some() {
        host.push_info(&format!(
            "{COMANDO_REFAZER}: corte {} estava deslocado no desenho; a inserção nova foi gravada",
            corte.nome
        ));
    }
    mensagens_do_corte(host, COMANDO_REFAZER, &corte.nome, "refeito", &montagem);
    let preservadas = movidas
        .keys()
        .filter(|id| montagem.larguras.contains_key(*id))
        .count();
    if preservadas > 0 {
        host.push_info(&format!(
            "{COMANDO_REFAZER}: corte {}: {preservadas} {} mantido{} na posição",
            corte.nome,
            if preservadas == 1 {
                "texto movido"
            } else {
                "textos movidos"
            },
            if preservadas == 1 { "" } else { "s" },
        ));
    }
    let sumidas = movidas.len() - preservadas;
    if sumidas > 0 {
        host.push_info(&format!(
            "{COMANDO_REFAZER}: {sumidas} {} sem chamada correspondente",
            if sumidas == 1 {
                "texto movido"
            } else {
                "textos movidos"
            },
        ));
    }
    Ok(())
}

/// Cria as entidades de um corte refeito, em lotes. Erro se alguma não entrou.
fn criar_corte(
    host: &mut dyn HostApi,
    entidades: Vec<EntityType>,
    nome: &str,
) -> Result<(), String> {
    let total = entidades.len();
    let criadas = criar_em_lotes(host, entidades);
    if criadas == total {
        Ok(())
    } else {
        Err(format!(
            "o desenho recusou {} de {} entidades do corte {nome}",
            total.saturating_sub(criadas),
            total
        ))
    }
}

/// Primeira camada do corte (`ARM_CORTE_BARRAS`, `ARM_CORTE_PONTOS`, `ARM_CORTE_CHAMADAS`) travada no
/// desenho, ou `None`. A trava é `flags.locked` da camada na tabela `layers`; o nome compara sem
/// diferenciar maiúsculas.
fn camada_travada(host: &dyn HostApi) -> Option<&'static str> {
    [
        camada_corte("barras"),
        camada_corte("pontos"),
        camada_corte("chamadas"),
    ]
    .into_iter()
    .find(|nome| {
        host.document()
            .layers
            .iter()
            .any(|c| c.flags.locked && c.name.eq_ignore_ascii_case(nome))
    })
}

/// O que o refazer faz com o corte, conforme o que o usuário moveu.
#[derive(Debug, Clone, Copy)]
enum Deslocamento {
    /// Nada saiu do lugar: o corte fica na inserção gravada.
    Nenhum,
    /// O corte inteiro saiu deste Δ: a inserção nova é a gravada mais Δ.
    Corte([f64; 2]),
    /// As barras andaram de modos diferentes: o refazer recusa o corte, sem gravar nem apagar nada.
    Desencontrado,
}

/// Deslocamento do corte inteiro, pelas barras (XDATA versão 2, com a posição de origem). Cada barra dá
/// o seu desvio (atual menos origem). Se todas ficam a 0,1 mm (no plano) da primeira, Δ é essa primeira
/// (ou `Nenhum`, se ela não passa de 0,1 mm). Se alguma sai de 0,1 mm dela, `Desencontrado`. Sem barra
/// legível (corte sem barras ou desenho de antes da versão 2), vale a regra do título
/// (`deslocamento_pelo_titulo`).
fn deslocamento_do_corte(host: &dyn HostApi, corte: &CorteGravado) -> Deslocamento {
    let desvios = desvios_das_barras(host, &corte.nome);
    let Some(&primeiro) = desvios.first() else {
        return match deslocamento_pelo_titulo(host, corte) {
            Some(d) => Deslocamento::Corte(d),
            None => Deslocamento::Nenhum,
        };
    };
    if desvios.iter().any(|d| fora(*d, primeiro)) {
        return Deslocamento::Desencontrado;
    }
    let [px, py] = primeiro;
    if px.hypot(py) <= tol::COMPRIMENTO {
        Deslocamento::Nenhum
    } else {
        Deslocamento::Corte(primeiro)
    }
}

/// Desvio (posição atual menos a origem gravada) de cada barra do corte `nome` com carimbo versão 2 legível.
fn desvios_das_barras(host: &dyn HostApi, nome: &str) -> Vec<[f64; 2]> {
    host.document()
        .entities()
        .filter_map(|ent| {
            let atual = posicao_da_barra(ent)?;
            let r = host.read_record(ent.common().handle, APP_XDATA)?;
            let origem = origem_do_carimbo_geometria(r, nome)?;
            Some(desvio(atual, origem))
        })
        .collect()
}

/// Regra antiga (I4), para corte sem barras legíveis: Δt é o título atual menos a posição padrão. Se Δt não
/// passa de 0,1 mm, ou se não há título, não há deslocamento. Senão, Δ = Δt quando o corte não tem textos
/// de chamada ou quando pelo menos a metade deles também saiu de Δt. Caso contrário o usuário moveu só o
/// título: ele volta ao lugar, e nada se desloca.
fn deslocamento_pelo_titulo(host: &dyn HostApi, corte: &CorteGravado) -> Option<[f64; 2]> {
    let [tx, ty] = deslocamento_do_titulo(host, corte)?;
    if tx.hypot(ty) <= tol::COMPRIMENTO {
        return None;
    }
    let textos = textos_do_corte(host, &corte.nome);
    let acompanham = textos
        .iter()
        .filter(|(_, pos, orig)| !fora(desvio(*pos, *orig), [tx, ty]))
        .count();
    (textos.is_empty() || 2 * acompanham >= textos.len()).then_some([tx, ty])
}

/// Desvio de um texto: a posição atual menos a padrão gravada no XDATA.
fn desvio(pos: [f64; 2], orig: [f64; 2]) -> [f64; 2] {
    [pos[0] - orig[0], pos[1] - orig[1]]
}

/// `true` se o desvio sai de `delta` por mais de 0,1 mm (distância no plano, não por eixo).
fn fora(desvio: [f64; 2], delta: [f64; 2]) -> bool {
    (desvio[0] - delta[0]).hypot(desvio[1] - delta[1]) > tol::COMPRIMENTO
}

/// Deslocamento do título: a posição atual do título `CORTE <nome>` menos a padrão, que sai da inserção
/// gravada. `None` se o título não existe (foi apagado).
fn deslocamento_do_titulo(host: &dyn HostApi, corte: &CorteGravado) -> Option<[f64; 2]> {
    let [px, py] = titulo_padrao(corte.insercao, corte.escala);
    host.document().entities().find_map(|ent| {
        let EntityType::Text(t) = ent else {
            return None;
        };
        let r = host.read_record(ent.common().handle, APP_XDATA)?;
        let (Some(XDataValue::String(classe)), Some(XDataValue::String(n))) =
            (r.values.first(), r.values.get(2))
        else {
            return None;
        };
        (classe == CLASSE_CORTE && n == corte.nome.as_str())
            .then_some([t.insertion_point.x - px, t.insertion_point.y - py])
    })
}

/// Posição padrão do título de um corte com esta inserção e escala: a conta de `desenhar_corte`, sem
/// desenhar nada.
fn titulo_padrao(insercao: [f64; 2], escala: f64) -> [f64; 2] {
    desenhar_corte(&[], &[], insercao, escala, "").titulo.0
}

/// Troca a inserção de um corte gravado e regrava o XRecord `ARMADURA_CORTES`.
fn gravar_insercao(host: &mut dyn HostApi, corte: &CorteGravado) -> Result<(), String> {
    let mut cortes = ler_cortes(host)?;
    for c in cortes.iter_mut().filter(|c| c.nome == corte.nome) {
        c.insercao = corte.insercao;
    }
    gravar_cortes(host, &cortes)
}

/// Textos de chamada do corte `nome` (XDATA `ARMADURA_CORTE_TEXTO`): id, posição atual e posição padrão
/// gravada. Texto sem XDATA legível não entra.
fn textos_do_corte(host: &dyn HostApi, nome: &str) -> Vec<(String, [f64; 2], [f64; 2])> {
    let mut saida = Vec::new();
    for ent in host.document().entities() {
        let EntityType::Text(t) = ent else {
            continue;
        };
        let Some(r) = host.read_record(ent.common().handle, APP_XDATA) else {
            continue;
        };
        let (
            Some(XDataValue::String(classe)),
            Some(XDataValue::String(n)),
            Some(XDataValue::String(id)),
            Some(XDataValue::String(ox)),
            Some(XDataValue::String(oy)),
        ) = (
            r.values.first(),
            r.values.get(2),
            r.values.get(3),
            r.values.get(4),
            r.values.get(5),
        )
        else {
            continue;
        };
        if classe != CLASSE_CORTE_TEXTO || n != nome {
            continue;
        }
        let (Ok(ox), Ok(oy)) = (ox.parse::<f64>(), oy.parse::<f64>()) else {
            continue;
        };
        saida.push((
            id.clone(),
            [t.insertion_point.x, t.insertion_point.y],
            [ox, oy],
        ));
    }
    saida
}

/// `true` se o texto foi movido pelo usuário: o desvio sai de `delta` por mais de 0,1 mm E o próprio
/// desvio passa de 0,1 mm. Texto que ninguém tocou (desvio ≈ 0) acompanha o corte e não conta.
fn movido(desvio: [f64; 2], delta: [f64; 2]) -> bool {
    fora(desvio, delta) && desvio[0].hypot(desvio[1]) > tol::COMPRIMENTO
}

/// Textos de chamada do corte `nome` que o usuário moveu: id → posição atual. Um texto conta como movido
/// se `movido` (desvio fora do deslocamento do corte, e desvio não nulo).
fn movidas_do_corte(host: &dyn HostApi, nome: &str, delta: [f64; 2]) -> BTreeMap<String, [f64; 2]> {
    textos_do_corte(host, nome)
        .into_iter()
        .filter(|(_, pos, orig)| movido(desvio(*pos, *orig), delta))
        .map(|(id, pos, _)| (id, pos))
        .collect()
}

/// Apaga todas as entidades do corte `nome` (XDATA `ARMADURA_CORTE` ou `ARMADURA_CORTE_TEXTO`), em
/// lotes. Devolve quantas apagou.
fn apagar_do_corte(host: &mut dyn HostApi, nome: &str) -> Result<usize, String> {
    let velhas: Vec<Handle> = host
        .document()
        .entities()
        .map(|e| e.common().handle)
        .filter(|h| e_do_corte(host, *h, nome))
        .collect();
    for lote in velhas.chunks(LOTE) {
        let resultado = host.remove_entities(lote.to_vec());
        if resultado.len() != lote.len() || resultado.iter().any(|ok| !*ok) {
            return Err(format!(
                "não foi possível apagar o corte {nome} (camada travada?)"
            ));
        }
    }
    Ok(velhas.len())
}

fn e_do_corte(host: &dyn HostApi, handle: Handle, nome: &str) -> bool {
    host.read_record(handle, APP_XDATA).is_some_and(|r| {
        matches!(
            (r.values.first(), r.values.get(2)),
            (Some(XDataValue::String(classe)), Some(XDataValue::String(n)))
                if (classe == CLASSE_CORTE || classe == CLASSE_CORTE_TEXTO) && n == nome
        )
    })
}

/// Lista de armaduras (XRecord `ARMADURAS`), com a mensagem pedida quando ela não existe.
fn ler_lista(host: &dyn HostApi) -> Result<ListaDeFerros, String> {
    let entradas = host.read_xrecord(DICIONARIO, NOME_XRECORD).map_err(|_| {
        "nenhuma lista de armaduras no desenho; importe o IFC com TRS_ARMADURAIFC".to_owned()
    })?;
    armaduras::entradas_para_lista(&entradas)
}

/// Cortes gravados. Sem o XRecord, é lista vazia.
fn ler_cortes(host: &dyn HostApi) -> Result<Vec<CorteGravado>, String> {
    match host.read_xrecord(DICIONARIO, NOME_CORTES) {
        Ok(entradas) => entradas_para_cortes(&entradas),
        Err(_) => Ok(Vec::new()),
    }
}

fn gravar_cortes(host: &mut dyn HostApi, cortes: &[CorteGravado]) -> Result<(), String> {
    let entradas = cortes_para_entradas(cortes);
    let gravado = if host.read_xrecord(DICIONARIO, NOME_CORTES).is_ok() {
        host.update_xrecord(DICIONARIO, NOME_CORTES, entradas)
    } else {
        host.create_xrecord(DICIONARIO, NOME_CORTES, entradas)
    };
    gravado
        .map(|_| ())
        .map_err(|e| format!("não gravou o XRecord de cortes: {e}"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use std::sync::Mutex as TravaMutex;

    use ocs_plugin_api::host::document::entities::BoundaryEdge;
    use ocs_plugin_api::host::document::types::Vector3;
    use ocs_plugin_api::host::{XRecordEntry, XRecordValue};

    use super::*;
    use crate::armadura_corte::{carimbo_corte, origem_do_carimbo_geometria, posicao_da_barra};
    use crate::armaduras::lista_para_entradas;
    use crate::teste_host::FakeHost;
    use aco_lista::corte::EstiloChamada;

    /// Os testes que passam pelos passos usam `PENDENTE` e `PENDENTE_REFAZER` (estado global): uma
    /// trava compartilhada deixa um por vez.
    static TRAVA_PENDENTES: TravaMutex<()> = TravaMutex::new(());

    fn trava() -> std::sync::MutexGuard<'static, ()> {
        TRAVA_PENDENTES
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Lista do sintético de eixo (`aco_lista/tests/dados/eixos_sintetico.ifc`).
    fn lista_sintetica() -> ListaDeFerros {
        let caminho = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../aco_lista/tests/dados/eixos_sintetico.ifc"
        );
        let texto = std::fs::read_to_string(caminho).expect("IFC sintético");
        aco_lista::ler_ifc_armaduras(&texto).expect("lista do sintético")
    }

    fn host_com(lista: &ListaDeFerros) -> FakeHost {
        let mut host = FakeHost::default();
        host.xrecords
            .insert(NOME_XRECORD.to_owned(), lista_para_entradas(lista));
        host
    }

    fn campos(nome: &str, vertical: bool) -> CamposCorte {
        CamposCorte {
            nome: nome.into(),
            vertical,
            profundidade: "0,5".into(),
            cota_planta: "0".into(),
            cota_min: String::new(),
            cota_max: String::new(),
            escala: "50".into(),
            completa: false,
        }
    }

    fn pedido_vertical(nome: &str) -> Pedido {
        Pedido {
            a: [10.5, 15.0, 0.0],
            b: [10.5, 25.0, 0.0],
            campos: Some(campos(nome, true)),
            insercao: Some([0.0, 0.0]),
        }
    }

    fn contar<F: Fn(&EntityType) -> bool>(host: &FakeHost, f: F) -> usize {
        host.doc.entities().filter(|e| f(e)).count()
    }

    fn hachuras(host: &FakeHost) -> usize {
        contar(host, |e| matches!(e, EntityType::Hatch(_)))
    }

    fn textos(host: &FakeHost) -> usize {
        contar(host, |e| matches!(e, EntityType::Text(_)))
    }

    fn corte_gravado(host: &FakeHost) -> Vec<CorteGravado> {
        let entradas = host
            .xrecords
            .get("ARMADURA_CORTES")
            .expect("XRecord de cortes");
        entradas_para_cortes(entradas).expect("cortes lidos")
    }

    /// Pontos cortados e chamadas que a biblioteca dá para o mesmo corte vertical.
    fn esperado_vertical(lista: &ListaDeFerros, p: &Pedido) -> (usize, usize) {
        let corte = validar_campos(
            p.campos.as_ref().expect("campos"),
            p.a,
            p.b,
            p.insercao.expect("inserção"),
        )
        .expect("validado");
        let m = montar(&corte, lista).expect("montagem");
        (m.desenho.pontos.len(), m.desenho.chamadas.len())
    }

    #[test]
    fn executor_sintetico_vertical_bate_com_a_biblioteca() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        let p = pedido_vertical("A");
        let (pontos, chamadas) = esperado_vertical(&lista, &p);
        assert!(pontos > 0, "a linha de corte tem de cortar barras");
        executar_corte_com(&mut host, &p);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(hachuras(&host), pontos, "um Hatch por ponto cortado");
        assert_eq!(textos(&host), chamadas + 1, "chamadas mais o título");
        let gravados = corte_gravado(&host);
        assert_eq!(gravados.len(), 1);
        assert_eq!(gravados[0].nome, "A");
        assert!(
            host.infos
                .iter()
                .any(|m| m == &format!("TRS_ARMADURACORTE: corte A desenhado: {chamadas} chamadas, {pontos} pontos cortados")),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn xrecord_tem_uma_linha_k_por_corte() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("A"));
        let entradas = host.xrecords.get("ARMADURA_CORTES").expect("XRecord");
        assert_eq!(entradas.len(), 2, "esquema e uma linha");
        assert!(matches!(entradas[0].value, XRecordValue::Int16(1)));
        assert_eq!(entradas[0].code, 70);
        let XRecordValue::String(linha) = &entradas[1].value else {
            panic!("linha de corte")
        };
        assert!(linha.starts_with("K|A|V|"), "{linha}");
        assert_eq!(entradas[1].code, 1);
        // Um segundo corte acrescenta uma linha, sem mexer no primeiro.
        executar_corte_com(
            &mut host,
            &Pedido {
                campos: Some(campos("B", true)),
                ..pedido_vertical("B")
            },
        );
        assert_eq!(
            host.xrecords.get("ARMADURA_CORTES").expect("XRecord").len(),
            3
        );
    }

    #[test]
    fn nome_repetido_da_erro_e_nao_muda_nada() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("A"));
        let antes = host.doc.entities().count();
        executar_corte_com(&mut host, &pedido_vertical("A"));
        assert!(
            host.erros
                .iter()
                .any(|e| e.contains("já existe") && e.contains("TRS_ARMADURACORTEREFAZER")),
            "{:?}",
            host.erros
        );
        assert_eq!(host.doc.entities().count(), antes);
    }

    #[test]
    fn janela_sem_area_da_erro_sem_criar() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        let p = Pedido {
            a: [0.0, 0.0, 3.0],
            b: [5.0, 0.0005, 3.0],
            campos: Some(CamposCorte {
                vertical: false,
                cota_planta: "3".into(),
                ..campos("P", false)
            }),
            insercao: Some([0.0, 0.0]),
        };
        executar_corte_com(&mut host, &p);
        assert!(
            host.erros.iter().any(|e| e.contains("janela sem área")),
            "{:?}",
            host.erros
        );
        assert_eq!(host.doc.entities().count(), 0);
        assert!(host.sequencia.is_empty(), "nenhum grupo de desfazer");
    }

    #[test]
    fn cota_so_de_um_lado_da_erro_sem_criar() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        let mut p = pedido_vertical("A");
        p.campos = Some(CamposCorte {
            cota_min: "-1".into(),
            ..campos("A", true)
        });
        executar_corte_com(&mut host, &p);
        assert!(
            host.erros.iter().any(|e| e.contains("duas cotas")),
            "{:?}",
            host.erros
        );
        assert_eq!(host.doc.entities().count(), 0);
    }

    #[test]
    fn corte_sem_barras_grava_so_o_titulo_com_aviso() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        // Linha longe de todo o eixo: nenhuma barra cortada.
        let p = Pedido {
            a: [5000.0, -1000.0, 0.0],
            b: [5000.0, 1000.0, 0.0],
            campos: Some(campos("Z", true)),
            insercao: Some([10.0, 20.0]),
        };
        executar_corte_com(&mut host, &p);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            host.infos
                .iter()
                .any(|m| m == "TRS_ARMADURACORTE: nenhuma barra no corte Z"),
            "{:?}",
            host.infos
        );
        assert_eq!(textos(&host), 1, "só o título");
        assert_eq!(hachuras(&host), 0);
        assert_eq!(corte_gravado(&host).len(), 1, "grava mesmo sem barras");
        assert!(host.sujo, "uma entidade já muda o desenho");
    }

    #[test]
    fn grupo_de_desfazer_abre_e_fecha_uma_vez_e_marca_sujo() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("A"));
        assert!(
            host.sequencia
                .first()
                .is_some_and(|s| s.starts_with("begin:"))
        );
        assert_eq!(host.sequencia.last().map(String::as_str), Some("end"));
        assert_eq!(
            host.sequencia
                .iter()
                .filter(|s| s.starts_with("begin:"))
                .count(),
            1
        );
        assert_eq!(host.sequencia.iter().filter(|s| *s == "end").count(), 1);
        assert!(host.sujo);
    }

    #[test]
    fn recusa_do_desenho_da_erro_e_nao_grava_o_xrecord() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        host.recusa_a_partir_de = Some(3);
        executar_corte_com(&mut host, &pedido_vertical("A"));
        assert!(
            host.erros.iter().any(|e| e.contains("o desenho recusou")),
            "{:?}",
            host.erros
        );
        assert!(!host.xrecords.contains_key("ARMADURA_CORTES"));
        assert_eq!(host.sequencia.last().map(String::as_str), Some("end"));
    }

    #[test]
    fn sem_lista_no_desenho_pede_o_ifc_e_nao_abre_a_janela() {
        let mut host = FakeHost::default();
        despachar(&mut host);
        assert!(
            host.erros
                .iter()
                .any(|e| e.contains("importe o IFC com TRS_ARMADURAIFC")),
            "{:?}",
            host.erros
        );
        assert_eq!(host.janelas, 0);
    }

    #[test]
    fn pedido_incompleto_e_erro_interno() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        let p = Pedido {
            a: [0.0; 3],
            b: [1.0, 0.0, 0.0],
            campos: None,
            insercao: None,
        };
        executar_corte_com(&mut host, &p);
        assert!(
            host.erros.iter().any(|e| e.contains("pedido incompleto")),
            "{:?}",
            host.erros
        );
    }

    #[test]
    fn fluxo_completo_pelos_passos_ate_o_desenho() {
        let _t = trava();
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        despachar(&mut host);
        assert_eq!(host.janelas, 1);
        let mut passo = host.janela_aberta.take().expect("pontos");
        assert!(passo.prompt().starts_with("Ponto A"));
        assert!(matches!(
            passo.on_point([10.5, 15.0, 0.0]),
            CommandStep::NeedPoint
        ));
        let previa = passo.on_cursor_move([10.5, 20.0, 0.0]);
        assert_eq!(previa.len(), 1, "prévia de A ao cursor");
        let passo_b = passo.on_point([10.5, 25.0, 0.0]);
        assert!(matches!(passo_b, CommandStep::Dispatch(ref c) if c == COMANDO_JANELA));

        despachar_janela(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let mut janela = host.janela_aberta.take().expect("janela de campos");
        assert!(janela.modal_dialog().is_some());
        let mut mapa = HashMap::new();
        mapa.insert(ID_NOME.to_owned(), DialogValue::Text("A".to_owned()));
        mapa.insert(
            ID_TIPO.to_owned(),
            DialogValue::Choice {
                index: 0,
                text: "Vertical (linha A-B)".into(),
            },
        );
        mapa.insert(
            ID_PROFUNDIDADE.to_owned(),
            DialogValue::Text("0,5".to_owned()),
        );
        mapa.insert(ID_COTA_PLANTA.to_owned(), DialogValue::Text("0".to_owned()));
        mapa.insert(ID_COTA_MIN.to_owned(), DialogValue::Text(String::new()));
        mapa.insert(ID_COTA_MAX.to_owned(), DialogValue::Text(String::new()));
        mapa.insert(ID_ESCALA.to_owned(), DialogValue::Text("50".to_owned()));
        mapa.insert(
            ID_CHAMADA.to_owned(),
            DialogValue::Choice {
                index: 0,
                text: "Curta".into(),
            },
        );
        let passo = janela.on_dialog_response(DialogResponse::Submitted(mapa));
        assert!(matches!(passo, CommandStep::Dispatch(ref c) if c == COMANDO_INSERIR));

        despachar_inserir(&mut host);
        let mut ins = host.janela_aberta.take().expect("inserção");
        let passo = ins.on_point([10.0, 20.0, 0.0]);
        assert!(matches!(passo, CommandStep::Dispatch(ref c) if c == COMANDO_EXECUTAR));

        executar(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(hachuras(&host) > 0);
        assert!(
            corte_gravado(&host)
                .iter()
                .any(|c| c.nome == "A" && perto2(c.insercao, [10.0, 20.0]))
        );
        assert!(
            corte_gravado(&host)
                .iter()
                .all(|c| c.estilo == EstiloChamada::Curta),
            "chamada curta"
        );
        assert!(host.sujo);
    }

    #[test]
    fn executar_sem_pedido_e_erro_interno() {
        let _t = trava();
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        if let Ok(mut g) = PENDENTE.lock() {
            *g = None;
        }
        executar(&mut host);
        assert!(
            host.erros.iter().any(|e| e.contains("é interno")),
            "{:?}",
            host.erros
        );
    }

    #[test]
    fn pedido_vencido_nao_desenha_no_passo_final() {
        let _t = trava();
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        guardar(pedido_vertical("A"));
        // Simula um passo guardado há mais de 10 s.
        if let Ok(mut g) = PENDENTE.lock()
            && let Some((instante, _)) = g.as_mut()
        {
            *instante = Instant::now() - std::time::Duration::from_secs(11);
        }
        executar(&mut host);
        assert!(
            host.erros.iter().any(|e| e.contains("venceu")),
            "{:?}",
            host.erros
        );
        assert_eq!(host.doc.entities().count(), 0);
    }

    #[test]
    fn refazer_sem_cortes_nao_abre_a_janela() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        despachar_refazer(&mut host);
        assert!(
            host.erros
                .iter()
                .any(|e| e.contains("nenhum corte gravado")),
            "{:?}",
            host.erros
        );
        assert_eq!(host.janelas, 0);
    }

    #[test]
    fn janela_de_refazer_lista_os_cortes_e_todos_e_despacha() {
        let _t = trava();
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("A"));
        executar_corte_com(
            &mut host,
            &Pedido {
                campos: Some(campos("B", true)),
                ..pedido_vertical("B")
            },
        );
        despachar_refazer(&mut host);
        assert_eq!(host.janelas, 1);
        let mut janela = host.janela_aberta.take().expect("janela de refazer");
        let controle = janela.modal_dialog().expect("janela");
        assert_eq!(controle.title, "TRSul: refazer corte de armaduras");
        let mut mapa = HashMap::new();
        mapa.insert(
            ID_CORTE.to_owned(),
            DialogValue::Choice {
                index: 1,
                text: "B".into(),
            },
        );
        let passo = janela.on_dialog_response(DialogResponse::Submitted(mapa));
        assert!(matches!(passo, CommandStep::Dispatch(ref c) if c == COMANDO_REFAZER_EXECUTAR));
        let guardado = PENDENTE_REFAZER.lock().expect("trava").take();
        assert_eq!(guardado.map(|(_, e)| e), Some("B".to_owned()));
    }

    /// Move o texto de chamada `valor` para `(x, y)`, como o usuário faria no desenho.
    fn mover_texto(host: &mut FakeHost, valor: &str, x: f64, y: f64) {
        for ent in host.doc.entities_mut() {
            if let EntityType::Text(t) = ent
                && t.value == valor
            {
                t.insertion_point = Vector3::new(x, y, 0.0);
            }
        }
    }

    fn texto_em(host: &FakeHost, valor: &str) -> [f64; 2] {
        let t = host
            .doc
            .entities()
            .find_map(|e| match e {
                EntityType::Text(t) if t.value == valor => Some(t),
                _ => None,
            })
            .expect("texto");
        [t.insertion_point.x, t.insertion_point.y]
    }

    #[test]
    fn refazer_preserva_o_texto_movido_e_a_linha_segue_a_ponta() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("A"));
        let p = pedido_vertical("A");
        let (_, chamadas) = esperado_vertical(&lista, &p);
        assert!(chamadas >= 2, "precisa de mais de uma chamada");
        // Texto da 1ª chamada: ponto padrão, e o id dele.
        let rotulos: Vec<String> = host
            .doc
            .entities()
            .filter_map(|e| match e {
                EntityType::Text(t) if t.value.contains('N') && !t.value.starts_with("CORTE") => {
                    Some(t.value.clone())
                }
                _ => None,
            })
            .collect();
        let alvo = rotulos.first().expect("uma chamada").clone();
        let antes: Vec<(String, [f64; 2])> = rotulos
            .iter()
            .map(|r| (r.clone(), texto_em(&host, r)))
            .collect();
        mover_texto(&mut host, &alvo, 4000.0, 4000.0);
        let escolha = "A";
        let agora = Instant::now();
        executar_refazer_com(&mut host, escolha, agora, agora);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            host.infos
                .iter()
                .any(|m| m.contains("1 texto movido mantido na posição")),
            "{:?}",
            host.infos
        );
        assert!(
            perto2(texto_em(&host, &alvo), [4000.0, 4000.0]),
            "o texto movido continua na posição do usuário"
        );
        for (r, pos) in antes.iter().filter(|(r, _)| *r != alvo) {
            assert!(perto2(texto_em(&host, r), *pos), "{r} não foi movido");
        }
        assert_eq!(textos(&host), chamadas + 1, "sem duplicar");
        assert!(
            !host.infos.iter().any(|m| m.contains("sem chamada")),
            "nenhum texto sumiu: {:?}",
            host.infos
        );
    }

    fn perto2(a: [f64; 2], b: [f64; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9
    }

    #[test]
    fn refazer_sem_mexer_deixa_o_desenho_igual() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("A"));
        let antes: Vec<[f64; 2]> = host
            .doc
            .entities()
            .filter_map(|e| match e {
                EntityType::Text(t) => Some([t.insertion_point.x, t.insertion_point.y]),
                _ => None,
            })
            .collect();
        let agora = Instant::now();
        executar_refazer_com(&mut host, "Todos", agora, agora);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            !host
                .infos
                .iter()
                .any(|m| m.contains("mantido") || m.contains("sem chamada")),
            "nada movido, nada a dizer: {:?}",
            host.infos
        );
        let depois: Vec<[f64; 2]> = host
            .doc
            .entities()
            .filter_map(|e| match e {
                EntityType::Text(t) => Some([t.insertion_point.x, t.insertion_point.y]),
                _ => None,
            })
            .collect();
        assert_eq!(antes.len(), depois.len());
        for (a, b) in antes.iter().zip(&depois) {
            assert!(perto2(*a, *b));
        }
    }

    #[test]
    fn refazer_conta_texto_movido_que_nao_tem_chamada() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("A"));
        let alvo = host
            .doc
            .entities()
            .find_map(|e| match e {
                EntityType::Text(t) if t.value.contains('N') && !t.value.starts_with("CORTE") => {
                    Some((e.common().handle, t.value.clone()))
                }
                _ => None,
            })
            .expect("chamada");
        // O texto ganha um id que o corte não tem mais, e foi movido.
        let mut registro = host.read_record(alvo.0, APP_XDATA).cloned().expect("XDATA");
        registro.values[3] = XDataValue::String("N99_9".into());
        host.carimbos
            .insert((alvo.0, APP_XDATA.to_owned()), registro);
        mover_texto(&mut host, &alvo.1, 4000.0, 4000.0);
        let agora = Instant::now();
        executar_refazer_com(&mut host, "A", agora, agora);
        assert!(
            host.infos
                .iter()
                .any(|m| m == "TRS_ARMADURACORTEREFAZER: 1 texto movido sem chamada correspondente"),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn refazer_com_falha_ao_apagar_nao_cria_nada() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("A"));
        let antes = host.doc.entities().count();
        host.falha_remocao = true;
        let agora = Instant::now();
        executar_refazer_com(&mut host, "A", agora, agora);
        assert!(
            host.erros
                .iter()
                .any(|e| e.contains("não foi possível apagar")),
            "{:?}",
            host.erros
        );
        assert_eq!(host.doc.entities().count(), antes);
        assert_eq!(host.sequencia.last().map(String::as_str), Some("end"));
    }

    #[test]
    fn refazer_de_corte_inexistente_da_erro() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("A"));
        let agora = Instant::now();
        executar_refazer_com(&mut host, "Q", agora, agora);
        assert!(
            host.erros.iter().any(|e| e.contains("«Q» não existe")),
            "{:?}",
            host.erros
        );
    }

    #[test]
    fn refazer_vencido_nao_refaz() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("A"));
        let antes = host.doc.entities().count();
        let t = Instant::now();
        executar_refazer_com(&mut host, "A", t, t + std::time::Duration::from_secs(11));
        assert!(
            host.erros.iter().any(|e| e.contains("venceu")),
            "{:?}",
            host.erros
        );
        assert_eq!(host.doc.entities().count(), antes);
    }

    /// Valor padrão de um controle de texto da janela, pelo id.
    fn padrao_do_controle(def: &DialogDef, id: &str) -> Option<String> {
        def.rows
            .iter()
            .flat_map(|r| r.controls.iter())
            .find_map(|c| match c {
                DialogControl::Text { id: i, default, .. } if i == id => Some(default.clone()),
                _ => None,
            })
    }

    /// Rótulo da primeira chamada (texto com N, que não é o título).
    fn primeira_chamada(host: &FakeHost) -> String {
        host.doc
            .entities()
            .find_map(|e| match e {
                EntityType::Text(t) if t.value.contains('N') && !t.value.starts_with("CORTE") => {
                    Some(t.value.clone())
                }
                _ => None,
            })
            .expect("chamada")
    }

    #[test]
    fn gravar_o_segundo_corte_atualiza_o_xrecord() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("A"));
        executar_corte_com(
            &mut host,
            &Pedido {
                campos: Some(campos("B", true)),
                ..pedido_vertical("B")
            },
        );
        assert_eq!(corte_gravado(&host).len(), 2);
        assert!(
            host.eventos
                .iter()
                .any(|e| e == "update_xrecord:ARMADURA_CORTES")
        );
        assert!(
            host.eventos
                .iter()
                .any(|e| e == "create_xrecord:ARMADURA_CORTES")
        );
    }

    #[test]
    fn janela_abre_com_os_padroes_e_a_cota_z_do_ponto_a() {
        let _t = trava();
        let mut host = host_com(&lista_sintetica());
        guardar(Pedido {
            a: [10.5, 15.0, 3.0],
            b: [10.5, 25.0, 3.0],
            campos: None,
            insercao: None,
        });
        despachar_janela(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let janela = host.janela_aberta.take().expect("janela de campos");
        let def = janela.modal_dialog().expect("janela");
        assert_eq!(
            padrao_do_controle(&def, ID_COTA_PLANTA).as_deref(),
            Some("3,000")
        );
        assert_eq!(
            padrao_do_controle(&def, ID_PROFUNDIDADE).as_deref(),
            Some("0,5")
        );
        assert_eq!(padrao_do_controle(&def, ID_ESCALA).as_deref(), Some("50"));
        assert_eq!(padrao_do_controle(&def, ID_NOME).as_deref(), Some("A"));
    }

    #[test]
    fn previa_so_aparece_depois_do_ponto_a() {
        let mut passo = PontosCorte::default();
        assert!(passo.on_cursor_move([1.0, 2.0, 0.0]).is_empty());
        passo.on_point([0.0, 0.0, 0.0]);
        assert_eq!(passo.on_cursor_move([1.0, 2.0, 0.0]).len(), 1);
    }

    #[test]
    fn passo_de_inserir_renova_a_hora_do_pedido() {
        let _t = trava();
        guardar(Pedido {
            a: [10.5, 15.0, 0.0],
            b: [10.5, 25.0, 0.0],
            campos: Some(campos("A", true)),
            insercao: None,
        });
        // O pedido foi guardado há 11 s: o passo de inserção renova a hora, e o desenho sai.
        if let Ok(mut g) = PENDENTE.lock()
            && let Some((instante, _)) = g.as_mut()
        {
            *instante = Instant::now() - std::time::Duration::from_secs(11);
        }
        let passo = InserirCorte.on_point([10.0, 20.0, 0.0]);
        assert!(matches!(passo, CommandStep::Dispatch(ref c) if c == COMANDO_EXECUTAR));
        let mut host = host_com(&lista_sintetica());
        executar(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(hachuras(&host) > 0);
    }

    #[test]
    fn refazer_duas_vezes_mantem_o_texto_movido() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("A"));
        let alvo = primeira_chamada(&host);
        mover_texto(&mut host, &alvo, 4000.0, 4000.0);
        let agora = Instant::now();
        executar_refazer_com(&mut host, "A", agora, agora);
        executar_refazer_com(&mut host, "A", agora, agora);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            perto2(texto_em(&host, &alvo), [4000.0, 4000.0]),
            "segundo refazer mantém"
        );
    }

    #[test]
    fn refazer_de_um_corte_nao_mexe_no_outro() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("A"));
        executar_corte_com(
            &mut host,
            &Pedido {
                campos: Some(campos("B", true)),
                ..pedido_vertical("B")
            },
        );
        let total_antes = textos(&host);
        let hach_antes = hachuras(&host);
        let agora = Instant::now();
        executar_refazer_com(&mut host, "B", agora, agora);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(textos(&host), total_antes, "B refeito, A intacto");
        assert_eq!(hachuras(&host), hach_antes);
        let titulos: Vec<String> = host
            .doc
            .entities()
            .filter_map(|e| match e {
                EntityType::Text(t) if t.value.starts_with("CORTE") => Some(t.value.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(titulos, vec!["CORTE A".to_owned(), "CORTE B".to_owned()]);
    }

    #[test]
    fn refazer_com_recusa_do_desenho_da_erro() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("A"));
        host.recusa_a_partir_de = Some(host.pedidas + 1);
        let agora = Instant::now();
        executar_refazer_com(&mut host, "A", agora, agora);
        assert!(
            host.erros.iter().any(|e| e.contains("o desenho recusou")),
            "{:?}",
            host.erros
        );
    }

    #[test]
    fn inserir_sem_campos_da_erro_interno_e_nao_abre() {
        let _t = trava();
        guardar(Pedido {
            a: [10.5, 15.0, 0.0],
            b: [10.5, 25.0, 0.0],
            campos: None,
            insercao: None,
        });
        let mut host = host_com(&lista_sintetica());
        despachar_inserir(&mut host);
        assert!(
            host.erros.iter().any(|e| e.contains("é interno")),
            "{:?}",
            host.erros
        );
        assert_eq!(host.janelas, 0);
    }

    #[test]
    fn janela_abre_com_vertical_como_tipo_padrao() {
        let _t = trava();
        let mut host = host_com(&lista_sintetica());
        guardar(Pedido {
            a: [10.5, 15.0, 3.0],
            b: [10.5, 25.0, 3.0],
            campos: None,
            insercao: None,
        });
        despachar_janela(&mut host);
        let janela = host.janela_aberta.take().expect("janela");
        let def = janela.modal_dialog().expect("janela");
        let tipo = def
            .rows
            .iter()
            .flat_map(|r| r.controls.iter())
            .find_map(|c| match c {
                DialogControl::Choice {
                    id, default_index, ..
                } if id == ID_TIPO => Some(*default_index),
                _ => None,
            });
        assert_eq!(tipo, Some(0), "vertical é o tipo padrão");
    }

    /// Handle do texto de chamada `id` do corte `nome` (XDATA `ARMADURA_CORTE_TEXTO`).
    fn texto_do_corte(host: &FakeHost, nome: &str, id: &str) -> Option<Handle> {
        host.doc.entities().find_map(|e| {
            let EntityType::Text(_) = e else {
                return None;
            };
            let r = host.read_record(e.common().handle, APP_XDATA)?;
            let (
                Some(XDataValue::String(classe)),
                Some(XDataValue::String(n)),
                Some(XDataValue::String(i)),
            ) = (r.values.first(), r.values.get(2), r.values.get(3))
            else {
                return None;
            };
            (classe == CLASSE_CORTE_TEXTO && n == nome && i == id).then(|| e.common().handle)
        })
    }

    /// Id da primeira chamada do corte `nome`.
    fn primeira_id(host: &FakeHost, nome: &str) -> String {
        host.doc
            .entities()
            .find_map(|e| {
                let r = host.read_record(e.common().handle, APP_XDATA)?;
                let (
                    Some(XDataValue::String(classe)),
                    Some(XDataValue::String(n)),
                    Some(XDataValue::String(i)),
                ) = (r.values.first(), r.values.get(2), r.values.get(3))
                else {
                    return None;
                };
                (classe == CLASSE_CORTE_TEXTO && n == nome).then(|| i.clone())
            })
            .expect("uma chamada")
    }

    fn pos_do_texto(host: &FakeHost, h: Handle) -> [f64; 2] {
        host.doc
            .entities()
            .find_map(|e| match e {
                EntityType::Text(t) if e.common().handle == h => {
                    Some([t.insertion_point.x, t.insertion_point.y])
                }
                _ => None,
            })
            .expect("texto")
    }

    /// Move o texto `h` para `(x, y)`, como o usuário faria.
    fn mover_texto_por_handle(host: &mut FakeHost, h: Handle, x: f64, y: f64) {
        for ent in host.doc.entities_mut() {
            if ent.common().handle == h
                && let EntityType::Text(t) = ent
            {
                t.insertion_point = Vector3::new(x, y, 0.0);
            }
        }
    }

    /// Posições dos textos e do título do corte `nome`, sem o texto de id `sem_id`; ordenadas.
    fn posicoes_do_corte(host: &FakeHost, nome: &str, sem_id: &str) -> Vec<[f64; 2]> {
        let mut v: Vec<[f64; 2]> = host
            .doc
            .entities()
            .filter_map(|e| {
                let EntityType::Text(t) = e else {
                    return None;
                };
                let r = host.read_record(e.common().handle, APP_XDATA)?;
                let Some(XDataValue::String(n)) = r.values.get(2) else {
                    return None;
                };
                if n != nome {
                    return None;
                }
                if let Some(XDataValue::String(i)) = r.values.get(3)
                    && i == sem_id
                {
                    return None;
                }
                Some([t.insertion_point.x, t.insertion_point.y])
            })
            .collect();
        v.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        v
    }

    /// Desloca uma entidade por `(dx, dy)`, como o usuário faria: texto e linha, círculo, hachura (centro
    /// de cada arco do contorno) e polilinha (todos os vértices).
    fn deslocar(ent: &mut EntityType, dx: f64, dy: f64) {
        match ent {
            EntityType::Text(t) => {
                t.insertion_point.x += dx;
                t.insertion_point.y += dy;
            }
            EntityType::Line(l) => {
                l.start.x += dx;
                l.start.y += dy;
                l.end.x += dx;
                l.end.y += dy;
            }
            EntityType::Circle(c) => {
                c.center.x += dx;
                c.center.y += dy;
            }
            EntityType::Hatch(h) => {
                for caminho in h.paths.iter_mut() {
                    for borda in caminho.edges.iter_mut() {
                        if let BoundaryEdge::CircularArc(arco) = borda {
                            arco.center.x += dx;
                            arco.center.y += dy;
                        }
                    }
                }
            }
            EntityType::LwPolyline(p) => {
                for v in p.vertices.iter_mut() {
                    v.location.x += dx;
                    v.location.y += dy;
                }
            }
            _ => {}
        }
    }

    /// Desloca por `(dx, dy)` as entidades do corte `nome` que passam por `filtro`. Devolve quantas moveu.
    fn mover_do_corte(
        host: &mut FakeHost,
        nome: &str,
        dx: f64,
        dy: f64,
        filtro: impl Fn(&EntityType) -> bool,
    ) -> usize {
        let alvos: Vec<Handle> = host
            .doc
            .entities()
            .filter(|e| filtro(e))
            .map(|e| e.common().handle)
            .filter(|h| e_do_corte(host, *h, nome))
            .collect();
        let mut movidas = 0;
        for ent in host.doc.entities_mut() {
            if alvos.contains(&ent.common().handle) {
                movidas += 1;
                deslocar(ent, dx, dy);
            }
        }
        movidas
    }

    /// Desloca o corte inteiro `nome` por `(dx, dy)`, como `entities_transform move` com os handles do
    /// corte: textos, título, linhas, círculos, hachuras e polilinhas. Devolve quantas entidades moveu.
    fn mover_tudo_do_corte(host: &mut FakeHost, nome: &str, dx: f64, dy: f64) -> usize {
        mover_do_corte(host, nome, dx, dy, |_| true)
    }

    /// `true` se a entidade é uma barra do corte: hachura dos pontos, círculo do topo ou polilinha da camada
    /// `ARM_CORTE_BARRAS` (não a de chamada).
    fn e_barra(ent: &EntityType) -> bool {
        match ent {
            EntityType::Hatch(_) | EntityType::Circle(_) => true,
            EntityType::LwPolyline(_) => ent.common().layer == camada_corte("barras"),
            _ => false,
        }
    }

    /// Desloca só as barras do corte `nome` (hachuras, círculos e polilinhas das barras), como o usuário que
    /// move os pontos e as linhas e deixa os textos e o título. Devolve quantas moveu.
    fn mover_so_as_barras(host: &mut FakeHost, nome: &str, dx: f64, dy: f64) -> usize {
        mover_do_corte(host, nome, dx, dy, e_barra)
    }

    /// Desloca uma única entidade `h` por `(dx, dy)`.
    fn mover_entidade(host: &mut FakeHost, h: Handle, dx: f64, dy: f64) {
        for ent in host.doc.entities_mut() {
            if ent.common().handle == h {
                deslocar(ent, dx, dy);
            }
        }
    }

    /// Handle da primeira hachura do corte `nome`.
    fn primeira_hachura(host: &FakeHost, nome: &str) -> Handle {
        host.doc
            .entities()
            .find(|e| {
                matches!(e, EntityType::Hatch(_)) && e_do_corte(host, e.common().handle, nome)
            })
            .map(|e| e.common().handle)
            .expect("uma hachura")
    }

    fn pedido_em(nome: &str, insercao: [f64; 2]) -> Pedido {
        Pedido {
            insercao: Some(insercao),
            ..pedido_vertical(nome)
        }
    }

    /// Mensagens de texto movido (refazer): contam quantos foram mantidos e quantos sumiram.
    fn avisos_de_movidos(host: &FakeHost) -> Vec<String> {
        host.infos
            .iter()
            .filter(|m| m.contains("mantido") || m.contains("sem chamada"))
            .cloned()
            .collect()
    }

    #[test]
    fn refazer_de_b_nao_pega_texto_movido_de_a() {
        // A e B têm os mesmos ids de chamada (mesma geometria): o texto movido de A não pode ir para B.
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("A"));
        executar_corte_com(&mut host, &pedido_em("B", [0.0, 0.0]));
        let id = primeira_id(&host, "A");
        let ha = texto_do_corte(&host, "A", &id).expect("texto de A");
        let hb = texto_do_corte(&host, "B", &id).expect("texto de B");
        let padrao_b = pos_do_texto(&host, hb);
        mover_texto_por_handle(&mut host, ha, 4000.0, 4000.0);
        let agora = Instant::now();
        executar_refazer_com(&mut host, "B", agora, agora);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let hb2 = texto_do_corte(&host, "B", &id).expect("texto de B");
        assert!(
            perto2(pos_do_texto(&host, hb2), padrao_b),
            "B não herda o texto movido de A"
        );
        let ha2 = texto_do_corte(&host, "A", &id).expect("texto de A");
        assert!(
            perto2(pos_do_texto(&host, ha2), [4000.0, 4000.0]),
            "A continua com o texto movido"
        );
        assert!(avisos_de_movidos(&host).is_empty(), "{:?}", host.infos);
    }

    #[test]
    fn texto_movido_so_em_x_e_preservado() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("A"));
        let id = primeira_id(&host, "A");
        let h = texto_do_corte(&host, "A", &id).expect("texto");
        let [x0, y0] = pos_do_texto(&host, h);
        mover_texto_por_handle(&mut host, h, x0 + 3.0, y0);
        let agora = Instant::now();
        executar_refazer_com(&mut host, "A", agora, agora);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let h2 = texto_do_corte(&host, "A", &id).expect("texto");
        assert!(
            perto2(pos_do_texto(&host, h2), [x0 + 3.0, y0]),
            "movido só em x fica"
        );
        assert!(
            host.infos
                .iter()
                .any(|m| m.contains("1 texto movido mantido na posição")),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn limiar_de_texto_movido_e_0_1_mm() {
        // 0,05 mm não conta (o texto volta à posição padrão); 0,15 mm conta.
        for (deslocamento, conta) in [(0.00005, false), (0.00015, true)] {
            let lista = lista_sintetica();
            let mut host = host_com(&lista);
            executar_corte_com(&mut host, &pedido_vertical("A"));
            let id = primeira_id(&host, "A");
            let h = texto_do_corte(&host, "A", &id).expect("texto");
            let [x0, y0] = pos_do_texto(&host, h);
            mover_texto_por_handle(&mut host, h, x0 + deslocamento, y0);
            let agora = Instant::now();
            executar_refazer_com(&mut host, "A", agora, agora);
            assert!(host.erros.is_empty(), "{:?}", host.erros);
            let h2 = texto_do_corte(&host, "A", &id).expect("texto");
            let esperado = if conta {
                [x0 + deslocamento, y0]
            } else {
                [x0, y0]
            };
            assert!(
                perto2(pos_do_texto(&host, h2), esperado),
                "deslocamento {deslocamento}: {:?}",
                pos_do_texto(&host, h2)
            );
            assert_eq!(
                host.infos.iter().any(|m| m.contains("mantido na posição")),
                conta,
                "deslocamento {deslocamento}: {:?}",
                host.infos
            );
        }
    }

    #[test]
    fn texto_movido_para_baixo_e_esquerda_nao_move_o_corte() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("A"));
        let id = primeira_id(&host, "A");
        let antes = posicoes_do_corte(&host, "A", &id);
        let h = texto_do_corte(&host, "A", &id).expect("texto");
        let [x0, y0] = pos_do_texto(&host, h);
        mover_texto_por_handle(&mut host, h, x0 - 4000.0, y0 - 4000.0);
        let agora = Instant::now();
        executar_refazer_com(&mut host, "A", agora, agora);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let depois = posicoes_do_corte(&host, "A", &id);
        assert_eq!(antes.len(), depois.len());
        for (a, b) in antes.iter().zip(&depois) {
            assert!(perto2(*a, *b), "o corte não pode andar: {a:?} → {b:?}");
        }
        let h2 = texto_do_corte(&host, "A", &id).expect("texto");
        assert!(perto2(pos_do_texto(&host, h2), [x0 - 4000.0, y0 - 4000.0]));
    }

    #[test]
    fn refazer_abre_e_fecha_um_grupo_de_desfazer() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("A"));
        host.sequencia.clear();
        let agora = Instant::now();
        executar_refazer_com(&mut host, "A", agora, agora);
        let inicios = host
            .sequencia
            .iter()
            .filter(|s| s.starts_with("begin:"))
            .count();
        let fins = host.sequencia.iter().filter(|s| *s == "end").count();
        assert_eq!((inicios, fins), (1, 1), "{:?}", host.sequencia);
        assert!(
            host.sequencia
                .first()
                .is_some_and(|s| s.starts_with("begin:"))
        );
        assert_eq!(host.sequencia.last().map(String::as_str), Some("end"));
    }

    #[test]
    fn janela_de_refazer_tem_todos_no_fim_e_abre_nele() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("A"));
        executar_corte_com(&mut host, &pedido_em("B", [0.0, 0.0]));
        despachar_refazer(&mut host);
        let janela = host.janela_aberta.take().expect("janela de refazer");
        let def = janela.modal_dialog().expect("janela");
        let (opcoes, padrao) = def
            .rows
            .iter()
            .flat_map(|r| r.controls.iter())
            .find_map(|c| match c {
                DialogControl::Choice {
                    id,
                    options,
                    default_index,
                    ..
                } if id == ID_CORTE => Some((options.clone(), *default_index)),
                _ => None,
            })
            .expect("escolha do corte");
        let opcoes: Vec<&str> = opcoes.iter().map(String::as_str).collect();
        assert_eq!(opcoes, vec!["A", "B", "Todos"]);
        assert_eq!(padrao, 2, "abre em Todos");
    }

    #[test]
    fn escolher_um_corte_so_refaz_esse() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("A"));
        executar_corte_com(&mut host, &pedido_em("T1", [0.0, 0.0]));
        host.infos.clear();
        let agora = Instant::now();
        executar_refazer_com(&mut host, "T1", agora, agora);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            host.infos.iter().any(|m| m.contains("corte T1 refeito")),
            "{:?}",
            host.infos
        );
        assert!(
            !host.infos.iter().any(|m| m.contains("corte A refeito")),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn refazer_marca_o_desenho_como_sujo() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("A"));
        host.sujo = false;
        let agora = Instant::now();
        executar_refazer_com(&mut host, "A", agora, agora);
        assert!(host.sujo);
    }

    #[test]
    fn refazer_com_erro_em_um_corte_nao_mexe_no_outro() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("A"));
        executar_corte_com(&mut host, &pedido_em("B", [0.0, 0.0]));
        let n_b = contar_do_corte(&host, "B");
        // O desenho recusa tudo a partir de agora: o refazer de A falha, e o de B não deve nem começar.
        host.recusa_a_partir_de = Some(host.pedidas + 1);
        let agora = Instant::now();
        executar_refazer_com(&mut host, "Todos", agora, agora);
        assert!(
            host.erros.iter().any(|e| e.contains("o desenho recusou")),
            "{:?}",
            host.erros
        );
        assert_eq!(contar_do_corte(&host, "B"), n_b, "B intacto");
    }

    /// Quantas entidades o corte `nome` tem no desenho (XDATA `ARMADURA_CORTE*` com esse nome).
    fn contar_do_corte(host: &FakeHost, nome: &str) -> usize {
        host.doc
            .entities()
            .filter(|e| e_do_corte(host, e.common().handle, nome))
            .count()
    }

    #[test]
    fn resposta_curta_do_desenho_no_refazer_da_erro() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("A"));
        host.remocao_vazia = true;
        let agora = Instant::now();
        executar_refazer_com(&mut host, "A", agora, agora);
        assert!(
            host.erros
                .iter()
                .any(|e| e.contains("não foi possível apagar")),
            "{:?}",
            host.erros
        );
    }

    #[test]
    fn fluxo_grava_cada_campo_no_seu_lugar() {
        use crate::armadura_corte::TipoCorte;
        let _t = trava();
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        guardar(Pedido {
            a: [10.5, 15.0, 0.0],
            b: [10.5, 25.0, 0.0],
            campos: None,
            insercao: None,
        });
        despachar_janela(&mut host);
        let mut janela = host.janela_aberta.take().expect("janela");
        let mut mapa = HashMap::new();
        mapa.insert(ID_NOME.to_owned(), DialogValue::Text("Q".to_owned()));
        mapa.insert(
            ID_TIPO.to_owned(),
            DialogValue::Choice {
                index: 0,
                text: "Vertical (linha A-B)".into(),
            },
        );
        mapa.insert(ID_PROFUNDIDADE.to_owned(), DialogValue::Text("0,7".into()));
        mapa.insert(ID_COTA_PLANTA.to_owned(), DialogValue::Text("9".into()));
        mapa.insert(ID_COTA_MIN.to_owned(), DialogValue::Text("-1".into()));
        mapa.insert(ID_COTA_MAX.to_owned(), DialogValue::Text("2".into()));
        mapa.insert(ID_ESCALA.to_owned(), DialogValue::Text("40".into()));
        mapa.insert(
            ID_CHAMADA.to_owned(),
            DialogValue::Choice {
                index: 1,
                text: "Completa".into(),
            },
        );
        janela.on_dialog_response(DialogResponse::Submitted(mapa));
        despachar_inserir(&mut host);
        let mut ins = host.janela_aberta.take().expect("inserção");
        assert!(matches!(
            ins.on_point([10.0, 20.0, 0.0]),
            CommandStep::Dispatch(ref c) if c == COMANDO_EXECUTAR
        ));
        executar(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let c = corte_gravado(&host)
            .into_iter()
            .find(|c| c.nome == "Q")
            .expect("corte Q");
        assert_eq!(c.tipo, TipoCorte::Vertical);
        assert!((c.profundidade - 0.7).abs() < 1e-9, "{}", c.profundidade);
        assert!((c.escala - 40.0).abs() < 1e-9, "{}", c.escala);
        assert!(c.cota_min.is_some_and(|v| (v + 1.0).abs() < 1e-9));
        assert!(c.cota_max.is_some_and(|v| (v - 2.0).abs() < 1e-9));
        assert_eq!(c.z_planta, None);
        assert_eq!(c.estilo, EstiloChamada::Completa);
        assert!(perto2(c.insercao, [10.0, 20.0]));
    }

    #[test]
    fn mover_o_corte_inteiro_e_refazer_nao_deixa_nada_para_tras() {
        // Mover tudo 50 m e refazer: o corte fica na inserção nova, e o desenho é igual ao de um corte
        // desenhado nessa inserção. Nenhum texto conta como movido.
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("M"));
        assert!(mover_tudo_do_corte(&mut host, "M", 50.0, 0.0) > 0);
        let agora = Instant::now();
        executar_refazer_com(&mut host, "M", agora, agora);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(avisos_de_movidos(&host).is_empty(), "{:?}", host.infos);
        let gravado = corte_gravado(&host);
        let m = gravado.iter().find(|c| c.nome == "M").expect("corte M");
        assert!(perto2(m.insercao, [50.0, 0.0]), "{:?}", m.insercao);
        let mut referencia = host_com(&lista);
        executar_corte_com(&mut referencia, &pedido_em("M", [50.0, 0.0]));
        let esperado = posicoes_do_corte(&referencia, "M", "");
        let obtido = posicoes_do_corte(&host, "M", "");
        assert_eq!(esperado.len(), obtido.len());
        for (a, b) in esperado.iter().zip(&obtido) {
            assert!(perto2(*a, *b), "{a:?} ≠ {b:?}");
        }
    }

    #[test]
    fn mover_o_corte_e_um_texto_mais_so_esse_conta() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("M"));
        assert!(mover_tudo_do_corte(&mut host, "M", 50.0, 0.0) > 0);
        let id = primeira_id(&host, "M");
        let h = texto_do_corte(&host, "M", &id).expect("texto");
        let [px, py] = pos_do_texto(&host, h);
        mover_texto_por_handle(&mut host, h, px + 1.0, py);
        let agora = Instant::now();
        executar_refazer_com(&mut host, "M", agora, agora);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            host.infos
                .iter()
                .any(|m| m.contains("1 texto movido mantido na posição")),
            "{:?}",
            host.infos
        );
        let h2 = texto_do_corte(&host, "M", &id).expect("texto");
        assert!(perto2(pos_do_texto(&host, h2), [px + 1.0, py]));
        let gravado = corte_gravado(&host);
        let m = gravado.iter().find(|c| c.nome == "M").expect("corte M");
        assert!(perto2(m.insercao, [50.0, 0.0]));
    }

    /// Ids dos textos de chamada do corte `nome`, em ordem.
    fn ids_do_corte(host: &FakeHost, nome: &str) -> Vec<String> {
        let mut ids: Vec<String> = host
            .doc
            .entities()
            .filter_map(|e| {
                let r = host.read_record(e.common().handle, APP_XDATA)?;
                let (
                    Some(XDataValue::String(classe)),
                    Some(XDataValue::String(n)),
                    Some(XDataValue::String(i)),
                ) = (r.values.first(), r.values.get(2), r.values.get(3))
                else {
                    return None;
                };
                (classe == CLASSE_CORTE_TEXTO && n == nome).then(|| i.clone())
            })
            .collect();
        ids.sort();
        ids
    }

    /// Handle do título `CORTE <nome>` (XDATA `ARMADURA_CORTE`).
    fn titulo_do_corte(host: &FakeHost, nome: &str) -> Handle {
        host.doc
            .entities()
            .find_map(|e| {
                let EntityType::Text(_) = e else {
                    return None;
                };
                let r = host.read_record(e.common().handle, APP_XDATA)?;
                let (Some(XDataValue::String(classe)), Some(XDataValue::String(n))) =
                    (r.values.first(), r.values.get(2))
                else {
                    return None;
                };
                (classe == CLASSE_CORTE && n == nome).then(|| e.common().handle)
            })
            .expect("título do corte")
    }

    /// Desloca o texto `h` por `(dx, dy)` a partir da posição atual.
    fn mover_texto_por(host: &mut FakeHost, h: Handle, dx: f64, dy: f64) {
        let [x, y] = pos_do_texto(host, h);
        mover_texto_por_handle(host, h, x + dx, y + dy);
    }

    /// Vértices de todas as barras (`LwPolyline`) do corte `nome`, ordenados.
    fn barras_do_corte(host: &FakeHost, nome: &str) -> Vec<Vec<[f64; 2]>> {
        let mut barras: Vec<Vec<[f64; 2]>> = host
            .doc
            .entities()
            .filter_map(|e| {
                let EntityType::LwPolyline(p) = e else {
                    return None;
                };
                e_do_corte(host, e.common().handle, nome).then(|| {
                    p.vertices
                        .iter()
                        .map(|v| [v.location.x, v.location.y])
                        .collect()
                })
            })
            .collect();
        barras.sort_by(|a, b| format!("{a:?}").cmp(&format!("{b:?}")));
        barras
    }

    /// Título e 2 de 4 textos saem 2 m; as barras ficam. Sem barra movida, o corte não anda (regra das
    /// barras): o título volta e os 2 textos ficam onde o usuário os deixou.
    #[test]
    fn titulo_e_metade_dos_textos_juntos_nao_levam_o_corte_inteiro() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("M"));
        let ids = ids_do_corte(&host, "M");
        assert_eq!(ids.len(), 4, "o corte sintético tem 4 chamadas");
        let ins0 = inser_do(&host, "M");
        let titulo = titulo_do_corte(&host, "M");
        mover_texto_por(&mut host, titulo, 2.0, 0.0);
        for id in &ids[..2] {
            let h = texto_do_corte(&host, "M", id).expect("texto");
            mover_texto_por(&mut host, h, 2.0, 0.0);
        }
        let agora = Instant::now();
        executar_refazer_com(&mut host, "M", agora, agora);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            perto2(inser_do(&host, "M"), ins0),
            "{:?}",
            inser_do(&host, "M")
        );
        assert!(!avisa(&host, "deslocado"), "{:?}", host.infos);
        assert!(
            avisa(&host, "2 textos movidos mantidos"),
            "{:?}",
            host.infos
        );
        let mut referencia = host_com(&lista);
        executar_corte_com(&mut referencia, &pedido_em("M", ins0));
        let titulo_ref = pos_do_texto(&referencia, titulo_de(&referencia, "M").expect("título"));
        assert!(perto2(
            pos_do_texto(&host, titulo_de(&host, "M").expect("título")),
            titulo_ref
        ));
        for (i, id) in ids.iter().enumerate() {
            let hr = texto_do_corte(&referencia, "M", id).expect("texto de referência");
            let [x, y] = pos_do_texto(&referencia, hr);
            let esperado = if i < 2 { [x + 2.0, y] } else { [x, y] };
            let hm = texto_do_corte(&host, "M", id).expect("texto");
            assert!(perto2(pos_do_texto(&host, hm), esperado), "chamada {id}");
        }
    }

    #[test]
    fn so_o_titulo_movido_nao_move_o_corte_nem_as_barras() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("M"));
        let ins0 = corte_gravado(&host)
            .iter()
            .find(|c| c.nome == "M")
            .map(|c| c.insercao)
            .expect("corte M");
        let antes_textos = posicoes_do_corte(&host, "M", "");
        let antes_barras = barras_do_corte(&host, "M");
        assert!(!antes_barras.is_empty(), "o corte tem barras");
        let titulo = titulo_do_corte(&host, "M");
        mover_texto_por(&mut host, titulo, 2.0, 0.0);
        let agora = Instant::now();
        executar_refazer_com(&mut host, "M", agora, agora);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(avisos_de_movidos(&host).is_empty(), "{:?}", host.infos);
        let m = corte_gravado(&host)
            .into_iter()
            .find(|c| c.nome == "M")
            .expect("corte M");
        assert!(
            perto2(m.insercao, ins0),
            "a inserção não pode mudar: {:?}",
            m.insercao
        );
        let depois_textos = posicoes_do_corte(&host, "M", "");
        assert_eq!(antes_textos.len(), depois_textos.len());
        for (a, b) in antes_textos.iter().zip(&depois_textos) {
            assert!(
                perto2(*a, *b),
                "título e textos voltam ao lugar: {a:?} ≠ {b:?}"
            );
        }
        assert_eq!(
            antes_barras,
            barras_do_corte(&host, "M"),
            "as barras não andam"
        );
    }

    #[test]
    fn um_quarto_dos_textos_com_o_titulo_nao_leva_o_corte() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("M"));
        let ids = ids_do_corte(&host, "M");
        let ins0 = corte_gravado(&host)
            .iter()
            .find(|c| c.nome == "M")
            .map(|c| c.insercao)
            .expect("corte M");
        let titulo = titulo_do_corte(&host, "M");
        mover_texto_por(&mut host, titulo, 2.0, 0.0);
        let h0 = texto_do_corte(&host, "M", &ids[0]).expect("texto");
        mover_texto_por(&mut host, h0, 2.0, 0.0);
        let movida_em = pos_do_texto(&host, h0);
        let antes: Vec<[f64; 2]> = ids[1..]
            .iter()
            .map(|id| {
                let h = texto_do_corte(&host, "M", id).expect("texto");
                pos_do_texto(&host, h)
            })
            .collect();
        let agora = Instant::now();
        executar_refazer_com(&mut host, "M", agora, agora);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let m = corte_gravado(&host)
            .into_iter()
            .find(|c| c.nome == "M")
            .expect("corte M");
        assert!(
            perto2(m.insercao, ins0),
            "1 de 4 não leva o corte: {:?}",
            m.insercao
        );
        assert!(
            host.infos
                .iter()
                .any(|s| s.contains("1 texto movido mantido na posição")),
            "{:?}",
            host.infos
        );
        for (id, a) in ids[1..].iter().zip(&antes) {
            let h = texto_do_corte(&host, "M", id).expect("texto");
            let b = pos_do_texto(&host, h);
            assert!(
                perto2(*a, b),
                "os outros textos ficam onde estão: {a:?} ≠ {b:?}"
            );
        }
        let h0b = texto_do_corte(&host, "M", &ids[0]).expect("texto");
        assert!(
            perto2(pos_do_texto(&host, h0b), movida_em),
            "o texto movido fica na posição dele"
        );
    }

    #[test]
    fn texto_movido_um_metro_a_mais_so_esse_conta() {
        // Título e dois textos saem 2 m (acompanham o corte); um texto sai 3 m (1 m a mais, conta);
        // o último não foi tocado (acompanha, não conta).
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("M"));
        let ids = ids_do_corte(&host, "M");
        assert_eq!(ids.len(), 4, "o corte sintético tem 4 chamadas");
        let ins0 = corte_gravado(&host)
            .iter()
            .find(|c| c.nome == "M")
            .map(|c| c.insercao)
            .expect("corte M");
        let titulo = titulo_do_corte(&host, "M");
        mover_texto_por(&mut host, titulo, 2.0, 0.0);
        for id in &ids[..2] {
            let h = texto_do_corte(&host, "M", id).expect("texto");
            mover_texto_por(&mut host, h, 2.0, 0.0);
        }
        let h2 = texto_do_corte(&host, "M", &ids[2]).expect("texto");
        mover_texto_por(&mut host, h2, 3.0, 0.0);
        // Só as barras andam 2 m: o corte vai para +2, e o texto 1 m a mais continua contando.
        assert!(mover_so_as_barras(&mut host, "M", 2.0, 0.0) > 0);
        let agora = Instant::now();
        executar_refazer_com(&mut host, "M", agora, agora);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let avisos = avisos_de_movidos(&host);
        assert_eq!(avisos.len(), 1, "{:?}", host.infos);
        assert!(
            avisos[0].contains("1 texto movido mantido na posição"),
            "{avisos:?}"
        );
        let m = corte_gravado(&host)
            .into_iter()
            .find(|c| c.nome == "M")
            .expect("corte M");
        assert!(
            perto2(m.insercao, [ins0[0] + 2.0, ins0[1]]),
            "{:?}",
            m.insercao
        );
        let mut referencia = host_com(&lista);
        executar_corte_com(&mut referencia, &pedido_em("M", [ins0[0] + 2.0, ins0[1]]));
        for (i, id) in ids.iter().enumerate() {
            let hr = texto_do_corte(&referencia, "M", id).expect("texto de referência");
            let esperado = pos_do_texto(&referencia, hr);
            let esperado = if i == 2 {
                [esperado[0] + 1.0, esperado[1]]
            } else {
                esperado
            };
            let hm = texto_do_corte(&host, "M", id).expect("texto");
            assert!(perto2(pos_do_texto(&host, hm), esperado), "chamada {id}");
        }
    }

    #[test]
    fn falha_ao_gravar_o_xrecord_nao_desenha_nada() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        host.falha_create = true;
        executar_corte_com(&mut host, &pedido_vertical("A"));
        assert!(
            host.erros
                .iter()
                .any(|e| e.contains("não gravou o XRecord de cortes")),
            "{:?}",
            host.erros
        );
        assert_eq!(host.doc.entities().count(), 0);
        assert_eq!(host.sequencia.last().map(String::as_str), Some("end"));
    }

    #[test]
    fn passo_digitado_com_pedido_velho_da_erro_e_consome() {
        let _t = trava();
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        // Hora 301 s depois do pedido: passa da validade sem mexer no relógio (um `Instant` recuado
        // dá panic em máquina ligada há menos de 5 min).
        let depois = Instant::now()
            .checked_add(std::time::Duration::from_secs(301))
            .expect("hora futura");
        guardar(Pedido {
            a: [10.5, 15.0, 0.0],
            b: [10.5, 25.0, 0.0],
            campos: Some(campos("A", true)),
            insercao: None,
        });
        despachar_inserir_em(&mut host, depois);
        assert_eq!(host.janelas, 0);
        assert!(
            host.erros
                .iter()
                .any(|e| e.contains("use TRS_ARMADURACORTE")),
            "{:?}",
            host.erros
        );
        // O pedido foi consumido: um segundo passo digitado também só dá a mensagem.
        despachar_inserir_em(&mut host, depois);
        assert_eq!(host.janelas, 0);
        assert_eq!(host.erros.len(), 2, "{:?}", host.erros);
        // A janela de campos também não abre com pedido velho.
        guardar(pedido_vertical("A"));
        despachar_janela_em(&mut host, depois);
        assert_eq!(host.janelas, 0);
        assert!(
            host.erros
                .iter()
                .skip(2)
                .any(|e| e.contains("use TRS_ARMADURACORTE")),
            "{:?}",
            host.erros
        );
    }

    /// Handle do título `CORTE <nome>` (texto de classe `ARMADURA_CORTE`).
    fn titulo_de(host: &FakeHost, nome: &str) -> Option<Handle> {
        host.doc.entities().find_map(|e| {
            let EntityType::Text(_) = e else {
                return None;
            };
            let r = host.read_record(e.common().handle, APP_XDATA)?;
            let (Some(XDataValue::String(classe)), Some(XDataValue::String(n))) =
                (r.values.first(), r.values.get(2))
            else {
                return None;
            };
            (classe == CLASSE_CORTE && n == nome).then(|| e.common().handle)
        })
    }

    /// Move só o título do corte `nome`, como o usuário ao ajeitar a folha.
    fn mover_titulo(host: &mut FakeHost, nome: &str, dx: f64, dy: f64) {
        let h = titulo_de(host, nome).expect("título");
        let [x, y] = pos_do_texto(host, h);
        mover_texto_por_handle(host, h, x + dx, y + dy);
    }

    /// Início de cada linha do corte `nome` (`Line`), ordenado.
    fn linhas_do_corte(host: &FakeHost, nome: &str) -> Vec<[f64; 2]> {
        let mut v: Vec<[f64; 2]> = host
            .doc
            .entities()
            .filter_map(|e| {
                let EntityType::Line(l) = e else {
                    return None;
                };
                let r = host.read_record(e.common().handle, APP_XDATA)?;
                let (Some(XDataValue::String(classe)), Some(XDataValue::String(n))) =
                    (r.values.first(), r.values.get(2))
                else {
                    return None;
                };
                (classe == CLASSE_CORTE && n == nome).then_some([l.start.x, l.start.y])
            })
            .collect();
        v.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        v
    }

    /// Confere que o corte `nome` do host está igual ao de um corte desenhado do zero na inserção `ins`:
    /// título, textos e linhas no mesmo lugar, e mesmo número de cada coisa.
    fn igual_ao_desenhado_em(host: &FakeHost, lista: &ListaDeFerros, nome: &str, ins: [f64; 2]) {
        let mut referencia = host_com(lista);
        executar_corte_com(&mut referencia, &pedido_em(nome, ins));
        let esperado = posicoes_do_corte(&referencia, nome, "");
        let obtido = posicoes_do_corte(host, nome, "");
        assert_eq!(esperado.len(), obtido.len(), "textos e título");
        for (a, b) in esperado.iter().zip(&obtido) {
            assert!(perto2(*a, *b), "texto {a:?} ≠ {b:?}");
        }
        let esperado = linhas_do_corte(&referencia, nome);
        let obtido = linhas_do_corte(host, nome);
        assert_eq!(esperado.len(), obtido.len(), "linhas");
        for (a, b) in esperado.iter().zip(&obtido) {
            assert!(perto2(*a, *b), "linha {a:?} ≠ {b:?}");
        }
    }

    fn inser_do(host: &FakeHost, nome: &str) -> [f64; 2] {
        corte_gravado(host)
            .into_iter()
            .find(|c| c.nome == nome)
            .expect("corte gravado")
            .insercao
    }

    fn refazer_agora(host: &mut FakeHost, escolha: &str) {
        let agora = Instant::now();
        executar_refazer_com(host, escolha, agora, agora);
    }

    fn avisa(host: &FakeHost, trecho: &str) -> bool {
        host.infos.iter().any(|m| m.contains(trecho))
    }

    #[test]
    fn mover_o_corte_em_y_e_em_xy_nao_deixa_nada_para_tras() {
        for ins in [[0.0, 30.0], [-20.0, 15.0]] {
            let lista = lista_sintetica();
            let mut host = host_com(&lista);
            executar_corte_com(&mut host, &pedido_vertical("M"));
            assert!(mover_tudo_do_corte(&mut host, "M", ins[0], ins[1]) > 0);
            refazer_agora(&mut host, "M");
            assert!(host.erros.is_empty(), "{:?}", host.erros);
            assert!(avisos_de_movidos(&host).is_empty(), "{:?}", host.infos);
            assert!(perto2(inser_do(&host, "M"), ins), "{ins:?}");
            igual_ao_desenhado_em(&host, &lista, "M", ins);
        }
    }

    #[test]
    fn deslocamento_de_5_cm_acompanha_o_corte() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("M"));
        mover_tudo_do_corte(&mut host, "M", 0.05, 0.0);
        refazer_agora(&mut host, "M");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(perto2(inser_do(&host, "M"), [0.05, 0.0]));
    }

    #[test]
    fn movimento_de_005_mm_nao_move_e_015_mm_move() {
        // Abaixo do limiar (0,1 mm), o corte fica; acima, o corte inteiro anda com os textos.
        for (dx, esperado) in [(0.00005, 0.0), (0.00015, 0.00015)] {
            let lista = lista_sintetica();
            let mut host = host_com(&lista);
            executar_corte_com(&mut host, &pedido_vertical("M"));
            mover_tudo_do_corte(&mut host, "M", dx, 0.0);
            refazer_agora(&mut host, "M");
            assert!(host.erros.is_empty(), "{:?}", host.erros);
            assert!(perto2(inser_do(&host, "M"), [esperado, 0.0]), "{dx}");
            assert!(avisos_de_movidos(&host).is_empty(), "{:?}", host.infos);
        }
    }

    #[test]
    fn so_o_titulo_movido_2_m_volta_e_nada_acompanha() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("M"));
        mover_titulo(&mut host, "M", 2.0, 0.0);
        refazer_agora(&mut host, "M");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(perto2(inser_do(&host, "M"), [0.0, 0.0]));
        assert!(!avisa(&host, "deslocado"), "{:?}", host.infos);
        assert!(avisos_de_movidos(&host).is_empty(), "{:?}", host.infos);
        // O título volta, e as barras e os textos continuam onde estavam.
        igual_ao_desenhado_em(&host, &lista, "M", [0.0, 0.0]);
    }

    #[test]
    fn titulo_e_metade_dos_textos_juntos_nao_movem_o_corte() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("M"));
        let ids: Vec<String> = textos_do_corte(&host, "M")
            .into_iter()
            .map(|(id, _, _)| id)
            .collect();
        let n = ids.len();
        assert_eq!(n, 4, "o sintético tem 4 chamadas");
        mover_titulo(&mut host, "M", 2.0, 0.0);
        for id in ids.iter().take(n.div_ceil(2)) {
            let h = texto_do_corte(&host, "M", id).expect("texto");
            let [x, y] = pos_do_texto(&host, h);
            mover_texto_por_handle(&mut host, h, x + 2.0, y);
        }
        refazer_agora(&mut host, "M");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            perto2(inser_do(&host, "M"), [0.0, 0.0]),
            "{:?}",
            inser_do(&host, "M")
        );
        assert!(
            avisa(&host, "2 textos movidos mantidos"),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn titulo_e_um_so_texto_juntos_nao_movem_o_corte() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("M"));
        let id = primeira_id(&host, "M");
        let h = texto_do_corte(&host, "M", &id).expect("texto");
        mover_titulo(&mut host, "M", 2.0, 0.0);
        let [x, y] = pos_do_texto(&host, h);
        mover_texto_por_handle(&mut host, h, x + 2.0, y);
        refazer_agora(&mut host, "M");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            perto2(inser_do(&host, "M"), [0.0, 0.0]),
            "{:?}",
            inser_do(&host, "M")
        );
        // O texto movido fica onde o usuário deixou; o corte não anda.
        let h2 = texto_do_corte(&host, "M", &id).expect("texto");
        assert!(perto2(pos_do_texto(&host, h2), [x + 2.0, y]));
        assert!(
            avisa(&host, "1 texto movido mantido na posição"),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn corte_sem_textos_o_titulo_move_o_corte() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        let p = Pedido {
            a: [5000.0, -1000.0, 0.0],
            b: [5000.0, 1000.0, 0.0],
            campos: Some(campos("Z", true)),
            insercao: Some([10.0, 20.0]),
        };
        executar_corte_com(&mut host, &p);
        mover_titulo(&mut host, "Z", 2.0, 0.0);
        refazer_agora(&mut host, "Z");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            perto2(inser_do(&host, "Z"), [12.0, 20.0]),
            "{:?}",
            inser_do(&host, "Z")
        );
    }

    #[test]
    fn dois_cortes_mover_um_nao_mexe_no_outro() {
        // B não tem textos: se ele usasse o título de A como referência, andaria junto com A.
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("A"));
        let sem_barras = Pedido {
            a: [5000.0, -1000.0, 0.0],
            b: [5000.0, 1000.0, 0.0],
            campos: Some(campos("B", true)),
            insercao: Some([100.0, 0.0]),
        };
        executar_corte_com(&mut host, &sem_barras);
        assert!(mover_tudo_do_corte(&mut host, "A", 50.0, 0.0) > 0);
        refazer_agora(&mut host, "Todos");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(perto2(inser_do(&host, "A"), [50.0, 0.0]));
        assert!(
            perto2(inser_do(&host, "B"), [100.0, 0.0]),
            "{:?}",
            inser_do(&host, "B")
        );
        let b = corte_gravado(&host)
            .into_iter()
            .find(|c| c.nome == "B")
            .expect("B");
        let th = titulo_de(&host, "B").expect("título de B");
        assert!(
            perto2(pos_do_texto(&host, th), titulo_padrao(b.insercao, b.escala)),
            "título de B fora do padrão"
        );
        // Refazer só B também não pega o título de A como referência.
        refazer_agora(&mut host, "B");
        assert!(
            perto2(inser_do(&host, "B"), [100.0, 0.0]),
            "{:?}",
            inser_do(&host, "B")
        );
    }

    #[test]
    fn sem_titulo_nao_desloca_o_corte() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("M"));
        let h = titulo_de(&host, "M").expect("título");
        host.remove_entity(h);
        refazer_agora(&mut host, "M");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(perto2(inser_do(&host, "M"), [0.0, 0.0]));
        assert!(!avisa(&host, "deslocado"), "{:?}", host.infos);
        assert!(titulo_de(&host, "M").is_some(), "o título volta");
    }

    #[test]
    fn refazer_sem_mexer_nao_diz_deslocado_nem_grava() {
        // A inserção digitada com mais de 6 casas sai arredondada (`validar_campos`): refazer sem mexer
        // não pode dizer que o corte se deslocou.
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_em("U", [1.234_567_89, 2.0]));
        refazer_agora(&mut host, "U");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(!avisa(&host, "deslocado"), "{:?}", host.infos);
        assert!(perto2(inser_do(&host, "U"), [1.234_568, 2.0]));
    }

    #[test]
    fn insercao_nova_tem_seis_casas_e_bate_com_o_xrecord() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("M"));
        mover_tudo_do_corte(&mut host, "M", 0.123_456_789_1, 0.0);
        refazer_agora(&mut host, "M");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            perto2(inser_do(&host, "M"), [0.123_457, 0.0]),
            "{:?}",
            inser_do(&host, "M")
        );
        igual_ao_desenhado_em(&host, &lista, "M", [0.123_457, 0.0]);
    }

    #[test]
    fn camada_travada_recusa_o_refazer_sem_mexer_em_nada() {
        // Cada uma das três camadas do corte, travada: uma delas com o nome em minúsculas (a trava não
        // diferencia maiúsculas). A mensagem traz o nome em maiúsculas.
        for (criada, mostrada) in [
            ("ARM_CORTE_BARRAS", "ARM_CORTE_BARRAS"),
            ("arm_corte_pontos", "ARM_CORTE_PONTOS"),
            ("ARM_CORTE_CHAMADAS", "ARM_CORTE_CHAMADAS"),
        ] {
            let lista = lista_sintetica();
            let mut host = host_com(&lista);
            executar_corte_com(&mut host, &pedido_vertical("M"));
            mover_tudo_do_corte(&mut host, "M", 50.0, 0.0);
            let mut camada = ocs_plugin_api::host::document::Layer::new(criada);
            camada.flags.locked = true;
            host.doc.layers.add(camada).expect("camada");
            let entidades = host.doc.entities().count();
            let titulo = pos_do_texto(&host, titulo_de(&host, "M").expect("título"));
            refazer_agora(&mut host, "M");
            let recusa = format!("camada {mostrada} travada; destrave e refaça");
            assert!(
                host.erros.iter().any(|e| e.contains(&recusa)),
                "{criada}: {:?}",
                host.erros
            );
            assert_eq!(
                host.doc.entities().count(),
                entidades,
                "{criada}: nenhuma entidade muda"
            );
            let depois = pos_do_texto(&host, titulo_de(&host, "M").expect("título"));
            assert!(perto2(depois, titulo), "{criada}: o título não anda");
            assert!(
                perto2(inser_do(&host, "M"), [0.0, 0.0]),
                "{criada}: o XRecord não muda"
            );
        }
    }

    #[test]
    fn recusa_do_refazer_volta_o_xrecord_a_insercao_de_antes() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("M"));
        mover_tudo_do_corte(&mut host, "M", 50.0, 0.0);
        host.recusa_entidades = true;
        refazer_agora(&mut host, "M");
        assert!(
            host.erros.iter().any(|e| e.contains("recusou")),
            "{:?}",
            host.erros
        );
        assert!(
            perto2(inser_do(&host, "M"), [0.0, 0.0]),
            "{:?}",
            inser_do(&host, "M")
        );
    }

    #[test]
    fn recusa_do_desenho_com_xrecord_existente_volta_a_lista() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("A"));
        host.recusa_entidades = true;
        executar_corte_com(&mut host, &pedido_em("B", [100.0, 0.0]));
        assert!(
            host.erros.iter().any(|e| e.contains("recusou")),
            "{:?}",
            host.erros
        );
        let nomes: Vec<String> = corte_gravado(&host).into_iter().map(|c| c.nome).collect();
        assert_eq!(
            nomes,
            vec!["A".to_owned()],
            "o XRecord volta a ter só o 1º corte"
        );
    }

    #[test]
    fn xrecord_se_grava_dentro_do_grupo_de_desfazer() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("A"));
        let eventos = host.eventos.clone();
        let inicio = eventos
            .iter()
            .position(|e| e == &format!("begin:{ROTULO_DESFAZER}"))
            .expect("abre o grupo");
        let fim = eventos
            .iter()
            .position(|e| e == "end")
            .expect("fecha o grupo");
        let xrec = eventos
            .iter()
            .position(|e| e.ends_with(NOME_CORTES) && e.contains("xrecord"))
            .expect("grava o XRecord");
        assert!(inicio < xrec && xrec < fim, "{eventos:?}");

        mover_tudo_do_corte(&mut host, "A", 50.0, 0.0);
        host.eventos.clear();
        refazer_agora(&mut host, "A");
        let eventos = host.eventos.clone();
        let inicio = eventos
            .iter()
            .position(|e| e == &format!("begin:{ROTULO_REFAZER}"))
            .expect("abre o grupo do refazer");
        let fim = eventos.iter().rposition(|e| e == "end").expect("fecha");
        let xrec = eventos
            .iter()
            .position(|e| e.ends_with(NOME_CORTES) && e.contains("xrecord"))
            .expect("grava a inserção nova");
        assert!(inicio < xrec && xrec < fim, "{eventos:?}");
    }

    #[test]
    fn xrecord_de_escala_ou_profundidade_nao_positiva_da_erro() {
        let linha = |prof: &str, escala: &str| {
            vec![
                XRecordEntry::int16(70, 1),
                XRecordEntry::string(1, format!("K|A|V|0|0|0|0|1|0|{prof}|-|-|-|{escala}|C|0|0")),
            ]
        };
        assert!(entradas_para_cortes(&linha("0.5", "50")).is_ok());
        for (prof, escala) in [("0", "50"), ("-0.5", "50"), ("0.5", "0"), ("0.5", "-50")] {
            let erro = entradas_para_cortes(&linha(prof, escala))
                .err()
                .unwrap_or_default();
            assert!(erro.contains("malformada"), "{prof} {escala}: {erro}");
        }
    }

    #[test]
    fn sem_titulo_em_corte_sem_textos_nao_desloca() {
        // Sem texto nenhum, o consenso não barra: só o título decidiria, e sem título o corte fica.
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        let p = Pedido {
            a: [5000.0, -1000.0, 0.0],
            b: [5000.0, 1000.0, 0.0],
            campos: Some(campos("Z", true)),
            insercao: Some([10.0, 20.0]),
        };
        executar_corte_com(&mut host, &p);
        let h = titulo_de(&host, "Z").expect("título");
        host.remove_entity(h);
        refazer_agora(&mut host, "Z");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            perto2(inser_do(&host, "Z"), [10.0, 20.0]),
            "{:?}",
            inser_do(&host, "Z")
        );
        assert!(!avisa(&host, "deslocado"), "{:?}", host.infos);
    }

    #[test]
    fn textos_ja_movidos_nao_votam_contra_o_corte_movido() {
        // S13: três textos já movidos num refazer anterior; depois o corte inteiro sai 50 m. As barras
        // andam juntas, então o corte vai; os três textos (desvio 0; 1) seguem com o desvio deles.
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("M"));
        let ids = ids_do_corte(&host, "M");
        let ins0 = inser_do(&host, "M");
        for id in &ids[..3] {
            let h = texto_do_corte(&host, "M", id).expect("texto");
            mover_texto_por(&mut host, h, 0.0, 1.0);
        }
        refazer_agora(&mut host, "M");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            avisa(&host, "corte M: 3 textos movidos mantidos"),
            "{:?}",
            host.infos
        );
        mover_tudo_do_corte(&mut host, "M", 50.0, 0.0);
        host.infos.clear();
        refazer_agora(&mut host, "M");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            perto2(inser_do(&host, "M"), [ins0[0] + 50.0, ins0[1]]),
            "{:?}",
            inser_do(&host, "M")
        );
        // m2: o título vai para +50 com o corte (sua posição padrão na inserção nova).
        let escala = corte_gravado(&host)
            .into_iter()
            .find(|c| c.nome == "M")
            .expect("corte M")
            .escala;
        let padrao0 = titulo_padrao(ins0, escala);
        let th = titulo_de(&host, "M").expect("título de M");
        assert!(
            perto2(pos_do_texto(&host, th), [padrao0[0] + 50.0, padrao0[1]]),
            "{:?}",
            pos_do_texto(&host, th)
        );
        assert!(
            avisa(&host, "3 textos movidos mantidos"),
            "{:?}",
            host.infos
        );
        assert!(avisa(&host, "deslocado"), "{:?}", host.infos);
        let mut referencia = host_com(&lista);
        executar_corte_com(&mut referencia, &pedido_em("M", [ins0[0] + 50.0, ins0[1]]));
        for (i, id) in ids.iter().enumerate() {
            let hr = texto_do_corte(&referencia, "M", id).expect("texto de referência");
            let [x, y] = pos_do_texto(&referencia, hr);
            let esperado = if i < 3 { [x, y + 1.0] } else { [x, y] };
            let hm = texto_do_corte(&host, "M", id).expect("texto");
            assert!(perto2(pos_do_texto(&host, hm), esperado), "chamada {id}");
        }
    }

    #[test]
    fn so_o_titulo_com_textos_ja_movidos_nao_move_o_corte() {
        // T2: os quatro textos foram movidos antes (desvio 0; 1). Só o título sai 2 m: o título volta, e o
        // corte não anda (nenhuma barra se moveu).
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("M"));
        let ids = ids_do_corte(&host, "M");
        for id in &ids {
            let h = texto_do_corte(&host, "M", id).expect("texto");
            mover_texto_por(&mut host, h, 0.0, 1.0);
        }
        refazer_agora(&mut host, "M");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        mover_titulo(&mut host, "M", 2.0, 0.0);
        host.infos.clear();
        refazer_agora(&mut host, "M");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            perto2(inser_do(&host, "M"), [0.0, 0.0]),
            "{:?}",
            inser_do(&host, "M")
        );
        assert!(!avisa(&host, "deslocado"), "{:?}", host.infos);
        let mut referencia = host_com(&lista);
        executar_corte_com(&mut referencia, &pedido_vertical("M"));
        let padrao = pos_do_texto(&referencia, titulo_de(&referencia, "M").expect("título"));
        let agora = pos_do_texto(&host, titulo_de(&host, "M").expect("título"));
        assert!(perto2(agora, padrao), "o título volta à posição padrão");
    }

    #[test]
    fn so_as_barras_movidas_movem_o_corte_e_os_textos_seguem() {
        // T4: só as barras saem 50 m. O corte vai para +50; os textos e o título, que ninguém tocou,
        // ficam na posição padrão nova, e nada conta como movido.
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("M"));
        assert!(mover_so_as_barras(&mut host, "M", 50.0, 0.0) > 0);
        refazer_agora(&mut host, "M");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            perto2(inser_do(&host, "M"), [50.0, 0.0]),
            "{:?}",
            inser_do(&host, "M")
        );
        assert!(avisos_de_movidos(&host).is_empty(), "{:?}", host.infos);
        igual_ao_desenhado_em(&host, &lista, "M", [50.0, 0.0]);
    }

    /// Handles de todas as entidades do desenho, na ordem em que aparecem. Serve para ver que nada mudou.
    fn handles_de(host: &FakeHost) -> Vec<Handle> {
        host.doc.entities().map(|e| e.common().handle).collect()
    }

    /// Gira 90° (anti-horário) em torno de `centro` todas as entidades do corte `nome`, como
    /// `entities_transform rotate`. Devolve quantas girou.
    fn girar_tudo_do_corte(host: &mut FakeHost, nome: &str, centro: [f64; 2]) -> usize {
        let alvos: Vec<Handle> = host
            .doc
            .entities()
            .map(|e| e.common().handle)
            .filter(|h| e_do_corte(host, *h, nome))
            .collect();
        let mut giradas = 0;
        for ent in host.doc.entities_mut() {
            if alvos.contains(&ent.common().handle) {
                giradas += 1;
                girar90(ent, centro);
            }
        }
        giradas
    }

    /// Gira 90° (anti-horário) em torno de `c` os pontos de uma entidade (texto, linha, círculo, arcos da
    /// hachura e vértices da polilinha).
    fn girar90(ent: &mut EntityType, c: [f64; 2]) {
        let gira = |x: &mut f64, y: &mut f64| {
            let (dx, dy) = (*x - c[0], *y - c[1]);
            *x = c[0] - dy;
            *y = c[1] + dx;
        };
        match ent {
            EntityType::Text(t) => gira(&mut t.insertion_point.x, &mut t.insertion_point.y),
            EntityType::Line(l) => {
                gira(&mut l.start.x, &mut l.start.y);
                gira(&mut l.end.x, &mut l.end.y);
            }
            EntityType::Circle(ci) => gira(&mut ci.center.x, &mut ci.center.y),
            EntityType::Hatch(h) => {
                for caminho in h.paths.iter_mut() {
                    for borda in caminho.edges.iter_mut() {
                        if let BoundaryEdge::CircularArc(arco) = borda {
                            gira(&mut arco.center.x, &mut arco.center.y);
                        }
                    }
                }
            }
            EntityType::LwPolyline(p) => {
                for v in p.vertices.iter_mut() {
                    gira(&mut v.location.x, &mut v.location.y);
                }
            }
            _ => {}
        }
    }

    #[test]
    fn barras_andando_de_modos_diferentes_recusam_o_refazer() {
        // T5: o corte inteiro sai 50 m e depois uma hachura sai mais 1 m em y. As barras não andaram juntas:
        // o refazer recusa com a saída, sem gravar nem apagar nada (entidades, handles e XRecord iguais).
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("M"));
        mover_tudo_do_corte(&mut host, "M", 50.0, 0.0);
        let hachura = primeira_hachura(&host, "M");
        mover_entidade(&mut host, hachura, 0.0, 1.0);
        let handles_antes = handles_de(&host);
        host.infos.clear();
        refazer_agora(&mut host, "M");
        assert!(
            host.erros.iter().any(|e| e.contains(
                "as barras do corte M saíram do lugar de modos diferentes (movidas uma a uma, giradas ou \
                 copiadas); desfaça, apague as barras soltas ou a cópia inteira (com os textos e o título) \
                 ou mova o corte inteiro, e refaça"
            )),
            "{:?}",
            host.erros
        );
        assert_eq!(handles_de(&host), handles_antes);
        assert!(
            perto2(inser_do(&host, "M"), [0.0, 0.0]),
            "{:?}",
            inser_do(&host, "M")
        );
        assert!(host.infos.is_empty(), "{:?}", host.infos);
    }

    #[test]
    fn refazer_um_chamado_direto_com_barras_desencontradas_recusa_sem_gravar_nem_apagar() {
        // m1: a 2ª camada da recusa (dentro de `refazer_um`), sem passar pela conferência do `Todos`.
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("M"));
        mover_tudo_do_corte(&mut host, "M", 50.0, 0.0);
        let hachura = primeira_hachura(&host, "M");
        mover_entidade(&mut host, hachura, 0.0, 1.0);
        let handles = handles_de(&host);
        host.infos.clear();
        let corte = corte_gravado(&host)
            .into_iter()
            .find(|c| c.nome == "M")
            .expect("M");
        let lista_lida = ler_lista(&host).expect("lista");
        let r = refazer_um(&mut host, &corte, &lista_lida);
        assert!(r.is_err_and(|e| e.contains("as barras do corte M saíram do lugar")));
        assert_eq!(handles_de(&host), handles);
        assert!(perto2(inser_do(&host, "M"), [0.0, 0.0]));
        assert!(host.infos.is_empty(), "{:?}", host.infos);
    }

    #[test]
    fn todos_com_um_desencontrado_nao_refaz_nenhum() {
        // M sai 50 m inteiro (refazível) e o N tem uma hachura 1 m fora das outras: o Todos confere os dois
        // antes do laço e recusa; nada muda em nenhum dos dois.
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("M"));
        executar_corte_com(&mut host, &pedido_em("N", [100.0, 0.0]));
        mover_tudo_do_corte(&mut host, "M", 50.0, 0.0);
        let hachura = primeira_hachura(&host, "N");
        mover_entidade(&mut host, hachura, 0.0, 1.0);
        let handles_antes = handles_de(&host);
        host.infos.clear();
        host.eventos.clear();
        host.sujo = false;
        refazer_agora(&mut host, "Todos");
        assert!(
            host.erros
                .iter()
                .any(|e| e.contains("as barras do corte N saíram do lugar de modos diferentes")),
            "{:?}",
            host.erros
        );
        // m3: a recusa sai antes de abrir o grupo de desfazer: nenhum evento, e o desenho não fica sujo.
        assert!(host.eventos.is_empty(), "{:?}", host.eventos);
        assert!(!host.sujo);
        assert_eq!(handles_de(&host), handles_antes);
        assert!(
            perto2(inser_do(&host, "M"), [0.0, 0.0]),
            "{:?}",
            inser_do(&host, "M")
        );
        assert!(
            perto2(inser_do(&host, "N"), [100.0, 0.0]),
            "{:?}",
            inser_do(&host, "N")
        );
        assert!(host.infos.is_empty(), "{:?}", host.infos);
    }

    #[test]
    fn corte_inteiro_girado_90_graus_recusa_o_refazer() {
        // Corte inteiro girado 90° em torno de um ponto: todas as barras giram, mas cada uma tem um desvio
        // diferente. Não é deslocamento do corte, e o refazer recusa sem mexer em nada.
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("M"));
        assert!(girar_tudo_do_corte(&mut host, "M", [20.0, 20.0]) > 0);
        let handles_antes = handles_de(&host);
        refazer_agora(&mut host, "M");
        assert!(
            host.erros
                .iter()
                .any(|e| e.contains("as barras do corte M saíram do lugar de modos diferentes")),
            "{:?}",
            host.erros
        );
        assert_eq!(handles_de(&host), handles_antes);
        assert!(
            perto2(inser_do(&host, "M"), [0.0, 0.0]),
            "{:?}",
            inser_do(&host, "M")
        );
    }

    #[test]
    fn corte_inteiro_mais_uma_polilinha_das_barras_recusa() {
        // m1 (b): o corte sai 50 m e uma polilinha das barras sai mais 1 m em y. As barras andaram de modos
        // diferentes: recusa.
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("M"));
        mover_tudo_do_corte(&mut host, "M", 50.0, 0.0);
        let polilinha = host
            .doc
            .entities()
            .find(|e| {
                matches!(e, EntityType::LwPolyline(_))
                    && e_barra(e)
                    && e_do_corte(&host, e.common().handle, "M")
            })
            .map(|e| e.common().handle)
            .expect("uma polilinha das barras");
        mover_entidade(&mut host, polilinha, 0.0, 1.0);
        refazer_agora(&mut host, "M");
        assert!(
            host.erros
                .iter()
                .any(|e| e.contains("saíram do lugar de modos diferentes")),
            "{:?}",
            host.erros
        );
        assert!(
            perto2(inser_do(&host, "M"), [0.0, 0.0]),
            "{:?}",
            inser_do(&host, "M")
        );
    }

    #[test]
    fn dois_cortes_com_barras_so_o_movido_inteiro_anda() {
        // m1 (a): dois cortes com barras; só M sai 50 m inteiro. O Todos leva M para +50 e deixa N parado.
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("M"));
        executar_corte_com(&mut host, &pedido_em("N", [100.0, 0.0]));
        assert!(mover_tudo_do_corte(&mut host, "M", 50.0, 0.0) > 0);
        refazer_agora(&mut host, "Todos");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            perto2(inser_do(&host, "M"), [50.0, 0.0]),
            "{:?}",
            inser_do(&host, "M")
        );
        assert!(
            perto2(inser_do(&host, "N"), [100.0, 0.0]),
            "{:?}",
            inser_do(&host, "N")
        );
    }

    #[test]
    fn desenho_antigo_sem_origem_segue_a_regra_do_titulo() {
        // T6: as barras têm o carimbo da versão 1 (desenho de antes desta regra). Título e metade dos textos
        // saem 2 m: vale a regra do título, e o corte anda 2 m.
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("M"));
        let barras: Vec<Handle> = host
            .doc
            .entities()
            .filter(|e| e_barra(e))
            .map(|e| e.common().handle)
            .collect();
        assert!(!barras.is_empty(), "o corte tem barras");
        for h in barras {
            assert!(host.write_record(h, carimbo_corte("M")));
        }
        let ids = ids_do_corte(&host, "M");
        let titulo = titulo_do_corte(&host, "M");
        mover_texto_por(&mut host, titulo, 2.0, 0.0);
        for id in &ids[..2] {
            let h = texto_do_corte(&host, "M", id).expect("texto");
            mover_texto_por(&mut host, h, 2.0, 0.0);
        }
        refazer_agora(&mut host, "M");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            perto2(inser_do(&host, "M"), [2.0, 0.0]),
            "{:?}",
            inser_do(&host, "M")
        );
    }

    #[test]
    fn desenho_recusado_nao_diz_deslocado() {
        // T7 (m15): o corte saiu 50 m, o refazer não consegue desenhar. O XRecord volta à inserção de
        // antes e nenhum aviso de deslocamento sai.
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("M"));
        mover_tudo_do_corte(&mut host, "M", 50.0, 0.0);
        host.recusa_entidades = true;
        refazer_agora(&mut host, "M");
        assert!(
            host.erros.iter().any(|e| e.contains("recusou")),
            "{:?}",
            host.erros
        );
        assert!(
            perto2(inser_do(&host, "M"), [0.0, 0.0]),
            "{:?}",
            inser_do(&host, "M")
        );
        assert!(!avisa(&host, "deslocado"), "{:?}", host.infos);
    }

    #[test]
    fn carimbo_das_barras_guarda_a_posicao_desenhada() {
        // T9: toda hachura, círculo e polilinha de barra leva o carimbo versão 2 com a posição de
        // origem igual à posição em que foi desenhada.
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("M"));
        let mut hachuras = 0;
        let mut polilinhas = 0;
        for ent in host.doc.entities() {
            if !e_barra(ent) {
                continue;
            }
            let r = host
                .read_record(ent.common().handle, APP_XDATA)
                .expect("carimbo das barras");
            let origem = origem_do_carimbo_geometria(r, "M").expect("versão 2 com origem");
            let atual = posicao_da_barra(ent).expect("posição da barra");
            assert!(perto2(origem, atual), "{origem:?} ≠ {atual:?}");
            match ent {
                EntityType::Hatch(_) => hachuras += 1,
                EntityType::LwPolyline(_) => polilinhas += 1,
                _ => {}
            }
        }
        assert!(
            hachuras > 0 && polilinhas > 0,
            "hachuras {hachuras}, polilinhas {polilinhas}"
        );
    }
}

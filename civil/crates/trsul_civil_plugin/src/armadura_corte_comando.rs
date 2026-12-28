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
use aco_lista::concreto::PecaConcreto;
use civil_base::tol;
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue};
use ocs_plugin_api::host::{
    CommandStep, EntityType, Handle, HostApi, HostSettingValue, InteractiveCommand, PreviewWire,
    TableOperation, XDataValue,
};

use crate::armadura_3d::criar_em_lotes;
use crate::armadura_concreto;
#[cfg(test)]
use crate::armadura_corte::montar;
use crate::armadura_corte::{
    CLASSE_CORTE, CLASSE_CORTE_TEXTO, CamposCorte, CorteGravado, Montagem, camada_corte,
    cortes_para_entradas, desenhar_corte, e_carimbo_de_concreto, entidades_do_corte,
    entradas_para_cortes, montar_com_concreto, nome_padrao, origem_do_carimbo_geometria,
    posicao_da_barra, seis_casas, validar_campos,
};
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

/// Abre `TRS_ARMADURACORTE`. Sem a lista `ARMADURAS` e sem peça de concreto no desenho, só dá a mensagem.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    if let Some(motivo) = fora_do_model(host) {
        host.push_error(&motivo);
        return;
    }
    let lido = armadura_concreto::pecas_do_desenho(host).and_then(|(pecas, avisos)| {
        ler_lista_ou_vazia(host, !pecas.is_empty()).map_err(|m| com_avisos_do_concreto(m, &avisos))
    });
    if let Err(motivo) = lido {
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
    if let Some(motivo) = fora_do_model(host) {
        host.push_error(&motivo);
        return;
    }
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
        match fora_do_model(host) {
            Some(motivo) => host.push_error(&motivo),
            None => host.start_interactive(Box::new(InserirCorte)),
        }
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
    if let Some(motivo) = fora_do_model(host) {
        host.push_error(&motivo);
        return;
    }
    executar_corte_com(host, &pedido);
}

/// Valida o pedido, monta o corte e o cria num grupo de desfazer, com o XRecord `ARMADURA_CORTES`.
/// Nome repetido, janela sem área e cota só de um lado são erros: nada muda no desenho. Com peça de
/// concreto no desenho (`pecas_do_desenho`), o contorno dela sai junto, em `ARM_CORTE_CONCRETO`; sem a
/// lista `ARMADURAS`, mas com concreto, o corte sai só com o concreto. Erro ao ler o concreto: nada muda.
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
    let (pecas, avisos) = match armadura_concreto::pecas_do_desenho(host) {
        Ok(lidas) => lidas,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    // Corte só de concreto: sem lista de armaduras, mas com peça de concreto, segue com lista vazia.
    let (lista, sem_lista) = match ler_lista_ou_vazia(host, !pecas.is_empty()) {
        Ok(lida) => lida,
        Err(motivo) => {
            let motivo = com_avisos_do_concreto(motivo, &avisos);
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
    let montagem = match montar_com_concreto(&corte, &lista, &pecas) {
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
    avisar_concreto(host, COMANDO, &avisos);
    if sem_lista {
        host.push_info(&format!(
            "{COMANDO}: sem lista de armaduras no desenho; o corte sai só com o concreto"
        ));
    }
    mensagens_do_corte(
        host,
        COMANDO,
        &corte.nome,
        "desenhado",
        &montagem,
        !pecas.is_empty(),
    );
}

/// Avisos de `pecas_do_desenho` (BIM), uma vez por comando e antes do 1º corte. Saem mesmo sem nenhuma
/// peça: é o caso em que o BIM inteiro ficou fora do corte (cópia de um sólido, por exemplo).
pub(crate) fn avisar_concreto(host: &mut dyn HostApi, comando: &str, avisos: &[String]) {
    for aviso in avisos {
        host.push_info(&format!("aviso: {comando}: {aviso}"));
    }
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

/// Mensagens de um corte desenhado ou refeito: o aviso de corte vazio, e, só com peça de concreto no
/// desenho (`com_concreto`), os avisos de peça aberta e a linha do contorno do concreto. O resumo é
/// sempre a última linha.
pub(crate) fn mensagens_do_corte(
    host: &mut dyn HostApi,
    comando: &str,
    nome: &str,
    verbo: &str,
    montagem: &Montagem,
    com_concreto: bool,
) {
    if montagem.vazio {
        host.push_info(&format!("{comando}: nenhuma barra no corte {nome}"));
    }
    if com_concreto {
        for peca in &montagem.pecas_abertas {
            host.push_info(&format!(
                "aviso: {comando}: corte {nome}: a peça «{peca}» pode estar aberta; o contorno dela pode sair incompleto"
            ));
        }
        if montagem.pecas_cortadas == 0 {
            host.push_info(&format!(
                "{comando}: corte {nome}: nenhuma peça de concreto no corte"
            ));
        } else {
            host.push_info(&format!(
                "{comando}: corte {nome}: contorno do concreto de {} peça(s)",
                montagem.pecas_cortadas
            ));
        }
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

/// Corpo do refazer. `instante` é quando a janela pediu; `agora`, quando o executor roda. As peças de
/// concreto são lidas uma vez para todos os cortes do pedido (com a mesma regra de erro e de lista
/// ausente do desenho do corte).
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
    let (pecas, avisos) = match armadura_concreto::pecas_do_desenho(host) {
        Ok(lidas) => lidas,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO_REFAZER}: {motivo}"));
            return;
        }
    };
    // Corte só de concreto: sem lista de armaduras, mas com peça de concreto, segue com lista vazia.
    let (lista, sem_lista) = match ler_lista_ou_vazia(host, !pecas.is_empty()) {
        Ok(lida) => lida,
        Err(motivo) => {
            let motivo = com_avisos_do_concreto(motivo, &avisos);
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

    avisar_concreto(host, COMANDO_REFAZER, &avisos);
    if sem_lista {
        host.push_info(&format!(
            "{COMANDO_REFAZER}: sem lista de armaduras no desenho; o corte sai só com o concreto"
        ));
    }
    host.begin_undo_group(ROTULO_REFAZER);
    let mut resultado = Ok(());
    for corte in &alvos {
        if let Err(motivo) = refazer_um_com_concreto(host, corte, &lista, &pecas) {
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
pub(crate) fn confere_desencontro(
    host: &dyn HostApi,
    alvos: &[CorteGravado],
) -> Result<(), String> {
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
#[cfg(test)]
fn refazer_um(
    host: &mut dyn HostApi,
    corte: &CorteGravado,
    lista: &ListaDeFerros,
) -> Result<(), String> {
    refazer_um_com_concreto(host, corte, lista, &[])
}

/// O que o refazer de um corte faria, sem gravar nem apagar: a inserção nova (a gravada mais o deslocamento do
/// corte inteiro, com 6 casas), a montagem, as entidades que seriam criadas (com os textos movidos na posição
/// deles), as posições movidas e se o corte saiu do lugar. A prancha mede o corte com esta mesma conta.
pub(crate) struct CortePrevisto {
    pub corte: CorteGravado,
    pub montagem: Montagem,
    pub entidades: Vec<EntityType>,
    pub movidas: BTreeMap<String, [f64; 2]>,
    pub deslocado: bool,
}

/// Conta do refazer de um corte, sem mudar o desenho. Barras que saíram do lugar de modos diferentes é erro.
///
/// # Errors
/// `Desencontrado` (com a mensagem do corte) e o que `montar_com_concreto` recusa.
pub(crate) fn prever_corte(
    host: &dyn HostApi,
    corte: &CorteGravado,
    lista: &ListaDeFerros,
    pecas: &[PecaConcreto],
) -> Result<CortePrevisto, String> {
    let (atual, movidas, deslocado) = insercao_e_movidas(host, corte)?;
    let montagem = montar_com_concreto(&atual, lista, pecas)?;
    let entidades =
        entidades_do_corte(&corte.nome, &montagem.desenho, &movidas, &montagem.larguras);
    Ok(CortePrevisto {
        corte: atual,
        montagem,
        entidades,
        movidas,
        deslocado,
    })
}

/// Corte com a inserção nova (a gravada mais o deslocamento do corte inteiro, com 6 casas), as posições movidas dele
/// (absolutas no modelo) e se o corte saiu do lugar.
pub(crate) type InsercaoEMovidas = (CorteGravado, BTreeMap<String, [f64; 2]>, bool);

/// A inserção que o refazer dá ao corte, os textos movidos e se o corte saiu do lugar. `prever_corte` e a escolha de
/// folha usam esta mesma conta, para que a caixa medida na escolha seja a que o refazer desenha.
///
/// # Errors
/// `Desencontrado`: as barras saíram do lugar de modos diferentes (com a mensagem do corte).
pub(crate) fn insercao_e_movidas(
    host: &dyn HostApi,
    corte: &CorteGravado,
) -> Result<InsercaoEMovidas, String> {
    let deslocamento = deslocamento_do_corte(host, corte);
    if matches!(deslocamento, Deslocamento::Desencontrado) {
        return Err(mensagem_desencontro(&corte.nome));
    }
    let (deslocado, [dx, dy]) = match deslocamento {
        Deslocamento::Corte(d) => (true, d),
        Deslocamento::Nenhum | Deslocamento::Desencontrado => (false, [0.0, 0.0]),
    };
    let [ix, iy] = corte.insercao;
    let atual = CorteGravado {
        insercao: [seis_casas(ix + dx), seis_casas(iy + dy)],
        ..corte.clone()
    };
    let movidas = movidas_do_corte(host, &corte.nome, [dx, dy]);
    Ok((atual, movidas, deslocado))
}

/// Refaz um corte com as peças de concreto do desenho (`pecas`, vazio sem concreto). O contorno do concreto sai
/// no refazer como as barras: entra na regra do corte movido e é apagado e refeito junto. Com uma folha como aba
/// ativa, o corte é refeito no Model (sem ele, a base põe a entidade sem dono na folha), e a aba volta à de antes
/// em todo caminho, também em erro. A ida recusada sai antes de gravar e apagar: o corte e o registro ficam como
/// estavam.
pub(crate) fn refazer_um_com_concreto(
    host: &mut dyn HostApi,
    corte: &CorteGravado,
    lista: &ListaDeFerros,
    pecas: &[PecaConcreto],
) -> Result<(), String> {
    if let Some(camada) = camada_travada(host) {
        return Err(format!("camada {camada} travada; destrave e refaça"));
    }
    let Some(aba) = aba_ativa(host).filter(|a| !a.eq_ignore_ascii_case("Model")) else {
        return refazer_um_no_model(host, corte, lista, pecas);
    };
    let ida = host.table_operation(TableOperation::LayoutSetCurrent {
        name: "Model".to_owned(),
    });
    if let Err(motivo) = ida {
        voltar_aba(host, &aba);
        return Err(format!(
            "não foi para o Model para desenhar o corte {}: {motivo}",
            corte.nome
        ));
    }
    let feito = refazer_um_no_model(host, corte, lista, pecas);
    voltar_aba(host, &aba);
    feito
}

/// Corpo de `refazer_um_com_concreto`, já com o Model como aba ativa (se havia folha).
fn refazer_um_no_model(
    host: &mut dyn HostApi,
    corte: &CorteGravado,
    lista: &ListaDeFerros,
    pecas: &[PecaConcreto],
) -> Result<(), String> {
    let CortePrevisto {
        corte: atual,
        montagem,
        entidades,
        movidas,
        deslocado,
    } = prever_corte(host, corte, lista, pecas)?;
    let antes = ler_cortes(host)?;
    if deslocado {
        gravar_insercao(host, &atual)?;
    }
    let desenhado = apagar_do_corte(host, &corte.nome)
        .map(|_| ())
        .and_then(|()| criar_corte(host, entidades, &corte.nome));
    if let Err(motivo) = desenhado {
        if deslocado {
            return Err(match gravar_cortes(host, &antes) {
                Ok(()) => motivo,
                Err(falha) => format!("{motivo}; {falha}"),
            });
        }
        return Err(motivo);
    }
    if deslocado {
        host.push_info(&format!(
            "{COMANDO_REFAZER}: corte {} estava deslocado no desenho; a inserção nova foi gravada",
            corte.nome
        ));
    }
    mensagens_do_corte(
        host,
        COMANDO_REFAZER,
        &corte.nome,
        "refeito",
        &montagem,
        !pecas.is_empty(),
    );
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

/// Recusa o corte com uma folha ativa: os pontos e o desenho seriam do papel, e o corte sairia no papel
/// sem aviso. `None` se a aba é o Model (sem diferenciar maiúsculas) ou se o host não diz a aba.
fn fora_do_model(host: &dyn HostApi) -> Option<String> {
    let aba = aba_ativa(host)?;
    if aba.eq_ignore_ascii_case("Model") {
        return None;
    }
    Some(format!(
        "{COMANDO}: a folha {aba} está ativa; vá para a aba Model e rode o comando de novo"
    ))
}

/// Nome da aba ativa do desenho (`CTAB`): `Model` ou o nome da folha. `None` se o host não diz.
pub(crate) fn aba_ativa(host: &dyn HostApi) -> Option<String> {
    match host.system_variable("CTAB") {
        Some(HostSettingValue::Text(nome)) => Some(nome),
        _ => None,
    }
}

/// Volta à aba `aba`. Falha aqui é só aviso: o que já se fez no desenho fica.
pub(crate) fn voltar_aba(host: &mut dyn HostApi, aba: &str) {
    if let Err(motivo) = host.table_operation(TableOperation::LayoutSetCurrent {
        name: aba.to_owned(),
    }) {
        host.push_info(&format!("aviso: não voltou para a folha {aba}: {motivo}"));
    }
}

/// Cria as entidades de um corte refeito, em lotes, na aba ativa (o Model, em `refazer_um_com_concreto`). Erro se
/// alguma não entrou.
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

/// Primeira camada do corte (`ARM_CORTE_BARRAS`, `ARM_CORTE_PONTOS`, `ARM_CORTE_CHAMADAS`,
/// `ARM_CORTE_CONCRETO`) travada no desenho, ou `None`. A trava é `flags.locked` da camada na tabela
/// `layers`; o nome compara sem diferenciar maiúsculas.
pub(crate) fn camada_travada(host: &dyn HostApi) -> Option<&'static str> {
    [
        camada_corte("barras"),
        camada_corte("pontos"),
        camada_corte("chamadas"),
        camada_corte("concreto"),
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
pub(crate) enum Deslocamento {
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
/// legível, a mesma conta vale para os contornos do concreto; sem eles também (desenho de antes da
/// versão 2, por exemplo), vale a regra do título (`deslocamento_pelo_titulo`).
pub(crate) fn deslocamento_do_corte(host: &dyn HostApi, corte: &CorteGravado) -> Deslocamento {
    // As barras mandam. O contorno do concreto só decide num corte sem barras: a camada dele costuma ficar
    // desligada ou travada, e aí ele não vai junto quando o usuário move o corte.
    let (barras, concreto) = desvios_das_barras(host, &corte.nome);
    let desvios = if barras.is_empty() { concreto } else { barras };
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

/// Desvio (posição atual menos a origem gravada) de cada entidade do corte `nome` com carimbo versão 2
/// legível, em duas listas: as barras e o contorno do concreto.
fn desvios_das_barras(host: &dyn HostApi, nome: &str) -> (Vec<[f64; 2]>, Vec<[f64; 2]>) {
    let (mut barras, mut concreto) = (Vec::new(), Vec::new());
    for ent in host.document().entities() {
        let lido = posicao_da_barra(ent).and_then(|atual| {
            let r = host.read_record(ent.common().handle, APP_XDATA)?;
            let origem = origem_do_carimbo_geometria(r, nome)?;
            Some((desvio(atual, origem), e_carimbo_de_concreto(r)))
        });
        match lido {
            Some((d, true)) => concreto.push(d),
            Some((d, false)) => barras.push(d),
            None => {}
        }
    }
    (barras, concreto)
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

pub(crate) fn e_do_corte(host: &dyn HostApi, handle: Handle, nome: &str) -> bool {
    host.read_record(handle, APP_XDATA).is_some_and(|r| {
        matches!(
            (r.values.first(), r.values.get(2)),
            (Some(XDataValue::String(classe)), Some(XDataValue::String(n)))
                if (classe == CLASSE_CORTE || classe == CLASSE_CORTE_TEXTO) && n == nome
        )
    })
}

/// A lista e `false`; ou, sem nenhuma lista no desenho e com peça de concreto, a lista vazia e `true`.
/// Lista que existe e não se lê continua sendo erro: tratá-la como ausente faria o refazer apagar as barras.
pub(crate) fn ler_lista_ou_vazia(
    host: &dyn HostApi,
    tem_concreto: bool,
) -> Result<(ListaDeFerros, bool), String> {
    let ausente = crate::conjunto_dwg::lista_do_desenho(host)?.is_none()
        && crate::conjunto_dwg::ler_registro(host)?
            .conjuntos
            .is_empty();
    if ausente && tem_concreto {
        return Ok((ListaDeFerros::default(), true));
    }
    ler_lista(host).map(|lista| (lista, false))
}

/// Junta ao erro da lista o motivo de o concreto ter ficado de fora (peça BIM copiada, por exemplo).
pub(crate) fn com_avisos_do_concreto(motivo: String, avisos: &[String]) -> String {
    if avisos.is_empty() {
        motivo
    } else {
        format!("{motivo} ({})", avisos.join("; "))
    }
}

/// Lista de armaduras (XRecord `ARMADURAS`), com a mensagem pedida quando ela não existe.
fn ler_lista(host: &dyn HostApi) -> Result<ListaDeFerros, String> {
    crate::conjunto_dwg::ler_lista_completa(
        host,
        "nenhuma lista de armaduras no desenho; importe o IFC com TRS_ARMADURAIFC",
    )
}

/// Cortes gravados. Sem o XRecord, é lista vazia.
pub(crate) fn ler_cortes(host: &dyn HostApi) -> Result<Vec<CorteGravado>, String> {
    match host.read_xrecord(DICIONARIO, NOME_CORTES) {
        Ok(entradas) => entradas_para_cortes(&entradas),
        Err(_) => Ok(Vec::new()),
    }
}

pub(crate) fn gravar_cortes(host: &mut dyn HostApi, cortes: &[CorteGravado]) -> Result<(), String> {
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
    use crate::armadura_concreto::{
        NOME_CONCRETO, entradas_para_pecas, gravar_concreto_dwg, ler_concreto_dwg,
        pecas_para_entradas,
    };
    use crate::armadura_corte::{carimbo_corte, origem_do_carimbo_geometria, posicao_da_barra};
    use crate::armaduras::{NOME_XRECORD, executar_ifc_com_caminho, lista_para_entradas};
    use crate::bim::{XRECORD_BIM_PROJETO, criar_elemento};
    use crate::teste_host::FakeHost;
    use aco_lista::corte::EstiloChamada;
    use civil_bim::{ElementoBim, MaterialConcreto};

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

    /// Host com uma folha ativa (`aba_ativa`), com o pedido guardado de um corte vertical `A`.
    fn host_em_folha(nome: &str) -> FakeHost {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        host.aba_ativa = Some(nome.to_owned());
        guardar(pedido_vertical("A"));
        host
    }

    #[test]
    fn folha_ativa_recusa_o_inicio_sem_abrir_janela() {
        let _t = trava();
        let mut host = host_em_folha("Layout1");
        despachar(&mut host);
        assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
        assert!(host.erros[0].contains("Layout1"), "{:?}", host.erros);
        assert!(host.erros[0].contains("vá para a aba Model"));
        assert_eq!(host.janelas, 0);
        assert_eq!(host.doc.entities().count(), 0);
    }

    #[test]
    fn folha_ativa_recusa_a_janela_de_campos() {
        let _t = trava();
        let mut host = host_em_folha("Layout1");
        despachar_janela(&mut host);
        assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
        assert!(host.erros[0].contains("Layout1"), "{:?}", host.erros);
        assert_eq!(host.janelas, 0);
        assert_eq!(host.doc.entities().count(), 0);
    }

    #[test]
    fn folha_ativa_recusa_a_insercao() {
        let _t = trava();
        let mut host = host_em_folha("Layout1");
        despachar_inserir(&mut host);
        assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
        assert!(host.erros[0].contains("Layout1"), "{:?}", host.erros);
        assert_eq!(host.janelas, 0);
        assert_eq!(host.doc.entities().count(), 0);
    }

    #[test]
    fn folha_ativa_recusa_a_execucao_sem_criar_nada() {
        let _t = trava();
        let mut host = host_em_folha("Layout1");
        executar(&mut host);
        assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
        assert!(host.erros[0].contains("Layout1"), "{:?}", host.erros);
        assert_eq!(host.doc.entities().count(), 0);
        assert!(!host.xrecords.contains_key("ARMADURA_CORTES"));
        assert!(host.sequencia.is_empty(), "{:?}", host.sequencia);
        assert!(!host.sujo);
    }

    #[test]
    fn folha_com_nome_que_comeca_por_model_tambem_recusa() {
        let _t = trava();
        for nome in ["Modelo", "Model 2"] {
            let mut host = host_em_folha(nome);
            despachar(&mut host);
            assert_eq!(host.erros.len(), 1, "{nome}: {:?}", host.erros);
            assert!(host.erros[0].contains(nome), "{:?}", host.erros);
            assert_eq!(host.janelas, 0);
        }
    }

    #[test]
    fn folha_ativa_recusa_o_inicio_antes_de_ler_o_desenho() {
        let _t = trava();
        // Sem lista nem concreto: a mensagem é a da folha, não a da lista que falta.
        let mut host = FakeHost {
            aba_ativa: Some("Layout1".to_owned()),
            ..FakeHost::default()
        };
        despachar(&mut host);
        assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
        assert!(host.erros[0].contains("Layout1"), "{:?}", host.erros);
    }

    #[test]
    fn folha_ativa_sem_pedido_os_passos_internos_dizem_que_sao_internos() {
        let _t = trava();
        for passo in [despachar_janela, despachar_inserir, executar] {
            let mut host = host_em_folha("Layout1");
            if let Ok(mut guarda) = PENDENTE.lock() {
                *guarda = None;
            }
            passo(&mut host);
            assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
            assert!(host.erros[0].contains("é interno"), "{:?}", host.erros);
        }
    }

    #[test]
    fn folha_ativa_na_execucao_consome_o_pedido() {
        let _t = trava();
        let mut host = host_em_folha("Layout1");
        executar(&mut host);
        host.aba_ativa = None;
        executar(&mut host);
        assert_eq!(host.erros.len(), 2, "{:?}", host.erros);
        assert!(host.erros[1].contains("é interno"), "{:?}", host.erros);
        assert_eq!(host.doc.entities().count(), 0);
    }

    #[test]
    fn model_em_maiusculas_segue_como_antes() {
        let _t = trava();
        let mut host = host_em_folha("MODEL");
        despachar(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(host.janelas, 1);
    }

    #[test]
    fn sem_ctab_o_corte_segue_como_antes() {
        let _t = trava();
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        host.sem_ctab = true;
        guardar(pedido_vertical("A"));
        despachar(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(host.janelas, 1);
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

    /// Caixa de concreto de `lo` a `hi`, com as 6 faces (mesmo formato dos testes da biblioteca).
    fn caixa_de_teste(id: &str, lo: [f64; 3], hi: [f64; 3]) -> PecaConcreto {
        let [x0, y0, z0] = lo;
        let [x1, y1, z1] = hi;
        let quads: [[[f64; 3]; 4]; 6] = [
            [[x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0]],
            [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
            [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
            [[x0, y1, z0], [x1, y1, z0], [x1, y1, z1], [x0, y1, z1]],
            [[x0, y0, z0], [x0, y1, z0], [x0, y1, z1], [x0, y0, z1]],
            [[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]],
        ];
        PecaConcreto {
            id: id.into(),
            tipo: "Pilar".into(),
            nome: id.into(),
            solidos: vec![quads.iter().map(|q| vec![q.to_vec()]).collect()],
            aberturas: Vec::new(),
        }
    }

    /// Caixa de (10; 20; 0) a (11; 20,6; 3): o plano vertical de `pedido_vertical` (x = 10,5) a corta.
    fn caixa_cortada() -> PecaConcreto {
        caixa_de_teste("P1", [10.0, 20.0, 0.0], [11.0, 20.6, 3.0])
    }

    /// Polilinhas do concreto no desenho, como `(fechada, pontos)`, na ordem das entidades.
    fn polilinhas_de_concreto(host: &FakeHost) -> Vec<(bool, Vec<[f64; 2]>)> {
        host.doc
            .entities()
            .filter_map(|e| {
                if e.common().layer != "ARM_CORTE_CONCRETO" {
                    return None;
                }
                let EntityType::LwPolyline(p) = e else {
                    return None;
                };
                Some((
                    p.is_closed,
                    p.vertices
                        .iter()
                        .map(|v| [v.location.x, v.location.y])
                        .collect(),
                ))
            })
            .collect()
    }

    fn handles_de_concreto(host: &FakeHost) -> Vec<Handle> {
        host.doc
            .entities()
            .filter(|e| e.common().layer == "ARM_CORTE_CONCRETO")
            .map(|e| e.common().handle)
            .collect()
    }

    /// Posição e camada de cada entidade do desenho que não é do concreto, em ordem fixa (para comparar
    /// o corte antes e depois do refazer, sem depender dos handles).
    fn geometria_sem_concreto(host: &FakeHost) -> Vec<(String, [f64; 2])> {
        let mut saida: Vec<(String, [f64; 2])> = host
            .doc
            .entities()
            .filter(|e| e.common().layer != "ARM_CORTE_CONCRETO")
            .filter_map(|e| {
                let p = match e {
                    EntityType::Line(l) => [l.start.x, l.start.y],
                    EntityType::Text(t) => [t.insertion_point.x, t.insertion_point.y],
                    outra => posicao_da_barra(outra)?,
                };
                Some((e.common().layer.clone(), p))
            })
            .collect();
        saida.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then(a.1[0].total_cmp(&b.1[0]))
                .then(a.1[1].total_cmp(&b.1[1]))
        });
        saida
    }

    fn gravar_concreto(host: &mut FakeHost, pecas: &[PecaConcreto]) {
        gravar_concreto_dwg(host, pecas).expect("concreto gravado");
    }

    fn ocorrencias(host: &FakeHost, trecho: &str) -> usize {
        host.infos.iter().filter(|m| m.contains(trecho)).count()
    }

    fn posicao_info(host: &FakeHost, trecho: &str) -> Option<usize> {
        host.infos.iter().position(|m| m.contains(trecho))
    }

    #[test]
    fn corte_desenha_concreto() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        gravar_concreto(&mut host, &[caixa_cortada()]);
        executar_corte_com(&mut host, &pedido_vertical("C"));
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(!polilinhas_de_concreto(&host).is_empty());
        assert_eq!(
            contar(&host, |e| e.common().layer == "ARM_CORTE_CONCRETO"),
            polilinhas_de_concreto(&host).len()
        );
        let aviso = posicao_info(
            &host,
            "TRS_ARMADURACORTE: corte C: contorno do concreto de 1 peça(s)",
        )
        .expect("linha do concreto");
        let resumo = posicao_info(&host, "TRS_ARMADURACORTE: corte C desenhado:").expect("resumo");
        assert!(aviso < resumo, "{:?}", host.infos);
        assert_eq!(resumo, host.infos.len() - 1, "o resumo é a última linha");
        assert_eq!(
            host.sequencia
                .iter()
                .filter(|s| s.starts_with("begin:"))
                .count(),
            1
        );
        assert_eq!(host.sequencia.iter().filter(|s| *s == "end").count(), 1);
    }

    #[test]
    fn corte_sem_concreto_mensagens_iguais() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("C"));
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(host.infos.len(), 1, "{:?}", host.infos);
        assert!(!host.infos.iter().any(|m| m.contains("concreto")));
        assert_eq!(
            contar(&host, |e| e.common().layer == "ARM_CORTE_CONCRETO"),
            0
        );
        let (pontos, chamadas) = esperado_vertical(&lista, &pedido_vertical("C"));
        assert_eq!(hachuras(&host), pontos);
        assert_eq!(textos(&host), chamadas + 1);
    }

    #[test]
    fn corte_so_concreto_sem_lista() {
        let mut host = FakeHost::default();
        gravar_concreto(&mut host, &[caixa_cortada()]);
        executar_corte_com(&mut host, &pedido_vertical("S"));
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            host.infos
                .iter()
                .any(|m| m.contains("nenhuma barra no corte S"))
        );
        assert!(!polilinhas_de_concreto(&host).is_empty());
        assert!(host.xrecords.contains_key("ARMADURA_CORTES"));
    }

    #[test]
    fn corte_sem_lista_sem_concreto() {
        let mut host = FakeHost::default();
        executar_corte_com(&mut host, &pedido_vertical("N"));
        assert!(
            host.erros
                .iter()
                .any(|e| e.contains("nenhuma lista de armaduras no desenho")),
            "{:?}",
            host.erros
        );
        assert_eq!(host.doc.entities().count(), 0);
    }

    #[test]
    fn concreto_ilegivel_recusa() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        host.xrecords
            .insert(NOME_CONCRETO.to_owned(), vec![XRecordEntry::int16(70, 9)]);
        let entidades = host.doc.entities().count();
        let xrecords = host.xrecords.clone();
        executar_corte_com(&mut host, &pedido_vertical("I"));
        assert!(
            host.erros
                .iter()
                .any(|e| e.contains("concreto do desenho ilegível")),
            "{:?}",
            host.erros
        );
        assert_eq!(host.doc.entities().count(), entidades);
        assert_eq!(host.xrecords, xrecords);
    }

    #[test]
    fn concreto_ilegivel_recusa_o_refazer() {
        let _trava = trava();
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("I"));
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        host.xrecords
            .insert(NOME_CONCRETO.to_owned(), vec![XRecordEntry::int16(70, 9)]);
        let entidades = host.doc.entities().count();
        let xrecords = host.xrecords.clone();
        refazer_agora(&mut host, "I");
        assert!(
            host.erros
                .iter()
                .any(|e| e.contains("concreto do desenho ilegível")),
            "{:?}",
            host.erros
        );
        assert_eq!(host.doc.entities().count(), entidades);
        assert_eq!(host.xrecords, xrecords);
    }

    #[test]
    fn refazer_nao_duplica() {
        let _trava = trava();
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        gravar_concreto(&mut host, &[caixa_cortada()]);
        executar_corte_com(&mut host, &pedido_vertical("R"));
        let antes = polilinhas_de_concreto(&host);
        assert!(!antes.is_empty());
        refazer_agora(&mut host, "R");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(polilinhas_de_concreto(&host), antes);
    }

    #[test]
    fn refazer_corte_antigo_ganha_concreto() {
        let _trava = trava();
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("G"));
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let antes = geometria_sem_concreto(&host);
        assert!(!antes.is_empty());
        gravar_concreto(&mut host, &[caixa_cortada()]);
        refazer_agora(&mut host, "G");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(!polilinhas_de_concreto(&host).is_empty());
        let depois = geometria_sem_concreto(&host);
        assert_eq!(antes.len(), depois.len());
        for (a, b) in antes.iter().zip(&depois) {
            assert_eq!(a.0, b.0);
            assert!(perto2(a.1, b.1), "{:?} e {:?}", a.1, b.1);
        }
    }

    #[test]
    fn refazer_corte_movido_com_concreto() {
        let _trava = trava();
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        gravar_concreto(&mut host, &[caixa_cortada()]);
        executar_corte_com(&mut host, &pedido_vertical("M"));
        let ins = inser_do(&host, "M");
        let antes = polilinhas_de_concreto(&host);
        assert!(mover_tudo_do_corte(&mut host, "M", 50.0, 0.0) > 0);
        refazer_agora(&mut host, "M");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(perto2(inser_do(&host, "M"), [ins[0] + 50.0, ins[1]]));
        let depois = polilinhas_de_concreto(&host);
        assert_eq!(antes.len(), depois.len());
        for ((_, a), (_, b)) in antes.iter().zip(&depois) {
            assert_eq!(a.len(), b.len());
            for (p, q) in a.iter().zip(b) {
                assert!((q[0] - (p[0] + 50.0)).abs() < 1e-6, "{p:?} {q:?}");
                assert!((q[1] - p[1]).abs() < 1e-6, "{p:?} {q:?}");
            }
        }
        assert_eq!(ocorrencias(&host, "estava deslocado"), 1);
    }

    #[test]
    fn refazer_concreto_movido_sozinho_volta() {
        // Com barras no corte, as barras decidem: o concreto movido sozinho não recusa e volta ao lugar.
        let _trava = trava();
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        gravar_concreto(&mut host, &[caixa_cortada()]);
        executar_corte_com(&mut host, &pedido_vertical("S1"));
        let antes = polilinhas_de_concreto(&host);
        let h = *handles_de_concreto(&host).first().expect("concreto");
        mover_entidade(&mut host, h, 1.0, 0.0);
        refazer_agora(&mut host, "S1");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let depois = polilinhas_de_concreto(&host);
        assert_eq!(antes.len(), depois.len());
        for ((_, a), (_, b)) in antes.iter().zip(&depois) {
            assert_eq!(a.len(), b.len());
            for (p, q) in a.iter().zip(b) {
                assert!(
                    (q[0] - p[0]).abs() < 1e-6 && (q[1] - p[1]).abs() < 1e-6,
                    "{p:?} {q:?}"
                );
            }
        }
    }

    #[test]
    fn refazer_corte_so_concreto_movido_grava_insercao_nova() {
        // Corte sem barras: o concreto decide o deslocamento. Movido de (50; 0), a inserção nova é a antiga + (50; 0).
        let _trava = trava();
        let mut host = FakeHost::default();
        gravar_concreto(&mut host, &[caixa_cortada()]);
        executar_corte_com(&mut host, &pedido_vertical("SC"));
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let ins = inser_do(&host, "SC");
        assert!(mover_tudo_do_corte(&mut host, "SC", 50.0, 0.0) > 0);
        refazer_agora(&mut host, "SC");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(perto2(inser_do(&host, "SC"), [ins[0] + 50.0, ins[1]]));
        assert_eq!(
            ocorrencias(&host, "estava deslocado"),
            1,
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn refazer_concreto_apagado() {
        let _trava = trava();
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        gravar_concreto(&mut host, &[caixa_cortada()]);
        executar_corte_com(&mut host, &pedido_vertical("AP"));
        let antes = polilinhas_de_concreto(&host);
        assert!(!antes.is_empty());
        let apagadas = host.remove_entities(handles_de_concreto(&host));
        assert!(apagadas.iter().all(|ok| *ok));
        assert!(polilinhas_de_concreto(&host).is_empty());
        refazer_agora(&mut host, "AP");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(polilinhas_de_concreto(&host), antes);
    }

    #[test]
    fn camada_concreto_travada() {
        let _trava = trava();
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        gravar_concreto(&mut host, &[caixa_cortada()]);
        executar_corte_com(&mut host, &pedido_vertical("T"));
        let mut camada = ocs_plugin_api::host::document::Layer::new("ARM_CORTE_CONCRETO");
        camada.flags.locked = true;
        host.doc.layers.add(camada).expect("camada");
        let entidades = host.doc.entities().count();
        refazer_agora(&mut host, "T");
        assert!(
            host.erros
                .iter()
                .any(|e| e.contains("camada ARM_CORTE_CONCRETO travada; destrave e refaça")),
            "{:?}",
            host.erros
        );
        assert_eq!(host.doc.entities().count(), entidades);
    }

    #[test]
    fn refazer_todos_le_uma_vez() {
        let _trava = trava();
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        gravar_concreto(&mut host, &[caixa_cortada()]);
        executar_corte_com(&mut host, &pedido_vertical("A"));
        let sem_barras = Pedido {
            a: [5000.0, -1000.0, 0.0],
            b: [5000.0, 1000.0, 0.0],
            campos: Some(campos("B", true)),
            insercao: Some([100.0, 0.0]),
        };
        executar_corte_com(&mut host, &sem_barras);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        // Um projeto BIM com esquema que não se lê: vira aviso de BIM, e o concreto segue.
        host.xrecords.insert(
            XRECORD_BIM_PROJETO.to_owned(),
            vec![XRecordEntry::int16(70, 9)],
        );
        host.infos.clear();
        refazer_agora(&mut host, TODOS);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(
            ocorrencias(
                &host,
                "aviso: TRS_ARMADURACORTEREFAZER: peças BIM fora do corte"
            ),
            1,
            "{:?}",
            host.infos
        );
        // A corta a peça; B (plano em x = 5000) não corta: a linha de B é a de «nenhuma peça».
        assert_eq!(ocorrencias(&host, "contorno do concreto de"), 1);
        assert_eq!(
            ocorrencias(
                &host,
                "TRS_ARMADURACORTEREFAZER: corte B: nenhuma peça de concreto no corte"
            ),
            1,
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn peca_bim_no_corte() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        criar_elemento(
            &mut host,
            ElementoBim::PilarRetangular {
                id: "B1".to_owned(),
                pavimento: "Térreo".to_owned(),
                // Base em x = 10,4: a peça cruza o plano x = 10,5 (o teste confere o contorno).
                base: [10.4, 20.0, 0.0],
                largura: 0.3,
                profundidade: 0.4,
                altura: 3.0,
                rotacao_rad: 0.0,
                material: MaterialConcreto::padrao(),
            },
        )
        .expect("pilar BIM");
        executar_corte_com(&mut host, &pedido_vertical("B"));
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(!polilinhas_de_concreto(&host).is_empty());
        assert_eq!(
            ocorrencias(
                &host,
                "TRS_ARMADURACORTE: corte B: contorno do concreto de 1 peça(s)"
            ),
            1,
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn concreto_sem_corte_avisa_nenhuma() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        gravar_concreto(
            &mut host,
            &[caixa_de_teste("P2", [20.0, 20.0, 0.0], [21.0, 20.6, 3.0])],
        );
        executar_corte_com(&mut host, &pedido_vertical("Z"));
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(
            ocorrencias(
                &host,
                "TRS_ARMADURACORTE: corte Z: nenhuma peça de concreto no corte"
            ),
            1
        );
        assert_eq!(ocorrencias(&host, "contorno do concreto de"), 0);
        assert!(polilinhas_de_concreto(&host).is_empty());
    }

    #[test]
    fn peca_aberta_avisa_antes_do_resumo() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        // Sem a face de cima: o contorno sai com pontas soltas.
        let mut aberta = caixa_cortada();
        aberta.solidos[0].remove(1);
        gravar_concreto(&mut host, &[aberta]);
        executar_corte_com(&mut host, &pedido_vertical("O"));
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let aviso = posicao_info(
            &host,
            "aviso: TRS_ARMADURACORTE: corte O: a peça «P1» pode estar aberta; o contorno dela pode sair incompleto",
        )
        .expect("aviso de peça aberta");
        let resumo = posicao_info(&host, "TRS_ARMADURACORTE: corte O desenhado:").expect("resumo");
        assert!(aviso < resumo, "{:?}", host.infos);
        assert_eq!(resumo, host.infos.len() - 1);
    }

    #[test]
    fn bim_sem_concreto_avisa() {
        // Sem concreto de IFC, o aviso do BIM (projeto que não se lê) sai mesmo assim: antes ficava calado.
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        host.xrecords.insert(
            XRECORD_BIM_PROJETO.to_owned(),
            vec![XRecordEntry::int16(70, 9)],
        );
        executar_corte_com(&mut host, &pedido_vertical("NB"));
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(
            ocorrencias(&host, "aviso: TRS_ARMADURACORTE: peças BIM fora do corte"),
            1,
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn aviso_bim_no_corte_com_concreto() {
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        gravar_concreto(&mut host, &[caixa_cortada()]);
        // Projeto BIM que não se lê: o concreto segue e o aviso sai uma vez, antes do resumo.
        host.xrecords.insert(
            XRECORD_BIM_PROJETO.to_owned(),
            vec![XRecordEntry::int16(70, 9)],
        );
        executar_corte_com(&mut host, &pedido_vertical("AV"));
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(
            ocorrencias(&host, "aviso: TRS_ARMADURACORTE: peças BIM fora do corte"),
            1,
            "{:?}",
            host.infos
        );
        let aviso = posicao_info(&host, "aviso: TRS_ARMADURACORTE: peças BIM fora do corte")
            .expect("aviso");
        let resumo = posicao_info(&host, "TRS_ARMADURACORTE: corte AV desenhado:").expect("resumo");
        assert!(aviso < resumo, "{:?}", host.infos);
        assert_eq!(resumo, host.infos.len() - 1);
    }

    #[test]
    fn refazer_sem_lista_so_com_concreto() {
        let _trava = trava();
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        gravar_concreto(&mut host, &[caixa_cortada()]);
        executar_corte_com(&mut host, &pedido_vertical("SL"));
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        // Sem a lista ARMADURAS, o refazer segue com o concreto (o corte sai só com o contorno dele).
        host.xrecords.remove(NOME_XRECORD);
        let antes = polilinhas_de_concreto(&host);
        assert!(!antes.is_empty());
        refazer_agora(&mut host, "SL");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        // Sem barra nem chamada, a caixa do desenho é a do concreto: o contorno vai para a inserção (0; 0),
        // com a mesma forma (0,6 de largura e 3 de altura).
        let depois = polilinhas_de_concreto(&host);
        assert_eq!(depois.len(), antes.len());
        let (fechada, pontos) = depois.first().expect("contorno");
        assert!(*fechada);
        for esperado in [[0.0, 0.0], [0.0, 3.0], [0.6, 3.0], [0.6, 0.0]] {
            assert!(pontos.iter().any(|p| perto2(*p, esperado)), "{esperado:?}");
        }
    }

    #[test]
    fn refazer_sem_lista_sem_concreto_da_erro() {
        let _trava = trava();
        let lista = lista_sintetica();
        let mut host = host_com(&lista);
        executar_corte_com(&mut host, &pedido_vertical("SE"));
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        host.xrecords.remove(NOME_XRECORD);
        let entidades = host.doc.entities().count();
        refazer_agora(&mut host, "SE");
        assert!(
            host.erros
                .iter()
                .any(|e| e.contains("nenhuma lista de armaduras no desenho")),
            "{:?}",
            host.erros
        );
        assert_eq!(host.doc.entities().count(), entidades);
    }

    fn pilar_bim(id: &str, altura: f64) -> ElementoBim {
        ElementoBim::PilarRetangular {
            id: id.to_owned(),
            pavimento: "Térreo".to_owned(),
            base: [10.4, 20.3, 0.0],
            largura: 0.4,
            profundidade: 0.6,
            altura,
            rotacao_rad: 0.0,
            material: MaterialConcreto::padrao(),
        }
    }

    const DADOS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../aco_lista/tests/dados/");

    fn dado(nome: &str) -> String {
        std::fs::read_to_string(format!("{DADOS}{nome}")).expect("IFC sintético")
    }

    fn importar(host: &mut FakeHost, nome: &str, texto: &str) {
        let arquivo = std::env::temp_dir().join(format!("trsul-{nome}-{}.ifc", std::process::id()));
        std::fs::write(&arquivo, texto).expect("IFC");
        executar_ifc_com_caminho(host, &arquivo);
        let _ = std::fs::remove_file(&arquivo);
    }

    /// Sintético de concreto com toda a geometria num tipo que o leitor não conhece (comum no IFC4).
    fn concreto_ilegivel() -> String {
        dado("concreto_sintetico.ifc")
            .replace("IFCEXTRUDEDAREASOLID(", "IFCTRIANGULATEDFACESET(")
            .replace("IFCFACETEDBREP(", "IFCTRIANGULATEDFACESET(")
    }

    /// Barras do sintético de eixo mais o corpo de `concreto`, com os ids dele longe dos das barras.
    fn misto(concreto: &str) -> String {
        let barras = dado("eixos_sintetico.ifc");
        let corpo = concreto
            .split("DATA;")
            .nth(1)
            .and_then(|t| t.split("ENDSEC;").next())
            .expect("corpo")
            .replace('#', "#9000");
        let fim = barras.rfind("ENDSEC;").expect("fim");
        format!("{}{corpo}{}", &barras[..fim], &barras[fim..])
    }

    // ---- Defeitos ----

    #[test]
    fn defeito_b1_lista_ilegivel_com_concreto_nao_apaga_as_barras() {
        let _trava = trava();
        let mut host = host_com(&lista_sintetica());
        gravar_concreto(&mut host, &[caixa_cortada()]);
        executar_corte_com(&mut host, &pedido_vertical("I"));
        let antes = (hachuras(&host), textos(&host));
        assert!(antes.0 > 0);
        // Lista de um plugin mais novo: existe, mas este não a lê.
        host.xrecords
            .insert(NOME_XRECORD.to_owned(), vec![XRecordEntry::int16(70, 99)]);
        refazer_agora(&mut host, "I");
        assert_eq!(
            (hachuras(&host), textos(&host)),
            antes,
            "as barras sumiram; infos {:?}",
            host.infos
        );
        assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
    }

    #[test]
    fn defeito_i1_ifc_so_de_concreto_ilegivel_nao_toca_na_lista() {
        let mut host = host_com(&lista_sintetica());
        gravar_concreto(&mut host, &[caixa_cortada()]);
        let antes = host.xrecords.clone();
        importar(&mut host, "ilegivel", &concreto_ilegivel());
        assert_eq!(host.xrecords, antes, "infos {:?}", host.infos);
        assert_eq!(
            ocorrencias(&host, "aviso: concreto: "),
            8,
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn defeito_i1_ifc_misto_com_concreto_ilegivel_avisa() {
        let mut host = FakeHost::default();
        importar(&mut host, "misto-ilegivel", &misto(&concreto_ilegivel()));
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(
            ocorrencias(&host, "aviso: concreto: "),
            8,
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn defeito_i2_bim_todo_fora_do_corte_avisa() {
        let _trava = trava();
        let mut host = host_com(&lista_sintetica());
        let h = criar_elemento(&mut host, pilar_bim("P1", 3.0)).expect("pilar");
        executar_corte_com(&mut host, &pedido_vertical("B"));
        assert_eq!(polilinhas_de_concreto(&host).len(), 1);
        // Cópia do sólido com o carimbo do BIM, como o COPY da base.
        let mut copia = host.doc.get_entity(h).expect("sólido").clone();
        copia.common_mut().handle = Handle::NULL;
        let r = host.read_record(h, "TRSBIM").expect("carimbo").clone();
        copia.common_mut().extended_data.add_record(r);
        assert!(!host.add_entity(copia).is_null());
        host.infos.clear();
        refazer_agora(&mut host, "B");
        assert!(polilinhas_de_concreto(&host).is_empty());
        let aviso = "aviso: TRS_ARMADURACORTEREFAZER: peças BIM fora do corte";
        assert_eq!(ocorrencias(&host, aviso), 1, "{:?}", host.infos);
    }

    #[test]
    fn defeito_i3_corte_movido_com_o_concreto_parado_leva_o_concreto() {
        let _trava = trava();
        let mut host = host_com(&lista_sintetica());
        gravar_concreto(&mut host, &[caixa_cortada()]);
        executar_corte_com(&mut host, &pedido_vertical("E"));
        let antes = polilinhas_de_concreto(&host);
        // Camada do concreto desligada ou travada: o contorno fica para trás no MOVE.
        mover_do_corte(&mut host, "E", 50.0, 0.0, |e| {
            e.common().layer != "ARM_CORTE_CONCRETO"
        });
        refazer_agora(&mut host, "E");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let depois = polilinhas_de_concreto(&host);
        assert_eq!(antes.len(), depois.len());
        assert!((depois[0].1[0][0] - antes[0].1[0][0] - 50.0).abs() < 1e-9);
    }

    #[test]
    fn defeito_d1_sem_lista_e_com_concreto_o_primeiro_passo_abre() {
        let mut host = FakeHost::default();
        gravar_concreto(&mut host, &[caixa_cortada()]);
        despachar(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(host.janelas, 1);
    }

    // ---- Buracos de teste (mutantes vivos) ----

    #[test]
    fn duas_aberturas_e_espaco_no_numero() {
        let face = |x: f64| vec![vec![[x, 0.0, 0.0], [x, 1.0, 0.0], [x, 1.0, 1.0]]];
        let mut p = caixa_cortada();
        p.aberturas = vec![vec![face(1.0)], vec![face(2.0), face(3.0)]];
        let volta =
            entradas_para_pecas(&pecas_para_entradas(&[p.clone()]).expect("grava")).expect("lê");
        assert_eq!(volta, vec![p]); // O03
        let e: Vec<XRecordEntry> = std::iter::once(XRecordEntry::int16(70, 1))
            .chain(["P|a|b|c", "S", "F| 1,2,3"].map(|l| XRecordEntry::string(1, l)))
            .collect();
        assert!(entradas_para_pecas(&e).is_err()); // O01
    }

    #[test]
    fn z_nao_finito_recusa() {
        let mut p = caixa_cortada();
        p.solidos[0][0][0][1][2] = f64::INFINITY;
        assert!(pecas_para_entradas(&[p]).is_err()); // O04
    }

    #[test]
    fn todos_os_avisos_do_bim_saem() {
        let mut host = FakeHost::default();
        criar_elemento(&mut host, pilar_bim("P1", 3.0)).expect("P1");
        criar_elemento(&mut host, pilar_bim("P2", 3.0)).expect("P2");
        let entradas = host.xrecords.get_mut(XRECORD_BIM_PROJETO).expect("projeto");
        for e in entradas {
            if let XRecordValue::String(t) = &mut e.value
                && t.contains(".altura = ")
            {
                *t = t.replace("= 3", "= 0");
            }
        }
        let (_, avisos) = crate::armadura_concreto::pecas_do_desenho(&host).expect("lê");
        assert_eq!(avisos.len(), 2, "{avisos:?}"); // O05
    }

    #[test]
    fn falha_do_concreto_fecha_o_grupo_de_desfazer() {
        let mut host = host_com(&lista_sintetica());
        gravar_concreto(&mut host, &[caixa_cortada()]);
        host.falha_update = Some(NOME_CONCRETO.to_owned());
        importar(
            &mut host,
            "falha-concreto",
            &misto(&dado("concreto_sintetico.ifc")),
        );
        assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
        let conta = |t: &str| host.eventos.iter().filter(|e| e.starts_with(t)).count();
        assert_eq!((conta("begin:"), conta("end")), (1, 1)); // O06
    }

    #[test]
    fn r3_marca_o_desenho_como_alterado() {
        let mut host = FakeHost::default();
        importar(&mut host, "r3", &dado("concreto_sintetico.ifc"));
        assert!(host.sujo); // O07
    }

    #[test]
    fn lista_recusada_depois_do_concreto_deixa_o_desenho_alterado() {
        let mut host = host_com(&lista_sintetica());
        host.falha_update = Some(NOME_XRECORD.to_owned());
        importar(
            &mut host,
            "falha-lista",
            &misto(&dado("concreto_sintetico.ifc")),
        );
        assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
        assert!(
            host.erros[0].ends_with("; o concreto do IFC já foi guardado no desenho"),
            "{:?}",
            host.erros
        );
        assert_eq!(ler_concreto_dwg(&host).expect("concreto").len(), 6);
        assert!(host.sujo); // O09
    }

    #[test]
    fn caixa_so_de_concreto_usa_todas_as_pecas() {
        let _trava = trava();
        let mut host = FakeHost::default();
        let longe = caixa_de_teste("P2", [10.0, 22.0, 1.0], [11.0, 22.6, 3.0]);
        gravar_concreto(&mut host, &[longe, caixa_cortada()]);
        executar_corte_com(&mut host, &pedido_vertical("C"));
        let pontos: Vec<[f64; 2]> = polilinhas_de_concreto(&host)
            .into_iter()
            .flat_map(|(_, p)| p)
            .collect();
        let min = |i: usize| pontos.iter().map(|p| p[i]).fold(f64::INFINITY, f64::min);
        assert!(perto2([min(0), min(1)], [0.0, 0.0]), "{pontos:?}"); // O13
    }

    #[test]
    fn concreto_ilegivel_no_refazer_leva_o_nome_do_refazer() {
        let _trava = trava();
        let mut host = host_com(&lista_sintetica());
        executar_corte_com(&mut host, &pedido_vertical("N"));
        host.xrecords
            .insert(NOME_CONCRETO.to_owned(), vec![XRecordEntry::int16(70, 9)]);
        refazer_agora(&mut host, "N");
        assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
        assert!(
            host.erros[0].starts_with("TRS_ARMADURACORTEREFAZER: "),
            "{:?}",
            host.erros
        ); // O15
    }

    #[test]
    fn ifc_misto_com_concreto_ilegivel_nao_apaga_o_concreto_guardado() {
        let mut host = FakeHost::default();
        gravar_concreto(&mut host, &[caixa_cortada()]);
        importar(&mut host, "guardado", &misto(&concreto_ilegivel()));
        assert_eq!(ler_concreto_dwg(&host).expect("concreto").len(), 1); // O18
    }

    #[test]
    fn ifc_com_concreto_e_aviso_das_barras_avisa() {
        // Barras com aviso do leitor (eixo quebrado) e concreto lido: os avisos saem, no ramo R1. No R3 (sem barras)
        // não há como testar: `ler_ifc_armaduras` só avisa sobre barra que virou posição, então sem posição não há aviso.
        let barras =
            dado("eixos_sintetico.ifc").replace("IFCSWEPTDISKSOLID(", "IFCTRIANGULATEDFACESET(");
        let corpo = dado("concreto_sintetico.ifc")
            .split("DATA;")
            .nth(1)
            .and_then(|t| t.split("ENDSEC;").next())
            .expect("corpo")
            .replace('#', "#9000");
        let fim = barras.rfind("ENDSEC;").expect("fim");
        let texto = format!("{}{corpo}{}", &barras[..fim], &barras[fim..]);
        let mut host = FakeHost::default();
        importar(&mut host, "so-concreto-avisa", &texto);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(ler_concreto_dwg(&host).expect("concreto").len(), 6);
        assert!(
            ocorrencias(&host, "aviso: eixo 3D") >= 1,
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn corte_so_concreto_diz_a_linha_sem_lista() {
        // D2: sem lista e com concreto, o corte diz por que a lista não aparece.
        let _trava = trava();
        let mut host = FakeHost::default();
        gravar_concreto(&mut host, &[caixa_cortada()]);
        executar_corte_com(&mut host, &pedido_vertical("SL"));
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(
            ocorrencias(
                &host,
                "TRS_ARMADURACORTE: sem lista de armaduras no desenho; o corte sai só com o concreto"
            ),
            1,
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn refazer_so_concreto_diz_a_linha_sem_lista() {
        let _trava = trava();
        let mut host = FakeHost::default();
        gravar_concreto(&mut host, &[caixa_cortada()]);
        executar_corte_com(&mut host, &pedido_vertical("RL"));
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        host.infos.clear();
        refazer_agora(&mut host, "RL");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(
            ocorrencias(
                &host,
                "TRS_ARMADURACORTEREFAZER: sem lista de armaduras no desenho; o corte sai só com o concreto"
            ),
            1,
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn despachar_sem_lista_e_sem_concreto_nao_abre() {
        let mut host = FakeHost::default();
        despachar(&mut host);
        assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
        assert_eq!(host.janelas, 0);
    }

    #[test]
    fn lista_ilegivel_com_aviso_do_bim_leva_o_aviso_no_erro() {
        // Lista que existe e não se lê não vira lista vazia; o aviso do BIM vai junto no erro.
        let _trava = trava();
        let mut host = FakeHost::default();
        host.xrecords
            .insert(NOME_XRECORD.to_owned(), vec![XRecordEntry::int16(70, 99)]);
        host.xrecords.insert(
            XRECORD_BIM_PROJETO.to_owned(),
            vec![XRecordEntry::int16(70, 9)],
        );
        executar_corte_com(&mut host, &pedido_vertical("IL"));
        assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
        assert!(
            host.erros[0].contains("(peças BIM fora do corte"),
            "{:?}",
            host.erros
        );
        assert!(host.doc.entities().next().is_none());
    }

    // ---- 2ª revisão da C2 ----

    /// Conjunto modelado de uma barra reta de 1 m em x, que cruza o plano x = 10,5 do `pedido_vertical`.
    fn conjunto_no_plano() -> aco_lista::conjunto::NovoConjunto {
        use aco_lista::conjunto::NovoConjunto;
        use aco_lista::encosto::Distribuicao;
        use aco_lista::formato::{Receita, UsoDobra};
        NovoConjunto {
            aco: aco_lista::Aco::CA50,
            bitola: aco_lista::Bitola::D10,
            uso: UsoDobra::Barra,
            receita: Receita::reta(100.0),
            origem_m: [10.0, 20.3, 1.0],
            eixo_x: [1.0, 0.0, 0.0],
            eixo_y: [0.0, 1.0, 0.0],
            distribuicao: Distribuicao::unica(),
            cobrimento_cm: 0.0,
        }
    }

    #[test]
    fn conjuntos_sem_lista_do_ifc_e_com_concreto_entram_no_corte_e_no_refazer() {
        // B1 dos conjuntos: sem o XRecord ARMADURAS, mas com barra modelada (TRS_BARRA), a lista NÃO é ausente.
        // Tratá-la como ausente apagaria as barras do corte no refazer.
        let _trava = trava();
        let mut host = FakeHost::default();
        let mut registro = aco_lista::conjunto::RegistroConjuntos::default();
        registro
            .inserir(&ListaDeFerros::default(), conjunto_no_plano())
            .expect("conjunto");
        crate::conjunto_dwg::gravar_registro(&mut host, &registro).expect("registro");
        gravar_concreto(&mut host, &[caixa_cortada()]);
        executar_corte_com(&mut host, &pedido_vertical("CJ"));
        assert_eq!(hachuras(&host), 1, "{:?} {:?}", host.erros, host.infos);
        refazer_agora(&mut host, "CJ");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(hachuras(&host), 1);
        assert_eq!(polilinhas_de_concreto(&host).len(), 1);
        assert_eq!(ocorrencias(&host, "sem lista de armaduras"), 0);
    }

    #[test]
    fn registro_de_conjuntos_ilegivel_com_concreto_nao_apaga_as_barras() {
        // Mesmo caso com o registro que não se lê (plugin mais novo): erro nos três comandos, desenho intacto.
        let _trava = trava();
        let mut host = host_com(&lista_sintetica());
        gravar_concreto(&mut host, &[caixa_cortada()]);
        executar_corte_com(&mut host, &pedido_vertical("RG"));
        host.xrecords.remove(NOME_XRECORD);
        host.xrecords.insert(
            crate::conjunto_dwg::NOME_CONJUNTOS.to_owned(),
            vec![XRecordEntry::int16(70, 99)],
        );
        let antes = (handles_de(&host), host.xrecords.clone());
        host.sujo = false;
        refazer_agora(&mut host, "RG");
        executar_corte_com(&mut host, &pedido_vertical("RG2"));
        despachar(&mut host);
        assert_eq!(host.erros.len(), 3, "{:?}", host.erros);
        assert!(
            host.erros
                .iter()
                .all(|e| e.contains("esquema de conjuntos 99 desconhecido")),
            "{:?}",
            host.erros
        );
        assert_eq!((handles_de(&host), host.xrecords.clone()), antes);
        assert!(!host.sujo);
        assert_eq!(host.janelas, 0);
    }

    #[test]
    fn corte_so_de_concreto_com_uma_peca_movida_recusa() {
        // Sem barras, os contornos decidem: se andaram de modos diferentes, recusa e nada muda.
        let _trava = trava();
        let mut host = FakeHost::default();
        let outra = caixa_de_teste("P2", [10.0, 22.0, 0.0], [11.0, 22.6, 3.0]);
        gravar_concreto(&mut host, &[caixa_cortada(), outra]);
        executar_corte_com(&mut host, &pedido_vertical("U"));
        let h = handles_de_concreto(&host);
        assert_eq!(h.len(), 2);
        mover_entidade(&mut host, *h.last().expect("contorno"), 1.0, 0.0);
        let antes = (handles_de(&host), host.xrecords.clone());
        refazer_agora(&mut host, "U");
        assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
        assert!(host.erros[0].contains("saíram do lugar de modos diferentes"));
        assert_eq!((handles_de(&host), host.xrecords.clone()), antes);
    }

    #[test]
    fn as_barras_decidem_mesmo_em_menor_numero_que_os_contornos() {
        // I3 com mais contornos do que barras, e num corte chamado «CONCRETO» (o nome não é a marca).
        let _trava = trava();
        let mut host = host_com(&lista_sintetica());
        let pecas: Vec<PecaConcreto> = (0..20)
            .map(|i| {
                let y = 15.5 + 0.4 * f64::from(i);
                caixa_de_teste(&format!("P{i}"), [10.0, y, 0.0], [11.0, y + 0.2, 3.0])
            })
            .collect();
        gravar_concreto(&mut host, &pecas);
        executar_corte_com(&mut host, &pedido_vertical("CONCRETO"));
        let barras = contar(&host, e_barra);
        assert!(barras > 0 && barras < handles_de_concreto(&host).len());
        let ins = inser_do(&host, "CONCRETO");
        mover_do_corte(&mut host, "CONCRETO", 50.0, 0.0, |e| {
            e.common().layer != "ARM_CORTE_CONCRETO"
        });
        refazer_agora(&mut host, "CONCRETO");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(perto2(inser_do(&host, "CONCRETO"), [ins[0] + 50.0, ins[1]]));
    }

    #[test]
    fn erro_da_lista_leva_o_motivo_do_bim_no_primeiro_passo_e_no_refazer() {
        let _trava = trava();
        let mut host = host_com(&lista_sintetica());
        executar_corte_com(&mut host, &pedido_vertical("EB"));
        host.xrecords.remove(NOME_XRECORD);
        host.xrecords.insert(
            XRECORD_BIM_PROJETO.to_owned(),
            vec![XRecordEntry::int16(70, 9)],
        );
        despachar(&mut host);
        refazer_agora(&mut host, "EB");
        assert_eq!(host.erros.len(), 2, "{:?}", host.erros);
        for erro in &host.erros {
            assert!(
                erro.contains("nenhuma lista de armaduras no desenho")
                    && erro.contains("(peças BIM fora do corte"),
                "{erro}"
            );
        }
    }

    #[test]
    fn ifc_so_de_concreto_ilegivel_diz_que_nada_foi_gravado() {
        let mut host = host_com(&lista_sintetica());
        importar(&mut host, "ilegivel-diz", &concreto_ilegivel());
        assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
        assert!(
            host.erros[0].ends_with("nada foi gravado"),
            "{:?}",
            host.erros
        );
        assert!(!host.sujo);
        assert!(host.eventos.is_empty(), "{:?}", host.eventos);
    }

    #[test]
    fn ifc_misto_diz_cada_aviso_do_concreto_uma_vez() {
        let mut host = FakeHost::default();
        importar(
            &mut host,
            "misto-uma-vez",
            &misto(&dado("concreto_sintetico.ifc")),
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(
            ocorrencias(&host, "aviso: concreto: "),
            3,
            "{:?}",
            host.infos
        );
        assert_eq!(ocorrencias(&host, "ficou como estava"), 0);
    }

    #[test]
    fn lista_recusada_sem_concreto_no_ifc_nao_fala_do_concreto() {
        let mut host = host_com(&lista_sintetica());
        host.falha_update = Some(NOME_XRECORD.to_owned());
        importar(
            &mut host,
            "falha-sem-concreto",
            &dado("eixos_sintetico.ifc"),
        );
        assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
        assert!(!host.erros[0].contains("concreto"), "{:?}", host.erros);
    }

    #[test]
    fn linha_de_pontos_acima_do_limite_do_dwg_recusa() {
        // Número muito pequeno sai por extenso no `Display`: 400 pontos de 1e-300 passam de 65 535 caracteres.
        // Na 2ª peça, para provar que não é só a 1ª que se confere.
        let mut p = caixa_cortada();
        p.solidos = vec![vec![vec![vec![[1e-300, 0.0, 0.0]; 400]]]];
        let erro = pecas_para_entradas(&[caixa_cortada(), p]).expect_err("linha grande");
        assert!(erro.contains("texto grande demais"), "{erro}");
    }
}

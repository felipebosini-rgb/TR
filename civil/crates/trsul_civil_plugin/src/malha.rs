//! `TRS_MALHA` (Parte 4B): armadura de área numa peça, com contorno e aberturas, nas faces. Janela → clique no contorno →
//! aberturas (seleção) → referência do corte vertical (se for nova) → desenho. A conta é da biblioteca
//! (`aco_lista::malha`); aqui ficam a janela, os passos, a leitura do desenho e a gravação (barras, registro e a linha
//! da malha num só grupo de desfazer).

use std::collections::{BTreeSet, HashMap};
use std::time::Instant;

use aco_lista::conjunto::{NovoConjunto, RegistroConjuntos};
use civil_base::Ponto2;
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue};
use ocs_plugin_api::host::{CommandStep, Handle, HostApi, InteractiveCommand};

use crate::armadura_3d::criar_em_lotes;
use crate::barra::{self, campo_texto, escolha};
use crate::barra_contorno::{self, Referencia};
use crate::conjunto_dwg;
use crate::conjunto_janela::{self, CampoJanela};
use crate::malha_dwg::{self, DadosMalha};
use crate::malha_plano::{
    self, ACOS_MALHA, Conta, Escolhas, ID_ABERTURAS, ID_ACO, ID_ANGULO, ID_BITOLA1, ID_BITOLA2,
    ID_COBRIMENTO, ID_COTA_REF, ID_EMENDAS, ID_ESPACAMENTO1, ID_ESPACAMENTO2, ID_ESPESSURA,
    ID_EXTERNA, ID_FACES, ID_MINIMO, ID_PERNA, ID_PLANO, ID_PONTA_ABERTURA, ID_PONTA_BORDA,
    ID_TRASPASSE1, ID_TRASPASSE2, PlanoJanela, ROTULO_ANGULO, ROTULO_COBRIMENTO, ROTULO_COTA_REF,
    ROTULO_ESPACAMENTO1, ROTULO_ESPACAMENTO2, ROTULO_ESPESSURA, ROTULO_MINIMO, ROTULO_PERNA,
    ROTULO_TRASPASSE1, ROTULO_TRASPASSE2, TEXTOS_ABERTURAS, TEXTOS_EMENDAS, TEXTOS_EXTERNA,
    TEXTOS_FACES, TEXTOS_PLANO, TEXTOS_PONTA,
};
use crate::projeto::vencido;
use crate::traspasse_plano;

/// Comando de lançamento.
pub(crate) const COMANDO: &str = "TRS_MALHA";
/// Passo do clique no contorno.
pub(crate) const COMANDO_CONTORNO: &str = "TRS_MALHA_CONTORNO";
/// Passo da seleção das aberturas.
pub(crate) const COMANDO_ABERTURAS: &str = "TRS_MALHA_ABERTURAS";
/// Passo dos três pontos da referência nova.
pub(crate) const COMANDO_REFERENCIA: &str = "TRS_MALHA_REFERENCIA";
/// Passo que desenha a malha com o pedido guardado.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_MALHA_EXECUTAR";
/// Rótulo do grupo de desfazer do lançamento.
pub(crate) const ROTULO_DESFAZER: &str = "TRSul: malha de armadura";
/// Título da janela de lançamento.
const TITULO_JANELA: &str = "TRSul: malha de armadura";
/// Índice do Choice «faces» que vale por padrão («As duas faces»).
const INDICE_AMBAS: usize = 2;
/// Índice de Ø10 na lista de bitolas (padrão das duas direções).
const INDICE_D10: usize = 3;
/// Mensagem quando «mesma referência» não tem referência no desenho.
const SEM_REFERENCIA: &str = "TRS_MALHA: este desenho ainda não tem referência de corte vertical; escolha \"nova referência\"";
/// Mensagem quando a janela do desenho tem linha ilegível (a referência pode estar nela).
const JANELA_ILEGIVEL: &str = "TRS_MALHA: a janela do desenho tem linha ilegível, e a referência pode estar nela; escolha \"nova referência\"";
/// Aviso da mensagem de prazo do pedido.
const TEXTO_VENCIDO: &str = "o pedido de TRS_MALHA venceu; rode TRS_MALHA de novo";
/// Dica depois de uma troca que a base recusou no meio.
pub(crate) const HINT_UNDO: &str = "desfaça (undo) para voltar ao estado anterior";

/// Pedido do lançamento, passado de um passo ao outro pelo `PENDENTE`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Pedido {
    /// Escolhas validadas da janela.
    pub escolhas: Escolhas,
    /// Campos da janela, para a edição reabrir a janela com os mesmos valores.
    pub campos: Vec<(String, CampoJanela)>,
    /// Polilinha do contorno e o ponto do clique.
    pub contorno: Option<(Handle, [f64; 3])>,
    /// Aberturas selecionadas (handles, sem repetir).
    pub aberturas: Vec<Handle>,
    /// Pontos R, A e B do corte vertical com referência nova.
    pub referencia: Option<[[f64; 3]; 3]>,
}

/// Pedido em espera entre dois passos: a hora e o pedido (ou o erro da janela, que sai no passo seguinte).
type Pendente = Option<(Instant, Result<Pedido, String>)>;

/// Estado entre a janela e o desenho. O prazo só cobre o salto entre passos, como no `TRS_BARRA`.
static PENDENTE: std::sync::Mutex<Pendente> = std::sync::Mutex::new(None);

/// Guarda o pedido com a hora de agora.
pub(crate) fn guardar(instante: Instant, pedido: Result<Pedido, String>) {
    if let Ok(mut guarda) = PENDENTE.lock() {
        *guarda = Some((instante, pedido));
    }
}

/// Tira o pedido guardado.
fn consumir() -> Option<(Instant, Result<Pedido, String>)> {
    PENDENTE.lock().ok().and_then(|mut g| g.take())
}

/// Pedido vigente: sem guarda é erro interno; vencido, o aviso de sempre; senão, o pedido (ou o erro da janela).
fn pedido_vigente(
    guardado: Option<(Instant, Result<Pedido, String>)>,
    agora: Instant,
    interno: &str,
) -> Result<Pedido, String> {
    let Some((instante, pedido)) = guardado else {
        return Err(format!("{interno} é interno; use {COMANDO}"));
    };
    if vencido(instante, agora) {
        return Err(TEXTO_VENCIDO.to_owned());
    }
    pedido
}

/// Motivo sem o prefixo de `TRS_BARRA`, para trocar pelo do comando (a biblioteca de barras põe o seu).
pub(crate) fn sem_prefixo_barra(motivo: &str) -> &str {
    motivo.strip_prefix("TRS_BARRA: ").unwrap_or(motivo)
}

/// Mensagem do pedido incompleto (faltou o clique, o contorno ou a referência).
fn incompleto() -> String {
    format!("{COMANDO}: pedido incompleto; rode {COMANDO} de novo")
}

/// Janela da armadura de área. Com `edicao`, traz o campo «aberturas» (manter ou escolher de novo).
pub(crate) fn janela_malha(
    titulo: &str,
    padroes: &[(String, CampoJanela)],
    edicao: bool,
) -> DialogDef {
    let bitolas: Vec<String> = aco_lista::Bitola::TODAS
        .iter()
        .map(|b| format!("Ø{} mm", b.diametro_mm()))
        .collect();
    let mut def = DialogDef::new(titulo)
        .with_row(DialogRow::single(escolha(
            padroes,
            ID_PLANO,
            "Plano do contorno",
            textos(&TEXTOS_PLANO),
            0,
        )))
        .with_row(DialogRow::single(campo_texto(
            padroes,
            ID_COTA_REF,
            ROTULO_COTA_REF,
            "0",
        )))
        .with_row(DialogRow::single(campo_texto(
            padroes,
            ID_ESPESSURA,
            ROTULO_ESPESSURA,
            "",
        )))
        .with_row(DialogRow::single(campo_texto(
            padroes,
            ID_COBRIMENTO,
            ROTULO_COBRIMENTO,
            "5",
        )))
        .with_row(DialogRow::single(escolha(
            padroes,
            ID_FACES,
            "Faces",
            textos(&TEXTOS_FACES),
            INDICE_AMBAS,
        )))
        .with_row(DialogRow::single(escolha(
            padroes,
            ID_ACO,
            "Aço",
            ACOS_MALHA.iter().map(|a| a.nome().to_owned()).collect(),
            0,
        )))
        .with_row(DialogRow::single(campo_texto(
            padroes,
            ID_ANGULO,
            ROTULO_ANGULO,
            "",
        )))
        .with_row(DialogRow::single(escolha(
            padroes,
            ID_BITOLA1,
            "Direção 1: bitola",
            bitolas.clone(),
            INDICE_D10,
        )))
        .with_row(DialogRow::single(campo_texto(
            padroes,
            ID_ESPACAMENTO1,
            ROTULO_ESPACAMENTO1,
            "15",
        )))
        .with_row(DialogRow::single(escolha(
            padroes,
            ID_BITOLA2,
            "Direção 2: bitola",
            bitolas,
            INDICE_D10,
        )))
        .with_row(DialogRow::single(campo_texto(
            padroes,
            ID_ESPACAMENTO2,
            ROTULO_ESPACAMENTO2,
            "15",
        )))
        .with_row(DialogRow::single(campo_texto(
            padroes,
            traspasse_plano::ID_FCK,
            traspasse_plano::ROTULO_FCK,
            traspasse_plano::TEXTO_FCK_PADRAO,
        )))
        .with_row(DialogRow::single(campo_texto(
            padroes,
            ID_TRASPASSE1,
            ROTULO_TRASPASSE1,
            "",
        )))
        .with_row(DialogRow::single(campo_texto(
            padroes,
            ID_TRASPASSE2,
            ROTULO_TRASPASSE2,
            "",
        )))
        .with_row(DialogRow::single(escolha(
            padroes,
            ID_EMENDAS,
            "Emendas",
            textos(&TEXTOS_EMENDAS),
            0,
        )))
        .with_row(DialogRow::single(escolha(
            padroes,
            ID_EXTERNA,
            "Barras de fora (mais perto da face)",
            textos(&TEXTOS_EXTERNA),
            0,
        )))
        .with_row(DialogRow::single(escolha(
            padroes,
            ID_PONTA_BORDA,
            "Pontas na borda da peça",
            textos(&TEXTOS_PONTA),
            0,
        )))
        .with_row(DialogRow::single(escolha(
            padroes,
            ID_PONTA_ABERTURA,
            "Pontas nas aberturas",
            textos(&TEXTOS_PONTA),
            0,
        )))
        .with_row(DialogRow::single(campo_texto(
            padroes,
            ID_PERNA,
            ROTULO_PERNA,
            "",
        )))
        .with_row(DialogRow::single(campo_texto(
            padroes,
            ID_MINIMO,
            ROTULO_MINIMO,
            "30",
        )))
        .with_row(DialogRow::single(campo_texto(
            padroes,
            conjunto_janela::ID_NOME_PECA,
            conjunto_janela::ROTULO_NOME_PECA,
            "",
        )));
    if edicao {
        def = def.with_row(DialogRow::single(escolha(
            padroes,
            ID_ABERTURAS,
            "Aberturas",
            textos(&TEXTOS_ABERTURAS),
            0,
        )));
    }
    def.with_row(DialogRow::single(DialogControl::InfoText {
        text: "Contorno = polilinha fechada; as aberturas são pedidas depois (polilinhas fechadas ou círculos). Na vista vertical a peça fica à esquerda de A→B.".into(),
        align_h: None,
    }))
}

/// Textos de um Choice, como `String`s.
fn textos(lista: &[&str]) -> Vec<String> {
    lista.iter().map(|t| (*t).to_owned()).collect()
}

/// Janela do `TRS_MALHA`: ao confirmar, guarda o pedido (ou o erro) e segue para o clique no contorno. Lembra só o
/// campo `fck` da última malha do desenho (`padroes`); o resto abre no padrão.
pub(crate) struct JanelaMalha {
    /// Padrões da janela: vazio, ou só o campo `fck` (ver `padroes_do_ultimo`).
    pub padroes: Vec<(String, CampoJanela)>,
}

impl InteractiveCommand for JanelaMalha {
    fn prompt(&self) -> String {
        COMANDO.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(janela_malha(TITULO_JANELA, &self.padroes, false))
    }

    fn on_dialog_response(&mut self, response: DialogResponse) -> CommandStep {
        match response {
            DialogResponse::Submitted(mapa) => {
                guardar(Instant::now(), pedido_da_janela(&mapa));
                CommandStep::Dispatch(COMANDO_CONTORNO.into())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

/// Pedido a partir do mapa da janela: as escolhas validadas (ou o erro) e os campos.
fn pedido_da_janela(mapa: &HashMap<String, DialogValue>) -> Result<Pedido, String> {
    let escolhas = malha_plano::escolhas_de(mapa, COMANDO, false)?;
    // O nome da peça é conferido já na janela: o erro sai antes do clique no contorno.
    conjunto_janela::nome_da_peca(mapa, COMANDO)?;
    Ok(Pedido {
        escolhas,
        campos: conjunto_janela::campos_do_mapa(mapa),
        contorno: None,
        aberturas: Vec::new(),
        referencia: None,
    })
}

/// Abre `TRS_MALHA`: a janela, com o fck da última malha do desenho.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    let padroes = padroes_do_ultimo(host);
    host.start_interactive(Box::new(JanelaMalha { padroes }));
}

/// Só o campo `fck` da malha de maior `ordem` do desenho. Sem malha, sem o campo ou sem leitura, nada (a janela abre
/// com 25).
fn padroes_do_ultimo(host: &dyn HostApi) -> Vec<(String, CampoJanela)> {
    let Ok(lido) = malha_dwg::ler(host) else {
        return Vec::new();
    };
    lido.legiveis
        .iter()
        .max_by_key(|malha| malha.ordem)
        .and_then(|malha| {
            malha
                .campos
                .iter()
                .find(|(id, _)| id == traspasse_plano::ID_FCK)
        })
        .map(|(id, campo)| vec![(id.clone(), campo.clone())])
        .unwrap_or_default()
}

/// Passo `TRS_MALHA_CONTORNO`: valida o que a janela guardou (erros saem antes do clique) e pede o clique no contorno.
pub(crate) fn despachar_contorno(host: &mut dyn HostApi) {
    let agora = Instant::now();
    let pedido = match pedido_vigente(consumir(), agora, COMANDO_CONTORNO) {
        Ok(pedido) => pedido,
        Err(motivo) => return host.push_error(&motivo),
    };
    if let Err(motivo) = validar_referencia(host, &pedido.escolhas) {
        return host.push_error(&motivo);
    }
    host.start_interactive(Box::new(PegarContorno { pedido }));
}

/// «Mesma referência» sem referência no desenho, ou com linha ilegível na janela do desenho, não tem como desenhar:
/// o erro sai antes do clique.
fn validar_referencia(host: &dyn HostApi, e: &Escolhas) -> Result<(), String> {
    if e.plano != PlanoJanela::VerticalMesma {
        return Ok(());
    }
    if barra::ilegiveis_do_desenho(host) > 0 {
        return Err(JANELA_ILEGIVEL.to_owned());
    }
    barra::ultima_do_desenho(host)
        .map(|_| ())
        .ok_or_else(|| SEM_REFERENCIA.to_owned())
}

/// Clique no contorno: o objeto clicado é guardado com o pedido. Clique no vazio pede de novo.
struct PegarContorno {
    pedido: Pedido,
}

impl InteractiveCommand for PegarContorno {
    fn prompt(&self) -> String {
        "TRS_MALHA: clique no contorno (polilinha fechada)".into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::NeedPoint
    }

    fn needs_object_pick(&self) -> bool {
        true
    }

    fn on_object_pick(&mut self, handle: Handle, pt: [f64; 3]) -> CommandStep {
        let mut pedido = self.pedido.clone();
        pedido.contorno = Some((handle, pt));
        guardar(Instant::now(), Ok(pedido));
        CommandStep::Dispatch(COMANDO_ABERTURAS.into())
    }
}

/// Passo `TRS_MALHA_ABERTURAS`: confere o contorno e abre a seleção das aberturas.
pub(crate) fn despachar_aberturas(host: &mut dyn HostApi) {
    let agora = Instant::now();
    let pedido = match pedido_vigente(consumir(), agora, COMANDO_ABERTURAS) {
        Ok(pedido) => pedido,
        Err(motivo) => return host.push_error(&motivo),
    };
    let Some((handle, _)) = pedido.contorno else {
        return host.push_error(&incompleto());
    };
    let Some(entidade) = host.document().get_entity(handle) else {
        return host.push_error(&format!("{COMANDO}: o contorno clicado não existe mais"));
    };
    if let Err(motivo) = barra_contorno::contorno_cm(entidade) {
        return host.push_error(&format!("{COMANDO}: {}", sem_prefixo_barra(&motivo)));
    }
    host.start_interactive(Box::new(PegarAberturas {
        pedido,
        escolhidas: BTreeSet::new(),
    }));
}

/// Seleção das aberturas: junta o que for selecionado até o Enter. Enter sem seleção = sem aberturas.
pub(crate) struct PegarAberturas {
    pub(crate) pedido: Pedido,
    pub(crate) escolhidas: BTreeSet<Handle>,
}

impl InteractiveCommand for PegarAberturas {
    fn prompt(&self) -> String {
        "TRS_MALHA: selecione as aberturas (polilinhas fechadas ou círculos) e tecle Enter; Enter sem seleção = sem aberturas".into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::NeedPoint
    }

    fn is_selection_gathering(&self) -> bool {
        true
    }

    fn accepts_drag_selection(&self) -> bool {
        true
    }

    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CommandStep {
        self.escolhidas.extend(handles);
        CommandStep::NeedPoint
    }

    fn on_enter(&mut self) -> CommandStep {
        let mut pedido = self.pedido.clone();
        pedido.aberturas = self.escolhidas.iter().copied().collect();
        let proximo = if pedido.escolhas.plano.nova() {
            COMANDO_REFERENCIA
        } else {
            COMANDO_EXECUTAR
        };
        guardar(Instant::now(), Ok(pedido));
        CommandStep::Dispatch(proximo.into())
    }
}

/// Passo `TRS_MALHA_REFERENCIA`: pede R, A e B (como no `TRS_BARRA`).
pub(crate) fn despachar_referencia(host: &mut dyn HostApi) {
    let agora = Instant::now();
    match pedido_vigente(consumir(), agora, COMANDO_REFERENCIA) {
        Ok(pedido) => host.start_interactive(Box::new(PegarReferencia {
            pedido,
            pontos: Vec::new(),
        })),
        Err(motivo) => host.push_error(&motivo),
    }
}

/// Pontos R, A e B do corte vertical com referência nova.
struct PegarReferencia {
    pedido: Pedido,
    pontos: Vec<[f64; 3]>,
}

impl InteractiveCommand for PegarReferencia {
    fn prompt(&self) -> String {
        match self.pontos.len() {
            0 => "TRS_MALHA: ponto R (ponto do desenho do corte)".into(),
            1 => "TRS_MALHA: ponto A (lugar real de R na planta)".into(),
            _ => "TRS_MALHA: ponto B (outro ponto da linha de corte, sentido do +X do desenho)"
                .into(),
        }
    }

    fn on_point(&mut self, pt: [f64; 3]) -> CommandStep {
        self.pontos.push(pt);
        match self.pontos.as_slice() {
            [r, a, b] => {
                let mut pedido = self.pedido.clone();
                pedido.referencia = Some([*r, *a, *b]);
                guardar(Instant::now(), Ok(pedido));
                CommandStep::Dispatch(COMANDO_EXECUTAR.into())
            }
            _ => CommandStep::NeedPoint,
        }
    }
}

/// Passo `TRS_MALHA_EXECUTAR`: desenha a malha com o pedido guardado.
pub(crate) fn executar(host: &mut dyn HostApi) {
    let agora = Instant::now();
    match pedido_vigente(consumir(), agora, COMANDO_EXECUTAR).and_then(|p| lancar(host, &p)) {
        Ok(linhas) => {
            for linha in linhas {
                host.push_info(&linha);
            }
        }
        Err(motivo) => host.push_error(&motivo),
    }
}

/// Converte um motivo da biblioteca de barras no prefixo do comando.
pub(crate) fn do_comando(comando: &str, motivo: &str) -> String {
    format!("{comando}: {}", sem_prefixo_barra(motivo))
}

/// Contorno e elevação de uma polilinha do desenho (pelo handle). Sem ela, ou se não serve, é erro.
pub(crate) fn contorno_do_handle(
    host: &dyn HostApi,
    handle: Handle,
    comando: &str,
) -> Result<(Vec<Ponto2>, f64), String> {
    let Some(entidade) = host.document().get_entity(handle) else {
        return Err(format!("{comando}: o contorno não existe mais"));
    };
    barra_contorno::contorno_cm(entidade).map_err(|motivo| do_comando(comando, &motivo))
}

/// Aberturas selecionadas: handles em ordem, sem repetir. Saem sem aviso o próprio contorno e as barras de conjunto
/// (carimbo `CONJUNTO`). Qualquer outro objeto que não seja polilinha fechada de lados retos nem círculo é erro.
pub(crate) fn aberturas_da_selecao(
    host: &dyn HostApi,
    selecao: &[Handle],
    contorno: Handle,
    comando: &str,
) -> Result<Vec<(Handle, Vec<Ponto2>)>, String> {
    let unicos: BTreeSet<Handle> = selecao.iter().copied().filter(|h| *h != contorno).collect();
    let mut saida = Vec::new();
    for handle in unicos {
        let Some(entidade) = host.document().get_entity(handle) else {
            return Err(malha_plano::mensagem_abertura_invalida(comando));
        };
        if conjunto_dwg::id_do_carimbo(entidade).is_some() {
            continue;
        }
        let poligono = malha_plano::abertura_cm(entidade)
            .ok_or_else(|| malha_plano::mensagem_abertura_invalida(comando))?;
        saida.push((handle, poligono));
    }
    Ok(saida)
}

/// Aberturas guardadas na malha (edição com «Manter»): cada handle tem de existir e servir.
pub(crate) fn aberturas_guardadas(
    host: &dyn HostApi,
    handles: &[Handle],
    comando: &str,
) -> Result<Vec<(Handle, Vec<Ponto2>)>, String> {
    let mut saida = Vec::new();
    for handle in handles {
        let Some(entidade) = host.document().get_entity(*handle) else {
            return Err(format!(
                "{comando}: uma abertura do lançamento não existe mais; escolha \"Escolher de novo\" em Aberturas"
            ));
        };
        let poligono = malha_plano::abertura_cm(entidade)
            .ok_or_else(|| malha_plano::mensagem_abertura_invalida(comando))?;
        saida.push((*handle, poligono));
    }
    Ok(saida)
}

/// Referência do lançamento: nenhuma na planta; a dos três pontos na vista vertical nova; a do desenho na «mesma».
pub(crate) fn referencia_do_lancamento(
    host: &dyn HostApi,
    e: &Escolhas,
    pontos: Option<[[f64; 3]; 3]>,
    comando: &str,
) -> Result<Option<Referencia>, String> {
    match e.plano {
        PlanoJanela::PlantaSobe | PlanoJanela::PlantaDesce => Ok(None),
        PlanoJanela::VerticalNova => {
            let [r, a, b] = pontos.ok_or_else(|| format!("{comando}: pedido incompleto; rode {comando} de novo"))?;
            barra_contorno::referencia_de(r, a, b, e.cota_ref_m)
                .map(Some)
                .map_err(|motivo| do_comando(comando, &motivo))
        }
        PlanoJanela::VerticalMesma => barra::ultima_do_desenho(host)
            .map(Some)
            .ok_or_else(|| format!("{comando}: este desenho ainda não tem referência de corte vertical; escolha \"nova referência\"")),
    }
}

/// O que a gravação precisa da malha: a janela, o contorno, as aberturas, a referência e os conjuntos que saem.
pub(crate) struct Gravacao<'a> {
    /// Comando que aparece nas mensagens.
    pub comando: &'a str,
    /// Rótulo do grupo de desfazer.
    pub rotulo: &'a str,
    /// Número da malha (novo na criação, o mesmo na edição).
    pub id: u32,
    /// Campos da janela.
    pub campos: Vec<(String, CampoJanela)>,
    /// Polilinha do contorno.
    pub contorno: Handle,
    /// Aberturas da malha.
    pub aberturas: Vec<Handle>,
    /// Referência do corte vertical, se houver.
    pub referencia: Option<Referencia>,
    /// Conjuntos da malha antiga que saem (os que ainda existem).
    pub antigos: Vec<u32>,
    /// `ordem` da malha: `None` no lançamento (vale o último id novo); a edição passa a da malha, que não muda.
    pub ordem: Option<u32>,
}

/// Resultado da gravação: o registro depois da troca, e `(id, N)` de cada conjunto novo, na ordem da biblioteca.
/// Leva também a referência usada (vertical) e quantas barras de cópias da malha saíram junto.
pub(crate) struct Gravado {
    pub registro: RegistroConjuntos,
    pub ids: Vec<(u32, u32)>,
    pub referencia: Option<Referencia>,
    /// Barras que saíram além das que o registro previa (malha copiada, com o mesmo carimbo).
    pub copiadas: u32,
}

/// Grava uma malha: troca os conjuntos antigos pelos novos no registro, apaga as barras antigas, desenha as novas e
/// grava a linha da malha, tudo num grupo de desfazer. Erro antes de qualquer troca não muda nada; erro depois dela
/// volta o que dá (com a dica de desfazer quando a base já tirou barras).
pub(crate) fn gravar(
    host: &mut dyn HostApi,
    g: Gravacao<'_>,
    conta: &Conta,
) -> Result<Gravado, String> {
    let sem_troca = |motivo: &str| format!("{}: {motivo}; nada mudou", g.comando);
    let lista = conjunto_dwg::lista_do_desenho(host)
        .map_err(|motivo| sem_troca(&motivo))?
        .unwrap_or_default();
    let mut registro = conjunto_dwg::ler_registro(host).map_err(|motivo| sem_troca(&motivo))?;
    let antes = registro.clone();
    let existentes: Vec<u32> = g
        .antigos
        .iter()
        .copied()
        .filter(|id| registro.conjuntos.iter().any(|c| c.id == *id))
        .collect();
    let novos: Vec<NovoConjunto> = conta
        .malha
        .conjuntos
        .iter()
        .map(|c| c.novo.clone())
        .collect();
    let ids = registro
        .trocar_grupo(&lista, &existentes, novos)
        .map_err(|erro| sem_troca(&format!("{erro}")))?;
    let (Some(primeiro), Some(ultimo)) = (ids.first(), ids.last()) else {
        return Err(sem_troca("nenhum conjunto"));
    };
    // Barras que o registro previa para os conjuntos que saem; o que sai além disso é de cópia da malha.
    let previstas: u32 = antes
        .conjuntos
        .iter()
        .filter(|c| existentes.contains(&c.id))
        .map(|c| c.distribuicao.n)
        .sum();
    let dados = DadosMalha {
        id: g.id,
        campos: g.campos.clone(),
        contorno: g.contorno,
        aberturas: g.aberturas.clone(),
        referencia: g.referencia,
        primeiro: primeiro.0,
        ultimo: ultimo.0,
        ordem: g.ordem.unwrap_or(ultimo.0),
    };
    let mut mudou = false;
    host.begin_undo_group(g.rotulo);
    let resultado = trocar(
        host,
        &g,
        &antes,
        &registro,
        &ids,
        &existentes,
        dados,
        &mut mudou,
    );
    host.end_undo_group();
    if mudou {
        host.set_dirty();
    }
    let referencia = g.referencia;
    resultado.map(|saiu| Gravado {
        registro,
        ids,
        referencia,
        copiadas: saiu.saturating_sub(previstas),
    })
}

/// Miolo da gravação, dentro do grupo de desfazer: apaga, desenha, grava o registro e a linha da malha.
#[allow(clippy::too_many_arguments)]
fn trocar(
    host: &mut dyn HostApi,
    g: &Gravacao<'_>,
    antes: &RegistroConjuntos,
    registro: &RegistroConjuntos,
    ids: &[(u32, u32)],
    existentes: &[u32],
    dados: DadosMalha,
    mudou: &mut bool,
) -> Result<u32, String> {
    let comando = g.comando;
    let antigas = conjunto_dwg::handles_dos_conjuntos(host, existentes);
    let remocao = conjunto_dwg::apagar_entidades(host, &antigas);
    *mudou |= remocao.saiu > 0;
    let saiu = u32::try_from(remocao.saiu).unwrap_or(u32::MAX);
    if remocao.recusou > 0 {
        return Err(format!(
            "{comando}: o desenho recusou apagar {} barra(s) (camada travada?); nada mudou no registro{}",
            remocao.recusou,
            if remocao.saiu > 0 {
                format!(
                    "; {} barra(s) já saíram do desenho; {HINT_UNDO}",
                    remocao.saiu
                )
            } else {
                String::new()
            }
        ));
    }
    let mut entidades = Vec::new();
    for (id, _) in ids {
        let conjunto = registro
            .conjuntos
            .iter()
            .find(|c| c.id == *id)
            .ok_or_else(|| format!("{comando}: conjunto {id} não está no registro"))?;
        entidades.extend(barra::entidades_do_conjunto(conjunto)?);
    }
    let total = entidades.len();
    let criadas = criar_em_lotes(host, entidades);
    *mudou |= criadas > 0;
    let novos: Vec<u32> = ids.iter().map(|(id, _)| *id).collect();
    if criadas != total {
        let ficaram = apagar_novos(host, &novos);
        let motivo = barra::com_ficaram(barra::mensagem_recusa(total, criadas), ficaram);
        return Err(format!(
            "{comando}: {motivo}; {}",
            dica(saiu > 0 || ficaram > 0)
        ));
    }
    if let Err(motivo) = conjunto_dwg::gravar_registro(host, registro) {
        let ficaram = apagar_novos(host, &novos);
        return Err(format!(
            "{comando}: {}; {}",
            barra::com_ficaram(motivo, ficaram),
            dica(saiu > 0 || ficaram > 0)
        ));
    }
    if let Err(motivo) = malha_dwg::atualizar(host, registro, Some(dados)) {
        let ficaram = apagar_novos(host, &novos);
        let volta = conjunto_dwg::gravar_registro(host, antes);
        // O registro só muda de fato se o retorno dele também falhou (senão volta ao de antes).
        let de_fato = saiu > 0 || ficaram > 0 || volta.is_err();
        let extra = match volta {
            Ok(()) => String::new(),
            Err(m) => format!("; o registro não voltou ({m})"),
        };
        return Err(format!(
            "{comando}: {}{extra}; {}",
            barra::com_ficaram(motivo, ficaram),
            dica(de_fato)
        ));
    }
    Ok(saiu)
}

/// Apaga as barras dos conjuntos dados (retrocesso). Devolve quantas ficaram no desenho.
fn apagar_novos(host: &mut dyn HostApi, ids: &[u32]) -> usize {
    ids.iter()
        .map(|id| barra::apagar_do_conjunto(host, *id))
        .sum()
}

/// Fim da mensagem de uma falha: a dica de desfazer só quando algo mudou no desenho de fato; senão, «nada mudou».
pub(crate) fn dica(de_fato: bool) -> &'static str {
    if de_fato { HINT_UNDO } else { "nada mudou" }
}

/// Lançamento: a conta, a gravação e as mensagens (a final e os avisos).
pub(crate) fn lancar(host: &mut dyn HostApi, pedido: &Pedido) -> Result<Vec<String>, String> {
    let e = &pedido.escolhas;
    let (handle, _) = pedido.contorno.ok_or_else(incompleto)?;
    let (contorno, elevacao_m) = contorno_do_handle(host, handle, COMANDO)?;
    let aberturas = aberturas_da_selecao(host, &pedido.aberturas, handle, COMANDO)?;
    let referencia = referencia_do_lancamento(host, e, pedido.referencia, COMANDO)?;
    let poligonos: Vec<Vec<Ponto2>> = aberturas.iter().map(|(_, p)| p.clone()).collect();
    let conta = malha_plano::conta(
        e,
        &contorno,
        &poligonos,
        elevacao_m,
        referencia.as_ref(),
        COMANDO,
    )?;
    if conta.malha.conjuntos.is_empty() {
        return Err(format!(
            "{COMANDO}: nenhuma barra coube no contorno; nada foi criado"
        ));
    }
    let id = malha_dwg::proximo_id(
        &malha_dwg::ler(host).map_err(|m| format!("{COMANDO}: {m}; nada foi criado"))?,
    );
    let g = Gravacao {
        comando: COMANDO,
        rotulo: ROTULO_DESFAZER,
        id,
        campos: pedido.campos.clone(),
        contorno: handle,
        aberturas: aberturas.iter().map(|(h, _)| *h).collect(),
        referencia,
        antigos: Vec::new(),
        ordem: None,
    };
    let gravado = gravar(host, g, &conta)?;
    let mut linhas = mensagens(e, &conta, &gravado, COMANDO)?;
    linhas.extend(avisos_de_bitola(e));
    Ok(linhas)
}

/// Avisos de aço e bitola das direções da malha: uma linha por bitola distinta, em ordem crescente (NBR 7480, 4.1). Não
/// vão em `mensagens`, que `malha_editar` também usa.
fn avisos_de_bitola(e: &Escolhas) -> Vec<String> {
    let mut bitolas: Vec<aco_lista::Bitola> = std::iter::once(e.direcao_1.bitola)
        .chain(e.direcao_2.map(|direcao| direcao.bitola))
        .collect();
    bitolas.sort_by(|a, b| a.diametro_mm().total_cmp(&b.diametro_mm()));
    bitolas.dedup();
    bitolas
        .into_iter()
        .filter_map(|bitola| aco_lista::aviso_aco_bitola(e.aco, bitola))
        .map(|texto| format!("TRS_MALHA: aviso: {texto}"))
        .collect()
}

/// Mensagem final e avisos de uma malha gravada. Na vista vertical, a final termina com a referência usada; e as
/// barras de cópias da malha que saíram junto têm o seu aviso.
pub(crate) fn mensagens(
    e: &Escolhas,
    conta: &Conta,
    gravado: &Gravado,
    comando: &str,
) -> Result<Vec<String>, String> {
    let resumo = malha_plano::resumo_de(&gravado.registro, &gravado.ids, &conta.malha)?;
    let mut linhas = vec![malha_plano::mensagem(
        comando,
        conta,
        &resumo,
        gravado.referencia.as_ref(),
    )];
    linhas.extend(traspasse_plano::linha_do_calculado(
        comando,
        e.fck_mpa,
        &conta.direcoes,
    ));
    linhas.extend(malha_plano::avisos(e, conta, &resumo));
    linhas.extend(malha_plano::avisos_do_traspasse(comando, conta));
    if gravado.copiadas > 0 {
        linhas.push(malha_plano::aviso_copiadas(gravado.copiadas));
    }
    Ok(linhas)
}

#[cfg(test)]
pub(crate) mod testes {
    use super::*;
    use crate::conjunto_dwg::{id_do_carimbo, ler_registro};
    use crate::malha_plano::escolhas_de;
    use crate::malha_plano::testes::{escolha, mapa, texto};
    use crate::teste_host::FakeHost;
    use ocs_plugin_api::host::EntityType;
    use ocs_plugin_api::host::document::entities::LwPolyline;
    use ocs_plugin_api::host::document::types::Vector2;

    /// `PENDENTE` é estado global: os testes que o usam rodam um de cada vez.
    static TRAVA: std::sync::Mutex<()> = std::sync::Mutex::new(());

    pub(crate) fn trava() -> std::sync::MutexGuard<'static, ()> {
        TRAVA
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Polilinha fechada no desenho (m), com a elevação dada.
    pub(crate) fn poligono(host: &mut FakeHost, pontos: &[(f64, f64)], elevacao: f64) -> Handle {
        let mut p =
            LwPolyline::from_points(pontos.iter().map(|(x, y)| Vector2::new(*x, *y)).collect());
        p.is_closed = true;
        p.elevation = elevacao;
        host.add_entity(EntityType::LwPolyline(p))
    }

    /// Laje A1 do protótipo: 6 × 4 m, elevação 12,5, abertura (2; 1,2)–(3,2; 2,5).
    pub(crate) fn laje_a1(host: &mut FakeHost) -> (Handle, Handle) {
        let contorno = poligono(
            host,
            &[(0.0, 0.0), (6.0, 0.0), (6.0, 4.0), (0.0, 4.0)],
            12.5,
        );
        let abertura = poligono(host, &[(2.0, 1.2), (3.2, 1.2), (3.2, 2.5), (2.0, 2.5)], 0.0);
        (contorno, abertura)
    }

    /// Pares da A1: Ø12,5 c/15 na direção 1 e Ø10 c/20 na 2, bordas dobradas e aberturas retas.
    pub(crate) fn pares_a1() -> Vec<(&'static str, DialogValue)> {
        vec![
            (ID_BITOLA1, escolha(4)),
            (ID_ESPACAMENTO2, texto("20")),
            (ID_PONTA_BORDA, escolha(1)),
        ]
    }

    /// Pedido de lançamento com a janela `pares` e o contorno e a abertura dados.
    pub(crate) fn pedido(
        pares: &[(&str, DialogValue)],
        contorno: Handle,
        aberturas: Vec<Handle>,
    ) -> Pedido {
        let escolhas = escolhas_de(&mapa(pares), COMANDO, false).expect("janela");
        Pedido {
            escolhas,
            campos: Vec::new(),
            contorno: Some((contorno, [0.0, 0.0, 12.5])),
            aberturas,
            referencia: None,
        }
    }

    /// Z da primeira vértice de cada barra do desenho, em ordem crescente.
    pub(crate) fn zs_das_barras(host: &FakeHost) -> Vec<f64> {
        let mut zs: Vec<f64> = host
            .doc
            .entities()
            .filter(|e| id_do_carimbo(e).is_some())
            .filter_map(|e| match e {
                EntityType::Polyline3D(p) => p.vertices.first().map(|v| v.position.z),
                _ => None,
            })
            .collect();
        zs.sort_by(f64::total_cmp);
        zs
    }

    pub(crate) fn total_de_barras(host: &FakeHost) -> u32 {
        ler_registro(host)
            .map(|r| r.conjuntos.iter().map(|c| c.distribuicao.n).sum())
            .unwrap_or(0)
    }

    /// R23 (I3): o nome inválido da janela do `TRS_MALHA` sai antes do clique no contorno, pela `pedido_da_janela`.
    #[test]
    fn pedido_da_janela_com_nome_invalido_da_erro_antes_do_clique() {
        let mut pares = crate::malha::testes::pares_a1();
        pares.push((crate::conjunto_janela::ID_NOME_PECA, texto("a|b")));
        let erro = match super::pedido_da_janela(&mapa(&pares)) {
            Err(motivo) => motivo,
            Ok(_) => String::new(),
        };
        assert!(erro.starts_with("TRS_MALHA: "), "{erro}");
        let mut ok = crate::malha::testes::pares_a1();
        ok.push((crate::conjunto_janela::ID_NOME_PECA, texto("LAJE-1")));
        assert!(super::pedido_da_janela(&mapa(&ok)).is_ok());
    }

    #[test]
    fn a1_tem_16_conjuntos_e_148_barras() {
        let mut host = FakeHost::default();
        let (c, a) = laje_a1(&mut host);
        let linhas = lancar(&mut host, &pedido(&pares_a1(), c, vec![a])).expect("lança");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let registro = ler_registro(&host).expect("registro");
        assert_eq!(registro.conjuntos.len(), 16);
        assert_eq!(total_de_barras(&host), 148);
        let primeira = linhas.first().expect("mensagem final");
        assert!(
            primeira.starts_with("TRS_MALHA: 148 barras em 16 conjuntos (N1 a N6), "),
            "{primeira}"
        );
        assert!(
            primeira.contains("direção 1: Ø12.5, 27 linhas a cada 15,0 cm"),
            "{primeira}"
        );
        assert!(primeira.contains("direção 2: Ø10, "), "{primeira}");
    }

    #[test]
    fn lancamento_grava_uma_linha_da_malha_e_um_grupo_de_desfazer() {
        let mut host = FakeHost::default();
        let (c, a) = laje_a1(&mut host);
        lancar(&mut host, &pedido(&pares_a1(), c, vec![a])).expect("lança");
        let inicios = host
            .sequencia
            .iter()
            .filter(|s| s.starts_with("begin:"))
            .count();
        assert_eq!(inicios, 1, "{:?}", host.sequencia);
        assert_eq!(
            host.sequencia
                .iter()
                .find(|s| s.starts_with("begin:"))
                .map(String::as_str),
            Some("begin:TRSul: malha de armadura")
        );
        assert_eq!(host.sequencia.last().map(String::as_str), Some("end"));
        let lido = malha_dwg::ler(&host).expect("malhas");
        let [malha] = lido.legiveis.as_slice() else {
            panic!("uma malha: {:?}", lido.legiveis);
        };
        assert_eq!((malha.id, malha.primeiro, malha.ultimo), (1, 1, 16));
        assert_eq!(malha.aberturas, vec![a]);
        assert_eq!(malha.contorno, c);
        assert!(malha.referencia.is_none());
    }

    #[test]
    fn planta_desce_espelha_as_profundidades_da_sobe() {
        let mut sobe = FakeHost::default();
        let (c, a) = laje_a1(&mut sobe);
        lancar(&mut sobe, &pedido(&pares_a1(), c, vec![a])).expect("sobe");
        let mut desce = FakeHost::default();
        let (c2, a2) = laje_a1(&mut desce);
        let mut pares = pares_a1();
        pares.push((ID_PLANO, escolha(1)));
        lancar(&mut desce, &pedido(&pares, c2, vec![a2])).expect("desce");
        let para_cima = zs_das_barras(&sobe);
        let espelhado: Vec<f64> = zs_das_barras(&desce)
            .iter()
            .rev()
            .map(|z| 25.0 - z)
            .collect();
        assert_eq!(para_cima.len(), espelhado.len());
        for (x, y) in para_cima.iter().zip(espelhado.iter()) {
            assert!((x - y).abs() < 1e-9, "{x} × {y}");
        }
    }

    #[test]
    fn vista_vertical_com_referencia_nova_guarda_a_referencia_e_a_mesma_a_le() {
        let mut host = FakeHost::default();
        let c = poligono(
            &mut host,
            &[(0.0, 0.0), (6.0, 0.0), (6.0, 4.0), (0.0, 4.0)],
            0.0,
        );
        let mut pares = pares_a1();
        pares.push((ID_PLANO, escolha(2)));
        pares.push((ID_COTA_REF, texto("50")));
        let mut p = pedido(&pares, c, Vec::new());
        p.contorno = Some((c, [0.0, 0.0, 0.0]));
        p.referencia = Some([[0.0, 0.0, 0.0], [100.0, 200.0, 0.0], [100.6, 200.8, 0.0]]);
        lancar(&mut host, &p).expect("vertical");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let zs = zs_das_barras(&host);
        assert!(
            zs.iter().all(|z| *z >= 50.0 - 1e-9 && *z <= 54.0 + 1e-9),
            "{zs:?}"
        );
        let ultima = crate::barra::ultima_do_desenho(&host).expect("referência do desenho");
        assert!(
            ultima.r[0].abs() < 1e-9 && ultima.r[1].abs() < 1e-9,
            "{:?}",
            ultima.r
        );
        assert!((ultima.a[0] - 100.0).abs() < 1e-9 && (ultima.a[1] - 200.0).abs() < 1e-9);
        assert!((ultima.u[0] - 0.6).abs() < 1e-9 && (ultima.u[1] - 0.8).abs() < 1e-9);
        assert!((ultima.cota_m - 50.0).abs() < 1e-12);
    }

    #[test]
    fn espessura_que_nao_comporta_nao_cria_nada() {
        let mut host = FakeHost::default();
        let (c, a) = laje_a1(&mut host);
        let mut pares = pares_a1();
        pares.push((ID_ESPESSURA, texto("3")));
        let erro = lancar(&mut host, &pedido(&pares, c, vec![a])).expect_err("espessura");
        assert_eq!(
            erro,
            "TRS_MALHA: a espessura não comporta as duas camadas de barras"
        );
        assert_eq!(total_de_barras(&host), 0);
        assert!(malha_dwg::ler(&host).expect("malhas").legiveis.is_empty());
    }

    #[test]
    fn contorno_que_nao_existe_mais_erra() {
        let mut host = FakeHost::default();
        let (_, a) = laje_a1(&mut host);
        let erro = lancar(&mut host, &pedido(&pares_a1(), Handle::new(999), vec![a]))
            .expect_err("sem contorno");
        assert_eq!(erro, "TRS_MALHA: o contorno não existe mais");
    }

    #[test]
    fn abertura_aberta_ou_objeto_estranho_erra_sem_criar() {
        let mut host = FakeHost::default();
        let (c, _) = laje_a1(&mut host);
        let aberta = LwPolyline::from_points(vec![
            Vector2::new(2.0, 1.2),
            Vector2::new(3.2, 1.2),
            Vector2::new(3.2, 2.5),
        ]);
        let h = host.add_entity(EntityType::LwPolyline(aberta));
        let erro = lancar(&mut host, &pedido(&pares_a1(), c, vec![h])).expect_err("aberta");
        assert_eq!(erro, malha_plano::mensagem_abertura_invalida(COMANDO));
        assert_eq!(total_de_barras(&host), 0);
    }

    #[test]
    fn selecao_com_o_proprio_contorno_nao_conta_como_abertura() {
        let mut host = FakeHost::default();
        let (c, _) = laje_a1(&mut host);
        let linhas = lancar(&mut host, &pedido(&pares_a1(), c, vec![c])).expect("lança");
        assert!(
            linhas
                .first()
                .is_some_and(|l| l.contains("116 barras em 4 conjuntos")),
            "{linhas:?}"
        );
        assert!(!linhas.iter().any(|l| l.contains("fora do contorno")));
    }

    #[test]
    fn erro_da_janela_sai_antes_do_clique() {
        let _t = trava();
        let mut host = FakeHost::default();
        guardar(
            Instant::now(),
            Err("TRS_MALHA: digite a espessura da peça".to_owned()),
        );
        despachar_contorno(&mut host);
        assert_eq!(
            host.erros,
            vec!["TRS_MALHA: digite a espessura da peça".to_owned()]
        );
        assert_eq!(host.janelas, 0);
    }

    #[test]
    fn mesma_referencia_sem_referencia_no_desenho_erra_antes_do_clique() {
        let _t = trava();
        let mut host = FakeHost::default();
        let (c, _) = laje_a1(&mut host);
        let mut pares = pares_a1();
        pares.push((ID_PLANO, escolha(3)));
        guardar(Instant::now(), Ok(pedido(&pares, c, Vec::new())));
        despachar_contorno(&mut host);
        assert_eq!(host.erros.len(), 1);
        assert!(
            host.erros
                .first()
                .is_some_and(|e| e.contains("ainda não tem referência"))
        );
        assert_eq!(host.janelas, 0);
    }

    #[test]
    fn pedido_vencido_nao_desenha() {
        let mut host = FakeHost::default();
        let (c, a) = laje_a1(&mut host);
        let antigo = Instant::now() - std::time::Duration::from_secs(10_000);
        let pedido_velho = pedido(&pares_a1(), c, vec![a]);
        let r = pedido_vigente(
            Some((antigo, Ok(pedido_velho))),
            Instant::now(),
            COMANDO_EXECUTAR,
        );
        assert_eq!(r, Err(TEXTO_VENCIDO.to_owned()));
        assert_eq!(total_de_barras(&host), 0);
    }

    /// Parte 1B: `TRS_MALHA` avisa uma vez por bitola distinta das direções, em ordem crescente de diâmetro.
    #[test]
    fn n01_trs_malha_um_aviso_por_bitola_distinta() {
        type Caso = (Vec<(&'static str, DialogValue)>, Vec<&'static str>);
        let casos: [Caso; 4] = [
            (
                vec![
                    (ID_BITOLA1, escolha(0)),
                    (ID_BITOLA2, escolha(0)),
                    (ID_ESPACAMENTO2, texto("20")),
                    (ID_PONTA_BORDA, escolha(1)),
                ],
                vec!["CA-50 com Ø5 mm; a barra CA-50 começa em Ø6,3 mm (NBR 7480, 4.1)"],
            ),
            (
                vec![
                    (ID_ACO, escolha(1)),
                    (ID_BITOLA1, escolha(4)),
                    (ID_BITOLA2, escolha(5)),
                    (ID_ESPACAMENTO2, texto("20")),
                    (ID_PONTA_BORDA, escolha(1)),
                ],
                vec![
                    "CA-60 com Ø12,5 mm; o fio CA-60 vai até Ø10 mm (NBR 7480, 4.1)",
                    "CA-60 com Ø16 mm; o fio CA-60 vai até Ø10 mm (NBR 7480, 4.1)",
                ],
            ),
            // A direção 1 com a bitola maior: a ordem das linhas segue crescente.
            (
                vec![
                    (ID_ACO, escolha(1)),
                    (ID_BITOLA1, escolha(5)),
                    (ID_BITOLA2, escolha(4)),
                    (ID_ESPACAMENTO2, texto("20")),
                    (ID_PONTA_BORDA, escolha(1)),
                ],
                vec![
                    "CA-60 com Ø12,5 mm; o fio CA-60 vai até Ø10 mm (NBR 7480, 4.1)",
                    "CA-60 com Ø16 mm; o fio CA-60 vai até Ø10 mm (NBR 7480, 4.1)",
                ],
            ),
            (
                vec![
                    (ID_ACO, escolha(1)),
                    (ID_BITOLA1, escolha(0)),
                    (ID_BITOLA2, escolha(3)),
                    (ID_ESPACAMENTO2, texto("20")),
                    (ID_PONTA_BORDA, escolha(1)),
                ],
                vec![],
            ),
        ];
        for (pares, avisos) in casos {
            let mut host = FakeHost::default();
            let (c, a) = laje_a1(&mut host);
            let linhas = lancar(&mut host, &pedido(&pares, c, vec![a])).expect("lança");
            assert!(host.erros.is_empty(), "{:?}", host.erros);
            let esperados: Vec<String> = avisos
                .iter()
                .map(|t| format!("TRS_MALHA: aviso: {t}"))
                .collect();
            let fim = linhas.len() - esperados.len();
            assert_eq!(linhas[fim..], esperados[..], "{linhas:?}");
            assert!(
                linhas[..fim]
                    .iter()
                    .all(|l| !l.starts_with("TRS_MALHA: aviso")),
                "{linhas:?}"
            );
        }
    }
}

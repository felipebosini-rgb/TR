//! `TRS_CONCRETO` e `TRS_CONCRETOREMOVER`: um sólido 3D do CAD vira concreto (nome, pavimento e fck), com
//! volume e fôrma nos quantitativos, contorno no corte de armaduras e peça no IFC. Se o sólido muda depois, os
//! comandos que leem o concreto relêem a peça sozinhos (`atualizar_mudados`) e avisam.
//!
//! Fluxo do `TRS_CONCRETO`: clique (ou seleção de um objeto) → `TRS_CONCRETO_JANELA` confere e abre a janela →
//! `TRS_CONCRETO_EXECUTAR` extrai e grava, num grupo de desfazer. A janela e o clique passam pelos mesmos
//! estados guardados que `armar.rs` usa (com prazo de validade).

use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;
use std::time::Instant;

use civil_base::tol;
use civil_bim::TipoElementoBim;
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue};
use ocs_plugin_api::host::{
    CommandStep, ExtendedDataRecord, Handle, HostApi, HostSettingValue, InteractiveCommand,
    XDataValue, XRecordEntry,
};

use crate::armadura_concreto::limpar_campo;
use crate::bim::{self, APP_XDATA_BIM};
use crate::bim_prancha::CLASSE_BIM_PRANCHA;
use crate::concreto_registro::{
    self, Registro, assinatura_do_handle, guardar_entradas, handles_livres, ler, restaurar_entradas,
};
use crate::concreto_solido::{assinatura, extrair};
use crate::projeto::vencido;

/// Comando público: clique no sólido (ou o selecionado) e a janela do concreto.
pub(crate) const COMANDO: &str = "TRS_CONCRETO";
/// Passo interno: confere o sólido clicado e abre a janela.
pub(crate) const COMANDO_JANELA: &str = "TRS_CONCRETO_JANELA";
/// Passo interno: extrai e grava, com a resposta da janela.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_CONCRETO_EXECUTAR";
/// Comando público: tira o concreto de um sólido (o sólido fica no desenho).
pub(crate) const COMANDO_REMOVER: &str = "TRS_CONCRETOREMOVER";
/// Passo interno: tira o concreto do sólido guardado pelo clique (com a resposta do clique).
pub(crate) const COMANDO_REMOVER_EXECUTAR: &str = "TRS_CONCRETOREMOVER_EXECUTAR";

/// Comandos que leem o concreto de sólido livre: antes de rodar, `atualizar_mudados` relê os sólidos mudados.
pub(crate) const COMANDOS_QUE_LEEM_CONCRETO: &[&str] = &[
    bim::COMANDO_QUANTITATIVOS,
    bim::COMANDO_EXPORTAR_IFC,
    crate::bim_prancha::COMANDO_BIM_PRANCHA,
    crate::armar::COMANDO,
    crate::armadura_corte_comando::COMANDO,
    crate::armadura_corte_comando::COMANDO_REFAZER,
    crate::prancha_comando::COMANDO,
    crate::prancha_comando::COMANDO_REFAZER,
    crate::forma_prancha_comando::COMANDO,
    crate::forma_prancha_comando::COMANDO_REFAZER,
];

const TITULO: &str = "TRSul: concreto";
const TITULO_EDITAR: &str = "TRSul: concreto (editar)";
const PROMPT: &str = "TRS_CONCRETO: clique no sólido de concreto";
const PROMPT_REMOVER: &str = "TRS_CONCRETOREMOVER: clique no sólido de concreto";
const TEXTO_VENCIDO: &str = "o pedido de TRS_CONCRETO venceu; rode TRS_CONCRETO de novo";
/// Nome do concreto: até este número de caracteres.
const TAMANHO_MAX_NOME: usize = 64;
/// fck que a janela propõe.
const FCK_PADRAO: &str = "30";
/// Pavimento quando não há concreto no desenho para copiar o da última peça.
const PAVIMENTO_PADRAO: &str = "Geral";

/// Clique (ou seleção) do sólido, com a hora, entre o clique e a janela.
static PENDENTE_ALVO: Mutex<Option<(Instant, Handle)>> = Mutex::new(None);
/// Clique do sólido a tirar o concreto, entre o clique e o desenho.
static PENDENTE_REMOVER: Mutex<Option<(Instant, Handle)>> = Mutex::new(None);
/// Resposta da janela, entre a janela e o desenho.
static RESPOSTA: Mutex<Option<(Instant, Resposta)>> = Mutex::new(None);

/// O que a janela devolveu.
#[derive(Debug, Clone, PartialEq)]
struct Resposta {
    alvo: Handle,
    nome: String,
    pavimento: String,
    fck: String,
    fundo: bool,
}

fn guardar_alvo(instante: Instant, handle: Handle) {
    if let Ok(mut guarda) = PENDENTE_ALVO.lock() {
        *guarda = Some((instante, handle));
    }
}

fn guardar_remover(instante: Instant, handle: Handle) {
    if let Ok(mut guarda) = PENDENTE_REMOVER.lock() {
        *guarda = Some((instante, handle));
    }
}

fn guardar_resposta(instante: Instant, resposta: Resposta) {
    if let Ok(mut guarda) = RESPOSTA.lock() {
        *guarda = Some((instante, resposta));
    }
}

// --------------------------------------------------------------------------
// Despacho
// --------------------------------------------------------------------------

/// Antes de um comando que lê o concreto: relê os sólidos mudados. Erro: manda a mensagem com o nome do comando e
/// devolve `true` (o comando não roda). Os outros comandos devolvem `false` sem fazer nada.
pub(crate) fn antes_do_comando(host: &mut dyn HostApi, cmd: &str) -> bool {
    let Some(comando) = COMANDOS_QUE_LEEM_CONCRETO
        .iter()
        .copied()
        .find(|c| cmd.eq_ignore_ascii_case(c))
    else {
        return false;
    };
    match atualizar_mudados(host) {
        Ok(()) => false,
        Err(motivo) => {
            host.push_error(&format!("{comando}: {motivo}"));
            true
        }
    }
}

/// `TRS_CONCRETO`: com um objeto selecionado, usa ele; senão pede o clique.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    let selecao = host.selection();
    if let [unico] = selecao.as_slice() {
        guardar_alvo(Instant::now(), *unico);
        despachar_janela(host);
        return;
    }
    host.start_interactive(Box::new(PegarSolido));
}

/// `TRS_CONCRETO_JANELA`: confere o sólido guardado pelo clique e abre a janela.
pub(crate) fn despachar_janela(host: &mut dyn HostApi) {
    let guardado = PENDENTE_ALVO.lock().ok().and_then(|mut g| g.take());
    let alvo = match guardado {
        None => {
            host.push_error(&format!("{COMANDO_JANELA} é interno; use {COMANDO}"));
            return;
        }
        Some((instante, _)) if vencido(instante, Instant::now()) => {
            host.push_error(&format!("{COMANDO}: {TEXTO_VENCIDO}"));
            return;
        }
        Some((_, handle)) => handle,
    };
    match preparar_janela(host, alvo) {
        Ok((janela, aviso)) => {
            if let Some(linha) = aviso {
                host.push_info(&linha);
            }
            host.start_interactive(Box::new(janela));
        }
        Err(motivo) => host.push_error(&format!("{COMANDO}: {motivo}")),
    }
}

/// `TRS_CONCRETO_EXECUTAR`: extrai e grava com a resposta da janela.
pub(crate) fn executar(host: &mut dyn HostApi) {
    let guardado = RESPOSTA.lock().ok().and_then(|mut g| g.take());
    let resultado = match guardado {
        None => Err(format!("{COMANDO_EXECUTAR} é interno; use {COMANDO}")),
        Some((instante, _)) if vencido(instante, Instant::now()) => Err(TEXTO_VENCIDO.to_owned()),
        Some((_, resposta)) => lancar(host, &resposta),
    };
    match resultado {
        Ok(linhas) => {
            for linha in linhas {
                host.push_info(&linha);
            }
        }
        Err(motivo) => host.push_error(&format!("{COMANDO}: {motivo}")),
    }
}

/// `TRS_CONCRETOREMOVER`: tira o concreto do sólido pelo selecionado, ou pede o clique. Zera antes o clique
/// guardado de uma tentativa anterior: o que vale é o que o usuário escolhe agora.
pub(crate) fn despachar_remover(host: &mut dyn HostApi) {
    if let Ok(mut guarda) = PENDENTE_REMOVER.lock() {
        *guarda = None;
    }
    let selecao = host.selection();
    if let [unico] = selecao.as_slice() {
        remover_e_informar(host, *unico);
        return;
    }
    host.start_interactive(Box::new(PegarSolidoRemover));
}

/// `TRS_CONCRETOREMOVER_EXECUTAR`: tira o concreto do sólido guardado pelo clique (passo interno).
pub(crate) fn executar_remover(host: &mut dyn HostApi) {
    let guardado = PENDENTE_REMOVER.lock().ok().and_then(|mut g| g.take());
    match guardado {
        None => host.push_error(&format!(
            "{COMANDO_REMOVER_EXECUTAR} é interno; use {COMANDO_REMOVER}"
        )),
        Some((instante, _)) if vencido(instante, Instant::now()) => {
            host.push_error(&format!("{COMANDO_REMOVER}: {TEXTO_VENCIDO}"));
        }
        Some((_, alvo)) => remover_e_informar(host, alvo),
    }
}

fn remover_e_informar(host: &mut dyn HostApi, alvo: Handle) {
    match remover(host, alvo) {
        Ok(linhas) => {
            for linha in &linhas {
                host.push_info(linha);
            }
        }
        Err(motivo) => host.push_error(&format!("{COMANDO_REMOVER}: {motivo}")),
    }
}

/// Clique no sólido: guarda o handle e segue para a janela. Clique no vazio pede de novo.
struct PegarSolido;

impl InteractiveCommand for PegarSolido {
    fn prompt(&self) -> String {
        PROMPT.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::NeedPoint
    }

    fn needs_object_pick(&self) -> bool {
        true
    }

    fn on_object_pick(&mut self, handle: Handle, _pt: [f64; 3]) -> CommandStep {
        guardar_alvo(Instant::now(), handle);
        CommandStep::Dispatch(COMANDO_JANELA.into())
    }

    fn on_enter(&mut self) -> CommandStep {
        CommandStep::Cancel
    }
}

/// Clique no sólido a tirar o concreto.
struct PegarSolidoRemover;

impl InteractiveCommand for PegarSolidoRemover {
    fn prompt(&self) -> String {
        PROMPT_REMOVER.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::NeedPoint
    }

    fn needs_object_pick(&self) -> bool {
        true
    }

    fn on_object_pick(&mut self, handle: Handle, _pt: [f64; 3]) -> CommandStep {
        guardar_remover(Instant::now(), handle);
        CommandStep::Dispatch(COMANDO_REMOVER_EXECUTAR.into())
    }

    fn on_enter(&mut self) -> CommandStep {
        CommandStep::Cancel
    }
}

// --------------------------------------------------------------------------
// Janela
// --------------------------------------------------------------------------

/// Janela `TRSul: concreto`: nome, pavimento, fck e «fundo apoiado no terreno».
pub(crate) struct JanelaConcreto {
    alvo: Handle,
    nome: String,
    pavimento: String,
    fck: String,
    fundo: bool,
    editar: bool,
}

impl InteractiveCommand for JanelaConcreto {
    fn prompt(&self) -> String {
        COMANDO.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        let titulo = if self.editar { TITULO_EDITAR } else { TITULO };
        Some(
            DialogDef::new(titulo)
                .with_row(DialogRow::single(bim::campo_texto(
                    "nome", "Nome", &self.nome,
                )))
                .with_row(DialogRow::single(bim::campo_texto(
                    "pavimento",
                    "Pavimento ou estrutura",
                    &self.pavimento,
                )))
                .with_row(DialogRow::single(bim::campo_texto(
                    "fck",
                    "fck (MPa)",
                    &self.fck,
                )))
                .with_row(DialogRow::single(DialogControl::Checkbox {
                    id: "fundo".into(),
                    label: "Fundo apoiado no terreno (não conta fôrma)".into(),
                    default: self.fundo,
                })),
        )
    }

    fn on_dialog_response(&mut self, response: DialogResponse) -> CommandStep {
        match response {
            DialogResponse::Submitted(mapa) => {
                guardar_resposta(
                    Instant::now(),
                    Resposta {
                        alvo: self.alvo,
                        nome: texto_da(&mapa, "nome"),
                        pavimento: texto_da(&mapa, "pavimento"),
                        fck: texto_da(&mapa, "fck"),
                        fundo: marcado(&mapa, "fundo"),
                    },
                );
                CommandStep::Dispatch(COMANDO_EXECUTAR.into())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

fn texto_da(mapa: &HashMap<String, DialogValue>, id: &str) -> String {
    match bim::valor_da_resposta(mapa, id) {
        Some(DialogValue::Text(s)) => s.clone(),
        _ => String::new(),
    }
}

fn marcado(mapa: &HashMap<String, DialogValue>, id: &str) -> bool {
    matches!(
        bim::valor_da_resposta(mapa, id),
        Some(DialogValue::Bool(true))
    )
}

/// Valores que a janela mostra para um concreto: o registro guardado (qualquer handle), ou, sem registro ou com um
/// que não se lê, o pavimento e o fck do carimbo. `registro` diz se os valores vieram de um registro que se lê.
struct Guardado {
    pavimento: String,
    fck: String,
    fundo: bool,
    registro: bool,
    aviso: Option<String>,
}

/// Valores de `id` pelo registro que se lê; sem ele, pelo carimbo do sólido `alvo`.
fn guardado_do_concreto(host: &dyn HostApi, alvo: Handle, id: &str) -> Guardado {
    match concreto_registro::ler_com_motivo(host, id) {
        Ok(Some(registro)) => Guardado {
            pavimento: registro.pavimento,
            fck: texto_do_numero(registro.fck_mpa),
            fundo: registro.fundo_no_terreno,
            registro: true,
            aviso: None,
        },
        Ok(None) => do_carimbo(host, alvo, None),
        Err(motivo) => do_carimbo(
            host,
            alvo,
            Some(format!(
                "aviso: o registro do concreto `{id}` não se lê ({motivo}); confira os valores e confirme para gravar de novo"
            )),
        ),
    }
}

/// Pavimento e fck que o carimbo do sólido traz (valores 3 e 4 do carimbo); sem eles, os padrões.
fn do_carimbo(host: &dyn HostApi, alvo: Handle, aviso: Option<String>) -> Guardado {
    let carimbo = host.read_record(alvo, APP_XDATA_BIM);
    let pavimento = match carimbo.and_then(|r| r.values.get(2)) {
        Some(XDataValue::String(p)) if !p.trim().is_empty() => p.clone(),
        _ => pavimento_padrao(host),
    };
    let fck = match carimbo.and_then(|r| r.values.get(3)) {
        Some(XDataValue::Real(v)) => texto_do_numero(*v),
        _ => FCK_PADRAO.to_owned(),
    };
    Guardado {
        pavimento,
        fck,
        fundo: true,
        registro: false,
        aviso,
    }
}

/// Janela do sólido clicado, com o aviso (quando o registro guardado não se lê). Recusas: não é sólido 3D, é peça
/// BIM paramétrica, está dentro de bloco, ou está numa aba de papel.
fn preparar_janela(
    host: &dyn HostApi,
    alvo: Handle,
) -> Result<(JanelaConcreto, Option<String>), String> {
    let rotulo = TipoElementoBim::SolidoLivre.rotulo();
    let solido = concreto_registro::solido_do_handle(host, alvo).ok_or_else(|| {
        "o objeto clicado não é um sólido 3D; malha e superfície: use CONVTOSOLID".to_owned()
    })?;
    let tipo = tipo_do_carimbo(host, alvo);
    let peca_de_outro_tipo = match (bim::id_do_carimbo_bim(host, alvo), tipo.as_deref()) {
        (Some(id), Some(t)) if t != rotulo => Some(id),
        _ => None,
    };
    if let Some(id) = peca_de_outro_tipo {
        return Err(format!(
            "o sólido já é a peça BIM `{id}`; escolha outro sólido"
        ));
    }
    if dentro_de_bloco(host, solido.common.owner_handle) {
        return Err(
            "o sólido está dentro de bloco (ARRAY, BLOCK ou INSERT); exploda o arranjo ou o bloco antes".to_owned(),
        );
    }
    if em_aba_de_papel(host, solido.common.owner_handle) {
        return Err(
            "o sólido está numa aba de papel (layout); o concreto vale só no espaço do modelo: mova o sólido para o Model"
                .to_owned(),
        );
    }
    // Cópia (COPY leva o carimbo) com o original ainda no desenho: a janela abre com os valores da original e um
    // nome próximo livre (o id repetido não é deste sólido).
    let repetido = bim::id_do_carimbo_bim(host, alvo)
        .is_some_and(|id| bim::ids_bim_repetidos(host).iter().any(|(r, _)| *r == id));
    let (nome, guardado, editar) = match id_do_concreto(host, alvo) {
        Some(id) if repetido => (
            proximo_nome(host),
            guardado_do_concreto(host, alvo, &id),
            false,
        ),
        Some(id) => {
            let guardado = guardado_do_concreto(host, alvo, &id);
            let editar = guardado.registro;
            (id, guardado, editar)
        }
        None => (
            proximo_nome(host),
            Guardado {
                pavimento: pavimento_padrao(host),
                fck: FCK_PADRAO.to_owned(),
                fundo: true,
                registro: false,
                aviso: None,
            },
            false,
        ),
    };
    let janela = JanelaConcreto {
        alvo,
        nome,
        pavimento: guardado.pavimento,
        fck: guardado.fck,
        fundo: guardado.fundo,
        editar,
    };
    Ok((janela, guardado.aviso))
}

/// Sólido numa aba de papel (layout): o dono é um bloco de papel.
fn em_aba_de_papel(host: &dyn HostApi, dono: Handle) -> bool {
    host.document()
        .block_records
        .iter()
        .any(|br| br.handle == dono && br.is_paper_space())
}

/// Rótulo do tipo no carimbo do sólido (o segundo valor), se há carimbo.
fn tipo_do_carimbo(host: &dyn HostApi, h: Handle) -> Option<String> {
    let registro = host.read_record(h, APP_XDATA_BIM)?;
    match registro.values.get(1) {
        Some(XDataValue::String(tipo)) => Some(tipo.clone()),
        _ => None,
    }
}

/// Id do carimbo do sólido, se o sólido é de concreto livre.
fn id_do_concreto(host: &dyn HostApi, h: Handle) -> Option<String> {
    let rotulo = TipoElementoBim::SolidoLivre.rotulo();
    if tipo_do_carimbo(host, h).as_deref() == Some(rotulo) {
        bim::id_do_carimbo_bim(host, h)
    } else {
        None
    }
}

fn dentro_de_bloco(host: &dyn HostApi, dono: Handle) -> bool {
    host.document()
        .block_records
        .iter()
        .any(|br| br.handle == dono && !br.is_model_space() && !br.is_paper_space())
}

fn texto_do_numero(v: f64) -> String {
    format!("{v}").replace('.', ",")
}

/// Próximo nome `C1`, `C2`… livre entre os ids dos carimbos BIM e os do projeto.
fn proximo_nome(host: &dyn HostApi) -> String {
    let mut usados: BTreeSet<String> = host
        .document()
        .entities()
        .filter_map(|e| bim::id_do_carimbo_bim(host, e.common().handle))
        .collect();
    if let Ok(Some(projeto)) = bim::ler_projeto_xrecord(host) {
        usados.extend(projeto.elementos.iter().map(|e| e.id().to_owned()));
    }
    // Órfão (concreto que saiu do desenho) também não se sugere: o nome seria gravado por cima do registro dele.
    // O candidato é comparado pelo nome do XRecord (o hash do id), o que também pega o órfão ilegível.
    let nomes_de_registro: BTreeSet<String> = concreto_registro::orfaos(host)
        .into_iter()
        .map(|(xr, _)| xr)
        .collect();
    (1u32..)
        .map(|n| format!("C{n}"))
        .find(|candidato| {
            !usados.contains(candidato)
                && !nomes_de_registro.contains(&concreto_registro::nome_do_registro(candidato))
        })
        .unwrap_or_else(|| "C1".to_owned())
}

/// Pavimento do último concreto livre do desenho (ordem do id), ou `Geral`.
fn pavimento_padrao(host: &dyn HostApi) -> String {
    handles_livres(host)
        .last()
        .and_then(|(_, id)| ler(host, id).ok().flatten())
        .map_or_else(|| PAVIMENTO_PADRAO.to_owned(), |r| r.pavimento)
}

// --------------------------------------------------------------------------
// Gravação
// --------------------------------------------------------------------------

/// Extrai e grava o concreto do sólido da resposta, num grupo de desfazer. Erro depois da extração desfaz o que
/// gravou (registro e carimbo de antes). Devolve a mensagem e, se for o caso, o aviso de unidade.
fn lancar(host: &mut dyn HostApi, resposta: &Resposta) -> Result<Vec<String>, String> {
    let nome = validar_nome(host, &resposta.nome, resposta.alvo)?;
    let pavimento = limpar_campo(resposta.pavimento.trim());
    if pavimento.is_empty() {
        return Err("o pavimento ou a estrutura não pode ser vazio".to_owned());
    }
    let fck = ler_fck(&resposta.fck)?;
    let solido = concreto_registro::solido_do_handle(host, resposta.alvo)
        .ok_or_else(|| "o objeto não é mais um sólido 3D".to_owned())?;
    let assinatura_antes = assinatura(&solido);
    let antigo = id_do_concreto(host, resposta.alvo);
    let antes_novo = guardar_entradas(host, &nome);
    let carimbo_antes = host.read_record(resposta.alvo, APP_XDATA_BIM).cloned();
    // Nome de órfão: a gravação troca o registro antigo, e a mensagem diz isso.
    let aviso_orfao = aviso_de_orfao(host, &nome);
    let saida = antigo
        .as_deref()
        .and_then(|v| aviso_de_saida_do_original(host, v, resposta.alvo));

    host.begin_undo_group(&format!("TRSul: concreto {nome}"));
    let resultado = (|| -> Result<Vec<String>, String> {
        let preparado = extrair(host, resposta.alvo, resposta.fundo)?;
        let registro = Registro::novo(
            &nome,
            &pavimento,
            fck,
            resposta.fundo,
            resposta.alvo,
            assinatura_antes,
            &preparado,
        );
        let elemento = registro.elemento();
        elemento.validar().map_err(|e| e.to_string())?;
        let quantitativo = elemento.quantitativo().map_err(|e| e.to_string())?;
        concreto_registro::gravar(host, &registro)?;
        let carimbo = bim::montar_carimbo_bim(&elemento, &quantitativo);
        if !host.write_record(resposta.alvo, carimbo) {
            desfazer_escrita(
                host,
                resposta.alvo,
                &nome,
                antes_novo.clone(),
                carimbo_antes.clone(),
            );
            return Err(format!(
                "a base recusou gravar o carimbo do concreto `{nome}`"
            ));
        }
        // Nome antigo sem outro sólido que o use: o registro dele sai.
        let velho_a_apagar = antigo
            .as_deref()
            .filter(|v| *v != nome && !outro_usa_o_nome(host, v, resposta.alvo));
        let apagado = velho_a_apagar.map(|velho| concreto_registro::apagar(host, velho));
        if let Some(Err(motivo)) = apagado {
            desfazer_escrita(
                host,
                resposta.alvo,
                &nome,
                antes_novo.clone(),
                carimbo_antes.clone(),
            );
            return Err(motivo);
        }
        host.set_dirty();
        let mut linhas = mensagens_de_gravacao(
            host,
            &nome,
            &registro,
            quantitativo.volume_m3,
            quantitativo.area_forma_m2,
        );
        if let Some(aviso) = &aviso_orfao {
            linhas.push(aviso.clone());
        }
        if let Some(aviso) = &saida {
            linhas.push(aviso.clone());
        }
        Ok(linhas)
    })();
    host.end_undo_group();
    resultado
}

/// Aviso quando o nome escolhido é de um órfão (concreto que saiu do desenho): o registro dele será trocado.
/// Sem registro legível, a mensagem não traz o volume.
fn aviso_de_orfao(host: &dyn HostApi, nome: &str) -> Option<String> {
    let registro_xr = concreto_registro::nome_do_registro(nome);
    if !concreto_registro::orfaos(host)
        .iter()
        .any(|(xr, _)| *xr == registro_xr)
    {
        return None;
    }
    let volume = concreto_registro::ler_com_motivo(host, nome)
        .ok()
        .flatten()
        .map(|r| format!(" ({} m³)", tres_casas(r.volume_m3)))
        .unwrap_or_default();
    Some(format!(
        "aviso: `{nome}` era de um concreto que saiu do desenho{volume}; o registro antigo foi trocado"
    ))
}

/// Aviso quando o registro do concreto `id` aponta para um sólido que já não está no desenho (o original saiu)
/// e o sólido tratado (`alvo`) é outro. Vale para gravar, remover e reler. Deve ser lido antes de qualquer escrita.
fn aviso_de_saida_do_original(host: &dyn HostApi, id: &str, alvo: Handle) -> Option<String> {
    let registro = concreto_registro::ler_com_motivo(host, id).ok().flatten()?;
    if registro.handle == alvo || host.document().get_entity(registro.handle).is_some() {
        return None;
    }
    Some(format!(
        "aviso: o sólido original de `{id}` saiu do desenho. Se ele foi refeito por UNION, rode TRS_CONCRETO no sólido novo"
    ))
}

/// Põe de volta o registro e o carimbo de antes (depois de um erro no meio da gravação).
fn desfazer_escrita(
    host: &mut dyn HostApi,
    alvo: Handle,
    nome: &str,
    antes_novo: Option<Vec<XRecordEntry>>,
    carimbo: Option<ExtendedDataRecord>,
) {
    let _ = restaurar_entradas(host, nome, antes_novo);
    match carimbo {
        Some(anterior) => {
            host.write_record(alvo, anterior);
        }
        None => {
            host.remove_record(alvo, APP_XDATA_BIM);
        }
    }
}

/// Outro sólido do desenho (que não o `alvo`) usa o nome `id`?
fn outro_usa_o_nome(host: &dyn HostApi, id: &str, alvo: Handle) -> bool {
    handles_livres(host)
        .iter()
        .any(|(h, outro)| *h != alvo && outro == id)
}

fn mensagens_de_gravacao(
    host: &dyn HostApi,
    nome: &str,
    registro: &Registro,
    volume: f64,
    forma: f64,
) -> Vec<String> {
    let a = &registro.areas;
    let mut linhas = vec![format!(
        "TRSul: concreto `{nome}`: volume {} m³, fôrma {} m² (laterais {}; tetos {}; curvas {}; inclinadas {})",
        tres_casas(volume),
        tres_casas(forma),
        tres_casas(a.vertical),
        tres_casas(a.teto),
        tres_casas(a.curva),
        tres_casas(a.inclinada_ingreme)
    )];
    if let Some(aviso) = aviso_unidade(host) {
        linhas.push(aviso);
    }
    linhas
}

fn tres_casas(v: f64) -> String {
    format!("{v:.3}").replace('.', ",")
}

/// Aviso quando o desenho não está em metro nem sem unidade (o volume e a fôrma supõem metro).
pub(crate) fn aviso_unidade(host: &dyn HostApi) -> Option<String> {
    let HostSettingValue::Number(valor) = host.system_variable("INSUNITS")? else {
        return None;
    };
    let codigo = valor.round() as i64;
    if codigo == 0 || codigo == 6 {
        return None;
    }
    Some(format!(
        "aviso: o desenho está em {}; volume e fôrma supõem metro",
        nome_da_unidade(codigo)
    ))
}

fn nome_da_unidade(codigo: i64) -> String {
    let nome = match codigo {
        1 => "polegadas",
        2 => "pés",
        3 => "milhas",
        4 => "milímetros",
        5 => "centímetros",
        7 => "quilômetros",
        8 => "microinches",
        9 => "mils",
        10 => "jardas",
        11 => "ångströms",
        12 => "nanômetros",
        13 => "micrômetros",
        14 => "decímetros",
        15 => "decâmetros",
        16 => "hectômetros",
        17 => "gigâmetros",
        18 => "unidades astronômicas",
        19 => "anos-luz",
        20 => "parsecs",
        _ => return format!("unidade de código {codigo}"),
    };
    nome.to_owned()
}

/// Nome do concreto: sem vazio, até 64 caracteres, sem `|`, diferente da prancha e de outro objeto do desenho.
fn validar_nome(host: &dyn HostApi, bruto: &str, alvo: Handle) -> Result<String, String> {
    let nome = bruto.trim();
    if nome.is_empty() {
        return Err("o nome do concreto não pode ser vazio".to_owned());
    }
    if nome.chars().count() > TAMANHO_MAX_NOME {
        return Err(format!(
            "o nome do concreto tem mais de {TAMANHO_MAX_NOME} caracteres"
        ));
    }
    if nome.contains('|') {
        return Err("o nome do concreto não pode ter `|`".to_owned());
    }
    if nome == CLASSE_BIM_PRANCHA {
        return Err(format!(
            "o nome `{nome}` é reservado para a prancha BIM; escolha outro"
        ));
    }
    if let Some(tipo) = tipo_de_outro_com_nome(host, nome, alvo) {
        return Err(if tipo == TipoElementoBim::SolidoLivre.rotulo() {
            format!("o nome `{nome}` já é de outro concreto de sólido livre; escolha outro")
        } else {
            format!("o nome `{nome}` já é de uma peça BIM ({tipo}); escolha outro")
        });
    }
    let projeto = bim::ler_projeto_xrecord(host)?;
    if projeto.is_some_and(|p| p.elementos.iter().any(|e| e.id() == nome)) {
        return Err(if bim::ids_bim_ativos_no_desenho(host).contains(nome) {
            format!("o nome `{nome}` já é de uma peça BIM do projeto; escolha outro")
        } else {
            format!(
                "o nome `{nome}` já é de uma peça BIM do projeto que não está mais no desenho (resto de peça apagada); escolha outro nome"
            )
        });
    }
    Ok(nome.to_owned())
}

/// Tipo (rótulo) do carimbo de outro objeto do desenho com este id, se há.
fn tipo_de_outro_com_nome(host: &dyn HostApi, nome: &str, alvo: Handle) -> Option<String> {
    host.document()
        .entities()
        .map(|e| e.common().handle)
        .filter(|h| *h != alvo)
        .find_map(|h| {
            let registro = host.read_record(h, APP_XDATA_BIM)?;
            match (registro.values.first(), registro.values.get(1)) {
                (Some(XDataValue::String(id)), Some(XDataValue::String(tipo))) if id == nome => {
                    Some(tipo.clone())
                }
                _ => None,
            }
        })
}

/// fck em MPa: número maior que zero, vírgula ou ponto.
fn ler_fck(texto: &str) -> Result<f64, String> {
    texto
        .trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v > 0.0)
        .ok_or_else(|| "fck inválido: informe um número maior que zero (MPa)".to_owned())
}

// --------------------------------------------------------------------------
// Remoção
// --------------------------------------------------------------------------

/// Tira o carimbo e, se nenhum outro sólido usa o nome, o registro. O sólido fica. Erro se o objeto não é concreto
/// livre; a remoção é um grupo de desfazer só.
fn remover(host: &mut dyn HostApi, alvo: Handle) -> Result<Vec<String>, String> {
    let id = id_do_concreto(host, alvo)
        .ok_or_else(|| "o objeto escolhido não é concreto de sólido livre".to_owned())?;
    let outro = outro_usa_o_nome(host, &id, alvo);
    let carimbo_antes = host.read_record(alvo, APP_XDATA_BIM).cloned();
    let registro_antes = guardar_entradas(host, &id);
    let saida = aviso_de_saida_do_original(host, &id, alvo);
    host.begin_undo_group(&format!("TRSul: remover concreto {id}"));
    let resultado = (|| -> Result<(), String> {
        if !host.remove_record(alvo, APP_XDATA_BIM) {
            return Err(format!("a base recusou tirar o carimbo do concreto `{id}`"));
        }
        if !outro {
            concreto_registro::apagar(host, &id)?;
        }
        host.set_dirty();
        Ok(())
    })();
    if resultado.is_err() {
        // Erro no meio: põe de volta o carimbo e o registro de antes, como a gravação faz.
        restaurar_carimbo(host, alvo, carimbo_antes);
        let _ = restaurar_entradas(host, &id, registro_antes);
    }
    host.end_undo_group();
    resultado?;
    let mut linhas = vec![format!(
        "TRSul: `{id}` deixou de ser concreto; o sólido continua no desenho"
    )];
    linhas.extend(saida);
    Ok(linhas)
}

fn restaurar_carimbo(host: &mut dyn HostApi, alvo: Handle, carimbo: Option<ExtendedDataRecord>) {
    if let Some(anterior) = carimbo {
        host.write_record(alvo, anterior);
    }
}

// --------------------------------------------------------------------------
// Releitura automática
// --------------------------------------------------------------------------

/// Antes dos comandos que leem o concreto: primeiro os registros órfãos (erro, e o registro sai num grupo de desfazer
/// só), depois a releitura dos sólidos que mudaram. Um registro órfão é erro na 1ª vez; na 2ª o comando roda.
pub(crate) fn atualizar_mudados(host: &mut dyn HostApi) -> Result<(), String> {
    recusar_orfaos(host)?;
    let repetidos: BTreeSet<String> = bim::ids_bim_repetidos(host)
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    let em_bloco: BTreeSet<String> = bim::ids_bim_em_bloco(host).into_iter().collect();
    let mut erros: Vec<String> = Vec::new();
    let mut pendentes: Vec<(Handle, Registro)> = Vec::new();
    for (h, id) in handles_livres(host) {
        if repetidos.contains(&id) || em_bloco.contains(&id) {
            continue;
        }
        if na_aba_de_papel(host, h) {
            erros.push(format!(
                "o concreto `{id}` está na aba de papel; volte o sólido para o Model ou rode {COMANDO_REMOVER}"
            ));
            continue;
        }
        let registro = match concreto_registro::ler_com_motivo(host, &id) {
            Ok(Some(registro)) => registro,
            Ok(None) => {
                erros.push(format!(
                    "concreto `{id}`: não tem registro no desenho; rode TRS_CONCRETO nele"
                ));
                continue;
            }
            Err(motivo) => {
                erros.push(format!(
                    "concreto `{id}`: o registro não se lê ({motivo}); rode TRS_CONCRETO nele"
                ));
                continue;
            }
        };
        let atual = assinatura_do_handle(host, h);
        if registro.handle == h && atual == Some(registro.assinatura) {
            continue;
        }
        pendentes.push((h, registro));
    }
    if !pendentes.is_empty() {
        host.begin_undo_group("TRSul: atualizar concreto");
        let mut linhas: Vec<String> = Vec::new();
        for (h, antigo) in pendentes {
            match regravar(host, h, &antigo) {
                Ok(mensagens) => linhas.extend(mensagens),
                Err(motivo) => erros.push(format!(
                    "concreto `{}`: {motivo}, ou tire-a com {COMANDO_REMOVER}",
                    antigo.id
                )),
            }
        }
        host.end_undo_group();
        for linha in &linhas {
            host.push_info(linha);
        }
    }
    if erros.is_empty() {
        Ok(())
    } else {
        Err(erros.join("; "))
    }
}

/// Registros órfãos saem num grupo de desfazer só, e a recusa diz quais foram. Sem órfão, não abre grupo.
fn recusar_orfaos(host: &mut dyn HostApi) -> Result<(), String> {
    let orfaos = concreto_registro::orfaos(host);
    if orfaos.is_empty() {
        return Ok(());
    }
    host.begin_undo_group("TRSul: concreto que saiu do desenho");
    let mut falhas: Vec<String> = Vec::new();
    for (nome, _) in &orfaos {
        if let Err(motivo) = concreto_registro::apagar_nome(host, nome) {
            falhas.push(motivo);
        }
    }
    host.end_undo_group();
    let rotulos: Vec<String> = orfaos
        .iter()
        .map(|(_, rotulo)| format!("`{rotulo}`"))
        .collect();
    let mut mensagem = if rotulos.len() == 1 {
        format!(
            "o concreto {} saiu do desenho (sólido apagado, ou refeito por UNION)",
            rotulos.join(", ")
        )
    } else {
        format!(
            "os concretos {} saíram do desenho (sólido apagado, ou refeito por UNION)",
            rotulos.join(", ")
        )
    };
    mensagem.push_str(
        ". Se foi UNION, rode TRS_CONCRETO no sólido novo; se apagou de propósito, repita o comando",
    );
    if !falhas.is_empty() {
        mensagem.push_str(&format!("; {}", falhas.join("; ")));
    }
    Err(mensagem)
}

/// Sólido na aba de papel (layout): o dono é o bloco de papel.
fn na_aba_de_papel(host: &dyn HostApi, h: Handle) -> bool {
    host.document()
        .get_entity(h)
        .is_some_and(|e| em_aba_de_papel(host, e.common().owner_handle))
}

/// Extrai de novo o sólido `h` e regrava o registro e o carimbo. Devolve as mensagens da releitura: a de que o
/// original saiu (cópia que passa a valer como o concreto, uma vez só), e a de mudança (volume ou fôrma, ou só
/// o lugar). Com o original fora, só volume ou fôrma diferentes entram na mensagem de mudança. Sem nada, vazio.
/// Se a base recusa o carimbo, o registro volta ao de antes (a releitura seguinte não passa calada).
fn regravar(host: &mut dyn HostApi, h: Handle, antigo: &Registro) -> Result<Vec<String>, String> {
    let assinatura_nova = assinatura_do_handle(host, h)
        .ok_or_else(|| format!("o concreto `{}` não é mais um sólido 3D", antigo.id))?;
    let preparado = extrair(host, h, antigo.fundo_no_terreno)?;
    let novo = Registro::novo(
        &antigo.id,
        &antigo.pavimento,
        antigo.fck_mpa,
        antigo.fundo_no_terreno,
        h,
        assinatura_nova,
        &preparado,
    );
    let elemento = novo.elemento();
    let quantitativo = elemento.quantitativo().map_err(|e| e.to_string())?;
    let saida = aviso_de_saida_do_original(host, &antigo.id, h);
    let mudanca = mensagem_de_mudanca(antigo, &novo, &quantitativo);
    let registro_antes = guardar_entradas(host, &antigo.id);
    concreto_registro::gravar(host, &novo)?;
    if !host.write_record(h, bim::montar_carimbo_bim(&elemento, &quantitativo)) {
        let _ = restaurar_entradas(host, &antigo.id, registro_antes);
        return Err(format!(
            "a base recusou gravar o carimbo do concreto `{}`",
            antigo.id
        ));
    }
    let mut linhas: Vec<String> = Vec::new();
    if let Some(aviso) = saida {
        linhas.push(format!(
            "TRSul: este sólido passou a valer como `{}`; {aviso}",
            antigo.id
        ));
        if mesmo_tamanho(antigo, &novo) {
            return Ok(linhas);
        }
    }
    linhas.extend(mudanca);
    Ok(linhas)
}

/// Mensagem da releitura: `None` se volume, fôrma e caixa são os mesmos (dentro das tolerâncias).
fn mensagem_de_mudanca(
    antigo: &Registro,
    novo: &Registro,
    quantitativo: &civil_bim::QuantitativoElemento,
) -> Option<String> {
    if mesmo_tamanho(antigo, novo) {
        return if mesma_caixa(antigo, novo) {
            None
        } else {
            Some(format!(
                "TRSul: concreto `{}` mudou de lugar; volume e fôrma iguais",
                novo.id
            ))
        };
    }
    Some(format!(
        "TRSul: concreto `{}` mudou: volume {} → {} m³, fôrma {} → {} m²",
        antigo.id,
        tres_casas(antigo.volume_m3),
        tres_casas(quantitativo.volume_m3),
        tres_casas(antigo.areas.forma_m2()),
        tres_casas(quantitativo.area_forma_m2)
    ))
}

/// Caixa envolvente dos vértices da malha (mínimo e máximo por eixo), se há vértices.
fn caixa_da_malha(malha: &civil_bim::MalhaBim) -> Option<([f64; 3], [f64; 3])> {
    let mut vertices = malha.vertices.iter();
    let primeiro = *vertices.next()?;
    Some(vertices.fold((primeiro, primeiro), |(minimo, maximo), p| {
        (
            [
                minimo[0].min(p[0]),
                minimo[1].min(p[1]),
                minimo[2].min(p[2]),
            ],
            [
                maximo[0].max(p[0]),
                maximo[1].max(p[1]),
                maximo[2].max(p[2]),
            ],
        )
    }))
}

/// Mesma caixa envolvente (cada canto dentro de `civil_base::tol::COMPRIMENTO`).
fn mesma_caixa(antigo: &Registro, novo: &Registro) -> bool {
    match (caixa_da_malha(&antigo.malha), caixa_da_malha(&novo.malha)) {
        (Some((amin, amax)), Some((bmin, bmax))) => amin
            .iter()
            .chain(amax.iter())
            .zip(bmin.iter().chain(bmax.iter()))
            .all(|(x, y)| tol::igual_comprimento(*x, *y)),
        (None, None) => true,
        _ => false,
    }
}

/// Volume e fôrma iguais dentro das tolerâncias de `civil_base::tol`: sem mensagem de mudança.
fn mesmo_tamanho(antigo: &Registro, novo: &Registro) -> bool {
    tol::igual_volume(antigo.volume_m3, novo.volume_m3)
        && tol::igual_area(antigo.areas.forma_m2(), novo.areas.forma_m2())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use crate::teste_host::FakeHost;
    use civil_bim::{ElementoBim, MaterialConcreto};
    use ocs_plugin_api::host::EntityType;
    use ocs_plugin_api::host::document::entities::{AcisData, Mesh, MeshFace, Solid3D};
    use ocs_plugin_api::host::document::types::Vector3;

    /// Sólido de caixa `dx × dy × dz` com os seis planos no ACIS (para a fôrma) e a malha dada pelo CAD.
    fn caixa_acis(dx: f64, dy: f64, dz: f64) -> AcisData {
        use ocs_plugin_api::host::document::entities::acis::SatDocument;
        let mut doc = SatDocument::new_body();
        doc.add_plane_surface([0.0, 0.0, 0.0], [0.0, 0.0, -1.0], [1.0, 0.0, 0.0]);
        doc.add_plane_surface([0.0, 0.0, dz], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
        doc.add_plane_surface([0.0, 0.0, 0.0], [0.0, -1.0, 0.0], [1.0, 0.0, 0.0]);
        doc.add_plane_surface([0.0, dy, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]);
        doc.add_plane_surface([0.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        doc.add_plane_surface([dx, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        AcisData::from_sat(&doc.to_sat_string())
    }

    /// Malha de caixa `dx × dy × dz` (doze triângulos, orientada para fora).
    fn caixa_malha(dx: f64, dy: f64, dz: f64) -> Mesh {
        let pontos = [
            (0.0, 0.0, 0.0),
            (dx, 0.0, 0.0),
            (dx, dy, 0.0),
            (0.0, dy, 0.0),
            (0.0, 0.0, dz),
            (dx, 0.0, dz),
            (dx, dy, dz),
            (0.0, dy, dz),
        ];
        let faces: Vec<Vec<usize>> = vec![
            vec![0, 2, 1],
            vec![0, 3, 2],
            vec![4, 5, 6],
            vec![4, 6, 7],
            vec![0, 1, 5],
            vec![0, 5, 4],
            vec![2, 3, 7],
            vec![2, 7, 6],
            vec![1, 2, 6],
            vec![1, 6, 5],
            vec![0, 4, 7],
            vec![0, 7, 3],
        ];
        Mesh {
            vertices: pontos
                .iter()
                .map(|&(x, y, z)| Vector3::new(x, y, z))
                .collect(),
            faces: faces
                .into_iter()
                .map(|vertices| MeshFace { vertices })
                .collect(),
            ..Default::default()
        }
    }

    /// Desenho com um sólido de caixa 4×3×2 (ACIS e malha prontos) e a seleção dele.
    fn host_com_caixa() -> (FakeHost, Handle) {
        let mut host = FakeHost::default();
        let solido = Solid3D {
            acis_data: caixa_acis(4.0, 3.0, 2.0),
            ..Default::default()
        };
        let h = host.add_entity(EntityType::Solid3D(solido));
        host.set_selection(&[h]).expect("seleção");
        host.malha_suavizada = Some(caixa_malha(4.0, 3.0, 2.0));
        (host, h)
    }

    fn resposta(alvo: Handle, nome: &str) -> Resposta {
        Resposta {
            alvo,
            nome: nome.to_owned(),
            pavimento: "Térreo".to_owned(),
            fck: "30".to_owned(),
            fundo: true,
        }
    }

    #[test]
    fn caixa_4_3_2_da_volume_24_e_forma_28() {
        let (mut host, h) = host_com_caixa();
        let linhas = lancar(&mut host, &resposta(h, "B1")).expect("concreto da caixa");
        let linha = linhas.first().expect("mensagem").clone();
        assert!(
            linha.starts_with("TRSul: concreto `B1`: volume 24,000 m³, fôrma 28,000 m²"),
            "{linha}"
        );
        assert!(
            linha.ends_with("(laterais 28,000; tetos 0,000; curvas 0,000; inclinadas 0,000)"),
            "{linha}"
        );
    }

    #[test]
    fn gravacao_deixa_o_solido_no_lugar_e_o_carimbo_e_o_registro() {
        let (mut host, h) = host_com_caixa();
        let camada_antes = host.doc.get_entity(h).map(|e| e.common().layer.clone());
        lancar(&mut host, &resposta(h, "B1")).expect("concreto");
        assert!(host.doc.get_entity(h).is_some());
        assert_eq!(
            host.doc.get_entity(h).map(|e| e.common().layer.clone()),
            camada_antes
        );
        assert_eq!(tipo_do_carimbo(&host, h).as_deref(), Some("Concreto"));
        assert_eq!(bim::id_do_carimbo_bim(&host, h).as_deref(), Some("B1"));
        assert!(ler(&host, "B1").expect("lê").is_some());
    }

    #[test]
    fn gravacao_fica_num_unico_grupo_de_desfazer() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("concreto");
        let inicios = host
            .sequencia
            .iter()
            .filter(|e| e.starts_with("begin:TRSul: concreto B1"))
            .count();
        assert_eq!(inicios, 1);
        assert_eq!(host.sequencia.last().map(String::as_str), Some("end"));
    }

    #[test]
    fn nome_invalido_e_recusado_antes_de_abrir_grupo() {
        let (mut host, h) = host_com_caixa();
        for nome in [
            "",
            "   ",
            "C|1",
            "CLASSE_PRANCHA_TESTE_QUE_NAO_EXISTE_NO_DESENHO_E_TEM_MAIS_DE_SESSENTA_E_QUATRO_CARACTERES",
        ] {
            let erro = lancar(&mut host, &resposta(h, nome))
                .err()
                .unwrap_or_default();
            assert!(!erro.is_empty(), "«{nome}» devia dar erro");
        }
        assert!(host.sequencia.iter().all(|e| !e.starts_with("begin:")));
    }

    #[test]
    fn nome_de_prancha_e_recusado() {
        let (mut host, h) = host_com_caixa();
        let erro = lancar(&mut host, &resposta(h, CLASSE_BIM_PRANCHA))
            .err()
            .unwrap_or_default();
        assert!(erro.contains("reservado para a prancha"), "{erro}");
    }

    #[test]
    fn nome_de_peca_parametrica_e_recusado() {
        let (mut host, h) = host_com_caixa();
        let outra = host.add_entity(EntityType::Solid3D(Solid3D::default()));
        carimbo_de_teste(&mut host, outra, "P1", "Pilar Retangular");
        let erro = lancar(&mut host, &resposta(h, "P1"))
            .err()
            .unwrap_or_default();
        assert!(erro.contains("`P1`") && erro.contains("peça BIM"), "{erro}");
    }

    #[test]
    fn nome_de_outro_concreto_e_recusado() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("primeiro");
        let segundo = Solid3D {
            acis_data: caixa_acis(4.0, 3.0, 2.0),
            ..Default::default()
        };
        let h2 = host.add_entity(EntityType::Solid3D(segundo));
        host.set_selection(&[h2]).expect("seleção");
        host.malha_suavizada = Some(caixa_malha(4.0, 3.0, 2.0));
        let erro = lancar(&mut host, &resposta(h2, "B1"))
            .err()
            .unwrap_or_default();
        assert!(
            erro.contains("já é de outro concreto de sólido livre"),
            "{erro}"
        );
    }

    #[test]
    fn fck_aceita_virgula_e_recusa_o_invalido() {
        assert!((ler_fck("25,5").expect("vírgula") - 25.5).abs() < 1e-12);
        assert!((ler_fck(" 30 ").expect("espaço") - 30.0).abs() < 1e-12);
        for ruim in ["0", "-1", "abc", "", "nan", "inf"] {
            assert!(ler_fck(ruim).is_err(), "«{ruim}» devia ser recusado");
        }
    }

    #[test]
    fn proximo_nome_pula_os_usados() {
        let (mut host, h) = host_com_caixa();
        assert_eq!(proximo_nome(&host), "C1");
        lancar(&mut host, &resposta(h, "C1")).expect("C1");
        assert_eq!(proximo_nome(&host), "C2");
    }

    #[test]
    fn copia_abre_com_o_proximo_nome_e_nao_apaga_o_registro_da_original() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("original");
        // Cópia: mesmo carimbo (COPY leva o XDATA). A janela não pode sugerir o nome repetido.
        let mut solido = concreto_registro::solido_do_handle(&host, h).expect("sólido");
        solido.common.handle = Handle::NULL; // COPY dá handle novo ao sólido
        let copia = host.add_entity(EntityType::Solid3D(solido));
        let carimbo = host
            .read_record(h, APP_XDATA_BIM)
            .cloned()
            .expect("carimbo");
        host.write_record(copia, carimbo);
        let (janela, _) = preparar_janela(&host, copia).expect("janela da cópia");
        assert_eq!(janela.nome, "C1");
        assert!(!janela.editar);
        // Gravar a cópia com outro nome não apaga o registro da original.
        host.malha_suavizada = Some(caixa_malha(4.0, 3.0, 2.0));
        host.set_selection(&[copia]).expect("seleção");
        lancar(&mut host, &resposta(copia, "B2")).expect("cópia com outro nome");
        assert!(ler(&host, "B1").expect("lê B1").is_some());
        assert!(ler(&host, "B2").expect("lê B2").is_some());
    }

    #[test]
    fn remover_tira_o_carimbo_e_o_registro_e_o_solido_fica() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("concreto");
        let linhas = remover(&mut host, h).expect("remove");
        assert_eq!(
            linhas,
            vec!["TRSul: `B1` deixou de ser concreto; o sólido continua no desenho".to_owned()]
        );
        assert!(host.doc.get_entity(h).is_some());
        assert!(bim::id_do_carimbo_bim(&host, h).is_none());
        assert!(ler(&host, "B1").expect("lê").is_none());
    }

    #[test]
    fn remover_objeto_que_nao_e_concreto_da_erro() {
        let (mut host, h) = host_com_caixa();
        let erro = remover(&mut host, h).err().unwrap_or_default();
        assert_eq!(erro, "o objeto escolhido não é concreto de sólido livre");
    }

    #[test]
    fn atualizar_sem_mudanca_nao_abre_grupo() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("concreto");
        let antes = host.sequencia.len();
        atualizar_mudados(&mut host).expect("sem mudança");
        assert_eq!(host.sequencia.len(), antes);
        assert!(!antes_do_comando(&mut host, bim::COMANDO_QUANTITATIVOS));
        assert!(host.infos.iter().all(|i| !i.contains("mudou")));
    }

    #[test]
    fn atualizar_com_mudanca_regrava_e_avisa() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("concreto");
        // O CAD devolve outra malha e outro ACIS (sólido escalado 2×): volume 8 vezes, fôrma 4 vezes.
        if let Some(EntityType::Solid3D(s)) = host.doc.get_entity_mut(h) {
            s.acis_data = caixa_acis(8.0, 6.0, 4.0);
        }
        host.malha_suavizada = Some(caixa_malha(8.0, 6.0, 4.0));
        atualizar_mudados(&mut host).expect("relê");
        let aviso = host
            .infos
            .iter()
            .find(|i| i.contains("mudou"))
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            aviso,
            "TRSul: concreto `B1` mudou: volume 24,000 → 192,000 m³, fôrma 28,000 → 112,000 m²"
        );
        let lido = ler(&host, "B1").expect("lê").expect("existe");
        assert!((lido.volume_m3 - 192.0).abs() < 1e-6);
    }

    #[test]
    fn registro_que_sumiu_nomeia_o_concreto() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("concreto");
        apagar_registro_de_teste(&mut host, "B1");
        let erro = atualizar_mudados(&mut host).err().unwrap_or_default();
        assert!(
            erro.contains("`B1`") && erro.contains("TRS_CONCRETO"),
            "{erro}"
        );
    }

    #[test]
    fn comando_com_erro_de_releitura_nao_roda() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("concreto");
        apagar_registro_de_teste(&mut host, "B1");
        assert!(antes_do_comando(&mut host, bim::COMANDO_QUANTITATIVOS));
        assert!(
            host.erros
                .iter()
                .any(|e| e.starts_with("TRS_BIMQUANTITATIVOS: "))
        );
        assert!(!antes_do_comando(&mut host, "TRS_PILAR"));
    }

    #[test]
    fn janela_recusa_bloco_e_nao_solido() {
        let (mut host, h) = host_com_caixa();
        let erro = preparar_janela(&host, Handle::new(0xFFFF))
            .err()
            .unwrap_or_default();
        assert!(erro.contains("CONVTOSOLID"), "{erro}");
        let mut bloco = ocs_plugin_api::host::document::tables::BlockRecord::new("BLOCO_TESTE");
        bloco.handle = host.doc.allocate_handle();
        let dono = bloco.handle;
        host.doc.block_records.add(bloco).expect("bloco");
        if let Some(EntityType::Solid3D(s)) = host.doc.get_entity_mut(h) {
            s.common.owner_handle = dono;
        }
        let erro = preparar_janela(&host, h).err().unwrap_or_default();
        assert!(erro.contains("dentro de bloco"), "{erro}");
    }

    #[test]
    fn unidade_diferente_de_metro_gera_aviso() {
        let com = |insunits: Option<f64>| FakeHost {
            insunits,
            ..FakeHost::default()
        };
        assert!(
            aviso_unidade(&com(Some(4.0)))
                .is_some_and(|a| a.contains("milímetros") && a.ends_with("supõem metro"))
        );
        assert!(aviso_unidade(&com(Some(6.0))).is_none());
        assert!(aviso_unidade(&com(Some(0.0))).is_none());
        assert!(aviso_unidade(&com(None)).is_none());
    }

    #[test]
    fn so_o_concreto_no_desenho_entra_no_projeto_e_nos_quantitativos() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("concreto");
        let projeto = bim::carregar_projeto_ativo(&host).expect("projeto com só a peça livre");
        assert_eq!(projeto.elementos.len(), 1);
        assert_eq!(projeto.elementos[0].id(), "B1");
        let (pecas, avisos) = crate::armadura_concreto::pecas_bim(&host);
        assert_eq!(pecas.len(), 1, "{avisos:?}");
    }

    fn pilar_de_teste(id: &str) -> ElementoBim {
        ElementoBim::PilarRetangular {
            id: id.into(),
            pavimento: "Térreo".into(),
            base: [0.0, 0.0, 0.0],
            largura: 0.30,
            profundidade: 0.40,
            altura: 3.00,
            rotacao_rad: 0.0,
            material: MaterialConcreto::padrao(),
        }
    }

    #[test]
    fn criar_elemento_recusa_id_de_concreto_livre_antes_do_grupo() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("concreto");
        let grupos_antes = host
            .eventos
            .iter()
            .filter(|e| e.starts_with("begin:"))
            .count();
        let erro = bim::criar_elemento(&mut host, pilar_de_teste("B1"))
            .err()
            .unwrap_or_default();
        assert_eq!(
            erro,
            "o id `B1` já é de um concreto de sólido livre; escolha outro id"
        );
        assert_eq!(
            host.eventos
                .iter()
                .filter(|e| e.starts_with("begin:"))
                .count(),
            grupos_antes
        );
        assert!(host.doc.get_entity(h).is_some(), "o sólido do usuário fica");
    }

    #[test]
    fn proximo_id_livre_pula_o_id_de_concreto() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "P1")).expect("concreto de nome P1");
        assert_eq!(bim::proximo_id_livre(&host, 'P'), "P2");
        assert_eq!(bim::proximo_id_livre(&host, 'V'), "V1");
    }

    #[test]
    fn projeto_com_concreto_sem_registro_pede_o_trs_concreto() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("concreto");
        apagar_registro_de_teste(&mut host, "B1");
        let erro = bim::carregar_projeto_ativo(&host).err().unwrap_or_default();
        assert_eq!(
            erro,
            "o concreto `B1` não tem registro no desenho; rode TRS_CONCRETO nele"
        );
    }

    #[test]
    fn projeto_sem_xrecord_leva_so_o_concreto() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("concreto");
        assert!(host.xrecords.keys().all(|k| k.starts_with("CONCRETO_")));
        let projeto = bim::carregar_projeto_ativo(&host).expect("projeto");
        assert_eq!(
            projeto
                .elementos
                .iter()
                .map(|e| e.id().to_owned())
                .collect::<Vec<_>>(),
            vec!["B1".to_owned()]
        );
    }

    /// Põe um carimbo BIM (id e tipo) num objeto, como as peças paramétricas e os sólidos livres fazem.
    fn carimbo_de_teste(host: &mut FakeHost, h: Handle, id: &str, tipo: &str) {
        let mut registro = ExtendedDataRecord::new(APP_XDATA_BIM);
        registro.add_value(XDataValue::String(id.to_owned()));
        registro.add_value(XDataValue::String(tipo.to_owned()));
        assert!(host.write_record(h, registro));
    }

    /// Apaga só o registro (simula um XRecord perdido).
    fn apagar_registro_de_teste(host: &mut FakeHost, id: &str) {
        host.xrecords
            .remove(&concreto_registro::nome_do_registro(id));
    }

    #[test]
    fn nome_com_64_caracteres_passa_e_com_65_nao() {
        let (host, h) = host_com_caixa();
        assert!(validar_nome(&host, &"a".repeat(64), h).is_ok());
        assert!(validar_nome(&host, &"a".repeat(65), h).is_err());
    }

    #[test]
    fn remover_com_copia_que_usa_o_mesmo_id_mantem_o_registro() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("concreto");
        let mut solido = concreto_registro::solido_do_handle(&host, h).expect("sólido");
        solido.common.handle = Handle::NULL;
        let copia = host.add_entity(EntityType::Solid3D(solido));
        let carimbo = host
            .read_record(h, APP_XDATA_BIM)
            .cloned()
            .expect("carimbo");
        host.write_record(copia, carimbo);
        remover(&mut host, h).expect("remove o original");
        assert!(
            ler(&host, "B1").expect("lê").is_some(),
            "a cópia ainda usa o registro B1"
        );
    }

    #[test]
    fn atualizar_regrava_quando_o_concreto_passou_para_outro_solido() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("concreto");
        let mut solido = concreto_registro::solido_do_handle(&host, h).expect("sólido");
        solido.common.handle = Handle::NULL;
        let h2 = host.add_entity(EntityType::Solid3D(solido));
        let carimbo = host
            .read_record(h, APP_XDATA_BIM)
            .cloned()
            .expect("carimbo");
        host.write_record(h2, carimbo);
        host.remove_record(h, APP_XDATA_BIM);
        atualizar_mudados(&mut host).expect("relê");
        let lido = ler(&host, "B1").expect("lê").expect("existe");
        assert_eq!(lido.handle, h2);
    }

    #[test]
    fn mesmo_tamanho_olha_o_volume() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("concreto");
        let antigo = ler(&host, "B1").expect("lê").expect("existe");
        let mut outro = antigo.clone();
        outro.volume_m3 += 1.0;
        assert!(mesmo_tamanho(&antigo, &antigo.clone()));
        assert!(!mesmo_tamanho(&antigo, &outro));
    }

    #[test]
    fn janela_de_edicao_mostra_o_fck_com_virgula() {
        let (mut host, h) = host_com_caixa();
        let mut r = resposta(h, "B1");
        r.fck = "25,5".to_owned();
        lancar(&mut host, &r).expect("B1");
        let (janela, _) = preparar_janela(&host, h).expect("janela");
        assert_eq!(janela.fck, "25,5");
        assert!(janela.editar);
    }

    #[test]
    fn trocar_o_nome_apaga_o_registro_antigo() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("B1");
        lancar(&mut host, &resposta(h, "B3")).expect("troca para B3");
        assert!(ler(&host, "B1").expect("lê").is_none());
        assert!(ler(&host, "B3").expect("lê").is_some());
    }

    #[test]
    fn aviso_de_unidade_sai_na_mensagem_da_gravacao() {
        let (mut host, h) = host_com_caixa();
        host.insunits = Some(4.0);
        let linhas = lancar(&mut host, &resposta(h, "B1")).expect("B1");
        assert!(
            linhas
                .iter()
                .any(|l| l.starts_with("aviso: o desenho está em milímetros")),
            "{linhas:?}"
        );
    }

    #[test]
    fn id_de_peca_parametrica_nao_e_concreto() {
        let (mut host, h) = host_com_caixa();
        carimbo_de_teste(&mut host, h, "P1", "Pilar Retangular");
        assert_eq!(id_do_concreto(&host, h), None);
    }

    #[test]
    fn sólido_na_aba_de_papel_e_recusado() {
        let (mut host, h) = host_com_caixa();
        // O desenho de teste já traz o espaço de papel (*Paper_Space): o sólido vai para ele.
        let dono = host
            .doc
            .block_records
            .iter()
            .find(|br| br.is_paper_space())
            .map(|br| br.handle)
            .expect("espaço de papel");
        if let Some(EntityType::Solid3D(s)) = host.doc.get_entity_mut(h) {
            s.common.owner_handle = dono;
        }
        let erro = preparar_janela(&host, h).err().unwrap_or_default();
        assert!(erro.contains("aba de papel"), "{erro}");
    }

    #[test]
    fn janela_nova_herda_o_pavimento_do_ultimo_concreto() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "C1")).expect("C1");
        let mut s2 = concreto_registro::solido_do_handle(&host, h).expect("sólido");
        s2.common.handle = Handle::NULL;
        s2.common.extended_data = Default::default();
        let h2 = host.add_entity(EntityType::Solid3D(s2));
        host.set_selection(&[h2]).expect("seleção");
        host.malha_suavizada = Some(caixa_malha(4.0, 3.0, 2.0));
        let mut r = resposta(h2, "C2");
        r.pavimento = "Laje 1".to_owned();
        lancar(&mut host, &r).expect("C2 na laje");
        let mut s3 = concreto_registro::solido_do_handle(&host, h).expect("sólido");
        s3.common.handle = Handle::NULL;
        s3.common.extended_data = Default::default();
        let h3 = host.add_entity(EntityType::Solid3D(s3));
        let (janela, _) = preparar_janela(&host, h3).expect("janela");
        assert_eq!(janela.pavimento, "Laje 1");
        assert_eq!(janela.nome, "C3");
    }

    #[test]
    fn erro_ao_apagar_o_nome_antigo_desfaz_a_troca() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("B1");
        host.falha_apagar_xrecord = Some(concreto_registro::nome_do_registro("B1"));
        let erro = lancar(&mut host, &resposta(h, "B3"))
            .err()
            .unwrap_or_default();
        assert!(
            erro.contains("não apagou o registro do concreto `B1`"),
            "{erro}"
        );
        assert_eq!(id_do_concreto(&host, h).as_deref(), Some("B1"));
        assert!(ler(&host, "B1").expect("lê").is_some());
        assert!(ler(&host, "B3").expect("lê").is_none());
    }

    fn trava() -> std::sync::MutexGuard<'static, ()> {
        static TRAVA: Mutex<()> = Mutex::new(());
        TRAVA.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn zerar_pendentes() {
        if let Ok(mut g) = PENDENTE_ALVO.lock() {
            *g = None;
        }
        if let Ok(mut g) = PENDENTE_REMOVER.lock() {
            *g = None;
        }
        if let Ok(mut g) = RESPOSTA.lock() {
            *g = None;
        }
    }

    /// Instante que já passou da validade do pedido (10 s).
    fn instante_vencido() -> Instant {
        Instant::now()
            .checked_sub(std::time::Duration::from_secs(60))
            .unwrap_or_else(Instant::now)
    }

    #[test]
    fn despachar_com_um_solido_selecionado_abre_a_janela() {
        let _trava = trava();
        zerar_pendentes();
        let (mut host, _h) = host_com_caixa();
        despachar(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(host.janelas, 1);
        zerar_pendentes();
    }

    #[test]
    fn janela_com_pedido_recente_abre_e_pedido_vencido_recusa() {
        let _trava = trava();
        zerar_pendentes();
        let (mut host, h) = host_com_caixa();
        guardar_alvo(Instant::now(), h);
        despachar_janela(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(host.janelas, 1);
        let (mut vencida, h2) = host_com_caixa();
        guardar_alvo(instante_vencido(), h2);
        despachar_janela(&mut vencida);
        assert_eq!(vencida.janelas, 0);
        assert!(
            vencida.erros.iter().any(|e| e.contains("venceu")),
            "{:?}",
            vencida.erros
        );
        zerar_pendentes();
    }

    #[test]
    fn remover_com_pedido_recente_tira_o_concreto_e_vencido_recusa() {
        let _trava = trava();
        zerar_pendentes();
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("concreto");
        host.set_selection(&[]).ok();
        guardar_remover(instante_vencido(), h);
        executar_remover(&mut host);
        assert!(
            host.erros.iter().any(|e| e.contains("venceu")),
            "{:?}",
            host.erros
        );
        assert!(ler(&host, "B1").expect("lê").is_some());
        guardar_remover(Instant::now(), h);
        executar_remover(&mut host);
        assert_eq!(host.janelas, 0);
        assert!(ler(&host, "B1").expect("lê").is_none());
        assert!(
            host.infos
                .iter()
                .any(|i| i.contains("deixou de ser concreto")),
            "{:?}",
            host.infos
        );
        zerar_pendentes();
    }

    #[test]
    fn remover_com_um_solido_selecionado_tira_o_concreto() {
        let _trava = trava();
        zerar_pendentes();
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("concreto");
        despachar_remover(&mut host);
        assert!(
            host.infos
                .iter()
                .any(|i| i.contains("deixou de ser concreto")),
            "{:?}",
            host.infos
        );
        assert!(ler(&host, "B1").expect("lê").is_none());
        assert_eq!(host.janelas, 0);
    }

    #[test]
    fn remover_de_objeto_que_nao_e_concreto_diz_o_motivo() {
        let _trava = trava();
        zerar_pendentes();
        let (mut host, _h) = host_com_caixa();
        despachar_remover(&mut host);
        let esperado = format!("{COMANDO_REMOVER}: o objeto escolhido não é concreto");
        assert!(
            host.erros.iter().any(|e| e.contains(&esperado)),
            "{:?}",
            host.erros
        );
    }

    #[test]
    fn executar_grava_o_pedido_recente_e_recusa_o_vencido() {
        let _trava = trava();
        zerar_pendentes();
        let (mut host, h) = host_com_caixa();
        guardar_resposta(Instant::now(), resposta(h, "B1"));
        executar(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            host.infos
                .iter()
                .any(|i| i.contains("TRSul: concreto `B1`")),
            "{:?}",
            host.infos
        );
        assert!(ler(&host, "B1").expect("lê").is_some());
        let (mut vencida, h2) = host_com_caixa();
        guardar_resposta(instante_vencido(), resposta(h2, "B2"));
        executar(&mut vencida);
        assert!(
            vencida.erros.iter().any(|e| e.contains("venceu")),
            "{:?}",
            vencida.erros
        );
        assert!(ler(&vencida, "B2").expect("lê").is_none());
        zerar_pendentes();
    }

    #[test]
    fn janela_le_nome_pavimento_fck_e_o_fundo_desmarcado() {
        let _trava = trava();
        zerar_pendentes();
        let (_host, h) = host_com_caixa();
        let mut janela = JanelaConcreto {
            alvo: h,
            nome: "B1".into(),
            pavimento: "Térreo".into(),
            fck: "30".into(),
            fundo: true,
            editar: false,
        };
        let mut mapa = HashMap::new();
        mapa.insert("nome".to_owned(), DialogValue::Text("B7".to_owned()));
        mapa.insert(
            "pavimento".to_owned(),
            DialogValue::Text("Piso 2".to_owned()),
        );
        mapa.insert("fck".to_owned(), DialogValue::Text("25".to_owned()));
        mapa.insert("fundo".to_owned(), DialogValue::Bool(false));
        let passo = janela.on_dialog_response(DialogResponse::Submitted(mapa));
        assert!(matches!(passo, CommandStep::Dispatch(_)));
        let guardada = RESPOSTA.lock().ok().and_then(|mut g| g.take());
        let (_, r) = guardada.expect("resposta guardada");
        assert_eq!(r.nome, "B7");
        assert_eq!(r.pavimento, "Piso 2");
        assert_eq!(r.fck, "25");
        assert!(!r.fundo);
        zerar_pendentes();
    }

    #[test]
    fn texto_do_numero_so_mostra_as_casas_necessarias() {
        assert_eq!(texto_do_numero(30.0), "30");
        assert_eq!(texto_do_numero(2.5), "2,5");
        assert_eq!(texto_do_numero(1.25), "1,25");
    }

    #[test]
    fn unidade_sem_nome_conhecido_mostra_o_codigo() {
        let (mut host, h) = host_com_caixa();
        host.insunits = Some(99.0);
        let linhas = lancar(&mut host, &resposta(h, "B1")).expect("concreto");
        assert!(
            linhas.iter().any(|l| l.contains("unidade de código 99")),
            "{linhas:?}"
        );
    }

    #[test]
    fn erro_ao_apagar_o_registro_devolve_o_carimbo() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("B1");
        host.falha_apagar_xrecord = Some(concreto_registro::nome_do_registro("B1"));
        let erro = remover(&mut host, h).err().unwrap_or_default();
        assert!(
            erro.contains("não apagou o registro do concreto `B1`"),
            "{erro}"
        );
        assert_eq!(id_do_concreto(&host, h).as_deref(), Some("B1"));
    }

    #[test]
    fn atualizar_nao_regrava_o_registro_pela_copia_de_mesmo_id() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("concreto");
        let mut solido = concreto_registro::solido_do_handle(&host, h).expect("sólido");
        solido.common.handle = Handle::NULL;
        let copia = host.add_entity(EntityType::Solid3D(solido));
        let carimbo = host
            .read_record(h, APP_XDATA_BIM)
            .cloned()
            .expect("carimbo");
        host.write_record(copia, carimbo);
        atualizar_mudados(&mut host).expect("sem mudança");
        let registro = ler(&host, "B1").expect("lê").expect("existe");
        assert_eq!(registro.handle, h);
    }

    #[test]
    fn mesmo_tamanho_olha_a_forma() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("concreto");
        let antigo = ler(&host, "B1").expect("lê").expect("existe");
        let mut outro = antigo.clone();
        outro.areas.vertical += 1.0;
        assert!(!mesmo_tamanho(&antigo, &outro));
    }

    #[test]
    fn ids_livres_e_pecas_contam_cada_concreto() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("B1");
        let h2 = host.add_entity(EntityType::Solid3D(Solid3D {
            acis_data: caixa_acis(4.0, 3.0, 2.0),
            ..Default::default()
        }));
        lancar(&mut host, &resposta(h2, "B2")).expect("B2");
        assert_eq!(concreto_registro::ids_livres(&host).len(), 2);
        assert_eq!(
            concreto_registro::elementos_livres(&host)
                .expect("peças")
                .len(),
            2
        );
    }

    #[test]
    fn peca_com_assinatura_de_outro_corpo_da_erro() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("concreto");
        let mut registro = ler(&host, "B1").expect("lê").expect("existe");
        registro.assinatura = 0;
        concreto_registro::gravar(&mut host, &registro).expect("grava");
        let erro = concreto_registro::elementos_livres(&host)
            .err()
            .unwrap_or_default();
        assert!(erro.contains("mudou depois da última leitura"), "{erro}");
    }

    #[test]
    fn clique_no_solido_guarda_o_alvo_e_pede_a_janela_ou_a_remocao() {
        let _trava = trava();
        zerar_pendentes();
        let (mut host, h) = host_com_caixa();
        let mut pegar = PegarSolido;
        assert!(pegar.needs_object_pick());
        let CommandStep::Dispatch(comando) = pegar.on_object_pick(h, [0.0, 0.0, 0.0]) else {
            panic!("o clique devia pedir a janela");
        };
        assert_eq!(comando, COMANDO_JANELA);
        despachar_janela(&mut host);
        assert_eq!(host.janelas, 1);
        lancar(&mut host, &resposta(h, "B1")).expect("concreto");
        let mut tirar = PegarSolidoRemover;
        assert!(tirar.needs_object_pick());
        let CommandStep::Dispatch(comando) = tirar.on_object_pick(h, [0.0, 0.0, 0.0]) else {
            panic!("o clique devia pedir a remoção");
        };
        assert_eq!(comando, COMANDO_REMOVER_EXECUTAR);
        host.set_selection(&[]).ok();
        executar_remover(&mut host);
        assert!(ler(&host, "B1").expect("lê").is_none());
        zerar_pendentes();
    }

    #[test]
    fn titulo_da_janela_muda_na_edicao() {
        let (_host, h) = host_com_caixa();
        let nova = JanelaConcreto {
            alvo: h,
            nome: String::new(),
            pavimento: String::new(),
            fck: String::new(),
            fundo: true,
            editar: false,
        };
        let editando = JanelaConcreto {
            alvo: h,
            nome: "B1".into(),
            pavimento: "Térreo".into(),
            fck: "30".into(),
            fundo: true,
            editar: true,
        };
        let titulo_nova = nova.modal_dialog().map(|d| d.title).unwrap_or_default();
        let titulo_editando = editando.modal_dialog().map(|d| d.title).unwrap_or_default();
        assert_eq!(titulo_nova, TITULO);
        assert_eq!(titulo_editando, TITULO_EDITAR);
    }

    /// Caixa 4×3×2 deslocada `d` metros em x (ACIS).
    fn caixa_acis_deslocada(d: f64) -> AcisData {
        use ocs_plugin_api::host::document::entities::acis::SatDocument;
        let mut doc = SatDocument::new_body();
        doc.add_plane_surface([d, 0.0, 0.0], [0.0, 0.0, -1.0], [1.0, 0.0, 0.0]);
        doc.add_plane_surface([d, 0.0, 2.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
        doc.add_plane_surface([d, 0.0, 0.0], [0.0, -1.0, 0.0], [1.0, 0.0, 0.0]);
        doc.add_plane_surface([d, 3.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]);
        doc.add_plane_surface([d, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        doc.add_plane_surface([4.0 + d, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        AcisData::from_sat(&doc.to_sat_string())
    }

    /// Malha da caixa 4×3×2 deslocada `d` metros em x.
    fn caixa_malha_deslocada(d: f64) -> Mesh {
        let mut malha = caixa_malha(4.0, 3.0, 2.0);
        for v in malha.vertices.iter_mut() {
            v.x += d;
        }
        malha
    }

    /// Move a caixa `h` de lugar (ACIS e malha): assinatura nova, volume e fôrma iguais.
    fn mover_caixa(host: &mut FakeHost, h: Handle, d: f64) {
        if let Some(EntityType::Solid3D(s)) = host.doc.get_entity_mut(h) {
            s.acis_data = caixa_acis_deslocada(d);
        }
        host.malha_suavizada = Some(caixa_malha_deslocada(d));
    }

    /// Outra caixa 4×3×2 no desenho, selecionada, com a malha pronta.
    fn adicionar_caixa(host: &mut FakeHost) -> Handle {
        let solido = Solid3D {
            acis_data: caixa_acis(4.0, 3.0, 2.0),
            ..Default::default()
        };
        let h = host.add_entity(EntityType::Solid3D(solido));
        host.set_selection(&[h]).expect("seleção");
        host.malha_suavizada = Some(caixa_malha(4.0, 3.0, 2.0));
        h
    }

    /// Cópia (COPY) do sólido `h`, com o mesmo carimbo.
    fn copiar_com_carimbo(host: &mut FakeHost, h: Handle) -> Handle {
        let mut solido = concreto_registro::solido_do_handle(host, h).expect("sólido");
        solido.common.handle = Handle::NULL;
        let copia = host.add_entity(EntityType::Solid3D(solido));
        let carimbo = host
            .read_record(h, APP_XDATA_BIM)
            .cloned()
            .expect("carimbo");
        host.write_record(copia, carimbo);
        copia
    }

    /// Entradas de um XRecord que não se lê (a linha 1 não é do formato).
    fn registro_que_nao_le() -> Vec<XRecordEntry> {
        vec![
            XRecordEntry::int16(70, 1),
            XRecordEntry::string(1, "X|lixo".to_owned()),
        ]
    }

    fn resposta_com(alvo: Handle, nome: &str, pavimento: &str, fck: &str, fundo: bool) -> Resposta {
        Resposta {
            alvo,
            nome: nome.to_owned(),
            pavimento: pavimento.to_owned(),
            fck: fck.to_owned(),
            fundo,
        }
    }

    fn eventos_de_grupo(host: &FakeHost) -> (usize, usize) {
        let begins = host
            .eventos
            .iter()
            .filter(|e| e.starts_with("begin:"))
            .count();
        let ends = host.eventos.iter().filter(|e| e.as_str() == "end").count();
        (begins, ends)
    }

    /// Cunha: perfil (x, z) (0,0),(4,0),(4,1),(2,4),(0,3) extrudado 3 m em y. Topo íngreme (56°) e topo suave (27°),
    /// ambos voltados para cima; base no terreno.
    fn cunha_acis() -> AcisData {
        use ocs_plugin_api::host::document::entities::acis::SatDocument;
        let mut doc = SatDocument::new_body();
        doc.add_plane_surface([0.0, 0.0, 0.0], [0.0, -1.0, 0.0], [1.0, 0.0, 0.0]);
        doc.add_plane_surface([0.0, 3.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]);
        doc.add_plane_surface([0.0, 0.0, 0.0], [0.0, 0.0, -1.0], [1.0, 0.0, 0.0]);
        doc.add_plane_surface([4.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        doc.add_plane_surface([4.0, 0.0, 1.0], [3.0, 0.0, 2.0], [0.0, 1.0, 0.0]);
        doc.add_plane_surface([0.0, 0.0, 3.0], [-1.0, 0.0, 2.0], [0.0, 1.0, 0.0]);
        doc.add_plane_surface([0.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        AcisData::from_sat(&doc.to_sat_string())
    }

    /// Malha da cunha (sete faces, fechada).
    fn cunha_malha() -> Mesh {
        let pontos = [
            (0.0, 0.0, 0.0),
            (4.0, 0.0, 0.0),
            (4.0, 0.0, 1.0),
            (2.0, 0.0, 4.0),
            (0.0, 0.0, 3.0),
            (0.0, 3.0, 0.0),
            (4.0, 3.0, 0.0),
            (4.0, 3.0, 1.0),
            (2.0, 3.0, 4.0),
            (0.0, 3.0, 3.0),
        ];
        let faces: Vec<Vec<usize>> = vec![
            vec![0, 4, 3, 2, 1],
            vec![5, 6, 7, 8, 9],
            vec![0, 1, 6, 5],
            vec![6, 1, 2, 7],
            vec![2, 3, 8, 7],
            vec![3, 4, 9, 8],
            vec![4, 0, 5, 9],
        ];
        Mesh {
            vertices: pontos
                .iter()
                .map(|&(x, y, z)| Vector3::new(x, y, z))
                .collect(),
            faces: faces
                .into_iter()
                .map(|vertices| MeshFace { vertices })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn cunha_separa_inclinada_ingreme_de_suave() {
        let _trava = trava();
        zerar_pendentes();
        let mut host = FakeHost::default();
        let h = host.add_entity(EntityType::Solid3D(Solid3D {
            acis_data: cunha_acis(),
            ..Default::default()
        }));
        host.set_selection(&[h]).expect("seleção");
        host.malha_suavizada = Some(cunha_malha());
        let linhas = lancar(&mut host, &resposta(h, "B1")).expect("cunha");
        let reg = ler(&host, "B1").expect("lê").expect("registro");
        let a = reg.areas;
        let perto = |x: f64, y: f64| (x - y).abs() < 1e-6;
        assert!(perto(a.inclinada_ingreme, 3.0 * 13f64.sqrt()), "{a:?}");
        assert!(perto(a.inclinada_suave, 3.0 * 5f64.sqrt()), "{a:?}");
        assert!(perto(a.vertical, 36.0), "{a:?}");
        assert!(perto(a.fundo, 12.0), "{a:?}");
        assert!(perto(reg.volume_m3, 36.0), "{}", reg.volume_m3);
        assert!(perto(reg.densidade_kn_m3, 25.0));
        assert!(
            linhas.iter().any(|l| l.contains("inclinadas 10,817")),
            "{linhas:?}"
        );
        zerar_pendentes();
    }

    #[test]
    fn densidade_do_concreto_livre_e_25() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("concreto");
        let reg = ler(&host, "B1").expect("lê").expect("registro");
        assert!((reg.densidade_kn_m3 - 25.0).abs() < 1e-12);
        let elemento = reg.elemento();
        match elemento {
            ElementoBim::SolidoLivre { material, .. } => {
                assert!((material.densidade_kn_m3 - 25.0).abs() < 1e-12);
            }
            _ => panic!("elemento livre esperado"),
        }
    }

    #[test]
    fn orfao_apagado_recusa_uma_vez_e_a_segunda_roda() {
        let _trava = trava();
        zerar_pendentes();
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("concreto");
        host.remove_entity(h);
        let erro = atualizar_mudados(&mut host).err().unwrap_or_default();
        assert!(erro.contains("o concreto `B1` saiu do desenho"), "{erro}");
        assert!(
            erro.contains("Se foi UNION, rode TRS_CONCRETO no sólido novo"),
            "{erro}"
        );
        assert!(
            ler(&host, "B1").expect("lê").is_none(),
            "o registro órfão saiu"
        );
        assert!(atualizar_mudados(&mut host).is_ok());
    }

    #[test]
    fn orfaos_listam_todos_os_concretos_que_sairam() {
        let _trava = trava();
        zerar_pendentes();
        let (mut host, h1) = host_com_caixa();
        lancar(&mut host, &resposta(h1, "B1")).expect("B1");
        let h2 = adicionar_caixa(&mut host);
        lancar(&mut host, &resposta(h2, "B2")).expect("B2");
        host.remove_entity(h1);
        host.remove_entity(h2);
        let erro = atualizar_mudados(&mut host).err().unwrap_or_default();
        assert!(
            erro.contains("os concretos `B1`, `B2` saíram do desenho"),
            "{erro}"
        );
    }

    #[test]
    fn copia_com_o_mesmo_id_nao_e_orfao() {
        let _trava = trava();
        zerar_pendentes();
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("concreto");
        copiar_com_carimbo(&mut host, h);
        host.remove_entity(h);
        host.set_selection(&[]).ok();
        let resultado = atualizar_mudados(&mut host);
        assert!(resultado.is_ok(), "a cópia ainda usa o B1: {resultado:?}");
        assert!(ler(&host, "B1").expect("lê").is_some());
    }

    #[test]
    fn orfao_ilegivel_aparece_pelo_nome_do_xrecord() {
        let _trava = trava();
        zerar_pendentes();
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("concreto");
        let nome = concreto_registro::nome_do_registro("B1");
        host.xrecords.insert(nome.clone(), registro_que_nao_le());
        host.remove_entity(h);
        let erro = atualizar_mudados(&mut host).err().unwrap_or_default();
        assert!(erro.contains(&format!("`{nome}`")), "{erro}");
        assert!(
            !host.xrecords.contains_key(&nome),
            "o registro ilegível também sai"
        );
    }

    #[test]
    fn janela_de_copia_com_original_usa_os_valores_da_original() {
        let _trava = trava();
        zerar_pendentes();
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta_com(h, "B1", "Térreo", "45", false)).expect("B1");
        let copia = copiar_com_carimbo(&mut host, h);
        let (janela, aviso) = preparar_janela(&host, copia).expect("janela da cópia");
        assert_eq!(janela.nome, "C1");
        assert_eq!(janela.fck, "45");
        assert_eq!(janela.pavimento, "Térreo");
        assert!(!janela.fundo);
        assert!(!janela.editar, "cópia não é edição");
        assert!(aviso.is_none());
    }

    #[test]
    fn janela_sem_registro_usa_o_pavimento_e_o_fck_do_carimbo() {
        let _trava = trava();
        zerar_pendentes();
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta_com(h, "B1", "Térreo", "45", true)).expect("B1");
        concreto_registro::apagar(&mut host, "B1").expect("apaga o registro");
        let (janela, aviso) = preparar_janela(&host, h).expect("janela");
        assert_eq!(janela.nome, "B1");
        assert_eq!(janela.pavimento, "Térreo");
        assert_eq!(janela.fck, "45");
        assert!(!janela.editar, "sem registro, sem (editar)");
        assert!(aviso.is_none());
    }

    #[test]
    fn janela_com_registro_de_outro_handle_usa_o_registro() {
        let _trava = trava();
        zerar_pendentes();
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta_com(h, "B1", "Térreo", "45", false)).expect("B1");
        let copia = copiar_com_carimbo(&mut host, h);
        host.remove_entity(h);
        let (janela, _) = preparar_janela(&host, copia).expect("janela");
        assert_eq!(janela.nome, "B1");
        assert_eq!(janela.fck, "45");
        assert!(!janela.fundo, "fundo desmarcado vem do registro");
        assert!(janela.editar);
    }

    #[test]
    fn janela_com_registro_ilegivel_abre_com_aviso_e_o_carimbo() {
        let _trava = trava();
        zerar_pendentes();
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta_com(h, "B1", "Térreo", "45", true)).expect("B1");
        host.xrecords.insert(
            concreto_registro::nome_do_registro("B1"),
            registro_que_nao_le(),
        );
        let (janela, aviso) = preparar_janela(&host, h).expect("janela");
        assert_eq!(janela.fck, "45");
        assert_eq!(janela.pavimento, "Térreo");
        assert!(!janela.editar);
        let aviso = aviso.unwrap_or_default();
        assert!(
            aviso.starts_with("aviso: o registro do concreto `B1` não se lê ("),
            "{aviso}"
        );
        assert!(
            aviso.ends_with("confira os valores e confirme para gravar de novo"),
            "{aviso}"
        );
        guardar_alvo(Instant::now(), h);
        despachar_janela(&mut host);
        assert!(
            host.infos.iter().any(|i| i.contains("não se lê")),
            "{:?}",
            host.infos
        );
        zerar_pendentes();
    }

    #[test]
    fn remover_publico_ignora_o_clique_guardado_de_uma_tentativa_anterior() {
        let _trava = trava();
        zerar_pendentes();
        let (mut host, h1) = host_com_caixa();
        lancar(&mut host, &resposta(h1, "B1")).expect("B1");
        let h2 = adicionar_caixa(&mut host);
        lancar(&mut host, &resposta(h2, "B2")).expect("B2");
        guardar_remover(Instant::now(), h1);
        host.set_selection(&[h2]).expect("seleção");
        despachar_remover(&mut host);
        assert!(
            ler(&host, "B2").expect("lê").is_none(),
            "a seleção atual vale"
        );
        assert!(
            ler(&host, "B1").expect("lê").is_some(),
            "o clique velho não vale"
        );
        zerar_pendentes();
    }

    #[test]
    fn remover_sem_selecao_zera_o_clique_velho_antes_de_pedir_o_sólido() {
        // Sem seleção, o comando pede o clique: o clique guardado de antes não pode valer para o passo seguinte.
        let _trava = trava();
        zerar_pendentes();
        let (mut host, h1) = host_com_caixa();
        lancar(&mut host, &resposta(h1, "B1")).expect("B1");
        guardar_remover(Instant::now(), h1);
        host.set_selection(&[]).expect("seleção vazia");
        despachar_remover(&mut host);
        executar_remover(&mut host);
        assert!(
            host.erros.iter().any(|e| e.contains("é interno")),
            "{:?}",
            host.erros
        );
        assert!(
            ler(&host, "B1").expect("lê").is_some(),
            "o clique velho não pode apagar B1"
        );
        zerar_pendentes();
    }

    #[test]
    fn executar_remover_sem_clique_e_interno() {
        let _trava = trava();
        zerar_pendentes();
        let (mut host, _h) = host_com_caixa();
        executar_remover(&mut host);
        assert!(
            host.erros.iter().any(|e| e.contains("é interno")),
            "{:?}",
            host.erros
        );
    }

    #[test]
    fn releitura_preserva_fck_pavimento_e_fundo() {
        let _trava = trava();
        zerar_pendentes();
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta_com(h, "B1", "Laje 2", "45", false)).expect("B1");
        mover_caixa(&mut host, h, 10.0);
        atualizar_mudados(&mut host).expect("releitura");
        let reg = ler(&host, "B1").expect("lê").expect("registro");
        assert!((reg.fck_mpa - 45.0).abs() < 1e-12, "fck {}", reg.fck_mpa);
        assert_eq!(reg.pavimento, "Laje 2");
        assert!(!reg.fundo_no_terreno);
        assert_eq!(reg.nome_material, "Concreto C45");
        // Fundo desmarcado conta na fôrma: 28 (laterais) + 12 (fundo) = 40, no registro e no elemento.
        assert!(
            (reg.areas.forma_m2() - 40.0).abs() < 1e-9,
            "{}",
            reg.areas.forma_m2()
        );
        let forma = reg
            .elemento()
            .quantitativo()
            .expect("quantitativo")
            .area_forma_m2;
        assert!((forma - 40.0).abs() < 1e-9, "{forma}");
    }

    #[test]
    fn mudanca_so_de_lugar_avisa_com_volume_e_forma_iguais() {
        let _trava = trava();
        zerar_pendentes();
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("B1");
        mover_caixa(&mut host, h, 10.0);
        atualizar_mudados(&mut host).expect("releitura");
        assert!(
            host.infos
                .iter()
                .any(|i| i == "TRSul: concreto `B1` mudou de lugar; volume e fôrma iguais"),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn releitura_erro_nomeia_cada_peca_e_grava_a_que_deu_certo() {
        let _trava = trava();
        zerar_pendentes();
        let (mut host, h1) = host_com_caixa();
        lancar(&mut host, &resposta(h1, "B1")).expect("B1");
        let h2 = adicionar_caixa(&mut host);
        lancar(&mut host, &resposta(h2, "B2")).expect("B2");
        host.xrecords.insert(
            concreto_registro::nome_do_registro("B1"),
            registro_que_nao_le(),
        );
        mover_caixa(&mut host, h2, 10.0);
        let erro = atualizar_mudados(&mut host).err().unwrap_or_default();
        assert!(erro.contains("concreto `B1`:"), "{erro}");
        assert!(!erro.contains("concreto `B2`"), "{erro}");
        let reg2 = ler(&host, "B2").expect("lê").expect("registro");
        assert_eq!(
            reg2.assinatura,
            assinatura_do_handle(&host, h2).expect("assinatura"),
            "a peça que deu certo ficou gravada"
        );
    }

    #[test]
    fn grupo_de_desfazer_fecha_com_erro_na_releitura() {
        let _trava = trava();
        zerar_pendentes();
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("B1");
        mover_caixa(&mut host, h, 10.0);
        host.falha_carimbo = true;
        assert!(atualizar_mudados(&mut host).is_err());
        let (begins, ends) = eventos_de_grupo(&host);
        assert_eq!(begins, ends, "todo begin tem end, também com erro");
    }

    #[test]
    fn gravacao_recusada_pelo_carimbo_volta_o_registro_de_antes() {
        let _trava = trava();
        zerar_pendentes();
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta_com(h, "B1", "Térreo", "30", true)).expect("B1");
        host.falha_carimbo = true;
        let erro = lancar(&mut host, &resposta_com(h, "B1", "Térreo", "45", true))
            .err()
            .unwrap_or_default();
        assert!(erro.contains("recusou gravar o carimbo"), "{erro}");
        let reg = ler(&host, "B1").expect("lê").expect("registro");
        assert!(
            (reg.fck_mpa - 30.0).abs() < 1e-12,
            "o registro de antes volta"
        );
        let (begins, ends) = eventos_de_grupo(&host);
        assert_eq!(begins, ends);
    }

    #[test]
    fn elementos_livres_recusa_registro_de_outro_handle() {
        let _trava = trava();
        zerar_pendentes();
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("B1");
        let copia = copiar_com_carimbo(&mut host, h);
        host.remove_entity(h);
        let erro = concreto_registro::elementos_livres(&host)
            .err()
            .unwrap_or_default();
        assert!(
            erro.contains("o concreto `B1` não tem registro no desenho"),
            "{erro}"
        );
        let _ = copia;
    }

    #[test]
    fn nome_de_peca_do_projeto_apagada_diz_isso() {
        let _trava = trava();
        zerar_pendentes();
        let mut host = FakeHost::default();
        let h1 = bim::criar_elemento(&mut host, pilar_de_teste("P1")).expect("pilar");
        let erro = validar_nome(&host, "P1", Handle::NULL)
            .err()
            .unwrap_or_default();
        assert!(
            erro.contains("já é de uma peça BIM (Pilar Retangular)"),
            "{erro}"
        );
        host.remove_entity(h1);
        let erro = validar_nome(&host, "P1", Handle::NULL)
            .err()
            .unwrap_or_default();
        assert!(
            erro.contains("não está mais no desenho (resto de peça apagada); escolha outro nome"),
            "{erro}"
        );
    }

    #[test]
    fn oito_comandos_releem_o_concreto_mudado_antes_de_rodar() {
        let _trava = trava();
        // Um dos comandos é TRS_ARMAR: a janela dele usa o estado global do armar, que tem a sua trava.
        let _armar = crate::armar::testes::trava();
        zerar_pendentes();
        for comando in COMANDOS_QUE_LEEM_CONCRETO {
            let (mut host, h) = host_com_caixa();
            lancar(&mut host, &resposta(h, "B1")).expect("B1");
            mover_caixa(&mut host, h, 10.0);
            crate::comandos::despachar(&mut host, comando);
            assert!(
                host.infos.iter().any(|i| i.contains("mudou de lugar")),
                "{comando}: {:?}",
                host.infos
            );
        }
    }

    #[test]
    fn oito_comandos_nao_rodam_com_registro_que_nao_le() {
        let _trava = trava();
        // Um dos comandos é TRS_ARMAR: a janela dele usa o estado global do armar, que tem a sua trava.
        let _armar = crate::armar::testes::trava();
        zerar_pendentes();
        for comando in COMANDOS_QUE_LEEM_CONCRETO {
            let (mut host, h) = host_com_caixa();
            lancar(&mut host, &resposta(h, "B1")).expect("B1");
            host.xrecords.insert(
                concreto_registro::nome_do_registro("B1"),
                registro_que_nao_le(),
            );
            crate::comandos::despachar(&mut host, comando);
            assert_eq!(host.erros.len(), 1, "{comando}: {:?}", host.erros);
            assert!(
                host.erros[0].starts_with(&format!("{comando}: "))
                    && host.erros[0].contains("não se lê"),
                "{comando}: {:?}",
                host.erros
            );
            assert!(host.infos.is_empty(), "{comando}: o comando não rodou");
        }
    }

    #[test]
    fn lista_de_comandos_que_leem_o_concreto_tem_os_dez() {
        assert_eq!(COMANDOS_QUE_LEEM_CONCRETO.len(), 10);
        for esperado in [
            bim::COMANDO_QUANTITATIVOS,
            bim::COMANDO_EXPORTAR_IFC,
            crate::bim_prancha::COMANDO_BIM_PRANCHA,
            crate::armar::COMANDO,
            crate::armadura_corte_comando::COMANDO,
            crate::armadura_corte_comando::COMANDO_REFAZER,
            crate::prancha_comando::COMANDO,
            crate::prancha_comando::COMANDO_REFAZER,
            crate::forma_prancha_comando::COMANDO,
            crate::forma_prancha_comando::COMANDO_REFAZER,
        ] {
            assert!(
                COMANDOS_QUE_LEEM_CONCRETO.contains(&esperado),
                "falta {esperado}"
            );
        }
    }

    #[test]
    fn ilegivel_nao_passa_pelo_aviso_de_mudanca() {
        // A releitura não depende da ordem de `handles_livres`: sólido sem registro é erro com o nome.
        let _trava = trava();
        zerar_pendentes();
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("B1");
        concreto_registro::apagar(&mut host, "B1").expect("apaga");
        let erro = atualizar_mudados(&mut host).err().unwrap_or_default();
        assert!(erro.contains("concreto `B1`: não tem registro"), "{erro}");
    }

    #[test]
    fn quantitativo_repete_o_aviso_de_unidade_com_peca_livre() {
        let _trava = trava();
        zerar_pendentes();
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("B1");
        host.insunits = Some(4.0);
        let _ = bim::rodar_quantitativos(&mut host);
        assert!(
            host.infos
                .iter()
                .any(|i| i.contains("aviso: o desenho está em milímetros")),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn handles_livres_ignora_o_que_nao_e_solido() {
        let mut host = FakeHost::default();
        let malha = host.add_entity(EntityType::Mesh(Mesh::default()));
        let mut carimbo = ExtendedDataRecord::new(APP_XDATA_BIM);
        carimbo.add_value(XDataValue::String("B9".to_owned()));
        carimbo.add_value(XDataValue::String(
            TipoElementoBim::SolidoLivre.rotulo().to_owned(),
        ));
        host.write_record(malha, carimbo);
        assert!(concreto_registro::handles_livres(&host).is_empty());
    }

    #[test]
    fn peca_dentro_de_bloco_nao_e_relida() {
        let _trava = trava();
        zerar_pendentes();
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("B1");
        let assinatura_antes = ler(&host, "B1").expect("lê").expect("registro").assinatura;
        let mut bloco = ocs_plugin_api::host::document::tables::BlockRecord::new("BLOCO_RELIDA");
        bloco.handle = host.doc.allocate_handle();
        let dono = bloco.handle;
        host.doc.block_records.add(bloco).expect("bloco");
        if let Some(EntityType::Solid3D(s)) = host.doc.get_entity_mut(h) {
            s.common.owner_handle = dono;
        }
        mover_caixa(&mut host, h, 10.0);
        assert!(atualizar_mudados(&mut host).is_ok());
        assert!(host.infos.is_empty(), "{:?}", host.infos);
        let depois = ler(&host, "B1").expect("lê").expect("registro");
        assert_eq!(
            depois.assinatura, assinatura_antes,
            "a peça de bloco fica como está"
        );
    }

    #[test]
    fn proximo_nome_pula_os_nomes_dos_orfaos() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "C1")).expect("C1");
        host.remove_entity(h);
        assert_eq!(proximo_nome(&host), "C2");
    }

    #[test]
    fn nome_de_orfao_grava_por_cima_e_avisa_com_o_volume() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "C1")).expect("C1");
        host.remove_entity(h);
        let novo = adicionar_caixa(&mut host);
        let linhas = lancar(&mut host, &resposta(novo, "C1")).expect("grava por cima do órfão");
        assert!(
            linhas.iter().any(|l| l
                == "aviso: `C1` era de um concreto que saiu do desenho (24,000 m³); o registro antigo foi trocado"),
            "{linhas:?}"
        );
        assert_eq!(
            ler(&host, "C1").expect("lê").expect("registro").handle,
            novo
        );
    }

    #[test]
    fn orfao_com_registro_ilegivel_avisa_sem_volume() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "C1")).expect("C1");
        host.remove_entity(h);
        host.xrecords.insert(
            concreto_registro::nome_do_registro("C1"),
            registro_que_nao_le(),
        );
        let novo = adicionar_caixa(&mut host);
        let linhas = lancar(&mut host, &resposta(novo, "C1")).expect("grava por cima");
        assert!(
            linhas.iter().any(|l| l
                == "aviso: `C1` era de um concreto que saiu do desenho; o registro antigo foi trocado"),
            "{linhas:?}"
        );
    }

    #[test]
    fn recusa_de_orfao_fecha_o_grupo_de_desfazer() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("B1");
        host.remove_entity(h);
        assert!(atualizar_mudados(&mut host).is_err());
        let (begins, ends) = eventos_de_grupo(&host);
        assert_eq!(begins, ends, "todo begin tem end: {:?}", host.eventos);
    }

    #[test]
    fn copia_depois_de_erase_do_original_avisa_uma_vez() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("B1");
        let copia = copiar_com_carimbo(&mut host, h);
        host.remove_entity(h);
        // Apagado o original, a seleção da base já não o tem.
        host.set_selection(&[]).ok();
        atualizar_mudados(&mut host).expect("releitura da cópia");
        let esperado = "TRSul: este sólido passou a valer como `B1`; aviso: o sólido original de `B1` saiu do desenho. Se ele foi refeito por UNION, rode TRS_CONCRETO no sólido novo";
        assert_eq!(
            host.infos.iter().filter(|i| i.as_str() == esperado).count(),
            1,
            "{:?}",
            host.infos
        );
        assert_eq!(
            ler(&host, "B1").expect("lê").expect("registro").handle,
            copia
        );
        host.infos.clear();
        atualizar_mudados(&mut host).expect("segunda vez");
        assert!(
            host.infos.iter().all(|i| !i.contains("saiu do desenho")),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn original_saiu_e_volume_mudou_avisa_as_duas_linhas() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("B1");
        let copia = copiar_com_carimbo(&mut host, h);
        host.remove_entity(h);
        host.set_selection(&[]).ok();
        if let Some(EntityType::Solid3D(s)) = host.doc.get_entity_mut(copia) {
            s.acis_data = caixa_acis(8.0, 6.0, 4.0);
        }
        host.malha_suavizada = Some(caixa_malha(8.0, 6.0, 4.0));
        atualizar_mudados(&mut host).expect("releitura");
        assert!(
            host.infos.iter().any(|i| i.contains("saiu do desenho")),
            "{:?}",
            host.infos
        );
        assert!(
            host.infos.iter().any(|i| i
                == "TRSul: concreto `B1` mudou: volume 24,000 → 192,000 m³, fôrma 28,000 → 112,000 m²"),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn peca_na_aba_de_papel_da_erro_com_o_nome() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("B1");
        let dono = host
            .doc
            .block_records
            .iter()
            .find(|br| br.is_paper_space())
            .map(|br| br.handle)
            .expect("espaço de papel");
        if let Some(EntityType::Solid3D(s)) = host.doc.get_entity_mut(h) {
            s.common.owner_handle = dono;
        }
        let erro = atualizar_mudados(&mut host).err().unwrap_or_default();
        assert_eq!(
            erro,
            "o concreto `B1` está na aba de papel; volte o sólido para o Model ou rode TRS_CONCRETOREMOVER"
        );
        assert!(antes_do_comando(&mut host, bim::COMANDO_QUANTITATIVOS));
        assert!(
            host.erros
                .iter()
                .any(|e| *e == format!("{}: {erro}", bim::COMANDO_QUANTITATIVOS)),
            "{:?}",
            host.erros
        );
    }

    #[test]
    fn carimbo_recusado_na_releitura_volta_o_registro_de_antes() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("B1");
        let antes = ler(&host, "B1").expect("lê").expect("registro");
        mover_caixa(&mut host, h, 10.0);
        host.falha_carimbo = true;
        let erro = atualizar_mudados(&mut host).err().unwrap_or_default();
        assert!(erro.contains("recusou gravar o carimbo"), "{erro}");
        let depois = ler(&host, "B1").expect("lê").expect("registro");
        assert_eq!(
            depois.assinatura, antes.assinatura,
            "o registro de antes volta"
        );
        host.falha_carimbo = false;
        atualizar_mudados(&mut host).expect("relê na vez seguinte");
        assert!(
            host.infos
                .iter()
                .any(|i| i == "TRSul: concreto `B1` mudou de lugar; volume e fôrma iguais"),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn releitura_recusada_diz_a_saida_pelo_remover() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("B1");
        mover_caixa(&mut host, h, 10.0);
        let mut aberta = caixa_malha_deslocada(10.0);
        aberta.faces.truncate(11);
        host.malha_suavizada = Some(aberta);
        let erro = atualizar_mudados(&mut host).err().unwrap_or_default();
        assert!(
            erro.starts_with("concreto `B1`: o CAD não fechou a malha"),
            "{erro}"
        );
        assert!(
            erro.ends_with("gire-o um pouco e tente de novo, ou tire-a com TRS_CONCRETOREMOVER"),
            "{erro}"
        );
    }

    #[test]
    fn aviso_da_peca_que_deu_certo_sai_mesmo_com_erro_em_outra() {
        let (mut host, h1) = host_com_caixa();
        lancar(&mut host, &resposta(h1, "B1")).expect("B1");
        let h2 = adicionar_caixa(&mut host);
        lancar(&mut host, &resposta(h2, "B2")).expect("B2");
        host.xrecords.insert(
            concreto_registro::nome_do_registro("B1"),
            registro_que_nao_le(),
        );
        mover_caixa(&mut host, h2, 10.0);
        let erro = atualizar_mudados(&mut host).err().unwrap_or_default();
        assert!(erro.contains("concreto `B1`:"), "{erro}");
        assert!(
            host.infos
                .iter()
                .any(|i| i == "TRSul: concreto `B2` mudou de lugar; volume e fôrma iguais"),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn clique_no_remover_passa_ao_passo_que_tira_o_concreto() {
        let _trava = trava();
        zerar_pendentes();
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("B1");
        let mut clique = PegarSolidoRemover;
        let passo = clique.on_object_pick(h, [0.0; 3]);
        assert!(
            matches!(&passo, CommandStep::Dispatch(c) if c == COMANDO_REMOVER_EXECUTAR),
            "o clique manda ao passo que remove"
        );
        executar_remover(&mut host);
        assert!(ler(&host, "B1").expect("lê").is_none());
        assert!(
            host.infos
                .iter()
                .any(|i| i.contains("deixou de ser concreto")),
            "{:?}",
            host.infos
        );
        zerar_pendentes();
    }

    #[test]
    fn exportar_ifc_com_peca_livre_repete_o_aviso_de_unidade() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("B1");
        host.insunits = Some(4.0);
        let caminho =
            std::env::temp_dir().join(format!("trs-concreto-r3-{}.ifc", std::process::id()));
        let _ = bim::exportar_ifc_para_arquivo(
            &mut host,
            &caminho,
            civil_bim::VersaoIfc::Ifc4,
            "",
            false,
        );
        let _ = std::fs::remove_file(&caminho);
        assert!(
            host.infos
                .iter()
                .any(|i| i.contains("aviso: o desenho está em milímetros")),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn mesma_caixa_olha_os_dois_cantos() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("B1");
        let antigo = ler(&host, "B1").expect("lê").expect("registro");
        let mut so_maximo = antigo.clone();
        for v in so_maximo.malha.vertices.iter_mut() {
            if v[0] > 3.5 {
                v[0] += 1.0;
            }
        }
        assert!(!mesma_caixa(&antigo, &so_maximo), "o canto máximo mudou");
        let mut so_minimo = antigo.clone();
        for v in so_minimo.malha.vertices.iter_mut() {
            if v[0] < 0.5 {
                v[0] -= 1.0;
            }
        }
        assert!(!mesma_caixa(&antigo, &so_minimo), "o canto mínimo mudou");
    }

    #[test]
    fn sem_registro_a_janela_abre_com_fundo_marcado() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta_com(h, "B1", "Térreo", "30", false)).expect("B1");
        apagar_registro_de_teste(&mut host, "B1");
        let (janela, _) = preparar_janela(&host, h).expect("janela");
        assert!(
            janela.fundo,
            "sem registro, o fundo vem marcado (o carimbo não guarda o fundo)"
        );
    }

    const AVISO_SAIDA_B1: &str = "aviso: o sólido original de `B1` saiu do desenho. Se ele foi refeito por UNION, rode TRS_CONCRETO no sólido novo";

    #[test]
    fn saida_do_original_no_lancar_com_outro_nome_avisa_o_nome_antigo() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("B1");
        let copia = copiar_com_carimbo(&mut host, h);
        host.remove_entity(h);
        host.set_selection(&[]).ok();
        let linhas = lancar(&mut host, &resposta(copia, "B2"))
            .expect("TRS_CONCRETO na cópia com outro nome");
        assert_eq!(
            linhas
                .iter()
                .filter(|l| l.as_str() == AVISO_SAIDA_B1)
                .count(),
            1,
            "{linhas:?}"
        );
        assert!(
            ler(&host, "B1").expect("lê").is_none(),
            "o registro de B1 sai"
        );
        assert_eq!(
            ler(&host, "B2").expect("lê").expect("registro").handle,
            copia
        );
    }

    #[test]
    fn saida_do_original_no_lancar_com_mesmo_nome_avisa_e_passa_o_registro() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("B1");
        let copia = copiar_com_carimbo(&mut host, h);
        host.remove_entity(h);
        host.set_selection(&[]).ok();
        let linhas = lancar(&mut host, &resposta(copia, "B1"))
            .expect("TRS_CONCRETO na cópia com o mesmo nome");
        assert_eq!(
            linhas
                .iter()
                .filter(|l| l.as_str() == AVISO_SAIDA_B1)
                .count(),
            1,
            "{linhas:?}"
        );
        assert_eq!(
            ler(&host, "B1").expect("lê").expect("registro").handle,
            copia
        );
    }

    #[test]
    fn saida_do_original_no_remover_avisa_depois_da_linha_principal() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("B1");
        let copia = copiar_com_carimbo(&mut host, h);
        host.remove_entity(h);
        host.set_selection(&[]).ok();
        let linhas = remover(&mut host, copia).expect("TRS_CONCRETOREMOVER na cópia");
        assert_eq!(
            linhas,
            vec![
                "TRSul: `B1` deixou de ser concreto; o sólido continua no desenho".to_owned(),
                AVISO_SAIDA_B1.to_owned(),
            ]
        );
        assert!(
            ler(&host, "B1").expect("lê").is_none(),
            "o registro de B1 sai"
        );
    }

    #[test]
    fn saida_do_original_nao_avisa_com_o_original_vivo() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("B1");
        let copia = copiar_com_carimbo(&mut host, h);
        assert!(aviso_de_saida_do_original(&host, "B1", copia).is_none());
        let antigo = ler(&host, "B1").expect("lê").expect("registro");
        let linhas = regravar(&mut host, copia, &antigo).expect("releitura da cópia");
        assert!(
            linhas.iter().all(|l| !l.contains("saiu do desenho")),
            "{linhas:?}"
        );
    }

    #[test]
    fn copia_movida_com_original_saiu_so_avisa_o_original() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("B1");
        let copia = copiar_com_carimbo(&mut host, h);
        host.remove_entity(h);
        host.set_selection(&[]).ok();
        mover_caixa(&mut host, copia, 5.0);
        host.infos.clear();
        atualizar_mudados(&mut host).expect("releitura da cópia movida");
        assert_eq!(
            host.infos,
            vec![format!(
                "TRSul: este sólido passou a valer como `B1`; {AVISO_SAIDA_B1}"
            )]
        );
    }

    #[test]
    fn edicao_comum_nao_traz_aviso_de_orfao() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "C1")).expect("C1");
        let linhas = lancar(&mut host, &resposta(h, "C1")).expect("editar C1 no lugar");
        assert_eq!(linhas.len(), 1, "{linhas:?}");
        assert!(linhas[0].starts_with("TRSul: concreto `C1`:"), "{linhas:?}");
    }

    #[test]
    fn proximo_nome_pula_todos_os_orfaos() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "C1")).expect("C1");
        let h2 = adicionar_caixa(&mut host);
        lancar(&mut host, &resposta(h2, "C2")).expect("C2");
        host.remove_entity(h);
        host.remove_entity(h2);
        host.set_selection(&[]).ok();
        assert_eq!(proximo_nome(&host), "C3");
    }

    #[test]
    fn proximo_nome_pula_orfao_ilegivel_pelo_nome_do_registro() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "C1")).expect("C1");
        host.xrecords.insert(
            concreto_registro::nome_do_registro("C1"),
            registro_que_nao_le(),
        );
        host.remove_entity(h);
        host.set_selection(&[]).ok();
        assert_eq!(proximo_nome(&host), "C2");
    }

    #[test]
    fn peca_no_papel_com_erro_nao_e_regravada() {
        let (mut host, h) = host_com_caixa();
        lancar(&mut host, &resposta(h, "B1")).expect("B1");
        let assinatura_antes = ler(&host, "B1").expect("lê").expect("registro").assinatura;
        let dono = host
            .doc
            .block_records
            .iter()
            .find(|br| br.is_paper_space())
            .map(|br| br.handle)
            .expect("espaço de papel");
        if let Some(EntityType::Solid3D(s)) = host.doc.get_entity_mut(h) {
            s.common.owner_handle = dono;
        }
        mover_caixa(&mut host, h, 5.0);
        host.infos.clear();
        let erro = atualizar_mudados(&mut host).err().unwrap_or_default();
        assert!(erro.contains("aba de papel"), "{erro}");
        assert!(host.infos.is_empty(), "{:?}", host.infos);
        assert!(
            ler(&host, "B1").expect("lê").expect("registro").assinatura == assinatura_antes,
            "a peça no papel não é regravada"
        );
    }
}

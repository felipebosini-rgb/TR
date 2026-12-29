//! `TRS_ARMAR` e `TRS_ARMARAPAGAR` (Partes 6C1 e 6C2): armação padrão de pilar, viga, laje, sapata e muro do TRSul.
//! Clique na peça → janela do tipo → desenho (barras e conjuntos) e a linha `A|…` num só grupo de desfazer. O apagar
//! tira a armação de uma peça
//! (ou de uma barra dela), e o sólido da peça nunca é apagado. A conta é de `armar_peca` (biblioteca `aco_lista::peca`);
//! o XRecord é de `armar_dwg`.

use std::collections::BTreeSet;
use std::sync::Mutex;
use std::time::Instant;

use aco_lista::conjunto::{NovoConjunto, RegistroConjuntos};
use civil_bim::ElementoBim;
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow};
use ocs_plugin_api::host::{CommandStep, Handle, HostApi, InteractiveCommand};

use crate::armadura_3d::criar_em_lotes;
use crate::armar_avisos::{self, Apoio};
use crate::armar_dwg::{self, DadosPeca, OrigemPeca, TipoArmacao};
use crate::armar_peca::{
    self, CAMPOS_DO_PILAR_NO_ARRANQUE, Campo, Controle, Opcoes, PONTAS_TEXTO, Sobre,
};
use crate::armar_revit;
use crate::armar_varias::{self, Seguimento};
use crate::barra::{self, campo_texto, cota_texto, escolha};
use crate::bim;
use crate::concreto_3d::NAO_CONFERE;
use crate::conjunto_dwg;
use crate::conjunto_janela::{self, CampoJanela};
use crate::malha::{self, HINT_UNDO};
use crate::malha_plano;
use crate::projeto::vencido;
use crate::traspasse_plano;

/// Comando de armação de peça.
pub(crate) const COMANDO: &str = "TRS_ARMAR";
/// Passo interno: a janela do tipo, com a peça clicada.
pub(crate) const COMANDO_JANELA: &str = "TRS_ARMAR_JANELA";
/// Passo interno: calcula e grava a armação com a resposta guardada.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_ARMAR_EXECUTAR";
/// Comando de apagar a armação de peça.
pub(crate) const COMANDO_APAGAR: &str = "TRS_ARMARAPAGAR";
/// Passo interno: apaga as armações da seleção guardada.
pub(crate) const COMANDO_APAGAR_EXECUTAR: &str = "TRS_ARMARAPAGAR_EXECUTAR";
/// Rótulo do grupo de desfazer da armação.
const ROTULO_DESFAZER: &str = "TRSul: armar peça";
/// Rótulo do grupo de desfazer do apagar.
const ROTULO_APAGAR: &str = "TRSul: apagar armação";
/// Prompt do clique na peça.
const PROMPT_PECA: &str = "TRS_ARMAR: clique na peça de concreto (pilar, viga, laje, sapata ou muro do TRSul, ou aresta do concreto do Revit desenhado por TRS_CONCRETO3D) ou numa barra da armação dela, ou tecle Enter para selecionar várias do mesmo tipo";
/// Aviso de pedido vencido (o mesmo texto do `TRS_MALHA`, com este comando).
pub(crate) const TEXTO_VENCIDO: &str = "o pedido de TRS_ARMAR venceu; rode TRS_ARMAR de novo";
/// Texto de ajuda no rodapé da janela, próprio de cada tipo. O pilar não tem barra em U, e a espera dele é medida do topo.
pub(crate) fn ajuda_de(tipo: TipoArmacao) -> &'static str {
    match tipo {
        TipoArmacao::Pilar => {
            "Pilar: barras nas duas faces perpendiculares à profundidade; as intermediárias vão nas outras duas, se pedidas. A espera é medida do topo. Peça com menos de 50 cm livres é recusada."
        }
        TipoArmacao::Viga => {
            "Viga: fileiras inferior e superior (retas ou em U), pele e estribos. Peça com menos de 50 cm livres é recusada."
        }
        TipoArmacao::Laje => {
            "Laje: a direção 1 corre ao longo de X com ângulo 0 (o ângulo a gira no plano). Malha na face de baixo e na de cima; o traspasse vazio é calculado pela bitola e pelo fck, e 0 não emenda; as pontas nas bordas podem ser dobradas a 90° para dentro."
        }
        TipoArmacao::Sapata => {
            "Sapata: malha inferior nas duas direções, sem traspasse. Arranque: o pilar sobre a sapata, com as barras da armação dele se ela existe; a espera é medida do topo da sapata. Pilar na borda da sapata não tem arranque padrão."
        }
        TipoArmacao::Muro => {
            "Muro: faces esquerda (olhando do início para o fim) e direita, com verticais (pé dentro da sapata) e horizontais; malha superior e inferior da sapata, com transversais na direção 1. O traspasse vazio é calculado pela bitola e pelo fck, e 0 não emenda."
        }
        TipoArmacao::Parede => "",
    }
}

/// Entre o clique e a janela: a peça clicada, com a hora do clique.
static PENDENTE: Mutex<Option<(Instant, Handle)>> = Mutex::new(None);
/// Resposta da janela, entre a janela e o desenho: id da peça (BIM) e os campos.
static RESPOSTA: Mutex<Option<(Instant, Resposta)>> = Mutex::new(None);
/// Handles selecionados para apagar, entre a seleção e o desenho.
static APAGAR: Mutex<Option<(Instant, Vec<Handle>)>> = Mutex::new(None);

/// O que a janela devolveu: o id da peça BIM e os campos da janela.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Resposta {
    /// Id da peça BIM.
    pub id: String,
    /// Campos da janela (chave e valor), como vão para o XRecord.
    pub campos: Vec<(String, CampoJanela)>,
}

/// Guarda o clique com a hora de agora.
pub(crate) fn guardar_alvo(instante: Instant, handle: Handle) {
    if let Ok(mut guarda) = PENDENTE.lock() {
        *guarda = Some((instante, handle));
    }
}

/// Guarda a resposta da janela com a hora de agora.
fn guardar_resposta(instante: Instant, resposta: Resposta) {
    if let Ok(mut guarda) = RESPOSTA.lock() {
        *guarda = Some((instante, resposta));
    }
}

/// Clique na peça: guarda o handle e segue para a janela. Clique no vazio pede de novo.
struct PegarPeca;

impl InteractiveCommand for PegarPeca {
    fn prompt(&self) -> String {
        PROMPT_PECA.into()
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
        CommandStep::Dispatch(armar_varias::COMANDO_SELECIONAR.into())
    }
}

/// Abre `TRS_ARMAR`. Com seleção, vai para as peças da seleção (`armar_varias`); a seleção sem peça de concreto
/// segue para o clique. Sem seleção, pede a peça.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    let selecao = host.selection();
    if selecao.is_empty()
        || armar_varias::abrir(host, &selecao, armar_varias::Vinda::PreSelecao)
            == Seguimento::Clique
    {
        host.start_interactive(Box::new(PegarPeca));
    }
}

/// Elementos do projeto ativo (só os que estão no desenho). Erro do projeto sai com o prefixo do comando.
pub(crate) fn elementos_do_projeto(host: &dyn HostApi) -> Result<Vec<ElementoBim>, String> {
    bim::carregar_projeto_ativo(host)
        .map(|projeto| projeto.elementos)
        .map_err(|m| format!("{COMANDO}: {m}"))
}

/// Elemento BIM com esse id entre os elementos dados.
fn elemento_com_id(elementos: &[ElementoBim], id: &str) -> Result<ElementoBim, String> {
    elementos
        .iter()
        .find(|e| e.id() == id)
        .cloned()
        .ok_or_else(|| format!("{COMANDO}: a peça {id} não está no projeto BIM"))
}

/// Id da peça BIM do clique. O clique numa BARRA de uma armação vale como clique na peça dela (a armação se acha pelo
/// id do conjunto, como o apagar faz). Armação de peça do IFC não é rearmada aqui. Outro objeto é recusado.
fn peca_do_clique(host: &dyn HostApi, handle: Handle) -> Result<String, String> {
    if let Some(id) = bim::id_do_carimbo_bim(host, handle) {
        return Ok(id);
    }
    let conjunto = host
        .document()
        .get_entity(handle)
        .and_then(conjunto_dwg::id_do_carimbo);
    if let Some(cid) = conjunto {
        let lido = armar_dwg::ler(host).map_err(|m| format!("{COMANDO}: {m}"))?;
        let registro = conjunto_dwg::ler_registro(host).map_err(|m| format!("{COMANDO}: {m}"))?;
        let achada = lido
            .legiveis
            .iter()
            .find(|p| p.contem(cid) && registro.conjuntos.iter().any(|c| c.id == cid));
        if let Some(peca) = achada {
            return match &peca.origem {
                OrigemPeca::Bim(id) => Ok(id.clone()),
                OrigemPeca::Ifc(_) => Err(format!(
                    "{COMANDO}: o objeto clicado não é uma peça BIM do TRSul"
                )),
            };
        }
    }
    let mut motivo = format!("{COMANDO}: o objeto clicado não é uma peça BIM do TRSul");
    let tem_concreto =
        crate::armadura_concreto::ler_concreto_dwg(host).is_ok_and(|pecas| !pecas.is_empty());
    if tem_concreto {
        motivo.push_str("; para peça do Revit, rode TRS_CONCRETO3D e clique numa aresta dela");
    }
    Err(motivo)
}

/// Recusa de uma peça cuja armação guardada não se lê (linha ilegível dela, com conjuntos ainda no registro): nada muda.
pub(crate) fn recusa_ilegivel(id: &str) -> String {
    format!("{COMANDO}: {}", texto_ilegivel(id))
}

/// A mesma recusa sem o prefixo do comando (para quem chama põe o seu).
pub(crate) fn texto_ilegivel(id: &str) -> String {
    format!(
        "a armação guardada da peça {id} não se lê; apague as barras dela com TRS_CONJUNTOAPAGAR e arme de novo"
    )
}

/// Janela da peça clicada, com os padrões dela. Peça já armada: os campos da própria armação. Peça não armada: os da
/// armação do mesmo tipo com o maior `ultimo` no desenho, senão a tabela; a sapata tem o arranque do pilar sobre ela
/// (ver [`padroes_da_sapata`]). Os avisos da sapata saem junto com a janela.
fn preparar_janela(host: &dyn HostApi, handle: Handle) -> Result<JanelaArmar, String> {
    let id = peca_do_clique(host, handle)?;
    let projeto = elementos_do_projeto(host)?;
    let elemento = elemento_com_id(&projeto, &id)?;
    armar_dwg::validar_id_peca(&id)?;
    let tipo = armar_peca::tipo_da_peca(&elemento)?;
    let lido = armar_dwg::ler(host).map_err(|m| format!("{COMANDO}: {m}"))?;
    let registro = conjunto_dwg::ler_registro(host).map_err(|m| format!("{COMANDO}: {m}"))?;
    let origem = OrigemPeca::Bim(id.clone());
    if armar_dwg::ilegivel_da_origem(&lido, &registro, &origem) {
        return Err(recusa_ilegivel(&id));
    }
    // A armação guardada só vale de padrão (e só faz «rearmar» no título) se é do tipo atual da peça: id igual com
    // outro tipo abre como peça nova. Ao gravar, a armação antiga dessa origem sai de qualquer modo (ver `gravar`).
    let (mut padroes, rearmar, avisos) =
        match armar_dwg::armacao_da_origem(&lido, &registro, &origem).filter(|a| a.tipo == tipo) {
            Some(armada) => (
                armar_revit::sem_chaves_do_revit(&armada.campos),
                true,
                Vec::new(),
            ),
            None => {
                let lembrada = armar_dwg::ultima_do_tipo(&lido, &registro, tipo)
                    .map(|ultima| armar_revit::padroes_para_outra_peca(ultima, false));
                if tipo == TipoArmacao::Sapata {
                    let (padroes, avisos) =
                        padroes_da_sapata(&lido, &registro, &projeto, &elemento, lembrada);
                    (padroes, false, avisos)
                } else {
                    let mut padroes = match lembrada {
                        Some(campos) => campos,
                        None => armar_peca::padroes_da_tabela(&armar_peca::campos_do(tipo)),
                    };
                    // Pilar novo sobre sapata: o cobrimento é o de junto da fundação (ver `cobrimento_sobre_sapata`).
                    if tipo == TipoArmacao::Pilar {
                        let lembrado = valor_de(&padroes, "cobrimento").cloned();
                        if let Some(cobrimento) = cobrimento_sobre_sapata(
                            &lido,
                            &registro,
                            &projeto,
                            &elemento,
                            lembrado.as_ref(),
                        ) {
                            define(&mut padroes, "cobrimento", cobrimento);
                        }
                    }
                    (padroes, false, Vec::new())
                }
            }
        };
    // O fck da janela é o da peça (sempre, também ao rearmar); o que o usuário digitou dele não é lembrado.
    if armar_peca::tem_traspasse(tipo) {
        define(
            &mut padroes,
            traspasse_plano::ID_FCK,
            traspasse_plano::fck_na_janela(elemento.material().fck_mpa),
        );
    }
    Ok(JanelaArmar {
        id,
        tipo,
        rearmar,
        padroes,
        avisos,
    })
}

/// Troca (ou põe) o valor de um campo nos padrões da janela.
pub(crate) fn define(padroes: &mut Vec<(String, CampoJanela)>, id: &str, valor: CampoJanela) {
    match padroes.iter_mut().find(|(chave, _)| chave == id) {
        Some((_, campo)) => *campo = valor,
        None => padroes.push((id.to_owned(), valor)),
    }
}

/// Valor de um campo guardado, pelo id.
pub(crate) fn valor_de<'a>(
    padroes: &'a [(String, CampoJanela)],
    id: &str,
) -> Option<&'a CampoJanela> {
    padroes
        .iter()
        .find(|(chave, _)| chave == id)
        .map(|(_, valor)| valor)
}

/// A primeira sapata sob o pilar que tem armação do tipo sapata com arranque (`arranque` = Sim), se há. É a que guarda o
/// cobrimento do arranque, e a que faz a emenda no pé do pilar.
fn sapata_com_arranque<'a>(
    lido: &'a armar_dwg::Lido,
    registro: &RegistroConjuntos,
    projeto: &[ElementoBim],
    pilar: &ElementoBim,
) -> Option<&'a DadosPeca> {
    armar_peca::sapatas_sob(projeto, pilar)
        .into_iter()
        .find_map(|sapata| {
            armar_dwg::armacao_da_origem(lido, registro, &OrigemPeca::Bim(sapata.id().to_owned()))
                .filter(|armada| {
                    armada.tipo == TipoArmacao::Sapata
                        && valor_de(&armada.campos, "arranque") == Some(&CampoJanela::Indice(1))
                })
        })
}

/// Cobrimento que o pilar novo sobre uma sapata do projeto sugere: `None` sem sapata embaixo; com a sapata armada com
/// arranque, o `p_cobrimento` guardado dela; senão, o maior entre o lembrado e 4,5 (ver `cobrimento_no_solo`).
pub(crate) fn cobrimento_sobre_sapata(
    lido: &armar_dwg::Lido,
    registro: &RegistroConjuntos,
    projeto: &[ElementoBim],
    pilar: &ElementoBim,
    lembrado: Option<&CampoJanela>,
) -> Option<CampoJanela> {
    if armar_peca::sapatas_sob(projeto, pilar).is_empty() {
        return None;
    }
    Some(
        sapata_com_arranque(lido, registro, projeto, pilar)
            .and_then(|armada| valor_de(&armada.campos, "p_cobrimento").cloned())
            .unwrap_or_else(|| armar_peca::cobrimento_no_solo(lembrado)),
    )
}

/// O que há sob o pilar, para os avisos: sapata embaixo (`sobre_sapata`) e sapata armada com arranque (`emenda_no_pe`). Para
/// peça que não é pilar retangular, não há nada sob ela.
pub(crate) fn apoio_do_pilar(
    lido: &armar_dwg::Lido,
    registro: &RegistroConjuntos,
    projeto: &[ElementoBim],
    peca: &ElementoBim,
) -> Apoio {
    if !matches!(peca, ElementoBim::PilarRetangular { .. }) {
        return Apoio::default();
    }
    Apoio {
        sobre_sapata: !armar_peca::sapatas_sob(projeto, peca).is_empty(),
        emenda_no_pe: sapata_com_arranque(lido, registro, projeto, peca).is_some(),
    }
}

/// Barras do pilar armado (tipo pilar) para o arranque da sapata: pares com as chaves `p_*` da sapata
/// (`CAMPOS_DO_PILAR_NO_ARRANQUE`), só os que existem na armação do pilar. `None` = o pilar não tem armação do tipo pilar.
pub(crate) fn barras_do_pilar(
    lido: &armar_dwg::Lido,
    registro: &RegistroConjuntos,
    id_pilar: &str,
) -> Option<Vec<(String, CampoJanela)>> {
    let campos = campos_da_armacao_do_pilar(lido, registro, id_pilar)?;
    Some(
        CAMPOS_DO_PILAR_NO_ARRANQUE
            .iter()
            .filter_map(|(de, para)| {
                campos
                    .iter()
                    .find(|(chave, _)| chave == de)
                    .map(|(_, campo)| ((*para).to_owned(), campo.clone()))
            })
            .collect(),
    )
}

/// Padrões da janela de uma sapata ainda não armada, e os avisos delas. Base: os campos da sapata armada mais recente (se
/// há), senão a tabela. Mas o arranque e a seção (`p_largura`, `p_profundidade`, em cm) são desta sapata: partem sempre de
/// «Não» e do topo dela. Um pilar sobre a sapata põe o arranque «Sim» com as medidas dele; se ele está armado, copia
/// também as barras dele (aviso «preenchido»); se não, só as medidas (aviso «confira as barras»). Mais de um pilar:
/// arranque «Não», com aviso.
fn padroes_da_sapata(
    lido: &armar_dwg::Lido,
    registro: &RegistroConjuntos,
    projeto: &[ElementoBim],
    sapata: &ElementoBim,
    lembrada: Option<Vec<(String, CampoJanela)>>,
) -> (Vec<(String, CampoJanela)>, Vec<String>) {
    let mut padroes = match lembrada {
        Some(campos) => campos,
        None => armar_peca::padroes_da_tabela(&armar_peca::campos_do(TipoArmacao::Sapata)),
    };
    // O cobrimento do arranque é o maior entre o lembrado e 4,5 (junto da fundação). Um pilar armado em cima o sobrepõe.
    let lembrado_arranque = valor_de(&padroes, "p_cobrimento").cloned();
    define(
        &mut padroes,
        "p_cobrimento",
        armar_peca::cobrimento_no_solo(lembrado_arranque.as_ref()),
    );
    // O arranque e a seção são desta sapata, nunca da última armada: sem pilar, «Não» e o topo dela.
    define(&mut padroes, "arranque", CampoJanela::Indice(0));
    if let ElementoBim::SapataIsolada { topo_x, topo_y, .. } = sapata {
        define(
            &mut padroes,
            "p_largura",
            CampoJanela::Texto(cota_texto(topo_x * 100.0)),
        );
        define(
            &mut padroes,
            "p_profundidade",
            CampoJanela::Texto(cota_texto(topo_y * 100.0)),
        );
    }
    let mut avisos = Vec::new();
    let id_sapata = sapata.id();
    match armar_peca::pilar_sobre(projeto, sapata) {
        Sobre::Nenhum => {}
        Sobre::Varios => {
            avisos.push(format!(
                "{COMANDO}: há mais de um pilar sobre a sapata {id_sapata}; o arranque padrão serve a um pilar só"
            ));
        }
        Sobre::Um(pilar) => {
            define(&mut padroes, "arranque", CampoJanela::Indice(1));
            if let ElementoBim::PilarRetangular {
                id,
                largura,
                profundidade,
                ..
            } = pilar
            {
                define(
                    &mut padroes,
                    "p_largura",
                    CampoJanela::Texto(cota_texto(largura * 100.0)),
                );
                define(
                    &mut padroes,
                    "p_profundidade",
                    CampoJanela::Texto(cota_texto(profundidade * 100.0)),
                );
                match barras_do_pilar(lido, registro, id) {
                    Some(barras) => {
                        for (para, valor) in barras {
                            define(&mut padroes, &para, valor);
                        }
                        avisos.push(format!(
                            "{COMANDO}: arranque preenchido com as barras do pilar {id}"
                        ));
                    }
                    None => avisos.push(format!(
                        "{COMANDO}: arranque com as medidas do pilar {id}, que ainda não tem armação; confira as barras"
                    )),
                }
            }
        }
    }
    (padroes, avisos)
}

/// Campos da armação de tipo Pilar do pilar `id`, lidos do desenho; `None` se ele não está armado como pilar.
fn campos_da_armacao_do_pilar(
    lido: &armar_dwg::Lido,
    registro: &RegistroConjuntos,
    id: &str,
) -> Option<Vec<(String, CampoJanela)>> {
    armar_dwg::armacao_da_origem(lido, registro, &OrigemPeca::Bim(id.to_owned()))
        .filter(|a| a.tipo == TipoArmacao::Pilar)
        .map(|a| a.campos.clone())
}

/// Campos da armação do pilar que está sobre a sapata, lidos do desenho depois da gravação. `None` se não há um pilar
/// retangular só, se ele não está armado como pilar, ou se o desenho não se lê (sai então sem aviso de barras).
fn campos_do_pilar_de_cima(
    host: &dyn HostApi,
    projeto: &[ElementoBim],
    sapata: &ElementoBim,
) -> Option<Vec<(String, CampoJanela)>> {
    let Sobre::Um(ElementoBim::PilarRetangular { id, .. }) =
        armar_peca::pilar_sobre(projeto, sapata)
    else {
        return None;
    };
    let lido = armar_dwg::ler(host).ok()?;
    let registro = conjunto_dwg::ler_registro(host).ok()?;
    campos_da_armacao_do_pilar(&lido, &registro, id)
}

/// Passo `TRS_ARMAR_JANELA` (interno): consome o clique e abre a janela do tipo da peça.
pub(crate) fn despachar_janela(host: &mut dyn HostApi) {
    let guardado = PENDENTE.lock().ok().and_then(|mut g| g.take());
    let handle = match guardado {
        None => return host.push_error(&format!("{COMANDO_JANELA} é interno; use {COMANDO}")),
        Some((instante, _)) if vencido(instante, Instant::now()) => {
            return host.push_error(TEXTO_VENCIDO);
        }
        Some((_, handle)) => handle,
    };
    // Peça do Revit (aresta do concreto 3D ou barra `I:`): a janela é de `armar_revit`.
    if armar_revit::tratar_clique(host, handle) {
        return;
    }
    match preparar_janela(host, handle) {
        Ok(janela) => {
            for aviso in &janela.avisos {
                host.push_info(aviso);
            }
            host.start_interactive(Box::new(janela));
        }
        Err(motivo) => host.push_error(&motivo),
    }
}

/// Janela da armação de uma peça armada pelo comando. Ao confirmar, guarda a resposta e segue para o desenho; cancelar
/// não faz nada.
pub(crate) struct JanelaArmar {
    id: String,
    tipo: TipoArmacao,
    rearmar: bool,
    padroes: Vec<(String, CampoJanela)>,
    /// Avisos da janela (o arranque da sapata), mostrados ao abrir.
    avisos: Vec<String>,
}

impl InteractiveCommand for JanelaArmar {
    fn prompt(&self) -> String {
        COMANDO.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(janela_armacao(
            &titulo(self.tipo, &self.id, self.rearmar),
            self.tipo,
            &self.padroes,
        ))
    }

    fn on_dialog_response(&mut self, response: DialogResponse) -> CommandStep {
        match response {
            DialogResponse::Submitted(mapa) => {
                guardar_resposta(
                    Instant::now(),
                    Resposta {
                        id: self.id.clone(),
                        campos: conjunto_janela::campos_do_mapa(&mapa),
                    },
                );
                CommandStep::Dispatch(COMANDO_EXECUTAR.into())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

/// Título da janela: «TRSul: armar pilar P1», ou «TRSul: rearmar …» quando a peça já está armada.
fn titulo(tipo: TipoArmacao, id: &str, rearmar: bool) -> String {
    let verbo = if rearmar { "rearmar" } else { "armar" };
    format!("TRSul: {verbo} {} {id}", tipo.texto())
}

/// Textos das opções de um Choice.
fn opcoes_texto(opcoes: Opcoes) -> Vec<String> {
    match opcoes {
        Opcoes::Aco => ["CA-50", "CA-60"].iter().map(|t| (*t).to_owned()).collect(),
        Opcoes::Bitola => aco_lista::Bitola::TODAS
            .iter()
            .map(|b| format!("Ø{} mm", cota_texto(b.diametro_mm())))
            .collect(),
        Opcoes::Ponta => PONTAS_TEXTO.iter().map(|t| (*t).to_owned()).collect(),
        Opcoes::SimNao => ["Sim", "Não"].iter().map(|t| (*t).to_owned()).collect(),
        Opcoes::NaoSim => ["Não", "Sim"].iter().map(|t| (*t).to_owned()).collect(),
        Opcoes::DobraLaje => ["Retas", "Dobradas a 90° para dentro"]
            .iter()
            .map(|t| (*t).to_owned())
            .collect(),
        Opcoes::DobraSapata => ["Retas", "Dobradas a 90° para cima"]
            .iter()
            .map(|t| (*t).to_owned())
            .collect(),
    }
}

/// A janela do tipo: os campos da tabela, com os padrões dados (os guardados ou os da tabela).
pub(crate) fn janela_armacao(
    titulo: &str,
    tipo: TipoArmacao,
    padroes: &[(String, CampoJanela)],
) -> DialogDef {
    let mut def = DialogDef::new(titulo);
    for linha in linhas_dos_campos(&armar_peca::campos_do(tipo), padroes) {
        def = def.with_row(linha);
    }
    def.with_row(DialogRow::single(DialogControl::InfoText {
        text: ajuda_de(tipo).into(),
        align_h: None,
    }))
}

/// Uma linha da janela por campo (Choice ou Text), com o valor de `padroes` quando existe.
pub(crate) fn linhas_dos_campos(
    campos: &[Campo],
    padroes: &[(String, CampoJanela)],
) -> Vec<DialogRow> {
    campos
        .iter()
        .map(|campo| {
            let controle = match campo.controle {
                Controle::Escolha { opcoes, padrao } => escolha(
                    padroes,
                    campo.id,
                    &campo.rotulo,
                    opcoes_texto(opcoes),
                    padrao,
                ),
                Controle::Texto { padrao } => campo_texto(padroes, campo.id, &campo.rotulo, padrao),
            };
            DialogRow::single(controle)
        })
        .collect()
}

/// Passo `TRS_ARMAR_EXECUTAR` (interno): calcula e grava a armação com a resposta guardada.
pub(crate) fn executar(host: &mut dyn HostApi) {
    let guardado = RESPOSTA.lock().ok().and_then(|mut g| g.take());
    match resposta_vigente(guardado, Instant::now()).and_then(|r| lancar(host, &r)) {
        Ok(linhas) => {
            for linha in linhas {
                host.push_info(&linha);
            }
        }
        Err(motivo) => host.push_error(&motivo),
    }
}

/// A resposta guardada, se existe e não venceu.
fn resposta_vigente(
    guardado: Option<(Instant, Resposta)>,
    agora: Instant,
) -> Result<Resposta, String> {
    let Some((instante, resposta)) = guardado else {
        return Err(format!("{COMANDO_EXECUTAR} é interno; use {COMANDO}"));
    };
    if vencido(instante, agora) {
        return Err(TEXTO_VENCIDO.to_owned());
    }
    Ok(resposta)
}

/// Armação de uma peça: relê o projeto e a peça pelo id, confere, calcula e grava. Erro antes da gravação não muda nada.
fn lancar(host: &mut dyn HostApi, resposta: &Resposta) -> Result<Vec<String>, String> {
    let projeto = elementos_do_projeto(host)?;
    let elemento = elemento_com_id(&projeto, &resposta.id)?;
    armar_dwg::validar_id_peca(&resposta.id)?;
    let tipo = armar_peca::tipo_da_peca(&elemento)?;
    // O desenho se lê antes da conta: o que há sob o pilar (sapata armada com arranque) vem dele.
    let lido = armar_dwg::ler(host).map_err(|m| format!("{COMANDO}: {m}; nada mudou"))?;
    let registro =
        conjunto_dwg::ler_registro(host).map_err(|m| format!("{COMANDO}: {m}; nada mudou"))?;
    let apoio = apoio_do_pilar(&lido, &registro, &projeto, &elemento);
    let conta = armar_peca::conta_da_peca(&projeto, &elemento, tipo, &resposta.campos, apoio)?;
    let origem = OrigemPeca::Bim(resposta.id.clone());
    let gravado = gravar(host, &origem, tipo, &resposta.campos, &conta.conjuntos)?;
    let mut linhas = mensagens(
        &resposta.id,
        tipo,
        tipo.texto(),
        &gravado,
        conta.conjuntos.len(),
    );
    if let Some(traspasses) = &conta.traspasses {
        linhas.extend(traspasse_plano::linha_do_calculado(
            COMANDO,
            traspasses.fck_mpa,
            &traspasses.direcoes,
        ));
        let fck_peca = elemento.material().fck_mpa;
        if traspasse_plano::fck_maior(traspasses.fck_mpa, fck_peca) {
            linhas.push(traspasse_plano::aviso_do_fck(
                traspasses.fck_mpa,
                &format!("da peça {} ({} MPa)", resposta.id, cota_texto(fck_peca)),
            ));
        }
    }
    // Depois da mensagem final: a sapata cujo arranque não casa com o pilar de cima avisa. O pilar é lido agora, com o
    // desenho já gravado; se a leitura falha, sai sem o aviso de barras.
    let do_pilar = campos_do_pilar_de_cima(host, &projeto, &elemento);
    linhas.extend(armar_peca::avisos_do_arranque(
        &projeto,
        &elemento,
        &resposta.campos,
        gravado.rearmou,
        do_pilar.as_deref(),
    ));
    linhas.extend(armar_avisos::linhas_de_uma(
        tipo,
        tipo.texto(),
        &resposta.id,
        &conta.avisos,
    ));
    Ok(linhas)
}

/// Resultado da gravação: o registro depois da troca, `(id, N)` de cada conjunto novo, se havia armação do mesmo tipo
/// antes, a armação de outro tipo que saiu (tipo e barras dela que saíram do desenho), e as barras de cópias que saíram junto.
pub(crate) struct Gravado {
    registro: RegistroConjuntos,
    ids: Vec<(u32, u32)>,
    rearmou: bool,
    saiu_outra: Option<(TipoArmacao, u32)>,
    copiadas: u32,
}

/// Quem é a armação anterior da peça: a da origem (peça BIM, como sempre) ou a linha dada (peça do Revit, achada por
/// `armar_revit::armacao_do_solido`, que pode ter outra origem guardada).
pub(crate) enum Anterior<'a> {
    /// A armação de mesma origem, como está no desenho na hora da gravação.
    DaOrigem,
    /// A linha dada (ou nenhuma), que sai do desenho no lugar da nova.
    Linha(Option<&'a DadosPeca>),
}

/// Grava uma armação de peça BIM: a anterior é a da mesma origem. Ver [`gravar_sobre`].
fn gravar(
    host: &mut dyn HostApi,
    origem: &OrigemPeca,
    tipo: TipoArmacao,
    campos: &[(String, CampoJanela)],
    conjuntos: &[NovoConjunto],
) -> Result<Gravado, String> {
    gravar_sobre(host, Anterior::DaOrigem, origem, tipo, campos, conjuntos)
}

/// Grava uma armação: troca os conjuntos antigos da peça pelos novos no registro, apaga as barras antigas, desenha as
/// novas e grava a linha `A|…` (com a origem dada, e o id de linha da anterior), num só grupo de desfazer.
pub(crate) fn gravar_sobre(
    host: &mut dyn HostApi,
    criterio: Anterior<'_>,
    origem: &OrigemPeca,
    tipo: TipoArmacao,
    campos: &[(String, CampoJanela)],
    conjuntos: &[NovoConjunto],
) -> Result<Gravado, String> {
    let sem_troca = |motivo: &str| format!("{COMANDO}: {motivo}; nada mudou");
    let lista = conjunto_dwg::lista_do_desenho(host)
        .map_err(|motivo| sem_troca(&motivo))?
        .unwrap_or_default();
    let mut registro = conjunto_dwg::ler_registro(host).map_err(|motivo| sem_troca(&motivo))?;
    let antes = registro.clone();
    let lido = armar_dwg::ler(host).map_err(|motivo| sem_troca(&motivo))?;
    let anterior = match criterio {
        Anterior::DaOrigem => {
            if armar_dwg::ilegivel_da_origem(&lido, &registro, origem) {
                return Err(recusa_ilegivel(origem.texto()));
            }
            armar_dwg::armacao_da_origem(&lido, &registro, origem).cloned()
        }
        // peça do Revit: quem chama já conferiu a linha ilegível, pela forma (o número do IFC muda de peça)
        Anterior::Linha(linha) => linha.cloned(),
    };
    let existentes: Vec<u32> = anterior
        .as_ref()
        .map(|a| {
            registro
                .conjuntos
                .iter()
                .map(|c| c.id)
                .filter(|id| a.contem(*id))
                .collect()
        })
        .unwrap_or_default();
    let id_linha = anterior.as_ref().map_or_else(
        || armar_dwg::proximo_id_com(&lido, crate::prancha_registro::maior_armacao_citada(&*host)),
        |a| a.id,
    );
    let novos: Vec<NovoConjunto> = conjuntos.to_vec();
    let ids = registro
        .trocar_grupo(&lista, &existentes, novos)
        .map_err(|erro| sem_troca(&format!("{erro}")))?;
    let (Some(primeiro), Some(ultimo)) = (ids.first().map(|p| p.0), ids.last().map(|p| p.0)) else {
        return Err(sem_troca("nenhum conjunto"));
    };
    // Barras que o registro previa para os conjuntos que saem; o que sai além disso é de cópia da peça.
    let previstas: u32 = antes
        .conjuntos
        .iter()
        .filter(|c| existentes.contains(&c.id))
        .map(|c| c.distribuicao.n)
        .sum();
    let dados = DadosPeca {
        id: id_linha,
        origem: origem.clone(),
        tipo,
        campos: campos.to_vec(),
        primeiro,
        ultimo,
    };
    // Conferência da linha nova antes de qualquer desenho ou gravação (id, texto e tamanho).
    dados.para_linha()?;
    let mut mudou = false;
    host.begin_undo_group(ROTULO_DESFAZER);
    let resultado = trocar(
        host,
        &antes,
        &registro,
        &ids,
        &existentes,
        vec![dados],
        &mut mudou,
    );
    host.end_undo_group();
    if mudou {
        host.set_dirty();
    }
    let saiu = resultado?;
    Ok(Gravado {
        registro,
        ids,
        rearmou: anterior.as_ref().is_some_and(|a| a.tipo == tipo),
        saiu_outra: anterior
            .filter(|a| a.tipo != tipo)
            .map(|a| (a.tipo, saiu.min(previstas))),
        copiadas: saiu.saturating_sub(previstas),
    })
}

/// Miolo da gravação, dentro do grupo de desfazer: apaga as barras antigas, desenha as novas, grava o registro e a
/// linha da armação. Devolve quantas barras antigas saíram do desenho.
pub(crate) fn trocar(
    host: &mut dyn HostApi,
    antes: &RegistroConjuntos,
    registro: &RegistroConjuntos,
    ids: &[(u32, u32)],
    existentes: &[u32],
    dados: Vec<DadosPeca>,
    mudou: &mut bool,
) -> Result<u32, String> {
    let antigas = conjunto_dwg::handles_dos_conjuntos(host, existentes);
    let remocao = conjunto_dwg::apagar_entidades(host, &antigas);
    *mudou |= remocao.saiu > 0;
    let saiu = u32::try_from(remocao.saiu).unwrap_or(u32::MAX);
    if remocao.recusou > 0 {
        return Err(format!(
            "{COMANDO}: o desenho recusou apagar {} barra(s) (camada travada?); nada mudou no registro{}",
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
            .ok_or_else(|| format!("{COMANDO}: conjunto {id} não está no registro"))?;
        entidades.extend(
            barra::entidades_do_conjunto(conjunto)
                .map_err(|motivo| malha::do_comando(COMANDO, &motivo))?,
        );
    }
    let total = entidades.len();
    let criadas = criar_em_lotes(host, entidades);
    *mudou |= criadas > 0;
    let novos: Vec<u32> = ids.iter().map(|(id, _)| *id).collect();
    if criadas != total {
        let ficaram = apagar_novos(host, &novos);
        let motivo = barra::com_ficaram(barra::mensagem_recusa(total, criadas), ficaram);
        return Err(format!(
            "{COMANDO}: {motivo}; {}",
            malha::dica(saiu > 0 || ficaram > 0)
        ));
    }
    if let Err(motivo) = conjunto_dwg::gravar_registro(host, registro) {
        let ficaram = apagar_novos(host, &novos);
        return Err(format!(
            "{COMANDO}: {}; {}",
            barra::com_ficaram(motivo, ficaram),
            malha::dica(saiu > 0 || ficaram > 0)
        ));
    }
    if let Err(motivo) = armar_dwg::atualizar_varias(host, registro, dados) {
        let ficaram = apagar_novos(host, &novos);
        let volta = conjunto_dwg::gravar_registro(host, antes);
        // O registro só muda de fato se o retorno dele também falhou (senão volta ao de antes).
        let de_fato = saiu > 0 || ficaram > 0 || volta.is_err();
        let extra = match volta {
            Ok(()) => String::new(),
            Err(m) => format!("; o registro não voltou ({m})"),
        };
        return Err(format!(
            "{COMANDO}: {}{extra}; {}",
            barra::com_ficaram(motivo, ficaram),
            malha::dica(de_fato)
        ));
    }
    Ok(saiu)
}

/// Aviso das barras de cópias da peça que saíram junto com a armação (além das que o registro previa).
pub(crate) fn aviso_de_copias(quantas: u32) -> String {
    format!("{quantas} barra(s) a mais saíram junto (cópia das barras da armação?)")
}

/// Apaga as barras dos conjuntos dados (retrocesso). Devolve quantas ficaram no desenho.
fn apagar_novos(host: &mut dyn HostApi, ids: &[u32]) -> usize {
    ids.iter()
        .map(|id| barra::apagar_do_conjunto(host, *id))
        .sum()
}

/// Mensagem final de uma armação gravada, e o aviso de barras de cópias que saíram junto.
pub(crate) fn mensagens(
    id: &str,
    tipo: TipoArmacao,
    nome: &str,
    gravado: &Gravado,
    conjuntos: usize,
) -> Vec<String> {
    let barras: u32 = gravado
        .registro
        .conjuntos
        .iter()
        .filter(|c| gravado.ids.iter().any(|(i, _)| *i == c.id))
        .map(|c| c.distribuicao.n)
        .sum();
    let posicoes: Vec<u32> = gravado.ids.iter().map(|(_, pos)| *pos).collect();
    let verbo = verbo_do_tipo(tipo, gravado.rearmou);
    let mut linhas = vec![format!(
        "{COMANDO}: {nome} {id} {verbo}: {conjuntos} conjunto(s), {barras} barra(s), {}",
        malha_plano::faixas(&posicoes)
    )];
    if let Some((antigo, quantas)) = gravado.saiu_outra {
        linhas.push(format!(
            "{COMANDO}: saiu a armação antiga de {} {id}: {quantas} barra(s)",
            antigo.texto()
        ));
    }
    if gravado.copiadas > 0 {
        linhas.push(aviso_de_copias(gravado.copiadas));
    }
    linhas
}

/// Verbo da mensagem final, com a concordância do tipo: pilar e muro são masculinos; viga, laje, sapata e parede,
/// femininos.
fn verbo_do_tipo(tipo: TipoArmacao, rearmou: bool) -> &'static str {
    match (tipo, rearmou) {
        (TipoArmacao::Pilar | TipoArmacao::Muro, false) => "armado",
        (TipoArmacao::Pilar | TipoArmacao::Muro, true) => "rearmado",
        (
            TipoArmacao::Viga | TipoArmacao::Laje | TipoArmacao::Sapata | TipoArmacao::Parede,
            false,
        ) => "armada",
        (
            TipoArmacao::Viga | TipoArmacao::Laje | TipoArmacao::Sapata | TipoArmacao::Parede,
            true,
        ) => "rearmada",
    }
}

/// Abre `TRS_ARMARAPAGAR`: com seleção, apaga direto; sem ela, pede as peças e as barras.
pub(crate) fn despachar_apagar(host: &mut dyn HostApi) {
    let selecao = host.selection();
    if !selecao.is_empty() {
        apagar(host, &selecao);
        return;
    }
    host.start_interactive(Box::new(SelecionarArmacoes {
        handles: BTreeSet::new(),
    }));
}

/// Seleção das peças e das barras cujas armações saem, até o Enter.
struct SelecionarArmacoes {
    handles: BTreeSet<Handle>,
}

impl InteractiveCommand for SelecionarArmacoes {
    fn prompt(&self) -> String {
        "TRS_ARMARAPAGAR: selecione as peças (ou barras) das armações a apagar e tecle Enter".into()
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
        self.handles.extend(handles);
        CommandStep::NeedPoint
    }

    fn on_enter(&mut self) -> CommandStep {
        if let Ok(mut guarda) = APAGAR.lock() {
            *guarda = Some((Instant::now(), self.handles.iter().copied().collect()));
        }
        CommandStep::Dispatch(COMANDO_APAGAR_EXECUTAR.into())
    }
}

/// Passo `TRS_ARMARAPAGAR_EXECUTAR` (interno): apaga as armações da seleção guardada.
pub(crate) fn executar_apagar(host: &mut dyn HostApi) {
    let guardado = APAGAR.lock().ok().and_then(|mut g| g.take());
    let Some((instante, handles)) = guardado else {
        return host.push_error(&format!(
            "{COMANDO_APAGAR_EXECUTAR} é interno; use {COMANDO_APAGAR}"
        ));
    };
    if vencido(instante, Instant::now()) {
        return host.push_error(&format!(
            "o pedido de {COMANDO_APAGAR} venceu; rode {COMANDO_APAGAR} de novo"
        ));
    }
    apagar(host, &handles);
}

/// Apaga as armações de cada peça ou barra da seleção, e mostra a mensagem (ou o erro).
fn apagar(host: &mut dyn HostApi, selecao: &[Handle]) {
    match apagar_armacoes(host, selecao) {
        Ok(mensagem) => host.push_info(&mensagem),
        Err(motivo) => host.push_error(&motivo),
    }
}

/// Armações da seleção: a da peça BIM clicada (pelo carimbo) e a da barra (pelo id do conjunto). Apaga as barras, os
/// conjuntos e as linhas num grupo de desfazer. Seleção sem armação é erro, e nada muda.
fn apagar_armacoes(host: &mut dyn HostApi, selecao: &[Handle]) -> Result<String, String> {
    let sem_nada =
        format!("{COMANDO_APAGAR}: a seleção não tem peça armada nem barra de armação; nada mudou");
    let lido = armar_dwg::ler(host).map_err(|m| format!("{COMANDO_APAGAR}: {m}; nada mudou"))?;
    let mut registro = conjunto_dwg::ler_registro(host)
        .map_err(|m| format!("{COMANDO_APAGAR}: {m}; nada mudou"))?;
    let mut alvo: Vec<DadosPeca> = Vec::new();
    // Arestas do concreto 3D (`TRS_CONCRETO3D`): cada uma vale como a peça dela. O concreto só se lê se há aresta.
    let (pecas, solidos, desatualizadas) = armar_revit::solidos_das_arestas(host, selecao)
        .map_err(|m| format!("{COMANDO_APAGAR}: {m}; nada mudou"))?;
    for handle in selecao {
        let achada = if let Some(id) = bim::id_do_carimbo_bim(host, *handle) {
            armar_dwg::armacao_da_origem(&lido, &registro, &OrigemPeca::Bim(id)).cloned()
        } else {
            host.document()
                .get_entity(*handle)
                .and_then(conjunto_dwg::id_do_carimbo)
                .and_then(|cid| {
                    lido.legiveis
                        .iter()
                        .find(|p| p.contem(cid) && registro.conjuntos.iter().any(|c| c.id == cid))
                        .cloned()
                })
        };
        if let Some(peca) = achada.filter(|p| !alvo.iter().any(|a| a.id == p.id)) {
            alvo.push(peca);
        }
    }
    let unicos: BTreeSet<(usize, usize)> = solidos.iter().copied().collect();
    let sinais = armar_revit::sinais_de(&pecas);
    for (i, k) in unicos {
        let Some((peca, _)) =
            armar_revit::armacao_com_sinais(&lido, &registro, &pecas, &sinais, i, k)
        else {
            continue;
        };
        if !alvo
            .iter()
            .any(|a| a.id == peca.id && a.origem == peca.origem)
        {
            alvo.push(peca);
        }
    }
    if alvo.is_empty() {
        if desatualizadas > 0 {
            return Err(format!("{COMANDO_APAGAR}: {NAO_CONFERE}"));
        }
        return Err(sem_nada);
    }
    let conjuntos: BTreeSet<u32> = alvo
        .iter()
        .flat_map(|p| malha_plano::ids_do_registro(&registro, p.primeiro, p.ultimo))
        .collect();
    let lista: Vec<u32> = conjuntos.iter().copied().collect();
    let previstas: usize = registro
        .conjuntos
        .iter()
        .filter(|c| lista.contains(&c.id))
        .map(|c| c.distribuicao.n as usize)
        .sum();
    let handles = conjunto_dwg::handles_dos_conjuntos(host, &lista);

    host.begin_undo_group(ROTULO_APAGAR);
    let remocao = conjunto_dwg::apagar_entidades(host, &handles);
    let mut registro_gravado = false;
    let resultado = if remocao.recusou > 0 {
        Err(format!(
            "{COMANDO_APAGAR}: o desenho recusou apagar {} barra(s) (camada travada?); nada mudou no registro{}",
            remocao.recusou,
            if remocao.saiu > 0 {
                format!(
                    "; {} barra(s) já saíram do desenho; {HINT_UNDO}",
                    remocao.saiu
                )
            } else {
                String::new()
            }
        ))
    } else {
        for id in &lista {
            registro.remover(*id);
        }
        conjunto_dwg::gravar_registro(host, &registro)
            .and_then(|()| {
                registro_gravado = true;
                armar_dwg::atualizar(host, &registro, None)
            })
            .map_err(|motivo| {
                let de_fato = remocao.saiu > 0 || registro_gravado;
                format!("{COMANDO_APAGAR}: {motivo}; {}", malha::dica(de_fato))
            })
    };
    host.end_undo_group();
    // Só suja o desenho se algo saiu dele ou se o registro mudou (a base recusando tudo não suja).
    if remocao.saiu > 0 || registro_gravado {
        host.set_dirty();
    }
    let copiadas = remocao.saiu.saturating_sub(previstas);
    resultado.map(|()| {
        let mut texto = format!(
            "{COMANDO_APAGAR}: {} armação(ões) apagada(s), {} conjunto(s), {} barra(s)",
            alvo.len(),
            lista.len(),
            remocao.saiu
        );
        if copiadas > 0 {
            texto.push_str(&format!(
                "; {}",
                aviso_de_copias(u32::try_from(copiadas).unwrap_or(u32::MAX))
            ));
        }
        if desatualizadas > 0 {
            texto.push_str(&format!(
                "; {desatualizadas} aresta(s) do concreto 3D desatualizada(s) ignorada(s)"
            ));
        }
        texto
    })
}

#[cfg(test)]
pub(crate) mod testes;

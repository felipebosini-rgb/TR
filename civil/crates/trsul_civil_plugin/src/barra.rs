//! `TRS_BARRA` (Etapas 6B, Partes 1B, 3B1 e 3B2): desenha uma barra de armadura, ou um CONJUNTO de barras iguais
//! repetidas em +Z, como `Polyline3D` no plano XY do desenho, a partir de um formato (reta, L, U ou estribo),
//! das cotas, dos ganchos e (se houver peça) da distribuição escolhidos numa janela. A conta está toda em
//! `aco_lista` (formato e encosto do conjunto) e `aco_catalogo::formato`; aqui ficam a janela, a montagem da
//! receita, o desenho e a gravação do conjunto no registro (`conjunto_dwg`).
//!
//! Dois modos na janela. «Por cotas» (`PorCotas`): ponto de inserção e cotas digitadas. «No contorno»
//! (`NoContorno`, Parte 3B2): o usuário clica num lado de uma polilinha fechada e a barra encosta nela com o
//! cobrimento; a conta do encosto fica em [`crate::barra_contorno`].
//!
//! Encadeado por `Dispatch` (a janela só abre no início de um comando): janela → `TRS_BARRA_INSERIR` (valida a
//! receita e pede o ponto de inserção, ou o clique no lado) → `TRS_BARRA_EXECUTAR` (desenha e grava o conjunto).
//! O pedido passa de um passo ao outro pelo estado `PENDENTE`, com a hora em que foi guardado: janela → inserir, e
//! clique → executar. Entre o inserir e o clique, o pedido vai dentro do próprio comando, para que a espera do
//! usuário não conte no prazo.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

use aco_lista::conjunto::{NovoConjunto, RegistroConjuntos};
use aco_lista::encosto::{Distribuicao, ErroEncosto, RegraDistribuicao, distribuir};
use aco_lista::formato::{self, AnguloGancho, ErroFormato, Gancho, Receita, UsoDobra};
use aco_lista::{Aco, Bitola, excede_comprimento_padrao};
use civil_base::tol;
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue};
use ocs_plugin_api::host::document::entities::Polyline3D;
use ocs_plugin_api::host::document::types::Vector3;
use ocs_plugin_api::host::{CommandStep, EntityType, Handle, HostApi, InteractiveCommand};

use crate::armadura_3d::criar_em_lotes;
use crate::armadura_corte::camada_bitola;
use crate::barra_contorno::{self, Lancamento};
use crate::conjunto_dwg;
use crate::projeto::vencido;

/// Comando do usuário: abre a janela.
pub(crate) const COMANDO: &str = "TRS_BARRA";
/// Passo interno: pede o ponto de inserção (depois de validar a receita).
pub(crate) const COMANDO_INSERIR: &str = "TRS_BARRA_INSERIR";
/// Passo interno: desenha a barra.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_BARRA_EXECUTAR";

const ROTULO_DESFAZER: &str = "TRSul: barra de armadura";
/// Eixos do referencial do conjunto: o 1º lado anda em +X, a esquerda do 1º lado em +Y, e as barras
/// repetidas vão em +Z (`w = eixo_x × eixo_y`), a partir do ponto clicado.
pub(crate) const EIXO_X: [f64; 3] = [1.0, 0.0, 0.0];
pub(crate) const EIXO_Y: [f64; 3] = [0.0, 1.0, 0.0];

const ID_MODO: &str = "modo";
const ID_FORMATO: &str = "formato";
const ID_ACO: &str = "aco";
const ID_BITOLA: &str = "bitola";
const ID_A: &str = "a";
const ID_B: &str = "b";
const ID_C: &str = "c";
const ID_GANCHO_INICIO: &str = "gancho_inicio";
const ID_GANCHO_FIM: &str = "gancho_fim";
const ID_COBRIMENTO: &str = "cobrimento";
const ID_PECA: &str = "peca";
const ID_ESPACAMENTO: &str = "espacamento";
const ID_QUANTIDADE: &str = "quantidade";
/// Cobrimento padrão da janela, em cm.
const PADRAO_COBRIMENTO: &str = "5";
/// Espaçamento máximo padrão da janela, em cm.
const PADRAO_ESPACAMENTO: &str = "15";

const ESTRIBO_SEM_GANCHO: &str =
    "TRS_BARRA: estribo pede gancho (90°, 135° ou 180°) em \"Gancho no início\"";
/// Cota negativa (a receita não fecha com ela): a mesma mensagem que o motor dá para cota não positiva.
const COTAS_INVALIDAS: &str = "TRS_BARRA: cotas inválidas (use valores maiores que zero)";
const COBRIMENTO_ZERO: &str = "TRS_BARRA: cobrimento tem de ser maior que zero";
/// Índice da opção «Por cotas» na janela; qualquer outro valor (ou campo ausente) é «No contorno».
const INDICE_POR_COTAS: usize = 1;

/// Lançamento da janela: no contorno (clique num lado da polilinha) ou por cotas (ponto de inserção).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Modo {
    NoContorno,
    PorCotas,
}

/// Formato da barra, na ordem da janela.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Formato {
    Reta,
    L,
    U,
    Estribo,
}

impl Formato {
    fn nome(self) -> &'static str {
        match self {
            Self::Reta => "Reta",
            Self::L => "L",
            Self::U => "U",
            Self::Estribo => "Estribo",
        }
    }
}

const FORMATOS: [Formato; 4] = [Formato::Reta, Formato::L, Formato::U, Formato::Estribo];
const ACOS: [Aco; 2] = [Aco::CA50, Aco::CA60];
/// Ganchos da janela: «Nenhum» é `None`.
const ANGULOS: [Option<AnguloGancho>; 4] = [
    None,
    Some(AnguloGancho::G90),
    Some(AnguloGancho::G135),
    Some(AnguloGancho::G180),
];
const TEXTOS_ANGULOS: [&str; 4] = ["Nenhum", "90°", "135°", "180°"];
/// Índice de Ø10 em `Bitola::TODAS` (padrão da janela).
const INDICE_D10: usize = 3;
/// Padrões da janela (campo de escolha ausente ou de tipo errado vale isto).
const PADRAO_FORMATO: Formato = Formato::L;
const PADRAO_ACO: Aco = Aco::CA50;
const PADRAO_BITOLA: Bitola = Bitola::D10;

/// Peça de um conjunto: comprimento da peça (m), cobrimento (cm) e a regra de distribuição. Existe só
/// quando o campo «peça» da janela está preenchido; sem ele a barra é uma só.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Peca {
    pub peca_m: f64,
    pub cobrimento_cm: f64,
    pub regra: RegraDistribuicao,
}

/// O que a janela devolve, já convertido para tipos do motor. `erro_cota` guarda a mensagem da 1ª cota (ou do
/// campo da peça) que não é número: a janela não tem `HostApi`, então o erro sai no passo de inserção.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Escolhas {
    pub modo: Modo,
    pub formato: Formato,
    pub aco: Aco,
    pub bitola: Bitola,
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub erro_cota: Option<String>,
    pub gancho_inicio: Option<AnguloGancho>,
    pub gancho_fim: Option<AnguloGancho>,
    /// Peça e distribuição; `None` = uma barra só.
    pub peca: Option<Peca>,
    /// Modo no contorno: cota da ponta de início e de fim (`None` = ponta no cobrimento). Mapa: Reta = (a, —);
    /// L = (a, b); U = (a, c); Estribo = (—, —). No modo por cotas fica `(None, None)`.
    pub pontas: (Option<f64>, Option<f64>),
    /// Cobrimento do modo no contorno, com ou sem peça (no modo por cotas fica 0; a peça tem o seu).
    pub cobrimento_contorno: f64,
}

/// Receita montada e validada pelo motor, com o que o conjunto, a mensagem e o registro precisam.
#[derive(Debug)]
pub(crate) struct Montagem {
    pub comprimento_cm: f64,
    pub cotas_usadas: Vec<f64>,
    /// Ganchos efetivos nas duas pontas (no estribo, as duas pontas usam o gancho do início).
    /// Fora dos testes ninguém lê o campo (o registro guarda a receita): ele fica para as conferências da janela.
    #[cfg_attr(not(test), allow(dead_code))]
    pub ganchos: (Option<AnguloGancho>, Option<AnguloGancho>),
    /// Receita do formato, como o conjunto a registra.
    pub receita: Receita,
    /// Uso da dobra: estribo só no formato Estribo.
    pub uso: UsoDobra,
    /// Início, passo e número de barras; uma barra só quando não há peça.
    pub distribuicao: Distribuicao,
    /// Cobrimento da peça, em cm (0 sem peça).
    pub cobrimento_cm: f64,
}

/// Pedido em montagem: as escolhas e, depois do clique, o ponto de inserção.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Pedido {
    pub escolhas: Escolhas,
    /// Ponto de inserção (modo por cotas).
    pub ponto: Option<[f64; 3]>,
    /// Lado clicado: handle da polilinha e o ponto do clique (modo no contorno).
    pub alvo: Option<(Handle, [f64; 3])>,
}

static PENDENTE: Mutex<Option<(Instant, Pedido)>> = Mutex::new(None);

fn guardar_em(instante: Instant, pedido: Pedido) {
    if let Ok(mut guarda) = PENDENTE.lock() {
        *guarda = Some((instante, pedido));
    }
}

fn consumir() -> Option<(Instant, Pedido)> {
    PENDENTE.lock().ok().and_then(|mut g| g.take())
}

/// Janela de `TRS_BARRA`: formato, aço, bitola, cotas a, b, c e os dois ganchos.
pub(crate) struct JanelaBarra;

impl InteractiveCommand for JanelaBarra {
    fn prompt(&self) -> String {
        COMANDO.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        let angulos: Vec<String> = TEXTOS_ANGULOS.iter().map(|t| (*t).to_owned()).collect();
        Some(
            DialogDef::new("TRSul: barra de armadura")
                .with_row(DialogRow::single(DialogControl::Choice {
                    id: ID_MODO.into(),
                    label: "Lançamento".into(),
                    options: vec![
                        "No contorno (clicar num lado da polilinha)".to_owned(),
                        "Por cotas (ponto de inserção)".to_owned(),
                    ],
                    default_index: 0,
                }))
                .with_row(DialogRow::single(DialogControl::Choice {
                    id: ID_FORMATO.into(),
                    label: "Formato".into(),
                    options: FORMATOS.iter().map(|f| f.nome().to_owned()).collect(),
                    default_index: 1,
                }))
                .with_row(DialogRow::single(DialogControl::Choice {
                    id: ID_ACO.into(),
                    label: "Aço".into(),
                    options: ACOS.iter().map(|a| a.nome().to_owned()).collect(),
                    default_index: 0,
                }))
                .with_row(DialogRow::single(DialogControl::Choice {
                    id: ID_BITOLA.into(),
                    label: "Bitola".into(),
                    options: Bitola::TODAS
                        .iter()
                        .map(|b| format!("Ø{} mm", b.diametro_mm()))
                        .collect(),
                    default_index: INDICE_D10,
                }))
                // Padrões vazios (m1 da revisão): no modo no contorno, cota vazia leva a ponta ao cobrimento; no modo
                // por cotas, cota usada vazia dá o erro de cota de sempre.
                .with_row(DialogRow::single(DialogControl::Text {
                    id: ID_A.into(),
                    label: "Cota a (cm)".into(),
                    default: String::new(),
                }))
                .with_row(DialogRow::single(DialogControl::Text {
                    id: ID_B.into(),
                    label: "Cota b (cm)".into(),
                    default: String::new(),
                }))
                .with_row(DialogRow::single(DialogControl::Text {
                    id: ID_C.into(),
                    label: "Cota c (cm)".into(),
                    default: String::new(),
                }))
                .with_row(DialogRow::single(DialogControl::Choice {
                    id: ID_GANCHO_INICIO.into(),
                    label: "Gancho no início".into(),
                    options: angulos.clone(),
                    default_index: 0,
                }))
                .with_row(DialogRow::single(DialogControl::Choice {
                    id: ID_GANCHO_FIM.into(),
                    label: "Gancho no fim".into(),
                    options: angulos,
                    default_index: 0,
                }))
                .with_row(DialogRow::single(DialogControl::Text {
                    id: ID_COBRIMENTO.into(),
                    label: "Cobrimento (cm)".into(),
                    default: PADRAO_COBRIMENTO.into(),
                }))
                .with_row(DialogRow::single(DialogControl::Text {
                    id: ID_PECA.into(),
                    label: "Comprimento da peça (m); vazio = uma barra só".into(),
                    default: String::new(),
                }))
                .with_row(DialogRow::single(DialogControl::Text {
                    id: ID_ESPACAMENTO.into(),
                    label: "Espaçamento máximo (cm)".into(),
                    default: PADRAO_ESPACAMENTO.into(),
                }))
                .with_row(DialogRow::single(DialogControl::Text {
                    id: ID_QUANTIDADE.into(),
                    label: "Quantidade (se preenchida, vale no lugar do espaçamento)".into(),
                    default: String::new(),
                }))
                .with_row(DialogRow::single(DialogControl::InfoText {
                    text: "Por cotas: Reta usa a; L usa a e b; U usa a, b e c; Estribo usa a e b. No contorno: os lados saem da polilinha; a (e b no L, c no U) é a cota da ponta, e vazia ou 0 leva a ponta até o cobrimento. Estribo usa o gancho do início nas duas pontas. Cotas externas. A ponta do gancho é a mínima da NBR 6118.".into(),
                    align_h: None,
                })),
        )
    }

    fn on_dialog_response(&mut self, response: DialogResponse) -> CommandStep {
        match response {
            DialogResponse::Submitted(mapa) => {
                guardar_em(
                    Instant::now(),
                    Pedido {
                        escolhas: escolhas_de(&mapa),
                        ponto: None,
                        alvo: None,
                    },
                );
                CommandStep::Dispatch(COMANDO_INSERIR.into())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

/// Passo 2: pede o ponto de inserção. A receita é validada antes: com erro, a mensagem sai e nada mais.
///
/// O pedido vem dentro do comando, e não pelo `PENDENTE`: o prazo (`VALIDADE_PEDIDO`) cobre só o salto entre
/// comandos. A espera do usuário pelo clique não conta, porque o clique guarda o pedido com a hora dele.
struct InserirBarra {
    pedido: Pedido,
}

impl InteractiveCommand for InserirBarra {
    fn prompt(&self) -> String {
        "TRS_BARRA: ponto de inserção (ponta externa do 1º lado, sobre o eixo da barra)".into()
    }

    fn on_point(&mut self, pt: [f64; 3]) -> CommandStep {
        let mut pedido = self.pedido.clone();
        pedido.ponto = Some(pt);
        guardar_em(Instant::now(), pedido);
        CommandStep::Dispatch(COMANDO_EXECUTAR.into())
    }
}

/// Passo 2 do modo no contorno: pede o clique num lado da polilinha. Clique no vazio não cancela: pede de novo.
/// Como o `InserirBarra`, leva o pedido dentro do comando; o clique no lado guarda o pedido com a hora do clique.
struct PegarLado {
    pedido: Pedido,
}

impl InteractiveCommand for PegarLado {
    fn prompt(&self) -> String {
        "TRS_BARRA: clique num lado do contorno (polilinha fechada)".into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::NeedPoint
    }

    fn needs_object_pick(&self) -> bool {
        true
    }

    fn on_object_pick(&mut self, handle: Handle, pt: [f64; 3]) -> CommandStep {
        let mut pedido = self.pedido.clone();
        pedido.alvo = Some((handle, pt));
        guardar_em(Instant::now(), pedido);
        CommandStep::Dispatch(COMANDO_EXECUTAR.into())
    }
}

/// Abre `TRS_BARRA`: a janela de formato.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    host.start_interactive(Box::new(JanelaBarra));
}

/// Passo `TRS_BARRA_INSERIR`: valida o pedido guardado pela janela e, se a receita serve, pede o ponto
/// (por cotas) ou o clique no lado (no contorno).
pub(crate) fn despachar_inserir(host: &mut dyn HostApi) {
    despachar_inserir_em(host, consumir(), Instant::now());
}

fn despachar_inserir_em(
    host: &mut dyn HostApi,
    guardado: Option<(Instant, Pedido)>,
    agora: Instant,
) {
    let Some((instante, pedido)) = guardado else {
        host.push_error(&format!("{COMANDO_INSERIR} é interno; use {COMANDO}"));
        return;
    };
    if vencido(instante, agora) {
        host.push_error(&format!(
            "o pedido de {COMANDO} venceu; rode {COMANDO} de novo"
        ));
        return;
    }
    let modo = pedido.escolhas.modo;
    // No contorno, a receita depende da polilinha: aqui só o que não depende dela.
    let validacao = match modo {
        Modo::PorCotas => montar(&pedido.escolhas).map(|_| ()),
        Modo::NoContorno => validar_sem_contorno(&pedido.escolhas),
    };
    if let Err(motivo) = validacao {
        host.push_error(&motivo);
        return;
    }
    // O pedido segue dentro do comando de clique (não fica no PENDENTE à espera do usuário).
    match modo {
        Modo::PorCotas => host.start_interactive(Box::new(InserirBarra { pedido })),
        Modo::NoContorno => host.start_interactive(Box::new(PegarLado { pedido })),
    }
}

/// Passo `TRS_BARRA_EXECUTAR`: desenha a barra com o pedido guardado.
pub(crate) fn executar(host: &mut dyn HostApi) {
    executar_com(host, consumir(), Instant::now());
}

fn executar_com(host: &mut dyn HostApi, guardado: Option<(Instant, Pedido)>, agora: Instant) {
    let Some((instante, pedido)) = guardado else {
        host.push_error(&format!("{COMANDO_EXECUTAR} é interno; use {COMANDO}"));
        return;
    };
    if vencido(instante, agora) {
        host.push_error(&format!(
            "o pedido de {COMANDO} venceu; rode {COMANDO} de novo"
        ));
        return;
    }
    let incompleto = format!("{COMANDO}: pedido incompleto; rode {COMANDO} de novo");
    match pedido.escolhas.modo {
        Modo::PorCotas => match pedido.ponto {
            Some(ponto) => desenhar(host, &pedido.escolhas, ponto),
            None => host.push_error(&incompleto),
        },
        Modo::NoContorno => match pedido.alvo {
            Some((handle, pt)) => desenhar_no_contorno(host, &pedido.escolhas, handle, pt),
            None => host.push_error(&incompleto),
        },
    }
}

/// Lê os campos da janela. Choice pelo índice: ausente ou de tipo errado vale o padrão da janela. Cota em texto:
/// só é lida e validada se o formato a usa (cota que sobra não é lida).
fn escolhas_de(mapa: &HashMap<String, DialogValue>) -> Escolhas {
    let formato = indice_de(mapa, ID_FORMATO)
        .and_then(|i| FORMATOS.get(i).copied())
        .unwrap_or(PADRAO_FORMATO);
    let modo = modo_de(mapa);
    let (peca, erro_peca) = match peca_de(mapa) {
        Ok(peca) => (peca, None),
        Err(motivo) => (None, Some(motivo)),
    };
    // Cotas, pontas e cobrimento do contorno: só o modo que os usa lê cada um.
    let (a, b, c, erro_cotas, pontas, cobrimento_contorno, erro_cobrimento) = match modo {
        Modo::PorCotas => {
            let usadas = letras_usadas(formato);
            let a = cota_de(mapa, ID_A, usadas);
            let b = cota_de(mapa, ID_B, usadas);
            let c = cota_de(mapa, ID_C, usadas);
            let erro = [&a, &b, &c]
                .into_iter()
                .find_map(|r| r.as_ref().err().cloned());
            (
                a.unwrap_or(0.0),
                b.unwrap_or(0.0),
                c.unwrap_or(0.0),
                erro,
                (None, None),
                0.0,
                None,
            )
        }
        Modo::NoContorno => {
            let (pontas, erro_pontas) = match pontas_de(mapa, formato) {
                Ok(pontas) => (pontas, None),
                Err(motivo) => ((None, None), Some(motivo)),
            };
            let (cobrimento, erro_cobrimento) = match cobrimento_de(mapa) {
                Ok(cobrimento) => (cobrimento, None),
                Err(motivo) => (0.0, Some(motivo)),
            };
            (
                0.0,
                0.0,
                0.0,
                erro_pontas,
                pontas,
                cobrimento,
                erro_cobrimento,
            )
        }
    };
    let erro_cota = erro_cotas.or(erro_peca).or(erro_cobrimento);
    Escolhas {
        modo,
        formato,
        aco: indice_de(mapa, ID_ACO)
            .and_then(|i| ACOS.get(i).copied())
            .unwrap_or(PADRAO_ACO),
        bitola: indice_de(mapa, ID_BITOLA)
            .and_then(|i| Bitola::TODAS.get(i).copied())
            .unwrap_or(PADRAO_BITOLA),
        a,
        b,
        c,
        erro_cota,
        gancho_inicio: indice_de(mapa, ID_GANCHO_INICIO)
            .and_then(|i| ANGULOS.get(i).copied())
            .flatten(),
        gancho_fim: indice_de(mapa, ID_GANCHO_FIM)
            .and_then(|i| ANGULOS.get(i).copied())
            .flatten(),
        peca,
        pontas,
        cobrimento_contorno,
    }
}

/// Modo da janela: «Por cotas» só com o índice 1; ausente, de tipo errado ou outro índice é «No contorno».
fn modo_de(mapa: &HashMap<String, DialogValue>) -> Modo {
    match indice_de(mapa, ID_MODO) {
        Some(INDICE_POR_COTAS) => Modo::PorCotas,
        _ => Modo::NoContorno,
    }
}

/// Pontas do modo no contorno (mapa das pontas): Reta = (a, —); L = (a, b); U = (a, c); Estribo = (—, —).
/// A cota que não entra no mapa (a do U, por exemplo) não é lida nem validada.
fn pontas_de(
    mapa: &HashMap<String, DialogValue>,
    formato: Formato,
) -> Result<(Option<f64>, Option<f64>), String> {
    match formato {
        Formato::Reta => Ok((cota_ponta_de(mapa, ID_A)?, None)),
        Formato::L => Ok((cota_ponta_de(mapa, ID_A)?, cota_ponta_de(mapa, ID_B)?)),
        Formato::U => Ok((cota_ponta_de(mapa, ID_A)?, cota_ponta_de(mapa, ID_C)?)),
        Formato::Estribo => Ok((None, None)),
    }
}

/// Cota de ponta: vazia (ou só espaços) e 0 valem `None` (ponta no cobrimento); negativa é o erro de cotas; texto
/// que não é número dá o mesmo erro de cota do modo por cotas.
fn cota_ponta_de(mapa: &HashMap<String, DialogValue>, id: &str) -> Result<Option<f64>, String> {
    let texto = texto_de(mapa, id);
    if texto.trim().is_empty() {
        return Ok(None);
    }
    let valor = numero_cota(&texto).ok_or_else(|| {
        format!(
            "TRS_BARRA: \"Cota {id} (cm)\" não é um número: «{}»",
            texto.trim()
        )
    })?;
    if valor < 0.0 {
        return Err(COTAS_INVALIDAS.to_owned());
    }
    if valor <= tol::COMPRIMENTO {
        return Ok(None);
    }
    Ok(Some(valor))
}

/// Cobrimento do modo no contorno (lido com ou sem peça). Vazio vale 0, que a validação recusa depois.
fn cobrimento_de(mapa: &HashMap<String, DialogValue>) -> Result<f64, String> {
    let texto = texto_de(mapa, ID_COBRIMENTO);
    if texto.trim().is_empty() {
        return Ok(0.0);
    }
    numero_campo(&texto, "Cobrimento")
}

/// Peça e distribuição da janela. Campo «peça» vazio = sem peça: cobrimento, espaçamento e quantidade não são
/// lidos. Com peça, o cobrimento é lido e validado; a quantidade, se preenchida, vale no lugar do espaçamento.
fn peca_de(mapa: &HashMap<String, DialogValue>) -> Result<Option<Peca>, String> {
    let texto_peca = texto_de(mapa, ID_PECA);
    if texto_peca.trim().is_empty() {
        return Ok(None);
    }
    let peca_m = numero_campo(&texto_peca, "Comprimento da peça")?;
    let cobrimento_cm = numero_campo(&texto_de(mapa, ID_COBRIMENTO), "Cobrimento")?;
    if cobrimento_cm < 0.0 {
        return Err("TRS_BARRA: \"Cobrimento\" não pode ser negativo".to_owned());
    }
    let texto_quantidade = texto_de(mapa, ID_QUANTIDADE);
    let regra = if texto_quantidade.trim().is_empty() {
        let espacamento = numero_campo(&texto_de(mapa, ID_ESPACAMENTO), "Espaçamento máximo")?;
        if espacamento <= 0.0 {
            return Err("TRS_BARRA: \"Espaçamento máximo\" deve ser maior que zero".to_owned());
        }
        RegraDistribuicao::Espacamento(espacamento)
    } else {
        let quantidade = texto_quantidade
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|n| *n >= 1)
            .ok_or_else(|| {
                "TRS_BARRA: \"Quantidade\" deve ser um número inteiro maior que zero".to_owned()
            })?;
        RegraDistribuicao::Quantidade(quantidade)
    };
    Ok(Some(Peca {
        peca_m,
        cobrimento_cm,
        regra,
    }))
}

/// Número de um campo da janela, com o nome do campo na mensagem.
fn numero_campo(texto: &str, nome: &str) -> Result<f64, String> {
    numero_cota(texto).ok_or_else(|| format!("TRS_BARRA: \"{nome}\" não é um número"))
}

/// Cotas que cada formato usa (ids dos campos).
fn letras_usadas(formato: Formato) -> &'static [&'static str] {
    match formato {
        Formato::Reta => &[ID_A],
        Formato::L | Formato::Estribo => &[ID_A, ID_B],
        Formato::U => &[ID_A, ID_B, ID_C],
    }
}

/// Índice de um Choice; `None` se o campo falta ou não é Choice.
fn indice_de(mapa: &HashMap<String, DialogValue>, id: &str) -> Option<usize> {
    match mapa.get(id) {
        Some(DialogValue::Choice { index, .. }) => Some(*index),
        _ => None,
    }
}

/// Cota digitada: se o formato não a usa, não é lida (vale 0); se usa e não é número, é erro com o nome do campo.
fn cota_de(mapa: &HashMap<String, DialogValue>, id: &str, usadas: &[&str]) -> Result<f64, String> {
    if !usadas.contains(&id) {
        return Ok(0.0);
    }
    let texto = texto_de(mapa, id);
    numero_cota(&texto).ok_or_else(|| {
        format!(
            "TRS_BARRA: \"Cota {id} (cm)\" não é um número: «{}»",
            texto.trim()
        )
    })
}

/// Texto da janela: o texto cru, como o corte lê. Campo ausente ou de outro tipo vira vazio (e não é número).
fn texto_de(mapa: &HashMap<String, DialogValue>, id: &str) -> String {
    match mapa.get(id) {
        Some(DialogValue::Text(s)) => s.clone(),
        _ => String::new(),
    }
}

/// Número com vírgula ou ponto, espaços nas pontas; finito. Cópia de `armadura_corte::numero_campo`, que é privada.
fn numero_cota(texto: &str) -> Option<f64> {
    texto
        .trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
}

pub(crate) fn gancho(angulo: AnguloGancho, bitola: Bitola, uso: UsoDobra) -> Gancho {
    Gancho {
        desvio_rad: angulo.radianos(),
        ponta_cm: formato::ponta_gancho_cm(bitola, uso, angulo),
    }
}

/// Mensagem de um erro do motor. Ele só sai de `raio_eixo_cm` (pino) e de `eixo_plano`/`polilinha_3d`.
pub(crate) fn mensagem_erro(erro: ErroFormato, aco: Aco, bitola: Bitola) -> String {
    match erro {
        ErroFormato::TrechoCurto { indice } => format!(
            "{COMANDO}: a cota não comporta a dobra (trecho {} do eixo ficaria negativo); aumente a cota ou reduza a bitola",
            indice.saturating_add(1)
        ),
        ErroFormato::SemPinoNaNorma => format!(
            "{COMANDO}: a NBR 6118 não dá pino de estribo para {} Ø{}",
            aco.nome(),
            bitola.diametro_mm()
        ),
        ErroFormato::ReceitaInvalida => {
            format!("{COMANDO}: cotas inválidas (use valores maiores que zero)")
        }
    }
}

/// Monta e confere a receita pelo motor. Sem erro, devolve o eixo e o que a mensagem precisa.
pub(crate) fn montar(e: &Escolhas) -> Result<Montagem, String> {
    if let Some(motivo) = &e.erro_cota {
        return Err(motivo.clone());
    }
    let uso = if e.formato == Formato::Estribo {
        UsoDobra::Estribo
    } else {
        UsoDobra::Barra
    };
    let (mut receita, ganchos) = match e.formato {
        Formato::Reta => (Receita::reta(e.a), (e.gancho_inicio, e.gancho_fim)),
        Formato::L => (Receita::l(e.a, e.b), (e.gancho_inicio, e.gancho_fim)),
        Formato::U => (Receita::u(e.a, e.b, e.c), (e.gancho_inicio, e.gancho_fim)),
        Formato::Estribo => {
            let angulo = e
                .gancho_inicio
                .ok_or_else(|| ESTRIBO_SEM_GANCHO.to_owned())?;
            (
                Receita::estribo(e.a, e.b, gancho(angulo, e.bitola, uso)),
                (Some(angulo), Some(angulo)),
            )
        }
    };
    if e.formato != Formato::Estribo {
        receita.gancho_inicio = ganchos.0.map(|g| gancho(g, e.bitola, uso));
        receita.gancho_fim = ganchos.1.map(|g| gancho(g, e.bitola, uso));
    }
    let raio = formato::raio_eixo_cm(e.bitola, e.aco, uso)
        .map_err(|erro| mensagem_erro(erro, e.aco, e.bitola))?;
    let eixo = formato::eixo_plano(&receita, raio, e.bitola.diametro_cm())
        .map_err(|erro| mensagem_erro(erro, e.aco, e.bitola))?;
    let cotas_usadas = match e.formato {
        Formato::Reta => vec![e.a],
        Formato::L | Formato::Estribo => vec![e.a, e.b],
        Formato::U => vec![e.a, e.b, e.c],
    };
    let (distribuicao, cobrimento_cm) = distribuicao_de(e)?;
    Ok(Montagem {
        comprimento_cm: eixo.comprimento_cm,
        cotas_usadas,
        ganchos,
        receita,
        uso,
        distribuicao,
        cobrimento_cm,
    })
}

/// Distribuição das barras pela biblioteca (`distribuir`). Sem peça, uma barra só.
fn distribuicao_de(e: &Escolhas) -> Result<(Distribuicao, f64), String> {
    let Some(peca) = e.peca else {
        return Ok((Distribuicao::unica(), 0.0));
    };
    distribuir(
        peca.peca_m * 100.0,
        peca.cobrimento_cm,
        e.bitola.diametro_cm(),
        peca.regra,
    )
    .map(|distribuicao| (distribuicao, peca.cobrimento_cm))
    .map_err(|erro| mensagem_distribuicao(erro, peca))
}

/// Mensagem de um erro da distribuição. `NaoCabe` é a peça curta demais; o resto, na prática, é o limite de barras
/// (espaçamento e cobrimento já foram conferidos na janela).
fn mensagem_distribuicao(erro: ErroEncosto, peca: Peca) -> String {
    match erro {
        ErroEncosto::NaoCabe => format!(
            "{COMANDO}: a peça de {} m não comporta uma barra com cobrimento de {} cm",
            cota_texto(peca.peca_m),
            cota_texto(peca.cobrimento_cm)
        ),
        ErroEncosto::ValorInvalido => format!("{COMANDO}: mais de 10 000 barras num conjunto"),
        outro => format!("{COMANDO}: {outro}"),
    }
}

/// Validação do modo no contorno, sem a polilinha: cotas e cobrimento, peça e distribuição. Os ganchos, o raio e
/// os trechos dependem do contorno e só são conferidos no clique.
pub(crate) fn validar_sem_contorno(e: &Escolhas) -> Result<(), String> {
    if let Some(motivo) = &e.erro_cota {
        return Err(motivo.clone());
    }
    if e.formato == Formato::Estribo && e.gancho_inicio.is_none() {
        return Err(ESTRIBO_SEM_GANCHO.to_owned());
    }
    if e.cobrimento_contorno <= 0.0 {
        return Err(COBRIMENTO_ZERO.to_owned());
    }
    distribuicao_de(e).map(|_| ())
}

/// Ganchos efetivos nas duas pontas: no estribo, as duas usam o gancho do início.
pub(crate) fn ganchos_de(
    e: &Escolhas,
) -> Result<(Option<AnguloGancho>, Option<AnguloGancho>), String> {
    if e.formato == Formato::Estribo {
        let angulo = e
            .gancho_inicio
            .ok_or_else(|| ESTRIBO_SEM_GANCHO.to_owned())?;
        return Ok((Some(angulo), Some(angulo)));
    }
    Ok((e.gancho_inicio, e.gancho_fim))
}

/// Desenho por cotas: monta a receita pelo motor e segue para o desenho comum, no ponto de inserção.
fn desenhar(host: &mut dyn HostApi, e: &Escolhas, ponto: [f64; 3]) {
    match montar(e) {
        Ok(montagem) => desenhar_montagem(host, e, &montagem, ponto, EIXO_X, EIXO_Y, None),
        Err(motivo) => host.push_error(&motivo),
    }
}

/// Desenho no contorno: o clique diz qual lado; a polilinha clicada dá o contorno e a elevação. Se a entidade
/// não existe mais, ou não é polilinha fechada de lados retos, sai a mensagem e nada é criado.
fn desenhar_no_contorno(host: &mut dyn HostApi, e: &Escolhas, handle: Handle, pt: [f64; 3]) {
    let lido = match host.document().get_entity(handle) {
        Some(entidade) => barra_contorno::contorno_cm(entidade),
        None => Err("TRS_BARRA: o contorno clicado não existe mais".to_owned()),
    };
    let (contorno, elevacao_m) = match lido {
        Ok(lido) => lido,
        Err(motivo) => {
            host.push_error(&motivo);
            return;
        }
    };
    let [x, y, _] = pt;
    let lancamento: Lancamento = match barra_contorno::lancar(&contorno, elevacao_m, [x, y], e) {
        Ok(lancamento) => lancamento,
        Err(motivo) => {
            host.push_error(&motivo);
            return;
        }
    };
    let distribuicao = match distribuicao_de(e) {
        Ok((distribuicao, _)) => distribuicao,
        Err(motivo) => {
            host.push_error(&motivo);
            return;
        }
    };
    let montagem = Montagem {
        comprimento_cm: lancamento.comprimento_cm,
        cotas_usadas: lancamento.cotas.clone(),
        ganchos: ganchos_de(e).unwrap_or_default(),
        receita: lancamento.receita.clone(),
        uso: lancamento.uso,
        distribuicao,
        cobrimento_cm: e.cobrimento_contorno,
    };
    let aviso = barra_contorno::aviso_folga(lancamento.folga_cm, e.cobrimento_contorno);
    desenhar_montagem(
        host,
        e,
        &montagem,
        lancamento.origem_m,
        lancamento.eixo_x,
        lancamento.eixo_y,
        aviso,
    );
}

/// Desenha o conjunto: uma `Polyline3D` por barra (na camada da bitola, com o carimbo `CONJUNTO`) e o registro
/// de conjuntos, num só grupo de desfazer. Se o desenho recusar alguma barra, ou o registro não gravar, as barras
/// já criadas saem de novo: nada fica pela metade. Os dois modos passam por aqui; o `aviso` (folga) sai depois
/// da mensagem final e não impede o lançamento.
fn desenhar_montagem(
    host: &mut dyn HostApi,
    e: &Escolhas,
    montagem: &Montagem,
    origem_m: [f64; 3],
    eixo_x: [f64; 3],
    eixo_y: [f64; 3],
    aviso: Option<String>,
) {
    let lista = match conjunto_dwg::lista_do_desenho(host) {
        Ok(lista) => lista.unwrap_or_default(),
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}; nada foi criado"));
            return;
        }
    };
    let mut registro = match conjunto_dwg::ler_registro(host) {
        Ok(registro) => registro,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}; nada foi criado"));
            return;
        }
    };
    let novo = NovoConjunto {
        aco: e.aco,
        bitola: e.bitola,
        uso: montagem.uso,
        receita: montagem.receita.clone(),
        origem_m,
        eixo_x,
        eixo_y,
        distribuicao: montagem.distribuicao,
        cobrimento_cm: montagem.cobrimento_cm,
    };
    let (id, pos) = match registro.inserir(&lista, novo) {
        Ok(par) => par,
        Err(erro) => {
            host.push_error(&format!("{COMANDO}: {erro}"));
            return;
        }
    };
    let eixos = match eixos_do_conjunto(&registro, id) {
        Ok(eixos) => eixos,
        Err(motivo) => {
            host.push_error(&motivo);
            return;
        }
    };
    let camada = camada_bitola(e.bitola.diametro_mm() / 1000.0);
    let entidades: Vec<EntityType> = eixos
        .iter()
        .map(|pontos| {
            let vertices: Vec<Vector3> = pontos
                .iter()
                .map(|&[x, y, z]| Vector3::new(x, y, z))
                .collect();
            let mut entidade = EntityType::Polyline3D(Polyline3D::from_points(vertices));
            entidade.common_mut().layer = camada.clone();
            entidade
                .common_mut()
                .extended_data
                .add_record(conjunto_dwg::carimbo_conjunto(id));
            entidade
        })
        .collect();
    let total = entidades.len();

    host.begin_undo_group(ROTULO_DESFAZER);
    // As barras vêm antes do registro: se a base recusar alguma, o registro não é tocado.
    let criadas = criar_em_lotes(host, entidades);
    let erro = if criadas != total {
        let ficaram = apagar_do_conjunto(host, id);
        Some(com_ficaram(mensagem_recusa(total, criadas), ficaram))
    } else {
        match conjunto_dwg::gravar_registro(host, &registro) {
            Ok(()) => None,
            Err(motivo) => {
                let ficaram = apagar_do_conjunto(host, id);
                Some(com_ficaram(motivo, ficaram))
            }
        }
    };
    host.end_undo_group();
    if criadas > 0 {
        host.set_dirty();
    }
    if let Some(motivo) = erro {
        host.push_error(&format!("{COMANDO}: {motivo}"));
        return;
    }
    host.push_info(&mensagem_final(e, montagem, pos));
    if let Some(aviso) = aviso {
        host.push_info(&aviso);
    }
}

/// Eixos 3D (m) de cada barra do conjunto `id`, recalculados da receita do registro.
fn eixos_do_conjunto(registro: &RegistroConjuntos, id: u32) -> Result<Vec<Vec<[f64; 3]>>, String> {
    let conjunto = registro
        .conjuntos
        .iter()
        .find(|c| c.id == id)
        .ok_or_else(|| format!("{COMANDO}: conjunto {id} não está no registro"))?;
    conjunto
        .eixos_m(conjunto_dwg::PASSO_GRAUS.to_radians())
        .map_err(|erro| format!("{COMANDO}: {erro}"))
}

/// Apaga do desenho as barras do conjunto `id` (retrocesso de uma criação ou gravação que falhou). Devolve quantas
/// barras ficaram, que a base recusou apagar.
fn apagar_do_conjunto(host: &mut dyn HostApi, id: u32) -> usize {
    let alvo = conjunto_dwg::handles_dos_conjuntos(host, &[id]);
    conjunto_dwg::apagar_entidades(host, &alvo).recusou
}

/// Acrescenta ao erro, quando o retrocesso não apagou tudo, quantas barras ficaram no desenho sem conjunto.
fn com_ficaram(motivo: String, ficaram: usize) -> String {
    if ficaram == 0 {
        motivo
    } else {
        format!("{motivo}; {ficaram} barra(s) ficaram no desenho sem conjunto: apague-as à mão")
    }
}

/// Mensagem de criação que a base recusou: uma barra, ou quantas faltaram.
fn mensagem_recusa(total: usize, criadas: usize) -> String {
    if total == 1 {
        "o desenho recusou a barra".to_owned()
    } else {
        format!(
            "o desenho recusou {} de {} barras",
            total.saturating_sub(criadas),
            total
        )
    }
}

/// Número com vírgula decimal, como as outras mensagens do plugin.
fn decimal(valor: f64, casas: usize) -> String {
    format!("{valor:.casas$}").replace('.', ",")
}

/// Cota na mensagem: até 2 casas, sem zeros à direita, com vírgula (56 → «56», 56,5 → «56,5», 394,25 → «394,25»).
pub(crate) fn cota_texto(valor: f64) -> String {
    let duas = format!("{valor:.2}");
    let aparada = if duas.contains('.') {
        duas.trim_end_matches('0').trim_end_matches('.')
    } else {
        duas.as_str()
    };
    aparada.replace('.', ",")
}

/// Mensagem final: N da posição, número de barras, formato, bitola, aço, cotas, C, corte, passo (com mais de uma
/// barra) e massa total.
fn mensagem_final(e: &Escolhas, m: &Montagem, pos: u32) -> String {
    let cotas = m
        .cotas_usadas
        .iter()
        .map(|c| cota_texto(*c))
        .collect::<Vec<String>>()
        .join(" × ");
    let c = m.comprimento_cm;
    let n = m.distribuicao.n;
    let massa = f64::from(n) * c / 100.0 * e.bitola.massa_nominal_kg_m();
    // O aviso decide pelo corte (cm inteiro arredondado), como a lista de ferros.
    let acima = if excede_comprimento_padrao(c.round() as u32) {
        " (acima de 12 m)"
    } else {
        ""
    };
    let passo = if n > 1 {
        format!(", a cada {} cm", decimal(m.distribuicao.passo_cm, 1))
    } else {
        String::new()
    };
    format!(
        "{COMANDO}: N{pos}, {n} × {} Ø{} {}, cotas {cotas} cm, C = {} cm (corte {} cm){passo}, {} kg{acima}",
        e.formato.nome(),
        e.bitola.diametro_mm(),
        e.aco.nome(),
        decimal(c, 2),
        decimal(c.round(), 0),
        decimal(massa, 2),
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use std::time::Duration;

    use crate::canal_escrita::APP_XDATA;
    use ocs_plugin_api::host::XDataValue;

    use super::*;
    use crate::teste_host::FakeHost;

    /// `PENDENTE` é estado global: os testes que o usam rodam um de cada vez.
    static TRAVA_PENDENTE: Mutex<()> = Mutex::new(());

    fn trava() -> std::sync::MutexGuard<'static, ()> {
        TRAVA_PENDENTE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn perto(x: f64, y: f64, tol: f64) -> bool {
        (x - y).abs() <= tol
    }

    #[allow(clippy::too_many_arguments)]
    fn esc(
        formato: Formato,
        aco: Aco,
        bitola: Bitola,
        a: f64,
        b: f64,
        c: f64,
        ini: Option<AnguloGancho>,
        fim: Option<AnguloGancho>,
    ) -> Escolhas {
        Escolhas {
            modo: Modo::PorCotas,
            formato,
            aco,
            bitola,
            a,
            b,
            c,
            erro_cota: None,
            gancho_inicio: ini,
            gancho_fim: fim,
            peca: None,
            pontas: (None, None),
            cobrimento_contorno: 0.0,
        }
    }

    pub(super) fn u_n96() -> Escolhas {
        esc(
            Formato::U,
            Aco::CA50,
            Bitola::D12_5,
            56.0,
            394.0,
            56.0,
            None,
            None,
        )
    }

    fn pedido(e: Escolhas, ponto: Option<[f64; 3]>) -> Option<(Instant, Pedido)> {
        Some((
            Instant::now(),
            Pedido {
                escolhas: e,
                ponto,
                alvo: None,
            },
        ))
    }

    /// Uma barra 3D do desenho, com o que o teste confere.
    struct Barra {
        camada: String,
        vertices: Vec<[f64; 3]>,
        xdata: Vec<XDataValue>,
    }

    fn barras(host: &FakeHost) -> Vec<Barra> {
        host.doc
            .entities()
            .filter_map(|e| {
                let EntityType::Polyline3D(p) = e else {
                    return None;
                };
                let r = host.read_record(e.common().handle, APP_XDATA)?;
                if !matches!(r.values.first(), Some(XDataValue::String(c)) if c == conjunto_dwg::CLASSE_CONJUNTO) {
                    return None;
                }
                Some(Barra {
                    camada: e.common().layer.clone(),
                    vertices: p
                        .vertices
                        .iter()
                        .map(|v| [v.position.x, v.position.y, v.position.z])
                        .collect(),
                    xdata: r.values.clone(),
                })
            })
            .collect()
    }

    fn desenha(host: &mut FakeHost, e: Escolhas) {
        executar_com(host, pedido(e, Some([10.0, 20.0, 0.0])), Instant::now());
    }

    // ---- montagem pura ----

    #[test]
    fn u_n96_tem_comprimento_e_mensagem_do_protótipo() {
        let m = montar(&u_n96()).expect("receita válida");
        assert!(
            perto(m.comprimento_cm, 500.2809724509617, 1e-6),
            "{}",
            m.comprimento_cm
        );
        assert_eq!(m.cotas_usadas, vec![56.0, 394.0, 56.0]);
    }

    #[test]
    fn l_com_gancho_135_no_fim_tem_27_vertices_e_c_do_d19() {
        let e = esc(
            Formato::L,
            Aco::CA50,
            Bitola::D10,
            120.0,
            30.0,
            0.0,
            None,
            Some(AnguloGancho::G135),
        );
        let m = montar(&e).expect("L com gancho");
        assert!(
            perto(m.comprimento_cm, 155.280972451, 1e-6),
            "{}",
            m.comprimento_cm
        );
        assert_eq!(m.ganchos, (None, Some(AnguloGancho::G135)));
        let mut host = FakeHost::default();
        desenha(&mut host, e);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(barras(&host)[0].vertices.len(), 27);
        assert!(
            host.infos[0].contains("C = 155,28 cm (corte 155 cm)"),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn reta_com_ganchos_180_tem_40_vertices_e_c_do_d11() {
        let e = esc(
            Formato::Reta,
            Aco::CA50,
            Bitola::D12_5,
            300.0,
            0.0,
            0.0,
            Some(AnguloGancho::G180),
            Some(AnguloGancho::G180),
        );
        let m = montar(&e).expect("reta");
        assert!(
            perto(m.comprimento_cm, 319.8119449019234, 1e-6),
            "{}",
            m.comprimento_cm
        );
        let mut host = FakeHost::default();
        desenha(&mut host, e);
        assert_eq!(barras(&host)[0].vertices.len(), 40);
    }

    #[test]
    fn estribo_135_tem_c_do_d13_e_gancho_do_fim_nao_muda_nada() {
        let sem_fim = esc(
            Formato::Estribo,
            Aco::CA50,
            Bitola::D8,
            20.0,
            50.0,
            0.0,
            Some(AnguloGancho::G135),
            None,
        );
        let com_fim = esc(
            Formato::Estribo,
            Aco::CA50,
            Bitola::D8,
            20.0,
            50.0,
            0.0,
            Some(AnguloGancho::G135),
            Some(AnguloGancho::G90),
        );
        let m = montar(&sem_fim).expect("estribo");
        assert!(
            perto(m.comprimento_cm, 149.079644737231, 1e-6),
            "{}",
            m.comprimento_cm
        );
        assert_eq!(
            m.ganchos,
            (Some(AnguloGancho::G135), Some(AnguloGancho::G135))
        );
        let mut h1 = FakeHost::default();
        desenha(&mut h1, sem_fim);
        let mut h2 = FakeHost::default();
        desenha(&mut h2, com_fim);
        let (b1, b2) = (barras(&h1), barras(&h2));
        assert_eq!(b1[0].vertices.len(), 62);
        assert_eq!(b1[0].vertices, b2[0].vertices);
        assert!(h2.infos[0].contains("Estribo Ø8 CA-50"), "{:?}", h2.infos);
    }

    #[test]
    fn estribo_sem_gancho_inicio_da_erro_e_nao_pede_ponto() {
        let _t = trava();
        consumir();
        let e = esc(
            Formato::Estribo,
            Aco::CA50,
            Bitola::D8,
            20.0,
            50.0,
            0.0,
            None,
            Some(AnguloGancho::G90),
        );
        assert_eq!(montar(&e).err().as_deref(), Some(ESTRIBO_SEM_GANCHO));
        let mut host = FakeHost::default();
        despachar_inserir_em(&mut host, pedido(e, None), Instant::now());
        assert_eq!(host.erros, vec![ESTRIBO_SEM_GANCHO.to_owned()]);
        assert_eq!(host.janelas, 0);
        assert!(barras(&host).is_empty());
    }

    #[test]
    fn cota_curta_da_erro_do_trecho_e_nao_desenha() {
        let e = esc(
            Formato::U,
            Aco::CA50,
            Bitola::D12_5,
            50.0,
            8.0,
            50.0,
            None,
            None,
        );
        let mut host = FakeHost::default();
        executar_com(&mut host, pedido(e, Some([0.0, 0.0, 0.0])), Instant::now());
        assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
        assert!(
            host.erros[0].starts_with("TRS_BARRA: a cota não comporta a dobra (trecho 2 "),
            "{:?}",
            host.erros
        );
        assert!(barras(&host).is_empty());
    }

    #[test]
    fn sem_pino_da_erro_com_aco_e_bitola() {
        let e = esc(
            Formato::Estribo,
            Aco::CA60,
            Bitola::D12_5,
            20.0,
            50.0,
            0.0,
            Some(AnguloGancho::G135),
            None,
        );
        assert_eq!(
            montar(&e).err().as_deref(),
            Some("TRS_BARRA: a NBR 6118 não dá pino de estribo para CA-60 Ø12.5")
        );
    }

    #[test]
    fn cota_zero_da_erro_de_cotas_invalidas() {
        let e = esc(
            Formato::L,
            Aco::CA50,
            Bitola::D10,
            0.0,
            30.0,
            0.0,
            None,
            None,
        );
        assert_eq!(
            montar(&e).err().as_deref(),
            Some("TRS_BARRA: cotas inválidas (use valores maiores que zero)")
        );
        let mut host = FakeHost::default();
        despachar_inserir_em(&mut host, pedido(e, None), Instant::now());
        assert_eq!(host.erros.len(), 1);
        assert_eq!(host.janelas, 0);
    }

    #[test]
    fn mensagem_erro_cobre_os_tres_erros_do_motor() {
        assert_eq!(
            mensagem_erro(
                ErroFormato::TrechoCurto { indice: 0 },
                Aco::CA50,
                Bitola::D10
            ),
            "TRS_BARRA: a cota não comporta a dobra (trecho 1 do eixo ficaria negativo); aumente a cota ou reduza a bitola"
        );
        assert_eq!(
            mensagem_erro(ErroFormato::SemPinoNaNorma, Aco::CA60, Bitola::D16),
            "TRS_BARRA: a NBR 6118 não dá pino de estribo para CA-60 Ø16"
        );
    }

    #[test]
    fn decimal_usa_virgula_e_as_casas_pedidas() {
        assert_eq!(decimal(500.28097, 2), "500,28");
        assert_eq!(decimal(4.8177, 2), "4,82");
        assert_eq!(decimal(499.5, 0), "500");
        assert_eq!(decimal(56.0, 0), "56");
    }

    #[test]
    fn registro_guarda_a_receita_do_formato_e_os_ganchos() {
        let l = esc(
            Formato::L,
            Aco::CA60,
            Bitola::D8,
            120.0,
            30.0,
            0.0,
            Some(AnguloGancho::G90),
            Some(AnguloGancho::G180),
        );
        let mut host = FakeHost::default();
        desenha(&mut host, l);
        let registro = conjunto_dwg::ler_registro(&host).expect("registro");
        assert_eq!(registro.conjuntos.len(), 1);
        let c = &registro.conjuntos[0];
        // L com gancho nas duas pontas não é «L» pela regra da biblioteca (só o L sem ganchos é).
        assert_eq!(c.formato(), "Livre");
        assert_eq!(c.aco, Aco::CA60);
        assert_eq!(c.bitola, Bitola::D8);
        assert_eq!(c.uso, UsoDobra::Barra);
        assert_eq!(c.receita.cotas_cm, vec![120.0, 30.0]);
        assert!(c.receita.gancho_inicio.is_some());
        assert!(c.receita.gancho_fim.is_some());
    }

    #[test]
    fn exatamente_12_m_nao_ganha_a_observacao() {
        let reta = esc(
            Formato::Reta,
            Aco::CA50,
            Bitola::D10,
            1200.0,
            0.0,
            0.0,
            None,
            None,
        );
        let mut host = FakeHost::default();
        desenha(&mut host, reta);
        assert!(host.infos[0].ends_with("kg"), "{:?}", host.infos);
        assert!(
            host.infos[0].contains("C = 1200,00 cm (corte 1200 cm)"),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn l_leva_a_em_x_e_b_em_y() {
        let mut host = FakeHost::default();
        desenha(
            &mut host,
            esc(
                Formato::L,
                Aco::CA50,
                Bitola::D10,
                120.0,
                30.0,
                0.0,
                None,
                None,
            ),
        );
        let b = barras(&host);
        let (xs, ys): (Vec<f64>, Vec<f64>) = b[0].vertices.iter().map(|v| (v[0], v[1])).unzip();
        let ext = |v: &[f64]| {
            v.iter().copied().fold(f64::NEG_INFINITY, f64::max)
                - v.iter().copied().fold(f64::INFINITY, f64::min)
        };
        assert!(
            ext(&xs) > 1.0,
            "a = 120 cm deve correr em x ({} m)",
            ext(&xs)
        );
        assert!(
            ext(&ys) > 0.2 && ext(&ys) < 0.5,
            "b = 30 cm deve subir em y ({} m)",
            ext(&ys)
        );
    }

    #[test]
    fn janela_le_cada_campo_no_lugar_certo() {
        let mut mapa = HashMap::new();
        mapa.insert(
            ID_MODO.to_owned(),
            DialogValue::Choice {
                index: INDICE_POR_COTAS,
                text: "Por cotas (ponto de inserção)".into(),
            },
        );
        mapa.insert(
            ID_FORMATO.to_owned(),
            DialogValue::Choice {
                index: 2,
                text: "U".into(),
            },
        );
        mapa.insert(
            ID_ACO.to_owned(),
            DialogValue::Choice {
                index: 1,
                text: "CA-60".into(),
            },
        );
        mapa.insert(
            ID_BITOLA.to_owned(),
            DialogValue::Choice {
                index: 2,
                text: "Ø8 mm".into(),
            },
        );
        mapa.insert(ID_A.to_owned(), DialogValue::Text("120".into()));
        mapa.insert(ID_B.to_owned(), DialogValue::Text("30".into()));
        mapa.insert(ID_C.to_owned(), DialogValue::Text("7".into()));
        mapa.insert(
            ID_GANCHO_INICIO.to_owned(),
            DialogValue::Choice {
                index: 2,
                text: "135°".into(),
            },
        );
        mapa.insert(
            ID_GANCHO_FIM.to_owned(),
            DialogValue::Choice {
                index: 3,
                text: "180°".into(),
            },
        );
        assert_eq!(
            escolhas_de(&mapa),
            esc(
                Formato::U,
                Aco::CA60,
                Bitola::D8,
                120.0,
                30.0,
                7.0,
                Some(AnguloGancho::G135),
                Some(AnguloGancho::G180),
            )
        );
    }

    #[test]
    fn acima_de_12_m_ganha_a_observacao() {
        let reta = esc(
            Formato::Reta,
            Aco::CA50,
            Bitola::D10,
            1250.0,
            0.0,
            0.0,
            None,
            None,
        );
        let mut host = FakeHost::default();
        desenha(&mut host, reta);
        assert!(
            host.infos[0].ends_with(" (acima de 12 m)"),
            "{:?}",
            host.infos
        );
        assert_eq!(barras(&host).len(), 1);
    }

    // ---- desenho, XDATA e desfazer ----

    #[test]
    fn u_n96_desenha_uma_polyline_com_os_vertices_do_prototipo() {
        let mut host = FakeHost::default();
        desenha(&mut host, u_n96());
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let b = barras(&host);
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].camada, "ARM_12.5");
        assert_eq!(b[0].vertices.len(), 22);
        let primeiro = b[0].vertices[0];
        let ultimo = b[0].vertices[21];
        assert!(
            perto(primeiro[0], 10.0, 1e-9)
                && perto(primeiro[1], 20.0, 1e-9)
                && perto(primeiro[2], 0.0, 1e-9)
        );
        assert!(
            perto(ultimo[0], 10.0, 1e-9)
                && perto(ultimo[1], 23.9275, 1e-9)
                && perto(ultimo[2], 0.0, 1e-9),
            "{ultimo:?}"
        );
        assert_eq!(host.infos, vec!["TRS_BARRA: N1, 1 × U Ø12.5 CA-50, cotas 56 × 394 × 56 cm, C = 500,28 cm (corte 500 cm), 4,82 kg".to_owned()]);
    }

    #[test]
    fn desfazer_leva_um_grupo_com_rotulo_e_o_xdata() {
        let mut host = FakeHost::default();
        desenha(&mut host, u_n96());
        assert_eq!(
            host.sequencia.first().map(String::as_str),
            Some("begin:TRSul: barra de armadura")
        );
        assert_eq!(host.sequencia.last().map(String::as_str), Some("end"));
        assert_eq!(
            host.sequencia
                .iter()
                .filter(|s| s.starts_with("begin:"))
                .count(),
            1
        );
        let b = barras(&host);
        assert_eq!(
            b[0].xdata,
            vec![
                XDataValue::String("CONJUNTO".into()),
                XDataValue::Integer16(1),
                XDataValue::String("1".into()),
            ]
        );
    }

    #[test]
    fn recusa_do_desenho_vira_erro_e_nao_mensagem_de_sucesso() {
        let mut host = FakeHost {
            recusa_entidades: true,
            ..FakeHost::default()
        };
        desenha(&mut host, u_n96());
        assert_eq!(
            host.erros,
            vec!["TRS_BARRA: o desenho recusou a barra".to_owned()]
        );
        assert!(host.infos.is_empty());
    }

    // ---- passos encadeados e validade ----

    #[test]
    fn internos_sem_pedido_dao_a_mensagem_de_uso() {
        let _t = trava();
        consumir();
        let mut host = FakeHost::default();
        despachar_inserir(&mut host);
        executar(&mut host);
        assert_eq!(
            host.erros,
            vec![
                "TRS_BARRA_INSERIR é interno; use TRS_BARRA".to_owned(),
                "TRS_BARRA_EXECUTAR é interno; use TRS_BARRA".to_owned(),
            ]
        );
        assert!(barras(&host).is_empty());
    }

    #[test]
    fn com_ficaram_so_acrescenta_o_aviso_quando_sobra_barra() {
        // Mutante 24: com uma só barra que ficou, o aviso tem de sair.
        assert_eq!(com_ficaram("erro".to_owned(), 0), "erro");
        assert_eq!(
            com_ficaram("erro".to_owned(), 1),
            "erro; 1 barra(s) ficaram no desenho sem conjunto: apague-as à mão"
        );
    }

    #[test]
    fn pedido_vencido_da_erro_e_nao_desenha() {
        let agora = Instant::now();
        let mut host = FakeHost::default();
        executar_com(
            &mut host,
            pedido(u_n96(), Some([0.0, 0.0, 0.0])),
            agora + Duration::from_secs(11),
        );
        assert_eq!(
            host.erros,
            vec!["o pedido de TRS_BARRA venceu; rode TRS_BARRA de novo".to_owned()]
        );
        assert!(barras(&host).is_empty());
    }

    #[test]
    fn encadeamento_janela_insercao_executar() {
        let _t = trava();
        consumir();
        let mut host = FakeHost::default();
        despachar(&mut host);
        assert_eq!(host.janelas, 1);
        let mut janela = host.janela_aberta.take().expect("janela");
        let mut mapa = HashMap::new();
        mapa.insert(
            ID_MODO.to_owned(),
            DialogValue::Choice {
                index: INDICE_POR_COTAS,
                text: "Por cotas (ponto de inserção)".into(),
            },
        );
        mapa.insert(
            ID_FORMATO.to_owned(),
            DialogValue::Choice {
                index: 2,
                text: "U".into(),
            },
        );
        mapa.insert(
            ID_ACO.to_owned(),
            DialogValue::Choice {
                index: 0,
                text: "CA-50".into(),
            },
        );
        mapa.insert(
            ID_BITOLA.to_owned(),
            DialogValue::Choice {
                index: 4,
                text: "Ø12.5 mm".into(),
            },
        );
        mapa.insert(ID_A.to_owned(), DialogValue::Text("56".into()));
        mapa.insert(ID_B.to_owned(), DialogValue::Text("394".into()));
        mapa.insert(ID_C.to_owned(), DialogValue::Text("56".into()));
        mapa.insert(
            ID_GANCHO_INICIO.to_owned(),
            DialogValue::Choice {
                index: 0,
                text: "Nenhum".into(),
            },
        );
        mapa.insert(
            ID_GANCHO_FIM.to_owned(),
            DialogValue::Choice {
                index: 0,
                text: "Nenhum".into(),
            },
        );
        let passo = janela.on_dialog_response(DialogResponse::Submitted(mapa));
        assert!(matches!(passo, CommandStep::Dispatch(ref c) if c.as_str() == COMANDO_INSERIR));
        despachar_inserir(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(host.janelas, 2);
        let mut ponto = host.janela_aberta.take().expect("ponto");
        let passo = ponto.on_point([10.0, 20.0, 0.0]);
        assert!(matches!(passo, CommandStep::Dispatch(ref c) if c.as_str() == COMANDO_EXECUTAR));
        executar(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(barras(&host).len(), 1);
    }

    #[test]
    fn janela_cancelada_nao_encadeia() {
        let mut janela = JanelaBarra;
        assert!(matches!(
            janela.on_dialog_response(DialogResponse::Cancelled),
            CommandStep::Cancel
        ));
    }

    #[test]
    fn janela_tem_os_treze_controles_e_os_padroes() {
        let def = JanelaBarra.modal_dialog().expect("janela");
        assert_eq!(def.title, "TRSul: barra de armadura");
        let controles: Vec<&DialogControl> =
            def.rows.iter().flat_map(|r| r.controls.iter()).collect();
        assert_eq!(controles.len(), 14, "13 controles e o texto de ajuda");
        let ids: Vec<&str> = controles
            .iter()
            .filter_map(|c| match c {
                DialogControl::Choice { id, .. } | DialogControl::Text { id, .. } => {
                    Some(id.as_str())
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            ids,
            vec![
                "modo",
                "formato",
                "aco",
                "bitola",
                "a",
                "b",
                "c",
                "gancho_inicio",
                "gancho_fim",
                "cobrimento",
                "peca",
                "espacamento",
                "quantidade",
            ]
        );
        match controles[0] {
            DialogControl::Choice {
                options,
                default_index,
                ..
            } => {
                assert_eq!(
                    options,
                    &vec![
                        "No contorno (clicar num lado da polilinha)".to_owned(),
                        "Por cotas (ponto de inserção)".to_owned(),
                    ]
                );
                assert_eq!(*default_index, 0);
            }
            _ => panic!("lançamento deve ser Choice"),
        }
        match controles[1] {
            DialogControl::Choice {
                options,
                default_index,
                ..
            } => {
                let textos: Vec<&str> = options.iter().map(String::as_str).collect();
                assert_eq!(textos, vec!["Reta", "L", "U", "Estribo"]);
                assert_eq!(*default_index, 1);
            }
            _ => panic!("formato deve ser Choice"),
        }
        match controles[3] {
            DialogControl::Choice {
                options,
                default_index,
                ..
            } => {
                assert_eq!(options.len(), 11);
                assert_eq!(options[*default_index], "Ø10 mm");
            }
            _ => panic!("bitola deve ser Choice"),
        }
        match controles[2] {
            DialogControl::Choice {
                options,
                default_index,
                ..
            } => {
                assert_eq!(options, &vec!["CA-50".to_owned(), "CA-60".to_owned()]);
                assert_eq!(*default_index, 0);
            }
            _ => panic!("aço deve ser Choice"),
        }
        // Cotas com padrão vazio (m1 da revisão): no modo no contorno, vazia é a ponta no cobrimento.
        let cotas = [
            (4, "Cota a (cm)", ""),
            (5, "Cota b (cm)", ""),
            (6, "Cota c (cm)", ""),
        ];
        for (indice, rotulo, padrao) in cotas {
            match controles.get(indice) {
                Some(DialogControl::Text { label, default, .. }) => {
                    assert_eq!(label, rotulo);
                    assert_eq!(default, padrao);
                }
                _ => panic!("cota deve ser Text"),
            }
        }
        for indice in [7, 8] {
            match controles.get(indice) {
                Some(DialogControl::Choice {
                    options,
                    default_index,
                    ..
                }) => {
                    let textos: Vec<&str> = options.iter().map(String::as_str).collect();
                    assert_eq!(textos, vec!["Nenhum", "90°", "135°", "180°"]);
                    assert_eq!(*default_index, 0);
                }
                _ => panic!("gancho deve ser Choice"),
            }
        }
    }

    #[test]
    fn vencido_no_passo_de_insercao_da_erro() {
        let agora = Instant::now();
        let mut host = FakeHost::default();
        despachar_inserir_em(
            &mut host,
            pedido(u_n96(), None),
            agora + Duration::from_secs(11),
        );
        assert_eq!(
            host.erros,
            vec!["o pedido de TRS_BARRA venceu; rode TRS_BARRA de novo".to_owned()]
        );
        assert_eq!(host.janelas, 0);
    }

    // ---- revisão 2: gancho, cotas em texto, aviso, padrões, pedido ----

    /// Mapa da janela com os 8 campos; `formato` é o índice de `FORMATOS` (0 Reta, 1 L, 2 U, 3 Estribo).
    fn mapa(formato: usize, a: &str, b: &str, c: &str) -> HashMap<String, DialogValue> {
        let mut m = HashMap::new();
        m.insert(
            ID_FORMATO.to_owned(),
            DialogValue::Choice {
                index: formato,
                text: String::new(),
            },
        );
        m.insert(
            ID_MODO.to_owned(),
            DialogValue::Choice {
                index: INDICE_POR_COTAS,
                text: String::new(),
            },
        );
        m.insert(
            ID_ACO.to_owned(),
            DialogValue::Choice {
                index: 0,
                text: String::new(),
            },
        );
        m.insert(
            ID_BITOLA.to_owned(),
            DialogValue::Choice {
                index: INDICE_D10,
                text: String::new(),
            },
        );
        m.insert(ID_A.to_owned(), DialogValue::Text(a.into()));
        m.insert(ID_B.to_owned(), DialogValue::Text(b.into()));
        m.insert(ID_C.to_owned(), DialogValue::Text(c.into()));
        m.insert(
            ID_GANCHO_INICIO.to_owned(),
            DialogValue::Choice {
                index: 0,
                text: String::new(),
            },
        );
        m.insert(
            ID_GANCHO_FIM.to_owned(),
            DialogValue::Choice {
                index: 0,
                text: String::new(),
            },
        );
        m
    }

    /// Vértices do eixo desenhado na origem (0; 0; 0), em metros.
    fn vertices_na_origem(e: Escolhas) -> Vec<[f64; 3]> {
        let mut host = FakeHost::default();
        executar_com(&mut host, pedido(e, Some([0.0, 0.0, 0.0])), Instant::now());
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        barras(&host).remove(0).vertices
    }

    fn ponto_perto(p: [f64; 3], x: f64, y: f64) -> bool {
        perto(p[0], x, 1e-9) && perto(p[1], y, 1e-9) && perto(p[2], 0.0, 1e-9)
    }

    #[test]
    fn gancho_90_no_fim_da_reta_d10_vai_ao_lado_de_mais_y() {
        let e = esc(
            Formato::Reta,
            Aco::CA50,
            Bitola::D10,
            200.0,
            0.0,
            0.0,
            None,
            Some(AnguloGancho::G90),
        );
        let v = vertices_na_origem(e);
        let ultimo = v.last().copied().unwrap_or([f64::NAN; 3]);
        assert!(ponto_perto(ultimo, 1.995, 0.11), "{ultimo:?}");
    }

    #[test]
    fn gancho_180_nas_duas_pontas_da_reta_d12_5_confere_as_pontas() {
        let e = esc(
            Formato::Reta,
            Aco::CA50,
            Bitola::D12_5,
            300.0,
            0.0,
            0.0,
            Some(AnguloGancho::G180),
            Some(AnguloGancho::G180),
        );
        let v = vertices_na_origem(e);
        assert!(ponto_perto(v[0], 0.06875, 0.075), "{:?}", v[0]);
        assert!(
            ponto_perto(v[v.len() - 1], 2.93125, 0.075),
            "{:?}",
            v.last()
        );
    }

    #[test]
    fn estribo_d8_135_confere_primeiro_e_ultimo_vertice() {
        let e = esc(
            Formato::Estribo,
            Aco::CA50,
            Bitola::D8,
            20.0,
            50.0,
            0.0,
            Some(AnguloGancho::G135),
            None,
        );
        let v = vertices_na_origem(e);
        assert!(
            ponto_perto(v[0], 0.04404163056, 0.06266904756),
            "{:?}",
            v[0]
        );
        let ultimo = v.last().copied().unwrap_or([f64::NAN; 3]);
        assert!(
            ponto_perto(ultimo, 0.06666904756, 0.04004163056),
            "{ultimo:?}"
        );
    }

    #[test]
    fn estribo_20_50_caixa_tem_a_em_x_e_b_em_y() {
        let e = esc(
            Formato::Estribo,
            Aco::CA50,
            Bitola::D8,
            20.0,
            50.0,
            0.0,
            Some(AnguloGancho::G135),
            None,
        );
        let v = vertices_na_origem(e);
        let (mut x0, mut x1) = (f64::INFINITY, f64::NEG_INFINITY);
        let (mut y0, mut y1) = (f64::INFINITY, f64::NEG_INFINITY);
        for p in &v {
            x0 = x0.min(p[0]);
            x1 = x1.max(p[0]);
            y0 = y0.min(p[1]);
            y1 = y1.max(p[1]);
        }
        assert!(
            perto(x0, 0.004, 1e-9) && perto(x1, 0.196, 1e-9),
            "x [{x0}; {x1}]"
        );
        assert!(
            perto(y0, 0.0, 1e-9) && perto(y1, 0.492, 1e-9),
            "y [{y0}; {y1}]"
        );
    }

    #[test]
    fn cota_em_texto_com_virgula_ponto_ou_espacos_da_o_mesmo_desenho() {
        let l = |a: &str| escolhas_de(&mapa(1, a, "30", "0"));
        let com_virgula = vertices_na_origem(l("120,5"));
        let com_ponto = vertices_na_origem(l("120.5"));
        let com_espacos = vertices_na_origem(l(" 120,5 "));
        let outra = vertices_na_origem(l("120"));
        assert_eq!(com_virgula, com_ponto);
        assert_eq!(com_virgula, com_espacos);
        assert_ne!(com_virgula, outra);
    }

    #[test]
    fn cota_a_que_nao_e_numero_da_erro_no_passo_de_insercao() {
        let _t = trava();
        consumir();
        let e = escolhas_de(&mapa(1, "abc", "30", "0"));
        let esperado = "TRS_BARRA: \"Cota a (cm)\" não é um número: «abc»";
        assert_eq!(montar(&e).err().as_deref(), Some(esperado));
        let mut host = FakeHost::default();
        despachar_inserir_em(&mut host, pedido(e, None), Instant::now());
        assert_eq!(host.erros, vec![esperado.to_owned()]);
        assert_eq!(host.janelas, 0);
        assert!(barras(&host).is_empty());
    }

    #[test]
    fn cota_c_que_o_l_nao_usa_nao_e_lida_nem_validada() {
        let e = escolhas_de(&mapa(1, "120", "30", "abc"));
        assert!(e.erro_cota.is_none());
        let mut host = FakeHost::default();
        desenha(&mut host, e);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(barras(&host).len(), 1);
    }

    #[test]
    fn cota_b_vazia_em_l_da_erro_com_o_nome_do_campo() {
        let e = escolhas_de(&mapa(1, "120", "", "0"));
        assert_eq!(
            montar(&e).err().as_deref(),
            Some("TRS_BARRA: \"Cota b (cm)\" não é um número: «»")
        );
    }

    #[test]
    fn cota_nao_finita_nao_e_numero() {
        for ruim in ["inf", "NaN", "1e999x"] {
            let e = escolhas_de(&mapa(1, ruim, "30", "0"));
            assert!(e.erro_cota.is_some(), "{ruim}");
        }
    }

    #[test]
    fn mensagem_usa_cotas_com_ate_duas_casas_sem_zeros() {
        let u = esc(
            Formato::U,
            Aco::CA50,
            Bitola::D12_5,
            56.5,
            394.25,
            56.0,
            None,
            None,
        );
        let mut host = FakeHost::default();
        desenha(&mut host, u);
        assert!(
            host.infos[0].contains("cotas 56,5 × 394,25 × 56 cm"),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn cota_texto_tira_zeros_e_usa_virgula() {
        assert_eq!(cota_texto(56.0), "56");
        assert_eq!(cota_texto(56.5), "56,5");
        assert_eq!(cota_texto(394.25), "394,25");
        assert_eq!(cota_texto(0.1), "0,1");
    }

    #[test]
    fn corte_1200_4_nao_ganha_aviso_e_1200_6_ganha() {
        let mut h1 = FakeHost::default();
        desenha(
            &mut h1,
            esc(
                Formato::Reta,
                Aco::CA50,
                Bitola::D10,
                1200.4,
                0.0,
                0.0,
                None,
                None,
            ),
        );
        assert!(h1.infos[0].contains("corte 1200 cm"), "{:?}", h1.infos);
        assert!(!h1.infos[0].contains("acima de 12 m"), "{:?}", h1.infos);
        let mut h2 = FakeHost::default();
        desenha(
            &mut h2,
            esc(
                Formato::Reta,
                Aco::CA50,
                Bitola::D10,
                1200.6,
                0.0,
                0.0,
                None,
                None,
            ),
        );
        assert!(h2.infos[0].contains("corte 1201 cm"), "{:?}", h2.infos);
        assert!(h2.infos[0].ends_with(" (acima de 12 m)"), "{:?}", h2.infos);
    }

    #[test]
    fn corte_arredonda_meio_para_cima() {
        let mut host = FakeHost::default();
        desenha(
            &mut host,
            esc(
                Formato::Reta,
                Aco::CA50,
                Bitola::D10,
                155.5,
                0.0,
                0.0,
                None,
                None,
            ),
        );
        assert!(host.infos[0].contains("corte 156 cm"), "{:?}", host.infos);
    }

    #[test]
    fn janela_sem_formato_nem_bitola_usa_o_padrao_l_d10() {
        let mut m = mapa(1, "120", "30", "0");
        m.remove(ID_FORMATO);
        m.remove(ID_BITOLA);
        let e = escolhas_de(&m);
        assert_eq!(e.formato, Formato::L);
        assert_eq!(e.bitola, Bitola::D10);
        assert_eq!(e.aco, Aco::CA50);
        let mut host = FakeHost::default();
        desenha(&mut host, e);
        let b = barras(&host);
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].xdata.get(2), Some(&XDataValue::String("1".into())));
    }

    #[test]
    fn janela_sem_aco_nem_ganchos_usa_ca50_e_nenhum() {
        let mut m = mapa(1, "120", "30", "0");
        m.remove(ID_ACO);
        m.remove(ID_GANCHO_INICIO);
        m.remove(ID_GANCHO_FIM);
        let e = escolhas_de(&m);
        assert_eq!(e.aco, Aco::CA50);
        assert_eq!(e.gancho_inicio, None);
        assert_eq!(e.gancho_fim, None);
    }

    #[test]
    fn campo_de_escolha_de_tipo_errado_vale_o_padrao() {
        let mut m = mapa(1, "120", "30", "0");
        m.insert(ID_FORMATO.to_owned(), DialogValue::Number(2.0));
        assert_eq!(escolhas_de(&m).formato, Formato::L);
    }

    #[test]
    fn mapa_com_cotas_padrao_le_o_padrao_da_janela() {
        let e = escolhas_de(&mapa(2, "100", "30", "30"));
        assert_eq!(
            e,
            esc(
                Formato::U,
                Aco::CA50,
                Bitola::D10,
                100.0,
                30.0,
                30.0,
                None,
                None
            )
        );
    }

    #[test]
    fn estribo_20_50_nao_e_50_20_e_usa_a_e_b() {
        let mut host = FakeHost::default();
        desenha(
            &mut host,
            esc(
                Formato::Estribo,
                Aco::CA50,
                Bitola::D8,
                20.0,
                50.0,
                0.0,
                Some(AnguloGancho::G135),
                None,
            ),
        );
        let mut h2 = FakeHost::default();
        desenha(
            &mut h2,
            esc(
                Formato::Estribo,
                Aco::CA50,
                Bitola::D8,
                50.0,
                20.0,
                0.0,
                Some(AnguloGancho::G135),
                None,
            ),
        );
        assert_ne!(barras(&host)[0].vertices, barras(&h2)[0].vertices);
        assert!(
            host.infos[0].contains("cotas 20 × 50 cm"),
            "{:?}",
            host.infos
        );
        assert_eq!(
            barras(&host)[0].xdata.get(2),
            Some(&XDataValue::String("1".into()))
        );
    }

    #[test]
    fn desenho_marca_o_documento_como_sujo() {
        let mut host = FakeHost::default();
        assert!(!host.sujo);
        desenha(&mut host, u_n96());
        assert!(host.sujo);
    }

    /// Pedido de `u_n96` sem ponto e sem alvo, para um passo de clique.
    fn pedido_sem_clique() -> Pedido {
        Pedido {
            escolhas: u_n96(),
            ponto: None,
            alvo: None,
        }
    }

    #[test]
    fn clique_guarda_o_pedido_com_a_hora_do_clique() {
        let _t = trava();
        consumir();
        let mut passo = InserirBarra {
            pedido: pedido_sem_clique(),
        };
        let passo_seguinte = passo.on_point([1.0, 2.0, 0.0]);
        assert!(
            matches!(passo_seguinte, CommandStep::Dispatch(ref c) if c.as_str() == COMANDO_EXECUTAR)
        );
        let (instante, pedido) = consumir().expect("pedido guardado pelo clique");
        assert!(!vencido(instante, Instant::now()), "a hora é a do clique");
        assert_eq!(pedido.ponto, Some([1.0, 2.0, 0.0]));
        assert_eq!(pedido.escolhas, u_n96());
    }

    #[test]
    fn clique_nao_le_o_pendente_antigo() {
        // Um pedido vencido guardado antes não entra no clique: o clique usa o pedido do próprio comando.
        let _t = trava();
        let velho = Instant::now()
            .checked_sub(Duration::from_secs(11))
            .expect("instante antigo");
        guardar_em(
            velho,
            Pedido {
                escolhas: esc(
                    Formato::Reta,
                    Aco::CA50,
                    Bitola::D10,
                    300.0,
                    0.0,
                    0.0,
                    None,
                    None,
                ),
                ponto: None,
                alvo: None,
            },
        );
        let mut passo = InserirBarra {
            pedido: pedido_sem_clique(),
        };
        passo.on_point([1.0, 2.0, 0.0]);
        let (instante, pedido) = consumir().expect("pedido do clique");
        assert!(instante != velho, "o clique guarda a hora nova");
        assert_eq!(pedido.escolhas, u_n96());
        assert_eq!(pedido.ponto, Some([1.0, 2.0, 0.0]));
    }

    #[test]
    fn despachar_inserir_nao_guarda_o_pedido_antes_do_clique() {
        let _t = trava();
        consumir();
        let mut host = FakeHost::default();
        despachar_inserir_em(&mut host, pedido(u_n96(), None), Instant::now());
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(host.janelas, 1);
        assert!(
            consumir().is_none(),
            "o pedido vai dentro do passo de clique, não no PENDENTE"
        );
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes_conjunto {
    use super::*;
    use crate::armaduras::{NOME_XRECORD, lista_para_entradas};
    use crate::conjunto_dwg::{NOME_CONJUNTOS, ler_lista_completa, ler_registro};
    use crate::teste_host::FakeHost;
    use aco_lista::ListaDeFerros;

    fn perto(x: f64, y: f64, tol: f64) -> bool {
        (x - y).abs() <= tol
    }

    /// U 56 × 20 × 56 de Ø12.5 CA-50, sem ganchos, com a peça dada (ou sem peça).
    fn escolha_u(peca: Option<Peca>) -> Escolhas {
        Escolhas {
            modo: Modo::PorCotas,
            formato: Formato::U,
            aco: Aco::CA50,
            bitola: Bitola::D12_5,
            a: 56.0,
            b: 20.0,
            c: 56.0,
            erro_cota: None,
            gancho_inicio: None,
            gancho_fim: None,
            peca,
            pontas: (None, None),
            cobrimento_contorno: 0.0,
        }
    }

    /// Peça de 3 m com cobrimento de 5 cm.
    fn peca_3m(regra: RegraDistribuicao) -> Option<Peca> {
        Some(Peca {
            peca_m: 3.0,
            cobrimento_cm: 5.0,
            regra,
        })
    }

    /// Passo do `TRS_BARRA_EXECUTAR` com a escolha dada e o ponto de inserção.
    fn desenha_em(host: &mut FakeHost, e: Escolhas, ponto: [f64; 3]) {
        executar_com(
            host,
            Some((
                Instant::now(),
                Pedido {
                    escolhas: e,
                    ponto: Some(ponto),
                    alvo: None,
                },
            )),
            Instant::now(),
        );
    }

    /// Vértices de cada `Polyline3D` do desenho, na ordem em que foram criadas.
    fn polilinhas(host: &FakeHost) -> Vec<Vec<[f64; 3]>> {
        host.doc
            .entities()
            .filter_map(|e| match e {
                EntityType::Polyline3D(p) => Some(
                    p.vertices
                        .iter()
                        .map(|v| [v.position.x, v.position.y, v.position.z])
                        .collect(),
                ),
                _ => None,
            })
            .collect()
    }

    /// Janela com a peça e os campos da distribuição em texto; formato U, CA-50, Ø12.5 (índice 4).
    fn mapa_com(
        peca: &str,
        cobrimento: &str,
        espacamento: &str,
        quantidade: &str,
    ) -> HashMap<String, DialogValue> {
        let mut m = HashMap::new();
        m.insert(
            ID_MODO.to_owned(),
            DialogValue::Choice {
                index: INDICE_POR_COTAS,
                text: "Por cotas (ponto de inserção)".into(),
            },
        );
        m.insert(
            ID_FORMATO.to_owned(),
            DialogValue::Choice {
                index: 2,
                text: "U".into(),
            },
        );
        m.insert(
            ID_ACO.to_owned(),
            DialogValue::Choice {
                index: 0,
                text: "CA-50".into(),
            },
        );
        m.insert(
            ID_BITOLA.to_owned(),
            DialogValue::Choice {
                index: 4,
                text: "Ø12.5 mm".into(),
            },
        );
        m.insert(ID_A.to_owned(), DialogValue::Text("56".into()));
        m.insert(ID_B.to_owned(), DialogValue::Text("20".into()));
        m.insert(ID_C.to_owned(), DialogValue::Text("56".into()));
        m.insert(
            ID_GANCHO_INICIO.to_owned(),
            DialogValue::Choice {
                index: 0,
                text: "Nenhum".into(),
            },
        );
        m.insert(
            ID_GANCHO_FIM.to_owned(),
            DialogValue::Choice {
                index: 0,
                text: "Nenhum".into(),
            },
        );
        m.insert(ID_PECA.to_owned(), DialogValue::Text(peca.into()));
        m.insert(
            ID_COBRIMENTO.to_owned(),
            DialogValue::Text(cobrimento.into()),
        );
        m.insert(
            ID_ESPACAMENTO.to_owned(),
            DialogValue::Text(espacamento.into()),
        );
        m.insert(
            ID_QUANTIDADE.to_owned(),
            DialogValue::Text(quantidade.into()),
        );
        m
    }

    #[test]
    fn peca_3m_cobrimento_5_espacamento_15_faz_21_barras_em_z() {
        let mut host = FakeHost::default();
        desenha_em(
            &mut host,
            escolha_u(peca_3m(RegraDistribuicao::Espacamento(15.0))),
            [0.0, 0.0, 0.0],
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let barras = polilinhas(&host);
        assert_eq!(barras.len(), 21);
        assert!(perto(barras[0][0][2], 0.05625, 1e-6), "{:?}", barras[0][0]);
        assert!(
            perto(barras[20][0][2], 2.94375, 1e-6),
            "{:?}",
            barras[20][0]
        );
        let msg = &host.infos[0];
        assert!(
            msg.starts_with("TRS_BARRA: N1, 21 × U Ø12.5 CA-50, cotas 56 × 20 × 56 cm"),
            "{msg}"
        );
        assert!(msg.contains("a cada 14,4 cm"), "{msg}");
        assert!(msg.ends_with(", 25,54 kg"), "{msg}");
        assert!(msg.contains("C = 126,28 cm (corte 126 cm)"), "{msg}");
        let registro = ler_registro(&host).unwrap();
        assert_eq!(registro.conjuntos.len(), 1);
        assert_eq!(registro.conjuntos[0].distribuicao.n, 21);
        assert!(perto(
            registro.conjuntos[0].distribuicao.inicio_cm,
            5.625,
            1e-9
        ));
    }

    #[test]
    fn quantidade_10_vale_no_lugar_do_espacamento() {
        let mut host = FakeHost::default();
        desenha_em(
            &mut host,
            escolha_u(peca_3m(RegraDistribuicao::Quantidade(10))),
            [0.0, 0.0, 0.0],
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let barras = polilinhas(&host);
        assert_eq!(barras.len(), 10);
        assert!(
            perto(barras[1][0][2], 0.05625 + 0.320_833_33, 1e-6),
            "{:?}",
            barras[1][0]
        );
        assert!(host.infos[0].contains("a cada 32,1 cm"), "{:?}", host.infos);
    }

    #[test]
    fn duas_barras_mostram_o_passo_e_uma_barra_nao() {
        let mut host = FakeHost::default();
        desenha_em(
            &mut host,
            escolha_u(peca_3m(RegraDistribuicao::Quantidade(2))),
            [0.0, 0.0, 0.0],
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            host.infos[0].starts_with("TRS_BARRA: N1, 2 × U"),
            "{:?}",
            host.infos
        );
        assert!(host.infos[0].contains("a cada 288,"), "{:?}", host.infos);
        let mut uma = FakeHost::default();
        desenha_em(&mut uma, escolha_u(None), [0.0, 0.0, 0.0]);
        assert!(!uma.infos[0].contains("a cada"), "{:?}", uma.infos);
    }

    #[test]
    fn uma_barra_sem_peca_grava_um_conjunto_n1_com_n_1() {
        let mut host = FakeHost::default();
        desenha_em(&mut host, escolha_u(None), [10.0, 20.0, 0.0]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let registro = ler_registro(&host).unwrap();
        assert_eq!(registro.conjuntos.len(), 1);
        assert_eq!(registro.conjuntos[0].pos, 1);
        assert_eq!(registro.conjuntos[0].distribuicao.n, 1);
        assert!(perto(registro.conjuntos[0].cobrimento_cm, 0.0, 1e-9));
        assert!(!host.infos[0].contains("a cada"), "{:?}", host.infos);
    }

    #[test]
    fn barras_iguais_em_pontos_diferentes_dividem_o_mesmo_n() {
        let mut host = FakeHost::default();
        desenha_em(&mut host, escolha_u(None), [10.0, 20.0, 0.0]);
        desenha_em(&mut host, escolha_u(None), [30.0, 40.0, 0.0]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let registro = ler_registro(&host).unwrap();
        let ids: Vec<u32> = registro.conjuntos.iter().map(|c| c.id).collect();
        let posicoes: Vec<u32> = registro.conjuntos.iter().map(|c| c.pos).collect();
        assert_eq!(ids, vec![1, 2]);
        assert_eq!(posicoes, vec![1, 1]);
        let completa = ler_lista_completa(&host, "sem nada").unwrap();
        assert_eq!(completa.posicoes.len(), 1);
        assert_eq!(completa.posicoes[0].quantidade, 2);
    }

    #[test]
    fn n_do_conjunto_vem_depois_da_lista_do_revit() {
        let mut lista = ListaDeFerros::default();
        for _ in 0..5 {
            lista
                .adicionar_avulsa(aco_lista::NovaAvulsa {
                    aco: Aco::CA50,
                    bitola: Bitola::D10,
                    quantidade: 1,
                    c_unt_cm: 100,
                    formato: "Reta".to_owned(),
                    parametros_cm: vec![('A', 100)],
                })
                .unwrap();
        }
        let mut host = FakeHost::default();
        host.xrecords
            .insert(NOME_XRECORD.to_owned(), lista_para_entradas(&lista));
        desenha_em(&mut host, escolha_u(None), [0.0, 0.0, 0.0]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            host.infos[0].starts_with("TRS_BARRA: N6, 1 × U"),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn campos_invalidos_dao_erro_e_nao_criam_nada() {
        // (peça, cobrimento, espaçamento, quantidade, trecho da mensagem)
        let casos = [
            ("3", "x", "15", "", "\"Cobrimento\" não é um número"),
            (
                "0,08",
                "5",
                "15",
                "",
                "a peça de 0,08 m não comporta uma barra com cobrimento de 5 cm",
            ),
            (
                "3",
                "5",
                "0",
                "",
                "\"Espaçamento máximo\" deve ser maior que zero",
            ),
            (
                "3",
                "5",
                "15",
                "0",
                "\"Quantidade\" deve ser um número inteiro maior que zero",
            ),
            (
                "3",
                "5",
                "15",
                "2,5",
                "\"Quantidade\" deve ser um número inteiro maior que zero",
            ),
            ("3", "-1", "15", "", "\"Cobrimento\" não pode ser negativo"),
            (
                "3",
                "5",
                "15",
                "10001",
                "mais de 10 000 barras num conjunto",
            ),
        ];
        for (peca, cobrimento, espacamento, quantidade, esperado) in casos {
            let e = escolhas_de(&mapa_com(peca, cobrimento, espacamento, quantidade));
            let mut host = FakeHost::default();
            desenha_em(&mut host, e, [0.0, 0.0, 0.0]);
            assert_eq!(
                host.erros.len(),
                1,
                "{peca}/{cobrimento}/{espacamento}/{quantidade}: {:?}",
                host.erros
            );
            assert!(
                host.erros[0].contains(esperado),
                "{:?} não tem {esperado}",
                host.erros
            );
            assert!(polilinhas(&host).is_empty());
            assert!(!host.xrecords.contains_key(NOME_CONJUNTOS));
        }
    }

    #[test]
    fn um_desfazer_leva_as_21_barras_e_o_registro() {
        let mut host = FakeHost::default();
        desenha_em(
            &mut host,
            escolha_u(peca_3m(RegraDistribuicao::Espacamento(15.0))),
            [0.0, 0.0, 0.0],
        );
        assert_eq!(
            host.eventos
                .iter()
                .filter(|s| s.starts_with("begin:"))
                .count(),
            1
        );
        assert_eq!(
            host.eventos.first().map(String::as_str),
            Some("begin:TRSul: barra de armadura")
        );
        assert_eq!(host.eventos.last().map(String::as_str), Some("end"));
        assert!(
            host.eventos
                .iter()
                .any(|s| s == "create_xrecord:ARMADURA_CONJUNTOS")
        );
        assert_eq!(host.sequencia.iter().filter(|s| *s == "add").count(), 21);
    }

    #[test]
    fn falha_ao_gravar_o_registro_apaga_as_barras_do_grupo() {
        let mut host = FakeHost {
            falha_create: true,
            ..FakeHost::default()
        };
        desenha_em(
            &mut host,
            escolha_u(peca_3m(RegraDistribuicao::Espacamento(15.0))),
            [0.0, 0.0, 0.0],
        );
        assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
        assert!(
            host.erros[0].contains("não gravou o registro de conjuntos"),
            "{:?}",
            host.erros
        );
        assert!(polilinhas(&host).is_empty());
        assert!(host.infos.is_empty());
    }

    #[test]
    fn recusa_no_meio_do_conjunto_apaga_as_criadas() {
        let mut host = FakeHost {
            recusa_a_partir_de: Some(5),
            ..FakeHost::default()
        };
        desenha_em(
            &mut host,
            escolha_u(peca_3m(RegraDistribuicao::Espacamento(15.0))),
            [0.0, 0.0, 0.0],
        );
        assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
        assert!(
            host.erros[0].contains("o desenho recusou 17 de 21 barras"),
            "{:?}",
            host.erros
        );
        assert!(polilinhas(&host).is_empty());
        assert!(!host.xrecords.contains_key(NOME_CONJUNTOS));
    }

    #[test]
    fn registro_ilegivel_nao_cria_nada() {
        let mut host = FakeHost::default();
        host.xrecords.insert(
            NOME_CONJUNTOS.to_owned(),
            vec![ocs_plugin_api::host::XRecordEntry::int16(70, 2)],
        );
        desenha_em(&mut host, escolha_u(None), [0.0, 0.0, 0.0]);
        assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
        assert!(
            host.erros[0].contains("esquema de conjuntos 2"),
            "{:?}",
            host.erros
        );
        assert!(polilinhas(&host).is_empty());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes_contorno {
    use std::time::Duration;

    use super::testes::u_n96;
    use super::*;
    use crate::teste_host::FakeHost;
    use ocs_plugin_api::host::document::entities::LwPolyline;
    use ocs_plugin_api::host::document::types::{Vector2, Vector3};

    /// Mesmo trecho do `TRS_BARRA_EXECUTAR` de `testes`: `PENDENTE` é estado global.
    static TRAVA_CONTORNO: Mutex<()> = Mutex::new(());

    fn trava() -> std::sync::MutexGuard<'static, ()> {
        TRAVA_CONTORNO
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn perto(x: f64, y: f64, tol: f64) -> bool {
        (x - y).abs() <= tol
    }

    /// Mapa da janela no modo no contorno (`formato` é o índice de `FORMATOS`). Ø12,5 (índice 4), CA-50, sem ganchos.
    fn mapa_contorno(
        formato: usize,
        a: &str,
        b: &str,
        c: &str,
        cobrimento: &str,
        peca: &str,
    ) -> HashMap<String, DialogValue> {
        let mut m = HashMap::new();
        m.insert(
            ID_MODO.to_owned(),
            DialogValue::Choice {
                index: 0,
                text: String::new(),
            },
        );
        m.insert(
            ID_FORMATO.to_owned(),
            DialogValue::Choice {
                index: formato,
                text: String::new(),
            },
        );
        m.insert(
            ID_ACO.to_owned(),
            DialogValue::Choice {
                index: 0,
                text: String::new(),
            },
        );
        m.insert(
            ID_BITOLA.to_owned(),
            DialogValue::Choice {
                index: 4,
                text: String::new(),
            },
        );
        m.insert(ID_A.to_owned(), DialogValue::Text(a.into()));
        m.insert(ID_B.to_owned(), DialogValue::Text(b.into()));
        m.insert(ID_C.to_owned(), DialogValue::Text(c.into()));
        m.insert(
            ID_GANCHO_INICIO.to_owned(),
            DialogValue::Choice {
                index: 0,
                text: String::new(),
            },
        );
        m.insert(
            ID_GANCHO_FIM.to_owned(),
            DialogValue::Choice {
                index: 0,
                text: String::new(),
            },
        );
        m.insert(
            ID_COBRIMENTO.to_owned(),
            DialogValue::Text(cobrimento.into()),
        );
        m.insert(ID_PECA.to_owned(), DialogValue::Text(peca.into()));
        m.insert(ID_ESPACAMENTO.to_owned(), DialogValue::Text("15".into()));
        m.insert(ID_QUANTIDADE.to_owned(), DialogValue::Text(String::new()));
        m
    }

    /// U 56 × 20 × 56 de Ø12,5 no contorno, com cobrimento 5 e peça de 3 m (ou sem peça).
    fn escolha_u_contorno(peca: Option<Peca>) -> Escolhas {
        Escolhas {
            modo: Modo::NoContorno,
            formato: Formato::U,
            aco: Aco::CA50,
            bitola: Bitola::D12_5,
            a: 0.0,
            b: 0.0,
            c: 0.0,
            erro_cota: None,
            gancho_inicio: None,
            gancho_fim: None,
            peca,
            pontas: (Some(56.0), Some(56.0)),
            cobrimento_contorno: 5.0,
        }
    }

    fn peca_3m_15() -> Option<Peca> {
        Some(Peca {
            peca_m: 3.0,
            cobrimento_cm: 5.0,
            regra: RegraDistribuicao::Espacamento(15.0),
        })
    }

    /// Retângulo de 4 × 0,3 m, fechado, em metros, no desenho (elevação 0).
    fn retangulo_no_desenho(host: &mut FakeHost, elevacao: f64) -> Handle {
        let mut p = LwPolyline::from_points(vec![
            Vector2::new(0.0, 0.0),
            Vector2::new(4.0, 0.0),
            Vector2::new(4.0, 0.3),
            Vector2::new(0.0, 0.3),
        ]);
        p.is_closed = true;
        p.elevation = elevacao;
        host.add_entity(EntityType::LwPolyline(p))
    }

    /// Barras de conjunto do desenho (carimbo `CONJUNTO`): vértices de cada uma.
    fn barras_do_conjunto(host: &FakeHost) -> Vec<Vec<[f64; 3]>> {
        host.doc
            .entities()
            .filter(|e| conjunto_dwg::id_do_carimbo(e).is_some())
            .filter_map(|e| match e {
                EntityType::Polyline3D(p) => Some(
                    p.vertices
                        .iter()
                        .map(|v| [v.position.x, v.position.y, v.position.z])
                        .collect(),
                ),
                _ => None,
            })
            .collect()
    }

    fn pedido_contorno(e: Escolhas, alvo: Option<(Handle, [f64; 3])>) -> Option<(Instant, Pedido)> {
        Some((
            Instant::now(),
            Pedido {
                escolhas: e,
                ponto: None,
                alvo,
            },
        ))
    }

    #[test]
    fn modo_ausente_ou_de_tipo_errado_vale_no_contorno() {
        let mut sem = mapa_contorno(2, "56", "394", "56", "5", "");
        sem.remove(ID_MODO);
        assert_eq!(escolhas_de(&sem).modo, Modo::NoContorno);
        let mut tipo_errado = mapa_contorno(2, "56", "394", "56", "5", "");
        tipo_errado.insert(ID_MODO.to_owned(), DialogValue::Text("1".into()));
        assert_eq!(escolhas_de(&tipo_errado).modo, Modo::NoContorno);
        let mut por_cotas = mapa_contorno(2, "56", "394", "56", "5", "");
        por_cotas.insert(
            ID_MODO.to_owned(),
            DialogValue::Choice {
                index: INDICE_POR_COTAS,
                text: String::new(),
            },
        );
        assert_eq!(escolhas_de(&por_cotas).modo, Modo::PorCotas);
    }

    #[test]
    fn no_contorno_as_pontas_seguem_o_mapa_e_o_resto_nao_e_lido() {
        // Reta: só a. O b digitado não entra no mapa.
        let reta = escolhas_de(&mapa_contorno(0, "150", "30", "", "5", ""));
        assert_eq!(reta.pontas, (Some(150.0), None));
        assert!(reta.erro_cota.is_none());
        // L: a e b.
        let l = escolhas_de(&mapa_contorno(1, "", "20", "99", "5", ""));
        assert_eq!(l.pontas, (None, Some(20.0)));
        assert!(l.erro_cota.is_none());
        // U: a e c; o b não é lido, nem texto ruim nele vira erro.
        let u = escolhas_de(&mapa_contorno(2, "56", "xyz", "56", "5", ""));
        assert_eq!(u.pontas, (Some(56.0), Some(56.0)));
        assert!(u.erro_cota.is_none());
        // Estribo: sem cotas, nem as que sobram.
        let estribo = escolhas_de(&mapa_contorno(3, "abc", "xyz", "", "5", ""));
        assert_eq!(estribo.pontas, (None, None));
        assert!(estribo.erro_cota.is_none());
    }

    #[test]
    fn cota_vazia_ou_zero_vira_ponta_no_cobrimento() {
        for vazia in ["", "   ", "0", "0,0"] {
            let e = escolhas_de(&mapa_contorno(2, vazia, "", "0", "5", ""));
            assert_eq!(e.pontas, (None, None), "«{vazia}»");
            assert!(e.erro_cota.is_none(), "«{vazia}»");
        }
    }

    #[test]
    fn cota_negativa_ou_texto_da_erro_no_contorno() {
        let negativa = escolhas_de(&mapa_contorno(2, "-3", "", "56", "5", ""));
        assert_eq!(negativa.erro_cota.as_deref(), Some(COTAS_INVALIDAS));
        let texto = escolhas_de(&mapa_contorno(2, "abc", "", "56", "5", ""));
        assert_eq!(
            texto.erro_cota.as_deref(),
            Some("TRS_BARRA: \"Cota a (cm)\" não é um número: «abc»")
        );
    }

    #[test]
    fn cobrimento_vazio_ou_zero_no_contorno_e_erro_de_validacao() {
        for ruim in ["", "0"] {
            let e = escolhas_de(&mapa_contorno(0, "100", "", "", ruim, ""));
            assert_eq!(
                validar_sem_contorno(&e),
                Err(COBRIMENTO_ZERO.to_owned()),
                "cobrimento «{ruim}»"
            );
        }
        let texto = escolhas_de(&mapa_contorno(0, "100", "", "", "cinco", ""));
        assert_eq!(
            validar_sem_contorno(&texto),
            Err("TRS_BARRA: \"Cobrimento\" não é um número".to_owned())
        );
    }

    #[test]
    fn validar_sem_contorno_dispensa_a_polilinha_e_confere_estribo_e_peca() {
        let l = escolhas_de(&mapa_contorno(1, "200", "20", "", "5", ""));
        assert!(validar_sem_contorno(&l).is_ok());
        let estribo_sem_gancho = escolhas_de(&mapa_contorno(3, "", "", "", "5", ""));
        assert_eq!(
            validar_sem_contorno(&estribo_sem_gancho),
            Err(ESTRIBO_SEM_GANCHO.to_owned())
        );
        let peca_curta = escolhas_de(&mapa_contorno(2, "56", "", "56", "5", "0,05"));
        let motivo = validar_sem_contorno(&peca_curta).err().unwrap_or_default();
        assert!(motivo.contains("não comporta"), "{motivo}");
    }

    #[test]
    fn despachar_inserir_no_contorno_pede_o_clique_no_lado() {
        let _t = trava();
        consumir();
        let mut host = FakeHost::default();
        despachar_inserir_em(
            &mut host,
            pedido_contorno(escolha_u_contorno(None), None),
            Instant::now(),
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(host.janelas, 1);
        let passo = host.janela_aberta.take().expect("pegar lado");
        assert_eq!(
            passo.prompt(),
            "TRS_BARRA: clique num lado do contorno (polilinha fechada)"
        );
        assert!(passo.needs_object_pick());
        consumir();
    }

    fn pegar_lado() -> PegarLado {
        PegarLado {
            pedido: Pedido {
                escolhas: escolha_u_contorno(None),
                ponto: None,
                alvo: None,
            },
        }
    }

    #[test]
    fn pegar_lado_guarda_o_alvo_e_despacha_o_desenho() {
        let _t = trava();
        consumir();
        let mut passo = pegar_lado();
        assert!(matches!(
            passo.on_point([1.0, 2.0, 0.0]),
            CommandStep::NeedPoint
        ));
        let proximo = passo.on_object_pick(Handle::new(42), [4.02, 0.15, 0.0]);
        assert!(matches!(proximo, CommandStep::Dispatch(ref c) if c.as_str() == COMANDO_EXECUTAR));
        let (instante, pedido) = consumir().expect("pedido guardado pelo clique");
        assert!(!vencido(instante, Instant::now()), "a hora é a do clique");
        assert_eq!(pedido.alvo, Some((Handle::new(42), [4.02, 0.15, 0.0])));
    }

    #[test]
    fn clique_no_lado_nao_depende_do_pendente_antigo() {
        // O clique no lado usa o pedido do próprio comando: um pedido vencido guardado antes não atrapalha nem
        // vira a hora do pedido novo.
        let _t = trava();
        consumir();
        let velho = Instant::now()
            .checked_sub(Duration::from_secs(11))
            .expect("instante antigo");
        guardar_em(
            velho,
            Pedido {
                escolhas: u_n96(),
                ponto: None,
                alvo: None,
            },
        );
        let _ = pegar_lado().on_object_pick(Handle::new(7), [1.0, 2.0, 0.0]);
        let (instante, pedido) = consumir().expect("pedido do clique");
        assert!(instante != velho, "o clique guarda a hora nova");
        assert_eq!(pedido.alvo, Some((Handle::new(7), [1.0, 2.0, 0.0])));
        assert_eq!(pedido.escolhas, escolha_u_contorno(None));
    }

    #[test]
    fn clique_no_vazio_pede_de_novo_e_o_passo_do_lado_nao_guarda() {
        let _t = trava();
        consumir();
        let mut passo = pegar_lado();
        assert!(matches!(
            passo.on_point([1.0, 2.0, 0.0]),
            CommandStep::NeedPoint
        ));
        assert!(consumir().is_none(), "o clique no vazio não guarda nada");
    }

    /// Caso C1 de `casos_conjunto.txt` (prototipo do diretor): UTM (650000; 7000000) m, z 102,5 m, U 56 × 20 × 56,
    /// Ø12,5, cobrimento 5, peça 3 m com espaçamento 15, clique (650004,02; 7000000,15) no lado da direita.
    fn utm_com_contorno(horario: bool) -> (FakeHost, Handle) {
        let mut host = FakeHost::default();
        let (ox, oy) = (650000.0, 7000000.0);
        let anti = [(0.0, 0.0), (4.0, 0.0), (4.0, 0.3), (0.0, 0.3)];
        let horo = [(0.0, 0.0), (0.0, 0.3), (4.0, 0.3), (4.0, 0.0)];
        let base = if horario { horo } else { anti };
        let mut p = LwPolyline::from_points(
            base.iter()
                .map(|&(x, y)| Vector2::new(ox + x, oy + y))
                .collect(),
        );
        p.is_closed = true;
        p.elevation = 102.5;
        let h = host.add_entity(EntityType::LwPolyline(p));
        (host, h)
    }

    #[test]
    fn utm_com_elevacao_102_5_bate_com_o_caso_c1_nos_dois_sentidos() {
        let e = escolha_u_contorno(peca_3m_15());
        let (ox, oy) = (650000.0, 7000000.0);
        let clique = [ox + 4.02, oy + 0.15, 102.5];
        // Anti-horário: a ordem dos extremos é a do protótipo.
        let (mut anti, h) = utm_com_contorno(false);
        desenhar_no_contorno(&mut anti, &e, h, clique);
        assert!(anti.erros.is_empty(), "{:?}", anti.erros);
        assert!(
            anti.infos[0].contains("N1, 21 × U Ø12.5 CA-50, cotas 56 × 20 × 56 cm, C = 126,28 cm"),
            "{:?}",
            anti.infos
        );
        let barras = barras_do_conjunto(&anti);
        assert_eq!(barras.len(), 21);
        let menor = barras
            .iter()
            .min_by(|a, b| a[0][2].total_cmp(&b[0][2]))
            .expect("barra");
        let maior = barras
            .iter()
            .max_by(|a, b| a[0][2].total_cmp(&b[0][2]))
            .expect("barra");
        assert!(perto(menor[0][0], 650003.39, 1e-6), "{:?}", menor[0]);
        assert!(perto(menor[0][1], 7000000.05625, 1e-6), "{:?}", menor[0]);
        assert!(perto(menor[0][2], 102.55625, 1e-6), "{:?}", menor[0]);
        assert!(perto(menor[21][1], 7000000.24375, 1e-6), "{:?}", menor[21]);
        assert!(perto(maior[0][2], 105.44375, 1e-6), "{:?}", maior[0]);
        let registro = conjunto_dwg::ler_registro(&anti).expect("registro");
        assert!(perto(
            registro.conjuntos[0].distribuicao.inicio_cm,
            5.625,
            1e-6
        ));
        assert!(perto(
            registro.conjuntos[0].distribuicao.passo_cm,
            14.4375,
            1e-6
        ));
        // Horário: as mesmas barras, com as pontas trocadas (a ordem dos extremos não é a do anti-horário).
        let (mut horo, h2) = utm_com_contorno(true);
        desenhar_no_contorno(&mut horo, &e, h2, clique);
        assert!(horo.erros.is_empty(), "{:?}", horo.erros);
        assert!(horo.infos[0].contains("C = 126,28 cm"), "{:?}", horo.infos);
        let barras_h = barras_do_conjunto(&horo);
        assert_eq!(barras_h.len(), 21);
        let menor_h = barras_h
            .iter()
            .min_by(|a, b| a[0][2].total_cmp(&b[0][2]))
            .expect("barra");
        let pontas = [menor_h[0][1], menor_h[21][1]];
        assert!(
            perto(pontas[0], 7000000.24375, 1e-6) && perto(pontas[1], 7000000.05625, 1e-6)
                || perto(pontas[0], 7000000.05625, 1e-6) && perto(pontas[1], 7000000.24375, 1e-6),
            "{pontas:?}"
        );
        assert!(perto(menor_h[0][2], 102.55625, 1e-6), "{:?}", menor_h[0]);
    }

    #[test]
    fn contorno_com_normal_nao_z_nao_desenha_nada() {
        let mut host = FakeHost::default();
        let mut p = LwPolyline::from_points(vec![
            Vector2::new(0.0, 0.0),
            Vector2::new(4.0, 0.0),
            Vector2::new(4.0, 0.3),
            Vector2::new(0.0, 0.3),
        ]);
        p.is_closed = true;
        p.normal = Vector3::new(0.0, 0.0, -1.0);
        let h = host.add_entity(EntityType::LwPolyline(p));
        desenhar_no_contorno(
            &mut host,
            &escolha_u_contorno(peca_3m_15()),
            h,
            [4.02, 0.15, 0.0],
        );
        assert_eq!(
            host.erros,
            vec![
                "TRS_BARRA: o contorno tem de estar no plano XY do desenho (normal +Z)".to_owned()
            ]
        );
        assert!(barras_do_conjunto(&host).is_empty());
        assert!(host.infos.is_empty());
    }

    #[test]
    fn registro_do_contorno_guarda_o_cobrimento_com_e_sem_peca() {
        for peca in [peca_3m_15(), None] {
            let mut host = FakeHost::default();
            let contorno = retangulo_no_desenho(&mut host, 0.0);
            desenhar_no_contorno(
                &mut host,
                &escolha_u_contorno(peca),
                contorno,
                [4.02, 0.15, 0.0],
            );
            assert!(host.erros.is_empty(), "{:?}", host.erros);
            let registro = conjunto_dwg::ler_registro(&host).expect("registro");
            assert!(perto(registro.conjuntos[0].cobrimento_cm, 5.0, 1e-9));
        }
    }

    #[test]
    fn cobrimento_zero_no_contorno_recusa_antes_do_clique() {
        let _t = trava();
        consumir();
        let mut e = escolha_u_contorno(None);
        e.cobrimento_contorno = 0.0;
        let mut host = FakeHost::default();
        despachar_inserir_em(&mut host, pedido_contorno(e, None), Instant::now());
        assert_eq!(host.erros, vec![COBRIMENTO_ZERO.to_owned()]);
        assert_eq!(host.janelas, 0, "o clique no lado não é pedido");
    }

    #[test]
    fn peca_com_cobrimento_zero_e_valida_no_modo_por_cotas() {
        let e = escolhas_de(&mapa_com_cobrimento_zero());
        assert!(e.erro_cota.is_none(), "{:?}", e.erro_cota);
        assert_eq!(
            e.peca.map(|p| p.cobrimento_cm),
            Some(0.0),
            "cobrimento 0 com peça é válido"
        );
    }

    /// Mapa do modo por cotas, U 56/20/56 Ø12,5, com peça 3 e cobrimento 0.
    fn mapa_com_cobrimento_zero() -> HashMap<String, DialogValue> {
        let mut m = HashMap::new();
        m.insert(
            ID_MODO.to_owned(),
            DialogValue::Choice {
                index: INDICE_POR_COTAS,
                text: String::new(),
            },
        );
        m.insert(
            ID_FORMATO.to_owned(),
            DialogValue::Choice {
                index: 2,
                text: String::new(),
            },
        );
        m.insert(
            ID_BITOLA.to_owned(),
            DialogValue::Choice {
                index: 4,
                text: String::new(),
            },
        );
        m.insert(ID_A.to_owned(), DialogValue::Text("56".into()));
        m.insert(ID_B.to_owned(), DialogValue::Text("20".into()));
        m.insert(ID_C.to_owned(), DialogValue::Text("56".into()));
        m.insert(ID_PECA.to_owned(), DialogValue::Text("3".into()));
        m.insert(ID_COBRIMENTO.to_owned(), DialogValue::Text("0".into()));
        m.insert(ID_ESPACAMENTO.to_owned(), DialogValue::Text("15".into()));
        m.insert(ID_QUANTIDADE.to_owned(), DialogValue::Text(String::new()));
        m
    }

    #[test]
    fn cota_de_ponta_entre_menos_1_e_0_e_erro() {
        // Cota de ponta negativa (mesmo pequena) é o erro de cotas; só zero vale ponta no cobrimento.
        let e = escolhas_de(&mapa_contorno(2, "-0.5", "", "56", "5", ""));
        assert_eq!(e.erro_cota.as_deref(), Some(COTAS_INVALIDAS));
    }

    #[test]
    fn falha_de_retrocesso_diz_quantas_barras_ficaram() {
        // A base cria 4 barras, recusa a 5ª e ainda não deixa apagar as 4 criadas: a mensagem diz quantas ficaram.
        // A polilinha do contorno é a 1ª entidade pedida; a recusa começa na 6ª (a 5ª barra).
        let mut host = FakeHost::default();
        let contorno = retangulo_no_desenho(&mut host, 0.0);
        host.recusa_a_partir_de = Some(6);
        host.falha_remocao = true;
        desenhar_no_contorno(
            &mut host,
            &escolha_u_contorno(peca_3m_15()),
            contorno,
            [4.02, 0.15, 0.0],
        );
        assert_eq!(
            host.erros,
            vec![
                "TRS_BARRA: o desenho recusou 17 de 21 barras; 4 barra(s) ficaram no desenho sem conjunto: apague-as à mão"
                    .to_owned()
            ]
        );
        assert!(
            conjunto_dwg::ler_registro(&host)
                .expect("registro")
                .conjuntos
                .is_empty()
        );
    }

    #[test]
    fn executar_no_contorno_sem_alvo_da_pedido_incompleto() {
        let mut host = FakeHost::default();
        executar_com(
            &mut host,
            pedido_contorno(escolha_u_contorno(None), None),
            Instant::now(),
        );
        assert_eq!(
            host.erros,
            vec!["TRS_BARRA: pedido incompleto; rode TRS_BARRA de novo".to_owned()]
        );
        assert!(barras_do_conjunto(&host).is_empty());
    }

    #[test]
    fn handle_que_nao_existe_da_erro_e_nao_cria_nada() {
        let mut host = FakeHost::default();
        desenhar_no_contorno(
            &mut host,
            &escolha_u_contorno(peca_3m_15()),
            Handle::new(999),
            [4.02, 0.15, 0.0],
        );
        assert_eq!(
            host.erros,
            vec!["TRS_BARRA: o contorno clicado não existe mais".to_owned()]
        );
        assert_eq!(host.doc.entities().count(), 0);
        assert_eq!(
            host.sequencia
                .iter()
                .filter(|s| s.starts_with("begin:"))
                .count(),
            0
        );
    }

    #[test]
    fn u_no_contorno_cria_21_barras_um_registro_e_um_desfazer() {
        let mut host = FakeHost::default();
        let contorno = retangulo_no_desenho(&mut host, 0.0);
        desenhar_no_contorno(
            &mut host,
            &escolha_u_contorno(peca_3m_15()),
            contorno,
            [4.02, 0.15, 0.0],
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(
            host.infos,
            vec![
                "TRS_BARRA: N1, 21 × U Ø12.5 CA-50, cotas 56 × 20 × 56 cm, C = 126,28 cm (corte 126 cm), a cada 14,4 cm, 25,54 kg"
                    .to_owned()
            ]
        );
        let barras = barras_do_conjunto(&host);
        assert_eq!(barras.len(), 21);
        assert!(barras.iter().all(|b| b.len() == 22));
        let menor_z = barras
            .iter()
            .min_by(|a, b| a[0][2].total_cmp(&b[0][2]))
            .expect("barra");
        let ultimo = menor_z[21];
        let primeiro = menor_z[0];
        let ponta = |p: [f64; 3]| perto(p[0], 3.39, 1e-6) && perto(p[2], 0.05625, 1e-6);
        assert!(
            (ponta(primeiro) && perto(ultimo[1], 0.24375, 1e-6))
                || (ponta(ultimo) && perto(primeiro[1], 0.24375, 1e-6)),
            "{primeiro:?} {ultimo:?}"
        );
        assert_eq!(
            host.sequencia
                .iter()
                .filter(|s| s.starts_with("begin:"))
                .count(),
            1
        );
        let registro = conjunto_dwg::ler_registro(&host).expect("registro");
        assert_eq!(registro.conjuntos.len(), 1);
        assert_eq!(registro.conjuntos[0].distribuicao.n, 21);
    }

    #[test]
    fn recusa_no_contorno_nao_grava_registro_nem_barras() {
        let mut host = FakeHost::default();
        let contorno = retangulo_no_desenho(&mut host, 0.0);
        host.recusa_entidades = true;
        desenhar_no_contorno(
            &mut host,
            &escolha_u_contorno(peca_3m_15()),
            contorno,
            [4.02, 0.15, 0.0],
        );
        assert_eq!(
            host.erros,
            vec!["TRS_BARRA: o desenho recusou 21 de 21 barras".to_owned()]
        );
        assert!(host.infos.is_empty());
        assert!(
            conjunto_dwg::ler_registro(&host)
                .expect("registro")
                .conjuntos
                .is_empty()
        );
    }

    #[test]
    fn aviso_de_folga_sai_depois_da_mensagem_e_nao_impede_o_lancamento() {
        let mut host = FakeHost::default();
        let contorno = retangulo_no_desenho(&mut host, 0.0);
        // Reta de 500 cm num retângulo de 400: a barra sai do contorno (folga None).
        let reta = Escolhas {
            modo: Modo::NoContorno,
            formato: Formato::Reta,
            pontas: (Some(500.0), None),
            gancho_inicio: None,
            gancho_fim: None,
            peca: None,
            ..escolha_u_contorno(None)
        };
        desenhar_no_contorno(&mut host, &reta, contorno, [1.0, 0.0, 0.0]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(host.infos.len(), 2, "{:?}", host.infos);
        assert_eq!(
            host.infos.get(1).map(String::as_str),
            Some("TRS_BARRA: aviso: a barra encosta ou sai do contorno")
        );
        assert_eq!(barras_do_conjunto(&host).len(), 1);
    }
}

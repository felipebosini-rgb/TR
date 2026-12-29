//! `TRS_BARRA` (Etapas 6B, Partes 1B, 3B1 e 3B2): desenha uma barra de armadura, ou um CONJUNTO de barras iguais
//! repetidas em +Z, como `Polyline3D` no plano XY do desenho, a partir de um formato (reta, L, U ou estribo),
//! das cotas, dos ganchos e (se houver peça) da distribuição escolhidos numa janela. A conta está toda em
//! `aco_lista` (formato e encosto do conjunto) e `aco_catalogo::formato`; aqui ficam a janela, a montagem da
//! receita, o desenho e a gravação do conjunto no registro (`conjunto_dwg`).
//!
//! Dois modos na janela. «Por cotas» (`PorCotas`): ponto de inserção e cotas digitadas. «No contorno»
//! (`NoContorno`, Parte 3B2): o usuário clica num lado de uma polilinha fechada e a barra encosta nela com o
//! cobrimento; a conta do encosto fica em [`crate::barra_contorno`]. No contorno há três planos (Parte 3C): no
//! lugar (repete em Z, a polilinha é planta), e corte vertical com nova referência (3 pontos: R no desenho, A e B
//! na planta, e a cota de R) ou com a referência do último corte vertical lançado neste desenho. Essa referência não
//! fica em memória: é a do conjunto de maior id, entre os dados da janela (`ARMADURA_CONJUNTOS_JANELA`) do desenho.
//!
//! Encadeado por `Dispatch` (a janela só abre no início de um comando): janela → `TRS_BARRA_INSERIR` (valida a
//! receita e pede o ponto de inserção, ou o clique no lado) → `TRS_BARRA_EXECUTAR` (desenha e grava o conjunto).
//! O pedido passa de um passo ao outro pelo estado `PENDENTE`, com a hora em que foi guardado: janela → inserir, e
//! clique → executar. Entre o inserir e o clique, o pedido vai dentro do próprio comando, para que a espera do
//! usuário não conte no prazo.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

use aco_lista::conjunto::{ConjuntoModelado, NovoConjunto};
use aco_lista::encosto::{Distribuicao, ErroEncosto, RegraDistribuicao, distribuir};
use aco_lista::formato::{self, AnguloGancho, ErroFormato, Gancho, Receita, UsoDobra};
use aco_lista::{Aco, Bitola, excede_comprimento_padrao};
use civil_base::{Ponto2, tol};
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue};
use ocs_plugin_api::host::document::entities::Polyline3D;
use ocs_plugin_api::host::document::types::Vector3;
use ocs_plugin_api::host::{CommandStep, EntityType, Handle, HostApi, InteractiveCommand};

use crate::armadura_3d::criar_em_lotes;
use crate::armadura_corte::camada_bitola;
use crate::barra_contorno::{self, Referencia};
use crate::conjunto_dwg;
use crate::conjunto_janela::{self, Alvo, Ancora, CampoJanela, DadosJanela};
use crate::malha_dwg;
use crate::projeto::vencido;

/// Comando do usuário: abre a janela.
pub(crate) const COMANDO: &str = "TRS_BARRA";
/// Passo interno: pede o ponto de inserção (depois de validar a receita).
pub(crate) const COMANDO_INSERIR: &str = "TRS_BARRA_INSERIR";
/// Passo interno: pede os três pontos da referência do corte vertical (depois do clique no lado).
pub(crate) const COMANDO_REFERENCIA: &str = "TRS_BARRA_REFERENCIA";
/// Passo interno: desenha a barra.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_BARRA_EXECUTAR";

const ROTULO_DESFAZER: &str = "TRSul: barra de armadura";
/// Eixos do referencial do conjunto: o 1º lado anda em +X, a esquerda do 1º lado em +Y, e as barras
/// repetidas vão em +Z (`w = eixo_x × eixo_y`), a partir do ponto clicado.
pub(crate) const EIXO_X: [f64; 3] = [1.0, 0.0, 0.0];
pub(crate) const EIXO_Y: [f64; 3] = [0.0, 1.0, 0.0];

pub(crate) const ID_MODO: &str = "modo";
pub(crate) const ID_PLANO: &str = "plano";
pub(crate) const ID_COTA_REF: &str = "cota_ref";
pub(crate) const ID_FORMATO: &str = "formato";
pub(crate) const ID_ACO: &str = "aco";
pub(crate) const ID_BITOLA: &str = "bitola";
pub(crate) const ID_A: &str = "a";
pub(crate) const ID_B: &str = "b";
pub(crate) const ID_C: &str = "c";
pub(crate) const ID_GANCHO_INICIO: &str = "gancho_inicio";
pub(crate) const ID_GANCHO_FIM: &str = "gancho_fim";
pub(crate) const ID_COBRIMENTO: &str = "cobrimento";
pub(crate) const ID_PECA: &str = "peca";
pub(crate) const ID_ESPACAMENTO: &str = "espacamento";
pub(crate) const ID_QUANTIDADE: &str = "quantidade";
/// Cobrimento padrão da janela, em cm.
const PADRAO_COBRIMENTO: &str = "5";
/// Espaçamento máximo padrão da janela, em cm.
const PADRAO_ESPACAMENTO: &str = "15";

const ESTRIBO_SEM_GANCHO: &str =
    "TRS_BARRA: estribo pede gancho (90°, 135° ou 180°) em \"Gancho no início\"";
/// Cota negativa (a receita não fecha com ela): a mesma mensagem que o motor dá para cota não positiva.
const COTAS_INVALIDAS: &str = "TRS_BARRA: cotas inválidas (use valores maiores que zero)";
const COBRIMENTO_ZERO: &str = "TRS_BARRA: cobrimento tem de ser maior que zero";
/// Livre por cotas: o formato sai de uma polilinha aberta, então só o lançamento «No contorno» serve.
const LIVRE_POR_COTAS: &str =
    "TRS_BARRA: o formato Livre sai de uma polilinha aberta; escolha o lançamento \"No contorno\"";
/// Livre com gancho: a ponta é a da própria polilinha, sem gancho.
const LIVRE_GANCHO: &str =
    "TRS_BARRA: o formato Livre não usa gancho; desenhe a ponta na polilinha";
/// Pedido do clique no Livre: a polilinha aberta é o eixo.
const PROMPT_LIVRE: &str = "TRS_BARRA: clique na polilinha aberta que é o eixo da barra";
const SEM_REFERENCIA: &str = "TRS_BARRA: este desenho ainda não tem referência de corte vertical; escolha \"nova referência\"";
const JANELA_ILEGIVEL: &str =
    "TRS_BARRA: há dados de janela ilegíveis neste desenho; escolha \"nova referência\"";
/// Índice da opção «Por cotas» na janela; qualquer outro valor (ou campo ausente) é «No contorno».
const INDICE_POR_COTAS: usize = 1;
/// Índices das opções de plano na janela (0 = no lugar, o padrão).
const INDICE_VERTICAL_NOVA: usize = 1;
const INDICE_VERTICAL_MESMA: usize = 2;

/// Lançamento da janela: no contorno (clique num lado da polilinha) ou por cotas (ponto de inserção).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Modo {
    NoContorno,
    PorCotas,
}

/// Plano do contorno (só no modo «No contorno»). `NoLugar`: a polilinha é desenhada em planta e o conjunto repete
/// em +Z. `VerticalNova`: a polilinha é o desenho de um corte vertical, e a barra vai para a posição real, com
/// uma referência de 3 pontos digitada agora. `VerticalMesma`: a mesma referência do último lançamento vertical.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Plano {
    NoLugar,
    VerticalNova,
    VerticalMesma,
}

/// Formato da barra, na ordem da janela.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Formato {
    Reta,
    L,
    U,
    Estribo,
    /// Livre (Parte 8A): a polilinha aberta é o eixo da barra. Só no lançamento «No contorno».
    Livre,
}

impl Formato {
    fn nome(self) -> &'static str {
        match self {
            Self::Reta => "Reta",
            Self::L => "L",
            Self::U => "U",
            Self::Estribo => "Estribo",
            Self::Livre => "Livre",
        }
    }

    /// Texto da opção na janela (Choice). O Livre leva a explicação do eixo; o nome na mensagem é só «Livre».
    fn opcao_janela(self) -> String {
        match self {
            Self::Livre => "Livre (polilinha aberta = eixo da barra)".to_owned(),
            outro => outro.nome().to_owned(),
        }
    }
}

const FORMATOS: [Formato; 5] = [
    Formato::Reta,
    Formato::L,
    Formato::U,
    Formato::Estribo,
    Formato::Livre,
];
pub(crate) const ACOS: [Aco; 2] = [Aco::CA50, Aco::CA60];
/// Ganchos da janela: «Nenhum» é `None`.
pub(crate) const ANGULOS: [Option<AnguloGancho>; 4] = [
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
    /// Plano do contorno (`NoLugar` no modo por cotas e quando a janela não o diz).
    pub plano: Plano,
    /// Cota real de R (m), lida só com `VerticalNova` (0 nos outros casos).
    pub cota_ref_m: f64,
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
    /// Pontos R, A e B da referência do corte vertical (`VerticalNova`), na ordem em que foram dados.
    pub referencia_pontos: Option<[[f64; 3]; 3]>,
    /// Campos da janela (Choice e Text), para o desenho guardar e a edição reabrir a janela (Parte 3D1).
    pub campos: Vec<(String, CampoJanela)>,
}

/// Pose do lançamento: origem (m) e os dois eixos 3D do formato. Vai junto para o desenho comum não ter argumentos
/// demais.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Pose {
    pub origem_m: [f64; 3],
    pub eixo_x: [f64; 3],
    pub eixo_y: [f64; 3],
}

/// O que a janela e o clique deixam para o desenho guardar em `ARMADURA_CONJUNTOS_JANELA`: campos, alvo, a
/// referência do corte vertical (quando o lançamento usou uma) e a âncora (só no contorno).
#[derive(Debug, Clone, PartialEq)]
struct JanelaDoLancamento {
    campos: Vec<(String, CampoJanela)>,
    alvo: Alvo,
    referencia: Option<Referencia>,
    ancora: Option<Ancora>,
}

/// Conta de um lançamento, sem desenhar: a montagem, a pose, o aviso de folga, a referência usada (só no corte
/// vertical) e a âncora (só no contorno). O `TRS_BARRA` desenha isso; o `TRS_CONJUNTOEDITAR` refaz com os
/// mesmos valores e troca o conjunto.
#[derive(Debug)]
pub(crate) struct Planejado {
    pub montagem: Montagem,
    pub pose: Pose,
    pub aviso: Option<String>,
    pub referencia: Option<Referencia>,
    pub ancora: Option<Ancora>,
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

/// Referência de maior id entre as que têm uma: o lançamento mais recente do desenho.
fn mais_recente(refs: impl Iterator<Item = (u32, Referencia)>) -> Option<Referencia> {
    refs.max_by_key(|(id, _)| *id).map(|(_, r)| r)
}

/// Última referência do desenho, entre os dados da janela de `TRS_BARRA` e as das malhas (`TRS_MALHA`, pela `ordem`
/// de cada uma: o último id de conjunto do lançamento). Leitura tolerante: dados ilegíveis não dão referência.
pub(crate) fn ultima_do_desenho(host: &dyn HostApi) -> Option<Referencia> {
    let (dados, _) = conjunto_janela::ler_tolerante(host).ok()?;
    mais_recente(
        dados
            .iter()
            .filter_map(|d| d.referencia.map(|r| (d.id, r)))
            .chain(malha_dwg::referencias(host)),
    )
}

/// Quantas linhas da janela do desenho não se leem, das barras e das malhas. Cabeçalho que não se lê conta como uma:
/// os dados existem e não servem. Com «mesma referência», qualquer uma dessas linhas pode trazer a referência certa,
/// então a opção recusa.
pub(crate) fn ilegiveis_do_desenho(host: &dyn HostApi) -> usize {
    conjunto_janela::ler_tolerante(host).map_or(1, |(_, k)| k) + malha_dwg::ilegiveis(host)
}

/// Mensagem do pedido que não tem o que falta (o clique, os três pontos, o alvo).
fn incompleto() -> String {
    format!("{COMANDO}: pedido incompleto; rode {COMANDO} de novo")
}

/// Janela de `TRS_BARRA`: formato, aço, bitola, cotas a, b, c e os dois ganchos.
pub(crate) struct JanelaBarra;

/// Texto do rodapé da janela (a ajuda dos dois modos e do corte vertical).
const AJUDA_JANELA: &str = "Por cotas: Reta usa a; L usa a e b; U usa a, b e c; Estribo usa a e b. No contorno: os lados saem da polilinha; a (e b no L, c no U) é a cota da ponta, e vazia ou 0 leva a ponta até o cobrimento. Estribo usa o gancho do início nas duas pontas. Livre (só no contorno): clique numa polilinha aberta, que é o eixo da barra; sem cota nem gancho, e a ponta é a da polilinha. Cotas externas. A ponta do gancho é a mínima da NBR 6118. Corte vertical: depois do lado, clique R (ponto do desenho do corte), A (lugar real de R na planta) e B (outro ponto da linha de corte na planta, no sentido do +X do desenho); a peça segue para a esquerda de A→B.";

/// Índice da opção de um Choice guardado como padrão, se ele existe e cabe nas `opcoes` do controle.
fn padrao_indice(padroes: &[(String, CampoJanela)], id: &str, opcoes: usize) -> Option<usize> {
    padroes
        .iter()
        .find(|(chave, _)| chave == id)
        .and_then(|(_, campo)| match campo {
            CampoJanela::Indice(i) if *i < opcoes => Some(*i),
            _ => None,
        })
}

/// Texto guardado como padrão de um Text, se ele existe com esse tipo.
fn padrao_texto(padroes: &[(String, CampoJanela)], id: &str) -> Option<String> {
    padroes
        .iter()
        .find(|(chave, _)| chave == id)
        .and_then(|(_, campo)| match campo {
            CampoJanela::Texto(t) => Some(t.clone()),
            CampoJanela::Indice(_) => None,
        })
}

/// Controle de escolha: o valor guardado (se cabe) ou o padrão da janela.
pub(crate) fn escolha(
    padroes: &[(String, CampoJanela)],
    id: &str,
    label: &str,
    options: Vec<String>,
    padrao: usize,
) -> DialogControl {
    let default_index = padrao_indice(padroes, id, options.len()).unwrap_or(padrao);
    DialogControl::Choice {
        id: id.into(),
        label: label.into(),
        options,
        default_index,
    }
}

/// Controle de texto: o valor guardado (se é texto) ou o padrão da janela.
pub(crate) fn campo_texto(
    padroes: &[(String, CampoJanela)],
    id: &str,
    label: &str,
    padrao: &str,
) -> DialogControl {
    DialogControl::Text {
        id: id.into(),
        label: label.into(),
        default: padrao_texto(padroes, id).unwrap_or_else(|| padrao.to_owned()),
    }
}

/// Janela de `TRS_BARRA` (e de `TRS_CONJUNTOEDITAR`, com os valores do lançamento em `padroes`). Cada controle usa o
/// valor de `padroes` com o seu id quando existe e é do tipo certo (índice dentro das opções para Choice, texto para
/// Text); senão, o padrão de sempre. Sem `padroes`, é a janela de `TRS_BARRA` de antes.
pub(crate) fn janela_barra(titulo: &str, padroes: &[(String, CampoJanela)]) -> DialogDef {
    let angulos: Vec<String> = TEXTOS_ANGULOS.iter().map(|t| (*t).to_owned()).collect();
    DialogDef::new(titulo)
        .with_row(DialogRow::single(escolha(
            padroes,
            ID_MODO,
            "Lançamento",
            vec![
                "No contorno (clicar num lado da polilinha)".to_owned(),
                "Por cotas (ponto de inserção)".to_owned(),
            ],
            0,
        )))
        .with_row(DialogRow::single(escolha(
            padroes,
            ID_PLANO,
            "Plano do contorno",
            vec![
                "Planta ou desenho no lugar (repete em Z)".to_owned(),
                "Corte vertical: nova referência (3 pontos)".to_owned(),
                "Corte vertical: mesma referência do último corte lançado neste desenho".to_owned(),
            ],
            0,
        )))
        .with_row(DialogRow::single(campo_texto(
            padroes,
            ID_COTA_REF,
            "Corte vertical: cota real do ponto de referência (m)",
            "0",
        )))
        .with_row(DialogRow::single(escolha(
            padroes,
            ID_FORMATO,
            "Formato",
            FORMATOS.iter().map(|f| f.opcao_janela()).collect(),
            1,
        )))
        .with_row(DialogRow::single(escolha(
            padroes,
            ID_ACO,
            "Aço",
            ACOS.iter().map(|a| a.nome().to_owned()).collect(),
            0,
        )))
        .with_row(DialogRow::single(escolha(
            padroes,
            ID_BITOLA,
            "Bitola",
            Bitola::TODAS
                .iter()
                .map(|b| format!("Ø{} mm", b.diametro_mm()))
                .collect(),
            INDICE_D10,
        )))
        // Padrões vazios (m1 da revisão): no modo no contorno, cota vazia leva a ponta ao cobrimento; no modo
        // por cotas, cota usada vazia dá o erro de cota de sempre.
        .with_row(DialogRow::single(campo_texto(
            padroes,
            ID_A,
            "Cota a (cm)",
            "",
        )))
        .with_row(DialogRow::single(campo_texto(
            padroes,
            ID_B,
            "Cota b (cm)",
            "",
        )))
        .with_row(DialogRow::single(campo_texto(
            padroes,
            ID_C,
            "Cota c (cm)",
            "",
        )))
        .with_row(DialogRow::single(escolha(
            padroes,
            ID_GANCHO_INICIO,
            "Gancho no início",
            angulos.clone(),
            0,
        )))
        .with_row(DialogRow::single(escolha(
            padroes,
            ID_GANCHO_FIM,
            "Gancho no fim",
            angulos,
            0,
        )))
        .with_row(DialogRow::single(campo_texto(
            padroes,
            ID_COBRIMENTO,
            "Cobrimento (cm)",
            PADRAO_COBRIMENTO,
        )))
        .with_row(DialogRow::single(campo_texto(
            padroes,
            ID_PECA,
            "Comprimento da peça (m); vazio = uma barra só",
            "",
        )))
        .with_row(DialogRow::single(campo_texto(
            padroes,
            ID_ESPACAMENTO,
            "Espaçamento máximo (cm)",
            PADRAO_ESPACAMENTO,
        )))
        .with_row(DialogRow::single(campo_texto(
            padroes,
            ID_QUANTIDADE,
            "Quantidade (se preenchida, vale no lugar do espaçamento)",
            "",
        )))
        .with_row(DialogRow::single(campo_texto(
            padroes,
            conjunto_janela::ID_NOME_PECA,
            conjunto_janela::ROTULO_NOME_PECA,
            "",
        )))
        .with_row(DialogRow::single(DialogControl::InfoText {
            text: AJUDA_JANELA.into(),
            align_h: None,
        }))
}

impl InteractiveCommand for JanelaBarra {
    fn prompt(&self) -> String {
        COMANDO.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(janela_barra("TRSul: barra de armadura", &[]))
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
                        referencia_pontos: None,
                        campos: conjunto_janela::campos_do_mapa(&mapa),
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
        if self.pedido.escolhas.formato == Formato::Livre {
            PROMPT_LIVRE.into()
        } else {
            "TRS_BARRA: clique num lado do contorno (polilinha fechada)".into()
        }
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
        // Corte vertical com nova referência: antes do desenho, pede R, A e B. Os outros planos desenham já.
        let proximo = if pedido.escolhas.plano == Plano::VerticalNova {
            COMANDO_REFERENCIA
        } else {
            COMANDO_EXECUTAR
        };
        guardar_em(Instant::now(), pedido);
        CommandStep::Dispatch(proximo.into())
    }
}

/// Passo 3 do corte vertical com nova referência: pede os pontos R, A e B (nessa ordem). Como o `PegarLado`, leva o
/// pedido dentro do comando; o terceiro ponto guarda o pedido com a hora dele.
struct PegarReferencia {
    pedido: Pedido,
    pontos: Vec<[f64; 3]>,
}

impl InteractiveCommand for PegarReferencia {
    fn prompt(&self) -> String {
        match self.pontos.len() {
            0 => "TRS_BARRA: ponto R (ponto do desenho do corte)".into(),
            1 => "TRS_BARRA: ponto A (lugar real de R na planta)".into(),
            _ => "TRS_BARRA: ponto B (outro ponto da linha de corte, sentido do +X do desenho)"
                .into(),
        }
    }

    fn on_point(&mut self, pt: [f64; 3]) -> CommandStep {
        self.pontos.push(pt);
        match self.pontos.as_slice() {
            [r, a, b] => {
                let mut pedido = self.pedido.clone();
                pedido.referencia_pontos = Some([*r, *a, *b]);
                guardar_em(Instant::now(), pedido);
                CommandStep::Dispatch(COMANDO_EXECUTAR.into())
            }
            _ => CommandStep::NeedPoint,
        }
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

/// Passo de inserção com a referência do desenho lida na hora (a «mesma referência» vem dos dados da janela).
fn despachar_inserir_em(
    host: &mut dyn HostApi,
    guardado: Option<(Instant, Pedido)>,
    agora: Instant,
) {
    let ultima = ultima_do_desenho(host);
    let ilegiveis = ilegiveis_do_desenho(host);
    despachar_inserir_em_com(host, guardado, agora, ultima, ilegiveis);
}

/// Como `despachar_inserir_em`, com a última referência de corte vertical e o número de linhas ilegíveis da janela
/// por parâmetro.
fn despachar_inserir_em_com(
    host: &mut dyn HostApi,
    guardado: Option<(Instant, Pedido)>,
    agora: Instant,
    ultima: Option<Referencia>,
    ilegiveis: usize,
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
    // Nome da peça: erro antes do clique, com o prefixo do comando (nada é criado).
    if let Err(motivo) = conjunto_janela::validar_nome_nos_campos(&pedido.campos, COMANDO) {
        host.push_error(&motivo);
        return;
    }
    let modo = pedido.escolhas.modo;
    // No contorno, a receita depende da polilinha: aqui só o que não depende dela.
    let validacao = match modo {
        Modo::PorCotas => montar(&pedido.escolhas).map(|_| ()),
        Modo::NoContorno => validar_sem_contorno(&pedido.escolhas)
            .and_then(|()| validar_referencia(&pedido.escolhas, ultima, ilegiveis)),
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

/// «Mesma referência» sem referência guardada não tem o que desenhar: o erro sai antes do clique. Com linha ilegível
/// na janela do desenho, a referência pode estar nela: a opção recusa e manda escolher «nova referência».
fn validar_referencia(
    e: &Escolhas,
    ultima: Option<Referencia>,
    ilegiveis: usize,
) -> Result<(), String> {
    match (e.plano, ultima) {
        (Plano::VerticalMesma, _) if ilegiveis > 0 => Err(JANELA_ILEGIVEL.to_owned()),
        (Plano::VerticalMesma, None) => Err(SEM_REFERENCIA.to_owned()),
        _ => Ok(()),
    }
}

/// Passo `TRS_BARRA_REFERENCIA`: consome o pedido do clique no lado e começa a pedir R, A e B.
pub(crate) fn despachar_referencia(host: &mut dyn HostApi) {
    despachar_referencia_em(host, consumir(), Instant::now());
}

fn despachar_referencia_em(
    host: &mut dyn HostApi,
    guardado: Option<(Instant, Pedido)>,
    agora: Instant,
) {
    let Some((instante, pedido)) = guardado else {
        host.push_error(&format!("{COMANDO_REFERENCIA} é interno; use {COMANDO}"));
        return;
    };
    if vencido(instante, agora) {
        host.push_error(&format!(
            "o pedido de {COMANDO} venceu; rode {COMANDO} de novo"
        ));
        return;
    }
    host.start_interactive(Box::new(PegarReferencia {
        pedido,
        pontos: Vec::new(),
    }));
}

/// Passo `TRS_BARRA_EXECUTAR`: desenha a barra com o pedido guardado.
pub(crate) fn executar(host: &mut dyn HostApi) {
    executar_com(host, consumir(), Instant::now());
}

/// Passo de execução: a referência «mesma» vem do desenho (`ultima_do_desenho`). A referência nova, quando o corte
/// vertical a cria, já fica nos dados da janela do conjunto; a casca não precisa guardar nada além disso.
fn executar_com(host: &mut dyn HostApi, guardado: Option<(Instant, Pedido)>, agora: Instant) {
    let ultima = ultima_do_desenho(host);
    let _nova = executar_com_ref(host, guardado, agora, ultima);
}

/// Desenha com o pedido guardado. Devolve a referência nova, só quando o corte vertical com nova referência criou o
/// conjunto. Com «mesma referência», a `ultima` não muda.
fn executar_com_ref(
    host: &mut dyn HostApi,
    guardado: Option<(Instant, Pedido)>,
    agora: Instant,
    ultima: Option<Referencia>,
) -> Option<Referencia> {
    let Some((instante, pedido)) = guardado else {
        host.push_error(&format!("{COMANDO_EXECUTAR} é interno; use {COMANDO}"));
        return None;
    };
    if vencido(instante, agora) {
        host.push_error(&format!(
            "o pedido de {COMANDO} venceu; rode {COMANDO} de novo"
        ));
        return None;
    }
    match pedido.escolhas.modo {
        Modo::PorCotas => {
            match pedido.ponto {
                Some(ponto) => desenhar(host, &pedido.escolhas, ponto, pedido.campos),
                None => host.push_error(&incompleto()),
            }
            None
        }
        Modo::NoContorno => match pedido.alvo {
            Some((handle, pt)) => desenhar_no_contorno_com(
                host,
                &pedido.escolhas,
                handle,
                pt,
                pedido.referencia_pontos,
                ultima,
                pedido.campos,
            ),
            None => {
                host.push_error(&incompleto());
                None
            }
        },
    }
}

/// Lê os campos da janela. Choice pelo índice: ausente ou de tipo errado vale o padrão da janela. Cota em texto:
/// só é lida e validada se o formato a usa (cota que sobra não é lida).
pub(crate) fn escolhas_de(mapa: &HashMap<String, DialogValue>) -> Escolhas {
    escolhas_com(mapa, false)
}

/// Escolhas da edição de um conjunto. Com referência guardada (corte vertical do lançamento), a cota de R da janela
/// não é lida nem validada: a edição usa a referência guardada (texto inválido ali não trava a edição).
pub(crate) fn escolhas_de_edicao(
    mapa: &HashMap<String, DialogValue>,
    com_referencia_guardada: bool,
) -> Escolhas {
    escolhas_com(mapa, com_referencia_guardada)
}

fn escolhas_com(mapa: &HashMap<String, DialogValue>, ignorar_cota_ref: bool) -> Escolhas {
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
    let plano = plano_de(mapa, modo);
    let (cota_ref_m, erro_cota_ref) = match cota_ref_de(mapa, plano, ignorar_cota_ref) {
        Ok(cota) => (cota, None),
        Err(motivo) => (0.0, Some(motivo)),
    };
    let erro_cota = erro_cotas
        .or(erro_peca)
        .or(erro_cobrimento)
        .or(erro_cota_ref);
    Escolhas {
        modo,
        plano,
        cota_ref_m,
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

/// Plano da janela: só no modo «No contorno»; no modo por cotas vale `NoLugar`. Índice ausente, de tipo errado ou
/// fora das opções é `NoLugar`.
fn plano_de(mapa: &HashMap<String, DialogValue>, modo: Modo) -> Plano {
    match modo {
        Modo::PorCotas => Plano::NoLugar,
        Modo::NoContorno => match indice_de(mapa, ID_PLANO) {
            Some(INDICE_VERTICAL_NOVA) => Plano::VerticalNova,
            Some(INDICE_VERTICAL_MESMA) => Plano::VerticalMesma,
            _ => Plano::NoLugar,
        },
    }
}

/// Cota real de R, lida só com `VerticalNova` e sem referência guardada (`ignorar`): aceita vírgula ou ponto e
/// negativa; texto que não é número dá erro.
fn cota_ref_de(
    mapa: &HashMap<String, DialogValue>,
    plano: Plano,
    ignorar: bool,
) -> Result<f64, String> {
    if ignorar || plano != Plano::VerticalNova {
        return Ok(0.0);
    }
    let texto = texto_de(mapa, ID_COTA_REF);
    numero_cota(&texto).ok_or_else(|| {
        format!(
            "TRS_BARRA: cota de referência \"{}\" não é um número",
            texto.trim()
        )
    })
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
        Formato::Estribo | Formato::Livre => Ok((None, None)),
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
        // O Livre não lê cota: a polilinha é a barra.
        Formato::Livre => &[],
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
        // O Livre sai de polilinha: por cotas não há barra.
        Formato::Livre => return Err(LIVRE_POR_COTAS.to_owned()),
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
        // Não chega: o Livre sai acima.
        Formato::Livre => Vec::new(),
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
    if e.formato == Formato::Livre && (e.gancho_inicio.is_some() || e.gancho_fim.is_some()) {
        return Err(LIVRE_GANCHO.to_owned());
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

/// Conta por cotas no ponto de inserção: a receita pelo motor e a pose (eixos X e Y do desenho).
pub(crate) fn planejar_por_cotas(e: &Escolhas, ponto: [f64; 3]) -> Result<Planejado, String> {
    let montagem = montar(e)?;
    Ok(Planejado {
        montagem,
        pose: Pose {
            origem_m: ponto,
            eixo_x: EIXO_X,
            eixo_y: EIXO_Y,
        },
        aviso: None,
        referencia: None,
        ancora: None,
    })
}

/// Conta no contorno, sem desenhar. O plano escolhe a conta: `NoLugar` (a elevação da polilinha, o conjunto em +Z) ou
/// corte vertical com a `referencia` dada (a referência é ignorada no `NoLugar`). `ancora` `None` = a âncora sai do
/// clique (lançamento, `clique` é o ponto do lado); `Some` = a âncora guardada dá o lado, ou o vértice do estribo, e o
/// clique não é lido (edição). Os erros saem com o prefixo de `TRS_BARRA`.
pub(crate) fn planejar_no_contorno(
    e: &Escolhas,
    contorno: &[Ponto2],
    elevacao_m: f64,
    clique: [f64; 3],
    ancora: Option<Ancora>,
    referencia: Option<Referencia>,
) -> Result<Planejado, String> {
    let [x, y, _] = clique;
    let usada = if e.plano == Plano::NoLugar {
        None
    } else {
        referencia
    };
    let lancamento = match (e.plano, referencia) {
        (Plano::NoLugar, _) => barra_contorno::lancar(contorno, elevacao_m, [x, y], e, ancora)?,
        (_, Some(rf)) => barra_contorno::lancar_vertical(contorno, [x, y], e, &rf, ancora)?,
        (_, None) => return Err(SEM_REFERENCIA.to_owned()),
    };
    let distribuicao = distribuicao_de(e)?.0;
    let montagem = Montagem {
        comprimento_cm: lancamento.comprimento_cm,
        cotas_usadas: lancamento.cotas.clone(),
        ganchos: ganchos_de(e).unwrap_or_default(),
        receita: lancamento.receita.clone(),
        uso: lancamento.uso,
        distribuicao,
        cobrimento_cm: e.cobrimento_contorno,
    };
    Ok(Planejado {
        montagem,
        pose: Pose {
            origem_m: lancamento.origem_m,
            eixo_x: lancamento.eixo_x,
            eixo_y: lancamento.eixo_y,
        },
        // O Livre não tem contorno de concreto: sem aviso de folga.
        aviso: if e.formato == Formato::Livre {
            None
        } else {
            barra_contorno::aviso_folga(lancamento.folga_cm, e.cobrimento_contorno)
        },
        referencia: usada,
        ancora: Some(lancamento.ancora),
    })
}

/// Desenho por cotas: conta pelo motor e segue para o desenho comum, no ponto de inserção.
pub(crate) fn desenhar(
    host: &mut dyn HostApi,
    e: &Escolhas,
    ponto: [f64; 3],
    campos: Vec<(String, CampoJanela)>,
) {
    match planejar_por_cotas(e, ponto) {
        Ok(planejado) => {
            let janela = JanelaDoLancamento {
                campos,
                alvo: Alvo::Ponto(ponto),
                referencia: None,
                ancora: None,
            };
            desenhar_montagem(host, e, &planejado.montagem, planejado.pose, None, janela);
        }
        Err(motivo) => host.push_error(&motivo),
    }
}

/// Desenho no contorno, sem referência: o modo no lugar (teste). A casca de produção é `desenhar_no_contorno_com`.
#[cfg(test)]
fn desenhar_no_contorno(host: &mut dyn HostApi, e: &Escolhas, handle: Handle, pt: [f64; 3]) {
    let ultima = ultima_do_desenho(host);
    desenhar_no_contorno_com(host, e, handle, pt, None, ultima, Vec::new());
}

/// Desenho no contorno: o clique diz qual lado; a polilinha clicada dá o contorno e a elevação. Se a entidade
/// não existe mais, ou não é polilinha fechada de lados retos, sai a mensagem e nada é criado.
///
/// O plano escolhe a conta: `NoLugar` (a elevação da polilinha, o conjunto em +Z); `VerticalNova` (a referência
/// dos três pontos `pontos`, com a cota do campo); `VerticalMesma` (a referência `ultima`, com a cota dela). Devolve
/// a referência nova só quando o corte vertical com nova referência criou o conjunto; em erro, nada muda. A referência
/// usada fica nos dados da janela do conjunto: é dela que a «mesma» dos próximos lançamentos lê.
pub(crate) fn desenhar_no_contorno_com(
    host: &mut dyn HostApi,
    e: &Escolhas,
    handle: Handle,
    pt: [f64; 3],
    pontos: Option<[[f64; 3]; 3]>,
    ultima: Option<Referencia>,
    campos: Vec<(String, CampoJanela)>,
) -> Option<Referencia> {
    let lido = match host.document().get_entity(handle) {
        Some(entidade) => barra_contorno::entidade_do_lado(entidade, e.formato),
        None => Err("TRS_BARRA: o contorno clicado não existe mais".to_owned()),
    };
    let (contorno, elevacao_m) = match lido {
        Ok(lido) => lido,
        Err(motivo) => {
            host.push_error(&motivo);
            return None;
        }
    };
    // A referência do corte vertical que este lançamento usa: a nova (dos três pontos), a mesma (a guardada) ou
    // nenhuma no plano. Sem ela, o erro sai antes da conta.
    let referencia: Result<Option<Referencia>, String> = match e.plano {
        Plano::NoLugar => Ok(None),
        Plano::VerticalNova => referencia_nova(pontos, e).map(Some),
        Plano::VerticalMesma => ultima.map(Some).ok_or_else(|| SEM_REFERENCIA.to_owned()),
    };
    let planejado =
        referencia.and_then(|rf| planejar_no_contorno(e, &contorno, elevacao_m, pt, None, rf));
    let planejado = match planejado {
        Ok(planejado) => planejado,
        Err(motivo) => {
            host.push_error(&motivo);
            return None;
        }
    };
    // Só a referência nova sai como «nova» (a mesma não troca nada).
    let nova_referencia = if e.plano == Plano::VerticalNova {
        planejado.referencia
    } else {
        None
    };
    let janela = JanelaDoLancamento {
        campos,
        alvo: Alvo::Lado { handle, clique: pt },
        referencia: planejado.referencia,
        ancora: planejado.ancora,
    };
    let criou = desenhar_montagem(
        host,
        e,
        &planejado.montagem,
        planejado.pose,
        planejado.aviso,
        janela,
    );
    if criou { nova_referencia } else { None }
}

/// Referência nova a partir dos três pontos do pedido (`VerticalNova`). Sem os três, o pedido está incompleto.
fn referencia_nova(pontos: Option<[[f64; 3]; 3]>, e: &Escolhas) -> Result<Referencia, String> {
    match pontos {
        Some([r, a, b]) => barra_contorno::referencia_de(r, a, b, e.cota_ref_m),
        None => Err(incompleto()),
    }
}

/// Desenha o conjunto: uma `Polyline3D` por barra (na camada da bitola, com o carimbo `CONJUNTO`) e o registro
/// de conjuntos, num só grupo de desfazer. Se o desenho recusar alguma barra, ou o registro não gravar, as barras
/// já criadas saem de novo: nada fica pela metade. Os dois modos passam por aqui; o `aviso` (folga) sai depois
/// da mensagem final e não impede o lançamento. Devolve `true` só se o conjunto foi criado e gravado.
///
/// Depois de gravar o registro, no mesmo grupo, guarda os dados da janela (`ARMADURA_CONJUNTOS_JANELA`): tira os que
/// não têm mais conjunto e acrescenta os deste. Se isso falha, o lançamento vale e sai um aviso.
fn desenhar_montagem(
    host: &mut dyn HostApi,
    e: &Escolhas,
    montagem: &Montagem,
    pose: Pose,
    aviso: Option<String>,
    janela: JanelaDoLancamento,
) -> bool {
    let lista = match conjunto_dwg::lista_do_desenho(host) {
        Ok(lista) => lista.unwrap_or_default(),
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}; nada foi criado"));
            return false;
        }
    };
    let mut registro = match conjunto_dwg::ler_registro(host) {
        Ok(registro) => registro,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}; nada foi criado"));
            return false;
        }
    };
    let novo = NovoConjunto {
        aco: e.aco,
        bitola: e.bitola,
        uso: montagem.uso,
        receita: montagem.receita.clone(),
        origem_m: pose.origem_m,
        eixo_x: pose.eixo_x,
        eixo_y: pose.eixo_y,
        distribuicao: montagem.distribuicao,
        cobrimento_cm: montagem.cobrimento_cm,
    };
    let (id, pos) = match registro.inserir(&lista, novo) {
        Ok(par) => par,
        Err(erro) => {
            host.push_error(&format!("{COMANDO}: {erro}"));
            return false;
        }
    };
    let entidades = match registro.conjuntos.iter().find(|c| c.id == id) {
        Some(conjunto) => entidades_do_conjunto(conjunto),
        None => Err(format!("{COMANDO}: conjunto {id} não está no registro")),
    };
    let entidades = match entidades {
        Ok(entidades) => entidades,
        Err(motivo) => {
            host.push_error(&motivo);
            return false;
        }
    };
    let total = entidades.len();
    let dados = DadosJanela {
        id,
        campos: janela.campos,
        alvo: janela.alvo,
        referencia: janela.referencia,
        ancora: janela.ancora,
    };

    host.begin_undo_group(ROTULO_DESFAZER);
    // As barras vêm antes do registro: se a base recusar alguma, o registro não é tocado.
    let criadas = criar_em_lotes(host, entidades);
    let mut aviso_janela: Option<String> = None;
    let erro = if criadas != total {
        let ficaram = apagar_do_conjunto(host, id);
        Some(com_ficaram(mensagem_recusa(total, criadas), ficaram))
    } else {
        match conjunto_dwg::gravar_registro(host, &registro) {
            Ok(()) => {
                aviso_janela = match conjunto_janela::atualizar(host, &registro, Some(dados)) {
                    Ok(0) => None,
                    Ok(perdidos) => Some(conjunto_janela::aviso_perdidos(COMANDO, perdidos)),
                    Err(motivo) => Some(format!(
                        "{COMANDO}: aviso: os dados da janela não foram guardados ({motivo}); o conjunto não poderá ser editado"
                    )),
                };
                None
            }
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
        return false;
    }
    host.push_info(&mensagem_final(COMANDO, e, montagem, pos));
    if let Some(aviso) = aviso {
        host.push_info(&aviso);
    }
    if let Some(aviso) = aviso_janela {
        host.push_info(&aviso);
    }
    // Aço e bitola que não existem juntos (NBR 7480, 4.1): um aviso, e a barra segue como está.
    if let Some(texto) = aco_lista::aviso_aco_bitola(e.aco, e.bitola) {
        host.push_info(&format!("TRS_BARRA: aviso: {texto}"));
    }
    true
}

/// Entidades 3D de um conjunto do registro: uma `Polyline3D` por barra, na camada da bitola e com o carimbo `CONJUNTO`
/// do id. Usado pelo `TRS_BARRA` (criação) e pelo `TRS_CONJUNTOSINCRONIZAR` (redesenho). Os eixos vêm da receita.
pub(crate) fn entidades_do_conjunto(
    conjunto: &ConjuntoModelado,
) -> Result<Vec<EntityType>, String> {
    let eixos = conjunto
        .eixos_m(conjunto_dwg::PASSO_GRAUS.to_radians())
        .map_err(|erro| format!("{COMANDO}: {erro}"))?;
    let camada = camada_bitola(conjunto.bitola.diametro_mm() / 1000.0);
    Ok(eixos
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
                .add_record(conjunto_dwg::carimbo_conjunto(conjunto.id));
            entidade
        })
        .collect())
}

/// Apaga do desenho as barras do conjunto `id` (retrocesso de uma criação ou gravação que falhou). Devolve quantas
/// barras ficaram, que a base recusou apagar.
pub(crate) fn apagar_do_conjunto(host: &mut dyn HostApi, id: u32) -> usize {
    let alvo = conjunto_dwg::handles_dos_conjuntos(host, &[id]);
    conjunto_dwg::apagar_entidades(host, &alvo).recusou
}

/// Acrescenta ao erro, quando o retrocesso não apagou tudo, quantas barras ficaram no desenho sem conjunto.
pub(crate) fn com_ficaram(motivo: String, ficaram: usize) -> String {
    if ficaram == 0 {
        motivo
    } else {
        format!("{motivo}; {ficaram} barra(s) ficaram no desenho sem conjunto: apague-as à mão")
    }
}

/// Mensagem de criação que a base recusou: uma barra, ou quantas faltaram.
pub(crate) fn mensagem_recusa(total: usize, criadas: usize) -> String {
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
pub(crate) fn decimal(valor: f64, casas: usize) -> String {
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
pub(crate) fn mensagem_final(comando: &str, e: &Escolhas, m: &Montagem, pos: u32) -> String {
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
        "{comando}: N{pos}, {n} × {} Ø{} {}, cotas {cotas} cm, C = {} cm (corte {} cm){passo}, {} kg{acima}",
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
            plano: Plano::NoLugar,
            cota_ref_m: 0.0,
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
                referencia_pontos: None,
                campos: Vec::new(),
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
    fn nome_com_separador_da_erro_antes_do_clique() {
        let _g = trava();
        let mut host = FakeHost::default();
        let pedido = Pedido {
            escolhas: u_n96(),
            ponto: None,
            alvo: None,
            referencia_pontos: None,
            campos: vec![(
                conjunto_janela::ID_NOME_PECA.to_owned(),
                CampoJanela::Texto("a|b".to_owned()),
            )],
        };
        despachar_inserir_em(&mut host, Some((Instant::now(), pedido)), Instant::now());
        assert_eq!(
            host.erros,
            vec!["TRS_BARRA: nome da peça não pode ter «|»".to_owned()]
        );
        assert_eq!(host.janelas, 0, "nenhum passo de clique começou");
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
        assert_eq!(controles.len(), 17, "16 controles e o texto de ajuda");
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
                "plano",
                "cota_ref",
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
                "nome_peca",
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
                assert_eq!(options.len(), 3);
                assert_eq!(
                    options[*default_index],
                    "Planta ou desenho no lugar (repete em Z)"
                );
            }
            _ => panic!("plano deve ser Choice"),
        }
        match controles[2] {
            DialogControl::Text { label, default, .. } => {
                assert_eq!(
                    label,
                    "Corte vertical: cota real do ponto de referência (m)"
                );
                assert_eq!(default, "0");
            }
            _ => panic!("cota de referência deve ser Text"),
        }
        match controles[3] {
            DialogControl::Choice {
                options,
                default_index,
                ..
            } => {
                let textos: Vec<&str> = options.iter().map(String::as_str).collect();
                assert_eq!(
                    textos,
                    vec![
                        "Reta",
                        "L",
                        "U",
                        "Estribo",
                        "Livre (polilinha aberta = eixo da barra)"
                    ]
                );
                assert_eq!(*default_index, 1);
            }
            _ => panic!("formato deve ser Choice"),
        }
        match controles[5] {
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
        match controles[4] {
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
            (6, "Cota a (cm)", ""),
            (7, "Cota b (cm)", ""),
            (8, "Cota c (cm)", ""),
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
        for indice in [9, 10] {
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
            referencia_pontos: None,
            campos: Vec::new(),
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
                referencia_pontos: None,
                campos: Vec::new(),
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

    /// Parte 1B: `TRS_BARRA` avisa a barra fora da faixa do aço (CA-60 acima de Ø10 e CA-50 abaixo de Ø6,3); CA-60 de Ø5 não avisa.
    #[test]
    fn n01_trs_barra_avisa_aco_e_bitola_fora_da_faixa() {
        let _t = trava();
        let casos: [(Aco, Bitola, Option<&str>); 3] = [
            (
                Aco::CA60,
                Bitola::D12_5,
                Some("CA-60 com Ø12,5 mm; o fio CA-60 vai até Ø10 mm (NBR 7480, 4.1)"),
            ),
            (
                Aco::CA50,
                Bitola::D5,
                Some("CA-50 com Ø5 mm; a barra CA-50 começa em Ø6,3 mm (NBR 7480, 4.1)"),
            ),
            (Aco::CA60, Bitola::D5, None),
        ];
        for (aco, bitola, texto) in casos {
            let mut host = FakeHost::default();
            let e = esc(Formato::L, aco, bitola, 120.0, 30.0, 0.0, None, None);
            desenhar(&mut host, &e, [0.0, 0.0, 0.0], Vec::new());
            assert!(host.erros.is_empty(), "{:?}", host.erros);
            match texto {
                Some(t) => assert_eq!(
                    host.infos.last().map(String::as_str),
                    Some(format!("TRS_BARRA: aviso: {t}").as_str()),
                    "{:?}",
                    host.infos
                ),
                None => assert!(
                    !host.infos.iter().any(|m| m.contains("NBR 7480")),
                    "{:?}",
                    host.infos
                ),
            }
        }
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
            plano: Plano::NoLugar,
            cota_ref_m: 0.0,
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
                    referencia_pontos: None,
                    campos: Vec::new(),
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
            plano: Plano::NoLugar,
            cota_ref_m: 0.0,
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
                referencia_pontos: None,
                campos: Vec::new(),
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
                referencia_pontos: None,
                campos: Vec::new(),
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
                referencia_pontos: None,
                campos: Vec::new(),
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

    /// Escolhas do Livre no contorno: o U de `escolha_u_contorno` com o formato trocado (sem cotas, sem ganchos).
    fn escolha_livre(peca: Option<Peca>) -> Escolhas {
        Escolhas {
            formato: Formato::Livre,
            bitola: Bitola::D20,
            ..escolha_u_contorno(peca)
        }
    }

    /// Polilinha de metros no plano XY do desenho (elevação 0), aberta ou fechada.
    fn linha_no_desenho(host: &mut FakeHost, pontos: &[(f64, f64)], fechada: bool) -> Handle {
        let mut p =
            LwPolyline::from_points(pontos.iter().map(|(x, y)| Vector2::new(*x, *y)).collect());
        p.is_closed = fechada;
        host.add_entity(EntityType::LwPolyline(p))
    }

    /// Os cinco lados do A69: `cinco_lados` do protótipo dividido por 100 (metros).
    const CINCO_LADOS_M: [(f64, f64); 6] = [
        (0.0, 0.0),
        (0.0, -0.32),
        (1.77, -0.32),
        (1.77, 0.36),
        (1.03, 0.36),
        (1.03, -2.28),
    ];

    fn peca_1m_quatro() -> Option<Peca> {
        Some(Peca {
            peca_m: 1.0,
            cobrimento_cm: 5.0,
            regra: RegraDistribuicao::Quantidade(4),
        })
    }

    #[test]
    fn livre_cinco_lados_no_lugar_da_quatro_barras_e_a_mensagem_com_as_cotas() {
        let mut host = FakeHost::default();
        let h = linha_no_desenho(&mut host, &CINCO_LADOS_M, false);
        desenhar_no_contorno(
            &mut host,
            &escolha_livre(peca_1m_quatro()),
            h,
            [0.0, 0.0, 0.0],
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(barras_do_conjunto(&host).len(), 4);
        let msg = host.infos.join("\n");
        assert!(
            msg.contains("4 × Livre Ø20 CA-50, cotas 33 × 179 × 70 × 76 × 265 cm, C = 599,55 cm"),
            "{msg}"
        );
        assert!(
            !msg.contains("aviso"),
            "Livre não tem aviso de folga: {msg}"
        );
    }

    #[test]
    fn livre_polilinha_fechada_recusa_com_o_texto_proprio() {
        let mut host = FakeHost::default();
        let h = linha_no_desenho(
            &mut host,
            &[(0.0, 0.0), (4.0, 0.0), (4.0, 0.3), (0.0, 0.3)],
            true,
        );
        desenhar_no_contorno(&mut host, &escolha_livre(peca_3m_15()), h, [0.0, 0.0, 0.0]);
        assert_eq!(
            host.erros,
            vec!["TRS_BARRA: o formato Livre pede uma polilinha aberta".to_owned()]
        );
        assert!(barras_do_conjunto(&host).is_empty());
    }

    #[test]
    fn polilinha_aberta_com_u_mantem_a_mensagem_de_hoje() {
        let mut host = FakeHost::default();
        let h = linha_no_desenho(
            &mut host,
            &[(0.0, 0.0), (4.0, 0.0), (4.0, 0.3), (0.0, 0.3)],
            false,
        );
        desenhar_no_contorno(
            &mut host,
            &escolha_u_contorno(peca_3m_15()),
            h,
            [4.02, 0.15, 0.0],
        );
        assert_eq!(
            host.erros,
            vec!["TRS_BARRA: o objeto clicado não é uma polilinha fechada".to_owned()]
        );
    }

    #[test]
    fn livre_linha_com_volta_de_180_recusa_com_o_texto_da_linha() {
        let mut host = FakeHost::default();
        let h = linha_no_desenho(&mut host, &[(0.0, 0.0), (1.0, 0.0), (0.0, 0.0)], false);
        desenhar_no_contorno(
            &mut host,
            &escolha_livre(peca_1m_quatro()),
            h,
            [0.0, 0.0, 0.0],
        );
        assert_eq!(
            host.erros,
            vec![
                "TRS_BARRA: a polilinha aberta não serve: menos de 2 pontos ou volta de 180°"
                    .to_owned()
            ]
        );
    }

    #[test]
    fn livre_com_normal_que_nao_e_z_recusa() {
        let mut host = FakeHost::default();
        let mut p = LwPolyline::from_points(
            CINCO_LADOS_M
                .iter()
                .map(|(x, y)| Vector2::new(*x, *y))
                .collect(),
        );
        p.normal = Vector3::new(0.0, 0.0, -1.0);
        let h = host.add_entity(EntityType::LwPolyline(p));
        desenhar_no_contorno(
            &mut host,
            &escolha_livre(peca_1m_quatro()),
            h,
            [0.0, 0.0, 0.0],
        );
        assert_eq!(
            host.erros,
            vec![
                "TRS_BARRA: o contorno tem de estar no plano XY do desenho (normal +Z)".to_owned()
            ]
        );
    }

    #[test]
    fn livre_com_gancho_recusa_antes_do_clique() {
        let peca = peca_1m_quatro();
        let com_inicio = Escolhas {
            gancho_inicio: Some(AnguloGancho::G90),
            ..escolha_livre(peca)
        };
        assert_eq!(
            validar_sem_contorno(&com_inicio),
            Err(
                "TRS_BARRA: o formato Livre não usa gancho; desenhe a ponta na polilinha"
                    .to_owned()
            )
        );
        let com_fim = Escolhas {
            gancho_fim: Some(AnguloGancho::G180),
            ..escolha_livre(peca)
        };
        assert_eq!(
            validar_sem_contorno(&com_fim),
            Err(
                "TRS_BARRA: o formato Livre não usa gancho; desenhe a ponta na polilinha"
                    .to_owned()
            )
        );
        assert_eq!(validar_sem_contorno(&escolha_livre(peca)), Ok(()));
    }

    #[test]
    fn livre_por_cotas_recusa_com_o_texto_do_modo() {
        assert_eq!(
            montar(&escolha_livre(None)).err().as_deref(),
            Some(
                "TRS_BARRA: o formato Livre sai de uma polilinha aberta; escolha o lançamento \"No contorno\""
            )
        );
    }

    #[test]
    fn livre_pede_a_linha_no_prompt_do_clique() {
        let pedido = Pedido {
            escolhas: escolha_livre(None),
            ponto: None,
            alvo: None,
            referencia_pontos: None,
            campos: Vec::new(),
        };
        assert_eq!(
            PegarLado { pedido }.prompt(),
            "TRS_BARRA: clique na polilinha aberta que é o eixo da barra"
        );
    }

    #[test]
    fn livre_guarda_a_ancora_que_o_formato_atual_le() {
        let contorno: Vec<Ponto2> = CINCO_LADOS_M
            .iter()
            .map(|(x, y)| Ponto2::novo(x * 100.0, y * 100.0))
            .collect();
        let planejado = planejar_no_contorno(
            &escolha_livre(peca_1m_quatro()),
            &contorno,
            0.0,
            [0.0, 0.0, 0.0],
            None,
            None,
        )
        .expect("planejado");
        assert_eq!(
            planejado.ancora,
            Some(Ancora {
                lado: 0,
                perto_do_inicio: true,
                vertices: 6,
                vertice: 0,
                anti_horario: false,
            })
        );
        assert!(planejado.aviso.is_none());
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

    // ---- Parte 3C: corte vertical (plano, referência de 3 pontos, mesma referência) ----

    /// Pontos do A12 (m): R no canto do desenho (100; 50), A e B na planta UTM, a linha de corte em +Y.
    fn pontos_a12() -> [[f64; 3]; 3] {
        [
            [100.0, 50.0, 0.0],
            [650000.0, 7000000.0, 0.0],
            [650000.0, 7000010.0, 0.0],
        ]
    }

    /// Desenho do A12: o contorno 4 × 0,3 m em (100; 50) m, com elevação 7 (que o corte vertical ignora).
    fn a12_no_desenho(host: &mut FakeHost) -> Handle {
        let mut p = LwPolyline::from_points(vec![
            Vector2::new(100.0, 50.0),
            Vector2::new(104.0, 50.0),
            Vector2::new(104.0, 50.3),
            Vector2::new(100.0, 50.3),
        ]);
        p.is_closed = true;
        p.elevation = 7.0;
        host.add_entity(EntityType::LwPolyline(p))
    }

    /// Escolhas do corte vertical: U 56/56 com cobrimento 5, a peça dada, o plano e a cota do campo.
    fn escolha_vertical(plano: Plano, peca: Option<Peca>, cota_m: f64) -> Escolhas {
        Escolhas {
            plano,
            cota_ref_m: cota_m,
            peca,
            ..escolha_u_contorno(None)
        }
    }

    /// Pedido de um corte vertical: o clique (650000+; 7000000+) no lado do A12, e os pontos da referência, se houver.
    fn pedido_vertical(
        e: Escolhas,
        alvo: Handle,
        clique: [f64; 3],
        pontos: Option<[[f64; 3]; 3]>,
    ) -> Option<(Instant, Pedido)> {
        Some((
            Instant::now(),
            Pedido {
                escolhas: e,
                ponto: None,
                alvo: Some((alvo, clique)),
                referencia_pontos: pontos,
                campos: Vec::new(),
            },
        ))
    }

    /// Clique do A12 no lado da direita (104,02; 50,15) m, à altura 102,5.
    const CLIQUE_A12: [f64; 3] = [104.02, 50.15, 102.5];

    #[test]
    fn plano_e_cota_da_janela_so_valem_no_contorno_e_com_a_opcao_certa() {
        let mut m = mapa_contorno(2, "56", "394", "56", "5", "");
        // Sem o campo de plano, vale «no lugar»; com o índice 1, a nova referência.
        assert_eq!(escolhas_de(&m).plano, Plano::NoLugar);
        m.insert(
            ID_PLANO.to_owned(),
            DialogValue::Choice {
                index: 1,
                text: String::new(),
            },
        );
        m.insert(ID_COTA_REF.to_owned(), DialogValue::Text("102,5".into()));
        let nova = escolhas_de(&m);
        assert_eq!(nova.plano, Plano::VerticalNova);
        assert!(perto(nova.cota_ref_m, 102.5, 1e-9), "{}", nova.cota_ref_m);
        assert!(nova.erro_cota.is_none(), "{:?}", nova.erro_cota);
        m.insert(ID_COTA_REF.to_owned(), DialogValue::Text("-3.25".into()));
        assert!(perto(escolhas_de(&m).cota_ref_m, -3.25, 1e-9));
        m.insert(ID_COTA_REF.to_owned(), DialogValue::Text("abc".into()));
        assert_eq!(
            escolhas_de(&m).erro_cota.as_deref(),
            Some("TRS_BARRA: cota de referência \"abc\" não é um número")
        );
        // A cota não é lida nas outras opções: «mesma referência», «no lugar» e «por cotas».
        m.insert(
            ID_PLANO.to_owned(),
            DialogValue::Choice {
                index: 2,
                text: String::new(),
            },
        );
        assert_eq!(escolhas_de(&m).plano, Plano::VerticalMesma);
        assert!(escolhas_de(&m).erro_cota.is_none());
        m.insert(
            ID_PLANO.to_owned(),
            DialogValue::Choice {
                index: 0,
                text: String::new(),
            },
        );
        assert!(escolhas_de(&m).erro_cota.is_none());
        m.insert(
            ID_PLANO.to_owned(),
            DialogValue::Choice {
                index: 1,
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
        let por_cotas = escolhas_de(&m);
        assert_eq!(por_cotas.plano, Plano::NoLugar);
        assert!(por_cotas.erro_cota.is_none());
    }

    #[test]
    fn plano_ausente_ou_de_tipo_errado_vale_no_lugar() {
        let mut m = mapa_contorno(2, "56", "394", "56", "5", "");
        m.insert(ID_PLANO.to_owned(), DialogValue::Text("1".into()));
        assert_eq!(escolhas_de(&m).plano, Plano::NoLugar);
        m.insert(
            ID_PLANO.to_owned(),
            DialogValue::Choice {
                index: 7,
                text: String::new(),
            },
        );
        assert_eq!(escolhas_de(&m).plano, Plano::NoLugar);
    }

    #[test]
    fn clique_no_lado_com_nova_referencia_pede_os_tres_pontos_antes_do_desenho() {
        let _t = trava();
        consumir();
        let pedido_de = |plano: Plano| Pedido {
            escolhas: escolha_vertical(plano, peca_3m_15(), 102.5),
            ponto: None,
            alvo: None,
            referencia_pontos: None,
            campos: Vec::new(),
        };
        let mut nova = PegarLado {
            pedido: pedido_de(Plano::VerticalNova),
        };
        let proximo = nova.on_object_pick(Handle::new(5), CLIQUE_A12);
        assert!(
            matches!(proximo, CommandStep::Dispatch(ref c) if c.as_str() == COMANDO_REFERENCIA)
        );
        assert!(consumir().is_some(), "o clique guarda o pedido");
        // «Mesma» e «no lugar» desenham logo.
        for plano in [Plano::VerticalMesma, Plano::NoLugar] {
            let mut passo = PegarLado {
                pedido: pedido_de(plano),
            };
            let proximo = passo.on_object_pick(Handle::new(5), CLIQUE_A12);
            assert!(
                matches!(proximo, CommandStep::Dispatch(ref c) if c.as_str() == COMANDO_EXECUTAR)
            );
            consumir();
        }
    }

    #[test]
    fn passo_de_referencia_pede_r_a_b_e_guarda_no_terceiro() {
        let _t = trava();
        consumir();
        let mut host = FakeHost::default();
        let pedido = Pedido {
            escolhas: escolha_vertical(Plano::VerticalNova, peca_3m_15(), 102.5),
            ponto: None,
            alvo: Some((Handle::new(5), CLIQUE_A12)),
            referencia_pontos: None,
            campos: Vec::new(),
        };
        despachar_referencia_em(&mut host, Some((Instant::now(), pedido)), Instant::now());
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(host.janelas, 1);
        let mut passo = host.janela_aberta.take().expect("passo de referência");
        let [r, a, b] = pontos_a12();
        assert_eq!(
            passo.prompt(),
            "TRS_BARRA: ponto R (ponto do desenho do corte)"
        );
        assert!(matches!(passo.on_point(r), CommandStep::NeedPoint));
        assert_eq!(
            passo.prompt(),
            "TRS_BARRA: ponto A (lugar real de R na planta)"
        );
        assert!(matches!(passo.on_point(a), CommandStep::NeedPoint));
        assert_eq!(
            passo.prompt(),
            "TRS_BARRA: ponto B (outro ponto da linha de corte, sentido do +X do desenho)"
        );
        let fim = passo.on_point(b);
        assert!(matches!(fim, CommandStep::Dispatch(ref c) if c.as_str() == COMANDO_EXECUTAR));
        let (instante, guardado) = consumir().expect("pedido guardado pelo terceiro ponto");
        assert!(
            !vencido(instante, Instant::now()),
            "a hora é a do terceiro ponto"
        );
        assert_eq!(guardado.referencia_pontos, Some(pontos_a12()));
        assert_eq!(guardado.alvo, Some((Handle::new(5), CLIQUE_A12)));
    }

    #[test]
    fn passo_de_referencia_sem_pedido_ou_vencido_da_erro_e_nao_inicia() {
        let mut host = FakeHost::default();
        despachar_referencia_em(&mut host, None, Instant::now());
        assert_eq!(
            host.erros,
            vec!["TRS_BARRA_REFERENCIA é interno; use TRS_BARRA".to_owned()]
        );
        let mut host = FakeHost::default();
        let pedido = Pedido {
            escolhas: escolha_vertical(Plano::VerticalNova, peca_3m_15(), 102.5),
            ponto: None,
            alvo: Some((Handle::new(5), CLIQUE_A12)),
            referencia_pontos: None,
            campos: Vec::new(),
        };
        let agora = Instant::now();
        despachar_referencia_em(
            &mut host,
            Some((agora, pedido)),
            agora + Duration::from_secs(11),
        );
        assert_eq!(
            host.erros,
            vec!["o pedido de TRS_BARRA venceu; rode TRS_BARRA de novo".to_owned()]
        );
        assert_eq!(host.janelas, 0);
    }

    #[test]
    fn mesma_referencia_sem_guardada_da_erro_no_passo_de_insercao() {
        let _t = trava();
        consumir();
        let mut host = FakeHost::default();
        let e = escolha_vertical(Plano::VerticalMesma, peca_3m_15(), 0.0);
        despachar_inserir_em_com(
            &mut host,
            pedido_contorno(e.clone(), None),
            Instant::now(),
            None,
            0,
        );
        assert_eq!(host.erros, vec![SEM_REFERENCIA.to_owned()]);
        assert_eq!(host.janelas, 0, "nada iniciado");
        // Com uma referência guardada, o passo de inserção segue para o clique no lado.
        let mut host = FakeHost::default();
        let rf =
            barra_contorno::referencia_de(pontos_a12()[0], pontos_a12()[1], pontos_a12()[2], 2.0)
                .expect("referência");
        despachar_inserir_em_com(
            &mut host,
            pedido_contorno(e, None),
            Instant::now(),
            Some(rf),
            0,
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(host.janelas, 1);
        consumir();
    }

    #[test]
    fn corte_vertical_a12_com_nova_referencia_bate_com_o_prototipo() {
        let mut host = FakeHost::default();
        let h = a12_no_desenho(&mut host);
        let e = escolha_vertical(Plano::VerticalNova, peca_3m_15(), 102.5);
        let nova = executar_com_ref(
            &mut host,
            pedido_vertical(e, h, CLIQUE_A12, Some(pontos_a12())),
            Instant::now(),
            None,
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(perto(nova.expect("referência nova").cota_m, 102.5, 1e-9));
        // Uma mensagem, sem aviso de folga; N1; 21 barras; C = 126,28 cm.
        assert_eq!(host.infos.len(), 1, "{:?}", host.infos);
        assert!(
            host.infos[0].contains("N1, 21 × U Ø12.5 CA-50, cotas 56 × 20 × 56 cm, C = 126,28 cm"),
            "{:?}",
            host.infos
        );
        let barras = barras_do_conjunto(&host);
        assert_eq!(barras.len(), 21);
        for b in &barras {
            assert_eq!(b.len(), 22);
            // Cada barra fica num x só, e a 1ª e a última estão em y = 7000003,39 com z 0,05625 e 0,24375 sobre 102,5.
            let x0 = b[0][0];
            assert!(b.iter().all(|v| perto(v[0], x0, 1e-6)), "{b:?}");
            assert!(perto(b[0][1], 7000003.39, 1e-6), "{:?}", b[0]);
            assert!(perto(b[21][1], 7000003.39, 1e-6), "{:?}", b[21]);
            let (z1, z2) = (b[0][2], b[21][2]);
            assert!(
                (perto(z1, 102.55625, 1e-6) && perto(z2, 102.74375, 1e-6))
                    || (perto(z1, 102.74375, 1e-6) && perto(z2, 102.55625, 1e-6)),
                "{z1} {z2}"
            );
        }
        // x do 1º eixo: 649997,05625 (menor), 649999,94375 (maior), passo 0,144375.
        let mut xs: Vec<f64> = barras.iter().map(|b| b[0][0]).collect();
        xs.sort_by(f64::total_cmp);
        assert!(perto(xs[0], 649997.05625, 1e-6), "{}", xs[0]);
        assert!(perto(xs[20], 649999.94375, 1e-6), "{}", xs[20]);
        for par in xs.windows(2) {
            assert!(perto(par[1] - par[0], 0.144375, 1e-6), "{par:?}");
        }
        let registro = conjunto_dwg::ler_registro(&host).expect("registro");
        assert_eq!(registro.conjuntos.len(), 1);
        assert_eq!(
            host.sequencia
                .iter()
                .filter(|s| s.starts_with("begin:"))
                .count(),
            1,
            "um grupo de desfazer"
        );
    }

    #[test]
    fn segundo_lancamento_com_mesma_referencia_usa_a_cota_guardada_e_nao_troca_a_referencia() {
        let mut host = FakeHost::default();
        let h = a12_no_desenho(&mut host);
        let primeiro = executar_com_ref(
            &mut host,
            pedido_vertical(
                escolha_vertical(Plano::VerticalNova, peca_3m_15(), 102.5),
                h,
                CLIQUE_A12,
                Some(pontos_a12()),
            ),
            Instant::now(),
            None,
        );
        let rf = primeiro.expect("referência");
        // Reta sem peça, no lado de baixo (y = 50 m), com a cota do campo (9) que não vale: a guardada é que vale.
        let reta = Escolhas {
            formato: Formato::Reta,
            pontas: (None, None),
            ..escolha_vertical(Plano::VerticalMesma, None, 9.0)
        };
        let mut h2 = host;
        let nova = executar_com_ref(
            &mut h2,
            pedido_vertical(reta, h, [102.0, 49.98, 0.0], None),
            Instant::now(),
            Some(rf),
        );
        assert!(nova.is_none(), "«mesma» não troca a referência");
        assert!(h2.erros.is_empty(), "{:?}", h2.erros);
        assert!(h2.infos[1].contains("N2, 1 × Reta"), "{:?}", h2.infos);
        let barras = barras_do_conjunto(&h2);
        assert_eq!(barras.len(), 22);
        let nova_barra = barras.iter().find(|b| b.len() == 2).expect("a Reta");
        let (p1, p2) = (nova_barra[0], nova_barra[1]);
        let esperado_1 = [650000.0, 7000000.05, 102.55625];
        let esperado_2 = [650000.0, 7000003.95, 102.55625];
        assert!(
            (perto3(p1, esperado_1) && perto3(p2, esperado_2))
                || (perto3(p1, esperado_2) && perto3(p2, esperado_1)),
            "{p1:?} {p2:?}"
        );
    }

    /// Compara duas posições 3D (m) com a tolerância do protótipo.
    fn perto3(p: [f64; 3], q: [f64; 3]) -> bool {
        p.iter().zip(q.iter()).all(|(a, b)| perto(*a, *b, 1e-6))
    }

    #[test]
    fn mesma_com_cota_guardada_de_2_m_sai_em_z_2_e_nao_na_cota_do_campo() {
        let mut host = FakeHost::default();
        let h = a12_no_desenho(&mut host);
        let rf =
            barra_contorno::referencia_de(pontos_a12()[0], pontos_a12()[1], pontos_a12()[2], 2.0)
                .expect("referência");
        let nova = executar_com_ref(
            &mut host,
            pedido_vertical(
                escolha_vertical(Plano::VerticalMesma, peca_3m_15(), 9.0),
                h,
                CLIQUE_A12,
                None,
            ),
            Instant::now(),
            Some(rf),
        );
        assert!(nova.is_none());
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let barras = barras_do_conjunto(&host);
        assert_eq!(barras.len(), 21);
        let menor = barras.iter().map(|b| b[0][2]).fold(f64::MAX, f64::min);
        assert!(perto(menor, 2.05625, 1e-6), "{menor}");
    }

    #[test]
    fn corte_vertical_que_nao_cabe_nao_troca_a_referencia_nem_desenha() {
        let mut host = FakeHost::default();
        let h = a12_no_desenho(&mut host);
        let mut e = escolha_vertical(Plano::VerticalNova, peca_3m_15(), 102.5);
        e.cobrimento_contorno = 16.0;
        let nova = executar_com_ref(
            &mut host,
            pedido_vertical(e, h, CLIQUE_A12, Some(pontos_a12())),
            Instant::now(),
            None,
        );
        assert!(nova.is_none());
        assert_eq!(
            host.erros,
            vec!["TRS_BARRA: a barra não cabe no contorno com cobrimento de 16 cm".to_owned()]
        );
        assert!(barras_do_conjunto(&host).is_empty());
    }

    #[test]
    fn nova_referencia_sem_os_tres_pontos_da_pedido_incompleto() {
        let mut host = FakeHost::default();
        let h = a12_no_desenho(&mut host);
        let nova = executar_com_ref(
            &mut host,
            pedido_vertical(
                escolha_vertical(Plano::VerticalNova, peca_3m_15(), 102.5),
                h,
                CLIQUE_A12,
                None,
            ),
            Instant::now(),
            None,
        );
        assert!(nova.is_none());
        assert_eq!(
            host.erros,
            vec!["TRS_BARRA: pedido incompleto; rode TRS_BARRA de novo".to_owned()]
        );
        assert!(barras_do_conjunto(&host).is_empty());
    }

    #[test]
    fn nova_referencia_com_a_igual_b_da_erro_e_nao_desenha() {
        let mut host = FakeHost::default();
        let h = a12_no_desenho(&mut host);
        let mut pontos = pontos_a12();
        pontos[2] = pontos[1];
        let nova = executar_com_ref(
            &mut host,
            pedido_vertical(
                escolha_vertical(Plano::VerticalNova, peca_3m_15(), 102.5),
                h,
                CLIQUE_A12,
                Some(pontos),
            ),
            Instant::now(),
            None,
        );
        assert!(nova.is_none());
        assert_eq!(
            host.erros,
            vec!["TRS_BARRA: os pontos A e B da linha de corte coincidem".to_owned()]
        );
        assert!(barras_do_conjunto(&host).is_empty());
    }

    #[test]
    fn mesma_sem_referencia_no_passo_de_desenho_da_erro() {
        let mut host = FakeHost::default();
        let h = a12_no_desenho(&mut host);
        let nova = executar_com_ref(
            &mut host,
            pedido_vertical(
                escolha_vertical(Plano::VerticalMesma, peca_3m_15(), 0.0),
                h,
                CLIQUE_A12,
                None,
            ),
            Instant::now(),
            None,
        );
        assert!(nova.is_none());
        assert_eq!(host.erros, vec![SEM_REFERENCIA.to_owned()]);
        assert!(barras_do_conjunto(&host).is_empty());
    }

    #[test]
    fn executar_guarda_a_referencia_nova_na_casca() {
        let _t = trava();
        let mut host = FakeHost::default();
        let h = a12_no_desenho(&mut host);
        let pedido = pedido_vertical(
            escolha_vertical(Plano::VerticalNova, peca_3m_15(), 102.5),
            h,
            CLIQUE_A12,
            Some(pontos_a12()),
        );
        executar_com(&mut host, pedido, Instant::now());
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        // A referência nova fica nos dados da janela do conjunto: é dali que a «mesma» dos próximos lê.
        let guardada = ultima_do_desenho(&host).expect("o desenho guarda a referência");
        assert!(perto(guardada.cota_m, 102.5, 1e-9));
    }

    #[test]
    fn corte_vertical_recusado_pelo_desenho_nao_troca_a_referencia() {
        let mut host = FakeHost::default();
        let h = a12_no_desenho(&mut host);
        host.recusa_entidades = true;
        let nova = executar_com_ref(
            &mut host,
            pedido_vertical(
                escolha_vertical(Plano::VerticalNova, peca_3m_15(), 102.5),
                h,
                CLIQUE_A12,
                Some(pontos_a12()),
            ),
            Instant::now(),
            None,
        );
        assert!(nova.is_none(), "recusado não guarda a referência");
        assert_eq!(
            host.erros,
            vec!["TRS_BARRA: o desenho recusou 21 de 21 barras".to_owned()]
        );
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes_dados_janela {
    use super::*;
    use crate::conjunto_dwg::{NOME_CONJUNTOS, ler_registro};
    use crate::conjunto_janela::{self, Alvo, CampoJanela, DadosJanela, NOME_JANELA};
    use crate::teste_host::FakeHost;
    use aco_lista::ListaDeFerros;
    use aco_lista::conjunto::RegistroConjuntos;
    use aco_lista::encosto::Distribuicao;
    use ocs_plugin_api::host::XRecordEntry;
    use ocs_plugin_api::host::document::entities::LwPolyline;
    use ocs_plugin_api::host::document::types::Vector2;

    /// U de 56 × 20 × 56, Ø12,5 CA-50, por cotas, sem peça (uma barra).
    fn u_por_cotas() -> Escolhas {
        Escolhas {
            modo: Modo::PorCotas,
            plano: Plano::NoLugar,
            cota_ref_m: 0.0,
            formato: Formato::U,
            aco: Aco::CA50,
            bitola: Bitola::D12_5,
            a: 56.0,
            b: 20.0,
            c: 56.0,
            erro_cota: None,
            gancho_inicio: None,
            gancho_fim: None,
            peca: None,
            pontas: (None, None),
            cobrimento_contorno: 0.0,
        }
    }

    /// U no contorno (cotas da ponta: 56, 56), cobrimento 5, no plano dado; a cota do campo (m) só vale no vertical.
    fn u_no_contorno(plano: Plano, cota_m: f64) -> Escolhas {
        Escolhas {
            modo: Modo::NoContorno,
            plano,
            cota_ref_m: cota_m,
            formato: Formato::U,
            aco: Aco::CA50,
            bitola: Bitola::D12_5,
            a: 0.0,
            b: 0.0,
            c: 0.0,
            erro_cota: None,
            gancho_inicio: None,
            gancho_fim: None,
            peca: None,
            pontas: (Some(56.0), Some(56.0)),
            cobrimento_contorno: 5.0,
        }
    }

    /// Campos de janela de exemplo, na ordem alfabética que `campos_do_mapa` dá.
    fn campos_exemplo() -> Vec<(String, CampoJanela)> {
        vec![
            ("a".to_owned(), CampoJanela::Texto("56".into())),
            ("formato".to_owned(), CampoJanela::Indice(2)),
        ]
    }

    /// Polilinha fechada 4 × 0,3 m em (0; 0), elevação 0: o contorno do U (400 × 30 cm).
    fn retangulo_utm(host: &mut FakeHost) -> Handle {
        let mut p = LwPolyline::from_points(vec![
            Vector2::new(0.0, 0.0),
            Vector2::new(4.0, 0.0),
            Vector2::new(4.0, 0.3),
            Vector2::new(0.0, 0.3),
        ]);
        p.is_closed = true;
        host.add_entity(EntityType::LwPolyline(p))
    }

    /// Desenho do A12 (contorno em (100; 50) m, elevação 7), como no teste do corte vertical.
    fn a12(host: &mut FakeHost) -> Handle {
        let mut p = LwPolyline::from_points(vec![
            Vector2::new(100.0, 50.0),
            Vector2::new(104.0, 50.0),
            Vector2::new(104.0, 50.3),
            Vector2::new(100.0, 50.3),
        ]);
        p.is_closed = true;
        p.elevation = 7.0;
        host.add_entity(EntityType::LwPolyline(p))
    }

    /// Referência do A12: R (100; 50), A (650000; 7000000), B (650000; 7000010), cota 102,5.
    fn referencia_a12() -> Referencia {
        crate::barra_contorno::referencia_de(
            [100.0, 50.0, 0.0],
            [650000.0, 7000000.0, 0.0],
            [650000.0, 7000010.0, 0.0],
            102.5,
        )
        .expect("referência do A12")
    }

    fn pedido_por_cotas(
        e: Escolhas,
        ponto: [f64; 3],
        campos: Vec<(String, CampoJanela)>,
    ) -> Option<(Instant, Pedido)> {
        Some((
            Instant::now(),
            Pedido {
                escolhas: e,
                ponto: Some(ponto),
                alvo: None,
                referencia_pontos: None,
                campos,
            },
        ))
    }

    #[test]
    fn por_cotas_grava_a_linha_com_o_ponto_de_insercao_e_os_campos() {
        let mut host = FakeHost::default();
        executar_com(
            &mut host,
            pedido_por_cotas(u_por_cotas(), [1.0, 2.0, 0.0], campos_exemplo()),
            Instant::now(),
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let dados = conjunto_janela::ler(&host).expect("dados da janela");
        assert_eq!(
            dados,
            vec![DadosJanela {
                id: 1,
                campos: campos_exemplo(),
                alvo: Alvo::Ponto([1.0, 2.0, 0.0]),
                referencia: None,
                ancora: None,
            }]
        );
        // A linha tem o formato de texto que a edição vai ler.
        let linha = dados[0].para_linha().expect("linha");
        assert_eq!(linha, "W|1|a=t:56;formato=i:2|P,1,2,0|-|-");
    }

    #[test]
    fn por_cotas_purga_o_id_que_nao_esta_mais_no_registro() {
        let mut host = FakeHost::default();
        let antigo = DadosJanela {
            id: 5,
            campos: campos_exemplo(),
            alvo: Alvo::Ponto([9.0, 9.0, 0.0]),
            referencia: None,
            ancora: None,
        };
        conjunto_janela::gravar(&mut host, &[antigo]).expect("gravar");
        executar_com(
            &mut host,
            pedido_por_cotas(u_por_cotas(), [0.0, 0.0, 0.0], campos_exemplo()),
            Instant::now(),
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let ids: Vec<u32> = conjunto_janela::ler(&host)
            .expect("dados")
            .iter()
            .map(|d| d.id)
            .collect();
        assert_eq!(ids, vec![1]);
    }

    #[test]
    fn lancamento_com_linha_ilegivel_de_outro_id_nao_avisa_perda() {
        let mut host = FakeHost::default();
        // Um dado de janela de um id que não está no registro (id 7), ilegível: o lançamento grava o seu e não avisa
        // perda, porque o 7 não é conjunto que ainda exista. A linha sai do XRecord (a gravação regrava as legíveis).
        host.xrecords.insert(
            NOME_JANELA.to_owned(),
            vec![
                XRecordEntry::int16(70, 1),
                XRecordEntry::string(1, "W|7|lixo".to_owned()),
            ],
        );
        executar_com(
            &mut host,
            pedido_por_cotas(u_por_cotas(), [0.0, 0.0, 0.0], campos_exemplo()),
            Instant::now(),
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            !host.infos.iter().any(|i| i.contains("perderam")),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn lancamento_com_linha_ilegivel_de_conjunto_do_registro_avisa_a_perda() {
        let mut host = FakeHost::default();
        // Conjunto 1 já no registro e com a linha da janela ilegível: o lançamento do 2 avisa que o 1 perdeu.
        executar_com(
            &mut host,
            pedido_por_cotas(u_por_cotas(), [0.0, 0.0, 0.0], campos_exemplo()),
            Instant::now(),
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let linha_boa = conjunto_janela::ler(&host).expect("dados")[0]
            .para_linha()
            .expect("linha");
        host.xrecords.insert(
            NOME_JANELA.to_owned(),
            vec![
                XRecordEntry::int16(70, 1),
                XRecordEntry::string(1, linha_boa),
                XRecordEntry::string(1, "W|1|lixo".to_owned()),
            ],
        );
        executar_com(
            &mut host,
            pedido_por_cotas(u_por_cotas(), [0.0, 0.0, 0.0], campos_exemplo()),
            Instant::now(),
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            host.infos.iter().any(|i| i
                == "TRS_BARRA: aviso: 1 conjunto(s) perderam os dados da janela (linha ilegível) e não poderão ser editados"),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn dados_ilegiveis_nao_desfazem_o_lancamento_e_dao_aviso() {
        let mut host = FakeHost::default();
        // Esquema 2: a leitura dos dados falha, o registro e as barras seguem.
        host.xrecords
            .insert(NOME_JANELA.to_owned(), vec![XRecordEntry::int16(70, 2)]);
        executar_com(
            &mut host,
            pedido_por_cotas(u_por_cotas(), [0.0, 0.0, 0.0], campos_exemplo()),
            Instant::now(),
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(ler_registro(&host).expect("registro").conjuntos.len(), 1);
        let barras = host
            .doc
            .entities()
            .filter(|e| conjunto_dwg::id_do_carimbo(e) == Some(1))
            .count();
        assert_eq!(barras, 1);
        assert!(host.sujo);
        assert_eq!(
            host.infos.last().map(String::as_str),
            Some(
                "TRS_BARRA: aviso: os dados da janela não foram guardados (esquema dos dados da janela 2 desconhecido (esperado 1)); o conjunto não poderá ser editado"
            )
        );
        // Um grupo de desfazer, e o registro gravado dentro dele.
        assert_eq!(
            host.sequencia
                .iter()
                .filter(|s| s.starts_with("begin:"))
                .count(),
            1
        );
        assert_eq!(
            host.xrecords[NOME_JANELA].len(),
            1,
            "o XRecord inválido não foi regravado"
        );
    }

    #[test]
    fn falha_ao_gravar_o_registro_com_retrocesso_parcial_diz_quantas_ficaram() {
        // Cria 21 barras (U com peça de 3 m, espaçamento 15); o registro falha ao ser criado; o retrocesso recusa a
        // última remoção: 1 barra fica e a mensagem tem de dizer isso (N22).
        let mut host = FakeHost {
            falha_create: true,
            recusa_remocao_a_partir_de: Some(20),
            ..FakeHost::default()
        };
        let peca = Some(Peca {
            peca_m: 3.0,
            cobrimento_cm: 5.0,
            regra: RegraDistribuicao::Espacamento(15.0),
        });
        let e = Escolhas {
            peca,
            ..u_por_cotas()
        };
        executar_com(
            &mut host,
            pedido_por_cotas(e, [0.0, 0.0, 0.0], Vec::new()),
            Instant::now(),
        );
        assert_eq!(
            host.erros,
            vec!["TRS_BARRA: não gravou o registro de conjuntos: falha simulada ao criar o XRecord; 1 barra(s) ficaram no desenho sem conjunto: apague-as à mão".to_owned()]
        );
        assert!(!host.xrecords.contains_key(NOME_CONJUNTOS));
        assert!(!host.xrecords.contains_key(NOME_JANELA));
    }

    #[test]
    fn no_contorno_grava_o_lado_clicado_e_o_ponto_do_clique() {
        let mut host = FakeHost::default();
        let h = retangulo_utm(&mut host);
        let clique = [4.02, 0.15, 0.0];
        let nova = desenhar_no_contorno_com(
            &mut host,
            &u_no_contorno(Plano::NoLugar, 0.0),
            h,
            clique,
            None,
            None,
            campos_exemplo(),
        );
        assert!(nova.is_none());
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let dados = conjunto_janela::ler(&host).expect("dados");
        assert_eq!(
            dados,
            vec![DadosJanela {
                id: 1,
                campos: campos_exemplo(),
                alvo: Alvo::Lado { handle: h, clique },
                referencia: None,
                ancora: Some(conjunto_janela::Ancora {
                    lado: 1,
                    perto_do_inicio: true,
                    vertices: 4,
                    vertice: 1,
                    anti_horario: true,
                }),
            }]
        );
    }

    #[test]
    fn corte_vertical_com_mesma_referencia_grava_a_referencia_usada_e_nao_a_troca() {
        let mut host = FakeHost::default();
        let h = a12(&mut host);
        let rf = referencia_a12();
        let clique = [104.02, 50.15, 102.5];
        let nova = desenhar_no_contorno_com(
            &mut host,
            &u_no_contorno(Plano::VerticalMesma, 102.5),
            h,
            clique,
            None,
            Some(rf),
            campos_exemplo(),
        );
        // «Mesma» não devolve referência nova (a guardada não muda), mas o desenho guarda a que usou.
        assert!(nova.is_none());
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let dados = conjunto_janela::ler(&host).expect("dados");
        assert_eq!(dados.len(), 1);
        assert_eq!(dados[0].referencia, Some(rf));
        assert_eq!(dados[0].alvo, Alvo::Lado { handle: h, clique });
    }

    #[test]
    fn corte_vertical_com_nova_referencia_grava_a_referencia_nova() {
        let mut host = FakeHost::default();
        let h = a12(&mut host);
        let clique = [104.02, 50.15, 102.5];
        let pontos = [
            [100.0, 50.0, 0.0],
            [650000.0, 7000000.0, 0.0],
            [650000.0, 7000010.0, 0.0],
        ];
        let nova = desenhar_no_contorno_com(
            &mut host,
            &u_no_contorno(Plano::VerticalNova, 102.5),
            h,
            clique,
            Some(pontos),
            None,
            campos_exemplo(),
        );
        assert_eq!(nova, Some(referencia_a12()));
        let dados = conjunto_janela::ler(&host).expect("dados");
        assert_eq!(dados[0].referencia, Some(referencia_a12()));
    }

    #[test]
    fn entidades_do_conjunto_sao_polilinhas_com_o_carimbo_e_a_camada_da_bitola() {
        let e = u_por_cotas();
        let registro = {
            let mut r = RegistroConjuntos::default();
            let novo = NovoConjunto {
                aco: e.aco,
                bitola: e.bitola,
                uso: UsoDobra::Barra,
                receita: Receita::u(56.0, 20.0, 56.0),
                origem_m: [0.0, 0.0, 0.0],
                eixo_x: EIXO_X,
                eixo_y: EIXO_Y,
                distribuicao: Distribuicao::unica(),
                cobrimento_cm: 0.0,
            };
            r.inserir(&ListaDeFerros::default(), novo).expect("inserir");
            r
        };
        let entidades = entidades_do_conjunto(&registro.conjuntos[0]).expect("entidades");
        assert_eq!(entidades.len(), 1);
        assert_eq!(conjunto_dwg::id_do_carimbo(&entidades[0]), Some(1));
        assert_eq!(entidades[0].common().layer, camada_bitola(0.0125));
    }
    /// Escolhas de um corte vertical no contorno: U 56/_/56, Ø12,5 CA-50, cobrimento 5, sem peça, com o plano dado.
    fn escolha_corte(plano: Plano, cota_m: f64) -> Escolhas {
        Escolhas {
            modo: Modo::NoContorno,
            plano,
            cota_ref_m: cota_m,
            formato: Formato::U,
            aco: Aco::CA50,
            bitola: Bitola::D12_5,
            a: 0.0,
            b: 0.0,
            c: 0.0,
            erro_cota: None,
            gancho_inicio: None,
            gancho_fim: None,
            peca: None,
            pontas: (Some(56.0), Some(56.0)),
            cobrimento_contorno: 5.0,
        }
    }

    /// N19: o passo de execução lê a referência do desenho para «mesma referência», sem que ninguém a passe.
    #[test]
    fn mesma_referencia_na_execucao_le_a_do_desenho() {
        let mut host = FakeHost::default();
        let h = a12(&mut host);
        let nova = Pedido {
            escolhas: escolha_corte(Plano::VerticalNova, 102.5),
            ponto: None,
            alvo: Some((h, [104.02, 50.15, 102.5])),
            referencia_pontos: Some([
                [100.0, 50.0, 0.0],
                [650000.0, 7000000.0, 0.0],
                [650000.0, 7000010.0, 0.0],
            ]),
            campos: campos_exemplo(),
        };
        executar_com(&mut host, Some((Instant::now(), nova)), Instant::now());
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let mesma = Pedido {
            escolhas: escolha_corte(Plano::VerticalMesma, 0.0),
            ponto: None,
            alvo: Some((h, [104.02, 50.15, 102.5])),
            referencia_pontos: None,
            campos: campos_exemplo(),
        };
        executar_com(&mut host, Some((Instant::now(), mesma)), Instant::now());
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(ler_registro(&host).expect("registro").conjuntos.len(), 2);
    }

    /// N6: «mesma referência» com linha ilegível na janela do desenho recusa no passo de inserção, antes do clique.
    #[test]
    fn mesma_referencia_com_linha_ilegivel_na_janela_recusa_no_passo_de_insercao() {
        let mut host = FakeHost::default();
        host.xrecords.insert(
            NOME_JANELA.to_owned(),
            vec![
                XRecordEntry::int16(70, 1),
                XRecordEntry::string(1, "W|9|lixo".to_owned()),
            ],
        );
        assert_eq!(ilegiveis_do_desenho(&host), 1);
        let pedido = Pedido {
            escolhas: escolha_corte(Plano::VerticalMesma, 0.0),
            ponto: None,
            alvo: None,
            referencia_pontos: None,
            campos: Vec::new(),
        };
        despachar_inserir_em(&mut host, Some((Instant::now(), pedido)), Instant::now());
        assert_eq!(host.erros, vec![JANELA_ILEGIVEL.to_owned()]);
        assert_eq!(host.janelas, 0, "nada iniciado");
    }

    /// N6: a regra da opção. Com linha ilegível recusa (mesmo com referência achada); sem, segue; cabeçalho que não
    /// se lê conta como uma linha ilegível; e «nova referência» não é afetada.
    #[test]
    fn validar_referencia_recusa_com_linha_ilegivel_e_so_na_mesma() {
        let rf = crate::barra_contorno::referencia_de(
            [100.0, 50.0, 0.0],
            [650000.0, 7000000.0, 0.0],
            [650000.0, 7000010.0, 0.0],
            102.5,
        )
        .expect("referência");
        let mesma = escolha_corte(Plano::VerticalMesma, 0.0);
        let nova = escolha_corte(Plano::VerticalNova, 102.5);
        assert_eq!(
            validar_referencia(&mesma, Some(rf), 1).err().as_deref(),
            Some(JANELA_ILEGIVEL)
        );
        assert!(validar_referencia(&mesma, Some(rf), 0).is_ok());
        assert!(validar_referencia(&nova, None, 3).is_ok());
        let mut cabecalho_ruim = FakeHost::default();
        cabecalho_ruim
            .xrecords
            .insert(NOME_JANELA.to_owned(), vec![XRecordEntry::int16(70, 2)]);
        assert_eq!(ilegiveis_do_desenho(&cabecalho_ruim), 1);
        assert_eq!(ilegiveis_do_desenho(&FakeHost::default()), 0);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes_janela_padroes {
    use super::*;

    /// Índice padrão de um Choice da janela (`None` se o id não existe ou não é Choice).
    fn padrao_de_choice(def: &DialogDef, id: &str) -> Option<usize> {
        def.rows
            .iter()
            .flat_map(|r| r.controls.iter())
            .find_map(|c| match c {
                DialogControl::Choice {
                    id: i,
                    default_index,
                    ..
                } if i == id => Some(*default_index),
                _ => None,
            })
    }

    /// Texto padrão de um Text da janela.
    fn padrao_de_texto(def: &DialogDef, id: &str) -> Option<String> {
        def.rows
            .iter()
            .flat_map(|r| r.controls.iter())
            .find_map(|c| match c {
                DialogControl::Text { id: i, default, .. } if i == id => Some(default.clone()),
                _ => None,
            })
    }

    #[test]
    fn sem_padroes_a_janela_e_a_de_sempre() {
        let def = janela_barra("TRSul: barra de armadura", &[]);
        assert_eq!(Some(def), JanelaBarra.modal_dialog());
    }

    #[test]
    fn indice_igual_ao_numero_de_opcoes_cai_no_padrao() {
        let padroes = vec![("bitola".to_owned(), CampoJanela::Indice(4))];
        assert_eq!(padrao_indice(&padroes, "bitola", 4), None);
        assert_eq!(padrao_indice(&padroes, "bitola", 5), Some(4));
    }

    #[test]
    fn padroes_trocam_indice_e_texto_do_que_cabe() {
        let padroes = vec![
            ("formato".to_owned(), CampoJanela::Indice(2)),
            ("bitola".to_owned(), CampoJanela::Indice(4)),
            ("a".to_owned(), CampoJanela::Texto("56".to_owned())),
            ("peca".to_owned(), CampoJanela::Texto("3".to_owned())),
        ];
        let def = janela_barra("T", &padroes);
        assert_eq!(padrao_de_choice(&def, "formato"), Some(2));
        assert_eq!(padrao_de_choice(&def, "bitola"), Some(4));
        assert_eq!(padrao_de_texto(&def, "a").as_deref(), Some("56"));
        assert_eq!(padrao_de_texto(&def, "peca").as_deref(), Some("3"));
        // Os que não estão nos padrões seguem o padrão de sempre.
        assert_eq!(padrao_de_choice(&def, "aco"), Some(0));
        assert_eq!(padrao_de_texto(&def, "cobrimento").as_deref(), Some("5"));
    }

    #[test]
    fn indice_fora_das_opcoes_e_tipo_errado_caem_no_padrao() {
        let padroes = vec![
            ("formato".to_owned(), CampoJanela::Indice(9)),
            ("modo".to_owned(), CampoJanela::Texto("1".to_owned())),
            ("a".to_owned(), CampoJanela::Indice(1)),
            (
                "espacamento".to_owned(),
                CampoJanela::Texto("20".to_owned()),
            ),
            ("plano".to_owned(), CampoJanela::Indice(2)),
        ];
        let def = janela_barra("T", &padroes);
        // Formato: 4 opções, o índice 9 não cabe: padrão L (1).
        assert_eq!(padrao_de_choice(&def, "formato"), Some(1));
        // Modo é Choice: texto guardado não serve, padrão 0.
        assert_eq!(padrao_de_choice(&def, "modo"), Some(0));
        // A é Text: índice guardado não serve, padrão vazio.
        assert_eq!(padrao_de_texto(&def, "a").as_deref(), Some(""));
        // Espaçamento é Text com texto guardado: vale o texto.
        assert_eq!(padrao_de_texto(&def, "espacamento").as_deref(), Some("20"));
        // Plano tem 3 opções: o índice 2 cabe.
        assert_eq!(padrao_de_choice(&def, "plano"), Some(2));
    }

    use crate::conjunto_janela::NOME_JANELA;
    use crate::teste_host::FakeHost;
    use ocs_plugin_api::host::XRecordEntry;

    fn perto(x: f64, y: f64, tol: f64) -> bool {
        (x - y).abs() <= tol
    }

    const SEM_REF_DESENHO: &str = "TRS_BARRA: este desenho ainda não tem referência de corte vertical; escolha \"nova referência\"";

    fn com_referencia(id: u32, cota: f64) -> DadosJanela {
        DadosJanela {
            id,
            campos: Vec::new(),
            alvo: Alvo::Ponto([0.0, 0.0, 0.0]),
            referencia: Some(Referencia {
                r: [0.0, 0.0],
                a: [0.0, 0.0],
                u: [1.0, 0.0],
                cota_m: cota,
            }),
            ancora: None,
        }
    }

    fn mesma_referencia() -> Escolhas {
        Escolhas {
            modo: Modo::NoContorno,
            plano: Plano::VerticalMesma,
            cota_ref_m: 0.0,
            formato: Formato::U,
            aco: Aco::CA50,
            bitola: Bitola::D12_5,
            a: 0.0,
            b: 0.0,
            c: 0.0,
            erro_cota: None,
            gancho_inicio: None,
            gancho_fim: None,
            peca: None,
            pontas: (Some(56.0), Some(56.0)),
            cobrimento_contorno: 5.0,
        }
    }

    fn pedido_de(e: Escolhas) -> Option<(Instant, Pedido)> {
        Some((
            Instant::now(),
            Pedido {
                escolhas: e,
                ponto: None,
                alvo: None,
                referencia_pontos: None,
                campos: Vec::new(),
            },
        ))
    }

    fn com_xrecord(entradas: Vec<XRecordEntry>) -> FakeHost {
        let mut host = FakeHost::default();
        host.xrecords.insert(NOME_JANELA.to_owned(), entradas);
        host
    }

    #[test]
    fn ultima_do_desenho_e_a_do_maior_id_que_tem_referencia() {
        let sem = DadosJanela {
            referencia: None,
            ..com_referencia(9, 0.0)
        };
        let dados = [
            com_referencia(1, 1.0),
            sem,
            com_referencia(4, 4.0),
            com_referencia(2, 2.0),
        ];
        let mut entradas = vec![XRecordEntry::int16(70, 1)];
        entradas.extend(
            dados
                .iter()
                .map(|d| XRecordEntry::string(1, d.para_linha().expect("linha"))),
        );
        let host = com_xrecord(entradas);
        assert!(ultima_do_desenho(&host).is_some_and(|r| perto(r.cota_m, 4.0, 1e-9)));
        assert_eq!(ultima_do_desenho(&FakeHost::default()), None);
        let so_sem = DadosJanela {
            referencia: None,
            ..com_referencia(3, 0.0)
        };
        let host = com_xrecord(vec![
            XRecordEntry::int16(70, 1),
            XRecordEntry::string(1, so_sem.para_linha().expect("linha")),
        ]);
        assert_eq!(ultima_do_desenho(&host), None);
    }

    #[test]
    fn ultima_do_desenho_le_so_o_que_se_le() {
        // Linha ruim no meio: vale a referência da linha legível.
        let linha = com_referencia(4, 4.0).para_linha().expect("linha");
        let host = com_xrecord(vec![
            XRecordEntry::int16(70, 1),
            XRecordEntry::string(1, "W|9|lixo".to_owned()),
            XRecordEntry::string(1, linha),
        ]);
        assert!(ultima_do_desenho(&host).is_some_and(|r| perto(r.cota_m, 4.0, 1e-9)));
        // Esquema 2 (dados ilegíveis no cabeçalho): sem referência.
        let ruim = com_xrecord(vec![XRecordEntry::int16(70, 2)]);
        assert_eq!(ultima_do_desenho(&ruim), None);
        // Sem XRecord: sem referência.
        assert_eq!(ultima_do_desenho(&FakeHost::default()), None);
    }

    #[test]
    fn mesma_sem_referencia_no_desenho_da_a_mensagem_do_desenho() {
        let mut host = FakeHost::default();
        despachar_inserir_em(&mut host, pedido_de(mesma_referencia()), Instant::now());
        assert_eq!(host.erros, vec![SEM_REF_DESENHO.to_owned()]);
    }

    #[test]
    fn mesma_com_referencia_do_desenho_passa_do_passo_de_insercao() {
        let linha = com_referencia(2, 1.5).para_linha().expect("linha");
        let mut host = com_xrecord(vec![
            XRecordEntry::int16(70, 1),
            XRecordEntry::string(1, linha),
        ]);
        despachar_inserir_em(&mut host, pedido_de(mesma_referencia()), Instant::now());
        assert!(host.erros.is_empty(), "{:?}", host.erros);
    }

    #[test]
    fn cota_de_r_ilegivel_so_vale_quando_nao_ha_referencia_guardada() {
        let mut mapa: HashMap<String, DialogValue> = HashMap::new();
        mapa.insert(
            "modo".to_owned(),
            DialogValue::Choice {
                index: 0,
                text: String::new(),
            },
        );
        mapa.insert(
            "plano".to_owned(),
            DialogValue::Choice {
                index: 1,
                text: String::new(),
            },
        );
        mapa.insert(
            "formato".to_owned(),
            DialogValue::Choice {
                index: 2,
                text: String::new(),
            },
        );
        mapa.insert("cota_ref".to_owned(), DialogValue::Text("abc".to_owned()));
        mapa.insert("a".to_owned(), DialogValue::Text("56".to_owned()));
        mapa.insert("c".to_owned(), DialogValue::Text("56".to_owned()));
        mapa.insert("cobrimento".to_owned(), DialogValue::Text("5".to_owned()));
        assert!(escolhas_de(&mapa).erro_cota.is_some());
        assert!(escolhas_de_edicao(&mapa, false).erro_cota.is_some());
        // Com referência guardada, a edição ignora a cota de R: texto inválido ali não trava.
        assert!(escolhas_de_edicao(&mapa, true).erro_cota.is_none());
    }
}

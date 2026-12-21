//! `TRS_BARRA` (Etapa 6B, Parte 1B): desenha UMA barra de armadura, o eixo, como `Polyline3D` no plano XY
//! do desenho, a partir de um formato (reta, L, U ou estribo), das cotas e dos ganchos escolhidos numa janela.
//! A conta está toda em `aco_catalogo::formato` (acessado por `aco_lista::formato`); aqui fica a janela, a
//! montagem da receita, o desenho e o XDATA `BARRA_SOLTA`.
//!
//! Encadeado por `Dispatch` (a janela só abre no início de um comando): janela → `TRS_BARRA_INSERIR` (valida a
//! receita e pede o ponto de inserção) → `TRS_BARRA_EXECUTAR` (desenha). O pedido passa de um passo ao outro
//! pelo estado `PENDENTE`. A barra não entra na lista de ferros nem em registro nenhum (isso é a Parte 3).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

use aco_lista::formato::{self, AnguloGancho, EixoPlano, ErroFormato, Gancho, Receita, UsoDobra};
use aco_lista::{Aco, Bitola, excede_comprimento_padrao};
use civil_base::{Ponto3, Vetor3};
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue};
use ocs_plugin_api::host::document::entities::Polyline3D;
use ocs_plugin_api::host::document::types::Vector3;
use ocs_plugin_api::host::{
    CommandStep, EntityType, ExtendedDataRecord, HostApi, InteractiveCommand, XDataValue,
};

use crate::armadura_3d::criar_em_lotes;
use crate::armadura_corte::camada_bitola;
use crate::canal_escrita::APP_XDATA;
use crate::projeto::vencido;

/// Comando do usuário: abre a janela.
pub(crate) const COMANDO: &str = "TRS_BARRA";
/// Passo interno: pede o ponto de inserção (depois de validar a receita).
pub(crate) const COMANDO_INSERIR: &str = "TRS_BARRA_INSERIR";
/// Passo interno: desenha a barra.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_BARRA_EXECUTAR";

/// Classe do XDATA da barra solta.
const CLASSE: &str = "BARRA_SOLTA";
/// Versão do XDATA.
const VERSAO: i16 = 1;
const ROTULO_DESFAZER: &str = "TRSul: barra de armadura";
/// Centímetros do motor para metros do desenho.
const ESCALA: f64 = 0.01;
/// Passo da polilinha do eixo, em graus.
const PASSO_GRAUS: f64 = 10.0;
/// Ponto de inserção do desenho (10; 20): a origem da polilinha é o ponto clicado.
const EIXO_X: [f64; 3] = [1.0, 0.0, 0.0];
const EIXO_Y: [f64; 3] = [0.0, 1.0, 0.0];

const ID_FORMATO: &str = "formato";
const ID_ACO: &str = "aco";
const ID_BITOLA: &str = "bitola";
const ID_A: &str = "a";
const ID_B: &str = "b";
const ID_C: &str = "c";
const ID_GANCHO_INICIO: &str = "gancho_inicio";
const ID_GANCHO_FIM: &str = "gancho_fim";

const ESTRIBO_SEM_GANCHO: &str =
    "TRS_BARRA: estribo pede gancho (90°, 135° ou 180°) em \"Gancho no início\"";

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

/// O que a janela devolve, já convertido para tipos do motor. `erro_cota` guarda a mensagem da 1ª cota que o
/// formato usa e que não é número: a janela não tem `HostApi`, então o erro sai no passo de inserção.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Escolhas {
    pub formato: Formato,
    pub aco: Aco,
    pub bitola: Bitola,
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub erro_cota: Option<String>,
    pub gancho_inicio: Option<AnguloGancho>,
    pub gancho_fim: Option<AnguloGancho>,
}

/// Receita montada e validada pelo motor, com o que a mensagem e o XDATA precisam.
#[derive(Debug)]
pub(crate) struct Montagem {
    pub eixo: EixoPlano,
    pub comprimento_cm: f64,
    pub cotas_usadas: Vec<f64>,
    /// Ganchos efetivos nas duas pontas (no estribo, as duas pontas usam o gancho do início).
    pub ganchos: (Option<AnguloGancho>, Option<AnguloGancho>),
}

/// Pedido em montagem: as escolhas e, depois do clique, o ponto de inserção.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Pedido {
    pub escolhas: Escolhas,
    pub ponto: Option<[f64; 3]>,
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
                .with_row(DialogRow::single(DialogControl::Text {
                    id: ID_A.into(),
                    label: "Cota a (cm)".into(),
                    default: "100".into(),
                }))
                .with_row(DialogRow::single(DialogControl::Text {
                    id: ID_B.into(),
                    label: "Cota b (cm)".into(),
                    default: "30".into(),
                }))
                .with_row(DialogRow::single(DialogControl::Text {
                    id: ID_C.into(),
                    label: "Cota c (cm)".into(),
                    default: "30".into(),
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
                .with_row(DialogRow::single(DialogControl::InfoText {
                    text: "Reta usa a; L usa a e b; U usa a, b e c; Estribo usa a e b e o gancho do início nas duas pontas. Cotas externas. A ponta do gancho é a mínima da NBR 6118.".into(),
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
                    },
                );
                CommandStep::Dispatch(COMANDO_INSERIR.into())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

/// Passo 2: pede o ponto de inserção. A receita é validada antes: com erro, a mensagem sai e nada mais.
struct InserirBarra;

impl InteractiveCommand for InserirBarra {
    fn prompt(&self) -> String {
        "TRS_BARRA: ponto de inserção (ponta externa do 1º lado, sobre o eixo da barra)".into()
    }

    fn on_point(&mut self, pt: [f64; 3]) -> CommandStep {
        let Ok(mut guarda) = PENDENTE.lock() else {
            return CommandStep::Cancel;
        };
        match guarda.as_mut() {
            Some((instante, pedido)) => {
                // Pedido já vencido não ganha hora nova: o passo de desenho recusa com «venceu».
                let agora = Instant::now();
                if !vencido(*instante, agora) {
                    *instante = agora;
                }
                pedido.ponto = Some(pt);
                CommandStep::Dispatch(COMANDO_EXECUTAR.into())
            }
            None => CommandStep::Cancel,
        }
    }
}

/// Abre `TRS_BARRA`: a janela de formato.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    host.start_interactive(Box::new(JanelaBarra));
}

/// Passo `TRS_BARRA_INSERIR`: valida o pedido guardado pela janela e, se a receita serve, pede o ponto.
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
    if let Err(motivo) = montar(&pedido.escolhas) {
        host.push_error(&motivo);
        return;
    }
    guardar_em(agora, pedido);
    host.start_interactive(Box::new(InserirBarra));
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
    let Some(ponto) = pedido.ponto else {
        host.push_error(&format!(
            "{COMANDO}: pedido incompleto; rode {COMANDO} de novo"
        ));
        return;
    };
    desenhar(host, &pedido.escolhas, ponto);
}

/// Lê os campos da janela. Choice pelo índice: ausente ou de tipo errado vale o padrão da janela. Cota em texto:
/// só é lida e validada se o formato a usa (cota que sobra não é lida).
fn escolhas_de(mapa: &HashMap<String, DialogValue>) -> Escolhas {
    let formato = indice_de(mapa, ID_FORMATO)
        .and_then(|i| FORMATOS.get(i).copied())
        .unwrap_or(PADRAO_FORMATO);
    let usadas = letras_usadas(formato);
    let a = cota_de(mapa, ID_A, usadas);
    let b = cota_de(mapa, ID_B, usadas);
    let c = cota_de(mapa, ID_C, usadas);
    let erro_cota = [&a, &b, &c]
        .into_iter()
        .find_map(|r| r.as_ref().err().cloned());
    Escolhas {
        formato,
        aco: indice_de(mapa, ID_ACO)
            .and_then(|i| ACOS.get(i).copied())
            .unwrap_or(PADRAO_ACO),
        bitola: indice_de(mapa, ID_BITOLA)
            .and_then(|i| Bitola::TODAS.get(i).copied())
            .unwrap_or(PADRAO_BITOLA),
        a: a.unwrap_or(0.0),
        b: b.unwrap_or(0.0),
        c: c.unwrap_or(0.0),
        erro_cota,
        gancho_inicio: indice_de(mapa, ID_GANCHO_INICIO)
            .and_then(|i| ANGULOS.get(i).copied())
            .flatten(),
        gancho_fim: indice_de(mapa, ID_GANCHO_FIM)
            .and_then(|i| ANGULOS.get(i).copied())
            .flatten(),
    }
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

fn gancho(angulo: AnguloGancho, bitola: Bitola, uso: UsoDobra) -> Gancho {
    Gancho {
        desvio_rad: angulo.radianos(),
        ponta_cm: formato::ponta_gancho_cm(bitola, uso, angulo),
    }
}

/// Mensagem de um erro do motor. Ele só sai de `raio_eixo_cm` (pino) e de `eixo_plano`/`polilinha_3d`.
fn mensagem_erro(erro: ErroFormato, aco: Aco, bitola: Bitola) -> String {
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
    Ok(Montagem {
        comprimento_cm: eixo.comprimento_cm,
        eixo,
        cotas_usadas,
        ganchos,
    })
}

/// Desenha a barra: `Polyline3D` na camada da bitola, num grupo de desfazer, com o XDATA `BARRA_SOLTA`.
fn desenhar(host: &mut dyn HostApi, e: &Escolhas, ponto: [f64; 3]) {
    let montagem = match montar(e) {
        Ok(m) => m,
        Err(motivo) => {
            host.push_error(&motivo);
            return;
        }
    };
    let [x, y, z] = ponto;
    let pontos = match montagem.eixo.polilinha_3d(
        PASSO_GRAUS.to_radians(),
        Ponto3::novo(x, y, z),
        Vetor3::novo(EIXO_X[0], EIXO_X[1], EIXO_X[2]),
        Vetor3::novo(EIXO_Y[0], EIXO_Y[1], EIXO_Y[2]),
        ESCALA,
    ) {
        Ok(p) => p,
        Err(erro) => {
            host.push_error(&mensagem_erro(erro, e.aco, e.bitola));
            return;
        }
    };
    let vertices: Vec<Vector3> = pontos.iter().map(|p| Vector3::new(p.x, p.y, p.z)).collect();
    let mut entidade = EntityType::Polyline3D(Polyline3D::from_points(vertices));
    entidade.common_mut().layer = camada_bitola(e.bitola.diametro_mm() / 1000.0);
    entidade
        .common_mut()
        .extended_data
        .add_record(carimbo(&resumo(e, &montagem)));

    host.begin_undo_group(ROTULO_DESFAZER);
    let criadas = criar_em_lotes(host, vec![entidade]);
    host.end_undo_group();
    if criadas > 0 {
        host.set_dirty();
    }
    if criadas != 1 {
        host.push_error(&format!("{COMANDO}: o desenho recusou a barra"));
        return;
    }
    host.push_info(&mensagem_final(e, &montagem));
}

/// XDATA da barra: classe, versão e o resumo (`formato|aço|bitola_mm|cotas;|gancho_inicio|gancho_fim`).
fn carimbo(resumo: &str) -> ExtendedDataRecord {
    let mut r = ExtendedDataRecord::new(APP_XDATA);
    r.add_value(XDataValue::String(CLASSE.into()));
    r.add_value(XDataValue::Integer16(VERSAO));
    r.add_value(XDataValue::String(resumo.into()));
    r
}

fn graus(angulo: Option<AnguloGancho>) -> u32 {
    match angulo {
        None => 0,
        Some(AnguloGancho::G90) => 90,
        Some(AnguloGancho::G135) => 135,
        Some(AnguloGancho::G180) => 180,
    }
}

/// Ex.: `U|CA-50|12.5|56;394;56|0|0`.
fn resumo(e: &Escolhas, m: &Montagem) -> String {
    let cotas = m
        .cotas_usadas
        .iter()
        .map(|c| c.to_string())
        .collect::<Vec<String>>()
        .join(";");
    format!(
        "{}|{}|{}|{}|{}|{}",
        e.formato.nome(),
        e.aco.nome(),
        e.bitola.diametro_mm(),
        cotas,
        graus(m.ganchos.0),
        graus(m.ganchos.1)
    )
}

/// Número com vírgula decimal, como as outras mensagens do plugin.
fn decimal(valor: f64, casas: usize) -> String {
    format!("{valor:.casas$}").replace('.', ",")
}

/// Cota na mensagem: até 2 casas, sem zeros à direita, com vírgula (56 → «56», 56,5 → «56,5», 394,25 → «394,25»).
fn cota_texto(valor: f64) -> String {
    let duas = format!("{valor:.2}");
    let aparada = if duas.contains('.') {
        duas.trim_end_matches('0').trim_end_matches('.')
    } else {
        duas.as_str()
    };
    aparada.replace('.', ",")
}

/// Mensagem final: formato, bitola, aço, cotas usadas, C, corte e massa.
fn mensagem_final(e: &Escolhas, m: &Montagem) -> String {
    let cotas = m
        .cotas_usadas
        .iter()
        .map(|c| cota_texto(*c))
        .collect::<Vec<String>>()
        .join(" × ");
    let c = m.comprimento_cm;
    let massa = c / 100.0 * e.bitola.massa_nominal_kg_m();
    // O aviso decide pelo corte (cm inteiro arredondado), como a lista de ferros.
    let acima = if excede_comprimento_padrao(c.round() as u32) {
        " (acima de 12 m)"
    } else {
        ""
    };
    format!(
        "{COMANDO}: {} Ø{} {}, cotas {cotas} cm, C = {} cm (corte {} cm), {} kg{acima}",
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
            formato,
            aco,
            bitola,
            a,
            b,
            c,
            erro_cota: None,
            gancho_inicio: ini,
            gancho_fim: fim,
        }
    }

    fn u_n96() -> Escolhas {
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
        Some((Instant::now(), Pedido { escolhas: e, ponto }))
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
                if !matches!(r.values.first(), Some(XDataValue::String(c)) if c == CLASSE) {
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
    fn resumo_tem_formato_aco_bitola_cotas_e_ganchos() {
        let e = u_n96();
        let m = montar(&e).expect("U");
        assert_eq!(resumo(&e, &m), "U|CA-50|12.5|56;394;56|0|0");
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
        let ml = montar(&l).expect("L");
        assert_eq!(resumo(&l, &ml), "L|CA-60|8|120;30|90|180");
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
        assert_eq!(host.infos, vec!["TRS_BARRA: U Ø12.5 CA-50, cotas 56 × 394 × 56 cm, C = 500,28 cm (corte 500 cm), 4,82 kg".to_owned()]);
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
                XDataValue::String("BARRA_SOLTA".into()),
                XDataValue::Integer16(1),
                XDataValue::String("U|CA-50|12.5|56;394;56|0|0".into()),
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
    fn janela_tem_os_oito_controles_e_os_padroes() {
        let def = JanelaBarra.modal_dialog().expect("janela");
        assert_eq!(def.title, "TRSul: barra de armadura");
        let controles: Vec<&DialogControl> =
            def.rows.iter().flat_map(|r| r.controls.iter()).collect();
        assert_eq!(controles.len(), 9, "8 controles e o texto de ajuda");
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
                "formato",
                "aco",
                "bitola",
                "a",
                "b",
                "c",
                "gancho_inicio",
                "gancho_fim"
            ]
        );
        match controles[0] {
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
        match controles[2] {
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
        match controles[1] {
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
        let cotas = [
            (3, "Cota a (cm)", "100"),
            (4, "Cota b (cm)", "30"),
            (5, "Cota c (cm)", "30"),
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
        for indice in [6, 7] {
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
        assert_eq!(
            b[0].xdata.get(2),
            Some(&XDataValue::String("L|CA-50|10|120;30|0|0".into()))
        );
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
            Some(&XDataValue::String("Estribo|CA-50|8|20;50|135|135".into()))
        );
    }

    #[test]
    fn desenho_marca_o_documento_como_sujo() {
        let mut host = FakeHost::default();
        assert!(!host.sujo);
        desenha(&mut host, u_n96());
        assert!(host.sujo);
    }

    #[test]
    fn clique_com_pedido_valido_renova_a_hora() {
        let _t = trava();
        let antigo = Instant::now()
            .checked_sub(Duration::from_secs(9))
            .expect("instante antigo");
        guardar_em(
            antigo,
            Pedido {
                escolhas: u_n96(),
                ponto: None,
            },
        );
        let passo_seguinte = (InserirBarra).on_point([1.0, 2.0, 0.0]);
        assert!(
            matches!(passo_seguinte, CommandStep::Dispatch(ref c) if c.as_str() == COMANDO_EXECUTAR)
        );
        let (instante, _) = consumir().expect("pedido guardado");
        assert!(
            instante != antigo,
            "o clique dentro da validade renova a hora"
        );
        assert!(!vencido(instante, Instant::now()));
    }

    #[test]
    fn clique_com_pedido_vencido_nao_renova_a_hora() {
        let _t = trava();
        let velho = Instant::now()
            .checked_sub(Duration::from_secs(11))
            .expect("instante antigo");
        guardar_em(
            velho,
            Pedido {
                escolhas: u_n96(),
                ponto: None,
            },
        );
        let mut passo = InserirBarra;
        let passo_seguinte = passo.on_point([1.0, 2.0, 0.0]);
        assert!(
            matches!(passo_seguinte, CommandStep::Dispatch(ref c) if c.as_str() == COMANDO_EXECUTAR)
        );
        let (instante, pedido) = consumir().expect("pedido guardado");
        assert!(instante == velho, "a hora do pedido vencido não pode mudar");
        assert_eq!(pedido.ponto, Some([1.0, 2.0, 0.0]));
    }
}

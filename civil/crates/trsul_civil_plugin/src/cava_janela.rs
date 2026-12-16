//! Comando `TRS_CAVA`: escolha da cava, janela de parâmetros, validação da resposta e os comandos
//! internos `TRS_CAVA_ABRIR`, `TRS_CAVA_CONTORNOS` e `TRS_CAVA_EXECUTAR`.
//!
//! Cada passo guarda o que o seguinte precisa (`guardar`/`tirar`, prazo de 10 s). A conta e a gravação
//! ficam em `cava_desenho`.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

use civil_cli::CavaDefinicao;
use civil_secao::{ANGULO_LEQUE_PADRAO, FLECHA_PADRAO, PASSO_PADRAO};
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue};
use ocs_plugin_api::host::{
    CommandStep, Document, EntityType, Handle, HostApi, InteractiveCommand,
};

use crate::canal_escrita::APP_XDATA;
use crate::cava::COMANDO_CAVA;
use crate::cava_contorno::{FonteLinha, PedidoCava, PegaContornos, handle_do_texto, numero_texto};
use crate::cava_desenho::executar_pedido;
use crate::cava_registro::{
    atualizar_vinculos, ler_cava, listar_cavas, nomes_de_superficies_geradas,
};
use crate::cava_validacao::{escolha_de, montar_pedido};
use crate::importar_landxml::{Guarda, guardar, tirar};
use crate::leitura_nativa::listar_objetos_nativos;
use crate::projeto::vencido;

/// Comando interno: abre a janela da cava escolhida (ou nova).
pub(crate) const COMANDO_ABRIR: &str = "TRS_CAVA_ABRIR";
/// Comando interno: valida a resposta e pede os cliques que faltam.
pub(crate) const COMANDO_CONTORNOS: &str = "TRS_CAVA_CONTORNOS";
/// Comando interno: grava e desenha a cava.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_CAVA_EXECUTAR";

/// Opção da janela de escolha que cria uma cava nova.
const OPCAO_NOVA: &str = "(nova cava)";
/// Primeira opção da lista de rochas: sem rocha.
const OPCAO_SEM_ROCHA: &str = "(sem rocha)";
/// Largura da janela da cava, em pixels.
const LARGURA_JANELA: f32 = 1280.0;
/// Identificador da tabela de patamares.
pub(crate) const ID_PATAMARES: &str = "patamares";
/// Identificador da caixa «escolher de novo os contornos».
const ID_REFAZER: &str = "refazer";
/// Colunas da tabela de patamares.
const CABECALHO: [&str; 5] = ["Nº", "Nome", "Cota (m)", "Regularização (m)", "Contorno"];
/// Campos do grupo «Taludes e bermas»: (chave do texto, rótulo).
pub(crate) const TALUDES: [(&str, &str); 8] = [
    ("talude.solo", "Talude de corte em solo (H:V)"),
    (
        "talude.rocha",
        "Talude de corte em rocha (H:V, se houver rocha)",
    ),
    ("talude.aterro", "Talude de aterro (H:V)"),
    ("berma.solo.altura", "Berma em solo: altura (m, opcional)"),
    ("berma.solo.largura", "Berma em solo: largura (m, opcional)"),
    ("berma.rocha.altura", "Berma em rocha: altura (m, opcional)"),
    (
        "berma.rocha.largura",
        "Berma em rocha: largura (m, opcional)",
    ),
    ("largura_transicao", "Largura de transição (m, opcional)"),
];
/// Campos do grupo «Malha»: (chave do texto, rótulo).
pub(crate) const MALHA: [(&str, &str); 4] = [
    ("passo", "Passo da malha (m)"),
    ("flecha", "Flecha dos arcos do contorno (m)"),
    ("angulo_leque", "Ângulo do leque nos cantos (°)"),
    ("faixa_busca", "Faixa de busca (m)"),
];

/// Pedido da escolha de cava: registro (`None` = nova) e a pré-seleção do comando.
#[derive(Debug, Clone)]
struct PedidoAbrir {
    registro: Option<String>,
    selecao: Vec<Handle>,
}

/// Polilinha fechada pré-selecionada que ainda não é patamar da cava.
#[derive(Debug, Clone)]
pub(crate) struct PreSelecao {
    /// Handle da polilinha.
    pub handle: Handle,
    /// Elevação da polilinha, vira a cota da linha nova.
    pub cota: f64,
    /// Vértices da polilinha, para a coluna «Contorno».
    pub vertices: usize,
}

/// O que a janela de cava precisa saber, montado ao abri-la e reaproveitado na validação.
#[derive(Debug, Clone)]
pub(crate) struct Contexto {
    /// Registro da cava editada; `None` = nova.
    pub registro: Option<String>,
    /// Cava gravada, com os vínculos já aplicados (`None` = nova).
    pub antigo: Option<CavaDefinicao>,
    /// Nome sugerido para cava nova («Cava N»).
    pub nome_sugerido: String,
    /// `(registro, nome)` de todas as cavas do desenho, para a unicidade do nome.
    pub cavas: Vec<(String, String)>,
    /// Superfícies de terreno do desenho (sem as geradas pelas cavas).
    pub superficies: Vec<String>,
    /// Polilinhas pré-selecionadas, na ordem em que aparecem como `S1`, `S2`...
    pub pre: Vec<PreSelecao>,
    /// Linhas iniciais da tabela de patamares.
    pub linhas: Vec<Vec<String>>,
}

/// Guarda da escolha de cava (`TRS_CAVA_ABRIR`).
static PENDENTE_ABRIR: Guarda<PedidoAbrir> = Mutex::new(None);
/// Guarda da resposta da janela (`TRS_CAVA_CONTORNOS`).
pub(crate) static PENDENTE_CONTORNOS: Guarda<(HashMap<String, DialogValue>, Contexto)> =
    Mutex::new(None);
/// Guarda do pedido completo, depois dos cliques (`TRS_CAVA_EXECUTAR`).
pub(crate) static PENDENTE_EXECUTAR: Guarda<PedidoCava> = Mutex::new(None);

/// Trava dos testes: os `static` acima são compartilhados entre os testes do plugin.
#[cfg(test)]
pub(crate) static TRAVA_PENDENTES: Mutex<()> = Mutex::new(());

/// Superfícies de terreno do desenho: as TIN nativas, menos as que as cavas geram.
pub(crate) fn superficies_de_terreno(host: &dyn HostApi) -> Vec<String> {
    let geradas = nomes_de_superficies_geradas(host);
    listar_objetos_nativos(host.document())
        .superficies
        .into_iter()
        .filter(|s| !geradas.contains(s))
        .collect()
}

/// Handles das polilinhas fechadas da seleção, na ordem em que foram selecionadas.
fn poligonos_selecionados(host: &dyn HostApi) -> Vec<Handle> {
    let doc = host.document();
    host.selection()
        .into_iter()
        .filter(|h| matches!(doc.get_entity(*h), Some(EntityType::LwPolyline(p)) if p.is_closed))
        .collect()
}

/// Lê a cava gravada e aplica os vínculos com as polilinhas. Não grava nada.
///
/// # Erros
/// O motivo de a cava não ler, ou a polilinha de um patamar que não converte em cordas.
pub(crate) fn carregar_antigo(
    host: &dyn HostApi,
    registro: &str,
) -> Result<(CavaDefinicao, Vec<String>), String> {
    let mut def = ler_cava(host, registro)?;
    let flecha = def.parametros.flecha;
    let (_, avisos) = atualizar_vinculos(host.document(), &mut def, flecha)?;
    Ok((def, avisos))
}

/// Polilinhas pré-selecionadas que ainda não são patamar da cava (`antigo`). Ignora em silêncio as
/// entidades com carimbo `TRSUL_CIVIL` (desenho do próprio plugin, como o contorno da cava).
pub(crate) fn pre_selecao(
    host: &dyn HostApi,
    selecao: &[Handle],
    antigo: Option<&CavaDefinicao>,
) -> Vec<PreSelecao> {
    let vinculados: Vec<Handle> = antigo
        .map(|d| {
            d.polilinhas
                .iter()
                .filter_map(|p| p.as_deref().and_then(handle_do_texto))
                .collect()
        })
        .unwrap_or_default();
    let doc = host.document();
    selecao
        .iter()
        .filter_map(|&h| match doc.get_entity(h) {
            Some(EntityType::LwPolyline(p))
                if p.is_closed
                    && !vinculados.contains(&h)
                    && host.read_record(h, APP_XDATA).is_none() =>
            {
                Some(PreSelecao {
                    handle: h,
                    cota: p.elevation,
                    vertices: p.vertices.len(),
                })
            }
            _ => None,
        })
        .collect()
}

/// Linhas iniciais da tabela: os patamares da cava, depois uma por pré-seleção. Cava nova sem
/// pré-seleção tem uma linha em branco para preencher.
pub(crate) fn linhas_iniciais(
    doc: &Document,
    antigo: Option<&CavaDefinicao>,
    pre: &[PreSelecao],
) -> Vec<Vec<String>> {
    let mut linhas: Vec<Vec<String>> = Vec::new();
    if let Some(def) = antigo {
        for (i, (pat, pol)) in def.patamares.iter().zip(def.polilinhas.iter()).enumerate() {
            let contorno = match pol.as_deref().and_then(handle_do_texto) {
                None => format!("definido ({} vértices)", pat.contorno.len()),
                Some(h) => match doc.get_entity(h) {
                    Some(EntityType::LwPolyline(p)) if p.is_closed => {
                        format!("definido ({} vértices)", p.vertices.len())
                    }
                    Some(EntityType::LwPolyline(_)) => "polilinha aberta (usando cópia)".to_owned(),
                    _ => "polilinha apagada (usando cópia)".to_owned(),
                },
            };
            linhas.push(vec![
                (i + 1).to_string(),
                pat.nome.clone(),
                numero_texto(pat.cota),
                numero_texto(pat.regularizacao),
                contorno,
            ]);
        }
    }
    for (k, p) in pre.iter().enumerate() {
        let posicao = linhas.len() + 1;
        linhas.push(vec![
            format!("S{}", k + 1),
            format!("patamar {posicao}"),
            numero_texto(p.cota),
            "0".to_owned(),
            format!("definido ({} vértices)", p.vertices),
        ]);
    }
    if linhas.is_empty() {
        linhas.push(vec![
            String::new(),
            "fundo".to_owned(),
            String::new(),
            "0".to_owned(),
            "a escolher".to_owned(),
        ]);
    }
    linhas
}

/// Valores que a janela mostra por padrão: os da cava gravada, ou os do leitor para cava nova.
#[derive(Debug, Clone)]
pub(crate) struct Padroes {
    /// Nome da cava.
    pub nome: String,
    /// Índice do terreno na lista de superfícies.
    pub terreno: usize,
    /// Índice da rocha na lista (0 = sem rocha).
    pub rocha: usize,
    /// Texto de cada campo de taludes e malha, pela chave do texto.
    pub campos: Vec<(&'static str, String)>,
}

/// Padrões da janela para o contexto (cava nova ou gravada).
pub(crate) fn padroes(ctx: &Contexto) -> Padroes {
    let Some(def) = &ctx.antigo else {
        return Padroes {
            nome: ctx.nome_sugerido.clone(),
            terreno: 0,
            rocha: 0,
            campos: vec![
                ("talude.solo", "1".to_owned()),
                ("talude.rocha", String::new()),
                ("talude.aterro", "1,5".to_owned()),
                ("berma.solo.altura", "0".to_owned()),
                ("berma.solo.largura", "0".to_owned()),
                ("berma.rocha.altura", "0".to_owned()),
                ("berma.rocha.largura", "0".to_owned()),
                ("largura_transicao", "0".to_owned()),
                ("passo", numero_texto(PASSO_PADRAO)),
                ("flecha", numero_texto(FLECHA_PADRAO)),
                ("angulo_leque", numero_texto(ANGULO_LEQUE_PADRAO)),
                ("faixa_busca", "200".to_owned()),
            ],
        };
    };
    let nome_na_lista = ctx
        .cavas
        .iter()
        .find(|(r, _)| ctx.registro.as_deref() == Some(r.as_str()))
        .map(|(_, n)| n.clone());
    let nome = def
        .nome
        .clone()
        .or(nome_na_lista)
        .unwrap_or_else(|| "CAVA".to_owned());
    let terreno = match &def.terreno {
        civil_cli::FonteSuperficieCava::Desenho { nome } => {
            ctx.superficies.iter().position(|s| s == nome).unwrap_or(0)
        }
        _ => 0,
    };
    let rocha = match &def.rocha {
        Some(civil_cli::FonteSuperficieCava::Desenho { nome }) => ctx
            .superficies
            .iter()
            .position(|s| s == nome)
            .map_or(0, |i| i + 1),
        _ => 0,
    };
    let t = &def.parametros.talude;
    let p = &def.parametros;
    Padroes {
        nome,
        terreno,
        rocha,
        campos: vec![
            ("talude.solo", numero_texto(t.talude_solo.h_por_v())),
            ("talude.rocha", numero_texto(t.talude_rocha.h_por_v())),
            ("talude.aterro", numero_texto(t.talude_aterro.h_por_v())),
            ("berma.solo.altura", numero_texto(t.bermas_solo.altura)),
            ("berma.solo.largura", numero_texto(t.bermas_solo.largura)),
            ("berma.rocha.altura", numero_texto(t.bermas_rocha.altura)),
            ("berma.rocha.largura", numero_texto(t.bermas_rocha.largura)),
            ("largura_transicao", numero_texto(t.largura_transicao)),
            ("passo", numero_texto(p.passo)),
            ("flecha", numero_texto(p.flecha)),
            ("angulo_leque", numero_texto(p.angulo_leque)),
            ("faixa_busca", numero_texto(p.faixa_busca)),
        ],
    }
}

/// Campo de texto de um grupo, com o padrão da chave (vazio se não houver).
fn campo_texto(
    chave: &'static str,
    rotulo: &str,
    campos: &[(&'static str, String)],
) -> DialogControl {
    let padrao = campos
        .iter()
        .find(|(c, _)| *c == chave)
        .map(|(_, v)| v.clone())
        .unwrap_or_default();
    DialogControl::Text {
        id: chave.into(),
        label: rotulo.into(),
        default: padrao,
    }
}

/// Janela de parâmetros da cava: grupos de identificação, taludes e malha, a tabela de patamares e
/// a caixa de refazer os contornos.
pub(crate) fn definicao_da_janela(ctx: &Contexto) -> DialogDef {
    let pad = padroes(ctx);
    let titulo = match &ctx.registro {
        Some(reg) => format!("TRSul: cava ({reg})"),
        None => "TRSul: nova cava".to_owned(),
    };
    let rochas: Vec<String> = std::iter::once(OPCAO_SEM_ROCHA.to_owned())
        .chain(ctx.superficies.iter().cloned())
        .collect();
    let ident = vec![
        DialogControl::Text {
            id: "nome".into(),
            label: "Nome da cava".into(),
            default: pad.nome.clone(),
        },
        DialogControl::Choice {
            id: "terreno".into(),
            label: "Terreno".into(),
            options: ctx.superficies.clone(),
            default_index: pad.terreno,
        },
        DialogControl::Choice {
            id: "rocha".into(),
            label: "Rocha".into(),
            options: rochas,
            default_index: pad.rocha,
        },
    ];
    let taludes: Vec<DialogControl> = TALUDES
        .iter()
        .map(|&(chave, rotulo)| campo_texto(chave, rotulo, &pad.campos))
        .collect();
    let malha: Vec<DialogControl> = MALHA
        .iter()
        .map(|&(chave, rotulo)| campo_texto(chave, rotulo, &pad.campos))
        .collect();
    DialogDef::new(titulo)
        .width(LARGURA_JANELA)
        .with_row(DialogRow::single(DialogControl::InfoText {
            text: "Depois do OK, clique a polilinha fechada de cada patamar sem contorno.".into(),
            align_h: None,
        }))
        .with_row(DialogRow::single(DialogControl::Fields {
            id: "ident".into(),
            title: Some("Identificação".into()),
            controls: ident,
            collapsed: false,
        }))
        .with_row(DialogRow::single(DialogControl::Fields {
            id: "taludes".into(),
            title: Some("Taludes e bermas".into()),
            controls: taludes,
            collapsed: false,
        }))
        .with_row(DialogRow::single(DialogControl::Fields {
            id: "malha".into(),
            title: Some("Malha".into()),
            controls: malha,
            collapsed: false,
        }))
        .with_row(DialogRow::single(DialogControl::Table {
            id: ID_PATAMARES.into(),
            label: Some("Patamares".into()),
            headers: CABECALHO.iter().map(|c| (*c).to_owned()).collect(),
            rows: ctx.linhas.clone(),
            allow_add: true,
            allow_delete: true,
        }))
        .with_row(DialogRow::single(DialogControl::Checkbox {
            id: ID_REFAZER.into(),
            label: "Escolher de novo os contornos".into(),
            default: false,
        }))
}

/// Tira o pedido guardado. Com erro (vazio, vencido, lock envenenado) manda a mensagem e devolve `None`.
fn tirar_pedido<T>(host: &mut dyn HostApi, slot: &Guarda<T>) -> Option<T> {
    match tirar(slot) {
        Err(()) => {
            host.push_error(&format!(
                "{COMANDO_CAVA}: estado interno envenenado; repita o comando"
            ));
            None
        }
        Ok(None) => {
            host.push_error(&format!(
                "{COMANDO_CAVA}: comando interno — use {COMANDO_CAVA} para cadastrar ou editar uma cava"
            ));
            None
        }
        Ok(Some((inicio, _))) if vencido(inicio, Instant::now()) => {
            host.push_error(&format!(
                "{COMANDO_CAVA}: a escolha venceu; rode {COMANDO_CAVA} de novo"
            ));
            None
        }
        Ok(Some((_, Err(motivo)))) => {
            host.push_error(&format!("{COMANDO_CAVA}: {motivo}"));
            None
        }
        Ok(Some((_, Ok(pedido)))) => Some(pedido),
    }
}

/// Janela 1 de `TRS_CAVA` quando já há cavas no desenho: escolher qual editar ou criar nova.
#[derive(Debug)]
pub(crate) struct JanelaEscolherCava {
    pub(crate) cavas: Vec<(String, String)>,
    pub(crate) selecao: Vec<Handle>,
}

impl InteractiveCommand for JanelaEscolherCava {
    fn prompt(&self) -> String {
        COMANDO_CAVA.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        let mut opcoes: Vec<String> = self.cavas.iter().map(|(_, n)| n.clone()).collect();
        opcoes.push(OPCAO_NOVA.to_owned());
        Some(
            DialogDef::new("TRSul: cavas do desenho")
                .with_row(DialogRow::single(DialogControl::InfoText {
                    text: "Escolha uma cava existente para editar ou crie uma nova.".into(),
                    align_h: None,
                }))
                .with_row(DialogRow::single(DialogControl::Choice {
                    id: "cava".into(),
                    label: "Cava".into(),
                    options: opcoes,
                    default_index: 0,
                })),
        )
    }

    fn on_dialog_response(&mut self, response: DialogResponse) -> CommandStep {
        let DialogResponse::Submitted(valores) = response else {
            return CommandStep::Cancel;
        };
        let idx = escolha_de(&valores, "cava").unwrap_or(0);
        let registro = self.cavas.get(idx).map(|(reg, _)| reg.clone());
        guardar(
            &PENDENTE_ABRIR,
            Ok(PedidoAbrir {
                registro,
                selecao: self.selecao.clone(),
            }),
        );
        CommandStep::Dispatch(COMANDO_ABRIR.to_owned())
    }
}

/// Janela 2 de `TRS_CAVA`: parâmetros da cava. Só guarda a resposta e manda validar.
#[derive(Debug)]
pub(crate) struct JanelaCava {
    /// Contexto com que a janela foi montada (volta na resposta).
    pub contexto: Contexto,
}

impl JanelaCava {
    /// Definição da janela, como a base a mostra.
    pub(crate) fn def(&self) -> DialogDef {
        definicao_da_janela(&self.contexto)
    }
}

impl InteractiveCommand for JanelaCava {
    fn prompt(&self) -> String {
        COMANDO_CAVA.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(self.def())
    }

    fn on_dialog_response(&mut self, response: DialogResponse) -> CommandStep {
        let DialogResponse::Submitted(valores) = response else {
            return CommandStep::Cancel;
        };
        guardar(&PENDENTE_CONTORNOS, Ok((valores, self.contexto.clone())));
        CommandStep::Dispatch(COMANDO_CONTORNOS.to_owned())
    }
}

/// Contexto da janela: a cava gravada (se houver), as cavas, o terreno e a pré-seleção.
pub(crate) fn contexto_da_janela(
    host: &dyn HostApi,
    registro: Option<String>,
    selecao: &[Handle],
) -> Result<Contexto, String> {
    let antigo = match registro.as_deref() {
        Some(reg) => Some(carregar_antigo(host, reg)?.0),
        None => None,
    };
    let cavas = listar_cavas(host);
    let pre = pre_selecao(host, selecao, antigo.as_ref());
    let linhas = linhas_iniciais(host.document(), antigo.as_ref(), &pre);
    Ok(Contexto {
        nome_sugerido: format!("Cava {}", cavas.len() + 1),
        superficies: superficies_de_terreno(host),
        registro,
        antigo,
        cavas,
        pre,
        linhas,
    })
}

/// Abre a janela de parâmetros; com erro de contexto, manda a mensagem.
fn abrir_janela(host: &mut dyn HostApi, registro: Option<String>, selecao: Vec<Handle>) {
    match contexto_da_janela(host, registro, &selecao) {
        Ok(contexto) => host.start_interactive(Box::new(JanelaCava { contexto })),
        Err(motivo) => host.push_error(&format!("{COMANDO_CAVA}: {motivo}")),
    }
}

/// Despacha `TRS_CAVA`: exige superfície de terreno; sem cavas abre a janela nova, com cavas abre a
/// escolha. A seleção de polilinhas fechadas vira pré-seleção.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    if superficies_de_terreno(host).is_empty() {
        host.push_error(&format!(
            "{COMANDO_CAVA}: o desenho não tem superfície TIN de terreno; importe o terreno antes (TRS_IMPORTARLANDXML)"
        ));
        return;
    }
    let selecao = poligonos_selecionados(host);
    let cavas = listar_cavas(host);
    if cavas.is_empty() {
        abrir_janela(host, None, selecao);
    } else {
        host.start_interactive(Box::new(JanelaEscolherCava { cavas, selecao }));
    }
}

/// Despacha `TRS_CAVA_ABRIR`: abre a janela da cava escolhida.
pub(crate) fn abrir(host: &mut dyn HostApi) {
    let Some(pedido) = tirar_pedido(host, &PENDENTE_ABRIR) else {
        return;
    };
    abrir_janela(host, pedido.registro, pedido.selecao);
}

/// Despacha `TRS_CAVA_CONTORNOS`: valida a resposta, relê a cava e pede os cliques que faltam (ou
/// grava direto, se não falta nenhum).
pub(crate) fn contornos(host: &mut dyn HostApi) {
    let Some((valores, ctx)) = tirar_pedido(host, &PENDENTE_CONTORNOS) else {
        return;
    };
    let antigo = match ctx.registro.as_deref() {
        Some(reg) => match ler_cava(host, reg) {
            Ok(def) => Some(def),
            Err(motivo) => {
                host.push_error(&format!("{COMANDO_CAVA}: {motivo}"));
                return;
            }
        },
        None => None,
    };
    let mut pedido = match montar_pedido(&valores, &ctx, antigo, Vec::new()) {
        Ok(p) => p,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO_CAVA}: {motivo}"));
            return;
        }
    };
    // Os vínculos são relidos com a flecha desta janela (a do pedido), não com a gravada: assim a
    // gravação é a mesma em todas as rodadas com a mesma janela.
    if let Some(def) = pedido.antigo.as_mut() {
        match atualizar_vinculos(host.document(), def, pedido.flecha) {
            Ok((_, avisos)) => pedido.avisos.extend(avisos),
            Err(motivo) => {
                host.push_error(&format!("{COMANDO_CAVA}: {motivo}"));
                return;
            }
        }
    }
    let refazer = matches!(valores.get(ID_REFAZER), Some(DialogValue::Bool(true)));
    let faltam: Vec<usize> = pedido
        .linhas
        .iter()
        .enumerate()
        .filter(|(_, l)| refazer || matches!(l.fonte, FonteLinha::Nova))
        .map(|(i, _)| i)
        .collect();
    if faltam.is_empty() {
        executar_pedido(host, pedido);
    } else {
        host.start_interactive(Box::new(PegaContornos::new(pedido, faltam)));
    }
}

/// Despacha `TRS_CAVA_EXECUTAR`: grava e desenha o pedido guardado depois dos cliques.
pub(crate) fn executar(host: &mut dyn HostApi) {
    if let Some(pedido) = tirar_pedido(host, &PENDENTE_EXECUTAR) {
        executar_pedido(host, pedido);
    }
}

//! `TRS_ARMAR` em várias peças do mesmo tipo (Parte 6C3). Seleciona-se as peças (ou as barras das armações delas), abre-se
//! uma janela só, e a mesma receita vai para todas: uma troca do registro e um grupo de desfazer. As que não cabem, ou não
//! servem, ficam de fora com o motivo, e continuam como estavam. O clique de uma peça é de `armar.rs`; daqui saem só os
//! passos internos `TRS_ARMAR_SELECIONAR`, `TRS_ARMAR_VARIAS` e `TRS_ARMAR_VARIAS_EXECUTAR`.

use std::collections::BTreeSet;
use std::sync::Mutex;
use std::time::Instant;

use aco_lista::avisos::{Aviso, CodigoAviso};
use aco_lista::conjunto::{NovoConjunto, RegistroConjuntos};
use civil_bim::ElementoBim;
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow};
use ocs_plugin_api::host::{CommandStep, Handle, HostApi, InteractiveCommand};

use crate::armar;
use crate::armar_avisos;
use crate::armar_dwg::{self, DadosPeca, Lido, OrigemPeca, TipoArmacao};
use crate::armar_peca::{self, Sobre, Traspasses};
use crate::armar_revit::{self, DoRevit};
use crate::barra::cota_texto;
use crate::bim;
use crate::conjunto_dwg;
use crate::conjunto_janela::{self, CampoJanela};
use crate::malha_plano;
use crate::projeto::vencido;
use crate::traspasse_plano::{self, Resolvida};

/// Passo interno: o Enter do clique da peça abre a seleção das peças do mesmo tipo.
pub(crate) const COMANDO_SELECIONAR: &str = "TRS_ARMAR_SELECIONAR";
/// Passo interno: abre a janela com as peças selecionadas e guardadas.
pub(crate) const COMANDO_VARIAS: &str = "TRS_ARMAR_VARIAS";
/// Passo interno: calcula e grava as peças com a resposta da janela guardada.
pub(crate) const COMANDO_VARIAS_EXECUTAR: &str = "TRS_ARMAR_VARIAS_EXECUTAR";
/// Rótulo do grupo de desfazer das várias peças.
const ROTULO_DESFAZER: &str = "TRSul: armar várias peças";
/// Nomes listados por inteiro numa linha da janela; o resto vira «e mais N».
const MAX_NOMES: usize = 12;
/// Prefixo das mensagens do comando.
const COMANDO: &str = armar::COMANDO;
/// Prompt da seleção (o Enter do clique da peça).
const PROMPT_SELECAO: &str =
    "TRS_ARMAR: selecione as peças do mesmo tipo (ou barras das armações delas) e tecle Enter";
/// Erro do Enter sem nada selecionado.
const TEXTO_NADA_SELECIONADO: &str = "TRS_ARMAR: nada selecionado";
/// Erro quando a seleção do comando não tem peça de concreto do TRSul.
const TEXTO_SEM_PECA_BIM: &str = "TRS_ARMAR: a seleção não tem peça de concreto do TRSul";
/// Motivo de peça do Revit na lista das que ficaram de fora (uma por vez: ela não vai junto com as BIM).
const MOTIVO_IFC: &str = "é peça do Revit; arme uma por vez";
/// Erro quando a seleção tem mais de um sólido do Revit e nenhuma peça BIM.
const TEXTO_UMA_POR_VEZ: &str =
    "TRS_ARMAR: peça do Revit é armada uma por vez; selecione ou clique uma só";
/// Motivo de peça que não está no projeto BIM.
const MOTIVO_SEM_PROJETO: &str = "não está no projeto BIM";
/// Motivo de peça que mudou de tipo entre a janela e a gravação.
const MOTIVO_MUDOU_TIPO: &str = "mudou de tipo desde a janela";
/// Motivo de peça com a armação guardada ilegível: o mesmo para todas, para juntar numa linha só (sem o id).
const MOTIVO_ILEGIVEL: &str =
    "a armação guardada não se lê; apague as barras com TRS_CONJUNTOAPAGAR e arme de novo";
/// Texto da última linha da janela de sapatas.
const TEXTO_SAPATAS: &str = "Várias sapatas com arranque: cada uma usa a seção do pilar que está em cima dela, e as barras dele se ele está armado. Os campos «Pilar» valem para as barras de pilar ainda sem armação e para a sapata sem pilar em cima.";
/// Linha da janela quando há pilar novo sobre sapata: o cobrimento sugerido é o do solo e vale para todos.
const TEXTO_SOLO: &str =
    "Há pilar novo sobre sapata: o cobrimento sugerido é o de junto da fundação e vale para todos.";
/// Frase depois da gravação, quando as que ficaram de fora seguem selecionadas.
const FRASE_SELECAO: &str = "TRS_ARMAR: as não armadas ficaram selecionadas; rode TRS_ARMAR para armá-las com outros valores";

/// A mesma frase quando nenhuma chegou à conta (tipo sem armação padrão, linha ilegível): outros valores não resolvem.
const FRASE_SELECAO_SO: &str = "TRS_ARMAR: as não armadas ficaram selecionadas";

/// Seleção guardada pelo Enter, com a hora.
static SELECAO: Mutex<Option<(Instant, Vec<Handle>)>> = Mutex::new(None);
/// Resposta da janela guardada, com a hora, entre a janela e a gravação.
static PEDIDO: Mutex<Option<(Instant, Pedido)>> = Mutex::new(None);

/// De onde vem a seleção que abre o comando.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Vinda {
    /// `TRS_ARMAR` com peças já selecionadas: sem peça de concreto, segue para o clique da peça.
    PreSelecao,
    /// O Enter da seleção: sem peça de concreto, é erro.
    Selecionar,
}

/// O que resta de `abrir`: pedir o clique da peça, ou nada (a janela, a gravação ou o erro já saíram).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Seguimento {
    /// Segue para o clique da peça (pré-seleção sem peça de concreto).
    Clique,
    /// Nada mais a fazer aqui.
    Fim,
}

/// O que a janela devolveu: o tipo, as peças que servem (na ordem da janela), as que ficaram de fora e os campos.
#[derive(Debug, Clone, PartialEq)]
struct Pedido {
    tipo: TipoArmacao,
    ids: Vec<String>,
    fora: Vec<(String, String)>,
    campos: Vec<(String, CampoJanela)>,
}

/// Aviso por sapata com arranque, depois da gravação.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AvisoSapata {
    /// Sem pilar em cima: o arranque fica no centro, sem giro.
    SemPilar,
    /// O pilar em cima não tem armação: o arranque vai com as barras digitadas.
    PilarSemArmacao,
    /// Sapata já armada como sapata, com arranque «Não», e um pilar em cima: ficou sem arranque (a regra de
    /// `armar_peca::avisos_do_arranque`).
    PilarSemArranque,
}

/// Peça que serve à janela: o id BIM, o tipo e o elemento do projeto (no momento de abrir).
struct Candidata {
    id: String,
    elemento: ElementoBim,
    tipo: TipoArmacao,
}

/// Peça que vai para o desenho: campos já por peça, conjuntos novos, a armação anterior dela, o aviso da sapata e os avisos
/// de detalhamento da armação nova.
struct Servida {
    id: String,
    origem: OrigemPeca,
    campos: Vec<(String, CampoJanela)>,
    conjuntos: Vec<NovoConjunto>,
    anterior: Option<DadosPeca>,
    aviso: Option<AvisoSapata>,
    avisos: Vec<Aviso>,
    /// Traspasses resolvidos da peça (só laje, placa, parede e muro).
    traspasses: Option<Traspasses>,
    /// fck da peça, em MPa (só com traspasse).
    fck_peca: Option<f64>,
}

/// Peças da seleção: o id BIM de cada uma (com o handle que a trouxe) e as peças do Revit (sólidos da seleção).
struct Separada {
    bim: Vec<(String, Handle)>,
    revit: DoRevit,
}

/// Texto do motivo sem o prefixo do comando (a lista de «não armadas» põe o prefixo só no início da linha).
fn sem_prefixo(motivo: &str) -> String {
    motivo
        .strip_prefix("TRS_ARMAR: ")
        .unwrap_or(motivo)
        .to_owned()
}

/// Guarda a seleção com a hora de agora.
fn guardar_selecao(handles: Vec<Handle>) {
    if let Ok(mut guarda) = SELECAO.lock() {
        *guarda = Some((Instant::now(), handles));
    }
}

/// Guarda a resposta da janela com a hora de agora.
fn guardar_pedido(pedido: Pedido) {
    if let Ok(mut guarda) = PEDIDO.lock() {
        *guarda = Some((Instant::now(), pedido));
    }
}

/// Nome do tipo no plural: «pilares», «vigas», «lajes», «sapatas», «muros».
fn nome_no_plural(tipo: TipoArmacao) -> String {
    match tipo {
        TipoArmacao::Pilar => "pilares".to_owned(),
        outro => format!("{}s", outro.texto()),
    }
}

/// Singular ou plural do tipo com a contagem: «1 pilar», «8 pilares».
fn contagem(tipo: TipoArmacao, n: usize) -> String {
    if n == 1 {
        format!("1 {}", tipo.texto())
    } else {
        format!("{n} {}", nome_no_plural(tipo))
    }
}

/// Particípio com a concordância: pilar e muro são masculinos; viga, laje e sapata, femininos.
fn participio(tipo: TipoArmacao, n: usize) -> &'static str {
    match (tipo, n == 1) {
        (TipoArmacao::Pilar | TipoArmacao::Muro, true) => "armado",
        (TipoArmacao::Pilar | TipoArmacao::Muro, false) => "armados",
        (_, true) => "armada",
        (_, false) => "armadas",
    }
}

/// Lista de nomes: até [`MAX_NOMES`] por inteiro, e o resto como «e mais N».
fn lista(nomes: &[String]) -> String {
    let visiveis: Vec<&str> = nomes.iter().take(MAX_NOMES).map(String::as_str).collect();
    let mais = nomes.len().saturating_sub(MAX_NOMES);
    if mais == 0 {
        visiveis.join(", ")
    } else {
        format!("{} e mais {mais}", visiveis.join(", "))
    }
}

/// `true` se a peça BIM já tem armação legível com conjunto no registro, de qualquer tipo.
fn tem_armacao(lido: &Lido, registro: &RegistroConjuntos, id: &str) -> bool {
    armar_dwg::armacao_da_origem(lido, registro, &OrigemPeca::Bim(id.to_owned())).is_some()
}

/// `true` se a peça de fora já tinha armação. A do Revit é a origem `I:` (o texto dela); as outras são BIM.
fn tinha_armacao(lido: &Lido, registro: &RegistroConjuntos, id: &str, motivo: &str) -> bool {
    if motivo == MOTIVO_IFC {
        armar_dwg::armacao_da_origem(lido, registro, &OrigemPeca::Ifc(id.to_owned())).is_some()
    } else {
        tem_armacao(lido, registro, id)
    }
}

/// Linhas «não armadas», uma por motivo, na ordem da 1ª aparição, com todos os nomes. Quem já tinha armação sai no fim
/// da linha, com «continua com a armação anterior».
fn linhas_de_fora(
    fora: &[(String, String)],
    tinha_armacao: &dyn Fn(&str, &str) -> bool,
) -> Vec<String> {
    let mut motivos: Vec<(String, Vec<String>)> = Vec::new();
    for (id, motivo) in fora {
        match motivos.iter_mut().find(|(m, _)| m == motivo) {
            Some((_, ids)) => ids.push(id.clone()),
            None => motivos.push((motivo.clone(), vec![id.clone()])),
        }
    }
    motivos
        .iter()
        .map(|(motivo, ids)| {
            let nomes = ids.join(", ");
            let cabeca = if ids.len() == 1 {
                format!("{COMANDO}: 1 não armada ({nomes}): {motivo}")
            } else {
                format!("{COMANDO}: {} não armadas ({nomes}): {motivo}", ids.len())
            };
            let com: Vec<String> = ids
                .iter()
                .filter(|id| tinha_armacao(id.as_str(), motivo.as_str()))
                .cloned()
                .collect();
            match com.len() {
                0 => cabeca,
                1 => format!(
                    "{cabeca} ({} continua com a armação anterior)",
                    com.join(", ")
                ),
                _ => format!(
                    "{cabeca} ({} continuam com a armação anterior)",
                    com.join(", ")
                ),
            }
        })
        .collect()
}

/// Todas as de fora: as da janela, depois as da gravação.
fn fora_total(pedido: &Pedido, fora_exec: &[(String, String)]) -> Vec<(String, String)> {
    pedido
        .fora
        .iter()
        .chain(fora_exec.iter())
        .cloned()
        .collect()
}

/// `true` se a peça serve à janela: id válido, tipo com armação padrão e armação guardada legível. O motivo sai sem o
/// prefixo do comando.
fn servivel(
    elemento: &ElementoBim,
    lido: &Lido,
    registro: &RegistroConjuntos,
) -> Result<TipoArmacao, String> {
    let id = elemento.id();
    armar_dwg::validar_id_peca(id)?;
    let tipo = armar_peca::tipo_da_peca(elemento)?;
    if armar_dwg::ilegivel_da_origem(lido, registro, &OrigemPeca::Bim(id.to_owned())) {
        return Err(MOTIVO_ILEGIVEL.to_owned());
    }
    Ok(tipo)
}

/// Mensagem de seleção com tipos misturados, com a contagem de cada tipo na ordem pilar, viga, laje, sapata, muro.
fn mensagem_mistura(candidatas: &[Candidata]) -> String {
    let partes: Vec<String> = [
        TipoArmacao::Pilar,
        TipoArmacao::Viga,
        TipoArmacao::Laje,
        TipoArmacao::Sapata,
        TipoArmacao::Muro,
    ]
    .into_iter()
    .filter_map(|tipo| {
        let n = candidatas.iter().filter(|c| c.tipo == tipo).count();
        (n > 0).then(|| contagem(tipo, n))
    })
    .collect();
    format!(
        "{COMANDO}: a seleção mistura tipos ({}); selecione peças de um tipo só",
        partes.join(", ")
    )
}

/// Separa a seleção. Se há sólido BIM, só os sólidos contam (as barras e as arestas pegas junto somem em silêncio). Sem
/// sólido, cada barra de armação BIM vale como a peça dela, lendo as armações e o registro UMA vez; as do Revit (barras
/// `I:` e arestas do concreto) vão para `revit`. Ids repetidos contam uma vez; outros objetos são ignorados.
fn separar(host: &dyn HostApi, selecao: &[Handle]) -> Result<Separada, String> {
    // O desenho entra na memória do plugin antes do laço: sem isso cada carimbo é um pedido à base.
    let desenho = host.document();
    let mut bim: Vec<(String, Handle)> = Vec::new();
    for handle in selecao {
        let novo = bim::id_do_carimbo_bim(host, *handle)
            .filter(|id| !bim.iter().any(|(achado, _)| achado == id));
        if let Some(id) = novo {
            bim.push((id, *handle));
        }
    }
    if !bim.is_empty() {
        return Ok(Separada {
            bim,
            revit: DoRevit {
                itens: Vec::new(),
                pecas: Vec::new(),
            },
        });
    }
    let mut lidos: Option<(Lido, RegistroConjuntos)> = None;
    for handle in selecao {
        let Some(cid) = desenho
            .get_entity(*handle)
            .and_then(conjunto_dwg::id_do_carimbo)
        else {
            continue;
        };
        if lidos.is_none() {
            let lido = armar_dwg::ler(host).map_err(|m| format!("{COMANDO}: {m}"))?;
            let registro =
                conjunto_dwg::ler_registro(host).map_err(|m| format!("{COMANDO}: {m}"))?;
            lidos = Some((lido, registro));
        }
        let Some((lido, registro)) = &lidos else {
            continue;
        };
        let achada = lido
            .legiveis
            .iter()
            .find(|p| p.contem(cid) && registro.conjuntos.iter().any(|c| c.id == cid));
        if let Some(OrigemPeca::Bim(id)) = achada.map(|p| &p.origem)
            && !bim.iter().any(|(achado, _)| achado == id)
        {
            bim.push((id.clone(), *handle));
        }
    }
    let revit = armar_revit::da_selecao(host, selecao).map_err(|m| format!("{COMANDO}: {m}"))?;
    Ok(Separada { bim, revit })
}

/// Abre as peças da seleção: uma só vai pelo caminho de hoje (o clique e a janela dela); duas ou mais, pela janela de
/// várias. Sem peça BIM, as do Revit: um sólido só abre a janela dele, mais de um é recusado. Sem peça de concreto,
/// pede o clique (pré-seleção) ou dá erro (Enter). Quem não serve vai para a lista de fora.
pub(crate) fn abrir(host: &mut dyn HostApi, selecao: &[Handle], vinda: Vinda) -> Seguimento {
    let Separada { bim, revit } = match separar(host, selecao) {
        Ok(separada) => separada,
        Err(motivo) => {
            host.push_error(&motivo);
            return Seguimento::Fim;
        }
    };
    if bim.is_empty() && revit.itens.is_empty() {
        return match vinda {
            Vinda::PreSelecao => {
                host.push_info(
                    "TRS_ARMAR: a seleção não tem peça de concreto do TRSul; clique na peça",
                );
                Seguimento::Clique
            }
            Vinda::Selecionar => {
                host.push_error(TEXTO_SEM_PECA_BIM);
                Seguimento::Fim
            }
        };
    }
    if bim.is_empty() {
        return abrir_do_revit(host, revit, vinda);
    }
    if let (Some((_, handle)), true) = (bim.first(), bim.len() == 1 && revit.itens.is_empty()) {
        // Pré-seleção: a seleção sai, para o próximo TRS_ARMAR pedir o clique de novo e não reabrir esta peça.
        if vinda == Vinda::PreSelecao {
            let _ = host.set_selection(&[]);
        }
        armar::guardar_alvo(Instant::now(), *handle);
        armar::despachar_janela(host);
        return Seguimento::Fim;
    }
    let textos: Vec<String> = revit.itens.iter().map(|item| item.texto.clone()).collect();
    abrir_varias(host, &bim, &textos);
    Seguimento::Fim
}

/// Só peças do Revit na seleção: um sólido abre a janela dele (na pré-seleção, a seleção sai antes); mais de um é
/// recusado. Sólido que não se acha no concreto sai com o motivo.
fn abrir_do_revit(host: &mut dyn HostApi, revit: DoRevit, vinda: Vinda) -> Seguimento {
    let DoRevit { itens, pecas } = revit;
    if itens.len() > 1 {
        host.push_error(TEXTO_UMA_POR_VEZ);
        return Seguimento::Fim;
    }
    let Some(item) = itens.into_iter().next() else {
        return Seguimento::Fim;
    };
    if vinda == Vinda::PreSelecao {
        let _ = host.set_selection(&[]);
    }
    match item.solido {
        Ok((i, k)) => armar_revit::abrir_solido(host, &pecas, i, k),
        Err(motivo) => host.push_error(&format!("{COMANDO}: {motivo}")),
    }
    Seguimento::Fim
}

/// Duas ou mais peças (ou uma com peça do Revit junto): classifica na ordem do projeto, confere o tipo e abre a janela.
/// Nada é gravado aqui. `ifc` são os textos das peças do Revit, que ficam de fora.
fn abrir_varias(host: &mut dyn HostApi, bim: &[(String, Handle)], ifc: &[String]) {
    let projeto = match armar::elementos_do_projeto(host) {
        Ok(projeto) => projeto,
        Err(motivo) => return host.push_error(&motivo),
    };
    let lido = match armar_dwg::ler(host) {
        Ok(lido) => lido,
        Err(motivo) => return host.push_error(&format!("{COMANDO}: {motivo}")),
    };
    let registro = match conjunto_dwg::ler_registro(host) {
        Ok(registro) => registro,
        Err(motivo) => return host.push_error(&format!("{COMANDO}: {motivo}")),
    };
    let mut fora: Vec<(String, String)> = Vec::new();
    let mut candidatas: Vec<Candidata> = Vec::new();
    let mut no_projeto: BTreeSet<String> = BTreeSet::new();
    for elemento in &projeto {
        let id = elemento.id();
        if !bim.iter().any(|(b, _)| b == id) || !no_projeto.insert(id.to_owned()) {
            continue;
        }
        match servivel(elemento, &lido, &registro) {
            Ok(tipo) => candidatas.push(Candidata {
                id: id.to_owned(),
                elemento: elemento.clone(),
                tipo,
            }),
            Err(motivo) => fora.push((id.to_owned(), sem_prefixo(&motivo))),
        }
    }
    for (id, _) in bim {
        if !no_projeto.contains(id) {
            fora.push((id.clone(), MOTIVO_SEM_PROJETO.to_owned()));
        }
    }
    for texto in ifc {
        fora.push((texto.clone(), MOTIVO_IFC.to_owned()));
    }
    let Some(tipo) = candidatas.first().map(|c| c.tipo) else {
        let mut linhas = linhas_de_fora(&fora, &|id: &str, motivo: &str| {
            tinha_armacao(&lido, &registro, id, motivo)
        });
        if let Some(ultima) = linhas.last_mut() {
            ultima.push_str("; nada mudou");
        }
        return host.push_error(&linhas.join("\n"));
    };
    if candidatas.iter().any(|c| c.tipo != tipo) {
        return host.push_error(&mensagem_mistura(&candidatas));
    }
    let ids: Vec<String> = candidatas.iter().map(|c| c.id.clone()).collect();
    let ja_armadas: Vec<String> = candidatas
        .iter()
        .filter(|c| tem_armacao(&lido, &registro, &c.id))
        .map(|c| c.id.clone())
        .collect();
    let mut padroes = padroes_de_varias(tipo, &candidatas, &projeto, &lido, &registro);
    // Pilar novo sobre sapata: o cobrimento do lote é o maior do solo (ver `cobrimento_do_lote`).
    let cobrimento = if tipo == TipoArmacao::Pilar {
        cobrimento_do_lote(&candidatas, &projeto, &lido, &registro, &padroes)
    } else {
        None
    };
    let do_solo = cobrimento.is_some();
    if let Some(cobrimento) = cobrimento {
        armar::define(&mut padroes, "cobrimento", cobrimento);
    }
    // Com traspasse: o fck da janela é o menor das peças; se elas têm valores diferentes, a janela diz isso numa linha.
    let mut fck_info = None;
    if armar_peca::tem_traspasse(tipo) {
        let fcks: Vec<f64> = candidatas
            .iter()
            .map(|c| c.elemento.material().fck_mpa)
            .collect();
        let menor = fcks.iter().copied().fold(f64::INFINITY, f64::min);
        let maior = fcks.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        if menor.is_finite() && maior.is_finite() {
            armar::define(
                &mut padroes,
                traspasse_plano::ID_FCK,
                traspasse_plano::fck_na_janela(menor),
            );
            if cota_texto(menor) != cota_texto(maior) {
                fck_info = Some(format!(
                    "As peças têm fck de {} a {} MPa: o sugerido é o menor e vale para todas.",
                    cota_texto(menor),
                    cota_texto(maior)
                ));
            }
        }
    }
    let com_varios: Vec<String> = candidatas
        .iter()
        .filter(|c| {
            matches!(
                armar_peca::pilar_sobre(&projeto, &c.elemento),
                Sobre::Varios
            )
        })
        .map(|c| c.id.clone())
        .collect();
    if !com_varios.is_empty() {
        host.push_info(&format!(
            "{COMANDO}: há mais de um pilar em cima; o arranque padrão serve a um pilar só: {}",
            com_varios.join(", ")
        ));
    }
    host.start_interactive(Box::new(JanelaVarias {
        tipo,
        ids,
        ja_armadas,
        fora,
        padroes,
        do_solo,
        fck_info,
    }));
}

/// Padrões da janela de várias peças: a armação do mesmo tipo com o maior `ultimo` entre as da seleção; senão, a do tipo
/// mais recente do desenho; senão, a tabela. Sapata: o arranque é «Sim» se alguma tem pilar em cima; a seção é a menor
/// do topo entre elas.
fn padroes_de_varias(
    tipo: TipoArmacao,
    candidatas: &[Candidata],
    projeto: &[ElementoBim],
    lido: &Lido,
    registro: &RegistroConjuntos,
) -> Vec<(String, CampoJanela)> {
    let armada = candidatas
        .iter()
        .filter_map(|c| {
            armar_dwg::armacao_da_origem(lido, registro, &OrigemPeca::Bim(c.id.clone()))
                .filter(|a| a.tipo == tipo)
        })
        .max_by_key(|a| a.ultimo);
    let mut padroes = match armada {
        Some(peca) => armar_revit::sem_chaves_do_revit(&peca.campos),
        None => match armar_dwg::ultima_do_tipo(lido, registro, tipo) {
            Some(peca) => armar_revit::padroes_para_outra_peca(peca, false),
            None => armar_peca::padroes_da_tabela(&armar_peca::campos_do(tipo)),
        },
    };
    // Todas já armadas no tipo: valem os campos guardados, como no clique (a sapata armada não puxa o pilar de novo).
    let todas_armadas = candidatas.iter().all(|c| {
        armar_dwg::armacao_da_origem(lido, registro, &OrigemPeca::Bim(c.id.clone()))
            .is_some_and(|a| a.tipo == tipo)
    });

    if tipo == TipoArmacao::Sapata && !todas_armadas {
        let com_pilar = candidatas
            .iter()
            .any(|c| matches!(armar_peca::pilar_sobre(projeto, &c.elemento), Sobre::Um(_)));
        let arranque = if com_pilar {
            CampoJanela::Indice(1)
        } else {
            CampoJanela::Indice(0)
        };
        armar::define(&mut padroes, "arranque", arranque);
        // O cobrimento do arranque é o maior entre o lembrado e 4,5 (junto da fundação).
        let lembrado = armar::valor_de(&padroes, "p_cobrimento").cloned();
        armar::define(
            &mut padroes,
            "p_cobrimento",
            armar_peca::cobrimento_no_solo(lembrado.as_ref()),
        );
        let topos: Vec<(f64, f64)> = candidatas
            .iter()
            .filter_map(|c| match &c.elemento {
                ElementoBim::SapataIsolada { topo_x, topo_y, .. } => Some((*topo_x, *topo_y)),
                _ => None,
            })
            .collect();
        let menor_x = topos.iter().map(|(x, _)| *x).fold(f64::INFINITY, f64::min);
        let menor_y = topos.iter().map(|(_, y)| *y).fold(f64::INFINITY, f64::min);
        if menor_x.is_finite() && menor_y.is_finite() {
            armar::define(
                &mut padroes,
                "p_largura",
                CampoJanela::Texto(cota_texto(menor_x * 100.0)),
            );
            armar::define(
                &mut padroes,
                "p_profundidade",
                CampoJanela::Texto(cota_texto(menor_y * 100.0)),
            );
        }
    }
    // Peça nova nunca herda número de traspasse: só vazio ou 0 (a janela guardada vale se todas já estão armadas).
    if !todas_armadas {
        traspasse_plano::para_outra_peca(&mut padroes);
    }
    padroes
}

/// Cobrimento do lote de pilares: para cada pilar, o de junto da fundação (`cobrimento_sobre_sapata`) se ele ainda não
/// está armado e há sapata embaixo; senão, o que está em `padroes` (o lembrado). Vale o MAIOR número (no empate, o primeiro;
/// texto que não é número não entra). Só devolve `Some` se há ao menos um pilar novo sobre sapata: aí o valor vale para todos.
fn cobrimento_do_lote(
    candidatas: &[Candidata],
    projeto: &[ElementoBim],
    lido: &Lido,
    registro: &RegistroConjuntos,
    padroes: &[(String, CampoJanela)],
) -> Option<CampoJanela> {
    let lembrado = armar::valor_de(padroes, "cobrimento");
    let mut novo_sobre_sapata = false;
    let mut melhor: Option<(f64, CampoJanela)> = None;
    for candidata in candidatas {
        let sobre_sapata = !armar_peca::sapatas_sob(projeto, &candidata.elemento).is_empty();
        let valor = if sobre_sapata && !tem_armacao(lido, registro, &candidata.id) {
            novo_sobre_sapata = true;
            armar::cobrimento_sobre_sapata(lido, registro, projeto, &candidata.elemento, lembrado)
        } else {
            lembrado.cloned()
        };
        let Some(valor) = valor else {
            continue;
        };
        let Some(numero) = armar_peca::numero_do_campo(Some(&valor)) else {
            continue;
        };
        if melhor.as_ref().is_none_or(|(maior, _)| numero > *maior) {
            melhor = Some((numero, valor));
        }
    }
    if novo_sobre_sapata {
        melhor.map(|(_, valor)| valor)
    } else {
        None
    }
}

/// Janela de várias peças: os campos do tipo com os padrões, e, no alto, as peças, as já armadas e as de fora. `do_solo`:
/// há pilar novo sobre sapata, e a última linha diz que o cobrimento é o do solo.
struct JanelaVarias {
    tipo: TipoArmacao,
    ids: Vec<String>,
    ja_armadas: Vec<String>,
    fora: Vec<(String, String)>,
    padroes: Vec<(String, CampoJanela)>,
    do_solo: bool,
    /// Linha do fck quando as peças têm valores diferentes (a última da janela).
    fck_info: Option<String>,
}

impl JanelaVarias {
    /// Texto do alto da janela: as peças, as que já têm armação (serão trocadas) e as de fora.
    fn texto_pecas(&self) -> String {
        let mut texto = if self.ids.len() == 1 {
            format!("Peça: {}.", lista(&self.ids))
        } else {
            format!("Peças: {}.", lista(&self.ids))
        };
        if !self.ja_armadas.is_empty() {
            let n = self.ja_armadas.len();
            let verbo = if n == 1 { "já tem" } else { "já têm" };
            texto.push_str(&format!(
                " {n} {verbo} armação, que será trocada: {}.",
                lista(&self.ja_armadas)
            ));
        }
        if !self.fora.is_empty() {
            let nomes: Vec<String> = self.fora.iter().map(|(id, _)| id.clone()).collect();
            texto.push_str(&format!(" Ficam de fora: {}.", lista(&nomes)));
        }
        texto
    }

    /// A definição da janela: o título, os campos de `janela_armacao`, a linha de peças no alto e, para sapata, a nota.
    fn definicao(&self) -> DialogDef {
        let titulo = format!("TRSul: armar {}", contagem(self.tipo, self.ids.len()));
        let mut def = armar::janela_armacao(&titulo, self.tipo, &self.padroes);
        def.rows.insert(
            0,
            DialogRow::single(DialogControl::InfoText {
                text: self.texto_pecas(),
                align_h: None,
            }),
        );
        if self.tipo == TipoArmacao::Sapata {
            def = def.with_row(DialogRow::single(DialogControl::InfoText {
                text: TEXTO_SAPATAS.into(),
                align_h: None,
            }));
        }
        if self.do_solo {
            def = def.with_row(DialogRow::single(DialogControl::InfoText {
                text: TEXTO_SOLO.into(),
                align_h: None,
            }));
        }
        if let Some(texto) = &self.fck_info {
            def = def.with_row(DialogRow::single(DialogControl::InfoText {
                text: texto.clone(),
                align_h: None,
            }));
        }
        def
    }
}

impl InteractiveCommand for JanelaVarias {
    fn prompt(&self) -> String {
        COMANDO.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(self.definicao())
    }

    fn on_dialog_response(&mut self, response: DialogResponse) -> CommandStep {
        match response {
            DialogResponse::Submitted(mapa) => {
                guardar_pedido(Pedido {
                    tipo: self.tipo,
                    ids: self.ids.clone(),
                    fora: self.fora.clone(),
                    campos: conjunto_janela::campos_do_mapa(&mapa),
                });
                CommandStep::Dispatch(COMANDO_VARIAS_EXECUTAR.into())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

/// Campos de uma sapata da armação em várias peças, por peça. Com arranque «Sim», a seção (`p_largura`, `p_profundidade`)
/// é a do pilar sobre ela e, se o pilar tem armação, as barras dele. Sem pilar: tudo como digitado (aviso). Pilar sem
/// armação: a seção dele e as barras digitadas (aviso). Mais de um pilar: como digitado, e a conta recusa.
pub(crate) fn campos_da_sapata(
    campos: &[(String, CampoJanela)],
    sapata: &ElementoBim,
    projeto: &[ElementoBim],
    lido: &Lido,
    registro: &RegistroConjuntos,
) -> (Vec<(String, CampoJanela)>, Option<AvisoSapata>) {
    let arranque_sim = campos
        .iter()
        .any(|(chave, valor)| chave == "arranque" && *valor == CampoJanela::Indice(1));
    if !arranque_sim {
        return (campos.to_vec(), None);
    }
    let mut novos = campos.to_vec();
    match armar_peca::pilar_sobre(projeto, sapata) {
        Sobre::Nenhum => (novos, Some(AvisoSapata::SemPilar)),
        Sobre::Varios => (novos, None),
        Sobre::Um(ElementoBim::PilarRetangular {
            id,
            largura,
            profundidade,
            ..
        }) => {
            armar::define(
                &mut novos,
                "p_largura",
                CampoJanela::Texto(cota_texto(*largura * 100.0)),
            );
            armar::define(
                &mut novos,
                "p_profundidade",
                CampoJanela::Texto(cota_texto(*profundidade * 100.0)),
            );
            match armar::barras_do_pilar(lido, registro, id) {
                Some(barras) => {
                    for (chave, valor) in barras {
                        armar::define(&mut novos, &chave, valor);
                    }
                    (novos, None)
                }
                None => (novos, Some(AvisoSapata::PilarSemArmacao)),
            }
        }
        Sobre::Um(_) => (novos, None),
    }
}

/// Aviso C: a sapata já estava armada como sapata, o arranque ficou «Não» e há um pilar retangular em cima. É a mesma
/// regra do «está sem arranque» de `armar_peca::avisos_do_arranque` (que trata uma peça só).
fn sem_arranque_com_pilar(
    projeto: &[ElementoBim],
    sapata: &ElementoBim,
    campos: &[(String, CampoJanela)],
    anterior: Option<&DadosPeca>,
) -> bool {
    let sem_arranque = campos
        .iter()
        .any(|(chave, valor)| chave == "arranque" && *valor == CampoJanela::Indice(0));
    let ja_sapata = anterior.is_some_and(|a| a.tipo == TipoArmacao::Sapata);
    let com_pilar = matches!(
        armar_peca::pilar_sobre(projeto, sapata),
        Sobre::Um(ElementoBim::PilarRetangular { .. })
    );
    sem_arranque && ja_sapata && com_pilar
}

/// Id de cada conjunto antigo do registro que sai com a armação anterior das peças servidas, sem repetir.
fn conjuntos_antigos(registro: &RegistroConjuntos, servidas: &[Servida]) -> Vec<u32> {
    let mut antigos: Vec<u32> = Vec::new();
    for servida in servidas {
        let Some(anterior) = &servida.anterior else {
            continue;
        };
        for conjunto in &registro.conjuntos {
            if anterior.contem(conjunto.id) && !antigos.contains(&conjunto.id) {
                antigos.push(conjunto.id);
            }
        }
    }
    antigos
}

/// Handles dos sólidos BIM cujo id está na lista (os das peças que ficaram de fora e existem no desenho).
fn solidos_de(host: &dyn HostApi, ids: &[String]) -> Vec<Handle> {
    host.document()
        .entities()
        .map(|e| e.common().handle)
        .filter(|handle| bim::id_do_carimbo_bim(host, *handle).is_some_and(|id| ids.contains(&id)))
        .collect()
}

/// Resumo da gravação: «TRS_ARMAR: 7 pilares armados (2 já tinham armação, que foi trocada): N conjunto(s), N barra(s),
/// faixas».
fn resumo(
    tipo: TipoArmacao,
    servidas: &[Servida],
    ids: &[(u32, u32)],
    registro: &RegistroConjuntos,
) -> String {
    let n = servidas.len();
    let rearmadas = servidas.iter().filter(|s| s.anterior.is_some()).count();
    let barras: u32 = registro
        .conjuntos
        .iter()
        .filter(|c| ids.iter().any(|(id, _)| *id == c.id))
        .map(|c| c.distribuicao.n)
        .sum();
    let posicoes: Vec<u32> = ids.iter().map(|(_, pos)| *pos).collect();
    let ja = match rearmadas {
        0 => String::new(),
        1 => " (1 já tinha armação, que foi trocada)".to_owned(),
        k => format!(" ({k} já tinham armação, que foi trocada)"),
    };
    format!(
        "{COMANDO}: {} {}{ja}: {} conjunto(s), {barras} barra(s), {}",
        contagem(tipo, n),
        participio(tipo, n),
        ids.len(),
        malha_plano::faixas(&posicoes)
    )
}

/// Calcula e grava as peças da janela. Relê tudo; quem não cabe vai para as de fora. Tudo ou nada: uma troca do registro
/// num só grupo de desfazer. Erro antes da gravação não muda nada.
fn executar(host: &mut dyn HostApi, pedido: &Pedido) -> Result<Vec<String>, String> {
    let sem_troca = |motivo: &str| format!("{COMANDO}: {motivo}; nada mudou");
    let projeto = armar::elementos_do_projeto(host)?;
    let lista_ferros = conjunto_dwg::lista_do_desenho(host)
        .map_err(|m| sem_troca(&m))?
        .unwrap_or_default();
    let mut registro = conjunto_dwg::ler_registro(host).map_err(|m| sem_troca(&m))?;
    let antes = registro.clone();
    let lido = armar_dwg::ler(host).map_err(|m| sem_troca(&m))?;

    let mut fora_exec: Vec<(String, String)> = Vec::new();
    let mut servidas: Vec<Servida> = Vec::new();
    for id in &pedido.ids {
        let origem = OrigemPeca::Bim(id.clone());
        let Some(elemento) = projeto.iter().find(|e| e.id() == id.as_str()) else {
            fora_exec.push((id.clone(), MOTIVO_SEM_PROJETO.to_owned()));
            continue;
        };
        if armar_peca::tipo_da_peca(elemento).ok() != Some(pedido.tipo) {
            fora_exec.push((id.clone(), MOTIVO_MUDOU_TIPO.to_owned()));
            continue;
        }
        if armar_dwg::ilegivel_da_origem(&lido, &registro, &origem) {
            fora_exec.push((id.clone(), MOTIVO_ILEGIVEL.to_owned()));
            continue;
        }
        let (campos, aviso) = if pedido.tipo == TipoArmacao::Sapata {
            campos_da_sapata(&pedido.campos, elemento, &projeto, &lido, &registro)
        } else {
            (pedido.campos.clone(), None)
        };
        let apoio = armar::apoio_do_pilar(&lido, &registro, &projeto, elemento);
        match armar_peca::conta_da_peca(&projeto, elemento, pedido.tipo, &campos, apoio) {
            Ok(conta) if !conta.conjuntos.is_empty() => {
                let anterior = armar_dwg::armacao_da_origem(&lido, &registro, &origem).cloned();
                let aviso = aviso.or_else(|| {
                    let sem_arranque = pedido.tipo == TipoArmacao::Sapata
                        && sem_arranque_com_pilar(&projeto, elemento, &campos, anterior.as_ref());
                    sem_arranque.then_some(AvisoSapata::PilarSemArranque)
                });
                let fck_peca =
                    armar_peca::tem_traspasse(pedido.tipo).then(|| elemento.material().fck_mpa);
                servidas.push(Servida {
                    id: id.clone(),
                    origem,
                    campos,
                    conjuntos: conta.conjuntos,
                    anterior,
                    aviso,
                    avisos: conta.avisos,
                    traspasses: conta.traspasses,
                    fck_peca,
                });
            }
            Ok(_) => fora_exec.push((id.clone(), "nenhum conjunto".to_owned())),
            Err(motivo) => fora_exec.push((id.clone(), sem_prefixo(&motivo))),
        }
    }

    if servidas.is_empty() {
        let mut linhas = linhas_de_fora(
            &fora_total(pedido, &fora_exec),
            &|id: &str, motivo: &str| tinha_armacao(&lido, &antes, id, motivo),
        );
        if let Some(ultima) = linhas.last_mut() {
            ultima.push_str("; nada mudou");
        }
        return Err(linhas.join("\n"));
    }

    let antigos = conjuntos_antigos(&registro, &servidas);
    let novos: Vec<NovoConjunto> = servidas
        .iter()
        .flat_map(|s| s.conjuntos.iter().cloned())
        .collect();
    let ids = registro
        .trocar_grupo(&lista_ferros, &antigos, novos)
        .map_err(|erro| sem_troca(&format!("{erro}")))?;

    let mut dados: Vec<DadosPeca> = Vec::new();
    let mut proximo =
        armar_dwg::proximo_id_com(&lido, crate::prancha_registro::maior_armacao_citada(&*host));
    let mut posicao = 0usize;
    for servida in &servidas {
        let fim = posicao + servida.conjuntos.len();
        let Some(fatia) = ids.get(posicao..fim) else {
            return Err(sem_troca("conjuntos fora da ordem"));
        };
        let (Some(primeiro), Some(ultimo)) =
            (fatia.first().map(|p| p.0), fatia.last().map(|p| p.0))
        else {
            return Err(sem_troca("nenhum conjunto"));
        };
        posicao = fim;
        let id_linha = match &servida.anterior {
            Some(anterior) => anterior.id,
            None => {
                let livre = proximo;
                proximo = proximo.saturating_add(1);
                livre
            }
        };
        dados.push(DadosPeca {
            id: id_linha,
            origem: servida.origem.clone(),
            tipo: pedido.tipo,
            campos: servida.campos.clone(),
            primeiro,
            ultimo,
        });
    }
    // Conferência de todas as linhas novas antes de abrir o grupo de desfazer.
    for peca in &dados {
        peca.para_linha()
            .map_err(|motivo| format!("{motivo}; nada mudou"))?;
    }

    let mut mudou = false;
    host.begin_undo_group(ROTULO_DESFAZER);
    let resultado = armar::trocar(host, &antes, &registro, &ids, &antigos, dados, &mut mudou);
    host.end_undo_group();
    if mudou {
        host.set_dirty();
    }
    let saiu = resultado?;

    let previstas: u32 = antes
        .conjuntos
        .iter()
        .filter(|c| antigos.contains(&c.id))
        .map(|c| c.distribuicao.n)
        .sum();
    let copiadas = saiu.saturating_sub(previstas);
    let mut linhas = vec![resumo(pedido.tipo, &servidas, &ids, &registro)];
    if copiadas > 0 {
        linhas.push(armar::aviso_de_copias(copiadas));
    }
    linhas.extend(linhas_do_traspasse(pedido.tipo, &servidas));
    let todas = fora_total(pedido, &fora_exec);
    linhas.extend(linhas_de_fora(&todas, &|id: &str, motivo: &str| {
        tinha_armacao(&lido, &antes, id, motivo)
    }));
    // Avisos novos: depois das de fora e antes da frase da seleção.
    let houve_aviso = servidas.iter().any(|s| !s.avisos.is_empty());
    linhas.extend(linhas_de_avisos(pedido.tipo, &servidas));

    let ids_fora: Vec<String> = todas.iter().map(|(id, _)| id.clone()).collect();
    let solidos = solidos_de(&*host, &ids_fora);
    let selecionou = host.set_selection(&solidos).is_ok();
    if selecionou && !solidos.is_empty() {
        // «Outros valores» só resolve para quem não coube na conta; as de motivo fixo (sem projeto, outro tipo, ilegível) não.
        let com_valor = fora_exec.iter().any(|(_, motivo)| {
            motivo != MOTIVO_SEM_PROJETO && motivo != MOTIVO_MUDOU_TIPO && motivo != MOTIVO_ILEGIVEL
        });
        linhas.push(
            if com_valor {
                FRASE_SELECAO
            } else {
                FRASE_SELECAO_SO
            }
            .to_owned(),
        );
    }

    let sem_pilar: Vec<String> = servidas
        .iter()
        .filter(|s| s.aviso == Some(AvisoSapata::SemPilar))
        .map(|s| s.id.clone())
        .collect();
    if !sem_pilar.is_empty() {
        linhas.push(format!(
            "{COMANDO}: sem pilar retangular com a base no topo, o arranque ficou no centro, sem giro: {}",
            sem_pilar.join(", ")
        ));
    }
    let sem_armacao: Vec<String> = servidas
        .iter()
        .filter(|s| s.aviso == Some(AvisoSapata::PilarSemArmacao))
        .map(|s| s.id.clone())
        .collect();
    if !sem_armacao.is_empty() {
        linhas.push(format!(
            "{COMANDO}: pilar em cima ainda sem armação, arranque com as barras digitadas (confira): {}",
            sem_armacao.join(", ")
        ));
    }
    let sem_arranque: Vec<String> = servidas
        .iter()
        .filter(|s| s.aviso == Some(AvisoSapata::PilarSemArranque))
        .map(|s| s.id.clone())
        .collect();
    if !sem_arranque.is_empty() {
        linhas.push(format!(
            "{COMANDO}: há pilar em cima e a sapata está sem arranque: {}",
            sem_arranque.join(", ")
        ));
    }
    // A frase final vem por último, e só se houve aviso novo.
    if houve_aviso {
        linhas.push(armar_avisos::FRASE_FINAL.to_owned());
    }
    Ok(linhas)
}

/// As linhas de traspasse do lote, depois do resumo e das cópias: uma linha do calculado com as direções de todas as peças,
/// e uma linha do fck se ele é maior que o de alguma peça (uma peça: o nome e o fck dela; várias: a contagem e a lista).
fn linhas_do_traspasse(tipo: TipoArmacao, servidas: &[Servida]) -> Vec<String> {
    let Some(fck) = servidas
        .iter()
        .find_map(|s| s.traspasses.as_ref())
        .map(|t| t.fck_mpa)
    else {
        return Vec::new();
    };
    let direcoes: Vec<&Resolvida> = servidas
        .iter()
        .filter_map(|s| s.traspasses.as_ref())
        .flat_map(|t| t.direcoes.iter())
        .collect();
    let mut linhas: Vec<String> = traspasse_plano::linha_do_calculado(COMANDO, fck, direcoes)
        .into_iter()
        .collect();
    let maiores: Vec<&Servida> = servidas
        .iter()
        .filter(|s| {
            s.fck_peca
                .is_some_and(|da_peca| traspasse_plano::fck_maior(fck, da_peca))
        })
        .collect();
    let de_quem = match maiores.as_slice() {
        [] => None,
        [unica] => Some(format!(
            "da peça {} ({} MPa)",
            unica.id,
            cota_texto(unica.fck_peca.unwrap_or(fck))
        )),
        varias => {
            let nomes: Vec<String> = varias.iter().map(|s| s.id.clone()).collect();
            Some(format!(
                "de {} ({})",
                contagem(tipo, varias.len()),
                lista(&nomes)
            ))
        }
    };
    if let Some(de_quem) = de_quem {
        linhas.push(traspasse_plano::aviso_do_fck(fck, &de_quem));
    }
    linhas
}

/// `true` se `a` é pior que `b` (do mesmo código): a maior razão. Num mínimo com valor zero a razão é infinita nos dois, e
/// o pior é o que pede mais.
fn e_pior(a: &Aviso, b: &Aviso) -> bool {
    let (ra, rb) = (a.razao(), b.razao());
    ra > rb || (ra.is_infinite() && rb.is_infinite() && a.limite > b.limite)
}

/// Avisos novos das peças servidas, um grupo por código, na ordem do código (sem a frase final). Uma peça: «aviso no pilar
/// P1: …». Várias: «aviso em 13 pilares (P1, … e mais 1), no pior caso: …», com o pior valor; sem «, no pior caso» se o texto
/// é o mesmo em todas.
fn linhas_de_avisos(tipo: TipoArmacao, servidas: &[Servida]) -> Vec<String> {
    let codigos: BTreeSet<CodigoAviso> = servidas
        .iter()
        .flat_map(|s| s.avisos.iter().map(|a| a.codigo))
        .collect();
    let mut linhas = Vec::new();
    for codigo in codigos {
        let por_peca: Vec<(&str, Aviso)> = servidas
            .iter()
            .filter_map(|s| {
                s.avisos
                    .iter()
                    .find(|a| a.codigo == codigo)
                    .map(|a| (s.id.as_str(), *a))
            })
            .collect();
        let Some(primeiro) = por_peca.first().copied() else {
            continue;
        };
        let (_, pior) = por_peca.iter().fold(primeiro, |melhor, atual| {
            if e_pior(&atual.1, &melhor.1) {
                *atual
            } else {
                melhor
            }
        });
        let texto = pior.texto();
        if let [(id, _)] = por_peca.as_slice() {
            linhas.push(format!(
                "{COMANDO}: aviso {} {} {id}: {texto}",
                armar_avisos::artigo(tipo),
                tipo.texto()
            ));
        } else {
            let ids: Vec<String> = por_peca.iter().map(|(id, _)| (*id).to_owned()).collect();
            let mesmo = por_peca.iter().all(|(_, aviso)| aviso.texto() == texto);
            let sufixo = if mesmo { "" } else { ", no pior caso" };
            linhas.push(format!(
                "{COMANDO}: aviso em {} ({}){sufixo}: {texto}",
                contagem(tipo, por_peca.len()),
                lista(&ids)
            ));
        }
    }
    linhas
}

/// Passo `TRS_ARMAR_SELECIONAR` (interno, pelo Enter do clique da peça): pede as peças do mesmo tipo.
pub(crate) fn despachar_selecionar(host: &mut dyn HostApi) {
    host.start_interactive(Box::new(SelecionarVarias {
        handles: BTreeSet::new(),
    }));
}

/// Seleção das peças e das barras de armação, até o Enter.
struct SelecionarVarias {
    handles: BTreeSet<Handle>,
}

impl InteractiveCommand for SelecionarVarias {
    fn prompt(&self) -> String {
        PROMPT_SELECAO.into()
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
        guardar_selecao(self.handles.iter().copied().collect());
        CommandStep::Dispatch(COMANDO_VARIAS.into())
    }
}

/// Passo `TRS_ARMAR_VARIAS` (interno): abre a janela das peças da seleção guardada pelo Enter.
pub(crate) fn despachar_varias(host: &mut dyn HostApi) {
    let guardado = SELECAO.lock().ok().and_then(|mut g| g.take());
    let handles = match guardado {
        None => {
            return host.push_error(&format!("{COMANDO_VARIAS} é interno; use {COMANDO}"));
        }
        Some((instante, _)) if vencido(instante, Instant::now()) => {
            return host.push_error(armar::TEXTO_VENCIDO);
        }
        Some((_, handles)) => handles,
    };
    if handles.is_empty() {
        return host.push_error(TEXTO_NADA_SELECIONADO);
    }
    abrir(host, &handles, Vinda::Selecionar);
}

/// Passo `TRS_ARMAR_VARIAS_EXECUTAR` (interno): grava as peças com a resposta guardada.
pub(crate) fn executar_varias(host: &mut dyn HostApi) {
    let guardado = PEDIDO.lock().ok().and_then(|mut g| g.take());
    let pedido = match guardado {
        None => {
            return host.push_error(&format!(
                "{COMANDO_VARIAS_EXECUTAR} é interno; use {COMANDO}"
            ));
        }
        Some((instante, _)) if vencido(instante, Instant::now()) => {
            return host.push_error(armar::TEXTO_VENCIDO);
        }
        Some((_, pedido)) => pedido,
    };
    match executar(host, &pedido) {
        Ok(linhas) => {
            for linha in &linhas {
                host.push_info(linha);
            }
        }
        Err(motivo) => host.push_error(&motivo),
    }
}

#[cfg(test)]
mod testes;

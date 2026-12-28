//! Comandos de acessos de obra (Parte 5): `TRS_ACESSO`, `TRS_ACESSOSECOES` e
//! `TRS_ACESSOVOLUMES`.
//!
//! Cada acesso é armazenado como um projeto completo em `ACESSO_01`..`ACESSO_99` no dicionário
//! `TRSUL_CIVIL`, com `tipo = acesso` e `fonte = desenho`, e suas entidades recebem o nome do
//! registro no XDATA para que redesenhar um acesso preserve todos os outros no mesmo desenho.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::Instant;

use civil_cli::projeto::{Projeto, conferir_rascunho};
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue};
use ocs_plugin_api::host::{CommandStep, HostApi, InteractiveCommand};

use crate::canal;
use crate::desenho_canal::CONTEXTO_ACESSO;
use crate::importar_landxml::{Guarda, guardar, tirar};
use crate::leitura_nativa::listar_objetos_nativos;
use crate::painel::{PAINEL_ACESSO_VOLUMES, marcar_falha};
use crate::projeto::{tem_registro, texto_do_registro, vencido};
use crate::projeto_texto::{CABECALHO, definir, valor};
use crate::secoes;
use crate::usar_desenho::{OpcoesDesenho, opcoes_do_desenho};
use crate::volumes;

/// Comando principal: cadastra ou edita um acesso e desenha a planta.
pub(crate) const COMANDO: &str = "TRS_ACESSO";
/// Comando interno: abre a janela de edição após escolher qual acesso editar/criar.
pub(crate) const COMANDO_ABRIR: &str = "TRS_ACESSO_ABRIR";
/// Comando interno: grava o `ACESSO_NN` e desenha a planta.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_ACESSO_EXECUTAR";

/// Comando das seções transversais do acesso.
pub(crate) const COMANDO_SECOES: &str = "TRS_ACESSOSECOES";
/// Comando interno de seções para o acesso escolhido.
pub(crate) const COMANDO_SECOES_EXECUTAR: &str = "TRS_ACESSOSECOES_EXECUTAR";

/// Comando de volumes e painel do acesso.
pub(crate) const COMANDO_VOLUMES: &str = "TRS_ACESSOVOLUMES";
/// Comando interno de volumes para o acesso escolhido.
pub(crate) const COMANDO_VOLUMES_EXECUTAR: &str = "TRS_ACESSOVOLUMES_EXECUTAR";

const ROTULO_DESFAZER: &str = "TRSul: acesso";
const OPCAO_NOVO: &str = "(novo acesso)";

/// Registro selecionado para abrir na segunda janela (`None` = criar novo).
#[derive(Debug, Clone)]
struct PedidoAbrir {
    registro: Option<String>,
    opcoes: OpcoesDesenho,
}

/// Dados preenchidos na janela de acesso, prontos para gravar e desenhar.
#[derive(Debug, Clone)]
pub(crate) struct EscolhaAcesso {
    pub registro: Option<String>,
    pub nome: String,
    pub terreno: String,
    pub rocha: Option<String>,
    pub eixo: String,
    pub perfil: String,
    pub largura_plataforma: String,
    pub talude_solo: String,
    pub talude_rocha: String,
    pub talude_aterro: String,
    pub berma_solo_altura: String,
    pub berma_solo_largura: String,
    pub berma_rocha_altura: String,
    pub berma_rocha_largura: String,
    pub rev_espessura: String,
    pub rev_material: String,
    pub rampa_maxima: String,
    pub raio_minimo: String,
    pub intervalo: String,
}

/// Acesso escolhido para `TRS_ACESSOSECOES` ou `TRS_ACESSOVOLUMES`.
#[derive(Debug, Clone)]
struct PedidoAlvo {
    registro: String,
    nome: String,
}

static PENDENTE_ABRIR: Guarda<PedidoAbrir> = Mutex::new(None);
static PENDENTE_GRAVAR: Guarda<EscolhaAcesso> = Mutex::new(None);
static PENDENTE_SECOES: Guarda<PedidoAlvo> = Mutex::new(None);
static PENDENTE_VOLUMES: Guarda<PedidoAlvo> = Mutex::new(None);

/// Lista `(registro, nome)` de todos os `ACESSO_01..99` gravados no desenho, em ordem.
pub(crate) fn listar_acessos(host: &dyn HostApi) -> Vec<(String, String)> {
    let mut saida = Vec::new();
    for i in 1u8..=99 {
        let reg = format!("ACESSO_{i:02}");
        if !tem_registro(host, &reg) {
            continue;
        }
        let nome = texto_do_registro(host, &reg)
            .ok()
            .flatten()
            .and_then(|t| valor(&t, "nome"))
            .map(|n| n.trim().to_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| reg.clone());
        saida.push((reg, nome));
    }
    saida
}

/// Primeiro registro livre entre `ACESSO_01` e `ACESSO_99`.
pub(crate) fn proximo_registro(host: &dyn HostApi) -> Result<String, String> {
    for i in 1u8..=99 {
        let reg = format!("ACESSO_{i:02}");
        if !tem_registro(host, &reg) {
            return Ok(reg);
        }
    }
    Err("limite de 99 acessos atingido neste desenho".to_owned())
}

/// Sufixo do CSV de volumes do acesso, com o mesmo slug das ensecadeiras e barragens:
/// `<desenho>-acesso-<slug>-volumes.csv` (ex.: "Acesso A" → `acesso-acesso_a-volumes`).
fn sufixo_csv_acesso(nome: &str) -> String {
    format!("acesso-{}-volumes", crate::ensecadeira::slug_do_nome(nome))
}

fn texto_campo(valores: &HashMap<String, DialogValue>, id: &str) -> String {
    match valores.get(id) {
        Some(DialogValue::Text(s)) => s.trim().to_owned(),
        _ => String::new(),
    }
}

fn escolha_indice(valores: &HashMap<String, DialogValue>, id: &str) -> Option<usize> {
    match valores.get(id) {
        Some(DialogValue::Choice { index, .. }) => Some(*index),
        _ => None,
    }
}

fn sem_controle(s: &str, rotulo: &str) -> Result<(), String> {
    if s.chars().any(|c| c.is_control()) {
        return Err(format!("«{rotulo}» tem caractere de controle inválido"));
    }
    Ok(())
}

/// Monta e valida o texto do projeto para um acesso.
pub(crate) fn montar_texto_acesso(escolha: &EscolhaAcesso) -> Result<String, String> {
    let nome = escolha.nome.trim();
    if nome.is_empty() {
        return Err("preencha «Nome do acesso»".to_owned());
    }
    sem_controle(nome, "Nome do acesso")?;

    let largura = escolha.largura_plataforma.trim();
    if largura.is_empty() {
        return Err("preencha «Largura da plataforma (m)»".to_owned());
    }
    let talude_solo = escolha.talude_solo.trim();
    if talude_solo.is_empty() {
        return Err("preencha «Talude de corte em solo (H:V)»".to_owned());
    }
    let talude_aterro = escolha.talude_aterro.trim();
    if talude_aterro.is_empty() {
        return Err("preencha «Talude de aterro (H:V)»".to_owned());
    }
    if escolha.rocha.is_some() && escolha.talude_rocha.trim().is_empty() {
        return Err("preencha «Talude de corte em rocha (H:V)»".to_owned());
    }

    let campos_texto = [
        ("Largura da plataforma", largura),
        ("Talude em solo", talude_solo),
        ("Talude em rocha", escolha.talude_rocha.trim()),
        ("Talude de aterro", talude_aterro),
        ("Berma em solo (altura)", escolha.berma_solo_altura.trim()),
        ("Berma em solo (largura)", escolha.berma_solo_largura.trim()),
        ("Berma em rocha (altura)", escolha.berma_rocha_altura.trim()),
        (
            "Berma em rocha (largura)",
            escolha.berma_rocha_largura.trim(),
        ),
        ("Revestimento (espessura)", escolha.rev_espessura.trim()),
        ("Revestimento (material)", escolha.rev_material.trim()),
        ("Rampa máxima", escolha.rampa_maxima.trim()),
        ("Raio mínimo", escolha.raio_minimo.trim()),
        ("Intervalo entre estacas", escolha.intervalo.trim()),
    ];
    for (rotulo, val) in campos_texto {
        sem_controle(val, rotulo)?;
    }

    let rampa = if escolha.rampa_maxima.trim().is_empty() {
        "12"
    } else {
        escolha.rampa_maxima.trim()
    };
    let raio = if escolha.raio_minimo.trim().is_empty() {
        "25"
    } else {
        escolha.raio_minimo.trim()
    };
    let intervalo = if escolha.intervalo.trim().is_empty() {
        "20"
    } else {
        escolha.intervalo.trim()
    };

    fn opt(s: &str) -> Option<&str> {
        let t = s.trim();
        if t.is_empty() { None } else { Some(t) }
    }

    let rev_esp = opt(&escolha.rev_espessura);
    let rev_mat = opt(&escolha.rev_material);

    let mut mudancas: Vec<(&str, Option<&str>)> = vec![
        ("tipo", Some("acesso")),
        ("fonte", Some("desenho")),
        ("nome", Some(nome)),
        ("superficie.terreno", Some(escolha.terreno.as_str())),
        ("superficie.rocha", escolha.rocha.as_deref()),
        ("eixo", Some(escolha.eixo.as_str())),
        ("perfil", Some(escolha.perfil.as_str())),
        ("secao.largura_fundo", Some(largura)),
        ("secao.talude_solo", Some(talude_solo)),
        ("secao.talude_rocha", opt(&escolha.talude_rocha)),
        ("secao.talude_aterro", Some(talude_aterro)),
        ("secao.berma_solo_altura", opt(&escolha.berma_solo_altura)),
        ("secao.berma_solo_largura", opt(&escolha.berma_solo_largura)),
        ("secao.berma_rocha_altura", opt(&escolha.berma_rocha_altura)),
        (
            "secao.berma_rocha_largura",
            opt(&escolha.berma_rocha_largura),
        ),
        ("acesso.rampa_maxima", Some(rampa)),
        ("acesso.raio_minimo", Some(raio)),
        ("estacas.intervalo", Some(intervalo)),
    ];

    if let Some(esp) = rev_esp {
        mudancas.push(("revestimento.espessura_fundo", Some(esp)));
        mudancas.push(("revestimento.espessura_taludes", Some("0")));
        mudancas.push(("revestimento.altura", Some("0")));
        mudancas.push(("revestimento.material", rev_mat));
    } else {
        mudancas.push(("revestimento.espessura_fundo", None));
        mudancas.push(("revestimento.espessura_taludes", None));
        mudancas.push(("revestimento.altura", None));
        mudancas.push(("revestimento.material", None));
    }

    let texto = definir(CABECALHO, &mudancas);
    Projeto::ler(&texto, Path::new(".")).map_err(|e| e.mensagem)?;
    conferir_rascunho(&texto).map_err(|e| e.mensagem)?;
    Ok(texto)
}

/// Verifica se outro `ACESSO_NN` diferente de `atual` já usa `nome`, ou um nome que grava o mesmo
/// arquivo de volumes (mesmo slug: "A/B" e "A-B" não podem coexistir).
fn nome_duplicado(host: &dyn HostApi, atual: Option<&str>, nome: &str) -> Result<(), String> {
    let alvo = nome.trim();
    let slug_alvo = crate::ensecadeira::slug_do_nome(alvo);
    for (reg, existente) in listar_acessos(host) {
        if atual.is_some_and(|a| a == reg) {
            continue;
        }
        if existente.trim().eq_ignore_ascii_case(alvo) {
            return Err(format!(
                "já existe um acesso chamado «{existente}» ({reg}); escolha outro nome"
            ));
        }
        if crate::ensecadeira::slug_do_nome(existente.trim()) == slug_alvo {
            return Err(format!(
                "já existe um acesso chamado «{existente}» ({reg}) que grava o mesmo arquivo; escolha outro nome"
            ));
        }
    }
    Ok(())
}

/// Janela 1 de `TRS_ACESSO` quando já há acessos no desenho: escolher qual editar ou criar novo.
#[derive(Debug)]
struct JanelaEscolherAcesso {
    acessos: Vec<(String, String)>,
    opcoes: OpcoesDesenho,
}

impl JanelaEscolherAcesso {
    fn def(&self) -> DialogDef {
        let mut lista: Vec<String> = self.acessos.iter().map(|(_, nome)| nome.clone()).collect();
        lista.push(OPCAO_NOVO.to_owned());
        DialogDef::new("TRSul: acessos do desenho")
            .with_row(DialogRow::single(DialogControl::InfoText {
                text: "Escolha um acesso existente para editar ou crie um novo.".into(),
                align_h: None,
            }))
            .with_row(DialogRow::single(DialogControl::Choice {
                id: "acesso".into(),
                label: "Acesso".into(),
                options: lista,
                default_index: 0,
            }))
    }
}

impl InteractiveCommand for JanelaEscolherAcesso {
    fn prompt(&self) -> String {
        COMANDO.into()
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
        let idx = escolha_indice(&valores, "acesso").unwrap_or(0);
        let registro = self.acessos.get(idx).map(|(reg, _)| reg.clone());
        guardar(
            &PENDENTE_ABRIR,
            Ok(PedidoAbrir {
                registro,
                opcoes: self.opcoes.clone(),
            }),
        );
        CommandStep::Dispatch(COMANDO_ABRIR.to_owned())
    }
}

/// Janela 2 de `TRS_ACESSO`: formulário de parâmetros do acesso.
#[derive(Debug)]
struct JanelaAcesso {
    registro: Option<String>,
    opcoes: OpcoesDesenho,
    texto_atual: Option<String>,
    nome_sugerido: String,
}

impl JanelaAcesso {
    fn campo(&self, chave: &str, padrao: &str) -> String {
        self.texto_atual
            .as_deref()
            .and_then(|t| valor(t, chave))
            .unwrap_or_else(|| padrao.to_owned())
    }

    fn padroes_nativos(&self) -> (usize, usize, usize, usize) {
        crate::usar_desenho::indices_padrao(&self.opcoes, self.texto_atual.as_deref())
    }

    fn def(&self) -> DialogDef {
        let (t_i, r_i, e_i, p_i) = self.padroes_nativos();
        let perfis_rotulos: Vec<String> = self
            .opcoes
            .perfis
            .iter()
            .map(|(r, _, _)| r.clone())
            .collect();
        let titulo = match &self.registro {
            Some(reg) => format!("TRSul: acesso ({reg})"),
            None => "TRSul: novo acesso".to_owned(),
        };
        let texto = |id: &str, label: &str, padrao: &str| DialogControl::Text {
            id: id.into(),
            label: label.into(),
            default: padrao.into(),
        };
        DialogDef::new(&titulo)
            .with_row(DialogRow::single(texto(
                "nome",
                "Nome do acesso",
                &self.campo("nome", &self.nome_sugerido),
            )))
            .with_row(DialogRow::new(vec![
                DialogControl::Choice {
                    id: "terreno".into(),
                    label: "Terreno".into(),
                    options: self.opcoes.superficies.clone(),
                    default_index: t_i,
                },
                DialogControl::Choice {
                    id: "rocha".into(),
                    label: "Rocha".into(),
                    options: self.opcoes.rochas.clone(),
                    default_index: r_i,
                },
            ]))
            .with_row(DialogRow::new(vec![
                DialogControl::Choice {
                    id: "eixo".into(),
                    label: "Eixo".into(),
                    options: self.opcoes.eixos.clone(),
                    default_index: e_i,
                },
                DialogControl::Choice {
                    id: "perfil".into(),
                    label: "Perfil".into(),
                    options: perfis_rotulos,
                    default_index: p_i,
                },
            ]))
            .with_row(DialogRow::new(vec![
                texto(
                    "largura_plataforma",
                    "Largura da plataforma (m)",
                    &self.campo("secao.largura_fundo", "6"),
                ),
                texto(
                    "intervalo",
                    "Intervalo entre estacas (m)",
                    &self.campo("estacas.intervalo", "20"),
                ),
            ]))
            .with_row(DialogRow::new(vec![
                texto(
                    "talude_solo",
                    "Talude de corte em solo (H:V)",
                    &self.campo("secao.talude_solo", "1"),
                ),
                texto(
                    "talude_aterro",
                    "Talude de aterro (H:V)",
                    &self.campo("secao.talude_aterro", "1,5"),
                ),
            ]))
            .with_row(DialogRow::single(texto(
                "talude_rocha",
                "Talude de corte em rocha (H:V, se houver rocha)",
                &self.campo("secao.talude_rocha", ""),
            )))
            .with_row(DialogRow::new(vec![
                texto(
                    "berma_solo_altura",
                    "Bermas em solo: altura (m, opcional)",
                    &self.campo("secao.berma_solo_altura", ""),
                ),
                texto(
                    "berma_solo_largura",
                    "Bermas em solo: largura (m, opcional)",
                    &self.campo("secao.berma_solo_largura", ""),
                ),
            ]))
            .with_row(DialogRow::new(vec![
                texto(
                    "berma_rocha_altura",
                    "Bermas em rocha: altura (m, opcional)",
                    &self.campo("secao.berma_rocha_altura", ""),
                ),
                texto(
                    "berma_rocha_largura",
                    "Bermas em rocha: largura (m, opcional)",
                    &self.campo("secao.berma_rocha_largura", ""),
                ),
            ]))
            .with_row(DialogRow::new(vec![
                texto(
                    "rev_espessura",
                    "Revestimento primário: espessura (m, opcional)",
                    &self.campo("revestimento.espessura_fundo", ""),
                ),
                texto(
                    "rev_material",
                    "Revestimento primário: material (opcional)",
                    &self.campo("revestimento.material", ""),
                ),
            ]))
            .with_row(DialogRow::new(vec![
                texto(
                    "rampa_maxima",
                    "Rampa máxima (%)",
                    &self.campo("acesso.rampa_maxima", "12"),
                ),
                texto(
                    "raio_minimo",
                    "Raio mínimo (m)",
                    &self.campo("acesso.raio_minimo", "25"),
                ),
            ]))
    }
}

impl InteractiveCommand for JanelaAcesso {
    fn prompt(&self) -> String {
        COMANDO.into()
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
        let montar = || -> Result<EscolhaAcesso, String> {
            let Some(t_i) = escolha_indice(&valores, "terreno") else {
                return Err("escolha de terreno inválida".to_owned());
            };
            let Some(r_i) = escolha_indice(&valores, "rocha") else {
                return Err("escolha de rocha inválida".to_owned());
            };
            let Some(e_i) = escolha_indice(&valores, "eixo") else {
                return Err("escolha de eixo inválida".to_owned());
            };
            let Some(p_i) = escolha_indice(&valores, "perfil") else {
                return Err("escolha de perfil inválida".to_owned());
            };
            let Some(terreno) = self.opcoes.superficies.get(t_i).cloned() else {
                return Err("terreno fora da lista".to_owned());
            };
            let rocha = if r_i == 0 {
                None
            } else {
                let Some(nome_r) = self.opcoes.rochas.get(r_i).cloned() else {
                    return Err("rocha fora da lista".to_owned());
                };
                Some(nome_r)
            };
            let Some(eixo) = self.opcoes.eixos.get(e_i).cloned() else {
                return Err("eixo fora da lista".to_owned());
            };
            let Some((_, eixo_do_perfil, perfil)) = self.opcoes.perfis.get(p_i).cloned() else {
                return Err("perfil fora da lista".to_owned());
            };
            if eixo_do_perfil != eixo {
                return Err(format!(
                    "o perfil «{perfil}» pertence ao eixo «{eixo_do_perfil}», não a «{eixo}»"
                ));
            }
            Ok(EscolhaAcesso {
                registro: self.registro.clone(),
                nome: texto_campo(&valores, "nome"),
                terreno,
                rocha,
                eixo,
                perfil,
                largura_plataforma: texto_campo(&valores, "largura_plataforma"),
                talude_solo: texto_campo(&valores, "talude_solo"),
                talude_rocha: texto_campo(&valores, "talude_rocha"),
                talude_aterro: texto_campo(&valores, "talude_aterro"),
                berma_solo_altura: texto_campo(&valores, "berma_solo_altura"),
                berma_solo_largura: texto_campo(&valores, "berma_solo_largura"),
                berma_rocha_altura: texto_campo(&valores, "berma_rocha_altura"),
                berma_rocha_largura: texto_campo(&valores, "berma_rocha_largura"),
                rev_espessura: texto_campo(&valores, "rev_espessura"),
                rev_material: texto_campo(&valores, "rev_material"),
                rampa_maxima: texto_campo(&valores, "rampa_maxima"),
                raio_minimo: texto_campo(&valores, "raio_minimo"),
                intervalo: texto_campo(&valores, "intervalo"),
            })
        };
        guardar(&PENDENTE_GRAVAR, montar());
        CommandStep::Dispatch(COMANDO_EXECUTAR.to_owned())
    }
}

/// Janela para escolher um acesso existente ao rodar `TRS_ACESSOSECOES` ou `TRS_ACESSOVOLUMES`.
#[derive(Debug)]
struct JanelaEscolherAlvo {
    comando_publico: &'static str,
    titulo: &'static str,
    comando_executar: &'static str,
    acessos: Vec<(String, String)>,
    destino: &'static Guarda<PedidoAlvo>,
}

impl JanelaEscolherAlvo {
    fn def(&self) -> DialogDef {
        let opcoes: Vec<String> = self.acessos.iter().map(|(_, n)| n.clone()).collect();
        DialogDef::new(self.titulo).with_row(DialogRow::single(DialogControl::Choice {
            id: "acesso".into(),
            label: "Acesso".into(),
            options: opcoes,
            default_index: 0,
        }))
    }
}

impl InteractiveCommand for JanelaEscolherAlvo {
    fn prompt(&self) -> String {
        self.comando_publico.into()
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
        let idx = escolha_indice(&valores, "acesso").unwrap_or(0);
        let Some((registro, nome)) = self.acessos.get(idx).cloned() else {
            return CommandStep::Cancel;
        };
        guardar(self.destino, Ok(PedidoAlvo { registro, nome }));
        CommandStep::Dispatch(self.comando_executar.to_owned())
    }
}

fn abrir_janela_acesso(
    host: &mut dyn HostApi,
    registro: Option<String>,
    opcoes: OpcoesDesenho,
    proxima_ordem: usize,
) {
    let texto_atual = match &registro {
        Some(reg) => match texto_do_registro(host, reg) {
            Ok(t) => t,
            Err(motivo) => {
                host.push_error(&format!("{COMANDO}: {motivo}"));
                return;
            }
        },
        None => None,
    };
    host.start_interactive(Box::new(JanelaAcesso {
        registro,
        opcoes,
        texto_atual,
        nome_sugerido: format!("Acesso {proxima_ordem}"),
    }));
}

/// Despacha `TRS_ACESSO`.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    let objetos = listar_objetos_nativos(host.document());
    let opcoes = match opcoes_do_desenho(&objetos) {
        Ok(o) => o,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let acessos = listar_acessos(host);
    if acessos.is_empty() {
        abrir_janela_acesso(host, None, opcoes, 1);
    } else {
        host.start_interactive(Box::new(JanelaEscolherAcesso { acessos, opcoes }));
    }
}

/// Despacha `TRS_ACESSO_ABRIR`.
pub(crate) fn abrir(host: &mut dyn HostApi) {
    let pendente = match tirar(&PENDENTE_ABRIR) {
        Ok(p) => p,
        Err(()) => {
            host.push_error(&format!(
                "{COMANDO}: estado interno envenenado; repita o comando"
            ));
            return;
        }
    };
    let pedido = match pendente {
        None => {
            host.push_error(&format!(
                "{COMANDO}: comando interno — use {COMANDO} para cadastrar ou editar um acesso"
            ));
            return;
        }
        Some((inicio, _)) if vencido(inicio, Instant::now()) => {
            host.push_error(&format!(
                "{COMANDO}: a escolha venceu; rode {COMANDO} de novo"
            ));
            return;
        }
        Some((_, Err(motivo))) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
        Some((_, Ok(p))) => p,
    };
    let proxima = listar_acessos(host).len() + 1;
    abrir_janela_acesso(host, pedido.registro, pedido.opcoes, proxima);
}

/// Executa `TRS_ACESSO_EXECUTAR`: grava `ACESSO_NN` e desenha a planta do acesso.
pub(crate) fn executar(host: &mut dyn HostApi) {
    let pendente = match tirar(&PENDENTE_GRAVAR) {
        Ok(p) => p,
        Err(()) => {
            host.push_error(&format!(
                "{COMANDO}: estado interno envenenado; repita o comando"
            ));
            return;
        }
    };
    let escolha = match pendente {
        None => {
            host.push_error(&format!(
                "{COMANDO}: comando interno — use {COMANDO} para cadastrar ou editar um acesso"
            ));
            return;
        }
        Some((inicio, _)) if vencido(inicio, Instant::now()) => {
            host.push_error(&format!(
                "{COMANDO}: os valores da janela venceram; rode {COMANDO} de novo"
            ));
            return;
        }
        Some((_, Err(motivo))) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
        Some((_, Ok(e))) => e,
    };
    executar_com_escolha(host, escolha);
}

/// Núcleo de gravação + desenho da planta de um acesso (usado pelo comando e pelos testes).
pub(crate) fn executar_com_escolha(host: &mut dyn HostApi, escolha: EscolhaAcesso) {
    if let Err(motivo) = nome_duplicado(host, escolha.registro.as_deref(), &escolha.nome) {
        host.push_error(&format!("{COMANDO}: {motivo}"));
        return;
    }
    let texto = match montar_texto_acesso(&escolha) {
        Ok(t) => t,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let registro = match escolha.registro {
        Some(reg) => reg,
        None => match proximo_registro(host) {
            Ok(reg) => reg,
            Err(motivo) => {
                host.push_error(&format!("{COMANDO}: {motivo}"));
                return;
            }
        },
    };

    // Um grupo de desfazer por rodada: a gravação do registro e o desenho saem juntos no `canal`.
    canal::executar_em(
        host,
        COMANDO,
        ROTULO_DESFAZER,
        &registro,
        Some(&registro),
        &CONTEXTO_ACESSO,
        Some(texto.as_str()),
    );
}

/// Despacha `TRS_ACESSOSECOES`.
pub(crate) fn despachar_secoes(host: &mut dyn HostApi) {
    let acessos = listar_acessos(host);
    match acessos.as_slice() {
        [] => host.push_error(&format!(
            "{COMANDO_SECOES}: o desenho não tem acesso cadastrado (use {COMANDO})"
        )),
        [(registro, _)] => secoes::executar_em(
            host,
            COMANDO_SECOES,
            "TRSul: seções do acesso",
            registro,
            Some(registro.as_str()),
            &CONTEXTO_ACESSO,
        ),
        _ => host.start_interactive(Box::new(JanelaEscolherAlvo {
            comando_publico: COMANDO_SECOES,
            titulo: "TRSul: seções do acesso",
            comando_executar: COMANDO_SECOES_EXECUTAR,
            acessos,
            destino: &PENDENTE_SECOES,
        })),
    }
}

/// Executa `TRS_ACESSOSECOES_EXECUTAR`.
pub(crate) fn executar_secoes(host: &mut dyn HostApi) {
    let pendente = match tirar(&PENDENTE_SECOES) {
        Ok(p) => p,
        Err(()) => {
            host.push_error(&format!("{COMANDO_SECOES}: estado interno envenenado"));
            return;
        }
    };
    let alvo = match pendente {
        None => {
            host.push_error(&format!(
                "{COMANDO_SECOES}: comando interno — use {COMANDO_SECOES}"
            ));
            return;
        }
        Some((inicio, _)) if vencido(inicio, Instant::now()) => {
            host.push_error(&format!(
                "{COMANDO_SECOES}: a escolha venceu; rode {COMANDO_SECOES} de novo"
            ));
            return;
        }
        Some((_, Err(motivo))) => {
            host.push_error(&format!("{COMANDO_SECOES}: {motivo}"));
            return;
        }
        Some((_, Ok(a))) => a,
    };
    secoes::executar_em(
        host,
        COMANDO_SECOES,
        "TRSul: seções do acesso",
        &alvo.registro,
        Some(&alvo.registro),
        &CONTEXTO_ACESSO,
    );
}

/// Despacha `TRS_ACESSOVOLUMES`.
pub(crate) fn despachar_volumes(host: &mut dyn HostApi) {
    let acessos = listar_acessos(host);
    match acessos.as_slice() {
        [] => {
            marcar_falha(host, PAINEL_ACESSO_VOLUMES);
            host.push_error(&format!(
                "{COMANDO_VOLUMES}: o desenho não tem acesso cadastrado (use {COMANDO})"
            ));
        }
        [(registro, nome)] => {
            let sufixo = sufixo_csv_acesso(nome);
            let titulo = format!("TRSul: volumes ({nome})");
            volumes::executar_em(
                host,
                COMANDO_VOLUMES,
                registro,
                PAINEL_ACESSO_VOLUMES,
                &titulo,
                &sufixo,
                &[],
            );
        }
        _ => host.start_interactive(Box::new(JanelaEscolherAlvo {
            comando_publico: COMANDO_VOLUMES,
            titulo: "TRSul: volumes do acesso",
            comando_executar: COMANDO_VOLUMES_EXECUTAR,
            acessos,
            destino: &PENDENTE_VOLUMES,
        })),
    }
}

/// Executa `TRS_ACESSOVOLUMES_EXECUTAR`.
pub(crate) fn executar_volumes(host: &mut dyn HostApi) {
    let pendente = match tirar(&PENDENTE_VOLUMES) {
        Ok(p) => p,
        Err(()) => {
            marcar_falha(host, PAINEL_ACESSO_VOLUMES);
            host.push_error(&format!("{COMANDO_VOLUMES}: estado interno envenenado"));
            return;
        }
    };
    let alvo = match pendente {
        None => {
            marcar_falha(host, PAINEL_ACESSO_VOLUMES);
            host.push_error(&format!(
                "{COMANDO_VOLUMES}: comando interno — use {COMANDO_VOLUMES}"
            ));
            return;
        }
        Some((inicio, _)) if vencido(inicio, Instant::now()) => {
            marcar_falha(host, PAINEL_ACESSO_VOLUMES);
            host.push_error(&format!(
                "{COMANDO_VOLUMES}: a escolha venceu; rode {COMANDO_VOLUMES} de novo"
            ));
            return;
        }
        Some((_, Err(motivo))) => {
            marcar_falha(host, PAINEL_ACESSO_VOLUMES);
            host.push_error(&format!("{COMANDO_VOLUMES}: {motivo}"));
            return;
        }
        Some((_, Ok(a))) => a,
    };
    let sufixo = sufixo_csv_acesso(&alvo.nome);
    let titulo = format!("TRSul: volumes ({})", alvo.nome);
    volumes::executar_em(
        host,
        COMANDO_VOLUMES,
        &alvo.registro,
        PAINEL_ACESSO_VOLUMES,
        &titulo,
        &sufixo,
        &[],
    );
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use crate::teste_host::FakeHost;
    use ocs_plugin_api::host::document::classes::civil::create::{
        add_alignment, add_profile, add_tin_surface_from_triangles,
    };
    use ocs_plugin_api::host::document::types::{Vector2, Vector3};
    use ocs_plugin_api::host::{Handle, XDataValue};

    fn host_com_nativos_t1_t2(dir: &Path) -> FakeHost {
        let mut h = FakeHost {
            caminho: Some(dir.join("obra.dwg")),
            ..Default::default()
        };
        let vertices = [
            Vector3::new(0.0, -50.0, 0.0),
            Vector3::new(100.0, -50.0, 0.0),
            Vector3::new(100.0, 50.0, 0.0),
            Vector3::new(0.0, 50.0, 0.0),
        ];
        add_tin_surface_from_triangles(
            &mut h.doc,
            "Terreno",
            &vertices,
            &[[0, 1, 2], [0, 2, 3]],
            &[false, false],
            None,
        )
        .unwrap();
        let eixo_h = add_alignment(
            &mut h.doc,
            "Eixo",
            &[Vector2::new(0.0, 0.0), Vector2::new(100.0, 0.0)],
            None,
        )
        .unwrap();
        add_profile(
            &mut h.doc,
            eixo_h,
            "GreideA",
            &[Vector2::new(0.0, 2.0), Vector2::new(100.0, 2.0)],
            &[],
            None,
        )
        .unwrap();
        add_profile(
            &mut h.doc,
            eixo_h,
            "GreideB",
            &[Vector2::new(0.0, -2.0), Vector2::new(100.0, -2.0)],
            &[],
            None,
        )
        .unwrap();
        h
    }

    fn escolha_padrao(nome: &str, perfil: &str) -> EscolhaAcesso {
        EscolhaAcesso {
            registro: None,
            nome: nome.to_owned(),
            terreno: "Terreno".to_owned(),
            rocha: None,
            eixo: "Eixo".to_owned(),
            perfil: perfil.to_owned(),
            largura_plataforma: "6".to_owned(),
            talude_solo: "1".to_owned(),
            talude_rocha: String::new(),
            talude_aterro: "1,5".to_owned(),
            berma_solo_altura: String::new(),
            berma_solo_largura: String::new(),
            berma_rocha_altura: String::new(),
            berma_rocha_largura: String::new(),
            rev_espessura: String::new(),
            rev_material: String::new(),
            rampa_maxima: "12".to_owned(),
            raio_minimo: "25".to_owned(),
            intervalo: "20".to_owned(),
        }
    }

    fn handles_do_registro(host: &FakeHost, registro: &str) -> Vec<Handle> {
        let mut saida: Vec<Handle> = host
            .doc
            .entities()
            .map(|e| e.common().handle)
            .filter(|h| {
                host.read_record(*h, crate::canal_escrita::APP_XDATA)
                    .is_some_and(|r| {
                        r.values.last() == Some(&XDataValue::String(registro.to_owned()))
                    })
            })
            .collect();
        saida.sort();
        saida
    }

    /// Handles das seções (camada `TRS-ACESSO-SECOES`) de um registro: separa as seções da planta.
    fn handles_de_secoes(host: &FakeHost, registro: &str) -> Vec<Handle> {
        let mut saida: Vec<Handle> = host
            .doc
            .entities()
            .filter(|e| e.common().layer == "TRS-ACESSO-SECOES")
            .map(|e| e.common().handle)
            .filter(|h| {
                host.read_record(*h, crate::canal_escrita::APP_XDATA)
                    .is_some_and(|r| {
                        r.values.last() == Some(&XDataValue::String(registro.to_owned()))
                    })
            })
            .collect();
        saida.sort();
        saida
    }

    /// Handles de toda entidade cuja classe (primeiro valor do XDATA `TRSUL_CIVIL`) começa com
    /// `prefixo`: `ACESSO_` ou `CANAL_`.
    fn handles_com_prefixo(host: &FakeHost, prefixo: &str) -> Vec<Handle> {
        let mut saida: Vec<Handle> = host
            .doc
            .entities()
            .map(|e| e.common().handle)
            .filter(|h| {
                host.read_record(*h, crate::canal_escrita::APP_XDATA)
                    .and_then(|r| r.values.first())
                    .is_some_and(|v| matches!(v, XDataValue::String(s) if s.starts_with(prefixo)))
            })
            .collect();
        saida.sort();
        saida
    }

    /// Trava: `PENDENTE_SECOES` é um static, e os testes rodam em paralelo.
    static TRAVA_PENDENTES: Mutex<()> = Mutex::new(());

    /// Roda `TRS_ACESSOSECOES` para o registro escolhido (sem janela: pelo pedido pendente).
    fn desenha_secoes(h: &mut FakeHost, registro: &str, nome: &str) {
        let _trava = TRAVA_PENDENTES
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guardar(
            &PENDENTE_SECOES,
            Ok(PedidoAlvo {
                registro: registro.to_owned(),
                nome: nome.to_owned(),
            }),
        );
        executar_secoes(h);
        assert!(h.erros.is_empty(), "secoes de {nome}: {:?}", h.erros);
    }

    /// Confere que a rodada tem exatamente um par `begin:`/`end` e que `registro` foi gravado
    /// dentro dele (criado ou atualizado).
    fn confere_um_grupo_com_gravacao(eventos: &[String], registro: &str) {
        let inicios: Vec<usize> = eventos
            .iter()
            .enumerate()
            .filter(|(_, e)| e.starts_with("begin:"))
            .map(|(i, _)| i)
            .collect();
        let fins: Vec<usize> = eventos
            .iter()
            .enumerate()
            .filter(|(_, e)| e.as_str() == "end")
            .map(|(i, _)| i)
            .collect();
        assert_eq!(inicios.len(), 1, "grupos de desfazer: {eventos:?}");
        assert_eq!(fins.len(), 1, "fechamentos: {eventos:?}");
        let (ini, fim) = (inicios[0], fins[0]);
        assert!(ini < fim, "{eventos:?}");
        let criado = format!("create_xrecord:{registro}");
        let atualizado = format!("update_xrecord:{registro}");
        assert!(
            eventos[ini..fim]
                .iter()
                .any(|e| *e == criado || *e == atualizado),
            "{registro} não foi gravado dentro do grupo: {eventos:?}"
        );
    }

    #[test]
    fn t8_dois_acessos_no_mesmo_desenho_preserva_b_e_gera_dois_csvs() {
        let dir = std::env::temp_dir().join(format!("trsul-t8-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut h = host_com_nativos_t1_t2(&dir);

        // 1. Cadastra Acesso A (T1) e Acesso B (T2).
        executar_com_escolha(&mut h, escolha_padrao("Acesso A", "GreideA"));
        assert!(h.erros.is_empty(), "A: {:?}", h.erros);
        executar_com_escolha(&mut h, escolha_padrao("Acesso B", "GreideB"));
        assert!(h.erros.is_empty(), "B: {:?}", h.erros);

        let acessos = listar_acessos(&h);
        assert_eq!(
            acessos,
            vec![
                ("ACESSO_01".to_owned(), "Acesso A".to_owned()),
                ("ACESSO_02".to_owned(), "Acesso B".to_owned()),
            ]
        );

        let handles_a_antes = handles_do_registro(&h, "ACESSO_01");
        let handles_b_antes = handles_do_registro(&h, "ACESSO_02");
        assert!(!handles_a_antes.is_empty());
        assert!(!handles_b_antes.is_empty());

        // 2. Redesenha A (ACESSO_01): handles de B devem ser idênticos e contagem preservada.
        let mut re_a = escolha_padrao("Acesso A", "GreideA");
        re_a.registro = Some("ACESSO_01".to_owned());
        executar_com_escolha(&mut h, re_a);
        assert!(h.erros.is_empty(), "re_A: {:?}", h.erros);

        let handles_b_depois = handles_do_registro(&h, "ACESSO_02");
        assert_eq!(handles_b_depois.len(), handles_b_antes.len());
        assert_eq!(handles_b_depois, handles_b_antes);
        let handles_a_depois = handles_do_registro(&h, "ACESSO_01");
        assert_eq!(handles_a_depois.len(), handles_a_antes.len());
        assert_ne!(handles_a_depois, handles_a_antes);

        // 3. Seções dos dois acessos coexistem.
        desenha_secoes(&mut h, "ACESSO_01", "Acesso A");
        let handles_b_apos_sec_a = handles_do_registro(&h, "ACESSO_02");
        assert_eq!(handles_b_apos_sec_a, handles_b_antes);

        // 3b (I1): seções de B, depois um redesenho das seções de A: as de B não mudam.
        desenha_secoes(&mut h, "ACESSO_02", "Acesso B");
        let secoes_b_antes = handles_de_secoes(&h, "ACESSO_02");
        assert!(
            !secoes_b_antes.is_empty(),
            "B sem seções na camada de seções"
        );
        desenha_secoes(&mut h, "ACESSO_01", "Acesso A");
        assert_eq!(handles_de_secoes(&h, "ACESSO_02"), secoes_b_antes);
        assert!(!handles_de_secoes(&h, "ACESSO_01").is_empty());

        // 4. Volumes de A (T1: 1800,000 aterro) e B (T2: 1600,000 corte solo).
        for (reg, nome) in [("ACESSO_01", "Acesso A"), ("ACESSO_02", "Acesso B")] {
            guardar(
                &PENDENTE_VOLUMES,
                Ok(PedidoAlvo {
                    registro: reg.to_owned(),
                    nome: nome.to_owned(),
                }),
            );
            executar_volumes(&mut h);
            assert!(h.erros.is_empty(), "volumes {nome}: {:?}", h.erros);
        }

        let csv_a = std::fs::read_to_string(dir.join("obra-acesso-acesso_a-volumes.csv")).unwrap();
        let csv_b = std::fs::read_to_string(dir.join("obra-acesso-acesso_b-volumes.csv")).unwrap();
        assert!(
            csv_a.contains(";1800,000"),
            "csv_a:
{csv_a}"
        );
        assert!(
            csv_b.contains(";1600,000;"),
            "csv_b:
{csv_b}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nome_duplicado_e_recusado_e_sem_acesso_da_erro() {
        let dir = std::env::temp_dir().join(format!("trsul-dup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut h = host_com_nativos_t1_t2(&dir);

        despachar_secoes(&mut h);
        assert!(
            h.erros[0].contains("não tem acesso cadastrado"),
            "{:?}",
            h.erros
        );
        h.erros.clear();

        executar_com_escolha(&mut h, escolha_padrao("Acesso A", "GreideA"));
        assert!(h.erros.is_empty());

        executar_com_escolha(&mut h, escolha_padrao("acesso a", "GreideB"));
        assert!(
            h.erros[0].contains("já existe um acesso chamado"),
            "{:?}",
            h.erros
        );
        assert_eq!(listar_acessos(&h).len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nome_com_mesmo_slug_e_recusado() {
        let dir = std::env::temp_dir().join(format!("trsul-slug-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut h = host_com_nativos_t1_t2(&dir);

        executar_com_escolha(&mut h, escolha_padrao("A/B", "GreideA"));
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        executar_com_escolha(&mut h, escolha_padrao("A-B", "GreideB"));
        assert!(
            h.erros
                .iter()
                .any(|e| e.contains("grava o mesmo arquivo") && e.contains("«A/B»")),
            "{:?}",
            h.erros
        );
        assert_eq!(listar_acessos(&h).len(), 1);
        assert_eq!(sufixo_csv_acesso("Acesso A"), "acesso-acesso_a-volumes");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn um_grupo_de_desfazer_por_rodada_de_acesso() {
        let dir = std::env::temp_dir().join(format!("trsul-undo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut h = host_com_nativos_t1_t2(&dir);

        // Acesso novo: um par begin/end, com o ACESSO_01 gravado dentro.
        h.eventos.clear();
        executar_com_escolha(&mut h, escolha_padrao("Acesso A", "GreideA"));
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        confere_um_grupo_com_gravacao(&h.eventos, "ACESSO_01");

        // Edição: mesma coisa, com a gravação como update.
        h.eventos.clear();
        let mut edicao = escolha_padrao("Acesso A", "GreideA");
        edicao.registro = Some("ACESSO_01".to_owned());
        edicao.largura_plataforma = "5".to_owned();
        executar_com_escolha(&mut h, edicao);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        confere_um_grupo_com_gravacao(&h.eventos, "ACESSO_01");

        // Cálculo que falha (perfil inexistente no desenho): um par, e o registro gravado mesmo assim.
        h.eventos.clear();
        h.sujo = false;
        executar_com_escolha(&mut h, escolha_padrao("Acesso C", "PerfilInexistente"));
        assert_eq!(h.erros.len(), 1, "{:?}", h.erros);
        assert!(h.sujo, "o registro foi gravado: o desenho mudou");
        confere_um_grupo_com_gravacao(&h.eventos, "ACESSO_02");
        assert_eq!(listar_acessos(&h).len(), 2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn falha_ao_gravar_o_registro_nao_desenha_e_fecha_o_grupo() {
        let dir = std::env::temp_dir().join(format!("trsul-grava-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut h = host_com_nativos_t1_t2(&dir);
        h.falha_create = true;
        let entidades_antes = h.doc.entities().count();

        h.eventos.clear();
        executar_com_escolha(&mut h, escolha_padrao("Acesso A", "GreideA"));
        assert!(
            h.erros.iter().any(|e| e.contains("falha simulada")),
            "{:?}",
            h.erros
        );
        assert_eq!(
            h.doc.entities().count(),
            entidades_antes,
            "desenhou sem gravar o registro"
        );
        assert!(!h.sujo, "nada foi gravado");
        assert_eq!(
            h.eventos.iter().filter(|e| e.starts_with("begin:")).count(),
            1
        );
        assert_eq!(h.eventos.last().map(String::as_str), Some("end"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recusa_do_desenho_depois_da_gravacao_deixa_o_desenho_sujo() {
        let dir = std::env::temp_dir().join(format!("trsul-recusa-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut h = host_com_nativos_t1_t2(&dir);
        h.recusa_entidades = true;

        executar_com_escolha(&mut h, escolha_padrao("Acesso A", "GreideA"));
        assert!(
            h.erros.iter().any(|e| e.contains("o desenho não aceitou")),
            "{:?}",
            h.erros
        );
        assert_eq!(
            listar_acessos(&h).len(),
            1,
            "o registro foi gravado antes do desenho"
        );
        assert!(h.sujo, "o registro mudou: o desenho ficou sujo");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn canal_e_acesso_no_mesmo_desenho_nao_se_apagam() {
        let dir = std::env::temp_dir().join(format!("trsul-iso-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut h = host_com_nativos_t1_t2(&dir);

        // Projeto de canal lendo os mesmos objetos nativos do desenho (fonte = desenho, sem tipo).
        let canal_texto = "fonte = desenho\nsuperficie.terreno = Terreno\neixo = Eixo\n\
                           perfil = GreideB\nestacas.intervalo = 20\nsecao.largura_fundo = 4\n\
                           secao.talude_solo = 1\nsecao.talude_aterro = 2\n";
        crate::projeto::gravar_texto(&mut h, canal_texto).unwrap();
        canal::executar(&mut h);
        assert!(h.erros.is_empty(), "canal: {:?}", h.erros);
        crate::secoes::executar(&mut h);
        assert!(h.erros.is_empty(), "seções do canal: {:?}", h.erros);

        executar_com_escolha(&mut h, escolha_padrao("Acesso A", "GreideA"));
        assert!(h.erros.is_empty(), "acesso: {:?}", h.erros);
        desenha_secoes(&mut h, "ACESSO_01", "Acesso A");

        let acesso_antes = handles_com_prefixo(&h, "ACESSO_");
        let canal_antes = handles_com_prefixo(&h, "CANAL_");
        assert!(!acesso_antes.is_empty(), "acesso sem entidades");
        assert!(!canal_antes.is_empty(), "canal sem entidades");

        // (a) Redesenha o canal e as seções dele: as entidades do acesso ficam.
        canal::executar(&mut h);
        assert!(h.erros.is_empty(), "canal de novo: {:?}", h.erros);
        crate::secoes::executar(&mut h);
        assert!(h.erros.is_empty(), "seções do canal de novo: {:?}", h.erros);
        assert_eq!(handles_com_prefixo(&h, "ACESSO_"), acesso_antes);

        // (b) Redesenha o acesso e as seções dele: as entidades do canal ficam.
        let canal_agora = handles_com_prefixo(&h, "CANAL_");
        let mut re_a = escolha_padrao("Acesso A", "GreideA");
        re_a.registro = Some("ACESSO_01".to_owned());
        executar_com_escolha(&mut h, re_a);
        assert!(h.erros.is_empty(), "acesso de novo: {:?}", h.erros);
        desenha_secoes(&mut h, "ACESSO_01", "Acesso A");
        assert_eq!(handles_com_prefixo(&h, "CANAL_"), canal_agora);
        assert_ne!(canal_agora, canal_antes, "o canal não foi redesenhado");

        let _ = std::fs::remove_dir_all(&dir);
    }
}

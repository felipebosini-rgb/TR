//! Comando `TRS_IMPORTARLANDXML` (passo 4B): escolhe o LandXML, depois as superfícies (terreno e
//! rocha) e o par eixo/perfil, grava o projeto no desenho e desenha o eixo e o perfil.
//!
//! Duas janelas, cada uma com o trabalho num comando interno (`Dispatch`, teto de 10 s do diálogo):
//! `TRS_IMPORTARLANDXML` (arquivo) → `TRS_IMPORTARLANDXML_LER` (lê o sumário, abre a escolha) →
//! `TRS_IMPORTARLANDXML_EXECUTAR` (grava e desenha). Só este módulo sabe das janelas; a parte pura
//! (`opcoes`, `indices_padrao`) não usa `HostApi`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

use civil_alinhamento::{EixoPlanta, PerfilProjeto};
use civil_base::Origem;
use civil_cli::projeto::{Projeto, conferir_rascunho};
use civil_landxml::Sumario;
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue};
use ocs_plugin_api::host::document::entities::{ExtendedEntityData, Line, LwPolyline, Text};
use ocs_plugin_api::host::document::types::{Vector2, Vector3};
use ocs_plugin_api::host::{
    CommandRequest, CommandStep, EntityType, ExtendedDataRecord, Handle, HostApi,
    InteractiveCommand, LayerConfig, XDataValue,
};

use crate::concreto_solido::cancelar_comando;
use crate::desenho_eixo::{
    VerticeEixo, no_quadro, pontos_do_perfil, quadro_do_perfil, vertices_do_eixo,
};
use crate::landxml_dwg::{self, RegistroLandXml};
use crate::projeto::{
    caminho_completo, caminho_do_campo, gravar_texto, tem_aecc, tem_projeto, texto_do_desenho,
    vencido,
};
use crate::projeto_dwg::{self, DICIONARIO};
use crate::projeto_texto::{CABECALHO, definir, valor};
use crate::pulso::com_pulso;

/// Comando do usuário.
pub(crate) const COMANDO: &str = "TRS_IMPORTARLANDXML";
/// Comando interno: lê o sumário e abre a janela de escolha.
pub(crate) const COMANDO_LER: &str = "TRS_IMPORTARLANDXML_LER";
/// Comando interno: grava o projeto e desenha eixo e perfil.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_IMPORTARLANDXML_EXECUTAR";

/// Pedido guardado com o instante em que foi feito (como no 4A). Um `static` por estágio.
/// Pedido guardado: instante e o resultado da janela (ou o motivo de não ter resultado).
pub(crate) type Pedido<T> = (Instant, Result<T, String>);

/// Slot de um pedido, com um `Mutex` para o `static`.
pub(crate) type Guarda<T> = Mutex<Option<Pedido<T>>>;

/// Arquivo escolhido na primeira janela.
static PENDENTE_ARQUIVO: Guarda<PathBuf> = Mutex::new(None);
/// Escolha da segunda janela.
static PENDENTE_ESCOLHA: Guarda<Escolha> = Mutex::new(None);

/// O que a segunda janela devolveu, já validado.
#[derive(Debug, Clone)]
pub(crate) struct Escolha {
    /// Caminho absoluto do LandXML.
    pub caminho: PathBuf,
    /// Nome da superfície do terreno.
    pub terreno: String,
    /// Nome da superfície da rocha, se escolhida.
    pub rocha: Option<String>,
    /// Nome do alinhamento.
    pub eixo: String,
    /// Nome do perfil de projeto.
    pub perfil: String,
    /// Nomes de todas as superfícies do arquivo (para saber o que o `LANDXMLIMPORT` traria).
    pub superficies_do_arquivo: Vec<String>,
}

/// Listas da segunda janela: o que o arquivo oferece e o que foi excluído.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Opcoes {
    /// Superfícies que servem no projeto, na ordem do arquivo.
    pub superficies: Vec<String>,
    /// Pares (alinhamento, perfil de projeto), na ordem do arquivo.
    pub pares: Vec<(String, String)>,
    /// O que foi excluído por nome vazio ou com espaço nas pontas.
    pub ignorados: Vec<String>,
}

/// `true` se o nome serve no `projeto.txt`: não é vazio e não muda com `trim`.
fn nome_serve(nome: &str) -> bool {
    !nome.is_empty() && nome.trim() == nome
}

/// Como um nome excluído aparece na janela.
fn rotulo_de_nome(nome: &str) -> String {
    if nome.is_empty() {
        "(vazio)".to_owned()
    } else {
        format!("«{nome}»")
    }
}

/// Rótulo do par na lista da janela.
pub(crate) fn rotulo_do_par(alinhamento: &str, perfil: &str) -> String {
    format!("{alinhamento} / {perfil}")
}

/// Monta as listas da segunda janela a partir do sumário do arquivo.
///
/// # Erros
/// Sem superfície que sirva, ou sem par alinhamento/perfil de projeto que o TRSul leia (a mensagem
/// cita os alinhamentos descartados por elemento não suportado).
pub(crate) fn opcoes(s: &Sumario) -> Result<Opcoes, String> {
    let mut ignorados = Vec::new();
    let superficies: Vec<String> = s
        .superficies
        .iter()
        .filter_map(|sup| {
            if nome_serve(&sup.nome) {
                Some(sup.nome.clone())
            } else {
                ignorados.push(rotulo_de_nome(&sup.nome));
                None
            }
        })
        .collect();
    if superficies.is_empty() {
        return Err("o arquivo não tem superfície".to_owned());
    }
    let mut pares = Vec::new();
    let mut descartados: Vec<String> = Vec::new();
    for al in &s.alinhamentos {
        if !al.elementos_nao_suportados.is_empty() {
            descartados.push(format!(
                "{}: {}",
                al.nome,
                al.elementos_nao_suportados.join(", ")
            ));
            continue;
        }
        if !nome_serve(&al.nome) {
            ignorados.push(format!("alinhamento {}", rotulo_de_nome(&al.nome)));
            continue;
        }
        for perfil in &al.perfis_projeto {
            if nome_serve(perfil) {
                pares.push((al.nome.clone(), perfil.clone()));
            } else {
                ignorados.push(format!(
                    "perfil {} do alinhamento «{}»",
                    rotulo_de_nome(perfil),
                    al.nome
                ));
            }
        }
    }
    if pares.is_empty() {
        let mut erro =
            "o arquivo não tem alinhamento com perfil de projeto que o TRSul leia".to_owned();
        if !descartados.is_empty() {
            erro.push_str(&format!(" (não suportado: {})", descartados.join("; ")));
        }
        return Err(erro);
    }
    Ok(Opcoes {
        superficies,
        pares,
        ignorados,
    })
}

/// Índices padrão das três escolhas: (terreno, rocha, par). A lista da rocha tem "(sem rocha)" no
/// índice 0, por isso a rocha do projeto vem com +1. Sem projeto, ou sem o valor na lista, vale 0.
pub(crate) fn indices_padrao(o: &Opcoes, texto_projeto: Option<&str>) -> (usize, usize, usize) {
    let (terreno, rocha, eixo, perfil) = match texto_projeto {
        None => (None, None, None, None),
        Some(t) => (
            valor(t, "superficie.terreno"),
            valor(t, "superficie.rocha"),
            valor(t, "eixo"),
            valor(t, "perfil"),
        ),
    };
    let posicao = |x: &str| o.superficies.iter().position(|s| s == x);
    let terreno_i = terreno.as_deref().and_then(posicao).unwrap_or(0);
    let rocha_i = rocha.as_deref().and_then(posicao).map_or(0, |i| i + 1);
    let par_i = match (eixo, perfil) {
        (Some(a), Some(p)) => o
            .pares
            .iter()
            .position(|(x, y)| *x == a && *y == p)
            .unwrap_or(0),
        _ => 0,
    };
    (terreno_i, rocha_i, par_i)
}

/// Guarda `valor` no slot com o instante atual; com o lock envenenado, não guarda (a execução avisa).
pub(crate) fn guardar<T>(slot: &Guarda<T>, valor: Result<T, String>) {
    if let Ok(mut guarda) = slot.lock() {
        *guarda = Some((Instant::now(), valor));
    }
}

/// Tira o pedido do slot. `Err(())` se o lock está envenenado.
pub(crate) fn tirar<T>(slot: &Guarda<T>) -> Result<Option<Pedido<T>>, ()> {
    slot.lock().map(|mut g| g.take()).map_err(|_| ())
}

/// Emite aviso informativo quando o desenho contém objetos do Civil 3D (`AECC*`) sem projeto
/// TRSul, permitindo o uso direto sem bloquear o comando (os objetos AECC não são modificados).
pub(crate) fn avisar_aecc(host: &mut dyn HostApi, comando: &str) {
    if !tem_projeto(host) && tem_aecc(host) {
        host.push_info(&format!(
            "aviso: {comando}: desenho com objetos do Civil 3D (AECC); dados TRSul serão \
             gravados em TRSUL_CIVIL e camadas TRS-* sem alterar os objetos AECC."
        ));
    }
}

/// Lê o texto do LandXML (UTF-8), com a mensagem em português.
fn ler_texto(caminho: &Path) -> Result<String, String> {
    let bytes = std::fs::read(caminho)
        .map_err(|e| format!("não foi possível ler «{}»: {e}", caminho.display()))?;
    String::from_utf8(bytes)
        .map_err(|_| format!("o arquivo «{}» não é texto UTF-8", caminho.display()))
}

/// Primeira janela: escolhe o arquivo LandXML.
#[derive(Debug)]
pub(crate) struct JanelaArquivo {
    /// Valor de `landxml` do projeto do desenho, ou vazio.
    pub padrao: String,
}

impl InteractiveCommand for JanelaArquivo {
    fn prompt(&self) -> String {
        COMANDO.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(
            DialogDef::new("TRSul: importar LandXML")
                .with_row(DialogRow::single(DialogControl::InfoText {
                    text: "Escolha o LandXML exportado do Civil 3D. Na próxima janela você \
                           escolhe as superfícies e o eixo."
                        .into(),
                    align_h: None,
                }))
                .with_row(DialogRow::single(DialogControl::FilePicker {
                    id: "arquivo".into(),
                    label: "Arquivo LandXML".into(),
                    default_path: self.padrao.clone(),
                    filter_name: "LandXML".into(),
                    extensions: vec!["xml".into()],
                    save: false,
                })),
        )
    }

    fn on_dialog_response(&mut self, resposta: DialogResponse) -> CommandStep {
        match resposta {
            DialogResponse::Submitted(mapa) => {
                guardar(&PENDENTE_ARQUIVO, arquivo_da_resposta(&mapa));
                CommandStep::Dispatch(COMANDO_LER.into())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

/// Caminho do campo `arquivo`, completo. Vazio é erro. Caminho que o `LANDXMLIMPORT` não aceita é
/// recusado aqui, antes de qualquer gravação.
pub(crate) fn arquivo_da_resposta(mapa: &HashMap<String, DialogValue>) -> Result<PathBuf, String> {
    let caminho = caminho_do_campo(mapa, "arquivo")
        .ok_or_else(|| "escolha o arquivo LandXML".to_owned())
        .and_then(caminho_completo)?;
    linha_do_import(&caminho)?;
    Ok(caminho)
}

/// Segunda janela: superfície do terreno, da rocha e o par eixo/perfil.
#[derive(Debug)]
pub(crate) struct JanelaEscolha {
    caminho: PathBuf,
    opcoes: Opcoes,
    padroes: (usize, usize, usize),
    superficies_do_arquivo: Vec<String>,
}

impl InteractiveCommand for JanelaEscolha {
    fn prompt(&self) -> String {
        COMANDO.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        let nome = self
            .caminho
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut def = DialogDef::new("TRSul: superfícies e eixo do LandXML").with_row(
            DialogRow::single(DialogControl::InfoText {
                text: format!("Arquivo: {nome}"),
                align_h: None,
            }),
        );
        if !self.opcoes.ignorados.is_empty() {
            def = def.with_row(DialogRow::single(DialogControl::InfoText {
                text: format!(
                    "ignorados por nome vazio ou com espaço nas pontas: {}",
                    self.opcoes.ignorados.join(", ")
                ),
                align_h: None,
            }));
        }
        let mut rocha = vec!["(sem rocha)".to_owned()];
        rocha.extend(self.opcoes.superficies.iter().cloned());
        let pares: Vec<String> = self
            .opcoes
            .pares
            .iter()
            .map(|(a, p)| rotulo_do_par(a, p))
            .collect();
        let (t, r, e) = self.padroes;
        Some(
            def.with_row(DialogRow::single(DialogControl::Choice {
                id: "terreno".into(),
                label: "Superfície do terreno".into(),
                options: self.opcoes.superficies.clone(),
                default_index: t,
            }))
            .with_row(DialogRow::single(DialogControl::Choice {
                id: "rocha".into(),
                label: "Superfície do topo da rocha".into(),
                options: rocha,
                default_index: r,
            }))
            .with_row(DialogRow::single(DialogControl::Choice {
                id: "eixo_perfil".into(),
                label: "Eixo e perfil de projeto".into(),
                options: pares,
                default_index: e,
            })),
        )
    }

    fn on_dialog_response(&mut self, resposta: DialogResponse) -> CommandStep {
        match resposta {
            DialogResponse::Submitted(mapa) => {
                let escolha = escolha_da_resposta(
                    &mapa,
                    &self.caminho,
                    &self.opcoes,
                    &self.superficies_do_arquivo,
                );
                guardar(&PENDENTE_ESCOLHA, escolha);
                CommandStep::Dispatch(COMANDO_EXECUTAR.into())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

/// Converte a resposta da segunda janela numa escolha validada. Não toca em arquivo.
fn escolha_da_resposta(
    mapa: &HashMap<String, DialogValue>,
    caminho: &Path,
    opcoes: &Opcoes,
    superficies_do_arquivo: &[String],
) -> Result<Escolha, String> {
    let indice = |id: &str| match mapa.get(id) {
        Some(DialogValue::Choice { index, .. }) => Ok(*index),
        _ => Err("escolha inválida".to_owned()),
    };
    let t = indice("terreno")?;
    let r = indice("rocha")?;
    let e = indice("eixo_perfil")?;
    let terreno = opcoes
        .superficies
        .get(t)
        .cloned()
        .ok_or_else(|| "escolha inválida".to_owned())?;
    let rocha = match r.checked_sub(1) {
        None => None,
        Some(i) => Some(
            opcoes
                .superficies
                .get(i)
                .cloned()
                .ok_or_else(|| "escolha inválida".to_owned())?,
        ),
    };
    if rocha.as_deref() == Some(terreno.as_str()) {
        return Err("a rocha não pode ser a mesma superfície do terreno".to_owned());
    }
    let (eixo, perfil) = opcoes
        .pares
        .get(e)
        .cloned()
        .ok_or_else(|| "escolha inválida".to_owned())?;
    Ok(Escolha {
        caminho: caminho.to_path_buf(),
        terreno,
        rocha,
        eixo,
        perfil,
        superficies_do_arquivo: superficies_do_arquivo.to_vec(),
    })
}

/// Comando `TRS_IMPORTARLANDXML`: recusa AECC e abre a primeira janela.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    avisar_aecc(host, COMANDO);
    let padrao = match texto_do_desenho(host) {
        Ok(Some(texto)) => valor(&texto, "landxml").unwrap_or_default(),
        Ok(None) => String::new(),
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    host.start_interactive(Box::new(JanelaArquivo { padrao }));
}

/// Lê o sumário do LandXML em fio separado, com pulso. Sem resposta ou com erro, a mensagem já vem
/// com o prefixo `comando:`. Usada também pelo `TRS_CANALCOMPLETO`.
pub(crate) fn ler_sumario(
    host: &mut dyn HostApi,
    caminho: &Path,
    comando: &str,
) -> Result<Sumario, String> {
    let do_fio = caminho.to_path_buf();
    let lido = com_pulso(host, "lendo o LandXML", move || {
        let texto = ler_texto(&do_fio)?;
        civil_landxml::sumario(&texto).map_err(|e| e.to_string())
    });
    match lido {
        None => Err(format!(
            "{comando}: a leitura do LandXML falhou sem resposta"
        )),
        Some(Err(motivo)) => Err(format!("{comando}: {motivo}")),
        Some(Ok(sumario)) => Ok(sumario),
    }
}

/// Comando interno `TRS_IMPORTARLANDXML_LER`: lê o sumário em fio separado com pulso e abre a
/// segunda janela.
pub(crate) fn ler(host: &mut dyn HostApi) {
    let pendente = match tirar(&PENDENTE_ARQUIVO) {
        Ok(p) => p,
        Err(()) => {
            host.push_error(&format!(
                "{COMANDO}: estado interno envenenado; repita o comando"
            ));
            return;
        }
    };
    let caminho = match pendente {
        None => {
            host.push_error(&format!("{COMANDO_LER} é interno; use {COMANDO}"));
            return;
        }
        Some((inicio, _)) if vencido(inicio, Instant::now()) => {
            host.push_error(&format!(
                "o pedido de {COMANDO} venceu; rode {COMANDO} de novo"
            ));
            return;
        }
        Some((_, Err(motivo))) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
        Some((_, Ok(caminho))) => caminho,
    };
    avisar_aecc(host, COMANDO);
    let sumario = match ler_sumario(host, &caminho, COMANDO) {
        Ok(sumario) => sumario,
        Err(motivo) => {
            host.push_error(&motivo);
            return;
        }
    };
    let lista = match opcoes(&sumario) {
        Ok(lista) => lista,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let texto_projeto = match texto_do_desenho(host) {
        Ok(texto) => texto,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let padroes = indices_padrao(&lista, texto_projeto.as_deref());
    let superficies_do_arquivo = sumario.superficies.iter().map(|s| s.nome.clone()).collect();
    host.start_interactive(Box::new(JanelaEscolha {
        caminho,
        opcoes: lista,
        padroes,
        superficies_do_arquivo,
    }));
}

/// Camada do eixo desenhado (D6).
const CAMADA_EIXO: &str = "TRS-DESVIO-EIXO";
/// Camada do perfil desenhado (D6).
pub(crate) const CAMADA_PERFIL: &str = "TRS-DESVIO-PERFIL";
/// Grupo de desfazer da importação (C2, passo e).
const ROTULO_DESFAZER: &str = "TRSul: importar LandXML";
/// Aplicação do XDATA que carimba o que este comando desenhou (D6).
const APP_XDATA: &str = "TRSUL_CIVIL";
/// Classes das superfícies de TIN e de grade, como a base as lê (D4).
const CLASSES_SUPERFICIE: [&str; 4] = [
    "AECC_TIN_SURFACE",
    "AECC_GRID_SURFACE",
    "AECC_TIN_VOLUME_SURFACE",
    "AECC_GRID_VOLUME_SURFACE",
];
/// Altura do texto de identificação do perfil, em metros de desenho.
const ALTURA_TEXTO_PERFIL: f64 = 2.5;
/// Distância, em metros de desenho, do texto abaixo do quadro do perfil.
const RECUO_TEXTO_PERFIL: f64 = 5.0;

/// Eixo e perfil lidos do arquivo, já clonados para fora do fio.
pub(crate) type EixoEPerfil = (Origem, EixoPlanta, PerfilProjeto);

/// Lê o arquivo (tolerante) e acha o par `eixo`/`perfil`. Roda fora do fio do comando.
fn ler_eixo_e_perfil(caminho: &Path, eixo: &str, perfil: &str) -> Result<EixoEPerfil, String> {
    let texto = ler_texto(caminho)?;
    let arquivo = civil_landxml::ler_tolerante(&texto, None).map_err(|e| e.to_string())?;
    let ignorado = arquivo.ignorados.iter().find(|i| {
        i.alinhamento == eixo
            && match i.perfil.as_deref() {
                None => true,
                Some(p) => p == perfil,
            }
    });
    if let Some(item) = ignorado {
        return Err(format!(
            "o par «{eixo} / {perfil}» foi ignorado na leitura: {}",
            item.erro
        ));
    }
    let nao_achou = || format!("o eixo «{eixo}» com o perfil «{perfil}» não está no arquivo");
    let alinhamento = arquivo
        .alinhamentos
        .iter()
        .find(|a| a.nome == eixo)
        .ok_or_else(nao_achou)?;
    let lido = alinhamento
        .perfis
        .iter()
        .find(|p| p.nome == perfil)
        .ok_or_else(nao_achou)?;
    Ok((
        arquivo.origem,
        alinhamento.eixo.clone(),
        lido.perfil.clone(),
    ))
}

/// Lê eixo e perfil do arquivo em fio separado, com pulso. Sem resposta ou com erro, a mensagem vem
/// com o prefixo `comando:`. Usada também pelo `TRS_CANALCOMPLETO`.
pub(crate) fn ler_eixo_e_perfil_com_pulso(
    host: &mut dyn HostApi,
    caminho: &Path,
    eixo: &str,
    perfil: &str,
    comando: &str,
) -> Result<EixoEPerfil, String> {
    let caminho_fio = caminho.to_path_buf();
    let eixo_fio = eixo.to_owned();
    let perfil_fio = perfil.to_owned();
    let lido = com_pulso(host, "lendo eixo e perfil", move || {
        ler_eixo_e_perfil(&caminho_fio, &eixo_fio, &perfil_fio)
    });
    match lido {
        None => Err(format!("{comando}: a leitura do eixo falhou sem resposta")),
        Some(Err(motivo)) => Err(format!("{comando}: {motivo}")),
        Some(Ok(lido)) => Ok(lido),
    }
}

/// Nomes de superfícies já no desenho, como a base os lê (`surfaces.rs`): o nome do reader ou, sem
/// ele, o 3º texto da classe.
pub(crate) fn superficies_no_desenho(host: &dyn HostApi) -> Vec<String> {
    host.document()
        .entities()
        .filter_map(|e| match e {
            EntityType::Extended(x) if CLASSES_SUPERFICIE.contains(&x.class_name()) => {
                match &x.data {
                    ExtendedEntityData::Arch(a) => Some(
                        a.surface_name()
                            .or_else(|| {
                                a.decode().strings.get(2).filter(|s| !s.is_empty()).cloned()
                            })
                            .unwrap_or_default(),
                    ),
                    _ => None,
                }
            }
            _ => None,
        })
        .collect()
}

/// `true` se a entidade tem o carimbo deste comando (EIXO, PERFIL ou PERFIL_REF) no XDATA.
fn tem_carimbo_do_comando(host: &dyn HostApi, handle: Handle) -> bool {
    match host
        .read_record(handle, APP_XDATA)
        .and_then(|r| r.values.first())
    {
        Some(XDataValue::String(classe)) => {
            ["EIXO", "PERFIL", "PERFIL_REF"].contains(&classe.as_str())
        }
        _ => false,
    }
}

/// Carimbo XDATA: classe (texto), versão 1 e, se houver, o nome do eixo ou do perfil.
fn carimbo(classe: &str, nome: Option<&str>) -> ExtendedDataRecord {
    let mut registro = ExtendedDataRecord::new(APP_XDATA);
    registro.add_value(XDataValue::String(classe.into()));
    registro.add_value(XDataValue::Integer16(1));
    if let Some(n) = nome {
        registro.add_value(XDataValue::String(n.into()));
    }
    registro
}

/// Adiciona a entidade e grava o carimbo. Sem carimbo a entidade duplicaria na próxima rodada, então
/// se o carimbo falha a entidade recém-criada sai.
fn adicionar(
    host: &mut dyn HostApi,
    entidade: EntityType,
    registro: ExtendedDataRecord,
) -> Result<(), String> {
    let handle = host.add_entity(entidade);
    if handle.is_null() {
        return Err("o desenho não aceitou uma entidade do LandXML".to_owned());
    }
    if !host.write_record(handle, registro) {
        host.remove_entity(handle);
        return Err("não foi possível gravar o carimbo de uma entidade do LandXML".to_owned());
    }
    Ok(())
}

/// Polilinha de pontos (x, y, bulge) na camada, com o carimbo.
fn polilinha(
    host: &mut dyn HostApi,
    camada: &str,
    pontos: &[(f64, f64, f64)],
    registro: ExtendedDataRecord,
) -> Result<(), String> {
    let mut linha = LwPolyline::new();
    for (x, y, bulge) in pontos {
        linha.add_point_with_bulge(Vector2::new(*x, *y), *bulge);
    }
    linha.common.layer = camada.into();
    adicionar(host, EntityType::LwPolyline(linha), registro)
}

/// Apaga as entidades deste comando do desenho anterior (pelo carimbo), em qualquer camada. Devolve
/// quantas achou. Se o host não apaga alguma (camada travada, por exemplo), erro: não se desenha por
/// cima do que ficou.
pub(crate) fn apagar_desenho_anterior(host: &mut dyn HostApi) -> Result<usize, String> {
    apagar_carimbados(host, |_| true)
}

/// Como `apagar_desenho_anterior`, mas só as entidades com o carimbo que estão nas camadas do eixo e do
/// perfil (M6). É o que o `TRS_CANALCOMPLETO` apaga ao trocar o LandXML por «Objetos deste desenho»: uma
/// entidade carimbada fora dessas camadas (cópia feita pelo usuário em outra camada, por exemplo) fica.
pub(crate) fn apagar_eixo_e_perfil_anteriores(host: &mut dyn HostApi) -> Result<usize, String> {
    apagar_carimbados(host, |camada| {
        camada == CAMADA_EIXO || camada == CAMADA_PERFIL
    })
}

/// Apaga as entidades carimbadas cuja camada passa no filtro. Devolve quantas achou.
fn apagar_carimbados(
    host: &mut dyn HostApi,
    na_camada: impl Fn(&str) -> bool,
) -> Result<usize, String> {
    let velhos: Vec<Handle> = host
        .document()
        .entities()
        .filter(|e| na_camada(e.common().layer.as_str()))
        .map(|e| e.common().handle)
        .filter(|h| tem_carimbo_do_comando(host, *h))
        .collect();
    if velhos.is_empty() {
        return Ok(0);
    }
    let total = velhos.len();
    if host.remove_entities(velhos).iter().all(|apagou| *apagou) {
        Ok(total)
    } else {
        Err("não foi possível apagar o eixo e o perfil anteriores (camada travada?)".to_owned())
    }
}

/// Eixo e perfil do desenho, com o XRecord do projeto e o do LandXML (passo e, dentro do grupo).
/// `mudou` vira `true` assim que o projeto é gravado (antes disso nada mudou, e o chamador sabe).
pub(crate) fn gravar_no_desenho(
    host: &mut dyn HostApi,
    texto: &str,
    registro: &RegistroLandXml,
    anterior: &Anterior,
    escolha: &Escolha,
    lido: &EixoEPerfil,
    mudou: &mut bool,
) -> Result<(), String> {
    let (origem, eixo, perfil) = lido;
    gravar_texto(host, texto)?;
    *mudou = true;
    let entradas = landxml_dwg::para_entradas(registro);
    match anterior {
        Anterior::Nenhum => {
            host.create_xrecord(DICIONARIO, landxml_dwg::NOME, entradas)?;
        }
        Anterior::Registro(_) => {
            host.update_xrecord(DICIONARIO, landxml_dwg::NOME, entradas)?;
        }
        Anterior::EsquemaMaisNovo => {}
    }
    apagar_desenho_anterior(host)?;
    for camada in [CAMADA_EIXO, CAMADA_PERFIL] {
        host.add_layer(LayerConfig {
            name: camada.into(),
            ..Default::default()
        });
    }
    let vertices = vertices_do_eixo(eixo, origem);
    let pontos_eixo: Vec<(f64, f64, f64)> = vertices.iter().map(|v| (v.x, v.y, v.bulge)).collect();
    polilinha(
        host,
        CAMADA_EIXO,
        &pontos_eixo,
        carimbo("EIXO", Some(&escolha.eixo)),
    )?;
    desenhar_perfil(host, eixo, perfil, &vertices, &escolha.perfil)
}

/// Perfil no quadro abaixo da planta, com a linha de referência e o texto. Sem trecho comum com o
/// eixo, avisa e não desenha.
fn desenhar_perfil(
    host: &mut dyn HostApi,
    eixo: &EixoPlanta,
    perfil: &PerfilProjeto,
    vertices: &[VerticeEixo],
    nome_perfil: &str,
) -> Result<(), String> {
    let pontos = pontos_do_perfil(perfil, eixo.estaca_inicial(), eixo.estaca_final());
    let Some(quadro) = quadro_do_perfil(vertices, &pontos) else {
        host.push_info("aviso: perfil sem trecho comum com o eixo; não desenhado");
        return Ok(());
    };
    let no_desenho: Vec<(f64, f64)> = pontos
        .iter()
        .map(|(e, c)| no_quadro(&quadro, *e, *c))
        .collect();
    let curva: Vec<(f64, f64, f64)> = no_desenho.iter().map(|(x, y)| (*x, *y, 0.0)).collect();
    polilinha(
        host,
        CAMADA_PERFIL,
        &curva,
        carimbo("PERFIL", Some(nome_perfil)),
    )?;
    if let (Some(&(primeira, _)), Some(&(ultima, _))) = (pontos.first(), pontos.last()) {
        let (x0, y0) = no_quadro(&quadro, primeira, quadro.cota0);
        let (x1, y1) = no_quadro(&quadro, ultima, quadro.cota0);
        let mut referencia =
            Line::from_points(Vector3::new(x0, y0, 0.0), Vector3::new(x1, y1, 0.0));
        referencia.common.layer = CAMADA_PERFIL.into();
        adicionar(
            host,
            EntityType::Line(referencia),
            carimbo("PERFIL_REF", None),
        )?;
    }
    let texto = format!(
        "Perfil {nome_perfil} (exagero vertical 10x; cota de referência {:.0} m)",
        quadro.cota0
    );
    let mut rotulo = Text::with_value(
        texto,
        Vector3::new(quadro.x0, quadro.y0 - RECUO_TEXTO_PERFIL, 0.0),
    );
    rotulo.height = ALTURA_TEXTO_PERFIL;
    rotulo.common.layer = CAMADA_PERFIL.into();
    adicionar(host, EntityType::Text(rotulo), carimbo("PERFIL_REF", None))
}

/// Quantos nomes, entre «» e separados por vírgula, para a mensagem.
fn nomes(lista: &[&str]) -> String {
    lista
        .iter()
        .map(|n| format!("«{n}»"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// O que o desenho já tinha do LandXML antes deste comando.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Anterior {
    /// Sem XRecord `LANDXML`.
    Nenhum,
    /// XRecord deste esquema; `None` se o registro não se lê.
    Registro(Option<RegistroLandXml>),
    /// XRecord de esquema mais novo que o deste plugin: não é regravado.
    EsquemaMaisNovo,
}

impl Anterior {
    /// `true` se o desenho já tinha o XRecord (qualquer esquema).
    pub(crate) fn existia(&self) -> bool {
        !matches!(self, Anterior::Nenhum)
    }

    /// O registro anterior, quando dá para ler.
    pub(crate) fn registro(&self) -> Option<&RegistroLandXml> {
        match self {
            Anterior::Registro(registro) => registro.as_ref(),
            Anterior::Nenhum | Anterior::EsquemaMaisNovo => None,
        }
    }
}

/// Conteúdo do LandXML que o desenho já tinha, antes deste comando.
pub(crate) fn landxml_anterior(host: &dyn HostApi) -> Anterior {
    let existe = host
        .list_xrecords(DICIONARIO)
        .map(|nomes| {
            nomes
                .iter()
                .any(|n| n.eq_ignore_ascii_case(landxml_dwg::NOME))
        })
        .unwrap_or(false);
    if !existe {
        return Anterior::Nenhum;
    }
    match host.read_xrecord(DICIONARIO, landxml_dwg::NOME) {
        Ok(entradas) if landxml_dwg::esquema_mais_novo(&entradas).is_some() => {
            Anterior::EsquemaMaisNovo
        }
        Ok(entradas) => Anterior::Registro(landxml_dwg::de_entradas(&entradas).ok()),
        Err(_) => Anterior::Registro(None),
    }
}

/// Linha de comando do `LANDXMLIMPORT`: o caminho vai entre aspas, porque a linha de comando da
/// base separa as palavras respeitando aspas (sem elas, um caminho com espaço é cortado).
///
/// # Erros
/// Caminho com `"` (a base não aceita aspas dentro da palavra entre aspas) ou que não é UTF-8.
pub(crate) fn linha_do_import(caminho: &Path) -> Result<String, String> {
    let texto = caminho
        .to_str()
        .ok_or_else(|| "o caminho não está em UTF-8".to_string())?;
    if texto.contains('"') {
        return Err("o caminho tem aspas (\"), que a linha de comando da base não aceita; renomeie a pasta ou o arquivo".to_string());
    }
    Ok(format!("LANDXMLIMPORT \"{texto}\""))
}

/// Passo f: superfícies do arquivo que faltam no desenho (D4). Não importa o que já existe. Devolve
/// `true` se avisou que as superfícies do desenho são de um arquivo antigo (tamanho ou data).
pub(crate) fn superficies(
    host: &mut dyn HostApi,
    escolha: &Escolha,
    existia: bool,
    anterior: Option<&RegistroLandXml>,
    registro: &RegistroLandXml,
    comando: &str,
) -> bool {
    if existia && host.document().entities().count() == 0 {
        host.push_info("aviso: não consegui ler as entidades do desenho; as superfícies não foram importadas. Rode LANDXMLIMPORT à mão se faltarem.");
        return false;
    }
    let no_desenho = superficies_no_desenho(host);
    let do_arquivo = &escolha.superficies_do_arquivo;
    let existem: Vec<&str> = do_arquivo
        .iter()
        .filter(|n| no_desenho.contains(n))
        .map(String::as_str)
        .collect();
    let faltam: Vec<&str> = do_arquivo
        .iter()
        .filter(|n| !no_desenho.contains(n))
        .map(String::as_str)
        .collect();
    // Velhas: o registro anterior é de outro tamanho ou data, e as superfícies do arquivo já estão no
    // desenho (não são trocadas). Com o comando novo, o registro gravado guarda o tamanho e a data
    // antigos enquanto elas ficam, para o aviso voltar a cada rodada.
    let velhas = anterior.is_some_and(|antigo| {
        (antigo.tamanho != registro.tamanho || antigo.modificado != registro.modificado)
            && !existem.is_empty()
    });
    if velhas {
        host.push_info(&format!(
            "aviso: as superfícies do desenho vieram do arquivo antigo (tamanho ou data diferentes); apague-as e rode {comando} para trazer as novas."
        ));
    }
    if existem.is_empty() {
        let inicio = Instant::now();
        let falha = match linha_do_import(&escolha.caminho) {
            Err(e) => Some(e),
            Ok(line) => match host.run_command(CommandRequest::Run { line }) {
                Err(e) => Some(e),
                Ok(saida) if saida.status == "waiting_input" => {
                    // Um comando que pede mais entrada ficaria ativo: cancela e conta como falha.
                    Some(match cancelar_comando(host) {
                        Ok(()) => "o comando ficou esperando entrada e foi cancelado".to_owned(),
                        Err(motivo) => format!("o comando ficou esperando entrada: {motivo}"),
                    })
                }
                Ok(saida) => saida.error,
            },
        };
        if let Some(e) = falha {
            host.push_error(&format!(
                "{comando}: o projeto foi gravado, mas o LANDXMLIMPORT falhou: {e}"
            ));
        }
        host.push_info(&format!(
            "LANDXMLIMPORT levou {:.1} s",
            inicio.elapsed().as_secs_f64()
        ));
    } else if faltam.is_empty() {
        host.push_info(
            "As superfícies do arquivo já estão no desenho; não foram importadas de novo.",
        );
    } else {
        host.push_info(&format!(
            "aviso: as superfícies {} já estão no desenho e {} não; para trazer o arquivo de novo, apague as do desenho e rode {comando}.",
            nomes(&existem),
            nomes(&faltam)
        ));
    }
    velhas
}

/// Comando interno `TRS_IMPORTARLANDXML_EXECUTAR`: grava o projeto, desenha eixo e perfil, depois
/// cuida das superfícies. Nada é gravado se a validação do projeto falha.
pub(crate) fn executar(host: &mut dyn HostApi) {
    let pendente = match tirar(&PENDENTE_ESCOLHA) {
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
            host.push_error(&format!("{COMANDO_EXECUTAR} é interno; use {COMANDO}"));
            return;
        }
        Some((inicio, _)) if vencido(inicio, Instant::now()) => {
            host.push_error(&format!(
                "o pedido de {COMANDO} venceu; rode {COMANDO} de novo"
            ));
            return;
        }
        Some((_, Err(motivo))) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
        Some((_, Ok(escolha))) => escolha,
    };
    avisar_aecc(host, COMANDO);

    let lido = match ler_eixo_e_perfil_com_pulso(
        host,
        &escolha.caminho,
        &escolha.eixo,
        &escolha.perfil,
        COMANDO,
    ) {
        Ok(lido) => lido,
        Err(motivo) => {
            host.push_error(&motivo);
            return;
        }
    };

    let base = match texto_do_desenho(host) {
        Ok(Some(texto)) => texto,
        Ok(None) => CABECALHO.to_owned(),
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let caminho_txt = escolha.caminho.display().to_string();
    let rocha = escolha.rocha.clone();
    let mudancas: Vec<(&str, Option<&str>)> = vec![
        ("fonte", Some("landxml")),
        ("landxml", Some(caminho_txt.as_str())),
        ("superficie.terreno", Some(escolha.terreno.as_str())),
        ("superficie.rocha", rocha.as_deref()),
        ("eixo", Some(escolha.eixo.as_str())),
        ("perfil", Some(escolha.perfil.as_str())),
    ];
    let texto = definir(&base, &mudancas);
    let avisos = match conferir_rascunho(&texto) {
        Ok(avisos) => avisos,
        Err(erro) => {
            host.push_error(&format!(
                "{COMANDO}: o projeto do desenho ficaria inválido: {erro}"
            ));
            return;
        }
    };
    let registro = match landxml_dwg::do_arquivo(&escolha.caminho) {
        Ok(r) => r,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    if let Err(erro) = projeto_dwg::texto_para_entradas(&texto) {
        host.push_error(&format!("{COMANDO}: {erro}"));
        return;
    }

    concluir(host, &texto, &registro, &escolha, &lido, avisos);
}

/// Grava o projeto e desenha eixo e perfil num grupo de desfazer (passo e), depois cuida das
/// superfícies (passo f) e dá as mensagens finais. Só roda depois de a validação do projeto passar.
fn concluir(
    host: &mut dyn HostApi,
    texto: &str,
    registro: &RegistroLandXml,
    escolha: &Escolha,
    lido: &EixoEPerfil,
    avisos: Vec<String>,
) {
    let antes = landxml_anterior(host);
    if antes == Anterior::EsquemaMaisNovo {
        host.push_info(
            "aviso: o registro do LandXML no desenho é de uma versão mais nova do TRSul; não foi atualizado",
        );
    }
    // Antes de gravar: se o projeto do desenho tinha `fonte = desenho`, a importação a troca.
    let era_desenho = texto_do_desenho(host)
        .ok()
        .flatten()
        .is_some_and(|t| valor(&t, "fonte").as_deref() == Some("desenho"));
    host.begin_undo_group(ROTULO_DESFAZER);
    let mut mudou = false;
    let feito = gravar_no_desenho(host, texto, registro, &antes, escolha, lido, &mut mudou);
    host.end_undo_group();
    if let Err(motivo) = feito {
        host.push_error(&format!("{COMANDO}: {motivo}"));
        return;
    }
    host.set_dirty();

    superficies(
        host,
        escolha,
        antes.existia(),
        antes.registro(),
        registro,
        COMANDO,
    );

    let rocha_txt = match &escolha.rocha {
        Some(r) => format!("rocha «{r}»"),
        None => "sem rocha".to_owned(),
    };
    host.push_info(&format!(
        "LandXML importado: terreno «{}», {rocha_txt}, eixo «{}», perfil «{}». Salve o desenho para guardar.",
        escolha.terreno, escolha.eixo, escolha.perfil
    ));
    for aviso in avisos {
        host.push_info(&format!("aviso: {aviso}"));
    }
    if let Err(erro) = Projeto::ler(texto, Path::new("")) {
        host.push_info(&format!("aviso: projeto ainda incompleto: {erro}"));
    }
    if era_desenho {
        host.push_info(&format!(
            "aviso: {COMANDO}: fonte mudou de desenho para landxml"
        ));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use crate::teste_host::FakeHost;
    use civil_landxml::{AlinhamentoSumario, SuperficieSumario};
    use ocs_plugin_api::host::{CommandOutcome, XRecordEntry, XRecordValue};

    const SINT: &str = include_str!("../../civil_cli/tests/dados/sintetico.xml");
    const SINT_ARQUIVO: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../civil_cli/tests/dados/sintetico.xml"
    );
    const EXEMPLO: &str = include_str!("../../civil_cli/exemplos/projeto-exemplo.txt");

    fn sup(nome: &str) -> SuperficieSumario {
        SuperficieSumario {
            nome: nome.into(),
            pontos: 3,
            faces: 1,
            faces_invisiveis: 0,
        }
    }

    fn alin(nome: &str, perfis: &[&str], nao_suportados: &[&str]) -> AlinhamentoSumario {
        AlinhamentoSumario {
            nome: nome.into(),
            elementos: 2,
            perfis_projeto: perfis.iter().map(|s| (*s).to_owned()).collect(),
            perfis_superficie: Vec::new(),
            elementos_nao_suportados: nao_suportados.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    fn sumario_de(
        superficies: Vec<SuperficieSumario>,
        alinhamentos: Vec<AlinhamentoSumario>,
    ) -> Sumario {
        Sumario {
            superficies,
            alinhamentos,
        }
    }

    #[test]
    fn sintetico_lista_superficies_e_par() {
        let s = civil_landxml::sumario(SINT).unwrap();
        let o = opcoes(&s).unwrap();
        assert_eq!(
            o.superficies,
            vec!["TOPOGRAFIA".to_owned(), "Rocha".to_owned()]
        );
        assert_eq!(
            o.pares,
            vec![("Eixo Desvio".to_owned(), "Greide".to_owned())]
        );
        assert!(o.ignorados.is_empty());
    }

    #[test]
    fn indices_sem_projeto_e_com_o_exemplo() {
        let s = civil_landxml::sumario(SINT).unwrap();
        let o = opcoes(&s).unwrap();
        assert_eq!(indices_padrao(&o, None), (0, 0, 0));
        assert_eq!(indices_padrao(&o, Some(EXEMPLO)), (0, 2, 0));
    }

    #[test]
    fn alinhamento_com_spiral_e_excluido_e_a_mensagem_cita_o_elemento() {
        let s = sumario_de(vec![sup("T")], vec![alin("Espiral", &["P"], &["Spiral"])]);
        let erro = opcoes(&s).unwrap_err();
        assert!(erro.contains("Spiral"), "{erro}");
        assert!(erro.starts_with("o arquivo não tem alinhamento"), "{erro}");
    }

    #[test]
    fn alinhamento_com_spiral_nao_entra_quando_ha_outro_bom() {
        let s = sumario_de(
            vec![sup("T")],
            vec![alin("Ruim", &["P"], &["Spiral"]), alin("Bom", &["Q"], &[])],
        );
        let o = opcoes(&s).unwrap();
        assert_eq!(o.pares, vec![("Bom".to_owned(), "Q".to_owned())]);
    }

    #[test]
    fn superficie_com_espaco_ou_vazia_fica_de_fora_e_vai_para_ignorados() {
        let s = sumario_de(
            vec![sup(" T"), sup(""), sup("U")],
            vec![alin("A", &["P"], &[])],
        );
        let o = opcoes(&s).unwrap();
        assert_eq!(o.superficies, vec!["U".to_owned()]);
        assert_eq!(o.ignorados.len(), 2, "{:?}", o.ignorados);
    }

    #[test]
    fn sem_superficie_que_sirva_e_erro() {
        let s = sumario_de(vec![sup("")], vec![alin("A", &["P"], &[])]);
        assert_eq!(opcoes(&s).unwrap_err(), "o arquivo não tem superfície");
    }

    #[test]
    fn rotulo_do_par_e_com_barra() {
        assert_eq!(rotulo_do_par("Eixo", "Greide"), "Eixo / Greide");
    }

    #[test]
    fn linha_do_import_com_espaco_vai_entre_aspas() {
        let linha = linha_do_import(Path::new("/tmp/pasta com espaço/terreno x.xml")).unwrap();
        assert_eq!(
            linha,
            "LANDXMLIMPORT \"/tmp/pasta com espaço/terreno x.xml\""
        );
    }

    #[test]
    fn linha_do_import_simples_tambem_vai_entre_aspas() {
        let linha = linha_do_import(Path::new("/tmp/terreno.xml")).unwrap();
        assert_eq!(linha, "LANDXMLIMPORT \"/tmp/terreno.xml\"");
    }

    #[test]
    fn linha_do_import_recusa_caminho_com_aspas() {
        let erro = linha_do_import(Path::new("/tmp/pasta \"x\"/terreno.xml")).unwrap_err();
        assert!(erro.contains("aspas"), "{erro}");
    }

    #[test]
    fn arquivo_com_aspas_e_recusado_na_primeira_janela() {
        let mapa = HashMap::from([(
            "arquivo".to_owned(),
            DialogValue::FilePath("/tmp/pasta \"x\"/terreno.xml".to_owned()),
        )]);
        let erro = arquivo_da_resposta(&mapa).unwrap_err();
        assert!(erro.contains("aspas"), "{erro}");
    }

    #[test]
    fn arquivo_comum_passa_na_primeira_janela() {
        let mapa = HashMap::from([(
            "arquivo".to_owned(),
            DialogValue::FilePath("/tmp/pasta com espaço/terreno.xml".to_owned()),
        )]);
        assert_eq!(
            arquivo_da_resposta(&mapa),
            Ok(PathBuf::from("/tmp/pasta com espaço/terreno.xml"))
        );
    }

    /// Escolha do sintético: TOPOGRAFIA, Rocha e o par «Eixo Desvio / Greide», num caminho com espaço.
    fn escolha_sintetica() -> Escolha {
        Escolha {
            caminho: PathBuf::from("/tmp/pasta com espaço/terreno.xml"),
            terreno: "TOPOGRAFIA".to_owned(),
            rocha: Some("Rocha".to_owned()),
            eixo: "Eixo Desvio".to_owned(),
            perfil: "Greide".to_owned(),
            superficies_do_arquivo: vec!["TOPOGRAFIA".to_owned(), "Rocha".to_owned()],
        }
    }

    /// Eixo e perfil do sintético, lidos do arquivo de teste como o comando faz.
    fn lido_sintetico() -> EixoEPerfil {
        ler_eixo_e_perfil(Path::new(SINT_ARQUIVO), "Eixo Desvio", "Greide").unwrap()
    }

    /// Registro do LandXML de mentira (a concluir não lê o disco).
    fn registro_de_teste() -> RegistroLandXml {
        RegistroLandXml {
            caminho: "/tmp/pasta com espaço/terreno.xml".to_owned(),
            tamanho: 100,
            modificado: Some(5),
        }
    }

    #[test]
    fn falha_ao_gravar_carimbo_fecha_o_grupo_e_nao_roda_o_landxmlimport() {
        let mut h = FakeHost {
            falha_carimbo: true,
            ..FakeHost::default()
        };
        concluir(
            &mut h,
            EXEMPLO,
            &registro_de_teste(),
            &escolha_sintetica(),
            &lido_sintetico(),
            Vec::new(),
        );
        assert!(
            h.erros
                .iter()
                .any(|e| e.contains("não foi possível gravar o carimbo")),
            "{:?}",
            h.erros
        );
        assert!(h.comandos.is_empty());
        assert_eq!(h.doc.entities().count(), 0, "a entidade sem carimbo ficou");
        assert!(h.eventos.iter().any(|e| e.starts_with("begin:")));
        assert_eq!(h.eventos.last().map(String::as_str), Some("end"));
    }

    #[test]
    fn falha_ao_criar_xrecord_fecha_o_grupo_e_nao_roda_o_landxmlimport() {
        let mut h = FakeHost {
            falha_create: true,
            ..FakeHost::default()
        };
        concluir(
            &mut h,
            EXEMPLO,
            &registro_de_teste(),
            &escolha_sintetica(),
            &lido_sintetico(),
            Vec::new(),
        );
        assert!(
            h.erros.iter().any(|e| e.contains("falha simulada")),
            "{:?}",
            h.erros
        );
        assert!(h.comandos.is_empty());
        assert_eq!(h.doc.entities().count(), 0);
        assert_eq!(h.eventos.last().map(String::as_str), Some("end"));
    }

    #[test]
    fn caminho_feliz_roda_o_landxmlimport_depois_do_grupo() {
        let mut h = FakeHost::default();
        concluir(
            &mut h,
            EXEMPLO,
            &registro_de_teste(),
            &escolha_sintetica(),
            &lido_sintetico(),
            Vec::new(),
        );
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert_eq!(
            h.comandos,
            vec![CommandRequest::Run {
                line: "LANDXMLIMPORT \"/tmp/pasta com espaço/terreno.xml\"".to_owned(),
            }]
        );
        let fim = h.eventos.iter().position(|e| e == "end");
        let cmd = h.eventos.iter().position(|e| e == "run_command");
        assert!(
            matches!((fim, cmd), (Some(f), Some(c)) if f < c),
            "{:?}",
            h.eventos
        );
        assert!(h.infos.iter().any(|i| i.starts_with("LandXML importado")));
        assert!(h.xrecords.contains_key("PROJETO"));
        assert!(h.xrecords.contains_key(landxml_dwg::NOME));
    }

    #[test]
    fn landxmlimport_que_pede_entrada_e_cancelado_e_falha() {
        let mut h = FakeHost {
            resposta_comando: Some(Ok(CommandOutcome {
                status: "waiting_input".to_owned(),
                ..CommandOutcome::default()
            })),
            ..FakeHost::default()
        };
        concluir(
            &mut h,
            EXEMPLO,
            &registro_de_teste(),
            &escolha_sintetica(),
            &lido_sintetico(),
            Vec::new(),
        );
        assert!(
            h.erros.iter().any(|e| e.contains("esperando entrada")),
            "{:?}",
            h.erros
        );
        assert!(
            h.eventos.iter().any(|e| e == "execute_command:CANCEL"),
            "{:?}",
            h.eventos
        );
    }

    #[test]
    fn registro_de_esquema_mais_novo_nao_e_regravado() {
        let mut h = FakeHost::default();
        let mut mais_novo = landxml_dwg::para_entradas(&registro_de_teste());
        mais_novo[0] = XRecordEntry::new(70, XRecordValue::Int16(2));
        h.xrecords
            .insert(landxml_dwg::NOME.to_owned(), mais_novo.clone());
        concluir(
            &mut h,
            EXEMPLO,
            &registro_de_teste(),
            &escolha_sintetica(),
            &lido_sintetico(),
            Vec::new(),
        );
        assert!(
            h.infos.iter().any(|i| i.contains("versão mais nova")),
            "{:?}",
            h.infos
        );
        assert_eq!(h.xrecords.get(landxml_dwg::NOME), Some(&mais_novo));
        assert!(h.erros.is_empty(), "{:?}", h.erros);
    }

    /// Terceira rodada: o XRecord `LANDXML` já existe (registro antigo) e tem que ser regravado com
    /// o registro novo, por `update_xrecord` e sem `create_xrecord` do mesmo nome.
    #[test]
    fn registro_anterior_e_atualizado() {
        let mut h = FakeHost::default();
        let antigo = RegistroLandXml {
            caminho: "/tmp/pasta com espaço/terreno.xml".to_owned(),
            tamanho: 1,
            modificado: Some(1),
        };
        h.xrecords.insert(
            landxml_dwg::NOME.to_owned(),
            landxml_dwg::para_entradas(&antigo),
        );
        concluir(
            &mut h,
            EXEMPLO,
            &registro_de_teste(),
            &escolha_sintetica(),
            &lido_sintetico(),
            Vec::new(),
        );
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert_eq!(
            h.xrecords.get(landxml_dwg::NOME),
            Some(&landxml_dwg::para_entradas(&registro_de_teste()))
        );
        assert!(
            h.eventos.iter().any(|e| e == "update_xrecord:LANDXML"),
            "{:?}",
            h.eventos
        );
        assert!(
            !h.eventos.iter().any(|e| e == "create_xrecord:LANDXML"),
            "{:?}",
            h.eventos
        );
    }

    #[test]
    fn apagar_o_desenho_anterior_que_o_host_recusa_para_antes_de_desenhar() {
        let mut h = FakeHost {
            falha_remocao: true,
            ..FakeHost::default()
        };
        let velho = h.add_entity(EntityType::LwPolyline(LwPolyline::new()));
        assert!(h.write_record(velho, carimbo("EIXO", Some("Eixo Desvio"))));
        concluir(
            &mut h,
            EXEMPLO,
            &registro_de_teste(),
            &escolha_sintetica(),
            &lido_sintetico(),
            Vec::new(),
        );
        assert!(
            h.erros.iter().any(|e| e.contains("camada travada")),
            "{:?}",
            h.erros
        );
        assert_eq!(
            h.doc.entities().count(),
            1,
            "nada novo deveria ser desenhado"
        );
        assert!(h.comandos.is_empty());
    }

    /// Texto final que `executar` passa a `concluir`: o projeto com `fonte = landxml`.
    fn texto_landxml() -> String {
        definir(EXEMPLO, &[("fonte", Some("landxml"))])
    }

    /// Escolha do sintético com o arquivo de teste de verdade, para `executar` ler do disco.
    fn escolha_do_arquivo_sintetico() -> Escolha {
        Escolha {
            caminho: PathBuf::from(SINT_ARQUIVO),
            ..escolha_sintetica()
        }
    }

    /// Importação completa (`executar`, o caminho do usuário) sobre um projeto com `fonte = desenho`.
    /// Única função de teste que usa `PENDENTE_ESCOLHA`, então não há corrida entre testes.
    #[test]
    fn importar_depois_de_fonte_desenho() {
        let mut h = FakeHost::default();
        let desenho = definir(CABECALHO, &[("fonte", Some("desenho"))]);
        gravar_texto(&mut h, &desenho).unwrap();
        guardar(&PENDENTE_ESCOLHA, Ok(escolha_do_arquivo_sintetico()));
        executar(&mut h);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        let texto = texto_do_desenho(&h).unwrap().unwrap();
        assert_eq!(valor(&texto, "fonte").as_deref(), Some("landxml"));
        assert!(
            h.infos.contains(
                &"aviso: TRS_IMPORTARLANDXML: fonte mudou de desenho para landxml".to_owned()
            ),
            "{:?}",
            h.infos
        );
    }

    #[test]
    fn importar_sem_projeto() {
        let mut h = FakeHost::default();
        concluir(
            &mut h,
            &texto_landxml(),
            &registro_de_teste(),
            &escolha_sintetica(),
            &lido_sintetico(),
            Vec::new(),
        );
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        let texto = texto_do_desenho(&h).unwrap().unwrap();
        assert_eq!(valor(&texto, "fonte").as_deref(), Some("landxml"));
        assert!(
            !h.infos.iter().any(|i| i.contains("fonte mudou")),
            "{:?}",
            h.infos
        );
    }

    #[test]
    fn importar_sobre_projeto_com_outra_fonte_nao_avisa() {
        let mut h = FakeHost::default();
        let antigo = definir(CABECALHO, &[("fonte", Some("landxml"))]);
        gravar_texto(&mut h, &antigo).unwrap();
        concluir(
            &mut h,
            &texto_landxml(),
            &registro_de_teste(),
            &escolha_sintetica(),
            &lido_sintetico(),
            Vec::new(),
        );
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert!(
            !h.infos.iter().any(|i| i.contains("fonte mudou")),
            "{:?}",
            h.infos
        );
    }

    /// Desenho com objetos do Civil 3D (`AECC*`), sem projeto TRSul.
    fn host_com_aecc() -> FakeHost {
        let mut h = FakeHost::default();
        let arch = ocs_plugin_api::host::document::classes::arch::ArchEntityData::from_parts(
            "AECC_TIN_SURFACE",
            "AeccDbSurfaceTin",
            None,
        );
        let ent = ocs_plugin_api::host::EntityType::Extended(Box::new(
            ocs_plugin_api::host::document::entities::ExtendedEntity {
                common: ocs_plugin_api::host::document::entities::EntityCommon::default(),
                data: ExtendedEntityData::Arch(arch),
            },
        ));
        let _ = h.doc.add_entity(ent);
        h
    }

    #[test]
    fn avisar_aecc_sem_projeto_avisa() {
        let mut h = host_com_aecc();
        avisar_aecc(&mut h, COMANDO);
        assert_eq!(
            h.infos,
            vec![
                "aviso: TRS_IMPORTARLANDXML: desenho com objetos do Civil 3D (AECC); dados TRSul serão gravados em TRSUL_CIVIL e camadas TRS-* sem alterar os objetos AECC."
                    .to_owned()
            ]
        );
    }

    #[test]
    fn avisar_aecc_com_projeto_nao_avisa() {
        let mut h = host_com_aecc();
        gravar_texto(&mut h, CABECALHO).unwrap();
        avisar_aecc(&mut h, COMANDO);
        assert!(h.infos.is_empty(), "{:?}", h.infos);
    }

    #[test]
    fn avisar_aecc_sem_aecc_nao_avisa() {
        let mut h = FakeHost::default();
        avisar_aecc(&mut h, COMANDO);
        assert!(h.infos.is_empty(), "{:?}", h.infos);
    }
}

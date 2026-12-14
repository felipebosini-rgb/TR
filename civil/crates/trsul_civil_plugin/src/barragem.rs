//! Comando `TRS_BARRAGEM`: janela de parâmetros da barragem de aterro, gravação no XRecord
//! `PROJETO`, cálculo do corredor em fio separado com pulso e desenho da planta na camada
//! `TRS-BARRAGEM`.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::time::Instant;

use civil_cli::formato::fixo;
use civil_cli::projeto::conferir_rascunho;
use civil_cli::{
    CorredorBarragemDoProjeto, ErroCli, corredor_barragem_do_projeto_com, estaca_texto,
};
use civil_secao::MAX_ZONAS_BARRAGEM;
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue};
use ocs_plugin_api::host::document::entities::{Line, Polyline3D, Text};
use ocs_plugin_api::host::document::types::Vector3;
use ocs_plugin_api::host::{
    CommandStep, EntityType, ExtendedDataRecord, Handle, HostApi, InteractiveCommand, LayerConfig,
    XDataValue,
};

use crate::canal::avisos;
use crate::canal_escrita::APP_XDATA;
use crate::desenho_barragem::{CAMADA_BARRAGEM, CLASSES_BARRAGEM, PecaBarragem, pecas_da_planta};
use crate::desenho_canal::Forma;
use crate::ensecadeira::slug_do_nome;
use crate::importar_landxml::{Guarda, avisar_aecc, guardar, tirar};
use crate::projeto::{gravar_texto, texto_do_desenho, vencido};
use crate::projeto_calculo::{entrada_obra_da_fonte, preparar_barragem};
use crate::projeto_texto::{CABECALHO, definir, valor};
use crate::pulso::com_pulso;

/// Comando do usuário.
pub(crate) const COMANDO: &str = "TRS_BARRAGEM";
/// Comando interno que grava o projeto, calcula o corredor e desenha a planta.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_BARRAGEM_EXECUTAR";
/// Comando interno: abre a janela de parâmetros da barragem escolhida na lista (ou nova).
pub(crate) const COMANDO_ABRIR: &str = "TRS_BARRAGEM_ABRIR";

const ROTULO_DESFAZER: &str = "TRSul: barragem";
const OPCAO_NOVA: &str = "(nova barragem)";
const ID_ZONAS: &str = "barragem.zonas";
const LOTE: usize = 5000;

const TEXTO_JANELA: &str = "Parâmetros da barragem de aterro. Informe cota fixa da crista OU \
    nome do perfil longitudinal. Bermas, proteções e zonas por polilinha são definidas no \
    projeto.txt; o tapete e as zonas por medidas podem ser editados abaixo.";

/// Campos de texto da janela: `(id, rótulo)`.
pub(crate) const CAMPOS: [(&str, &str); 23] = [
    ("nome", "Nome da barragem"),
    ("eixo", "Eixo (vazio = eixo do projeto)"),
    ("terreno", "Superfície de terreno (vazio = a do projeto)"),
    ("rocha", "Superfície de rocha (vazio = a do projeto)"),
    ("cota_crista", "Cota fixa da crista (m)"),
    ("perfil", "Perfil longitudinal da crista (ou cota fixa)"),
    ("largura_crista", "Largura da crista (m)"),
    ("afastamento_crista", "Afastamento da crista (m, vazio = 0)"),
    ("talude_montante", "Talude de montante (H por V)"),
    ("talude_jusante", "Talude de jusante (H por V)"),
    ("material_casca", "Material da casca"),
    ("espessura_limpeza", "Espessura de limpeza (m, vazio = 0)"),
    ("faixa_busca", "Faixa de busca (m, vazio = 200)"),
    (
        "trincheira.largura_fundo",
        "Trincheira: largura do fundo (m)",
    ),
    ("trincheira.talude", "Trincheira: talude (H por V)"),
    ("trincheira.afastamento", "Trincheira: afastamento (m)"),
    ("trincheira.material", "Trincheira: material"),
    ("tapete.x_inicio", "Tapete drenante: x início (m)"),
    ("tapete.x_fim", "Tapete drenante: x fim (m)"),
    ("tapete.espessura", "Tapete drenante: espessura (m)"),
    ("tapete.material", "Tapete drenante: material"),
    ("na_max", "N.A. máximo (m, opcional)"),
    ("borda_livre_min", "Borda livre mínima (m, vazio = 1,5)"),
];

/// Colunas da tabela de zonas medidas.
pub(crate) const COLUNAS_ZONAS: [(&str, &str); 7] = [
    ("Nome", "nome"),
    ("Material", "material"),
    ("Afastamento (m)", "afastamento"),
    ("Largura do topo (m)", "largura_topo"),
    ("Rebaixo do topo (m)", "rebaixo_topo"),
    ("Talude montante (H/V)", "talude_montante"),
    ("Talude jusante (H/V)", "talude_jusante"),
];

/// Pedido capturado pela janela `TRS_BARRAGEM`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct DadosBarragem {
    /// Texto de cada campo de [`CAMPOS`], por id.
    pub(crate) campos: BTreeMap<String, String>,
    /// Linhas da tabela de zonas.
    pub(crate) zonas: Vec<Vec<String>>,
}

/// Pedido da janela: id da barragem editada (`None` = nova) e os campos digitados.
static PENDENTE_BARRAGEM: Guarda<(Option<String>, DadosBarragem)> = Mutex::new(None);
/// Barragem escolhida na lista de `TRS_BARRAGEM` (`None` = nova), até `TRS_BARRAGEM_ABRIR`.
static PENDENTE_ABRIR_BARRAGEM: Guarda<Option<String>> = Mutex::new(None);

fn lido<'a>(d: &'a DadosBarragem, id: &str) -> &'a str {
    d.campos.get(id).map_or("", |v| v.trim())
}

fn rotulo_do_campo(id: &str) -> &'static str {
    CAMPOS
        .iter()
        .find(|(i, _)| *i == id)
        .map_or("", |(_, r)| *r)
}

/// Lista os `<id>` distintos encontrados em chaves `barragem.<id>.*`, na ordem de aparição.
pub(crate) fn ids_de_barragens(texto: &str) -> Vec<String> {
    let mut ids = Vec::new();
    for linha in texto.split('\n') {
        let t = linha.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let Some((chave, _)) = t.split_once('=') else {
            continue;
        };
        let Some(resto) = chave.trim().strip_prefix("barragem.") else {
            continue;
        };
        let Some((id, _)) = resto.split_once('.') else {
            continue;
        };
        if !id.is_empty() && !ids.iter().any(|x| x == id) {
            ids.push(id.to_owned());
        }
    }
    ids
}

/// Resolve o `<id>` no texto do projeto para uma barragem com `nome`.
pub(crate) fn id_para_nome(texto_atual: &str, nome: &str) -> String {
    let existentes = ids_de_barragens(texto_atual);
    for id in &existentes {
        let nome_salvo =
            valor(texto_atual, &format!("barragem.{id}.nome")).unwrap_or_else(|| id.clone());
        if nome_salvo == nome || id == nome {
            return id.clone();
        }
    }
    let base = slug_do_nome(nome);
    if !existentes.iter().any(|x| x == &base) {
        return base;
    }
    let mut n = 2usize;
    loop {
        let candidato = format!("{base}_{n}");
        if !existentes.iter().any(|x| x == &candidato) {
            return candidato;
        }
        n += 1;
    }
}

/// Nomes de todas as barragens definidas no texto do projeto, na ordem de definição.
pub(crate) fn nomes_no_texto(texto: &str) -> Vec<String> {
    ids_de_barragens(texto)
        .into_iter()
        .map(|id| valor(texto, &format!("barragem.{id}.nome")).unwrap_or(id))
        .collect()
}

/// Pré-preenche a janela com a barragem `alvo_id` (ou a primeira, se `None`).
pub(crate) fn padroes(texto: &str, alvo_id: Option<&str>) -> DadosBarragem {
    let ids = ids_de_barragens(texto);
    let id_opt = alvo_id.or_else(|| ids.first().map(String::as_str));
    campos_de(texto, id_opt)
}

/// Janela de barragem nova: campos vazios, com as superfícies e o eixo globais do projeto e o
/// nome sugerido `Barragem N+1` (N = barragens que já existem).
pub(crate) fn padroes_nova(texto: &str) -> DadosBarragem {
    let n = ids_de_barragens(texto).len();
    let mut dados = campos_de(texto, None);
    dados
        .campos
        .insert("nome".to_owned(), format!("Barragem {}", n + 1));
    dados
}

fn campos_de(texto: &str, id_opt: Option<&str>) -> DadosBarragem {
    let mut campos = BTreeMap::new();
    for (campo, _) in CAMPOS {
        let v = match campo {
            "terreno" | "rocha" => id_opt
                .and_then(|id| valor(texto, &format!("barragem.{id}.{campo}")))
                .or_else(|| valor(texto, &format!("superficie.{campo}")))
                .unwrap_or_default(),
            "eixo" => id_opt
                .and_then(|id| valor(texto, &format!("barragem.{id}.eixo")))
                .or_else(|| valor(texto, "eixo"))
                .unwrap_or_default(),
            "nome" => id_opt
                .and_then(|id| {
                    valor(texto, &format!("barragem.{id}.nome")).or_else(|| Some(id.to_owned()))
                })
                .unwrap_or_else(|| "Barragem Principal".to_owned()),
            _ => id_opt
                .and_then(|id| valor(texto, &format!("barragem.{id}.{campo}")))
                .unwrap_or_default(),
        };
        campos.insert((*campo).to_owned(), v);
    }

    let mut zonas = Vec::new();
    if let Some(id) = id_opt {
        for n in 1..=MAX_ZONAS_BARRAGEM {
            let Some(raw) = valor(texto, &format!("barragem.{id}.zona.{n}")) else {
                break;
            };
            let mut pares = HashMap::new();
            for parte in raw.split(';') {
                if let Some((k, v)) = parte.split_once('=') {
                    pares.insert(k.trim().to_owned(), v.trim().to_owned());
                }
            }
            let linha: Vec<String> = COLUNAS_ZONAS
                .iter()
                .map(|(_, chave)| pares.get(*chave).cloned().unwrap_or_default())
                .collect();
            zonas.push(linha);
        }
    }

    DadosBarragem { campos, zonas }
}

/// Confere se a janela pode gravar no alvo escolhido. Editar (`Some(id)`) tem de manter o nome
/// salvo: renomear não é suportado. Criar (`None`) não pode repetir o nome de uma barragem que
/// já existe, senão ela seria sobrescrita.
pub(crate) fn conferir_alvo(
    texto: &str,
    alvo: Option<&str>,
    nome_digitado: &str,
) -> Result<(), String> {
    let nome = nome_digitado.trim();
    if nome.is_empty() {
        // `aplicar` recusa o nome vazio com a mensagem própria.
        return Ok(());
    }
    match alvo {
        Some(id) => {
            let salvo =
                valor(texto, &format!("barragem.{id}.nome")).unwrap_or_else(|| id.to_owned());
            if nome == salvo {
                Ok(())
            } else {
                Err(format!(
                    "renomear barragem ainda não é suportado: mantenha o nome «{salvo}». Para \
                     criar outra, rode {COMANDO} e escolha «{OPCAO_NOVA}»"
                ))
            }
        }
        None => {
            let id = id_para_nome(texto, nome);
            if ids_de_barragens(texto).contains(&id) {
                Err(format!(
                    "já existe a barragem «{nome}»; para editá-la, rode {COMANDO} e escolha-a na lista"
                ))
            } else {
                Ok(())
            }
        }
    }
}

pub(crate) fn aplicar(d: &DadosBarragem, base: &str) -> Result<(String, String), String> {
    let nome = lido(d, "nome");
    if nome.is_empty() {
        return Err("informe o nome da barragem".to_owned());
    }
    let terreno = lido(d, "terreno");
    let id = id_para_nome(base, nome);
    let texto_atual = if base.trim().is_empty() {
        CABECALHO
    } else {
        base
    };
    let global_terreno = valor(texto_atual, "superficie.terreno");
    let global_rocha = valor(texto_atual, "superficie.rocha");
    if terreno.is_empty() && global_terreno.is_none() {
        return Err("informe a superfície de terreno".to_owned());
    }
    let cota = lido(d, "cota_crista");
    let perfil = lido(d, "perfil");
    match (cota.is_empty(), perfil.is_empty()) {
        (true, true) => {
            return Err(
                "informe a cota fixa da crista ou o nome do perfil longitudinal".to_owned(),
            );
        }
        (false, false) => {
            return Err(
                "informe apenas a cota fixa OU o perfil longitudinal, não os dois".to_owned(),
            );
        }
        _ => {}
    }

    let mut mudancas: Vec<(String, Option<String>)> = Vec::new();
    // A janela nunca altera `superficie.terreno`/`superficie.rocha` (são do projeto). A única
    // exceção é o projeto novo, sem `superficie.terreno`: aí o terreno digitado vira a global.
    let chave_terreno = format!("barragem.{id}.terreno");
    if global_terreno.is_none() && !terreno.is_empty() {
        mudancas.push(("superficie.terreno".to_owned(), Some(terreno.to_owned())));
        if valor(texto_atual, &chave_terreno).is_some() {
            mudancas.push((chave_terreno, None));
        }
    } else if terreno.is_empty() || global_terreno.as_deref() == Some(terreno) {
        if valor(texto_atual, &chave_terreno).is_some() {
            mudancas.push((chave_terreno, None));
        }
    } else {
        mudancas.push((chave_terreno, Some(terreno.to_owned())));
    }
    let rocha = lido(d, "rocha");
    let chave_rocha = format!("barragem.{id}.rocha");
    if rocha.is_empty() || global_rocha.as_deref() == Some(rocha) {
        if valor(texto_atual, &chave_rocha).is_some() {
            mudancas.push((chave_rocha, None));
        }
    } else {
        mudancas.push((chave_rocha, Some(rocha.to_owned())));
    }
    mudancas.push((format!("barragem.{id}.nome"), Some(nome.to_owned())));

    for (campo, opcional) in [
        ("eixo", true),
        ("cota_crista", true),
        ("perfil", true),
        ("largura_crista", false),
        ("afastamento_crista", true),
        ("talude_montante", false),
        ("talude_jusante", false),
        ("material_casca", false),
        ("espessura_limpeza", true),
        ("faixa_busca", true),
        ("na_max", true),
        ("borda_livre_min", true),
    ] {
        let chave = format!("barragem.{id}.{campo}");
        let v = lido(d, campo);
        if v.is_empty() {
            if !opcional {
                return Err(format!("falta o campo «{}»", rotulo_do_campo(campo)));
            }
            if valor(texto_atual, &chave).is_some() {
                mudancas.push((chave, None));
            }
        } else {
            mudancas.push((chave, Some(v.to_owned())));
        }
    }

    let tr_campos = [
        "trincheira.largura_fundo",
        "trincheira.talude",
        "trincheira.afastamento",
        "trincheira.material",
    ];
    let algum_tr = tr_campos.iter().any(|c| !lido(d, c).is_empty());
    let rocha_efetiva = !rocha.is_empty() || global_rocha.is_some();
    if algum_tr && !rocha_efetiva {
        return Err("trincheira exige informar a superfície de rocha".to_owned());
    }
    for c in tr_campos {
        let chave = format!("barragem.{id}.{c}");
        let v = lido(d, c);
        if !algum_tr || v.is_empty() {
            if valor(texto_atual, &chave).is_some() {
                mudancas.push((chave, None));
            }
        } else {
            mudancas.push((chave, Some(v.to_owned())));
        }
    }

    let tp_campos = [
        "tapete.x_inicio",
        "tapete.x_fim",
        "tapete.espessura",
        "tapete.material",
    ];
    let algum_tp = tp_campos.iter().any(|c| !lido(d, c).is_empty());
    for c in tp_campos {
        let chave = format!("barragem.{id}.{c}");
        let v = lido(d, c);
        if !algum_tp || v.is_empty() {
            if valor(texto_atual, &chave).is_some() {
                mudancas.push((chave, None));
            }
        } else {
            mudancas.push((chave, Some(v.to_owned())));
        }
    }

    for n in 1..=MAX_ZONAS_BARRAGEM {
        let chave = format!("barragem.{id}.zona.{n}");
        if valor(texto_atual, &chave).is_some() {
            mudancas.push((chave, None));
        }
    }
    let zonas_nao_vazias: Vec<&Vec<String>> = d
        .zonas
        .iter()
        .filter(|linha| linha.iter().any(|c| !c.trim().is_empty()))
        .collect();
    if zonas_nao_vazias.len() > MAX_ZONAS_BARRAGEM {
        return Err(format!(
            "máximo de {MAX_ZONAS_BARRAGEM} zonas internas por barragem"
        ));
    }
    for (idx, linha) in zonas_nao_vazias.iter().enumerate() {
        let mut partes = Vec::new();
        for (col_idx, (_, chave_campo)) in COLUNAS_ZONAS.iter().enumerate() {
            let v = linha.get(col_idx).map_or("", |s| s.trim());
            if v.is_empty() {
                if matches!(*chave_campo, "nome" | "afastamento" | "rebaixo_topo") {
                    continue;
                }
                let cab = COLUNAS_ZONAS.get(col_idx).map_or("", |(h, _)| *h);
                return Err(format!("zona {}: falta «{cab}»", idx + 1));
            }
            partes.push(format!("{chave_campo}={v}"));
        }
        mudancas.push((
            format!("barragem.{id}.zona.{}", idx + 1),
            Some(partes.join("; ")),
        ));
    }

    let pares: Vec<(&str, Option<&str>)> = mudancas
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_deref()))
        .collect();
    Ok((id, definir(texto_atual, &pares)))
}

fn valor_da_resposta<'a>(
    mapa: &'a HashMap<String, DialogValue>,
    id: &str,
) -> Option<&'a DialogValue> {
    if let Some(v) = mapa.get(id) {
        return Some(v);
    }
    mapa.values().find_map(|v| match v {
        DialogValue::Fields(interno) => interno.get(id),
        _ => None,
    })
}

fn campo_texto(id: &str, padrao: &str) -> DialogControl {
    DialogControl::Text {
        id: id.to_owned(),
        label: rotulo_do_campo(id).to_owned(),
        default: padrao.to_owned(),
    }
}

fn grupo(id: &str, titulo: &str, controles: Vec<DialogControl>) -> DialogRow {
    DialogRow::single(DialogControl::Fields {
        id: id.to_owned(),
        title: Some(titulo.to_owned()),
        controls: controles,
        collapsed: false,
    })
}

#[derive(Debug)]
struct JanelaBarragem {
    dados: DadosBarragem,
    /// Id da barragem que a janela edita; `None` = barragem nova.
    alvo: Option<String>,
}

impl JanelaBarragem {
    fn dialogo(&self) -> DialogDef {
        let val = |id: &str| self.dados.campos.get(id).cloned().unwrap_or_default();

        let identificacao = vec![
            campo_texto("nome", &val("nome")),
            campo_texto("eixo", &val("eixo")),
            campo_texto("terreno", &val("terreno")),
            campo_texto("rocha", &val("rocha")),
        ];
        let crista = vec![
            campo_texto("cota_crista", &val("cota_crista")),
            campo_texto("perfil", &val("perfil")),
            campo_texto("largura_crista", &val("largura_crista")),
            campo_texto("afastamento_crista", &val("afastamento_crista")),
            campo_texto("talude_montante", &val("talude_montante")),
            campo_texto("talude_jusante", &val("talude_jusante")),
            campo_texto("material_casca", &val("material_casca")),
            campo_texto("espessura_limpeza", &val("espessura_limpeza")),
            campo_texto("faixa_busca", &val("faixa_busca")),
            campo_texto("na_max", &val("na_max")),
            campo_texto("borda_livre_min", &val("borda_livre_min")),
        ];
        let trincheira = vec![
            campo_texto("trincheira.largura_fundo", &val("trincheira.largura_fundo")),
            campo_texto("trincheira.talude", &val("trincheira.talude")),
            campo_texto("trincheira.afastamento", &val("trincheira.afastamento")),
            campo_texto("trincheira.material", &val("trincheira.material")),
        ];
        let tapete = vec![
            campo_texto("tapete.x_inicio", &val("tapete.x_inicio")),
            campo_texto("tapete.x_fim", &val("tapete.x_fim")),
            campo_texto("tapete.espessura", &val("tapete.espessura")),
            campo_texto("tapete.material", &val("tapete.material")),
        ];

        DialogDef::new("TRSul: barragem de aterro")
            .width(1280.0)
            .with_row(DialogRow::single(DialogControl::InfoText {
                text: TEXTO_JANELA.to_owned(),
                align_h: None,
            }))
            .with_row(grupo(
                "identificacao",
                "Identificação e referências",
                identificacao,
            ))
            .with_row(grupo("crista", "Crista, taludes e borda livre", crista))
            .with_row(grupo("trincheira", "Trincheira até a rocha", trincheira))
            .with_row(grupo("tapete", "Tapete drenante", tapete))
            .with_row(DialogRow::single(DialogControl::Table {
                id: ID_ZONAS.to_owned(),
                label: Some("Zonas internas (0 a 8)".to_owned()),
                headers: COLUNAS_ZONAS.iter().map(|(h, _)| (*h).to_owned()).collect(),
                rows: self.dados.zonas.clone(),
                allow_add: true,
                allow_delete: true,
            }))
    }
}

impl InteractiveCommand for JanelaBarragem {
    fn prompt(&self) -> String {
        COMANDO.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(self.dialogo())
    }

    fn on_dialog_response(&mut self, resposta: DialogResponse) -> CommandStep {
        match resposta {
            DialogResponse::Submitted(mapa) => {
                let mut campos = BTreeMap::new();
                for (id, _) in CAMPOS {
                    let v = match valor_da_resposta(&mapa, id) {
                        Some(DialogValue::Text(s)) => s.clone(),
                        _ => String::new(),
                    };
                    campos.insert(id.to_owned(), v);
                }
                let zonas = match mapa.get(ID_ZONAS) {
                    Some(DialogValue::Table(linhas)) => linhas.clone(),
                    _ => Vec::new(),
                };
                let alvo = self.alvo.clone();
                guardar(
                    &PENDENTE_BARRAGEM,
                    Ok((alvo, DadosBarragem { campos, zonas })),
                );
                CommandStep::Dispatch(COMANDO_EXECUTAR.into())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

/// Janela 1 de `TRS_BARRAGEM` quando já há barragens no desenho: escolher qual editar ou criar
/// uma nova. A escolha segue para `TRS_BARRAGEM_ABRIR`.
#[derive(Debug)]
struct JanelaEscolherBarragem {
    /// `(id, nome)` de cada barragem, na ordem do texto do projeto.
    opcoes: Vec<(String, String)>,
}

impl JanelaEscolherBarragem {
    fn def(&self) -> DialogDef {
        let mut lista: Vec<String> = self.opcoes.iter().map(|(_, nome)| nome.clone()).collect();
        lista.push(OPCAO_NOVA.to_owned());
        DialogDef::new("TRSul: barragens do desenho")
            .with_row(DialogRow::single(DialogControl::InfoText {
                text: "Escolha uma barragem para editar ou crie uma nova.".into(),
                align_h: None,
            }))
            .with_row(DialogRow::single(DialogControl::Choice {
                id: "barragem".into(),
                label: "Barragem".into(),
                options: lista,
                default_index: 0,
            }))
    }
}

impl InteractiveCommand for JanelaEscolherBarragem {
    fn prompt(&self) -> String {
        COMANDO.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(self.def())
    }

    fn on_dialog_response(&mut self, resposta: DialogResponse) -> CommandStep {
        let DialogResponse::Submitted(valores) = resposta else {
            return CommandStep::Cancel;
        };
        let idx = match valores.get("barragem") {
            Some(DialogValue::Choice { index, .. }) => *index,
            _ => 0,
        };
        // Índice depois da última barragem é a opção «(nova barragem)»: sem alvo.
        let alvo = self.opcoes.get(idx).map(|(id, _)| id.clone());
        guardar(&PENDENTE_ABRIR_BARRAGEM, Ok(alvo));
        CommandStep::Dispatch(COMANDO_ABRIR.into())
    }
}

pub(crate) fn carimbo_barragem(
    classe: &str,
    nome: &str,
    estaca: Option<f64>,
) -> ExtendedDataRecord {
    let mut reg = ExtendedDataRecord::new(APP_XDATA);
    reg.add_value(XDataValue::String(classe.into()));
    reg.add_value(XDataValue::Integer16(1));
    reg.add_value(XDataValue::String(nome.into()));
    if let Some(m) = estaca {
        reg.add_value(XDataValue::String(fixo(m, 3)));
    }
    reg
}

fn v3(p: [f64; 3]) -> Vector3 {
    Vector3::new(p[0], p[1], p[2])
}

fn entidade_barragem(peca: &PecaBarragem) -> EntityType {
    let mut entidade = match &peca.forma {
        Forma::Poli3d(pontos) => {
            let v: Vec<Vector3> = pontos.iter().map(|p| v3(*p)).collect();
            EntityType::Polyline3D(Polyline3D::from_points(v))
        }
        Forma::Linha(a, b) => EntityType::Line(Line::from_points(v3(*a), v3(*b))),
        Forma::Texto {
            ponto,
            altura,
            rotacao,
            valor,
        } => {
            let mut texto = Text::with_value(valor.as_str(), v3(*ponto));
            texto.height = *altura;
            texto.rotation = *rotacao;
            EntityType::Text(texto)
        }
        Forma::Poli2d { .. } | Forma::Face(_) | Forma::Hachura(_) => {
            EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::ZERO))
        }
    };
    entidade.common_mut().layer = peca.camada.into();
    entidade
        .common_mut()
        .extended_data
        .add_record(carimbo_barragem(peca.classe, &peca.nome, peca.estaca));
    entidade
}

fn pertence_a_barragem(host: &dyn HostApi, handle: Handle, nome: &str) -> bool {
    let Some(reg) = host.read_record(handle, APP_XDATA) else {
        return false;
    };
    let classe_ok = matches!(
        reg.values.first(),
        Some(XDataValue::String(c)) if CLASSES_BARRAGEM.contains(&c.as_str())
    );
    let nome_ok = matches!(
        reg.values.get(2),
        Some(XDataValue::String(n)) if n == nome
    );
    classe_ok && nome_ok
}

fn gravar_e_desenhar(
    host: &mut dyn HostApi,
    texto: &str,
    desenho: Option<(&str, &[PecaBarragem])>,
) -> Result<usize, String> {
    host.begin_undo_group(ROTULO_DESFAZER);
    let mut mudou = false;
    let resultado = gravar_e_desenhar_no_grupo(host, texto, desenho, &mut mudou);
    host.end_undo_group();
    if resultado.is_ok() || mudou {
        host.set_dirty();
    }
    resultado
}

fn gravar_e_desenhar_no_grupo(
    host: &mut dyn HostApi,
    texto: &str,
    desenho: Option<(&str, &[PecaBarragem])>,
    mudou: &mut bool,
) -> Result<usize, String> {
    gravar_texto(host, texto)
        .map_err(|m| format!("não foi possível gravar a barragem no desenho: {m}"))?;
    *mudou = true;

    let Some((nome, pecas)) = desenho else {
        return Ok(0);
    };

    let velhos: Vec<Handle> = host
        .document()
        .entities()
        .map(|e| e.common().handle)
        .filter(|h| pertence_a_barragem(host, *h, nome))
        .collect();
    for lote in velhos.chunks(LOTE) {
        let total = lote.len();
        let apagadas = host.remove_entities(lote.to_vec());
        if apagadas.len() != total || apagadas.iter().any(|ok| !*ok) {
            return Err(format!(
                "não foi possível apagar as entidades anteriores da barragem «{nome}» \
                 (camada travada?)"
            ));
        }
    }

    let config = LayerConfig {
        name: CAMADA_BARRAGEM.into(),
        off: Some(false),
        ..Default::default()
    };
    let _ = host.add_layer(config);

    let mut restante: Vec<EntityType> = pecas.iter().map(entidade_barragem).collect();
    let mut criadas: Vec<Handle> = Vec::new();
    while !restante.is_empty() {
        let cauda = restante.split_off(restante.len().min(LOTE));
        let lote = std::mem::replace(&mut restante, cauda);
        let esperado = lote.len();
        let handles = host.add_entities(lote);
        let mut recusadas = esperado.saturating_sub(handles.len());
        for handle in handles {
            if handle.is_null() {
                recusadas += 1;
            } else {
                criadas.push(handle);
            }
        }
        if recusadas > 0 {
            let _ = host.remove_entities(criadas);
            return Err(format!(
                "o desenho não aceitou {recusadas} entidades da barragem «{nome}»; \
                 as desta rodada foram apagadas: rode de novo ou desfaça"
            ));
        }
    }
    Ok(criadas.len())
}

/// Comando `TRS_BARRAGEM`: sem barragem no desenho, abre a janela direta; com barragens, abre a
/// lista para escolher qual editar ou criar uma nova.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    avisar_aecc(host, COMANDO);
    let texto = match texto_do_desenho(host) {
        Ok(t) => t.unwrap_or_default(),
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let ids = ids_de_barragens(&texto);
    if ids.is_empty() {
        host.start_interactive(Box::new(JanelaBarragem {
            dados: padroes(&texto, None),
            alvo: None,
        }));
        return;
    }
    let opcoes: Vec<(String, String)> = ids.into_iter().zip(nomes_no_texto(&texto)).collect();
    host.start_interactive(Box::new(JanelaEscolherBarragem { opcoes }));
}

/// Comando interno `TRS_BARRAGEM_ABRIR`: abre a janela de parâmetros da barragem escolhida na
/// lista (`padroes`) ou de uma barragem nova (`padroes_nova`).
pub(crate) fn abrir(host: &mut dyn HostApi) {
    let pendente = match tirar(&PENDENTE_ABRIR_BARRAGEM) {
        Ok(p) => p,
        Err(()) => {
            host.push_error(&format!(
                "{COMANDO}: estado interno envenenado; repita o comando"
            ));
            return;
        }
    };
    let alvo = match pendente {
        None => {
            host.push_error(&format!("{COMANDO_ABRIR} é interno; use {COMANDO}"));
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
        Some((_, Ok(alvo))) => alvo,
    };
    let texto = match texto_do_desenho(host) {
        Ok(t) => t.unwrap_or_default(),
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let dados = match &alvo {
        Some(id) => padroes(&texto, Some(id)),
        None => padroes_nova(&texto),
    };
    host.start_interactive(Box::new(JanelaBarragem { dados, alvo }));
}

/// Comando interno `TRS_BARRAGEM_EXECUTAR`.
pub(crate) fn executar(host: &mut dyn HostApi) {
    let pendente = match tirar(&PENDENTE_BARRAGEM) {
        Ok(p) => p,
        Err(()) => {
            host.push_error(&format!(
                "{COMANDO}: estado interno envenenado; repita o comando"
            ));
            return;
        }
    };
    let (alvo, dados) = match pendente {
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
        Some((_, Ok(par))) => par,
    };
    let texto = match texto_do_desenho(host) {
        Ok(t) => t.unwrap_or_default(),
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    if let Err(motivo) = conferir_alvo(&texto, alvo.as_deref(), lido(&dados, "nome")) {
        host.push_error(&format!("{COMANDO}: {motivo}"));
        return;
    }
    executar_com(host, dados);
}

/// Valida, calcula a planta da barragem em fio separado com pulso e grava/desenha.
pub(crate) fn executar_com(host: &mut dyn HostApi, dados: DadosBarragem) {
    avisar_aecc(host, COMANDO);
    let base = match texto_do_desenho(host) {
        Ok(t) => t.unwrap_or_else(|| crate::projeto::base_inicial_do_desenho(host, COMANDO)),
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let (id, texto) = match aplicar(&dados, &base) {
        Ok(r) => r,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let avisos_conferencia = match conferir_rascunho(&texto) {
        Ok(a) => a,
        Err(erro) => {
            host.push_error(&format!("{COMANDO}: dados inválidos: {erro}"));
            return;
        }
    };

    let preparada = match preparar_barragem(host, Some(&texto), Some(&id)) {
        Ok(lido) => lido,
        Err(motivo) => {
            if let Err(erro_grav) = gravar_e_desenhar(host, &texto, None) {
                host.push_error(&format!("{COMANDO}: {erro_grav}"));
                return;
            }
            host.push_info("Barragem gravada no projeto do desenho. Salve o desenho para guardar.");
            avisos(host, &avisos_conferencia);
            host.push_info(&format!(
                "aviso: planta da barragem não calculada: {motivo}"
            ));
            return;
        }
    };

    let avisos_proj = preparada.avisos;
    let para_o_fio = preparada.projeto;
    let comp = para_o_fio.comprimento_estaca;
    let fonte = preparada.fonte;
    let nome_eixo = preparada.nome_eixo;
    let nome_perfil = preparada.nome_perfil;
    let id_fio = id.clone();
    let resposta = com_pulso(host, "calculando a barragem", move || {
        let entrada = entrada_obra_da_fonte(
            &para_o_fio,
            &fonte,
            nome_eixo.as_deref(),
            nome_perfil.as_deref(),
        )?;
        let calc = corredor_barragem_do_projeto_com(&para_o_fio, Some(&id_fio), &entrada)?;
        let pecas = pecas_da_planta(&calc, para_o_fio.comprimento_estaca);
        Ok::<(CorredorBarragemDoProjeto, Vec<PecaBarragem>), ErroCli>((calc, pecas))
    });

    let (calc, pecas) = match resposta {
        None => {
            avisos(host, &avisos_conferencia);
            host.push_error(&format!("{COMANDO}: o cálculo falhou sem resposta"));
            return;
        }
        Some(Ok(r)) => r,
        Some(Err(erro)) => {
            if let Err(erro_grav) = gravar_e_desenhar(host, &texto, None) {
                host.push_error(&format!("{COMANDO}: {erro_grav}"));
                return;
            }
            avisos(host, &avisos_proj);
            avisos(host, &erro.avisos);
            host.push_error(&format!("{COMANDO}: {}", erro.mensagem));
            return;
        }
    };

    let n_entidades = match gravar_e_desenhar(host, &texto, Some((&calc.nome, &pecas))) {
        Ok(n) => n,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };

    let mut todos_avisos = avisos_proj;
    todos_avisos.extend(calc.avisos);
    avisos(host, &todos_avisos);
    let trecho = match (
        calc.corredor.secoes().first(),
        calc.corredor.secoes().last(),
    ) {
        (Some(a), Some(b)) => format!(
            "{} a {}",
            estaca_texto(a.estaca, comp),
            estaca_texto(b.estaca, comp)
        ),
        _ => String::from("-"),
    };
    let n_sec = calc.corredor.secoes().len();
    let max_area = calc
        .corredor
        .secoes()
        .iter()
        .map(|s| s.secao.area_aterro_total())
        .fold(0.0_f64, f64::max);
    host.push_info(&format!(
        "Barragem «{}» ({trecho}, {n_sec} seções, área máx. {} m²): {n_entidades} entidades em \
         {CAMADA_BARRAGEM}. Salve o desenho para guardar.",
        calc.nome,
        fixo(max_area, 3)
    ));
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use crate::comandos;
    use crate::teste_host::{FakeHost, host_com_projeto};

    fn dados_exemplo(nome: &str) -> DadosBarragem {
        let mut campos = BTreeMap::new();
        campos.insert("nome".to_owned(), nome.to_owned());
        campos.insert("terreno".to_owned(), "TERRENO".to_owned());
        campos.insert("cota_crista".to_owned(), "15".to_owned());
        campos.insert("largura_crista".to_owned(), "6".to_owned());
        campos.insert("talude_montante".to_owned(), "2".to_owned());
        campos.insert("talude_jusante".to_owned(), "1,5".to_owned());
        campos.insert("material_casca".to_owned(), "enrocamento".to_owned());
        DadosBarragem {
            campos,
            zonas: Vec::new(),
        }
    }

    #[test]
    fn gravar_e_desenhar_planta_barragem_em_trs_barragem() {
        let mut host = host_com_projeto("20", "");

        executar_com(&mut host, dados_exemplo("Barragem A"));
        assert!(host.erros.is_empty(), "erros inesperados: {:?}", host.erros);
        let na_camada = host
            .doc
            .entities()
            .filter(|e| e.common().layer == CAMADA_BARRAGEM)
            .count();
        assert!(na_camada > 0, "esperava entidades em {CAMADA_BARRAGEM}");
        let texto = texto_do_desenho(&host).unwrap().unwrap();
        assert!(texto.contains("barragem.barragem_a.nome = Barragem A"));
    }

    #[test]
    fn fonte_desenho_planta_secoes_e_volumes_com_crista_fixa_sem_perfil_e_erro_se_faltar_objeto() {
        use ocs_plugin_api::host::document::classes::civil::create::{
            add_alignment, add_tin_surface_from_triangles,
        };
        use ocs_plugin_api::host::document::types::{Vector2, Vector3};

        let mut h = crate::teste_host::FakeHost::default();
        let vertices = [
            Vector3::new(-50.0, -50.0, 10.0),
            Vector3::new(150.0, -50.0, 10.0),
            Vector3::new(150.0, 50.0, 10.0),
            Vector3::new(-50.0, 50.0, 10.0),
        ];
        add_tin_surface_from_triangles(
            &mut h.doc,
            "TERRENO",
            &vertices,
            &[[0, 1, 2], [0, 2, 3]],
            &[false, false],
            None,
        )
        .unwrap();
        add_alignment(
            &mut h.doc,
            "Eixo Barragem",
            &[Vector2::new(0.0, 0.0), Vector2::new(100.0, 0.0)],
            None,
        )
        .unwrap();
        // Sem perfil longitudinal no desenho: crista fixa não pode exigir perfil de canal.
        gravar_texto(
            &mut h,
            "fonte = desenho\nsuperficie.terreno = TERRENO\nestacas.intervalo = 50\n",
        )
        .unwrap();

        let mut dados = dados_exemplo("Barragem Nativa");
        dados
            .campos
            .insert("eixo".to_owned(), "Eixo Barragem".to_owned());
        executar_com(&mut h, dados);
        assert!(h.erros.is_empty(), "erros: {:?}", h.erros);
        assert!(
            h.doc
                .entities()
                .any(|e| e.common().layer == CAMADA_BARRAGEM),
            "esperava entidades em {CAMADA_BARRAGEM}"
        );

        // TRS_BARRAGEMSECOES com fonte = desenho.
        crate::barragem_secoes::executar_para(&mut h, Some("Barragem Nativa".to_owned()));
        assert!(h.erros.is_empty(), "secoes: {:?}", h.erros);
        assert!(
            h.doc
                .entities()
                .any(|e| e.common().layer == crate::desenho_barragem::CAMADA_BARRAGEM_SECOES),
            "esperava seções da barragem"
        );

        // TRS_BARRAGEMVOLUMES com fonte = desenho.
        crate::barragem_volumes::executar_para(&mut h, Some("Barragem Nativa".to_owned()));
        assert!(h.erros.is_empty(), "volumes: {:?}", h.erros);
        assert!(
            h.paineis
                .iter()
                .any(|p| p.id == crate::barragem_volumes::PAINEL_VOLUMES_BARRAGEM),
            "esperava painel da barragem"
        );

        // Erro claro quando o objeto nativo (ex.: perfil ausente quando crista usa perfil) falta.
        h.erros.clear();
        let mut sem_perfil = dados_exemplo("Barragem Perfil");
        sem_perfil
            .campos
            .insert("eixo".to_owned(), "Eixo Barragem".to_owned());
        sem_perfil.campos.remove("cota_crista");
        sem_perfil
            .campos
            .insert("perfil".to_owned(), "Perfil Ausente".to_owned());
        executar_com(&mut h, sem_perfil);
        assert!(
            h.infos
                .iter()
                .any(|i| i.contains("o perfil «Perfil Ausente» não está no desenho")),
            "{:?}",
            h.infos
        );
        crate::barragem_volumes::executar_para(&mut h, Some("Barragem Perfil".to_owned()));
        assert!(
            h.erros
                .iter()
                .any(|e| e.contains("o perfil «Perfil Ausente» não está no desenho")),
            "{:?}",
            h.erros
        );
    }

    #[test]
    fn sem_projeto_com_uma_superficie_avisa_com_o_comando_da_barragem() {
        use ocs_plugin_api::host::document::classes::civil::create::add_tin_surface_from_triangles;
        use ocs_plugin_api::host::document::types::Vector3;

        let mut h = crate::teste_host::FakeHost::default();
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
        executar_com(&mut h, padroes("", None));
        assert!(
            h.infos.contains(
                &"aviso: TRS_BARRAGEM: fonte = desenho automática (terreno «Terreno», eixo «—», perfil «—»)"
                    .to_owned()
            ),
            "{:?}",
            h.infos
        );
    }

    const BASE_COM_SUPERFICIES: &str =
        "landxml = t.xml\nsuperficie.terreno = TOPOGRAFIA\nsuperficie.rocha = Rocha\n";

    fn dados_com(nome: &str, terreno: &str, rocha: &str) -> DadosBarragem {
        let mut d = dados_exemplo(nome);
        d.campos.insert("terreno".to_owned(), terreno.to_owned());
        d.campos.insert("rocha".to_owned(), rocha.to_owned());
        d
    }

    #[test]
    fn janela_barragem_nao_altera_superficies_do_projeto() {
        let (id, texto) = aplicar(
            &dados_com("Barragem A", "OUTRO", "ROCHA2"),
            BASE_COM_SUPERFICIES,
        )
        .unwrap();
        assert_eq!(
            valor(&texto, "superficie.terreno").as_deref(),
            Some("TOPOGRAFIA")
        );
        assert_eq!(valor(&texto, "superficie.rocha").as_deref(), Some("Rocha"));
        assert_eq!(
            valor(&texto, &format!("barragem.{id}.terreno")).as_deref(),
            Some("OUTRO")
        );
        assert_eq!(
            valor(&texto, &format!("barragem.{id}.rocha")).as_deref(),
            Some("ROCHA2")
        );
        assert!(conferir_rascunho(&texto).is_ok());
    }

    #[test]
    fn janela_barragem_rocha_vazia_nao_apaga_global() {
        let (id, texto) = aplicar(
            &dados_com("Barragem A", "TOPOGRAFIA", ""),
            BASE_COM_SUPERFICIES,
        )
        .unwrap();
        assert_eq!(valor(&texto, "superficie.rocha").as_deref(), Some("Rocha"));
        assert!(valor(&texto, &format!("barragem.{id}.rocha")).is_none());
        assert!(valor(&texto, &format!("barragem.{id}.terreno")).is_none());
    }

    #[test]
    fn janela_barragem_rocha_igual_a_global_nao_cria_chave() {
        let (id, texto) = aplicar(
            &dados_com("Barragem A", "TOPOGRAFIA", "Rocha"),
            BASE_COM_SUPERFICIES,
        )
        .unwrap();
        assert_eq!(valor(&texto, "superficie.rocha").as_deref(), Some("Rocha"));
        assert!(valor(&texto, &format!("barragem.{id}.rocha")).is_none());
        assert!(valor(&texto, &format!("barragem.{id}.terreno")).is_none());
    }

    #[test]
    fn janela_barragem_projeto_novo_grava_terreno_global() {
        let (id, texto) = aplicar(&dados_com("Barragem A", "T1", ""), "").unwrap();
        assert_eq!(valor(&texto, "superficie.terreno").as_deref(), Some("T1"));
        assert!(valor(&texto, &format!("barragem.{id}.terreno")).is_none());
    }

    #[test]
    fn janela_barragem_terreno_vazio_com_global_usa_a_do_projeto() {
        let (id, texto) =
            aplicar(&dados_com("Barragem A", "", "Rocha"), BASE_COM_SUPERFICIES).unwrap();
        assert_eq!(
            valor(&texto, "superficie.terreno").as_deref(),
            Some("TOPOGRAFIA")
        );
        assert!(valor(&texto, &format!("barragem.{id}.terreno")).is_none());
        // Projeto novo sem terreno digitado continua sendo erro.
        assert!(aplicar(&dados_com("Barragem A", "", ""), "").is_err());
    }

    #[test]
    fn padroes_mostra_superficie_propria() {
        let texto = "superficie.terreno = TOPOGRAFIA\nsuperficie.rocha = Rocha\n\
            barragem.barragem_a.nome = Barragem A\nbarragem.barragem_a.terreno = OUTRO\n";
        let p = padroes(texto, None);
        assert_eq!(p.campos.get("terreno").map(String::as_str), Some("OUTRO"));
        assert_eq!(p.campos.get("rocha").map(String::as_str), Some("Rocha"));
    }

    #[test]
    fn trincheira_com_rocha_so_global_e_aceita() {
        let mut d = dados_com("Barragem A", "TOPOGRAFIA", "");
        d.campos
            .insert("trincheira.largura_fundo".to_owned(), "3".to_owned());
        d.campos
            .insert("trincheira.talude".to_owned(), "2".to_owned());
        d.campos
            .insert("trincheira.afastamento".to_owned(), "0".to_owned());
        d.campos
            .insert("trincheira.material".to_owned(), "argila".to_owned());
        assert!(aplicar(&d, BASE_COM_SUPERFICIES).is_ok());
        // Sem rocha alguma (nem global) continua sendo erro.
        assert!(aplicar(&d, "landxml = t.xml\nsuperficie.terreno = TOPOGRAFIA\n").is_err());
    }

    #[test]
    fn preparar_barragem_usa_terreno_proprio_da_barragem() {
        use ocs_plugin_api::host::document::classes::civil::create::{
            add_alignment, add_tin_surface_from_triangles,
        };
        use ocs_plugin_api::host::document::types::{Vector2, Vector3};

        let mut h = crate::teste_host::FakeHost::default();
        let vertices = [
            Vector3::new(-50.0, -50.0, 10.0),
            Vector3::new(150.0, -50.0, 10.0),
            Vector3::new(150.0, 50.0, 10.0),
            Vector3::new(-50.0, 50.0, 10.0),
        ];
        add_tin_surface_from_triangles(
            &mut h.doc,
            "TERRENO",
            &vertices,
            &[[0, 1, 2], [0, 2, 3]],
            &[false, false],
            None,
        )
        .unwrap();
        add_alignment(
            &mut h.doc,
            "Eixo Barragem",
            &[Vector2::new(0.0, 0.0), Vector2::new(100.0, 0.0)],
            None,
        )
        .unwrap();
        // A global (TERRENO) existe no desenho; a própria da barragem não. Se a própria for
        // ignorada, a preparação passaria: o erro prova que `preparar_barragem` a usou.
        let texto = "fonte = desenho\nsuperficie.terreno = TERRENO\nestacas.intervalo = 50\n\
            barragem.bp.nome = Barragem P\nbarragem.bp.eixo = Eixo Barragem\n\
            barragem.bp.terreno = NAO_EXISTE\nbarragem.bp.cota_crista = 15\n\
            barragem.bp.largura_crista = 6\nbarragem.bp.talude_montante = 2\n\
            barragem.bp.talude_jusante = 1.5\nbarragem.bp.material_casca = enrocamento\n";
        match crate::projeto_calculo::preparar_barragem(&h, Some(texto), Some("bp")) {
            Ok(_) => panic!("a superfície própria NAO_EXISTE deveria ser usada e falhar"),
            Err(motivo) => assert!(motivo.contains("NAO_EXISTE"), "{motivo}"),
        }
    }

    // ---- Escolha da barragem (TRS_BARRAGEM -> lista -> TRS_BARRAGEM_ABRIR) ----

    /// Os testes da escolha usam os `static` pendentes: um de cada vez.
    static TRAVA_ESTADO: Mutex<()> = Mutex::new(());

    fn trava() -> std::sync::MutexGuard<'static, ()> {
        TRAVA_ESTADO.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn dados_de(nome: &str, cota: &str, talude: &str, casca: &str) -> DadosBarragem {
        let mut campos = BTreeMap::new();
        campos.insert("nome".to_owned(), nome.to_owned());
        campos.insert("terreno".to_owned(), "TERRENO".to_owned());
        campos.insert("cota_crista".to_owned(), cota.to_owned());
        campos.insert("largura_crista".to_owned(), "6".to_owned());
        campos.insert("talude_montante".to_owned(), talude.to_owned());
        campos.insert("talude_jusante".to_owned(), "1,5".to_owned());
        campos.insert("material_casca".to_owned(), casca.to_owned());
        DadosBarragem {
            campos,
            zonas: Vec::new(),
        }
    }

    /// Projeto com duas barragens: A (cota 15, talude 2, enrocamento) e B (cota 20, talude 3, argila).
    fn texto_com_a_e_b() -> String {
        let (_, t1) = aplicar(&dados_de("Barragem A", "15", "2", "enrocamento"), "").unwrap();
        let (_, t2) = aplicar(&dados_de("Barragem B", "20", "3", "argila"), &t1).unwrap();
        t2
    }

    fn host_com(texto: &str) -> FakeHost {
        let mut host = FakeHost::default();
        gravar_texto(&mut host, texto).unwrap();
        host
    }

    fn dialogo_da_janela(host: &FakeHost) -> DialogDef {
        host.janela_aberta.as_ref().unwrap().modal_dialog().unwrap()
    }

    fn responde(host: &mut FakeHost, mapa: HashMap<String, DialogValue>) -> CommandStep {
        host.janela_aberta
            .as_mut()
            .unwrap()
            .on_dialog_response(DialogResponse::Submitted(mapa))
    }

    /// Padrão de um campo `Text` da janela, procurando dentro dos grupos `Fields`.
    fn padrao_texto(def: &DialogDef, campo: &str) -> Option<String> {
        fn busca(controles: &[DialogControl], campo: &str) -> Option<String> {
            controles.iter().find_map(|c| match c {
                DialogControl::Text { id, default, .. } if id.as_str() == campo => {
                    Some(default.clone())
                }
                DialogControl::Fields {
                    controls: filhos, ..
                } => busca(filhos, campo),
                _ => None,
            })
        }
        def.rows
            .iter()
            .find_map(|linha| busca(&linha.controls, campo))
    }

    fn zonas_da_janela(def: &DialogDef) -> Vec<Vec<String>> {
        def.rows
            .iter()
            .flat_map(|linha| linha.controls.iter())
            .find_map(|c| match c {
                DialogControl::Table { rows, .. } => Some(rows.clone()),
                _ => None,
            })
            .unwrap_or_default()
    }

    /// Resposta "padrão" da janela: cada `Text` com o padrão, grupos `Fields` aninhados e a tabela.
    fn resposta_da_janela(def: &DialogDef) -> HashMap<String, DialogValue> {
        fn preenche(controles: &[DialogControl], saida: &mut HashMap<String, DialogValue>) {
            for c in controles {
                match c {
                    DialogControl::Text { id, default, .. } => {
                        saida.insert(id.clone(), DialogValue::Text(default.clone()));
                    }
                    DialogControl::Fields { id, controls, .. } => {
                        let mut interno = HashMap::new();
                        preenche(controls, &mut interno);
                        saida.insert(id.clone(), DialogValue::Fields(interno));
                    }
                    DialogControl::Table { id, rows, .. } => {
                        saida.insert(id.clone(), DialogValue::Table(rows.clone()));
                    }
                    _ => {}
                }
            }
        }
        let mut mapa = HashMap::new();
        for linha in &def.rows {
            preenche(&linha.controls, &mut mapa);
        }
        mapa
    }

    /// Troca o texto de um campo que está dentro de um grupo `Fields` da resposta.
    fn troca_campo(mapa: &mut HashMap<String, DialogValue>, campo: &str, novo: &str) {
        for valor_grupo in mapa.values_mut() {
            if let DialogValue::Fields(interno) = valor_grupo
                && interno.contains_key(campo)
            {
                interno.insert(campo.to_owned(), DialogValue::Text(novo.to_owned()));
            }
        }
    }

    /// `TRS_BARRAGEM` com barragens, escolhe o índice da lista e roda `TRS_BARRAGEM_ABRIR`.
    fn escolhe_na_lista(host: &mut FakeHost, indice: usize) {
        despachar(host);
        let mut mapa = HashMap::new();
        mapa.insert(
            "barragem".to_owned(),
            DialogValue::Choice {
                index: indice,
                text: String::new(),
            },
        );
        assert!(matches!(
            responde(host, mapa),
            CommandStep::Dispatch(ref c) if c == COMANDO_ABRIR
        ));
        abrir(host);
    }

    #[test]
    fn b_escolha_abre_segunda() {
        let _g = trava();
        let mut host = host_com(&texto_com_a_e_b());
        despachar(&mut host);
        let opcoes = dialogo_da_janela(&host)
            .rows
            .iter()
            .flat_map(|linha| linha.controls.iter())
            .find_map(|c| match c {
                DialogControl::Choice { options, .. } => Some(options.clone()),
                _ => None,
            })
            .unwrap_or_default();
        assert_eq!(opcoes, vec!["Barragem A", "Barragem B", "(nova barragem)"]);

        escolhe_na_lista(&mut host, 1);
        let def = dialogo_da_janela(&host);
        assert_eq!(padrao_texto(&def, "nome").as_deref(), Some("Barragem B"));
        assert_eq!(padrao_texto(&def, "cota_crista").as_deref(), Some("20"));

        // A resposta da janela leva o id da barragem escolhida até o pendente.
        assert!(matches!(
            responde(&mut host, resposta_da_janela(&def)),
            CommandStep::Dispatch(ref c) if c == COMANDO_EXECUTAR
        ));
        let Some((_, Ok((alvo, _)))) = tirar(&PENDENTE_BARRAGEM).unwrap() else {
            panic!("sem pedido pendente");
        };
        assert_eq!(alvo.as_deref(), Some("barragem_b"));
    }

    #[test]
    fn b_editar_segunda_preserva_primeira() {
        let _g = trava();
        let mut host = host_com(&texto_com_a_e_b());
        escolhe_na_lista(&mut host, 1);
        let mut mapa = resposta_da_janela(&dialogo_da_janela(&host));
        troca_campo(&mut mapa, "cota_crista", "21");
        assert!(matches!(
            responde(&mut host, mapa),
            CommandStep::Dispatch(ref c) if c == COMANDO_EXECUTAR
        ));
        executar(&mut host);

        let texto = texto_do_desenho(&host).unwrap().unwrap_or_default();
        assert_eq!(
            valor(&texto, "barragem.barragem_b.cota_crista").as_deref(),
            Some("21")
        );
        assert_eq!(
            valor(&texto, "barragem.barragem_a.cota_crista").as_deref(),
            Some("15")
        );
        assert_eq!(
            valor(&texto, "barragem.barragem_a.talude_montante").as_deref(),
            Some("2")
        );
        assert_eq!(
            valor(&texto, "barragem.barragem_a.material_casca").as_deref(),
            Some("enrocamento")
        );
    }

    #[test]
    fn b_nova() {
        let _g = trava();
        let mut host = host_com(&texto_com_a_e_b());
        escolhe_na_lista(&mut host, 2);
        let def = dialogo_da_janela(&host);
        assert_eq!(padrao_texto(&def, "nome").as_deref(), Some("Barragem 3"));
        assert_eq!(padrao_texto(&def, "cota_crista").as_deref(), Some(""));
        assert!(zonas_da_janela(&def).is_empty());
        assert!(matches!(
            responde(&mut host, resposta_da_janela(&def)),
            CommandStep::Dispatch(ref c) if c == COMANDO_EXECUTAR
        ));
        let Some((_, Ok((alvo, _)))) = tirar(&PENDENTE_BARRAGEM).unwrap() else {
            panic!("sem pedido pendente");
        };
        assert_eq!(alvo, None);
    }

    #[test]
    fn b_nova_com_nome_existente() {
        let _g = trava();
        let texto = texto_com_a_e_b();
        let mut host = host_com(&texto);
        escolhe_na_lista(&mut host, 2);
        let mut mapa = resposta_da_janela(&dialogo_da_janela(&host));
        troca_campo(&mut mapa, "nome", "Barragem A");
        assert!(matches!(
            responde(&mut host, mapa),
            CommandStep::Dispatch(ref c) if c == COMANDO_EXECUTAR
        ));
        executar(&mut host);
        assert!(
            host.erros
                .iter()
                .any(|e| e.contains("já existe a barragem «Barragem A»")),
            "{:?}",
            host.erros
        );
        assert_eq!(texto_do_desenho(&host).unwrap().unwrap_or_default(), texto);
    }

    #[test]
    fn b_renomear_nao_grava() {
        let _g = trava();
        let texto = texto_com_a_e_b();
        for novo in ["Barragem A", "X"] {
            let mut host = host_com(&texto);
            escolhe_na_lista(&mut host, 1);
            let mut mapa = resposta_da_janela(&dialogo_da_janela(&host));
            troca_campo(&mut mapa, "nome", novo);
            assert!(matches!(
                responde(&mut host, mapa),
                CommandStep::Dispatch(ref c) if c == COMANDO_EXECUTAR
            ));
            executar(&mut host);
            assert!(
                host.erros.iter().any(|e| {
                    e.contains("renomear barragem ainda não é suportado")
                        && e.contains("mantenha o nome «Barragem B»")
                        && e.contains("escolha «(nova barragem)»")
                }),
                "{novo}: {:?}",
                host.erros
            );
            assert_eq!(texto_do_desenho(&host).unwrap().unwrap_or_default(), texto);
        }
    }

    #[test]
    fn b_sem_barragem_abre_janela_direta() {
        let _g = trava();
        let mut host = FakeHost::default();
        despachar(&mut host);
        let def = dialogo_da_janela(&host);
        assert_eq!(def.title, "TRSul: barragem de aterro");
        assert!(matches!(
            responde(&mut host, resposta_da_janela(&def)),
            CommandStep::Dispatch(ref c) if c == COMANDO_EXECUTAR
        ));
        let Some((_, Ok((alvo, _)))) = tirar(&PENDENTE_BARRAGEM).unwrap() else {
            panic!("sem pedido pendente");
        };
        assert_eq!(alvo, None);
    }

    #[test]
    fn b_pendente_vencido() {
        let _g = trava();
        let antigo = Instant::now()
            .checked_sub(std::time::Duration::from_secs(60))
            .unwrap();
        *PENDENTE_ABRIR_BARRAGEM.lock().unwrap() = Some((antigo, Ok(None)));
        let mut host = FakeHost::default();
        abrir(&mut host);
        assert!(
            host.erros.iter().any(|e| e.contains("a escolha venceu")),
            "{:?}",
            host.erros
        );
        assert_eq!(host.janelas, 0);
    }

    #[test]
    fn b_abrir_sem_pedido_e_interno() {
        let _g = trava();
        let _ = tirar(&PENDENTE_ABRIR_BARRAGEM);
        let mut host = FakeHost::default();
        assert!(comandos::despachar(&mut host, COMANDO_ABRIR));
        assert!(
            host.erros.iter().any(|e| e.contains("é interno")),
            "{:?}",
            host.erros
        );
        assert_eq!(host.janelas, 0);
    }

    /// Opções da lista de escolha (o `Choice` da janela).
    fn opcoes_da_lista(def: &DialogDef) -> Vec<String> {
        def.rows
            .iter()
            .flat_map(|linha| linha.controls.iter())
            .find_map(|c| match c {
                DialogControl::Choice { options, .. } => Some(options.clone()),
                _ => None,
            })
            .unwrap_or_default()
    }

    #[test]
    fn b_uma_barragem_abre_lista() {
        let _g = trava();
        let (_, texto) = aplicar(&dados_de("Barragem A", "15", "2", "enrocamento"), "").unwrap();
        let mut host = host_com(&texto);
        despachar(&mut host);
        assert_eq!(
            opcoes_da_lista(&dialogo_da_janela(&host)),
            vec!["Barragem A", "(nova barragem)"]
        );
        escolhe_na_lista(&mut host, 0);
        let mut mapa = resposta_da_janela(&dialogo_da_janela(&host));
        troca_campo(&mut mapa, "cota_crista", "16");
        assert!(matches!(
            responde(&mut host, mapa),
            CommandStep::Dispatch(ref c) if c == COMANDO_EXECUTAR
        ));
        executar(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let texto = texto_do_desenho(&host).unwrap().unwrap_or_default();
        assert_eq!(
            valor(&texto, "barragem.barragem_a.cota_crista").as_deref(),
            Some("16")
        );
    }

    #[test]
    fn b_cancelar_lista() {
        let _g = trava();
        let _ = tirar(&PENDENTE_ABRIR_BARRAGEM);
        let mut host = host_com(&texto_com_a_e_b());
        despachar(&mut host);
        let resposta = host
            .janela_aberta
            .as_mut()
            .unwrap()
            .on_dialog_response(DialogResponse::Cancelled);
        assert!(matches!(resposta, CommandStep::Cancel));
        assert!(matches!(tirar(&PENDENTE_ABRIR_BARRAGEM), Ok(None)));
    }

    #[test]
    fn b_editar_nome_vazio() {
        let _g = trava();
        let texto = texto_com_a_e_b();
        let mut host = host_com(&texto);
        escolhe_na_lista(&mut host, 1);
        let mut mapa = resposta_da_janela(&dialogo_da_janela(&host));
        troca_campo(&mut mapa, "nome", "");
        assert!(matches!(
            responde(&mut host, mapa),
            CommandStep::Dispatch(ref c) if c == COMANDO_EXECUTAR
        ));
        executar(&mut host);
        assert!(
            host.erros
                .iter()
                .any(|e| e.contains("informe o nome da barragem")),
            "{:?}",
            host.erros
        );
        assert!(
            host.erros.iter().all(|e| !e.contains("renomear")),
            "{:?}",
            host.erros
        );
        assert_eq!(texto_do_desenho(&host).unwrap().unwrap_or_default(), texto);
    }
}

//! Comando `TRS_ENSECADEIRA`: janela de parâmetros da ensecadeira, gravação no XRecord `PROJETO`,
//! cálculo do corredor em fio separado com pulso e desenho da planta na camada `TRS-ENSECADEIRA`.
//!
//! `TRS_ENSECADEIRA` só guarda o pedido (com validade [`crate::projeto::VALIDADE_PEDIDO`]) e
//! despacha o comando interno `TRS_ENSECADEIRA_EXECUTAR`, respeitando o teto de 10 s do diálogo.
//! A gravação no projeto, a limpeza das entidades anteriores daquela ensecadeira e o desenho da
//! planta rodam dentro de um único grupo de desfazer (`begin_undo_group`).

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::time::Instant;

use civil_cli::formato::fixo;
use civil_cli::projeto::conferir_rascunho;
use civil_cli::{
    CorredorEnsecadeiraDoProjeto, ErroCli, corredor_ensecadeira_do_projeto_com, estaca_texto,
};
use civil_secao::MAX_ZONAS_ENSECADEIRA;
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue};
use ocs_plugin_api::host::document::entities::{Line, Polyline3D, Text};
use ocs_plugin_api::host::document::types::Vector3;
use ocs_plugin_api::host::{
    CommandStep, EntityType, ExtendedDataRecord, Handle, HostApi, InteractiveCommand, LayerConfig,
    XDataValue,
};

use crate::canal::avisos;
use crate::canal_escrita::APP_XDATA;
use crate::desenho_canal::Forma;
use crate::desenho_ensecadeira::{
    CAMADA_ENSECADEIRA, CLASSES_ENSECADEIRA, PecaEnsecadeira, pecas_da_planta,
};
use crate::importar_landxml::{Guarda, avisar_aecc, guardar, tirar};
use crate::projeto::{gravar_texto, texto_do_desenho, vencido};
use crate::projeto_calculo::{entrada_obra_da_ensecadeira, preparar_ensecadeira};
use crate::projeto_texto::{definir, valor};
use crate::pulso::com_pulso;

/// Comando do usuário.
pub(crate) const COMANDO: &str = "TRS_ENSECADEIRA";
/// Comando interno que grava o projeto, calcula o corredor e desenha a planta.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_ENSECADEIRA_EXECUTAR";

/// Rótulo do grupo de desfazer único (gravação + limpeza + desenho).
const ROTULO_DESFAZER: &str = "TRSul: ensecadeira";
/// Id da tabela de zonas internas na resposta do diálogo.
const ID_ZONAS: &str = "ensecadeira.zonas";
/// Entidades por lote em `add_entities` / `remove_entities`.
const LOTE: usize = 5000;

/// Texto de ajuda exibido no topo da janela.
const TEXTO_JANELA: &str = "Parâmetros da ensecadeira (aterro zoneado). Informe cota fixa da \
    crista OU nome do perfil longitudinal. Talude = H por V (0 na zona = face vertical). Vírgula \
    ou ponto decimal. Várias ensecadeiras podem coexistir no mesmo desenho usando nomes distintos. \
    Zonas internas: 0 a 8 linhas em ordem de prioridade (a 1ª ganha onde houver sobreposição).";

/// Campos de texto da janela: `(id, rótulo)`.
pub(crate) const CAMPOS: [(&str, &str); 17] = [
    ("nome", "Nome da ensecadeira"),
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
    ("trincheira.largura_fundo", "Largura do fundo (m)"),
    ("trincheira.talude", "Talude das paredes (H por V)"),
    (
        "trincheira.afastamento",
        "Afastamento do centro (m, vazio = 0)",
    ),
    ("trincheira.material", "Material de preenchimento"),
];

/// Colunas da tabela de zonas: `(cabeçalho, campo no texto do projeto)`.
pub(crate) const COLUNAS_ZONAS: [(&str, &str); 7] = [
    ("Nome", "nome"),
    ("Material", "material"),
    ("Afastamento (m)", "afastamento"),
    ("Largura do topo (m)", "largura_topo"),
    ("Rebaixo do topo (m)", "rebaixo_topo"),
    ("Talude montante (H/V)", "talude_montante"),
    ("Talude jusante (H/V)", "talude_jusante"),
];

/// Pedido capturado pela janela `TRS_ENSECADEIRA`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct DadosEnsecadeira {
    /// Texto de cada campo de [`CAMPOS`], por id.
    pub(crate) campos: BTreeMap<String, String>,
    /// Linhas da tabela de zonas (cada linha tem até `COLUNAS_ZONAS.len()` células).
    pub(crate) zonas: Vec<Vec<String>>,
}

/// Pedido guardado pela janela, aguardando `TRS_ENSECADEIRA_EXECUTAR`.
static PENDENTE_ENSECADEIRA: Guarda<DadosEnsecadeira> = Mutex::new(None);

fn lido<'a>(d: &'a DadosEnsecadeira, id: &str) -> &'a str {
    d.campos.get(id).map_or("", |v| v.trim())
}

fn rotulo_do_campo(id: &str) -> &'static str {
    CAMPOS
        .iter()
        .find(|(i, _)| *i == id)
        .map_or("", |(_, r)| *r)
}

fn cabecalho_zona(i: usize) -> &'static str {
    COLUNAS_ZONAS.get(i).map_or("", |(h, _)| *h)
}

/// Lista os `<id>` distintos encontrados em chaves `ensecadeira.<id>.*`, na ordem de aparição.
pub(crate) fn ids_de_ensecadeiras(texto: &str) -> Vec<String> {
    let mut ids = Vec::new();
    for linha in texto.split('\n') {
        let t = linha.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let Some((chave, _)) = t.split_once('=') else {
            continue;
        };
        let Some(resto) = chave.trim().strip_prefix("ensecadeira.") else {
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

/// Converte um nome livre em identificador ASCII seguro para chaves `ensecadeira.<id>.*`.
pub(crate) fn slug_do_nome(nome: &str) -> String {
    let mut out = String::new();
    let mut ultimo_sep = false;
    for ch in nome.chars() {
        let mapped = match ch {
            'á' | 'à' | 'â' | 'ã' | 'Á' | 'À' | 'Â' | 'Ã' => Some('a'),
            'é' | 'ê' | 'É' | 'Ê' => Some('e'),
            'í' | 'Í' => Some('i'),
            'ó' | 'ô' | 'õ' | 'Ó' | 'Ô' | 'Õ' => Some('o'),
            'ú' | 'ü' | 'Ú' | 'Ü' => Some('u'),
            'ç' | 'Ç' => Some('c'),
            c if c.is_ascii_alphanumeric() => Some(c.to_ascii_lowercase()),
            _ => None,
        };
        match mapped {
            Some(c) => {
                out.push(c);
                ultimo_sep = false;
            }
            None if !out.is_empty() && !ultimo_sep => {
                out.push('_');
                ultimo_sep = true;
            }
            None => {}
        }
    }
    let limpo = out.trim_matches('_');
    if limpo.is_empty() {
        "principal".to_owned()
    } else {
        limpo.to_owned()
    }
}

/// Resolve o `<id>` no texto do projeto para uma ensecadeira com `nome`.
///
/// Reaproveita o `<id>` existente quando já há uma ensecadeira com o mesmo `nome` ou `id`;
/// caso contrário gera um slug único sem colidir com outros `<id>` existentes.
pub(crate) fn id_para_nome(texto_atual: &str, nome: &str) -> String {
    let existentes = ids_de_ensecadeiras(texto_atual);
    for id in &existentes {
        let nome_salvo =
            valor(texto_atual, &format!("ensecadeira.{id}.nome")).unwrap_or_else(|| id.clone());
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

/// Converte o texto de `ensecadeira.<id>.zona.N` em células da tabela.
fn celulas_da_zona(texto: &str) -> Vec<String> {
    let mut celulas = vec![String::new(); COLUNAS_ZONAS.len()];
    for parte in texto.split(';') {
        let Some((campo, v)) = parte.split_once('=') else {
            continue;
        };
        let campo = campo.trim();
        if let Some(pos) = COLUNAS_ZONAS.iter().position(|(_, c)| *c == campo)
            && let Some(cel) = celulas.get_mut(pos)
        {
            *cel = v.trim().to_owned();
        }
    }
    celulas
}

/// Pré-preenche a janela a partir do texto do projeto no desenho.
///
/// Quando `alvo` é `None`, usa a primeira ensecadeira existente no projeto (se houver).
pub(crate) fn padroes(texto: &str, alvo: Option<&str>) -> DadosEnsecadeira {
    let mut campos: BTreeMap<String, String> = CAMPOS
        .iter()
        .map(|(id, _)| ((*id).to_owned(), String::new()))
        .collect();
    if let Some(t) = valor(texto, "superficie.terreno") {
        campos.insert("terreno".to_owned(), t);
    }
    if let Some(r) = valor(texto, "superficie.rocha") {
        campos.insert("rocha".to_owned(), r);
    }

    let ids = ids_de_ensecadeiras(texto);
    let escolhido = match alvo {
        Some(a) => ids.iter().find(|id| {
            let n =
                valor(texto, &format!("ensecadeira.{id}.nome")).unwrap_or_else(|| (*id).clone());
            *id == a || n == a
        }),
        None => ids.first(),
    };

    let mut zonas = Vec::new();
    if let Some(id) = escolhido {
        let nome_salvo =
            valor(texto, &format!("ensecadeira.{id}.nome")).unwrap_or_else(|| id.clone());
        campos.insert("nome".to_owned(), nome_salvo);
        for campo in [
            "eixo",
            "cota_crista",
            "perfil",
            "largura_crista",
            "afastamento_crista",
            "talude_montante",
            "talude_jusante",
            "material_casca",
            "espessura_limpeza",
            "faixa_busca",
            "trincheira.largura_fundo",
            "trincheira.talude",
            "trincheira.afastamento",
            "trincheira.material",
        ] {
            if let Some(v) = valor(texto, &format!("ensecadeira.{id}.{campo}")) {
                campos.insert(campo.to_owned(), v);
            }
        }
        // Superfícies próprias da ensecadeira substituem as do projeto só neste campo.
        for campo in ["terreno", "rocha"] {
            if let Some(v) = valor(texto, &format!("ensecadeira.{id}.{campo}")) {
                campos.insert(campo.to_owned(), v);
            }
        }
        for n in 1..=MAX_ZONAS_ENSECADEIRA {
            if let Some(v) = valor(texto, &format!("ensecadeira.{id}.zona.{n}")) {
                zonas.push(celulas_da_zona(&v));
            }
        }
    }

    DadosEnsecadeira { campos, zonas }
}

/// Converte uma linha da tabela de zonas para o formato `campo=valor; ...`.
///
/// Devolve `Ok(None)` quando todas as células estão vazias.
pub(crate) fn valor_da_zona(numero: usize, celulas: &[String]) -> Result<Option<String>, String> {
    let cel: Vec<String> = (0..COLUNAS_ZONAS.len())
        .map(|i| {
            celulas
                .get(i)
                .map_or_else(String::new, |c| c.trim().to_owned())
        })
        .collect();
    if cel.iter().all(String::is_empty) {
        return Ok(None);
    }
    for (i, c) in cel.iter().enumerate() {
        if c.contains(';') || c.contains('=') || c.chars().any(char::is_control) {
            return Err(format!(
                "zona {numero}: a célula «{}» contém caractere inválido (`;`, `=` ou controle)",
                cabecalho_zona(i)
            ));
        }
    }
    for (i, (_, chave)) in COLUNAS_ZONAS.iter().enumerate() {
        if cel.get(i).is_none_or(String::is_empty) {
            return Err(format!(
                "zona {numero}: preencha «{}» (`{chave}`)",
                cabecalho_zona(i)
            ));
        }
    }
    let partes: Vec<String> = COLUNAS_ZONAS
        .iter()
        .enumerate()
        .map(|(i, (_, campo))| format!("{campo}={}", cel.get(i).map_or("", String::as_str)))
        .collect();
    Ok(Some(partes.join("; ")))
}

/// Valida os dados da janela e devolve `(id, mudancas)` para aplicar ao texto do projeto.
///
/// Preserva o canal e todas as outras ensecadeiras já definidas no projeto.
/// Lista de alterações `(chave, Some(valor) | None)` para o `projeto.txt`.
pub(crate) type Mudancas = Vec<(String, Option<String>)>;

pub(crate) fn mudancas(
    d: &DadosEnsecadeira,
    texto_atual: &str,
) -> Result<(String, Mudancas), String> {
    for (id, rotulo) in CAMPOS {
        if lido(d, id).chars().any(char::is_control) {
            return Err(format!("o campo «{rotulo}» tem caractere inválido"));
        }
    }

    for obrigatorio in [
        "nome",
        "largura_crista",
        "talude_montante",
        "talude_jusante",
        "material_casca",
    ] {
        if lido(d, obrigatorio).is_empty() {
            return Err(format!("preencha «{}»", rotulo_do_campo(obrigatorio)));
        }
    }

    let cota = lido(d, "cota_crista");
    let perfil = lido(d, "perfil");
    match (cota.is_empty(), perfil.is_empty()) {
        (true, true) => {
            return Err(
                "informe «Cota fixa da crista (m)» ou «Perfil longitudinal da crista (ou cota fixa)»"
                    .to_owned(),
            );
        }
        (false, false) => {
            return Err(
                "informe apenas cota fixa da crista ou perfil longitudinal, não os dois".to_owned(),
            );
        }
        _ => {}
    }

    let mut zonas_ativas = Vec::new();
    for (i, linha) in d.zonas.iter().enumerate() {
        if let Some(v) = valor_da_zona(i + 1, linha)? {
            zonas_ativas.push(v);
        }
    }
    if zonas_ativas.len() > MAX_ZONAS_ENSECADEIRA {
        return Err(format!(
            "no máximo {MAX_ZONAS_ENSECADEIRA} zonas internas por ensecadeira"
        ));
    }

    let tr_larg = lido(d, "trincheira.largura_fundo");
    let tr_tal = lido(d, "trincheira.talude");
    let tr_afast = lido(d, "trincheira.afastamento");
    let tr_mat = lido(d, "trincheira.material");
    let tem_trincheira =
        !tr_larg.is_empty() || !tr_tal.is_empty() || !tr_afast.is_empty() || !tr_mat.is_empty();
    if tem_trincheira {
        if tr_larg.is_empty() {
            return Err("trincheira: preencha «Largura do fundo (m)»".to_owned());
        }
        if tr_tal.is_empty() {
            return Err("trincheira: preencha «Talude das paredes (H por V)»".to_owned());
        }
        if tr_mat.is_empty() {
            return Err("trincheira: preencha «Material de preenchimento»".to_owned());
        }
    }

    let nome = lido(d, "nome");
    let id = id_para_nome(texto_atual, nome);
    let chave = |campo: &str| format!("ensecadeira.{id}.{campo}");
    let opcional = |campo_id: &str| -> Option<String> {
        let v = lido(d, campo_id);
        (!v.is_empty()).then(|| v.to_owned())
    };

    // As superfícies do projeto (`superficie.terreno`/`superficie.rocha`) não são alteradas
    // pela janela, salvo no projeto novo, sem superfície de terreno: aí o terreno digitado
    // vira a global, como antes.
    let global_terreno = valor(texto_atual, "superficie.terreno");
    let global_rocha = valor(texto_atual, "superficie.rocha");
    let mut saida: Vec<(String, Option<String>)> = Vec::new();
    let terreno = opcional("terreno");
    match (&global_terreno, &terreno) {
        (None, Some(t)) => {
            saida.push(("superficie.terreno".to_owned(), Some(t.clone())));
            saida.push((chave("terreno"), None));
        }
        _ => {
            let proprio = match &terreno {
                Some(t) if Some(t) != global_terreno.as_ref() => Some(t.clone()),
                _ => None,
            };
            saida.push((chave("terreno"), proprio));
        }
    }
    let rocha = opcional("rocha");
    let rocha_propria = match &rocha {
        Some(r) if Some(r) != global_rocha.as_ref() => Some(r.clone()),
        _ => None,
    };
    saida.push((chave("rocha"), rocha_propria));

    saida.push((chave("nome"), Some(nome.to_owned())));
    saida.push((chave("eixo"), opcional("eixo")));
    saida.push((chave("cota_crista"), opcional("cota_crista")));
    saida.push((chave("perfil"), opcional("perfil")));
    saida.push((chave("largura_crista"), opcional("largura_crista")));
    saida.push((chave("afastamento_crista"), opcional("afastamento_crista")));
    saida.push((chave("talude_montante"), opcional("talude_montante")));
    saida.push((chave("talude_jusante"), opcional("talude_jusante")));
    saida.push((chave("material_casca"), opcional("material_casca")));
    saida.push((chave("espessura_limpeza"), opcional("espessura_limpeza")));
    saida.push((chave("faixa_busca"), opcional("faixa_busca")));

    if tem_trincheira {
        saida.push((chave("trincheira.largura_fundo"), Some(tr_larg.to_owned())));
        saida.push((chave("trincheira.talude"), Some(tr_tal.to_owned())));
        saida.push((
            chave("trincheira.afastamento"),
            Some(if tr_afast.is_empty() {
                "0".to_owned()
            } else {
                tr_afast.to_owned()
            }),
        ));
        saida.push((chave("trincheira.material"), Some(tr_mat.to_owned())));
    } else {
        saida.push((chave("trincheira.largura_fundo"), None));
        saida.push((chave("trincheira.talude"), None));
        saida.push((chave("trincheira.afastamento"), None));
        saida.push((chave("trincheira.material"), None));
    }

    for n in 1..=MAX_ZONAS_ENSECADEIRA {
        let k = chave(&format!("zona.{n}"));
        if valor(texto_atual, &k).is_some() {
            saida.push((k, None));
        }
    }
    for (i, v) in zonas_ativas.into_iter().enumerate() {
        saida.push((chave(&format!("zona.{}", i + 1)), Some(v)));
    }

    Ok((id, saida))
}

/// Aplica os dados da janela ao texto do projeto e devolve `(id, novo_texto)`.
pub(crate) fn aplicar(d: &DadosEnsecadeira, texto_atual: &str) -> Result<(String, String), String> {
    let (id, mudancas) = mudancas(d, texto_atual)?;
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

/// Monta [`DadosEnsecadeira`] a partir da resposta da janela.
pub(crate) fn dados_da_resposta(
    mapa: &HashMap<String, DialogValue>,
) -> Result<DadosEnsecadeira, String> {
    let mut campos = BTreeMap::new();
    for (id, _) in CAMPOS {
        let v = match valor_da_resposta(mapa, id) {
            Some(DialogValue::Text(s)) => s.clone(),
            _ => String::new(),
        };
        campos.insert(id.to_owned(), v);
    }
    let zonas = match mapa.get(ID_ZONAS) {
        Some(DialogValue::Table(linhas)) => linhas.clone(),
        _ => {
            return Err(
                "a janela não devolveu a tabela de zonas; rode TRS_ENSECADEIRA de novo".to_owned(),
            );
        }
    };
    Ok(DadosEnsecadeira { campos, zonas })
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

/// Janela interativa `TRS_ENSECADEIRA`.
#[derive(Debug)]
pub(crate) struct JanelaEnsecadeira {
    /// Valores iniciais da janela.
    pub(crate) dados: DadosEnsecadeira,
}

impl JanelaEnsecadeira {
    fn dialogo(&self) -> DialogDef {
        let d = &self.dados;
        let val = |id: &str| d.campos.get(id).cloned().unwrap_or_default();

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
        ];
        let trincheira = vec![
            campo_texto("trincheira.largura_fundo", &val("trincheira.largura_fundo")),
            campo_texto("trincheira.talude", &val("trincheira.talude")),
            campo_texto("trincheira.afastamento", &val("trincheira.afastamento")),
            campo_texto("trincheira.material", &val("trincheira.material")),
        ];

        DialogDef::new("TRSul: ensecadeira")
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
            .with_row(grupo("crista", "Crista e contorno externo", crista))
            .with_row(grupo(
                "trincheira",
                "Trincheira até a rocha (tudo vazio = sem trincheira)",
                trincheira,
            ))
            .with_row(DialogRow::single(DialogControl::Table {
                id: ID_ZONAS.to_owned(),
                label: Some("Zonas internas (0 a 8, em ordem de prioridade)".to_owned()),
                headers: COLUNAS_ZONAS.iter().map(|(h, _)| (*h).to_owned()).collect(),
                rows: d.zonas.clone(),
                allow_add: true,
                allow_delete: true,
            }))
    }
}

impl InteractiveCommand for JanelaEnsecadeira {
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
                guardar(&PENDENTE_ENSECADEIRA, dados_da_resposta(&mapa));
                CommandStep::Dispatch(COMANDO_EXECUTAR.into())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

/// Carimbo XDATA `TRSUL_CIVIL` da ensecadeira:
/// `[String(classe), Integer16(1), String(nome)]` e opcionalmente `[String(estaca)]`.
pub(crate) fn carimbo_ensecadeira(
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

fn entidade_ensecadeira(peca: &PecaEnsecadeira) -> EntityType {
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
        // A planta da ensecadeira só produz Poli3d, Linha e Texto.
        Forma::Poli2d { .. } | Forma::Face(_) | Forma::Hachura(_) => {
            EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::ZERO))
        }
    };
    entidade.common_mut().layer = peca.camada.into();
    entidade
        .common_mut()
        .extended_data
        .add_record(carimbo_ensecadeira(peca.classe, &peca.nome, peca.estaca));
    entidade
}

/// `true` se a entidade tem carimbo `TRSUL_CIVIL` de uma classe `ENSECADEIRA_*` e pertence à
/// ensecadeira `nome`.
fn pertence_a_ensecadeira(host: &dyn HostApi, handle: Handle, nome: &str) -> bool {
    let Some(reg) = host.read_record(handle, APP_XDATA) else {
        return false;
    };
    let classe_ok = matches!(
        reg.values.first(),
        Some(XDataValue::String(c)) if CLASSES_ENSECADEIRA.contains(&c.as_str())
    );
    let nome_ok = matches!(
        reg.values.get(2),
        Some(XDataValue::String(n)) if n == nome
    );
    classe_ok && nome_ok
}

/// Executa gravação no XRecord, limpeza seletiva e desenho dentro de um único grupo de desfazer.
fn gravar_e_desenhar(
    host: &mut dyn HostApi,
    texto: &str,
    desenho: Option<(&str, &[PecaEnsecadeira])>,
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
    desenho: Option<(&str, &[PecaEnsecadeira])>,
    mudou: &mut bool,
) -> Result<usize, String> {
    gravar_texto(host, texto)
        .map_err(|m| format!("não foi possível gravar a ensecadeira no desenho: {m}"))?;
    *mudou = true;

    let Some((nome, pecas)) = desenho else {
        return Ok(0);
    };

    let velhos: Vec<Handle> = host
        .document()
        .entities()
        .map(|e| e.common().handle)
        .filter(|h| pertence_a_ensecadeira(host, *h, nome))
        .collect();
    for lote in velhos.chunks(LOTE) {
        let total = lote.len();
        let apagadas = host.remove_entities(lote.to_vec());
        if apagadas.len() != total || apagadas.iter().any(|ok| !*ok) {
            return Err(format!(
                "não foi possível apagar as entidades anteriores da ensecadeira «{nome}» \
                 (camada travada?)"
            ));
        }
    }

    let config = LayerConfig {
        name: CAMADA_ENSECADEIRA.into(),
        off: Some(false),
        ..Default::default()
    };
    let _ = host.add_layer(config);

    let mut restante: Vec<EntityType> = pecas.iter().map(entidade_ensecadeira).collect();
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
                "o desenho não aceitou {recusadas} entidades da ensecadeira «{nome}»; \
                 as desta rodada foram apagadas: rode de novo ou desfaça"
            ));
        }
    }
    Ok(criadas.len())
}

/// Comando `TRS_ENSECADEIRA`: recusa AECC, lê o projeto e abre a janela pré-preenchida.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    avisar_aecc(host, COMANDO);
    let texto = match texto_do_desenho(host) {
        Ok(t) => t.unwrap_or_default(),
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    host.start_interactive(Box::new(JanelaEnsecadeira {
        dados: padroes(&texto, None),
    }));
}

/// Comando interno `TRS_ENSECADEIRA_EXECUTAR`: consome o pedido guardado e chama [`executar_com`].
pub(crate) fn executar(host: &mut dyn HostApi) {
    let pendente = match tirar(&PENDENTE_ENSECADEIRA) {
        Ok(p) => p,
        Err(()) => {
            host.push_error(&format!(
                "{COMANDO}: estado interno envenenado; repita o comando"
            ));
            return;
        }
    };
    let dados = match pendente {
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
        Some((_, Ok(dados))) => dados,
    };
    executar_com(host, dados);
}

/// Valida, calcula a planta da ensecadeira em fio separado com pulso e grava/desenha em um único
/// grupo de desfazer.
pub(crate) fn executar_com(host: &mut dyn HostApi, dados: DadosEnsecadeira) {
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

    let preparada = match preparar_ensecadeira(host, Some(&texto), Some(&id)) {
        Ok(lido) => lido,
        Err(motivo) => {
            if let Err(erro_grav) = gravar_e_desenhar(host, &texto, None) {
                host.push_error(&format!("{COMANDO}: {erro_grav}"));
                return;
            }
            host.push_info(
                "Ensecadeira gravada no projeto do desenho. Salve o desenho para guardar.",
            );
            avisos(host, &avisos_conferencia);
            host.push_info(&format!(
                "aviso: planta da ensecadeira não calculada: {motivo}"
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
    let alvo = id.clone();
    let calculado = com_pulso(host, "calculando a ensecadeira", move || {
        let entrada = entrada_obra_da_ensecadeira(
            &para_o_fio,
            &alvo,
            &fonte,
            nome_eixo.as_deref(),
            nome_perfil.as_deref(),
        )?;
        let corredor = corredor_ensecadeira_do_projeto_com(&para_o_fio, Some(&alvo), &entrada)?;
        let pecas = pecas_da_planta(&corredor, para_o_fio.comprimento_estaca);
        Ok::<(CorredorEnsecadeiraDoProjeto, Vec<PecaEnsecadeira>), ErroCli>((corredor, pecas))
    });

    let (corredor, pecas) = match calculado {
        None => {
            avisos(host, &avisos_conferencia);
            host.push_error(&format!("{COMANDO}: o cálculo falhou sem resposta"));
            return;
        }
        Some(Err(erro)) => {
            avisos(host, &avisos_conferencia);
            avisos(host, &avisos_proj);
            avisos(host, &erro.avisos);
            host.push_error(&format!("{COMANDO}: {}", erro.mensagem));
            return;
        }
        Some(Ok(r)) => r,
    };

    let mut todos = avisos_proj;
    for a in &corredor.avisos {
        if !todos.contains(a) {
            todos.push(a.clone());
        }
    }
    for a in &avisos_conferencia {
        if !todos.contains(a) {
            todos.push(a.clone());
        }
    }

    let desenhadas = match gravar_e_desenhar(host, &texto, Some((&corredor.nome, &pecas))) {
        Ok(n) => n,
        Err(motivo) => {
            avisos(host, &todos);
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };

    avisos(host, &todos);
    let secoes = corredor.corredor.secoes();
    let (ini, fim) = match (secoes.first(), secoes.last()) {
        (Some(a), Some(b)) => (estaca_texto(a.estaca, comp), estaca_texto(b.estaca, comp)),
        _ => (String::new(), String::new()),
    };
    host.push_info(&format!(
        "{COMANDO}: ensecadeira «{}» gravada e desenhada na camada {CAMADA_ENSECADEIRA} \
         ({} seções de {ini} a {fim}, {desenhadas} entidades)",
        corredor.nome,
        secoes.len()
    ));
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use crate::desenho_ensecadeira::{CLASSE_CRISTA, CLASSE_ESTACA, CLASSE_PE, CLASSE_ROTULO};
    use crate::teste_host::{FakeHost, host_com_projeto, marcar};
    use ocs_plugin_api::host::document::entities::{
        EntityCommon, ExtendedEntity, ExtendedEntityData, RegisteredClassEntityData,
    };

    const EXEMPLO: &str = include_str!("../../civil_cli/exemplos/projeto-exemplo.txt");

    fn dados_basicos(nome: &str, cota: &str) -> DadosEnsecadeira {
        let mut campos = BTreeMap::new();
        campos.insert("nome".to_owned(), nome.to_owned());
        campos.insert("eixo".to_owned(), String::new());
        campos.insert("terreno".to_owned(), "TERRENO".to_owned());
        campos.insert("rocha".to_owned(), String::new());
        campos.insert("cota_crista".to_owned(), cota.to_owned());
        campos.insert("perfil".to_owned(), String::new());
        campos.insert("largura_crista".to_owned(), "6".to_owned());
        campos.insert("afastamento_crista".to_owned(), "0".to_owned());
        campos.insert("talude_montante".to_owned(), "2".to_owned());
        campos.insert("talude_jusante".to_owned(), "1,5".to_owned());
        campos.insert("material_casca".to_owned(), "enrocamento".to_owned());
        campos.insert("espessura_limpeza".to_owned(), "0".to_owned());
        campos.insert("faixa_busca".to_owned(), "100".to_owned());
        campos.insert("trincheira.largura_fundo".to_owned(), String::new());
        campos.insert("trincheira.talude".to_owned(), String::new());
        campos.insert("trincheira.afastamento".to_owned(), String::new());
        campos.insert("trincheira.material".to_owned(), String::new());
        DadosEnsecadeira {
            campos,
            zonas: Vec::new(),
        }
    }

    fn contar_da_ensecadeira(host: &FakeHost, nome: &str, classe: Option<&str>) -> usize {
        host.doc
            .entities()
            .filter(|e| {
                let Some(reg) = host.read_record(e.common().handle, APP_XDATA) else {
                    return false;
                };
                let nome_ok = matches!(reg.values.get(2), Some(XDataValue::String(n)) if n == nome);
                let classe_ok = match (classe, reg.values.first()) {
                    (Some(alvo), Some(XDataValue::String(c))) => c == alvo,
                    (None, Some(XDataValue::String(c))) => {
                        CLASSES_ENSECADEIRA.contains(&c.as_str())
                    }
                    _ => false,
                };
                nome_ok && classe_ok
            })
            .count()
    }

    #[test]
    fn ida_e_volta_janela_chaves_com_zonas_e_trincheira() {
        let mut d = dados_basicos("Ensecadeira Montante", "10");
        d.campos.insert("rocha".to_owned(), "ROCHA".to_owned());
        d.campos
            .insert("espessura_limpeza".to_owned(), "0,5".to_owned());
        d.campos
            .insert("trincheira.largura_fundo".to_owned(), "3".to_owned());
        d.campos
            .insert("trincheira.talude".to_owned(), "1".to_owned());
        d.campos
            .insert("trincheira.afastamento".to_owned(), "0".to_owned());
        d.campos
            .insert("trincheira.material".to_owned(), "argila".to_owned());
        d.zonas = vec![vec![
            "nucleo".to_owned(),
            "argila".to_owned(),
            "0".to_owned(),
            "3".to_owned(),
            "0".to_owned(),
            "0,5".to_owned(),
            "0,5".to_owned(),
        ]];

        let (id, texto) = aplicar(&d, EXEMPLO).unwrap();
        assert_eq!(id, "ensecadeira_montante");
        conferir_rascunho(&texto).unwrap();

        // Canal do exemplo continua intacto.
        assert_eq!(valor(&texto, "secao.largura_fundo").as_deref(), Some("6"));

        // Ida e volta pré-preenche todos os campos e zonas.
        let volta = padroes(&texto, Some("Ensecadeira Montante"));
        assert_eq!(volta.campos["nome"], "Ensecadeira Montante");
        assert_eq!(volta.campos["cota_crista"], "10");
        assert_eq!(volta.campos["largura_crista"], "6");
        assert_eq!(volta.campos["trincheira.material"], "argila");
        assert_eq!(volta.zonas.len(), 1);
        assert_eq!(volta.zonas[0][0], "nucleo");
        assert_eq!(volta.zonas[0][1], "argila");
    }

    #[test]
    fn multiplas_ensecadeiras_coexistem_sem_corromper_canal() {
        let d1 = dados_basicos("Montante", "10");
        let (id1, t1) = aplicar(&d1, EXEMPLO).unwrap();
        let d2 = dados_basicos("Jusante", "8,5");
        let (id2, t2) = aplicar(&d2, &t1).unwrap();
        assert_ne!(id1, id2);
        conferir_rascunho(&t2).unwrap();

        assert_eq!(valor(&t2, "secao.largura_fundo").as_deref(), Some("6"));
        assert_eq!(
            valor(&t2, &format!("ensecadeira.{id1}.cota_crista")).as_deref(),
            Some("10")
        );
        assert_eq!(
            valor(&t2, &format!("ensecadeira.{id2}.cota_crista")).as_deref(),
            Some("8,5")
        );

        // Atualizar a primeira não mexe na segunda.
        let d1_novo = dados_basicos("Montante", "11");
        let (id1_rep, t3) = aplicar(&d1_novo, &t2).unwrap();
        assert_eq!(id1_rep, id1);
        assert_eq!(
            valor(&t3, &format!("ensecadeira.{id1}.cota_crista")).as_deref(),
            Some("11")
        );
        assert_eq!(
            valor(&t3, &format!("ensecadeira.{id2}.cota_crista")).as_deref(),
            Some("8,5")
        );
    }

    #[test]
    fn validacoes_da_janela_recusam_entradas_invalidas() {
        let mut sem_crista = dados_basicos("Montante", "");
        sem_crista.campos.insert("perfil".to_owned(), String::new());
        assert!(aplicar(&sem_crista, "").is_err());

        let mut duas_cristas = dados_basicos("Montante", "10");
        duas_cristas
            .campos
            .insert("perfil".to_owned(), "Perfil".to_owned());
        assert!(aplicar(&duas_cristas, "").is_err());

        let mut muitas_zonas = dados_basicos("Montante", "10");
        let linha = vec![
            "z".to_owned(),
            "argila".to_owned(),
            "0".to_owned(),
            "2".to_owned(),
            "0".to_owned(),
            "0,5".to_owned(),
            "0,5".to_owned(),
        ];
        muitas_zonas.zonas = vec![linha; MAX_ZONAS_ENSECADEIRA + 1];
        assert!(aplicar(&muitas_zonas, "").is_err());
    }

    #[test]
    fn interno_sem_pedido_responde_e_nao_altera_desenho() {
        let mut h = FakeHost::default();
        executar(&mut h);
        assert_eq!(
            h.erros,
            vec!["TRS_ENSECADEIRA_EXECUTAR é interno; use TRS_ENSECADEIRA".to_owned()]
        );
        assert!(h.eventos.is_empty());
    }

    #[test]
    fn fluxo_completo_grava_desenha_em_um_unico_undo_e_isola_por_nome() {
        let mut h = host_com_projeto("50", "");
        h.cria_camadas = true;
        // Entidade prévia do canal não pode ser apagada.
        let canal_pe = marcar(&mut h, "CANAL_PE");
        h.eventos.clear();

        // 1) Desenha ensecadeira "Montante" (cota 15 sobre terreno 10 do plano.xml).
        let montante = dados_basicos("Montante", "15");
        executar_com(&mut h, montante.clone());
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert!(h.sujo);
        assert!(
            h.camadas.contains(&(CAMADA_ENSECADEIRA.to_owned(), false)),
            "{:?}",
            h.camadas
        );
        // Exatamente um grupo de desfazer englobando XRecord + limpeza + desenho.
        assert_eq!(
            h.eventos
                .iter()
                .filter(|e| *e == "begin:TRSul: ensecadeira")
                .count(),
            1,
            "{:?}",
            h.eventos
        );
        assert_eq!(
            h.eventos.iter().filter(|e| *e == "end").count(),
            1,
            "{:?}",
            h.eventos
        );
        assert_eq!(
            contar_da_ensecadeira(&h, "Montante", Some(CLASSE_CRISTA)),
            2
        );
        assert_eq!(contar_da_ensecadeira(&h, "Montante", Some(CLASSE_PE)), 2);
        assert_eq!(
            contar_da_ensecadeira(&h, "Montante", Some(CLASSE_ESTACA)),
            3
        );
        assert_eq!(
            contar_da_ensecadeira(&h, "Montante", Some(CLASSE_ROTULO)),
            3
        );
        assert!(h.doc.entities().any(|e| e.common().handle == canal_pe));

        // 2) Desenha segunda ensecadeira "Jusante": "Montante" e o canal permanecem intactos.
        let jusante = dados_basicos("Jusante", "14");
        executar_com(&mut h, jusante);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert_eq!(contar_da_ensecadeira(&h, "Montante", None), 10);
        assert_eq!(contar_da_ensecadeira(&h, "Jusante", None), 10);
        assert!(h.doc.entities().any(|e| e.common().handle == canal_pe));

        // 3) Redesenhar "Montante" apaga apenas as 10 entidades antigas de "Montante", sem duplicar
        //    nem apagar "Jusante" ou o canal.
        let montante_v2 = dados_basicos("Montante", "16");
        executar_com(&mut h, montante_v2);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert_eq!(contar_da_ensecadeira(&h, "Montante", None), 10);
        assert_eq!(contar_da_ensecadeira(&h, "Jusante", None), 10);
        assert!(h.doc.entities().any(|e| e.common().handle == canal_pe));
    }

    #[test]
    fn aceita_dwg_civil3d_aecc_com_aviso_informativo() {
        let mut h = FakeHost::default();
        let aecc = EntityType::Extended(Box::new(ExtendedEntity {
            common: EntityCommon::new(),
            data: ExtendedEntityData::RegisteredClass(RegisteredClassEntityData {
                dxf_name: "AECC_TIN_SURFACE".to_owned(),
                cpp_class_name: "AeccDbSurfaceTin".to_owned(),
                properties: Vec::new(),
                payload: Default::default(),
                object_ids: Vec::new(),
            }),
        }));
        let _ = h.doc.add_entity(aecc);

        despachar(&mut h);
        assert_eq!(h.janelas, 1);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert!(
            h.infos
                .iter()
                .any(|i| i.contains("TRS_ENSECADEIRA") && i.contains("Civil 3D (AECC)")),
            "{:?}",
            h.infos
        );
    }

    #[test]
    fn fonte_desenho_planta_secoes_e_volumes_com_crista_fixa_sem_perfil_e_erro_se_faltar_objeto() {
        use ocs_plugin_api::host::document::classes::civil::create::{
            add_alignment, add_tin_surface_from_triangles,
        };
        use ocs_plugin_api::host::document::types::{Vector2, Vector3};

        let mut h = FakeHost::default();
        // Terreno plano em z = 10, cobrindo [-50, 150] x [-50, 50].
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
            "Eixo Ensecadeira",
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

        let mut dados = dados_basicos("Montante", "15");
        dados
            .campos
            .insert("eixo".to_owned(), "Eixo Ensecadeira".to_owned());
        executar_com(&mut h, dados);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert!(
            h.infos.iter().any(|i| i.contains("ensecadeira «Montante»")),
            "{:?}",
            h.infos
        );
        assert!(contar_da_ensecadeira(&h, "Montante", None) > 0);

        // TRS_ENSECADEIRASECOES com fonte = desenho.
        crate::ensecadeira_secoes::despachar(&mut h);
        assert!(h.erros.is_empty(), "secoes: {:?}", h.erros);
        assert!(
            h.infos
                .iter()
                .any(|i| i.contains("TRS_ENSECADEIRASECOES: 3 seções")),
            "{:?}",
            h.infos
        );

        // TRS_ENSECADEIRAVOLUMES com fonte = desenho.
        crate::ensecadeira_volumes::despachar(&mut h);
        assert!(h.erros.is_empty(), "volumes: {:?}", h.erros);
        assert!(
            h.paineis
                .iter()
                .any(|p| p.id == crate::ensecadeira_volumes::PAINEL_VOLUMES_ENSECADEIRA),
            "{:?}",
            h.paineis
        );

        // Também funciona com crista por perfil nativo do desenho.
        let eixo_h = h
            .doc
            .entities()
            .find_map(|e| match e {
                EntityType::Extended(ext) => {
                    if let ocs_plugin_api::host::document::entities::ExtendedEntityData::Arch(a) =
                        &ext.data
                        && a.alignment_name().as_deref() == Some("Eixo Ensecadeira")
                    {
                        Some(ext.common.handle)
                    } else {
                        None
                    }
                }
                _ => None,
            })
            .unwrap();
        ocs_plugin_api::host::document::classes::civil::create::add_profile(
            &mut h.doc,
            eixo_h,
            "Crista Perfil",
            &[Vector2::new(0.0, 14.0), Vector2::new(100.0, 16.0)],
            &[],
            None,
        )
        .unwrap();
        let mut com_perfil = dados_basicos("ComPerfil", "15");
        com_perfil
            .campos
            .insert("eixo".to_owned(), "Eixo Ensecadeira".to_owned());
        com_perfil.campos.remove("cota_crista");
        com_perfil
            .campos
            .insert("perfil".to_owned(), "Crista Perfil".to_owned());
        executar_com(&mut h, com_perfil);
        assert!(h.erros.is_empty(), "com_perfil: {:?}", h.erros);
        assert!(contar_da_ensecadeira(&h, "ComPerfil", None) > 0);

        // Quando falta um objeto nativo (ex.: superfície inexistente), devolve erro claro.
        h.erros.clear();
        let mut faltando = dados_basicos("Falta", "15");
        faltando
            .campos
            .insert("terreno".to_owned(), "NAO_EXISTE".to_owned());
        faltando
            .campos
            .insert("eixo".to_owned(), "Eixo Ensecadeira".to_owned());
        executar_com(&mut h, faltando);
        assert!(
            h.infos
                .iter()
                .any(|i| i.contains("a superfície «NAO_EXISTE» não está no desenho")),
            "{:?}",
            h.infos
        );
        crate::ensecadeira_volumes::executar_com(&mut h, "Falta");
        assert!(
            h.erros
                .iter()
                .any(|e| e.contains("a superfície «NAO_EXISTE» não está no desenho")),
            "{:?}",
            h.erros
        );
    }

    #[test]
    fn janela_nao_altera_superficies_do_projeto() {
        let mut d = dados_basicos("Montante", "10");
        d.campos.insert("terreno".to_owned(), "OUTRO".to_owned());
        d.campos.insert("rocha".to_owned(), "ROCHA2".to_owned());
        let (id, texto) = aplicar(&d, EXEMPLO).unwrap();
        conferir_rascunho(&texto).unwrap();
        assert_eq!(
            valor(&texto, "superficie.terreno").as_deref(),
            Some("TOPOGRAFIA")
        );
        assert_eq!(valor(&texto, "superficie.rocha").as_deref(), Some("Rocha"));
        assert_eq!(
            valor(&texto, &format!("ensecadeira.{id}.terreno")).as_deref(),
            Some("OUTRO")
        );
        assert_eq!(
            valor(&texto, &format!("ensecadeira.{id}.rocha")).as_deref(),
            Some("ROCHA2")
        );
    }

    #[test]
    fn janela_rocha_vazia_nao_apaga_rocha_do_projeto() {
        let mut d = dados_basicos("Montante", "10");
        d.campos
            .insert("terreno".to_owned(), "TOPOGRAFIA".to_owned());
        d.campos.insert("rocha".to_owned(), String::new());
        let (id, texto) = aplicar(&d, EXEMPLO).unwrap();
        assert_eq!(valor(&texto, "superficie.rocha").as_deref(), Some("Rocha"));
        assert_eq!(valor(&texto, &format!("ensecadeira.{id}.rocha")), None);
        assert_eq!(valor(&texto, &format!("ensecadeira.{id}.terreno")), None);
    }

    #[test]
    fn janela_rocha_igual_a_do_projeto_nao_cria_chave_propria() {
        // A rocha digitada é a mesma do projeto (caso comum: a janela vem preenchida e o usuário
        // só confirma): não existe chave própria, e as globais ficam como estavam.
        let mut d = dados_basicos("Montante", "10");
        d.campos
            .insert("terreno".to_owned(), "TOPOGRAFIA".to_owned());
        d.campos.insert("rocha".to_owned(), "Rocha".to_owned());
        let (id, texto) = aplicar(&d, EXEMPLO).unwrap();
        assert_eq!(valor(&texto, &format!("ensecadeira.{id}.rocha")), None);
        assert_eq!(valor(&texto, &format!("ensecadeira.{id}.terreno")), None);
        assert_eq!(
            valor(&texto, "superficie.terreno").as_deref(),
            Some("TOPOGRAFIA")
        );
        assert_eq!(valor(&texto, "superficie.rocha").as_deref(), Some("Rocha"));
    }

    #[test]
    fn janela_grava_terreno_global_em_projeto_novo() {
        let mut d = dados_basicos("Montante", "10");
        d.campos.insert("terreno".to_owned(), "T1".to_owned());
        d.campos.insert("rocha".to_owned(), String::new());
        let (id, texto) = aplicar(&d, "fonte = desenho\n").unwrap();
        assert_eq!(valor(&texto, "superficie.terreno").as_deref(), Some("T1"));
        assert_eq!(valor(&texto, &format!("ensecadeira.{id}.terreno")), None);
    }

    #[test]
    fn padroes_mostram_superficie_da_ensecadeira() {
        let mut d = dados_basicos("Montante", "10");
        d.campos.insert("terreno".to_owned(), "OUTRO".to_owned());
        d.campos.insert("rocha".to_owned(), "ROCHA2".to_owned());
        let (_, t1) = aplicar(&d, EXEMPLO).unwrap();
        let mut d2 = dados_basicos("Jusante", "8,5");
        d2.campos
            .insert("terreno".to_owned(), "TOPOGRAFIA".to_owned());
        let (_, t2) = aplicar(&d2, &t1).unwrap();

        let montante = padroes(&t2, Some("Montante"));
        assert_eq!(montante.campos["terreno"], "OUTRO");
        assert_eq!(montante.campos["rocha"], "ROCHA2");
        let jusante = padroes(&t2, Some("Jusante"));
        assert_eq!(jusante.campos["terreno"], "TOPOGRAFIA");
        assert_eq!(jusante.campos["rocha"], "Rocha");
    }

    #[test]
    fn superficie_propria_da_ensecadeira_vale_no_preparo() {
        use ocs_plugin_api::host::document::classes::civil::create::{
            add_alignment, add_tin_surface_from_triangles,
        };
        use ocs_plugin_api::host::document::types::{Vector2, Vector3};

        let mut h = FakeHost::default();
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
            "Eixo Ensecadeira",
            &[Vector2::new(0.0, 0.0), Vector2::new(100.0, 0.0)],
            None,
        )
        .unwrap();
        let base = "\
fonte = desenho
superficie.terreno = TERRENO
estacas.intervalo = 50
ensecadeira.montante.nome = Montante
ensecadeira.montante.eixo = Eixo Ensecadeira
ensecadeira.montante.cota_crista = 15
ensecadeira.montante.largura_crista = 6
ensecadeira.montante.talude_montante = 2
ensecadeira.montante.talude_jusante = 1,5
ensecadeira.montante.material_casca = enrocamento
";
        gravar_texto(
            &mut h,
            &format!("{base}ensecadeira.montante.terreno = NAO_EXISTE\n"),
        )
        .unwrap();
        let erro = match preparar_ensecadeira(&h, None, Some("montante")) {
            Err(e) => e,
            Ok(_) => panic!("o preparo deveria usar a superfície própria e falhar"),
        };
        assert!(
            erro.contains("NAO_EXISTE"),
            "erro sem o nome da superfície: {erro}"
        );

        gravar_texto(
            &mut h,
            &format!("{base}ensecadeira.montante.terreno = TERRENO\n"),
        )
        .unwrap();
        assert!(preparar_ensecadeira(&h, None, Some("montante")).is_ok());
    }

    #[test]
    fn sem_projeto_com_uma_superficie_avisa_com_o_comando_da_ensecadeira() {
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
                &"aviso: TRS_ENSECADEIRA: fonte = desenho automática (terreno «Terreno», eixo «—», perfil «—»)"
                    .to_owned()
            ),
            "{:?}",
            h.infos
        );
    }
}

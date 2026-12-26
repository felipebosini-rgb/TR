//! Comando `TRS_CANALCOMPLETO` (Desvio): um botão só para o canal. A primeira janela escolhe o
//! LandXML (ou os objetos deste desenho); a segunda confere terreno, rocha, eixo e perfil e a
//! seção-tipo; depois, num único grupo de desfazer, grava o projeto, desenha eixo, perfil e canal e
//! cuida das superfícies. Os volumes saem depois, fora do grupo. Os botões atuais não mudam.
//!
//! Três comandos, como `TRS_IMPORTARLANDXML`: `TRS_CANALCOMPLETO` (origem) → `TRS_CANALCOMPLETO_LER`
//! (lê e abre a segunda janela) → `TRS_CANALCOMPLETO_EXECUTAR` (valida, calcula, grava e desenha).
//! Um erro de validação reabre a segunda janela com o que foi digitado e a mensagem no topo.

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

use civil_cli::projeto::{Projeto, conferir_rascunho};
use ocs_plugin_api::dialog::{
    DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue, TextStyle,
};
use ocs_plugin_api::host::{CommandStep, HostApi, InteractiveCommand};

use crate::canal::{Calculado, avisos, calcular, camadas_do_canal, resumo_do_canal};
use crate::canal_escrita::{Desenhado, desenhar_no_grupo};
use crate::desenho_canal::CONTEXTO_CANAL;
use crate::importar_landxml::{
    self, Anterior, EixoEPerfil, Escolha, Guarda, avisar_aecc, gravar_no_desenho, guardar,
    landxml_anterior, superficies, tirar,
};
use crate::landxml_dwg::{self, RegistroLandXml};
use crate::leitura_nativa::listar_objetos_nativos;
use crate::painel::{PAINEL_VOLUMES, sem_repetir};
use crate::projeto::{gravar_texto, texto_do_desenho, vencido};
use crate::projeto_calculo::{AVISO_LANDXML_MUDOU, projeto_de_texto};
use crate::projeto_dwg;
use crate::projeto_texto::{CABECALHO, definir, valor};
use crate::secao_tipo::{
    CAMPOS_DOS_LADOS, CAMPOS_REVESTIMENTO, Campos, ROTULO_LARGURA_FUNDO, mudancas, padroes,
};
use crate::usar_desenho::{EscolhaDesenho, OpcoesDesenho, opcoes_do_desenho, verificar_duplicatas};
use crate::volumes;

/// Comando do usuário.
pub(crate) const COMANDO: &str = "TRS_CANALCOMPLETO";
/// Comando interno: lê a origem escolhida e abre a segunda janela.
pub(crate) const COMANDO_LER: &str = "TRS_CANALCOMPLETO_LER";
/// Comando interno: valida, calcula, grava e desenha.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_CANALCOMPLETO_EXECUTAR";
/// Rótulo do único grupo de desfazer deste comando.
const ROTULO_DESFAZER: &str = "TRSul: canal completo";
/// Título da primeira janela.
const TITULO_ORIGEM: &str = "TRSul: canal completo (1 de 2)";
/// Título da segunda janela.
const TITULO_DADOS: &str = "TRSul: canal completo (2 de 2)";
/// Id do grupo de origem (só aparece com objetos nativos no desenho).
const CAMPO_FONTE: &str = "fonte";
/// Opção do grupo de origem para o LandXML.
const OPCAO_ARQUIVO: &str = "Arquivo LandXML";
/// Opção do grupo de origem para os objetos deste desenho.
const OPCAO_DESENHO: &str = "Objetos deste desenho";
/// Id do grupo de campos da seção-tipo na segunda janela.
const GRUPO_SECAO: &str = "secao";
/// Título do grupo de campos da seção-tipo.
const TITULO_SECAO: &str = "Seção-tipo (igual nos dois lados)";
/// Id do campo da largura do fundo (e chave curta dele).
const LARGURA: &str = "largura_fundo";
/// Primeira opção da lista da rocha.
const SEM_ROCHA: &str = "(sem rocha)";
/// Pedido guardado pela primeira janela.
static PENDENTE_ORIGEM: Guarda<Pedido1> = Mutex::new(None);
/// Pedido guardado pela segunda janela.
static PENDENTE_DADOS: Guarda<Dados> = Mutex::new(None);

/// O que a primeira janela devolveu: um LandXML escolhido, ou os objetos deste desenho.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Pedido1 {
    /// Caminho do LandXML (completo, já conferido).
    Arquivo(PathBuf),
    /// Superfície, eixo e perfil nativos deste desenho.
    Desenho,
}

/// De onde vêm terreno, rocha, eixo e perfil.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OrigemDados {
    /// LandXML: caminho e os nomes de todas as superfícies do arquivo (para o `LANDXMLIMPORT`).
    Arquivo {
        caminho: PathBuf,
        superficies_do_arquivo: Vec<String>,
    },
    /// Objetos nativos deste desenho.
    Desenho,
}

/// O que a segunda janela devolveu: índices das listas e os valores da seção que aparecem.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Resposta {
    /// Índice na lista de superfícies do terreno.
    pub terreno: usize,
    /// Índice na lista da rocha (0 = sem rocha; senão, superfície + 1).
    pub rocha: usize,
    /// Índice na lista de pares eixo/perfil.
    pub par: usize,
    /// Valores digitados, por chave curta (`largura_fundo`, `talude_solo`, ...).
    pub secao: Campos,
}

/// Segunda janela. Abre com os valores do projeto; reaberta por erro, com `preenchido` e `erro`.
#[derive(Debug, Clone)]
pub(crate) struct Tela {
    /// Origem e superfícies do arquivo, se for LandXML.
    pub origem: OrigemDados,
    /// Listas da janela (superfícies, pares e o que foi ignorado).
    pub opcoes: importar_landxml::Opcoes,
    /// Texto do projeto deste desenho, se houver. Base dos padrões e de quais campos aparecem.
    pub texto: Option<String>,
    /// Valores que o usuário digitou, quando a janela reabre depois de um erro.
    pub preenchido: Option<Resposta>,
    /// Mensagem que reabriu a janela (aparece no topo, em destaque).
    pub erro: Option<String>,
}

/// Pedido validado em forma, guardado entre a segunda janela e o `executar`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Dados {
    /// Origem da escolha.
    pub origem: OrigemDados,
    /// Listas que a janela mostrou (a resposta usa os índices delas).
    pub opcoes: importar_landxml::Opcoes,
    /// O que o usuário escolheu e digitou.
    pub resposta: Resposta,
}

/// Primeira janela: o padrão do arquivo e, só com objetos nativos, o grupo de origem.
#[derive(Debug)]
pub(crate) struct JanelaOrigem {
    /// Valor de `landxml` do projeto do desenho, ou vazio.
    pub padrao: String,
    /// Índice padrão do grupo de origem; `None` quando o desenho não tem objetos nativos que sirvam.
    pub radio: Option<usize>,
}

/// Nomes escolhidos, já com os nomes das listas (rocha sem o «(sem rocha)»).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Nomes {
    terreno: String,
    rocha: Option<String>,
    eixo: String,
    perfil: String,
}

/// Parte do LandXML lida antes de gravar: registro, eixo e perfil, o que o desenho tinha e a escolha.
struct DoArquivo {
    registro: RegistroLandXml,
    lido: EixoEPerfil,
    antes: Anterior,
    escolha: Escolha,
}

/// O que o grupo de desfazer grava. Com `arquivo`, também o registro do LandXML, eixo, perfil e as
/// superfícies. Com `canal`, o canal calculado e o comprimento da estaca (sem ele, a falha de cálculo).
struct Parte<'a> {
    texto: &'a str,
    arquivo: Option<&'a DoArquivo>,
    canal: Option<(&'a Calculado, f64)>,
}

impl InteractiveCommand for JanelaOrigem {
    fn prompt(&self) -> String {
        COMANDO.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        let mut def =
            DialogDef::new(TITULO_ORIGEM).with_row(DialogRow::single(DialogControl::InfoText {
                text: "Escolha o LandXML exportado do Civil 3D. Na próxima janela \
                       você confere os dados da seção."
                    .into(),
                align_h: None,
            }));
        if let Some(inicial) = self.radio {
            def = def.with_row(DialogRow::single(DialogControl::RadioGroup {
                id: CAMPO_FONTE.into(),
                label: "Terreno, eixo e perfil vêm de".into(),
                options: vec![OPCAO_ARQUIVO.into(), OPCAO_DESENHO.into()],
                default_index: inicial,
                horizontal: true,
            }));
        }
        Some(def.with_row(DialogRow::single(DialogControl::FilePicker {
            id: "arquivo".into(),
            label: "Arquivo LandXML".into(),
            default_path: self.padrao.clone(),
            filter_name: "LandXML".into(),
            extensions: vec!["xml".into()],
            save: false,
        })))
    }

    fn on_dialog_response(&mut self, resposta: DialogResponse) -> CommandStep {
        match resposta {
            DialogResponse::Submitted(mapa) => {
                guardar(
                    &PENDENTE_ORIGEM,
                    pedido1_da_resposta(&mapa, self.radio.is_some()),
                );
                CommandStep::Dispatch(COMANDO_LER.into())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

impl InteractiveCommand for Tela {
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
        match resposta {
            DialogResponse::Submitted(mapa) => {
                guardar(
                    &PENDENTE_DADOS,
                    dados_da_resposta(&mapa, &self.origem, &self.opcoes),
                );
                CommandStep::Dispatch(COMANDO_EXECUTAR.into())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

impl Tela {
    /// Texto que serve de base para os padrões: o projeto do desenho, ou o cabeçalho sem ele.
    fn base(&self) -> &str {
        self.texto.as_deref().unwrap_or(CABECALHO)
    }

    /// Texto da origem para a janela.
    fn origem_texto(&self) -> String {
        match &self.origem {
            OrigemDados::Arquivo { caminho, .. } => {
                format!("Arquivo: {}", nome_do_arquivo(caminho))
            }
            OrigemDados::Desenho => OPCAO_DESENHO.to_owned(),
        }
    }

    /// Janela: erro (se reabriu), origem, listas, seção (só os campos que valem nos dois lados) e
    /// as duas notas sobre o que fica como está.
    fn def(&self) -> DialogDef {
        let base = self.base();
        let (mostrados, mantidos) = lados_do_texto(base);
        let (terreno_i, rocha_i, par_i) = match &self.preenchido {
            Some(r) => (r.terreno, r.rocha, r.par),
            None => importar_landxml::indices_padrao(&self.opcoes, self.texto.as_deref()),
        };
        let secao = match &self.preenchido {
            Some(r) => r.secao.clone(),
            None => secao_do_texto(base),
        };
        let valor_secao = |id: &str| secao.get(id).cloned().unwrap_or_default();

        let mut def = DialogDef::new(TITULO_DADOS);
        if let Some(motivo) = &self.erro {
            def = def.with_row(DialogRow::single(DialogControl::StyledText {
                text: motivo.clone(),
                style: TextStyle::Danger,
                align_h: None,
            }));
        }
        def = def.with_row(DialogRow::single(DialogControl::InfoText {
            text: self.origem_texto(),
            align_h: None,
        }));
        if !self.opcoes.ignorados.is_empty() {
            def = def.with_row(DialogRow::single(DialogControl::InfoText {
                text: format!(
                    "ignorados por nome vazio ou com espaço nas pontas: {}",
                    self.opcoes.ignorados.join(", ")
                ),
                align_h: None,
            }));
        }
        let mut rocha = vec![SEM_ROCHA.to_owned()];
        rocha.extend(self.opcoes.superficies.iter().cloned());
        let pares: Vec<String> = self
            .opcoes
            .pares
            .iter()
            .map(|(a, p)| importar_landxml::rotulo_do_par(a, p))
            .collect();
        def = def
            .with_row(DialogRow::single(DialogControl::Choice {
                id: "terreno".into(),
                label: "Superfície do terreno".into(),
                options: self.opcoes.superficies.clone(),
                default_index: terreno_i,
            }))
            .with_row(DialogRow::single(DialogControl::Choice {
                id: "rocha".into(),
                label: "Superfície do topo da rocha".into(),
                options: rocha,
                default_index: rocha_i,
            }))
            .with_row(DialogRow::single(DialogControl::Choice {
                id: "eixo_perfil".into(),
                label: "Eixo e perfil de projeto".into(),
                options: pares,
                default_index: par_i,
            }));

        let mut campos = vec![texto_campo(
            LARGURA,
            ROTULO_LARGURA_FUNDO,
            &valor_secao(LARGURA),
        )];
        for (x, rotulo) in CAMPOS_DOS_LADOS {
            if mostrados.contains(&x) {
                campos.push(texto_campo(x, rotulo, &valor_secao(x)));
            }
        }
        def = def.with_row(DialogRow::single(DialogControl::InfoText {
            text: "Talude = H por V (1,5 = 1,5H:1V; 0 = vertical). Berma vazia = sem berma.".into(),
            align_h: None,
        }));
        def = def.with_row(DialogRow::single(DialogControl::Fields {
            id: GRUPO_SECAO.into(),
            title: Some(TITULO_SECAO.into()),
            controls: campos,
            collapsed: false,
        }));
        if !mantidos.is_empty() {
            def = def.with_row(DialogRow::single(DialogControl::InfoText {
                text: format!(
                    "Mantidos como estão, por serem diferentes nos dois lados: {}. Para mudar, use Seção-tipo.",
                    mantidos.join(", ")
                ),
                align_h: None,
            }));
        }
        if tem_revestimento(base) {
            def = def.with_row(DialogRow::single(DialogControl::InfoText {
                text: "O revestimento gravado é mantido. Para mudar, use Seção-tipo.".into(),
                align_h: None,
            }));
        }
        def
    }
}

/// Campo de texto da seção: id, rótulo e valor atual.
fn texto_campo(id: &str, rotulo: &str, padrao: &str) -> DialogControl {
    DialogControl::Text {
        id: id.into(),
        label: rotulo.into(),
        default: padrao.into(),
    }
}

/// Nome do arquivo, sem a pasta (para a janela).
fn nome_do_arquivo(caminho: &Path) -> String {
    caminho
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// `true` se o projeto tem algum campo de revestimento. O revestimento nunca muda por este comando.
fn tem_revestimento(base: &str) -> bool {
    CAMPOS_REVESTIMENTO
        .iter()
        .any(|(_, _, chave)| valor(base, chave).is_some())
}

/// Campos da seção que aparecem na janela e os que ficam como estão, por serem diferentes nos dois
/// lados. Campo com o mesmo valor nos dois lados (ou ausente nos dois) aparece. Os rótulos dos
/// que ficam saem na lista de mantidos.
pub(crate) fn lados_do_texto(base: &str) -> (Vec<&'static str>, Vec<&'static str>) {
    let c = padroes(base);
    let mut mostrados = Vec::new();
    let mut mantidos = Vec::new();
    for (x, rotulo) in CAMPOS_DOS_LADOS {
        let esq = c.get(&format!("esq.{x}")).cloned().unwrap_or_default();
        let dir = c.get(&format!("dir.{x}")).cloned().unwrap_or_default();
        if esq == dir {
            mostrados.push(x);
        } else {
            mantidos.push(rotulo);
        }
    }
    (mostrados, mantidos)
}

/// Valores da janela a partir do projeto: largura do fundo e, por campo de lado, o valor do lado
/// esquerdo (só usado quando os dois lados são iguais, que é quando o campo aparece).
pub(crate) fn secao_do_texto(base: &str) -> Campos {
    let c = padroes(base);
    let mut campos = Campos::new();
    campos.insert(
        LARGURA.to_owned(),
        c.get("geral.largura_fundo").cloned().unwrap_or_default(),
    );
    for (x, _) in CAMPOS_DOS_LADOS {
        campos.insert(
            x.to_owned(),
            c.get(&format!("esq.{x}")).cloned().unwrap_or_default(),
        );
    }
    campos
}

/// Rótulo de um campo da seção pela chave curta, para a mensagem de obrigatório.
fn rotulo_de(x: &str) -> String {
    if x == LARGURA {
        return ROTULO_LARGURA_FUNDO.to_owned();
    }
    CAMPOS_DOS_LADOS
        .iter()
        .find(|(c, _)| *c == x)
        .map_or_else(|| x.to_owned(), |(_, r)| (*r).to_owned())
}

/// Chaves da seção que este comando pode mudar: a largura (geral) e, por campo mostrado, a geral e
/// as dos dois lados. Campo de lados diferentes e tudo o que não aparece na janela ficam fora.
fn chaves_da_secao(mostrados: &[&str]) -> Vec<String> {
    let mut chaves = vec![format!("secao.{LARGURA}")];
    for x in mostrados {
        chaves.push(format!("secao.{x}"));
        chaves.push(format!("secao.esquerdo.{x}"));
        chaves.push(format!("secao.direito.{x}"));
    }
    chaves
}

/// Texto novo do projeto (função pura): a base (projeto ou cabeçalho) com as chaves da fonte e
/// depois a seção-tipo. Só troca o que veio na resposta da janela (campo ausente fica como está no
/// projeto), e só nas chaves da seção que aparecem. Antes de montar, confere os obrigatórios, os
/// campos de lados diferentes e os pares de berma.
///
/// # Erros
/// Obrigatório vazio, campo de lados diferentes com um lado vazio, berma com só um dos dois, ou valor
/// que a regra da seção-tipo recusa (caractere de controle, por exemplo).
pub(crate) fn texto_novo(
    base: &str,
    fonte: &[(&str, Option<&str>)],
    tem_rocha: bool,
    secao: &Campos,
    mostrados: &[&str],
) -> Result<String, String> {
    let com_fonte = definir(base, fonte);
    let mut campos = padroes(&com_fonte);
    if let Some(largura) = secao.get(LARGURA) {
        campos.insert("geral.largura_fundo".to_owned(), largura.clone());
    }
    for x in mostrados {
        if let Some(v) = secao.get(*x) {
            campos.insert(format!("esq.{x}"), v.clone());
            campos.insert(format!("dir.{x}"), v.clone());
        }
    }
    conferir_obrigatorios(&campos, mostrados, tem_rocha)?;
    conferir_bermas(&campos, mostrados)?;

    let todas = mudancas(&campos, tem_rocha)?;
    let permitidas = chaves_da_secao(mostrados);
    let filtradas: Vec<(String, Option<String>)> = todas
        .into_iter()
        .filter(|(k, _)| permitidas.contains(k))
        .collect();
    let pares: Vec<(&str, Option<&str>)> = filtradas
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_deref()))
        .collect();
    Ok(definir(&com_fonte, &pares))
}

/// `true` se o valor do id está vazio (ou ausente) depois de aparado.
fn vazio(campos: &Campos, id: &str) -> bool {
    campos.get(id).is_none_or(|v| v.trim().is_empty())
}

/// Obrigatórios: largura do fundo, talude de solo e de aterro e, com rocha, talude de rocha. Os que
/// aparecem na janela e estão vazios: «preencha «rótulo»». Os de lados diferentes (não aparecem): com
/// um lado vazio, a mensagem manda usar a Seção-tipo, que é onde eles se mudam.
fn conferir_obrigatorios(
    campos: &Campos,
    mostrados: &[&str],
    tem_rocha: bool,
) -> Result<(), String> {
    if vazio(campos, &format!("geral.{LARGURA}")) {
        return Err(format!("preencha «{}»", rotulo_de(LARGURA)));
    }
    let mut obrigatorios: Vec<&str> = vec!["talude_solo", "talude_aterro"];
    if tem_rocha {
        obrigatorios.push("talude_rocha");
    }
    for x in obrigatorios {
        if mostrados.contains(&x) {
            if vazio(campos, &format!("esq.{x}")) {
                return Err(format!("preencha «{}»", rotulo_de(x)));
            }
            continue;
        }
        match (
            vazio(campos, &format!("esq.{x}")),
            vazio(campos, &format!("dir.{x}")),
        ) {
            (true, false) => return Err(falta_de_lado_diferente(x, "esquerdo")),
            (false, true) => return Err(falta_de_lado_diferente(x, "direito")),
            _ => {}
        }
    }
    Ok(())
}

/// Mensagem de campo de lados diferentes com um lado vazio (ele não aparece na janela).
fn falta_de_lado_diferente(x: &str, lado: &str) -> String {
    format!(
        "falta «{}» no lado {lado}. Os lados são diferentes neste desenho: preencha no botão Seção-tipo",
        rotulo_de(x)
    )
}

/// Pares (altura entre bermas, largura) de cada lado de berma (solo e rocha).
const PARES_DE_BERMA: [(&str, &str); 2] = [
    ("berma_solo_altura", "berma_solo_largura"),
    ("berma_rocha_altura", "berma_rocha_largura"),
];

/// Berma vazia é sem berma. Um par mostrado com só um dos dois preenchidos: «preencha» o vazio.
fn conferir_bermas(campos: &Campos, mostrados: &[&str]) -> Result<(), String> {
    for (altura, largura) in PARES_DE_BERMA {
        if !(mostrados.contains(&altura) && mostrados.contains(&largura)) {
            continue;
        }
        let a_vazia = vazio(campos, &format!("esq.{altura}"));
        let l_vazia = vazio(campos, &format!("esq.{largura}"));
        if a_vazia && !l_vazia {
            return Err(format!("preencha «{}»", rotulo_de(altura)));
        }
        if !a_vazia && l_vazia {
            return Err(format!("preencha «{}»", rotulo_de(largura)));
        }
    }
    Ok(())
}

/// Tradução de um erro do projeto para a janela (M5): tira o «linha N: », troca `secao.<x>` (ou com
/// `esquerdo.`/`direito.`) pelo rótulo entre «», e o «(ou «X»)» repetido vira só «X». Chave fora da
/// seção fica como está.
pub(crate) fn mensagem_para_a_janela(erro: &str) -> String {
    let sem_linha = erro
        .strip_prefix("linha ")
        .and_then(|resto| resto.split_once(": "))
        .filter(|(numero, _)| !numero.is_empty() && numero.chars().all(|c| c.is_ascii_digit()))
        .map_or(erro, |(_, depois)| depois);
    let mut texto = sem_linha.to_owned();
    let mut chaves: Vec<(String, &str)> = vec![(LARGURA.to_owned(), ROTULO_LARGURA_FUNDO)];
    for (x, rotulo) in CAMPOS_DOS_LADOS {
        chaves.push((x.to_owned(), rotulo));
    }
    for (x, rotulo) in &chaves {
        for lado in ["esquerdo.", "direito.", ""] {
            texto = texto.replace(&format!("`secao.{lado}{x}`"), &format!("«{rotulo}»"));
        }
        texto = texto.replace(
            &format!("«{rotulo}» (ou «{rotulo}»)"),
            &format!("«{rotulo}»"),
        );
    }
    texto
}

/// Chaves da fonte, na ordem em que `TRS_IMPORTARLANDXML` e `TRS_USARDESENHO` as gravam.
fn chaves_da_fonte<'a>(
    origem: &OrigemDados,
    nomes: &'a Nomes,
    caminho: &'a str,
) -> Vec<(&'a str, Option<&'a str>)> {
    let mut pares: Vec<(&'a str, Option<&'a str>)> = Vec::new();
    match origem {
        OrigemDados::Arquivo { .. } => {
            pares.push(("fonte", Some("landxml")));
            pares.push(("landxml", Some(caminho)));
        }
        OrigemDados::Desenho => pares.push(("fonte", Some("desenho"))),
    }
    pares.push(("superficie.terreno", Some(nomes.terreno.as_str())));
    pares.push(("superficie.rocha", nomes.rocha.as_deref()));
    pares.push(("eixo", Some(nomes.eixo.as_str())));
    pares.push(("perfil", Some(nomes.perfil.as_str())));
    pares
}

/// Converte o índice da rocha, a superfície e o par escolhidos em nomes. Rocha igual ao terreno é
/// erro.
fn nomes_da_escolha(opcoes: &importar_landxml::Opcoes, r: &Resposta) -> Result<Nomes, String> {
    let fora = || "escolha inválida".to_owned();
    let terreno = opcoes
        .superficies
        .get(r.terreno)
        .cloned()
        .ok_or_else(fora)?;
    let rocha = match r.rocha.checked_sub(1) {
        None => None,
        Some(i) => Some(opcoes.superficies.get(i).cloned().ok_or_else(fora)?),
    };
    let (eixo, perfil) = opcoes.pares.get(r.par).cloned().ok_or_else(fora)?;
    if rocha.as_deref() == Some(terreno.as_str()) {
        return Err("a rocha não pode ser a mesma superfície do terreno".to_owned());
    }
    Ok(Nomes {
        terreno,
        rocha,
        eixo,
        perfil,
    })
}

/// Valores da seção que a resposta traz. Eles estão dentro do grupo `secao` (um `Fields` aninhado);
/// valor fora dele não conta.
pub(crate) fn secao_da_resposta(mapa: &HashMap<String, DialogValue>) -> Campos {
    let mut campos = Campos::new();
    if let Some(DialogValue::Fields(interno)) = mapa.get(GRUPO_SECAO) {
        for (id, valor) in interno {
            if let DialogValue::Text(texto) = valor {
                campos.insert(id.clone(), texto.clone());
            }
        }
    }
    campos
}

/// Resposta da segunda janela: os três índices e a seção.
fn resposta_da_mapa(mapa: &HashMap<String, DialogValue>) -> Result<Resposta, String> {
    let indice = |id: &str| -> Result<usize, String> {
        match mapa.get(id) {
            Some(DialogValue::Choice { index, .. }) => Ok(*index),
            _ => Err(format!("escolha de «{id}» inválida")),
        }
    };
    Ok(Resposta {
        terreno: indice("terreno")?,
        rocha: indice("rocha")?,
        par: indice("eixo_perfil")?,
        secao: secao_da_resposta(mapa),
    })
}

/// Pedido da segunda janela, com a origem e as listas que ela mostrou.
fn dados_da_resposta(
    mapa: &HashMap<String, DialogValue>,
    origem: &OrigemDados,
    opcoes: &importar_landxml::Opcoes,
) -> Result<Dados, String> {
    Ok(Dados {
        origem: origem.clone(),
        opcoes: opcoes.clone(),
        resposta: resposta_da_mapa(mapa)?,
    })
}

/// Resposta da primeira janela: o grupo de origem diz nativo (índice 1), senão o arquivo.
pub(crate) fn pedido1_da_resposta(
    mapa: &HashMap<String, DialogValue>,
    com_radio: bool,
) -> Result<Pedido1, String> {
    if com_radio
        && matches!(
            mapa.get(CAMPO_FONTE),
            Some(DialogValue::Choice { index: 1, .. })
        )
    {
        return Ok(Pedido1::Desenho);
    }
    importar_landxml::arquivo_da_resposta(mapa).map(Pedido1::Arquivo)
}

/// Lista de um desenho com objetos nativos, no formato da janela (sem ignorados).
fn opcoes_de_desenho(od: OpcoesDesenho) -> importar_landxml::Opcoes {
    importar_landxml::Opcoes {
        superficies: od.superficies,
        pares: od
            .perfis
            .into_iter()
            .map(|(_, eixo, perfil)| (eixo, perfil))
            .collect(),
        ignorados: Vec::new(),
    }
}

/// Origem e listas da segunda janela, conforme a primeira janela escolheu.
fn origem_e_opcoes(
    host: &mut dyn HostApi,
    pedido: Pedido1,
) -> Result<(OrigemDados, importar_landxml::Opcoes), String> {
    match pedido {
        Pedido1::Arquivo(caminho) => {
            let sumario = importar_landxml::ler_sumario(host, &caminho, COMANDO)?;
            let opcoes =
                importar_landxml::opcoes(&sumario).map_err(|m| format!("{COMANDO}: {m}"))?;
            let superficies_do_arquivo =
                sumario.superficies.iter().map(|s| s.nome.clone()).collect();
            Ok((
                OrigemDados::Arquivo {
                    caminho,
                    superficies_do_arquivo,
                },
                opcoes,
            ))
        }
        Pedido1::Desenho => {
            let objetos = listar_objetos_nativos(host.document());
            let od = opcoes_do_desenho(&objetos).map_err(|m| format!("{COMANDO}: {m}"))?;
            Ok((OrigemDados::Desenho, opcoes_de_desenho(od)))
        }
    }
}

/// Tira o aviso de LandXML trocado: a janela 2 já mostra o arquivo que vale, e o aviso só confunde.
fn sem_aviso_do_landxml(avisos: Vec<String>) -> Vec<String> {
    avisos
        .into_iter()
        .filter(|a| a.as_str() != AVISO_LANDXML_MUDOU)
        .collect()
}

/// Projeto, cálculo e avisos de uma leitura bem-sucedida da janela 2.
type Calculo = (Projeto, Calculado, Vec<String>);

/// Motivo do erro e avisos já colhidos até ele.
type Falha = (String, Vec<String>);

/// Lê o projeto do texto novo e calcula o canal (passo d). Erro: o motivo e os avisos já colhidos.
fn calcular_novo(host: &mut dyn HostApi, texto: &str) -> Result<Calculo, Falha> {
    let (projeto, fonte, avisos_do_projeto) =
        projeto_de_texto(host, texto).map_err(|m| (m, Vec::new()))?;
    let avisos_do_projeto = sem_aviso_do_landxml(avisos_do_projeto);
    match calcular(host, &projeto, &fonte, &CONTEXTO_CANAL) {
        Ok(calculado) => Ok((projeto, calculado, avisos_do_projeto)),
        Err((motivo, avisos_do_calculo)) => {
            let mut todos = avisos_do_projeto;
            todos.extend(avisos_do_calculo);
            Err((motivo, todos))
        }
    }
}

/// Reabre a segunda janela com o que foi digitado e a mensagem no topo, e a põe na saída.
fn reabrir(host: &mut dyn HostApi, dados: Dados, texto: Option<String>, motivo: String) {
    host.push_error(&format!("{COMANDO}: {motivo}"));
    host.start_interactive(Box::new(Tela {
        origem: dados.origem,
        opcoes: dados.opcoes,
        texto,
        preenchido: Some(dados.resposta),
        erro: Some(motivo),
    }));
}

/// Aviso da troca de fonte, quando há o que dizer. Sai depois que o grupo gravou, tanto com o canal
/// desenhado quanto quando o cálculo falhou (B9). `apagados` é a saída do eixo e do perfil do LandXML.
fn avisos_de_fonte(
    era_desenho: bool,
    era_landxml: bool,
    com_arquivo: bool,
    apagados: usize,
) -> Vec<String> {
    if era_desenho && com_arquivo {
        return vec![format!("{COMANDO}: fonte mudou de desenho para landxml")];
    }
    if era_landxml && !com_arquivo {
        let saidos = if apagados > 0 {
            "; o eixo e o perfil do LandXML saíram do desenho"
        } else {
            ""
        };
        return vec![format!(
            "{COMANDO}: fonte mudou de landxml para desenho{saidos}"
        )];
    }
    Vec::new()
}

/// Falha do grupo de desfazer: o motivo e se algo já mudou no desenho (então o usuário tem de desfazer).
type ErroGrupo = (String, bool);

/// O que o grupo gravou além do projeto.
struct Feito {
    /// O que o canal desenhou, se desenhou.
    desenhado: Option<Desenhado>,
    /// `true` se o aviso de superfície velha saiu (o canal e os volumes usam o arquivo novo).
    superficies_velhas: bool,
    /// Quantas entidades do eixo e do perfil do LandXML saíram (só ao trocar para objetos do desenho).
    apagados: usize,
}

/// Grava o que o pedido traz num grupo de desfazer: projeto (e, no LandXML, registro, eixo, perfil),
/// canal (se houver cálculo) e superfícies. Fecha o grupo em todos os caminhos. Erro: o motivo e se
/// algo mudou no desenho antes dele.
fn gravar_no_grupo(host: &mut dyn HostApi, parte: &Parte<'_>) -> Result<Feito, ErroGrupo> {
    let mut mudou = false;
    host.begin_undo_group(ROTULO_DESFAZER);
    let feito = fazer_no_grupo(host, parte, &mut mudou);
    host.end_undo_group();
    if feito.is_ok() || mudou {
        host.set_dirty();
    }
    feito.map_err(|motivo| (motivo, mudou))
}

/// Mensagem de falha do grupo. Com mudança no desenho, manda desfazer (o grupo não volta sozinho).
fn mensagem_de_falha(motivo: &str, mudou: bool) -> String {
    if mudou {
        format!(
            "{COMANDO}: {motivo}. O desenho ficou incompleto: desfaça uma vez (UNDO), resolva a causa e rode {COMANDO} de novo"
        )
    } else {
        format!("{COMANDO}: {motivo}")
    }
}

/// O miolo do grupo: nada aqui abre ou fecha grupo (o primeiro `end_undo_group` fecha o de fora).
/// `mudou` vira `true` assim que o projeto é gravado, e depois com cada entidade apagada ou criada.
fn fazer_no_grupo(
    host: &mut dyn HostApi,
    parte: &Parte<'_>,
    mudou: &mut bool,
) -> Result<Feito, String> {
    let mut apagados = 0;
    match parte.arquivo {
        Some(arq) => {
            let registro = registro_a_gravar(host, arq);
            gravar_no_desenho(
                host,
                parte.texto,
                &registro,
                &arq.antes,
                &arq.escolha,
                &arq.lido,
                mudou,
            )?;
        }
        None => {
            gravar_texto(host, parte.texto)?;
            *mudou = true;
            apagados = importar_landxml::apagar_eixo_e_perfil_anteriores(host)?;
        }
    }
    let desenhado = match parte.canal {
        Some((calculado, comprimento)) => {
            let classes = CONTEXTO_CANAL.classes_planta();
            Some(desenhar_no_grupo(
                host,
                &classes,
                None,
                &calculado.pecas,
                &camadas_do_canal(&CONTEXTO_CANAL),
                comprimento,
                CONTEXTO_CANAL.classe_escavacao,
                CONTEXTO_CANAL.classe_terreno_final,
                mudou,
            )?)
        }
        None => None,
    };
    let superficies_velhas = match parte.arquivo {
        Some(arq) => superficies(
            host,
            &arq.escolha,
            arq.antes.existia(),
            arq.antes.registro(),
            &arq.registro,
            COMANDO,
        ),
        None => false,
    };
    Ok(Feito {
        desenhado,
        superficies_velhas,
        apagados,
    })
}

/// Registro do LandXML que a gravação escreve (M4). Se o desenho já tem superfície do arquivo e o
/// registro anterior é de outro tamanho ou data, o registro guarda o caminho novo e o tamanho e a data
/// ANTERIORES: as superfícies que ficaram são do arquivo antigo, e o aviso tem de voltar na próxima
/// rodada. Sem superfície do arquivo no desenho, o registro é o do arquivo atual.
fn registro_a_gravar(host: &dyn HostApi, arq: &DoArquivo) -> RegistroLandXml {
    let atual = &arq.registro;
    let Some(velho) = arq.antes.registro() else {
        return atual.clone();
    };
    let difere = velho.tamanho != atual.tamanho || velho.modificado != atual.modificado;
    let no_desenho = importar_landxml::superficies_no_desenho(host);
    let alguma = arq
        .escolha
        .superficies_do_arquivo
        .iter()
        .any(|nome| no_desenho.contains(nome));
    if difere && alguma {
        RegistroLandXml {
            caminho: atual.caminho.clone(),
            tamanho: velho.tamanho,
            modificado: velho.modificado,
        }
    } else {
        atual.clone()
    }
}

/// Comando `TRS_CANALCOMPLETO`: recusa AECC (aviso) e abre a primeira janela, com o grupo de origem
/// só quando o desenho tem superfície, eixo e perfil nativos que servem.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    avisar_aecc(host, COMANDO);
    let texto = match texto_do_desenho(host) {
        Ok(t) => t,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let objetos = listar_objetos_nativos(host.document());
    let radio = opcoes_do_desenho(&objetos).ok().map(|_| {
        let quer_desenho = match texto.as_deref() {
            None => true,
            Some(t) => valor(t, "fonte").as_deref() == Some("desenho"),
        };
        usize::from(quer_desenho)
    });
    let padrao = texto
        .as_deref()
        .and_then(|t| valor(t, "landxml"))
        .unwrap_or_default();
    host.start_interactive(Box::new(JanelaOrigem { padrao, radio }));
}

/// Comando interno `TRS_CANALCOMPLETO_LER`: lê o LandXML (ou os objetos do desenho) e abre a
/// segunda janela com os padrões.
pub(crate) fn ler(host: &mut dyn HostApi) {
    let pedido = match tirar(&PENDENTE_ORIGEM) {
        Ok(p) => p,
        Err(()) => {
            host.push_error(&format!(
                "{COMANDO}: estado interno envenenado; repita o comando"
            ));
            return;
        }
    };
    let escolhido = match pedido {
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
        Some((_, Ok(p))) => p,
    };
    let (origem, opcoes) = match origem_e_opcoes(host, escolhido) {
        Ok(par) => par,
        Err(motivo) => {
            host.push_error(&motivo);
            return;
        }
    };
    let texto = match texto_do_desenho(host) {
        Ok(t) => t,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    host.start_interactive(Box::new(Tela {
        origem,
        opcoes,
        texto,
        preenchido: None,
        erro: None,
    }));
}

/// Comando interno `TRS_CANALCOMPLETO_EXECUTAR`. Ordem: texto novo; validação (reabre a janela);
/// leitura do eixo e perfil do LandXML; cálculo do canal a partir do texto novo (se falha, grava
/// sem o canal); um grupo de desfazer com tudo; depois os volumes, fora do grupo.
pub(crate) fn executar(host: &mut dyn HostApi) {
    let pedido = match tirar(&PENDENTE_DADOS) {
        Ok(p) => p,
        Err(()) => {
            host.push_error(&format!(
                "{COMANDO}: estado interno envenenado; repita o comando"
            ));
            return;
        }
    };
    let dados = match pedido {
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
        Some((_, Ok(d))) => d,
    };
    let texto_projeto = match texto_do_desenho(host) {
        Ok(t) => t,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let era_desenho = texto_projeto
        .as_deref()
        .and_then(|t| valor(t, "fonte"))
        .as_deref()
        == Some("desenho");
    // Sem `fonte`, o projeto é do LandXML (é o padrão de `Projeto::ler`). A troca só avisa se o projeto
    // anterior tinha o caminho do LandXML (B8): sem ele, não houve LandXML para trocar.
    let era_landxml = texto_projeto.as_deref().is_some_and(|t| {
        valor(t, "fonte").as_deref() != Some("desenho")
            && valor(t, "landxml").is_some_and(|c| !c.trim().is_empty())
    });
    let base = texto_projeto
        .clone()
        .unwrap_or_else(|| CABECALHO.to_owned());

    // a. Texto novo: fonte, depois a seção-tipo (só os campos que aparecem).
    let nomes = match nomes_da_escolha(&dados.opcoes, &dados.resposta) {
        Ok(n) => n,
        Err(motivo) => {
            reabrir(host, dados, texto_projeto, motivo);
            return;
        }
    };
    let caminho_txt = match &dados.origem {
        OrigemDados::Arquivo { caminho, .. } => caminho.display().to_string(),
        OrigemDados::Desenho => String::new(),
    };
    let pares = chaves_da_fonte(&dados.origem, &nomes, &caminho_txt);
    let mostrados = lados_do_texto(&base).0;
    let texto = match texto_novo(
        &base,
        &pares,
        nomes.rocha.is_some(),
        &dados.resposta.secao,
        &mostrados,
    ) {
        Ok(t) => t,
        Err(motivo) => {
            reabrir(host, dados, texto_projeto, motivo);
            return;
        }
    };

    // b. Validação do projeto (nada gravado até aqui). A mensagem do projeto vai para a linguagem da janela.
    if dados.origem == OrigemDados::Desenho {
        let escolha = EscolhaDesenho {
            terreno: nomes.terreno.clone(),
            rocha: nomes.rocha.clone(),
            eixo: nomes.eixo.clone(),
            perfil: nomes.perfil.clone(),
        };
        let objetos = listar_objetos_nativos(host.document());
        if let Err(motivo) = verificar_duplicatas(&objetos, &escolha) {
            reabrir(host, dados, texto_projeto, motivo);
            return;
        }
    }
    let avisos_conf = match conferir_rascunho(&texto) {
        Ok(a) => a,
        Err(erro) => {
            let motivo = format!(
                "o projeto ficaria inválido: {}",
                mensagem_para_a_janela(&erro.to_string())
            );
            reabrir(host, dados, texto_projeto, motivo);
            return;
        }
    };
    if let Err(erro) = Projeto::ler(&texto, Path::new("")) {
        let motivo = format!(
            "o projeto ficaria incompleto ou inválido: {}",
            mensagem_para_a_janela(&erro.to_string())
        );
        reabrir(host, dados, texto_projeto, motivo);
        return;
    }
    if let Err(erro) = projeto_dwg::texto_para_entradas(&texto) {
        reabrir(
            host,
            dados,
            texto_projeto,
            mensagem_para_a_janela(&erro.to_string()),
        );
        return;
    }

    // c. LandXML: eixo, perfil e registro. Erro aqui não reabre a janela.
    let do_arquivo = match &dados.origem {
        OrigemDados::Desenho => None,
        OrigemDados::Arquivo {
            caminho,
            superficies_do_arquivo,
        } => {
            let lido = match importar_landxml::ler_eixo_e_perfil_com_pulso(
                host,
                caminho,
                &nomes.eixo,
                &nomes.perfil,
                COMANDO,
            ) {
                Ok(lido) => lido,
                Err(motivo) => {
                    host.push_error(&motivo);
                    return;
                }
            };
            let registro = match landxml_dwg::do_arquivo(caminho) {
                Ok(r) => r,
                Err(motivo) => {
                    host.push_error(&format!("{COMANDO}: {motivo}"));
                    return;
                }
            };
            Some(DoArquivo {
                registro,
                lido,
                antes: landxml_anterior(host),
                escolha: Escolha {
                    caminho: caminho.clone(),
                    terreno: nomes.terreno.clone(),
                    rocha: nomes.rocha.clone(),
                    eixo: nomes.eixo.clone(),
                    perfil: nomes.perfil.clone(),
                    superficies_do_arquivo: superficies_do_arquivo.clone(),
                },
            })
        }
    };
    if let Some(arq) = &do_arquivo
        && arq.antes == Anterior::EsquemaMaisNovo
    {
        host.push_info(
            "aviso: o registro do LandXML no desenho é de uma versão mais nova do TRSul; não foi atualizado",
        );
    }

    // d. Canal calculado a partir do texto novo, antes de gravar.
    let (projeto, calculado, avisos_do_projeto) = match calcular_novo(host, &texto) {
        Ok(ok) => ok,
        Err((motivo, avisos_do_calculo)) => {
            // f. Cálculo falhou: grava o mesmo, sem o canal, para o usuário não perder o que digitou.
            avisos(
                host,
                &sem_repetir(&[avisos_conf.as_slice(), avisos_do_calculo.as_slice()]),
            );
            let parte = Parte {
                texto: &texto,
                arquivo: do_arquivo.as_ref(),
                canal: None,
            };
            match gravar_no_grupo(host, &parte) {
                Err((motivo_grupo, mudou)) => {
                    host.push_error(&mensagem_de_falha(&motivo_grupo, mudou));
                }
                Ok(feito) => {
                    avisos(
                        host,
                        &avisos_de_fonte(
                            era_desenho,
                            era_landxml,
                            do_arquivo.is_some(),
                            feito.apagados,
                        ),
                    );
                    host.push_error(&format!(
                        "{COMANDO}: {motivo} (os dados ficaram gravados; corrija e rode {COMANDO} de novo)"
                    ));
                }
            }
            return;
        }
    };

    // e. Um grupo de desfazer com tudo.
    let parte = Parte {
        texto: &texto,
        arquivo: do_arquivo.as_ref(),
        canal: Some((&calculado, projeto.comprimento_estaca)),
    };
    let feito = match gravar_no_grupo(host, &parte) {
        Ok(feito) => feito,
        Err((motivo, mudou)) => {
            host.push_error(&mensagem_de_falha(&motivo, mudou));
            return;
        }
    };
    let desenhado = feito.desenhado.unwrap_or_default();

    // g. Mensagens do canal (cada aviso uma vez) e, fora do grupo, os volumes. Os volumes não repetem o
    // que o canal já deu, e não mostram a frase de LandXML mudado (M7): a janela já traz o arquivo que vale.
    let do_canal = sem_repetir(&[
        avisos_conf.as_slice(),
        avisos_do_projeto.as_slice(),
        calculado.avisos.as_slice(),
        desenhado.avisos.as_slice(),
    ]);
    let mut ja_mostrados = do_canal.clone();
    ja_mostrados.push(AVISO_LANDXML_MUDOU.to_owned());
    avisos(host, &do_canal);
    avisos(
        host,
        &avisos_de_fonte(
            era_desenho,
            era_landxml,
            do_arquivo.is_some(),
            feito.apagados,
        ),
    );
    host.push_info(&resumo_do_canal(
        COMANDO,
        &CONTEXTO_CANAL,
        projeto.comprimento_estaca,
        &calculado.corredor,
        &desenhado,
    ));
    let volumes_ok = volumes::executar_em(
        host,
        COMANDO,
        projeto_dwg::NOME,
        PAINEL_VOLUMES,
        "TRSul: volumes",
        "volumes",
        &ja_mostrados,
    );
    if feito.superficies_velhas {
        host.push_info(
            "aviso: o canal e os volumes usam o arquivo novo, mas as superfícies do desenho podem ser do arquivo antigo; se forem, apague-as e rode TRS_CANALCOMPLETO de novo",
        );
    }
    if volumes_ok {
        host.push_info(&format!(
            "{COMANDO}: pronto. Desfazer uma vez tira o canal e os dados do projeto; o CSV e o painel de volumes ficam. Salve o desenho para guardar."
        ));
    } else {
        host.push_info(&format!(
            "{COMANDO}: canal desenhado; os volumes não saíram (veja o erro acima)"
        ));
    }
}

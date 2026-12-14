//! Comando `TRS_HIDRAULICA` (passo 4D, D4): janela com vazão, n de Manning e a adução (elementos do
//! circuito numa tabela), grava no projeto do desenho num grupo de desfazer e calcula o canal e o
//! circuito. `TRS_HIDRAULICA_EXECUTAR` é o comando interno que faz a gravação.
//!
//! A parte pura (`padroes`, `aplicar`, `mudancas`, `valor_do_elemento`) não usa `HostApi`.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::time::Instant;

#[cfg(test)]
use civil_cli::hidraulica_do_projeto;
use civil_cli::projeto::conferir_rascunho;
use civil_cli::{Corpo, ErroCli, hidraulica_do_projeto_com};
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue};
use ocs_plugin_api::host::{CommandStep, HostApi, InteractiveCommand};

use crate::canal::avisos;
use crate::csv_saida::{gravar_ao_lado, nome_do_desenho};
use crate::importar_landxml::{Guarda, avisar_aecc, guardar, tirar};
use crate::painel::{
    PAINEL_HIDRAULICA, blocos_da_hidraulica, linhas_csv, marcar_falha, mostrar, painel_hidraulica,
    sem_repetir, situacao_hidraulica,
};
use crate::projeto::{gravar_texto, texto_do_desenho, vencido};
use crate::projeto_calculo::{entrada_da_fonte, projeto_para_calcular};
#[cfg(test)]
use crate::projeto_texto::CABECALHO;
use crate::projeto_texto::{definir, valor};
use crate::pulso::com_pulso;

/// Comando do usuário.
pub(crate) const COMANDO: &str = "TRS_HIDRAULICA";
/// Comando interno que grava e calcula.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_HIDRAULICA_EXECUTAR";
/// Nome do grupo de desfazer.
const ROTULO_DESFAZER: &str = "TRSul: hidráulica";
/// Id da tabela dos elementos da adução (fora dos `Fields`, no nível de cima da resposta).
const ID_ELEMENTOS: &str = "aducao.elementos";
/// Texto de ajuda da janela.
const TEXTO_JANELA: &str = "Vazão e n de Manning do canal de desvio e, se houver, o circuito de adução. Vírgula ou ponto decimal. Tudo da adução vazio = sem adução. Tipos: conduto (comprimento, diâmetro, fórmula manning com n ou darcy com rugosidade), localizada (K e área) e canal (comprimento, largura do fundo, taludes, altura máx., n e declividade). Se algo estiver errado, a janela fecha e nada é gravado.";
/// Opções do sentido da água (índice 0 = crescente, 1 = decrescente).
const SENTIDOS: [&str; 2] = [
    "Para as estacas maiores (crescente)",
    "Para as estacas menores (decrescente)",
];

/// Colunas da tabela da adução: (cabeçalho, campo do `aducao.N`). A ordem importa (ida e volta).
pub(crate) const COLUNAS: [(&str, &str); 14] = [
    ("Tipo", "tipo"),
    ("Rótulo", "rotulo"),
    ("Comprimento (m)", "comprimento"),
    ("Diâmetro (m)", "diametro"),
    ("Largura do fundo (m)", "largura_fundo"),
    ("Talude esq. (H/V)", "talude_esquerdo"),
    ("Talude dir. (H/V)", "talude_direito"),
    ("Altura máx. (m)", "altura_maxima"),
    ("Fórmula", "formula"),
    ("n", "n"),
    ("Rugosidade (m)", "rugosidade"),
    ("Declividade (m/m)", "declividade"),
    ("K", "k"),
    ("Área (m²)", "area"),
];

/// Número máximo de elementos da adução.
pub(crate) const MAX_ELEMENTOS: usize = 200;

/// Campos de texto: (id, rótulo, chave do projeto).
pub(crate) const CAMPOS: [(&str, &str, &str); 4] = [
    ("canal.vazao", "Vazão do canal (m³/s)", "hidraulica.vazao"),
    ("canal.n", "n de Manning do canal", "canal.n"),
    ("aducao.vazao", "Vazão da adução (m³/s)", "aducao.vazao"),
    (
        "aducao.queda_bruta",
        "Queda bruta (m)",
        "aducao.queda_bruta",
    ),
];

/// Pedido da janela: valores dos campos, sentido (0 crescente, 1 decrescente) e a tabela da adução.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Dados {
    /// Texto de cada campo de `CAMPOS`, por id.
    pub(crate) campos: BTreeMap<String, String>,
    /// Índice da opção de sentido.
    pub(crate) sentido: usize,
    /// Linhas da tabela da adução (cada uma com `COLUNAS.len()` células).
    pub(crate) elementos: Vec<Vec<String>>,
}

/// Pedido guardado pela janela, à espera do comando interno.
static PENDENTE_HIDRAULICA: Guarda<Dados> = Mutex::new(None);

/// Cabeçalho da coluna `i`, ou vazio.
fn cabecalho(i: usize) -> &'static str {
    COLUNAS.get(i).map_or("", |(h, _)| *h)
}

/// Campo de texto aparado; ausente é vazio.
fn lido<'a>(d: &'a Dados, id: &str) -> &'a str {
    d.campos.get(id).map_or("", |v| v.trim())
}

/// Rótulo do campo de `CAMPOS`.
fn rotulo_do_campo(id: &str) -> &'static str {
    CAMPOS
        .iter()
        .find(|(i, _, _)| *i == id)
        .map_or("", |(_, r, _)| *r)
}

/// Células de um `aducao.N` (texto depois do `=`): o tipo na coluna 0; cada `campo=valor` na coluna
/// do campo. Pedaço sem `=` ou campo sem coluna é ignorado.
fn celulas_do_elemento(texto: &str) -> Vec<String> {
    let mut celulas = vec![String::new(); COLUNAS.len()];
    let mut partes = texto.split(';');
    let tipo = partes.next().unwrap_or("").trim();
    if let Some(c) = celulas.get_mut(0) {
        *c = tipo.to_owned();
    }
    for parte in partes {
        let Some((campo, v)) = parte.split_once('=') else {
            continue;
        };
        let campo = campo.trim();
        if let Some(pos) = COLUNAS.iter().position(|(_, c)| *c == campo)
            && let Some(c) = celulas.get_mut(pos)
        {
            *c = v.trim().to_owned();
        }
    }
    celulas
}

/// Valores atuais do projeto para a janela. Elementos: todo `aducao.N` existente, na ordem crescente
/// de N (buracos pulados).
pub(crate) fn padroes(texto: &str) -> Dados {
    let campos = CAMPOS
        .iter()
        .map(|(id, _, chave)| ((*id).to_owned(), valor(texto, chave).unwrap_or_default()))
        .collect();
    let sentido = match valor(texto, "canal.sentido") {
        Some(v) if v.eq_ignore_ascii_case("decrescente") => 1,
        _ => 0,
    };
    let mut elementos = Vec::new();
    for n in 1..=MAX_ELEMENTOS {
        if let Some(v) = valor(texto, &format!("aducao.{n}")) {
            elementos.push(celulas_do_elemento(&v));
        }
    }
    Dados {
        campos,
        sentido,
        elementos,
    }
}

/// Uma linha da tabela → valor do `aducao.N`. `Ok(None)` se todas as células estão vazias. `numero`
/// é a posição da linha na tabela, a partir de 1.
pub(crate) fn valor_do_elemento(
    numero: usize,
    celulas: &[String],
) -> Result<Option<String>, String> {
    let cel: Vec<String> = (0..COLUNAS.len())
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
        if c.contains(';') || c.chars().any(char::is_control) {
            return Err(format!(
                "elemento {numero}: a célula «{}» não pode ter ;",
                cabecalho(i)
            ));
        }
    }
    let tipo = cel.first().cloned().unwrap_or_default();
    if tipo.contains('=') {
        return Err(format!(
            "elemento {numero}: a célula «{}» não pode ter =",
            cabecalho(0)
        ));
    }
    if tipo.is_empty() {
        return Err(format!(
            "elemento {numero}: preencha o tipo (conduto, localizada ou canal)"
        ));
    }
    let mut saida = tipo;
    for (i, (_, campo)) in COLUNAS.iter().enumerate().skip(1) {
        if let Some(v) = cel.get(i)
            && !v.is_empty()
        {
            saida.push_str(&format!("; {campo}={v}"));
        }
    }
    Ok(Some(saida))
}

/// Mudanças no projeto a partir do pedido, na ordem em que são gravadas: vazão e n do canal,
/// sentido, adução (vazão e queda), os `aducao.N` antigos apagados e os novos no fim.
pub(crate) fn mudancas(
    d: &Dados,
    texto_atual: &str,
) -> Result<Vec<(String, Option<String>)>, String> {
    for (id, rotulo, _) in CAMPOS {
        if lido(d, id).chars().any(char::is_control) {
            return Err(format!("o campo «{rotulo}» tem caractere inválido"));
        }
    }
    let mut ativos: Vec<String> = Vec::new();
    for (i, linha) in d.elementos.iter().enumerate() {
        if let Some(v) = valor_do_elemento(i + 1, linha)? {
            ativos.push(v);
        }
    }
    if ativos.len() > MAX_ELEMENTOS {
        return Err(format!("no máximo {MAX_ELEMENTOS} elementos na adução"));
    }
    let opcional = |id: &str| {
        let v = lido(d, id);
        (!v.is_empty()).then(|| v.to_owned())
    };
    let mut saida: Vec<(String, Option<String>)> = vec![
        ("hidraulica.vazao".to_owned(), opcional("canal.vazao")),
        ("canal.n".to_owned(), opcional("canal.n")),
        (
            "canal.sentido".to_owned(),
            (d.sentido == 1).then(|| "decrescente".to_owned()),
        ),
        ("aducao.vazao".to_owned(), opcional("aducao.vazao")),
        (
            "aducao.queda_bruta".to_owned(),
            opcional("aducao.queda_bruta"),
        ),
    ];
    for n in 1..=MAX_ELEMENTOS {
        let chave = format!("aducao.{n}");
        if valor(texto_atual, &chave).is_some() {
            saida.push((chave, None));
        }
    }
    for (i, v) in ativos.into_iter().enumerate() {
        saida.push((format!("aducao.{}", i + 1), Some(v)));
    }
    Ok(saida)
}

/// `mudancas` aplicadas ao texto atual do projeto (com `definir`, que preserva as outras linhas).
pub(crate) fn aplicar(d: &Dados, texto_atual: &str) -> Result<String, String> {
    let mudancas = mudancas(d, texto_atual)?;
    let pares: Vec<(&str, Option<&str>)> = mudancas
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_deref()))
        .collect();
    Ok(definir(texto_atual, &pares))
}

/// Valor de um id na resposta: no nível de cima ou dentro de um `Fields`.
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

/// Monta o pedido a partir da resposta da janela. Sem a tabela da adução, é erro.
pub(crate) fn dados_da_resposta(mapa: &HashMap<String, DialogValue>) -> Result<Dados, String> {
    let mut campos = BTreeMap::new();
    for (id, _, _) in CAMPOS {
        let v = match valor_da_resposta(mapa, id) {
            Some(DialogValue::Text(s)) => s.clone(),
            _ => String::new(),
        };
        campos.insert(id.to_owned(), v);
    }
    let sentido = match valor_da_resposta(mapa, "canal.sentido") {
        Some(DialogValue::Choice { index, .. }) => *index,
        _ => 0,
    };
    let elementos = match mapa.get(ID_ELEMENTOS) {
        Some(DialogValue::Table(linhas)) => linhas.clone(),
        _ => {
            return Err(
                "a janela não devolveu a tabela da adução; rode TRS_HIDRAULICA de novo".to_owned(),
            );
        }
    };
    Ok(Dados {
        campos,
        sentido,
        elementos,
    })
}

/// Campo de texto da janela.
fn campo_texto(id: &str, padrao: &str) -> DialogControl {
    DialogControl::Text {
        id: id.to_owned(),
        label: rotulo_do_campo(id).to_owned(),
        default: padrao.to_owned(),
    }
}

/// Janela `TRS_HIDRAULICA`: vazão e n do canal com o sentido, a vazão e a queda da adução, e a
/// tabela dos elementos.
#[derive(Debug)]
pub(crate) struct JanelaHidraulica {
    /// Valores atuais (padrões da janela).
    pub(crate) dados: Dados,
}

impl JanelaHidraulica {
    fn dialogo(&self) -> DialogDef {
        let d = &self.dados;
        let padrao = |id: &str| d.campos.get(id).cloned().unwrap_or_default();
        let canal = vec![
            campo_texto("canal.vazao", &padrao("canal.vazao")),
            campo_texto("canal.n", &padrao("canal.n")),
            DialogControl::Choice {
                id: "canal.sentido".to_owned(),
                label: "Sentido da água".to_owned(),
                options: SENTIDOS.iter().map(|s| (*s).to_owned()).collect(),
                default_index: d.sentido,
            },
        ];
        let aducao = vec![
            campo_texto("aducao.vazao", &padrao("aducao.vazao")),
            campo_texto("aducao.queda_bruta", &padrao("aducao.queda_bruta")),
        ];
        DialogDef::new("TRSul: hidráulica do canal")
            .width(1280.0)
            .with_row(DialogRow::single(DialogControl::InfoText {
                text: TEXTO_JANELA.to_owned(),
                align_h: None,
            }))
            .with_row(DialogRow::single(DialogControl::Fields {
                id: "canal".to_owned(),
                title: Some("Canal de desvio".to_owned()),
                controls: canal,
                collapsed: false,
            }))
            .with_row(DialogRow::single(DialogControl::Fields {
                id: "aducao".to_owned(),
                title: Some("Adução".to_owned()),
                controls: aducao,
                collapsed: false,
            }))
            .with_row(DialogRow::single(DialogControl::Table {
                id: ID_ELEMENTOS.to_owned(),
                label: Some("Elementos do circuito, na ordem da água".to_owned()),
                headers: COLUNAS.iter().map(|(h, _)| (*h).to_owned()).collect(),
                rows: d.elementos.clone(),
                allow_add: true,
                allow_delete: true,
            }))
    }
}

impl InteractiveCommand for JanelaHidraulica {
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
                guardar(&PENDENTE_HIDRAULICA, dados_da_resposta(&mapa));
                CommandStep::Dispatch(COMANDO_EXECUTAR.into())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

/// Comando `TRS_HIDRAULICA`: recusa AECC, lê o projeto e abre a janela com os valores atuais.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    avisar_aecc(host, COMANDO);
    let texto = match texto_do_desenho(host) {
        Ok(t) => t.unwrap_or_default(),
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    host.start_interactive(Box::new(JanelaHidraulica {
        dados: padroes(&texto),
    }));
}

/// Comando interno `TRS_HIDRAULICA_EXECUTAR`: trata só o pedido guardado e chama `executar_com`.
pub(crate) fn executar(host: &mut dyn HostApi) {
    let pendente = match tirar(&PENDENTE_HIDRAULICA) {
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

/// Grava o pedido no projeto do desenho (num grupo de desfazer) e calcula. Erro de validação não
/// grava nada; erro do cálculo depois de gravar sai como aviso, com o painel marcado.
pub(crate) fn executar_com(host: &mut dyn HostApi, dados: Dados) {
    avisar_aecc(host, COMANDO);
    let base = match texto_do_desenho(host) {
        Ok(t) => t.unwrap_or_else(|| crate::projeto::base_inicial_do_desenho(host, COMANDO)),
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let texto = match aplicar(&dados, &base) {
        Ok(t) => t,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let avisos_da_conferencia = match conferir_rascunho(&texto) {
        Ok(a) => a,
        Err(erro) => {
            host.push_error(&format!("{COMANDO}: dados inválidos: {erro}"));
            return;
        }
    };
    host.begin_undo_group(ROTULO_DESFAZER);
    let gravado = gravar_texto(host, &texto);
    host.end_undo_group();
    if let Err(motivo) = gravado {
        host.push_error(&format!(
            "{COMANDO}: não foi possível gravar a hidráulica no desenho: {motivo}"
        ));
        return;
    }
    host.set_dirty();
    host.push_info(
        "Vazão, n e adução gravados no projeto do desenho. Salve o desenho para guardar.",
    );
    avisos(host, &avisos_da_conferencia);
    calcular_e_mostrar(host, &avisos_da_conferencia);
}

/// Calcula a hidráulica do projeto gravado e mostra o painel e o CSV. `ja_mostrados` são os avisos
/// da conferência, que já saíram: o cálculo não os repete.
fn calcular_e_mostrar(host: &mut dyn HostApi, ja_mostrados: &[String]) {
    let (projeto, fonte, avisos_do_projeto) = match projeto_para_calcular(host) {
        Ok(lido) => lido,
        Err(motivo) => {
            marcar_falha(host, PAINEL_HIDRAULICA);
            host.push_info(&format!("aviso: hidráulica não calculada: {motivo}"));
            return;
        }
    };
    let para_o_fio = projeto.clone();
    let calculado = com_pulso(host, "calculando a hidráulica", move || {
        let entrada = entrada_da_fonte(&para_o_fio, &fonte)?;
        hidraulica_do_projeto_com(&para_o_fio, &entrada)
    });
    let resultado: Result<Corpo, ErroCli> = match calculado {
        None => {
            let mut lista = avisos_do_projeto.clone();
            lista.retain(|a| !ja_mostrados.contains(a));
            avisos(host, &lista);
            marcar_falha(host, PAINEL_HIDRAULICA);
            host.push_error(&format!("{COMANDO}: o cálculo falhou sem resposta"));
            return;
        }
        Some(r) => r,
    };
    let arquivo = nome_do_desenho(host);
    match resultado {
        Ok(corpo) => {
            let (texto_csv, aviso_csv) = gravar_ao_lado(host, "hidraulica", &corpo.csv);
            let mut lista = sem_repetir(&[avisos_do_projeto.as_slice(), corpo.avisos.as_slice()]);
            if let Some(aviso) = aviso_csv
                && !lista.contains(&aviso)
            {
                lista.push(aviso);
            }
            lista.retain(|a| !ja_mostrados.contains(a));
            avisos(host, &lista);
            let situacao = situacao_hidraulica(&arquivo, &corpo.csv, &texto_csv, false);
            let painel = painel_hidraulica(&corpo.csv, &situacao, None);
            if let Err(motivo) = mostrar(host, painel) {
                host.push_error(&format!("{COMANDO}: {motivo}"));
                return;
            }
            let (canal, circuito) = blocos_da_hidraulica(&corpo.csv);
            let trechos: Vec<Vec<String>> = linhas_csv(canal).into_iter().skip(1).collect();
            let com_erro = trechos
                .iter()
                .filter(|t| t.get(16).is_some_and(|c| !c.is_empty()))
                .count();
            host.push_info(&format!(
                "{COMANDO}: {} trechos, {com_erro} com erro; painel «TRSul: hidráulica»",
                trechos.len()
            ));
            if let Some(bloco) = circuito {
                let (mut perda, mut queda) = (String::new(), String::new());
                for linha in linhas_csv(bloco) {
                    let primeira = linha.first().map_or("", String::as_str);
                    let valor = linha.get(2).cloned().unwrap_or_default();
                    match primeira {
                        "TOTAL" => perda = valor,
                        "QUEDA_LIQUIDA" => queda = valor,
                        _ => {}
                    }
                }
                host.push_info(&format!(
                    "{COMANDO}: adução com perda total {perda} m e queda líquida {queda} m"
                ));
            }
        }
        Err(erro) if !erro.parcial.is_empty() => {
            let (texto_csv, aviso_csv) = gravar_ao_lado(host, "hidraulica", &erro.parcial);
            let mut lista = sem_repetir(&[avisos_do_projeto.as_slice(), erro.avisos.as_slice()]);
            if let Some(aviso) = aviso_csv
                && !lista.contains(&aviso)
            {
                lista.push(aviso);
            }
            lista.retain(|a| !ja_mostrados.contains(a));
            avisos(host, &lista);
            let situacao = situacao_hidraulica(&arquivo, &erro.parcial, &texto_csv, true);
            let painel = painel_hidraulica(&erro.parcial, &situacao, Some(&erro.mensagem));
            if let Err(motivo) = mostrar(host, painel) {
                host.push_error(&format!("{COMANDO}: {motivo}"));
            }
            host.push_error(&format!("{COMANDO}: {}", erro.mensagem));
        }
        Err(erro) => {
            let mut lista = sem_repetir(&[avisos_do_projeto.as_slice(), erro.avisos.as_slice()]);
            lista.retain(|a| !ja_mostrados.contains(a));
            avisos(host, &lista);
            marcar_falha(host, PAINEL_HIDRAULICA);
            host.push_error(&format!("{COMANDO}: {}", erro.mensagem));
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use crate::teste_host::{host_com_projeto, host_com_texto};

    const EXEMPLO: &str = include_str!("../../civil_cli/exemplos/projeto-exemplo.txt");

    fn celulas(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    fn com_elementos(texto: &str, linhas: Vec<Vec<String>>) -> Dados {
        let mut d = padroes(texto);
        d.elementos = linhas;
        d
    }

    #[test]
    fn h1_padroes_do_exemplo() {
        let d = padroes(EXEMPLO);
        assert_eq!(lido(&d, "canal.vazao"), "40");
        assert_eq!(lido(&d, "canal.n"), "0,018");
        assert_eq!(lido(&d, "aducao.vazao"), "30");
        assert_eq!(lido(&d, "aducao.queda_bruta"), "30");
        assert_eq!(d.sentido, 0);
        assert_eq!(d.elementos.len(), 4);
        assert_eq!(
            d.elementos[3],
            celulas(&[
                "canal", "Fuga", "150", "", "8", "1,5", "1,5", "4", "", "0,025", "", "0,001", "",
                ""
            ])
        );
        assert_eq!(
            d.elementos[1],
            celulas(&[
                "localizada",
                "Grade",
                "",
                "",
                "",
                "",
                "",
                "",
                "",
                "",
                "",
                "",
                "0,3",
                "12"
            ])
        );
    }

    #[test]
    fn h2_ida_e_volta_do_exemplo_e_byte_a_byte() {
        let d = padroes(EXEMPLO);
        assert_eq!(aplicar(&d, EXEMPLO).unwrap(), EXEMPLO);
    }

    #[test]
    fn h3_valor_do_elemento() {
        assert_eq!(valor_do_elemento(1, &celulas(&[""; 14])).unwrap(), None);
        let sem_tipo = celulas(&["", "x"]);
        let erro = valor_do_elemento(1, &sem_tipo).unwrap_err();
        assert!(erro.contains("preencha o tipo"), "{erro}");
        let com_ponto_e_virgula = celulas(&["conduto", "a;b"]);
        let erro = valor_do_elemento(2, &com_ponto_e_virgula).unwrap_err();
        assert!(erro.contains("«Rótulo» não pode ter ;"), "{erro}");
        let com_igual = celulas(&["conduto", "a=b"]);
        assert_eq!(
            valor_do_elemento(1, &com_igual).unwrap(),
            Some("conduto; rotulo=a=b".to_owned())
        );
        let tipo_com_igual = celulas(&["con=duto", "x"]);
        let erro = valor_do_elemento(1, &tipo_com_igual).unwrap_err();
        assert!(erro.contains("não pode ter ="), "{erro}");
        let conduto = celulas(&[
            "conduto", "Tomada", "100", "4", "", "", "", "", "manning", "0,012", "", "", "", "",
        ]);
        assert_eq!(
            valor_do_elemento(1, &conduto).unwrap(),
            Some(
                "conduto; rotulo=Tomada; comprimento=100; diametro=4; formula=manning; n=0,012"
                    .to_owned()
            )
        );
    }

    #[test]
    fn h4_tirar_elementos_renumera_e_apaga_os_antigos() {
        let d = padroes(EXEMPLO);
        let dois = com_elementos(EXEMPLO, d.elementos[..2].to_vec());
        let novo = aplicar(&dois, EXEMPLO).unwrap();
        assert!(novo.lines().any(|l| l.starts_with("aducao.1 = ")));
        assert!(novo.lines().any(|l| l.starts_with("aducao.2 = ")));
        assert!(!novo.lines().any(|l| l.starts_with("aducao.3 = ")));
        assert!(!novo.lines().any(|l| l.starts_with("aducao.4 = ")));

        let mut linhas = d.elementos.clone();
        linhas[0] = celulas(&[""; 14]);
        let tres = com_elementos(EXEMPLO, linhas[..4].to_vec());
        let novo = aplicar(&tres, EXEMPLO).unwrap();
        assert!(novo.contains("aducao.1 = localizada; rotulo=Grade; k=0,3; area=12\n"));
        assert!(novo.contains("aducao.3 = "));
        assert!(!novo.lines().any(|l| l.starts_with("aducao.4 = ")));
    }

    #[test]
    fn h5_sentido_decrescente_e_volta() {
        let mut d = padroes(EXEMPLO);
        d.sentido = 1;
        let novo = aplicar(&d, EXEMPLO).unwrap();
        assert!(novo.contains("canal.sentido = decrescente"));
        d.sentido = 0;
        let volta = aplicar(&d, &novo).unwrap();
        assert!(!volta.lines().any(|l| l.starts_with("canal.sentido =")));
    }

    #[test]
    fn h6_campo_vazio_apaga_e_controle_e_erro() {
        let mut d = padroes(EXEMPLO);
        d.campos.insert("canal.vazao".to_owned(), String::new());
        let novo = aplicar(&d, EXEMPLO).unwrap();
        assert!(!novo.lines().any(|l| l.starts_with("hidraulica.vazao")));
        let mut e = padroes(EXEMPLO);
        e.campos
            .insert("canal.vazao".to_owned(), "4\u{7}".to_owned());
        let erro = aplicar(&e, EXEMPLO).unwrap_err();
        assert_eq!(
            erro,
            "o campo «Vazão do canal (m³/s)» tem caractere inválido"
        );
    }

    #[test]
    fn h7_mais_de_200_elementos_e_erro() {
        let linha = celulas(&[
            "localizada",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "0,3",
            "12",
        ]);
        let d = com_elementos(EXEMPLO, vec![linha; 201]);
        let erro = aplicar(&d, EXEMPLO).unwrap_err();
        assert_eq!(erro, "no máximo 200 elementos na adução");
    }

    #[test]
    fn h8_numeracao_com_buraco_no_texto() {
        let texto = "aducao.1 = localizada; k=0,3; area=12\naducao.3 = localizada; k=0,5; area=2\n";
        let d = padroes(texto);
        assert_eq!(d.elementos.len(), 2);
        let novo = aplicar(&d, texto).unwrap();
        assert!(novo.lines().any(|l| l.starts_with("aducao.1 = ")));
        assert!(novo.lines().any(|l| l.starts_with("aducao.2 = ")));
        assert!(!novo.lines().any(|l| l.starts_with("aducao.3 = ")));
    }

    #[test]
    fn w1_interno_sem_pedido_responde_e_nao_grava() {
        let mut h = crate::teste_host::FakeHost::default();
        executar(&mut h);
        assert_eq!(
            h.erros,
            vec!["TRS_HIDRAULICA_EXECUTAR é interno; use TRS_HIDRAULICA".to_owned()]
        );
        assert!(h.eventos.is_empty());
    }

    #[test]
    fn w2_executar_com_grava_no_grupo_e_mostra_o_painel() {
        let mut h = host_com_projeto("5", "hidraulica.vazao = 10\ncanal.n = 0,015\n");
        let mut d = padroes(&texto_do_desenho(&h).unwrap().unwrap());
        d.campos.insert("canal.vazao".to_owned(), "12".to_owned());
        executar_com(&mut h, d);
        assert!(
            h.eventos.contains(&"begin:TRSul: hidráulica".to_owned()),
            "{:?}",
            h.eventos
        );
        assert!(h.eventos.contains(&"end".to_owned()));
        assert!(h.sujo);
        let texto = texto_do_desenho(&h).unwrap().unwrap();
        assert!(texto.contains("hidraulica.vazao = 12"), "{texto}");
        assert!(
            h.infos
                .iter()
                .any(|i| i.contains("Vazão, n e adução gravados")),
            "{:?}",
            h.infos
        );
        assert_eq!(h.paineis.len(), 1);
        assert_eq!(h.paineis[0].id, PAINEL_HIDRAULICA);
    }

    #[test]
    fn w3_elemento_sem_tipo_recusa_antes_de_gravar() {
        let mut h = host_com_projeto("5", "");
        let d = com_elementos(
            "",
            vec![celulas(&[
                "", "x", "", "", "", "", "", "", "", "", "", "", "", "",
            ])],
        );
        executar_com(&mut h, d);
        assert!(
            h.erros
                .first()
                .is_some_and(|e| e.starts_with("TRS_HIDRAULICA: elemento 1: preencha o tipo")),
            "{:?}",
            h.erros
        );
        assert!(!h.eventos.iter().any(|e| e.starts_with("begin:")));
    }

    #[test]
    fn w4_sem_projeto_completo_grava_e_avisa_que_nao_calculou() {
        let mut h = host_com_texto(CABECALHO);
        let mut d = Dados::default();
        d.campos.insert("canal.vazao".to_owned(), "5".to_owned());
        executar_com(&mut h, d);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert!(h.eventos.contains(&"begin:TRSul: hidráulica".to_owned()));
        assert!(h.sujo);
        assert!(
            h.infos
                .iter()
                .any(|i| i.starts_with("aviso: hidráulica não calculada: ")),
            "{:?}",
            h.infos
        );
    }

    #[test]
    fn aviso_da_leitura_nao_sai_duas_vezes() {
        let mut h = host_com_projeto("5", "hidraulica.vazao = 10\ncanal.n = 0,015\n");
        let mut d = padroes(&texto_do_desenho(&h).unwrap().unwrap());
        d.campos
            .insert("canal.vazao".to_owned(), "1.500".to_owned());
        executar_com(&mut h, d);
        let n = h
            .infos
            .iter()
            .filter(|i| i.contains("«1.500» é lido como"))
            .count();
        assert_eq!(n, 1, "{:?}", h.infos);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes_rev1 {
    use super::*;
    use crate::painel::AVISO_FALHOU;
    use crate::teste_host::{FakeHost, host_com_projeto, host_com_texto};
    use ocs_plugin_api::dialog::PanelDef;

    const EXEMPLO: &str = include_str!("../../civil_cli/exemplos/projeto-exemplo.txt");

    /// O exemplo com o `landxml` absoluto (o do arquivo é relativo à pasta dele).
    fn exemplo_absoluto() -> String {
        let sint = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../civil_cli/tests/dados/sintetico.xml"
        );
        let mut t: String = EXEMPLO
            .lines()
            .map(|l| {
                if l.starts_with("landxml") {
                    format!("landxml = {sint}")
                } else {
                    l.to_owned()
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        t.push('\n');
        t
    }

    fn falha_marcada(h: &FakeHost, id: &str) -> bool {
        h.atualizacoes.iter().any(|(i, v)| {
            i == id && v.get("situacao") == Some(&DialogValue::Text(AVISO_FALHOU.to_owned()))
        })
    }

    fn situacao_de(p: &PanelDef) -> String {
        p.controls
            .iter()
            .find_map(|c| match c {
                DialogControl::Label { id, text, .. } if id == "situacao" => Some(text.clone()),
                _ => None,
            })
            .unwrap()
    }

    fn infos_do_painel(p: &PanelDef) -> Vec<String> {
        p.controls
            .iter()
            .filter_map(|c| match c {
                DialogControl::InfoText { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    fn pasta(nome: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("trsul-4d-rev1-{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn r6_w_exemplo_completo_infos_exatas_e_csv_ao_lado() {
        let texto = exemplo_absoluto();
        let dir = pasta("r6");
        let mut h = host_com_texto(&texto);
        h.caminho = Some(dir.join("c.dwg"));
        executar_com(&mut h, padroes(&texto));
        let csv = std::fs::read(dir.join("c-hidraulica.csv"));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert!(
            h.infos.contains(
                &"TRS_HIDRAULICA: 2 trechos, 0 com erro; painel «TRSul: hidráulica»".to_owned()
            ),
            "{:?}",
            h.infos
        );
        assert!(
            h.infos.contains(
                &"TRS_HIDRAULICA: adução com perda total 0,664 m e queda líquida 29,336 m"
                    .to_owned()
            ),
            "{:?}",
            h.infos
        );
        let p = civil_cli::projeto::Projeto::ler(&texto, std::path::Path::new("")).unwrap();
        let esperado = hidraulica_do_projeto(&p).unwrap().csv;
        let bytes = csv.unwrap();
        assert_eq!(&bytes[3..], esperado.as_bytes());
    }

    #[test]
    fn r7_w_erro_na_aducao_mostra_o_parcial_e_da_erro() {
        let texto = exemplo_absoluto();
        let dir = pasta("r7");
        let mut h = host_com_texto(&texto);
        h.caminho = Some(dir.join("c.dwg"));
        let mut d = padroes(&texto);
        d.campos
            .insert("aducao.vazao".to_owned(), "3000".to_owned());
        executar_com(&mut h, d);
        let csv = std::fs::read(dir.join("c-hidraulica.csv"));
        let _ = std::fs::remove_dir_all(&dir);
        let msg = "adução: a vazão não cabe na seção até a altura máxima";
        assert_eq!(h.erros, vec![format!("TRS_HIDRAULICA: {msg}")]);
        assert!(h.eventos.contains(&"begin:TRSul: hidráulica".to_owned()));
        assert_eq!(h.paineis.len(), 1);
        let painel = &h.paineis[0];
        assert!(
            situacao_de(painel).ends_with(" · adução com erro"),
            "{}",
            situacao_de(painel)
        );
        assert!(infos_do_painel(painel).contains(&format!("Adução: não calculada. {msg}")));
        assert!(
            !h.infos.iter().any(|i| i.starts_with("TRS_HIDRAULICA: ")),
            "{:?}",
            h.infos
        );
        let p = civil_cli::projeto::Projeto::ler(
            &texto_do_desenho(&h).unwrap().unwrap(),
            std::path::Path::new(""),
        )
        .unwrap();
        let parcial = hidraulica_do_projeto(&p).unwrap_err().parcial;
        assert_eq!(&csv.unwrap()[3..], parcial.as_bytes());
    }

    #[test]
    fn r8_w4_rascunho_marca_o_painel_e_nao_mostra() {
        let mut h = host_com_texto(CABECALHO);
        let mut d = Dados::default();
        d.campos.insert("canal.vazao".to_owned(), "5".to_owned());
        executar_com(&mut h, d);
        assert!(h.paineis.is_empty());
        assert!(falha_marcada(&h, PAINEL_HIDRAULICA), "{:?}", h.atualizacoes);
    }

    #[test]
    fn r9_w_sem_vazao_erro_sem_parcial_marca_o_painel() {
        let mut h = host_com_projeto("5", "canal.n = 0,015\n");
        let d = padroes(&texto_do_desenho(&h).unwrap().unwrap());
        executar_com(&mut h, d);
        assert_eq!(
            h.erros,
            vec!["TRS_HIDRAULICA: falta a chave `hidraulica.vazao`".to_owned()]
        );
        assert!(h.paineis.is_empty());
        assert!(falha_marcada(&h, PAINEL_HIDRAULICA), "{:?}", h.atualizacoes);
    }

    #[test]
    fn r10_w_numero_invalido_recusa_antes_de_gravar() {
        let mut h = host_com_projeto("5", "");
        let mut d = Dados::default();
        d.campos.insert("canal.n".to_owned(), "abc".to_owned());
        executar_com(&mut h, d);
        assert_eq!(h.erros.len(), 1, "{:?}", h.erros);
        assert!(
            h.erros[0].starts_with("TRS_HIDRAULICA: dados inválidos: "),
            "{:?}",
            h.erros
        );
        assert!(h.eventos.is_empty(), "{:?}", h.eventos);
    }

    #[test]
    fn r11_h3_controle_na_celula_e_ordem_das_validacoes() {
        let erro = valor_do_elemento(3, &["conduto".to_owned(), "a\u{7}b".to_owned()]).unwrap_err();
        assert_eq!(erro, "elemento 3: a célula «Rótulo» não pode ter ;");
        let erro = valor_do_elemento(1, &["a;=b".to_owned()]).unwrap_err();
        assert_eq!(erro, "elemento 1: a célula «Tipo» não pode ter ;");
    }

    #[test]
    fn r12_h7_exatamente_200_elementos_passa() {
        let linha: Vec<String> = [
            "localizada",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "0,3",
            "12",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        let mut d = padroes(EXEMPLO);
        d.elementos = vec![linha; 200];
        let novo = aplicar(&d, EXEMPLO).unwrap();
        assert!(novo.lines().any(|l| l.starts_with("aducao.200 = ")));
    }

    #[test]
    fn r13_h5_sentido_aparado_e_sem_diferenca_de_maiusculas() {
        assert_eq!(padroes("canal.sentido =  Decrescente \n").sentido, 1);
        assert_eq!(padroes("canal.sentido = crescente\n").sentido, 0);
    }

    #[test]
    fn r14_resposta_da_janela() {
        let mut canal = HashMap::new();
        canal.insert("canal.vazao".to_owned(), DialogValue::Text("12".to_owned()));
        canal.insert("canal.n".to_owned(), DialogValue::Text("0,015".to_owned()));
        canal.insert(
            "canal.sentido".to_owned(),
            DialogValue::Choice {
                index: 1,
                text: SENTIDOS[1].to_owned(),
            },
        );
        let mut aducao = HashMap::new();
        aducao.insert("aducao.vazao".to_owned(), DialogValue::Text("3".to_owned()));
        let linhas = vec![vec!["localizada".to_owned(), "G".to_owned()]];
        let mut mapa = HashMap::new();
        mapa.insert("canal".to_owned(), DialogValue::Fields(canal));
        mapa.insert("aducao".to_owned(), DialogValue::Fields(aducao));
        mapa.insert(ID_ELEMENTOS.to_owned(), DialogValue::Table(linhas.clone()));
        let d = dados_da_resposta(&mapa).unwrap();
        assert_eq!(d.campos.get("canal.vazao").map(String::as_str), Some("12"));
        assert_eq!(d.campos.get("canal.n").map(String::as_str), Some("0,015"));
        assert_eq!(d.campos.get("aducao.vazao").map(String::as_str), Some("3"));
        assert_eq!(
            d.campos.get("aducao.queda_bruta").map(String::as_str),
            Some("")
        );
        assert_eq!(d.sentido, 1);
        assert_eq!(d.elementos, linhas);
        mapa.remove(ID_ELEMENTOS);
        assert_eq!(
            dados_da_resposta(&mapa).unwrap_err(),
            "a janela não devolveu a tabela da adução; rode TRS_HIDRAULICA de novo"
        );
    }

    #[test]
    fn r15_campo_repetido_vale_o_ultimo() {
        let d = padroes("aducao.1 = conduto; n=1; n=2\n");
        assert_eq!(d.elementos[0][9], "2");
    }

    #[test]
    fn r19_aviso_da_leitura_uma_vez_em_todos_os_desfechos_e_os_outros_ficam() {
        let csv_nao_salvo =
            |i: &String| i.starts_with("aviso: ") && i.contains("ainda não foi salvo");
        let leitura = |i: &String, t: &str| {
            i.starts_with("aviso: ") && i.contains(&format!("«{t}» é lido como"))
        };

        // Sucesso (desenho não salvo): aviso da leitura 1 vez, os dois do cálculo e o do CSV, nessa ordem.
        let mut h = host_com_projeto("5", "hidraulica.vazao = 10\ncanal.n = 0,015\n");
        let mut d = padroes(&texto_do_desenho(&h).unwrap().unwrap());
        d.campos
            .insert("canal.vazao".to_owned(), "1.500".to_owned());
        executar_com(&mut h, d);
        let avisos: Vec<&String> = h
            .infos
            .iter()
            .filter(|i| i.starts_with("aviso: "))
            .collect();
        assert_eq!(avisos.len(), 4, "{:?}", h.infos);
        assert!(leitura(avisos[0], "1.500"), "{:?}", h.infos);
        assert!(
            avisos[1].contains("sem superfície de rocha"),
            "{:?}",
            h.infos
        );
        assert!(avisos[2].contains("sem resultado"), "{:?}", h.infos);
        assert!(csv_nao_salvo(avisos[3]), "{:?}", h.infos);

        // Erro na adução (parcial, desenho não salvo): aviso da leitura 1 vez (primeiro), o do CSV por último.
        let texto = exemplo_absoluto();
        let mut h = host_com_texto(&texto);
        let mut d = padroes(&texto);
        d.campos
            .insert("canal.vazao".to_owned(), "1.500".to_owned());
        d.campos
            .insert("aducao.vazao".to_owned(), "3000".to_owned());
        executar_com(&mut h, d);
        assert_eq!(h.erros.len(), 1, "{:?}", h.erros);
        assert!(
            h.erros[0].starts_with("TRS_HIDRAULICA: adução: "),
            "{:?}",
            h.erros
        );
        let avisos: Vec<&String> = h
            .infos
            .iter()
            .filter(|i| i.starts_with("aviso: "))
            .collect();
        assert_eq!(
            avisos.iter().filter(|i| leitura(i, "1.500")).count(),
            1,
            "{:?}",
            h.infos
        );
        assert!(leitura(avisos[0], "1.500"), "{:?}", h.infos);
        assert!(csv_nao_salvo(avisos[avisos.len() - 1]), "{:?}", h.infos);

        // Erro sem parcial (falta a vazão): aviso da leitura 1 vez.
        let mut h = host_com_projeto("5.000", "canal.n = 0,015\n");
        let d = padroes(&texto_do_desenho(&h).unwrap().unwrap());
        executar_com(&mut h, d);
        assert_eq!(
            h.erros,
            vec!["TRS_HIDRAULICA: falta a chave `hidraulica.vazao`".to_owned()]
        );
        let n = h.infos.iter().filter(|i| leitura(i, "5.000")).count();
        assert_eq!(n, 1, "{:?}", h.infos);
    }

    #[test]
    fn sem_projeto_com_uma_superficie_avisa_com_o_comando_da_hidraulica() {
        use ocs_plugin_api::host::document::classes::civil::create::add_tin_surface_from_triangles;
        use ocs_plugin_api::host::document::types::Vector3;

        let mut h = FakeHost::default();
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
        executar_com(&mut h, padroes(""));
        assert!(
            h.infos.contains(
                &"aviso: TRS_HIDRAULICA: fonte = desenho automática (terreno «Terreno», eixo «—», perfil «—»)"
                    .to_owned()
            ),
            "{:?}",
            h.infos
        );
    }
}

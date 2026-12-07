//! Utilidades de XML: abertura do documento, posição de erro, unidades e números.

use std::borrow::Cow;

use civil_base::Ponto3;
use roxmltree::{Document, Node, ParsingOptions, TextPos};

use crate::erro::{ErroLandXml, MotivoErro};

/// Documento já aberto.
pub(crate) type Doc<'a> = Document<'a>;

/// Quantos caracteres de um texto ruim entram na mensagem de erro.
const TRECHO_MAXIMO: usize = 60;

/// Recusa texto maior que `limite`. Separada de [`abrir`] para ser testável sem alocar
/// centenas de megabytes.
pub(crate) fn verificar_tamanho(tamanho: usize, limite: usize) -> Result<(), ErroLandXml> {
    if tamanho > limite {
        return Err(ErroLandXml {
            linha: 0,
            coluna: 0,
            motivo: MotivoErro::ArquivoGrandeDemais { tamanho, limite },
        });
    }
    Ok(())
}

/// Confere o tamanho (contra `limite`), faz o parse (sem DTD, sem entidades externas) e
/// confere a unidade.
pub(crate) fn abrir_com_limite(texto: &str, limite: usize) -> Result<Doc<'_>, ErroLandXml> {
    verificar_tamanho(texto.len(), limite)?;
    let opcoes = ParsingOptions {
        allow_dtd: false,
        ..ParsingOptions::default()
    };
    let doc = Document::parse_with_options(texto, opcoes).map_err(|e| {
        let (linha, coluna) = linha_e_coluna(texto, e.pos());
        ErroLandXml {
            linha,
            coluna,
            motivo: MotivoErro::XmlMalformado(e.to_string()),
        }
    })?;
    verificar_unidades(&doc)?;
    Ok(doc)
}

/// Linha e coluna de `p` em `texto`. O `roxmltree` conta o BOM (`U+FEFF`) como um
/// caractere da coluna na linha 1; aqui ele é descontado, como um editor mostra.
fn linha_e_coluna(texto: &str, p: TextPos) -> (u32, u32) {
    if p.row == 1 && texto.starts_with('\u{feff}') {
        (p.row, p.col.saturating_sub(1).max(1))
    } else {
        (p.row, p.col)
    }
}

/// Erro na posição de início do elemento `no`.
pub(crate) fn erro_em(doc: &Doc<'_>, no: Node<'_, '_>, motivo: MotivoErro) -> ErroLandXml {
    let (linha, coluna) = linha_e_coluna(doc.input_text(), doc.text_pos_at(no.range().start));
    ErroLandXml {
        linha,
        coluna,
        motivo,
    }
}

/// Primeiro filho elemento com esse nome local.
pub(crate) fn filho<'a, 'i>(no: Node<'a, 'i>, nome: &str) -> Option<Node<'a, 'i>> {
    filhos(no, nome).next()
}

/// Filhos elemento com esse nome local, em ordem.
pub(crate) fn filhos<'a, 'i>(no: Node<'a, 'i>, nome: &str) -> impl Iterator<Item = Node<'a, 'i>> {
    no.children()
        .filter(move |n| n.is_element() && n.tag_name().name() == nome)
}

/// Nome local do elemento, como `String` (para mensagens).
pub(crate) fn nome_de(no: Node<'_, '_>) -> String {
    no.tag_name().name().to_owned()
}

/// Atributo `name`, ou texto vazio se não houver.
pub(crate) fn nome_atributo(no: Node<'_, '_>) -> String {
    no.attribute("name").unwrap_or("").to_owned()
}

/// Texto do elemento, ou vazio.
///
/// Se o elemento tem comentário, instrução de processamento ou elemento filho no meio do
/// texto, o texto vem em vários nós: os nós de texto são juntados, em ordem, separados por
/// um espaço (o comentário separa símbolos, não os cola). O conteúdo de elementos filhos
/// não entra.
pub(crate) fn texto_de<'a>(no: Node<'a, '_>) -> Cow<'a, str> {
    let mut nos = no
        .children()
        .filter_map(|n| n.is_text().then(|| n.text()).flatten());
    let Some(primeiro) = nos.next() else {
        return Cow::Borrowed("");
    };
    let Some(segundo) = nos.next() else {
        return Cow::Borrowed(primeiro);
    };
    let mut junto = format!("{primeiro} {segundo}");
    for resto in nos {
        junto.push(' ');
        junto.push_str(resto);
    }
    Cow::Owned(junto)
}

/// Elemento `no` sem o filho/atributo `faltando`.
pub(crate) fn faltando(doc: &Doc<'_>, no: Node<'_, '_>, faltando: &str) -> ErroLandXml {
    erro_em(
        doc,
        no,
        MotivoErro::ReferenciaFaltando {
            elemento: nome_de(no),
            faltando: faltando.to_owned(),
        },
    )
}

/// Exige o arquivo em metros (`Units/Metric` com `linearUnit="meter"`).
fn verificar_unidades(doc: &Doc<'_>) -> Result<(), ErroLandXml> {
    let raiz = doc.root_element();
    let Some(units) = filho(raiz, "Units") else {
        return Err(erro_em(doc, raiz, MotivoErro::UnidadeAusente));
    };
    if let Some(metric) = filho(units, "Metric") {
        return match metric.attribute("linearUnit") {
            Some("meter") => Ok(()),
            Some(outra) => Err(erro_em(
                doc,
                metric,
                MotivoErro::UnidadeNaoSuportada(outra.to_owned()),
            )),
            None => Err(erro_em(doc, metric, MotivoErro::UnidadeAusente)),
        };
    }
    if let Some(imperial) = filho(units, "Imperial") {
        let texto = match imperial.attribute("linearUnit") {
            Some(u) => format!("Imperial ({u})"),
            None => "Imperial".to_owned(),
        };
        return Err(erro_em(
            doc,
            imperial,
            MotivoErro::UnidadeNaoSuportada(texto),
        ));
    }
    Err(erro_em(doc, units, MotivoErro::UnidadeAusente))
}

/// Primeiros caracteres de um texto, para mensagem de erro.
pub(crate) fn abreviar(texto: &str) -> String {
    let t = texto.trim();
    let mut curto: String = t.chars().take(TRECHO_MAXIMO).collect();
    if t.chars().count() > TRECHO_MAXIMO {
        curto.push_str("...");
    }
    curto
}

/// Número `f64` finito de um símbolo; `None` para texto inválido, NaN ou infinito.
pub(crate) fn numero(simbolo: &str) -> Option<f64> {
    simbolo.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Exatamente `N` números finitos separados por espaço.
///
/// Erro: o símbolo inválido ou, se a quantidade estiver errada, o texto todo (abreviado).
pub(crate) fn numeros_exatos<const N: usize>(texto: &str) -> Result<[f64; N], String> {
    let mut saida = [0.0_f64; N];
    let mut simbolos = texto.split_whitespace();
    for casa in &mut saida {
        let s = simbolos.next().ok_or_else(|| abreviar(texto))?;
        *casa = numero(s).ok_or_else(|| abreviar(s))?;
    }
    if simbolos.next().is_some() {
        return Err(abreviar(texto));
    }
    Ok(saida)
}

/// "norte leste \[cota\]": dois ou três números finitos. Sem cota, devolve `None` nela.
pub(crate) fn norte_leste_cota(texto: &str) -> Result<(f64, f64, Option<f64>), String> {
    let mut simbolos = texto.split_whitespace();
    let mut proximo = |obrigatorio: bool| -> Result<Option<f64>, String> {
        match simbolos.next() {
            Some(s) => numero(s).map(Some).ok_or_else(|| abreviar(s)),
            None if obrigatorio => Err(abreviar(texto)),
            None => Ok(None),
        }
    };
    let norte = proximo(true)?;
    let leste = proximo(true)?;
    let cota = proximo(false)?;
    if simbolos.next().is_some() {
        return Err(abreviar(texto));
    }
    match (norte, leste) {
        (Some(n), Some(l)) => Ok((n, l, cota)),
        _ => Err(abreviar(texto)),
    }
}

/// A ÚNICA troca de eixos do LandXML: "norte leste cota" vira x = leste, y = norte,
/// z = cota. Todo ponto lido passa por aqui.
pub(crate) fn ponto_de_norte_leste(norte: f64, leste: f64, cota: f64) -> Ponto3 {
    Ponto3::novo(leste, norte, cota)
}

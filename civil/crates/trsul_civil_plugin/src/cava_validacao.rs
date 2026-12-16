//! Validação da resposta da janela de cava (`TRS_CAVA`): monta o `PedidoCava` a partir dos valores
//! da janela, com as mensagens em português. O texto final e a validação do esquema saem de
//! `CavaDefinicao::ler`, em `cava_desenho`.

use std::collections::HashMap;

use civil_cli::CavaDefinicao;
use civil_cli::formato::ler_numero;
use civil_secao::{ANGULO_LEQUE_MAXIMO, FLECHA_PADRAO};
use ocs_plugin_api::dialog::DialogValue;

use crate::cava::COMANDO_CAVA;
use crate::cava_contorno::{FonteLinha, LinhaCava, PedidoCava};
use crate::cava_janela::{Contexto, ID_PATAMARES, MALHA, PreSelecao, TALUDES};

/// Grupo aninhado da resposta (`Fields`). Campos planos dão erro, para não passar como válido.
fn grupo<'a>(
    valores: &'a HashMap<String, DialogValue>,
    id: &str,
) -> Result<&'a HashMap<String, DialogValue>, String> {
    match valores.get(id) {
        Some(DialogValue::Fields(mapa)) => Ok(mapa),
        _ => Err(format!(
            "a resposta da janela não traz o grupo «{id}» aninhado; rode {COMANDO_CAVA} de novo"
        )),
    }
}

/// Texto aparado de um campo do grupo (vazio se não houver).
fn texto_de(mapa: &HashMap<String, DialogValue>, id: &str) -> String {
    match mapa.get(id) {
        Some(DialogValue::Text(s)) => s.trim().to_owned(),
        _ => String::new(),
    }
}

/// Índice escolhido num `Choice`.
pub(crate) fn escolha_de(mapa: &HashMap<String, DialogValue>, id: &str) -> Option<usize> {
    match mapa.get(id) {
        Some(DialogValue::Choice { index, .. }) => Some(*index),
        _ => None,
    }
}

/// Número de um campo do grupo. Vazio devolve `None` (a chave sai do texto); texto que não é número
/// dá erro com o rótulo. Quando há valor, a chave e o texto entram em `chaves`.
fn campo_numerico(
    grupo: &HashMap<String, DialogValue>,
    chave: &'static str,
    rotulo: &str,
    chaves: &mut Vec<(&'static str, String)>,
) -> Result<Option<f64>, String> {
    let texto = texto_de(grupo, chave);
    if texto.is_empty() {
        return Ok(None);
    }
    let valor = ler_numero(&texto).ok_or_else(|| format!("{rotulo} inválido: «{texto}»"))?;
    chaves.push((chave, texto));
    Ok(Some(valor))
}

/// Posição de uma referência «Nº» de linha: `G<n>` = patamar gravado (1-based), `S<n>` = pré-seleção.
fn referencia_da_linha(
    texto: &str,
    gravados: usize,
    pre: &[PreSelecao],
    usadas: &mut Vec<String>,
    nome: &str,
) -> Result<FonteLinha, String> {
    if texto.is_empty() {
        return Ok(FonteLinha::Nova);
    }
    let (sigla, resto) = match texto.strip_prefix('S') {
        Some(r) => ('S', r),
        None => ('G', texto),
    };
    let indice = resto.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
    let (fonte, chave) = match (sigla, indice) {
        ('G', Some(i)) if i < gravados => (FonteLinha::Gravado(i), format!("G{i}")),
        ('S', Some(i)) => match pre.get(i) {
            Some(p) => (FonteLinha::Pre(p.handle), format!("S{i}")),
            None => return Err(format!("linha «{nome}»: referência «Nº» desconhecida")),
        },
        _ => return Err(format!("linha «{nome}»: referência «Nº» desconhecida")),
    };
    if usadas.contains(&chave) {
        return Err(format!("a referência «{texto}» aparece em duas linhas"));
    }
    usadas.push(chave);
    Ok(fonte)
}

/// Valida a resposta da janela, na ordem: nome; terreno e rocha; tabela; linhas; referências «Nº»;
/// números dos grupos. Monta o pedido. O texto final e a validação do esquema saem de
/// `CavaDefinicao::ler`, em `cava_desenho`.
///
/// # Erros
/// Mensagens do primeiro campo que não passa, em português, sem o prefixo do comando.
pub(crate) fn montar_pedido(
    valores: &HashMap<String, DialogValue>,
    ctx: &Contexto,
    antigo: Option<CavaDefinicao>,
    avisos: Vec<String>,
) -> Result<PedidoCava, String> {
    let ident = grupo(valores, "ident")?;
    let nome = texto_de(ident, "nome");
    if nome.is_empty() {
        return Err("preencha «Nome da cava»".to_owned());
    }
    let minusculo = nome.to_lowercase();
    if let Some((reg, outro)) = ctx.cavas.iter().find(|(reg, outro)| {
        ctx.registro.as_deref() != Some(reg.as_str()) && outro.trim().to_lowercase() == minusculo
    }) {
        return Err(format!(
            "já existe uma cava chamada «{outro}» ({reg}); escolha outro nome"
        ));
    }

    let t_i =
        escolha_de(ident, "terreno").ok_or_else(|| "escolha de terreno inválida".to_owned())?;
    let terreno = ctx
        .superficies
        .get(t_i)
        .cloned()
        .ok_or_else(|| "terreno fora da lista".to_owned())?;
    let r_i = escolha_de(ident, "rocha").ok_or_else(|| "escolha de rocha inválida".to_owned())?;
    let rocha = match r_i.checked_sub(1) {
        None => None,
        Some(j) => Some(
            ctx.superficies
                .get(j)
                .cloned()
                .ok_or_else(|| "rocha fora da lista".to_owned())?,
        ),
    };
    if rocha.as_deref() == Some(terreno.as_str()) {
        return Err("o terreno e a rocha não podem ser a mesma superfície".to_owned());
    }
    // A escavação sai com o nome «<nome> - escavação» e o terreno final com «<nome> - terreno final»:
    // nenhum dos dois pode coincidir com uma superfície que a gravação apagaria (o terreno ou a
    // rocha escolhidos, ou outra superfície do desenho). Mesmas três recusas para os dois nomes.
    for gerada in [
        format!("{nome} - escavação"),
        format!("{nome} - terreno final"),
    ] {
        if gerada == terreno {
            return Err(
                "o nome da cava gera uma superfície com o mesmo nome do terreno escolhido; mude o nome da cava"
                    .to_owned(),
            );
        }
        if rocha.as_deref() == Some(gerada.as_str()) {
            return Err(
                "o nome da cava gera uma superfície com o mesmo nome da rocha escolhida; mude o nome da cava"
                    .to_owned(),
            );
        }
        if ctx.superficies.contains(&gerada) {
            return Err(
                "o nome da cava gera uma superfície com o mesmo nome de outra superfície do desenho; mude o nome da cava"
                    .to_owned(),
            );
        }
    }

    let tabela = match valores.get(ID_PATAMARES) {
        Some(DialogValue::Table(linhas)) => linhas,
        _ => return Err("a janela não devolveu a tabela de patamares".to_owned()),
    };
    if tabela.is_empty() {
        return Err("informe ao menos um patamar".to_owned());
    }
    let gravados = ctx.antigo.as_ref().map_or(0, |d| d.patamares.len());
    let mut nomes: Vec<String> = Vec::new();
    let mut usadas: Vec<String> = Vec::new();
    let mut linhas: Vec<LinhaCava> = Vec::new();
    for celulas in tabela {
        let [ref_c, nome_c, cota_c, reg_c, _] = celulas.as_slice() else {
            return Err("cada linha da tabela de patamares tem 5 colunas".to_owned());
        };
        let nome_p = nome_c.trim().to_owned();
        if nome_p.is_empty() {
            return Err("há um patamar sem nome".to_owned());
        }
        if nomes.contains(&nome_p) {
            return Err(format!("nome de patamar repetido: «{nome_p}»"));
        }
        let cota = ler_numero(cota_c)
            .ok_or_else(|| format!("cota do patamar «{nome_p}» inválida: «{}»", cota_c.trim()))?;
        let regularizacao = if reg_c.trim().is_empty() {
            0.0
        } else {
            ler_numero(reg_c).ok_or_else(|| {
                format!(
                    "regularização do patamar «{nome_p}» inválida: «{}»",
                    reg_c.trim()
                )
            })?
        };
        if regularizacao < 0.0 {
            return Err(format!(
                "regularização do patamar «{nome_p}» não pode ser negativa: «{}»",
                reg_c.trim()
            ));
        }
        let fonte = referencia_da_linha(ref_c.trim(), gravados, &ctx.pre, &mut usadas, &nome_p)?;
        nomes.push(nome_p.clone());
        linhas.push(LinhaCava {
            nome: nome_p,
            cota,
            regularizacao,
            fonte,
            clicado: None,
        });
    }

    let taludes = grupo(valores, "taludes")?;
    let malha = grupo(valores, "malha")?;
    let mut chaves: Vec<(&'static str, String)> = Vec::new();
    for &(chave, rotulo) in &TALUDES {
        campo_numerico(taludes, chave, rotulo, &mut chaves)?;
    }
    let mut flecha = FLECHA_PADRAO;
    for &(chave, rotulo) in &MALHA {
        if let Some(valor) = campo_numerico(malha, chave, rotulo, &mut chaves)? {
            if chave == "flecha" {
                flecha = valor;
            }
            // Mesma faixa de `CavaDefinicao::ler`: (0, 45] graus. Recusa aqui, com o rótulo do campo.
            if chave == "angulo_leque" && !(valor > 0.0 && valor <= ANGULO_LEQUE_MAXIMO) {
                return Err(format!(
                    "{rotulo} fora de (0, 45]: «{}»",
                    texto_de(malha, chave)
                ));
            }
        }
    }

    let nome_antigo = ctx.registro.as_deref().and_then(|r| {
        ctx.cavas
            .iter()
            .find(|(reg, _)| reg.as_str() == r)
            .map(|(_, n)| n.clone())
    });
    Ok(PedidoCava {
        registro: ctx.registro.clone(),
        nome_antigo,
        antigo,
        avisos,
        nome,
        terreno,
        rocha,
        chaves,
        flecha,
        linhas,
    })
}

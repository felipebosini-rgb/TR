//! Sumário do arquivo: nomes e contagens, sem montar TIN nem eixo.

use roxmltree::Node;

use crate::alinhamento::{alinhamentos, equacao_de_estaca};
use crate::erro::ErroLandXml;
use crate::superficie::{definicao, face_invisivel, faces_de, pontos_de, superficies};
use crate::xml::{Doc, abrir_com_limite, filho, filhos, nome_atributo, nome_de};
use crate::{AlinhamentoSumario, Sumario, SuperficieSumario};

/// Conta `P` e `F` de uma `Surface` (sem ler os números).
fn sumario_superficie(doc: &Doc<'_>, sup: Node<'_, '_>) -> Result<SuperficieSumario, ErroLandXml> {
    let def = definicao(doc, sup)?;
    let pontos = pontos_de(def).count();
    let (invisiveis, visiveis): (Vec<_>, Vec<_>) = faces_de(def).partition(|f| face_invisivel(*f));
    Ok(SuperficieSumario {
        nome: nome_atributo(sup),
        pontos,
        faces: visiveis.len(),
        faces_invisiveis: invisiveis.len(),
    })
}

/// Nomes (sem repetição) dos elementos que a leitura recusaria no alinhamento, na ordem:
/// filhos de `CoordGeom` que não são `Line`/`Curve`, `CoordGeom` ausente ou repetido,
/// `StaEquation` (em qualquer profundidade) e `CircCurve`/`UnsymParaCurve` filhos diretos
/// de `Profile/ProfAlign` (em `ProfSurf` a leitura os ignora, e o sumário também).
fn nao_suportados(al: Node<'_, '_>) -> Vec<String> {
    let mut nomes: Vec<String> = Vec::new();
    let mut anotar = |nome: String| {
        if !nomes.contains(&nome) {
            nomes.push(nome);
        }
    };
    let mut geoms = filhos(al, "CoordGeom");
    match geoms.next() {
        Some(geom) => {
            for el in geom.children().filter(Node::is_element) {
                if !matches!(el.tag_name().name(), "Line" | "Curve") {
                    anotar(nome_de(el));
                }
            }
        }
        None => anotar("CoordGeom".to_owned()),
    }
    if geoms.next().is_some() {
        anotar("CoordGeom".to_owned());
    }
    if let Some(eq) = equacao_de_estaca(al) {
        anotar(nome_de(eq));
    }
    for profile in filhos(al, "Profile") {
        for pa in filhos(profile, "ProfAlign") {
            for n in pa.children().filter(Node::is_element) {
                if matches!(n.tag_name().name(), "CircCurve" | "UnsymParaCurve") {
                    anotar(nome_de(n));
                }
            }
        }
    }
    nomes
}

/// Dados de um `Alignment` para o sumário.
fn sumario_alinhamento(al: Node<'_, '_>) -> AlinhamentoSumario {
    let elementos = filho(al, "CoordGeom").map_or(0, |g| {
        g.children()
            .filter(|n| n.is_element() && matches!(n.tag_name().name(), "Line" | "Curve"))
            .count()
    });
    let mut perfis_projeto = Vec::new();
    let mut perfis_superficie = Vec::new();
    for profile in filhos(al, "Profile") {
        perfis_projeto.extend(filhos(profile, "ProfAlign").map(nome_atributo));
        perfis_superficie.extend(filhos(profile, "ProfSurf").map(nome_atributo));
    }
    AlinhamentoSumario {
        nome: nome_atributo(al),
        elementos,
        perfis_projeto,
        perfis_superficie,
        elementos_nao_suportados: nao_suportados(al),
    }
}

/// Implementação de [`crate::sumario`].
pub(crate) fn montar(texto: &str) -> Result<Sumario, ErroLandXml> {
    montar_com_limite(texto, crate::LIMITE_BYTES)
}

/// [`montar`] com o limite de tamanho dado (para testar o corte sem alocar 300 MB).
pub(crate) fn montar_com_limite(texto: &str, limite: usize) -> Result<Sumario, ErroLandXml> {
    let doc = abrir_com_limite(texto, limite)?;
    let mut superficies_lidas = Vec::new();
    for sup in superficies(&doc) {
        superficies_lidas.push(sumario_superficie(&doc, sup)?);
    }
    Ok(Sumario {
        superficies: superficies_lidas,
        alinhamentos: alinhamentos(&doc).map(sumario_alinhamento).collect(),
    })
}

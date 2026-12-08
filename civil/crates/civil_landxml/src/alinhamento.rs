//! Leitura de `Alignments/Alignment`: eixo em planta (`CoordGeom`) e perfis de projeto.

use civil_alinhamento::{EixoPlanta, ElementoPlanta, PerfilProjeto, Piv};
use civil_base::{Estaca, Origem, Ponto2, tol};
use roxmltree::Node;

use crate::erro::{ErroLandXml, MotivoErro};
use crate::xml::{
    Doc, abreviar, erro_em, faltando, filho, filhos, nome_atributo, nome_de, norte_leste_cota,
    numero, numeros_exatos, ponto_de_norte_leste, texto_de,
};
use crate::{AlinhamentoLido, PerfilLido};

/// Os `Alignment` de todos os `Alignments` filhos da raiz, em ordem.
pub(crate) fn alinhamentos<'a, 'i>(doc: &'a Doc<'i>) -> impl Iterator<Item = Node<'a, 'i>> {
    filhos(doc.root_element(), "Alignments").flat_map(|s| filhos(s, "Alignment"))
}

/// Estação inicial do alinhamento (`staStart`); 0 se ausente.
pub(crate) fn estaca_inicial(doc: &Doc<'_>, al: Node<'_, '_>) -> Result<f64, ErroLandXml> {
    match al.attribute("staStart") {
        None => Ok(0.0),
        Some(t) => numero(t.trim())
            .ok_or_else(|| erro_em(doc, al, MotivoErro::NumeroInvalido(abreviar(t)))),
    }
}

/// Erro de elemento não suportado dentro do alinhamento `nome_al`.
fn nao_suportado(doc: &Doc<'_>, no: Node<'_, '_>, nome_al: &str) -> ErroLandXml {
    erro_em(
        doc,
        no,
        MotivoErro::ElementoNaoSuportado {
            elemento: nome_de(no),
            alinhamento: nome_al.to_owned(),
        },
    )
}

/// Primeiro `StaEquation` em qualquer profundidade do alinhamento.
pub(crate) fn equacao_de_estaca<'a, 'i>(al: Node<'a, 'i>) -> Option<Node<'a, 'i>> {
    al.descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "StaEquation")
}

/// Ponto de planta (filho `nome` de `el`) em coordenadas locais da `origem`.
///
/// O texto é "norte leste \[cota\]"; a cota, se houver, é descartada.
fn ponto_local(
    doc: &Doc<'_>,
    el: Node<'_, '_>,
    nome: &str,
    origem: &Origem,
) -> Result<Ponto2, ErroLandXml> {
    let no = filho(el, nome).ok_or_else(|| faltando(doc, el, nome))?;
    let texto = texto_de(no);
    if texto.trim().is_empty()
        && let Some(referencia) = no.attribute("pntRef")
    {
        return Err(erro_em(
            doc,
            no,
            MotivoErro::PontoPorReferencia {
                elemento: nome.to_owned(),
                referencia: referencia.to_owned(),
            },
        ));
    }
    let (norte, leste, cota) =
        norte_leste_cota(&texto).map_err(|t| erro_em(doc, no, MotivoErro::NumeroInvalido(t)))?;
    let global = ponto_de_norte_leste(norte, leste, cota.unwrap_or_default());
    Ok(origem.para_local2(global.xy()))
}

/// `Line` ou `Curve` para [`ElementoPlanta`]; `length` e `radius` dos atributos são
/// ignorados (a geometria vem dos pontos).
fn ler_elemento(
    doc: &Doc<'_>,
    no: Node<'_, '_>,
    nome_al: &str,
    origem: &Origem,
) -> Result<ElementoPlanta, ErroLandXml> {
    match no.tag_name().name() {
        "Line" => Ok(ElementoPlanta::Reta {
            a: ponto_local(doc, no, "Start", origem)?,
            b: ponto_local(doc, no, "End", origem)?,
        }),
        "Curve" => {
            let horario = match no.attribute("rot") {
                Some("cw") => true,
                Some("ccw") => false,
                Some(outro) => {
                    return Err(erro_em(
                        doc,
                        no,
                        MotivoErro::AtributoInvalido {
                            atributo: "rot".to_owned(),
                            valor: outro.to_owned(),
                        },
                    ));
                }
                None => return Err(faltando(doc, no, "rot")),
            };
            Ok(ElementoPlanta::Arco {
                inicio: ponto_local(doc, no, "Start", origem)?,
                centro: ponto_local(doc, no, "Center", origem)?,
                fim: ponto_local(doc, no, "End", origem)?,
                horario,
            })
        }
        _ => Err(nao_suportado(doc, no, nome_al)),
    }
}

/// `ProfAlign` para [`PerfilProjeto`].
///
/// `PVI` é um PIV sem curva; `ParaCurve` é um PIV com parábola simétrica de comprimento
/// `length`. `CircCurve` e `UnsymParaCurve` são erro. Outros filhos são ignorados.
///
/// SUPOSIÇÃO DO PLANO, A CONFIRMAR COM O ARQUIVO REAL DO CIVIL 3D: as estações dos `PVI`
/// e `ParaCurve` são ABSOLUTAS (já contam o `staStart` do alinhamento) e entram direto
/// como [`Estaca`], sem somar o `staStart`.
fn ler_perfil(doc: &Doc<'_>, pa: Node<'_, '_>, nome_al: &str) -> Result<PerfilLido, ErroLandXml> {
    let mut pivs: Vec<Piv> = Vec::new();
    for no in pa.children().filter(Node::is_element) {
        let curva = match no.tag_name().name() {
            "PVI" => None,
            "ParaCurve" => {
                let t = no
                    .attribute("length")
                    .ok_or_else(|| faltando(doc, no, "length"))?;
                let comprimento = numero(t.trim())
                    .ok_or_else(|| erro_em(doc, no, MotivoErro::NumeroInvalido(abreviar(t))))?;
                Some(comprimento)
            }
            "CircCurve" | "UnsymParaCurve" => return Err(nao_suportado(doc, no, nome_al)),
            _ => continue,
        };
        let [estacao, cota] = numeros_exatos::<2>(&texto_de(no))
            .map_err(|t| erro_em(doc, no, MotivoErro::NumeroInvalido(t)))?;
        pivs.push(Piv {
            estaca: Estaca(estacao),
            cota,
            curva,
        });
    }
    let perfil =
        PerfilProjeto::novo(pivs).map_err(|e| erro_em(doc, pa, MotivoErro::Geometria(e)))?;
    Ok(PerfilLido {
        nome: nome_atributo(pa),
        perfil,
    })
}

/// Confere um perfil contra o eixo e devolve o perfil lido, sem alterá-lo.
///
/// Regra: o perfil só é fora do eixo quando NÃO há sobreposição nenhuma, isto é, ele
/// começa depois do fim do eixo ou termina antes do início dele (com folga de
/// [`tol::COMPRIMENTO`] nos dois lados). Perfil que começa antes do início do eixo e
/// termina dentro dele (ou depois) é aceito; o cálculo usa só o trecho comum
/// (`estacas_de_calculo`). Aceita, por exemplo, o perfil com PVI em -13,5 quando o eixo
/// vai de 0 a 145. Estação relativa ao início (`staStart > 0`) continua pega quando o
/// perfil inteiro cai antes do eixo, como em 0..10 com eixo de 1000 a 1010. Só o gabarito
/// do Civil 3D confirma a convenção de estações.
fn conferir_perfil(
    doc: &Doc<'_>,
    pa: Node<'_, '_>,
    nome_al: &str,
    eixo: &EixoPlanta,
) -> Result<PerfilLido, ErroLandXml> {
    let lido = ler_perfil(doc, pa, nome_al)?;
    let ini = lido.perfil.estaca_inicial().0;
    let fim = lido.perfil.estaca_final().0;
    if ini > eixo.estaca_final().0 + tol::COMPRIMENTO
        || fim < eixo.estaca_inicial().0 - tol::COMPRIMENTO
    {
        return Err(erro_em(
            doc,
            pa,
            MotivoErro::PerfilForaDoEixo {
                perfil: lido.nome,
                alinhamento: nome_al.to_owned(),
            },
        ));
    }
    Ok(lido)
}

/// Lê um `Alignment`: eixo (em coordenadas locais da `origem`) e perfis de projeto.
///
/// O `Err` externo é só do alinhamento em si (estação inicial, `StaEquation`, `CoordGeom`,
/// elementos do eixo e geometria do eixo). Erro de UM perfil (leitura ou
/// [`MotivoErro::PerfilForaDoEixo`]) não aborta o alinhamento: vai para o `Vec`, com o
/// nome do perfil, na ordem do arquivo, e o perfil fica de fora de `perfis`.
pub(crate) fn ler_alinhamento(
    doc: &Doc<'_>,
    al: Node<'_, '_>,
    origem: &Origem,
) -> Result<(AlinhamentoLido, Vec<(String, ErroLandXml)>), ErroLandXml> {
    let nome = nome_atributo(al);
    if let Some(eq) = equacao_de_estaca(al) {
        return Err(nao_suportado(doc, eq, &nome));
    }
    let sta = estaca_inicial(doc, al)?;
    let mut geoms = filhos(al, "CoordGeom");
    let geom = geoms.next().ok_or_else(|| faltando(doc, al, "CoordGeom"))?;
    if let Some(segundo) = geoms.next() {
        return Err(nao_suportado(doc, segundo, &nome));
    }
    let mut elementos = Vec::new();
    for el in geom.children().filter(Node::is_element) {
        elementos.push(ler_elemento(doc, el, &nome, origem)?);
    }
    let (eixo, avisos) = EixoPlanta::novo(Estaca(sta), elementos)
        .map_err(|e| erro_em(doc, geom, MotivoErro::Geometria(e)))?;
    let mut perfis = Vec::new();
    let mut erros_de_perfil = Vec::new();
    for profile in filhos(al, "Profile") {
        for pa in filhos(profile, "ProfAlign") {
            match conferir_perfil(doc, pa, &nome, &eixo) {
                Ok(lido) => perfis.push(lido),
                Err(erro) => erros_de_perfil.push((nome_atributo(pa), erro)),
            }
        }
    }
    Ok((
        AlinhamentoLido {
            nome,
            eixo,
            avisos,
            perfis,
        },
        erros_de_perfil,
    ))
}

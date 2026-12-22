//! Exportação IFC por conjunto de barras: um `IFCREINFORCINGBAR` por conjunto, ligado à peça de
//! concreto a que pertence (por nome, pela posição geométrica, ou a um grupo `IFCELEMENTASSEMBLY`
//! quando o nome digitado não é de nenhuma peça). Formato e cotas vão no Pset ISO CD 3766, e os
//! GUIDs saem da chave do conjunto, não da ordem nem da quantidade.
//!
//! As partes comuns (cabeçalho, pavimentos, elementos, contenção) são as de `ifc.rs`.

use std::collections::{BTreeMap, BTreeSet};

use crate::ErroBim;
use crate::args;
use crate::armadura::{BarraBim, resumir_projeto_com_armaduras};
use crate::geometria::MalhaBim;
use crate::step::{Id, StepWriter, Value};
use crate::vinculo::peca_do_conjunto;

use super::{
    Base, Contexto, EntidadeBarra, OpcoesIfc, ProjetoBim, cabecalho_arquivo, emitir_forma_barra,
    escrever_base, escrever_contencao, escrever_elementos, escrever_entidade_barra,
    escrever_pavimentos, gerar_guid, normalizar_epsg, origem_de_pontos, preparar_elementos,
    propriedade, real_tipado, validar_nome, volume_aco_m3,
};

/// Nome do único pavimento quando o projeto não tem elementos (só armadura).
const PAVIMENTO_ARMADURAS: &str = "Armaduras";

/// Um conjunto de barras para o IFC: um `IFCREINFORCINGBAR`.
#[derive(Debug, Clone, PartialEq)]
pub struct ConjuntoIfc {
    /// Quantidade, eixos e peso são os DESTE conjunto; `id_elemento_bim` é a peça digitada ou vazio.
    pub barra: BarraBim,
    /// Identidade estável e única no arquivo (ex.: `"J12"`, `"P5-2"`); entra no GUID.
    pub chave: String,
    /// Texto da lista de formato (`"U"`, `"17"`); vazio = não grava.
    pub formato: String,
    /// Cotas do formato, em cm, por letra (`'a'`, `'b'`, ...).
    pub parametros_cm: Vec<(char, i32)>,
}

/// Quantos conjuntos (um `IFCREINFORCINGBAR` cada) caíram em cada destino.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ResumoVinculo {
    /// Peça digitada que casou com o id do elemento (exato, ou sem diferença de maiúsculas).
    pub por_nome: usize,
    /// Peça achada pela posição geométrica (`civil_bim::vinculo::peca_do_conjunto`).
    pub pela_posicao: usize,
    /// Conjunto no `IFCELEMENTASSEMBLY` de um nome digitado que não é de nenhuma peça.
    pub em_grupo: usize,
    /// Conjunto sem peça: contido no 1º pavimento.
    pub soltos: usize,
}

/// Onde um conjunto fica no arquivo.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Vinculo {
    /// Peça de id `id`, pelo nome digitado.
    PorNome(String),
    /// Peça de id `id`, pela posição geométrica.
    PelaPosicao(String),
    /// Grupo com este nome digitado (texto do primeiro conjunto do grupo).
    Grupo(String),
    /// Sem peça: contido no 1º pavimento.
    Solto,
}

/// `IfcElementAssembly` de um nome de grupo, com o que vai agregado a ele.
struct GrupoIfc {
    chave: String,
    id: Id,
    loc: Id,
    barras: Vec<Id>,
}

/// Decide a peça de um conjunto: nome digitado (exato, depois sem diferença de maiúsculas, se
/// só um elemento casa), senão a posição geométrica, senão solto. Nome que não casa vira grupo.
fn vinculo_do_conjunto(conjunto: &ConjuntoIfc, pecas: &[(String, MalhaBim)]) -> Vinculo {
    let digitado = conjunto.barra.id_elemento_bim.trim();
    if digitado.is_empty() {
        return match peca_do_conjunto(&conjunto.barra.eixos, pecas) {
            Some(id) => Vinculo::PelaPosicao(id.to_owned()),
            None => Vinculo::Solto,
        };
    }
    // Id de elemento aparado nos dois lados (m2): o id guardado é o original, para a busca no IFC.
    if let Some((exato, _)) = pecas.iter().find(|(id, _)| id.trim() == digitado) {
        return Vinculo::PorNome(exato.clone());
    }
    let minusculo = digitado.to_lowercase();
    let mut casam = pecas
        .iter()
        .filter(|(id, _)| id.trim().to_lowercase() == minusculo);
    match (casam.next(), casam.next()) {
        (Some((unico, _)), None) => Vinculo::PorNome(unico.clone()),
        _ => Vinculo::Grupo(digitado.to_owned()),
    }
}

/// Confere os conjuntos antes de escrever: barra válida, chave não vazia e única, e cotas com
/// letra ASCII alfabética, sem repetir (sem diferença de maiúsculas).
fn validar_conjuntos(conjuntos: &[ConjuntoIfc]) -> Result<(), ErroBim> {
    let mut chaves: BTreeSet<&str> = BTreeSet::new();
    for conjunto in conjuntos {
        conjunto.barra.validar()?;
        let chave = conjunto.chave.trim();
        if chave.is_empty() {
            return Err(ErroBim::ParametroInvalido {
                mensagem: format!(
                    "chave vazia no conjunto da posição `{}`",
                    conjunto.barra.posicao
                ),
            });
        }
        if !chaves.insert(chave) {
            return Err(ErroBim::ParametroInvalido {
                mensagem: format!("chave de conjunto repetida: `{chave}`"),
            });
        }
        let mut letras: BTreeSet<char> = BTreeSet::new();
        for (letra, _) in &conjunto.parametros_cm {
            if !letra.is_ascii_alphabetic() || !letras.insert(letra.to_ascii_lowercase()) {
                return Err(ErroBim::ParametroInvalido {
                    mensagem: format!(
                        "cota `{letra}` inválida no conjunto `{chave}`: use uma letra, sem repetir"
                    ),
                });
            }
        }
    }
    Ok(())
}

/// Pset ISO CD 3766 do conjunto (`ISOCD3766ShapeCode` e uma propriedade por cota), se houver
/// formato ou cota. Cota em cm vai como `IFCLENGTHMEASURE` em metros.
fn escrever_formato(
    step: &mut StepWriter,
    base: &Base,
    nome: &str,
    conjunto: &ConjuntoIfc,
    chave: &str,
    bar_id: Id,
) {
    let formato = conjunto.formato.trim();
    if formato.is_empty() && conjunto.parametros_cm.is_empty() {
        return;
    }
    let mut props: Vec<Id> = Vec::new();
    if !formato.is_empty() {
        props.push(step.add(
            "IFCPROPERTYSINGLEVALUE",
            args![
                "ISOCD3766ShapeCode",
                Value::Null,
                Value::Typed("IFCLABEL", Box::new(Value::from(formato))),
                Value::Null
            ],
        ));
    }
    for (letra, cm) in &conjunto.parametros_cm {
        let nome_prop = format!("ISOCD3766ShapeParameter_{}", letra.to_ascii_lowercase());
        props.push(step.add(
            "IFCPROPERTYSINGLEVALUE",
            args![
                nome_prop.as_str(),
                Value::Null,
                real_tipado("IFCLENGTHMEASURE", f64::from(*cm) / 100.0),
                Value::Null
            ],
        ));
    }
    let pset = step.add(
        "IFCPROPERTYSET",
        args![
            gerar_guid("conjunto-formato", &[nome, chave]),
            base.owner,
            "Pset_ReinforcingBarBendingsISOCD3766Common",
            Value::Null,
            props
        ],
    );
    step.add(
        "IFCRELDEFINESBYPROPERTIES",
        args![
            gerar_guid("conjunto-relformato", &[nome, chave]),
            base.owner,
            Value::Null,
            Value::Null,
            vec![bar_id],
            pset
        ],
    );
}

/// Exporta um [`ProjetoBim`] com um `IFCREINFORCINGBAR` por conjunto de barras.
///
/// Devolve o texto STEP e o [`ResumoVinculo`]. Projeto sem elementos é aceito se houver ao menos
/// um conjunto (um pavimento só, «Armaduras»). Sem elemento e sem conjunto, `ProjetoVazio`.
/// Os conjuntos saem na ordem recebida, e cada barra tem id STEP crescente. A taxa de aço de uma
/// peça usa só o peso dos conjuntos ligados a ela; barra de grupo ou solta não tem a propriedade.
pub fn exportar_ifc_de_conjuntos(
    projeto: &ProjetoBim,
    conjuntos: &[ConjuntoIfc],
    opcoes: &OpcoesIfc,
) -> Result<(String, ResumoVinculo), ErroBim> {
    validar_nome(projeto)?;
    if projeto.elementos.is_empty() && conjuntos.is_empty() {
        return Err(ErroBim::ProjetoVazio);
    }
    let epsg = normalizar_epsg(&opcoes.codigo_epsg)?;
    validar_conjuntos(conjuntos)?;

    let (dados, pavimentos_elementos) = preparar_elementos(projeto)?;
    let pavimentos: Vec<String> = if pavimentos_elementos.is_empty() {
        vec![PAVIMENTO_ARMADURAS.to_owned()]
    } else {
        pavimentos_elementos
    };
    let (ox, oy) = origem_de_pontos(
        &dados,
        conjuntos
            .iter()
            .flat_map(|c| c.barra.eixos.iter().flatten().copied()),
    );
    let cx = Contexto::new(projeto, opcoes, &epsg, (ox, oy));
    let nome = cx.nome;

    // Peça de cada conjunto, antes de escrever: a taxa do elemento depende dela.
    let pecas: Vec<(String, MalhaBim)> = dados
        .iter()
        .map(|(el, _, malha)| (el.id().to_owned(), malha.clone()))
        .collect();
    let vinculos: Vec<Vinculo> = conjuntos
        .iter()
        .map(|c| vinculo_do_conjunto(c, &pecas))
        .collect();
    let mut resumo = ResumoVinculo::default();
    for v in &vinculos {
        match v {
            Vinculo::PorNome(_) => resumo.por_nome += 1,
            Vinculo::PelaPosicao(_) => resumo.pela_posicao += 1,
            Vinculo::Grupo(_) => resumo.em_grupo += 1,
            Vinculo::Solto => resumo.soltos += 1,
        }
    }

    // Taxa por elemento: resumo do projeto com cada barra ligada só à peça que a recebe.
    let mut taxa_por_id: BTreeMap<String, f64> = BTreeMap::new();
    if !projeto.elementos.is_empty() {
        let ligadas: Vec<BarraBim> = conjuntos
            .iter()
            .zip(&vinculos)
            .map(|(c, v)| {
                let mut barra = c.barra.clone();
                barra.id_elemento_bim = match v {
                    Vinculo::PorNome(id) | Vinculo::PelaPosicao(id) => id.clone(),
                    Vinculo::Grupo(_) | Vinculo::Solto => String::new(),
                };
                barra
            })
            .collect();
        let resumo_arm = resumir_projeto_com_armaduras(projeto, &ligadas)?;
        for r in resumo_arm.por_elemento {
            taxa_por_id.insert(r.id_elemento_bim, r.taxa_aco_kg_m3);
        }
    }

    let mut step = StepWriter::new();
    let base = escrever_base(&mut step, &cx);
    let storeys = escrever_pavimentos(&mut step, &base, nome, &pavimentos);
    let mut elementos = escrever_elementos(&mut step, &base, nome, &dados, &storeys)?;

    let Some(primeiro) = pavimentos.first() else {
        return Err(ErroBim::ProjetoVazio);
    };
    let Some(&(_, loc_primeiro)) = storeys.por_nome.get(primeiro) else {
        return Err(ErroBim::ParametroInvalido {
            mensagem: format!("pavimento não registrado: {primeiro}"),
        });
    };

    let mut hospedeiros: BTreeMap<String, (Id, Vec<Id>)> = BTreeMap::new();
    let mut grupos: Vec<GrupoIfc> = Vec::new();
    let mut indice_grupo: BTreeMap<String, usize> = BTreeMap::new();
    let mut solto_ids: Vec<Id> = Vec::new();

    for (conjunto, vinculo) in conjuntos.iter().zip(&vinculos) {
        let barra = &conjunto.barra;
        let chave = conjunto.chave.trim();

        // Onde a barra entra: (entidade do hospedeiro, placement do qual a barra depende).
        let (host, loc_host) = match vinculo {
            Vinculo::PorNome(id) | Vinculo::PelaPosicao(id) => {
                let Some(&(ent, loc)) = elementos.ent_por_id.get(id) else {
                    return Err(ErroBim::ParametroInvalido {
                        mensagem: format!("peça `{id}` não registrada"),
                    });
                };
                (Some(ent), loc)
            }
            Vinculo::Grupo(texto) => {
                let chave_grupo = texto.to_lowercase();
                let indice = match indice_grupo.get(&chave_grupo) {
                    Some(&i) => i,
                    None => {
                        let loc_asm =
                            step.add("IFCLOCALPLACEMENT", args![loc_primeiro, base.eixo_mundo]);
                        let id = step.add(
                            "IFCELEMENTASSEMBLY",
                            args![
                                gerar_guid("grupo-armadura", &[nome, chave_grupo.as_str()]),
                                base.owner,
                                texto.as_str(),
                                Value::Null,
                                Value::Null,
                                loc_asm,
                                Value::Null,
                                Value::Null,
                                Value::Null,
                                Value::Enum("REINFORCEMENT_UNIT")
                            ],
                        );
                        grupos.push(GrupoIfc {
                            chave: chave_grupo.clone(),
                            id,
                            loc: loc_asm,
                            barras: Vec::new(),
                        });
                        indice_grupo.insert(chave_grupo, grupos.len() - 1);
                        grupos.len() - 1
                    }
                };
                let Some(grupo) = grupos.get(indice) else {
                    return Err(ErroBim::ParametroInvalido {
                        mensagem: format!("grupo `{texto}` não registrado"),
                    });
                };
                (None, grupo.loc)
            }
            Vinculo::Solto => (None, loc_primeiro),
        };

        let (loc_bar, prod_bar) = emitir_forma_barra(
            &mut step,
            barra,
            (ox, oy),
            (base.ctx_3d, loc_host, base.eixo_mundo),
            base.versao,
        );
        let desc = match barra.espacamento_cm {
            Some(esp) => format!("Armadura {} c/{} cm", barra.posicao, esp),
            None => format!("Armadura {}", barra.posicao),
        };
        let bar_id = escrever_entidade_barra(
            &mut step,
            &base,
            barra,
            EntidadeBarra {
                guid: gerar_guid("conjunto-armadura", &[nome, chave]),
                desc,
                tag: chave,
                formas: (loc_bar, prod_bar),
            },
        );

        let mut props: Vec<Id> = vec![
            step.add(
                "IFCPROPERTYSINGLEVALUE",
                args![
                    "Posicao",
                    Value::Null,
                    Value::Typed("IFCLABEL", Box::new(Value::from(barra.posicao.as_str()))),
                    Value::Null
                ],
            ),
            step.add(
                "IFCPROPERTYSINGLEVALUE",
                args![
                    "Quantidade",
                    Value::Null,
                    Value::Typed(
                        "IFCINTEGER",
                        Box::new(Value::Int(i64::from(barra.quantidade)))
                    ),
                    Value::Null
                ],
            ),
            propriedade(
                &mut step,
                "PesoTotal_kg",
                real_tipado("IFCREAL", barra.peso_kg),
            ),
        ];
        // Taxa só para barra ligada a uma peça (por nome ou pela posição).
        if let Vinculo::PorNome(id) | Vinculo::PelaPosicao(id) = vinculo {
            let taxa = taxa_por_id
                .get(id)
                .copied()
                .ok_or_else(|| ErroBim::ParametroInvalido {
                    mensagem: format!("taxa da peça `{id}` ausente no resumo"),
                })?;
            props.push(propriedade(
                &mut step,
                "TaxaAco_kg_m3",
                real_tipado("IFCREAL", taxa),
            ));
        }
        props.push(propriedade(
            &mut step,
            "VolumeAco_m3",
            real_tipado("IFCREAL", volume_aco_m3(barra)),
        ));
        props.push(step.add(
            "IFCPROPERTYSINGLEVALUE",
            args![
                "Conjunto",
                Value::Null,
                Value::Typed("IFCLABEL", Box::new(Value::from(chave))),
                Value::Null
            ],
        ));
        if let Some(esp) = barra.espacamento_cm {
            props.push(propriedade(
                &mut step,
                "Espacamento_cm",
                real_tipado("IFCREAL", esp),
            ));
        }
        let pset_arm = step.add(
            "IFCPROPERTYSET",
            args![
                gerar_guid("conjunto-pset", &[nome, chave]),
                base.owner,
                "Pset_TRSulArmadura",
                Value::Null,
                props
            ],
        );
        step.add(
            "IFCRELDEFINESBYPROPERTIES",
            args![
                gerar_guid("conjunto-relprop", &[nome, chave]),
                base.owner,
                Value::Null,
                Value::Null,
                vec![bar_id],
                pset_arm
            ],
        );
        escrever_formato(&mut step, &base, nome, conjunto, chave, bar_id);

        match (host, vinculo) {
            (Some(ent), Vinculo::PorNome(id) | Vinculo::PelaPosicao(id)) => {
                hospedeiros
                    .entry(id.clone())
                    .or_insert_with(|| (ent, Vec::new()))
                    .1
                    .push(bar_id);
            }
            (_, Vinculo::Grupo(texto)) => {
                let chave_grupo = texto.to_lowercase();
                if let Some(&i) = indice_grupo.get(&chave_grupo)
                    && let Some(grupo) = grupos.get_mut(i)
                {
                    grupo.barras.push(bar_id);
                }
            }
            _ => solto_ids.push(bar_id),
        }
    }

    for (host_id, (host_ent, bar_ids)) in hospedeiros {
        step.add(
            "IFCRELAGGREGATES",
            args![
                gerar_guid("relagg-conjunto", &[nome, host_id.as_str()]),
                base.owner,
                Value::Null,
                Value::Null,
                host_ent,
                bar_ids
            ],
        );
    }
    for grupo in &grupos {
        step.add(
            "IFCRELAGGREGATES",
            args![
                gerar_guid("relagg-grupo", &[nome, grupo.chave.as_str()]),
                base.owner,
                Value::Null,
                Value::Null,
                grupo.id,
                grupo.barras.clone()
            ],
        );
    }

    // Contenção no 1º pavimento: elementos (já lá), os grupos e as barras soltas.
    let mut contidos = std::mem::take(&mut elementos.por_pavimento);
    let no_primeiro = contidos.entry(primeiro.clone()).or_default();
    no_primeiro.extend(grupos.iter().map(|g| g.id));
    no_primeiro.extend(solto_ids);
    escrever_contencao(&mut step, &base, nome, contidos, &storeys)?;

    Ok((step.finish(&cabecalho_arquivo(&cx)), resumo))
}

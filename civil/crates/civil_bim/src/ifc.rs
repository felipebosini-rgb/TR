//! Exportador IFC4 e IFC2X3 em `std` puro (STEP Physical File `ISO-10303-21`).
//!
//! A escrita passa por [`StepWriter`] (texto escapado e reais no formato STEP). A geometria sai
//! perto de uma origem local `O`: o piso inteiro abaixo do menor X e do menor Y de todos os
//! pontos (malhas e eixos das barras). O deslocamento `O` vai para o `IfcMapConversion` (IFC4)
//! ou para os Psets de georreferência do `IfcSite` (IFC2X3).
//!
//! Dois caminhos de armadura: [`exportar_ifc_com_opcoes`] (uma barra por N, vinculada pelo
//! hospedeiro do próprio `BarraBim`) e [`exportar_ifc_de_conjuntos`] (um `IFCREINFORCINGBAR` por
//! conjunto, em `ifc/conjuntos.rs`). As partes comuns (cabeçalho, pavimentos, elementos e
//! contenção) são as mesmas funções dos dois.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;
use std::fmt;

use civil_base::tol;

use crate::ErroBim;
use crate::args;
use crate::armadura::{BarraBim, comprimento_trecho, resumir_projeto_com_armaduras};
use crate::elementos::{ElementoBim, QuantitativoElemento};
use crate::geometria::{MalhaBim, gerar_malha};
use crate::guid;
use crate::step::{Header, Id, StepWriter, Value, reals};

mod conjuntos;

pub use conjuntos::{ConjuntoIfc, ResumoVinculo, exportar_ifc_de_conjuntos};

/// Versão do esquema IFC de saída.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VersaoIfc {
    /// IFC2X3 Coordination View.
    Ifc2x3,
    /// IFC4 Reference/Coordination View.
    Ifc4,
}

impl VersaoIfc {
    /// Nome do esquema STEP para `FILE_SCHEMA`.
    pub fn schema(self) -> &'static str {
        match self {
            Self::Ifc2x3 => "IFC2X3",
            Self::Ifc4 => "IFC4",
        }
    }
}

impl fmt::Display for VersaoIfc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.schema())
    }
}

/// Projeto BIM completo pronto para cálculo e exportação IFC.
#[derive(Debug, Clone, PartialEq)]
pub struct ProjetoBim {
    /// Nome do projeto.
    pub nome: String,
    /// Autor responsável.
    pub autor: String,
    /// Organização ou empresa.
    pub organizacao: String,
    /// Lista de elementos paramétricos do projeto.
    pub elementos: Vec<ElementoBim>,
}

/// Opções da exportação IFC: esquema, instante e sistema de coordenadas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpcoesIfc {
    /// Esquema de saída.
    pub versao: VersaoIfc,
    /// Instante da exportação, em segundos UTC desde 1970-01-01 (`0` = época).
    pub carimbo_unix: i64,
    /// Código EPSG do sistema de coordenadas: `""` sem nome; `"31982"` ou `"EPSG:31982"`.
    pub codigo_epsg: String,
}

impl OpcoesIfc {
    /// Opções padrão: carimbo `0` e sem código EPSG.
    #[must_use]
    pub fn nova(versao: VersaoIfc) -> Self {
        Self {
            versao,
            carimbo_unix: 0,
            codigo_epsg: String::new(),
        }
    }
}

/// Exporta um [`ProjetoBim`] para texto STEP Physical File (`ISO-10303-21`) no esquema escolhido.
pub fn exportar_ifc(projeto: &ProjetoBim, versao: VersaoIfc) -> Result<String, ErroBim> {
    exportar_ifc_com_armaduras(projeto, &[], versao)
}

/// Exporta um [`ProjetoBim`] com suas armaduras (`IFCREINFORCINGBAR`, `IFCRELAGGREGATES` e
/// `Pset_TRSulArmadura`) para texto STEP Physical File (`ISO-10303-21`).
pub fn exportar_ifc_com_armaduras(
    projeto: &ProjetoBim,
    barras: &[BarraBim],
    versao: VersaoIfc,
) -> Result<String, ErroBim> {
    exportar_ifc_com_opcoes(projeto, barras, &OpcoesIfc::nova(versao))
}

/// Exporta um [`ProjetoBim`] com armaduras e opções explícitas (esquema, carimbo e EPSG).
pub fn exportar_ifc_com_opcoes(
    projeto: &ProjetoBim,
    barras: &[BarraBim],
    opcoes: &OpcoesIfc,
) -> Result<String, ErroBim> {
    validar_nome(projeto)?;
    if projeto.elementos.is_empty() {
        return Err(ErroBim::ProjetoVazio);
    }
    let epsg = normalizar_epsg(&opcoes.codigo_epsg)?;
    for barra in barras {
        barra.validar()?;
    }

    let (dados, pavimentos) = preparar_elementos(projeto)?;
    let (ox, oy) = origem_local(&dados, barras);
    let cx = Contexto::new(projeto, opcoes, &epsg, (ox, oy));
    let nome = cx.nome;

    let mut step = StepWriter::new();
    let base = escrever_base(&mut step, &cx);
    let storeys = escrever_pavimentos(&mut step, &base, nome, &pavimentos);

    let resumo_arm = resumir_projeto_com_armaduras(projeto, barras)?;
    let taxa_por_id: BTreeMap<&str, f64> = resumo_arm
        .por_elemento
        .iter()
        .map(|r| (r.id_elemento_bim.as_str(), r.taxa_aco_kg_m3))
        .collect();

    let mut elementos = escrever_elementos(&mut step, &base, nome, &dados, &storeys)?;

    // Armaduras (IFCREINFORCINGBAR + IFCRELAGGREGATES + Pset_TRSulArmadura)
    if !barras.is_empty()
        && let Some(primeiro_pav) = pavimentos.first()
        && let Some(&(_, loc_storey_padrao)) = storeys.por_nome.get(primeiro_pav)
    {
        // Barras com hospedeiro: chave = id do elemento -> (entidade do hospedeiro, barras)
        let mut hospedeiros: BTreeMap<String, (Id, Vec<Id>)> = BTreeMap::new();
        // Contagem de barras com a mesma descrição, para GUID distinto e estável
        let mut ocorrencias: BTreeMap<(String, String, String, u32, String), usize> =
            BTreeMap::new();
        for barra in barras {
            let id_ref = barra.id_elemento_bim.trim();
            let (host_ent, loc_host, taxa_host, chave_host) = if !id_ref.is_empty()
                && let Some(&(el_ent, el_loc)) = elementos.ent_por_id.get(id_ref)
            {
                let taxa = taxa_por_id
                    .get(id_ref)
                    .copied()
                    .unwrap_or(resumo_arm.taxa_media_kg_m3);
                (Some(el_ent), el_loc, taxa, id_ref.to_owned())
            } else {
                (
                    None,
                    loc_storey_padrao,
                    resumo_arm.taxa_media_kg_m3,
                    String::new(),
                )
            };

            let bitola_s = barra.bitola_mm.to_string();
            let qtd_s = barra.quantidade.to_string();
            let comp_s = barra.comprimento_cm.to_string();
            let chave_ocorrencia = (
                chave_host.clone(),
                barra.posicao.clone(),
                bitola_s.clone(),
                barra.quantidade,
                comp_s.clone(),
            );
            let contador = ocorrencias.entry(chave_ocorrencia).or_insert(0);
            let ocorrencia_s = contador.to_string();
            *contador += 1;
            let chave_barra = [
                nome,
                chave_host.as_str(),
                barra.posicao.as_str(),
                bitola_s.as_str(),
                qtd_s.as_str(),
                comp_s.as_str(),
                ocorrencia_s.as_str(),
            ];

            let (loc_bar, prod_bar) = emitir_forma_barra(
                &mut step,
                barra,
                (ox, oy),
                (base.ctx_3d, loc_host, base.eixo_mundo),
                base.versao,
            );

            let desc = if let Some(esp) = barra.espacamento_cm {
                format!("Armadura {} c/{} cm", barra.posicao, esp)
            } else {
                format!("Armadura {}", barra.posicao)
            };
            let bar_id = escrever_entidade_barra(
                &mut step,
                &base,
                barra,
                EntidadeBarra {
                    guid: gerar_guid("armadura", &chave_barra),
                    desc,
                    tag: barra.posicao.as_str(),
                    formas: (loc_bar, prod_bar),
                },
            );

            let p_pos = step.add(
                "IFCPROPERTYSINGLEVALUE",
                args![
                    "Posicao",
                    Value::Null,
                    Value::Typed("IFCLABEL", Box::new(Value::from(barra.posicao.as_str()))),
                    Value::Null
                ],
            );
            let p_qtd = step.add(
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
            );
            let p_peso = propriedade(
                &mut step,
                "PesoTotal_kg",
                real_tipado("IFCREAL", barra.peso_kg),
            );
            let p_taxa = propriedade(
                &mut step,
                "TaxaAco_kg_m3",
                real_tipado("IFCREAL", taxa_host),
            );
            let p_volume = propriedade(
                &mut step,
                "VolumeAco_m3",
                real_tipado("IFCREAL", volume_aco_m3(barra)),
            );
            let pset_arm = step.add(
                "IFCPROPERTYSET",
                args![
                    gerar_guid("pset-armadura", &chave_barra),
                    base.owner,
                    "Pset_TRSulArmadura",
                    Value::Null,
                    vec![p_pos, p_qtd, p_peso, p_taxa, p_volume]
                ],
            );
            step.add(
                "IFCRELDEFINESBYPROPERTIES",
                args![
                    gerar_guid("relprop-armadura", &chave_barra),
                    base.owner,
                    Value::Null,
                    Value::Null,
                    vec![bar_id],
                    pset_arm
                ],
            );

            match host_ent {
                Some(ent) => {
                    let entrada = hospedeiros
                        .entry(chave_host)
                        .or_insert_with(|| (ent, Vec::new()));
                    entrada.1.push(bar_id);
                }
                // Sem hospedeiro: fica no pavimento inicial, na relação espacial (nunca agregada)
                None => {
                    if let Some(primeiro) = pavimentos.first() {
                        elementos
                            .por_pavimento
                            .entry(primeiro.clone())
                            .or_default()
                            .push(bar_id);
                    }
                }
            }
        }

        for (chave_host, (host_ent, bar_ids)) in hospedeiros {
            step.add(
                "IFCRELAGGREGATES",
                args![
                    gerar_guid("relagg-armadura", &[nome, chave_host.as_str()]),
                    base.owner,
                    Value::Null,
                    Value::Null,
                    host_ent,
                    bar_ids
                ],
            );
        }
    }

    escrever_contencao(&mut step, &base, nome, elementos.por_pavimento, &storeys)?;
    Ok(step.finish(&cabecalho_arquivo(&cx)))
}

/// Nome do projeto não pode ser vazio (regra comum aos dois caminhos de exportação).
fn validar_nome(projeto: &ProjetoBim) -> Result<(), ErroBim> {
    if projeto.nome.trim().is_empty() {
        return Err(ErroBim::ParametroInvalido {
            mensagem: "nome do projeto BIM não pode ser vazio".to_owned(),
        });
    }
    Ok(())
}

/// Dados de cabeçalho e de georreferência do arquivo, comuns aos dois caminhos de exportação.
struct Contexto<'a> {
    nome: &'a str,
    autor: &'a str,
    org: &'a str,
    carimbo: i64,
    epsg: &'a str,
    versao: VersaoIfc,
    /// Origem local `O` (piso do menor X e do menor Y).
    origem: (f64, f64),
}

impl<'a> Contexto<'a> {
    fn new(projeto: &'a ProjetoBim, opcoes: &OpcoesIfc, epsg: &'a str, origem: (f64, f64)) -> Self {
        let autor = if projeto.autor.trim().is_empty() {
            "TRSul Civil"
        } else {
            projeto.autor.as_str()
        };
        let org = if projeto.organizacao.trim().is_empty() {
            "TRSul"
        } else {
            projeto.organizacao.as_str()
        };
        Self {
            nome: projeto.nome.as_str(),
            autor,
            org,
            carimbo: opcoes.carimbo_unix,
            epsg,
            versao: opcoes.versao,
            origem,
        }
    }
}

/// Entidades comuns a todo arquivo: autoria, contexto geométrico, placements de mundo e
/// do edifício (usado pelos pavimentos).
struct Base {
    owner: Id,
    ctx_3d: Id,
    eixo_mundo: Id,
    loc_building: Id,
    ifc_building: Id,
    versao: VersaoIfc,
    /// Origem local `O` das coordenadas gravadas.
    origem: (f64, f64),
}

/// Elemento preparado: referência, quantitativo e malha fechada.
type DadosElementos<'a> = Vec<(&'a ElementoBim, QuantitativoElemento, MalhaBim)>;

/// Pavimentos escritos: entidade e placement por nome.
struct Pavimentos {
    por_nome: BTreeMap<String, (Id, Id)>,
}

/// Elementos escritos: entidade e placement por id, e as entidades de cada pavimento.
struct Elementos {
    ent_por_id: BTreeMap<String, (Id, Id)>,
    por_pavimento: BTreeMap<String, Vec<Id>>,
}

/// Campos próprios de uma `IFCREINFORCINGBAR` (o resto vem da barra).
struct EntidadeBarra<'a> {
    guid: String,
    desc: String,
    tag: &'a str,
    formas: (Id, Option<Id>),
}

/// Valida e prepara os elementos: ids únicos, quantitativo e malha de cada um, e os nomes dos
/// pavimentos na ordem em que aparecem.
fn preparar_elementos(projeto: &ProjetoBim) -> Result<(DadosElementos<'_>, Vec<String>), ErroBim> {
    let mut ids_vistos = BTreeSet::new();
    let mut dados_elementos: Vec<(&ElementoBim, QuantitativoElemento, MalhaBim)> =
        Vec::with_capacity(projeto.elementos.len());
    let mut pavimentos: Vec<String> = Vec::new();
    let mut pavimentos_vistos = BTreeSet::new();

    for el in &projeto.elementos {
        if !ids_vistos.insert(el.id().to_owned()) {
            return Err(ErroBim::IdDuplicado {
                id: el.id().to_owned(),
            });
        }
        let q = el.quantitativo()?;
        let malha = gerar_malha(el)?;
        if pavimentos_vistos.insert(el.pavimento().to_owned()) {
            pavimentos.push(el.pavimento().to_owned());
        }
        dados_elementos.push((el, q, malha));
    }
    Ok((dados_elementos, pavimentos))
}

/// Cabeçalho STEP: autoria, unidades, contexto geométrico e o `IfcProject` com o `IfcSite`
/// e o `IfcBuilding` (e a georreferência de cada esquema).
fn escrever_base(step: &mut StepWriter, cx: &Contexto<'_>) -> Base {
    let nome = cx.nome;
    let autor = cx.autor;
    let org = cx.org;
    let carimbo = cx.carimbo;
    let (ox, oy) = cx.origem;
    let versao = cx.versao;
    let epsg = cx.epsg;

    // Cabeçalho de autoria, unidades e contexto geométrico
    let pessoa = step.add(
        "IFCPERSON",
        args![
            Value::Null,
            Value::Null,
            autor,
            Value::Null,
            Value::Null,
            Value::Null,
            Value::Null,
            Value::Null
        ],
    );
    let organizacao = step.add(
        "IFCORGANIZATION",
        args![Value::Null, org, Value::Null, Value::Null, Value::Null],
    );
    let pessoa_org = step.add(
        "IFCPERSONANDORGANIZATION",
        args![pessoa, organizacao, Value::Null],
    );
    let app = step.add(
        "IFCAPPLICATION",
        args![organizacao, "0.1.0", "TRSul Civil BIM", "TRSulCivilBIM"],
    );
    let owner = step.add(
        "IFCOWNERHISTORY",
        args![
            pessoa_org,
            app,
            Value::Null,
            Value::Enum("ADDED"),
            carimbo,
            pessoa_org,
            app,
            carimbo
        ],
    );

    let origem = step.add("IFCCARTESIANPOINT", args![reals(&[0.0, 0.0, 0.0])]);
    let dir_z = step.add("IFCDIRECTION", args![reals(&[0.0, 0.0, 1.0])]);
    let dir_x = step.add("IFCDIRECTION", args![reals(&[1.0, 0.0, 0.0])]);
    let eixo_mundo = step.add("IFCAXIS2PLACEMENT3D", args![origem, dir_z, dir_x]);
    let loc_mundo = step.add("IFCLOCALPLACEMENT", args![Value::Null, eixo_mundo]);
    let ctx_3d = step.add(
        "IFCGEOMETRICREPRESENTATIONCONTEXT",
        args![
            Value::Null,
            "Model",
            3i64,
            tol::COMPRIMENTO,
            eixo_mundo,
            Value::Null
        ],
    );

    let u_comp = step.add(
        "IFCSIUNIT",
        args![
            Value::Derived,
            Value::Enum("LENGTHUNIT"),
            Value::Null,
            Value::Enum("METRE")
        ],
    );
    let u_area = step.add(
        "IFCSIUNIT",
        args![
            Value::Derived,
            Value::Enum("AREAUNIT"),
            Value::Null,
            Value::Enum("SQUARE_METRE")
        ],
    );
    let u_vol = step.add(
        "IFCSIUNIT",
        args![
            Value::Derived,
            Value::Enum("VOLUMEUNIT"),
            Value::Null,
            Value::Enum("CUBIC_METRE")
        ],
    );
    let u_ang = step.add(
        "IFCSIUNIT",
        args![
            Value::Derived,
            Value::Enum("PLANEANGLEUNIT"),
            Value::Null,
            Value::Enum("RADIAN")
        ],
    );
    let u_massa = step.add(
        "IFCSIUNIT",
        args![
            Value::Derived,
            Value::Enum("MASSUNIT"),
            Value::Enum("KILO"),
            Value::Enum("GRAM")
        ],
    );
    let u_forca = step.add(
        "IFCSIUNIT",
        args![
            Value::Derived,
            Value::Enum("FORCEUNIT"),
            Value::Enum("KILO"),
            Value::Enum("NEWTON")
        ],
    );
    let unidades = step.add(
        "IFCUNITASSIGNMENT",
        args![vec![u_comp, u_area, u_vol, u_ang, u_massa, u_forca]],
    );

    let ifc_project = step.add(
        "IFCPROJECT",
        args![
            gerar_guid("projeto", &[nome]),
            owner,
            nome,
            Value::Null,
            Value::Null,
            Value::Null,
            Value::Null,
            vec![ctx_3d],
            unidades
        ],
    );

    let ifc_site = step.add(
        "IFCSITE",
        args![
            gerar_guid("site", &[nome]),
            owner,
            "Terreno",
            Value::Null,
            Value::Null,
            loc_mundo,
            Value::Null,
            Value::Null,
            Value::Enum("ELEMENT"),
            Value::Null,
            Value::Null,
            Value::Null,
            Value::Null,
            Value::Null
        ],
    );
    step.add(
        "IFCRELAGGREGATES",
        args![
            gerar_guid("rel-site", &[nome]),
            owner,
            Value::Null,
            Value::Null,
            ifc_project,
            vec![ifc_site]
        ],
    );

    let loc_building = step.add("IFCLOCALPLACEMENT", args![loc_mundo, eixo_mundo]);
    let ifc_building = step.add(
        "IFCBUILDING",
        args![
            gerar_guid("predio", &[nome]),
            owner,
            nome,
            Value::Null,
            Value::Null,
            loc_building,
            Value::Null,
            Value::Null,
            Value::Enum("ELEMENT"),
            Value::Null,
            Value::Null,
            Value::Null
        ],
    );
    step.add(
        "IFCRELAGGREGATES",
        args![
            gerar_guid("rel-predio", &[nome]),
            owner,
            Value::Null,
            Value::Null,
            ifc_site,
            vec![ifc_building]
        ],
    );

    // Georreferência: IFC4 usa entidades de CRS; IFC2X3 usa Psets no IfcSite
    match versao {
        VersaoIfc::Ifc4 => {
            let crs = step.add(
                "IFCPROJECTEDCRS",
                args![
                    epsg,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null
                ],
            );
            step.add(
                "IFCMAPCONVERSION",
                args![ctx_3d, crs, ox, oy, 0.0, 1.0, 0.0, 1.0],
            );
        }
        VersaoIfc::Ifc2x3 => {
            let crs_props = vec![propriedade(
                step,
                "Name",
                Value::Typed("IFCLABEL", Box::new(Value::from(epsg))),
            )];
            let mapa_props = vec![
                propriedade(step, "Eastings", real_tipado("IFCLENGTHMEASURE", ox)),
                propriedade(step, "Northings", real_tipado("IFCLENGTHMEASURE", oy)),
                propriedade(
                    step,
                    "OrthogonalHeight",
                    real_tipado("IFCLENGTHMEASURE", 0.0),
                ),
                propriedade(step, "XAxisAbscissa", real_tipado("IFCREAL", 1.0)),
                propriedade(step, "XAxisOrdinate", real_tipado("IFCREAL", 0.0)),
                propriedade(step, "Scale", real_tipado("IFCREAL", 1.0)),
            ];
            for (nome_pset, props) in [
                ("ePSet_ProjectedCRS", crs_props),
                ("ePSet_MapConversion", mapa_props),
            ] {
                let pset = step.add(
                    "IFCPROPERTYSET",
                    args![
                        gerar_guid("pset-georref", &[nome, nome_pset]),
                        owner,
                        nome_pset,
                        Value::Null,
                        props
                    ],
                );
                step.add(
                    "IFCRELDEFINESBYPROPERTIES",
                    args![
                        gerar_guid("relprop-georref", &[nome, nome_pset]),
                        owner,
                        Value::Null,
                        Value::Null,
                        vec![ifc_site],
                        pset
                    ],
                );
            }
        }
    }

    Base {
        owner,
        ctx_3d,
        eixo_mundo,
        loc_building,
        ifc_building,
        versao,
        origem: cx.origem,
    }
}

/// Pavimentos (`IFCBUILDINGSTOREY`) na ordem dada, agregados ao edifício.
fn escrever_pavimentos(
    step: &mut StepWriter,
    base: &Base,
    nome: &str,
    pavimentos: &[String],
) -> Pavimentos {
    let mut por_nome: BTreeMap<String, (Id, Id)> = BTreeMap::new();
    let mut ids: Vec<Id> = Vec::with_capacity(pavimentos.len());
    for pav in pavimentos {
        let loc_storey = step.add(
            "IFCLOCALPLACEMENT",
            args![base.loc_building, base.eixo_mundo],
        );
        let ifc_storey = step.add(
            "IFCBUILDINGSTOREY",
            args![
                gerar_guid("pavimento", &[nome, pav.as_str()]),
                base.owner,
                pav.as_str(),
                Value::Null,
                Value::Null,
                loc_storey,
                Value::Null,
                Value::Null,
                Value::Enum("ELEMENT"),
                0.0
            ],
        );
        por_nome.insert(pav.clone(), (ifc_storey, loc_storey));
        ids.push(ifc_storey);
    }
    step.add(
        "IFCRELAGGREGATES",
        args![
            gerar_guid("rel-pavimentos", &[nome]),
            base.owner,
            Value::Null,
            Value::Null,
            base.ifc_building,
            ids.clone()
        ],
    );
    Pavimentos { por_nome }
}

/// Elementos de concreto: pontos, faces, `IFCFACETEDBREP` e `Pset_TRSulQuantitativos`.
fn escrever_elementos(
    step: &mut StepWriter,
    base: &Base,
    nome: &str,
    dados: &[(&ElementoBim, QuantitativoElemento, MalhaBim)],
    pavimentos: &Pavimentos,
) -> Result<Elementos, ErroBim> {
    let (ox, oy) = base.origem;
    let mut elementos_por_pavimento: BTreeMap<String, Vec<Id>> = BTreeMap::new();
    let mut ent_por_id_el: BTreeMap<String, (Id, Id)> = BTreeMap::new();
    for (el, q, malha) in dados {
        let Some(&(_, loc_storey)) = pavimentos.por_nome.get(&q.pavimento) else {
            return Err(ErroBim::ParametroInvalido {
                mensagem: format!("pavimento não registrado: {}", q.pavimento),
            });
        };

        let mut vert_ids = Vec::with_capacity(malha.vertices.len());
        for &[vx, vy, vz] in &malha.vertices {
            let pid = step.add("IFCCARTESIANPOINT", args![reals(&[vx - ox, vy - oy, vz])]);
            vert_ids.push(pid);
        }

        let mut face_ids = Vec::with_capacity(malha.faces_triangulares.len());
        for &[i0, i1, i2] in &malha.faces_triangulares {
            let (Some(&p0), Some(&p1), Some(&p2)) =
                (vert_ids.get(i0), vert_ids.get(i1), vert_ids.get(i2))
            else {
                return Err(ErroBim::GeometriaDegenerada {
                    mensagem: "índice de face fora dos limites durante exportação IFC".to_owned(),
                });
            };
            let ploop = step.add("IFCPOLYLOOP", args![vec![p0, p1, p2]]);
            let bound = step.add("IFCFACEOUTERBOUND", args![ploop, true]);
            let face = step.add("IFCFACE", args![vec![bound]]);
            face_ids.push(face);
        }

        let shell = step.add("IFCCLOSEDSHELL", args![face_ids]);
        let brep = step.add("IFCFACETEDBREP", args![shell]);
        let shape_rep = step.add(
            "IFCSHAPEREPRESENTATION",
            args![base.ctx_3d, "Body", "Brep", vec![brep]],
        );
        let prod_shape = step.add(
            "IFCPRODUCTDEFINITIONSHAPE",
            args![Value::Null, Value::Null, vec![shape_rep]],
        );
        let loc_el = step.add("IFCLOCALPLACEMENT", args![loc_storey, base.eixo_mundo]);

        let tipo_rotulo = q.tipo.rotulo();
        let nome_entidade = nome_entidade_ifc(el, base.versao);
        let guid_el = gerar_guid("elemento", &[nome, el.id()]);
        let mut atributos: Vec<Value> = vec![
            guid_el.into(),
            base.owner.into(),
            el.id().into(),
            tipo_rotulo.into(),
            tipo_rotulo.into(),
            loc_el.into(),
            prod_shape.into(),
            el.id().into(),
        ];
        if let Some(final_attr) = atributo_final(el, base.versao) {
            atributos.push(final_attr);
        }
        let ent_id = step.add(nome_entidade, atributos);

        // PropertySet Pset_TRSulQuantitativos
        let p_vol = propriedade(
            step,
            "VolumeConcreto_m3",
            real_tipado("IFCREAL", q.volume_m3),
        );
        let p_area = propriedade(
            step,
            "AreaForma_m2",
            real_tipado("IFCREAL", q.area_forma_m2),
        );
        let p_peso = propriedade(step, "PesoProprio_kN", real_tipado("IFCREAL", q.peso_kn));
        let p_fck = propriedade(
            step,
            "Fck_MPa",
            real_tipado("IFCREAL", el.material().fck_mpa),
        );
        let pset = step.add(
            "IFCPROPERTYSET",
            args![
                gerar_guid("pset-quantitativos", &[nome, el.id()]),
                base.owner,
                "Pset_TRSulQuantitativos",
                Value::Null,
                vec![p_vol, p_area, p_peso, p_fck]
            ],
        );
        step.add(
            "IFCRELDEFINESBYPROPERTIES",
            args![
                gerar_guid("relprop-quantitativos", &[nome, el.id()]),
                base.owner,
                Value::Null,
                Value::Null,
                vec![ent_id],
                pset
            ],
        );

        ent_por_id_el.insert(el.id().to_owned(), (ent_id, loc_el));
        elementos_por_pavimento
            .entry(q.pavimento.clone())
            .or_default()
            .push(ent_id);
    }
    Ok(Elementos {
        ent_por_id: ent_por_id_el,
        por_pavimento: elementos_por_pavimento,
    })
}

/// `IFCREINFORCINGBAR` de uma barra, com a forma e os atributos comuns (nome = posição, aço,
/// diâmetro, área de seção no IFC2X3, comprimento). Devolve o id.
fn escrever_entidade_barra(
    step: &mut StepWriter,
    base: &Base,
    barra: &BarraBim,
    entidade: EntidadeBarra<'_>,
) -> Id {
    let diam_m = barra.bitola_mm / 1000.0;
    let comp_m = barra.comprimento_cm / 100.0;
    let area_m2 = 0.25 * PI * diam_m * diam_m;
    // CrossSectionArea é obrigatória no IFC2X3 e opcional (fica `$`) no IFC4
    let area_attr = match base.versao {
        VersaoIfc::Ifc2x3 => Value::Real(area_m2),
        VersaoIfc::Ifc4 => Value::Null,
    };
    let (loc_bar, prod_bar) = entidade.formas;
    step.add(
        "IFCREINFORCINGBAR",
        args![
            entidade.guid,
            base.owner,
            barra.posicao.as_str(),
            entidade.desc,
            barra.aco_tipo.as_str(),
            loc_bar,
            prod_bar,
            entidade.tag,
            barra.aco_tipo.as_str(),
            diam_m,
            area_attr,
            comp_m,
            Value::Enum("NOTDEFINED"),
            Value::Null
        ],
    )
}

/// Relação espacial de cada pavimento: elementos e barras sem hospedeiro.
fn escrever_contencao(
    step: &mut StepWriter,
    base: &Base,
    nome: &str,
    por_pavimento: BTreeMap<String, Vec<Id>>,
    pavimentos: &Pavimentos,
) -> Result<(), ErroBim> {
    for (pavimento, els) in por_pavimento {
        let Some(&(ifc_storey, _)) = pavimentos.por_nome.get(&pavimento) else {
            return Err(ErroBim::ParametroInvalido {
                mensagem: format!("pavimento não registrado: {pavimento}"),
            });
        };
        step.add(
            "IFCRELCONTAINEDINSPATIALSTRUCTURE",
            args![
                gerar_guid("contencao-pavimento", &[nome, pavimento.as_str()]),
                base.owner,
                Value::Null,
                Value::Null,
                els,
                ifc_storey
            ],
        );
    }
    Ok(())
}

/// Cabeçalho STEP do arquivo (`FILE_DESCRIPTION`, `FILE_NAME`, `FILE_SCHEMA`).
fn cabecalho_arquivo(cx: &Contexto<'_>) -> Header {
    let view = match cx.versao {
        VersaoIfc::Ifc4 => "ViewDefinition [ReferenceView_V1.2]",
        VersaoIfc::Ifc2x3 => "ViewDefinition [CoordinationView_V2.0]",
    };
    Header {
        description: vec![view.to_owned()],
        name: format!("{}.ifc", cx.nome),
        time_stamp: data_iso_de_carimbo(cx.carimbo),
        author: vec![cx.autor.to_owned()],
        organization: vec![cx.org.to_owned()],
        preprocessor_version: "TRSul Civil BIM".to_owned(),
        originating_system: "TRSul Civil".to_owned(),
        authorization: String::new(),
        schema: cx.versao.schema().to_owned(),
    }
}

/// Emite a forma de uma barra e devolve `(placement, representação)`.
///
/// Sem eixo: placement relativo ao hospedeiro e representação `$`. Com eixos: o placement fica no
/// primeiro ponto do primeiro eixo (em coordenadas locais) e cada eixo vira um `IFCSWEPTDISKSOLID`
/// sobre uma `IFCPOLYLINE` relativa a esse ponto.
fn emitir_forma_barra(
    step: &mut StepWriter,
    barra: &BarraBim,
    (ox, oy): (f64, f64),
    (ctx_3d, loc_host, eixo_mundo): (Id, Id, Id),
    versao: VersaoIfc,
) -> (Id, Option<Id>) {
    let Some(primeiro) = barra.eixos.first().and_then(|e| e.first()).copied() else {
        return (
            step.add("IFCLOCALPLACEMENT", args![loc_host, eixo_mundo]),
            None,
        );
    };
    let base = ponto_local(primeiro, ox, oy);
    let [bx, by, bz] = base;
    let p_loc = step.add("IFCCARTESIANPOINT", args![reals(&base)]);
    let eixo_barra = step.add(
        "IFCAXIS2PLACEMENT3D",
        args![p_loc, Value::Null, Value::Null],
    );
    let loc_bar = step.add("IFCLOCALPLACEMENT", args![loc_host, eixo_barra]);

    let raio_m = barra.bitola_mm / 2000.0;
    let mut itens: Vec<Id> = Vec::with_capacity(barra.eixos.len());
    for eixo in &barra.eixos {
        let mut pontos: Vec<Id> = Vec::with_capacity(eixo.len());
        for &ponto in eixo {
            let [x, y, z] = ponto_local(ponto, ox, oy);
            pontos.push(step.add("IFCCARTESIANPOINT", args![reals(&[x - bx, y - by, z - bz])]));
        }
        let polilinha = step.add("IFCPOLYLINE", args![pontos]);
        // IFC2X3 exige StartParam e EndParam. A parametrização da IfcPolyline (ISO 10303-42) tem uma
        // unidade por trecho, então a faixa vai de 0 ao número de trechos (n pontos - 1). No IFC4 são opcionais.
        let (inicio, fim) = match versao {
            VersaoIfc::Ifc4 => (Value::Null, Value::Null),
            VersaoIfc::Ifc2x3 => (
                Value::Real(0.0),
                Value::Real(f64::from(
                    u32::try_from(eixo.len().saturating_sub(1)).unwrap_or(0),
                )),
            ),
        };
        itens.push(step.add(
            "IFCSWEPTDISKSOLID",
            args![polilinha, raio_m, Value::Null, inicio, fim],
        ));
    }
    let shape = step.add(
        "IFCSHAPEREPRESENTATION",
        args![ctx_3d, "Body", "AdvancedSweptSolid", itens],
    );
    let prod = step.add(
        "IFCPRODUCTDEFINITIONSHAPE",
        args![Value::Null, Value::Null, vec![shape]],
    );
    (loc_bar, Some(prod))
}

/// Origem local `O` = (piso do menor X, piso do menor Y) sobre todos os vértices das malhas e
/// todos os pontos dos eixos das barras. Sem pontos (não ocorre com projeto válido), `(0, 0)`.
fn origem_local(
    dados: &[(&ElementoBim, QuantitativoElemento, MalhaBim)],
    barras: &[BarraBim],
) -> (f64, f64) {
    origem_de_pontos(
        dados,
        barras
            .iter()
            .flat_map(|b| b.eixos.iter().flatten().copied()),
    )
}

/// Origem local sobre os vértices das malhas e mais os `pontos` dados (eixos dos conjuntos).
fn origem_de_pontos(
    dados: &[(&ElementoBim, QuantitativoElemento, MalhaBim)],
    pontos: impl Iterator<Item = [f64; 3]>,
) -> (f64, f64) {
    let vertices = dados
        .iter()
        .flat_map(|(_, _, malha)| malha.vertices.iter().copied());
    let (min_x, min_y) = vertices
        .chain(pontos)
        .fold((f64::INFINITY, f64::INFINITY), |(ax, ay), [x, y, _]| {
            (ax.min(x), ay.min(y))
        });
    if min_x.is_finite() && min_y.is_finite() {
        (min_x.floor(), min_y.floor())
    } else {
        (0.0, 0.0)
    }
}

/// Ponto em coordenadas locais: `p − O`, com `O` no plano (o `z` de `O` é zero).
fn ponto_local([x, y, z]: [f64; 3], ox: f64, oy: f64) -> [f64; 3] {
    [x - ox, y - oy, z]
}

/// Volume de aço da barra (m³): `Σ π r² L` por eixo; sem eixo, `π r² L × quantidade`.
fn volume_aco_m3(barra: &BarraBim) -> f64 {
    let raio = barra.bitola_mm / 2000.0;
    let area = PI * raio * raio;
    if barra.eixos.is_empty() {
        area * (barra.comprimento_cm / 100.0) * f64::from(barra.quantidade)
    } else {
        barra
            .eixos
            .iter()
            .map(|eixo| area * comprimento_polilinha(eixo))
            .sum()
    }
}

/// Comprimento de uma polilinha 3D (soma dos trechos).
fn comprimento_polilinha(eixo: &[[f64; 3]]) -> f64 {
    eixo.windows(2)
        .map(|par| match par {
            [a, b] => comprimento_trecho(a, b),
            _ => 0.0,
        })
        .sum()
}

/// Normaliza o código EPSG: vazio vira `""`; `31982` ou `EPSG:31982` (qualquer caixa) viram
/// `EPSG:31982`, com 1 a 6 dígitos. Outro texto é erro.
pub fn normalizar_epsg(texto: &str) -> Result<String, ErroBim> {
    let limpo = texto.trim();
    if limpo.is_empty() {
        return Ok(String::new());
    }
    let com_prefixo = limpo
        .get(..5)
        .is_some_and(|p| p.eq_ignore_ascii_case("EPSG:"));
    let codigo = if com_prefixo {
        limpo.get(5..).unwrap_or("")
    } else {
        limpo
    };
    let valido = (1..=6).contains(&codigo.len()) && codigo.bytes().all(|b| b.is_ascii_digit());
    if valido {
        Ok(format!("EPSG:{codigo}"))
    } else {
        Err(ErroBim::ParametroInvalido {
            mensagem: format!(
                "código EPSG inválido: `{texto}` (use de 1 a 6 dígitos, ex.: 31982, ou deixe vazio)"
            ),
        })
    }
}

/// Propriedade simples (`IFCPROPERTYSINGLEVALUE`) do Pset de georreferência ou de quantitativos.
fn propriedade(step: &mut StepWriter, nome: &str, valor: Value) -> Id {
    step.add(
        "IFCPROPERTYSINGLEVALUE",
        args![nome, Value::Null, valor, Value::Null],
    )
}

/// Real envolvido pelo tipo SELECT (`IFCREAL(x)`, `IFCLENGTHMEASURE(x)`).
fn real_tipado(tipo: &'static str, x: f64) -> Value {
    Value::Typed(tipo, Box::new(Value::Real(x)))
}

/// `IfcGloballyUniqueId` determinístico: o escopo é a semente e cada parte entra com o próprio
/// tamanho na frente, para que ("ab", "c") e ("a", "bc") gerem ids diferentes.
fn gerar_guid(escopo: &str, partes: &[&str]) -> String {
    let tag: String = partes
        .iter()
        .map(|p| format!("{}:{}", p.len(), p))
        .collect();
    guid::guid(escopo, &tag)
}

fn nome_entidade_ifc(el: &ElementoBim, versao: VersaoIfc) -> &'static str {
    match el {
        ElementoBim::PilarRetangular { .. } | ElementoBim::PilarCircular { .. } => "IFCCOLUMN",
        ElementoBim::VigaRetangular { .. } | ElementoBim::VigaT { .. } => "IFCBEAM",
        ElementoBim::LajeMacica { .. } => "IFCSLAB",
        ElementoBim::SapataIsolada { .. } => "IFCFOOTING",
        ElementoBim::MuroArrimo { .. } => "IFCWALL",
        ElementoBim::BueiroCelular { .. } => match versao {
            VersaoIfc::Ifc4 => "IFCCIVILELEMENT",
            VersaoIfc::Ifc2x3 => "IFCBUILDINGELEMENTPROXY",
        },
        ElementoBim::SolidoLivre { .. } => "IFCBUILDINGELEMENTPROXY",
    }
}

/// Último atributo extra de cada entidade, conforme o esquema:
/// IFC4 `IFCCIVILELEMENT` tem só 8 atributos; IFC4 demais têm `PredefinedType`;
/// IFC2X3 `IFCBUILDINGELEMENTPROXY` (bueiro e sólido livre) tem `CompositionType` (`$`); IFC2X3 laje e
/// sapata têm `PredefinedType`; IFC2X3 pilar, viga e muro não têm atributo final.
fn atributo_final(el: &ElementoBim, versao: VersaoIfc) -> Option<Value> {
    match (versao, el) {
        (VersaoIfc::Ifc4, ElementoBim::BueiroCelular { .. }) => None,
        (VersaoIfc::Ifc4, _) => Some(Value::Enum("NOTDEFINED")),
        (
            VersaoIfc::Ifc2x3,
            ElementoBim::BueiroCelular { .. } | ElementoBim::SolidoLivre { .. },
        ) => Some(Value::Null),
        (VersaoIfc::Ifc2x3, ElementoBim::LajeMacica { .. } | ElementoBim::SapataIsolada { .. }) => {
            Some(Value::Enum("NOTDEFINED"))
        }
        (VersaoIfc::Ifc2x3, _) => None,
    }
}

/// Data e hora civis (UTC, `AAAA-MM-DDTHH:MM:SS`) de um carimbo em segundos desde 1970-01-01.
fn data_iso_de_carimbo(carimbo: i64) -> String {
    let dias = carimbo.div_euclid(86_400);
    let segundos = carimbo.rem_euclid(86_400);
    let (ano, mes, dia) = civil_de_dias(dias);
    format!(
        "{ano:04}-{mes:02}-{dia:02}T{:02}:{:02}:{:02}",
        segundos / 3600,
        (segundos % 3600) / 60,
        segundos % 60
    )
}

/// Data civil (ano, mês, dia) de um número de dias desde 1970-01-01 (algoritmo `civil_from_days`
/// de Howard Hinnant, proleptic Gregoriano).
fn civil_de_dias(dias: i64) -> (i64, i64, i64) {
    let z = dias + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let dia = doy - (153 * mp + 2) / 5 + 1;
    let mes = if mp < 10 { mp + 3 } else { mp - 9 };
    let ano = yoe + era * 400 + i64::from(mes <= 2);
    (ano, mes, dia)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn carimbo_vira_data_iso() {
        let casos: [(i64, &str); 8] = [
            (0, "1970-01-01T00:00:00"),
            (951_782_400, "2000-02-29T00:00:00"),
            (1_733_856_000, "2024-12-10T18:40:00"),
            (1_797_285_375, "2026-12-14T21:56:15"),
            (4_102_444_799, "2099-12-31T23:59:59"),
            (-86_400, "1969-12-31T00:00:00"),
            (-1, "1969-12-31T23:59:59"),
            (-86_401, "1969-12-30T23:59:59"),
        ];
        for (carimbo, esperado) in casos {
            assert_eq!(data_iso_de_carimbo(carimbo), esperado, "carimbo {carimbo}");
        }
    }

    #[test]
    fn epsg_normaliza_e_recusa() {
        assert_eq!(normalizar_epsg("").as_deref(), Ok(""));
        assert_eq!(normalizar_epsg(" 31982 ").as_deref(), Ok("EPSG:31982"));
        assert_eq!(normalizar_epsg("epsg:31983").as_deref(), Ok("EPSG:31983"));
        assert_eq!(normalizar_epsg("EPSG:31982").as_deref(), Ok("EPSG:31982"));
        assert!(normalizar_epsg("EPSG:").is_err());
        assert!(normalizar_epsg("31982a").is_err());
        assert!(normalizar_epsg("1234567").is_err());
    }

    #[test]
    fn origem_e_piso_do_menor_xy() {
        let el = ElementoBim::PilarCircular {
            id: "O".to_owned(),
            pavimento: "P".to_owned(),
            base: [650_000.37, 7_100_000.9, 300.0],
            diametro: 0.4,
            altura: 2.0,
            material: crate::elementos::MaterialConcreto::padrao(),
        };
        let q = el.quantitativo().expect("quantitativo válido");
        let malha = gerar_malha(&el).expect("malha válida");
        let dados = vec![(&el, q, malha)];
        let (ox, oy) = origem_local(&dados, &[]);
        assert_eq!((ox, oy), (650_000.0, 7_100_000.0));
    }

    #[test]
    fn volume_aco_reta_l_e_u() {
        let base = BarraBim {
            id_elemento_bim: String::new(),
            posicao: "N".to_owned(),
            aco_tipo: crate::armadura::AcoTipoBim::Ca50,
            bitola_mm: 12.5,
            quantidade: 1,
            comprimento_cm: 300.0,
            peso_kg: 1.0,
            espacamento_cm: None,
            eixos: Vec::new(),
        };
        let reta = BarraBim {
            eixos: vec![vec![[0.0, 0.0, 0.0], [3.0, 0.0, 0.0]]],
            ..base.clone()
        };
        let l = BarraBim {
            eixos: vec![vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.5, 0.0]]],
            ..base.clone()
        };
        let u = BarraBim {
            eixos: vec![vec![
                [0.0, 0.0, 0.3],
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 0.0, 0.3],
            ]],
            ..base.clone()
        };
        let casos = [
            (volume_aco_m3(&reta), 0.000_368_155_389_092_553_9),
            (volume_aco_m3(&l), 0.000_184_077_694_546_276_96),
            (volume_aco_m3(&u), 0.000_196_349_540_849_362_1),
        ];
        for (medido, esperado) in casos {
            assert!(
                (medido - esperado).abs() <= 1e-12 * esperado,
                "volume {medido} != {esperado}"
            );
        }
        // Sem eixo: π r² L × quantidade (2 barras de 1 m, Ø12,5)
        let sem_eixo = BarraBim {
            quantidade: 2,
            comprimento_cm: 100.0,
            ..base.clone()
        };
        let esperado = PI * 0.00625 * 0.00625 * 2.0;
        assert!((volume_aco_m3(&sem_eixo) - esperado).abs() <= 1e-12 * esperado);
        // Duas barras com eixo reto de 1 m cada (Σ dos eixos, não só o 1º): 2 π r² × 1 m.
        let dois_eixos = BarraBim {
            quantidade: 2,
            eixos: vec![
                vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
                vec![[0.0, 0.2, 0.0], [1.0, 0.2, 0.0]],
            ],
            ..base.clone()
        };
        let esperado = 0.000_245_436_926_061_702_6;
        let medido = volume_aco_m3(&dois_eixos);
        assert!(
            (medido - esperado).abs() <= 1e-12 * esperado,
            "volume {medido} != {esperado}"
        );
    }

    fn barra_de_teste(eixos: Vec<Vec<[f64; 3]>>) -> BarraBim {
        BarraBim {
            id_elemento_bim: String::new(),
            posicao: "N1".to_owned(),
            aco_tipo: crate::armadura::AcoTipoBim::Ca50,
            bitola_mm: 12.5,
            quantidade: 1,
            comprimento_cm: 300.0,
            peso_kg: 1.0,
            espacamento_cm: None,
            eixos,
        }
    }

    fn header_de_teste() -> Header {
        Header {
            description: Vec::new(),
            name: String::new(),
            time_stamp: String::new(),
            author: Vec::new(),
            organization: Vec::new(),
            preprocessor_version: String::new(),
            originating_system: String::new(),
            authorization: String::new(),
            schema: String::new(),
        }
    }

    fn projeto_de_teste() -> ProjetoBim {
        ProjetoBim {
            nome: "Teste".to_owned(),
            autor: "Autor".to_owned(),
            organizacao: "Org".to_owned(),
            elementos: vec![ElementoBim::PilarCircular {
                id: "P1".to_owned(),
                pavimento: "Térreo".to_owned(),
                base: [10.0, 20.0, 0.0],
                diametro: 0.4,
                altura: 2.0,
                material: crate::elementos::MaterialConcreto::padrao(),
            }],
        }
    }

    #[test]
    fn opcoes_padrao_sem_carimbo_e_sem_epsg() {
        let o = OpcoesIfc::nova(VersaoIfc::Ifc2x3);
        assert!(matches!(o.versao, VersaoIfc::Ifc2x3));
        assert_eq!(o.carimbo_unix, 0);
        assert!(o.codigo_epsg.is_empty());
    }

    #[test]
    fn gerar_guid_separa_partes_pelo_tamanho() {
        assert_ne!(gerar_guid("p", &["ab", "c"]), gerar_guid("p", &["a", "bc"]));
    }

    #[test]
    fn barra_com_eixo_e_relativa_ao_primeiro_ponto() {
        let barra = barra_de_teste(vec![vec![[10.0, 20.0, 1.0], [13.0, 20.0, 1.0]]]);
        for versao in [VersaoIfc::Ifc4, VersaoIfc::Ifc2x3] {
            let mut step = StepWriter::new();
            let ctx = step.add("IFCGEOMETRICREPRESENTATIONCONTEXT", args![Value::Null]);
            let loc = step.add("IFCLOCALPLACEMENT", args![Value::Null, Value::Null]);
            let _ = emitir_forma_barra(&mut step, &barra, (0.0, 0.0), (ctx, loc, loc), versao);
            let texto = step.finish(&header_de_teste());
            // P = primeiro ponto − O; a diretriz sai em relação a P: (0,0,0) e (3,0,0).
            assert!(
                texto.contains("IFCCARTESIANPOINT((10.,20.,1.));"),
                "{versao}"
            );
            assert!(texto.contains("IFCCARTESIANPOINT((0.,0.,0.));"), "{versao}");
            assert!(texto.contains("IFCCARTESIANPOINT((3.,0.,0.));"), "{versao}");
            // Raio em metros (Ø12,5 mm: 0,00625 m); IFC2X3 leva StartParam 0 e o nº de trechos (1 unidade por trecho).
            let param = match versao {
                VersaoIfc::Ifc4 => "0.00625,$,$,$)",
                VersaoIfc::Ifc2x3 => "0.00625,$,0.,1.)",
            };
            assert!(texto.contains(param), "{versao}: {texto}");
        }
    }

    #[test]
    fn barra_em_l_tem_end_param_igual_ao_numero_de_trechos() {
        // Eixo em L com 3 pontos = 2 trechos: no IFC2X3 o EndParam é 2 (parametrização da IfcPolyline).
        let barra = barra_de_teste(vec![vec![
            [10.0, 20.0, 1.0],
            [13.0, 20.0, 1.0],
            [13.0, 21.0, 1.0],
        ]]);
        let mut step = StepWriter::new();
        let ctx = step.add("IFCGEOMETRICREPRESENTATIONCONTEXT", args![Value::Null]);
        let loc = step.add("IFCLOCALPLACEMENT", args![Value::Null, Value::Null]);
        let _ = emitir_forma_barra(
            &mut step,
            &barra,
            (0.0, 0.0),
            (ctx, loc, loc),
            VersaoIfc::Ifc2x3,
        );
        let texto = step.finish(&header_de_teste());
        assert!(texto.contains("0.00625,$,0.,2.)"), "{texto}");
        assert!(!texto.contains("0.00625,$,0.,3.)"), "{texto}");
    }

    #[test]
    fn barras_seguintes_sao_relativas_ao_p_da_primeira() {
        // Duas polilinhas: a 2ª começa 0,2 m acima da 1ª. Todas são relativas a P (1º ponto do 1º eixo).
        let barra = barra_de_teste(vec![
            vec![[10.0, 20.0, 1.0], [13.0, 20.0, 1.0]],
            vec![[10.0, 20.2, 1.0], [13.0, 20.2, 1.0]],
        ]);
        let mut step = StepWriter::new();
        let ctx = step.add("IFCGEOMETRICREPRESENTATIONCONTEXT", args![Value::Null]);
        let loc = step.add("IFCLOCALPLACEMENT", args![Value::Null, Value::Null]);
        let _ = emitir_forma_barra(
            &mut step,
            &barra,
            (0.0, 0.0),
            (ctx, loc, loc),
            VersaoIfc::Ifc4,
        );
        let texto = step.finish(&header_de_teste());
        assert!(texto.contains("IFCCARTESIANPOINT((0.,0.2,0.));"), "{texto}");
        assert!(texto.contains("IFCCARTESIANPOINT((3.,0.2,0.));"), "{texto}");
        assert_eq!(texto.matches("IFCSWEPTDISKSOLID(").count(), 2, "{texto}");
    }

    #[test]
    fn ownerhistory_tem_criacao_e_modificacao_com_o_carimbo() {
        let opcoes = OpcoesIfc {
            versao: VersaoIfc::Ifc4,
            carimbo_unix: 1_733_856_000,
            codigo_epsg: String::new(),
        };
        let texto = exportar_ifc_com_opcoes(&projeto_de_teste(), &[], &opcoes).expect("ifc válido");
        let owner = texto
            .lines()
            .find(|l| l.contains("IFCOWNERHISTORY("))
            .unwrap_or("");
        assert!(owner.contains(".ADDED.,1733856000,"), "{owner}");
        assert!(owner.ends_with(",1733856000);"), "{owner}");
    }

    #[test]
    fn carimbo_e_epsg_chegam_ao_arquivo() {
        let opcoes = OpcoesIfc {
            versao: VersaoIfc::Ifc4,
            carimbo_unix: 1_733_856_000,
            codigo_epsg: "31982".to_owned(),
        };
        let texto = exportar_ifc_com_opcoes(&projeto_de_teste(), &[], &opcoes).expect("ifc válido");
        assert!(texto.contains("2024-12-10T18:40:00"));
        assert!(texto.contains("IFCPROJECTEDCRS('EPSG:31982'"));
    }

    #[test]
    fn origem_inclui_os_eixos_das_barras() {
        let barra = barra_de_teste(vec![vec![[-2.5, 7.0, 0.0], [1.0, 3.0, 0.0]]]);
        assert_eq!(origem_local(&[], &[barra]), (-3.0, 3.0));
    }

    #[test]
    fn barra_com_eixo_usa_o_hospedeiro_no_placement() {
        let barra = barra_de_teste(vec![vec![[0.0, 0.0, 0.0], [3.0, 0.0, 0.0]]]);
        let mut step = StepWriter::new();
        let ctx = step.add("IFCGEOMETRICREPRESENTATIONCONTEXT", args![Value::Null]);
        let loc = step.add("IFCLOCALPLACEMENT", args![Value::Null, Value::Null]);
        let _ = emitir_forma_barra(
            &mut step,
            &barra,
            (0.0, 0.0),
            (ctx, loc, loc),
            VersaoIfc::Ifc4,
        );
        let texto = step.finish(&header_de_teste());
        assert!(
            texto.contains(&format!("IFCLOCALPLACEMENT(#{},#", loc.0)),
            "{texto}"
        );
    }

    #[test]
    fn georreferencia_ifc2x3_usa_length_measure() {
        let opcoes = OpcoesIfc::nova(VersaoIfc::Ifc2x3);
        let texto = exportar_ifc_com_opcoes(&projeto_de_teste(), &[], &opcoes).expect("ifc válido");
        // Origem do pilar em (10, 20) com raio 0,2: piso (9, 19).
        assert!(
            texto.contains("'Eastings',$,IFCLENGTHMEASURE(9.),$)"),
            "{texto}"
        );
        assert!(
            texto.contains("'Northings',$,IFCLENGTHMEASURE(19.),$)"),
            "{texto}"
        );
        // Demais propriedades do ePSet: altura com LENGTHMEASURE; eixo, escala e nome com os tipos certos.
        for esperado in [
            "'OrthogonalHeight',$,IFCLENGTHMEASURE(0.),$)",
            "'XAxisAbscissa',$,IFCREAL(1.),$)",
            "'XAxisOrdinate',$,IFCREAL(0.),$)",
            "'Scale',$,IFCREAL(1.),$)",
            "'Name',$,IFCLABEL(''),$)",
        ] {
            assert!(texto.contains(esperado), "falta {esperado}: {texto}");
        }
    }

    #[test]
    fn volume_de_aco_vai_para_o_pset_da_barra() {
        // Reta de 3 m, Ø12,5: π r² L = 0,000368155389… m³, gravado com 9 casas.
        let barra = barra_de_teste(vec![vec![[0.0, 0.0, 0.0], [3.0, 0.0, 0.0]]]);
        let texto = exportar_ifc_com_opcoes(
            &projeto_de_teste(),
            &[barra],
            &OpcoesIfc::nova(VersaoIfc::Ifc4),
        )
        .expect("ifc válido");
        assert!(
            texto.contains("'VolumeAco_m3',$,IFCREAL(0.000368155),$)"),
            "{texto}"
        );
    }
}

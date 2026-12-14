//! Exportador IFC4 e IFC2X3 em `std` puro (STEP Physical File `ISO-10303-21`).

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;
use std::fmt::{self, Write as _};

use crate::ErroBim;
use crate::armadura::{BarraBim, resumir_projeto_com_armaduras};
use crate::elementos::{ElementoBim, QuantitativoElemento};
use crate::geometria::{MalhaBim, gerar_malha};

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

struct GeradorStep {
    proximo_id: usize,
    linhas: String,
}

impl GeradorStep {
    fn novo() -> Self {
        Self {
            proximo_id: 1,
            linhas: String::new(),
        }
    }

    fn emitir(&mut self, entidade: &str) -> usize {
        let id = self.proximo_id;
        self.proximo_id += 1;
        let _ = writeln!(self.linhas, "#{id}={entidade};");
        id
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
    if projeto.nome.trim().is_empty() {
        return Err(ErroBim::ParametroInvalido {
            mensagem: "nome do projeto BIM não pode ser vazio".to_owned(),
        });
    }
    if projeto.elementos.is_empty() {
        return Err(ErroBim::ProjetoVazio);
    }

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

    let nome = projeto.nome.as_str();
    let nome_esc = escapar_step(&projeto.nome);
    let autor_esc = escapar_step(if projeto.autor.trim().is_empty() {
        "TRSul Civil"
    } else {
        &projeto.autor
    });
    let org_esc = escapar_step(if projeto.organizacao.trim().is_empty() {
        "TRSul"
    } else {
        &projeto.organizacao
    });

    let mut step = GeradorStep::novo();

    // Cabeçalho de autoria, unidades e contexto geométrico
    let pessoa = step.emitir(&format!("IFCPERSON($,$,'{autor_esc}',$,$,$,$,$)"));
    let org = step.emitir(&format!("IFCORGANIZATION($,'{org_esc}',$,$,$)"));
    let pessoa_org = step.emitir(&format!("IFCPERSONANDORGANIZATION(#{pessoa},#{org},$)"));
    let app = step.emitir(&format!(
        "IFCAPPLICATION(#{org},'0.1.0','TRSul Civil BIM','TRSulCivilBIM')"
    ));
    let owner = step.emitir(&format!(
        "IFCOWNERHISTORY(#{pessoa_org},#{app},$,.ADDED.,$,#{pessoa_org},#{app},1733856000)"
    ));

    let origem = step.emitir("IFCCARTESIANPOINT((0.,0.,0.))");
    let dir_z = step.emitir("IFCDIRECTION((0.,0.,1.))");
    let dir_x = step.emitir("IFCDIRECTION((1.,0.,0.))");
    let eixo_mundo = step.emitir(&format!("IFCAXIS2PLACEMENT3D(#{origem},#{dir_z},#{dir_x})"));
    let loc_mundo = step.emitir(&format!("IFCLOCALPLACEMENT($,#{eixo_mundo})"));
    let ctx_3d = step.emitir(&format!(
        "IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-4,#{eixo_mundo},$)"
    ));

    let u_comp = step.emitir("IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.)");
    let u_area = step.emitir("IFCSIUNIT(*,.AREAUNIT.,$,.SQUARE_METRE.)");
    let u_vol = step.emitir("IFCSIUNIT(*,.VOLUMEUNIT.,$,.CUBIC_METRE.)");
    let u_ang = step.emitir("IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.)");
    let u_massa = step.emitir("IFCSIUNIT(*,.MASSUNIT.,.KILO.,.GRAM.)");
    let u_forca = step.emitir("IFCSIUNIT(*,.FORCEUNIT.,.KILO.,.NEWTON.)");
    let unidades = step.emitir(&format!(
        "IFCUNITASSIGNMENT((#{u_comp},#{u_area},#{u_vol},#{u_ang},#{u_massa},#{u_forca}))"
    ));

    let guid_proj = gerar_guid("projeto", &[nome]);
    let ifc_project = step.emitir(&format!(
        "IFCPROJECT('{guid_proj}',#{owner},'{nome_esc}',$,$,$,$,(#{ctx_3d}),#{unidades})"
    ));

    let guid_site = gerar_guid("site", &[nome]);
    let ifc_site = step.emitir(&format!(
        "IFCSITE('{guid_site}',#{owner},'Terreno',$,$,#{loc_mundo},$,$,.ELEMENT.,$,$,$,$,$)"
    ));
    let guid_rel_site = gerar_guid("rel-site", &[nome]);
    step.emitir(&format!(
        "IFCRELAGGREGATES('{guid_rel_site}',#{owner},$,$,#{ifc_project},(#{ifc_site}))"
    ));

    let loc_building = step.emitir(&format!("IFCLOCALPLACEMENT(#{loc_mundo},#{eixo_mundo})"));
    let guid_bldg = gerar_guid("predio", &[nome]);
    let ifc_building = step.emitir(&format!(
        "IFCBUILDING('{guid_bldg}',#{owner},'{nome_esc}',$,$,#{loc_building},$,$,.ELEMENT.,$,$,$)"
    ));
    let guid_rel_bldg = gerar_guid("rel-predio", &[nome]);
    step.emitir(&format!(
        "IFCRELAGGREGATES('{guid_rel_bldg}',#{owner},$,$,#{ifc_site},(#{ifc_building}))"
    ));

    // Pavimentos
    let mut storey_por_nome: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut storey_ids: Vec<usize> = Vec::with_capacity(pavimentos.len());
    for pav in &pavimentos {
        let pav_esc = escapar_step(pav);
        let loc_storey = step.emitir(&format!("IFCLOCALPLACEMENT(#{loc_building},#{eixo_mundo})"));
        let guid_storey = gerar_guid("pavimento", &[nome, pav.as_str()]);
        let ifc_storey = step.emitir(&format!(
            "IFCBUILDINGSTOREY('{guid_storey}',#{owner},'{pav_esc}',$,$,#{loc_storey},$,$,.ELEMENT.,0.)"
        ));
        storey_por_nome.insert(pav.clone(), (ifc_storey, loc_storey));
        storey_ids.push(ifc_storey);
    }
    let refs_storeys = juntar_refs(&storey_ids);
    let guid_rel_storeys = gerar_guid("rel-pavimentos", &[nome]);
    step.emitir(&format!(
        "IFCRELAGGREGATES('{guid_rel_storeys}',#{owner},$,$,#{ifc_building},({refs_storeys}))"
    ));

    let resumo_arm = resumir_projeto_com_armaduras(projeto, barras)?;
    let taxa_por_id: BTreeMap<&str, f64> = resumo_arm
        .por_elemento
        .iter()
        .map(|r| (r.id_elemento_bim.as_str(), r.taxa_aco_kg_m3))
        .collect();

    // Elementos, geometria 3D BREP e Pset_TRSulQuantitativos
    let mut elementos_por_pavimento: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut ent_por_id_el: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for (el, q, malha) in dados_elementos.iter() {
        let Some(&(_, loc_storey)) = storey_por_nome.get(&q.pavimento) else {
            return Err(ErroBim::ParametroInvalido {
                mensagem: format!("pavimento não registrado: {}", q.pavimento),
            });
        };

        let mut vert_ids = Vec::with_capacity(malha.vertices.len());
        for &[vx, vy, vz] in &malha.vertices {
            let pid = step.emitir(&format!(
                "IFCCARTESIANPOINT(({},{},{}))",
                fmt_num(vx),
                fmt_num(vy),
                fmt_num(vz)
            ));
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
            let ploop = step.emitir(&format!("IFCPOLYLOOP((#{p0},#{p1},#{p2}))"));
            let bound = step.emitir(&format!("IFCFACEOUTERBOUND(#{ploop},.T.)"));
            let face = step.emitir(&format!("IFCFACE((#{bound}))"));
            face_ids.push(face);
        }

        let shell = step.emitir(&format!("IFCCLOSEDSHELL(({}))", juntar_refs(&face_ids)));
        let brep = step.emitir(&format!("IFCFACETEDBREP(#{shell})"));
        let shape_rep = step.emitir(&format!(
            "IFCSHAPEREPRESENTATION(#{ctx_3d},'Body','Brep',(#{brep}))"
        ));
        let prod_shape = step.emitir(&format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{shape_rep}))"));
        let loc_el = step.emitir(&format!("IFCLOCALPLACEMENT(#{loc_storey},#{eixo_mundo})"));

        let id_esc = escapar_step(el.id());
        let tipo_rotulo = escapar_step(q.tipo.rotulo());
        let guid_el = gerar_guid("elemento", &[nome, el.id()]);
        let nome_entidade = nome_entidade_ifc(el, versao);
        let sufixo_final = sufixo_ultimo_atributo(el, versao);
        let ent_id = step.emitir(&format!(
            "{nome_entidade}('{guid_el}',#{owner},'{id_esc}','{tipo_rotulo}','{tipo_rotulo}',#{loc_el},#{prod_shape},'{id_esc}'{sufixo_final})"
        ));

        // PropertySet Pset_TRSulQuantitativos
        let p_vol = step.emitir(&format!(
            "IFCPROPERTYSINGLEVALUE('VolumeConcreto_m3',$,IFCREAL({}),$)",
            fmt_num(q.volume_m3)
        ));
        let p_area = step.emitir(&format!(
            "IFCPROPERTYSINGLEVALUE('AreaForma_m2',$,IFCREAL({}),$)",
            fmt_num(q.area_forma_m2)
        ));
        let p_peso = step.emitir(&format!(
            "IFCPROPERTYSINGLEVALUE('PesoProprio_kN',$,IFCREAL({}),$)",
            fmt_num(q.peso_kn)
        ));
        let p_fck = step.emitir(&format!(
            "IFCPROPERTYSINGLEVALUE('Fck_MPa',$,IFCREAL({}),$)",
            fmt_num(el.material().fck_mpa)
        ));
        let guid_pset = gerar_guid("pset-quantitativos", &[nome, el.id()]);
        let pset = step.emitir(&format!(
            "IFCPROPERTYSET('{guid_pset}',#{owner},'Pset_TRSulQuantitativos',$,(#{p_vol},#{p_area},#{p_peso},#{p_fck}))"
        ));
        let guid_rel_prop = gerar_guid("relprop-quantitativos", &[nome, el.id()]);
        step.emitir(&format!(
            "IFCRELDEFINESBYPROPERTIES('{guid_rel_prop}',#{owner},$,$,(#{ent_id}),#{pset})"
        ));

        ent_por_id_el.insert(el.id().to_owned(), (ent_id, loc_el));
        elementos_por_pavimento
            .entry(q.pavimento.clone())
            .or_default()
            .push(ent_id);
    }

    // Armaduras (IFCREINFORCINGBAR + IFCRELAGGREGATES + Pset_TRSulArmadura)
    if !barras.is_empty()
        && let Some(primeiro_pav) = pavimentos.first()
        && let Some(&(_, loc_storey_padrao)) = storey_por_nome.get(primeiro_pav)
    {
        // Barras com hospedeiro: chave = id do elemento -> (entidade do hospedeiro, barras)
        let mut hospedeiros: BTreeMap<String, (usize, Vec<usize>)> = BTreeMap::new();
        // Contagem de barras com a mesma descrição, para GUID distinto e estável
        let mut ocorrencias: BTreeMap<(String, String, String, u32, String), usize> =
            BTreeMap::new();
        for barra in barras {
            barra.validar()?;
            let diam_m = barra.bitola_mm / 1000.0;
            let comp_m = barra.comprimento_cm / 100.0;
            let raio_m = diam_m / 2.0;
            let area_m2 = 0.25 * PI * diam_m * diam_m;

            let p_ini = step.emitir("IFCCARTESIANPOINT((0.,0.,0.))");
            let p_fim = step.emitir(&format!("IFCCARTESIANPOINT((0.,0.,{}))", fmt_num(comp_m)));
            let eixo_barra = step.emitir(&format!("IFCPOLYLINE((#{p_ini},#{p_fim}))"));
            let swept = step.emitir(&format!(
                "IFCSWEPTDISKSOLID(#{eixo_barra},{},$,0.,{})",
                fmt_num(raio_m),
                fmt_num(comp_m)
            ));
            let itens_barra = vec![swept; barra.quantidade as usize];
            let shape_rep_bar = step.emitir(&format!(
                "IFCSHAPEREPRESENTATION(#{ctx_3d},'Body','AdvancedSweptSolid',({}))",
                juntar_refs(&itens_barra)
            ));
            let prod_shape_bar = step.emitir(&format!(
                "IFCPRODUCTDEFINITIONSHAPE($,$,(#{shape_rep_bar}))"
            ));

            let id_ref = barra.id_elemento_bim.trim();
            let (host_ent, loc_host, taxa_host, chave_host) = if !id_ref.is_empty()
                && let Some(&(el_ent, el_loc)) = ent_por_id_el.get(id_ref)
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

            let bitola_s = fmt_num(barra.bitola_mm);
            let qtd_s = barra.quantidade.to_string();
            let comp_s = fmt_num(barra.comprimento_cm);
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

            let loc_bar = step.emitir(&format!("IFCLOCALPLACEMENT(#{loc_host},#{eixo_mundo})"));
            let guid_bar = gerar_guid("armadura", &chave_barra);
            let pos_esc = escapar_step(&barra.posicao);
            let aco_esc = escapar_step(barra.aco_tipo.as_str());
            let desc_esc = if let Some(esp) = barra.espacamento_cm {
                format!("Armadura {} c/{} cm", pos_esc, fmt_num(esp))
            } else {
                format!("Armadura {pos_esc}")
            };
            // CrossSectionArea é obrigatória no IFC2X3 e opcional (fica `$`) no IFC4
            let area_esc = match versao {
                VersaoIfc::Ifc2x3 => fmt_num(area_m2),
                VersaoIfc::Ifc4 => "$".to_owned(),
            };
            let bar_id = step.emitir(&format!(
                "IFCREINFORCINGBAR('{guid_bar}',#{owner},'{pos_esc}','{desc_esc}','{aco_esc}',#{loc_bar},#{prod_shape_bar},'{pos_esc}','{aco_esc}',{},{area_esc},{},.NOTDEFINED.,$)",
                fmt_num(diam_m),
                fmt_num(comp_m)
            ));

            let p_pos = step.emitir(&format!(
                "IFCPROPERTYSINGLEVALUE('Posicao',$,IFCLABEL('{pos_esc}'),$)"
            ));
            let p_qtd = step.emitir(&format!(
                "IFCPROPERTYSINGLEVALUE('Quantidade',$,IFCINTEGER({}),$)",
                barra.quantidade
            ));
            let p_peso = step.emitir(&format!(
                "IFCPROPERTYSINGLEVALUE('PesoTotal_kg',$,IFCREAL({}),$)",
                fmt_num(barra.peso_kg)
            ));
            let p_taxa = step.emitir(&format!(
                "IFCPROPERTYSINGLEVALUE('TaxaAco_kg_m3',$,IFCREAL({}),$)",
                fmt_num(taxa_host)
            ));
            let guid_pset_arm = gerar_guid("pset-armadura", &chave_barra);
            let pset_arm = step.emitir(&format!(
                "IFCPROPERTYSET('{guid_pset_arm}',#{owner},'Pset_TRSulArmadura',$,(#{p_pos},#{p_qtd},#{p_peso},#{p_taxa}))"
            ));
            let guid_rel_arm = gerar_guid("relprop-armadura", &chave_barra);
            step.emitir(&format!(
                "IFCRELDEFINESBYPROPERTIES('{guid_rel_arm}',#{owner},$,$,(#{bar_id}),#{pset_arm})"
            ));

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
                        elementos_por_pavimento
                            .entry(primeiro.clone())
                            .or_default()
                            .push(bar_id);
                    }
                }
            }
        }

        for (chave_host, (host_ent, bar_ids)) in hospedeiros {
            let guid_agg = gerar_guid("relagg-armadura", &[nome, chave_host.as_str()]);
            let refs_bars = juntar_refs(&bar_ids);
            step.emitir(&format!(
                "IFCRELAGGREGATES('{guid_agg}',#{owner},$,$,#{host_ent},({refs_bars}))"
            ));
        }
    }

    // Relação espacial de cada pavimento: elementos e barras sem hospedeiro
    for (pavimento, els) in elementos_por_pavimento {
        let Some(&(ifc_storey, _)) = storey_por_nome.get(&pavimento) else {
            return Err(ErroBim::ParametroInvalido {
                mensagem: format!("pavimento não registrado: {pavimento}"),
            });
        };
        let guid_cont = gerar_guid("contencao-pavimento", &[nome, pavimento.as_str()]);
        let refs_els = juntar_refs(&els);
        step.emitir(&format!(
            "IFCRELCONTAINEDINSPATIALSTRUCTURE('{guid_cont}',#{owner},$,$,({refs_els}),#{ifc_storey})"
        ));
    }

    let view = match versao {
        VersaoIfc::Ifc4 => "ViewDefinition [ReferenceView_V1.2]",
        VersaoIfc::Ifc2x3 => "ViewDefinition [CoordinationView_V2.0]",
    };
    let mut saida = String::with_capacity(step.linhas.len() + 512);
    let _ = writeln!(saida, "ISO-10303-21;");
    let _ = writeln!(saida, "HEADER;");
    let _ = writeln!(saida, "FILE_DESCRIPTION(('{view}'),'2;1');");
    let _ = writeln!(
        saida,
        "FILE_NAME('{nome_esc}.ifc','2026-12-10T00:00:00',('{autor_esc}'),('{org_esc}'),'TRSul Civil BIM','TRSul Civil','');"
    );
    let _ = writeln!(saida, "FILE_SCHEMA(('{}'));", versao.schema());
    let _ = writeln!(saida, "ENDSEC;");
    let _ = writeln!(saida, "DATA;");
    saida.push_str(&step.linhas);
    let _ = writeln!(saida, "ENDSEC;");
    let _ = writeln!(saida, "END-ISO-10303-21;");
    Ok(saida)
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
    }
}

/// Sufixo do último atributo de cada entidade, conforme o esquema:
/// IFC4 `IFCCIVILELEMENT` tem só 8 atributos; IFC4 demais têm `PredefinedType`;
/// IFC2X3 `IFCBUILDINGELEMENTPROXY` tem `CompositionType` (`$`); IFC2X3 laje e sapata têm
/// `PredefinedType`; IFC2X3 pilar, viga e muro não têm atributo final.
fn sufixo_ultimo_atributo(el: &ElementoBim, versao: VersaoIfc) -> &'static str {
    match (versao, el) {
        (VersaoIfc::Ifc4, ElementoBim::BueiroCelular { .. }) => "",
        (VersaoIfc::Ifc4, _) => ",.NOTDEFINED.",
        (VersaoIfc::Ifc2x3, ElementoBim::BueiroCelular { .. }) => ",$",
        (VersaoIfc::Ifc2x3, ElementoBim::LajeMacica { .. } | ElementoBim::SapataIsolada { .. }) => {
            ",.NOTDEFINED."
        }
        (VersaoIfc::Ifc2x3, _) => "",
    }
}

fn juntar_refs(ids: &[usize]) -> String {
    let mut s = String::new();
    for (idx, id) in ids.iter().enumerate() {
        if idx > 0 {
            s.push(',');
        }
        let _ = write!(s, "#{id}");
    }
    s
}

/// Número em formato STEP com 6 casas; só `-0.000000` vira `0.000000`.
fn fmt_num(v: f64) -> String {
    let texto = format!("{v:.6}");
    if texto == "-0.000000" {
        "0.000000".to_owned()
    } else {
        texto
    }
}

/// Escapa texto para STEP: `\` vira `\\`, `'` vira `''`, quebra de linha vira espaço, e caractere
/// fora do ASCII imprimível (32 a 126) vai para `\X2\HHHH\X0\` (ou `\X4\HHHHHHHH\X0\` fora do
/// plano básico). Caracteres não ASCII seguidos ficam no mesmo bloco `\X2\`.
fn escapar_step(texto: &str) -> String {
    let texto = texto.replace('\\', "\\\\");
    let texto = texto.replace('\'', "''");
    let mut saida = String::with_capacity(texto.len());
    let mut bloco_x2 = false;
    for ch in texto.chars() {
        let ch = if ch == '\n' || ch == '\r' { ' ' } else { ch };
        let cp = u32::from(ch);
        if (32..=126).contains(&cp) {
            if bloco_x2 {
                saida.push_str("\\X0\\");
                bloco_x2 = false;
            }
            saida.push(ch);
        } else if cp <= 0xFFFF {
            if !bloco_x2 {
                saida.push_str("\\X2\\");
                bloco_x2 = true;
            }
            let _ = write!(saida, "{cp:04X}");
        } else {
            if bloco_x2 {
                saida.push_str("\\X0\\");
                bloco_x2 = false;
            }
            let _ = write!(saida, "\\X4\\{cp:08X}\\X0\\");
        }
    }
    if bloco_x2 {
        saida.push_str("\\X0\\");
    }
    saida
}

/// Gera um `IfcGloballyUniqueId` determinístico de 22 caracteres no alfabeto base64 do IFC.
///
/// Depende só do escopo e das partes da chave (cada parte com seu tamanho), não da posição do
/// elemento na lista; por isso cada chamada passa o projeto e a identidade do objeto.
fn gerar_guid(escopo: &str, partes: &[&str]) -> String {
    const ALFABETO: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_$";
    let mut bytes: Vec<u8> = Vec::new();
    for parte in std::iter::once(escopo).chain(partes.iter().copied()) {
        bytes.extend_from_slice(&u64::try_from(parte.len()).unwrap_or(u64::MAX).to_le_bytes());
        bytes.extend_from_slice(parte.as_bytes());
    }
    let mut h1: u64 = 0xcbf2_9ce4_8422_2325;
    let mut h2: u64 = 0x8422_2325_cbf2_9ce4;
    for b in &bytes {
        h1 ^= u64::from(*b);
        h1 = h1.wrapping_mul(0x0100_0000_01b3);
        h2 = h2.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ u64::from(*b);
    }
    let combinado: u128 = (u128::from(h1) << 64) | u128::from(h2);
    let mut out = String::with_capacity(22);
    for i in 0..22 {
        let shift = (21 - i) * 6;
        let idx = ((combinado >> shift) & 0x3f) as usize;
        let ch = ALFABETO.get(idx).copied().unwrap_or(b'0') as char;
        out.push(ch);
    }
    out
}

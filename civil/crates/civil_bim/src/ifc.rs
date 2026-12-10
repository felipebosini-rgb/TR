//! Exportador IFC4 e IFC2X3 em `std` puro (STEP Physical File `ISO-10303-21`).

use std::collections::{BTreeMap, BTreeSet};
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

    let guid_proj = gerar_guid("project", &projeto.nome);
    let ifc_project = step.emitir(&format!(
        "IFCPROJECT('{guid_proj}',#{owner},'{nome_esc}',$,$,$,$,(#{ctx_3d}),#{unidades})"
    ));

    let guid_site = gerar_guid("site", &projeto.nome);
    let ifc_site = step.emitir(&format!(
        "IFCSITE('{guid_site}',#{owner},'Terreno',$,$,#{loc_mundo},$,$,.ELEMENT.,$,$,$,$,$)"
    ));
    let guid_rel_site = gerar_guid("rel-site", &projeto.nome);
    step.emitir(&format!(
        "IFCRELAGGREGATES('{guid_rel_site}',#{owner},$,$,#{ifc_project},(#{ifc_site}))"
    ));

    let loc_building = step.emitir(&format!("IFCLOCALPLACEMENT(#{loc_mundo},#{eixo_mundo})"));
    let guid_bldg = gerar_guid("building", &projeto.nome);
    let ifc_building = step.emitir(&format!(
        "IFCBUILDING('{guid_bldg}',#{owner},'{nome_esc}',$,$,#{loc_building},$,$,.ELEMENT.,$,$,$)"
    ));
    let guid_rel_bldg = gerar_guid("rel-building", &projeto.nome);
    step.emitir(&format!(
        "IFCRELAGGREGATES('{guid_rel_bldg}',#{owner},$,$,#{ifc_site},(#{ifc_building}))"
    ));

    // Pavimentos
    let mut storey_por_nome: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut storey_ids: Vec<usize> = Vec::with_capacity(pavimentos.len());
    for pav in &pavimentos {
        let pav_esc = escapar_step(pav);
        let loc_storey = step.emitir(&format!("IFCLOCALPLACEMENT(#{loc_building},#{eixo_mundo})"));
        let guid_storey = gerar_guid("storey", pav);
        let ifc_storey = step.emitir(&format!(
            "IFCBUILDINGSTOREY('{guid_storey}',#{owner},'{pav_esc}',$,$,#{loc_storey},$,$,.ELEMENT.,0.)"
        ));
        storey_por_nome.insert(pav.clone(), (ifc_storey, loc_storey));
        storey_ids.push(ifc_storey);
    }
    let refs_storeys = juntar_refs(&storey_ids);
    let guid_rel_storeys = gerar_guid("rel-storeys", &projeto.nome);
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
    let mut elementos_por_storey: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    let mut ent_por_id_el: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for (idx, (el, q, malha)) in dados_elementos.iter().enumerate() {
        let Some(&(ifc_storey, loc_storey)) = storey_por_nome.get(&q.pavimento) else {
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
        let guid_el = gerar_guid(&format!("el-{idx}"), el.id());
        let nome_entidade = nome_entidade_ifc(el, versao);
        let sufixo_predefined = if tem_predefined_type(el, versao) {
            ",.NOTDEFINED."
        } else {
            ""
        };
        let ent_id = step.emitir(&format!(
            "{nome_entidade}('{guid_el}',#{owner},'{id_esc}','{tipo_rotulo}','{tipo_rotulo}',#{loc_el},#{prod_shape},'{id_esc}'{sufixo_predefined})"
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
        let guid_pset = gerar_guid(&format!("pset-{idx}"), el.id());
        let pset = step.emitir(&format!(
            "IFCPROPERTYSET('{guid_pset}',#{owner},'Pset_TRSulQuantitativos',$,(#{p_vol},#{p_area},#{p_peso},#{p_fck}))"
        ));
        let guid_rel_prop = gerar_guid(&format!("relprop-{idx}"), el.id());
        step.emitir(&format!(
            "IFCRELDEFINESBYPROPERTIES('{guid_rel_prop}',#{owner},$,$,(#{ent_id}),#{pset})"
        ));

        ent_por_id_el.insert(el.id().to_owned(), (ent_id, loc_el));
        elementos_por_storey
            .entry(ifc_storey)
            .or_default()
            .push(ent_id);
    }

    for (ifc_storey, els) in elementos_por_storey {
        let guid_cont = gerar_guid(&format!("relcont-{ifc_storey}"), &projeto.nome);
        let refs_els = juntar_refs(&els);
        step.emitir(&format!(
            "IFCRELCONTAINEDINSPATIALSTRUCTURE('{guid_cont}',#{owner},$,$,({refs_els}),#{ifc_storey})"
        ));
    }

    // Armaduras (IFCREINFORCINGBAR + IFCRELAGGREGATES + Pset_TRSulArmadura)
    if !barras.is_empty()
        && let Some(primeiro_pav) = pavimentos.first()
        && let Some(&(storey_padrao, loc_storey_padrao)) = storey_por_nome.get(primeiro_pav)
    {
        let mut barras_por_host: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (idx, barra) in barras.iter().enumerate() {
            barra.validar()?;
            let diam_m = barra.bitola_mm / 1000.0;
            let comp_m = barra.comprimento_cm / 100.0;
            let raio_m = diam_m / 2.0;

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
                "IFCSHAPEREPRESENTATION(#{ctx_3d},'Body','SweptSolid',({}))",
                juntar_refs(&itens_barra)
            ));
            let prod_shape_bar = step.emitir(&format!(
                "IFCPRODUCTDEFINITIONSHAPE($,$,(#{shape_rep_bar}))"
            ));

            let id_ref = barra.id_elemento_bim.trim();
            let (host_id, loc_host, taxa_host) = if !id_ref.is_empty()
                && let Some(&(el_ent, el_loc)) = ent_por_id_el.get(id_ref)
            {
                let taxa = taxa_por_id
                    .get(id_ref)
                    .copied()
                    .unwrap_or(resumo_arm.taxa_media_kg_m3);
                (el_ent, el_loc, taxa)
            } else {
                (
                    storey_padrao,
                    loc_storey_padrao,
                    resumo_arm.taxa_media_kg_m3,
                )
            };

            let loc_bar = step.emitir(&format!("IFCLOCALPLACEMENT(#{loc_host},#{eixo_mundo})"));
            let guid_bar = gerar_guid(&format!("rebar-{idx}"), &barra.posicao);
            let pos_esc = escapar_step(&barra.posicao);
            let aco_esc = escapar_step(barra.aco_tipo.as_str());
            let desc_esc = if let Some(esp) = barra.espacamento_cm {
                format!("Armadura {} c/{} cm", pos_esc, fmt_num(esp))
            } else {
                format!("Armadura {pos_esc}")
            };
            let bar_id = step.emitir(&format!(
                "IFCREINFORCINGBAR('{guid_bar}',#{owner},'{pos_esc}','{desc_esc}','{aco_esc}',#{loc_bar},#{prod_shape_bar},'{pos_esc}','{aco_esc}',{},$,{},.NOTDEFINED.,$)",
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
            let guid_pset_arm = gerar_guid(&format!("pset-arm-{idx}"), &barra.posicao);
            let pset_arm = step.emitir(&format!(
                "IFCPROPERTYSET('{guid_pset_arm}',#{owner},'Pset_TRSulArmadura',$,(#{p_pos},#{p_qtd},#{p_peso},#{p_taxa}))"
            ));
            let guid_rel_arm = gerar_guid(&format!("relprop-arm-{idx}"), &barra.posicao);
            step.emitir(&format!(
                "IFCRELDEFINESBYPROPERTIES('{guid_rel_arm}',#{owner},$,$,(#{bar_id}),#{pset_arm})"
            ));

            barras_por_host.entry(host_id).or_default().push(bar_id);
        }

        for (host_id, bar_ids) in barras_por_host {
            let guid_agg = gerar_guid(&format!("relagg-arm-{host_id}"), &projeto.nome);
            let refs_bars = juntar_refs(&bar_ids);
            step.emitir(&format!(
                "IFCRELAGGREGATES('{guid_agg}',#{owner},$,$,#{host_id},({refs_bars}))"
            ));
        }
    }

    let mut saida = String::with_capacity(step.linhas.len() + 512);
    let _ = writeln!(saida, "ISO-10303-21;");
    let _ = writeln!(saida, "HEADER;");
    let _ = writeln!(
        saida,
        "FILE_DESCRIPTION(('ViewDefinition [CoordinationView]'),'2;1');"
    );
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

fn tem_predefined_type(el: &ElementoBim, versao: VersaoIfc) -> bool {
    match versao {
        VersaoIfc::Ifc4 => true,
        VersaoIfc::Ifc2x3 => matches!(
            el,
            ElementoBim::LajeMacica { .. }
                | ElementoBim::SapataIsolada { .. }
                | ElementoBim::BueiroCelular { .. }
        ),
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

fn fmt_num(v: f64) -> String {
    let limpo = if v.abs() < civil_base::tol::ANGULO {
        0.0
    } else {
        v
    };
    format!("{limpo:.6}")
}

fn escapar_step(texto: &str) -> String {
    texto.replace('\'', "''").replace(['\n', '\r'], " ")
}

/// Gera um `IfcGloballyUniqueId` determinístico de 22 caracteres no alfabeto base64 do IFC.
fn gerar_guid(escopo: &str, chave: &str) -> String {
    const ALFABETO: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_$";
    let mut h1: u64 = 0xcbf2_9ce4_8422_2325;
    let mut h2: u64 = 0x8422_2325_cbf2_9ce4;
    for b in escopo.as_bytes().iter().chain(b":").chain(chave.as_bytes()) {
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

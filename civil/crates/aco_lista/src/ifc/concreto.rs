//! Leitor do concreto do IFC (Parte C1b): peças de concreto com sólidos e aberturas, em metros.
//!
//! Espelha, função por função, o protótipo do diretor (`armadura-corte/concreto/prototipo/concreto_ifc.py`,
//! fora do repositório), que usa o IfcOpenShell só para ler o STEP. Aqui a geometria é feita por este
//! arquivo, como nas barras. O que não se lê vira aviso (por peça, por abertura ou, para unidade e
//! georreferência, um único «concreto não lido»), nunca pânico.
//!
//! Reusa do `ifc.rs`, sem mudar nada dele: o analisador STEP, as contas de eixo, a unidade e a
//! georreferência. Lê os itens `IFCEXTRUDEDAREASOLID`, `IFCFACETEDBREP` e `IFCMAPPEDITEM`, e os perfis
//! retângulo, polilinha fechada (com vazios) e círculo de 64 lados. Não lê curvas que não sejam
//! polilinha no perfil, booleanas, superfícies nem meio-espaço. Não filtra por material.
//!
//! O texto dos avisos e a ordem deles seguem o protótipo; ver a seção «Leitor do concreto do IFC» de
//! `docs/aco_lista.md`.

use std::collections::{BTreeMap, HashMap};
use std::f64::consts::TAU;

use civil_base::tol;

use super::{
    Afim, Entidades, V3, Valor, direcao_ifc, direcao_opcional, eixo3d, entidade, fatores_unidade,
    georreferencia, lista_de, num_de, parse_entidade_step, parse_ref, placement_mundo, ponto_ifc,
    ref_de, split_args,
};
use crate::ErroLista;
use crate::concreto::{FaceConcreto, Laco, PecaConcreto, SolidoConcreto};

/// Tipos de produto lidos como peça (B2), em caixa alta como no arquivo STEP. Os 11 últimos vieram
/// da revisão do Opus (I2): são os `…STANDARDCASE` e `…ELEMENTEDCASE` do IFC4, e os tipos de
/// elemento de construção, de parte de elemento e de fundação do IFC4X3. `IFCBUILDINGELEMENTPART`
/// existe desde o IFC2X3, não só no IFC4X3.
const TIPOS: [&str; 26] = [
    "IFCWALL",
    "IFCWALLSTANDARDCASE",
    "IFCCOLUMN",
    "IFCBEAM",
    "IFCSLAB",
    "IFCFOOTING",
    "IFCPILE",
    "IFCSTAIR",
    "IFCSTAIRFLIGHT",
    "IFCRAMP",
    "IFCRAMPFLIGHT",
    "IFCROOF",
    "IFCPLATE",
    "IFCMEMBER",
    "IFCBUILDINGELEMENTPROXY",
    "IFCBEAMSTANDARDCASE",
    "IFCCOLUMNSTANDARDCASE",
    "IFCMEMBERSTANDARDCASE",
    "IFCPLATESTANDARDCASE",
    "IFCSLABSTANDARDCASE",
    "IFCSLABELEMENTEDCASE",
    "IFCWALLELEMENTEDCASE",
    "IFCBUILDINGELEMENTPART",
    "IFCBUILTELEMENT",
    "IFCCAISSONFOUNDATION",
    "IFCDEEPFOUNDATION",
];

/// Lados do polígono que aproxima um círculo de perfil (B5).
const LADOS_CIRCULO: usize = 64;
/// Níveis de item mapeado dentro de item mapeado (o de topo conta): acima disso, não lido.
const NIVEIS_MAPEADOS: usize = 8;

/// Motivo de uma peça, abertura ou item que não se lê: nome do tipo STEP ou frase curta.
type Motivo = String;
type Resultado<T> = Result<T, Motivo>;
/// Face em construção: laços de vértices no sistema do IFC (unidades do arquivo, mundo).
type FaceV3 = Vec<Vec<V3>>;
/// Sólido em construção: faces.
type SolidoV3 = Vec<FaceV3>;

const ENTIDADE_ILEGIVEL: &str = "entidade ilegível";
const COLOCACAO_ILEGIVEL: &str = "colocação ilegível";
const COORDENADA_NAO_FINITA: &str = "coordenada não finita";

/// Leitura do concreto de um IFC: peças na ordem do id STEP e avisos do que não se leu.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LeituraConcreto {
    /// Peças lidas, em ordem crescente de id STEP. Peça sem sólido não entra.
    pub pecas: Vec<PecaConcreto>,
    /// Avisos, na ordem das peças: `#id TIPO: geometria não lida (motivo)` e
    /// `#id TIPO: abertura #id não lida (motivo)`. Com unidade ou georreferência não suportadas, um
    /// único `concreto não lido: <motivo>`, sem peças.
    pub avisos: Vec<String>,
}

/// Lê as peças de concreto de um IFC (STEP), em metros, no mundo (com a georreferência, se houver).
///
/// Erro só para arquivo sem entidades. Se a unidade ou a georreferência não se lê, devolve `Ok` sem
/// peças e com um aviso. O resto vira aviso por peça ou abertura; nada entra em pânico.
pub fn ler_ifc_concreto(conteudo: &str) -> Result<LeituraConcreto, ErroLista> {
    let ents = ler_entidades(conteudo);
    if ents.is_empty() {
        return Err(ErroLista::IfcSemEntidades);
    }
    let fc = match fatores_unidade(&ents) {
        Ok((_, fc)) => fc,
        Err(motivo) => return Ok(sem_leitura(motivo.to_owned())),
    };
    let geo = match georreferencia(&ents, fc) {
        Ok(geo) => geo,
        Err(motivo) => return Ok(sem_leitura(motivo.to_owned())),
    };
    let conv = Conversao { fc, geo };
    let aberturas = aberturas_por_peca(&ents);
    let mut leitura = LeituraConcreto::default();
    for id in ids_de_pecas(&ents) {
        let Some((tipo, args)) = ents.get(&id) else {
            continue;
        };
        let a = split_args(args);
        match a.get(6).map(|s| s.trim()) {
            None | Some("$") => continue,
            Some(_) => {}
        }
        let rotulo = format!("#{id} {tipo}");
        let sol = match corpo(&ents, id, conv) {
            Ok(sol) => sol,
            Err(motivo) => {
                leitura
                    .avisos
                    .push(format!("{rotulo}: geometria não lida ({motivo})"));
                continue;
            }
        };
        let mut ab: Vec<SolidoConcreto> = Vec::new();
        for oid in aberturas.get(&id).into_iter().flatten() {
            match corpo(&ents, *oid, conv) {
                Ok(s) => ab.extend(s),
                Err(motivo) => leitura
                    .avisos
                    .push(format!("{rotulo}: abertura #{oid} não lida ({motivo})")),
            }
        }
        if !sol.is_empty() {
            leitura.pecas.push(PecaConcreto {
                id: format!("#{id}"),
                tipo: tipo.clone(),
                nome: nome_cru(a.get(2)),
                solidos: sol,
                aberturas: ab,
            });
        }
    }
    Ok(leitura)
}

/// Leitura sem peças, com o motivo da unidade ou da georreferência (B1).
fn sem_leitura(motivo: Motivo) -> LeituraConcreto {
    LeituraConcreto {
        pecas: Vec::new(),
        avisos: vec![format!("concreto não lido: {motivo}")],
    }
}

/// Mesmo laço de entidades de `ifc.rs::ler_ifc_armaduras` (linhas 251 a 270), copiado.
fn ler_entidades(conteudo: &str) -> Entidades {
    let mut entities: Entidades = HashMap::new();
    let mut buf = String::new();
    for line in conteudo.lines() {
        let s = line.trim();
        if s.is_empty()
            || s.starts_with("/*")
            || s.starts_with("ISO")
            || matches!(s, "HEADER;" | "ENDSEC;" | "DATA;")
        {
            continue;
        }
        buf.push_str(s);
        if buf.ends_with(';') {
            if let Some((id, tipo, args)) = parse_entidade_step(&buf) {
                entities.insert(id, (tipo, args));
            }
            buf.clear();
        }
    }
    entities
}

/// Conversão de um ponto do IFC a metros no mundo: escala de comprimento e, se houver, a
/// georreferência (a mesma ordem das barras: `mundo.aplica(p).esc(fc)` e depois o mapa).
#[derive(Debug, Clone, Copy)]
struct Conversao {
    fc: f64,
    geo: Option<Afim>,
}

impl Conversao {
    fn metros(self, p: V3) -> V3 {
        let escalado = p.esc(self.fc);
        match self.geo {
            Some(g) => g.aplica(escalado),
            None => escalado,
        }
    }
}

/// Ids das entidades de tipo de peça, em ordem crescente (B2).
fn ids_de_pecas(ents: &Entidades) -> Vec<u64> {
    let mut ids: Vec<u64> = ents
        .iter()
        .filter(|(_, (tipo, _))| TIPOS.contains(&tipo.as_str()))
        .map(|(id, _)| *id)
        .collect();
    ids.sort_unstable();
    ids
}

/// Aberturas de cada peça (B6): `IFCRELVOIDSELEMENT`, arg 4 = peça, arg 5 = abertura. Ids em ordem.
fn aberturas_por_peca(ents: &Entidades) -> BTreeMap<u64, Vec<u64>> {
    let mut mapa: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    for (tipo, args) in ents.values() {
        if tipo.as_str() != "IFCRELVOIDSELEMENT" {
            continue;
        }
        let a = split_args(args);
        let peca = a.get(4).and_then(|s| parse_ref(s));
        let abertura = a.get(5).and_then(|s| parse_ref(s));
        if let (Some(peca), Some(abertura)) = (peca, abertura) {
            mapa.entry(peca).or_default().push(abertura);
        }
    }
    herdar_do_pai(ents, &mut mapa);
    for ids in mapa.values_mut() {
        ids.sort_unstable();
        ids.dedup();
    }
    mapa
}

/// A abertura do elemento decomposto vale para as partes (`IFCRELAGGREGATES`, arg 4 = todo, arg 5 =
/// partes): parede em camadas com a janela ligada à parede. Sobe por todos os níveis, como o
/// IfcOpenShell; decomposição em ciclo para no primeiro id repetido.
fn herdar_do_pai(ents: &Entidades, mapa: &mut BTreeMap<u64, Vec<u64>>) {
    let mut pai: BTreeMap<u64, u64> = BTreeMap::new();
    // Em ordem de id, porque o `HashMap` muda de ordem a cada leitura: a parte repetida em duas
    // relações (fora da norma) fica sempre com a de maior id.
    let mut rels: Vec<u64> = ents
        .iter()
        .filter(|(_, (tipo, _))| tipo.as_str() == "IFCRELAGGREGATES")
        .map(|(id, _)| *id)
        .collect();
    rels.sort_unstable();
    for id in rels {
        let Some((_, p)) = entidade(ents, id) else {
            continue;
        };
        if let (Some(todo), Some(partes)) = (ref_de(p.get(4)), lista_de(p.get(5))) {
            pai.extend(partes.iter().filter_map(|v| Some((ref_de(Some(v))?, todo))));
        }
    }
    let proprias = mapa.clone();
    for parte in pai.keys() {
        let mut vistos = vec![*parte];
        let mut atual = *parte;
        while let Some(acima) = pai.get(&atual).filter(|a| !vistos.contains(a)) {
            if let Some(ids) = proprias.get(acima) {
                mapa.entry(*parte).or_default().extend(ids);
            }
            vistos.push(*acima);
            atual = *acima;
        }
    }
}

/// Nome sem as aspas, texto STEP cru; `$` ou ausente vira vazio (B2).
fn nome_cru(raw: Option<&&str>) -> String {
    let t = raw.map_or("$", |s| s.trim());
    if t == "$" {
        return String::new();
    }
    t.strip_prefix('\'')
        .and_then(|r| r.strip_suffix('\''))
        .unwrap_or(t)
        .to_owned()
}

/// Corpo de um produto (B3): sólidos da representação `Body`, já em metros. Sem representação (`$`),
/// não há sólidos e não há erro.
fn corpo(ents: &Entidades, id: u64, conv: Conversao) -> Resultado<Vec<SolidoConcreto>> {
    let (_, p) = entidade(ents, id).ok_or(ENTIDADE_ILEGIVEL)?;
    let rep_id = match p.get(6) {
        None | Some(Valor::Nulo) => return Ok(Vec::new()),
        Some(v) => ref_de(Some(v)).ok_or(ENTIDADE_ILEGIVEL)?,
    };
    let mundo = placement_mundo(ents, ref_de(p.get(5)).ok_or(COLOCACAO_ILEGIVEL)?)?;
    let (tipo_def, def) = entidade(ents, rep_id).ok_or(ENTIDADE_ILEGIVEL)?;
    if tipo_def != "IFCPRODUCTDEFINITIONSHAPE" {
        return Err(ENTIDADE_ILEGIVEL.to_owned());
    }
    let mut solidos: Vec<SolidoV3> = Vec::new();
    for r in lista_de(def.get(2)).ok_or(ENTIDADE_ILEGIVEL)? {
        let rid = ref_de(Some(r)).ok_or(ENTIDADE_ILEGIVEL)?;
        let (_, args_rep) = ents.get(&rid).ok_or(ENTIDADE_ILEGIVEL)?;
        if split_args(args_rep).get(1).map(|s| s.trim()) != Some("'Body'") {
            continue;
        }
        let (tipo_rep, rep) = entidade(ents, rid).ok_or(ENTIDADE_ILEGIVEL)?;
        if tipo_rep != "IFCSHAPEREPRESENTATION" {
            return Err(ENTIDADE_ILEGIVEL.to_owned());
        }
        for item in lista_de(rep.get(3)).ok_or(ENTIDADE_ILEGIVEL)? {
            let iid = ref_de(Some(item)).ok_or(ENTIDADE_ILEGIVEL)?;
            solidos.extend(solidos_do_item(ents, iid, mundo, 0)?);
        }
    }
    let mut saida: Vec<SolidoConcreto> = Vec::with_capacity(solidos.len());
    for solido in solidos {
        saida.push(fechar(solido, conv)?);
    }
    Ok(saida)
}

/// Sólidos de um item (B4). `m` é a transformação acumulada; `nivel` conta os mapeados em volta.
fn solidos_do_item(ents: &Entidades, item: u64, m: Afim, nivel: usize) -> Resultado<Vec<SolidoV3>> {
    let (tipo, p) = entidade(ents, item).ok_or(ENTIDADE_ILEGIVEL)?;
    match tipo {
        "IFCEXTRUDEDAREASOLID" => Ok(vec![extrusao(ents, &p, m)?]),
        "IFCFACETEDBREP" => Ok(vec![brep(ents, &p, m)?]),
        "IFCMAPPEDITEM" => mapeado(ents, &p, m, nivel),
        outro => Err(outro.to_owned()),
    }
}

/// `IFCEXTRUDEDAREASOLID(SweptArea, Position, ExtrudedDirection, Depth)`: base = perfil em z = 0 no
/// sistema de `T = M ∘ Position`; topo = base + `d`, com `d` = direção normalizada × Depth no sistema
/// de `T`. Faces: base, topo, e uma por aresta de cada laço (B4).
fn extrusao(ents: &Entidades, p: &[Valor], m: Afim) -> Resultado<SolidoV3> {
    let t = m.compor(eixo_opcional(ents, p.get(1))?);
    let direcao =
        direcao_ifc(ents, ref_de(p.get(2)).ok_or(ENTIDADE_ILEGIVEL)?).ok_or(ENTIDADE_ILEGIVEL)?;
    let profundidade = num_de(p.get(3)).ok_or(ENTIDADE_ILEGIVEL)?;
    let d = direcao.unitario()?.esc(profundidade);
    let base = lacos_perfil(ents, ref_de(p.first()).ok_or(ENTIDADE_ILEGIVEL)?)?;
    let mut faces: SolidoV3 = Vec::new();
    let mut face_base: FaceV3 = Vec::with_capacity(base.len());
    let mut face_topo: FaceV3 = Vec::with_capacity(base.len());
    for laco in &base {
        face_base.push(laco.iter().map(|b| t.aplica(*b)).collect());
        face_topo.push(laco.iter().map(|b| t.aplica(b.mais(d))).collect());
    }
    faces.push(face_base);
    faces.push(face_topo);
    for laco in &base {
        for (b0, b1) in laco.iter().zip(laco.iter().cycle().skip(1)) {
            let quad = vec![
                t.aplica(*b0),
                t.aplica(*b1),
                t.aplica(b1.mais(d)),
                t.aplica(b0.mais(d)),
            ];
            faces.push(vec![quad]);
        }
    }
    Ok(faces)
}

/// `IFCFACETEDBREP(Outer)` → `IFCCLOSEDSHELL` → `IFCFACE` → `IFCFACEOUTERBOUND`/`IFCFACEBOUND` →
/// `IFCPOLYLOOP` (B4). Laços da face: primeiro os de fora, depois os de dentro, cada grupo na ordem do
/// arquivo. Pontos levados por `m`.
fn brep(ents: &Entidades, p: &[Valor], m: Afim) -> Resultado<SolidoV3> {
    let casca = ref_de(p.first()).ok_or(ENTIDADE_ILEGIVEL)?;
    let (tipo_casca, casca_p) = entidade(ents, casca).ok_or(ENTIDADE_ILEGIVEL)?;
    if tipo_casca != "IFCCLOSEDSHELL" {
        return Err(tipo_casca.to_owned());
    }
    let mut faces: SolidoV3 = Vec::new();
    for f in lista_de(casca_p.first()).ok_or(ENTIDADE_ILEGIVEL)? {
        let fid = ref_de(Some(f)).ok_or(ENTIDADE_ILEGIVEL)?;
        let (tipo_face, face_p) = entidade(ents, fid).ok_or(ENTIDADE_ILEGIVEL)?;
        if tipo_face != "IFCFACE" {
            return Err(tipo_face.to_owned());
        }
        let mut de_fora: FaceV3 = Vec::new();
        let mut de_dentro: FaceV3 = Vec::new();
        for b in lista_de(face_p.first()).ok_or(ENTIDADE_ILEGIVEL)? {
            let bid = ref_de(Some(b)).ok_or(ENTIDADE_ILEGIVEL)?;
            let (tipo_limite, limite_p) = entidade(ents, bid).ok_or(ENTIDADE_ILEGIVEL)?;
            let lid = ref_de(limite_p.first()).ok_or(ENTIDADE_ILEGIVEL)?;
            let laco = laco_do_limite(ents, lid, m)?;
            match tipo_limite {
                "IFCFACEOUTERBOUND" => de_fora.push(laco),
                "IFCFACEBOUND" => de_dentro.push(laco),
                outro => return Err(outro.to_owned()),
            }
        }
        de_fora.extend(de_dentro);
        faces.push(de_fora);
    }
    Ok(faces)
}

/// Laço de um `IFCPOLYLOOP`, levado por `m`.
fn laco_do_limite(ents: &Entidades, id: u64, m: Afim) -> Resultado<Vec<V3>> {
    let (tipo, p) = entidade(ents, id).ok_or(ENTIDADE_ILEGIVEL)?;
    if tipo != "IFCPOLYLOOP" {
        return Err(tipo.to_owned());
    }
    let pontos = pontos_da_lista(ents, lista_de(p.first()).ok_or(ENTIDADE_ILEGIVEL)?)?;
    Ok(pontos.into_iter().map(|q| m.aplica(q)).collect())
}

/// `IFCMAPPEDITEM(MappingSource, MappingTarget)` (B4): `T = M ∘ operador ∘ eixo3d(MappingOrigin)`;
/// todos os itens da representação mapeada, de qualquer identificador, com `T`.
fn mapeado(ents: &Entidades, p: &[Valor], m: Afim, nivel: usize) -> Resultado<Vec<SolidoV3>> {
    if nivel >= NIVEIS_MAPEADOS {
        return Err("item mapeado em ciclo ou fundo demais".to_owned());
    }
    let fonte = ref_de(p.first()).ok_or(ENTIDADE_ILEGIVEL)?;
    let (tipo_fonte, fonte_p) = entidade(ents, fonte).ok_or(ENTIDADE_ILEGIVEL)?;
    if tipo_fonte != "IFCREPRESENTATIONMAP" {
        return Err(tipo_fonte.to_owned());
    }
    let origem = eixo3d(ents, ref_de(fonte_p.first()).ok_or(ENTIDADE_ILEGIVEL)?)?;
    let rep = ref_de(fonte_p.get(1)).ok_or(ENTIDADE_ILEGIVEL)?;
    let (tipo_rep, rep_p) = entidade(ents, rep).ok_or(ENTIDADE_ILEGIVEL)?;
    if tipo_rep != "IFCSHAPEREPRESENTATION" {
        return Err(tipo_rep.to_owned());
    }
    let alvo = operador(ents, ref_de(p.get(1)).ok_or(ENTIDADE_ILEGIVEL)?)?;
    let t = m.compor(alvo).compor(origem);
    let mut saida: Vec<SolidoV3> = Vec::new();
    for item in lista_de(rep_p.get(3)).ok_or(ENTIDADE_ILEGIVEL)? {
        let iid = ref_de(Some(item)).ok_or(ENTIDADE_ILEGIVEL)?;
        saida.extend(solidos_do_item(ents, iid, t, nivel + 1)?);
    }
    Ok(saida)
}

/// `IFCCARTESIANTRANSFORMATIONOPERATOR3D(Axis1, Axis2, LocalOrigin, Scale, Axis3)` (B4), pela função
/// `IfcBaseAxis` da norma: `Z` = Axis3 normalizado (padrão `(0,0,1)`); `X` = Axis1 (padrão `(1,0,0)`)
/// sem a componente em `Z`, normalizado; `Y = ±(Z × X)`, do lado de Axis2 (padrão `(0,1,0)`); escala
/// `s` (padrão 1) multiplica `X`, `Y` e `Z`; origem = LocalOrigin. Outro tipo de operador: não lido.
fn operador(ents: &Entidades, id: u64) -> Resultado<Afim> {
    let (tipo, p) = entidade(ents, id).ok_or(ENTIDADE_ILEGIVEL)?;
    if tipo != "IFCCARTESIANTRANSFORMATIONOPERATOR3D" {
        return Err(tipo.to_owned());
    }
    let origem =
        ponto_ifc(ents, ref_de(p.get(2)).ok_or(ENTIDADE_ILEGIVEL)?).ok_or(ENTIDADE_ILEGIVEL)?;
    // Regra `IfcBaseAxis` da norma: Z manda; X = Axis1 sem a componente em Z; Y = ±(Z × X), com o
    // sinal de Axis2. Axis2 ausente vale (0,1,0), e não «Z × X».
    let z = direcao_opcional(ents, p.get(4), vetor(0.0, 0.0, 1.0))?.unitario()?;
    let em_x = z.vetorial(vetor(1.0, 0.0, 0.0)).comprimento() <= tol::ANGULO;
    let padrao_x = if em_x {
        vetor(0.0, 1.0, 0.0)
    } else {
        vetor(1.0, 0.0, 0.0)
    };
    let x0 = direcao_opcional(ents, p.first(), padrao_x)?;
    let x = x0.menos(z.esc(x0.produto(z))).unitario()?;
    let y0 = z.vetorial(x);
    let eixo2 = direcao_opcional(ents, p.get(1), vetor(0.0, 1.0, 0.0))?;
    // Empate (Axis2 perpendicular a Y0): fica «Z × X». Vale no empate exato. Com ruído menor que
    // `tol::ANGULO`, o TRSul trata como giro (não espelha); o IfcOpenShell pode espelhar.
    let y = if eixo2.produto(y0) < -tol::ANGULO {
        y0.esc(-1.0)
    } else {
        y0
    };
    let s = match p.get(3) {
        None | Some(Valor::Nulo) => 1.0,
        Some(Valor::Num(n)) => *n,
        Some(_) => return Err(ENTIDADE_ILEGIVEL.to_owned()),
    };
    Ok(Afim {
        x: x.esc(s),
        y: y.esc(s),
        z: z.esc(s),
        o: origem,
    })
}

/// Transformação opcional (`$` = identidade) de uma posição 3D.
fn eixo_opcional(ents: &Entidades, v: Option<&Valor>) -> Resultado<Afim> {
    match v {
        None | Some(Valor::Nulo) => Ok(Afim::identidade()),
        Some(Valor::Ref(id)) => Ok(eixo3d(ents, *id)?),
        Some(_) => Err(ENTIDADE_ILEGIVEL.to_owned()),
    }
}

/// Transformação opcional (`$` = identidade) de uma posição 2D, no plano z = 0.
fn eixo2d_opcional(ents: &Entidades, v: Option<&Valor>) -> Resultado<Afim> {
    match v {
        None | Some(Valor::Nulo) => Ok(Afim::identidade()),
        Some(Valor::Ref(id)) => {
            let (tipo, p) = entidade(ents, *id).ok_or(ENTIDADE_ILEGIVEL)?;
            if tipo != "IFCAXIS2PLACEMENT2D" {
                return Err(tipo.to_owned());
            }
            let origem = ponto_ifc(ents, ref_de(p.first()).ok_or(ENTIDADE_ILEGIVEL)?)
                .ok_or(ENTIDADE_ILEGIVEL)?;
            let x = direcao_opcional(ents, p.get(1), vetor(1.0, 0.0, 0.0))?.unitario()?;
            Ok(Afim {
                x,
                y: vetor(-x.y, x.x, 0.0),
                z: vetor(0.0, 0.0, 1.0),
                o: origem,
            })
        }
        Some(_) => Err(ENTIDADE_ILEGIVEL.to_owned()),
    }
}

/// Laços 2D do perfil (B5), em z = 0 no sistema do perfil, já levados pela sua posição. O 1º é o de
/// fora; os outros são vazios.
fn lacos_perfil(ents: &Entidades, id: u64) -> Resultado<Vec<Vec<V3>>> {
    let (tipo, p) = entidade(ents, id).ok_or(ENTIDADE_ILEGIVEL)?;
    match tipo {
        "IFCRECTANGLEPROFILEDEF" => {
            let pos = eixo2d_opcional(ents, p.get(2))?;
            let a = num_de(p.get(3)).ok_or(ENTIDADE_ILEGIVEL)? / 2.0;
            let b = num_de(p.get(4)).ok_or(ENTIDADE_ILEGIVEL)? / 2.0;
            let cantos = [(-a, -b), (a, -b), (a, b), (-a, b)];
            let laco: Vec<V3> = cantos
                .iter()
                .map(|&(x, y)| pos.aplica(vetor(x, y, 0.0)))
                .collect();
            Ok(vec![laco])
        }
        "IFCARBITRARYCLOSEDPROFILEDEF" => {
            let externo = curva_do_perfil(ents, ref_de(p.get(2)).ok_or(ENTIDADE_ILEGIVEL)?)?;
            Ok(vec![externo])
        }
        "IFCARBITRARYPROFILEDEFWITHVOIDS" => {
            let externo = curva_do_perfil(ents, ref_de(p.get(2)).ok_or(ENTIDADE_ILEGIVEL)?)?;
            let mut lacos = vec![externo];
            for furo in lista_de(p.get(3)).ok_or(ENTIDADE_ILEGIVEL)? {
                let fid = ref_de(Some(furo)).ok_or(ENTIDADE_ILEGIVEL)?;
                lacos.push(curva_do_perfil(ents, fid)?);
            }
            Ok(lacos)
        }
        "IFCCIRCLEPROFILEDEF" => {
            let pos = eixo2d_opcional(ents, p.get(2))?;
            let r = num_de(p.get(3)).ok_or(ENTIDADE_ILEGIVEL)?;
            let mut laco: Vec<V3> = Vec::with_capacity(LADOS_CIRCULO);
            for k in 0..LADOS_CIRCULO {
                let ang = TAU * (k as f64) / (LADOS_CIRCULO as f64);
                laco.push(pos.aplica(vetor(r * ang.cos(), r * ang.sin(), 0.0)));
            }
            Ok(vec![laco])
        }
        outro => Err(outro.to_owned()),
    }
}

/// Pontos 2D de uma curva `IFCPOLYLINE` (B5). Se o último repete o primeiro, o último sai.
fn curva_do_perfil(ents: &Entidades, id: u64) -> Resultado<Vec<V3>> {
    let (tipo, p) = entidade(ents, id).ok_or(ENTIDADE_ILEGIVEL)?;
    if tipo != "IFCPOLYLINE" {
        return Err(tipo.to_owned());
    }
    let mut pontos: Vec<V3> = pontos_da_lista(ents, lista_de(p.first()).ok_or(ENTIDADE_ILEGIVEL)?)?
        .into_iter()
        .map(|q| vetor(q.x, q.y, 0.0))
        .collect();
    if pontos.len() > 1 && repete_primeiro(&pontos) {
        pontos.pop();
    }
    Ok(pontos)
}

/// Indica se o último ponto está a até `tol::PONTO_REPETIDO_PERFIL_IFC` do primeiro, em cada
/// coordenada (na unidade do arquivo).
fn repete_primeiro(pontos: &[V3]) -> bool {
    match (pontos.first(), pontos.last()) {
        (Some(a), Some(b)) => {
            (a.x - b.x).abs() <= tol::PONTO_REPETIDO_PERFIL_IFC
                && (a.y - b.y).abs() <= tol::PONTO_REPETIDO_PERFIL_IFC
        }
        _ => false,
    }
}

/// Pontos de uma lista de `IFCCARTESIANPOINT`; ref que não existe é erro.
fn pontos_da_lista(ents: &Entidades, lista: &[Valor]) -> Resultado<Vec<V3>> {
    let mut saida: Vec<V3> = Vec::with_capacity(lista.len());
    for v in lista {
        let pid = ref_de(Some(v)).ok_or(ENTIDADE_ILEGIVEL)?;
        saida.push(ponto_ifc(ents, pid).ok_or(ENTIDADE_ILEGIVEL)?);
    }
    Ok(saida)
}

/// Converte um sólido do sistema do IFC para metros e checa que todo ponto é finito (B7).
fn fechar(solido: SolidoV3, conv: Conversao) -> Resultado<SolidoConcreto> {
    let mut saida: SolidoConcreto = Vec::with_capacity(solido.len());
    for face in solido {
        let mut f: FaceConcreto = Vec::with_capacity(face.len());
        for laco in face {
            let mut l: Laco = Vec::with_capacity(laco.len());
            for p in laco {
                let q = conv.metros(p);
                if !q.finito() {
                    return Err(COORDENADA_NAO_FINITA.to_owned());
                }
                l.push([q.x, q.y, q.z]);
            }
            f.push(l);
        }
        saida.push(f);
    }
    Ok(saida)
}

/// Vetor a partir das três componentes.
fn vetor(x: f64, y: f64, z: f64) -> V3 {
    V3 { x, y, z }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn ents(texto: &str) -> Entidades {
        ler_entidades(texto)
    }

    /// Parâmetros de uma entidade (o tipo fica de fora).
    fn params(e: &Entidades, id: u64) -> Vec<Valor> {
        entidade(e, id).expect("entidade de teste").1
    }

    fn perto(a: V3, b: V3) -> bool {
        (a.x - b.x).abs() <= tol::ANGULO
            && (a.y - b.y).abs() <= tol::ANGULO
            && (a.z - b.z).abs() <= tol::ANGULO
    }

    /// Cabeçalho mínimo de unidades: `unidade` é a linha de `IFCSIUNIT` (ou vazia).
    fn cabecalho(unidade: &str) -> String {
        format!(
            "ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\n{unidade}\n\
             #2=IFCUNITASSIGNMENT((#1));\n"
        )
    }

    /// Uma parede de caixa 2 x 1 x 3 (na unidade do arquivo) com a colocação `loc`.
    fn parede_caixa(unidade: &str, loc: &str) -> String {
        format!(
            "{cab}#3=IFCCARTESIANPOINT((0.,0.,0.));\n#4=IFCAXIS2PLACEMENT3D(#3,$,$);\n\
             #5=IFCLOCALPLACEMENT({loc},#4);\n#6=IFCCARTESIANPOINT((0.,0.));\n\
             #7=IFCAXIS2PLACEMENT2D(#6,$);\n#8=IFCRECTANGLEPROFILEDEF(.AREA.,$,#7,2000.,1000.);\n\
             #9=IFCDIRECTION((0.,0.,1.));\n#10=IFCEXTRUDEDAREASOLID(#8,#4,#9,3000.);\n\
             #11=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#10));\n\
             #12=IFCPRODUCTDEFINITIONSHAPE($,$,(#11));\n\
             #13=IFCWALL('G1',$,'Parede','','',#5,#12,$);\n\
             ENDSEC;\nEND-ISO-10303-21;\n",
            cab = cabecalho(unidade),
        )
    }

    #[test]
    fn retangulo_com_position_2d_girado() {
        let e = ents(
            "#1=IFCCARTESIANPOINT((0.,0.));\n#2=IFCDIRECTION((0.,1.));\n\
             #3=IFCAXIS2PLACEMENT2D(#1,#2);\n#4=IFCRECTANGLEPROFILEDEF(.AREA.,$,#3,4.,2.);\n",
        );
        let lacos = lacos_perfil(&e, 4).expect("retângulo");
        assert_eq!(lacos.len(), 1);
        let laco = &lacos[0];
        // X = (0,1) e Y = (-1,0): (-2,-1) vai a (1,-2); (2,-1) a (1,2); (2,1) a (-1,2); (-2,1) a (-1,-2).
        let esperado = [
            vetor(1.0, -2.0, 0.0),
            vetor(1.0, 2.0, 0.0),
            vetor(-1.0, 2.0, 0.0),
            vetor(-1.0, -2.0, 0.0),
        ];
        assert_eq!(laco.len(), 4);
        for (a, b) in laco.iter().zip(esperado.iter()) {
            assert!(perto(*a, *b), "{a:?} != {b:?}");
        }
    }

    #[test]
    fn extrusao_com_direcao_nao_unitaria_usa_o_comprimento_do_vetor_como_1() {
        let e = ents(
            "#1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
             #3=IFCDIRECTION((0.,0.,2.));\n#4=IFCCARTESIANPOINT((0.,0.));\n\
             #5=IFCAXIS2PLACEMENT2D(#4,$);\n#6=IFCRECTANGLEPROFILEDEF(.AREA.,$,#5,2.,2.);\n\
             #7=IFCEXTRUDEDAREASOLID(#6,#2,#3,3.);\n",
        );
        let solido = extrusao(&e, &params(&e, 7), Afim::identidade()).expect("extrusão");
        // Base, topo e 4 faces laterais.
        assert_eq!(solido.len(), 6);
        let base = &solido[0][0][0];
        let topo = &solido[1][0][0];
        assert!(perto(*base, vetor(-1.0, -1.0, 0.0)), "{base:?}");
        assert!(perto(*topo, vetor(-1.0, -1.0, 3.0)), "{topo:?}");
    }

    #[test]
    fn polilinha_que_repete_o_primeiro_ponto_perde_o_ultimo() {
        let e = ents(
            "#1=IFCCARTESIANPOINT((0.,0.));\n#2=IFCCARTESIANPOINT((1.,0.));\n\
             #3=IFCCARTESIANPOINT((1.,1.));\n#4=IFCCARTESIANPOINT((0.,0.));\n\
             #5=IFCPOLYLINE((#1,#2,#3,#4));\n#6=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#5);\n",
        );
        let lacos = lacos_perfil(&e, 6).expect("perfil");
        assert_eq!(lacos[0].len(), 3);
    }

    #[test]
    fn polilinha_repete_so_ate_1_nm_e_nao_a_2_nm() {
        // Diferença de 0,5 nm (tira o último) e de 2 nm (não tira) na unidade do arquivo.
        let dentro = ents(
            "#1=IFCCARTESIANPOINT((0.,0.));\n#2=IFCCARTESIANPOINT((1.,0.));\n\
             #3=IFCCARTESIANPOINT((1.,1.));\n#4=IFCCARTESIANPOINT((5.E-10,0.));\n\
             #5=IFCPOLYLINE((#1,#2,#3,#4));\n#6=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#5);\n",
        );
        assert_eq!(lacos_perfil(&dentro, 6).expect("perfil")[0].len(), 3);
        let fora = ents(
            "#1=IFCCARTESIANPOINT((0.,0.));\n#2=IFCCARTESIANPOINT((1.,0.));\n\
             #3=IFCCARTESIANPOINT((1.,1.));\n#4=IFCCARTESIANPOINT((2.E-9,0.));\n\
             #5=IFCPOLYLINE((#1,#2,#3,#4));\n#6=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#5);\n",
        );
        assert_eq!(lacos_perfil(&fora, 6).expect("perfil")[0].len(), 4);
    }

    #[test]
    fn perfil_com_vazio_tem_dois_laços() {
        let e = ents(
            "#1=IFCCARTESIANPOINT((0.,0.));\n#2=IFCCARTESIANPOINT((4.,0.));\n\
             #3=IFCCARTESIANPOINT((4.,4.));\n#4=IFCCARTESIANPOINT((1.,1.));\n\
             #5=IFCCARTESIANPOINT((2.,1.));\n#6=IFCCARTESIANPOINT((2.,2.));\n\
             #7=IFCPOLYLINE((#1,#2,#3));\n#8=IFCPOLYLINE((#4,#5,#6));\n\
             #9=IFCARBITRARYPROFILEDEFWITHVOIDS(.AREA.,$,#7,(#8));\n",
        );
        let lacos = lacos_perfil(&e, 9).expect("perfil com vazio");
        assert_eq!(lacos.len(), 2);
        assert_eq!(lacos[0].len(), 3);
        assert_eq!(lacos[1].len(), 3);
        assert!(perto(lacos[1][0], vetor(1.0, 1.0, 0.0)));
    }

    #[test]
    fn circulo_tem_64_pontos_e_o_primeiro_em_r_0() {
        let e = ents(
            "#1=IFCCARTESIANPOINT((0.,0.));\n#2=IFCAXIS2PLACEMENT2D(#1,$);\n\
             #3=IFCCIRCLEPROFILEDEF(.AREA.,$,#2,2.);\n",
        );
        let lacos = lacos_perfil(&e, 3).expect("círculo");
        assert_eq!(lacos.len(), 1);
        assert_eq!(lacos[0].len(), 64);
        assert!(perto(lacos[0][0], vetor(2.0, 0.0, 0.0)));
        // k = 16 é um quarto de volta: (0, r).
        assert!(
            perto(lacos[0][16], vetor(0.0, 2.0, 0.0)),
            "{:?}",
            lacos[0][16]
        );
    }

    #[test]
    fn operador_com_axis2_invertido_espelha_y_e_escala_2() {
        let e = ents(
            "#1=IFCDIRECTION((1.,0.,0.));\n#2=IFCDIRECTION((0.,-1.,0.));\n\
             #3=IFCCARTESIANPOINT((5.,6.,7.));\n#4=IFCDIRECTION((0.,0.,1.));\n\
             #5=IFCCARTESIANTRANSFORMATIONOPERATOR3D(#1,#2,#3,2.,#4);\n",
        );
        let op = operador(&e, 5).expect("operador");
        // X = (2,0,0); Y = Z x X = (0,1,0) invertido pelo Axis2 e escalado: (0,-2,0); Z = (0,0,2).
        assert!(perto(op.aplica(vetor(1.0, 0.0, 0.0)), vetor(7.0, 6.0, 7.0)));
        assert!(perto(op.aplica(vetor(0.0, 1.0, 0.0)), vetor(5.0, 4.0, 7.0)));
        assert!(perto(op.aplica(vetor(0.0, 0.0, 1.0)), vetor(5.0, 6.0, 9.0)));
    }

    #[test]
    fn operador_sem_axis2_nao_espelha() {
        let e = ents(
            "#1=IFCDIRECTION((1.,0.,0.));\n#2=IFCCARTESIANPOINT((0.,0.,0.));\n\
             #3=IFCCARTESIANTRANSFORMATIONOPERATOR3D(#1,$,#2,$,$);\n",
        );
        let op = operador(&e, 3).expect("operador");
        assert!(perto(op.aplica(vetor(0.0, 1.0, 0.0)), vetor(0.0, 1.0, 0.0)));
    }

    #[test]
    fn item_mapeado_dentro_de_item_mapeado_compoe_as_duas_translacoes() {
        let e = ents(
            "#1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
             #3=IFCDIRECTION((0.,0.,1.));\n#4=IFCCARTESIANPOINT((0.,0.));\n\
             #5=IFCAXIS2PLACEMENT2D(#4,$);\n#6=IFCRECTANGLEPROFILEDEF(.AREA.,$,#5,2.,2.);\n\
             #7=IFCEXTRUDEDAREASOLID(#6,#2,#3,1.);\n#8=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#7));\n\
             #9=IFCREPRESENTATIONMAP(#2,#8);\n#10=IFCCARTESIANPOINT((10.,0.,0.));\n\
             #11=IFCCARTESIANTRANSFORMATIONOPERATOR3D($,$,#10,$,$);\n\
             #12=IFCMAPPEDITEM(#9,#11);\n#13=IFCSHAPEREPRESENTATION($,'Body','MappedRepresentation',(#12));\n\
             #14=IFCREPRESENTATIONMAP(#2,#13);\n#15=IFCCARTESIANPOINT((0.,20.,0.));\n\
             #16=IFCCARTESIANTRANSFORMATIONOPERATOR3D($,$,#15,$,$);\n\
             #17=IFCMAPPEDITEM(#14,#16);\n",
        );
        let solidos = solidos_do_item(&e, 17, Afim::identidade(), 0).expect("mapeado");
        assert_eq!(solidos.len(), 1);
        assert_eq!(solidos[0].len(), 6);
        // Canto (-1,-1,0) da base, levado por (10,0,0) do filho e (0,20,0) do pai.
        assert!(
            perto(solidos[0][0][0][0], vetor(9.0, 19.0, 0.0)),
            "{:?}",
            solidos[0][0][0][0]
        );
    }

    #[test]
    fn item_mapeado_que_se_chama_fica_sem_leitura_sem_panico() {
        let e = ents(
            "#1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
             #3=IFCCARTESIANTRANSFORMATIONOPERATOR3D($,$,#1,$,$);\n\
             #4=IFCMAPPEDITEM(#5,#3);\n#5=IFCREPRESENTATIONMAP(#2,#6);\n\
             #6=IFCSHAPEREPRESENTATION($,'Body','MappedRepresentation',(#4));\n",
        );
        let r = solidos_do_item(&e, 4, Afim::identidade(), 0);
        assert_eq!(
            r.err(),
            Some("item mapeado em ciclo ou fundo demais".to_owned())
        );
    }

    #[test]
    fn brep_com_bound_interno_antes_do_externo_no_arquivo_devolve_o_externo_primeiro() {
        let e = ents(
            "#1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCCARTESIANPOINT((4.,0.,0.));\n\
             #3=IFCCARTESIANPOINT((4.,4.,0.));\n#4=IFCCARTESIANPOINT((0.,4.,0.));\n\
             #5=IFCCARTESIANPOINT((1.,1.,0.));\n#6=IFCCARTESIANPOINT((2.,1.,0.));\n\
             #7=IFCCARTESIANPOINT((2.,2.,0.));\n\
             #10=IFCPOLYLOOP((#5,#6,#7));\n#11=IFCFACEBOUND(#10,.T.);\n\
             #12=IFCPOLYLOOP((#1,#2,#3,#4));\n#13=IFCFACEOUTERBOUND(#12,.T.);\n\
             #14=IFCFACE((#11,#13));\n#15=IFCCLOSEDSHELL((#14));\n#16=IFCFACETEDBREP(#15);\n",
        );
        let solido = solidos_do_item(&e, 16, Afim::identidade(), 0).expect("brep");
        let face = &solido[0][0];
        assert_eq!(face.len(), 2);
        assert_eq!(face[0].len(), 4, "o de fora sai primeiro");
        assert_eq!(face[1].len(), 3);
    }

    #[test]
    fn unidade_em_milimetro_escala_a_leitura_e_metro_nao() {
        let milimetro = parede_caixa("#1=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);", "$");
        let r = ler_ifc_concreto(&milimetro).expect("leitura");
        let base = r.pecas[0].solidos[0][0][0][0];
        assert!((base[0] + 1.0).abs() <= tol::ANGULO, "{base:?}");
        assert!((base[1] + 0.5).abs() <= tol::ANGULO, "{base:?}");
        let metro = parede_caixa("#1=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);", "$");
        let r = ler_ifc_concreto(&metro).expect("leitura");
        let base = r.pecas[0].solidos[0][0][0][0];
        assert!((base[0] + 1000.0).abs() <= tol::ANGULO, "{base:?}");
    }

    #[test]
    fn peca_sem_body_nao_entra_e_nao_avisa() {
        let texto = "ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\n\
             #1=IFCCARTESIANPOINT((0.,0.));\n#2=IFCAXIS2PLACEMENT2D(#1,$);\n\
             #3=IFCLOCALPLACEMENT($,#4);\n#4=IFCAXIS2PLACEMENT3D(#5,$,$);\n#5=IFCCARTESIANPOINT((0.,0.,0.));\n\
             #6=IFCPOLYLINE((#1));\n#7=IFCSHAPEREPRESENTATION($,'Axis','Curve2D',(#6));\n\
             #8=IFCPRODUCTDEFINITIONSHAPE($,$,(#7));\n\
             #9=IFCWALL('G',$,'Só eixo',$,$,#3,#8,$);\n\
             #10=IFCWALL('G',$,'Sem forma',$,$,#3,$,$);\nENDSEC;\nEND-ISO-10303-21;\n";
        let r = ler_ifc_concreto(texto).expect("leitura");
        assert!(r.pecas.is_empty());
        assert!(r.avisos.is_empty(), "{:?}", r.avisos);
    }

    #[test]
    fn peca_com_rep_sem_itens_nao_entra_sem_aviso() {
        let r = ler_ifc_concreto(&parede_caixa(
            "#1=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);",
            "$",
        ))
        .expect("leitura");
        assert_eq!(r.pecas.len(), 1);
        let texto =
            parede_caixa("#1=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);", "$").replace("(#10));", "());");
        let vazia = ler_ifc_concreto(&texto).expect("leitura");
        assert!(vazia.pecas.is_empty());
        assert!(vazia.avisos.is_empty(), "{:?}", vazia.avisos);
    }

    #[test]
    fn abertura_de_peca_que_nao_e_da_lista_e_ignorada() {
        let base = parede_caixa("#1=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);", "$");
        let texto = base.replace(
            "ENDSEC;\nEND-ISO",
            "#20=IFCFURNISHINGELEMENT('G',$,'Mesa',$,$,#5,#12,$);\n\
             #21=IFCRELVOIDSELEMENT('G',$,$,$,#20,#12);\nENDSEC;\nEND-ISO",
        );
        let r = ler_ifc_concreto(&texto).expect("leitura");
        assert_eq!(r.pecas.len(), 1);
        assert!(r.pecas[0].aberturas.is_empty());
        assert!(r.avisos.is_empty(), "{:?}", r.avisos);
    }

    #[test]
    fn arquivo_so_com_cabecalho_da_erro() {
        let r = ler_ifc_concreto("ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\nENDSEC;\n");
        assert_eq!(r, Err(ErroLista::IfcSemEntidades));
        assert_eq!(ler_ifc_concreto(""), Err(ErroLista::IfcSemEntidades));
    }

    #[test]
    fn georreferencia_nao_suportada_devolve_sem_pecas_e_um_aviso() {
        let texto = parede_caixa("#1=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);", "$").replace(
            "ENDSEC;\nEND-ISO",
            "#30=IFCRIGIDOPERATION(#1);\nENDSEC;\nEND-ISO",
        );
        let r = ler_ifc_concreto(&texto).expect("leitura");
        assert!(r.pecas.is_empty());
        assert_eq!(
            r.avisos,
            vec![format!("concreto não lido: {}", super::super::MOTIVO_GEO)]
        );
    }

    #[test]
    fn unidade_de_quilometro_devolve_sem_pecas_e_um_aviso() {
        let texto = parede_caixa("#1=IFCSIUNIT(*,.LENGTHUNIT.,.KILO.,.METRE.);", "$");
        let r = ler_ifc_concreto(&texto).expect("leitura");
        assert!(r.pecas.is_empty());
        assert_eq!(
            r.avisos,
            vec![format!(
                "concreto não lido: {}",
                super::super::MOTIVO_UNIDADE
            )]
        );
    }

    #[test]
    fn coordenada_que_estoura_vira_aviso_da_peca() {
        // Colocação em cadeia: duas origens de 1,7e308 somam mais que o f64 e viram infinito.
        let texto = format!(
            "{cab}#3=IFCCARTESIANPOINT((1.7E308,0.,0.));\n#4=IFCAXIS2PLACEMENT3D(#3,$,$);\n\
             #5=IFCLOCALPLACEMENT($,#4);\n#15=IFCLOCALPLACEMENT(#5,#4);\n\
             #6=IFCCARTESIANPOINT((0.,0.));\n#7=IFCAXIS2PLACEMENT2D(#6,$);\n\
             #8=IFCRECTANGLEPROFILEDEF(.AREA.,$,#7,2.,2.);\n#9=IFCDIRECTION((0.,0.,1.));\n\
             #10=IFCEXTRUDEDAREASOLID(#8,#4,#9,1.);\n\
             #11=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#10));\n\
             #12=IFCPRODUCTDEFINITIONSHAPE($,$,(#11));\n\
             #13=IFCWALL('G',$,'Estoura',$,$,#15,#12,$);\nENDSEC;\nEND-ISO-10303-21;\n",
            cab = cabecalho("#1=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);"),
        );
        let r = ler_ifc_concreto(&texto).expect("leitura");
        assert!(r.pecas.is_empty());
        assert_eq!(
            r.avisos,
            vec!["#13 IFCWALL: geometria não lida (coordenada não finita)".to_owned()]
        );
    }

    #[test]
    fn mapeado_compoe_origem_antes_do_operador() {
        // Origem girada 90 graus e translação de 100 em X no operador: o canto (-1,-1,0) vai a
        // origem(-1,-1,0) = (11,-1,0) e depois ao operador, (111,-1,0). Ao contrário, daria (11,99,0).
        let e = ents(
            "#1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
             #3=IFCDIRECTION((0.,0.,1.));\n#4=IFCCARTESIANPOINT((0.,0.));\n\
             #5=IFCAXIS2PLACEMENT2D(#4,$);\n#6=IFCRECTANGLEPROFILEDEF(.AREA.,$,#5,2.,2.);\n\
             #7=IFCEXTRUDEDAREASOLID(#6,#2,#3,1.);\n\
             #8=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#7));\n\
             #9=IFCCARTESIANPOINT((10.,0.,0.));\n#10=IFCDIRECTION((0.,1.,0.));\n\
             #11=IFCDIRECTION((0.,0.,1.));\n#12=IFCAXIS2PLACEMENT3D(#9,#11,#10);\n\
             #13=IFCREPRESENTATIONMAP(#12,#8);\n#14=IFCCARTESIANPOINT((100.,0.,0.));\n\
             #15=IFCCARTESIANTRANSFORMATIONOPERATOR3D($,$,#14,$,$);\n\
             #16=IFCMAPPEDITEM(#13,#15);\n",
        );
        let solidos = solidos_do_item(&e, 16, Afim::identidade(), 0).expect("mapeado");
        assert!(
            perto(solidos[0][0][0][0], vetor(111.0, -1.0, 0.0)),
            "{:?}",
            solidos[0][0][0][0]
        );
    }

    #[test]
    fn extrusao_aplica_a_posicao_do_solido_antes_da_transformacao_do_pai() {
        // M = translação de 10 em X; Position = giro de 90 graus. Canto (-1,-1,0) -> Position -> (1,-1,0)
        // -> M -> (11,-1,0). Com a ordem trocada daria (1,9,0).
        let e = ents(
            "#1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCDIRECTION((0.,1.,0.));\n\
             #3=IFCAXIS2PLACEMENT3D(#1,$,#2);\n#4=IFCDIRECTION((0.,0.,1.));\n\
             #5=IFCCARTESIANPOINT((0.,0.));\n#6=IFCAXIS2PLACEMENT2D(#5,$);\n\
             #7=IFCRECTANGLEPROFILEDEF(.AREA.,$,#6,2.,2.);\n\
             #8=IFCEXTRUDEDAREASOLID(#7,#3,#4,1.);\n",
        );
        let m = Afim {
            x: vetor(1.0, 0.0, 0.0),
            y: vetor(0.0, 1.0, 0.0),
            z: vetor(0.0, 0.0, 1.0),
            o: vetor(10.0, 0.0, 0.0),
        };
        let solido = extrusao(&e, &params(&e, 8), m).expect("extrusão");
        assert!(
            perto(solido[0][0][0], vetor(11.0, -1.0, 0.0)),
            "{:?}",
            solido[0][0][0]
        );
    }

    #[test]
    fn operador_projeta_axis1_no_plano_de_axis3() {
        // Axis3 = (0,0,1) manda; Axis1 = (1,0,1) perde a componente em Z e vira (1,0,0).
        let e = ents(
            "#1=IFCDIRECTION((1.,0.,1.));\n#2=IFCCARTESIANPOINT((0.,0.,0.));\n\
             #3=IFCDIRECTION((0.,0.,1.));\n#4=IFCCARTESIANTRANSFORMATIONOPERATOR3D(#1,$,#2,$,#3);\n",
        );
        let op = operador(&e, 4).expect("operador");
        assert!(perto(op.aplica(vetor(1.0, 2.0, 3.0)), vetor(1.0, 2.0, 3.0)));
    }

    #[test]
    fn operador_sem_axis2_usa_o_y_do_mundo_e_pode_espelhar() {
        // Norma (IfcSecondProjAxis): Axis2 ausente = (0,1,0). Conferido com o IfcOpenShell 0.9.
        let op = |x: &str, z: &str| {
            let e = ents(&format!(
                "#1=IFCDIRECTION(({x}));\n#2=IFCCARTESIANPOINT((0.,0.,0.));\n#3=IFCDIRECTION(({z}));\n\
                 #4=IFCCARTESIANTRANSFORMATIONOPERATOR3D(#1,$,#2,$,#3);\n"
            ));
            operador(&e, 4)
                .expect("operador")
                .aplica(vetor(1.0, 2.0, 3.0))
        };
        assert!(perto(op("-1.,0.,0.", "0.,0.,1."), vetor(-1.0, 2.0, 3.0)));
        assert!(perto(op("1.,0.,0.", "0.,0.,-1."), vetor(1.0, 2.0, -3.0)));
        // Empate (X do operador no Y do mundo): giro de 90 graus, sem espelho.
        assert!(perto(op("0.,1.,0.", "0.,0.,1."), vetor(-2.0, 1.0, 3.0)));
    }

    #[test]
    fn operador_sem_axis1_com_axis3_em_x_usa_y_como_x() {
        // Z = (1,0,0) é paralelo a X: o padrão de Axis1 vira (0,1,0). X = (0,1,0), Y = Z x X = (0,0,1).
        let e = ents(
            "#1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCDIRECTION((1.,0.,0.));\n\
             #3=IFCCARTESIANTRANSFORMATIONOPERATOR3D($,$,#1,$,#2);\n",
        );
        let op = operador(&e, 3).expect("operador");
        assert!(perto(op.aplica(vetor(1.0, 2.0, 3.0)), vetor(3.0, 1.0, 2.0)));
    }

    /// Entidades de base para uma cadeia de itens mapeados: a extrusão fica no nível 1 (`#11`).
    const BASE_MAPEADO: &str = "#1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
        #3=IFCDIRECTION((0.,0.,1.));\n#4=IFCCARTESIANPOINT((0.,0.));\n\
        #5=IFCAXIS2PLACEMENT2D(#4,$);\n#6=IFCRECTANGLEPROFILEDEF(.AREA.,$,#5,2.,2.);\n\
        #7=IFCEXTRUDEDAREASOLID(#6,#2,#3,1.);\n#8=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#7));\n\
        #9=IFCREPRESENTATIONMAP(#2,#8);\n\
        #10=IFCCARTESIANTRANSFORMATIONOPERATOR3D($,$,#1,$,$);\n#11=IFCMAPPEDITEM(#9,#10);\n";

    /// Cadeia de `niveis` itens mapeados aninhados; devolve o texto e o id do item de topo.
    fn cadeia_mapeada(niveis: u64) -> (String, u64) {
        let mut texto = String::from(BASE_MAPEADO);
        let mut ultimo: u64 = 11;
        for k in 2..=niveis {
            let (rep, mapa, mapeado) = (100 + k, 200 + k, 300 + k);
            texto.push_str(&format!(
                "#{rep}=IFCSHAPEREPRESENTATION($,'Body','MappedRepresentation',(#{ultimo}));\n"
            ));
            texto.push_str(&format!("#{mapa}=IFCREPRESENTATIONMAP(#2,#{rep});\n"));
            texto.push_str(&format!("#{mapeado}=IFCMAPPEDITEM(#{mapa},#10);\n"));
            ultimo = mapeado;
        }
        (texto, ultimo)
    }

    #[test]
    fn oito_niveis_de_mapeado_lê_e_nove_nao() {
        let (oito, topo8) = cadeia_mapeada(8);
        let e8 = ents(&oito);
        assert_eq!(
            solidos_do_item(&e8, topo8, Afim::identidade(), 0).map(|s| s.len()),
            Ok(1)
        );
        let (nove, topo9) = cadeia_mapeada(9);
        let e9 = ents(&nove);
        assert_eq!(
            solidos_do_item(&e9, topo9, Afim::identidade(), 0).err(),
            Some("item mapeado em ciclo ou fundo demais".to_owned())
        );
    }

    #[test]
    fn nome_sem_aspas_e_dolar() {
        assert_eq!(nome_cru(Some(&"'Parede A'")), "Parede A");
        assert_eq!(nome_cru(Some(&"$")), "");
        assert_eq!(nome_cru(None), "");
    }

    /// Tolerância de mapa, em metros (coordenada de milhões de metros), como nos testes de eixo.
    const TOL_MAPA: f64 = 1e-6;

    fn perto_mapa(a: [f64; 3], b: [f64; 3]) -> bool {
        a.iter()
            .zip(b.iter())
            .all(|(x, y)| (x - y).abs() <= TOL_MAPA)
    }

    /// Acrescenta entidades antes do fim da seção de dados.
    fn com(texto: &str, linhas: &str) -> String {
        texto.replace("ENDSEC;\nEND-ISO", &format!("{linhas}ENDSEC;\nEND-ISO"))
    }

    /// Barra reta entre os cantos (-1000,-500,0) e (1000,-500,0) da parede, com a mesma colocação #5.
    const BARRA: &str = "#50=IFCCARTESIANPOINT((-1000.,-500.,0.));\n\
        #51=IFCCARTESIANPOINT((1000.,-500.,0.));\n#52=IFCPOLYLINE((#50,#51));\n\
        #53=IFCSWEPTDISKSOLID(#52,5.,$,0.,1.);\n#54=IFCSHAPEREPRESENTATION($,'Body','AdvancedSweptSolid',(#53));\n\
        #55=IFCPRODUCTDEFINITIONSHAPE($,$,(#54));\n\
        #56=IFCREINFORCINGBAR('B',$,'N1',$,$,#5,#55,$,'CA-50',10.,78.5,2000.,.MAIN.,$);\n";

    /// Confere base e topo da parede no mapa, e que a barra do mesmo arquivo cai no mesmo canto.
    fn conferir_no_mapa(texto: &str) {
        let r = ler_ifc_concreto(texto).expect("leitura");
        assert!(r.avisos.is_empty(), "{:?}", r.avisos);
        let solido = &r.pecas[0].solidos[0];
        let (a, b, topo) = (solido[0][0][0], solido[0][0][1], solido[1][0][2]);
        // Local em metros: (-1; -0,5; 0), (1; -0,5; 0) e (1; 0,5; 3). (a', b') = (3, 4) / 5.
        // E' = E + 0,6x - 0,8y; N' = N + 0,8x + 0,6y; H' = H + z (conferido com o IfcOpenShell).
        assert!(perto_mapa(a, [650_000.05, 6_999_999.65, 351.5]), "{a:?}");
        assert!(perto_mapa(b, [650_001.25, 7_000_001.25, 351.5]), "{b:?}");
        assert!(
            perto_mapa(topo, [650_000.45, 7_000_001.85, 354.5]),
            "{topo:?}"
        );
        let lista = crate::ler_ifc_armaduras(texto).expect("leitura das barras");
        let barra = &lista.posicoes[0].eixos[0];
        assert!(
            perto_mapa(barra[0], a),
            "barra {:?} e concreto {a:?}",
            barra[0]
        );
        assert!(
            perto_mapa(barra[1], b),
            "barra {:?} e concreto {b:?}",
            barra[1]
        );
    }

    #[test]
    fn georreferencia_ifc4_em_milimetro_leva_o_concreto_ao_mapa_junto_com_a_barra() {
        // E, N e H na unidade do arquivo (mm).
        let base = parede_caixa("#1=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);", "$");
        conferir_no_mapa(&com(
            &base,
            &format!(
                "{BARRA}#40=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-5,#4,$);\n\
                 #41=IFCPROJECTEDCRS('EPSG:31982',$,$,$,$,$,$);\n\
                 #42=IFCMAPCONVERSION(#40,#41,650000250.,7000000750.,351500.,3.,4.,1.);\n"
            ),
        ));
    }

    #[test]
    fn georreferencia_ifc2x3_por_pset_leva_o_concreto_ao_mapa_junto_com_a_barra() {
        let base = parede_caixa("#1=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);", "$");
        conferir_no_mapa(&com(
            &base,
            &format!(
                "{BARRA}#40=IFCSITE('S',$,'Sitio',$,$,#5,$,$,.ELEMENT.,$,$,$,$,$);\n\
                 #41=IFCPROPERTYSINGLEVALUE('Eastings',$,IFCLENGTHMEASURE(650000250.),$);\n\
                 #42=IFCPROPERTYSINGLEVALUE('Northings',$,IFCLENGTHMEASURE(7000000750.),$);\n\
                 #43=IFCPROPERTYSINGLEVALUE('OrthogonalHeight',$,IFCLENGTHMEASURE(351500.),$);\n\
                 #44=IFCPROPERTYSINGLEVALUE('XAxisAbscissa',$,IFCREAL(3.),$);\n\
                 #45=IFCPROPERTYSINGLEVALUE('XAxisOrdinate',$,IFCREAL(4.),$);\n\
                 #46=IFCPROPERTYSINGLEVALUE('Scale',$,IFCREAL(1.),$);\n\
                 #47=IFCPROPERTYSET('Q',$,'ePSet_MapConversion',$,(#41,#42,#43,#44,#45,#46));\n\
                 #48=IFCRELDEFINESBYPROPERTIES('R',$,$,$,(#40),#47);\n"
            ),
        ));
    }

    #[test]
    fn extrusao_com_position_deitada_leva_o_topo_no_eixo_do_solido() {
        // Position com Z local = X do mundo (viga deitada): perfil no plano YZ e 5 ao longo de X.
        let e = ents(
            "#1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCDIRECTION((1.,0.,0.));\n\
             #3=IFCDIRECTION((0.,1.,0.));\n#4=IFCAXIS2PLACEMENT3D(#1,#2,#3);\n\
             #5=IFCDIRECTION((0.,0.,1.));\n#6=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,2.,4.);\n\
             #7=IFCEXTRUDEDAREASOLID(#6,#4,#5,5.);\n",
        );
        let s = solidos_do_item(&e, 7, Afim::identidade(), 0).expect("viga");
        assert!(perto(s[0][0][0][0], vetor(0.0, -1.0, -2.0)), "base");
        assert!(perto(s[0][1][0][0], vetor(5.0, -1.0, -2.0)), "topo");
        assert!(perto(s[0][2][0][3], vetor(5.0, -1.0, -2.0)), "lado");
    }

    #[test]
    fn position_nula_no_solido_e_no_perfil_e_identidade() {
        let e = ents(
            "#1=IFCDIRECTION((0.,0.,1.));\n#2=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,2.,2.);\n\
             #3=IFCEXTRUDEDAREASOLID(#2,$,#1,1.);\n",
        );
        let s = solidos_do_item(&e, 3, Afim::identidade(), 0).expect("sem Position");
        assert!(perto(s[0][0][0][0], vetor(-1.0, -1.0, 0.0)));
    }

    #[test]
    fn circulo_segue_a_position_e_ref_direction_nao_unitaria_nao_escala() {
        // Centro (10, 20) e RefDirection (0, 5): o 1º ponto, (r, 0), vai a (10, 22).
        let e = ents(
            "#1=IFCCARTESIANPOINT((10.,20.));\n#2=IFCDIRECTION((0.,5.));\n\
             #3=IFCAXIS2PLACEMENT2D(#1,#2);\n#4=IFCCIRCLEPROFILEDEF(.AREA.,$,#3,2.);\n",
        );
        let laco = &lacos_perfil(&e, 4).expect("círculo")[0];
        assert!(perto(laco[0], vetor(10.0, 22.0, 0.0)), "{:?}", laco[0]);
        assert!(perto(laco[16], vetor(8.0, 20.0, 0.0)), "{:?}", laco[16]);
    }

    #[test]
    fn operador_deitado_com_eixos_nao_unitarios() {
        // X = (1,0,0), Z = (0,-1,0), Y = Z x X = (0,0,1); os comprimentos 3, 2 e 4 não contam.
        let e = ents(
            "#1=IFCDIRECTION((3.,0.,0.));\n#2=IFCDIRECTION((0.,0.,2.));\n\
             #3=IFCCARTESIANPOINT((0.,0.,0.));\n#4=IFCDIRECTION((0.,-4.,0.));\n\
             #5=IFCCARTESIANTRANSFORMATIONOPERATOR3D(#1,#2,#3,$,#4);\n",
        );
        let op = operador(&e, 5).expect("operador");
        assert!(perto(
            op.aplica(vetor(1.0, 2.0, 3.0)),
            vetor(1.0, -3.0, 2.0)
        ));
    }

    /// Texto da parede com o perfil, a casca ou o operador trocado por um tipo que não se lê.
    fn motivo_da_parede(de: &str, para: &str) -> Vec<String> {
        let base = parede_caixa("#1=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);", "$");
        assert!(base.contains(de), "trecho não achado: {de}");
        let r = ler_ifc_concreto(&base.replace(de, para)).expect("leitura");
        assert!(r.pecas.is_empty());
        r.avisos
    }

    #[test]
    fn subtipos_parecidos_viram_aviso_com_o_nome() {
        // Lidos como o tipo de base, sairiam cheios, sem afunilar ou com a escala errada.
        let aviso = |t: &str| vec![format!("#13 IFCWALL: geometria não lida ({t})")];
        assert_eq!(
            motivo_da_parede(
                "#8=IFCRECTANGLEPROFILEDEF(.AREA.,$,#7,2000.,1000.);",
                "#8=IFCRECTANGLEHOLLOWPROFILEDEF(.AREA.,$,#7,2000.,1000.,100.,$,$);"
            ),
            aviso("IFCRECTANGLEHOLLOWPROFILEDEF")
        );
        assert_eq!(
            motivo_da_parede(
                "#8=IFCRECTANGLEPROFILEDEF(.AREA.,$,#7,2000.,1000.);",
                "#8=IFCCIRCLEHOLLOWPROFILEDEF(.AREA.,$,#7,500.,100.);"
            ),
            aviso("IFCCIRCLEHOLLOWPROFILEDEF")
        );
        assert_eq!(
            motivo_da_parede(
                "#10=IFCEXTRUDEDAREASOLID(#8,#4,#9,3000.);",
                "#10=IFCEXTRUDEDAREASOLIDTAPERED(#8,#4,#9,3000.,#8);"
            ),
            aviso("IFCEXTRUDEDAREASOLIDTAPERED")
        );
        assert_eq!(
            motivo_da_parede(
                "#10=IFCEXTRUDEDAREASOLID(#8,#4,#9,3000.);",
                "#10=IFCFACETEDBREP(#20);\n#20=IFCOPENSHELL(());"
            ),
            aviso("IFCOPENSHELL")
        );
        let nao_uniforme = BASE_MAPEADO.replace(
            "IFCCARTESIANTRANSFORMATIONOPERATOR3D($,$,#1,$,$)",
            "IFCCARTESIANTRANSFORMATIONOPERATOR3DNONUNIFORM($,$,#1,$,$,2.,3.)",
        );
        assert_eq!(
            solidos_do_item(&ents(&nao_uniforme), 11, Afim::identidade(), 0).err(),
            Some("IFCCARTESIANTRANSFORMATIONOPERATOR3DNONUNIFORM".to_owned())
        );
    }

    #[test]
    fn todos_os_tipos_da_lista_entram() {
        let base = parede_caixa("#1=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);", "$");
        for tipo in [
            "IFCWALL",
            "IFCWALLSTANDARDCASE",
            "IFCCOLUMN",
            "IFCBEAM",
            "IFCSLAB",
            "IFCFOOTING",
            "IFCPILE",
            "IFCSTAIR",
            "IFCSTAIRFLIGHT",
            "IFCRAMP",
            "IFCRAMPFLIGHT",
            "IFCROOF",
            "IFCPLATE",
            "IFCMEMBER",
            "IFCBUILDINGELEMENTPROXY",
            "IFCBEAMSTANDARDCASE",
            "IFCCOLUMNSTANDARDCASE",
            "IFCMEMBERSTANDARDCASE",
            "IFCPLATESTANDARDCASE",
            "IFCSLABSTANDARDCASE",
            "IFCSLABELEMENTEDCASE",
            "IFCWALLELEMENTEDCASE",
            "IFCBUILDINGELEMENTPART",
            "IFCBUILTELEMENT",
            "IFCCAISSONFOUNDATION",
            "IFCDEEPFOUNDATION",
        ] {
            let r =
                ler_ifc_concreto(&base.replace("IFCWALL(", &format!("{tipo}("))).expect("leitura");
            assert_eq!(r.pecas.len(), 1, "{tipo}");
            assert_eq!(r.pecas[0].tipo, tipo);
        }
    }

    #[test]
    fn aberturas_em_ordem_de_id_e_a_ruim_nao_derruba_a_seguinte() {
        // Relações fora de ordem: #33 (altura 3), #31 (não lida) e #32 (altura 2, na mesma colocação).
        let base = parede_caixa("#1=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);", "$");
        let forma = |n: u32, h: &str| {
            format!(
                "#{a}=IFCEXTRUDEDAREASOLID(#8,#4,#9,{h});\n\
                 #{b}=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#{a}));\n\
                 #{c}=IFCPRODUCTDEFINITIONSHAPE($,$,(#{b}));\n",
                a = n,
                b = n + 1,
                c = n + 2
            )
        };
        let texto = com(
            &base,
            &format!(
                "{}{}#80=IFCSHAPEREPRESENTATION($,'Body','CSG',(#81));\n#81=IFCCSGSOLID(#82);\n\
             #83=IFCPRODUCTDEFINITIONSHAPE($,$,(#80));\n\
             #33=IFCOPENINGELEMENT('G',$,'A',$,$,#5,#62,$);\n#31=IFCOPENINGELEMENT('G',$,'A',$,$,#5,#83,$);\n\
             #32=IFCOPENINGELEMENT('G',$,'A',$,$,#5,#72,$);\n\
             #90=IFCRELVOIDSELEMENT('G',$,$,$,#13,#33);\n#91=IFCRELVOIDSELEMENT('G',$,$,$,#13,#31);\n\
             #92=IFCRELVOIDSELEMENT('G',$,$,$,#13,#32);\n",
                forma(60, "3."),
                forma(70, "2.")
            ),
        );
        let r = ler_ifc_concreto(&texto).expect("leitura");
        assert_eq!(
            r.avisos,
            vec!["#13 IFCWALL: abertura #31 não lida (IFCCSGSOLID)".to_owned()]
        );
        let alturas: Vec<f64> = r.pecas[0].aberturas.iter().map(|s| s[1][0][0][2]).collect();
        assert_eq!(alturas.len(), 2);
        assert!(
            (alturas[0] - 2.0).abs() <= tol::ANGULO && (alturas[1] - 3.0).abs() <= tol::ANGULO,
            "{alturas:?}"
        );
    }

    #[test]
    fn duas_representacoes_body_somam_os_solidos() {
        let base = parede_caixa("#1=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);", "$");
        let texto = com(
            &base,
            "#20=IFCEXTRUDEDAREASOLID(#8,#4,#9,1.);\n\
             #21=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#20));\n",
        )
        .replace("$,$,(#11));", "$,$,(#11,#21));");
        assert_eq!(
            ler_ifc_concreto(&texto).expect("leitura").pecas[0]
                .solidos
                .len(),
            2
        );
    }

    #[test]
    fn face_so_com_facebound_e_lida() {
        // Alguns programas gravam todo limite como IFCFACEBOUND.
        let e = ents(
            "#1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCCARTESIANPOINT((4.,0.,0.));\n\
             #3=IFCCARTESIANPOINT((4.,4.,0.));\n#4=IFCPOLYLOOP((#1,#2,#3));\n#5=IFCFACEBOUND(#4,.T.);\n\
             #6=IFCFACE((#5));\n#7=IFCCLOSEDSHELL((#6));\n#8=IFCFACETEDBREP(#7);\n",
        );
        let s = solidos_do_item(&e, 8, Afim::identidade(), 0).expect("brep");
        assert_eq!(s[0][0][0].len(), 3);
    }

    #[test]
    fn abertura_do_pai_vale_para_as_partes() {
        // A parede #13 vira a parte (camada) da parede #40, que não tem Body e leva a abertura #33.
        let base = parede_caixa("#1=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);", "$")
            .replace("#13=IFCWALL(", "#13=IFCBUILDINGELEMENTPART(");
        let texto = com(
            &base,
            "#40=IFCWALL('G',$,'Pai',$,$,#5,$,$);\n#41=IFCRELAGGREGATES('G',$,$,$,#40,(#13));\n\
             #33=IFCOPENINGELEMENT('G',$,'A',$,$,#5,#12,$);\n#90=IFCRELVOIDSELEMENT('G',$,$,$,#40,#33);\n\
             #42=IFCRELAGGREGATES('G',$,$,$,#13,(#40));\n",
        );
        let r = ler_ifc_concreto(&texto).expect("leitura");
        assert!(r.avisos.is_empty(), "{:?}", r.avisos);
        assert_eq!(r.pecas.len(), 1);
        assert_eq!(r.pecas[0].aberturas.len(), 1);
    }

    #[test]
    fn abertura_do_avo_vale_para_o_neto_em_dois_niveis() {
        // Avô #60 leva a janela #33; pai #40 não tem corpo nem abertura; neto #13 tem corpo.
        let base = parede_caixa("#1=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);", "$");
        let texto = com(
            &base,
            "#40=IFCWALL('G',$,'Pai',$,$,#5,$,$);\n#60=IFCWALL('G',$,'Avo',$,$,#5,$,$);\n\
             #41=IFCRELAGGREGATES('G',$,$,$,#40,(#13));\n#42=IFCRELAGGREGATES('G',$,$,$,#60,(#40));\n\
             #33=IFCOPENINGELEMENT('G',$,'A',$,$,#5,#12,$);\n#90=IFCRELVOIDSELEMENT('G',$,$,$,#60,#33);\n",
        );
        let r = ler_ifc_concreto(&texto).expect("leitura");
        assert!(r.avisos.is_empty(), "{:?}", r.avisos);
        assert_eq!(r.pecas.len(), 1);
        assert_eq!(r.pecas[0].aberturas.len(), 1);
    }

    // Testes sugeridos na 2ª revisão da C1b (m1): matam os mutantes R03 e R05 do operador.

    #[test]
    fn operador_giro_de_90_com_ruido_de_arredondamento_nao_espelha() {
        // cos(270 graus) sai como -1.8E-16: sem a folga, o ruído decidiria se a peça espelha.
        let e = ents(
            "#1=IFCDIRECTION((-1.8E-16,-1.,0.));\n#2=IFCCARTESIANPOINT((0.,0.,0.));\n\
             #3=IFCCARTESIANTRANSFORMATIONOPERATOR3D(#1,$,#2,$,$);\n",
        );
        let op = operador(&e, 3).expect("operador");
        assert!(perto(
            op.aplica(vetor(1.0, 2.0, 3.0)),
            vetor(2.0, -1.0, 3.0)
        ));
    }

    #[test]
    fn operador_sem_axis1_com_axis3_em_menos_x_usa_y_como_x() {
        // Z = (-1,0,0): X = (0,1,0) e Y = Z x X = (0,0,-1).
        let e = ents(
            "#1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCDIRECTION((-1.,0.,0.));\n\
             #3=IFCCARTESIANTRANSFORMATIONOPERATOR3D($,$,#1,$,#2);\n",
        );
        let op = operador(&e, 3).expect("operador");
        assert!(perto(
            op.aplica(vetor(1.0, 2.0, 3.0)),
            vetor(-3.0, 1.0, -2.0)
        ));
    }

    // Sugeridos na 3ª revisão da C1b: herança de aberturas (mutantes S01, S03, S05, S07, S09) e resultado estável.

    #[test]
    fn partes_somam_a_abertura_propria_com_as_dos_pais_sem_repetir() {
        // #40 (janela #33) tem as partes #13 e #50; #13 tem a janela própria #34 e repete a #33.
        // #40 e #60 formam um ciclo do qual #13 não faz parte: a subida tem de parar.
        let base = parede_caixa("#1=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);", "$");
        let texto = com(
            &base,
            "#40=IFCCURTAINWALL('G',$,'Todo',$,$,#5,$,$);\n#50=IFCWALL('G',$,'P1',$,$,#5,#12,$);\n\
             #60=IFCWALL('G',$,'Ciclo',$,$,#5,$,$);\n\
             #41=IFCRELAGGREGATES('G',$,$,$,#40,(#13,#50));\n#42=IFCRELAGGREGATES('G',$,$,$,#60,(#40));\n\
             #43=IFCRELAGGREGATES('G',$,$,$,#40,(#60));\n\
             #33=IFCOPENINGELEMENT('G',$,'A',$,$,#5,#12,$);\n#34=IFCOPENINGELEMENT('G',$,'B',$,$,#5,#12,$);\n\
             #90=IFCRELVOIDSELEMENT('G',$,$,$,#40,#33);\n#91=IFCRELVOIDSELEMENT('G',$,$,$,#13,#34);\n\
             #92=IFCRELVOIDSELEMENT('G',$,$,$,#13,#33);\n",
        );
        let r = ler_ifc_concreto(&texto).expect("leitura");
        let n: Vec<_> = r
            .pecas
            .iter()
            .map(|p| (p.id.as_str(), p.aberturas.len()))
            .collect();
        assert_eq!(n, [("#13", 2), ("#50", 1)]);
    }

    #[test]
    fn parte_em_duas_relacoes_da_sempre_o_mesmo_resultado() {
        // Fora da norma (`Decomposes` é 0..1): vale a relação de maior id. O HashMap muda de ordem
        // a cada leitura; 32 leituras iguais por acaso têm chance de 1 em 4 bilhões.
        let base = parede_caixa("#1=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);", "$");
        let texto = com(
            &base,
            "#40=IFCWALL('G',$,'A',$,$,#5,$,$);\n#60=IFCWALL('G',$,'B',$,$,#5,$,$);\n\
             #41=IFCRELAGGREGATES('G',$,$,$,#60,(#13));\n#42=IFCRELAGGREGATES('G',$,$,$,#40,(#13));\n\
             #33=IFCOPENINGELEMENT('G',$,'A',$,$,#5,#12,$);\n#90=IFCRELVOIDSELEMENT('G',$,$,$,#40,#33);\n",
        );
        for _ in 0..32 {
            let r = ler_ifc_concreto(&texto).expect("leitura");
            assert_eq!(r.pecas[0].aberturas.len(), 1);
        }
    }
}

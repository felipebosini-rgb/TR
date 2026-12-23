//! Leitor STEP/IFC puro em `std` para `IFCREINFORCINGBAR` e propriedades `ISOCD3766`.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::f64::consts::{PI, TAU};

use aco_catalogo::{Aco, Bitola, excede_comprimento_padrao};
use civil_base::tol;

use crate::{ErroLista, ListaDeFerros, PosicaoLista, normalizar_formato};
pub(crate) mod concreto;

/// Chave do grupo de posição: aço, bitola, formato e comprimento. As cotas não entram na chave
/// (um mesmo formato com cota em ruído de ponto flutuante continua sendo uma posição só).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct ChaveGrupo {
    aco: Aco,
    bitola: Bitola,
    formato: String,
    c_unt_cm: u32,
}

#[derive(Debug, Clone)]
struct GrupoAcumulado {
    aco: Aco,
    bitola: Bitola,
    formato: String,
    parametros: Vec<(char, i32)>,
    c_unt_cm: u32,
    quantidade: u32,
    /// Eixos dos conjuntos do grupo, na ordem crescente do id STEP do `IFCREINFORCINGBAR`.
    eixos: Vec<Vec<[f64; 3]>>,
    /// Número de barras de cada conjunto com eixo, na mesma ordem dos `eixos` do grupo.
    tamanhos: Vec<u32>,
    /// Falso se algum conjunto do grupo não tem eixo legível.
    eixo_ok: bool,
    /// Quantos conjuntos (`IFCREINFORCINGBAR`) caíram no grupo.
    conjuntos: u32,
    /// Quantos desses conjuntos não têm eixo legível (já contados no aviso pelo seu motivo).
    falhas: u32,
}

fn split_args(s: &str) -> Vec<&str> {
    let mut args = Vec::new();
    let mut depth: usize = 0;
    let mut in_str = false;
    let mut inicio: usize = 0;

    for (idx, ch) in s.char_indices() {
        if ch == '\'' {
            in_str = !in_str;
        } else if !in_str {
            match ch {
                '(' => depth += 1,
                ')' => depth = depth.saturating_sub(1),
                ',' if depth == 0 => {
                    if let Some(fatia) = s.get(inicio..idx) {
                        args.push(fatia.trim());
                    }
                    inicio = idx + ch.len_utf8();
                }
                _ => {}
            }
        }
    }
    if let Some(fatia) = s.get(inicio..) {
        args.push(fatia.trim());
    }
    args
}

fn parse_ref(s: &str) -> Option<u64> {
    let t = s.trim();
    let resto = t.strip_prefix('#')?;
    resto.parse::<u64>().ok()
}

fn extrair_refs(s: &str) -> Vec<u64> {
    let mut refs = Vec::new();
    let bytes = s.as_bytes();
    let mut i: usize = 0;
    while i < bytes.len() {
        if bytes.get(i) == Some(&b'#') {
            let mut j = i + 1;
            while let Some(&b) = bytes.get(j) {
                if b.is_ascii_digit() {
                    j += 1;
                } else {
                    break;
                }
            }
            if j > i + 1
                && let Some(num_str) = s.get(i + 1..j)
                && let Ok(id) = num_str.parse::<u64>()
            {
                refs.push(id);
            }
            i = j;
        } else {
            i += 1;
        }
    }
    refs
}

fn parse_num(val: &str) -> Option<f64> {
    let bytes = val.as_bytes();
    let len = bytes.len();
    let mut i: usize = 0;
    while i < len {
        let b = bytes.get(i).copied()?;
        let eh_sinal = (b == b'-' || b == b'+') && bytes.get(i + 1).is_some_and(u8::is_ascii_digit);
        if b.is_ascii_digit() || eh_sinal {
            let start = i;
            i += 1;
            while let Some(&c) = bytes.get(i) {
                if c.is_ascii_digit() {
                    i += 1;
                } else {
                    break;
                }
            }
            // Ponto decimal com ou sem dígitos depois (STEP aceita `1.E-2` e `400.`).
            if bytes.get(i) == Some(&b'.') {
                i += 1;
                while let Some(&c) = bytes.get(i) {
                    if c.is_ascii_digit() {
                        i += 1;
                    } else {
                        break;
                    }
                }
            }
            if matches!(bytes.get(i), Some(b'e' | b'E')) {
                let mut k = i + 1;
                if matches!(bytes.get(k), Some(b'+' | b'-')) {
                    k += 1;
                }
                if bytes.get(k).is_some_and(u8::is_ascii_digit) {
                    i = k + 1;
                    while let Some(&c) = bytes.get(i) {
                        if c.is_ascii_digit() {
                            i += 1;
                        } else {
                            break;
                        }
                    }
                }
            }
            let fatia = val.get(start..i)?;
            return fatia.parse::<f64>().ok().filter(|v| v.is_finite());
        }
        i += 1;
    }
    None
}

fn parse_entidade_step(linha: &str) -> Option<(u64, String, String)> {
    let sem_pv = linha.strip_suffix(';')?;
    let resto = sem_pv.strip_prefix('#')?;
    let eq_pos = resto.find('=')?;
    let id_str = resto.get(..eq_pos)?.trim();
    let id = id_str.parse::<u64>().ok()?;
    let depois_eq = resto.get(eq_pos + 1..)?.trim_start();
    let paren_abre = depois_eq.find('(')?;
    let tipo = depois_eq.get(..paren_abre)?.trim();
    if tipo.is_empty()
        || !tipo
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
    {
        return None;
    }
    let depois_abre = depois_eq.get(paren_abre + 1..)?;
    let args = depois_abre.strip_suffix(')')?;
    Some((id, tipo.to_owned(), args.to_owned()))
}

fn contar_barras(entities: &HashMap<u64, (String, String)>, rep_id: u64) -> u32 {
    let Some((typ, args)) = entities.get(&rep_id) else {
        return 1;
    };
    if typ != "IFCPRODUCTDEFINITIONSHAPE" {
        return 1;
    }
    let a = split_args(args);
    let Some(reps_str) = a.get(2) else {
        return 1;
    };
    let reps = extrair_refs(reps_str);
    let mut total: usize = 0;
    for r in reps {
        if let Some((rtyp, rargs)) = entities.get(&r)
            && rtyp == "IFCSHAPEREPRESENTATION"
        {
            let ra = split_args(rargs);
            if let Some(itens) = ra.get(3) {
                total += extrair_refs(itens).len();
            }
        }
    }
    let total_u32 = u32::try_from(total).unwrap_or(u32::MAX);
    total_u32.max(1)
}

/// Quantidade gravada pelo exportador do civil: propriedade `Quantidade` (`IFCINTEGER(n)`) do
/// `Pset_TRSulArmadura` da barra. Ausente, ilegível ou menor que 1: `None` (vale a contagem dos itens).
fn quantidade_do_pset_armadura(
    entities: &HashMap<u64, (String, String)>,
    psets_da_barra: &[u64],
) -> Option<u32> {
    for pid in psets_da_barra {
        let Some((ptyp, pargs)) = entities.get(pid) else {
            continue;
        };
        if ptyp != "IFCPROPERTYSET" {
            continue;
        }
        let pa = split_args(pargs);
        if pa.get(2).map(|nome| nome.trim_matches('\'')) != Some("Pset_TRSulArmadura") {
            continue;
        }
        let Some(props_str) = pa.get(4) else {
            continue;
        };
        for pr in extrair_refs(props_str) {
            let Some((prtyp, prargs)) = entities.get(&pr) else {
                continue;
            };
            if prtyp != "IFCPROPERTYSINGLEVALUE" {
                continue;
            }
            let pra = split_args(prargs);
            if pra.first().map(|nome| nome.trim_matches('\'')) != Some("Quantidade") {
                continue;
            }
            let valor = pra.get(2).copied().unwrap_or("");
            return valor
                .strip_prefix("IFCINTEGER(")
                .and_then(|resto| resto.strip_suffix(')'))
                .and_then(|numero| numero.trim().parse::<u32>().ok())
                .filter(|&n| n >= 1);
        }
    }
    None
}

/// Lê o conteúdo textual de um arquivo IFC (formato STEP) e consolida a lista de armaduras.
///
/// A quantidade de cada barra é o `Pset_TRSulArmadura.Quantidade` quando existir (IFC do civil,
/// inclusive barra sem forma); senão, o número de itens da representação.
pub fn ler_ifc_armaduras(conteudo: &str) -> Result<ListaDeFerros, ErroLista> {
    let mut entities: HashMap<u64, (String, String)> = HashMap::new();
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

    if entities.is_empty() {
        return Err(ErroLista::IfcSemEntidades);
    }

    // Unidade de comprimento
    let mut fator_para_cm: f64 = 100.0; // padrão metro -> cm
    for (typ, args) in entities.values() {
        if typ == "IFCSIUNIT" && args.contains(".LENGTHUNIT.") {
            if args.contains(".CENTI.") {
                fator_para_cm = 1.0;
            } else if args.contains(".MILLI.") {
                fator_para_cm = 0.1;
            }
        }
    }

    let rebar_ids: BTreeSet<u64> = entities
        .iter()
        .filter_map(|(&eid, (typ, _))| (typ == "IFCREINFORCINGBAR").then_some(eid))
        .collect();

    let mut rebar_psets: HashMap<u64, Vec<u64>> = HashMap::new();
    for (typ, args) in entities.values() {
        if typ == "IFCRELDEFINESBYPROPERTIES" {
            let a = split_args(args);
            if a.len() >= 6
                && let Some(pset_str) = a.get(5)
                && let Some(pset_id) = parse_ref(pset_str)
                && let Some(objs_str) = a.get(4)
            {
                for oid in extrair_refs(objs_str) {
                    if rebar_ids.contains(&oid) {
                        rebar_psets.entry(oid).or_default().push(pset_id);
                    }
                }
            }
        }
    }

    let mut grupos: BTreeMap<ChaveGrupo, GrupoAcumulado> = BTreeMap::new();
    let mut avisos: Vec<String> = Vec::new();
    let mut bitolas_avisadas: BTreeSet<Bitola> = BTreeSet::new();
    // Unidades e georreferência, lidas uma vez: se faltar uma delas, todo conjunto sai sem eixo.
    let base_eixo = fatores_unidade(&entities)
        .and_then(|(fa, fc)| georreferencia(&entities, fc).map(|geo| (fa, fc, geo)));
    // Conjuntos sem eixo legível, contados por motivo (um aviso por motivo, nunca por conjunto).
    let mut motivos_eixo: BTreeMap<&'static str, u32> = BTreeMap::new();

    for &rid in &rebar_ids {
        let Some((_, raw)) = entities.get(&rid) else {
            continue;
        };
        let a = split_args(raw);
        let rep_id = a.get(6).and_then(|s| parse_ref(s)).unwrap_or(0);
        let psets_da_barra: &[u64] = rebar_psets.get(&rid).map_or(&[], Vec::as_slice);
        let qty = quantidade_do_pset_armadura(&entities, psets_da_barra)
            .unwrap_or_else(|| contar_barras(&entities, rep_id));

        let diam_raw = a
            .get(9)
            .and_then(|s| parse_num(s))
            .ok_or(ErroLista::BarraSemDiametro(rid))?;
        let diam_mm = diam_raw * fator_para_cm * 10.0;
        let bitola = Bitola::de_mm(diam_mm)?;

        let len_raw = a.get(11).and_then(|s| parse_num(s)).unwrap_or(0.0);
        let len_cm_f64 = (len_raw * fator_para_cm).round();
        let len_cm_int = if len_cm_f64.is_finite() && len_cm_f64 > 0.0 {
            len_cm_f64 as u32
        } else {
            return Err(ErroLista::ComprimentoInvalido);
        };

        // SteelGrade (argumento 8) tem prioridade; sem ele, usa o ObjectType (argumento 4).
        let steel_grade = a.get(8).map_or("$", |s| s.trim()).trim_matches('\'');
        let texto_aco = if steel_grade.is_empty() || steel_grade == "$" {
            a.get(4).map_or("", |s| s.trim().trim_matches('\''))
        } else {
            steel_grade
        };
        let aco = Aco::de_texto_ifc(texto_aco);

        if !bitola.dentro_nbr7480() && bitolas_avisadas.insert(bitola) {
            avisos.push(format!(
                "Bitola fora da NBR 7480 padrão: Ø{} mm",
                bitola.texto_mm()
            ));
        }
        if excede_comprimento_padrao(len_cm_int) {
            avisos.push(format!("Barra com comprimento > 12 m ({len_cm_int} cm)"));
        }

        let mut shape_code = String::new();
        let mut shape_params: Vec<(char, i32)> = Vec::new();
        if let Some(pids) = rebar_psets.get(&rid) {
            for pid in pids {
                if let Some((ptyp, pargs)) = entities.get(pid)
                    && ptyp == "IFCPROPERTYSET"
                {
                    let pa = split_args(pargs);
                    if let Some(props_str) = pa.get(4) {
                        for pr in extrair_refs(props_str) {
                            if let Some((prtyp, prargs)) = entities.get(&pr)
                                && prtyp == "IFCPROPERTYSINGLEVALUE"
                            {
                                let pra = split_args(prargs);
                                let k = pra.first().map_or("", |s| s.trim_matches('\''));
                                let v = pra.get(2).map_or("", |s| s.trim());
                                if k == "ISOCD3766ShapeCode" {
                                    shape_code = normalizar_formato(v);
                                } else if k.starts_with("ISOCD3766ShapeParameter_")
                                    && let Some(letra) = k.chars().last()
                                {
                                    let pv = parse_num(v).unwrap_or(0.0);
                                    let val_cm = (pv * fator_para_cm).round() as i32;
                                    shape_params.push((letra.to_ascii_uppercase(), val_cm));
                                }
                            }
                        }
                    }
                }
            }
        }
        shape_params.sort_unstable();

        // Os ids STEP são percorridos em ordem crescente: as cotas da primeira barra do grupo
        // (menor id) ficam; as seguintes só somam a quantidade.
        // Eixo 3D do conjunto: sem eixo legível, o conjunto conta só no aviso de motivo.
        let parte = match base_eixo {
            Ok((fa, fc, geo)) => match eixos_do_conjunto(&entities, rid, fa, fc) {
                Ok(eixos) => Some(
                    eixos
                        .into_iter()
                        .map(|linha| georreferenciar(linha, geo))
                        .collect(),
                ),
                Err(motivo) => {
                    *motivos_eixo.entry(motivo).or_default() += 1;
                    None
                }
            },
            Err(motivo) => {
                *motivos_eixo.entry(motivo).or_default() += 1;
                None
            }
        };

        let chave = ChaveGrupo {
            aco,
            bitola,
            formato: shape_code.clone(),
            c_unt_cm: len_cm_int,
        };
        if let Some(g) = grupos.get_mut(&chave) {
            g.quantidade = g.quantidade.saturating_add(qty);
            registrar_eixo(g, parte);
        } else {
            let mut novo = GrupoAcumulado {
                aco,
                bitola,
                formato: shape_code,
                parametros: shape_params,
                c_unt_cm: len_cm_int,
                quantidade: qty,
                eixos: Vec::new(),
                tamanhos: Vec::new(),
                eixo_ok: true,
                conjuntos: 0,
                falhas: 0,
            };
            registrar_eixo(&mut novo, parte);
            grupos.insert(chave, novo);
        }
    }

    let mut ordenados: Vec<GrupoAcumulado> = grupos.into_values().collect();
    ordenados.sort_by(|a, b| {
        (a.aco, a.bitola, a.c_unt_cm, &a.formato, &a.parametros).cmp(&(
            b.aco,
            b.bitola,
            b.c_unt_cm,
            &b.formato,
            &b.parametros,
        ))
    });

    // O eixo do grupo só vale se o total de eixos for a quantidade de barras do grupo.
    for g in &mut ordenados {
        // Os conjuntos legíveis do grupo também saem sem eixo: o aviso conta todos (m7).
        let outros = g.conjuntos.saturating_sub(g.falhas);
        if g.falhas > 0 && outros > 0 {
            *motivos_eixo.entry(MOTIVO_OUTRO_CONJUNTO).or_default() += outros;
        }
        let qtd_ok = usize::try_from(g.quantidade).is_ok_and(|q| q == g.eixos.len());
        if g.eixo_ok && !qtd_ok {
            *motivos_eixo.entry(MOTIVO_QUANTIDADE).or_default() += g.conjuntos;
            g.eixo_ok = false;
        }
    }
    for (motivo, n) in &motivos_eixo {
        avisos.push(format!(
            "eixo 3D: {n} conjunto(s) de barras sem eixo legível ({motivo})"
        ));
    }

    let posicoes = ordenados
        .into_iter()
        .enumerate()
        .map(|(i, g)| PosicaoLista {
            pos: u32::try_from(i + 1).unwrap_or(u32::MAX),
            aco: g.aco,
            bitola: g.bitola,
            quantidade: g.quantidade,
            c_unt_cm: g.c_unt_cm,
            formato: g.formato,
            parametros_cm: g.parametros,
            avulsa: false,
            ajustada: false,
            quant_modelo: None,
            c_unt_modelo_cm: None,
            bitola_modelo: None,
            eixos: if g.eixo_ok { g.eixos } else { Vec::new() },
            // Um conjunto de tamanho zero (sem barra) não tem como ser gravado: sem divisão.
            conjuntos: if g.eixo_ok && g.tamanhos.iter().all(|&t| t > 0) {
                g.tamanhos
            } else {
                Vec::new()
            },
        })
        .collect();

    Ok(ListaDeFerros { posicoes, avisos })
}

fn registrar_eixo(g: &mut GrupoAcumulado, parte: Option<Vec<Vec<[f64; 3]>>>) {
    g.conjuntos = g.conjuntos.saturating_add(1);
    match parte {
        Some(eixos) => {
            g.tamanhos
                .push(u32::try_from(eixos.len()).unwrap_or(u32::MAX));
            g.eixos.extend(eixos);
        }
        None => {
            g.eixo_ok = false;
            g.falhas = g.falhas.saturating_add(1);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Eixo 3D das barras: IfcSweptDiskSolid com diretriz IfcPolyline ou IfcCompositeCurve.
// Espelha o protótipo do diretor (`prototipo/p2/eixo.py`). As contas são feitas aqui, sem
// geometria do IfcOpenShell. Os pontos entram em unidade do arquivo e saem em metros.
// ---------------------------------------------------------------------------------------------

/// Passo máximo da corda de um arco: 10 graus, em radianos.
const PASSO_ARCO_RAD: f64 = PI / 18.0;
/// Níveis máximos da cadeia de `IFCLOCALPLACEMENT` (proteção contra ciclo).
const NIVEIS_PLACEMENT: usize = 64;
/// Profundidade máxima de listas e tipos aninhados no STEP.
const PROFUNDIDADE_STEP: usize = 32;
/// Varredura máxima de um arco, em voltas completas (acima disso, o conjunto não é lido).
const VOLTAS_MAX_ARCO: f64 = 4.0;

const MOTIVO_ILEGIVEL: &str = "dados do IFC fora do padrão lido";
const MOTIVO_UNIDADE: &str = "unidade de comprimento ou ângulo não suportada";
const MOTIVO_CICLO: &str = "placement em ciclo ou cadeia longa demais";
const MOTIVO_EIXO: &str = "eixo de posicionamento degenerado";
const MOTIVO_SEM_FORMA: &str = "representação sem IFCSWEPTDISKSOLID";
const MOTIVO_ITEM: &str = "forma que não é IFCSWEPTDISKSOLID";
const MOTIVO_DIRETRIZ: &str = "diretriz que não é polilinha nem composta";
const MOTIVO_TRECHO: &str = "trecho de curva não suportado (ex.: trim cartesiano)";
const MOTIVO_VARREDURA: &str = "arco com varredura excessiva";
const MOTIVO_DESCONTINUA: &str = "curva descontínua";
const MOTIVO_QUANTIDADE: &str = "eixos não batem com a quantidade de barras";
const MOTIVO_GEO: &str = "georreferência não suportada";
/// Operações de coordenadas do IFC4X3 (subtipos de `IfcCoordinateOperation`) que o leitor não lê.
/// Sem a recusa, o eixo sairia em coordenadas locais, sem aviso.
const TIPOS_OPERACAO_NAO_LIDA: [&str; 2] = ["IFCMAPCONVERSIONSCALED", "IFCRIGIDOPERATION"];
const MOTIVO_PONTOS: &str = "barra com pontos demais para o desenho";
const MOTIVO_OUTRO_CONJUNTO: &str = "grupo com outro conjunto sem eixo";
/// Pontos no máximo de um eixo. A base corta string de XRecord acima de 65 535 unidades UTF-16
/// (acadrust `cc68c44`); 1000 pontos em UTM dão cerca de 33 mil caracteres na linha `E|`.
const PONTOS_MAX_EIXO: usize = 1000;

/// Valor de um parâmetro STEP (só o que a leitura do eixo usa).
#[derive(Debug, Clone, PartialEq)]
enum Valor {
    Ref(u64),
    Num(f64),
    Texto,
    Enum(String),
    Nulo,
    Lista(Vec<Valor>),
    /// Tipo com valor entre parênteses, ex.: `IFCPARAMETERVALUE(270.)`.
    Tipo(String, Vec<Valor>),
}

fn sem_espacos(s: &[u8]) -> &[u8] {
    let n = s.iter().take_while(|b| b.is_ascii_whitespace()).count();
    s.get(n..).unwrap_or(&[])
}

fn numero_step(s: &[u8]) -> Option<(Valor, &[u8])> {
    let mut n = 0usize;
    let mut anterior = 0u8;
    for (i, &b) in s.iter().enumerate() {
        let sinal = b == b'+' || b == b'-';
        let expoente = anterior == b'E' || anterior == b'e';
        let ok = b.is_ascii_digit()
            || b == b'.'
            || b == b'E'
            || b == b'e'
            || (sinal && (i == 0 || expoente));
        if !ok {
            break;
        }
        n = i + 1;
        anterior = b;
    }
    let texto = std::str::from_utf8(s.get(..n)?).ok()?;
    let valor = texto.parse::<f64>().ok()?;
    valor
        .is_finite()
        .then_some((Valor::Num(valor), s.get(n..)?))
}

fn valor_step(s: &[u8], prof: usize) -> Option<(Valor, &[u8])> {
    if prof > PROFUNDIDADE_STEP {
        return None;
    }
    let s = sem_espacos(s);
    let (&primeiro, resto) = s.split_first()?;
    match primeiro {
        b'$' | b'*' => Some((Valor::Nulo, resto)),
        b'#' => {
            let n = resto.iter().take_while(|b| b.is_ascii_digit()).count();
            let id = std::str::from_utf8(resto.get(..n)?)
                .ok()?
                .parse::<u64>()
                .ok()?;
            Some((Valor::Ref(id), resto.get(n..)?))
        }
        b'\'' => {
            let mut i = 0usize;
            loop {
                match *resto.get(i)? {
                    b'\'' if resto.get(i + 1) == Some(&b'\'') => i += 2,
                    b'\'' => return Some((Valor::Texto, resto.get(i + 1..)?)),
                    _ => i += 1,
                }
            }
        }
        b'(' => {
            let (lista, r) = lista_step(resto, prof + 1)?;
            Some((Valor::Lista(lista), r))
        }
        b'.' if resto.first().is_some_and(u8::is_ascii_alphabetic) => {
            let n = resto
                .iter()
                .take_while(|b| b.is_ascii_alphabetic() || **b == b'_')
                .count();
            if resto.get(n) != Some(&b'.') {
                return None;
            }
            let nome = std::str::from_utf8(resto.get(..n)?).ok()?.to_owned();
            Some((Valor::Enum(nome), resto.get(n + 1..)?))
        }
        b'0'..=b'9' | b'+' | b'-' | b'.' => numero_step(s),
        b if b.is_ascii_alphabetic() => {
            let n = resto
                .iter()
                .take_while(|c| c.is_ascii_alphanumeric() || **c == b'_')
                .count();
            let nome = format!(
                "{}{}",
                char::from(b),
                std::str::from_utf8(resto.get(..n)?).ok()?
            );
            let depois = sem_espacos(resto.get(n..)?);
            let (&abre, r) = depois.split_first()?;
            if abre != b'(' {
                return None;
            }
            let (params, r) = lista_step(r, prof + 1)?;
            Some((Valor::Tipo(nome, params), r))
        }
        _ => None,
    }
}

/// Lê `v1, v2, ...)` e devolve os valores e o resto depois do `)`.
fn lista_step(s: &[u8], prof: usize) -> Option<(Vec<Valor>, &[u8])> {
    let mut resto = sem_espacos(s);
    let mut saida = Vec::new();
    if let Some((&b')', depois)) = resto.split_first() {
        return Some((saida, depois));
    }
    loop {
        let (item, r) = valor_step(resto, prof)?;
        saida.push(item);
        match sem_espacos(r).split_first()? {
            (&b',', depois) => resto = depois,
            (&b')', depois) => return Some((saida, depois)),
            _ => return None,
        }
    }
}

/// Parâmetros de uma entidade, a partir do texto entre os parênteses externos.
fn parametros_step(args: &str) -> Option<Vec<Valor>> {
    let mut resto = args.as_bytes();
    let mut saida = Vec::new();
    if sem_espacos(resto).is_empty() {
        return Some(saida);
    }
    loop {
        let (item, r) = valor_step(resto, 0)?;
        saida.push(item);
        match sem_espacos(r).split_first() {
            None => return Some(saida),
            Some((&b',', depois)) => resto = depois,
            Some(_) => return None,
        }
    }
}

type Entidades = HashMap<u64, (String, String)>;

fn entidade(ents: &Entidades, id: u64) -> Option<(&str, Vec<Valor>)> {
    let (tipo, args) = ents.get(&id)?;
    Some((tipo.as_str(), parametros_step(args)?))
}

fn ref_de(v: Option<&Valor>) -> Option<u64> {
    match v {
        Some(Valor::Ref(id)) => Some(*id),
        _ => None,
    }
}

fn num_de(v: Option<&Valor>) -> Option<f64> {
    match v {
        Some(Valor::Num(n)) => Some(*n),
        _ => None,
    }
}

fn lista_de(v: Option<&Valor>) -> Option<&[Valor]> {
    match v {
        Some(Valor::Lista(l)) => Some(l.as_slice()),
        _ => None,
    }
}

fn enum_de(v: Option<&Valor>) -> Option<&str> {
    match v {
        Some(Valor::Enum(e)) => Some(e.as_str()),
        _ => None,
    }
}

/// Vetor 3D em unidades do arquivo (ou adimensional, na direção).
#[derive(Debug, Clone, Copy, PartialEq)]
struct V3 {
    x: f64,
    y: f64,
    z: f64,
}

impl V3 {
    fn mais(self, o: V3) -> V3 {
        V3 {
            x: self.x + o.x,
            y: self.y + o.y,
            z: self.z + o.z,
        }
    }

    fn menos(self, o: V3) -> V3 {
        V3 {
            x: self.x - o.x,
            y: self.y - o.y,
            z: self.z - o.z,
        }
    }

    fn esc(self, k: f64) -> V3 {
        V3 {
            x: self.x * k,
            y: self.y * k,
            z: self.z * k,
        }
    }

    fn produto(self, o: V3) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    /// Produto vetorial `self × o`.
    fn vetorial(self, o: V3) -> V3 {
        V3 {
            x: self.y * o.z - self.z * o.y,
            y: self.z * o.x - self.x * o.z,
            z: self.x * o.y - self.y * o.x,
        }
    }

    fn comprimento(self) -> f64 {
        self.produto(self).sqrt()
    }

    /// Versor; vetor nulo (abaixo da tolerância angular) é eixo degenerado.
    fn unitario(self) -> Result<V3, &'static str> {
        let n = self.comprimento();
        if n > tol::ANGULO {
            Ok(self.esc(1.0 / n))
        } else {
            Err(MOTIVO_EIXO)
        }
    }

    fn finito(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
}

/// Transformação afim: colunas `x`, `y`, `z` (base) e origem `o`.
#[derive(Debug, Clone, Copy)]
struct Afim {
    x: V3,
    y: V3,
    z: V3,
    o: V3,
}

impl Afim {
    fn identidade() -> Afim {
        Afim {
            x: V3 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
            y: V3 {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            z: V3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
            o: V3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        }
    }

    fn linear(self, v: V3) -> V3 {
        self.x.esc(v.x).mais(self.y.esc(v.y)).mais(self.z.esc(v.z))
    }

    fn aplica(self, p: V3) -> V3 {
        self.linear(p).mais(self.o)
    }

    /// `self` é o pai: o resultado leva `filho` para o mundo de `self`.
    fn compor(self, filho: Afim) -> Afim {
        Afim {
            x: self.linear(filho.x),
            y: self.linear(filho.y),
            z: self.linear(filho.z),
            o: self.aplica(filho.o),
        }
    }
}

fn coordenadas(valores: &[Valor]) -> Option<V3> {
    let nums = valores
        .iter()
        .map(|v| num_de(Some(v)))
        .collect::<Option<Vec<f64>>>()?;
    match nums.as_slice() {
        [x, y] => Some(V3 {
            x: *x,
            y: *y,
            z: 0.0,
        }),
        [x, y, z] => Some(V3 {
            x: *x,
            y: *y,
            z: *z,
        }),
        _ => None,
    }
}

fn ponto_ifc(ents: &Entidades, id: u64) -> Option<V3> {
    let (tipo, p) = entidade(ents, id)?;
    if tipo != "IFCCARTESIANPOINT" {
        return None;
    }
    coordenadas(lista_de(p.first())?)
}

fn direcao_ifc(ents: &Entidades, id: u64) -> Option<V3> {
    let (tipo, p) = entidade(ents, id)?;
    if tipo != "IFCDIRECTION" {
        return None;
    }
    coordenadas(lista_de(p.first())?)
}

fn direcao_opcional(ents: &Entidades, v: Option<&Valor>, padrao: V3) -> Result<V3, &'static str> {
    match v {
        None | Some(Valor::Nulo) => Ok(padrao),
        Some(Valor::Ref(id)) => direcao_ifc(ents, *id).ok_or(MOTIVO_ILEGIVEL),
        Some(_) => Err(MOTIVO_ILEGIVEL),
    }
}

/// `IFCAXIS2PLACEMENT3D(loc, eixo, ref)`: Z = eixo, X = ref sem a componente em Z, Y = Z × X.
fn eixo3d(ents: &Entidades, id: u64) -> Result<Afim, &'static str> {
    let (tipo, p) = entidade(ents, id).ok_or(MOTIVO_ILEGIVEL)?;
    if tipo != "IFCAXIS2PLACEMENT3D" {
        return Err(MOTIVO_ILEGIVEL);
    }
    let loc = ref_de(p.first()).ok_or(MOTIVO_ILEGIVEL)?;
    let origem = ponto_ifc(ents, loc).ok_or(MOTIVO_ILEGIVEL)?;
    let eixo_z = direcao_opcional(
        ents,
        p.get(1),
        V3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
    )?;
    let ref_x = direcao_opcional(
        ents,
        p.get(2),
        V3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
    )?;
    let z = eixo_z.unitario()?;
    let x = ref_x.menos(z.esc(ref_x.produto(z))).unitario()?;
    Ok(Afim {
        x,
        y: z.vetorial(x),
        z,
        o: origem,
    })
}

/// Matriz do `IFCLOCALPLACEMENT` em cadeia (`PlacementRelTo`) até o mundo.
fn placement_mundo(ents: &Entidades, id: u64) -> Result<Afim, &'static str> {
    let mut cadeia: Vec<Afim> = Vec::new();
    let mut atual = Some(id);
    while let Some(pid) = atual {
        if cadeia.len() >= NIVEIS_PLACEMENT {
            return Err(MOTIVO_CICLO);
        }
        let (tipo, p) = entidade(ents, pid).ok_or(MOTIVO_ILEGIVEL)?;
        if tipo != "IFCLOCALPLACEMENT" {
            return Err(MOTIVO_ILEGIVEL);
        }
        let rel = ref_de(p.get(1)).ok_or(MOTIVO_ILEGIVEL)?;
        cadeia.push(eixo3d(ents, rel)?);
        atual = ref_de(p.first());
    }
    let mut mundo = Afim::identidade();
    for local in cadeia.iter().rev() {
        mundo = mundo.compor(*local);
    }
    Ok(mundo)
}

/// Valor do `IFCPARAMETERVALUE` de uma lista de trim (a outra forma, cartesiana, não é lida).
fn parametro_trim(v: Option<&Valor>) -> Result<f64, &'static str> {
    lista_de(v)
        .ok_or(MOTIVO_ILEGIVEL)?
        .iter()
        .find_map(|item| match item {
            Valor::Tipo(nome, params) if nome.as_str() == "IFCPARAMETERVALUE" => {
                num_de(params.first())
            }
            _ => None,
        })
        .ok_or(MOTIVO_TRECHO)
}

fn pontos_polilinha(ents: &Entidades, id: u64) -> Result<Vec<V3>, &'static str> {
    let (tipo, p) = entidade(ents, id).ok_or(MOTIVO_ILEGIVEL)?;
    if tipo != "IFCPOLYLINE" {
        return Err(MOTIVO_TRECHO);
    }
    lista_de(p.first())
        .ok_or(MOTIVO_ILEGIVEL)?
        .iter()
        .map(|v| {
            let pid = ref_de(Some(v)).ok_or(MOTIVO_ILEGIVEL)?;
            ponto_ifc(ents, pid).ok_or(MOTIVO_ILEGIVEL)
        })
        .collect()
}

/// Pontos de um arco (`IFCTRIMMEDCURVE` de `IFCCIRCLE`), no sistema local da diretriz.
/// Trim em radianos ou graus (`fa` converte); `SenseAgreement` diz o sentido; corda de até
/// `PASSO_ARCO_RAD`.
fn pontos_arco(ents: &Entidades, id: u64, fa: f64) -> Result<Vec<V3>, &'static str> {
    let (tipo, p) = entidade(ents, id).ok_or(MOTIVO_ILEGIVEL)?;
    if tipo != "IFCTRIMMEDCURVE" {
        return Err(MOTIVO_TRECHO);
    }
    let base = ref_de(p.first()).ok_or(MOTIVO_ILEGIVEL)?;
    let (tb, bp) = entidade(ents, base).ok_or(MOTIVO_ILEGIVEL)?;
    if tb != "IFCCIRCLE" {
        return Err(MOTIVO_TRECHO);
    }
    let circulo = eixo3d(ents, ref_de(bp.first()).ok_or(MOTIVO_ILEGIVEL)?)?;
    let raio = num_de(bp.get(1)).ok_or(MOTIVO_ILEGIVEL)?;
    if raio <= 0.0 {
        return Err(MOTIVO_TRECHO);
    }
    let t1 = parametro_trim(p.get(1))? * fa;
    let t2 = parametro_trim(p.get(2))? * fa;
    let mesmo_sentido = match enum_de(p.get(3)) {
        Some("T") => true,
        Some("F") => false,
        _ => return Err(MOTIVO_ILEGIVEL),
    };
    // Mesmo que "enquanto t2 <= t1, t2 += 2pi" (e o contrário para .F.), em forma fechada.
    let delta = t2 - t1;
    let t2 = if mesmo_sentido {
        if delta <= 0.0 {
            t2 + TAU * ((-delta / TAU).floor() + 1.0)
        } else {
            t2
        }
    } else if delta >= 0.0 {
        t2 - TAU * ((delta / TAU).floor() + 1.0)
    } else {
        t2
    };
    let varredura = (t2 - t1).abs();
    if !varredura.is_finite() || varredura > VOLTAS_MAX_ARCO * TAU {
        return Err(MOTIVO_VARREDURA);
    }
    let cordas = ((varredura / PASSO_ARCO_RAD) - tol::ANGULO).ceil().max(1.0);
    let cordas_inteiras = cordas as usize;
    let mut pontos = Vec::with_capacity(cordas_inteiras + 1);
    for k in 0..=cordas_inteiras {
        let theta = t1 + (t2 - t1) * (k as f64 / cordas);
        pontos.push(
            circulo
                .o
                .mais(circulo.x.esc(raio * theta.cos()))
                .mais(circulo.y.esc(raio * theta.sin())),
        );
    }
    Ok(pontos)
}

fn curva_local(ents: &Entidades, id: u64, fa: f64) -> Result<Vec<V3>, &'static str> {
    let (tipo, _) = entidade(ents, id).ok_or(MOTIVO_ILEGIVEL)?;
    match tipo {
        "IFCPOLYLINE" => pontos_polilinha(ents, id),
        "IFCTRIMMEDCURVE" => pontos_arco(ents, id, fa),
        _ => Err(MOTIVO_TRECHO),
    }
}

/// Trechos da diretriz em ordem, já invertidos quando `SameSense` é `.F.`.
fn trechos_diretriz(ents: &Entidades, id: u64, fa: f64) -> Result<Vec<Vec<V3>>, &'static str> {
    let (tipo, p) = entidade(ents, id).ok_or(MOTIVO_ILEGIVEL)?;
    match tipo {
        "IFCPOLYLINE" => Ok(vec![pontos_polilinha(ents, id)?]),
        "IFCCOMPOSITECURVE" => {
            let mut trechos = Vec::new();
            for seg in lista_de(p.first()).ok_or(MOTIVO_ILEGIVEL)? {
                let sid = ref_de(Some(seg)).ok_or(MOTIVO_ILEGIVEL)?;
                let (ts, sp) = entidade(ents, sid).ok_or(MOTIVO_ILEGIVEL)?;
                if ts != "IFCCOMPOSITECURVESEGMENT" {
                    return Err(MOTIVO_DIRETRIZ);
                }
                let mesmo_sentido = match enum_de(sp.get(1)) {
                    Some("T") => true,
                    Some("F") => false,
                    _ => return Err(MOTIVO_ILEGIVEL),
                };
                let curva = ref_de(sp.get(2)).ok_or(MOTIVO_ILEGIVEL)?;
                let mut pontos = curva_local(ents, curva, fa)?;
                if !mesmo_sentido {
                    pontos.reverse();
                }
                trechos.push(pontos);
            }
            Ok(trechos)
        }
        _ => Err(MOTIVO_DIRETRIZ),
    }
}

/// Junta os trechos (já em metros). O 1º ponto de cada trecho seguinte sai; a folga entre o
/// fim do anterior e esse ponto tem de ficar em `JUNTA_MAX_M`.
fn juntar_trechos(trechos: Vec<Vec<V3>>) -> Result<Vec<V3>, &'static str> {
    let mut saida: Vec<V3> = Vec::new();
    for (i, trecho) in trechos.into_iter().enumerate() {
        let mut pontos = trecho.into_iter();
        if i > 0 {
            let inicio = pontos.next().ok_or(MOTIVO_TRECHO)?;
            let fim = saida.last().copied().ok_or(MOTIVO_TRECHO)?;
            if inicio.menos(fim).comprimento() > tol::JUNTA_EIXO {
                return Err(MOTIVO_DESCONTINUA);
            }
        }
        saida.extend(pontos);
    }
    Ok(saida)
}

/// Fatores (ângulo, comprimento) do arquivo. Sem unidade declarada: radianos e metros.
fn fatores_unidade(ents: &Entidades) -> Result<(f64, f64), &'static str> {
    let atribuicao = ents
        .iter()
        .filter(|(_, (tipo, _))| tipo.as_str() == "IFCUNITASSIGNMENT")
        .map(|(id, _)| *id)
        .min();
    let Some(atrib) = atribuicao else {
        return Ok((1.0, 1.0));
    };
    let (_, ap) = entidade(ents, atrib).ok_or(MOTIVO_UNIDADE)?;
    let mut fa: f64 = 1.0;
    let mut fc: f64 = 1.0;
    for u in lista_de(ap.first()).ok_or(MOTIVO_UNIDADE)? {
        let uid = ref_de(Some(u)).ok_or(MOTIVO_UNIDADE)?;
        let (tu, up) = entidade(ents, uid).ok_or(MOTIVO_UNIDADE)?;
        match (tu, enum_de(up.get(1))) {
            ("IFCSIUNIT", Some("LENGTHUNIT")) => {
                fc = match enum_de(up.get(2)) {
                    None => 1.0,
                    Some("CENTI") => 0.01,
                    Some("MILLI") => 0.001,
                    Some(_) => return Err(MOTIVO_UNIDADE),
                };
            }
            ("IFCCONVERSIONBASEDUNIT", Some("PLANEANGLEUNIT")) => {
                let medida = ref_de(up.get(3)).ok_or(MOTIVO_UNIDADE)?;
                let (tm, mp) = entidade(ents, medida).ok_or(MOTIVO_UNIDADE)?;
                if tm != "IFCMEASUREWITHUNIT" {
                    return Err(MOTIVO_UNIDADE);
                }
                fa = match mp.first() {
                    Some(Valor::Tipo(_, v)) => num_de(v.first()),
                    _ => None,
                }
                .ok_or(MOTIVO_UNIDADE)?;
            }
            ("IFCCONVERSIONBASEDUNIT", Some("LENGTHUNIT")) => return Err(MOTIVO_UNIDADE),
            _ => {}
        }
    }
    Ok((fa, fc))
}

/// Campos da georreferência já lidos (`None` = `$` ou atributo ausente no arquivo).
#[derive(Default)]
struct CamposGeo {
    e: Option<f64>,
    n: Option<f64>,
    h: Option<f64>,
    a: Option<f64>,
    b: Option<f64>,
    s: Option<f64>,
}

/// Número de um atributo: `$` (ou ausente) é `None`; número puro ou embrulhado num tipo
/// (`IFCREAL(1.)`) é `Some`; qualquer outra coisa é ilegível.
fn numero_de_valor(v: Option<&Valor>) -> Result<Option<f64>, &'static str> {
    match v {
        None | Some(Valor::Nulo) => Ok(None),
        Some(Valor::Num(n)) => Ok(Some(*n)),
        Some(Valor::Tipo(_, params)) => match params.first() {
            Some(Valor::Num(n)) => Ok(Some(*n)),
            _ => Err(MOTIVO_GEO),
        },
        Some(_) => Err(MOTIVO_GEO),
    }
}

/// Nome de um `IFCPROPERTYSET` (3º atributo: GlobalId, OwnerHistory, Name).
fn nome_do_pset(args: &str) -> &str {
    split_args(args)
        .get(2)
        .map_or("", |s| s.trim().trim_matches('\''))
}

/// Psets `ePSet_MapConversion` ligados por `IFCRELDEFINESBYPROPERTIES` a um `IFCSITE` ou a um
/// `IFCPROJECT` (ids em ordem crescente, sem repetição).
fn psets_mapa_do_site(ents: &Entidades) -> Vec<u64> {
    let mut saida: Vec<u64> = Vec::new();
    for (tipo, args) in ents.values() {
        if tipo.as_str() != "IFCRELDEFINESBYPROPERTIES" {
            continue;
        }
        let a = split_args(args);
        let (Some(objs), Some(pset)) = (a.get(4), a.get(5)) else {
            continue;
        };
        let Some(pid) = parse_ref(pset) else {
            continue;
        };
        let no_site = extrair_refs(objs).iter().any(|oid| {
            ents.get(oid)
                .is_some_and(|(t, _)| t == "IFCSITE" || t == "IFCPROJECT")
        });
        let e_mapa = ents.get(&pid).is_some_and(|(t, a)| {
            t == "IFCPROPERTYSET" && nome_do_pset(a) == "ePSet_MapConversion"
        });
        if no_site && e_mapa {
            saida.push(pid);
        }
    }
    saida.sort_unstable();
    saida.dedup();
    saida
}

/// `Name` e `NominalValue` de um `IFCPROPERTYSINGLEVALUE`; outra entidade não tem.
fn propriedade_simples(ents: &Entidades, id: u64) -> Option<(String, Valor)> {
    let (tipo, args) = ents.get(&id)?;
    if tipo.as_str() != "IFCPROPERTYSINGLEVALUE" {
        return None;
    }
    let nome = split_args(args)
        .first()?
        .trim()
        .trim_matches('\'')
        .to_owned();
    let valor = parametros_step(args)?.get(2).cloned()?;
    Some((nome, valor))
}

/// Georreferência do arquivo: `IFCMAPCONVERSION` (IFC4) ou Pset `ePSet_MapConversion` ligado ao
/// `IfcSite` ou ao `IfcProject` (IFC2X3). Sem georreferência, `None`. Mais de uma, ou uma com
/// escala diferente de 1, valor ilegível, ou operação do IFC4X3 (`TIPOS_OPERACAO_NAO_LIDA`):
/// `Err`, e os conjuntos saem sem eixo.
fn georreferencia(ents: &Entidades, fc: f64) -> Result<Option<Afim>, &'static str> {
    if ents
        .values()
        .any(|(tipo, _)| TIPOS_OPERACAO_NAO_LIDA.contains(&tipo.as_str()))
    {
        return Err(MOTIVO_GEO);
    }
    let mapas: Vec<u64> = ents
        .iter()
        .filter(|(_, (tipo, _))| tipo.as_str() == "IFCMAPCONVERSION")
        .map(|(id, _)| *id)
        .collect();
    let psets = psets_mapa_do_site(ents);
    match (mapas.as_slice(), psets.as_slice()) {
        ([], []) => Ok(None),
        ([id], []) => georref_ifc4(ents, *id, fc),
        ([], [pset]) => georref_ifc2x3(ents, *pset, fc),
        _ => Err(MOTIVO_GEO),
    }
}

/// `IFCMAPCONVERSION(origem, destino, E, N, H, a, b, escala)`.
fn georref_ifc4(ents: &Entidades, id: u64, fc: f64) -> Result<Option<Afim>, &'static str> {
    let (_, p) = entidade(ents, id).ok_or(MOTIVO_GEO)?;
    georref_de_campos(
        CamposGeo {
            e: numero_de_valor(p.get(2))?,
            n: numero_de_valor(p.get(3))?,
            h: numero_de_valor(p.get(4))?,
            a: numero_de_valor(p.get(5))?,
            b: numero_de_valor(p.get(6))?,
            s: numero_de_valor(p.get(7))?,
        },
        fc,
    )
}

/// Pset `ePSet_MapConversion` do IFC2X3 (`Eastings`, `Northings`, `OrthogonalHeight`,
/// `XAxisAbscissa`, `XAxisOrdinate`, `Scale`). Propriedade que não é `IFCPROPERTYSINGLEVALUE`
/// é ignorada; a falta de `Eastings` ou `Northings` deixa a georreferência sem suporte.
fn georref_ifc2x3(ents: &Entidades, pset: u64, fc: f64) -> Result<Option<Afim>, &'static str> {
    let (_, p) = entidade(ents, pset).ok_or(MOTIVO_GEO)?;
    let mut campos = CamposGeo::default();
    for item in lista_de(p.get(4)).ok_or(MOTIVO_GEO)? {
        let Some(rid) = ref_de(Some(item)) else {
            continue;
        };
        let Some((nome, valor)) = propriedade_simples(ents, rid) else {
            continue;
        };
        let numero = numero_de_valor(Some(&valor))?;
        match nome.as_str() {
            "Eastings" => campos.e = numero,
            "Northings" => campos.n = numero,
            "OrthogonalHeight" => campos.h = numero,
            "XAxisAbscissa" => campos.a = numero,
            "XAxisOrdinate" => campos.b = numero,
            "Scale" => campos.s = numero,
            _ => {}
        }
    }
    georref_de_campos(campos, fc)
}

/// Transformação do mapa em metros: `(E + a'x - b'y, N + b'x + a'y, H + z)`, com (a', b') = (a, b)
/// normalizado. Comprimentos vêm na unidade do arquivo e entram multiplicados por `fc`. Escala
/// diferente de 1 ou (a, b) nulo não têm suporte. `$` vale o padrão do IFC (a = 1, b = 0, H = 0,
/// escala = 1).
fn georref_de_campos(c: CamposGeo, fc: f64) -> Result<Option<Afim>, &'static str> {
    let e = c.e.ok_or(MOTIVO_GEO)?;
    let n = c.n.ok_or(MOTIVO_GEO)?;
    if !tol::igual_angulo(c.s.unwrap_or(1.0), 1.0) {
        return Err(MOTIVO_GEO);
    }
    let direcao = V3 {
        x: c.a.unwrap_or(1.0),
        y: c.b.unwrap_or(0.0),
        z: 0.0,
    }
    .unitario()
    .map_err(|_| MOTIVO_GEO)?;
    Ok(Some(Afim {
        x: V3 {
            x: direcao.x,
            y: direcao.y,
            z: 0.0,
        },
        y: V3 {
            x: -direcao.y,
            y: direcao.x,
            z: 0.0,
        },
        z: V3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
        o: V3 {
            x: e * fc,
            y: n * fc,
            z: c.h.unwrap_or(0.0) * fc,
        },
    }))
}

/// Leva uma linha (metros, coordenadas do IFC) para as coordenadas de mapa, se houver mapa.
fn georreferenciar(linha: Vec<[f64; 3]>, geo: Option<Afim>) -> Vec<[f64; 3]> {
    let Some(g) = geo else {
        return linha;
    };
    linha
        .into_iter()
        .map(|[x, y, z]| {
            let p = g.aplica(V3 { x, y, z });
            [p.x, p.y, p.z]
        })
        .collect()
}

/// Eixos (em metros, coordenadas do IFC) de um `IFCREINFORCINGBAR`: um por `IfcSweptDiskSolid`.
fn eixos_do_conjunto(
    ents: &Entidades,
    rebar: u64,
    fa: f64,
    fc: f64,
) -> Result<Vec<Vec<[f64; 3]>>, &'static str> {
    let (_, p) = entidade(ents, rebar).ok_or(MOTIVO_ILEGIVEL)?;
    let placement = ref_de(p.get(5)).ok_or(MOTIVO_ILEGIVEL)?;
    let mundo = placement_mundo(ents, placement)?;
    let forma = ref_de(p.get(6)).ok_or(MOTIVO_SEM_FORMA)?;
    let (tf, fp) = entidade(ents, forma).ok_or(MOTIVO_ILEGIVEL)?;
    if tf != "IFCPRODUCTDEFINITIONSHAPE" {
        return Err(MOTIVO_SEM_FORMA);
    }
    let mut saida: Vec<Vec<[f64; 3]>> = Vec::new();
    for rep in lista_de(fp.get(2)).ok_or(MOTIVO_SEM_FORMA)? {
        let rid = ref_de(Some(rep)).ok_or(MOTIVO_ILEGIVEL)?;
        let (tr, rp) = entidade(ents, rid).ok_or(MOTIVO_ILEGIVEL)?;
        if tr != "IFCSHAPEREPRESENTATION" {
            return Err(MOTIVO_SEM_FORMA);
        }
        for item in lista_de(rp.get(3)).ok_or(MOTIVO_SEM_FORMA)? {
            let iid = ref_de(Some(item)).ok_or(MOTIVO_ITEM)?;
            let (ti, sp) = entidade(ents, iid).ok_or(MOTIVO_ILEGIVEL)?;
            if ti != "IFCSWEPTDISKSOLID" {
                return Err(MOTIVO_ITEM);
            }
            // StartParam e EndParam são ignorados: vale a curva inteira.
            let diretriz = ref_de(sp.first()).ok_or(MOTIVO_ILEGIVEL)?;
            let trechos: Vec<Vec<V3>> = trechos_diretriz(ents, diretriz, fa)?
                .into_iter()
                .map(|t| t.into_iter().map(|p| mundo.aplica(p).esc(fc)).collect())
                .collect();
            let linha = juntar_trechos(trechos)?;
            if linha.len() < 2 || !linha.iter().all(|p| p.finito()) {
                return Err(MOTIVO_TRECHO);
            }
            if linha.len() > PONTOS_MAX_EIXO {
                return Err(MOTIVO_PONTOS);
            }
            saida.push(linha.iter().map(|p| [p.x, p.y, p.z]).collect());
        }
    }
    if saida.is_empty() {
        return Err(MOTIVO_SEM_FORMA);
    }
    Ok(saida)
}

#[cfg(test)]
mod testes_eixo {
    use super::*;

    fn entidades(texto: &str) -> Entidades {
        let mut mapa = HashMap::new();
        for linha in texto.lines() {
            if let Some((id, tipo, args)) = parse_entidade_step(linha.trim()) {
                mapa.insert(id, (tipo, args));
            }
        }
        mapa
    }

    const GRAU: &str = "#3=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);\n\
        #4=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(0.017453292519943278),#3);\n\
        #5=IFCCONVERSIONBASEDUNIT(#2,.PLANEANGLEUNIT.,'DEGREE',#4);\n\
        #2=IFCDIMENSIONALEXPONENTS(0,0,0,0,0,0,0);\n";

    fn unidades(comprimento: &str) -> String {
        format!("{comprimento}{GRAU}#6=IFCUNITASSIGNMENT((#1,#5));\n")
    }

    #[test]
    fn unidades_centimetro_e_grau() {
        let m = entidades(&unidades("#1=IFCSIUNIT(*,.LENGTHUNIT.,.CENTI.,.METRE.);\n"));
        let (fa, fc) = fatores_unidade(&m).expect("unidades suportadas");
        assert!((fc - 0.01).abs() <= tol::ANGULO, "fc = {fc}");
        assert!(
            (fa - 0.017_453_292_519_943_278).abs() <= tol::ANGULO,
            "fa = {fa}"
        );
    }

    #[test]
    fn unidade_milimetro_e_metro_sem_prefixo() {
        let milimetro = entidades(&unidades("#1=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);\n"));
        let (_, fc) = fatores_unidade(&milimetro).expect("milímetro");
        assert!((fc - 0.001).abs() <= tol::ANGULO, "fc = {fc}");
        let metro = entidades(&unidades("#1=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);\n"));
        let (_, fc) = fatores_unidade(&metro).expect("metro");
        assert!((fc - 1.0).abs() <= tol::ANGULO, "fc = {fc}");
    }

    #[test]
    fn unidade_quilometro_nao_e_suportada() {
        let m = entidades(&unidades("#1=IFCSIUNIT(*,.LENGTHUNIT.,.KILO.,.METRE.);\n"));
        assert_eq!(fatores_unidade(&m), Err(MOTIVO_UNIDADE));
    }

    #[test]
    fn sem_atribuicao_de_unidades_vale_metro_e_radiano() {
        let m = entidades("#1=IFCCARTESIANPOINT((0.,0.,0.));\n");
        assert_eq!(fatores_unidade(&m), Ok((1.0, 1.0)));
    }

    #[test]
    fn afim_compor_e_base_ortonormal_da_direita() {
        // Pai: translação (1,2,3). Filho: rotação de 90 graus em torno de Z mais (1,0,0).
        let pai = Afim {
            x: V3 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
            y: V3 {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            z: V3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
            o: V3 {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
        };
        let filho = Afim {
            x: V3 {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            y: V3 {
                x: -1.0,
                y: 0.0,
                z: 0.0,
            },
            z: V3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
            o: V3 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        };
        let mundo = pai.compor(filho);
        let p = mundo.aplica(V3 {
            x: 2.0,
            y: 0.0,
            z: 0.0,
        });
        assert!((p.x - 2.0).abs() <= tol::ANGULO, "{p:?}");
        assert!((p.y - 4.0).abs() <= tol::ANGULO, "{p:?}");
        assert!((p.z - 3.0).abs() <= tol::ANGULO, "{p:?}");
        // Y = Z x X do eixo3d: para X = (0,1,0) e Z = (0,0,1), Y = (-1,0,0).
        let z = V3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        };
        let x = V3 {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        };
        let y = z.vetorial(x);
        assert!(
            (y.x + 1.0).abs() <= tol::ANGULO && y.y.abs() <= tol::ANGULO,
            "{y:?}"
        );
    }

    fn pontos_do_arco(texto: &str, fa: f64) -> Result<Vec<V3>, &'static str> {
        pontos_arco(&entidades(texto), 4, fa)
    }

    #[test]
    fn arco_sentido_t_com_t2_menor_da_volta() {
        // De 360 a 270 graus com SenseAgreement .T.: anti-horário, varre 270 graus (360 -> 630).
        let texto = "#1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
            #3=IFCCIRCLE(#2,10.);\n\
            #4=IFCTRIMMEDCURVE(#3,(IFCPARAMETERVALUE(360.)),(IFCPARAMETERVALUE(270.)),.T.,.PARAMETER.);\n";
        let pontos = pontos_do_arco(texto, PI / 180.0).expect("arco");
        assert_eq!(pontos.len(), 28, "27 cordas de 10 graus");
        let (ini, fim) = (pontos.first().copied(), pontos.last().copied());
        let ini = ini.expect("ponto inicial");
        let fim = fim.expect("ponto final");
        assert!(
            (ini.x - 10.0).abs() <= tol::ANGULO && ini.y.abs() <= tol::ANGULO,
            "{ini:?}"
        );
        assert!(
            fim.x.abs() <= tol::ANGULO && (fim.y + 10.0).abs() <= tol::ANGULO,
            "{fim:?}"
        );
    }

    #[test]
    fn arco_sentido_f_com_t2_maior_da_volta() {
        // De 90 a 180 graus com SenseAgreement .F.: horário, varre 270 graus (90 -> -180).
        let texto = "#1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
            #3=IFCCIRCLE(#2,10.);\n\
            #4=IFCTRIMMEDCURVE(#3,(IFCPARAMETERVALUE(90.)),(IFCPARAMETERVALUE(180.)),.F.,.PARAMETER.);\n";
        let pontos = pontos_do_arco(texto, PI / 180.0).expect("arco");
        assert_eq!(pontos.len(), 28);
        let ini = pontos.first().copied().expect("ponto inicial");
        let fim = pontos.last().copied().expect("ponto final");
        assert!(
            ini.x.abs() <= tol::ANGULO && (ini.y - 10.0).abs() <= tol::ANGULO,
            "{ini:?}"
        );
        assert!(
            (fim.x + 10.0).abs() <= tol::ANGULO && fim.y.abs() <= tol::ANGULO,
            "{fim:?}"
        );
    }

    #[test]
    fn arco_de_volta_cheia_tem_37_pontos_e_fecha() {
        // t1 = t2 com .T.: a volta inteira (2 pi), 36 cordas.
        let texto = "#1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
            #3=IFCCIRCLE(#2,10.);\n\
            #4=IFCTRIMMEDCURVE(#3,(IFCPARAMETERVALUE(270.)),(IFCPARAMETERVALUE(270.)),.T.,.PARAMETER.);\n";
        let pontos = pontos_do_arco(texto, PI / 180.0).expect("volta cheia");
        assert_eq!(pontos.len(), 37);
        let ini = pontos.first().copied().expect("ponto inicial");
        let fim = pontos.last().copied().expect("ponto final");
        assert!(ini.menos(fim).comprimento() <= tol::COMPRIMENTO);
    }

    #[test]
    fn arco_com_ref_direction_girada() {
        // RefDirection (0,1,0): X = (0,1,0) e Y = Z x X = (-1,0,0). Trim de 0 a 90 graus, .T.
        // Início em (0, R) e fim em (-R, 0), com R = 10.
        let texto = "#1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCDIRECTION((0.,1.,0.));\n\
            #3=IFCAXIS2PLACEMENT3D(#1,$,#2);\n#4=IFCCIRCLE(#3,10.);\n\
            #5=IFCTRIMMEDCURVE(#4,(IFCPARAMETERVALUE(0.)),(IFCPARAMETERVALUE(90.)),.T.,.PARAMETER.);\n";
        let pontos = pontos_arco(&entidades(texto), 5, PI / 180.0).expect("arco girado");
        let ini = pontos.first().copied().expect("ponto inicial");
        let fim = pontos.last().copied().expect("ponto final");
        assert!(
            ini.x.abs() <= tol::ANGULO && (ini.y - 10.0).abs() <= tol::ANGULO,
            "{ini:?}"
        );
        assert!(
            (fim.x + 10.0).abs() <= tol::ANGULO && fim.y.abs() <= tol::ANGULO,
            "{fim:?}"
        );
    }

    #[test]
    fn folga_de_ponto_flutuante_nao_cria_corda_extra() {
        // 0 a 150 graus com PI/180: a razão (varredura / PASSO) dá 15,000000000000002. Sem a
        // folga tol::ANGULO seriam 16 cordas (17 pontos); com ela, 15 cordas (16 pontos).
        let texto = "#1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
            #3=IFCCIRCLE(#2,10.);\n\
            #4=IFCTRIMMEDCURVE(#3,(IFCPARAMETERVALUE(0.)),(IFCPARAMETERVALUE(150.)),.T.,.PARAMETER.);\n";
        let pontos = pontos_do_arco(texto, PI / 180.0).expect("arco de 150 graus");
        assert_eq!(pontos.len(), 16);
    }

    #[test]
    fn cordas_de_um_quarto_de_volta_com_fator_do_revit() {
        // 0 a 90 graus com o fator do Revit (graus em radianos): 9 cordas de 10 graus, 10 pontos.
        let texto = "#1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
            #3=IFCCIRCLE(#2,10.);\n\
            #4=IFCTRIMMEDCURVE(#3,(IFCPARAMETERVALUE(0.)),(IFCPARAMETERVALUE(90.)),.T.,.PARAMETER.);\n";
        let pontos = pontos_do_arco(texto, 0.017_453_292_519_943_278).expect("quarto de volta");
        assert_eq!(pontos.len(), 10);
    }

    #[test]
    fn arco_sentido_f_com_t1_igual_a_t2_da_volta_cheia_horaria() {
        // t1 = t2 = 270 com .F.: volta inteira no sentido horário (-2 pi), 36 cordas, 37 pontos.
        // O 2º ponto fica em t1 - 10 graus (260 graus), com R = 10.
        let texto = "#1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
            #3=IFCCIRCLE(#2,10.);\n\
            #4=IFCTRIMMEDCURVE(#3,(IFCPARAMETERVALUE(270.)),(IFCPARAMETERVALUE(270.)),.F.,.PARAMETER.);\n";
        let pontos = pontos_do_arco(texto, PI / 180.0).expect("volta cheia horária");
        assert_eq!(pontos.len(), 37);
        let segundo = pontos.get(1).copied().expect("segundo ponto");
        let (seno, cosseno) = (260.0_f64.to_radians().sin(), 260.0_f64.to_radians().cos());
        assert!(
            (segundo.x - 10.0 * cosseno).abs() <= tol::ANGULO
                && (segundo.y - 10.0 * seno).abs() <= tol::ANGULO,
            "{segundo:?}"
        );
    }
}

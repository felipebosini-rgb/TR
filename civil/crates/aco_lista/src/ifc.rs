//! Leitor STEP/IFC puro em `std` para `IFCREINFORCINGBAR` e propriedades `ISOCD3766`.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use aco_catalogo::{Aco, Bitola, excede_comprimento_padrao};

use crate::{ErroLista, ListaDeFerros, PosicaoLista, normalizar_formato};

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
        let chave = ChaveGrupo {
            aco,
            bitola,
            formato: shape_code.clone(),
            c_unt_cm: len_cm_int,
        };
        if let Some(g) = grupos.get_mut(&chave) {
            g.quantidade = g.quantidade.saturating_add(qty);
        } else {
            grupos.insert(
                chave,
                GrupoAcumulado {
                    aco,
                    bitola,
                    formato: shape_code,
                    parametros: shape_params,
                    c_unt_cm: len_cm_int,
                    quantidade: qty,
                },
            );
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
        })
        .collect();

    Ok(ListaDeFerros { posicoes, avisos })
}

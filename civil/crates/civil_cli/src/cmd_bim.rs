//! Subcomando `trsul-civil bim`: lê projeto JSON, calcula quantitativos, exporta IFC e
//! imprime resumo em texto ou JSON.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use civil_bim::{
    ElementoBim, MaterialConcreto, ProjetoBim, ResumoProjetoBim, VersaoIfc, exportar_ifc,
    resumir_projeto,
};

use crate::comum::{Corpo, ErroCli, ler_texto};
use crate::formato::{CASAS_METRICAS, fixo};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FormatoResumo {
    Texto,
    Json,
}

struct OpcoesBim<'a> {
    entrada: &'a str,
    ifc: &'a str,
    versao: VersaoIfc,
    resumo: FormatoResumo,
}

/// Executa o subcomando `trsul-civil bim`.
pub fn bim(args: &[String]) -> Result<Corpo, ErroCli> {
    let opcoes = parse_opcoes(args)?;
    let texto_json = ler_texto(Path::new(opcoes.entrada), "projeto BIM")?;
    let projeto = parse_projeto_bim(&texto_json)?;
    let resumo = resumir_projeto(&projeto.elementos).map_err(|e| ErroCli::dados(e.to_string()))?;
    let conteudo_ifc =
        exportar_ifc(&projeto, opcoes.versao).map_err(|e| ErroCli::dados(e.to_string()))?;

    let caminho_ifc = Path::new(opcoes.ifc);
    if let Some(pai) = caminho_ifc.parent()
        && !pai.as_os_str().is_empty()
    {
        fs::create_dir_all(pai).map_err(|e| {
            ErroCli::dados(format!(
                "não foi possível criar diretório de saída «{}»: {e}",
                pai.display()
            ))
        })?;
    }
    fs::write(caminho_ifc, &conteudo_ifc).map_err(|e| {
        ErroCli::dados(format!(
            "não foi possível gravar IFC em «{}»: {e}",
            caminho_ifc.display()
        ))
    })?;

    let saida = match opcoes.resumo {
        FormatoResumo::Texto => formatar_resumo_texto(&projeto, &resumo, opcoes.versao, opcoes.ifc),
        FormatoResumo::Json => formatar_resumo_json(&projeto, &resumo, opcoes.versao, opcoes.ifc),
    };
    Ok(Corpo {
        csv: saida,
        avisos: Vec::new(),
    })
}

fn parse_opcoes(args: &[String]) -> Result<OpcoesBim<'_>, ErroCli> {
    let mut entrada: Option<&str> = None;
    let mut ifc: Option<&str> = None;
    let mut versao = VersaoIfc::Ifc4;
    let mut resumo = FormatoResumo::Texto;

    let mut i = 0;
    while i < args.len() {
        let Some(flag) = args.get(i).map(String::as_str) else {
            break;
        };
        let Some(valor) = args.get(i + 1).map(String::as_str) else {
            return Err(ErroCli::uso(format!("faltou o valor para `{flag}`")));
        };
        match flag {
            "--entrada" => {
                if entrada.is_some() {
                    return Err(ErroCli::uso("flag `--entrada` repetida"));
                }
                entrada = Some(valor);
            }
            "--ifc" => {
                if ifc.is_some() {
                    return Err(ErroCli::uso("flag `--ifc` repetida"));
                }
                ifc = Some(valor);
            }
            "--versao" => {
                versao = match valor.to_ascii_lowercase().as_str() {
                    "ifc4" => VersaoIfc::Ifc4,
                    "ifc2x3" => VersaoIfc::Ifc2x3,
                    outro => {
                        return Err(ErroCli::uso(format!(
                            "versão IFC inválida `{outro}` (use `ifc4` ou `ifc2x3`)"
                        )));
                    }
                };
            }
            "--resumo" => {
                resumo = match valor.to_ascii_lowercase().as_str() {
                    "texto" => FormatoResumo::Texto,
                    "json" => FormatoResumo::Json,
                    outro => {
                        return Err(ErroCli::uso(format!(
                            "formato de resumo inválido `{outro}` (use `json` ou `texto`)"
                        )));
                    }
                };
            }
            outro => {
                return Err(ErroCli::uso(format!(
                    "opção desconhecida em `bim`: `{outro}`"
                )));
            }
        }
        i += 2;
    }

    let entrada = entrada.ok_or_else(|| ErroCli::uso("faltou `--entrada <projeto.json>`"))?;
    let ifc = ifc.ok_or_else(|| ErroCli::uso("faltou `--ifc <saida.ifc>`"))?;
    Ok(OpcoesBim {
        entrada,
        ifc,
        versao,
        resumo,
    })
}

fn formatar_resumo_texto(
    projeto: &ProjetoBim,
    resumo: &ResumoProjetoBim,
    versao: VersaoIfc,
    caminho_ifc: &str,
) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "Projeto BIM: {}", projeto.nome);
    let _ = writeln!(s, "Esquema IFC: {} ({caminho_ifc})", versao.schema());
    let _ = writeln!(s, "Elementos: {}", resumo.total_elementos);
    let _ = writeln!(
        s,
        "Volume total: {} m³",
        fixo(resumo.volume_total_m3, CASAS_METRICAS)
    );
    let _ = writeln!(
        s,
        "Área de fôrma total: {} m²",
        fixo(resumo.area_forma_total_m2, CASAS_METRICAS)
    );
    let _ = writeln!(
        s,
        "Peso próprio total: {} kN ({} t)",
        fixo(resumo.peso_total_kn, CASAS_METRICAS),
        fixo(resumo.peso_total_ton, CASAS_METRICAS)
    );
    let _ = writeln!(s, "Por tipo:");
    for (tipo, tot) in &resumo.por_tipo {
        let _ = writeln!(
            s,
            "  - {}: {} un | {} m³ | fôrma {} m² | {} kN",
            tipo.rotulo(),
            tot.quantidade,
            fixo(tot.volume_m3, CASAS_METRICAS),
            fixo(tot.area_forma_m2, CASAS_METRICAS),
            fixo(tot.peso_kn, CASAS_METRICAS)
        );
    }
    let _ = writeln!(s, "Por pavimento:");
    for (pav, tot) in &resumo.por_pavimento {
        let _ = writeln!(
            s,
            "  - {}: {} un | {} m³ | fôrma {} m² | {} kN",
            pav,
            tot.quantidade,
            fixo(tot.volume_m3, CASAS_METRICAS),
            fixo(tot.area_forma_m2, CASAS_METRICAS),
            fixo(tot.peso_kn, CASAS_METRICAS)
        );
    }
    s
}

fn formatar_resumo_json(
    projeto: &ProjetoBim,
    resumo: &ResumoProjetoBim,
    versao: VersaoIfc,
    caminho_ifc: &str,
) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "{{");
    let _ = writeln!(s, "  \"projeto\": \"{}\",", escapar_json(&projeto.nome));
    let _ = writeln!(s, "  \"versao_ifc\": \"{}\",", versao.schema());
    let _ = writeln!(s, "  \"arquivo_ifc\": \"{}\",", escapar_json(caminho_ifc));
    let _ = writeln!(s, "  \"total_elementos\": {},", resumo.total_elementos);
    let _ = writeln!(s, "  \"volume_total_m3\": {:.6},", resumo.volume_total_m3);
    let _ = writeln!(
        s,
        "  \"area_forma_total_m2\": {:.6},",
        resumo.area_forma_total_m2
    );
    let _ = writeln!(s, "  \"peso_total_kn\": {:.6},", resumo.peso_total_kn);
    let _ = writeln!(s, "  \"peso_total_ton\": {:.6},", resumo.peso_total_ton);

    let _ = writeln!(s, "  \"por_tipo\": {{");
    for (idx, (tipo, tot)) in resumo.por_tipo.iter().enumerate() {
        let virg = if idx + 1 < resumo.por_tipo.len() {
            ","
        } else {
            ""
        };
        let _ = writeln!(
            s,
            "    \"{}\": {{\"quantidade\": {}, \"volume_m3\": {:.6}, \"area_forma_m2\": {:.6}, \"peso_kn\": {:.6}, \"peso_ton\": {:.6}}}{virg}",
            escapar_json(tipo.rotulo()),
            tot.quantidade,
            tot.volume_m3,
            tot.area_forma_m2,
            tot.peso_kn,
            tot.peso_ton
        );
    }
    let _ = writeln!(s, "  }},");

    let _ = writeln!(s, "  \"por_pavimento\": {{");
    for (idx, (pav, tot)) in resumo.por_pavimento.iter().enumerate() {
        let virg = if idx + 1 < resumo.por_pavimento.len() {
            ","
        } else {
            ""
        };
        let _ = writeln!(
            s,
            "    \"{}\": {{\"quantidade\": {}, \"volume_m3\": {:.6}, \"area_forma_m2\": {:.6}, \"peso_kn\": {:.6}, \"peso_ton\": {:.6}}}{virg}",
            escapar_json(pav),
            tot.quantidade,
            tot.volume_m3,
            tot.area_forma_m2,
            tot.peso_kn,
            tot.peso_ton
        );
    }
    let _ = writeln!(s, "  }}");
    let _ = writeln!(s, "}}");
    s
}

fn escapar_json(texto: &str) -> String {
    let mut out = String::with_capacity(texto.len());
    for ch in texto.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

// --------------------------------------------------------------------------
// Parser JSON em std puro
// --------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum JsonValor {
    Objeto(BTreeMap<String, JsonValor>),
    Lista(Vec<JsonValor>),
    Texto(String),
    Numero(f64),
    Booleano,
    Nulo,
}

struct ParserJson<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> ParserJson<'a> {
    fn novo(entrada: &'a str) -> Self {
        Self {
            bytes: entrada.as_bytes(),
            pos: 0,
        }
    }

    fn pular_espacos(&mut self) {
        while let Some(&b) = self.bytes.get(self.pos) {
            if b.is_ascii_whitespace() {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn parse_raiz(&mut self) -> Result<JsonValor, ErroCli> {
        let v = self.parse_valor()?;
        self.pular_espacos();
        if self.pos != self.bytes.len() {
            return Err(ErroCli::dados(format!(
                "JSON inválido: conteúdo inesperado na posição {}",
                self.pos
            )));
        }
        Ok(v)
    }

    fn parse_valor(&mut self) -> Result<JsonValor, ErroCli> {
        self.pular_espacos();
        let Some(&b) = self.bytes.get(self.pos) else {
            return Err(ErroCli::dados("JSON truncado"));
        };
        match b {
            b'{' => self.parse_objeto(),
            b'[' => self.parse_lista(),
            b'"' => Ok(JsonValor::Texto(self.parse_string()?)),
            b't' => self.esperar_literal(b"true", JsonValor::Booleano),
            b'f' => self.esperar_literal(b"false", JsonValor::Booleano),
            b'n' => self.esperar_literal(b"null", JsonValor::Nulo),
            b'-' | b'0'..=b'9' => self.parse_numero(),
            outro => Err(ErroCli::dados(format!(
                "caractere JSON inesperado `{}` na posição {}",
                char::from(outro),
                self.pos
            ))),
        }
    }

    fn esperar_literal(&mut self, lit: &[u8], valor: JsonValor) -> Result<JsonValor, ErroCli> {
        let fim = self.pos + lit.len();
        if self.bytes.get(self.pos..fim) == Some(lit) {
            self.pos = fim;
            Ok(valor)
        } else {
            Err(ErroCli::dados(format!(
                "literal JSON inválido na posição {}",
                self.pos
            )))
        }
    }

    fn parse_string(&mut self) -> Result<String, ErroCli> {
        if self.bytes.get(self.pos) != Some(&b'"') {
            return Err(ErroCli::dados("esperava aspas em string JSON"));
        }
        self.pos += 1;
        let mut out = String::new();
        while let Some(&b) = self.bytes.get(self.pos) {
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b == b'\\' {
                self.pos += 1;
                let Some(&esc) = self.bytes.get(self.pos) else {
                    return Err(ErroCli::dados("escape JSON incompleto"));
                };
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'u' => {
                        let Some(hex_bytes) = self.bytes.get(self.pos..self.pos + 4) else {
                            return Err(ErroCli::dados("escape unicode \\uXXXX incompleto"));
                        };
                        let hex = std::str::from_utf8(hex_bytes)
                            .map_err(|_| ErroCli::dados("escape unicode inválido"))?;
                        let code = u32::from_str_radix(hex, 16)
                            .map_err(|_| ErroCli::dados("escape unicode inválido"))?;
                        let ch = char::from_u32(code)
                            .ok_or_else(|| ErroCli::dados("ponto de código unicode inválido"))?;
                        out.push(ch);
                        self.pos += 4;
                    }
                    _ => return Err(ErroCli::dados("sequência de escape JSON desconhecida")),
                }
            } else if b < 0x80 {
                out.push(char::from(b));
                self.pos += 1;
            } else {
                let resto = std::str::from_utf8(self.bytes.get(self.pos..).unwrap_or_default())
                    .map_err(|_| ErroCli::dados("UTF-8 inválido no JSON"))?;
                let Some(ch) = resto.chars().next() else {
                    return Err(ErroCli::dados("UTF-8 inválido no JSON"));
                };
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        Err(ErroCli::dados("string JSON não fechada"))
    }

    fn parse_numero(&mut self) -> Result<JsonValor, ErroCli> {
        let ini = self.pos;
        while let Some(&b) = self.bytes.get(self.pos) {
            if matches!(b, b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E') {
                self.pos += 1;
            } else {
                break;
            }
        }
        let trecho = std::str::from_utf8(self.bytes.get(ini..self.pos).unwrap_or_default())
            .map_err(|_| ErroCli::dados("número JSON inválido"))?;
        let num: f64 = trecho
            .parse()
            .map_err(|_| ErroCli::dados(format!("número JSON inválido: `{trecho}`")))?;
        if !num.is_finite() {
            return Err(ErroCli::dados("número não finito no JSON"));
        }
        Ok(JsonValor::Numero(num))
    }

    fn parse_lista(&mut self) -> Result<JsonValor, ErroCli> {
        self.pos += 1;
        let mut itens = Vec::new();
        self.pular_espacos();
        if self.bytes.get(self.pos) == Some(&b']') {
            self.pos += 1;
            return Ok(JsonValor::Lista(itens));
        }
        loop {
            itens.push(self.parse_valor()?);
            self.pular_espacos();
            match self.bytes.get(self.pos) {
                Some(&b',') => self.pos += 1,
                Some(&b']') => {
                    self.pos += 1;
                    return Ok(JsonValor::Lista(itens));
                }
                _ => return Err(ErroCli::dados("esperava `,` ou `]` em lista JSON")),
            }
        }
    }

    fn parse_objeto(&mut self) -> Result<JsonValor, ErroCli> {
        self.pos += 1;
        let mut mapa = BTreeMap::new();
        self.pular_espacos();
        if self.bytes.get(self.pos) == Some(&b'}') {
            self.pos += 1;
            return Ok(JsonValor::Objeto(mapa));
        }
        loop {
            self.pular_espacos();
            let chave = self.parse_string()?;
            self.pular_espacos();
            if self.bytes.get(self.pos) != Some(&b':') {
                return Err(ErroCli::dados("esperava `:` após chave em objeto JSON"));
            }
            self.pos += 1;
            let valor = self.parse_valor()?;
            mapa.insert(chave, valor);
            self.pular_espacos();
            match self.bytes.get(self.pos) {
                Some(&b',') => self.pos += 1,
                Some(&b'}') => {
                    self.pos += 1;
                    return Ok(JsonValor::Objeto(mapa));
                }
                _ => return Err(ErroCli::dados("esperava `,` ou `}` em objeto JSON")),
            }
        }
    }
}

fn parse_projeto_bim(entrada: &str) -> Result<ProjetoBim, ErroCli> {
    let raiz = ParserJson::novo(entrada).parse_raiz()?;
    let obj = como_objeto(&raiz, "raiz do projeto")?;
    let nome = texto_opcional(obj, "nome").unwrap_or_else(|| "Projeto BIM TRSul".to_owned());
    let autor = texto_opcional(obj, "autor").unwrap_or_else(|| "TRSul Civil".to_owned());
    let organizacao = texto_opcional(obj, "organizacao").unwrap_or_else(|| "TRSul".to_owned());
    let lista = campo_lista(obj, "elementos")?;
    let mut elementos = Vec::with_capacity(lista.len());
    for (idx, item) in lista.iter().enumerate() {
        let el_obj = como_objeto(item, &format!("elementos[{idx}]"))?;
        elementos.push(parse_elemento(el_obj, idx)?);
    }
    Ok(ProjetoBim {
        nome,
        autor,
        organizacao,
        elementos,
    })
}

fn parse_elemento(obj: &BTreeMap<String, JsonValor>, idx: usize) -> Result<ElementoBim, ErroCli> {
    let tipo = campo_texto(obj, "tipo")?;
    let id = campo_texto(obj, "id")?;
    let pavimento = campo_texto(obj, "pavimento")?;
    let material = parse_material(obj)?;

    match tipo.as_str() {
        "pilar_retangular" | "PilarRetangular" => Ok(ElementoBim::PilarRetangular {
            id,
            pavimento,
            base: campo_ponto3(obj, "base")?,
            largura: campo_numero(obj, "largura")?,
            profundidade: campo_numero(obj, "profundidade")?,
            altura: campo_numero(obj, "altura")?,
            rotacao_rad: numero_opcional(obj, "rotacao_rad")?.unwrap_or(0.0),
            material,
        }),
        "pilar_circular" | "PilarCircular" => Ok(ElementoBim::PilarCircular {
            id,
            pavimento,
            base: campo_ponto3(obj, "base")?,
            diametro: campo_numero(obj, "diametro")?,
            altura: campo_numero(obj, "altura")?,
            material,
        }),
        "viga_retangular" | "VigaRetangular" => Ok(ElementoBim::VigaRetangular {
            id,
            pavimento,
            inicio: campo_ponto3(obj, "inicio")?,
            fim: campo_ponto3(obj, "fim")?,
            largura: campo_numero(obj, "largura")?,
            altura: campo_numero(obj, "altura")?,
            material,
        }),
        "viga_t" | "VigaT" => Ok(ElementoBim::VigaT {
            id,
            pavimento,
            inicio: campo_ponto3(obj, "inicio")?,
            fim: campo_ponto3(obj, "fim")?,
            largura_mesa: campo_numero(obj, "largura_mesa")?,
            espessura_mesa: campo_numero(obj, "espessura_mesa")?,
            largura_alma: campo_numero(obj, "largura_alma")?,
            altura_total: campo_numero(obj, "altura_total")?,
            material,
        }),
        "laje_macica" | "LajeMacica" => {
            let contorno_raw = campo_lista(obj, "contorno_xy")?;
            let mut contorno_xy = Vec::with_capacity(contorno_raw.len());
            for (i, pt) in contorno_raw.iter().enumerate() {
                contorno_xy.push(como_ponto2(pt, &format!("contorno_xy[{i}]"))?);
            }
            Ok(ElementoBim::LajeMacica {
                id,
                pavimento,
                contorno_xy,
                cota_topo: campo_numero(obj, "cota_topo")?,
                espessura: campo_numero(obj, "espessura")?,
                material,
            })
        }
        "sapata_isolada" | "SapataIsolada" => Ok(ElementoBim::SapataIsolada {
            id,
            pavimento,
            centro_base: campo_ponto3(obj, "centro_base")?,
            largura_x: campo_numero(obj, "largura_x")?,
            largura_y: campo_numero(obj, "largura_y")?,
            altura_base: campo_numero(obj, "altura_base")?,
            altura_pescoco: campo_numero(obj, "altura_pescoco")?,
            topo_x: campo_numero(obj, "topo_x")?,
            topo_y: campo_numero(obj, "topo_y")?,
            material,
        }),
        "muro_arrimo" | "MuroArrimo" => Ok(ElementoBim::MuroArrimo {
            id,
            pavimento,
            inicio: campo_ponto3(obj, "inicio")?,
            fim: campo_ponto3(obj, "fim")?,
            espessura_base: campo_numero(obj, "espessura_base")?,
            espessura_topo: campo_numero(obj, "espessura_topo")?,
            altura: campo_numero(obj, "altura")?,
            largura_sapata: campo_numero(obj, "largura_sapata")?,
            espessura_sapata: campo_numero(obj, "espessura_sapata")?,
            material,
        }),
        "bueiro_celular" | "BueiroCelular" => {
            let cel_num = campo_numero(obj, "celulas")?;
            if cel_num < 1.0 || cel_num.fract() > 0.0 || cel_num > f64::from(u32::MAX) {
                return Err(ErroCli::dados(format!(
                    "elementos[{idx}].celulas deve ser inteiro >= 1"
                )));
            }
            Ok(ElementoBim::BueiroCelular {
                id,
                pavimento,
                inicio: campo_ponto3(obj, "inicio")?,
                fim: campo_ponto3(obj, "fim")?,
                celulas: cel_num as u32,
                largura_interna: campo_numero(obj, "largura_interna")?,
                altura_interna: campo_numero(obj, "altura_interna")?,
                espessura_parede: campo_numero(obj, "espessura_parede")?,
                espessura_laje: campo_numero(obj, "espessura_laje")?,
                material,
            })
        }
        outro => Err(ErroCli::dados(format!(
            "tipo de elemento BIM desconhecido em elementos[{idx}]: `{outro}`"
        ))),
    }
}

fn parse_material(obj: &BTreeMap<String, JsonValor>) -> Result<MaterialConcreto, ErroCli> {
    let Some(val) = obj.get("material") else {
        return Ok(MaterialConcreto::padrao());
    };
    if matches!(val, JsonValor::Nulo) {
        return Ok(MaterialConcreto::padrao());
    }
    let m = como_objeto(val, "material")?;
    let padrao = MaterialConcreto::padrao();
    Ok(MaterialConcreto {
        nome: texto_opcional(m, "nome").unwrap_or(padrao.nome),
        fck_mpa: numero_opcional(m, "fck_mpa")?.unwrap_or(padrao.fck_mpa),
        densidade_kn_m3: numero_opcional(m, "densidade_kn_m3")?.unwrap_or(padrao.densidade_kn_m3),
    })
}

fn como_objeto<'a>(
    v: &'a JsonValor,
    ctx: &str,
) -> Result<&'a BTreeMap<String, JsonValor>, ErroCli> {
    match v {
        JsonValor::Objeto(m) => Ok(m),
        _ => Err(ErroCli::dados(format!("esperava objeto JSON em `{ctx}`"))),
    }
}

fn texto_opcional(obj: &BTreeMap<String, JsonValor>, campo: &str) -> Option<String> {
    match obj.get(campo) {
        Some(JsonValor::Texto(s)) => Some(s.clone()),
        _ => None,
    }
}

fn campo_texto(obj: &BTreeMap<String, JsonValor>, campo: &str) -> Result<String, ErroCli> {
    match obj.get(campo) {
        Some(JsonValor::Texto(s)) => Ok(s.clone()),
        _ => Err(ErroCli::dados(format!(
            "campo de texto obrigatório ausente ou inválido: `{campo}`"
        ))),
    }
}

fn campo_numero(obj: &BTreeMap<String, JsonValor>, campo: &str) -> Result<f64, ErroCli> {
    match obj.get(campo) {
        Some(JsonValor::Numero(n)) => Ok(*n),
        _ => Err(ErroCli::dados(format!(
            "campo numérico obrigatório ausente ou inválido: `{campo}`"
        ))),
    }
}

fn numero_opcional(obj: &BTreeMap<String, JsonValor>, campo: &str) -> Result<Option<f64>, ErroCli> {
    match obj.get(campo) {
        None | Some(JsonValor::Nulo) => Ok(None),
        Some(JsonValor::Numero(n)) => Ok(Some(*n)),
        _ => Err(ErroCli::dados(format!("campo `{campo}` deve ser numérico"))),
    }
}

fn campo_lista<'a>(
    obj: &'a BTreeMap<String, JsonValor>,
    campo: &str,
) -> Result<&'a [JsonValor], ErroCli> {
    match obj.get(campo) {
        Some(JsonValor::Lista(l)) => Ok(l),
        _ => Err(ErroCli::dados(format!(
            "campo de lista obrigatório ausente ou inválido: `{campo}`"
        ))),
    }
}

fn campo_ponto3(obj: &BTreeMap<String, JsonValor>, campo: &str) -> Result<[f64; 3], ErroCli> {
    let l = campo_lista(obj, campo)?;
    let (Some(JsonValor::Numero(x)), Some(JsonValor::Numero(y)), Some(JsonValor::Numero(z))) =
        (l.first(), l.get(1), l.get(2))
    else {
        return Err(ErroCli::dados(format!(
            "campo `{campo}` deve ser lista com 3 números"
        )));
    };
    if l.len() != 3 {
        return Err(ErroCli::dados(format!(
            "campo `{campo}` deve ter exatamente 3 coordenadas"
        )));
    }
    Ok([*x, *y, *z])
}

fn como_ponto2(v: &JsonValor, ctx: &str) -> Result<[f64; 2], ErroCli> {
    let JsonValor::Lista(l) = v else {
        return Err(ErroCli::dados(format!("`{ctx}` deve ser lista [x, y]")));
    };
    let (Some(JsonValor::Numero(x)), Some(JsonValor::Numero(y))) = (l.first(), l.get(1)) else {
        return Err(ErroCli::dados(format!("`{ctx}` deve ter 2 números")));
    };
    if l.len() != 2 {
        return Err(ErroCli::dados(format!(
            "`{ctx}` deve ter exatamente 2 números"
        )));
    }
    Ok([*x, *y])
}

#[cfg(test)]
mod testes {
    use std::time::{SystemTime, UNIX_EPOCH};

    use crate::executar;

    #[test]
    fn cli_bim_gera_ifc_e_resumo_json_e_texto() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("trsul_cli_bim_{nanos}"));
        assert!(std::fs::create_dir_all(&dir).is_ok());

        let entrada = dir.join("projeto.json");
        let saida_ifc4 = dir.join("modelo_ifc4.ifc");
        let saida_ifc2 = dir.join("modelo_ifc2x3.ifc");

        let json = r#"{
            "nome": "Casa de Força PCH",
            "autor": "Equipe Civil",
            "organizacao": "TRSul",
            "elementos": [
                {
                    "tipo": "pilar_retangular",
                    "id": "P1",
                    "pavimento": "Térreo",
                    "base": [0.0, 0.0, 0.0],
                    "largura": 0.4,
                    "profundidade": 0.5,
                    "altura": 3.0,
                    "rotacao_rad": 0.0,
                    "material": {"nome": "C35", "fck_mpa": 35.0, "densidade_kn_m3": 25.0}
                },
                {
                    "tipo": "bueiro_celular",
                    "id": "BC1",
                    "pavimento": "Fundação",
                    "inicio": [0.0, 5.0, -2.0],
                    "fim": [10.0, 5.0, -2.0],
                    "celulas": 1,
                    "largura_interna": 2.0,
                    "altura_interna": 1.5,
                    "espessura_parede": 0.25,
                    "espessura_laje": 0.25
                }
            ]
        }"#;
        assert!(std::fs::write(&entrada, json).is_ok());

        let args_json = vec![
            "bim".to_owned(),
            "--entrada".to_owned(),
            entrada.display().to_string(),
            "--ifc".to_owned(),
            saida_ifc4.display().to_string(),
            "--versao".to_owned(),
            "ifc4".to_owned(),
            "--resumo".to_owned(),
            "json".to_owned(),
        ];
        let res_json = executar(&args_json);
        assert_eq!(res_json.codigo, 0, "stderr: {}", res_json.stderr);
        assert!(res_json.stdout.contains("\"total_elementos\": 2"));
        assert!(res_json.stdout.contains("\"versao_ifc\": \"IFC4\""));
        let ifc4_txt = std::fs::read_to_string(&saida_ifc4).unwrap_or_default();
        assert!(ifc4_txt.contains("FILE_SCHEMA(('IFC4'));"));
        assert!(ifc4_txt.contains("IFCCIVILELEMENT("));

        let args_txt = vec![
            "bim".to_owned(),
            "--entrada".to_owned(),
            entrada.display().to_string(),
            "--ifc".to_owned(),
            saida_ifc2.display().to_string(),
            "--versao".to_owned(),
            "ifc2x3".to_owned(),
            "--resumo".to_owned(),
            "texto".to_owned(),
        ];
        let res_txt = executar(&args_txt);
        assert_eq!(res_txt.codigo, 0, "stderr: {}", res_txt.stderr);
        assert!(res_txt.stdout.contains("Projeto BIM: Casa de Força PCH"));
        assert!(res_txt.stdout.contains("Elementos: 2"));
        let ifc2_txt = std::fs::read_to_string(&saida_ifc2).unwrap_or_default();
        assert!(ifc2_txt.contains("FILE_SCHEMA(('IFC2X3'));"));
        assert!(ifc2_txt.contains("IFCBUILDINGELEMENTPROXY("));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cli_bim_rejeita_uso_errado() {
        let res = executar(&[
            "bim".to_owned(),
            "--entrada".to_owned(),
            "a.json".to_owned(),
        ]);
        assert_eq!(res.codigo, 2);
        assert!(res.stderr.contains("erro:"));
    }
}

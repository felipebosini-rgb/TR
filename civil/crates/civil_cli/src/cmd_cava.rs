//! Comando `cava`: calcula cava por contorno, volumes (solo/rocha/acima do terreno/regularização),
//! conferência independente por fatias paralelas, colagem no terreno e exportação CSV/LandXML.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use civil_base::{
    ErroCivil, Grandeza, Invalida, Material, Origem, Ponto2, Ponto3, Talude, TipoTalude, tol,
};
use civil_landxml::{Carimbo, Exportacao, SuperficieExportada, escrever};
use civil_secao::{
    ANGULO_LEQUE_MAXIMO, ANGULO_LEQUE_PADRAO, AvisoCava, Bermas, CavaCalculada, ErroNaCava,
    FLECHA_PADRAO, PASSO_PADRAO, ParametrosCava, ParametrosLado, Patamar, calcular_cava,
};
use civil_superficie::{AvisosColagem, Polilinha2, Superficie, Tin, colar};
use civil_volume::{AvisoVolumeCava, RelatorioCava, volume_da_cava};

use crate::cmd_exportar::avisos_da_colagem;
use crate::comum::{Corpo, ErroCli, ler_texto};
use crate::formato::{CASAS_METRICAS, celula, fixo, fixo_opcional, ler_numero};

/// Passo padrão (em metros) da conferência independente por fatias paralelas.
pub const PASSO_CONFERENCIA_PADRAO: f64 = 2.0;

/// Fonte do terreno ou da rocha na definição da cava.
#[derive(Debug, Clone)]
pub enum FonteSuperficieCava {
    /// Superfície lida de um arquivo LandXML pelo nome.
    LandXml {
        /// Caminho do arquivo LandXML.
        arquivo: PathBuf,
        /// Nome da superfície no LandXML.
        nome: String,
    },
    /// Plano horizontal de cota constante.
    Plano {
        /// Cota em metros.
        cota: f64,
    },
    /// Superfície TIN nativa do desenho, pelo nome. Só se resolve dentro do CAD (`TRS_CAVA`).
    Desenho {
        /// Nome da superfície no desenho.
        nome: String,
    },
}

/// Corte gravado com a cava (esquema 2): nome, linha de origem no desenho e vértices.
#[derive(Debug, Clone)]
pub struct CorteDaCava {
    /// Nome do corte, único dentro da cava.
    pub nome: String,
    /// Handle da linha de origem no desenho (hexadecimal maiúsculo), se houver.
    pub linha: Option<String>,
    /// Vértices em `(E, N)`, dois ou mais.
    pub vertices: Vec<Ponto2>,
}

/// Definição completa de uma cava lida de arquivo `.cava` ou XRecord.
#[derive(Debug, Clone)]
pub struct CavaDefinicao {
    /// Esquema do texto lido: `1` (sem a chave `esquema`) ou `2`.
    pub esquema: u8,
    /// Nome da cava (esquema 2); ausente no esquema 1.
    pub nome: Option<String>,
    /// Fonte da superfície do terreno natural.
    pub terreno: FonteSuperficieCava,
    /// Fonte opcional da superfície do topo da rocha.
    pub rocha: Option<FonteSuperficieCava>,
    /// Parâmetros de taludes, bermas, passo, flecha, ângulo do leque e faixa de busca.
    pub parametros: ParametrosCava,
    /// Patamares fechados da cava (vértices em `(E, N)` no sistema do terreno).
    pub patamares: Vec<Patamar>,
    /// Handle da polilinha de cada patamar (mesma ordem de `patamares`), se houver.
    pub polilinhas: Vec<Option<String>>,
    /// Cortes gravados com a cava (esquema 2).
    pub cortes: Vec<CorteDaCava>,
    /// Avisos emitidos durante a leitura.
    pub avisos: Vec<String>,
}

/// Resultado da conferência independente por fatias paralelas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConferenciaFatias {
    /// Passo entre fatias, em metros.
    pub passo_m: f64,
    /// Quantidade de fatias cortadas.
    pub quantidade_fatias: usize,
    /// Volume de corte integrado por semissoma das áreas das fatias, em m³.
    pub volume_fatias_m3: f64,
    /// Diferença relativa `|V_fatias - V_tin| / V_tin`.
    pub diferenca_relativa: f64,
    /// `true` quando `diferenca_relativa > tol::RELATIVA_METODOS`.
    pub excede_tolerancia: bool,
}

/// Resultado completo do cálculo da cava.
#[derive(Debug, Clone)]
pub struct ResultadoCava {
    /// Superfície de escavação, raios e regularizações calculados.
    pub cava: CavaCalculada,
    /// Volumes integrados contra o terreno e a rocha.
    pub relatorio: RelatorioCava,
    /// TIN do terreno utilizada no cálculo.
    pub terreno: Tin,
    /// TIN da rocha utilizada no cálculo, se houver.
    pub rocha: Option<Tin>,
    /// Conferência independente por fatias paralelas.
    pub conferencia: ConferenciaFatias,
    /// Soma dos volumes teóricos de regularização (`area_fundo * regularizacao`), em m³.
    pub regularizacao_total_m3: f64,
    /// Saída formatada em CSV.
    pub csv: String,
    /// Avisos acumulados da leitura, cálculo, volumes e conferência.
    pub avisos: Vec<String>,
}

#[derive(Default)]
struct PatamarRascunho {
    nome: Option<String>,
    cota: Option<f64>,
    regularizacao: Option<f64>,
    polilinha: Option<String>,
    vertices: Vec<Ponto2>,
}

#[derive(Default)]
struct CorteRascunho {
    nome: Option<String>,
    linha: Option<String>,
    vertices: Vec<Ponto2>,
}

/// Mensagem do erro de `fonte = desenho` fora do CAD (a CLI só lê arquivo).
const ERRO_DESENHO_FORA_DO_CAD: &str = "`fonte = desenho` só vale dentro do CAD (TRS_CAVA)";

fn normalizar(texto: &str) -> String {
    texto
        .strip_prefix('\u{feff}')
        .unwrap_or(texto)
        .replace("\r\n", "\n")
}

fn resolver_caminho(pasta: &Path, valor: &str) -> PathBuf {
    let p = Path::new(valor.trim());
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        pasta.join(p)
    }
}

fn ler_num_linha(linha: usize, chave: &str, valor: &str) -> Result<f64, ErroCli> {
    ler_numero(valor)
        .ok_or_else(|| ErroCli::dados(format!("linha {linha}: `{chave}` inválido: «{valor}»")))
}

/// Índice (1-based, sem zero à esquerda) de `patamar.N.*` ou `corte.N.*`.
fn indice_de(linha: usize, num_str: &str, entidade: &str) -> Result<usize, ErroCli> {
    if num_str.starts_with('0') && num_str != "0" {
        return Err(ErroCli::dados(format!(
            "linha {linha}: índice de {entidade} não pode ter zero à esquerda: `{num_str}`"
        )));
    }
    let n: usize = num_str.parse().map_err(|_| {
        ErroCli::dados(format!(
            "linha {linha}: índice de {entidade} inválido: `{num_str}`"
        ))
    })?;
    if n == 0 {
        return Err(ErroCli::dados(format!(
            "linha {linha}: índice de {entidade} começa em 1"
        )));
    }
    Ok(n)
}

/// Handle do desenho: 1 a 16 dígitos hexadecimais, gravado em maiúsculas.
fn ler_handle(linha: usize, chave: &str, valor: &str) -> Result<String, ErroCli> {
    let t = valor.trim();
    let valido = (1..=16).contains(&t.len()) && t.chars().all(|c| c.is_ascii_hexdigit());
    if !valido {
        return Err(ErroCli::dados(format!(
            "linha {linha}: `{chave}` deve ser um handle hexadecimal de 1 a 16 dígitos: «{valor}»"
        )));
    }
    Ok(t.to_ascii_uppercase())
}

/// Regras de combinação da chave `fonte` (esquema 2). Erro cita a linha da chave ofensora
/// ou, se faltar uma chave exigida, a linha da própria `fonte`.
fn validar_fonte(fonte: &str, simples: &BTreeMap<String, (usize, String)>) -> Result<(), ErroCli> {
    let linha_fonte = simples.get("fonte").map_or(0, |(l, _)| *l);
    let (exige, proibe): (Vec<&str>, Vec<&str>) = match fonte {
        "desenho" => (
            vec!["superficie.terreno"],
            vec!["landxml", "terreno.cota", "rocha.cota"],
        ),
        "plano" => (
            vec!["terreno.cota"],
            vec!["landxml", "superficie.terreno", "superficie.rocha"],
        ),
        _ => (vec!["landxml", "superficie.terreno"], vec!["terreno.cota"]),
    };
    for chave in exige {
        if !simples.contains_key(chave) {
            return Err(ErroCli::dados(format!(
                "linha {linha_fonte}: `fonte = {fonte}` exige `{chave}`"
            )));
        }
    }
    for chave in proibe {
        if let Some((linha, _)) = simples.get(chave) {
            return Err(ErroCli::dados(format!(
                "linha {linha}: `fonte = {fonte}` proíbe `{chave}`"
            )));
        }
    }
    Ok(())
}

/// Número como o texto da cava: vírgula decimal e a representação mais curta que volta ao
/// mesmo `f64`.
fn numero_do_texto(valor: f64) -> String {
    format!("{valor}").replace('.', ",")
}

/// Vértice `(E, N)` como `N; E`, o formato de `patamar.N.vertice` e `corte.N.vertice`.
fn vertice_do_texto(p: Ponto2) -> String {
    format!("{}; {}", numero_do_texto(p.y), numero_do_texto(p.x))
}

fn parsear_vertice(linha: usize, chave: &str, valor: &str) -> Result<Ponto2, ErroCli> {
    let t = valor.trim();
    let partes: Option<(&str, &str)> = if let Some((a, b)) = t.split_once(';') {
        Some((a, b))
    } else {
        let mut ws = t.split_whitespace();
        match (ws.next(), ws.next(), ws.next()) {
            (Some(a), Some(b), None) if !a.ends_with(',') => Some((a, b)),
            (Some(a), Some(b), None) => Some((a.trim_end_matches(','), b)),
            _ => t.split_once(','),
        }
    };
    let Some((n_str, e_str)) = partes else {
        return Err(ErroCli::dados(format!(
            "linha {linha}: `{chave}` deve informar «N, E» (ou «N; E»): «{valor}»"
        )));
    };
    let norte = ler_numero(n_str).ok_or_else(|| {
        ErroCli::dados(format!(
            "linha {linha}: `{chave}` coordenada N inválida: «{n_str}»"
        ))
    })?;
    let leste = ler_numero(e_str).ok_or_else(|| {
        ErroCli::dados(format!(
            "linha {linha}: `{chave}` coordenada E inválida: «{e_str}»"
        ))
    })?;
    // Ponto2 usa (x = Leste/E, y = Norte/N), mesma convenção do LandXML.
    Ok(Ponto2::novo(leste, norte))
}

impl CavaDefinicao {
    /// Lê uma definição de cava em texto (chaves `chave = valor`, comentários com `#`).
    pub fn ler(texto: &str, pasta: &Path) -> Result<Self, ErroCli> {
        let normal = normalizar(texto);
        let mut simples: BTreeMap<String, (usize, String)> = BTreeMap::new();
        let mut patamares_map: BTreeMap<usize, PatamarRascunho> = BTreeMap::new();
        let mut cortes_map: BTreeMap<usize, CorteRascunho> = BTreeMap::new();
        // chaves que só valem com `esquema = 2`, cada uma com a sua linha
        let mut exige_esquema2: Vec<(usize, String)> = Vec::new();

        for (idx, bruta) in normal.lines().enumerate() {
            let num_linha = idx + 1;
            let linha = bruta.trim();
            if linha.is_empty() || linha.starts_with('#') {
                continue;
            }
            let Some((chave_bruta, valor_bruto)) = linha.split_once('=') else {
                return Err(ErroCli::dados(format!(
                    "linha {num_linha}: esperado `chave = valor`"
                )));
            };
            let chave = chave_bruta.trim();
            let valor = valor_bruto.trim();
            if chave.is_empty() || valor.is_empty() {
                return Err(ErroCli::dados(format!(
                    "linha {num_linha}: chave ou valor vazio"
                )));
            }

            if let Some(resto) = chave.strip_prefix("patamar.") {
                let Some((num_str, campo)) = resto.split_once('.') else {
                    return Err(ErroCli::dados(format!(
                        "linha {num_linha}: chave de patamar inválida: `{chave}`"
                    )));
                };
                let n = indice_de(num_linha, num_str, "patamar")?;
                let entry = patamares_map.entry(n).or_default();
                match campo {
                    "nome" => {
                        if entry.nome.is_some() {
                            return Err(ErroCli::dados(format!(
                                "linha {num_linha}: chave repetida `{chave}`"
                            )));
                        }
                        entry.nome = Some(valor.to_owned());
                    }
                    "cota" => {
                        if entry.cota.is_some() {
                            return Err(ErroCli::dados(format!(
                                "linha {num_linha}: chave repetida `{chave}`"
                            )));
                        }
                        entry.cota = Some(ler_num_linha(num_linha, chave, valor)?);
                    }
                    "regularizacao" => {
                        if entry.regularizacao.is_some() {
                            return Err(ErroCli::dados(format!(
                                "linha {num_linha}: chave repetida `{chave}`"
                            )));
                        }
                        entry.regularizacao = Some(ler_num_linha(num_linha, chave, valor)?);
                    }
                    "polilinha" => {
                        if entry.polilinha.is_some() {
                            return Err(ErroCli::dados(format!(
                                "linha {num_linha}: chave repetida `{chave}`"
                            )));
                        }
                        entry.polilinha = Some(ler_handle(num_linha, chave, valor)?);
                        exige_esquema2.push((num_linha, chave.to_owned()));
                    }
                    "vertice" => {
                        entry
                            .vertices
                            .push(parsear_vertice(num_linha, chave, valor)?);
                    }
                    _ => {
                        return Err(ErroCli::dados(format!(
                            "linha {num_linha}: campo desconhecido em patamar: `{chave}`"
                        )));
                    }
                }
            } else if let Some(resto) = chave.strip_prefix("corte.") {
                let Some((num_str, campo)) = resto.split_once('.') else {
                    return Err(ErroCli::dados(format!(
                        "linha {num_linha}: chave de corte inválida: `{chave}`"
                    )));
                };
                let n = indice_de(num_linha, num_str, "corte")?;
                exige_esquema2.push((num_linha, chave.to_owned()));
                let entry = cortes_map.entry(n).or_default();
                match campo {
                    "nome" => {
                        if entry.nome.is_some() {
                            return Err(ErroCli::dados(format!(
                                "linha {num_linha}: chave repetida `{chave}`"
                            )));
                        }
                        entry.nome = Some(valor.to_owned());
                    }
                    "linha" => {
                        if entry.linha.is_some() {
                            return Err(ErroCli::dados(format!(
                                "linha {num_linha}: chave repetida `{chave}`"
                            )));
                        }
                        entry.linha = Some(ler_handle(num_linha, chave, valor)?);
                    }
                    "vertice" => {
                        entry
                            .vertices
                            .push(parsear_vertice(num_linha, chave, valor)?);
                    }
                    _ => {
                        return Err(ErroCli::dados(format!(
                            "linha {num_linha}: campo desconhecido em corte: `{chave}`"
                        )));
                    }
                }
            } else {
                match chave {
                    "landxml"
                    | "superficie.terreno"
                    | "superficie.rocha"
                    | "terreno.cota"
                    | "rocha.cota"
                    | "talude.solo"
                    | "talude.rocha"
                    | "talude.aterro"
                    | "berma.solo.altura"
                    | "berma.solo.largura"
                    | "berma.rocha.altura"
                    | "berma.rocha.largura"
                    | "largura_transicao"
                    | "passo"
                    | "flecha"
                    | "angulo_leque"
                    | "faixa_busca" => {
                        if simples.contains_key(chave) {
                            return Err(ErroCli::dados(format!(
                                "linha {num_linha}: chave repetida `{chave}`"
                            )));
                        }
                        simples.insert(chave.to_owned(), (num_linha, valor.to_owned()));
                    }
                    "esquema" | "nome" | "fonte" => {
                        if simples.contains_key(chave) {
                            return Err(ErroCli::dados(format!(
                                "linha {num_linha}: chave repetida `{chave}`"
                            )));
                        }
                        if chave == "esquema" && valor != "1" && valor != "2" {
                            return Err(ErroCli::dados(format!(
                                "linha {num_linha}: `esquema` aceita só `1` ou `2`: «{valor}»"
                            )));
                        }
                        if chave == "fonte" && !matches!(valor, "landxml" | "plano" | "desenho") {
                            return Err(ErroCli::dados(format!(
                                "linha {num_linha}: `fonte` aceita `landxml`, `plano` ou `desenho`: «{valor}»"
                            )));
                        }
                        if chave != "esquema" {
                            exige_esquema2.push((num_linha, chave.to_owned()));
                        }
                        simples.insert(chave.to_owned(), (num_linha, valor.to_owned()));
                    }
                    _ => {
                        return Err(ErroCli::dados(format!(
                            "linha {num_linha}: chave desconhecida `{chave}`"
                        )));
                    }
                }
            }
        }

        if patamares_map.is_empty() {
            return Err(ErroCli::dados(
                "nenhum patamar informado (use `patamar.1.cota` e `patamar.1.vertice`)",
            ));
        }
        for (esperado, &encontrado) in (1..=patamares_map.len()).zip(patamares_map.keys()) {
            if esperado != encontrado {
                return Err(ErroCli::dados(format!(
                    "patamares fora de ordem ou com lacuna: esperado `patamar.{esperado}`, encontrado `patamar.{encontrado}`"
                )));
            }
        }
        for (esperado, &encontrado) in (1..=cortes_map.len()).zip(cortes_map.keys()) {
            if esperado != encontrado {
                return Err(ErroCli::dados(format!(
                    "cortes fora de ordem ou com lacuna: esperado `corte.{esperado}`, encontrado `corte.{encontrado}`"
                )));
            }
        }

        let esquema_2 = simples.get("esquema").is_some_and(|(_, v)| v == "2");
        if !esquema_2 && let Some((linha, chave)) = exige_esquema2.iter().min() {
            return Err(ErroCli::dados(format!(
                "linha {linha}: `{chave}` exige `esquema = 2`"
            )));
        }

        let landxml = simples
            .get("landxml")
            .map(|(_, v)| resolver_caminho(pasta, v));
        let sup_terreno = simples.get("superficie.terreno");
        let sup_rocha = simples.get("superficie.rocha");
        let ter_cota = simples.get("terreno.cota");
        let roc_cota = simples.get("rocha.cota");
        let fonte = simples.get("fonte").map(|(_, v)| v.as_str());
        if let Some(f) = fonte {
            validar_fonte(f, &simples)?;
        }

        let terreno = if fonte == Some("desenho") {
            let Some((_, nome)) = sup_terreno else {
                return Err(ErroCli::dados(
                    "`fonte = desenho` exige `superficie.terreno`",
                ));
            };
            FonteSuperficieCava::Desenho { nome: nome.clone() }
        } else {
            match (landxml.as_ref(), sup_terreno, ter_cota) {
                (Some(arq), Some((_, nome)), None) => FonteSuperficieCava::LandXml {
                    arquivo: arq.clone(),
                    nome: nome.clone(),
                },
                (None, None, Some((ln, v))) => FonteSuperficieCava::Plano {
                    cota: ler_num_linha(*ln, "terreno.cota", v)?,
                },
                (Some(_), None, None) => {
                    return Err(ErroCli::dados(
                        "faltou `superficie.terreno` para o `landxml` informado",
                    ));
                }
                (None, Some(_), None) => {
                    return Err(ErroCli::dados(
                        "faltou `landxml` para a `superficie.terreno` informada",
                    ));
                }
                (None, None, None) => {
                    return Err(ErroCli::dados(
                        "informe `terreno.cota` ou `landxml` + `superficie.terreno`",
                    ));
                }
                _ => {
                    return Err(ErroCli::dados(
                        "não misture `terreno.cota` com `landxml`/`superficie.terreno`",
                    ));
                }
            }
        };

        let rocha = if fonte == Some("desenho") {
            sup_rocha.map(|(_, nome)| FonteSuperficieCava::Desenho { nome: nome.clone() })
        } else {
            match (landxml.as_ref(), sup_rocha, roc_cota) {
                (Some(arq), Some((_, nome)), None) => Some(FonteSuperficieCava::LandXml {
                    arquivo: arq.clone(),
                    nome: nome.clone(),
                }),
                (None, None, Some((ln, v))) => Some(FonteSuperficieCava::Plano {
                    cota: ler_num_linha(*ln, "rocha.cota", v)?,
                }),
                (Some(_), None, Some((ln, v))) => Some(FonteSuperficieCava::Plano {
                    cota: ler_num_linha(*ln, "rocha.cota", v)?,
                }),
                (None, Some(_), _) => {
                    return Err(ErroCli::dados("`superficie.rocha` exige `landxml`"));
                }
                (_, Some(_), Some(_)) => {
                    return Err(ErroCli::dados(
                        "não misture `rocha.cota` com `superficie.rocha`",
                    ));
                }
                (_, None, None) => None,
            }
        };

        let opt_num = |chave: &str| -> Result<Option<f64>, ErroCli> {
            match simples.get(chave) {
                Some((ln, v)) => Ok(Some(ler_num_linha(*ln, chave, v)?)),
                None => Ok(None),
            }
        };

        let h_solo = opt_num("talude.solo")?
            .ok_or_else(|| ErroCli::dados("faltou a chave obrigatória `talude.solo`"))?;
        let h_rocha = match opt_num("talude.rocha")? {
            Some(v) => v,
            None if rocha.is_some() => {
                return Err(ErroCli::dados(
                    "há superfície de rocha; faltou a chave `talude.rocha`",
                ));
            }
            None => h_solo,
        };
        let h_aterro = opt_num("talude.aterro")?.unwrap_or(1.5);

        let bs_alt = opt_num("berma.solo.altura")?.unwrap_or(0.0);
        let bs_lar = opt_num("berma.solo.largura")?.unwrap_or(0.0);
        if (bs_alt > 0.0) != (bs_lar > 0.0) {
            return Err(ErroCli::dados(
                "`berma.solo.altura` e `berma.solo.largura` devem ser informadas juntas",
            ));
        }

        let br_alt = opt_num("berma.rocha.altura")?.unwrap_or(0.0);
        let br_lar = opt_num("berma.rocha.largura")?.unwrap_or(0.0);
        if (br_alt > 0.0) != (br_lar > 0.0) {
            return Err(ErroCli::dados(
                "`berma.rocha.altura` e `berma.rocha.largura` devem ser informadas juntas",
            ));
        }

        let largura_transicao = opt_num("largura_transicao")?.unwrap_or(0.0);
        let passo = opt_num("passo")?.unwrap_or(PASSO_PADRAO);
        let flecha = opt_num("flecha")?.unwrap_or(FLECHA_PADRAO);
        let angulo_leque = match simples.get("angulo_leque") {
            Some((ln, v)) => {
                let angulo = ler_num_linha(*ln, "angulo_leque", v)?;
                validar_angulo_leque("angulo_leque", angulo)
                    .map_err(|e| ErroCli::dados(format!("linha {ln}: {}", e.mensagem)))?;
                angulo
            }
            None => ANGULO_LEQUE_PADRAO,
        };
        let faixa_busca = opt_num("faixa_busca")?.unwrap_or(200.0);

        let talude = ParametrosLado {
            talude_rocha: Talude::novo(h_rocha, TipoTalude::Corte, Material::Rocha)
                .map_err(|e| ErroCli::dados(format!("`talude.rocha`: {e}")))?,
            bermas_rocha: Bermas {
                altura: br_alt,
                largura: br_lar,
            },
            largura_transicao,
            talude_solo: Talude::novo(h_solo, TipoTalude::Corte, Material::Solo)
                .map_err(|e| ErroCli::dados(format!("`talude.solo`: {e}")))?,
            bermas_solo: Bermas {
                altura: bs_alt,
                largura: bs_lar,
            },
            talude_aterro: Talude::novo(h_aterro, TipoTalude::Aterro, Material::Solo)
                .map_err(|e| ErroCli::dados(format!("`talude.aterro`: {e}")))?,
        };

        let parametros = ParametrosCava {
            talude,
            passo,
            flecha,
            angulo_leque,
            faixa_busca,
        };

        let mut patamares = Vec::with_capacity(patamares_map.len());
        let mut polilinhas = Vec::with_capacity(patamares_map.len());
        let mut nomes_vistos: BTreeMap<String, usize> = BTreeMap::new();
        for (idx, r) in patamares_map {
            let cota = r.cota.ok_or_else(|| {
                ErroCli::dados(format!("patamar {idx}: faltou `patamar.{idx}.cota`"))
            })?;
            if r.vertices.len() < 3 {
                return Err(ErroCli::dados(format!(
                    "patamar {idx}: são necessários pelo menos 3 vértices (`patamar.{idx}.vertice`)"
                )));
            }
            let nome = r
                .nome
                .unwrap_or_else(|| format!("patamar {idx}"))
                .trim()
                .to_owned();
            if let Some(&outro) = nomes_vistos.get(&nome) {
                return Err(ErroCli::dados(format!(
                    "nome de patamar repetido: «{nome}» (patamar.{outro} e patamar.{idx})"
                )));
            }
            nomes_vistos.insert(nome.clone(), idx);
            let reg = r.regularizacao.unwrap_or(0.0);
            polilinhas.push(r.polilinha);
            patamares.push(Patamar::novo(nome, r.vertices, cota).com_regularizacao(reg));
        }

        let mut cortes = Vec::with_capacity(cortes_map.len());
        let mut nomes_cortes: BTreeMap<String, usize> = BTreeMap::new();
        for (idx, c) in cortes_map {
            let nome = match c.nome {
                Some(n) => n.trim().to_owned(),
                None => {
                    return Err(ErroCli::dados(format!(
                        "corte {idx}: faltou `corte.{idx}.nome`"
                    )));
                }
            };
            if let Some(&outro) = nomes_cortes.get(&nome) {
                return Err(ErroCli::dados(format!(
                    "nome de corte repetido: «{nome}» (corte.{outro} e corte.{idx})"
                )));
            }
            nomes_cortes.insert(nome.clone(), idx);
            if c.vertices.len() < 2 {
                return Err(ErroCli::dados(format!(
                    "corte {idx}: são necessários pelo menos 2 vértices (`corte.{idx}.vertice`)"
                )));
            }
            cortes.push(CorteDaCava {
                nome,
                linha: c.linha,
                vertices: c.vertices,
            });
        }

        Ok(Self {
            esquema: if esquema_2 { 2 } else { 1 },
            nome: simples.get("nome").map(|(_, v)| v.clone()),
            terreno,
            rocha,
            parametros,
            patamares,
            polilinhas,
            cortes,
            avisos: Vec::new(),
        })
    }

    /// Texto canônico da definição, sempre no esquema 2 (seção 4 do plano). Números com vírgula
    /// decimal e a representação mais curta que volta ao mesmo `f64`; o caminho do LandXML sai
    /// como está na definição.
    ///
    /// Antes de escrever, recusa (erro de dados, com o campo na mensagem) o que o leitor não
    /// aceita ou não devolve igual: mistura de fontes; nomes vazios, com quebra de linha ou com
    /// espaço nas pontas (inclusive o nome da superfície do LandXML); caminho do LandXML vazio,
    /// com quebra de linha, com espaço nas pontas ou não UTF-8; handles que não são 1 a 16 dígitos
    /// hexadecimais maiúsculos; handles de polilinha em número diferente do de patamares; cortes
    /// com menos de 2 vértices ou nome repetido; número não finito; ângulo do leque fora de
    /// (0, 45] graus; cava sem patamar; e taludes
    /// com tipo ou material diferentes dos que `ler` monta (`talude.solo` corte em solo,
    /// `talude.rocha` corte em rocha, `talude.aterro` aterro em solo).
    ///
    /// Se devolve `Ok(texto)`, `ler(texto)` dá a definição de volta campo a campo, com os números
    /// bit a bit. A única diferença é o `esquema`, que sai sempre 2 (regravar um CAVA antigo passa
    /// a esquema 2). O caminho do LandXML volta igual quando é absoluto (ver `civil_cli.md`).
    pub fn escrever(&self) -> Result<String, ErroCli> {
        self.validar_escrita()?;
        let mut s = String::from("esquema = 2\n");
        if let Some(nome) = &self.nome {
            s.push_str(&format!("nome = {nome}\n"));
        }
        let fonte = match &self.terreno {
            FonteSuperficieCava::Desenho { .. } => "desenho",
            FonteSuperficieCava::LandXml { .. } => "landxml",
            FonteSuperficieCava::Plano { .. } => "plano",
        };
        s.push_str(&format!("fonte = {fonte}\n"));

        let mut superficies = String::new();
        let arquivo_terreno = linhas_da_superficie(&self.terreno, "terreno", &mut superficies);
        let arquivo_rocha = match &self.rocha {
            Some(r) => linhas_da_superficie(r, "rocha", &mut superficies),
            None => None,
        };
        if let Some(arq) = arquivo_terreno.or(arquivo_rocha) {
            s.push_str(&format!("landxml = {}\n", arq.display()));
        }
        s.push_str(&superficies);

        let p = &self.parametros;
        let t = &p.talude;
        s.push_str(&format!(
            "talude.solo = {}\n",
            numero_do_texto(t.talude_solo.h_por_v())
        ));
        s.push_str(&format!(
            "talude.rocha = {}\n",
            numero_do_texto(t.talude_rocha.h_por_v())
        ));
        s.push_str(&format!(
            "talude.aterro = {}\n",
            numero_do_texto(t.talude_aterro.h_por_v())
        ));
        s.push_str(&format!(
            "berma.solo.altura = {}\n",
            numero_do_texto(t.bermas_solo.altura)
        ));
        s.push_str(&format!(
            "berma.solo.largura = {}\n",
            numero_do_texto(t.bermas_solo.largura)
        ));
        s.push_str(&format!(
            "berma.rocha.altura = {}\n",
            numero_do_texto(t.bermas_rocha.altura)
        ));
        s.push_str(&format!(
            "berma.rocha.largura = {}\n",
            numero_do_texto(t.bermas_rocha.largura)
        ));
        s.push_str(&format!(
            "largura_transicao = {}\n",
            numero_do_texto(t.largura_transicao)
        ));
        s.push_str(&format!("passo = {}\n", numero_do_texto(p.passo)));
        s.push_str(&format!("flecha = {}\n", numero_do_texto(p.flecha)));
        s.push_str(&format!(
            "angulo_leque = {}\n",
            numero_do_texto(p.angulo_leque)
        ));
        s.push_str(&format!(
            "faixa_busca = {}\n",
            numero_do_texto(p.faixa_busca)
        ));

        s.push('\n');
        for (i, pat) in self.patamares.iter().enumerate() {
            let n = i + 1;
            s.push_str(&format!("patamar.{n}.nome = {}\n", pat.nome));
            s.push_str(&format!(
                "patamar.{n}.cota = {}\n",
                numero_do_texto(pat.cota)
            ));
            s.push_str(&format!(
                "patamar.{n}.regularizacao = {}\n",
                numero_do_texto(pat.regularizacao)
            ));
            if let Some(Some(h)) = self.polilinhas.get(i) {
                s.push_str(&format!("patamar.{n}.polilinha = {h}\n"));
            }
            for v in &pat.contorno {
                s.push_str(&format!("patamar.{n}.vertice = {}\n", vertice_do_texto(*v)));
            }
        }

        s.push('\n');
        for (i, c) in self.cortes.iter().enumerate() {
            let n = i + 1;
            s.push_str(&format!("corte.{n}.nome = {}\n", c.nome));
            if let Some(h) = &c.linha {
                s.push_str(&format!("corte.{n}.linha = {h}\n"));
            }
            for v in &c.vertices {
                s.push_str(&format!("corte.{n}.vertice = {}\n", vertice_do_texto(*v)));
            }
        }
        Ok(s)
    }

    /// As recusas de `escrever`, na ordem do texto. Cada mensagem diz o campo ofensor.
    fn validar_escrita(&self) -> Result<(), ErroCli> {
        if let Some(nome) = &self.nome {
            validar_nome("`nome` da cava", nome)?;
        }
        validar_mistura_de_fontes(&self.terreno, self.rocha.as_ref())?;
        validar_fonte_da_escrita("terreno", &self.terreno)?;
        if let Some(r) = &self.rocha {
            validar_fonte_da_escrita("rocha", r)?;
        }

        let p = &self.parametros;
        let t = &p.talude;
        finito("passo", p.passo)?;
        finito("flecha", p.flecha)?;
        validar_angulo_leque("angulo_leque", p.angulo_leque)?;
        finito("faixa_busca", p.faixa_busca)?;
        finito("largura_transicao", t.largura_transicao)?;
        finito("talude.solo", t.talude_solo.h_por_v())?;
        finito("talude.rocha", t.talude_rocha.h_por_v())?;
        finito("talude.aterro", t.talude_aterro.h_por_v())?;
        finito("berma.solo.altura", t.bermas_solo.altura)?;
        finito("berma.solo.largura", t.bermas_solo.largura)?;
        finito("berma.rocha.altura", t.bermas_rocha.altura)?;
        finito("berma.rocha.largura", t.bermas_rocha.largura)?;
        if (t.bermas_solo.altura > 0.0) != (t.bermas_solo.largura > 0.0) {
            return Err(ErroCli::dados(
                "`berma.solo.altura` e `berma.solo.largura` devem ser informadas juntas",
            ));
        }
        if (t.bermas_rocha.altura > 0.0) != (t.bermas_rocha.largura > 0.0) {
            return Err(ErroCli::dados(
                "`berma.rocha.altura` e `berma.rocha.largura` devem ser informadas juntas",
            ));
        }
        validar_tipo_do_talude(
            "talude.solo",
            &t.talude_solo,
            TipoTalude::Corte,
            Material::Solo,
        )?;
        validar_tipo_do_talude(
            "talude.rocha",
            &t.talude_rocha,
            TipoTalude::Corte,
            Material::Rocha,
        )?;
        validar_tipo_do_talude(
            "talude.aterro",
            &t.talude_aterro,
            TipoTalude::Aterro,
            Material::Solo,
        )?;

        if self.patamares.is_empty() {
            return Err(ErroCli::dados("a cava não tem nenhum patamar"));
        }
        if self.polilinhas.len() != self.patamares.len() {
            return Err(ErroCli::dados(format!(
                "há {} handle(s) de polilinha para {} patamar(es): um por patamar",
                self.polilinhas.len(),
                self.patamares.len()
            )));
        }
        let mut nomes_patamar: BTreeSet<&str> = BTreeSet::new();
        for (i, pat) in self.patamares.iter().enumerate() {
            let n = i + 1;
            validar_nome(&format!("`patamar.{n}.nome`"), &pat.nome)?;
            if !nomes_patamar.insert(pat.nome.as_str()) {
                return Err(ErroCli::dados(format!(
                    "nome de patamar repetido: «{}»",
                    pat.nome
                )));
            }
            finito(&format!("patamar.{n}.cota"), pat.cota)?;
            finito(&format!("patamar.{n}.regularizacao"), pat.regularizacao)?;
            if pat.contorno.len() < 3 {
                return Err(ErroCli::dados(format!(
                    "patamar {n}: são necessários pelo menos 3 vértices (`patamar.{n}.vertice`)"
                )));
            }
            for v in &pat.contorno {
                finito_ponto(&format!("patamar.{n}.vertice"), *v)?;
            }
            if let Some(Some(h)) = self.polilinhas.get(i) {
                validar_handle(&format!("`patamar.{n}.polilinha`"), h)?;
            }
        }

        let mut nomes_corte: BTreeSet<&str> = BTreeSet::new();
        for (i, c) in self.cortes.iter().enumerate() {
            let n = i + 1;
            validar_nome(&format!("`corte.{n}.nome`"), &c.nome)?;
            if !nomes_corte.insert(c.nome.as_str()) {
                return Err(ErroCli::dados(format!(
                    "nome de corte repetido: «{}»",
                    c.nome
                )));
            }
            if c.vertices.len() < 2 {
                return Err(ErroCli::dados(format!(
                    "corte {n}: são necessários pelo menos 2 vértices (`corte.{n}.vertice`)"
                )));
            }
            for v in &c.vertices {
                finito_ponto(&format!("corte.{n}.vertice"), *v)?;
            }
            if let Some(h) = &c.linha {
                validar_handle(&format!("`corte.{n}.linha`"), h)?;
            }
        }
        Ok(())
    }
}

/// Nome que o texto guarda inteiro: não vazio, sem quebra de linha e sem espaço nas pontas
/// (o leitor corta a linha e o valor nas pontas).
fn validar_nome(campo: &str, nome: &str) -> Result<(), ErroCli> {
    if nome.is_empty() {
        return Err(ErroCli::dados(format!("{campo} não pode ser vazio")));
    }
    if nome.contains(['\n', '\r']) {
        return Err(ErroCli::dados(format!(
            "{campo} não pode ter quebra de linha: «{}»",
            nome.escape_debug()
        )));
    }
    if nome.trim() != nome {
        return Err(ErroCli::dados(format!(
            "{campo} não pode ter espaço no começo ou no fim: «{nome}»"
        )));
    }
    Ok(())
}

/// Handle de polilinha ou de linha: 1 a 16 dígitos hexadecimais, em maiúsculas.
fn validar_handle(campo: &str, h: &str) -> Result<(), ErroCli> {
    let valido = (1..=16).contains(&h.len())
        && h.chars()
            .all(|c| c.is_ascii_digit() || ('A'..='F').contains(&c));
    if valido {
        Ok(())
    } else {
        Err(ErroCli::dados(format!(
            "{campo} deve ser um handle hexadecimal de 1 a 16 dígitos, em maiúsculas: «{h}»"
        )))
    }
}

/// Ângulo do leque em (0, 45] graus e finito. `ler` e `escrever` usam a mesma faixa, para que o
/// texto que um recusa o outro também recuse.
fn validar_angulo_leque(campo: &str, valor: f64) -> Result<(), ErroCli> {
    finito(campo, valor)?;
    if valor > 0.0 && valor <= ANGULO_LEQUE_MAXIMO {
        Ok(())
    } else {
        Err(ErroCli::dados(format!(
            "`{campo}` fora de (0, 45] graus: «{valor}»"
        )))
    }
}

fn finito(campo: &str, valor: f64) -> Result<(), ErroCli> {
    if valor.is_finite() {
        Ok(())
    } else {
        Err(ErroCli::dados(format!(
            "`{campo}` não é um número finito: «{valor}»"
        )))
    }
}

fn finito_ponto(campo: &str, p: Ponto2) -> Result<(), ErroCli> {
    finito(campo, p.x)?;
    finito(campo, p.y)
}

/// O texto guarda só a razão H:V de cada talude: `ler` monta tipo e material fixos (`talude.solo`
/// corte em solo, `talude.rocha` corte em rocha, `talude.aterro` aterro em solo). Talude com outro
/// tipo ou material volta diferente na leitura, então é recusado.
fn validar_tipo_do_talude(
    campo: &str,
    talude: &Talude,
    tipo: TipoTalude,
    material: Material,
) -> Result<(), ErroCli> {
    if talude.tipo() == tipo && talude.material() == material {
        return Ok(());
    }
    let esperado = match (tipo, material) {
        (TipoTalude::Corte, Material::Solo) => "corte em solo",
        (TipoTalude::Corte, Material::Rocha) => "corte em rocha",
        (TipoTalude::Aterro, Material::Solo) => "aterro em solo",
        _ => "o tipo e o material que `ler` monta",
    };
    Err(ErroCli::dados(format!(
        "`{campo}` deve ser {esperado}: o texto guarda só a razão H:V, e `ler` monta esse talude assim"
    )))
}

/// Combinações de fonte que o leitor não aceita ou não devolve iguais (ver `validar_fonte`).
fn validar_mistura_de_fontes(
    terreno: &FonteSuperficieCava,
    rocha: Option<&FonteSuperficieCava>,
) -> Result<(), ErroCli> {
    use FonteSuperficieCava as F;
    let erro = |m: String| Err(ErroCli::dados(m));
    match (terreno, rocha) {
        (F::Desenho { .. }, Some(F::Plano { .. })) => erro(
            "`fonte = desenho` proíbe `rocha.cota`: a rocha por cota não combina com o terreno do desenho".to_owned(),
        ),
        (F::Desenho { .. }, Some(F::LandXml { .. })) => erro(
            "`fonte = desenho` proíbe `landxml`: a rocha de LandXML não combina com o terreno do desenho".to_owned(),
        ),
        (F::Plano { .. }, Some(F::Desenho { .. })) => erro(
            "`fonte = plano` proíbe `superficie.rocha`: a rocha do desenho não combina com o terreno por cota".to_owned(),
        ),
        (F::Plano { .. }, Some(F::LandXml { .. })) => erro(
            "`fonte = plano` proíbe `landxml`: a rocha de LandXML não combina com o terreno por cota".to_owned(),
        ),
        (F::LandXml { .. }, Some(F::Desenho { .. })) => erro(
            "`superficie.rocha` do desenho não combina com o terreno de LandXML: a leitura não a devolve igual".to_owned(),
        ),
        (F::LandXml { arquivo: a, .. }, Some(F::LandXml { arquivo: b, .. })) if a != b => erro(
            format!(
                "terreno e rocha em LandXML diferentes («{}» e «{}»): a definição guarda um só `landxml`",
                a.display(),
                b.display()
            ),
        ),
        _ => Ok(()),
    }
}

/// Nomes, caminhos e cotas de uma fonte, do jeito que o texto guarda.
fn validar_fonte_da_escrita(papel: &str, fonte: &FonteSuperficieCava) -> Result<(), ErroCli> {
    match fonte {
        FonteSuperficieCava::Desenho { nome } => {
            validar_nome(&format!("o nome de `superficie.{papel}`"), nome)
        }
        FonteSuperficieCava::LandXml { arquivo, nome } => {
            validar_nome(&format!("o nome de `superficie.{papel}`"), nome)?;
            let Some(texto) = arquivo.to_str() else {
                return Err(ErroCli::dados(format!(
                    "o caminho do LandXML não é texto UTF-8: «{}»",
                    arquivo.display()
                )));
            };
            validar_nome("o caminho do LandXML", texto)
        }
        FonteSuperficieCava::Plano { cota } => finito(&format!("{papel}.cota"), *cota),
    }
}

/// Escreve as linhas de uma superfície (`superficie.<papel>` ou `<papel>.cota`) e devolve o
/// caminho do LandXML, se houver.
fn linhas_da_superficie<'a>(
    fonte: &'a FonteSuperficieCava,
    papel: &str,
    linhas: &mut String,
) -> Option<&'a Path> {
    match fonte {
        FonteSuperficieCava::Desenho { nome } => {
            linhas.push_str(&format!("superficie.{papel} = {nome}\n"));
            None
        }
        FonteSuperficieCava::LandXml { arquivo, nome } => {
            linhas.push_str(&format!("superficie.{papel} = {nome}\n"));
            Some(arquivo.as_path())
        }
        FonteSuperficieCava::Plano { cota } => {
            linhas.push_str(&format!("{papel}.cota = {}\n", numero_do_texto(*cota)));
            None
        }
    }
}

fn tin_plano(limites: (f64, f64, f64, f64), cota: f64) -> Result<Tin, ErroCli> {
    let (x0, y0, x1, y1) = limites;
    let origem = Origem::nova(Ponto2::novo(0.0, 0.0))
        .map_err(|e| ErroCli::dados(format!("origem da superfície plana: {e}")))?;
    let pts = [
        Ponto3::novo(x0, y0, cota),
        Ponto3::novo(x1, y0, cota),
        Ponto3::novo(x1, y1, cota),
        Ponto3::novo(x0, y1, cota),
    ];
    let (tin, _) = Tin::de_triangulos(origem, &pts, &[[0, 1, 2], [0, 2, 3]])
        .map_err(|e| ErroCli::dados(format!("superfície plana: {e}")))?;
    Ok(tin)
}

fn limites_para_plano(patamares: &[Patamar], faixa_busca: f64) -> (f64, f64, f64, f64) {
    let mut x0 = f64::INFINITY;
    let mut y0 = f64::INFINITY;
    let mut x1 = f64::NEG_INFINITY;
    let mut y1 = f64::NEG_INFINITY;
    for pat in patamares {
        for p in &pat.contorno {
            x0 = x0.min(p.x);
            y0 = y0.min(p.y);
            x1 = x1.max(p.x);
            y1 = y1.max(p.y);
        }
    }
    let margem = faixa_busca.max(50.0) + 50.0;
    (x0 - margem, y0 - margem, x1 + margem, y1 + margem)
}

fn carregar_superficies(def: &CavaDefinicao) -> Result<(Tin, Option<Tin>), ErroCli> {
    let limites = limites_para_plano(&def.patamares, def.parametros.faixa_busca);
    let mut cache_xml: Option<(PathBuf, civil_landxml::ArquivoLandXml)> = None;

    let mut ler_xml = |caminho: &Path, nome: &str, papel: &str| -> Result<Tin, ErroCli> {
        let precisa_ler = cache_xml
            .as_ref()
            .is_none_or(|(p, _)| p.as_path() != caminho);
        if precisa_ler {
            let txt = ler_texto(caminho, "o LandXML")?;
            let arq = civil_landxml::ler_tolerante(&txt, None)
                .map_err(|e| ErroCli::dados(format!("{}: {e}", caminho.display())))?;
            cache_xml = Some((caminho.to_path_buf(), arq));
        }
        let Some((_, ref arq)) = cache_xml else {
            return Err(ErroCli::dados("erro interno ao carregar LandXML"));
        };
        arq.superficies
            .iter()
            .find(|s| s.nome == nome)
            .map(|s| s.tin.clone())
            .ok_or_else(|| {
                let existentes: Vec<String> = arq
                    .superficies
                    .iter()
                    .map(|s| format!("«{}»", s.nome))
                    .collect();
                ErroCli::dados(format!(
                    "`superficie.{papel}`: a superfície «{nome}» não existe no LandXML; existentes: {}",
                    if existentes.is_empty() {
                        "(nenhuma)".to_owned()
                    } else {
                        existentes.join(", ")
                    }
                ))
            })
    };

    let terreno = match &def.terreno {
        FonteSuperficieCava::LandXml { arquivo, nome } => ler_xml(arquivo, nome, "terreno")?,
        FonteSuperficieCava::Plano { cota } => tin_plano(limites, *cota)?,
        FonteSuperficieCava::Desenho { .. } => {
            return Err(ErroCli::dados(ERRO_DESENHO_FORA_DO_CAD));
        }
    };
    let rocha = match &def.rocha {
        Some(FonteSuperficieCava::LandXml { arquivo, nome }) => {
            Some(ler_xml(arquivo, nome, "rocha")?)
        }
        Some(FonteSuperficieCava::Plano { cota }) => Some(tin_plano(limites, *cota)?),
        Some(FonteSuperficieCava::Desenho { .. }) => {
            return Err(ErroCli::dados(ERRO_DESENHO_FORA_DO_CAD));
        }
        None => None,
    };
    Ok((terreno, rocha))
}

fn cota_na_polilinha(trechos: &[Polilinha2], s: f64) -> Option<f64> {
    for linha in trechos {
        for par in linha.windows(2) {
            if let [a, b] = par
                && s >= a.x - tol::COMPRIMENTO
                && s <= b.x + tol::COMPRIMENTO
            {
                let dx = b.x - a.x;
                if dx <= tol::COMPRIMENTO {
                    return Some(a.y);
                }
                let f = ((s - a.x) / dx).clamp(0.0, 1.0);
                return Some(a.y + (b.y - a.y) * f);
            }
        }
    }
    None
}

fn area_corte_na_fatia(trechos_t: &[Polilinha2], trechos_c: &[Polilinha2]) -> f64 {
    let mut xs: Vec<f64> = trechos_t
        .iter()
        .flatten()
        .chain(trechos_c.iter().flatten())
        .map(|p| p.x)
        .collect();
    xs.sort_by(f64::total_cmp);
    let mut unicos: Vec<f64> = Vec::with_capacity(xs.len());
    for x in xs {
        if unicos.last().is_none_or(|&u| x - u > tol::COMPRIMENTO) {
            unicos.push(x);
        }
    }
    let mut area = 0.0;
    for par in unicos.windows(2) {
        let [s0, s1] = *par else {
            continue;
        };
        let ds = s1 - s0;
        if ds <= tol::COMPRIMENTO {
            continue;
        }
        // Intervalo sem cobertura no meio (lacuna entre trechos): não entra na área.
        let sm = 0.5 * (s0 + s1);
        if cota_na_polilinha(trechos_t, sm).is_none() || cota_na_polilinha(trechos_c, sm).is_none()
        {
            continue;
        }
        let (Some(zt0), Some(zt1), Some(zc0), Some(zc1)) = (
            cota_na_polilinha(trechos_t, s0),
            cota_na_polilinha(trechos_t, s1),
            cota_na_polilinha(trechos_c, s0),
            cota_na_polilinha(trechos_c, s1),
        ) else {
            continue;
        };
        let d0 = zt0 - zc0;
        let d1 = zt1 - zc1;
        if d0 >= 0.0 && d1 >= 0.0 {
            area += 0.5 * (d0 + d1) * ds;
        } else if d0 > 0.0 && d1 < 0.0 {
            let f = d0 / (d0 - d1);
            area += 0.5 * d0 * (ds * f);
        } else if d0 < 0.0 && d1 > 0.0 {
            let f = d1 / (d1 - d0);
            area += 0.5 * d1 * (ds * f);
        }
    }
    area
}

/// Conferência independente por fatias paralelas cortando `terreno` e `escavacao` a cada `passo` m.
pub fn conferir_por_fatias(
    terreno: &Tin,
    escavacao: &Tin,
    passo: f64,
    corte_tin: f64,
) -> Result<ConferenciaFatias, ErroCivil> {
    if !passo.is_finite() {
        return Err(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
            Grandeza::Comprimento,
        )));
    }
    if passo <= tol::COMPRIMENTO {
        return Err(ErroCivil::EntradaInvalida(Invalida::NaoPositivo(
            Grandeza::Comprimento,
        )));
    }
    let Some(lim) = escavacao.limite() else {
        return Ok(ConferenciaFatias {
            passo_m: passo,
            quantidade_fatias: 0,
            volume_fatias_m3: 0.0,
            diferenca_relativa: 0.0,
            excede_tolerancia: false,
        });
    };
    let (x_min, x_max, y_min, y_max) = (lim.min().x, lim.max().x, lim.min().y, lim.max().y);
    if x_max - x_min <= tol::COMPRIMENTO || y_max - y_min <= tol::COMPRIMENTO {
        return Ok(ConferenciaFatias {
            passo_m: passo,
            quantidade_fatias: 0,
            volume_fatias_m3: 0.0,
            diferenca_relativa: 0.0,
            excede_tolerancia: false,
        });
    }

    let mut ys = Vec::new();
    let mut y = y_min;
    while y < y_max - tol::COMPRIMENTO {
        ys.push(y);
        y += passo;
    }
    ys.push(y_max);

    let origem_esc = escavacao.origem();
    let origem_ter = terreno.origem();
    let mut fatias: Vec<(f64, f64)> = Vec::with_capacity(ys.len());
    for y_c in ys {
        let a_esc = Ponto2::novo(x_min - 1.0, y_c);
        let b_esc = Ponto2::novo(x_max + 1.0, y_c);
        let a_ter = origem_ter.para_local2(origem_esc.para_global2(a_esc));
        let b_ter = origem_ter.para_local2(origem_esc.para_global2(b_esc));
        let trechos_t = terreno.cortar(a_ter, b_ter)?;
        let trechos_c = escavacao.cortar(a_esc, b_esc)?;
        let area = area_corte_na_fatia(&trechos_t, &trechos_c);
        fatias.push((y_c, area));
    }

    let mut volume_fatias = 0.0;
    for par in fatias.windows(2) {
        if let [(y0, a0), (y1, a1)] = par {
            volume_fatias += 0.5 * (a0 + a1) * (y1 - y0);
        }
    }

    let diferenca_relativa = if corte_tin > tol::VOLUME {
        (volume_fatias - corte_tin).abs() / corte_tin
    } else if volume_fatias > tol::VOLUME {
        f64::INFINITY
    } else {
        0.0
    };
    let excede_tolerancia = diferenca_relativa > tol::RELATIVA_METODOS;

    Ok(ConferenciaFatias {
        passo_m: passo,
        quantidade_fatias: fatias.len(),
        volume_fatias_m3: volume_fatias,
        diferenca_relativa,
        excede_tolerancia,
    })
}

/// Formata os volumes da cava e o detalhamento por patamar em CSV (`;` e vírgula decimal).
pub fn csv_da_cava(cava: &CavaCalculada, rel: &RelatorioCava, conf: &ConferenciaFatias) -> String {
    let reg_total: f64 = cava
        .regularizacoes()
        .iter()
        .map(|r| r.area_fundo * r.regularizacao)
        .sum();
    let dif_pct = if conf.diferenca_relativa.is_finite() {
        Some(conf.diferenca_relativa * 100.0)
    } else {
        None
    };

    let mut s = String::from("grandeza;valor_m3\n");
    s.push_str(&format!(
        "corte_total;{}\n",
        fixo(rel.volumes.corte_total, CASAS_METRICAS)
    ));
    s.push_str(&format!(
        "corte_solo;{}\n",
        fixo(rel.volumes.corte_solo, CASAS_METRICAS)
    ));
    s.push_str(&format!(
        "corte_rocha;{}\n",
        fixo(rel.volumes.corte_rocha, CASAS_METRICAS)
    ));
    s.push_str(&format!(
        "acima_do_terreno;{}\n",
        fixo(rel.volumes.aterro, CASAS_METRICAS)
    ));
    s.push_str(&format!(
        "regularizacao_total;{}\n",
        fixo(reg_total, CASAS_METRICAS)
    ));
    s.push_str(&format!(
        "conferencia_fatias;{}\n",
        fixo(conf.volume_fatias_m3, CASAS_METRICAS)
    ));
    s.push_str(&format!(
        "diferenca_fatias_pct;{}\n",
        fixo_opcional(dif_pct, CASAS_METRICAS)
    ));

    s.push_str("\npatamar;cota_projeto_m;regularizacao_m;cota_fundo_m;area_fundo_m2;volume_regularizacao_m3\n");
    for r in cava.regularizacoes() {
        let vol_reg = r.area_fundo * r.regularizacao;
        s.push_str(&format!(
            "{};{};{};{};{};{}\n",
            celula(&r.nome),
            fixo(r.cota_projeto, CASAS_METRICAS),
            fixo(r.regularizacao, CASAS_METRICAS),
            fixo(r.cota_fundo, CASAS_METRICAS),
            fixo(r.area_fundo, CASAS_METRICAS),
            fixo(vol_reg, CASAS_METRICAS),
        ));
    }
    s
}

/// Nome do patamar `idx` (0-baseado) da definição; sem nome, o número do patamar.
fn nome_patamar(def: &CavaDefinicao, idx: usize) -> String {
    def.patamares
        .get(idx)
        .map_or_else(|| (idx + 1).to_string(), |p| p.nome.clone())
}

fn formatar_aviso_cava(a: &AvisoCava, def: &CavaDefinicao) -> Option<String> {
    match a {
        AvisoCava::PatamarAcimaDoTerreno { patamar, raios } => Some(format!(
            "patamar «{}» acima do terreno em {raios} raio(s): talude não montado",
            nome_patamar(def, *patamar)
        )),
        AvisoCava::RochaAcimaDoTaludeEmSolo { patamar, raios } => Some(format!(
            "rocha acima do talude em solo no patamar «{}» em {raios} raio(s)",
            nome_patamar(def, *patamar)
        )),
        AvisoCava::FimDaCoberturaDaRocha { patamar, raios } => Some(format!(
            "fim da cobertura da rocha no patamar «{}» em {raios} raio(s)",
            nome_patamar(def, *patamar)
        )),
        AvisoCava::JuncoesRestantes { .. } => None,
        _ => Some(a.to_string()),
    }
}

/// Erro de `calcular_cava` com o nome do patamar (e o vértice ou aresta, numerados a partir de 1).
fn erro_cava_cli(def: &CavaDefinicao, e: &ErroNaCava) -> ErroCli {
    let Some(idx) = e.patamar else {
        return ErroCli::dados(format!("cálculo da cava: {e}"));
    };
    let local = e
        .vertice
        .map_or_else(String::new, |k| format!(" (vértice/aresta {})", k + 1));
    ErroCli::dados(format!(
        "cálculo da cava: {} no patamar «{}»{local}",
        e.erro,
        nome_patamar(def, idx)
    ))
}

fn formatar_aviso_volume_cava(a: &AvisoVolumeCava) -> String {
    match a {
        AvisoVolumeCava::SemRocha => "sem superfície de rocha: todo o corte é solo".to_owned(),
        AvisoVolumeCava::EscavacaoForaDoTerreno { area } => format!(
            "superfície de escavação fora do terreno em {} m² (sem volume ali)",
            fixo(*area, CASAS_METRICAS)
        ),
        AvisoVolumeCava::AreaSemRocha { area } => format!(
            "escavação sem rocha embaixo em {} m² (corte em solo ali)",
            fixo(*area, CASAS_METRICAS)
        ),
        AvisoVolumeCava::PatamarAcimaDoTerreno => {
            "patamar acima do terreno em parte do contorno".to_owned()
        }
        AvisoVolumeCava::JuncoesRestantes { quantidade } => {
            format!("{quantidade} junção(ões) em T restante(s) na malha da cava")
        }
        outro => outro.to_string(),
    }
}

/// Executa o cálculo completo da cava, volumes e conferência por fatias a partir de [`CavaDefinicao`].
///
/// Lê as superfícies de arquivo (LandXML ou plano). Com `fonte = desenho`, devolve o erro de
/// dados de `ERRO_DESENHO_FORA_DO_CAD`: quem tem as superfícies do CAD chama
/// [`calcular_cava_com_superficies`].
pub fn calcular_cava_definicao(
    def: &CavaDefinicao,
    passo_conferencia: f64,
) -> Result<ResultadoCava, ErroCli> {
    let (terreno, rocha) = carregar_superficies(def)?;
    calcular_cava_com_superficies(def, terreno, rocha, passo_conferencia)
}

/// O cálculo da cava com as superfícies já prontas (terreno e rocha, em `Tin`), para quem as
/// obtém de outra fonte, como as superfícies nativas do desenho.
pub fn calcular_cava_com_superficies(
    def: &CavaDefinicao,
    terreno: Tin,
    rocha: Option<Tin>,
    passo_conferencia: f64,
) -> Result<ResultadoCava, ErroCli> {
    let origem = terreno.origem();
    let patamares_locais: Vec<Patamar> = def
        .patamares
        .iter()
        .map(|p| {
            let contorno = p
                .contorno
                .iter()
                .map(|pt| origem.para_local2(*pt))
                .collect();
            Patamar::novo(p.nome.clone(), contorno, p.cota).com_regularizacao(p.regularizacao)
        })
        .collect();

    let cava = calcular_cava(&patamares_locais, &terreno, rocha.as_ref(), &def.parametros)
        .map_err(|e| erro_cava_cli(def, &e))?;
    let relatorio = volume_da_cava(&cava, &terreno, rocha.as_ref())
        .map_err(|e| ErroCli::dados(format!("volume da cava: {e}")))?;
    let conferencia = conferir_por_fatias(
        &terreno,
        cava.escavacao(),
        passo_conferencia,
        relatorio.volumes.corte_total,
    )
    .map_err(|e| ErroCli::dados(format!("conferência por fatias: {e}")))?;

    let regularizacao_total_m3: f64 = cava
        .regularizacoes()
        .iter()
        .map(|r| r.area_fundo * r.regularizacao)
        .sum();
    let csv = csv_da_cava(&cava, &relatorio, &conferencia);

    let mut avisos = def.avisos.clone();
    for av in cava.avisos() {
        if let Some(txt) = formatar_aviso_cava(av, def) {
            avisos.push(txt);
        }
    }
    for av in &relatorio.avisos {
        avisos.push(formatar_aviso_volume_cava(av));
    }
    if conferencia.excede_tolerancia {
        if conferencia.diferenca_relativa.is_finite() {
            avisos.push(format!(
                "conferência por fatias (passo {} m) difere do volume TIN em {}%",
                fixo(conferencia.passo_m, CASAS_METRICAS),
                fixo(conferencia.diferenca_relativa * 100.0, CASAS_METRICAS)
            ));
        } else {
            avisos.push(
                "conferência por fatias: corte total nulo e volume por fatias não nulo".to_owned(),
            );
        }
    }

    Ok(ResultadoCava {
        cava,
        relatorio,
        terreno,
        rocha,
        conferencia,
        regularizacao_total_m3,
        csv,
        avisos,
    })
}

/// Cola a superfície da cava sobre o terreno para gerar o terreno final.
pub fn terreno_final_da_cava(
    terreno: &Tin,
    cava: &CavaCalculada,
) -> Result<(Tin, AvisosColagem), ErroCli> {
    colar(terreno, cava.escavacao())
        .map_err(|e| ErroCli::dados(format!("colagem da cava no terreno: {e}")))
}

/// Corte de uma polilinha (em `(E, N)`) pelas superfícies da cava.
#[derive(Debug, Clone)]
pub struct CorteCalculado {
    /// Comprimento do corte (soma dos trechos que entraram), em metros.
    pub comprimento: f64,
    /// Perfis do terreno: `x` é a distância ao longo do corte e `y` a cota.
    pub terreno: Vec<Polilinha2>,
    /// Perfis da rocha (vazio sem superfície de rocha).
    pub rocha: Vec<Polilinha2>,
    /// Perfis da superfície de escavação.
    pub escavacao: Vec<Polilinha2>,
    /// Área de corte entre o terreno e a escavação ao longo do corte, em m².
    pub area_corte: f64,
}

/// Corta uma superfície por um trecho de `a` a `b` (globais) e soma `deslocamento` ao `x` dos
/// perfis, para que `x` seja a distância ao longo do corte inteiro.
fn cortar_superficie(
    tin: &Tin,
    a: Ponto2,
    b: Ponto2,
    deslocamento: f64,
) -> Result<Vec<Polilinha2>, ErroCli> {
    let origem = tin.origem();
    let perfis = tin
        .cortar(origem.para_local2(a), origem.para_local2(b))
        .map_err(|e| ErroCli::dados(format!("corte: {e}")))?;
    Ok(perfis
        .into_iter()
        .map(|linha| {
            linha
                .into_iter()
                .map(|p| Ponto2::novo(p.x + deslocamento, p.y))
                .collect()
        })
        .collect())
}

/// Corta a cava por uma polilinha em planta (`vertices` em `(E, N)`, dois ou mais). Cada trecho
/// corta o terreno, a rocha e a escavação; os perfis de trechos diferentes não se emendam. Um
/// trecho de até `tol::COMPRIMENTO` (inclusive) é pulado; sem trecho que sobre, é erro de dados.
pub fn cortar_cava(res: &ResultadoCava, vertices: &[Ponto2]) -> Result<CorteCalculado, ErroCli> {
    if vertices.len() < 2 {
        return Err(ErroCli::dados(
            "corte: são necessários pelo menos 2 vértices",
        ));
    }
    let mut comprimento = 0.0;
    let mut trechos_usados = 0usize;
    let mut terreno: Vec<Polilinha2> = Vec::new();
    let mut rocha: Vec<Polilinha2> = Vec::new();
    let mut escavacao: Vec<Polilinha2> = Vec::new();
    let mut area_corte = 0.0;
    for par in vertices.windows(2) {
        let [a, b] = *par else {
            continue;
        };
        let trecho = a.distancia(b);
        // «≤», como `Tin::cortar` (`SegmentoNulo`): um trecho de exatos `tol::COMPRIMENTO` não
        // derruba o corte inteiro
        if trecho <= tol::COMPRIMENTO {
            continue;
        }
        let t = cortar_superficie(&res.terreno, a, b, comprimento)?;
        let r = match res.rocha.as_ref() {
            Some(rocha_tin) => cortar_superficie(rocha_tin, a, b, comprimento)?,
            None => Vec::new(),
        };
        let e = cortar_superficie(res.cava.escavacao(), a, b, comprimento)?;
        area_corte += area_corte_na_fatia(&t, &e);
        terreno.extend(t);
        rocha.extend(r);
        escavacao.extend(e);
        comprimento += trecho;
        trechos_usados += 1;
    }
    if trechos_usados == 0 {
        return Err(ErroCli::dados("corte sem comprimento"));
    }
    Ok(CorteCalculado {
        comprimento,
        terreno,
        rocha,
        escavacao,
        area_corte,
    })
}

/// Gera texto LandXML contendo a superfície da cava (e opcionalmente o terreno final).
pub fn landxml_da_cava(
    origem: Origem,
    projeto_nome: &str,
    carimbo: Carimbo,
    escavacao: &Tin,
    terreno_final: Option<&Tin>,
) -> Result<String, ErroCli> {
    let mut superficies = Vec::new();
    if let Some(tf) = terreno_final {
        superficies.push(SuperficieExportada {
            nome: "cava - TRSul terreno final",
            tin: tf,
        });
    }
    superficies.push(SuperficieExportada {
        nome: "cava - TRSul escavação",
        tin: escavacao,
    });
    let exportacao = Exportacao {
        origem,
        projeto: projeto_nome,
        carimbo,
        superficies,
        alinhamentos: Vec::new(),
    };
    escrever(&exportacao).map_err(|e| ErroCli::dados(format!("exportação LandXML da cava: {e}")))
}

fn carimbo_atual() -> Carimbo {
    let segundos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Carimbo::de_segundos_unix(segundos)
}

fn gravar_arquivo(caminho: &Path, conteudo: &str, o_que: &str) -> Result<(), ErroCli> {
    fs::write(caminho, conteudo).map_err(|e| {
        ErroCli::dados(format!(
            "não foi possível gravar {o_que} «{}»: {e}",
            caminho.display()
        ))
    })
}

struct OpcoesCava<'a> {
    arquivo: &'a str,
    saida_csv: Option<&'a str>,
    saida_xml: Option<&'a str>,
    terreno_final: Option<&'a str>,
    passo_conferencia: f64,
}

fn parsear_opcoes<'a>(args: &'a [String]) -> Result<OpcoesCava<'a>, ErroCli> {
    let mut arquivo: Option<&'a str> = None;
    let mut saida_csv: Option<&'a str> = None;
    let mut saida_xml: Option<&'a str> = None;
    let mut terreno_final: Option<&'a str> = None;
    let mut passo_conferencia = PASSO_CONFERENCIA_PADRAO;
    let mut tem_passo = false;

    let mut i = 0;
    while i < args.len() {
        let Some(arg) = args.get(i) else {
            break;
        };
        match arg.as_str() {
            "--saida-csv" => {
                if saida_csv.is_some() {
                    return Err(ErroCli::uso("flag `--saida-csv` repetida"));
                }
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| ErroCli::uso("faltou o caminho após `--saida-csv`"))?;
                saida_csv = Some(val.as_str());
            }
            "--saida-xml" => {
                if saida_xml.is_some() {
                    return Err(ErroCli::uso("flag `--saida-xml` repetida"));
                }
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| ErroCli::uso("faltou o caminho após `--saida-xml`"))?;
                saida_xml = Some(val.as_str());
            }
            "--terreno-final" => {
                if terreno_final.is_some() {
                    return Err(ErroCli::uso("flag `--terreno-final` repetida"));
                }
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| ErroCli::uso("faltou o caminho após `--terreno-final`"))?;
                terreno_final = Some(val.as_str());
            }
            "--passo-conferencia" => {
                if tem_passo {
                    return Err(ErroCli::uso("flag `--passo-conferencia` repetida"));
                }
                tem_passo = true;
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| ErroCli::uso("faltou o número após `--passo-conferencia`"))?;
                let p = ler_numero(val).ok_or_else(|| {
                    ErroCli::uso(format!("`--passo-conferencia` inválido: «{val}»"))
                })?;
                if !p.is_finite() || p <= tol::COMPRIMENTO {
                    return Err(ErroCli::uso(
                        "`--passo-conferencia` deve ser maior que zero",
                    ));
                }
                passo_conferencia = p;
            }
            outro if outro.starts_with('-') => {
                return Err(ErroCli::uso(format!("opção desconhecida: `{outro}`")));
            }
            pos => {
                if arquivo.is_some() {
                    return Err(ErroCli::uso(format!(
                        "argumento posicional inesperado: `{pos}`"
                    )));
                }
                arquivo = Some(pos);
            }
        }
        i += 1;
    }

    let arquivo = arquivo.ok_or_else(|| ErroCli::uso("faltou o arquivo `<arquivo.cava>`"))?;
    Ok(OpcoesCava {
        arquivo,
        saida_csv,
        saida_xml,
        terreno_final,
        passo_conferencia,
    })
}

/// Executa o subcomando `trsul-civil cava ...` (sem o `"cava"` inicial).
pub fn cava(args: &[String]) -> Result<Corpo, ErroCli> {
    let opcoes = parsear_opcoes(args)?;
    let caminho = Path::new(opcoes.arquivo);
    let texto = ler_texto(caminho, "a definição da cava")?;
    let pasta = caminho
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let def = CavaDefinicao::ler(&texto, pasta)
        .map_err(|e| ErroCli::dados(format!("{}: {e}", caminho.display())))?;
    let mut res = calcular_cava_definicao(&def, opcoes.passo_conferencia)?;

    if let Some(csv_path) = opcoes.saida_csv {
        gravar_arquivo(Path::new(csv_path), &res.csv, "o CSV da cava")?;
    }

    let nome_proj = caminho
        .file_stem()
        .and_then(|n| n.to_str())
        .unwrap_or("cava");
    if let Some(xml_path) = opcoes.saida_xml {
        let xml = landxml_da_cava(
            res.terreno.origem(),
            nome_proj,
            carimbo_atual(),
            res.cava.escavacao(),
            None,
        )?;
        gravar_arquivo(Path::new(xml_path), &xml, "o LandXML da cava")?;
    }

    if let Some(tf_path) = opcoes.terreno_final {
        let (tf, avisos_col) = terreno_final_da_cava(&res.terreno, &res.cava)?;
        res.avisos.extend(avisos_da_colagem(&avisos_col));
        let xml = landxml_da_cava(
            res.terreno.origem(),
            nome_proj,
            carimbo_atual(),
            res.cava.escavacao(),
            Some(&tf),
        )?;
        gravar_arquivo(Path::new(tf_path), &xml, "o LandXML do terreno final")?;
    }

    Ok(Corpo {
        csv: res.csv,
        avisos: res.avisos,
    })
}

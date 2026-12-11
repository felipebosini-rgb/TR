//! Comando `comparar`: compara duas superfícies TIN de arquivos LandXML (área em planta comum,
//! volumes em que B está acima e abaixo de A, estatísticas de diferença de cota `B − A` em grade
//! regular e veredito opcional pela tolerância D5 de 0,1%).

use std::path::Path;

use civil_base::{Ponto2, tol};
use civil_superficie::{Superficie, Tin, integrar};

use crate::comum::{Corpo, ErroCli, aviso_da_superficie, ler_texto, nomes};
use crate::formato::{CASAS_METRICAS, fixo, ler_numero};

/// Passo padrão da grade de amostragem de cota, em metros.
pub const PASSO_PADRAO: f64 = 1.0;

/// Critério percentual de aceite do veredito (D5 do projeto) para a comparação de volume entre
/// superfícies, em porcentagem (`0,1%`); não é um epsilon numérico de [`civil_base::tol`].
pub const TOLERANCIA_VEREDITO_PCT: f64 = 0.1;

/// Teto de pontos da grade regular, para evitar estouro de memória ou tempo com `--passo` minúsculo.
const MAX_PONTOS_GRADE: usize = 4_000_000;

/// Veredito da comparação contra o volume de referência (tolerância D5: `<= 0,1%`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VereditoComparacao {
    /// Diferença relativa de volume dentro da tolerância (`<= 0,1%`).
    Dentro,
    /// Diferença relativa de volume acima da tolerância (`> 0,1%`).
    Fora,
}

impl VereditoComparacao {
    /// Texto gravado no CSV (`dentro` ou `fora`).
    pub const fn texto(self) -> &'static str {
        match self {
            Self::Dentro => "dentro",
            Self::Fora => "fora",
        }
    }
}

/// Resultado numérico da comparação entre duas superfícies TIN (`A` e `B`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResultadoComparacao {
    /// Área em planta comum às duas superfícies (`A ∩ B`), em m².
    pub area_comum: f64,
    /// Volume em que B está acima de A (`∫ max(B − A, 0)` sobre `A ∩ B`), em m³.
    pub volume_b_acima_a: f64,
    /// Volume em que B está abaixo de A (`∫ max(A − B, 0)` sobre `A ∩ B`), em m³.
    pub volume_b_abaixo_a: f64,
    /// Maior diferença `B − A` na grade sobre a área comum, em m.
    pub diferenca_maxima: f64,
    /// Menor diferença `B − A` na grade sobre a área comum, em m.
    pub diferenca_minima: f64,
    /// Média aritmética de `B − A` na grade sobre a área comum, em m.
    pub diferenca_media: f64,
    /// Média quadrática (RMS) de `B − A` na grade sobre a área comum, em m.
    pub diferenca_rms: f64,
    /// Coordenada Norte (Y global) do ponto de maior `|B − A|` na grade, em m.
    pub ponto_maior_diferenca_norte: f64,
    /// Coordenada Leste (X global) do ponto de maior `|B − A|` na grade, em m.
    pub ponto_maior_diferenca_leste: f64,
    /// Quantidade de pontos da grade que caíram na área comum.
    pub pontos_grade: usize,
    /// Volume de referência informado (`--volume-referencia`), em m³, se houver.
    pub volume_referencia: Option<f64>,
    /// `(volume_b_acima_a + volume_b_abaixo_a) / volume_referencia * 100`, em %, se houver.
    pub diferenca_volume_pct: Option<f64>,
    /// Veredito (`dentro` se `<= 0,1%`, `fora` caso contrário), se houver `--volume-referencia`.
    pub veredito: Option<VereditoComparacao>,
}

/// Soma compensada (Neumaier) para reduzir erro de arredondamento em grades grandes.
#[derive(Default)]
struct SomaCompensada {
    soma: f64,
    comp: f64,
}

impl SomaCompensada {
    fn somar(&mut self, x: f64) {
        let t = self.soma + x;
        if self.soma.abs() >= x.abs() {
            self.comp += (self.soma - t) + x;
        } else {
            self.comp += (x - t) + self.soma;
        }
        self.soma = t;
    }

    fn valor(&self) -> f64 {
        self.soma + self.comp
    }
}

/// Argumentos já interpretados do subcomando `comparar`.
struct ArgsComparar<'a> {
    caminho_a: &'a str,
    superficie_a: &'a str,
    caminho_b: &'a str,
    superficie_b: &'a str,
    passo: f64,
    volume_referencia: Option<f64>,
}

/// Interpreta os argumentos depois de `comparar`.
fn ler_args(args: &[String]) -> Result<ArgsComparar<'_>, ErroCli> {
    let mut posicionais: Vec<&str> = Vec::new();
    let mut passo: Option<f64> = None;
    let mut volume_referencia: Option<f64> = None;
    let mut i = 0;

    while let Some(arg) = args.get(i) {
        if let Some(v) = arg.strip_prefix("--passo=") {
            if passo.is_some() {
                return Err(ErroCli::uso("opção `--passo` repetida"));
            }
            passo = Some(ler_numero_opcao("--passo", v)?);
            i += 1;
        } else if arg == "--passo" {
            if passo.is_some() {
                return Err(ErroCli::uso("opção `--passo` repetida"));
            }
            let Some(v) = args.get(i + 1) else {
                return Err(ErroCli::uso("faltou o valor de `--passo`"));
            };
            passo = Some(ler_numero_opcao("--passo", v)?);
            i += 2;
        } else if let Some(v) = arg.strip_prefix("--volume-referencia=") {
            if volume_referencia.is_some() {
                return Err(ErroCli::uso("opção `--volume-referencia` repetida"));
            }
            volume_referencia = Some(ler_numero_opcao("--volume-referencia", v)?);
            i += 1;
        } else if arg == "--volume-referencia" {
            if volume_referencia.is_some() {
                return Err(ErroCli::uso("opção `--volume-referencia` repetida"));
            }
            let Some(v) = args.get(i + 1) else {
                return Err(ErroCli::uso("faltou o valor de `--volume-referencia`"));
            };
            volume_referencia = Some(ler_numero_opcao("--volume-referencia", v)?);
            i += 2;
        } else if arg.starts_with("--") {
            return Err(ErroCli::uso(format!("opção desconhecida: `{arg}`")));
        } else {
            posicionais.push(arg.as_str());
            i += 1;
        }
    }

    let [caminho_a, superficie_a, caminho_b, superficie_b] = posicionais.as_slice() else {
        return Err(ErroCli::uso(
            "`comparar` leva 4 argumentos: <A.xml> <SUPERFICIE_A> <B.xml> <SUPERFICIE_B>",
        ));
    };

    Ok(ArgsComparar {
        caminho_a,
        superficie_a,
        caminho_b,
        superficie_b,
        passo: passo.unwrap_or(PASSO_PADRAO),
        volume_referencia,
    })
}

fn ler_numero_opcao(opcao: &str, texto: &str) -> Result<f64, ErroCli> {
    ler_numero(texto)
        .ok_or_else(|| ErroCli::dados(format!("`{opcao}`: número inválido: «{texto}»")))
}

/// Ponto de entrada do despacho em [`crate::executar`] para o subcomando `comparar`.
pub(crate) fn executar_comparar(args: &[String]) -> Result<Corpo, ErroCli> {
    let a = ler_args(args)?;
    comparar(
        a.caminho_a,
        a.superficie_a,
        a.caminho_b,
        a.superficie_b,
        a.passo,
        a.volume_referencia,
    )
}

/// Lê uma superfície pelo nome em um LandXML (leitor tolerante); erro lista as existentes.
fn carregar_superficie(caminho: &str, nome: &str) -> Result<(Tin, Option<String>), ErroCli> {
    let path = Path::new(caminho);
    let texto = ler_texto(path, "o LandXML")?;
    let arquivo = civil_landxml::ler_tolerante(&texto, None)
        .map_err(|e| ErroCli::dados(format!("{caminho}: {e}")))?;
    let sup = arquivo
        .superficies
        .iter()
        .find(|s| s.nome == nome)
        .ok_or_else(|| {
            ErroCli::dados(format!(
                "a superfície «{nome}» não existe no LandXML «{caminho}»; existentes: {}",
                nomes(arquivo.superficies.iter().map(|s| s.nome.as_str()))
            ))
        })?;
    let aviso = aviso_da_superficie(&sup.nome, &sup.avisos);
    Ok((sup.tin.clone(), aviso))
}

/// Compara duas superfícies de arquivos LandXML e devolve o resultado numérico e os avisos.
///
/// # Erros
/// Arquivo inexistente ou LandXML inválido, superfície não encontrada (listando as existentes),
/// `--passo <= 0`, `--volume-referencia <= 0`, superfícies sem sobreposição em planta ou erro do
/// integrador entre superfícies (código 1).
pub fn comparar_arquivos(
    caminho_a: &str,
    nome_a: &str,
    caminho_b: &str,
    nome_b: &str,
    passo: f64,
    volume_referencia: Option<f64>,
) -> Result<(ResultadoComparacao, Vec<String>), ErroCli> {
    validar_parametros(passo, volume_referencia)?;
    let (tin_a, aviso_a) = carregar_superficie(caminho_a, nome_a)?;
    let (tin_b, aviso_b) = carregar_superficie(caminho_b, nome_b)?;
    let resultado = comparar_tins(&tin_a, nome_a, &tin_b, nome_b, passo, volume_referencia)?;
    let mut avisos = Vec::new();
    if let Some(a) = aviso_a {
        avisos.push(a);
    }
    if let Some(b) = aviso_b {
        avisos.push(b);
    }
    Ok((resultado, avisos))
}

/// Compara duas superfícies de arquivos LandXML e devolve o CSV formatado e os avisos.
///
/// # Erros
/// Os mesmos de [`comparar_arquivos`] (código 1).
pub fn comparar(
    caminho_a: &str,
    nome_a: &str,
    caminho_b: &str,
    nome_b: &str,
    passo: f64,
    volume_referencia: Option<f64>,
) -> Result<Corpo, ErroCli> {
    let (resultado, avisos) = comparar_arquivos(
        caminho_a,
        nome_a,
        caminho_b,
        nome_b,
        passo,
        volume_referencia,
    )?;
    Ok(Corpo {
        csv: csv_da_comparacao(&resultado),
        avisos,
    })
}

fn validar_parametros(passo: f64, volume_referencia: Option<f64>) -> Result<(), ErroCli> {
    if !(passo.is_finite() && passo > 0.0) {
        return Err(ErroCli::dados("`--passo` deve ser maior que zero"));
    }
    if let Some(v) = volume_referencia
        && !(v.is_finite() && v > 0.0)
    {
        return Err(ErroCli::dados(
            "`--volume-referencia` deve ser maior que zero",
        ));
    }
    Ok(())
}

/// Compara duas superfícies [`Tin`] já carregadas em memória.
///
/// Usa [`civil_superficie::integrar`] para área comum e volumes (sem fórmula nova) e amostra
/// `B − A` numa grade regular de `passo` metros sobre a caixa comum em coordenadas globais.
///
/// # Erros
/// `passo <= 0`, `volume_referencia <= 0`, superfícies sem sobreposição em planta, grade acima do
/// limite de pontos ou erro do integrador entre superfícies (código 1).
pub fn comparar_tins(
    a: &Tin,
    nome_a: &str,
    b: &Tin,
    nome_b: &str,
    passo: f64,
    volume_referencia: Option<f64>,
) -> Result<ResultadoComparacao, ErroCli> {
    validar_parametros(passo, volume_referencia)?;

    // `integrar(A, None, B)` integra sobre `B ∩ A`:
    // - `area_dentro_do_terreno` = área em planta comum (`A ∩ B`);
    // - `aterro` = `∫ max(B − A, 0)` (volume em que B está acima de A);
    // - `corte_total` = `∫ max(A − B, 0)` (volume em que B está abaixo de A).
    let vol = integrar(a, None, b)
        .map_err(|e| ErroCli::dados(format!("volume entre superfícies: {e}")))?;

    let area_comum = vol.area_dentro_do_terreno;
    if tol::nulo_area(area_comum) {
        return Err(ErroCli::dados(format!(
            "as superfícies «{nome_a}» e «{nome_b}» não se sobrepõem em planta"
        )));
    }

    let (Some(lim_a), Some(lim_b)) = (a.limite(), b.limite()) else {
        return Err(ErroCli::dados(format!(
            "as superfícies «{nome_a}» e «{nome_b}» não se sobrepõem em planta"
        )));
    };
    let min_a = a.origem().para_global2(lim_a.min());
    let max_a = a.origem().para_global2(lim_a.max());
    let min_b = b.origem().para_global2(lim_b.min());
    let max_b = b.origem().para_global2(lim_b.max());
    let xmin = min_a.x.max(min_b.x);
    let xmax = max_a.x.min(max_b.x);
    let ymin = min_a.y.max(min_b.y);
    let ymax = max_a.y.min(max_b.y);
    if xmax < xmin || ymax < ymin {
        return Err(ErroCli::dados(format!(
            "as superfícies «{nome_a}» e «{nome_b}» não se sobrepõem em planta"
        )));
    }

    let passos_x = ((xmax - xmin) / passo).floor();
    let passos_y = ((ymax - ymin) / passo).floor();
    if !(passos_x.is_finite() && passos_y.is_finite() && passos_x >= 0.0 && passos_y >= 0.0) {
        return Err(ErroCli::dados(
            "`--passo` inválido para a extensão das superfícies",
        ));
    }
    if passos_x > MAX_PONTOS_GRADE as f64 || passos_y > MAX_PONTOS_GRADE as f64 {
        return Err(ErroCli::dados(format!(
            "grade muito fina (passa de {MAX_PONTOS_GRADE} pontos): aumente `--passo`"
        )));
    }
    let nx = (passos_x as usize).saturating_add(1);
    let ny = (passos_y as usize).saturating_add(1);
    if nx.saturating_mul(ny) > MAX_PONTOS_GRADE {
        return Err(ErroCli::dados(format!(
            "grade muito fina ({} pontos, limite {MAX_PONTOS_GRADE}): aumente `--passo`",
            nx.saturating_mul(ny)
        )));
    }

    let mut contagem: usize = 0;
    let mut soma = SomaCompensada::default();
    let mut soma_quadrados = SomaCompensada::default();
    let mut maxima = f64::NEG_INFINITY;
    let mut minima = f64::INFINITY;
    let mut maior_abs: Option<(f64, Ponto2)> = None;

    for iy in 0..ny {
        let y = (ymin + iy as f64 * passo).min(ymax);
        for ix in 0..nx {
            let x = (xmin + ix as f64 * passo).min(xmax);
            let global = Ponto2::novo(x, y);
            let pa = a.origem().para_local2(global);
            let pb = b.origem().para_local2(global);
            let (Some(za), Some(zb)) = (a.cota(pa), b.cota(pb)) else {
                continue;
            };
            let dif = zb - za;
            contagem += 1;
            soma.somar(dif);
            soma_quadrados.somar(dif * dif);
            if dif > maxima {
                maxima = dif;
            }
            if dif < minima {
                minima = dif;
            }
            let modulo = dif.abs();
            if maior_abs.is_none_or(|(m, _)| modulo > m) {
                maior_abs = Some((modulo, global));
            }
        }
    }

    let Some((_, ponto_maior)) = maior_abs else {
        return Err(ErroCli::dados(format!(
            "nenhum ponto da grade de passo {} m caiu na área comum: diminua `--passo`",
            fixo(passo, CASAS_METRICAS)
        )));
    };

    let n = contagem as f64;
    let diferenca_media = soma.valor() / n;
    let diferenca_rms = (soma_quadrados.valor() / n).max(0.0).sqrt();
    let volume_b_acima_a = vol.aterro;
    let volume_b_abaixo_a = vol.corte_total;

    let (diferenca_volume_pct, veredito) = match volume_referencia {
        Some(v) => {
            let pct = ((volume_b_acima_a + volume_b_abaixo_a) / v) * 100.0;
            let ver = if pct <= TOLERANCIA_VEREDITO_PCT {
                VereditoComparacao::Dentro
            } else {
                VereditoComparacao::Fora
            };
            (Some(pct), Some(ver))
        }
        None => (None, None),
    };

    Ok(ResultadoComparacao {
        area_comum,
        volume_b_acima_a,
        volume_b_abaixo_a,
        diferenca_maxima: maxima,
        diferenca_minima: minima,
        diferenca_media,
        diferenca_rms,
        ponto_maior_diferenca_norte: ponto_maior.y,
        ponto_maior_diferenca_leste: ponto_maior.x,
        pontos_grade: contagem,
        volume_referencia,
        diferenca_volume_pct,
        veredito,
    })
}

const CABECALHO_COMPARAR: &str = "grandeza;valor;unidade\n";

fn linha_csv(t: &mut String, grandeza: &str, valor: &str, unidade: &str) {
    t.push_str(grandeza);
    t.push(';');
    t.push_str(valor);
    t.push(';');
    t.push_str(unidade);
    t.push('\n');
}

/// Formata o resultado da comparação em CSV (`grandeza;valor;unidade`), com vírgula decimal e
/// 3 casas métricas.
pub fn csv_da_comparacao(r: &ResultadoComparacao) -> String {
    let mut t = String::from(CABECALHO_COMPARAR);
    linha_csv(
        &mut t,
        "area_comum",
        &fixo(r.area_comum, CASAS_METRICAS),
        "m2",
    );
    linha_csv(
        &mut t,
        "volume_b_acima_a",
        &fixo(r.volume_b_acima_a, CASAS_METRICAS),
        "m3",
    );
    linha_csv(
        &mut t,
        "volume_b_abaixo_a",
        &fixo(r.volume_b_abaixo_a, CASAS_METRICAS),
        "m3",
    );
    linha_csv(
        &mut t,
        "diferenca_maxima",
        &fixo(r.diferenca_maxima, CASAS_METRICAS),
        "m",
    );
    linha_csv(
        &mut t,
        "diferenca_minima",
        &fixo(r.diferenca_minima, CASAS_METRICAS),
        "m",
    );
    linha_csv(
        &mut t,
        "diferenca_media",
        &fixo(r.diferenca_media, CASAS_METRICAS),
        "m",
    );
    linha_csv(
        &mut t,
        "diferenca_rms",
        &fixo(r.diferenca_rms, CASAS_METRICAS),
        "m",
    );
    linha_csv(
        &mut t,
        "ponto_maior_diferenca_norte",
        &fixo(r.ponto_maior_diferenca_norte, CASAS_METRICAS),
        "m",
    );
    linha_csv(
        &mut t,
        "ponto_maior_diferenca_leste",
        &fixo(r.ponto_maior_diferenca_leste, CASAS_METRICAS),
        "m",
    );
    linha_csv(&mut t, "pontos_grade", &r.pontos_grade.to_string(), "");
    if let (Some(v_ref), Some(pct), Some(ver)) =
        (r.volume_referencia, r.diferenca_volume_pct, r.veredito)
    {
        linha_csv(
            &mut t,
            "volume_referencia",
            &fixo(v_ref, CASAS_METRICAS),
            "m3",
        );
        linha_csv(
            &mut t,
            "diferenca_volume_pct",
            &fixo(pct, CASAS_METRICAS),
            "%",
        );
        linha_csv(&mut t, "veredito", ver.texto(), "");
    }
    t
}

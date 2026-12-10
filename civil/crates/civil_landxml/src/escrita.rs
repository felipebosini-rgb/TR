//! Escrita de LandXML 1.2: superfície (TIN), alinhamento (eixo em planta) e perfil de projeto.
//!
//! É o caminho de volta ao Civil 3D. O que [`escrever`] grava, o leitor desta crate lê de
//! volta (ida e volta). Convenções:
//!
//! - Ponto escrito como "norte leste" ou "norte leste cota", em coordenada GLOBAL. A troca de
//!   `x` (leste) e `y` (norte) fica só em [`norte_leste`], o inverso de
//!   `xml::ponto_de_norte_leste`.
//! - Número: `Display` do `f64` do Rust, o menor texto que relê o mesmo valor, sem expoente.
//!   NaN e infinito são erro ([`ErroEscrita`]); `-0.0` sai `0`.
//! - Texto (nomes e projeto): `&`, `<`, `>`, `"` e `'` viram entidades; caractere abaixo de
//!   U+0020, U+FFFE e U+FFFF viram espaço (tab e quebra de linha inclusive).
//! - `dir` da reta: ângulo a partir do leste, anti-horário, em graus, que é o que o Civil 3D
//!   grava (uma reta quase para o norte tem `dir` perto de 90).
//! - Superfície: vértices de mesmos bits (coordenada local) viram um único `P`, com ids de 1 em
//!   diante na ordem da primeira aparição.
//! - Sem relógio: data e hora entram por [`Carimbo`], o que deixa a saída reprodutível.
//! - Nomes de superfície, alinhamento e perfil ficam a cargo de quem chama.

use std::collections::HashMap;
use std::fmt;

use civil_alinhamento::{Eixo, EixoPlanta, ElementoNoEixo, ElementoPlanta, PerfilProjeto};
use civil_base::{Origem, Ponto2, Ponto3, tol};
use civil_superficie::{Superficie, Tin};

/// Data e hora de uma escrita, em UTC, para os atributos `date` e `time` da raiz.
#[derive(Debug, Clone)]
pub struct Carimbo {
    /// Data no formato `AAAA-MM-DD`.
    pub data: String,
    /// Hora no formato `HH:MM:SS`.
    pub hora: String,
}

impl Carimbo {
    /// Carimbo do instante dado em segundos desde 1970-01-01 UTC. A função não lê o relógio:
    /// quem chama decide o instante.
    pub fn de_segundos_unix(segundos: u64) -> Carimbo {
        const SEGUNDOS_POR_DIA: u64 = 86_400;
        let dias = (segundos / SEGUNDOS_POR_DIA) as i64;
        let resto = segundos % SEGUNDOS_POR_DIA;
        let (ano, mes, dia) = data_de_dias(dias);
        let (hora, minuto, segundo) = (resto / 3_600, resto % 3_600 / 60, resto % 60);
        Carimbo {
            data: format!("{ano:04}-{mes:02}-{dia:02}"),
            hora: format!("{hora:02}:{minuto:02}:{segundo:02}"),
        }
    }
}

/// Ano, mês e dia de uma contagem de dias desde 1970-01-01 (algoritmo de Howard Hinnant, o
/// inverso de "dias desde a data civil").
fn data_de_dias(dias: i64) -> (i64, i64, i64) {
    let z = dias + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let dia = doy - (153 * mp + 2) / 5 + 1;
    let mes = if mp < 10 { mp + 3 } else { mp - 9 };
    let ano = yoe + era * 400 + i64::from(mes <= 2);
    (ano, mes, dia)
}

/// Superfície a escrever: o nome e a TIN. Os vértices saem na origem da própria TIN
/// ([`Tin::origem`]), não na de [`Exportacao::origem`].
#[derive(Debug, Clone)]
pub struct SuperficieExportada<'a> {
    /// Nome da `Surface` no arquivo.
    pub nome: &'a str,
    /// A TIN a escrever.
    pub tin: &'a Tin,
}

/// Perfil de projeto a escrever, com o nome do `ProfAlign`.
#[derive(Debug, Clone)]
pub struct PerfilExportado<'a> {
    /// Nome do `Profile` e do `ProfAlign`.
    pub nome: &'a str,
    /// O perfil; as estações são escritas como estão (absolutas).
    pub perfil: &'a PerfilProjeto,
}

/// Alinhamento a escrever: o eixo em planta e, se houver, o perfil de projeto.
#[derive(Debug, Clone)]
pub struct AlinhamentoExportado<'a> {
    /// Nome do `Alignment` no arquivo.
    pub nome: &'a str,
    /// Eixo em coordenadas locais de [`Exportacao::origem`].
    pub eixo: &'a EixoPlanta,
    /// Perfil de projeto do alinhamento, se houver.
    pub perfil: Option<PerfilExportado<'a>>,
}

/// O que escrever num LandXML: origem, cabeçalho e superfícies e alinhamentos, na ordem dos
/// `Vec`.
#[derive(Debug, Clone)]
pub struct Exportacao<'a> {
    /// Origem das coordenadas LOCAIS do eixo. As superfícies usam a origem da própria TIN.
    pub origem: Origem,
    /// Nome do projeto, que vai em `<Project name="...">`.
    pub projeto: &'a str,
    /// Data e hora da escrita.
    pub carimbo: Carimbo,
    /// Superfícies, na ordem em que saem. Vazio: não há `<Surfaces>`.
    pub superficies: Vec<SuperficieExportada<'a>>,
    /// Alinhamentos, na ordem em que saem. Vazio: não há `<Alignments>`.
    pub alinhamentos: Vec<AlinhamentoExportado<'a>>,
}

/// Erro de escrita: um valor que não cabe num LandXML (NaN ou infinito).
#[derive(Debug, Clone, PartialEq)]
pub enum ErroEscrita {
    /// Valor não finito. O texto diz onde, por exemplo «superfície «X», ponto 7».
    NaoFinito(String),
}

impl fmt::Display for ErroEscrita {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ErroEscrita::NaoFinito(onde) => write!(f, "valor não finito em {onde}"),
        }
    }
}

impl std::error::Error for ErroEscrita {}

/// Escreve o LandXML 1.2 da exportação, com quebras de linha `\n`.
///
/// # Erros
/// [`ErroEscrita::NaoFinito`] se algum número do arquivo não for finito (a mensagem diz onde).
/// Nenhum texto parcial é devolvido.
pub fn escrever(e: &Exportacao<'_>) -> Result<String, ErroEscrita> {
    let mut t = String::new();
    t.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    t.push_str(&format!(
        "<LandXML xmlns=\"http://www.landxml.org/schema/LandXML-1.2\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:schemaLocation=\"http://www.landxml.org/schema/LandXML-1.2 http://www.landxml.org/schema/LandXML-1.2/LandXML-1.2.xsd\" date=\"{}\" time=\"{}\" version=\"1.2\" language=\"English\" readOnly=\"false\">\n",
        e.carimbo.data, e.carimbo.hora
    ));
    t.push_str("  <Units>\n    <Metric areaUnit=\"squareMeter\" linearUnit=\"meter\" volumeUnit=\"cubicMeter\" temperatureUnit=\"celsius\" pressureUnit=\"milliBars\" diameterUnit=\"millimeter\" angularUnit=\"decimal degrees\" directionUnit=\"decimal degrees\"/>\n  </Units>\n");
    t.push_str(&format!("  <Project name=\"{}\"/>\n", escapar(e.projeto)));
    t.push_str(&format!(
        "  <Application name=\"TRSul CAD\" desc=\"extensão civil TRSul\" manufacturer=\"TRSul\" version=\"{}\"/>\n",
        env!("CARGO_PKG_VERSION")
    ));
    if !e.superficies.is_empty() {
        t.push_str("  <Surfaces>\n");
        for s in &e.superficies {
            t.push_str(&superficie(s)?);
        }
        t.push_str("  </Surfaces>\n");
    }
    if !e.alinhamentos.is_empty() {
        t.push_str("  <Alignments name=\"\">\n");
        for a in &e.alinhamentos {
            t.push_str(&alinhamento(e.origem, a)?);
        }
        t.push_str("  </Alignments>\n");
    }
    t.push_str("</LandXML>\n");
    Ok(t)
}

/// Número do LandXML: `Display` do `f64`. `-0.0` sai `0`; NaN e infinito são erro, com `onde`.
fn num(v: f64, onde: &str) -> Result<String, ErroEscrita> {
    if !v.is_finite() {
        return Err(ErroEscrita::NaoFinito(onde.to_owned()));
    }
    let v = if v.abs() > 0.0 { v } else { 0.0 };
    Ok(format!("{v}"))
}

/// Texto para o XML: as cinco entidades, e caractere abaixo de U+0020, U+FFFE e U+FFFF vira
/// espaço.
fn escapar(s: &str) -> String {
    let mut t = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => t.push_str("&amp;"),
            '<' => t.push_str("&lt;"),
            '>' => t.push_str("&gt;"),
            '"' => t.push_str("&quot;"),
            '\'' => t.push_str("&apos;"),
            c if c < ' ' => t.push(' '),
            // fora do conjunto `Char` do XML 1.0 (surrogates o Rust já não deixa entrar)
            '\u{FFFE}' | '\u{FFFF}' => t.push(' '),
            c => t.push(c),
        }
    }
    t
}

/// "norte leste" de um ponto de planta em coordenada global (`x` leste, `y` norte). Esta é a
/// única função que troca x e y na escrita; é o inverso de `xml::ponto_de_norte_leste`.
fn norte_leste(p: Ponto2, onde: &str) -> Result<String, ErroEscrita> {
    Ok(format!("{} {}", num(p.y, onde)?, num(p.x, onde)?))
}

/// "norte leste cota" de um ponto global.
fn norte_leste_cota(p: Ponto3, onde: &str) -> Result<String, ErroEscrita> {
    Ok(format!(
        "{} {}",
        norte_leste(p.xy(), onde)?,
        num(p.z, onde)?
    ))
}

/// Bits de uma coordenada local para a solda: `-0.0` vira `0.0`, para que dois zeros de sinal
/// trocado sejam o mesmo vértice.
fn bits_da_solda(v: f64) -> u64 {
    let v = if v.abs() > 0.0 { v } else { 0.0 };
    v.to_bits()
}

/// Um `Surface` em TIN: vértices soldados por bits, faces na ordem da TIN.
fn superficie(s: &SuperficieExportada<'_>) -> Result<String, ErroEscrita> {
    let origem = s.tin.origem();
    let mut ids: HashMap<(u64, u64, u64), usize> = HashMap::new();
    let mut globais: Vec<Ponto3> = Vec::new();
    let mut faces: Vec<String> = Vec::new();
    for tri in s.tin.triangulos() {
        let mut face = String::new();
        for (k, p) in tri.into_iter().enumerate() {
            let chave = (bits_da_solda(p.x), bits_da_solda(p.y), bits_da_solda(p.z));
            let id = *ids.entry(chave).or_insert_with(|| {
                globais.push(origem.para_global(p));
                globais.len()
            });
            if k > 0 {
                face.push(' ');
            }
            face.push_str(&id.to_string());
        }
        faces.push(face);
    }
    let zmin = globais.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
    let zmax = globais
        .iter()
        .map(|p| p.z)
        .fold(f64::NEG_INFINITY, f64::max);
    let onde_superficie = format!("superfície «{}»", s.nome);
    let mut t = format!(
        "    <Surface name=\"{}\">\n      <Definition surfType=\"TIN\" elevMin=\"{}\" elevMax=\"{}\">\n        <Pnts>\n",
        escapar(s.nome),
        num(zmin, &format!("{onde_superficie}, elevação mínima"))?,
        num(zmax, &format!("{onde_superficie}, elevação máxima"))?
    );
    for (i, g) in globais.iter().enumerate() {
        let id = i + 1;
        let onde = format!("{onde_superficie}, ponto {id}");
        t.push_str(&format!(
            "          <P id=\"{id}\">{}</P>\n",
            norte_leste_cota(*g, &onde)?
        ));
    }
    t.push_str("        </Pnts>\n        <Faces>\n");
    for f in &faces {
        t.push_str(&format!("          <F>{f}</F>\n"));
    }
    t.push_str("        </Faces>\n      </Definition>\n    </Surface>\n");
    Ok(t)
}

/// Um `Alignment`: `CoordGeom` com as tangentes e os arcos do eixo, e o perfil, se houver.
fn alinhamento(origem: Origem, a: &AlinhamentoExportado<'_>) -> Result<String, ErroEscrita> {
    let eixo = a.eixo;
    let onde = format!("alinhamento «{}»", a.nome);
    let mut t = format!(
        "    <Alignment name=\"{}\" length=\"{}\" staStart=\"{}\">\n      <CoordGeom>\n",
        escapar(a.nome),
        num(Eixo::comprimento(eixo), &onde)?,
        num(eixo.estaca_inicial().0, &onde)?
    );
    for el in eixo.elementos() {
        t.push_str(&elemento(origem, el, &onde)?);
    }
    t.push_str("      </CoordGeom>\n");
    if let Some(p) = &a.perfil {
        t.push_str(&perfil(p, &onde)?);
    }
    t.push_str("    </Alignment>\n");
    Ok(t)
}

/// Um elemento do eixo: `Line` com `dir` (a partir do leste, anti-horário) ou `Curve`.
fn elemento(origem: Origem, el: &ElementoNoEixo, onde: &str) -> Result<String, ErroEscrita> {
    let comprimento = num(el.comprimento(), onde)?;
    match el.elemento() {
        ElementoPlanta::Reta { a, b } => {
            let (a, b) = (origem.para_global2(a), origem.para_global2(b));
            let graus = (b.y - a.y).atan2(b.x - a.x).to_degrees().rem_euclid(360.0);
            // ângulo negativo minúsculo cai em 360.0 após o `rem_euclid`: é zero
            let graus = if graus >= 360.0 { 0.0 } else { graus };
            Ok(format!(
                "        <Line dir=\"{}\" length=\"{comprimento}\">\n          <Start>{}</Start>\n          <End>{}</End>\n        </Line>\n",
                num(graus, onde)?,
                norte_leste(a, onde)?,
                norte_leste(b, onde)?
            ))
        }
        ElementoPlanta::Arco {
            inicio,
            centro,
            fim,
            horario,
        } => {
            let (i, c, f) = (
                origem.para_global2(inicio),
                origem.para_global2(centro),
                origem.para_global2(fim),
            );
            let rot = if horario { "cw" } else { "ccw" };
            let raio = num(c.distancia(i), onde)?;
            Ok(format!(
                "        <Curve rot=\"{rot}\" crvType=\"arc\" radius=\"{raio}\" length=\"{comprimento}\">\n          <Start>{}</Start>\n          <Center>{}</Center>\n          <End>{}</End>\n        </Curve>\n",
                norte_leste(i, onde)?,
                norte_leste(c, onde)?,
                norte_leste(f, onde)?
            ))
        }
    }
}

/// Um `Profile` com um `ProfAlign`: PIV sem curva vira `PVI`; com curva, `ParaCurve`.
fn perfil(p: &PerfilExportado<'_>, onde: &str) -> Result<String, ErroEscrita> {
    let nome = escapar(p.nome);
    let mut t = format!("      <Profile name=\"{nome}\">\n        <ProfAlign name=\"{nome}\">\n");
    for piv in p.perfil.pivs() {
        let estaca = num(piv.estaca.0, onde)?;
        let cota = num(piv.cota, onde)?;
        match piv.curva {
            Some(c) if c > tol::COMPRIMENTO => t.push_str(&format!(
                "          <ParaCurve length=\"{}\">{estaca} {cota}</ParaCurve>\n",
                num(c, onde)?
            )),
            _ => t.push_str(&format!("          <PVI>{estaca} {cota}</PVI>\n")),
        }
    }
    t.push_str("        </ProfAlign>\n      </Profile>\n");
    Ok(t)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn num_recusa_nao_finito_e_zera_o_zero_negativo() {
        assert_eq!(
            num(f64::NAN, "x"),
            Err(ErroEscrita::NaoFinito("x".to_owned()))
        );
        assert_eq!(
            num(f64::INFINITY, "y"),
            Err(ErroEscrita::NaoFinito("y".to_owned()))
        );
        assert_eq!(
            num(f64::NEG_INFINITY, "z"),
            Err(ErroEscrita::NaoFinito("z".to_owned()))
        );
        assert_eq!(num(-0.0, "w").ok().as_deref(), Some("0"));
        assert_eq!(num(1.5, "v").ok().as_deref(), Some("1.5"));
    }

    #[test]
    fn escapar_trata_entidades_e_controle() {
        assert_eq!(
            escapar("a & <b> \"c\" 'd'"),
            "a &amp; &lt;b&gt; &quot;c&quot; &apos;d&apos;"
        );
        assert_eq!(escapar("x\ty\nz\r"), "x y z ");
        assert_eq!(escapar("a\u{fffe}b\u{ffff}"), "a b ");
    }

    #[test]
    fn erro_de_escrita_em_portugues() {
        let e = ErroEscrita::NaoFinito("superfície «X», ponto 7".to_owned());
        assert_eq!(e.to_string(), "valor não finito em superfície «X», ponto 7");
    }
}

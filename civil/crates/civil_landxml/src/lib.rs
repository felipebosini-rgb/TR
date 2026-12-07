//! Leitura de LandXML (superfície, eixo e perfil de projeto) para a extensão civil.
//!
//! Depende de `civil_base`, `civil_superficie`, `civil_alinhamento` e `roxmltree`. A
//! escrita de LandXML não faz parte desta versão.
//!
//! # Convenção de coordenadas
//!
//! - O LandXML escreve ponto como "norte leste \[cota\]". A troca para `x` = leste,
//!   `y` = norte, `z` = cota é feita num único lugar (`xml::ponto_de_norte_leste`).
//! - O arquivo todo usa UMA [`Origem`]. Com `origem: None`, [`ler`] usa o canto inferior
//!   esquerdo do retângulo (em x, y) dos pontos da PRIMEIRA superfície e a devolve em
//!   [`ArquivoLandXml::origem`]. Sem origem e sem superfície, o erro é
//!   [`MotivoErro::SemSuperficie`]; com origem informada, arquivo sem superfície é aceito.
//! - A [`Tin`] guarda a origem e trabalha em coordenada LOCAL. O eixo também é construído
//!   em coordenadas LOCAIS da mesma origem (cada ponto passa por
//!   [`Origem::para_local2`]), para casar com a TIN: o ponto de uma estaca do eixo e a
//!   cota da TIN usam o mesmo sistema. Para voltar a UTM, use
//!   `origem.para_global2`.
//! - Estaca: `Alignment@staStart` (0 se ausente) é a estaca inicial do eixo. As estações
//!   de `PVI` e `ParaCurve` do perfil são tomadas como ABSOLUTAS (suposição do plano, a
//!   confirmar com o arquivo real do Civil 3D). Para não aceitar calado um arquivo de
//!   estações relativas, o perfil cuja estação inicial é menor que
//!   `estaca inicial do eixo - tol` ou maior que `estaca final do eixo + tol` (sem
//!   sobreposição com o eixo) é [`MotivoErro::PerfilForaDoEixo`]. O fim do perfil não é
//!   conferido (o comprimento do eixo vem de coordenadas arredondadas, e o perfil além
//!   do eixo não estraga o cálculo). `staStart` negativo com perfil relativo (por exemplo
//!   -100 e PVI de 0 a 10) continua passando calado; só o gabarito confirma a convenção.
//! - Posição de erro: linha e coluna contam caracteres; o BOM no início do texto não conta.
//!
//! # O que é lido e o que é erro
//!
//! - Unidade: exige `Units/Metric` com `linearUnit="meter"`.
//! - `Surfaces/Surface/Definition`: `Pnts/P[id]` e `Faces/F` (três ids). Vários `Pnts` e
//!   vários `Faces` na mesma `Definition` são lidos todos. `F` com `i="1"` (ou `"true"`)
//!   é pulada. Os `id` valem dentro de cada `Surface`; `id` repetido é erro. Face que cita
//!   `id` inexistente é descartada e contada em
//!   [`AvisosTin::faces_com_indice_inexistente`].
//! - `Alignments/Alignment/CoordGeom`: `Line` e `Curve` (`rot` `cw` ou `ccw`). `Spiral`,
//!   `StaEquation` (em qualquer lugar do alinhamento), qualquer outro filho de `CoordGeom`
//!   e um segundo `CoordGeom` no mesmo alinhamento são
//!   [`MotivoErro::ElementoNaoSuportado`]. Ponto de planta sem texto e com `pntRef` (ponto
//!   por referência a `CgPoints`) é [`MotivoErro::PontoPorReferencia`].
//! - Texto com comentário ou instrução de processamento no meio: os trechos de texto são
//!   juntados por espaço (o comentário separa números).
//! - `Alignment/Profile/ProfAlign`: `PVI` e `ParaCurve` (parábola simétrica). `CircCurve` e
//!   `UnsymParaCurve` são erro. `ProfSurf` não é lido (só aparece em [`sumario`]).
//! - Só se compara o nome LOCAL das tags: qualquer namespace ou versão do LandXML serve.
//! - Números: notação de `f64` do Rust; NaN e infinito são recusados.
//! - Superfície sem pontos válidos (vazia ou degenerada) é erro de [`ler`] e bloqueia o
//!   arquivo todo, mesmo com outras superfícies boas e com `origem` informada (decisão
//!   mantida: não se importa o arquivo pela metade).
#![forbid(unsafe_code)]

mod alinhamento;
mod erro;
mod sumario;
mod superficie;
mod xml;

pub use erro::{ErroLandXml, MotivoErro};

use civil_alinhamento::{AvisoEixo, EixoPlanta, PerfilProjeto};
use civil_base::{Degeneracao, ErroCivil, Origem, Retangulo};
use civil_superficie::{AvisosTin, Tin};

use crate::xml::{abrir_com_limite, erro_em};

/// Tamanho máximo do texto aceito, em bytes (300 MB).
///
/// O `roxmltree` monta a árvore inteira em memória, com custo bem maior que o texto;
/// acima disto [`ler`] e [`sumario`] devolvem [`MotivoErro::ArquivoGrandeDemais`] antes de
/// fazer o parse.
pub const LIMITE_BYTES: usize = 300 * 1024 * 1024;

/// Resultado de [`ler`].
#[derive(Debug, Clone)]
pub struct ArquivoLandXml {
    /// Origem única do arquivo (a informada, ou a escolhida pela primeira superfície).
    pub origem: Origem,
    /// Superfícies, na ordem do arquivo.
    pub superficies: Vec<SuperficieLida>,
    /// Alinhamentos, na ordem do arquivo.
    pub alinhamentos: Vec<AlinhamentoLido>,
}

/// Uma `Surface` convertida em TIN.
#[derive(Debug, Clone)]
pub struct SuperficieLida {
    /// Atributo `name` (vazio se ausente).
    pub nome: String,
    /// A TIN, em coordenada local de [`ArquivoLandXml::origem`].
    pub tin: Tin,
    /// O que a TIN descartou ou corrigiu.
    pub avisos: AvisosTin,
}

/// Um `Alignment` convertido em eixo e perfis de projeto.
#[derive(Debug, Clone)]
pub struct AlinhamentoLido {
    /// Atributo `name` (vazio se ausente).
    pub nome: String,
    /// Eixo em planta, em coordenadas locais de [`ArquivoLandXml::origem`].
    pub eixo: EixoPlanta,
    /// Avisos da construção do eixo (quebras de direção).
    pub avisos: Vec<AvisoEixo>,
    /// Perfis de projeto (`ProfAlign`), na ordem do arquivo.
    pub perfis: Vec<PerfilLido>,
}

/// Um `ProfAlign` convertido em perfil de projeto.
#[derive(Debug, Clone)]
pub struct PerfilLido {
    /// Atributo `name` (vazio se ausente).
    pub nome: String,
    /// O perfil; estações absolutas (ver a documentação da crate).
    pub perfil: PerfilProjeto,
}

/// Resultado de [`sumario`]: o que o arquivo traz.
#[derive(Debug, Clone, PartialEq)]
pub struct Sumario {
    /// Superfícies, na ordem do arquivo.
    pub superficies: Vec<SuperficieSumario>,
    /// Alinhamentos, na ordem do arquivo.
    pub alinhamentos: Vec<AlinhamentoSumario>,
}

/// Contagens de uma `Surface`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuperficieSumario {
    /// Atributo `name` (vazio se ausente).
    pub nome: String,
    /// Quantidade de `P`.
    pub pontos: usize,
    /// Quantidade de `F` visíveis (as que [`ler`] usa).
    pub faces: usize,
    /// Quantidade de `F` com `i="1"` (puladas).
    pub faces_invisiveis: usize,
}

/// Contagens de um `Alignment`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlinhamentoSumario {
    /// Atributo `name` (vazio se ausente).
    pub nome: String,
    /// Quantidade de `Line` e `Curve` do `CoordGeom`.
    pub elementos: usize,
    /// Nomes dos `ProfAlign` (perfis de projeto, lidos por [`ler`]).
    pub perfis_projeto: Vec<String>,
    /// Nomes dos `ProfSurf` (perfis de superfície, ignorados por [`ler`]).
    pub perfis_superficie: Vec<String>,
    /// Nomes (sem repetição) dos elementos que fariam [`ler`] falhar neste alinhamento:
    /// `Spiral` e outros filhos desconhecidos de `CoordGeom`, `StaEquation`, `CircCurve` e
    /// `UnsymParaCurve` em `ProfAlign`, e `CoordGeom` se estiver ausente ou repetido.
    pub elementos_nao_suportados: Vec<String>,
}

/// Lê o LandXML: superfícies como TIN, alinhamentos como eixo e perfis de projeto.
///
/// `origem`: se `None`, usa o canto inferior esquerdo do retângulo dos pontos da primeira
/// superfície; a origem usada vai em [`ArquivoLandXml::origem`]. Ver a documentação da
/// crate para coordenadas, unidades e elementos aceitos.
///
/// Uma superfície vazia (sem triângulo válido) é erro e bloqueia o arquivo inteiro, mesmo
/// com `origem` informada: é decisão mantida, para não importar um arquivo pela metade.
///
/// # Erros
/// [`ErroLandXml`], com linha e coluna do elemento causador. Nunca entra em pânico.
pub fn ler(texto: &str, origem: Option<Origem>) -> Result<ArquivoLandXml, ErroLandXml> {
    ler_com_limite(texto, origem, LIMITE_BYTES)
}

/// [`ler`] com o limite de tamanho dado (para testar o corte sem alocar 300 MB).
pub(crate) fn ler_com_limite(
    texto: &str,
    origem: Option<Origem>,
    limite: usize,
) -> Result<ArquivoLandXml, ErroLandXml> {
    let doc = abrir_com_limite(texto, limite)?;
    let mut origem = origem;
    let mut superficies_lidas = Vec::new();
    for sup in superficie::superficies(&doc) {
        let bruta = superficie::ler_bruta(&doc, sup)?;
        let geometria = |e: ErroCivil| erro_em(&doc, sup, MotivoErro::Geometria(e));
        let usada = match origem {
            Some(o) => o,
            None => {
                let retangulo = Retangulo::de_pontos(bruta.pontos.iter().map(|p| p.xy()))
                    .ok_or_else(|| {
                        geometria(ErroCivil::Degenerada(Degeneracao::SuperficieVazia))
                    })?;
                let o = Origem::do_retangulo(&retangulo);
                origem = Some(o);
                o
            }
        };
        let (tin, avisos) =
            Tin::de_triangulos(usada, &bruta.pontos, &bruta.faces).map_err(geometria)?;
        superficies_lidas.push(SuperficieLida {
            nome: bruta.nome,
            tin,
            avisos,
        });
    }
    let origem =
        origem.ok_or_else(|| erro_em(&doc, doc.root_element(), MotivoErro::SemSuperficie))?;
    let mut alinhamentos_lidos = Vec::new();
    for al in alinhamento::alinhamentos(&doc) {
        alinhamentos_lidos.push(alinhamento::ler_alinhamento(&doc, al, &origem)?);
    }
    Ok(ArquivoLandXml {
        origem,
        superficies: superficies_lidas,
        alinhamentos: alinhamentos_lidos,
    })
}

/// Lista o que o arquivo traz (nomes e contagens), sem montar TIN nem eixo.
///
/// Confere o tamanho, o XML e a unidade como [`ler`], mas não lê os números nem
/// acusa `Spiral` e afins (eles aparecem em
/// [`AlinhamentoSumario::elementos_nao_suportados`]).
///
/// # Erros
/// [`ErroLandXml`]. Nunca entra em pânico.
pub fn sumario(texto: &str) -> Result<Sumario, ErroLandXml> {
    sumario::montar(texto)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn limite_de_tamanho_simulado() {
        let ok = xml::verificar_tamanho(LIMITE_BYTES, LIMITE_BYTES);
        assert!(ok.is_ok());
        let erro = xml::verificar_tamanho(LIMITE_BYTES + 1, LIMITE_BYTES);
        let Err(e) = erro else {
            assert!(erro.is_err());
            return;
        };
        assert_eq!(
            e.motivo,
            MotivoErro::ArquivoGrandeDemais {
                tamanho: LIMITE_BYTES + 1,
                limite: LIMITE_BYTES
            }
        );
        assert_eq!((e.linha, e.coluna), (0, 0));
        assert!(e.to_string().contains("grande demais"));
    }

    #[test]
    fn limite_pequeno_barra_ler_e_sumario() {
        let texto = "<LandXML><Units><Metric linearUnit=\"meter\"/></Units></LandXML>";
        let limite = texto.len() - 1;
        let esperado = MotivoErro::ArquivoGrandeDemais {
            tamanho: texto.len(),
            limite,
        };
        let e = ler_com_limite(texto, None, limite).unwrap_err();
        assert_eq!(e.motivo, esperado);
        assert_eq!((e.linha, e.coluna), (0, 0));
        let e = sumario::montar_com_limite(texto, limite).unwrap_err();
        assert_eq!(e.motivo, esperado);
        let e = xml::abrir_com_limite(texto, limite).unwrap_err();
        assert_eq!(e.motivo, esperado);
        // No limite exato passa pelo tamanho (e então falha por não ter superfície).
        let e = ler_com_limite(texto, None, texto.len()).unwrap_err();
        assert_eq!(e.motivo, MotivoErro::SemSuperficie);
        assert!(sumario::montar_com_limite(texto, texto.len()).is_ok());
        // As funções públicas usam o limite de 300 MB.
        assert!(ler(texto, None).is_err_and(|e| e.motivo == MotivoErro::SemSuperficie));
        assert!(sumario(texto).is_ok());
    }
}

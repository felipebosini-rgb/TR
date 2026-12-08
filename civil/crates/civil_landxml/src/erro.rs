//! Erro de leitura de LandXML, com a posição no texto.

use std::fmt;

use civil_base::ErroCivil;

/// Erro de leitura, com linha e coluna do elemento (ou do ponto do texto) que o causou.
///
/// Linha e coluna contam de 1 em diante, em caracteres. Valem `0` e `0` só quando o erro
/// não tem posição no texto ([`MotivoErro::ArquivoGrandeDemais`], que é recusado antes de
/// ler o texto).
#[derive(Debug, Clone, PartialEq)]
pub struct ErroLandXml {
    /// Linha (de 1 em diante; 0 se o erro não tem posição).
    pub linha: u32,
    /// Coluna (de 1 em diante; 0 se o erro não tem posição).
    pub coluna: u32,
    /// O que deu errado.
    pub motivo: MotivoErro,
}

/// Motivo de um [`ErroLandXml`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum MotivoErro {
    /// O texto não é XML bem formado (inclui XML com DTD, que não é aceito). Traz a
    /// mensagem do `roxmltree`, em inglês.
    XmlMalformado(String),
    /// Texto que deveria ser número finito (ou lista com a quantidade certa de números).
    /// Traz o trecho que falhou.
    NumeroInvalido(String),
    /// Unidade linear que não é o metro (`Imperial`, pés etc.). Traz o que o arquivo diz.
    UnidadeNaoSuportada(String),
    /// O arquivo não declara `Units/Metric` com `linearUnit`.
    UnidadeAusente,
    /// Elemento que esta leitura não sabe converter sem perder geometria (`Spiral`,
    /// `CircCurve` e `UnsymParaCurve` em `ProfAlign`, `StaEquation`, filho desconhecido de
    /// `CoordGeom`, segundo `CoordGeom` do mesmo alinhamento).
    ElementoNaoSuportado {
        /// Nome local do elemento.
        elemento: String,
        /// Nome do alinhamento em que ele aparece.
        alinhamento: String,
    },
    /// Elemento ou atributo obrigatório que não está no arquivo (por exemplo `Start`).
    ReferenciaFaltando {
        /// Elemento que deveria conter a referência.
        elemento: String,
        /// Nome do elemento filho ou do atributo que falta.
        faltando: String,
    },
    /// Ponto de planta dado por referência (`pntRef`), sem norte e leste no texto.
    PontoPorReferencia {
        /// Elemento do ponto (`Start`, `End`, `Center`).
        elemento: String,
        /// Valor do atributo `pntRef`.
        referencia: String,
    },
    /// O perfil `perfil` não tem sobreposição com o eixo do alinhamento `alinhamento`: ele
    /// começa depois do fim do eixo ou termina antes do início dele. Perfil que começa antes
    /// do eixo e termina dentro dele é aceito. Em geral as estações relativas ao início do
    /// alinhamento (0 em diante) caem fora do eixo, e esta leitura espera estações absolutas
    /// (que já contam o `staStart`). `staStart` negativo com perfil relativo (por exemplo
    /// -100 e PVI de 0 a 10) passa sem erro; só o gabarito confirma a convenção.
    PerfilForaDoEixo {
        /// Atributo `name` do `ProfAlign`.
        perfil: String,
        /// Nome do alinhamento.
        alinhamento: String,
    },
    /// Atributo com valor fora do que a leitura aceita (por exemplo `rot="xx"`).
    AtributoInvalido {
        /// Nome do atributo.
        atributo: String,
        /// Valor encontrado.
        valor: String,
    },
    /// Dois pontos da mesma superfície com o mesmo `id`. Traz o `id`.
    IdDuplicado(String),
    /// Sem superfície no arquivo e sem origem informada: não há de onde tirar a origem.
    SemSuperficie,
    /// O texto passa do limite de [`crate::LIMITE_BYTES`].
    ArquivoGrandeDemais {
        /// Tamanho do texto, em bytes.
        tamanho: usize,
        /// Limite aceito, em bytes.
        limite: usize,
    },
    /// A construção da TIN, do eixo ou do perfil falhou (ver [`ErroCivil`]).
    Geometria(ErroCivil),
}

impl fmt::Display for MotivoErro {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::XmlMalformado(m) => write!(f, "XML malformado ({m})"),
            Self::NumeroInvalido(t) => write!(f, "número inválido: \"{t}\""),
            Self::UnidadeNaoSuportada(u) => {
                write!(f, "unidade não suportada: \"{u}\" (só metro)")
            }
            Self::UnidadeAusente => write!(f, "o arquivo não declara a unidade linear (Units)"),
            Self::ElementoNaoSuportado {
                elemento,
                alinhamento,
            } => write!(
                f,
                "elemento não suportado \"{elemento}\" no alinhamento \"{alinhamento}\""
            ),
            Self::ReferenciaFaltando { elemento, faltando } => {
                write!(f, "\"{faltando}\" obrigatório faltando em \"{elemento}\"")
            }
            Self::PontoPorReferencia {
                elemento,
                referencia,
            } => write!(
                f,
                "pontos por referência (pntRef=\"{referencia}\") em {elemento} não são suportados; \
                 o ponto deve trazer norte e leste no texto"
            ),
            Self::PerfilForaDoEixo {
                perfil,
                alinhamento,
            } => write!(
                f,
                "perfil \"{perfil}\" sem sobreposição com o eixo do alinhamento \"{alinhamento}\": \
                 o perfil começa depois do fim do eixo ou termina antes do início dele; as \
                 estações podem estar relativas ao início (esta leitura espera estações \
                 absolutas, que já contam o staStart)"
            ),
            Self::AtributoInvalido { atributo, valor } => {
                write!(f, "valor inválido \"{valor}\" no atributo \"{atributo}\"")
            }
            Self::IdDuplicado(id) => write!(f, "ponto com id duplicado: \"{id}\""),
            Self::SemSuperficie => write!(
                f,
                "o arquivo não tem superfície e nenhuma origem foi informada"
            ),
            Self::ArquivoGrandeDemais { tamanho, limite } => write!(
                f,
                "arquivo grande demais: {tamanho} bytes (limite {limite} bytes)"
            ),
            Self::Geometria(e) => write!(f, "geometria inválida: {e}"),
        }
    }
}

impl fmt::Display for ErroLandXml {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.linha == 0 {
            write!(f, "{}", self.motivo)
        } else {
            write!(
                f,
                "linha {}, coluna {}: {}",
                self.linha, self.coluna, self.motivo
            )
        }
    }
}

impl std::error::Error for ErroLandXml {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match &self.motivo {
            MotivoErro::Geometria(e) => Some(e),
            _ => None,
        }
    }
}

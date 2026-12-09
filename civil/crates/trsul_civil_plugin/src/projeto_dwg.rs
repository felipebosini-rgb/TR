//! Esquema 1 do XRecord que guarda o `projeto.txt` dentro do DWG.
//!
//! Dicionário `TRSUL_CIVIL`, nome `PROJETO`. A primeira entrada é a versão do esquema (código 70,
//! `Int16`); depois vem uma entrada por linha do texto (código 1, `String`), sem o `\n`.
//!
//! Este módulo não fala com a base (não usa `HostApi`): só converte texto e entradas, e confere os
//! limites. A ida e a volta são byte a byte.

use std::fmt;

use ocs_plugin_api::host::{XRecordEntry, XRecordValue};

/// Dicionário do XRecord do projeto (o mesmo do XDATA da extensão).
pub(crate) const DICIONARIO: &[&str] = &["TRSUL_CIVIL"];

/// Nome do XRecord do projeto dentro do dicionário.
pub(crate) const NOME: &str = "PROJETO";

/// Versão do esquema que este plugin grava e lê.
pub(crate) const VERSAO_ESQUEMA: i16 = 1;

/// Número máximo de linhas de um projeto dentro do desenho, contadas como num editor (o `\n` final
/// não abre linha nova).
pub(crate) const MAX_LINHAS: usize = 10_000;

/// Número máximo de caracteres de uma linha do projeto dentro do desenho.
pub(crate) const MAX_CARACTERES: usize = 2000;

/// Erro de conversão do esquema do XRecord, com a mensagem em português.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ErroEsquema {
    /// O texto tem mais linhas que `MAX_LINHAS`.
    MuitasLinhas {
        /// Número de linhas do texto.
        linhas: usize,
    },
    /// Uma linha passa de `MAX_CARACTERES` caracteres.
    LinhaLonga {
        /// Linha, a partir de 1.
        linha: usize,
        /// Número de caracteres da linha.
        caracteres: usize,
    },
    /// Uma linha tem caractere de controle (só o tabulador é aceito).
    Controle {
        /// Linha, a partir de 1.
        linha: usize,
    },
    /// O XRecord não começa com a entrada de versão (código 70, `Int16`).
    SemVersao,
    /// A versão gravada não é a que este plugin lê.
    VersaoDesconhecida {
        /// Versão encontrada.
        versao: i16,
    },
    /// Uma entrada depois da versão não é texto com código 1.
    EntradaInesperada {
        /// Posição da entrada no XRecord (a 0 é a versão).
        posicao: usize,
        /// Código de grupo da entrada.
        codigo: i32,
    },
}

impl fmt::Display for ErroEsquema {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MuitasLinhas { linhas } => {
                write!(f, "o projeto tem {linhas} linhas; o limite é {MAX_LINHAS}")
            }
            Self::LinhaLonga { linha, caracteres } => write!(
                f,
                "a linha {linha} tem {caracteres} caracteres; o limite é {MAX_CARACTERES}"
            ),
            Self::Controle { linha } => write!(
                f,
                "a linha {linha} tem caractere de controle (só o tabulador é aceito)"
            ),
            Self::SemVersao => write!(
                f,
                "o XRecord do projeto não começa com a versão do esquema (código 70)"
            ),
            Self::VersaoDesconhecida { versao } => write!(
                f,
                "esquema {versao} desconhecido; este plugin lê o esquema {VERSAO_ESQUEMA}"
            ),
            Self::EntradaInesperada { posicao, codigo } => write!(
                f,
                "a entrada {posicao} do XRecord tem código {codigo} ou tipo inesperado \
                 (esperado: texto, código 1; a entrada 0 é a versão)"
            ),
        }
    }
}

impl std::error::Error for ErroEsquema {}

/// Tira o BOM (`\u{feff}`) do início e troca `\r\n` por `\n`.
pub(crate) fn normalizar(texto: &str) -> String {
    texto
        .strip_prefix('\u{feff}')
        .unwrap_or(texto)
        .replace("\r\n", "\n")
}

/// Converte o texto do projeto em entradas do XRecord: a versão e uma entrada por linha.
///
/// O texto é normalizado antes e cortado com `split('\n')` (não com `lines()`), para que a volta
/// seja byte a byte: `"a\n"` vira duas linhas, `"a"` e `""`.
///
/// # Erros
/// Mais de `MAX_LINHAS` linhas, linha com mais de `MAX_CARACTERES` caracteres, ou linha com
/// caractere de controle (exceto tabulador; isso pega um `\r` solto).
pub(crate) fn texto_para_entradas(texto: &str) -> Result<Vec<XRecordEntry>, ErroEsquema> {
    let normal = normalizar(texto);
    let reais = normal.lines().count();
    if reais > MAX_LINHAS {
        return Err(ErroEsquema::MuitasLinhas { linhas: reais });
    }
    let linhas: Vec<&str> = normal.split('\n').collect();
    let mut entradas = Vec::with_capacity(linhas.len() + 1);
    entradas.push(XRecordEntry::new(70, XRecordValue::Int16(VERSAO_ESQUEMA)));
    for (indice, linha) in linhas.iter().enumerate() {
        let numero = indice + 1;
        let caracteres = linha.chars().count();
        if caracteres > MAX_CARACTERES {
            return Err(ErroEsquema::LinhaLonga {
                linha: numero,
                caracteres,
            });
        }
        if linha.chars().any(|c| c.is_control() && c != '\t') {
            return Err(ErroEsquema::Controle { linha: numero });
        }
        entradas.push(XRecordEntry::new(
            1,
            XRecordValue::String((*linha).to_owned()),
        ));
    }
    Ok(entradas)
}

/// Converte as entradas do XRecord de volta no texto do projeto (linhas juntadas com `\n`).
///
/// # Erros
/// Lista vazia ou sem a versão na primeira entrada (`SemVersao`); versão diferente de
/// `VERSAO_ESQUEMA` (`VersaoDesconhecida`); qualquer entrada depois da versão que não seja texto
/// com código 1 (`EntradaInesperada`).
pub(crate) fn entradas_para_texto(entradas: &[XRecordEntry]) -> Result<String, ErroEsquema> {
    let Some(primeira) = entradas.first() else {
        return Err(ErroEsquema::SemVersao);
    };
    match (primeira.code, &primeira.value) {
        (70, XRecordValue::Int16(versao)) if *versao == VERSAO_ESQUEMA => {}
        (70, XRecordValue::Int16(versao)) => {
            return Err(ErroEsquema::VersaoDesconhecida { versao: *versao });
        }
        _ => return Err(ErroEsquema::SemVersao),
    }
    let mut linhas: Vec<&str> = Vec::with_capacity(entradas.len().saturating_sub(1));
    for (posicao, entrada) in entradas.iter().enumerate().skip(1) {
        match (entrada.code, &entrada.value) {
            (1, XRecordValue::String(texto)) => linhas.push(texto.as_str()),
            _ => {
                return Err(ErroEsquema::EntradaInesperada {
                    posicao,
                    codigo: entrada.code,
                });
            }
        }
    }
    Ok(linhas.join("\n"))
}

/// Versão gravada em `entradas`, quando é mais nova que `VERSAO_ESQUEMA` (a importação não pode
/// rebaixar esse projeto). Esquema atual, versão mais velha ou registro corrompido dão `None`.
pub(crate) fn esquema_mais_novo(entradas: &[XRecordEntry]) -> Option<i16> {
    match entradas_para_texto(entradas) {
        Err(ErroEsquema::VersaoDesconhecida { versao }) if versao > VERSAO_ESQUEMA => Some(versao),
        _ => None,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;

    const EXEMPLO: &str = include_str!("../../civil_cli/exemplos/projeto-exemplo.txt");

    fn ida_e_volta(texto: &str) -> String {
        let entradas = texto_para_entradas(texto).unwrap();
        entradas_para_texto(&entradas).unwrap()
    }

    #[test]
    fn ida_e_volta_do_exemplo_e_byte_a_byte() {
        assert_eq!(ida_e_volta(EXEMPLO), EXEMPLO);
    }

    #[test]
    fn primeira_entrada_e_a_versao_e_ha_uma_por_linha() {
        let entradas = texto_para_entradas(EXEMPLO).unwrap();
        let primeira = &entradas[0];
        assert_eq!(primeira.code, 70);
        assert!(matches!(primeira.value, XRecordValue::Int16(1)));
        let linhas_do_split = EXEMPLO.split('\n').count();
        assert_eq!(entradas.len(), linhas_do_split + 1);
    }

    #[test]
    fn crlf_e_bom_saem_na_normalizacao() {
        assert_eq!(ida_e_volta("a\r\nb\r\n"), "a\nb\n");
        assert_eq!(ida_e_volta("\u{feff}a"), "a");
    }

    #[test]
    fn texto_vazio_e_sem_quebra_final() {
        let entradas = texto_para_entradas("").unwrap();
        assert_eq!(entradas.len(), 2);
        assert_eq!(ida_e_volta(""), "");
        assert_eq!(ida_e_volta("a"), "a");
        assert_eq!(texto_para_entradas("\n").unwrap().len(), 3);
        assert_eq!(ida_e_volta("\n"), "\n");
        assert_eq!(ida_e_volta("a\u{feff}b"), "a\u{feff}b"); // BOM no meio fica
    }

    #[test]
    fn linha_de_2000_caracteres_passa_e_2001_nao() {
        let ok = "é".repeat(2000);
        assert!(texto_para_entradas(&ok).is_ok());
        assert_eq!(
            texto_para_entradas(&"é".repeat(2001)).err(),
            Some(ErroEsquema::LinhaLonga {
                linha: 1,
                caracteres: 2001
            })
        );
    }

    #[test]
    fn caractere_de_controle_recusado_menos_tabulador() {
        assert_eq!(
            texto_para_entradas("a\nb\u{7}").err(),
            Some(ErroEsquema::Controle { linha: 2 })
        );
        assert_eq!(
            texto_para_entradas("a\rb").err(),
            Some(ErroEsquema::Controle { linha: 1 })
        );
        assert!(texto_para_entradas("a\tb").is_ok());
        assert_eq!(
            texto_para_entradas("\r\r\n").err(),
            Some(ErroEsquema::Controle { linha: 1 })
        );
        assert!(texto_para_entradas(&"🙂".repeat(MAX_CARACTERES)).is_ok());
    }

    #[test]
    fn dez_mil_linhas_passam_e_dez_mil_e_uma_nao() {
        let dez_mil = vec!["a"; MAX_LINHAS].join("\n");
        assert!(texto_para_entradas(&dez_mil).is_ok());
        assert!(texto_para_entradas(&format!("{dez_mil}\n")).is_ok());
        let dez_mil_e_uma = vec!["a"; MAX_LINHAS + 1].join("\n");
        assert_eq!(
            texto_para_entradas(&dez_mil_e_uma).err(),
            Some(ErroEsquema::MuitasLinhas {
                linhas: MAX_LINHAS + 1
            })
        );
    }

    #[test]
    fn so_esquema_mais_novo_impede_regravar() {
        assert_eq!(esquema_mais_novo(&[XRecordEntry::int16(70, 2)]), Some(2));
        assert_eq!(
            esquema_mais_novo(&texto_para_entradas(EXEMPLO).unwrap()),
            None
        );
        assert_eq!(esquema_mais_novo(&[XRecordEntry::int16(70, 0)]), None);
        assert_eq!(esquema_mais_novo(&[]), None);
        assert_eq!(esquema_mais_novo(&[XRecordEntry::string(1, "a")]), None);
    }

    #[test]
    fn entradas_invalidas_dao_o_erro_certo() {
        assert_eq!(entradas_para_texto(&[]).err(), Some(ErroEsquema::SemVersao));
        assert_eq!(
            entradas_para_texto(&[XRecordEntry::int16(70, 2)]).err(),
            Some(ErroEsquema::VersaoDesconhecida { versao: 2 })
        );
        assert_eq!(
            entradas_para_texto(&[XRecordEntry::string(1, "a")]).err(),
            Some(ErroEsquema::SemVersao)
        );
        assert_eq!(
            entradas_para_texto(&[
                XRecordEntry::int16(70, 1),
                XRecordEntry::new(2, XRecordValue::String("x".into()))
            ])
            .err(),
            Some(ErroEsquema::EntradaInesperada {
                posicao: 1,
                codigo: 2
            })
        );
        assert_eq!(
            entradas_para_texto(&[XRecordEntry::int16(70, 1), XRecordEntry::double(1, 1.0)]).err(),
            Some(ErroEsquema::EntradaInesperada {
                posicao: 1,
                codigo: 1
            })
        );
    }
}

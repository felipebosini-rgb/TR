//! XRecord `TRSUL_CIVIL/LANDXML` (esquema 1): caminho, tamanho e data de modificação do LandXML
//! importado, para o 4C avisar quando o arquivo mudou.
//!
//! Mesmo padrão do `projeto_dwg`: a 1ª entrada é a versão do esquema (código 70, `Int16`); depois,
//! exatamente três textos (código 1): caminho absoluto, tamanho em bytes e data de modificação em
//! segundos desde 1970-01-01 UTC (texto vazio quando o sistema não informa). Sem `HostApi`.

use std::path::Path;
use std::time::UNIX_EPOCH;

use ocs_plugin_api::host::{XRecordEntry, XRecordValue};

/// Nome do XRecord dentro do dicionário `TRSUL_CIVIL`.
pub(crate) const NOME: &str = "LANDXML";

/// Versão do esquema deste registro. Própria: mudar o esquema do projeto não muda o do LandXML.
pub(crate) const VERSAO_ESQUEMA: i16 = 1;

/// Quantidade de entradas do esquema 1: a versão e os três textos.
const ENTRADAS: usize = 4;

/// O que se guarda do LandXML importado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RegistroLandXml {
    /// Caminho absoluto do arquivo (o que o usuário escolheu).
    pub caminho: String,
    /// Tamanho em bytes.
    pub tamanho: u64,
    /// Modificação em segundos desde 1970-01-01 UTC; `None` quando o sistema não informa.
    pub modificado: Option<u64>,
}

/// Entradas do XRecord para o registro (esquema 1).
pub(crate) fn para_entradas(r: &RegistroLandXml) -> Vec<XRecordEntry> {
    vec![
        XRecordEntry::new(70, XRecordValue::Int16(VERSAO_ESQUEMA)),
        XRecordEntry::new(1, XRecordValue::String(r.caminho.clone())),
        XRecordEntry::new(1, XRecordValue::String(r.tamanho.to_string())),
        XRecordEntry::new(
            1,
            XRecordValue::String(r.modificado.map(|s| s.to_string()).unwrap_or_default()),
        ),
    ]
}

/// Lê o registro das entradas do XRecord.
///
/// # Erros
/// Versão diferente de `VERSAO_ESQUEMA`; quantidade de entradas diferente de quatro; tipo de
/// entrada errado; tamanho ou data que não são número.
pub(crate) fn de_entradas(entradas: &[XRecordEntry]) -> Result<RegistroLandXml, String> {
    if entradas.len() != ENTRADAS {
        return Err(format!(
            "o registro do LandXML tem {} entradas; eram {ENTRADAS}",
            entradas.len()
        ));
    }
    match entradas.first() {
        Some(XRecordEntry {
            code: 70,
            value: XRecordValue::Int16(versao),
        }) if *versao == VERSAO_ESQUEMA => {}
        Some(XRecordEntry {
            code: 70,
            value: XRecordValue::Int16(versao),
        }) => {
            return Err(format!(
                "o registro do LandXML está no esquema {versao}; este plugin lê o esquema {VERSAO_ESQUEMA}"
            ));
        }
        _ => return Err("o registro do LandXML não começa com a versão do esquema".to_owned()),
    }
    let texto = |i: usize| -> Result<&str, String> {
        match entradas.get(i) {
            Some(XRecordEntry {
                code: 1,
                value: XRecordValue::String(s),
            }) => Ok(s.as_str()),
            _ => Err(format!(
                "a entrada {i} do registro do LandXML não é texto (código 1)"
            )),
        }
    };
    let caminho = texto(1)?.to_owned();
    let tamanho_txt = texto(2)?;
    let tamanho = tamanho_txt
        .parse::<u64>()
        .map_err(|_| format!("o tamanho do LandXML «{tamanho_txt}» não é número"))?;
    let modificado_txt = texto(3)?;
    let modificado = if modificado_txt.is_empty() {
        None
    } else {
        Some(modificado_txt.parse::<u64>().map_err(|_| {
            format!("a data de modificação do LandXML «{modificado_txt}» não é número")
        })?)
    };
    Ok(RegistroLandXml {
        caminho,
        tamanho,
        modificado,
    })
}

/// Versão gravada nas entradas, quando é mais nova que `VERSAO_ESQUEMA` (este plugin não pode
/// regravar um registro de versão mais nova). `None` nos demais casos.
pub(crate) fn esquema_mais_novo(entradas: &[XRecordEntry]) -> Option<i16> {
    match entradas.first() {
        Some(XRecordEntry {
            code: 70,
            value: XRecordValue::Int16(versao),
        }) if *versao > VERSAO_ESQUEMA => Some(*versao),
        _ => None,
    }
}

/// Registro do arquivo no disco: caminho, tamanho e data. Sem data (o sistema não informa), `None`.
///
/// # Erros
/// Falha ao ler os metadados do arquivo (não existe, sem permissão).
pub(crate) fn do_arquivo(caminho: &Path) -> Result<RegistroLandXml, String> {
    let meta = std::fs::metadata(caminho)
        .map_err(|e| format!("não foi possível ler «{}»: {e}", caminho.display()))?;
    let modificado = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs());
    Ok(RegistroLandXml {
        caminho: caminho.display().to_string(),
        tamanho: meta.len(),
        modificado,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;

    fn reg(modificado: Option<u64>) -> RegistroLandXml {
        RegistroLandXml {
            caminho: "/pasta com espaço/terreno ç.xml".into(),
            tamanho: 12345,
            modificado,
        }
    }

    #[test]
    fn ida_e_volta_com_e_sem_data() {
        for r in [reg(Some(1_700_000_000)), reg(None)] {
            let entradas = para_entradas(&r);
            assert_eq!(entradas.len(), ENTRADAS);
            assert_eq!(de_entradas(&entradas).unwrap(), r);
        }
    }

    #[test]
    fn sem_data_a_terceira_entrada_e_vazia() {
        let entradas = para_entradas(&reg(None));
        assert!(matches!(&entradas[3].value, XRecordValue::String(s) if s.is_empty()));
    }

    #[test]
    fn versao_errada_e_erro() {
        let mut e = para_entradas(&reg(None));
        e[0] = XRecordEntry::new(70, XRecordValue::Int16(2));
        assert!(de_entradas(&e).unwrap_err().contains("esquema 2"));
        e[0] = XRecordEntry::new(1, XRecordValue::String("x".into()));
        assert!(de_entradas(&e).unwrap_err().contains("versão"));
    }

    #[test]
    fn quantidade_errada_e_erro() {
        let e = para_entradas(&reg(None));
        assert!(de_entradas(&e[..3]).unwrap_err().contains("3 entradas"));
        let mut mais = e.clone();
        mais.push(XRecordEntry::new(1, XRecordValue::String("x".into())));
        assert!(de_entradas(&mais).unwrap_err().contains("5 entradas"));
        assert!(de_entradas(&[]).is_err());
    }

    #[test]
    fn tipo_errado_e_erro() {
        let mut e = para_entradas(&reg(None));
        e[2] = XRecordEntry::new(40, XRecordValue::Double(1.0));
        assert!(de_entradas(&e).unwrap_err().contains("entrada 2"));
    }

    #[test]
    fn numero_invalido_e_erro() {
        let mut e = para_entradas(&reg(None));
        e[2] = XRecordEntry::new(1, XRecordValue::String("doze".into()));
        assert!(de_entradas(&e).unwrap_err().contains("tamanho"));
        let mut f = para_entradas(&reg(Some(1)));
        f[3] = XRecordEntry::new(1, XRecordValue::String("-5".into()));
        assert!(de_entradas(&f).unwrap_err().contains("modificação"));
    }

    #[test]
    fn esquema_mais_novo_e_visto_e_o_atual_nao() {
        let mut e = para_entradas(&reg(None));
        assert_eq!(esquema_mais_novo(&e), None);
        e[0] = XRecordEntry::new(70, XRecordValue::Int16(2));
        assert_eq!(esquema_mais_novo(&e), Some(2));
        assert_eq!(esquema_mais_novo(&[]), None);
    }

    #[test]
    fn arquivo_que_nao_existe_e_erro() {
        assert!(do_arquivo(Path::new("/nao/existe/x.xml")).is_err());
    }
}

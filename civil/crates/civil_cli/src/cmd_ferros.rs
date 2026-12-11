//! Comando `ferros`: lê um arquivo IFC de armaduras e gera a lista de ferros em CSV.

use std::fs;
use std::path::Path;

use aco_lista::ListaDeFerros;

use crate::comum::{Corpo, ErroCli};
use crate::formato::ler_numero;

/// Executa o comando `trsul-civil ferros <arquivo.ifc> [--perda 10] [--saida <csv>]`.
pub fn ferros(args: &[String]) -> Result<Corpo, ErroCli> {
    let mut arquivo_ifc: Option<&str> = None;
    let mut perda_pct: f64 = 10.0;
    let mut caminho_saida: Option<&str> = None;

    let mut i: usize = 0;
    while let Some(arg) = args.get(i) {
        match arg.as_str() {
            "--perda" => {
                let Some(val_str) = args.get(i + 1) else {
                    return Err(ErroCli::uso("faltou o valor após `--perda`"));
                };
                let Some(val) = ler_numero(val_str) else {
                    return Err(ErroCli::uso(format!(
                        "`--perda`: número inválido «{val_str}»"
                    )));
                };
                if val < 0.0 {
                    return Err(ErroCli::uso("`--perda` não pode ser negativo"));
                }
                perda_pct = val;
                i += 2;
            }
            "--saida" => {
                let Some(val_str) = args.get(i + 1) else {
                    return Err(ErroCli::uso("faltou o caminho após `--saida`"));
                };
                caminho_saida = Some(val_str.as_str());
                i += 2;
            }
            outro if outro.starts_with('-') => {
                return Err(ErroCli::uso(format!(
                    "opção desconhecida em `ferros`: `{outro}`"
                )));
            }
            caminho => {
                if arquivo_ifc.is_some() {
                    return Err(ErroCli::uso(
                        "`ferros` aceita apenas um arquivo `.ifc` de entrada",
                    ));
                }
                arquivo_ifc = Some(caminho);
                i += 1;
            }
        }
    }

    let Some(ifc_path) = arquivo_ifc else {
        return Err(ErroCli::uso(
            "faltou o arquivo IFC (`trsul-civil ferros <arquivo.ifc> [--perda 10] [--saida <csv>]`)",
        ));
    };

    let lista = ListaDeFerros::ler_arquivo(Path::new(ifc_path))
        .map_err(|e| ErroCli::dados(e.to_string()))?;
    let perda_fracao = perda_pct / 100.0;
    let csv = lista
        .exportar_csv(perda_fracao)
        .map_err(|e| ErroCli::dados(e.to_string()))?;

    if let Some(saida) = caminho_saida {
        fs::write(saida, csv.as_bytes())
            .map_err(|e| ErroCli::dados(format!("não foi possível gravar `{saida}`: {e}")))?;
    }

    Ok(Corpo {
        csv,
        avisos: lista.avisos,
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn uso_invalido_devolve_codigo_2() {
        let e = ferros(&[]).expect_err("sem argumento deve falhar");
        assert_eq!(e.codigo, 2);
        let e2 = ferros(&["a.ifc".to_owned(), "--perda".to_owned()])
            .expect_err("--perda sem valor deve falhar");
        assert_eq!(e2.codigo, 2);
        let e3 = ferros(&["a.ifc".to_owned(), "--perda".to_owned(), "-5".to_owned()])
            .expect_err("--perda negativo deve falhar");
        assert_eq!(e3.codigo, 2);
    }

    #[test]
    fn gabarito_ifc_pelo_comando_ferros() {
        let Ok(caminho) = std::env::var("TR_GABARITO_SFQ_IFC") else {
            return;
        };
        if !Path::new(&caminho).exists() {
            return;
        }
        let corpo = ferros(&[caminho, "--perda".to_owned(), "10".to_owned()])
            .expect("comando ferros no gabarito");
        assert!(
            corpo
                .csv
                .starts_with("POS.;BIT.;QUANT.;C.UNT.;C.Tot.;OBS.\n")
        );
        assert!(corpo.csv.contains("RESUMO +10%"));
        assert!(corpo.avisos.is_empty());
    }
}

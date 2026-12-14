//! CSV ao lado do desenho (passo 4D, D2): `<desenho>-volumes.csv` e `<desenho>-hidraulica.csv`.
//!
//! O conteúdo é o texto do `civil_cli`, com BOM UTF-8 na frente. Gravar é um passo à parte do cálculo:
//! se falhar, o resultado sai mesmo assim, com o aviso.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use ocs_plugin_api::host::HostApi;

/// BOM UTF-8, gravado antes do conteúdo.
const BOM: &str = "\u{feff}";

/// `<pasta>/<nome do desenho sem extensão>-<sufixo>.<extensao>`. `None` sem nome de arquivo ou sem
/// pasta (caminho relativo sem pasta).
pub(crate) fn caminho_ao_lado(dwg: &Path, sufixo: &str, extensao: &str) -> Option<PathBuf> {
    let pasta = dwg.parent().filter(|p| !p.as_os_str().is_empty())?;
    let nome_base = dwg.file_stem()?;
    let mut nome = OsString::new();
    nome.push(nome_base);
    nome.push(format!("-{sufixo}.{extensao}"));
    Some(pasta.join(nome))
}

/// `<pasta>/<nome do desenho sem extensão>-<sufixo>.csv`. `None` sem nome de arquivo ou sem pasta
/// (caminho relativo sem pasta).
pub(crate) fn caminho_csv(dwg: &Path, sufixo: &str) -> Option<PathBuf> {
    caminho_ao_lado(dwg, sufixo, "csv")
}

/// `<pasta>/<nome do desenho>-<sufixo>.xlsx`; mesmas regras de [`caminho_csv`].
fn caminho_xlsx(dwg: &Path, sufixo: &str) -> Option<PathBuf> {
    caminho_ao_lado(dwg, sufixo, "xlsx")
}

/// Grava `bytes` no caminho, sobrescrevendo o arquivo.
pub(crate) fn gravar_bytes(caminho: &Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(caminho, bytes).map_err(|e| {
        format!(
            "não foi possível gravar «{}»: {e} (o arquivo está aberto em outro programa?)",
            caminho.display()
        )
    })
}

/// Grava o BOM e o conteúdo, sobrescrevendo o arquivo.
pub(crate) fn gravar_csv(caminho: &Path, conteudo: &str) -> Result<(), String> {
    let mut bytes = Vec::with_capacity(BOM.len() + conteudo.len());
    bytes.extend_from_slice(BOM.as_bytes());
    bytes.extend_from_slice(conteudo.as_bytes());
    gravar_bytes(caminho, &bytes)
}

/// Caminho do arquivo do desenho na aba atual, se ele já foi salvo.
pub(crate) fn caminho_do_desenho(host: &dyn HostApi) -> Option<PathBuf> {
    host.document_path(host.tab_id())
}

/// Nome do arquivo do desenho, ou `desenho não salvo`.
pub(crate) fn nome_do_desenho(host: &dyn HostApi) -> String {
    caminho_do_desenho(host)
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "desenho não salvo".to_owned())
}

/// Grava com `gravar` no caminho que `caminho_de` monta a partir do desenho e do sufixo. Devolve o
/// texto para a situação (`<rotulo>: <caminho>` ou `<rotulo> não gravado`) e um aviso opcional
/// (o motivo).
fn gravar_ao_lado_com(
    host: &dyn HostApi,
    sufixo: &str,
    caminho_de: fn(&Path, &str) -> Option<PathBuf>,
    rotulo: &str,
    gravar: impl FnOnce(&Path) -> Result<(), String>,
) -> (String, Option<String>) {
    let Some(dwg) = caminho_do_desenho(host) else {
        return (
            format!("{rotulo} não gravado"),
            Some(format!(
                "o desenho ainda não foi salvo; o {rotulo} não foi gravado (salve o desenho e rode de novo)"
            )),
        );
    };
    let Some(caminho) = caminho_de(&dwg, sufixo) else {
        return (
            format!("{rotulo} não gravado"),
            Some(format!(
                "não foi possível montar o nome do {rotulo} a partir de «{}»; o {rotulo} não foi gravado",
                dwg.display()
            )),
        );
    };
    match gravar(&caminho) {
        Err(motivo) => (format!("{rotulo} não gravado"), Some(motivo)),
        Ok(()) => (format!("{rotulo}: {}", caminho.display()), None),
    }
}

/// Grava `conteudo` (CSV, com BOM) ao lado do desenho com o sufixo dado. Devolve o texto para a
/// situação e um aviso opcional (o motivo de não ter gravado).
pub(crate) fn gravar_ao_lado(
    host: &dyn HostApi,
    sufixo: &str,
    conteudo: &str,
) -> (String, Option<String>) {
    gravar_ao_lado_com(host, sufixo, caminho_csv, "CSV", |c| {
        gravar_csv(c, conteudo)
    })
}

/// Grava a planilha `bytes` (`.xlsx`, sem BOM) ao lado do desenho com o sufixo dado. Mesmo
/// comportamento de [`gravar_ao_lado`]: situação e aviso opcional.
pub(crate) fn gravar_xlsx_ao_lado(
    host: &dyn HostApi,
    sufixo: &str,
    bytes: &[u8],
) -> (String, Option<String>) {
    gravar_ao_lado_com(host, sufixo, caminho_xlsx, "XLSX", |c| {
        gravar_bytes(c, bytes)
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use crate::teste_host::FakeHost;

    /// Pasta temporária única do teste (apagada no fim).
    struct Pasta(PathBuf);

    impl Pasta {
        fn nova(nome: &str) -> Self {
            let p = std::env::temp_dir().join(format!("trsul-4d-{nome}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Pasta(p)
        }
    }

    impl Drop for Pasta {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn c1_caminho_do_csv() {
        assert_eq!(
            caminho_csv(Path::new("/a/b/canal C2.dwg"), "volumes"),
            Some(PathBuf::from("/a/b/canal C2-volumes.csv"))
        );
        assert_eq!(
            caminho_csv(Path::new("/a/canal.v2.dwg"), "volumes"),
            Some(PathBuf::from("/a/canal.v2-volumes.csv"))
        );
        assert_eq!(caminho_csv(Path::new("a.dwg"), "x"), None);
        assert_eq!(caminho_csv(Path::new("/"), "x"), None);
    }

    #[test]
    fn c2_grava_com_bom_e_sobrescreve() {
        let pasta = Pasta::nova("c2");
        let caminho = pasta.0.join("x.csv");
        gravar_csv(&caminho, "a;b\n").unwrap();
        let bytes = std::fs::read(&caminho).unwrap();
        assert_eq!(&bytes[..3], &[0xEF, 0xBB, 0xBF]);
        assert_eq!(&bytes[3..], b"a;b\n");
        gravar_csv(&caminho, "c\n").unwrap();
        let bytes = std::fs::read(&caminho).unwrap();
        assert_eq!(&bytes[3..], b"c\n");
    }

    #[test]
    fn c3_pasta_inexistente_da_erro_com_o_caminho() {
        let pasta = Pasta::nova("c3");
        let caminho = pasta.0.join("nao-existe").join("x.csv");
        let erro = gravar_csv(&caminho, "a").unwrap_err();
        assert!(erro.contains(&caminho.display().to_string()), "{erro}");
        assert!(erro.contains("aberto em outro programa"), "{erro}");
    }

    #[test]
    fn c4_desenho_nao_salvo_nao_grava() {
        let h = FakeHost::default();
        let (situacao, aviso) = gravar_ao_lado(&h, "volumes", "x");
        assert_eq!(situacao, "CSV não gravado");
        assert!(aviso.unwrap().contains("ainda não foi salvo"));
        assert_eq!(nome_do_desenho(&h), "desenho não salvo");
    }

    #[test]
    fn c5_grava_ao_lado_do_desenho() {
        let pasta = Pasta::nova("c5");
        let h = FakeHost {
            caminho: Some(pasta.0.join("teste 4d.dwg")),
            ..FakeHost::default()
        };
        let (situacao, aviso) = gravar_ao_lado(&h, "hidraulica", "x\n");
        assert!(aviso.is_none());
        let esperado = pasta.0.join("teste 4d-hidraulica.csv");
        assert_eq!(situacao, format!("CSV: {}", esperado.display()));
        assert!(esperado.is_file());
        assert_eq!(nome_do_desenho(&h), "teste 4d.dwg");
    }

    #[test]
    fn c6_caminho_do_xlsx_ao_lado() {
        assert_eq!(
            caminho_ao_lado(Path::new("/a/b/canal C2.dwg"), "ferros", "xlsx"),
            Some(PathBuf::from("/a/b/canal C2-ferros.xlsx"))
        );
        assert_eq!(caminho_ao_lado(Path::new("/"), "ferros", "xlsx"), None);
    }

    #[test]
    fn c7_grava_xlsx_com_os_bytes_exatos() {
        let pasta = Pasta::nova("c7");
        let h = FakeHost {
            caminho: Some(pasta.0.join("teste 4d.dwg")),
            ..FakeHost::default()
        };
        let bytes = [0x50u8, 0x4B, 0x00, 0xFF, 0x0A];
        let (situacao, aviso) = gravar_xlsx_ao_lado(&h, "ferros", &bytes);
        assert!(aviso.is_none());
        let esperado = pasta.0.join("teste 4d-ferros.xlsx");
        assert_eq!(situacao, format!("XLSX: {}", esperado.display()));
        assert_eq!(std::fs::read(&esperado).unwrap(), bytes);
    }

    #[test]
    fn c9_xlsx_que_nao_grava_da_aviso_com_o_motivo() {
        let pasta = Pasta::nova("c9");
        let h = FakeHost {
            caminho: Some(pasta.0.join("nao-existe").join("x.dwg")),
            ..FakeHost::default()
        };
        let (situacao, aviso) = gravar_xlsx_ao_lado(&h, "ferros", &[1, 2]);
        assert_eq!(situacao, "XLSX não gravado");
        assert!(aviso.unwrap().contains("não foi possível gravar"));
    }

    #[test]
    fn c8_xlsx_com_desenho_nao_salvo_nao_grava() {
        let h = FakeHost::default();
        let (situacao, aviso) = gravar_xlsx_ao_lado(&h, "ferros", &[1, 2]);
        assert_eq!(situacao, "XLSX não gravado");
        assert!(aviso.unwrap().contains("ainda não foi salvo"));
    }
}

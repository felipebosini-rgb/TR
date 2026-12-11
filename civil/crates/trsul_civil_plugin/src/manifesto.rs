//! Identidade do plugin: o `MANIFESTO` que a base lê e a linha de versão.
//!
//! Os valores repetem o `plugin.toml` da raiz da crate; os testes deste módulo
//! conferem que os dois não divergem.

use ocs_plugin_api::API_VERSION;
use ocs_plugin_api::manifest::{ApiVersion, PluginManifest};

/// Manifesto do plugin entregue à base.
pub(crate) static MANIFESTO: PluginManifest = PluginManifest {
    id: "br.trsul.civil",
    name: "TRSul Civil",
    version: env!("CARGO_PKG_VERSION"),
    description: "Extensão civil do TRSul CAD (PCHs e UHEs)",
    api_version: ApiVersion::CURRENT,
    ribbon_order: 90,
    xdata_apps: &["TRSUL_CIVIL", "TRSBIM"],
    command_prefixes: &["TRS_"],
};

/// Texto que o comando `TRS_VERSAO` mostra na linha de comando.
pub(crate) fn texto_versao() -> String {
    format!(
        "TRSul civil {} (API {})",
        env!("CARGO_PKG_VERSION"),
        API_VERSION
    )
}

#[cfg(test)]
mod testes {
    use super::*;

    /// `plugin.toml` da raiz da crate, lido em tempo de compilação.
    const PLUGIN_TOML: &str = include_str!("../plugin.toml");

    /// Confere se o `plugin.toml` tem a linha exata `linha`.
    fn tem_linha(linha: &str) -> bool {
        PLUGIN_TOML.lines().any(|l| l.trim() == linha)
    }

    #[test]
    fn texto_versao_fixo() {
        assert_eq!(texto_versao(), "TRSul civil 0.1.0 (API 46)");
    }

    #[test]
    fn plugin_toml_bate_com_o_manifesto() {
        assert!(tem_linha(&format!("id = \"{}\"", MANIFESTO.id)));
        assert!(tem_linha(&format!(
            "version = \"{}\"",
            env!("CARGO_PKG_VERSION")
        )));
        assert!(tem_linha(&format!("api_version = {API_VERSION}")));
        assert!(tem_linha("command_prefixes = [\"TRS_\"]"));
        assert!(tem_linha("xdata_apps = [\"TRSUL_CIVIL\", \"TRSBIM\"]"));
        assert!(tem_linha(&format!(
            "ribbon_order = {}",
            MANIFESTO.ribbon_order
        )));
        assert_eq!(MANIFESTO.command_prefixes, &["TRS_"]);
        assert_eq!(MANIFESTO.xdata_apps, &["TRSUL_CIVIL", "TRSBIM"]);
    }

    #[test]
    fn todo_prefixo_de_comando_comeca_por_trs() {
        assert!(
            MANIFESTO
                .command_prefixes
                .iter()
                .all(|p| p.starts_with("TRS_"))
        );
    }
}

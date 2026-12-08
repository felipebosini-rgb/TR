//! Aba "Usina" na faixa de opções. Os grupos entram no passo 4E.

use ocs_plugin_api::ribbon::{CadModule, RibbonGroup};

/// Módulo de faixa da extensão civil.
#[derive(Debug)]
pub(crate) struct Faixa;

impl CadModule for Faixa {
    fn id(&self) -> &'static str {
        "trsul_civil"
    }

    fn title(&self) -> &'static str {
        "Usina"
    }

    fn ribbon_groups(&self) -> &[RibbonGroup] {
        &[]
    }
}

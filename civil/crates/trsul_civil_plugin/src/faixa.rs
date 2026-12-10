//! Aba "Usina" na faixa de opções, com o grupo "Cava" (e ícones SVG).

use std::sync::LazyLock;

use ocs_plugin_api::ribbon::{CadModule, IconKind, ModuleEvent, RibbonGroup, RibbonItem, ToolDef};

static ICONE_CAVA: &[u8] = include_bytes!("../icones/cava.svg");
static ICONE_CAVA_SECAO: &[u8] = include_bytes!("../icones/cava_secao.svg");
static ICONE_CAVA_VOLUMES: &[u8] = include_bytes!("../icones/cava_volumes.svg");

static GRUPOS: LazyLock<Vec<RibbonGroup>> = LazyLock::new(|| {
    vec![RibbonGroup {
        title: "Cava",
        tools: vec![
            RibbonItem::LargeTool(ToolDef {
                id: "TRS_CAVA",
                label: "Cava",
                icon: IconKind::Svg(ICONE_CAVA),
                event: ModuleEvent::Command("TRS_CAVA".to_owned()),
            }),
            RibbonItem::LargeTool(ToolDef {
                id: "TRS_CAVASECAO",
                label: "Seções",
                icon: IconKind::Svg(ICONE_CAVA_SECAO),
                event: ModuleEvent::Command("TRS_CAVASECAO".to_owned()),
            }),
            RibbonItem::LargeTool(ToolDef {
                id: "TRS_CAVAVOLUMES",
                label: "Volumes",
                icon: IconKind::Svg(ICONE_CAVA_VOLUMES),
                event: ModuleEvent::Command("TRS_CAVAVOLUMES".to_owned()),
            }),
        ],
    }]
});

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
        &GRUPOS
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;

    #[test]
    fn aba_usina_tem_grupo_cava_com_tres_botoes() {
        let f = Faixa;
        assert_eq!(f.id(), "trsul_civil");
        assert_eq!(f.title(), "Usina");
        let grupos = f.ribbon_groups();
        assert_eq!(grupos.len(), 1);
        assert_eq!(grupos[0].title, "Cava");
        assert_eq!(grupos[0].tools.len(), 3);
    }
}

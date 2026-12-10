//! Aba "Usina" na faixa de opções.

use std::sync::OnceLock;

use ocs_plugin_api::ribbon::{CadModule, IconKind, ModuleEvent, RibbonGroup, RibbonItem, ToolDef};

use crate::barragem;
use crate::barragem_secoes;
use crate::barragem_volumes;
use crate::ensecadeira;
use crate::ensecadeira_secoes;
use crate::ensecadeira_volumes;

/// Módulo de faixa da extensão civil.
#[derive(Debug)]
pub(crate) struct Faixa;

static GRUPOS: OnceLock<Vec<RibbonGroup>> = OnceLock::new();

impl CadModule for Faixa {
    fn id(&self) -> &'static str {
        "trsul_civil"
    }

    fn title(&self) -> &'static str {
        "Usina"
    }

    fn ribbon_groups(&self) -> &[RibbonGroup] {
        GRUPOS.get_or_init(|| {
            vec![
                RibbonGroup {
                    title: "Desvio",
                    tools: vec![
                        RibbonItem::LargeTool(ToolDef {
                            id: ensecadeira::COMANDO,
                            label: "Ensecadeira",
                            icon: IconKind::Glyph("⛰"),
                            event: ModuleEvent::Command(ensecadeira::COMANDO.to_owned()),
                        }),
                        RibbonItem::LargeTool(ToolDef {
                            id: ensecadeira_secoes::COMANDO,
                            label: "Seções Ensec.",
                            icon: IconKind::Glyph("▤"),
                            event: ModuleEvent::Command(ensecadeira_secoes::COMANDO.to_owned()),
                        }),
                        RibbonItem::LargeTool(ToolDef {
                            id: ensecadeira_volumes::COMANDO,
                            label: "Vol. Ensec.",
                            icon: IconKind::Glyph("∑"),
                            event: ModuleEvent::Command(ensecadeira_volumes::COMANDO.to_owned()),
                        }),
                    ],
                },
                RibbonGroup {
                    title: "Barragem",
                    tools: vec![
                        RibbonItem::LargeTool(ToolDef {
                            id: barragem::COMANDO,
                            label: "Barragem",
                            icon: IconKind::Glyph("⛰"),
                            event: ModuleEvent::Command(barragem::COMANDO.to_owned()),
                        }),
                        RibbonItem::LargeTool(ToolDef {
                            id: barragem_secoes::COMANDO,
                            label: "Seções Barr.",
                            icon: IconKind::Glyph("▤"),
                            event: ModuleEvent::Command(barragem_secoes::COMANDO.to_owned()),
                        }),
                        RibbonItem::LargeTool(ToolDef {
                            id: barragem_volumes::COMANDO,
                            label: "Vol. Barr.",
                            icon: IconKind::Glyph("∑"),
                            event: ModuleEvent::Command(barragem_volumes::COMANDO.to_owned()),
                        }),
                    ],
                },
            ]
        })
    }
}

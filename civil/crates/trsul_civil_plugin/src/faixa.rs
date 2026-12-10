//! Aba "Usina" na faixa de opções.

use std::sync::OnceLock;

use ocs_plugin_api::ribbon::{CadModule, IconKind, ModuleEvent, RibbonGroup, RibbonItem, ToolDef};

use crate::{armaduras, bim, bim_prancha};

/// Módulo de faixa da extensão civil.
#[derive(Debug)]
pub(crate) struct Faixa;

fn botao(id: &'static str, label: &'static str, svg: &'static [u8]) -> RibbonItem {
    RibbonItem::LargeTool(ToolDef {
        id,
        label,
        icon: IconKind::Svg(svg),
        event: ModuleEvent::Command(id.to_owned()),
    })
}

impl CadModule for Faixa {
    fn id(&self) -> &'static str {
        "trsul_civil"
    }

    fn title(&self) -> &'static str {
        "Usina"
    }

    fn ribbon_groups(&self) -> &[RibbonGroup] {
        static GRUPOS: OnceLock<Vec<RibbonGroup>> = OnceLock::new();
        GRUPOS.get_or_init(|| {
            vec![
                RibbonGroup {
                    title: "BIM",
                    tools: vec![
                        botao(
                            bim::COMANDO_BIM,
                            "Projeto BIM",
                            include_bytes!("../assets/icons/bim_projeto.svg"),
                        ),
                        botao(
                            bim::COMANDO_QUANTITATIVOS,
                            "Quantitativos",
                            include_bytes!("../assets/icons/bim_quantitativos.svg"),
                        ),
                        botao(
                            bim_prancha::COMANDO_BIM_PRANCHA,
                            "Prancha BIM",
                            include_bytes!("../assets/icons/bim_prancha.svg"),
                        ),
                        botao(
                            bim::COMANDO_EXPORTAR_IFC,
                            "Exportar IFC",
                            include_bytes!("../assets/icons/bim_ifc.svg"),
                        ),
                    ],
                },
                RibbonGroup {
                    title: "Armaduras",
                    tools: vec![
                        botao(
                            armaduras::COMANDO_IFC,
                            "Armadura IFC",
                            include_bytes!("../assets/icons/armadura_ifc.svg"),
                        ),
                        botao(
                            armaduras::COMANDO_AVULSA,
                            "Posição Avulsa",
                            include_bytes!("../assets/icons/posicao_avulsa.svg"),
                        ),
                        botao(
                            armaduras::COMANDO_LISTA,
                            "Lista de Ferros",
                            include_bytes!("../assets/icons/lista_ferros.svg"),
                        ),
                        botao(
                            armaduras::COMANDO_CHAMADAS,
                            "Chamadas",
                            include_bytes!("../assets/icons/chamadas.svg"),
                        ),
                    ],
                },
            ]
        })
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn aba_usina_expoe_grupos_bim_e_armaduras() {
        let f = Faixa;
        assert_eq!(f.title(), "Usina");
        let grupos = f.ribbon_groups();
        assert!(grupos.iter().any(|g| g.title == "BIM"));
        assert!(grupos.iter().any(|g| g.title == "Armaduras"));
    }
}

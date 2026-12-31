//! Aba "Usina" na faixa de opções (etapa 4E).
//!
//! Os grupos e botões são declarados na tabela estática [`GRUPOS`], facilitando a adição
//! dos grupos futuros (Pranchas, Ensecadeira, Acessos, Barragem, Cava, BIM e Armaduras)
//! sem alterar a lógica de montagem.

use std::sync::OnceLock;

use ocs_plugin_api::ribbon::{CadModule, IconKind, ModuleEvent, RibbonGroup, RibbonItem, ToolDef};

use crate::armadura_3d;
use crate::armadura_converter;
use crate::armadura_corte_comando;
use crate::armaduras;
use crate::armar;
use crate::barra;
use crate::barragem;
use crate::barragem_secoes;
use crate::barragem_volumes;
use crate::bim;
use crate::bim_prancha;
use crate::cava;
use crate::cava_volumes;
use crate::concreto_3d;
use crate::concreto_comando;
use crate::conjunto_apagar;
use crate::conjunto_editar;
use crate::conjunto_sincronizar;
use crate::ensecadeira;
use crate::ensecadeira_3d;
use crate::ensecadeira_secoes;
use crate::ensecadeira_volumes;
use crate::forma_prancha_comando;
use crate::malha;
use crate::malha_editar;
use crate::prancha_comando;

/// Definição estática de um botão na faixa.
struct BotaoDef {
    id: &'static str,
    rotulo: &'static str,
    comando: &'static str,
    grande: bool,
    icone: &'static [u8],
}

/// Definição estática de um grupo da aba "Usina".
struct GrupoDef {
    titulo: &'static str,
    botoes: &'static [BotaoDef],
}

/// Tabela de dados dos grupos e botões da aba "Usina", na ordem de exibição.
///
/// O primeiro botão de cada grupo usa [`RibbonItem::LargeTool`] (`grande: true`);
/// os demais usam [`RibbonItem::LabeledTool`] (`grande: false`).
const GRUPOS: &[GrupoDef] = &[
    GrupoDef {
        titulo: "Terreno",
        botoes: &[
            BotaoDef {
                id: "TRS_BTN_IMPORTPOINTS",
                rotulo: "Importar pontos",
                comando: "IMPORTPOINTS",
                grande: true,
                icone: include_bytes!("../icones/importar_pontos.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_CREATESURFACE",
                rotulo: "Criar superfície",
                comando: "CREATESURFACE",
                grande: false,
                icone: include_bytes!("../icones/criar_superficie.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_IMPORTARLANDXML",
                rotulo: "Importar LandXML",
                comando: "TRS_IMPORTARLANDXML",
                grande: false,
                icone: include_bytes!("../icones/importar_landxml.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_USARDESENHO",
                rotulo: "Usar desenho",
                comando: "TRS_USARDESENHO",
                grande: false,
                icone: include_bytes!("../icones/usar_desenho.svg"),
            },
        ],
    },
    GrupoDef {
        titulo: "Eixo e perfil",
        botoes: &[
            BotaoDef {
                id: "TRS_BTN_CREATEALIGNMENT",
                rotulo: "Criar eixo",
                comando: "CREATEALIGNMENT",
                grande: true,
                icone: include_bytes!("../icones/criar_eixo.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_CREATESURFACEPROFILE",
                rotulo: "Perfil do terreno",
                comando: "CREATESURFACEPROFILE",
                grande: false,
                icone: include_bytes!("../icones/perfil_terreno.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_CREATEPROFILE",
                rotulo: "Criar perfil",
                comando: "CREATEPROFILE",
                grande: false,
                icone: include_bytes!("../icones/criar_perfil.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_CREATEPROFILEVIEW",
                rotulo: "Vista de perfil",
                comando: "CREATEPROFILEVIEW",
                grande: false,
                icone: include_bytes!("../icones/vista_perfil.svg"),
            },
        ],
    },
    GrupoDef {
        titulo: "Desvio",
        botoes: &[
            BotaoDef {
                id: "TRS_BTN_CANALCOMPLETO",
                rotulo: "Canal completo",
                comando: "TRS_CANALCOMPLETO",
                grande: true,
                icone: include_bytes!("../icones/canal_completo.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_SECAOTIPO",
                rotulo: "Seção-tipo",
                comando: "TRS_SECAOTIPO",
                grande: false,
                icone: include_bytes!("../icones/secao_tipo.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_CANALDESVIO",
                rotulo: "Canal de desvio",
                comando: "TRS_CANALDESVIO",
                grande: false,
                icone: include_bytes!("../icones/canal_desvio.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_SECOES",
                rotulo: "Seções",
                comando: "TRS_SECOES",
                grande: false,
                icone: include_bytes!("../icones/secoes.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_ENSECADEIRA",
                rotulo: "Ensecadeira",
                comando: ensecadeira::COMANDO,
                grande: false,
                icone: include_bytes!("../icones/canal_desvio.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_ENSECADEIRA_SECOES",
                rotulo: "Seções Ensec.",
                comando: ensecadeira_secoes::COMANDO,
                grande: false,
                icone: include_bytes!("../icones/secoes.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_ENSECADEIRA_VOLUMES",
                rotulo: "Vol. Ensec.",
                comando: ensecadeira_volumes::COMANDO,
                grande: false,
                icone: include_bytes!("../icones/volumes.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_ENSECADEIRA_3D",
                rotulo: "Ensecadeira 3D",
                comando: ensecadeira_3d::COMANDO,
                grande: false,
                icone: include_bytes!("../icones/canal_desvio.svg"),
            },
        ],
    },
    GrupoDef {
        titulo: "Resultados",
        botoes: &[
            BotaoDef {
                id: "TRS_BTN_VOLUMES",
                rotulo: "Volumes",
                comando: "TRS_VOLUMES",
                grande: true,
                icone: include_bytes!("../icones/volumes.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_HIDRAULICA",
                rotulo: "Hidráulica",
                comando: "TRS_HIDRAULICA",
                grande: false,
                icone: include_bytes!("../icones/hidraulica.svg"),
            },
        ],
    },
    GrupoDef {
        titulo: "Projeto",
        botoes: &[
            BotaoDef {
                id: "TRS_BTN_PROJETO",
                rotulo: "Projeto",
                comando: "TRS_PROJETO",
                grande: true,
                icone: include_bytes!("../icones/projeto.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_EXPORTARLANDXML",
                rotulo: "Exportar LandXML",
                comando: "TRS_EXPORTARLANDXML",
                grande: false,
                icone: include_bytes!("../icones/exportar_landxml.svg"),
            },
        ],
    },
    GrupoDef {
        titulo: "Pranchas",
        botoes: &[BotaoDef {
            id: "TRS_BTN_PRANCHAS",
            rotulo: "Pranchas",
            comando: "TRS_PRANCHAS",
            grande: true,
            icone: include_bytes!("../icones/pranchas.svg"),
        }],
    },
    GrupoDef {
        titulo: "Acessos",
        botoes: &[
            BotaoDef {
                id: "TRS_BTN_ACESSO",
                rotulo: "Acesso",
                comando: "TRS_ACESSO",
                grande: true,
                icone: include_bytes!("../icones/acesso.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_ACESSOSECOES",
                rotulo: "Seções acesso",
                comando: "TRS_ACESSOSECOES",
                grande: false,
                icone: include_bytes!("../icones/acesso_secoes.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_ACESSOVOLUMES",
                rotulo: "Volumes acesso",
                comando: "TRS_ACESSOVOLUMES",
                grande: false,
                icone: include_bytes!("../icones/acesso_volumes.svg"),
            },
        ],
    },
    GrupoDef {
        titulo: "Barragem",
        botoes: &[
            BotaoDef {
                id: "TRS_BTN_BARRAGEM",
                rotulo: "Barragem",
                comando: barragem::COMANDO,
                grande: true,
                icone: include_bytes!("../icones/canal_desvio.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_BARRAGEM_SECOES",
                rotulo: "Seções Barr.",
                comando: barragem_secoes::COMANDO,
                grande: false,
                icone: include_bytes!("../icones/secoes.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_BARRAGEM_VOLUMES",
                rotulo: "Vol. Barr.",
                comando: barragem_volumes::COMANDO,
                grande: false,
                icone: include_bytes!("../icones/volumes.svg"),
            },
        ],
    },
    GrupoDef {
        titulo: "Cava",
        botoes: &[
            BotaoDef {
                id: "TRS_BTN_CAVA",
                rotulo: "Cava",
                comando: cava::COMANDO_CAVA,
                grande: true,
                icone: include_bytes!("../icones/cava.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_CAVASECAO",
                rotulo: "Seções cava",
                comando: cava::COMANDO_SECAO,
                grande: false,
                icone: include_bytes!("../icones/cava_secao.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_CAVAVOLUMES",
                rotulo: "Volumes cava",
                comando: cava::COMANDO_VOLUMES,
                grande: false,
                icone: include_bytes!("../icones/cava_volumes.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_CAVATERRENOFINAL",
                rotulo: "Terreno final",
                comando: cava_volumes::COMANDO_TERRENO,
                grande: false,
                icone: include_bytes!("../icones/criar_superficie.svg"),
            },
        ],
    },
    GrupoDef {
        titulo: "BIM",
        botoes: &[
            BotaoDef {
                id: "TRS_BTN_BIM",
                rotulo: "Projeto BIM",
                comando: bim::COMANDO_BIM,
                grande: true,
                icone: include_bytes!("../assets/icons/bim_projeto.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_BIM_CONCRETO",
                rotulo: "Concreto",
                comando: concreto_comando::COMANDO,
                grande: false,
                icone: include_bytes!("../assets/icons/bim_concreto.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_BIM_CONCRETO_REMOVER",
                rotulo: "Remover concreto",
                comando: concreto_comando::COMANDO_REMOVER,
                grande: false,
                icone: include_bytes!("../assets/icons/bim_concreto_remover.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_BIM_FORMA_PRANCHA",
                rotulo: "Prancha de fôrma",
                comando: forma_prancha_comando::COMANDO,
                grande: false,
                icone: include_bytes!("../assets/icons/forma_prancha.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_BIM_FORMA_PRANCHA_REFAZER",
                rotulo: "Refazer fôrma",
                comando: forma_prancha_comando::COMANDO_REFAZER,
                grande: false,
                icone: include_bytes!("../assets/icons/forma_prancha_refazer.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_BIM_FORMA_PRANCHA_APAGAR",
                rotulo: "Apagar fôrma",
                comando: forma_prancha_comando::COMANDO_APAGAR,
                grande: false,
                icone: include_bytes!("../assets/icons/forma_prancha_apagar.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_BIM_QUANTITATIVOS",
                rotulo: "Quantitativos",
                comando: bim::COMANDO_QUANTITATIVOS,
                grande: false,
                icone: include_bytes!("../assets/icons/bim_quantitativos.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_BIM_PRANCHA",
                rotulo: "Prancha BIM",
                comando: bim_prancha::COMANDO_BIM_PRANCHA,
                grande: false,
                icone: include_bytes!("../assets/icons/bim_prancha.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_BIM_IFC",
                rotulo: "Exportar IFC",
                comando: bim::COMANDO_EXPORTAR_IFC,
                grande: false,
                icone: include_bytes!("../assets/icons/bim_ifc.svg"),
            },
        ],
    },
    GrupoDef {
        titulo: "Armaduras",
        botoes: &[
            BotaoDef {
                id: "TRS_BTN_ARMADURA_IFC",
                rotulo: "Armadura IFC",
                comando: armaduras::COMANDO_IFC,
                grande: true,
                icone: include_bytes!("../assets/icons/armadura_ifc.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_POSICAO_AVULSA",
                rotulo: "Posição Avulsa",
                comando: armaduras::COMANDO_AVULSA,
                grande: false,
                icone: include_bytes!("../assets/icons/posicao_avulsa.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_LISTA_FERROS",
                rotulo: "Lista de Ferros",
                comando: armaduras::COMANDO_LISTA,
                grande: false,
                icone: include_bytes!("../assets/icons/lista_ferros.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_CHAMADAS",
                rotulo: "Detalhes",
                comando: armaduras::COMANDO_CHAMADAS,
                grande: false,
                icone: include_bytes!("../assets/icons/chamadas.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_ARMADURA_3D",
                rotulo: "Barras 3D",
                comando: armadura_3d::COMANDO,
                grande: false,
                icone: include_bytes!("../assets/icons/armadura_3d.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_ARMADURA_CONVERTER",
                rotulo: "Converter do Revit",
                comando: armadura_converter::COMANDO,
                grande: false,
                icone: include_bytes!("../assets/icons/armadura_converter.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_CONCRETO_3D",
                rotulo: "Concreto 3D",
                comando: concreto_3d::COMANDO,
                grande: false,
                icone: include_bytes!("../assets/icons/armadura_3d.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_ARMADURA_CORTE",
                rotulo: "Corte",
                comando: armadura_corte_comando::COMANDO,
                grande: false,
                icone: include_bytes!("../assets/icons/armadura_corte.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_ARMADURA_CORTE_REFAZER",
                rotulo: "Refazer corte",
                comando: armadura_corte_comando::COMANDO_REFAZER,
                grande: false,
                icone: include_bytes!("../assets/icons/armadura_corte_refazer.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_ARMADURA_PRANCHA",
                rotulo: "Prancha",
                comando: prancha_comando::COMANDO,
                grande: false,
                icone: include_bytes!("../assets/icons/armadura_prancha.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_ARMADURA_PRANCHA_REFAZER",
                rotulo: "Refazer prancha",
                comando: prancha_comando::COMANDO_REFAZER,
                grande: false,
                icone: include_bytes!("../assets/icons/armadura_prancha_refazer.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_ARMADURA_PRANCHA_APAGAR",
                rotulo: "Apagar prancha",
                comando: prancha_comando::COMANDO_APAGAR,
                grande: false,
                icone: include_bytes!("../assets/icons/armadura_prancha_apagar.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_BARRA",
                rotulo: "Barra",
                comando: barra::COMANDO,
                grande: false,
                icone: include_bytes!("../assets/icons/barra.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_CONJUNTO_APAGAR",
                rotulo: "Apagar conjunto",
                comando: conjunto_apagar::COMANDO,
                grande: false,
                icone: include_bytes!("../assets/icons/conjunto_apagar.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_CONJUNTO_EDITAR",
                rotulo: "Editar conjunto",
                comando: conjunto_editar::COMANDO,
                grande: false,
                icone: include_bytes!("../assets/icons/conjunto_editar.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_CONJUNTO_SINCRONIZAR",
                rotulo: "Sincronizar conjuntos",
                comando: conjunto_sincronizar::COMANDO,
                grande: false,
                icone: include_bytes!("../assets/icons/conjunto_sincronizar.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_MALHA",
                rotulo: "Malha",
                comando: malha::COMANDO,
                grande: false,
                icone: include_bytes!("../assets/icons/malha.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_MALHA_EDITAR",
                rotulo: "Editar malha",
                comando: malha_editar::COMANDO_EDITAR,
                grande: false,
                icone: include_bytes!("../assets/icons/malha_editar.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_MALHA_APAGAR",
                rotulo: "Apagar malha",
                comando: malha_editar::COMANDO_APAGAR,
                grande: false,
                icone: include_bytes!("../assets/icons/malha_apagar.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_ARMAR",
                rotulo: "Armar peça",
                comando: armar::COMANDO,
                grande: false,
                icone: include_bytes!("../assets/icons/armar.svg"),
            },
            BotaoDef {
                id: "TRS_BTN_ARMAR_APAGAR",
                rotulo: "Apagar armação",
                comando: armar::COMANDO_APAGAR,
                grande: false,
                icone: include_bytes!("../assets/icons/armar_apagar.svg"),
            },
        ],
    },
];

fn montar_grupos() -> Vec<RibbonGroup> {
    GRUPOS
        .iter()
        .map(|grupo| RibbonGroup {
            title: grupo.titulo,
            tools: grupo
                .botoes
                .iter()
                .map(|botao| {
                    let def = ToolDef {
                        id: botao.id,
                        label: botao.rotulo,
                        icon: IconKind::Svg(botao.icone),
                        event: ModuleEvent::Command(botao.comando.to_owned()),
                    };
                    if botao.grande {
                        RibbonItem::LargeTool(def)
                    } else {
                        RibbonItem::LabeledTool(def)
                    }
                })
                .collect(),
        })
        .collect()
}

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
        static GRUPOS_CACHE: OnceLock<Vec<RibbonGroup>> = OnceLock::new();
        GRUPOS_CACHE.get_or_init(montar_grupos).as_slice()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::comandos::COMANDOS_PUBLICOS;

    /// Lista fechada dos comandos da base usados nos botões da aba "Usina".
    const COMANDOS_BASE: &[&str] = &[
        "IMPORTPOINTS",
        "CREATESURFACE",
        "CREATEALIGNMENT",
        "CREATESURFACEPROFILE",
        "CREATEPROFILE",
        "CREATEPROFILEVIEW",
    ];

    fn extrair_tool(item: &RibbonItem) -> (&ToolDef, bool) {
        match item {
            RibbonItem::LargeTool(def) => (def, true),
            RibbonItem::LabeledTool(def) => (def, false),
            _ => panic!("item inesperado na faixa Usina"),
        }
    }

    #[test]
    fn grupos_na_ordem_e_contagem_exata() {
        let faixa = Faixa;
        assert_eq!(faixa.id(), "trsul_civil");
        assert_eq!(faixa.title(), "Usina");

        let grupos = faixa.ribbon_groups();
        let titulos: Vec<&str> = grupos.iter().map(|g| g.title).collect();
        assert_eq!(
            titulos,
            vec![
                "Terreno",
                "Eixo e perfil",
                "Desvio",
                "Resultados",
                "Projeto",
                "Pranchas",
                "Acessos",
                "Barragem",
                "Cava",
                "BIM",
                "Armaduras",
            ]
        );

        let contagens: Vec<usize> = grupos.iter().map(|g| g.tools.len()).collect();
        assert_eq!(contagens, vec![4, 4, 8, 2, 2, 1, 3, 3, 4, 9, 21]);
        assert_eq!(contagens.iter().sum::<usize>(), 61);

        for grupo in grupos {
            for (idx, item) in grupo.tools.iter().enumerate() {
                let (_, eh_grande) = extrair_tool(item);
                assert_eq!(
                    eh_grande,
                    idx == 0,
                    "grupo «{}», botão {}: primeiro deve ser LargeTool e os demais LabeledTool",
                    grupo.title,
                    idx
                );
            }
        }
    }

    #[test]
    fn botoes_apontam_para_comandos_validos() {
        let faixa = Faixa;
        let esperados: &[(&str, &[(&str, &str)])] = &[
            (
                "Terreno",
                &[
                    ("Importar pontos", "IMPORTPOINTS"),
                    ("Criar superfície", "CREATESURFACE"),
                    ("Importar LandXML", "TRS_IMPORTARLANDXML"),
                    ("Usar desenho", "TRS_USARDESENHO"),
                ],
            ),
            (
                "Eixo e perfil",
                &[
                    ("Criar eixo", "CREATEALIGNMENT"),
                    ("Perfil do terreno", "CREATESURFACEPROFILE"),
                    ("Criar perfil", "CREATEPROFILE"),
                    ("Vista de perfil", "CREATEPROFILEVIEW"),
                ],
            ),
            (
                "Desvio",
                &[
                    ("Canal completo", "TRS_CANALCOMPLETO"),
                    ("Seção-tipo", "TRS_SECAOTIPO"),
                    ("Canal de desvio", "TRS_CANALDESVIO"),
                    ("Seções", "TRS_SECOES"),
                    ("Ensecadeira", ensecadeira::COMANDO),
                    ("Seções Ensec.", ensecadeira_secoes::COMANDO),
                    ("Vol. Ensec.", ensecadeira_volumes::COMANDO),
                    ("Ensecadeira 3D", ensecadeira_3d::COMANDO),
                ],
            ),
            (
                "Resultados",
                &[("Volumes", "TRS_VOLUMES"), ("Hidráulica", "TRS_HIDRAULICA")],
            ),
            (
                "Projeto",
                &[
                    ("Projeto", "TRS_PROJETO"),
                    ("Exportar LandXML", "TRS_EXPORTARLANDXML"),
                ],
            ),
            ("Pranchas", &[("Pranchas", "TRS_PRANCHAS")]),
            (
                "Acessos",
                &[
                    ("Acesso", "TRS_ACESSO"),
                    ("Seções acesso", "TRS_ACESSOSECOES"),
                    ("Volumes acesso", "TRS_ACESSOVOLUMES"),
                ],
            ),
            (
                "Barragem",
                &[
                    ("Barragem", barragem::COMANDO),
                    ("Seções Barr.", barragem_secoes::COMANDO),
                    ("Vol. Barr.", barragem_volumes::COMANDO),
                ],
            ),
            (
                "Cava",
                &[
                    ("Cava", cava::COMANDO_CAVA),
                    ("Seções cava", cava::COMANDO_SECAO),
                    ("Volumes cava", cava::COMANDO_VOLUMES),
                    ("Terreno final", cava_volumes::COMANDO_TERRENO),
                ],
            ),
            (
                "BIM",
                &[
                    ("Projeto BIM", bim::COMANDO_BIM),
                    ("Concreto", concreto_comando::COMANDO),
                    ("Remover concreto", concreto_comando::COMANDO_REMOVER),
                    ("Prancha de fôrma", forma_prancha_comando::COMANDO),
                    ("Refazer fôrma", forma_prancha_comando::COMANDO_REFAZER),
                    ("Apagar fôrma", forma_prancha_comando::COMANDO_APAGAR),
                    ("Quantitativos", bim::COMANDO_QUANTITATIVOS),
                    ("Prancha BIM", bim_prancha::COMANDO_BIM_PRANCHA),
                    ("Exportar IFC", bim::COMANDO_EXPORTAR_IFC),
                ],
            ),
            (
                "Armaduras",
                &[
                    ("Armadura IFC", armaduras::COMANDO_IFC),
                    ("Posição Avulsa", armaduras::COMANDO_AVULSA),
                    ("Lista de Ferros", armaduras::COMANDO_LISTA),
                    ("Detalhes", armaduras::COMANDO_CHAMADAS),
                    ("Barras 3D", armadura_3d::COMANDO),
                    ("Converter do Revit", armadura_converter::COMANDO),
                    ("Concreto 3D", concreto_3d::COMANDO),
                    ("Corte", armadura_corte_comando::COMANDO),
                    ("Refazer corte", armadura_corte_comando::COMANDO_REFAZER),
                    ("Prancha", prancha_comando::COMANDO),
                    ("Refazer prancha", prancha_comando::COMANDO_REFAZER),
                    ("Apagar prancha", prancha_comando::COMANDO_APAGAR),
                    ("Barra", barra::COMANDO),
                    ("Apagar conjunto", conjunto_apagar::COMANDO),
                    ("Editar conjunto", conjunto_editar::COMANDO),
                    ("Sincronizar conjuntos", conjunto_sincronizar::COMANDO),
                    ("Malha", malha::COMANDO),
                    ("Editar malha", malha_editar::COMANDO_EDITAR),
                    ("Apagar malha", malha_editar::COMANDO_APAGAR),
                    ("Armar peça", armar::COMANDO),
                    ("Apagar armação", armar::COMANDO_APAGAR),
                ],
            ),
        ];

        for (grupo, (titulo_esp, botoes_esp)) in faixa.ribbon_groups().iter().zip(esperados) {
            assert_eq!(grupo.title, *titulo_esp);
            assert_eq!(grupo.tools.len(), botoes_esp.len());
            for (item, (rotulo_esp, cmd_esp)) in grupo.tools.iter().zip(*botoes_esp) {
                let (def, _) = extrair_tool(item);
                assert_eq!(def.label, *rotulo_esp);
                let cmd = match &def.event {
                    ModuleEvent::Command(c) => c.as_str(),
                    other => panic!("evento inesperado em {}: {:?}", def.id, other),
                };
                assert_eq!(cmd, *cmd_esp);
                let valido = COMANDOS_PUBLICOS.contains(&cmd) || COMANDOS_BASE.contains(&cmd);
                assert!(
                    valido,
                    "comando «{}» não está em comandos.rs nem na lista fechada da base",
                    cmd
                );
            }
        }
    }

    #[test]
    fn rotulos_nao_vazios_sem_repeticao_e_ids_unicos() {
        let faixa = Faixa;
        let mut ids = HashSet::new();

        for grupo in faixa.ribbon_groups() {
            let mut rotulos_grupo = HashSet::new();
            for item in &grupo.tools {
                let (def, _) = extrair_tool(item);
                assert!(
                    !def.label.trim().is_empty(),
                    "rótulo vazio no grupo «{}»",
                    grupo.title
                );
                assert!(
                    rotulos_grupo.insert(def.label),
                    "rótulo repetido «{}» no grupo «{}»",
                    def.label,
                    grupo.title
                );
                assert!(
                    !def.id.trim().is_empty(),
                    "id vazio no grupo «{}»",
                    grupo.title
                );
                assert!(ids.insert(def.id), "id repetido na faixa: «{}»", def.id);
                match def.icon {
                    IconKind::Svg(bytes) => {
                        let svg = std::str::from_utf8(bytes).expect("SVG deve ser UTF-8");
                        assert!(svg.contains("<svg"), "ícone {} sem tag <svg", def.id);
                        assert!(
                            !svg.contains("<text"),
                            "ícone {} não deve conter <text",
                            def.id
                        );
                    }
                    IconKind::Glyph(_) => panic!("ícone {} deveria ser SVG", def.id),
                }
            }
        }
    }

    #[test]
    fn trsul_pgp_tem_dez_aliases_validos() {
        let conteudo = include_str!("../trsul.pgp");
        let mut pares: Vec<(String, String)> = Vec::new();
        let mut aliases_vistos = HashSet::new();

        for linha in conteudo.lines() {
            let limpa = linha.trim();
            if limpa.is_empty() || limpa.starts_with(';') {
                continue;
            }
            let (alias_raw, cmd_raw) = limpa
                .split_once(',')
                .expect("linha de alias em trsul.pgp deve conter vírgula");
            let alias = alias_raw.trim();
            let alvo = cmd_raw.trim();
            assert!(!alias.is_empty(), "alias vazio em trsul.pgp");
            assert!(
                alvo.starts_with('*'),
                "comando alvo em trsul.pgp deve começar com '*': «{}»",
                alvo
            );
            let cmd = alvo.trim_start_matches('*').trim();
            assert!(
                cmd.starts_with("TRS_"),
                "alias «{}» aponta para comando sem prefixo TRS_: «{}»",
                alias,
                cmd
            );
            assert!(
                COMANDOS_PUBLICOS.contains(&cmd),
                "alias «{}» aponta para comando TRS_ inexistente: «{}»",
                alias,
                cmd
            );
            assert!(
                aliases_vistos.insert(alias.to_owned()),
                "alias duplicado em trsul.pgp: «{}»",
                alias
            );
            pares.push((alias.to_owned(), cmd.to_owned()));
        }

        assert_eq!(pares.len(), 10, "trsul.pgp deve ter exatamente 10 aliases");
        let esperados = vec![
            ("CREATECORRIDOR".to_owned(), "TRS_CANALDESVIO".to_owned()),
            ("CREATEASSEMBLY".to_owned(), "TRS_SECAOTIPO".to_owned()),
            ("CREATESAMPLELINES".to_owned(), "TRS_SECOES".to_owned()),
            ("CREATESECTIONVIEWS".to_owned(), "TRS_SECOES".to_owned()),
            ("COMPUTEMATERIALS".to_owned(), "TRS_VOLUMES".to_owned()),
            ("LANDXMLIN".to_owned(), "TRS_IMPORTARLANDXML".to_owned()),
            ("LANDXMLOUT".to_owned(), "TRS_EXPORTARLANDXML".to_owned()),
            ("HID".to_owned(), "TRS_HIDRAULICA".to_owned()),
            ("CREATEVIEWFRAMES".to_owned(), "TRS_PRANCHAS".to_owned()),
            ("CREATESHEETS".to_owned(), "TRS_PRANCHAS".to_owned()),
        ];
        assert_eq!(pares, esperados);
    }
}

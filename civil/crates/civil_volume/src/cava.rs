//! Volume da cava por contorno entre o terreno natural, a rocha (opcional) e a superfície
//! de escavação gerada por [`civil_secao::calcular_cava`].

use std::fmt;

use civil_base::{ErroCivil, tol};
use civil_secao::{AvisoCava, CavaCalculada};
use civil_superficie::{Tin, VolumesEntreSuperficies, integrar};

/// Aviso do cálculo de volume da cava (não impede o resultado).
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum AvisoVolumeCava {
    /// Não foi informada superfície de rocha: todo o corte é solo.
    SemRocha,
    /// Parte da superfície de escavação fica fora do terreno (sem volume ali).
    EscavacaoForaDoTerreno {
        /// Área em planta fora do terreno, em m².
        area: f64,
    },
    /// Parte da escavação dentro do terreno não tem rocha embaixo (tudo solo ali).
    AreaSemRocha {
        /// Área em planta sem rocha, em m².
        area: f64,
    },
    /// Ao menos um patamar teve cota de fundo acima do terreno em parte do contorno.
    PatamarAcimaDoTerreno,
    /// A malha da cava possui junções em T não resolvidas.
    JuncoesRestantes {
        /// Quantidade de junções em T restantes.
        quantidade: usize,
    },
}

impl fmt::Display for AvisoVolumeCava {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SemRocha => write!(f, "sem superfície de rocha: todo o corte é solo"),
            Self::EscavacaoForaDoTerreno { area } => write!(
                f,
                "superfície de escavação fora do terreno em {area:.3} m² (sem volume ali)"
            ),
            Self::AreaSemRocha { area } => write!(
                f,
                "escavação sem rocha embaixo em {area:.3} m² (corte em solo ali)"
            ),
            Self::PatamarAcimaDoTerreno => {
                write!(f, "patamar acima do terreno em parte do contorno")
            }
            Self::JuncoesRestantes { quantidade } => write!(
                f,
                "{quantidade} junção(ões) em T restante(s) na malha da cava"
            ),
        }
    }
}

/// Relatório de volumes da cava por contorno.
#[derive(Debug, Clone)]
pub struct RelatorioCava {
    /// Volumes (corte total, rocha, solo, aterro) e áreas integradas entre as superfícies.
    pub volumes: VolumesEntreSuperficies,
    /// Avisos levantados durante a integração e inspeção da cava.
    pub avisos: Vec<AvisoVolumeCava>,
}

/// Calcula os volumes da `cava` contra o `terreno` e a `rocha` (opcional) via
/// [`civil_superficie::integrar`].
pub fn volume_da_cava(
    cava: &CavaCalculada,
    terreno: &Tin,
    rocha: Option<&Tin>,
) -> Result<RelatorioCava, ErroCivil> {
    let volumes = integrar(terreno, rocha, cava.escavacao())?;
    let mut avisos = Vec::new();
    if rocha.is_none() {
        avisos.push(AvisoVolumeCava::SemRocha);
    }
    if volumes.area_fora_do_terreno > tol::AREA {
        avisos.push(AvisoVolumeCava::EscavacaoForaDoTerreno {
            area: volumes.area_fora_do_terreno,
        });
    }
    if rocha.is_some() && volumes.area_sem_rocha > tol::AREA {
        avisos.push(AvisoVolumeCava::AreaSemRocha {
            area: volumes.area_sem_rocha,
        });
    }
    if cava
        .avisos()
        .iter()
        .any(|a| matches!(a, AvisoCava::PatamarAcimaDoTerreno { .. }))
    {
        avisos.push(AvisoVolumeCava::PatamarAcimaDoTerreno);
    }
    let rest = cava.avisos_envoltoria().juncoes_restantes;
    if rest > 0 {
        avisos.push(AvisoVolumeCava::JuncoesRestantes { quantidade: rest });
    }
    Ok(RelatorioCava { volumes, avisos })
}

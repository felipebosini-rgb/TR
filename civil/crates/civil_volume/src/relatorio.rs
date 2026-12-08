//! Relatório de volume: linhas por estaca, totais e avisos.

use std::fmt;

use civil_base::Estaca;
use civil_secao::AreasSecao;

/// Método que produziu o relatório. Os métodos nunca dão o mesmo número: o relatório diz
/// qual foi usado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum MetodoVolume {
    /// Média das áreas de seções vizinhas vezes a distância entre elas, no eixo.
    Semissoma,
    /// Integração da diferença entre superfícies (passo 3C2): ver
    /// [`crate::entre_superficies`], que dá um [`crate::RelatorioEntreSuperficies`] (não um
    /// [`RelatorioVolume`]: o método não implementa [`crate::MetodoDeVolume`]).
    EntreSuperficies,
}

impl fmt::Display for MetodoVolume {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Semissoma => write!(f, "semissoma por estaca"),
            Self::EntreSuperficies => write!(f, "entre superfícies"),
        }
    }
}

/// Os cinco volumes, em m³: corte total, corte em solo, corte em rocha, aterro e
/// revestimento.
///
/// Usado para o parcial de uma linha, o acumulado e os totais. O corte total é somado por
/// conta própria (soma compensada dos parciais de corte total), não recalculado por
/// diferença.
#[derive(Debug, Clone, Copy, Default)]
pub struct Volumes {
    /// Corte total, em m³.
    pub corte_total: f64,
    /// Corte em solo, em m³.
    pub corte_solo: f64,
    /// Corte em rocha, em m³.
    pub corte_rocha: f64,
    /// Aterro, em m³.
    pub aterro: f64,
    /// Revestimento, em m³.
    pub revestimento: f64,
}

impl Volumes {
    /// Os cinco valores, na ordem corte total, solo, rocha, aterro, revestimento.
    pub fn como_lista(&self) -> [f64; 5] {
        [
            self.corte_total,
            self.corte_solo,
            self.corte_rocha,
            self.aterro,
            self.revestimento,
        ]
    }

    pub(crate) fn de_lista(v: [f64; 5]) -> Volumes {
        let [corte_total, corte_solo, corte_rocha, aterro, revestimento] = v;
        Volumes {
            corte_total,
            corte_solo,
            corte_rocha,
            aterro,
            revestimento,
        }
    }
}

/// Uma linha do relatório: uma seção, com as áreas dela e os volumes.
#[derive(Debug, Clone)]
pub struct LinhaVolume {
    /// Estaca da seção.
    pub estaca: Estaca,
    /// Áreas da seção, em m².
    pub areas: AreasSecao,
    /// Volumes entre a estaca anterior e esta, em m³ (zero na primeira linha).
    pub parcial: Volumes,
    /// Volumes acumulados desde a primeira estaca até esta, em m³.
    pub acumulado: Volumes,
}

/// Aviso do cálculo de volume (não impede o resultado).
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub enum AvisoVolume {
    /// Só há uma seção: não há distância, e os volumes são zero.
    UmaEstacaSo,
    /// Todas as áreas de revestimento são nulas (sem revestimento, ou revestimento que não
    /// aparece nas seções).
    SemRevestimento,
    /// A distância desta seção até a anterior passa de [`crate::FATOR_DISTANCIA_GRANDE`]
    /// vezes a mediana das distâncias: pode faltar uma estaca no meio.
    DistanciaGrande {
        /// Estaca da seção que fecha o vão grande.
        estaca: Estaca,
    },
}

impl fmt::Display for AvisoVolume {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UmaEstacaSo => write!(
                f,
                "só há uma estaca: sem distância entre seções, volumes zero"
            ),
            Self::SemRevestimento => write!(f, "sem revestimento: área de revestimento nula"),
            Self::DistanciaGrande { estaca } => write!(
                f,
                "distância até a estaca {:.3} m muito maior que a mediana: pode faltar estaca",
                estaca.metros()
            ),
        }
    }
}

/// Relatório de volume: método, linhas por estaca, totais e avisos.
#[derive(Debug, Clone)]
pub struct RelatorioVolume {
    /// Método usado.
    pub metodo: MetodoVolume,
    /// Uma linha por seção, em ordem de estaca.
    pub linhas: Vec<LinhaVolume>,
    /// Totais, em m³ (iguais ao acumulado da última linha).
    pub totais: Volumes,
    /// Avisos.
    pub avisos: Vec<AvisoVolume>,
    /// Nome do material do revestimento, se a entrada informou.
    pub material_revestimento: Option<String>,
}

//! Volumes da extensão civil: semissoma por estaca e volume entre superfícies, por material.
//!
//! Depende de `civil_base`, `civil_secao` e `civil_superficie`.
//!
//! - [`EntradaVolume`]: seções em ordem de estaca com suas áreas, validadas.
//! - [`MetodoDeVolume`]: contrato de um método; [`SemissomaPorEstaca`] o implementa.
//! - [`RelatorioVolume`]: linhas por estaca (áreas, parciais e acumulados), totais, avisos.
//! - [`entre_superficies`]: volume entre o terreno (e a rocha) e a superfície de escavação do
//!   corredor, com o desconto da cunha, ao lado da semissoma ([`RelatorioEntreSuperficies`]).
//!   Não implementa [`MetodoDeVolume`]: a entrada são superfícies, não seções.
//!
//! As decisões estão em `docs/civil_volume.md`.
#![forbid(unsafe_code)]

mod barragem_aterro;
mod cava;
mod ensecadeira;
mod entrada;
mod entre_superficies;
mod relatorio;
mod semissoma;
mod soma;

pub use barragem_aterro::{
    AreasSecaoBarragemAterro, EntradaVolumeBarragemAterro, LinhaVolumeBarragemAterro,
    RelatorioVolumeBarragemAterro, VolumesBarragemAterro,
};
pub use cava::{AvisoVolumeCava, RelatorioCava, volume_da_cava};
pub use ensecadeira::{
    AreasSecaoEnsecadeira, EntradaVolumeEnsecadeira, LinhaVolumeEnsecadeira,
    RelatorioVolumeEnsecadeira, VolumesEnsecadeira,
};
pub use entrada::EntradaVolume;
pub use entre_superficies::{AvisoEntreSuperficies, RelatorioEntreSuperficies, entre_superficies};
pub use relatorio::{AvisoVolume, LinhaVolume, MetodoVolume, RelatorioVolume, Volumes};
pub use semissoma::{FATOR_DISTANCIA_GRANDE, MetodoDeVolume, SemissomaPorEstaca};

//! Volumes da extensão civil: semissoma por estaca, por material.
//!
//! Depende de `civil_base` e `civil_secao`. O volume entre superfícies (passo 3C2) ainda
//! não existe; [`MetodoVolume::EntreSuperficies`] só reserva o nome.
//!
//! - [`EntradaVolume`]: seções em ordem de estaca com suas áreas, validadas.
//! - [`MetodoDeVolume`]: contrato de um método; [`SemissomaPorEstaca`] o implementa.
//! - [`RelatorioVolume`]: linhas por estaca (áreas, parciais e acumulados), totais, avisos.
//!
//! As decisões estão em `docs/civil_volume.md`.
#![forbid(unsafe_code)]

mod entrada;
mod relatorio;
mod semissoma;
mod soma;

pub use entrada::EntradaVolume;
pub use relatorio::{AvisoVolume, LinhaVolume, MetodoVolume, RelatorioVolume, Volumes};
pub use semissoma::{FATOR_DISTANCIA_GRANDE, MetodoDeVolume, SemissomaPorEstaca};

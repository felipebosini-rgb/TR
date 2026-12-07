//! Base da extensão civil do TRSul CAD: tolerâncias, constantes, unidades, ponto, origem,
//! estaca, talude e erros. Depende apenas da biblioteca padrão.
#![forbid(unsafe_code)]

pub mod constantes;
pub mod erro;
pub mod estaca;
pub mod origem;
pub mod ponto;
pub mod talude;
pub mod tol;
pub mod unidades;

pub use erro::{Degeneracao, ErroCivil, ForaDoDominio, Grandeza, Invalida};
pub use estaca::{Estaca, INTERVALO_PADRAO};
pub use origem::Origem;
pub use ponto::{Ponto2, Ponto3, Retangulo, Vetor2, Vetor3};
pub use talude::{Material, Talude, TipoTalude};
pub use unidades::{M2, M3, M3s, Metros};

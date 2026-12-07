//! Base da extensão civil do TRSul CAD: tolerâncias, unidades, ponto, origem, estaca,
//! talude e erros. Depende apenas da biblioteca padrão.
#![forbid(unsafe_code)]

pub mod erro;
pub mod estaca;
pub mod origem;
pub mod ponto;
pub mod talude;
pub mod tol;
pub mod unidades;

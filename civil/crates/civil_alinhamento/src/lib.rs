//! Eixo em planta, perfil longitudinal e estacas de cálculo da extensão civil.
//!
//! Depende apenas de `std` e de `civil_base`. O eixo trabalha nas coordenadas que recebe
//! (o leitor de LandXML entrega coordenadas locais, numa origem comum); a estaca é a
//! distância em metros ao longo do eixo, contada a partir da estaca inicial dada na
//! construção.
//!
//! - [`EixoPlanta`] (trait [`Eixo`]): tangentes e curvas circulares.
//! - [`PerfilProjeto`] (trait [`Perfil`]): PIVs com parábolas simétricas opcionais.
//! - [`estacas_de_calculo`]: estacas onde seção e volume devem ser calculados.
#![forbid(unsafe_code)]

mod calculo;
mod eixo;
mod perfil;

pub use calculo::estacas_de_calculo;
pub use eixo::{AvisoEixo, Eixo, EixoPlanta, ElementoNoEixo, ElementoPlanta, PontoNoEixo};
pub use perfil::{CurvaVertical, Perfil, PerfilProjeto, Piv};

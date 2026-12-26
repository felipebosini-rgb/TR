//! Motor BIM paramétrico da extensão civil do TRSul CAD.
//!
//! Fornece:
//! - [`elementos`]: elementos estruturais e de infraestrutura paramétricos, validação estrita,
//!   quantitativos analíticos determinísticos e resumo por tipo e pavimento;
//! - [`armadura`]: acoplamento de barras de armadura aos elementos BIM, cálculo de taxa de aço
//!   (kg/m³) e resumo consolidado concreto + aço;
//! - [`geometria`]: geração de malha triangular 3D fechada e orientada (normal para fora) e
//!   cálculo de volume pelo teorema da divergência;
//! - [`livre`]: sólido livre de concreto (malha do CAD com polígonos não convexos): fechamento, volume,
//!   classes de face e área de fôrma;
//! - [`ifc`]: exportação em `std` puro para arquivos STEP Physical File (`IFC2X3` e `IFC4`)
//!   com estrutura espacial completa, geometria `IFCFACETEDBREP`, `IFCREINFORCINGBAR`,
//!   `Pset_TRSulQuantitativos` e `Pset_TRSulArmadura`. O escritor STEP ([`step`]) e os GUIDs
//!   ([`guid`]) são adaptados do ConstructCraft (GPL-3.0-or-later).
#![forbid(unsafe_code)]

use std::fmt;

pub mod armadura;
pub mod elementos;
pub mod geometria;
pub mod guid;
pub mod ifc;
pub mod livre;
pub mod step;
pub mod vinculo;

pub use armadura::{
    AcoTipoBim, BarraBim, ResumoArmaduraElemento, ResumoProjetoBimArmaduras,
    calcular_taxa_aco_kg_m3, resumir_projeto_com_armaduras,
};
pub use elementos::{
    ElementoBim, MaterialConcreto, QuantitativoElemento, ResumoProjetoBim, TipoElementoBim,
    TotaisGrupo, resumir_projeto,
};
pub use geometria::{MalhaBim, gerar_malha, volume_malha_fechada};
pub use ifc::{
    ConjuntoIfc, OpcoesIfc, ProjetoBim, ResumoVinculo, VersaoIfc, exportar_ifc,
    exportar_ifc_com_armaduras, exportar_ifc_com_opcoes, exportar_ifc_de_conjuntos,
    normalizar_epsg,
};
pub use livre::{AreasForma, MAX_TRIANGULOS_SOLIDO, PlanoFace, SolidoPreparado, preparar_solido};

/// Erro retornado pelas operações do motor BIM.
#[derive(Debug, Clone, PartialEq)]
pub enum ErroBim {
    /// Dimensão numérica inválida (não finita ou menor/igual a zero quando positivo exigido).
    DimensaoInvalida {
        /// Nome do campo inválido.
        campo: String,
        /// Valor recebido.
        valor: f64,
    },
    /// Parâmetro textual ou estrutural inválido.
    ParametroInvalido {
        /// Descrição do problema.
        mensagem: String,
    },
    /// Geometria degenerada (comprimento nulo, polígono sem área ou malha aberta/inválida).
    GeometriaDegenerada {
        /// Descrição da degeneração.
        mensagem: String,
    },
    /// Projeto sem elementos para processar.
    ProjetoVazio,
    /// Identificador repetido entre elementos do mesmo projeto.
    IdDuplicado {
        /// Identificador duplicado.
        id: String,
    },
}

impl fmt::Display for ErroBim {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ErroBim::DimensaoInvalida { campo, valor } => {
                write!(f, "dimensão inválida em `{campo}`: {valor}")
            }
            ErroBim::ParametroInvalido { mensagem } => write!(f, "parâmetro inválido: {mensagem}"),
            ErroBim::GeometriaDegenerada { mensagem } => {
                write!(f, "geometria degenerada: {mensagem}")
            }
            ErroBim::ProjetoVazio => write!(f, "projeto BIM sem elementos"),
            ErroBim::IdDuplicado { id } => write!(f, "identificador de elemento duplicado: `{id}`"),
        }
    }
}

impl std::error::Error for ErroBim {}

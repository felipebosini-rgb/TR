//! Corredor calculado a partir de um `Projeto` já lido, para quem desenha (o plugin do CAD).
//! Não há CSV aqui: entrega o corredor com a origem, o eixo, o perfil e os avisos, na mesma
//! ordem que `volumes_do_projeto` os mostra.

use civil_alinhamento::{EixoPlanta, PerfilProjeto};
use civil_base::Origem;
use civil_secao::Corredor;

use crate::comum::{Entrada, ErroCli, calcular_com, entrada_do_landxml};
use crate::projeto::Projeto;

/// Corredor calculado a partir de um Projeto, para quem desenha (plugin).
#[derive(Debug, Clone)]
pub struct CorredorDoProjeto {
    /// Seções nas estacas e superfície de escavação.
    pub corredor: Corredor,
    /// Origem de trabalho do terreno (coordenadas locais do corredor).
    pub origem: Origem,
    /// Eixo em planta usado no cálculo.
    pub eixo: EixoPlanta,
    /// Perfil de projeto usado no cálculo.
    pub perfil: PerfilProjeto,
    /// Avisos do projeto (`Projeto::avisos`) e depois os do cálculo, nessa ordem.
    pub avisos: Vec<String>,
}

/// Calcula o corredor de um [`Projeto`] já lido, sem CSV.
///
/// # Erros
/// Erro do LandXML, do eixo e do perfil, ou do corredor (código 1). Os avisos da leitura do
/// projeto saem junto com o erro, antes dele.
pub fn corredor_do_projeto(projeto: &Projeto) -> Result<CorredorDoProjeto, ErroCli> {
    let entrada = entrada_do_landxml(projeto).map_err(|e| e.com_avisos_antes(&projeto.avisos))?;
    corredor_do_projeto_com(projeto, &entrada)
}

/// Calcula o corredor de um [`Projeto`] com uma [`Entrada`] já carregada, sem CSV.
///
/// # Erros
/// Erro do corredor (código 1). Os avisos da leitura do projeto saem antes do erro.
pub fn corredor_do_projeto_com(
    projeto: &Projeto,
    entrada: &Entrada,
) -> Result<CorredorDoProjeto, ErroCli> {
    let calculo =
        calcular_com(projeto, entrada).map_err(|e| e.com_avisos_antes(&projeto.avisos))?;
    let mut avisos = projeto.avisos.clone();
    avisos.extend(calculo.avisos);
    Ok(CorredorDoProjeto {
        origem: calculo.terreno.origem(),
        corredor: calculo.corredor,
        eixo: calculo.eixo,
        perfil: calculo.perfil,
        avisos,
    })
}

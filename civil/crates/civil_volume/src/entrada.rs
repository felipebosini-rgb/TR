//! Entrada do cálculo de volume: seções com suas estacas e áreas.

use civil_base::{ErroCivil, Estaca, Grandeza, Invalida, tol};
use civil_secao::{AreasSecao, Corredor};

/// Seções em ordem de estaca, cada uma com suas áreas (`civil_secao::AreasSecao`).
///
/// Só se constrói validada ([`EntradaVolume::nova`], [`EntradaVolume::do_corredor`]): a
/// lista não é vazia, as estacas são finitas e crescem por mais que [`tol::COMPRIMENTO`],
/// as áreas são finitas e não negativas e o corte total fecha com solo mais rocha.
///
/// Guarda também o nome do material do revestimento, só para o relatório.
#[derive(Debug, Clone)]
pub struct EntradaVolume {
    secoes: Vec<(Estaca, AreasSecao)>,
    material_revestimento: Option<String>,
}

impl EntradaVolume {
    /// Valida e guarda a lista de seções.
    ///
    /// Área negativa dentro de [`tol::AREA`] vira 0 (ruído de arredondamento).
    ///
    /// # Erros
    /// - `EntradaInvalida(ElementosInsuficientes)`: lista vazia;
    /// - `EntradaInvalida(EstacasNaoCrescentes)`: estaca NaN ou infinita, ou que não cresce
    ///   por mais que [`tol::COMPRIMENTO`] em relação à anterior (repetida ou decrescente);
    /// - `EntradaInvalida(NaoFinito(Area))`: alguma das cinco áreas NaN ou infinita;
    /// - `EntradaInvalida(ForaDaFaixa(Area))`: área menor que `-tol::AREA`;
    /// - `AreaInconsistente`: corte total que não bate com corte em solo mais corte em rocha
    ///   (diferença acima de [`tol::AREA`]).
    pub fn nova(secoes: Vec<(Estaca, AreasSecao)>) -> Result<EntradaVolume, ErroCivil> {
        if secoes.is_empty() {
            return Err(ErroCivil::EntradaInvalida(Invalida::ElementosInsuficientes));
        }
        let mut limpas: Vec<(Estaca, AreasSecao)> = Vec::with_capacity(secoes.len());
        for (estaca, areas) in secoes {
            let e = estaca.metros();
            let anterior = limpas.last().map(|(a, _)| a.metros());
            if !(e.is_finite() && anterior.is_none_or(|a| e - a > tol::COMPRIMENTO)) {
                return Err(ErroCivil::EntradaInvalida(Invalida::EstacasNaoCrescentes));
            }
            limpas.push((estaca, limpar(areas)?));
        }
        Ok(EntradaVolume {
            secoes: limpas,
            material_revestimento: None,
        })
    }

    /// Entrada com as áreas das seções de um corredor calculado (as áreas oficiais da seção,
    /// sem descontar a cunha da TIN: isso é do volume entre superfícies).
    ///
    /// # Erros
    /// Os de [`EntradaVolume::nova`].
    pub fn do_corredor(corredor: &Corredor) -> Result<EntradaVolume, ErroCivil> {
        EntradaVolume::nova(
            corredor
                .secoes()
                .iter()
                .map(|s| (s.estaca, s.secao.areas()))
                .collect(),
        )
    }

    /// Define o nome do material do revestimento (texto livre, só para o relatório).
    #[must_use]
    pub fn com_material_revestimento(mut self, material: Option<String>) -> EntradaVolume {
        self.material_revestimento = material;
        self
    }

    /// Seções (estaca e áreas já limpas), em ordem de estaca.
    pub fn secoes(&self) -> &[(Estaca, AreasSecao)] {
        &self.secoes
    }

    /// Nome do material do revestimento, se informado.
    pub fn material_revestimento(&self) -> Option<&str> {
        self.material_revestimento.as_deref()
    }
}

/// Confere as cinco áreas de uma seção e zera o ruído negativo.
fn limpar(a: AreasSecao) -> Result<AreasSecao, ErroCivil> {
    let limpa = AreasSecao {
        corte_total: area_valida(a.corte_total)?,
        corte_rocha: area_valida(a.corte_rocha)?,
        corte_solo: area_valida(a.corte_solo)?,
        aterro: area_valida(a.aterro)?,
        revestimento: area_valida(a.revestimento)?,
    };
    let soma = limpa.corte_solo + limpa.corte_rocha;
    // Folga absoluta: o erro de arredondamento de `total - rocha` é da ordem de 1e-16 vezes a
    // área, muito abaixo de `tol::AREA` para qualquer seção real (até ~1e9 m²).
    if tol::igual_area(limpa.corte_total, soma) {
        Ok(limpa)
    } else {
        Err(ErroCivil::AreaInconsistente)
    }
}

fn area_valida(a: f64) -> Result<f64, ErroCivil> {
    if !a.is_finite() {
        return Err(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
            Grandeza::Area,
        )));
    }
    if a < -tol::AREA {
        return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
            Grandeza::Area,
        )));
    }
    Ok(a.max(0.0))
}

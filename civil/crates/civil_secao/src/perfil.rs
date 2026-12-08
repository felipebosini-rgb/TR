//! Perfil transversal: terreno e topo de rocha numa linha normal ao eixo.

use civil_base::{ErroCivil, Grandeza, Invalida, Ponto2, tol};

use crate::geometria::Curva;

/// Terreno e topo de rocha cortados por uma linha normal ao eixo, em (afastamento, cota).
///
/// O afastamento é positivo à direita de quem anda no sentido crescente das estacas. O
/// terreno é um trecho contínuo; a rocha pode ter vários trechos (buracos ou fim da
/// cobertura) ou nenhum (sem superfície Rocha na seção).
#[derive(Debug, Clone)]
pub struct PerfilTransversal {
    terreno: Curva,
    rocha: Vec<Curva>,
}

impl PerfilTransversal {
    /// Cria o perfil.
    ///
    /// # Erros
    /// - `EntradaInvalida(NaoFinito(Comprimento))`: ponto NaN ou infinito;
    /// - `EntradaInvalida(ElementosInsuficientes)`: terreno ou trecho de rocha com menos de
    ///   dois pontos;
    /// - `EntradaInvalida(ForaDaFaixa(Comprimento))`: afastamento que não cresce
    ///   estritamente dentro de um trecho;
    /// - `EntradaInvalida(TrechosSobrepostos)`: trechos de rocha que se sobrepõem em x além
    ///   de [`tol::COMPRIMENTO`] (a rocha seria contada duas vezes). Trechos encostados ou
    ///   fora de ordem são aceitos; ficam guardados em ordem de x.
    pub fn novo(
        terreno: Vec<Ponto2>,
        rocha: Vec<Vec<Ponto2>>,
    ) -> Result<PerfilTransversal, ErroCivil> {
        let terreno = curva(terreno)?;
        let mut rocha = rocha
            .into_iter()
            .map(curva)
            .collect::<Result<Vec<Curva>, ErroCivil>>()?;
        rocha.sort_by(|a, b| a.inicio().total_cmp(&b.inicio()));
        if rocha
            .windows(2)
            .any(|w| matches!(w, [a, b] if b.inicio() < a.fim() - tol::COMPRIMENTO))
        {
            return Err(ErroCivil::EntradaInvalida(Invalida::TrechosSobrepostos));
        }
        Ok(PerfilTransversal { terreno, rocha })
    }

    /// Pontos do terreno.
    pub fn terreno(&self) -> &[Ponto2] {
        self.terreno.pontos()
    }

    /// Trechos do topo de rocha.
    pub fn rocha(&self) -> impl Iterator<Item = &[Ponto2]> {
        self.rocha.iter().map(Curva::pontos)
    }

    pub(crate) fn curva_terreno(&self) -> &Curva {
        &self.terreno
    }

    pub(crate) fn curvas_rocha(&self) -> &[Curva] {
        &self.rocha
    }
}

fn curva(pts: Vec<Ponto2>) -> Result<Curva, ErroCivil> {
    if !pts.iter().all(|p| p.e_finito()) {
        return Err(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
            Grandeza::Comprimento,
        )));
    }
    if pts.len() < 2 {
        return Err(ErroCivil::EntradaInvalida(Invalida::ElementosInsuficientes));
    }
    Curva::nova(pts).ok_or(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
        Grandeza::Comprimento,
    )))
}

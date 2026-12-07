//! Validação de entradas, compartilhada pelos módulos da crate (uso interno).

use civil_base::{ErroCivil, Grandeza, Invalida, tol};

/// Exige valor finito.
pub(crate) fn exigir_finito(v: f64, g: Grandeza) -> Result<(), ErroCivil> {
    if v.is_finite() {
        Ok(())
    } else {
        Err(ErroCivil::EntradaInvalida(Invalida::NaoFinito(g)))
    }
}

/// Exige valor finito e estritamente positivo (`NaoFinito` ou `NaoPositivo`).
pub(crate) fn exigir_positivo(v: f64, g: Grandeza) -> Result<(), ErroCivil> {
    exigir_finito(v, g)?;
    if v > 0.0 {
        Ok(())
    } else {
        Err(ErroCivil::EntradaInvalida(Invalida::NaoPositivo(g)))
    }
}

/// Exige valor finito e não negativo (`NaoFinito` ou `ForaDaFaixa`); o zero é aceito.
pub(crate) fn exigir_nao_negativo(v: f64, g: Grandeza) -> Result<(), ErroCivil> {
    exigir_finito(v, g)?;
    if v >= 0.0 {
        Ok(())
    } else {
        Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(g)))
    }
}

/// Exige vazão finita e positiva além da tolerância de zero (`tol::nulo_vazao`): vazão positiva
/// mas dentro de `tol::VAZAO` de zero é tratada como nula (`NaoPositivo(Vazao)`).
pub(crate) fn exigir_vazao(q: f64) -> Result<(), ErroCivil> {
    exigir_positivo(q, Grandeza::Vazao)?;
    if tol::nulo_vazao(q) {
        Err(ErroCivil::EntradaInvalida(Invalida::NaoPositivo(
            Grandeza::Vazao,
        )))
    } else {
        Ok(())
    }
}

/// Exige que a altura máxima de uma seção seja finita e positiva (`NaoFinito` ou `NaoPositivo`
/// da grandeza `Comprimento`): uma seção própria de outro crate pode devolver qualquer valor.
pub(crate) fn exigir_altura_maxima(ymax: f64) -> Result<(), ErroCivil> {
    exigir_positivo(ymax, Grandeza::Comprimento)
}

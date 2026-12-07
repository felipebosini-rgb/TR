//! Constantes físicas padrão da extensão civil.
//!
//! São valores padrão, adotados quando o usuário não informa outro. Este arquivo é o único,
//! além de [`crate::tol`], isento da regra de literais de `scripts/regras.py`.

/// Aceleração da gravidade padrão, em m/s² (valor convencional de 9,80665).
pub const GRAVIDADE: f64 = 9.80665;

/// Viscosidade cinemática padrão da água, em m²/s (cerca de 1e-6, água a 20 °C).
///
/// É um padrão, não uma lei: a viscosidade muda com a temperatura. Onde ela é usada
/// (por exemplo, no número de Reynolds do conduto), é entrada opcional e este valor só
/// entra se o usuário não informar outro.
pub const VISCOSIDADE_CINEMATICA_AGUA: f64 = 1.0e-6;

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn valores_padrao() {
        assert_eq!(GRAVIDADE.to_bits(), 9.80665_f64.to_bits());
        assert_eq!(VISCOSIDADE_CINEMATICA_AGUA.to_bits(), 1.0e-6_f64.to_bits());
    }
}

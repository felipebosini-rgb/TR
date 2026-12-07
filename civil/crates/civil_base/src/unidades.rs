//! Tipos de unidade (metros, metros quadrados, metros cúbicos, vazão).
//!
//! Tipos finos sobre `f64`, usados só onde a troca de grandeza é um risco real. Não
//! derivam `PartialEq` nem `PartialOrd` (evita `==` escondido entre `f64`): compare
//! com as funções de [`crate::tol`]. Só há soma e subtração entre a mesma unidade;
//! multiplicação e divisão entre unidades ficam fora desta etapa.

use std::ops::{Add, Sub};

macro_rules! unidade {
    ($(#[$meta:meta])* $nome:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy)]
        pub struct $nome(pub f64);

        impl $nome {
            /// Devolve o valor numérico, na unidade do tipo.
            #[must_use]
            pub fn valor(self) -> f64 {
                self.0
            }
        }

        impl Add for $nome {
            type Output = $nome;

            /// Soma de duas grandezas da mesma unidade.
            fn add(self, outro: $nome) -> $nome {
                $nome(self.0 + outro.0)
            }
        }

        impl Sub for $nome {
            type Output = $nome;

            /// Diferença entre duas grandezas da mesma unidade.
            fn sub(self, outro: $nome) -> $nome {
                $nome(self.0 - outro.0)
            }
        }
    };
}

unidade! {
    /// Comprimento, em metros (m).
    Metros
}

unidade! {
    /// Área, em metros quadrados (m²).
    M2
}

unidade! {
    /// Volume, em metros cúbicos (m³).
    M3
}

unidade! {
    /// Vazão, em metros cúbicos por segundo (m³/s).
    M3s
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::tol;

    #[test]
    fn metros_soma_subtracao_e_valor() {
        assert!(tol::igual_comprimento(
            (Metros(1.5) + Metros(2.25)).valor(),
            3.75
        ));
        assert!(tol::igual_comprimento(
            (Metros(1.5) - Metros(2.25)).valor(),
            -0.75
        ));
        assert!(tol::igual_comprimento(Metros(7.0).valor(), 7.0));
    }

    #[test]
    fn m2_soma_subtracao_e_valor() {
        assert!(tol::igual_area((M2(10.0) + M2(0.5)).valor(), 10.5));
        assert!(tol::igual_area((M2(10.0) - M2(0.5)).valor(), 9.5));
        assert!(tol::igual_area(M2(3.0).valor(), 3.0));
    }

    #[test]
    fn m3_soma_subtracao_e_valor() {
        assert!(tol::igual_volume((M3(100.0) + M3(25.0)).valor(), 125.0));
        assert!(tol::igual_volume((M3(100.0) - M3(125.0)).valor(), -25.0));
        assert!(tol::igual_volume(M3(4.0).valor(), 4.0));
    }

    #[test]
    fn m3s_soma_subtracao_e_valor() {
        assert!(tol::igual_vazao((M3s(0.25) + M3s(0.5)).valor(), 0.75));
        assert!(tol::igual_vazao((M3s(0.25) - M3s(0.5)).valor(), -0.25));
        assert!(tol::igual_vazao(M3s(2.0).valor(), 2.0));
    }

    #[test]
    fn nan_propaga_sem_panico() {
        assert!((Metros(f64::NAN) + Metros(1.0)).valor().is_nan());
        assert!((M2(1.0) - M2(f64::NAN)).valor().is_nan());
        assert!((M3(f64::NAN) + M3(f64::NAN)).valor().is_nan());
        assert!((M3s(f64::INFINITY) - M3s(f64::INFINITY)).valor().is_nan());
    }

    #[test]
    fn infinito_e_preservado() {
        assert!((Metros(f64::INFINITY) + Metros(1.0)).valor().is_infinite());
    }

    #[test]
    fn tipos_sao_copy() {
        let a = Metros(1.0);
        let b = a;
        // `a` continua utilizável depois da cópia.
        assert!(tol::igual_comprimento(a.valor() + b.valor(), 2.0));
        let c = M3(5.0);
        let d = c;
        assert!(tol::igual_volume(c.valor(), d.valor()));
    }
}

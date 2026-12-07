//! Talude: razão horizontal por vertical, tipo e material.
//!
//! O talude guarda `h_por_v`: metros horizontais para cada 1 m vertical. `h_por_v = 0`
//! é talude vertical e é aceito (decisão do Felipe em 07/12/2026).

use crate::erro::{ErroCivil, Grandeza, Invalida};

/// Tipo de talude.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoTalude {
    /// Talude de corte (escavação).
    Corte,
    /// Talude de aterro.
    Aterro,
}

/// Material em que o talude é executado.
///
/// Provisório: `Solo` e `Rocha` são as duas superfícies do gabarito. As classes reais
/// dependem da pendência Q6; o enum é `non_exhaustive` para crescer sem quebrar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Material {
    /// Solo.
    Solo,
    /// Rocha.
    Rocha,
}

/// Talude de projeto: razão `h_por_v`, tipo e material.
///
/// Sem `PartialEq`: contém `f64`.
#[derive(Debug, Clone, Copy)]
pub struct Talude {
    h_por_v: f64,
    tipo: TipoTalude,
    material: Material,
}

impl Talude {
    /// Cria um talude.
    ///
    /// `h_por_v` é a razão horizontal por vertical (1,5 significa 1V:1,5H). Zero é
    /// aceito (talude vertical) e `-0.0` é normalizado para `0.0`.
    ///
    /// # Erros
    ///
    /// - `EntradaInvalida(NaoFinito(Talude))` se `h_por_v` for NaN ou infinito;
    /// - `EntradaInvalida(ForaDaFaixa(Talude))` se `h_por_v` for negativo.
    pub fn novo(h_por_v: f64, tipo: TipoTalude, material: Material) -> Result<Self, ErroCivil> {
        if !h_por_v.is_finite() {
            return Err(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
                Grandeza::Talude,
            )));
        }
        if h_por_v < 0.0 {
            return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
                Grandeza::Talude,
            )));
        }
        Ok(Self {
            // Aqui `h_por_v >= 0` ou `-0.0`; `abs` normaliza o zero negativo.
            h_por_v: h_por_v.abs(),
            tipo,
            material,
        })
    }

    /// Razão horizontal por vertical (m de H para 1 m de V).
    #[must_use]
    pub fn h_por_v(&self) -> f64 {
        self.h_por_v
    }

    /// Tipo do talude.
    #[must_use]
    pub fn tipo(&self) -> TipoTalude {
        self.tipo
    }

    /// Material do talude.
    #[must_use]
    pub fn material(&self) -> Material {
        self.material
    }

    /// Texto do talude no formato `1V:1,5H`.
    ///
    /// Vírgula decimal. A razão é arredondada a 3 casas decimais e os zeros finais são
    /// cortados: 1,5 vira `1V:1,5H`, 2 vira `1V:2H`, 0 vira `1V:0H`, 0,3333333 vira
    /// `1V:0,333H` e valores abaixo de 0,0005 viram `1V:0H`. Nunca usa notação científica.
    ///
    /// O arredondamento a 3 casas é o do `format!` de `f64`: empate exato vai para o par
    /// (0,0625 vira `1V:0,062H`). O texto serve só para tela e prancha, nunca para voltar
    /// à conta.
    #[must_use]
    pub fn formatar(&self) -> String {
        let fixo = format!("{:.3}", self.h_por_v);
        let limpo = if fixo.contains('.') {
            fixo.trim_end_matches('0').trim_end_matches('.')
        } else {
            fixo.as_str()
        };
        format!("1V:{}H", limpo.replace('.', ","))
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn t(v: f64) -> Talude {
        Talude::novo(v, TipoTalude::Corte, Material::Solo).expect("talude válido")
    }

    fn erro(v: f64) -> ErroCivil {
        Talude::novo(v, TipoTalude::Corte, Material::Solo).expect_err("deveria falhar")
    }

    #[test]
    fn formata_empate_exato_vai_para_o_par() {
        assert_eq!(t(0.0625).formatar(), "1V:0,062H");
    }

    #[test]
    fn formata_exemplos() {
        assert_eq!(t(1.5).formatar(), "1V:1,5H");
        assert_eq!(t(2.0).formatar(), "1V:2H");
        assert_eq!(t(0.25).formatar(), "1V:0,25H");
        assert_eq!(t(10.0).formatar(), "1V:10H");
    }

    #[test]
    fn zero_e_aceito_e_formata() {
        assert_eq!(t(0.0).formatar(), "1V:0H");
        assert!(t(0.0).h_por_v().to_bits() == 0.0_f64.to_bits());
    }

    #[test]
    fn zero_negativo_e_normalizado() {
        let x = t(-0.0);
        assert_eq!(x.h_por_v().to_bits(), 0.0_f64.to_bits());
        assert_eq!(x.formatar(), "1V:0H");
    }

    #[test]
    fn rejeita_negativo() {
        let esperado = ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(Grandeza::Talude));
        assert_eq!(erro(-1.0), esperado);
        assert_eq!(erro(f64::MIN), esperado);
    }

    #[test]
    fn rejeita_nao_finito() {
        let esperado = ErroCivil::EntradaInvalida(Invalida::NaoFinito(Grandeza::Talude));
        assert_eq!(erro(f64::NAN), esperado);
        assert_eq!(erro(f64::INFINITY), esperado);
        assert_eq!(erro(f64::NEG_INFINITY), esperado);
    }

    #[test]
    fn valor_grande_sem_notacao_cientifica() {
        let s = t(1000.0).formatar();
        assert_eq!(s, "1V:1000H");
        let s = t(1e20).formatar();
        assert!(!s.contains('e') && !s.contains('E'));
        assert!(s.starts_with("1V:1") && s.ends_with('H'));
    }

    #[test]
    fn arredonda_a_tres_casas() {
        assert_eq!(t(1.0 / 3.0).formatar(), "1V:0,333H");
        assert_eq!(t(2.0 / 3.0).formatar(), "1V:0,667H");
        assert_eq!(t(1.2344).formatar(), "1V:1,234H");
        assert_eq!(t(1.9999).formatar(), "1V:2H");
        assert_eq!(t(1e-9).formatar(), "1V:0H");
    }

    #[test]
    fn getters() {
        let x = Talude::novo(1.5, TipoTalude::Aterro, Material::Rocha).expect("válido");
        assert_eq!(x.h_por_v().to_bits(), 1.5_f64.to_bits());
        assert_eq!(x.tipo(), TipoTalude::Aterro);
        assert_eq!(x.material(), Material::Rocha);
    }

    #[test]
    fn enums_comparaveis_e_copy() {
        assert_eq!(TipoTalude::Corte, TipoTalude::Corte);
        assert_ne!(TipoTalude::Corte, TipoTalude::Aterro);
        assert_eq!(Material::Solo, Material::Solo);
        assert_ne!(Material::Solo, Material::Rocha);
        let a = t(2.0);
        let b = a;
        assert_eq!(a.formatar(), b.formatar());
    }
}

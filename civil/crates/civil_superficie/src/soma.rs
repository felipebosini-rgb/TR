//! Soma compensada (Neumaier) para os volumes e áreas entre superfícies.
//!
//! Cópia de `civil_volume/src/soma.rs` (mesmo código, mesmos testes): o grafo de crates não
//! deixa `civil_superficie` depender de `civil_volume`, e a função é pequena demais para ir
//! para `civil_base` só por isso. Mudou uma, mude a outra.

/// Acumulador de soma compensada de Neumaier.
///
/// Guarda a soma e o erro de arredondamento acumulado separadamente; o valor final é a
/// soma mais a compensação. Ao contrário da soma de Kahan, também acerta quando a parcela
/// somada é maior que o acumulado. Com somando não finito o resultado é não finito (quem
/// chama confere).
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SomaCompensada {
    soma: f64,
    compensacao: f64,
}

impl SomaCompensada {
    /// Acrescenta uma parcela.
    pub(crate) fn somar(&mut self, parcela: f64) {
        let t = self.soma + parcela;
        if self.soma.abs() >= parcela.abs() {
            self.compensacao += (self.soma - t) + parcela;
        } else {
            self.compensacao += (parcela - t) + self.soma;
        }
        self.soma = t;
    }

    /// Valor da soma (com a compensação).
    pub(crate) fn valor(&self) -> f64 {
        self.soma + self.compensacao
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn parcela_grande_depois_das_pequenas() {
        // Neumaier (e não só Kahan): 1 + 1e100 + 1 - 1e100 = 2.
        let mut c = SomaCompensada::default();
        for p in [1.0, 1.0e100, 1.0, -1.0e100] {
            c.somar(p);
        }
        assert_eq!(c.valor().to_bits(), 2.0_f64.to_bits());
    }

    #[test]
    fn pequenas_depois_de_uma_grande() {
        // 1e16 + 1000 · 1 = 10 000 000 000 001 000 (exato); a soma ingênua devolve 1e16.
        let mut c = SomaCompensada::default();
        c.somar(1.0e16);
        for _ in 0..1000 {
            c.somar(1.0);
        }
        let esperado: f64 = 1.0e16 + 1000.0;
        assert_eq!(c.valor().to_bits(), esperado.to_bits());
    }
}

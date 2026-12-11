//! Soma compensada (Neumaier) para acumulação de áreas na seção.

/// Acumulador de soma compensada de Neumaier.
///
/// Guarda a soma e o erro de arredondamento acumulado separadamente; o valor final é a
/// soma mais a compensação. Ao contrário da soma de Kahan, também acerta quando a parcela
/// somada é maior que o acumulado.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SomaCompensada {
    soma: f64,
    compensacao: f64,
}

impl SomaCompensada {
    /// Soma zero.
    pub(crate) fn nova() -> Self {
        Self::default()
    }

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

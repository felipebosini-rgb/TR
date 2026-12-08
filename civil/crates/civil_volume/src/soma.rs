//! Soma compensada (Neumaier) para os acumulados de volume.

/// Acumulador de soma compensada de Neumaier.
///
/// Guarda a soma e o erro de arredondamento acumulado separadamente; o valor final é a
/// soma mais a compensação. Ao contrário da soma de Kahan, também acerta quando a parcela
/// somada é maior que o acumulado (por exemplo, uma parcela grande depois de muitas
/// pequenas). Todos os somandos devem ser finitos; com somando não finito o resultado é
/// não finito (quem chama confere).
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

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn um_milhao_de_parcelas_pequenas_depois_de_uma_grande() {
        // Conta à mão: 1e16 + 1e6 · 1 = 10 000 000 001 000 000, exatamente representável
        // (par e abaixo de 2^54). A soma ingênua perde cada parcela 1 (o espaçamento de f64
        // em 1e16 é 2, e 1e16 + 1 arredonda para o par 1e16) e devolve 1e16.
        let grande = 1.0e16;
        let mut c = SomaCompensada::nova();
        let mut ingenua = grande;
        c.somar(grande);
        for _ in 0..1_000_000 {
            c.somar(1.0);
            ingenua += 1.0;
        }
        assert_eq!(ingenua.to_bits(), grande.to_bits());
        let esperado: f64 = 1.0e16 + 1.0e6;
        assert_eq!(c.valor().to_bits(), esperado.to_bits());
    }

    #[test]
    fn parcela_grande_depois_das_pequenas() {
        // Neumaier (e não só Kahan): 1 + 1e100 + 1 - 1e100 = 2.
        let mut c = SomaCompensada::nova();
        for p in [1.0, 1.0e100, 1.0, -1.0e100] {
            c.somar(p);
        }
        assert_eq!(c.valor().to_bits(), 2.0_f64.to_bits());
    }

    #[test]
    fn soma_vazia_e_um_termo() {
        assert_eq!(SomaCompensada::nova().valor().to_bits(), 0.0_f64.to_bits());
        let mut c = SomaCompensada::nova();
        c.somar(-3.5);
        assert_eq!(c.valor().to_bits(), (-3.5_f64).to_bits());
    }
}

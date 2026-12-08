//! Formato de números e de células do CSV: vírgula decimal, casas fixas, sem NaN.

/// Casas decimais de cota, comprimento, área e volume.
pub const CASAS_METRICAS: usize = 3;
/// Casas decimais de velocidade e número de Froude.
pub const CASAS_VELOCIDADE: usize = 4;
/// Casas decimais da declividade (m/m).
pub const CASAS_DECLIVIDADE: usize = 6;
/// Casas decimais de uma grandeza pequena em mensagem (cunha da superfície em m², altura
/// quase nula em m): uma a mais que o CSV, para não sair `0,000`.
pub const CASAS_FINAS: usize = 4;
/// Casas decimais de um ângulo em mensagem (graus).
pub const CASAS_ANGULO: usize = 3;
/// Casas decimais do `n` de Manning.
pub const CASAS_RUGOSIDADE: usize = 4;

/// Escreve o número com `casas` decimais fixas, vírgula decimal e sem separador de milhar.
///
/// Valor não finito vira célula vazia (nunca se escreve `NaN` nem `inf`), e o zero negativo
/// (`-0,000`) vira `0,000`.
pub fn fixo(valor: f64, casas: usize) -> String {
    if !valor.is_finite() {
        return String::new();
    }
    let texto = format!("{valor:.casas$}");
    let sem_sinal = texto.strip_prefix('-').unwrap_or(&texto);
    let e_zero = sem_sinal.chars().all(|c| c == '0' || c == '.');
    let texto = if e_zero { sem_sinal } else { &texto };
    texto.replace('.', ",")
}

/// Como [`fixo`], mas célula vazia se não houver valor.
pub fn fixo_opcional(valor: Option<f64>, casas: usize) -> String {
    valor.map_or_else(String::new, |v| fixo(v, casas))
}

/// Lê um número com vírgula ou ponto decimal (`1,5` ou `1.5`).
///
/// Recusa texto vazio, NaN, infinito, e texto com vírgula e ponto juntos (`1.000,5` é
/// ambíguo). Aceita sinal e expoente (`1e3`).
pub fn ler_numero(texto: &str) -> Option<f64> {
    let t = texto.trim();
    if t.is_empty() || (t.contains(',') && t.contains('.')) {
        return None;
    }
    let valor: f64 = t.replace(',', ".").parse().ok()?;
    valor.is_finite().then_some(valor)
}

/// Limpa um texto para uma célula do CSV: sem `;` e sem quebra de linha.
pub fn celula(texto: &str) -> String {
    texto
        .chars()
        .map(|c| match c {
            ';' => ',',
            '\n' | '\r' => ' ',
            outro => outro,
        })
        .collect()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn fixo_usa_virgula_e_casas_fixas() {
        assert_eq!(fixo(1.5, 3), "1,500");
        assert_eq!(fixo(1234567.891_2, 3), "1234567,891");
        assert_eq!(fixo(-2.0, 3), "-2,000");
        assert_eq!(fixo(0.0123456789, 6), "0,012346");
        assert_eq!(fixo(3.0, 0), "3");
    }

    #[test]
    fn fixo_nunca_escreve_nan_nem_zero_negativo() {
        assert_eq!(fixo(f64::NAN, 3), "");
        assert_eq!(fixo(f64::INFINITY, 3), "");
        assert_eq!(fixo(f64::NEG_INFINITY, 3), "");
        assert_eq!(fixo(-0.0, 3), "0,000");
        assert_eq!(fixo(-0.0004, 3), "0,000");
        assert_eq!(fixo(-0.0006, 3), "-0,001");
        assert_eq!(fixo_opcional(None, 3), "");
        assert_eq!(fixo_opcional(Some(2.25), 1), "2,2");
    }

    #[test]
    fn ler_numero_aceita_virgula_e_ponto() {
        assert_eq!(ler_numero("1,5"), Some(1.5));
        assert_eq!(ler_numero(" 1.5 "), Some(1.5));
        assert_eq!(ler_numero("-0,25"), Some(-0.25));
        assert_eq!(ler_numero("20"), Some(20.0));
        assert_eq!(ler_numero("1e3"), Some(1000.0));
    }

    #[test]
    fn ler_numero_recusa_o_que_nao_e_numero() {
        for ruim in [
            "", "  ", "abc", "1,2,3", "1.000,5", "1,000.5", "NaN", "nan", "inf", "-inf",
            "infinity", "1 2", "--1", "1;2",
        ] {
            assert!(ler_numero(ruim).is_none(), "{ruim:?}");
        }
    }

    #[test]
    fn celula_tira_separador_e_quebra() {
        assert_eq!(celula("a;b\nc\r"), "a,b c ");
    }
}

//! Estaca: formatação e leitura de texto (por exemplo "E 12+7,350").
//!
//! A estaca é a distância, em metros, desde o início do eixo. No texto ela é escrita como
//! `E <n>+<resto>`: `n` é o número de intervalos inteiros e `resto` a distância restante,
//! com vírgula decimal e 3 casas (milímetro). Com intervalo de 20 m, 247,35 m vira
//! `E 12+7,350`.
//!
//! Toda a aritmética de texto é feita em milímetros inteiros (`u64`): o valor e o intervalo
//! são arredondados para milímetro **antes** de dividir. Assim 259,9996 m vira `E 13+0,000`
//! e nunca `E 12+20,000`, e o resto formatado é sempre menor que o intervalo.
//!
//! Estaca negativa (antes do início do eixo) é escrita em sinal e magnitude: -7,35 m vira
//! `E -0+7,350` e -247,35 m vira `E -12+7,350` (decisão do Felipe em 07/12/2026).
//!
//! O texto perde até 0,5 mm: serve para tela e prancha, nunca para voltar à conta.

use crate::erro::{ErroCivil, Grandeza, Invalida};

/// Intervalo de estaqueamento padrão, em metros.
pub const INTERVALO_PADRAO: f64 = 20.0;

/// Milímetros por metro, como `f64` (conversão de metros para milímetros).
const MM_POR_M: f64 = 1000.0;
/// Milímetros por metro, como inteiro (divisão do resto em metros e milímetros).
const MM_POR_M_INT: u64 = 1000;
/// Menor intervalo aceito, em metros (1 mm).
const INTERVALO_MINIMO_M: f64 = 0.001;
/// Maior módulo aceito para a estaca e para o intervalo, em metros.
const LIMITE_M: f64 = 1.0e12;
/// O mesmo limite, em milímetros inteiros (`LIMITE_M` vezes `MM_POR_M`).
const LIMITE_MM: u64 = 1_000_000_000_000_000;

/// Estaca: distância ao longo do eixo, em metros, desde o início do eixo.
///
/// Não implementa `PartialEq`: compare com [`crate::tol`].
#[derive(Debug, Clone, Copy)]
pub struct Estaca(pub f64);

impl Estaca {
    /// Distância desde o início do eixo, em metros.
    pub fn metros(self) -> f64 {
        self.0
    }

    /// Escreve a estaca no formato `E <n>+<resto>`, por exemplo `E 12+7,350`.
    ///
    /// O resto leva vírgula decimal e 3 casas. O valor e o intervalo são arredondados para
    /// milímetro inteiro antes da divisão. Estaca negativa usa sinal e magnitude
    /// (`E -0+7,350` para -7,35 m); se o valor arredonda para 0 mm, não há sinal.
    ///
    /// # Erros
    /// - `EntradaInvalida(NaoFinito(Estaca))`: valor NaN ou infinito;
    /// - `EntradaInvalida(NaoFinito(Intervalo))`: intervalo NaN ou infinito;
    /// - `EntradaInvalida(NaoPositivo(Intervalo))`: intervalo menor que 1 mm (inclui zero e
    ///   negativo);
    /// - `EntradaInvalida(ForaDaFaixa(Intervalo))`: intervalo maior que 1e12 m;
    /// - `EntradaInvalida(ForaDaFaixa(Estaca))`: módulo do valor maior que 1e12 m.
    pub fn formatar(self, intervalo: f64) -> Result<String, ErroCivil> {
        if !self.0.is_finite() {
            return Err(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
                Grandeza::Estaca,
            )));
        }
        let intervalo_mm = intervalo_em_mm(intervalo)?;
        if self.0.abs() > LIMITE_M {
            return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
                Grandeza::Estaca,
            )));
        }
        let total_mm = metros_em_mm(self.0);
        let estacas = total_mm / intervalo_mm;
        let resto_mm = total_mm % intervalo_mm;
        let sinal = if self.0 < 0.0 && total_mm > 0 {
            "-"
        } else {
            ""
        };
        Ok(format!(
            "E {sinal}{estacas}+{},{:03}",
            resto_mm / MM_POR_M_INT,
            resto_mm % MM_POR_M_INT
        ))
    }

    /// Lê uma estaca escrita como `E 12+7,350`; é o inverso de [`Estaca::formatar`].
    ///
    /// Espaços nas pontas do texto (qualquer espaço Unicode, como em `str::trim`) são
    /// ignorados. Gramática aceita depois disso:
    ///
    /// ```text
    /// estaca  = [ ("E" | "e") espaços ] [ "-" ] estacas "+" resto
    /// estacas = dígito+                     (zeros à esquerda permitidos)
    /// resto   = dígito+ [ ("," | ".") dígito{1,3} ]
    /// ```
    ///
    /// O prefixo `E` é opcional, maiúsculo ou minúsculo, e pode ser seguido de espaços.
    /// Não são aceitos espaços entre o sinal, os números e o `+`, sinal `+`, expoente,
    /// `NaN`, `inf`, mais de 3 casas decimais nem lixo no fim. O resto deve ser menor que
    /// o intervalo (depois de arredondado para milímetro). Sinal e magnitude: `E -0+7,350`
    /// é -7,35 m; `E -0+0,000` é 0 m (sem zero negativo).
    ///
    /// # Erros
    /// - `EntradaInvalida(TextoDeEstaca)`: texto fora da gramática, resto maior ou igual
    ///   ao intervalo ou resto grande demais;
    /// - `EntradaInvalida(ForaDaFaixa(Estaca))`: texto bem formado cujo módulo passa de
    ///   1e12 m (inclui estaca grande demais para os inteiros);
    /// - erros de intervalo iguais aos de [`Estaca::formatar`].
    pub fn ler(texto: &str, intervalo: f64) -> Result<Estaca, ErroCivil> {
        let intervalo_mm = intervalo_em_mm(intervalo)?;
        let invalido = ErroCivil::EntradaInvalida(Invalida::TextoDeEstaca);
        let fora_da_faixa = ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(Grandeza::Estaca));

        let mut corpo = texto.trim();
        if let Some(resto) = corpo.strip_prefix('E').or_else(|| corpo.strip_prefix('e')) {
            corpo = resto.trim_start();
        }
        let (negativa, corpo) = match corpo.strip_prefix('-') {
            Some(resto) => (true, resto),
            None => (false, corpo),
        };
        let (texto_estacas, texto_resto) = corpo.split_once('+').ok_or(invalido)?;
        if !so_digitos(texto_estacas) {
            return Err(invalido);
        }
        let resto_mm = resto_em_mm(texto_resto).ok_or(invalido)?;
        if resto_mm >= intervalo_mm {
            return Err(invalido);
        }
        // Só dígitos: qualquer falha aqui é estouro de `u64`.
        let estacas: u64 = texto_estacas.parse().map_err(|_| fora_da_faixa)?;
        let total_mm = estacas
            .checked_mul(intervalo_mm)
            .and_then(|m| m.checked_add(resto_mm))
            .filter(|&m| m <= LIMITE_MM)
            .ok_or(fora_da_faixa)?;
        let metros = mm_em_metros(total_mm);
        Ok(Estaca(if negativa && total_mm > 0 {
            -metros
        } else {
            metros
        }))
    }
}

/// Valida o intervalo e o converte para milímetros inteiros (sempre pelo menos 1).
fn intervalo_em_mm(intervalo: f64) -> Result<u64, ErroCivil> {
    if !intervalo.is_finite() {
        return Err(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
            Grandeza::Intervalo,
        )));
    }
    if intervalo < INTERVALO_MINIMO_M {
        return Err(ErroCivil::EntradaInvalida(Invalida::NaoPositivo(
            Grandeza::Intervalo,
        )));
    }
    if intervalo > LIMITE_M {
        return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
            Grandeza::Intervalo,
        )));
    }
    match metros_em_mm(intervalo) {
        0 => Err(ErroCivil::EntradaInvalida(Invalida::NaoPositivo(
            Grandeza::Intervalo,
        ))),
        mm => Ok(mm),
    }
}

/// Módulo de `metros` arredondado para milímetro inteiro.
///
/// Exige `metros` finito com módulo de até 1e12 (1e15 mm, abaixo de 2^53): a conversão é
/// exata e não satura.
fn metros_em_mm(metros: f64) -> u64 {
    (metros.abs() * MM_POR_M).round() as u64
}

/// Milímetros inteiros (até 1e15, abaixo de 2^53) em metros.
fn mm_em_metros(mm: u64) -> f64 {
    mm as f64 / MM_POR_M
}

/// Indica se o texto é não vazio e só tem dígitos ASCII.
fn so_digitos(texto: &str) -> bool {
    !texto.is_empty() && texto.bytes().all(|b| b.is_ascii_digit())
}

/// Lê o resto (`7`, `7,35`, `07.350`) em milímetros; `None` se fora da gramática ou se
/// estourar `u64`.
fn resto_em_mm(texto: &str) -> Option<u64> {
    let (inteiro, fracao) = match texto.split_once([',', '.']) {
        Some((inteiro, fracao)) => (inteiro, Some(fracao)),
        None => (texto, None),
    };
    if !so_digitos(inteiro) {
        return None;
    }
    let metros: u64 = inteiro.parse().ok()?;
    let milimetros = match fracao {
        None => 0,
        Some(f) if so_digitos(f) => {
            let escala: u64 = match f.len() {
                1 => 100,
                2 => 10,
                3 => 1,
                _ => return None,
            };
            f.parse::<u64>().ok()?.checked_mul(escala)?
        }
        Some(_) => return None,
    };
    metros.checked_mul(MM_POR_M_INT)?.checked_add(milimetros)
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Erro máximo da ida e volta pelo texto (meio milímetro).
    const MEIO_MM: f64 = 0.0005;

    fn perto(a: f64, b: f64) -> bool {
        (a - b).abs() <= MEIO_MM
    }

    fn fmt(d: f64, intervalo: f64) -> String {
        Estaca(d).formatar(intervalo).unwrap()
    }

    fn le(t: &str, intervalo: f64) -> f64 {
        Estaca::ler(t, intervalo).unwrap().metros()
    }

    fn texto_invalido() -> ErroCivil {
        ErroCivil::EntradaInvalida(Invalida::TextoDeEstaca)
    }

    fn fora_da_faixa() -> ErroCivil {
        ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(Grandeza::Estaca))
    }

    #[test]
    fn intervalo_padrao_e_20_m() {
        assert_eq!(INTERVALO_PADRAO.to_bits(), 20.0_f64.to_bits());
    }

    #[test]
    fn metros_devolve_o_valor() {
        assert_eq!(Estaca(12.5).metros().to_bits(), 12.5_f64.to_bits());
    }

    #[test]
    fn formata_247_35() {
        assert_eq!(fmt(247.35, 20.0), "E 12+7,350");
    }

    #[test]
    fn ida_e_volta_247_35() {
        let texto = fmt(247.35, INTERVALO_PADRAO);
        assert!(perto(le(&texto, INTERVALO_PADRAO), 247.35));
    }

    #[test]
    fn zero() {
        assert_eq!(fmt(0.0, 20.0), "E 0+0,000");
        assert!(perto(le("E 0+0,000", 20.0), 0.0));
    }

    #[test]
    fn menos_zero_nao_tem_sinal() {
        assert_eq!(fmt(-0.0, 20.0), "E 0+0,000");
    }

    #[test]
    fn arredonda_antes_de_dividir() {
        assert_eq!(fmt(259.9996, 20.0), "E 13+0,000");
        assert_eq!(fmt(19.9996, 20.0), "E 1+0,000");
        assert_eq!(fmt(259.9994, 20.0), "E 12+19,999");
    }

    #[test]
    fn negativas_em_sinal_e_magnitude() {
        assert_eq!(fmt(-7.35, 20.0), "E -0+7,350");
        assert_eq!(fmt(-247.35, 20.0), "E -12+7,350");
        assert!(perto(le("E -0+7,350", 20.0), -7.35));
        assert!(perto(le("E -12+7,350", 20.0), -247.35));
        assert!(perto(le(&fmt(-7.35, 20.0), 20.0), -7.35));
        assert!(perto(le(&fmt(-247.35, 20.0), 20.0), -247.35));
    }

    #[test]
    fn negativa_que_arredonda_para_zero_nao_tem_sinal() {
        assert_eq!(fmt(-0.0004, 20.0), "E 0+0,000");
        assert_eq!(fmt(0.0004, 20.0), "E 0+0,000");
        assert_eq!(fmt(-0.0006, 20.0), "E -0+0,001");
    }

    #[test]
    fn le_menos_zero_sem_zero_negativo() {
        let e = Estaca::ler("E -0+0,000", 20.0).unwrap();
        assert!(e.metros().is_sign_positive());
        assert!(perto(e.metros(), 0.0));
    }

    #[test]
    fn intervalos_10_e_50() {
        assert_eq!(fmt(247.35, 10.0), "E 24+7,350");
        assert_eq!(fmt(247.35, 50.0), "E 4+47,350");
        assert_eq!(fmt(-247.35, 50.0), "E -4+47,350");
        assert!(perto(le("E 24+7,350", 10.0), 247.35));
        assert!(perto(le("E 4+47,350", 50.0), 247.35));
        // 12+7,350 não é o mesmo ponto com outro intervalo.
        assert!(perto(le("E 12+7,350", 50.0), 607.35));
    }

    #[test]
    fn intervalo_invalido_no_formatar() {
        let e = Estaca(10.0);
        let nao_positivo = Err(ErroCivil::EntradaInvalida(Invalida::NaoPositivo(
            Grandeza::Intervalo,
        )));
        assert_eq!(e.formatar(0.0), nao_positivo);
        assert_eq!(e.formatar(-0.0), nao_positivo);
        assert_eq!(e.formatar(-20.0), nao_positivo);
        assert_eq!(e.formatar(0.0004), nao_positivo);
        for ruim in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(
                e.formatar(ruim),
                Err(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
                    Grandeza::Intervalo
                )))
            );
        }
        assert_eq!(
            e.formatar(1.0e13),
            Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
                Grandeza::Intervalo
            )))
        );
    }

    #[test]
    fn intervalo_de_1_mm_funciona() {
        assert_eq!(fmt(1.234, 0.001), "E 1234+0,000");
        assert!(perto(le("E 1234+0,000", 0.001), 1.234));
    }

    #[test]
    fn intervalo_invalido_no_ler() {
        let nao_positivo = Some(ErroCivil::EntradaInvalida(Invalida::NaoPositivo(
            Grandeza::Intervalo,
        )));
        let nao_finito = Some(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
            Grandeza::Intervalo,
        )));
        assert_eq!(Estaca::ler("E 12+7,350", 0.0).err(), nao_positivo);
        assert_eq!(Estaca::ler("E 12+7,350", -1.0).err(), nao_positivo);
        assert_eq!(Estaca::ler("E 12+7,350", 0.0004).err(), nao_positivo);
        assert_eq!(Estaca::ler("E 12+7,350", f64::NAN).err(), nao_finito);
        assert_eq!(Estaca::ler("lixo", f64::INFINITY).err(), nao_finito);
    }

    #[test]
    fn intervalo_nao_inteiro_em_mm_arredonda() {
        // 12,3456 m -> 12,346 m = 12346 mm; 100 m = 8 intervalos (98,768 m) + 1,232 m.
        assert_eq!(fmt(100.0, 12.3456), "E 8+1,232");
        assert!(perto(le("E 8+1,232", 12.3456), 100.0));
        // O resto máximo é 12,345 m; 12,346 m já é um intervalo inteiro.
        assert!(Estaca::ler("E 0+12,345", 12.3456).is_ok());
        assert_eq!(
            Estaca::ler("E 0+12,346", 12.3456).err(),
            Some(texto_invalido())
        );
    }

    #[test]
    fn estaca_nao_finita() {
        for ruim in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(
                Estaca(ruim).formatar(20.0),
                Err(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
                    Grandeza::Estaca
                )))
            );
        }
    }

    #[test]
    fn limite_de_1e12() {
        assert_eq!(fmt(1.0e12, 20.0), "E 50000000000+0,000");
        assert_eq!(fmt(-1.0e12, 20.0), "E -50000000000+0,000");
        assert!(perto(le("E 50000000000+0,000", 20.0), 1.0e12));
        assert!(perto(le("E -50000000000+0,000", 20.0), -1.0e12));
        assert_eq!(Estaca(1.0e12 + 1.0).formatar(20.0), Err(fora_da_faixa()));
        assert_eq!(Estaca(-1.0e12 - 1.0).formatar(20.0), Err(fora_da_faixa()));
        assert_eq!(Estaca(f64::MAX).formatar(20.0), Err(fora_da_faixa()));
        // Logo depois do limite, no ler.
        assert_eq!(
            Estaca::ler("E 50000000000+0,001", 20.0).err(),
            Some(fora_da_faixa())
        );
        assert_eq!(
            Estaca::ler("E -50000000000+0,001", 20.0).err(),
            Some(fora_da_faixa())
        );
    }

    #[test]
    fn textos_invalidos() {
        let invalidos = [
            "",
            "   ",
            "E",
            "E ",
            "abc",
            "E 12",
            "12",
            "12+25,000",
            "E 12+25,000",
            "E 12+20,000",
            "E 12+20",
            "E 12+-7,350",
            "E 12+7,350+1",
            "E 1+2+3",
            "E +12+7,350",
            "E 12+",
            "E +7,350",
            "E 12+,350",
            "E 12+7,",
            "E 12+7,3504",
            "E 12+7,3,5",
            "E 12+7,35,0",
            "E 12+7;350",
            "E 12+NaN",
            "E NaN+0",
            "E inf+0",
            "E 1e2+0",
            "E 1+2e1",
            "E 1+1e+1",
            "E 12+7,350 m",
            "E 12+7,350x",
            "EE 12+7,350",
            "E - 12+7,350",
            "E --12+7,350",
            "E 12 + 7,350",
            "E 1 2+7,350",
            "E 12+7 ,350",
            "E 12+7,3 50",
            "E \u{2212}12+7,350",
            "E \u{0661}\u{0662}+7,350",
            "E 12+\u{0667},350",
            "Estaca 12+7,350",
            "E 99999999999999999999999999+99999999999999999999999999",
        ];
        for t in invalidos {
            assert_eq!(
                Estaca::ler(t, 20.0).err(),
                Some(texto_invalido()),
                "texto: {t:?}"
            );
        }
    }

    #[test]
    fn texto_enorme_da_erro_sem_panico() {
        assert_eq!(
            Estaca::ler("E 99999999999999999999+0", 20.0).err(),
            Some(fora_da_faixa())
        );
        assert_eq!(
            Estaca::ler("E -99999999999999999999+0", 20.0).err(),
            Some(fora_da_faixa())
        );
        // Cabe em u64, mas a multiplicação pelo intervalo estoura.
        assert_eq!(
            Estaca::ler("E 18446744073709551615+0", 20.0).err(),
            Some(fora_da_faixa())
        );
        assert_eq!(
            Estaca::ler("E 18446744073709551615+0", 1.0e12).err(),
            Some(fora_da_faixa())
        );
        let muitos_noves = format!("E {}+0", "9".repeat(10_000));
        assert_eq!(
            Estaca::ler(&muitos_noves, 20.0).err(),
            Some(fora_da_faixa())
        );
        let resto_enorme = format!("E 1+{}", "9".repeat(10_000));
        assert_eq!(
            Estaca::ler(&resto_enorme, 20.0).err(),
            Some(texto_invalido())
        );
        // Zeros à esquerda ilimitados não estouram.
        let zeros = format!("E {}12+7,350", "0".repeat(10_000));
        assert!(perto(le(&zeros, 20.0), 247.35));
    }

    #[test]
    fn aceita_zero_a_esquerda_e_ponto_decimal() {
        assert!(perto(le("E 12+07,350", 20.0), 247.35));
        assert!(perto(le("E 012+07,350", 20.0), 247.35));
        assert!(perto(le("E 12+7.350", 20.0), 247.35));
        assert!(perto(le("E 12+07.350", 20.0), 247.35));
    }

    #[test]
    fn aceita_casas_decimais_variadas() {
        assert!(perto(le("E 12+7", 20.0), 247.0));
        assert!(perto(le("E 12+7,3", 20.0), 247.3));
        assert!(perto(le("E 12+7,35", 20.0), 247.35));
        assert!(perto(le("E 12+7,005", 20.0), 247.005));
        assert!(perto(le("E 12+19,999", 20.0), 259.999));
    }

    #[test]
    fn prefixo_e_espacos() {
        let esperado = 247.35;
        for t in [
            "E 12+7,350",
            "e 12+7,350",
            "E12+7,350",
            "e12+7,350",
            "  E 12+7,350  ",
            "E    12+7,350",
            "\tE 12+7,350\n",
            "12+7,350",
            "  12+7,350 ",
        ] {
            assert!(perto(le(t, 20.0), esperado), "texto: {t:?}");
        }
        assert!(perto(le("E -12+7,350", 20.0), -esperado));
        assert!(perto(le("E-12+7,350", 20.0), -esperado));
        assert!(perto(le("-12+7,350", 20.0), -esperado));
        assert!(perto(le("e -0+7,350", 20.0), -7.35));
    }

    #[test]
    fn resto_no_limite_do_intervalo() {
        assert!(Estaca::ler("E 12+19,999", 20.0).is_ok());
        assert_eq!(
            Estaca::ler("E 12+20,000", 20.0).err(),
            Some(texto_invalido())
        );
        assert_eq!(
            Estaca::ler("E 12+20,001", 20.0).err(),
            Some(texto_invalido())
        );
        assert!(Estaca::ler("E 12+49,999", 50.0).is_ok());
        assert_eq!(Estaca::ler("E 12+50", 50.0).err(), Some(texto_invalido()));
        assert!(Estaca::ler("E 12+9,999", 10.0).is_ok());
        assert_eq!(
            Estaca::ler("E 12+10,000", 10.0).err(),
            Some(texto_invalido())
        );
    }

    /// O resto do texto (depois do `+`) é sempre menor que o intervalo.
    fn confere_resto(texto: &str, intervalo: f64) {
        let (_, resto) = texto.split_once('+').unwrap();
        let resto: f64 = resto.replace(',', ".").parse().unwrap();
        assert!(resto >= 0.0, "{texto}");
        assert!(resto < intervalo, "{texto}: resto {resto} >= {intervalo}");
    }

    fn confere_ida_e_volta(d: f64, intervalo: f64, folga: f64) {
        let texto = fmt(d, intervalo);
        let lido = le(&texto, intervalo);
        assert!(
            (lido - d).abs() <= MEIO_MM + folga,
            "{d} -> {texto} -> {lido} (intervalo {intervalo})"
        );
        confere_resto(&texto, intervalo);
    }

    #[test]
    fn varredura_ida_e_volta() {
        let mut conferidos = 0_u32;
        for intervalo in [10.0, 20.0, 50.0] {
            // Passo de 7 mm de -300 m a +300 m (positivos e negativos).
            for k in (-300_000_i32..=300_000).step_by(7) {
                confere_ida_e_volta(f64::from(k) / 1000.0, intervalo, 0.0);
                conferidos += 1;
            }
            // Valores fora da grade de milímetros.
            for k in -2_000_i32..=2_000 {
                let d = f64::from(k) * 0.000_37 + 3.0 * intervalo;
                confere_ida_e_volta(d, intervalo, 1.0e-9);
                conferidos += 1;
            }
            // Em cima de cada fronteira de intervalo, dos dois lados.
            for n in -50_i32..=50 {
                for delta in [-0.0006, -0.0004, 0.0, 0.0004, 0.0006] {
                    confere_ida_e_volta(f64::from(n) * intervalo + delta, intervalo, 1.0e-9);
                    conferidos += 1;
                }
            }
        }
        assert!(conferidos > 100_000);
    }
}

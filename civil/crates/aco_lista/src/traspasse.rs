//! `traspasse`: traspasse calculado das emendas (normas, Parte 2).
//!
//! Conta pura, sem pânico, em centímetros e MPa. Trata da barra tracionada na tensão máxima
//! (As,calc/As,ef = 1): o programa não calcula esforço. Quem tem aço sobrando digita um traspasse
//! menor e recebe o aviso de [`crate::avisos::avisos_do_traspasse`]. As barras da emenda ficam
//! encostadas (vão livre zero), então o acréscimo do vão entre barras emendadas não entra. Não é
//! dimensionamento: não confere esforço, armadura transversal na emenda nem emenda comprimida.
//! Fôrma deslizante não é tratada; nela a aderência é má, e o traspasse calculado sai curto: digite o valor.
//!
//! Itens da NBR 6118:2023 de cada conta: 8.2.5 (resistência à tração do concreto), Tabela 8.2
//! (η1), 9.3.1 (aderência), 9.3.2.1 (tensão de aderência, com η2 e η3), 9.4.2.4 (comprimento
//! básico de ancoragem), 9.5.2 (emenda por traspasse; acima de Ø32 não se emenda), 9.5.2.2.1 e
//! Tabela 9.4 (traspasse, com α). As folgas de comparação vêm de `civil_base::tol`.

use std::f64::consts::FRAC_1_SQRT_2;
use std::fmt;

use aco_catalogo::{Aco, Bitola};
use civil_base::tol;

use crate::avisos::fyk;

/// Menor fck da faixa do programa, em MPa (o fck fora dela não tem conta).
pub const FCK_MIN_MPA: f64 = 15.0;
/// Maior fck da faixa do programa, em MPa.
pub const FCK_MAX_MPA: f64 = 90.0;

/// Fck a partir do qual a expressão da resistência à tração muda, em MPa (8.2.5).
const FCK_LIMITE_TRACAO_MPA: f64 = 50.0;
/// Coeficiente de fctm até 50 MPa: 0,3 fck^(2/3) (8.2.5).
const COEF_TRACAO_BAIXA: f64 = 0.3;
/// Coeficiente de fctm acima de 50 MPa: 2,12 ln(1 + 0,1 (fck + 8)) (8.2.5).
const COEF_TRACAO_ALTA: f64 = 2.12;
/// Fator do logaritmo de fctm acima de 50 MPa (8.2.5).
const FATOR_LN_TRACAO: f64 = 0.1;
/// Parcela somada ao fck no logaritmo de fctm acima de 50 MPa, em MPa (8.2.5).
const SOMA_LN_TRACAO_MPA: f64 = 8.0;
/// Fator de fctd sobre fctm: 0,7 fctm / γc (8.2.5).
const FATOR_FCTD: f64 = 0.7;
/// Coeficiente de minoração do concreto, γc (NBR 6118, 12.4.1, Tabela 12.1).
const GAMA_C: f64 = 1.4;
/// Coeficiente de minoração do aço, γs: fyd = fyk / γs (NBR 6118, 12.4.1, Tabela 12.1).
const GAMA_S: f64 = 1.15;
/// η1 do CA-50, por boa aderência da barra nervurada (Tabela 8.2 da edição de 2023).
const ETA1_CA50: f64 = 2.25;
/// η1 do CA-60 (Tabela 8.2 da edição de 2023).
const ETA1_CA60: f64 = 1.0;
/// η2 com boa aderência (9.3.2.1).
const ETA2_BOA: f64 = 1.0;
/// η2 com má aderência (9.3.2.1).
const ETA2_MA: f64 = 0.7;
/// Diâmetro, em mm, a partir do qual η3 cai com o diâmetro (9.3.2.1).
const DIAMETRO_ETA3_MM: f64 = 32.0;
/// Constante de η3 acima de Ø32, em mm: η3 = (132 − Ø) / 100 (9.3.2.1).
const ETA3_CONSTANTE_MM: f64 = 132.0;
/// Divisor de η3 acima de Ø32, em mm (9.3.2.1).
const ETA3_DIVISOR_MM: f64 = 100.0;
/// Comprimento básico mínimo, em diâmetros: 25 Ø (9.4.2.4).
const LB_MIN_DIAMETROS: f64 = 25.0;
/// α com até metade das barras emendadas na mesma seção (Tabela 9.4).
const ALFA_ATE_METADE: f64 = 1.8;
/// α com mais da metade das barras emendadas na mesma seção (Tabela 9.4).
const ALFA_ACIMA_METADE: f64 = 2.0;
/// Fração de α·ℓb do mínimo do traspasse (9.5.2.2.1). Nunca manda: ℓb ≥ 25 Ø e α ≥ 1,8, logo α·ℓb ≥ 45 Ø (22,5 cm no Ø5).
const MINIMO_FRACAO_LB: f64 = 0.3;
/// Mínimo do traspasse, em diâmetros: 15 Ø (9.5.2.2.1). Nunca manda: ver [`MINIMO_FRACAO_LB`].
const MINIMO_DIAMETROS: f64 = 15.0;
/// Mínimo absoluto do traspasse, em cm: 20 cm (9.5.2.2.1). Nunca manda: ver [`MINIMO_FRACAO_LB`].
const MINIMO_ABSOLUTO_CM: f64 = 20.0;

/// Pedido de traspasse de uma direção: calcular, não emendar, ou o valor digitado (em cm).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Traspasse {
    /// O programa calcula pela bitola, pelo fck e pela aderência (vazio no campo).
    #[default]
    Calcular,
    /// Não emendar: a direção sai com barras inteiras (0 no campo).
    NaoEmendar,
    /// Valor digitado, em cm.
    Digitado(f64),
}

/// Aderência da barra (9.3.1): boa ou má.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Aderencia {
    /// Boa: a barra faz mais de 45° com a horizontal, ou está na posição boa da peça.
    Boa,
    /// Má: a barra está na posição ruim da peça.
    Ma,
}

/// Proporção de barras emendadas na mesma seção (Tabela 9.4): até metade ou acima.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Proporcao {
    /// Até metade das barras da seção tem emenda: α = 1,8.
    AteMetade,
    /// Mais da metade das barras da seção tem emenda: α = 2,0.
    AcimaDeMetade,
}

/// Motivo de um cálculo de traspasse que não sai.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErroTraspasse {
    /// fck fora de 15 a 90 MPa, ou não finito.
    FckForaDaFaixa,
    /// Bitola acima de Ø32 mm: não se emenda por traspasse.
    BitolaSemTraspasse,
}

impl fmt::Display for ErroTraspasse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FckForaDaFaixa => write!(f, "o fck tem de estar entre 15 e 90 MPa"),
            Self::BitolaSemTraspasse => {
                write!(f, "barra acima de Ø32 mm não se emenda por traspasse")
            }
        }
    }
}

impl std::error::Error for ErroTraspasse {}

/// `true` se a bitola se emenda por traspasse: até Ø32 mm, pela ordem de [`Bitola`].
#[must_use]
pub fn emenda_por_traspasse(bitola: Bitola) -> bool {
    bitola <= Bitola::D32
}

/// `true` se o fck está na faixa do programa (finito, de 15 a 90 MPa).
fn fck_na_faixa(fck_mpa: f64) -> bool {
    fck_mpa.is_finite() && (FCK_MIN_MPA..=FCK_MAX_MPA).contains(&fck_mpa)
}

/// Resistência média à tração do concreto, em MPa (8.2.5).
fn fctm_mpa(fck_mpa: f64) -> f64 {
    if fck_mpa <= FCK_LIMITE_TRACAO_MPA {
        COEF_TRACAO_BAIXA * fck_mpa.powf(2.0 / 3.0)
    } else {
        COEF_TRACAO_ALTA * (1.0 + FATOR_LN_TRACAO * (fck_mpa + SOMA_LN_TRACAO_MPA)).ln()
    }
}

/// Resistência de cálculo à tração do concreto, em MPa (8.2.5): fctd = 0,7 fctm / γc.
fn fctd_mpa(fck_mpa: f64) -> f64 {
    FATOR_FCTD * fctm_mpa(fck_mpa) / GAMA_C
}

/// η1 da categoria do aço (Tabela 8.2 da edição de 2023).
fn eta1(aco: Aco) -> f64 {
    match aco {
        Aco::CA50 => ETA1_CA50,
        Aco::CA60 => ETA1_CA60,
    }
}

/// Comprimento básico de ancoragem ℓb, em cm (9.4.2.4): ℓb = (Ø/4)(fyd/fbd), no mínimo 25 Ø.
///
/// Vale também para Ø40, que é só a conta; a emenda não se faz acima de Ø32 mm, ver
/// [`traspasse_exato_cm`]. `fck_mpa` tem de estar em 15 a 90 MPa; senão, `FckForaDaFaixa`.
///
/// # Errors
/// [`ErroTraspasse::FckForaDaFaixa`] quando o fck não é finito ou fica fora de 15 a 90 MPa.
pub fn comprimento_basico_cm(
    aco: Aco,
    bitola: Bitola,
    fck_mpa: f64,
    aderencia: Aderencia,
) -> Result<f64, ErroTraspasse> {
    if !fck_na_faixa(fck_mpa) {
        return Err(ErroTraspasse::FckForaDaFaixa);
    }
    let eta2 = match aderencia {
        Aderencia::Boa => ETA2_BOA,
        Aderencia::Ma => ETA2_MA,
    };
    let diametro_mm = bitola.diametro_mm();
    let eta3 = if diametro_mm < DIAMETRO_ETA3_MM {
        1.0
    } else {
        (ETA3_CONSTANTE_MM - diametro_mm) / ETA3_DIVISOR_MM
    };
    let fbd = eta1(aco) * eta2 * eta3 * fctd_mpa(fck_mpa);
    let d_cm = diametro_mm / 10.0;
    Ok((d_cm / 4.0 * (fyk(aco) / GAMA_S) / fbd).max(LB_MIN_DIAMETROS * d_cm))
}

/// Traspasse exato, em cm (9.5.2.2.1 e Tabela 9.4): α·ℓb, no mínimo o maior entre 0,3 α ℓb,
/// 15 Ø e 20 cm. α é 1,8 até metade das barras da seção emendada e 2,0 acima disso. Confere
/// primeiro o fck e depois a bitola; acima de Ø32 mm não há traspasse.
///
/// # Errors
/// [`ErroTraspasse::FckForaDaFaixa`] para fck fora da faixa; [`ErroTraspasse::BitolaSemTraspasse`]
/// para bitola acima de Ø32 mm.
pub fn traspasse_exato_cm(
    aco: Aco,
    bitola: Bitola,
    fck_mpa: f64,
    aderencia: Aderencia,
    proporcao: Proporcao,
) -> Result<f64, ErroTraspasse> {
    if !fck_na_faixa(fck_mpa) {
        return Err(ErroTraspasse::FckForaDaFaixa);
    }
    if !emenda_por_traspasse(bitola) {
        return Err(ErroTraspasse::BitolaSemTraspasse);
    }
    let alfa = match proporcao {
        Proporcao::AteMetade => ALFA_ATE_METADE,
        Proporcao::AcimaDeMetade => ALFA_ACIMA_METADE,
    };
    let lb = comprimento_basico_cm(aco, bitola, fck_mpa, aderencia)?;
    let diametro_mm = bitola.diametro_mm();
    // Os três mínimos não mandam hoje: ℓb ≥ 25 Ø e α ≥ 1,8, logo α·ℓb ≥ 45 Ø (22,5 cm no Ø5). Ficam para a clareza da norma.
    Ok((alfa * lb)
        .max(MINIMO_FRACAO_LB * alfa * lb)
        .max(MINIMO_DIAMETROS * diametro_mm / 10.0)
        .max(MINIMO_ABSOLUTO_CM))
}

/// Número de centímetros inteiros do traspasse, arredondado para cima. A folga de
/// `tol::FOLGA_ARREDONDAMENTO_CORTE` evita subir 1 cm por ruído de ponto flutuante.
#[must_use]
pub fn cm_inteiro(exato_cm: f64) -> f64 {
    (exato_cm - tol::FOLGA_ARREDONDAMENTO_CORTE).ceil()
}

/// Aderência de uma barra (9.3.1), em função da inclinação, da altura concretada e do topo.
///
/// `seno_inclinacao` é o seno do ângulo da barra com a horizontal; `altura_cm` a altura da peça
/// concretada de uma vez; `topo_das_barras_cm` a cota do topo da barra mais alta, a partir do
/// fundo da peça. Barra com mais de 45° é boa. Senão, peça com menos de 60 cm é boa se o topo
/// está a até 30 cm do fundo; de 60 cm em diante, se está a 30 cm ou mais do topo.
/// Depois da conferência dos 45°, altura ou topo não finito ou não positivo, ou topo acima da altura
/// além de `tol::FOLGA_AVISO_CM`, dá `Ma`: é medida sem sentido, e `Ma` é o lado seguro.
#[must_use]
pub fn aderencia(seno_inclinacao: f64, altura_cm: f64, topo_das_barras_cm: f64) -> Aderencia {
    if seno_inclinacao.abs() > FRAC_1_SQRT_2 + tol::ANGULO {
        return Aderencia::Boa;
    }
    let medida_ok = altura_cm.is_finite()
        && altura_cm > 0.0
        && topo_das_barras_cm.is_finite()
        && topo_das_barras_cm > 0.0
        && topo_das_barras_cm <= altura_cm + tol::FOLGA_AVISO_CM;
    if !medida_ok {
        return Aderencia::Ma;
    }
    let boa = if altura_cm < ALTURA_ADERENCIA_CM {
        topo_das_barras_cm <= DISTANCIA_ADERENCIA_CM + tol::HV
    } else {
        altura_cm - topo_das_barras_cm >= DISTANCIA_ADERENCIA_CM - tol::HV
    };
    if boa { Aderencia::Boa } else { Aderencia::Ma }
}

/// Altura, em cm, a partir da qual vale a regra de 30 cm do topo (9.3.1).
const ALTURA_ADERENCIA_CM: f64 = 60.0;
/// Distância, em cm, do fundo ou do topo da peça que a barra tem de ter (9.3.1).
const DISTANCIA_ADERENCIA_CM: f64 = 30.0;

/// Proporção de barras emendadas numa seção: `emendadas` de `barras` (contagem de barras, `u32`).
///
/// Até metade é `2 · emendadas ≤ barras`. Em seção com 10 barras ou mais, a barra ímpar não
/// conta: vale também `2 · emendadas ≤ barras + 1`. A conta sai em `u64`, então o dobro não
/// estoura.
#[must_use]
pub fn proporcao(emendadas: u32, barras: u32) -> Proporcao {
    let e = u64::from(emendadas);
    let b = u64::from(barras);
    if 2 * e <= b || (b >= 10 && 2 * e <= b + 1) {
        Proporcao::AteMetade
    } else {
        Proporcao::AcimaDeMetade
    }
}

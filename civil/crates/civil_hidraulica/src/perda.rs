//! Perda de carga: conduto forçado (Manning ou Darcy-Weisbach), trecho de canal em
//! escoamento uniforme, perda localizada e o circuito de adução que encadeia tudo.
//!
//! Não há tabelas de `n`, de `K` ou de rugosidade: são entradas do usuário. Sem remanso (Q8)
//! e sem hidrologia (Q11): a vazão é digitada.

use crate::canal::Canal;
use crate::entrada::{exigir_nao_negativo, exigir_positivo, exigir_vazao};
use crate::secao::{CircularPlena, SecaoMolhada};
use civil_base::constantes::{GRAVIDADE, VISCOSIDADE_CINEMATICA_AGUA};
use civil_base::{Degeneracao, ErroCivil, Grandeza, Invalida, tol};
use std::fmt;

/// Reynolds abaixo do qual o escoamento no conduto é tratado como laminar (`f = 64/Re`).
pub const REYNOLDS_LAMINAR: f64 = 2000.0;
/// Reynolds a partir do qual o escoamento é turbulento. Entre [`REYNOLDS_LAMINAR`] e este
/// valor (exclusive) usa-se Swamee-Jain com [`Aviso::Transicao`].
pub const REYNOLDS_TURBULENTO: f64 = 4000.0;
/// Maior rugosidade relativa `ε/D` aceita em Darcy-Weisbach: 0,05, o limite superior do
/// diagrama de Moody. Acima disso Swamee-Jain (e o próprio diagrama) não valem.
pub const RUGOSIDADE_RELATIVA_MAXIMA: f64 = 0.05;

/// Coeficiente do fator de atrito laminar: `f = 64/Re`.
const COEF_LAMINAR: f64 = 64.0;
/// Constantes de Swamee-Jain: `f = 0,25 / [log10(ε/(3,7 D) + 5,74/Re^0,9)]²`.
const SJ_QUARTO: f64 = 0.25;
const SJ_RUGOSIDADE: f64 = 3.7;
const SJ_REYNOLDS: f64 = 5.74;
const SJ_EXPOENTE: f64 = 0.9;
/// Expoente 4/3 do raio hidráulico na perda de Manning.
const QUATRO_TERCOS: f64 = 4.0 / 3.0;

/// Aviso de um cálculo que deu resultado, mas pede atenção.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aviso {
    /// Reynolds entre [`REYNOLDS_LAMINAR`] e [`REYNOLDS_TURBULENTO`]: regime de transição,
    /// em que o fator de atrito é incerto (calculado por Swamee-Jain).
    Transicao,
    /// A perda total do circuito passa da queda bruta: a queda líquida é negativa.
    QuedaLiquidaNegativa,
}

impl fmt::Display for Aviso {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Transicao => write!(
                f,
                "regime de transição (Reynolds entre 2000 e 4000): fator de atrito incerto"
            ),
            Self::QuedaLiquidaNegativa => {
                write!(
                    f,
                    "a perda total passa da queda bruta: queda líquida negativa"
                )
            }
        }
    }
}

/// Contrato de perda de carga: a perda, em m de coluna d'água, para uma vazão em m³/s.
pub trait PerdaDeCarga {
    /// Perda de carga, em m, para a vazão `vazao`, em m³/s.
    ///
    /// # Erros
    /// Vazão inválida (NaN, infinita, zero, negativa ou dentro de `tol::VAZAO` de zero) e os
    /// erros próprios de cada tipo.
    fn perda(&self, vazao: f64) -> Result<f64, ErroCivil>;
}

/// Fórmula de perda distribuída do conduto forçado.
///
/// Construa com [`Formula::manning`], [`Formula::darcy`] ou [`Formula::darcy_com_viscosidade`],
/// que validam as entradas; [`TrechoDeConduto::novo`] valida de novo.
#[derive(Debug, Clone, Copy)]
pub enum Formula {
    /// Manning em conduto cheio: `hf = n²·V²·L / R^(4/3)`.
    Manning {
        /// Rugosidade de Manning (adimensional na convenção SI, m^(-1/3)·s).
        n: f64,
    },
    /// Darcy-Weisbach: `hf = f·(L/D)·V²/(2g)`, com `f = 64/Re` (laminar, Re < 2000) ou
    /// Swamee-Jain (Re ≥ 2000; entre 2000 e 4000 com [`Aviso::Transicao`]).
    DarcyWeisbach {
        /// Rugosidade absoluta equivalente, em m (zero é válido: parede lisa).
        rugosidade_m: f64,
        /// Viscosidade cinemática, em m²/s.
        viscosidade: f64,
    },
}

impl Formula {
    /// Manning com rugosidade `n`.
    ///
    /// # Erros
    /// `EntradaInvalida(NaoFinito(Rugosidade))` ou `NaoPositivo(Rugosidade)` para `n` NaN,
    /// infinito, zero ou negativo.
    pub fn manning(n: f64) -> Result<Self, ErroCivil> {
        let f = Self::Manning { n };
        f.validar()?;
        Ok(f)
    }

    /// Darcy-Weisbach com rugosidade absoluta `rugosidade_m` (m) e a viscosidade padrão da
    /// água ([`VISCOSIDADE_CINEMATICA_AGUA`]).
    ///
    /// # Erros
    /// `EntradaInvalida(NaoFinito(Rugosidade))` ou `ForaDaFaixa(Rugosidade)` para rugosidade
    /// NaN, infinita ou negativa (zero é aceito). A rugosidade relativa `ε/D` só é conferida
    /// contra [`RUGOSIDADE_RELATIVA_MAXIMA`] em [`TrechoDeConduto::novo`], quando o diâmetro
    /// é conhecido.
    pub fn darcy(rugosidade_m: f64) -> Result<Self, ErroCivil> {
        Self::darcy_com_viscosidade(rugosidade_m, VISCOSIDADE_CINEMATICA_AGUA)
    }

    /// Darcy-Weisbach com rugosidade absoluta (m) e viscosidade cinemática (m²/s) informadas.
    ///
    /// # Erros
    /// Os de [`Formula::darcy`] e `EntradaInvalida(NaoFinito(Viscosidade))` ou
    /// `NaoPositivo(Viscosidade)` para viscosidade NaN, infinita, zero ou negativa.
    pub fn darcy_com_viscosidade(rugosidade_m: f64, viscosidade: f64) -> Result<Self, ErroCivil> {
        let f = Self::DarcyWeisbach {
            rugosidade_m,
            viscosidade,
        };
        f.validar()?;
        Ok(f)
    }

    fn validar(&self) -> Result<(), ErroCivil> {
        match *self {
            Self::Manning { n } => exigir_positivo(n, Grandeza::Rugosidade),
            Self::DarcyWeisbach {
                rugosidade_m,
                viscosidade,
            } => {
                exigir_nao_negativo(rugosidade_m, Grandeza::Rugosidade)?;
                exigir_positivo(viscosidade, Grandeza::Viscosidade)
            }
        }
    }
}

/// Detalhe do cálculo de perda num conduto.
///
/// Sem `PartialEq`: contém `f64`.
#[derive(Debug, Clone, Copy)]
pub struct DetalheDoConduto {
    /// Perda de carga distribuída, em m.
    pub perda: f64,
    /// Velocidade média, em m/s.
    pub velocidade: f64,
    /// Número de Reynolds; `None` em Manning (a fórmula não o usa).
    pub reynolds: Option<f64>,
    /// Fator de atrito de Darcy; `None` em Manning.
    pub fator_atrito: Option<f64>,
    /// Aviso do cálculo (transição entre laminar e turbulento).
    pub aviso: Option<Aviso>,
}

/// Trecho de conduto circular forçado (seção cheia) com rótulo, comprimento e fórmula.
///
/// Sem `PartialEq`: contém `f64`.
#[derive(Debug, Clone)]
pub struct TrechoDeConduto {
    rotulo: String,
    secao: CircularPlena,
    comprimento: f64,
    formula: Formula,
}

/// Valida um comprimento de trecho (m): positivo e fora da tolerância de comprimento.
fn validar_comprimento(comprimento: f64) -> Result<(), ErroCivil> {
    exigir_positivo(comprimento, Grandeza::Comprimento)?;
    if tol::nulo_comprimento(comprimento) {
        return Err(ErroCivil::Degenerada(Degeneracao::SegmentoNulo));
    }
    Ok(())
}

/// Garante resultado finito (vazões absurdas estouram `f64`).
fn exigir_resultado_finito(v: f64) -> Result<f64, ErroCivil> {
    if v.is_finite() {
        Ok(v)
    } else {
        Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
            Grandeza::Vazao,
        )))
    }
}

impl TrechoDeConduto {
    /// Cria o trecho.
    ///
    /// # Erros
    /// - os de entrada da [`Formula`] (rugosidade, viscosidade);
    /// - `EntradaInvalida(ForaDaFaixa(Rugosidade))` em Darcy-Weisbach se a rugosidade relativa
    ///   `ε/D` passar de [`RUGOSIDADE_RELATIVA_MAXIMA`] (0,05, limite do diagrama de Moody);
    ///   exatamente 0,05 é aceita;
    /// - `EntradaInvalida(NaoFinito/NaoPositivo(Comprimento))` para comprimento NaN, infinito,
    ///   zero ou negativo;
    /// - `Degenerada(SegmentoNulo)` para comprimento positivo mas dentro de
    ///   `tol::COMPRIMENTO` de zero.
    pub fn novo(
        rotulo: impl Into<String>,
        secao: CircularPlena,
        comprimento: f64,
        formula: Formula,
    ) -> Result<Self, ErroCivil> {
        formula.validar()?;
        if let Formula::DarcyWeisbach { rugosidade_m, .. } = formula
            && rugosidade_m / secao.diametro() > RUGOSIDADE_RELATIVA_MAXIMA
        {
            return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
                Grandeza::Rugosidade,
            )));
        }
        validar_comprimento(comprimento)?;
        Ok(Self {
            rotulo: rotulo.into(),
            secao,
            comprimento,
            formula,
        })
    }

    /// Rótulo do trecho.
    #[must_use]
    pub fn rotulo(&self) -> &str {
        &self.rotulo
    }

    /// Comprimento, em m.
    #[must_use]
    pub fn comprimento(&self) -> f64 {
        self.comprimento
    }

    /// Perda de carga com velocidade, Reynolds, fator de atrito e aviso.
    ///
    /// # Erros
    /// - `EntradaInvalida(NaoFinito/NaoPositivo(Vazao))` para vazão NaN, infinita, zero,
    ///   negativa ou dentro de `tol::VAZAO` de zero (`tol::nulo_vazao`);
    /// - `EntradaInvalida(ForaDaFaixa(Vazao))` se o resultado estourar `f64`.
    pub fn detalhar(&self, vazao: f64) -> Result<DetalheDoConduto, ErroCivil> {
        exigir_vazao(vazao)?;
        let velocidade = exigir_resultado_finito(vazao / self.secao.area())?;
        let d = self.secao.diametro();
        match self.formula {
            Formula::Manning { n } => {
                let perda = n * n * velocidade * velocidade * self.comprimento
                    / self.secao.raio_hidraulico().powf(QUATRO_TERCOS);
                Ok(DetalheDoConduto {
                    perda: exigir_resultado_finito(perda)?,
                    velocidade,
                    reynolds: None,
                    fator_atrito: None,
                    aviso: None,
                })
            }
            Formula::DarcyWeisbach {
                rugosidade_m,
                viscosidade,
            } => {
                let reynolds = exigir_resultado_finito(velocidade * d / viscosidade)?;
                let (fator, aviso) = fator_de_atrito(reynolds, rugosidade_m, d);
                let perda =
                    fator * (self.comprimento / d) * velocidade * velocidade / (2.0 * GRAVIDADE);
                Ok(DetalheDoConduto {
                    perda: exigir_resultado_finito(perda)?,
                    velocidade,
                    reynolds: Some(reynolds),
                    fator_atrito: Some(fator),
                    aviso,
                })
            }
        }
    }
}

/// Fator de atrito de Darcy e aviso, dado Reynolds, rugosidade absoluta e diâmetro.
fn fator_de_atrito(reynolds: f64, rugosidade_m: f64, diametro: f64) -> (f64, Option<Aviso>) {
    if reynolds < REYNOLDS_LAMINAR {
        return (COEF_LAMINAR / reynolds, None);
    }
    let termo =
        rugosidade_m / (SJ_RUGOSIDADE * diametro) + SJ_REYNOLDS / reynolds.powf(SJ_EXPOENTE);
    let log = termo.log10();
    let fator = SJ_QUARTO / (log * log);
    let aviso = (reynolds < REYNOLDS_TURBULENTO).then_some(Aviso::Transicao);
    (fator, aviso)
}

impl PerdaDeCarga for TrechoDeConduto {
    fn perda(&self, vazao: f64) -> Result<f64, ErroCivil> {
        self.detalhar(vazao).map(|d| d.perda)
    }
}

/// Trecho de canal em escoamento uniforme dentro de um circuito: a perda é `S·L`.
///
/// Sem `PartialEq`: contém `f64`.
#[derive(Debug, Clone)]
pub struct TrechoDeCanalUniforme<S: SecaoMolhada> {
    rotulo: String,
    canal: Canal<S>,
    comprimento: f64,
}

impl<S: SecaoMolhada> TrechoDeCanalUniforme<S> {
    /// Cria o trecho.
    ///
    /// # Erros
    /// `EntradaInvalida(NaoFinito/NaoPositivo(Comprimento))` para comprimento NaN, infinito,
    /// zero ou negativo; `Degenerada(SegmentoNulo)` para comprimento dentro de
    /// `tol::COMPRIMENTO` de zero.
    pub fn novo(
        rotulo: impl Into<String>,
        canal: Canal<S>,
        comprimento: f64,
    ) -> Result<Self, ErroCivil> {
        validar_comprimento(comprimento)?;
        Ok(Self {
            rotulo: rotulo.into(),
            canal,
            comprimento,
        })
    }

    /// Rótulo do trecho.
    #[must_use]
    pub fn rotulo(&self) -> &str {
        &self.rotulo
    }

    /// Comprimento, em m.
    #[must_use]
    pub fn comprimento(&self) -> f64 {
        self.comprimento
    }

    /// O canal do trecho.
    #[must_use]
    pub fn canal(&self) -> &Canal<S> {
        &self.canal
    }
}

impl<S: SecaoMolhada + 'static> TrechoDeCanalUniforme<S> {
    /// Guarda a seção numa caixa, para o trecho caber num [`Circuito`] (`Elemento::Canal`).
    #[must_use]
    pub fn em_caixa(self) -> TrechoDeCanalUniforme<Box<dyn SecaoMolhada>> {
        TrechoDeCanalUniforme {
            rotulo: self.rotulo,
            canal: self
                .canal
                .mapear_secao(|s| Box::new(s) as Box<dyn SecaoMolhada>),
            comprimento: self.comprimento,
        }
    }
}

impl<S: SecaoMolhada> PerdaDeCarga for TrechoDeCanalUniforme<S> {
    /// Perda `declividade × comprimento`, mas só se a profundidade normal da vazão existir;
    /// do contrário propaga o erro (`AcimaDaCapacidade`, vazão inválida etc.).
    fn perda(&self, vazao: f64) -> Result<f64, ErroCivil> {
        self.canal.profundidade_normal(vazao)?;
        Ok(self.canal.declividade() * self.comprimento)
    }
}

/// Perda localizada (curva, válvula, grade, entrada, saída): `K·V²/(2g)`, com `V = Q/A`.
///
/// Sem `PartialEq`: contém `f64`.
#[derive(Debug, Clone)]
pub struct PerdaLocalizada {
    rotulo: String,
    k: f64,
    area_referencia: f64,
}

impl PerdaLocalizada {
    /// Cria a perda localizada com coeficiente `k` e área de referência da velocidade, em m².
    ///
    /// # Erros
    /// - `EntradaInvalida(NaoFinito(CoeficienteDePerda))` ou `ForaDaFaixa(CoeficienteDePerda)`
    ///   para `k` NaN, infinito ou negativo (zero é aceito);
    /// - `EntradaInvalida(NaoFinito(Area))` ou `NaoPositivo(Area)` para área NaN, infinita,
    ///   zero, negativa ou dentro de `tol::AREA` de zero.
    pub fn nova(
        rotulo: impl Into<String>,
        k: f64,
        area_referencia: f64,
    ) -> Result<Self, ErroCivil> {
        exigir_nao_negativo(k, Grandeza::CoeficienteDePerda)?;
        exigir_positivo(area_referencia, Grandeza::Area)?;
        if tol::nulo_area(area_referencia) {
            return Err(ErroCivil::EntradaInvalida(Invalida::NaoPositivo(
                Grandeza::Area,
            )));
        }
        Ok(Self {
            rotulo: rotulo.into(),
            k,
            area_referencia,
        })
    }

    /// Rótulo da perda.
    #[must_use]
    pub fn rotulo(&self) -> &str {
        &self.rotulo
    }

    /// Coeficiente `K`.
    #[must_use]
    pub fn k(&self) -> f64 {
        self.k
    }

    /// Área de referência, em m².
    #[must_use]
    pub fn area_referencia(&self) -> f64 {
        self.area_referencia
    }
}

impl PerdaDeCarga for PerdaLocalizada {
    fn perda(&self, vazao: f64) -> Result<f64, ErroCivil> {
        exigir_vazao(vazao)?;
        let v = exigir_resultado_finito(vazao / self.area_referencia)?;
        exigir_resultado_finito(self.k * v * v / (2.0 * GRAVIDADE))
    }
}

/// Tipo de um elemento do circuito, para o relatório.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoDeElemento {
    /// Conduto forçado.
    Conduto,
    /// Trecho de canal em escoamento uniforme.
    Canal,
    /// Perda localizada.
    Localizada,
}

/// Elemento do circuito de adução.
pub enum Elemento {
    /// Conduto forçado.
    Conduto(TrechoDeConduto),
    /// Trecho de canal em escoamento uniforme (seção em caixa; ver
    /// [`TrechoDeCanalUniforme::em_caixa`] e [`Elemento::canal`]).
    Canal(TrechoDeCanalUniforme<Box<dyn SecaoMolhada>>),
    /// Perda localizada.
    Localizada(PerdaLocalizada),
}

impl fmt::Debug for Elemento {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Conduto(c) => f.debug_tuple("Conduto").field(c).finish(),
            Self::Canal(c) => f
                .debug_struct("Canal")
                .field("rotulo", &c.rotulo)
                .field("comprimento", &c.comprimento)
                .finish_non_exhaustive(),
            Self::Localizada(l) => f.debug_tuple("Localizada").field(l).finish(),
        }
    }
}

impl Elemento {
    /// Elemento de canal a partir de um trecho com qualquer seção.
    #[must_use]
    pub fn canal<S: SecaoMolhada + 'static>(trecho: TrechoDeCanalUniforme<S>) -> Self {
        Self::Canal(trecho.em_caixa())
    }

    /// Rótulo do elemento.
    #[must_use]
    pub fn rotulo(&self) -> &str {
        match self {
            Self::Conduto(c) => c.rotulo(),
            Self::Canal(c) => c.rotulo(),
            Self::Localizada(l) => l.rotulo(),
        }
    }

    /// Tipo do elemento.
    #[must_use]
    pub fn tipo(&self) -> TipoDeElemento {
        match self {
            Self::Conduto(_) => TipoDeElemento::Conduto,
            Self::Canal(_) => TipoDeElemento::Canal,
            Self::Localizada(_) => TipoDeElemento::Localizada,
        }
    }

    /// Perda do elemento e o aviso do cálculo, se houver.
    fn avaliar(&self, vazao: f64) -> Result<(f64, Option<Aviso>), ErroCivil> {
        match self {
            Self::Conduto(c) => c.detalhar(vazao).map(|d| (d.perda, d.aviso)),
            Self::Canal(c) => c.perda(vazao).map(|p| (p, None)),
            Self::Localizada(l) => l.perda(vazao).map(|p| (p, None)),
        }
    }
}

impl PerdaDeCarga for Elemento {
    fn perda(&self, vazao: f64) -> Result<f64, ErroCivil> {
        self.avaliar(vazao).map(|(p, _)| p)
    }
}

/// Perda de um elemento no resultado do circuito.
///
/// Sem `PartialEq`: contém `f64`.
#[derive(Debug, Clone)]
pub struct PerdaDoElemento {
    /// Rótulo do elemento.
    pub rotulo: String,
    /// Tipo do elemento.
    pub tipo: TipoDeElemento,
    /// Perda de carga do elemento, em m.
    pub valor: f64,
    /// Aviso do cálculo deste elemento.
    pub aviso: Option<Aviso>,
}

/// Resultado do cálculo do circuito.
///
/// Sem `PartialEq`: contém `f64`.
#[derive(Debug, Clone)]
pub struct ResultadoDoCircuito {
    /// Vazão calculada, em m³/s.
    pub vazao: f64,
    /// Queda bruta, em m.
    pub queda_bruta: f64,
    /// Perda de cada elemento, na ordem do circuito.
    pub perdas: Vec<PerdaDoElemento>,
    /// Perda total, em m (soma das perdas; 0 se o circuito for vazio).
    pub total: f64,
    /// Queda líquida, em m (`queda_bruta - total`); pode ser negativa.
    pub queda_liquida: f64,
    /// Avisos: os de cada elemento, na ordem, e depois [`Aviso::QuedaLiquidaNegativa`] se for
    /// o caso.
    pub avisos: Vec<Aviso>,
}

/// Circuito de adução: elementos em ordem, de montante para jusante.
#[derive(Debug, Default)]
pub struct Circuito {
    elementos: Vec<Elemento>,
}

impl Circuito {
    /// Circuito vazio.
    #[must_use]
    pub fn novo() -> Self {
        Self::default()
    }

    /// Acrescenta um elemento ao fim do circuito.
    pub fn adicionar(&mut self, elemento: Elemento) {
        self.elementos.push(elemento);
    }

    /// Os elementos, na ordem.
    #[must_use]
    pub fn elementos(&self) -> &[Elemento] {
        &self.elementos
    }

    /// Calcula as perdas para a vazão `vazao` (m³/s) e a queda bruta `queda_bruta` (m).
    ///
    /// Queda líquida negativa não é erro: devolve `Ok` com [`Aviso::QuedaLiquidaNegativa`].
    /// Circuito vazio dá perda total 0 (a vazão e a queda bruta são validadas mesmo assim).
    /// Erro em qualquer elemento devolve esse erro, sem resultado parcial.
    ///
    /// # Erros
    /// - `EntradaInvalida(NaoFinito/NaoPositivo(Vazao))` para vazão NaN, infinita, zero,
    ///   negativa ou dentro de `tol::VAZAO` de zero;
    /// - `EntradaInvalida(NaoFinito(Comprimento))` ou `ForaDaFaixa(Comprimento)` para queda
    ///   bruta NaN, infinita ou negativa (zero é aceito);
    /// - o erro do primeiro elemento que falhar.
    pub fn calcular(&self, vazao: f64, queda_bruta: f64) -> Result<ResultadoDoCircuito, ErroCivil> {
        exigir_vazao(vazao)?;
        exigir_nao_negativo(queda_bruta, Grandeza::Comprimento)?;
        let mut perdas = Vec::with_capacity(self.elementos.len());
        let mut avisos = Vec::new();
        let mut total = 0.0;
        for elemento in &self.elementos {
            let (valor, aviso) = elemento.avaliar(vazao)?;
            total += valor;
            avisos.extend(aviso);
            perdas.push(PerdaDoElemento {
                rotulo: elemento.rotulo().to_owned(),
                tipo: elemento.tipo(),
                valor,
                aviso,
            });
        }
        let total = exigir_resultado_finito(total)?;
        let queda_liquida = queda_bruta - total;
        if queda_liquida < 0.0 {
            avisos.push(Aviso::QuedaLiquidaNegativa);
        }
        Ok(ResultadoDoCircuito {
            vazao,
            queda_bruta,
            perdas,
            total,
            queda_liquida,
            avisos,
        })
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::secao::{Retangular, Trapezoidal};
    use std::f64::consts::PI;

    fn rel(a: f64, b: f64, r: f64) -> bool {
        (a - b).abs() <= r * a.abs().max(b.abs())
    }

    fn np(g: Grandeza) -> ErroCivil {
        ErroCivil::EntradaInvalida(Invalida::NaoPositivo(g))
    }
    fn nf(g: Grandeza) -> ErroCivil {
        ErroCivil::EntradaInvalida(Invalida::NaoFinito(g))
    }
    fn fora(g: Grandeza) -> ErroCivil {
        ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(g))
    }

    /// Vazão (m³/s) que dá o Reynolds `re` num conduto de diâmetro `d` com viscosidade `nu`.
    fn vazao_para_reynolds(re: f64, d: f64, nu: f64) -> f64 {
        re * nu / d * CircularPlena::nova(d).unwrap().area()
    }

    fn conduto(d: f64, l: f64, formula: Formula) -> TrechoDeConduto {
        TrechoDeConduto::novo("adutora", CircularPlena::nova(d).unwrap(), l, formula).unwrap()
    }

    #[test]
    fn formula_validacao() {
        assert!(Formula::manning(0.013).is_ok());
        assert_eq!(Formula::manning(0.0).unwrap_err(), np(Grandeza::Rugosidade));
        assert_eq!(
            Formula::manning(-0.01).unwrap_err(),
            np(Grandeza::Rugosidade)
        );
        assert_eq!(
            Formula::manning(f64::NAN).unwrap_err(),
            nf(Grandeza::Rugosidade)
        );
        assert!(Formula::darcy(0.0).is_ok());
        assert!(Formula::darcy(1.0e-4).is_ok());
        assert_eq!(
            Formula::darcy(-1.0e-4).unwrap_err(),
            fora(Grandeza::Rugosidade)
        );
        assert_eq!(
            Formula::darcy(f64::INFINITY).unwrap_err(),
            nf(Grandeza::Rugosidade)
        );
        assert_eq!(
            Formula::darcy_com_viscosidade(1.0e-4, 0.0).unwrap_err(),
            np(Grandeza::Viscosidade)
        );
        assert_eq!(
            Formula::darcy_com_viscosidade(1.0e-4, -1.0).unwrap_err(),
            np(Grandeza::Viscosidade)
        );
        assert_eq!(
            Formula::darcy_com_viscosidade(1.0e-4, f64::NAN).unwrap_err(),
            nf(Grandeza::Viscosidade)
        );
        // A viscosidade padrão entra em `darcy`.
        match Formula::darcy(1.0e-4).unwrap() {
            Formula::DarcyWeisbach { viscosidade, .. } => {
                assert!(rel(viscosidade, VISCOSIDADE_CINEMATICA_AGUA, 1e-15));
            }
            Formula::Manning { .. } => panic!("deveria ser Darcy"),
        }
    }

    #[test]
    fn trecho_de_conduto_valida_entradas() {
        let sec = CircularPlena::nova(0.5).unwrap();
        let f = Formula::manning(0.013).unwrap();
        assert_eq!(
            TrechoDeConduto::novo("a", sec, 0.0, f).unwrap_err(),
            np(Grandeza::Comprimento)
        );
        assert_eq!(
            TrechoDeConduto::novo("a", sec, -5.0, f).unwrap_err(),
            np(Grandeza::Comprimento)
        );
        assert_eq!(
            TrechoDeConduto::novo("a", sec, f64::NAN, f).unwrap_err(),
            nf(Grandeza::Comprimento)
        );
        assert_eq!(
            TrechoDeConduto::novo("a", sec, 5.0e-5, f).unwrap_err(),
            ErroCivil::Degenerada(Degeneracao::SegmentoNulo)
        );
        // Fórmula montada à mão com valor inválido também é recusada.
        let ruim = Formula::Manning { n: -1.0 };
        assert_eq!(
            TrechoDeConduto::novo("a", sec, 10.0, ruim).unwrap_err(),
            np(Grandeza::Rugosidade)
        );
        let t = TrechoDeConduto::novo("trecho 1", sec, 10.0, f).unwrap();
        assert_eq!(t.rotulo(), "trecho 1");
        assert!(rel(t.comprimento(), 10.0, 1e-15));
    }

    #[test]
    fn manning_conduto_cheio_coeficiente_classico() {
        // hf = n² V² L / R^(4/3), V = 4Q/(π D²), R = D/4
        //    = [16 · 4^(4/3) / π²] · n² Q² L / D^(16/3) ≈ 10,2938 · n² Q² L / D^(16/3).
        let (n, q, l, d) = (0.013, 0.3, 500.0, 0.6);
        let t = conduto(d, l, Formula::manning(n).unwrap());
        let coef = 16.0 * 4.0_f64.powf(4.0 / 3.0) / (PI * PI);
        assert!(rel(coef, 10.2938, 1e-4));
        let esperado = coef * n * n * q * q * l / d.powf(16.0 / 3.0);
        let det = t.detalhar(q).unwrap();
        assert!(rel(det.perda, esperado, 1e-12));
        assert!(rel(det.velocidade, q / (PI * 0.36 / 4.0), 1e-12));
        assert!(det.reynolds.is_none() && det.fator_atrito.is_none() && det.aviso.is_none());
        assert!(rel(t.perda(q).unwrap(), esperado, 1e-12));
    }

    #[test]
    fn darcy_laminar_bate_com_hagen_poiseuille() {
        // Re = 1000, D = 0,1 m, ν = 1e-6: V = 0,01 m/s. f = 64/Re = 0,064.
        // Hagen-Poiseuille: hf = 32 ν L V / (g D²).
        let (d, l) = (0.1, 50.0);
        let t = conduto(d, l, Formula::darcy(1.0e-4).unwrap());
        let q = vazao_para_reynolds(1000.0, d, VISCOSIDADE_CINEMATICA_AGUA);
        let det = t.detalhar(q).unwrap();
        assert!(rel(det.reynolds.unwrap(), 1000.0, 1e-12));
        assert!(rel(det.fator_atrito.unwrap(), 0.064, 1e-12));
        assert!(det.aviso.is_none());
        let v = 0.01;
        let hagen = 32.0 * VISCOSIDADE_CINEMATICA_AGUA * l * v / (GRAVIDADE * d * d);
        assert!(rel(det.perda, hagen, 1e-10));
    }

    #[test]
    fn darcy_transicao_usa_swamee_jain_e_avisa() {
        let (d, eps) = (0.1, 1.0e-4);
        let t = conduto(d, 50.0, Formula::darcy(eps).unwrap());
        let nu = VISCOSIDADE_CINEMATICA_AGUA;
        let sj = |re: f64| 0.25 / (eps / (3.7 * d) + 5.74 / re.powf(0.9)).log10().powi(2);
        for re in [2001.0, 3000.0, 3999.0] {
            let det = t.detalhar(vazao_para_reynolds(re, d, nu)).unwrap();
            assert_eq!(det.aviso, Some(Aviso::Transicao), "Re = {re}");
            assert!(rel(det.fator_atrito.unwrap(), sj(re), 1e-9), "Re = {re}");
        }
        // Fora da transição: sem aviso.
        for re in [1999.0, 4001.0, 50_000.0] {
            let det = t.detalhar(vazao_para_reynolds(re, d, nu)).unwrap();
            assert_eq!(det.aviso, None, "Re = {re}");
        }
        // Logo abaixo de 2000 ainda é laminar (64/Re); logo acima, Swamee-Jain.
        let abaixo = t.detalhar(vazao_para_reynolds(1999.0, d, nu)).unwrap();
        assert!(rel(abaixo.fator_atrito.unwrap(), 64.0 / 1999.0, 1e-9));
    }

    /// Colebrook-White resolvido por ponto fixo: 1/√f = -2·log10(ε/(3,7 D) + 2,51/(Re·√f)).
    fn colebrook(re: f64, eps: f64, d: f64) -> f64 {
        let mut f = 0.02_f64;
        for _ in 0..200 {
            let raiz = 1.0 / (-2.0 * (eps / (3.7 * d) + 2.51 / (re * f.sqrt())).log10());
            f = raiz * raiz;
        }
        f
    }

    #[test]
    fn darcy_turbulento_swamee_jain_confere_com_colebrook() {
        // Swamee-Jain é válida para 5000 <= Re <= 1e8 e 1e-6 <= ε/D <= 1e-2. Contra
        // Colebrook o erro chega a ~3% para Re <= 1e4 com ε/D >= 1e-3 e fica abaixo de ~1,3%
        // no resto do domínio. Aqui se confere ε/D = 1e-5 e 1e-4, onde a diferença fica
        // abaixo de 1,5% (o maior valor medido nestes casos é ~1,2%).
        let d = 0.5;
        for re in [5.0e3, 1.0e4, 1.0e5, 1.0e6, 1.0e7] {
            for rugosidade_relativa in [1.0e-5, 1.0e-4] {
                let eps = rugosidade_relativa * d;
                let t = conduto(d, 100.0, Formula::darcy(eps).unwrap());
                let q = vazao_para_reynolds(re, d, VISCOSIDADE_CINEMATICA_AGUA);
                let det = t.detalhar(q).unwrap();
                let f_sj = det.fator_atrito.unwrap();
                let f_cb = colebrook(re, eps, d);
                let diferenca = (f_sj - f_cb).abs() / f_cb;
                assert!(
                    diferenca < 0.015,
                    "Re = {re}, ε/D = {rugosidade_relativa}: {diferenca}"
                );
                // A perda segue a fórmula de Darcy com o fator achado.
                let v = det.velocidade;
                assert!(rel(
                    det.perda,
                    f_sj * (100.0 / d) * v * v / (2.0 * GRAVIDADE),
                    1e-12
                ));
            }
        }
        // Parede lisa (ε = 0) também funciona.
        let liso = conduto(d, 100.0, Formula::darcy(0.0).unwrap());
        let det = liso
            .detalhar(vazao_para_reynolds(1.0e5, d, VISCOSIDADE_CINEMATICA_AGUA))
            .unwrap();
        assert!(rel(
            det.fator_atrito.unwrap(),
            colebrook(1.0e5, 0.0, d),
            0.015
        ));
    }

    #[test]
    fn fator_de_atrito_nas_fronteiras_exatas() {
        let (d, eps) = (0.1, 1.0e-4);
        let sj = |re: f64| 0.25 / (eps / (3.7 * d) + 5.74 / re.powf(0.9)).log10().powi(2);
        // Re = 2000 (REYNOLDS_LAMINAR) já é Swamee-Jain, com aviso de transição.
        let (f, aviso) = fator_de_atrito(REYNOLDS_LAMINAR, eps, d);
        assert_eq!(aviso, Some(Aviso::Transicao));
        assert!(rel(f, sj(REYNOLDS_LAMINAR), 1e-12));
        assert!(!rel(f, 64.0 / REYNOLDS_LAMINAR, 1e-3));
        // Re = 4000 (REYNOLDS_TURBULENTO) é turbulento: Swamee-Jain sem aviso.
        let (f, aviso) = fator_de_atrito(REYNOLDS_TURBULENTO, eps, d);
        assert_eq!(aviso, None);
        assert!(rel(f, sj(REYNOLDS_TURBULENTO), 1e-12));
        // Logo abaixo de 2000: laminar, 64/Re, sem aviso.
        let (f, aviso) = fator_de_atrito(1999.9, eps, d);
        assert_eq!(aviso, None);
        assert!(rel(f, 64.0 / 1999.9, 1e-12));
        // Logo abaixo de 4000: ainda transição.
        assert_eq!(fator_de_atrito(3999.9, eps, d).1, Some(Aviso::Transicao));
    }

    #[test]
    fn rugosidade_relativa_maxima_do_diagrama_de_moody() {
        assert!(rel(RUGOSIDADE_RELATIVA_MAXIMA, 0.05, 1e-15));
        let sec = CircularPlena::nova(1.0).unwrap();
        // ε/D = 0,05 exato (ε = 0,05 m, D = 1 m): aceito.
        let no_limite = Formula::darcy(0.05).unwrap();
        assert!(TrechoDeConduto::novo("a", sec, 10.0, no_limite).is_ok());
        // Acima do limite: recusado.
        let acima = Formula::darcy(0.0501).unwrap();
        assert_eq!(
            TrechoDeConduto::novo("a", sec, 10.0, acima).unwrap_err(),
            fora(Grandeza::Rugosidade)
        );
        // A razão depende do diâmetro: a mesma rugosidade absoluta num tubo menor passa do
        // limite (0,01 m em D = 0,1 m dá 0,1), e num tubo maior cabe.
        let eps = Formula::darcy(0.01).unwrap();
        let pequeno = CircularPlena::nova(0.1).unwrap();
        assert_eq!(
            TrechoDeConduto::novo("a", pequeno, 10.0, eps).unwrap_err(),
            fora(Grandeza::Rugosidade)
        );
        assert!(TrechoDeConduto::novo("a", sec, 10.0, eps).is_ok());
        // Manning não tem rugosidade relativa: a regra não vale.
        let m = Formula::manning(0.013).unwrap();
        assert!(TrechoDeConduto::novo("a", pequeno, 10.0, m).is_ok());
    }

    #[test]
    fn viscosidade_informada_muda_o_reynolds() {
        let d = 0.3;
        let q = 0.1;
        let a = conduto(d, 100.0, Formula::darcy(1.0e-4).unwrap())
            .detalhar(q)
            .unwrap();
        let b = conduto(
            d,
            100.0,
            Formula::darcy_com_viscosidade(1.0e-4, 2.0e-6).unwrap(),
        )
        .detalhar(q)
        .unwrap();
        assert!(rel(a.reynolds.unwrap(), 2.0 * b.reynolds.unwrap(), 1e-12));
    }

    #[test]
    fn manning_e_darcy_no_mesmo_conduto_dao_perdas_positivas_e_diferentes() {
        let (d, l, q) = (0.6, 800.0, 0.4);
        let m = conduto(d, l, Formula::manning(0.013).unwrap())
            .perda(q)
            .unwrap();
        let dw = conduto(d, l, Formula::darcy(1.0e-4).unwrap())
            .perda(q)
            .unwrap();
        assert!(m > 0.0 && dw > 0.0);
        assert!(!rel(m, dw, 1e-3));
        // Mesma ordem de grandeza (nenhuma é absurda perto da outra).
        assert!(m / dw > 0.2 && m / dw < 5.0);
    }

    #[test]
    fn conduto_vazao_invalida_e_estouro() {
        let t = conduto(0.5, 100.0, Formula::manning(0.013).unwrap());
        assert_eq!(t.perda(0.0).unwrap_err(), np(Grandeza::Vazao));
        assert_eq!(t.perda(-1.0).unwrap_err(), np(Grandeza::Vazao));
        assert_eq!(t.perda(f64::NAN).unwrap_err(), nf(Grandeza::Vazao));
        assert_eq!(t.perda(f64::INFINITY).unwrap_err(), nf(Grandeza::Vazao));
        assert_eq!(t.perda(1.0e200).unwrap_err(), fora(Grandeza::Vazao));
        let d = conduto(0.5, 100.0, Formula::darcy(1.0e-4).unwrap());
        assert_eq!(d.perda(1.0e200).unwrap_err(), fora(Grandeza::Vazao));
        // Vazão positiva dentro de tol::VAZAO (1e-6) de zero vale como nula.
        assert_eq!(d.perda(1.0e-12).unwrap_err(), np(Grandeza::Vazao));
        assert_eq!(d.perda(5.0e-7).unwrap_err(), np(Grandeza::Vazao));
        assert_eq!(t.perda(5.0e-7).unwrap_err(), np(Grandeza::Vazao));
        assert_eq!(t.perda(tol::VAZAO).unwrap_err(), np(Grandeza::Vazao));
        // Logo acima da tolerância: laminar, sem erro.
        assert!(d.perda(2.0e-6).unwrap() >= 0.0);
    }

    #[test]
    fn perda_localizada() {
        // K = 0,5, A = 0,5 m², Q = 2 m³/s: V = 4 m/s, hf = 0,5 · 16 / (2 g).
        let p = PerdaLocalizada::nova("entrada", 0.5, 0.5).unwrap();
        assert!(rel(
            p.perda(2.0).unwrap(),
            0.5 * 16.0 / (2.0 * GRAVIDADE),
            1e-12
        ));
        assert_eq!(p.rotulo(), "entrada");
        assert!(rel(p.k(), 0.5, 1e-15));
        assert!(rel(p.area_referencia(), 0.5, 1e-15));
        // K = 0 é válido e dá perda nula.
        let zero = PerdaLocalizada::nova("sem perda", 0.0, 0.5).unwrap();
        assert!(zero.perda(2.0).unwrap().abs() < 1e-15);
        assert_eq!(p.perda(0.0).unwrap_err(), np(Grandeza::Vazao));
        assert_eq!(p.perda(5.0e-7).unwrap_err(), np(Grandeza::Vazao));
        assert!(p.perda(2.0e-6).is_ok());
        assert_eq!(p.perda(f64::NAN).unwrap_err(), nf(Grandeza::Vazao));
        assert_eq!(p.perda(1.0e200).unwrap_err(), fora(Grandeza::Vazao));
    }

    #[test]
    fn perda_localizada_valida_entradas() {
        assert_eq!(
            PerdaLocalizada::nova("x", -0.1, 0.5).unwrap_err(),
            fora(Grandeza::CoeficienteDePerda)
        );
        assert_eq!(
            PerdaLocalizada::nova("x", f64::NAN, 0.5).unwrap_err(),
            nf(Grandeza::CoeficienteDePerda)
        );
        assert_eq!(
            PerdaLocalizada::nova("x", 0.5, 0.0).unwrap_err(),
            np(Grandeza::Area)
        );
        assert_eq!(
            PerdaLocalizada::nova("x", 0.5, -1.0).unwrap_err(),
            np(Grandeza::Area)
        );
        assert_eq!(
            PerdaLocalizada::nova("x", 0.5, 5.0e-7).unwrap_err(),
            np(Grandeza::Area)
        );
        assert_eq!(
            PerdaLocalizada::nova("x", 0.5, f64::INFINITY).unwrap_err(),
            nf(Grandeza::Area)
        );
    }

    fn canal_de_desvio() -> TrechoDeCanalUniforme<Trapezoidal> {
        let canal =
            Canal::novo(Trapezoidal::nova(4.0, 1.5, 1.5, 3.0).unwrap(), 0.03, 0.002).unwrap();
        TrechoDeCanalUniforme::novo("canal", canal, 250.0).unwrap()
    }

    #[test]
    fn canal_uniforme_perda_e_declividade_vezes_comprimento() {
        let t = canal_de_desvio();
        assert!(rel(t.perda(10.0).unwrap(), 0.002 * 250.0, 1e-12));
        assert_eq!(t.rotulo(), "canal");
        assert!(rel(t.comprimento(), 250.0, 1e-15));
        assert!(rel(t.canal().declividade(), 0.002, 1e-15));
    }

    #[test]
    fn canal_uniforme_propaga_erro_da_normal() {
        let t = canal_de_desvio();
        assert_eq!(t.perda(1.0e6).unwrap_err(), ErroCivil::AcimaDaCapacidade);
        assert_eq!(t.perda(0.0).unwrap_err(), np(Grandeza::Vazao));
        assert_eq!(t.perda(f64::NAN).unwrap_err(), nf(Grandeza::Vazao));
    }

    #[test]
    fn canal_uniforme_valida_comprimento() {
        let canal = Canal::novo(Retangular::nova(2.0, 1.0).unwrap(), 0.02, 0.001).unwrap();
        assert_eq!(
            TrechoDeCanalUniforme::novo("c", canal, 0.0).unwrap_err(),
            np(Grandeza::Comprimento)
        );
        assert_eq!(
            TrechoDeCanalUniforme::novo("c", canal, f64::NAN).unwrap_err(),
            nf(Grandeza::Comprimento)
        );
        assert_eq!(
            TrechoDeCanalUniforme::novo("c", canal, 5.0e-5).unwrap_err(),
            ErroCivil::Degenerada(Degeneracao::SegmentoNulo)
        );
    }

    #[test]
    fn aviso_tem_texto_distinto() {
        let a = Aviso::Transicao.to_string();
        let b = Aviso::QuedaLiquidaNegativa.to_string();
        assert!(!a.is_empty() && !b.is_empty() && a != b);
    }

    fn circuito_completo() -> Circuito {
        let mut c = Circuito::novo();
        c.adicionar(Elemento::Localizada(
            PerdaLocalizada::nova("grade", 0.3, 2.0).unwrap(),
        ));
        c.adicionar(Elemento::canal(canal_de_desvio()));
        c.adicionar(Elemento::Conduto(conduto(
            0.8,
            600.0,
            Formula::manning(0.012).unwrap(),
        )));
        c.adicionar(Elemento::Localizada(
            PerdaLocalizada::nova("curva", 0.2, 0.5).unwrap(),
        ));
        c
    }

    #[test]
    fn circuito_vazio() {
        let r = Circuito::novo().calcular(2.0, 30.0).unwrap();
        assert!(r.total.abs() < 1e-15);
        assert!(r.perdas.is_empty() && r.avisos.is_empty());
        assert!(rel(r.queda_liquida, 30.0, 1e-15));
        assert!(Circuito::novo().elementos().is_empty());
    }

    #[test]
    fn queda_liquida_exatamente_zero_nao_avisa() {
        // Circuito vazio: total 0 e queda bruta 0 dão queda líquida exatamente 0, sem aviso.
        let r = Circuito::novo().calcular(1.0, 0.0).unwrap();
        assert!(r.queda_liquida.abs() < 1e-15);
        assert!(r.avisos.is_empty());
        // Perda nula num elemento (K = 0) com queda bruta 0: idem.
        let mut c = Circuito::novo();
        c.adicionar(Elemento::Localizada(
            PerdaLocalizada::nova("sem perda", 0.0, 0.5).unwrap(),
        ));
        let r = c.calcular(1.0, 0.0).unwrap();
        assert!(r.queda_liquida.abs() < 1e-15);
        assert!(r.avisos.is_empty());
    }

    #[test]
    fn circuito_de_um_elemento() {
        let mut c = Circuito::novo();
        c.adicionar(Elemento::Conduto(conduto(
            0.8,
            600.0,
            Formula::manning(0.012).unwrap(),
        )));
        let q = 1.2;
        let r = c.calcular(q, 20.0).unwrap();
        assert_eq!(r.perdas.len(), 1);
        assert_eq!(r.perdas[0].rotulo, "adutora");
        assert_eq!(r.perdas[0].tipo, TipoDeElemento::Conduto);
        let unica = conduto(0.8, 600.0, Formula::manning(0.012).unwrap())
            .perda(q)
            .unwrap();
        assert!(rel(r.perdas[0].valor, unica, 1e-12));
        assert!(rel(r.total, unica, 1e-12));
        assert!(rel(r.queda_liquida, 20.0 - unica, 1e-12));
        assert!(r.avisos.is_empty());
        assert!(rel(r.vazao, q, 1e-15) && rel(r.queda_bruta, 20.0, 1e-15));
    }

    #[test]
    fn circuito_de_varios_elementos_soma_as_perdas() {
        let c = circuito_completo();
        let q = 2.5;
        let r = c.calcular(q, 40.0).unwrap();
        assert_eq!(r.perdas.len(), 4);
        let rotulos: Vec<&str> = r.perdas.iter().map(|p| p.rotulo.as_str()).collect();
        assert_eq!(rotulos, ["grade", "canal", "adutora", "curva"]);
        let tipos: Vec<TipoDeElemento> = r.perdas.iter().map(|p| p.tipo).collect();
        assert_eq!(
            tipos,
            [
                TipoDeElemento::Localizada,
                TipoDeElemento::Canal,
                TipoDeElemento::Conduto,
                TipoDeElemento::Localizada
            ]
        );
        let soma: f64 = r.perdas.iter().map(|p| p.valor).sum();
        assert!(rel(r.total, soma, 1e-12));
        assert!(rel(r.queda_liquida, 40.0 - soma, 1e-12));
        assert!(r.perdas.iter().all(|p| p.valor > 0.0));
        // Cada perda confere com a do elemento isolado (e com a conta à mão do canal).
        for (p, e) in r.perdas.iter().zip(c.elementos()) {
            assert!(rel(p.valor, e.perda(q).unwrap(), 1e-12));
        }
        assert!(rel(r.perdas[1].valor, 0.5, 1e-12));
        assert!(r.avisos.is_empty());
    }

    #[test]
    fn circuito_queda_liquida_negativa_e_aviso_nao_erro() {
        let c = circuito_completo();
        let r = c.calcular(2.5, 0.1).unwrap();
        assert!(r.queda_liquida < 0.0);
        assert_eq!(r.avisos, [Aviso::QuedaLiquidaNegativa]);
        assert!(rel(r.queda_liquida, 0.1 - r.total, 1e-12));
    }

    #[test]
    fn circuito_repassa_aviso_de_transicao_do_elemento() {
        let d = 0.1;
        let mut c = Circuito::novo();
        c.adicionar(Elemento::Conduto(conduto(
            d,
            50.0,
            Formula::darcy(1.0e-4).unwrap(),
        )));
        let q = vazao_para_reynolds(3000.0, d, VISCOSIDADE_CINEMATICA_AGUA);
        let r = c.calcular(q, 10.0).unwrap();
        assert_eq!(r.avisos, [Aviso::Transicao]);
        assert_eq!(r.perdas[0].aviso, Some(Aviso::Transicao));
    }

    #[test]
    fn circuito_erro_num_elemento_nao_devolve_resultado_parcial() {
        let c = circuito_completo();
        // Vazão acima da capacidade do canal (2º elemento).
        assert_eq!(
            c.calcular(1.0e6, 40.0).unwrap_err(),
            ErroCivil::AcimaDaCapacidade
        );
        assert_eq!(c.calcular(0.0, 40.0).unwrap_err(), np(Grandeza::Vazao));
        assert_eq!(c.calcular(5.0e-7, 40.0).unwrap_err(), np(Grandeza::Vazao));
        assert_eq!(c.calcular(f64::NAN, 40.0).unwrap_err(), nf(Grandeza::Vazao));
        assert_eq!(
            c.calcular(2.0, f64::NAN).unwrap_err(),
            nf(Grandeza::Comprimento)
        );
        assert_eq!(
            c.calcular(2.0, -1.0).unwrap_err(),
            fora(Grandeza::Comprimento)
        );
        assert_eq!(
            c.calcular(2.0, f64::INFINITY).unwrap_err(),
            nf(Grandeza::Comprimento)
        );
        // Queda bruta zero é aceita (e dá aviso de queda negativa).
        assert_eq!(
            c.calcular(2.0, 0.0).unwrap().avisos,
            [Aviso::QuedaLiquidaNegativa]
        );
    }

    #[test]
    fn debug_do_elemento_nao_exige_debug_da_secao() {
        let e = Elemento::canal(canal_de_desvio());
        let texto = format!("{e:?}");
        assert!(texto.contains("Canal") && texto.contains("canal"));
        assert_eq!(e.rotulo(), "canal");
        assert_eq!(e.tipo(), TipoDeElemento::Canal);
    }
}

//! Canal de superfície livre em escoamento uniforme (Manning): vazão, profundidade normal,
//! profundidade crítica, número de Froude e energia específica.
//!
//! No MVP o nível d'água é a profundidade normal (decisão Q8): sem remanso. Por isso a
//! declividade precisa ser positiva (fundo descendo para jusante); em declive nulo ou adverso
//! não existe profundidade normal e o canal nem é criado.
//!
//! As profundidades são achadas por bisseção em `[0, altura_maxima]`, com parada quando a
//! largura do intervalo cai a `tol::RELATIVA_HIDRAULICA` vezes a altura máxima, e limite de
//! [`MAX_ITERACOES`].

use crate::entrada::{exigir_altura_maxima, exigir_finito, exigir_positivo, exigir_vazao};
use crate::secao::SecaoMolhada;
use civil_base::constantes::GRAVIDADE;
use civil_base::{Degeneracao, ErroCivil, Grandeza, Invalida, tol};

/// Limite de iterações da bisseção.
pub const MAX_ITERACOES: u32 = 200;

/// Faixa, em torno de Froude igual a 1, em que o regime é classificado como crítico:
/// `|Fr - 1| <= FAIXA_CRITICA`.
pub const FAIXA_CRITICA: f64 = 0.01;

/// Expoente de 2/3 do raio hidráulico na fórmula de Manning.
const DOIS_TERCOS: f64 = 2.0 / 3.0;

/// Regime de escoamento, pelo número de Froude.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Regime {
    /// Froude menor que 1 (fora da [`FAIXA_CRITICA`]): escoamento lento.
    Subcritico,
    /// Froude dentro de [`FAIXA_CRITICA`] de 1.
    Critico,
    /// Froude maior que 1 (fora da [`FAIXA_CRITICA`]): escoamento rápido.
    Supercritico,
}

impl Regime {
    /// Classifica um número de Froude.
    #[must_use]
    pub fn de_froude(froude: f64) -> Self {
        if (froude - 1.0).abs() <= FAIXA_CRITICA {
            Self::Critico
        } else if froude < 1.0 {
            Self::Subcritico
        } else {
            Self::Supercritico
        }
    }
}

/// Resumo do escoamento uniforme de uma vazão num canal.
///
/// Sem `PartialEq`: contém `f64`.
#[derive(Debug, Clone, Copy)]
pub struct EstadoDoCanal {
    /// Vazão, em m³/s.
    pub vazao: f64,
    /// Profundidade normal, em m.
    pub profundidade_normal: f64,
    /// Profundidade crítica, em m; `None` se não couber na seção (acima da altura máxima).
    pub profundidade_critica: Option<f64>,
    /// Área molhada na profundidade normal, em m².
    pub area: f64,
    /// Velocidade média na profundidade normal, em m/s.
    pub velocidade: f64,
    /// Número de Froude na profundidade normal (profundidade hidráulica `A/T`).
    pub froude: f64,
    /// Energia específica na profundidade normal, em m (`y + V²/2g`).
    pub energia_especifica: f64,
    /// Folga até a altura máxima, em m (`altura_maxima - profundidade_normal`).
    pub folga: f64,
    /// Regime pelo número de Froude.
    pub regime: Regime,
}

/// Canal de seção `S`, rugosidade de Manning `n` e declividade de fundo constantes.
///
/// Sem `PartialEq`: contém `f64`.
#[derive(Debug, Clone, Copy)]
pub struct Canal<S: SecaoMolhada> {
    secao: S,
    n_manning: f64,
    declividade: f64,
}

impl<S: SecaoMolhada> Canal<S> {
    /// Cria o canal.
    ///
    /// # Erros
    /// - `EntradaInvalida(NaoFinito(Rugosidade))` ou `NaoPositivo(Rugosidade)` para `n` NaN,
    ///   infinito, zero ou negativo;
    /// - `EntradaInvalida(NaoFinito(Declividade))` para declividade NaN ou infinita;
    /// - `EntradaInvalida(NaoPositivo(Declividade))` para declividade nula
    ///   (`tol::nulo_declividade`) ou negativa: sem remanso (Q8) não há profundidade normal em
    ///   declive nulo ou adverso.
    pub fn novo(secao: S, n_manning: f64, declividade: f64) -> Result<Self, ErroCivil> {
        exigir_positivo(n_manning, Grandeza::Rugosidade)?;
        exigir_finito(declividade, Grandeza::Declividade)?;
        if tol::nulo_declividade(declividade) || declividade < 0.0 {
            return Err(ErroCivil::EntradaInvalida(Invalida::NaoPositivo(
                Grandeza::Declividade,
            )));
        }
        Ok(Self {
            secao,
            n_manning,
            declividade,
        })
    }

    /// A seção do canal.
    #[must_use]
    pub fn secao(&self) -> &S {
        &self.secao
    }

    /// Rugosidade de Manning.
    #[must_use]
    pub fn n_manning(&self) -> f64 {
        self.n_manning
    }

    /// Declividade de fundo, em m/m.
    #[must_use]
    pub fn declividade(&self) -> f64 {
        self.declividade
    }

    /// Troca a seção, mantendo `n` e a declividade (uso interno).
    pub(crate) fn mapear_secao<T: SecaoMolhada>(self, f: impl FnOnce(S) -> T) -> Canal<T> {
        Canal {
            secao: f(self.secao),
            n_manning: self.n_manning,
            declividade: self.declividade,
        }
    }

    /// Vazão de Manning na profundidade `y`: `(1/n)·A·R^(2/3)·√S`, em m³/s.
    ///
    /// `y` menor ou igual a zero (ou NaN) dá vazão 0. Para `y` acima de `altura_maxima` o
    /// resultado não tem sentido.
    #[must_use]
    pub fn vazao(&self, y: f64) -> f64 {
        if y.is_nan() || y <= 0.0 {
            return 0.0;
        }
        let area = self.secao.area(y);
        match self.secao.raio_hidraulico(y) {
            Some(raio) if area > 0.0 => {
                area * raio.powf(DOIS_TERCOS) * self.declividade.sqrt() / self.n_manning
            }
            _ => 0.0,
        }
    }

    /// Profundidade normal para a vazão `q`, em m.
    ///
    /// # Erros
    /// - `EntradaInvalida(NaoFinito(Vazao))` ou `NaoPositivo(Vazao)` para `q` NaN, infinita,
    ///   zero, negativa ou dentro de `tol::VAZAO` de zero (`tol::nulo_vazao`);
    /// - `EntradaInvalida(NaoFinito(Comprimento))` ou `NaoPositivo(Comprimento)` se a
    ///   `altura_maxima` da seção não for finita ou não for positiva (seção própria
    ///   defeituosa);
    /// - `AcimaDaCapacidade` se a vazão com a seção cheia (`altura_maxima`) for menor que `q`;
    /// - `NaoConvergiu` se a bisseção estourar [`MAX_ITERACOES`].
    pub fn profundidade_normal(&self, q: f64) -> Result<f64, ErroCivil> {
        exigir_vazao(q)?;
        let ymax = self.secao.altura_maxima();
        exigir_altura_maxima(ymax)?;
        let capacidade = self.vazao(ymax);
        if capacidade < q {
            return Err(ErroCivil::AcimaDaCapacidade);
        }
        bisseccao(
            0.0,
            ymax,
            tol::RELATIVA_HIDRAULICA * ymax,
            MAX_ITERACOES,
            |y| self.vazao(y) < q,
        )
    }

    /// Profundidade crítica para a vazão `q`, em m. Não depende de `n` nem da declividade;
    /// ver [`profundidade_critica`].
    ///
    /// # Erros
    /// Os mesmos de [`profundidade_critica`].
    pub fn profundidade_critica(&self, q: f64) -> Result<f64, ErroCivil> {
        profundidade_critica(&self.secao, q)
    }

    /// Velocidade média, em m/s, da vazão `q` na profundidade `y`.
    ///
    /// # Erros
    /// - `EntradaInvalida(NaoFinito/NaoPositivo(Vazao))` para `q` NaN, infinita, zero,
    ///   negativa ou dentro de `tol::VAZAO` de zero;
    /// - `EntradaInvalida(NaoFinito/NaoPositivo(Comprimento))` para `y` NaN, infinita, zero ou
    ///   negativa;
    /// - `EntradaInvalida(ForaDaFaixa(Comprimento))` para `y` acima de `altura_maxima`;
    /// - `Degenerada(SegmentoNulo)` se a área na profundidade `y` não for positiva.
    pub fn velocidade(&self, q: f64, y: f64) -> Result<f64, ErroCivil> {
        let area = validar(&self.secao, q, y)?;
        Ok(q / area)
    }

    /// Número de Froude da vazão `q` na profundidade `y`: `V / √(g·A/T)`.
    ///
    /// # Erros
    /// Os de [`Canal::velocidade`] e `Degenerada(SegmentoNulo)` se a largura superficial não
    /// for positiva.
    pub fn froude(&self, q: f64, y: f64) -> Result<f64, ErroCivil> {
        let area = validar(&self.secao, q, y)?;
        let profundidade = self
            .secao
            .profundidade_hidraulica(y)
            .ok_or(ErroCivil::Degenerada(Degeneracao::SegmentoNulo))?;
        Ok(q / area / (GRAVIDADE * profundidade).sqrt())
    }

    /// Energia específica `y + V²/2g`, em m, da vazão `q` na profundidade `y`.
    ///
    /// # Erros
    /// Os de [`Canal::velocidade`].
    pub fn energia_especifica(&self, q: f64, y: f64) -> Result<f64, ErroCivil> {
        let v = self.velocidade(q, y)?;
        Ok(y + v * v / (2.0 * GRAVIDADE))
    }

    /// Estado do escoamento uniforme da vazão `q`: profundidades normal e crítica, área,
    /// velocidade, Froude, energia específica, folga e regime.
    ///
    /// A profundidade crítica é `None` se não couber na seção.
    ///
    /// # Erros
    /// Os de [`Canal::profundidade_normal`]; erros inesperados da profundidade crítica
    /// (`NaoConvergiu`) também são propagados.
    pub fn estado(&self, q: f64) -> Result<EstadoDoCanal, ErroCivil> {
        let yn = self.profundidade_normal(q)?;
        let yc = critica_opcional(self.profundidade_critica(q))?;
        let area = self.secao.area(yn);
        let velocidade = self.velocidade(q, yn)?;
        let froude = self.froude(q, yn)?;
        let energia_especifica = self.energia_especifica(q, yn)?;
        Ok(EstadoDoCanal {
            vazao: q,
            profundidade_normal: yn,
            profundidade_critica: yc,
            area,
            velocidade,
            froude,
            energia_especifica,
            folga: self.secao.altura_maxima() - yn,
            regime: Regime::de_froude(froude),
        })
    }
}

/// Converte o resultado da profundidade crítica no formato do estado: `AcimaDaCapacidade`
/// (a crítica não cabe na seção) vira `Ok(None)`; os outros erros são repassados; `Ok(y)` vira
/// `Ok(Some(y))`.
fn critica_opcional(resultado: Result<f64, ErroCivil>) -> Result<Option<f64>, ErroCivil> {
    match resultado {
        Ok(y) => Ok(Some(y)),
        Err(ErroCivil::AcimaDaCapacidade) => Ok(None),
        Err(outro) => Err(outro),
    }
}

/// Profundidade crítica da vazão `q` na seção, em m: raiz de `Q²·T/(g·A³) = 1`, por bisseção
/// em `[0, altura_maxima]`.
///
/// Não depende de `n` nem da declividade. Parada e limite de iterações como em
/// [`Canal::profundidade_normal`].
///
/// # Erros
/// - `EntradaInvalida(NaoFinito/NaoPositivo(Vazao))` para `q` NaN, infinita, zero, negativa ou
///   dentro de `tol::VAZAO` de zero (`tol::nulo_vazao`);
/// - `EntradaInvalida(NaoFinito(Comprimento))` ou `NaoPositivo(Comprimento)` se a
///   `altura_maxima` da seção não for finita ou não for positiva (seção própria defeituosa);
/// - `AcimaDaCapacidade` se a profundidade crítica não couber (o escoamento ainda é
///   supercrítico na altura máxima: `Q²·T/(g·A³) > 1` ali);
/// - `NaoConvergiu` se a bisseção estourar [`MAX_ITERACOES`].
pub fn profundidade_critica<S: SecaoMolhada>(secao: &S, q: f64) -> Result<f64, ErroCivil> {
    exigir_vazao(q)?;
    let ymax = secao.altura_maxima();
    exigir_altura_maxima(ymax)?;
    if froude_ao_quadrado(secao, q, ymax) > 1.0 {
        return Err(ErroCivil::AcimaDaCapacidade);
    }
    bisseccao(
        0.0,
        ymax,
        tol::RELATIVA_HIDRAULICA * ymax,
        MAX_ITERACOES,
        |y| froude_ao_quadrado(secao, q, y) > 1.0,
    )
}

/// `Q²·T/(g·A³)`, que é o quadrado de Froude; infinito se a área não for positiva.
fn froude_ao_quadrado<S: SecaoMolhada>(secao: &S, q: f64, y: f64) -> f64 {
    let area = secao.area(y);
    if area > 0.0 {
        q * q * secao.largura_superficial(y) / (GRAVIDADE * area * area * area)
    } else {
        f64::INFINITY
    }
}

/// Valida `q` e `y` para as funções de velocidade, Froude e energia; devolve a área molhada.
fn validar<S: SecaoMolhada>(secao: &S, q: f64, y: f64) -> Result<f64, ErroCivil> {
    exigir_vazao(q)?;
    exigir_positivo(y, Grandeza::Comprimento)?;
    if y > secao.altura_maxima() {
        return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
            Grandeza::Comprimento,
        )));
    }
    let area = secao.area(y);
    if area.is_finite() && area > 0.0 {
        Ok(area)
    } else {
        Err(ErroCivil::Degenerada(Degeneracao::SegmentoNulo))
    }
}

/// Bisseção em `[inferior, superior]`. `raiz_acima(y)` diz se a raiz está acima de `y`.
/// Para quando a largura do intervalo é no máximo `largura_alvo` e devolve o ponto médio.
///
/// Erro `NaoConvergiu` se passar de `max_iteracoes` sem atingir a largura.
pub(crate) fn bisseccao(
    mut inferior: f64,
    mut superior: f64,
    largura_alvo: f64,
    max_iteracoes: u32,
    raiz_acima: impl Fn(f64) -> bool,
) -> Result<f64, ErroCivil> {
    let mut iteracoes = 0_u32;
    while superior - inferior > largura_alvo {
        if iteracoes >= max_iteracoes {
            return Err(ErroCivil::NaoConvergiu { iteracoes });
        }
        let meio = 0.5 * (inferior + superior);
        if raiz_acima(meio) {
            inferior = meio;
        } else {
            superior = meio;
        }
        iteracoes += 1;
    }
    Ok(0.5 * (inferior + superior))
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::secao::{Retangular, Trapezoidal};

    fn rel(a: f64, b: f64, r: f64) -> bool {
        (a - b).abs() <= r * a.abs().max(b.abs())
    }

    fn retangular_largo() -> Canal<Retangular> {
        Canal::novo(Retangular::nova(5.0, 3.0).unwrap(), 0.014, 0.001).unwrap()
    }

    #[test]
    fn faixa_e_limite_publicos() {
        assert!(rel(FAIXA_CRITICA, 0.01, 1e-12));
        assert_eq!(MAX_ITERACOES, 200);
    }

    #[test]
    fn regime_pelas_bordas_da_faixa() {
        assert_eq!(Regime::de_froude(0.5), Regime::Subcritico);
        assert_eq!(Regime::de_froude(0.98), Regime::Subcritico);
        assert_eq!(Regime::de_froude(0.995), Regime::Critico);
        assert_eq!(Regime::de_froude(1.0), Regime::Critico);
        assert_eq!(Regime::de_froude(1.005), Regime::Critico);
        assert_eq!(Regime::de_froude(1.02), Regime::Supercritico);
        assert_eq!(Regime::de_froude(3.0), Regime::Supercritico);
    }

    #[test]
    fn novo_valida_entradas() {
        let s = Retangular::nova(1.0, 1.0).unwrap();
        let np = |g| ErroCivil::EntradaInvalida(Invalida::NaoPositivo(g));
        let nf = |g| ErroCivil::EntradaInvalida(Invalida::NaoFinito(g));
        assert_eq!(
            Canal::novo(s, 0.0, 0.001).unwrap_err(),
            np(Grandeza::Rugosidade)
        );
        assert_eq!(
            Canal::novo(s, -0.01, 0.001).unwrap_err(),
            np(Grandeza::Rugosidade)
        );
        assert_eq!(
            Canal::novo(s, f64::NAN, 0.001).unwrap_err(),
            nf(Grandeza::Rugosidade)
        );
        assert_eq!(
            Canal::novo(s, f64::INFINITY, 0.001).unwrap_err(),
            nf(Grandeza::Rugosidade)
        );
        assert_eq!(
            Canal::novo(s, 0.01, 0.0).unwrap_err(),
            np(Grandeza::Declividade)
        );
        assert_eq!(
            Canal::novo(s, 0.01, 5.0e-8).unwrap_err(),
            np(Grandeza::Declividade)
        );
        assert_eq!(
            Canal::novo(s, 0.01, -0.001).unwrap_err(),
            np(Grandeza::Declividade)
        );
        assert_eq!(
            Canal::novo(s, 0.01, f64::NAN).unwrap_err(),
            nf(Grandeza::Declividade)
        );
        assert_eq!(
            Canal::novo(s, 0.01, f64::INFINITY).unwrap_err(),
            nf(Grandeza::Declividade)
        );
        assert!(Canal::novo(s, 0.01, 2.0e-7).is_ok());
    }

    #[test]
    fn acessores() {
        let c = retangular_largo();
        assert!(rel(c.n_manning(), 0.014, 1e-12));
        assert!(rel(c.declividade(), 0.001, 1e-12));
        assert!(rel(c.secao().largura(), 5.0, 1e-12));
    }

    #[test]
    fn vazao_de_manning_conta_a_mao() {
        // Retangular b = 5, y = 1, n = 0,014, S = 0,001:
        // A = 5; P = 7; R = 5/7; Q = 5 * (5/7)^(2/3) * sqrt(0,001) / 0,014.
        let c = retangular_largo();
        let esperado = 5.0 * (5.0_f64 / 7.0).powf(2.0 / 3.0) * 0.001_f64.sqrt() / 0.014;
        assert!(rel(c.vazao(1.0), esperado, 1e-12));
    }

    #[test]
    fn vazao_em_y_nulo_ou_negativo_ou_nan_e_zero() {
        let c = retangular_largo();
        assert!(c.vazao(0.0).abs() < 1e-15);
        assert!(c.vazao(-1.0).abs() < 1e-15);
        assert!(c.vazao(f64::NAN).abs() < 1e-15);
        // Triangular em y = 0: perímetro nulo, vazão 0 sem NaN.
        let t = Canal::novo(Trapezoidal::nova(0.0, 1.0, 1.0, 1.0).unwrap(), 0.02, 0.01).unwrap();
        assert!(t.vazao(0.0).abs() < 1e-15);
    }

    #[test]
    fn vazao_cresce_com_a_profundidade() {
        let c = Canal::novo(Trapezoidal::nova(2.0, 1.5, 0.5, 4.0).unwrap(), 0.025, 0.002).unwrap();
        let mut anterior = 0.0;
        for k in 1..=40 {
            let q = c.vazao(f64::from(k) * 0.1);
            assert!(q > anterior);
            anterior = q;
        }
    }

    #[test]
    fn normal_ida_e_volta() {
        // A parada é relativa à altura máxima (1e-10 · 4 m): o erro em y é absoluto, então
        // para vazões pequenas o erro relativo em Q é maior. Confere-se o intervalo de parada.
        let c = Canal::novo(Trapezoidal::nova(2.0, 1.5, 0.5, 4.0).unwrap(), 0.025, 0.002).unwrap();
        let largura = 2.0 * tol::RELATIVA_HIDRAULICA * 4.0;
        for q in [0.001, 0.1, 1.0, 5.0, 20.0] {
            let y = c.profundidade_normal(q).unwrap();
            assert!(c.vazao(y - largura) <= q, "q = {q}");
            assert!(c.vazao(y + largura) >= q, "q = {q}");
            assert!(rel(c.vazao(y), q, 1e-6), "q = {q}");
        }
    }

    #[test]
    fn normal_exatamente_na_capacidade() {
        let c = retangular_largo();
        let q = c.vazao(3.0);
        let y = c.profundidade_normal(q).unwrap();
        assert!(rel(y, 3.0, 1e-9));
    }

    #[test]
    fn normal_acima_da_capacidade() {
        let c = retangular_largo();
        let q = c.vazao(3.0) * 1.001;
        assert_eq!(
            c.profundidade_normal(q).unwrap_err(),
            ErroCivil::AcimaDaCapacidade
        );
    }

    #[test]
    fn normal_vazao_invalida() {
        let c = retangular_largo();
        let np = ErroCivil::EntradaInvalida(Invalida::NaoPositivo(Grandeza::Vazao));
        let nf = ErroCivil::EntradaInvalida(Invalida::NaoFinito(Grandeza::Vazao));
        assert_eq!(c.profundidade_normal(0.0).unwrap_err(), np);
        assert_eq!(c.profundidade_normal(-1.0).unwrap_err(), np);
        assert_eq!(c.profundidade_normal(f64::NAN).unwrap_err(), nf);
        assert_eq!(c.profundidade_normal(f64::INFINITY).unwrap_err(), nf);
        assert_eq!(c.profundidade_critica(0.0).unwrap_err(), np);
        assert_eq!(c.profundidade_critica(f64::NAN).unwrap_err(), nf);
    }

    #[test]
    fn vazao_dentro_da_tolerancia_de_zero_e_nao_positiva() {
        // Vazão positiva, mas dentro de tol::VAZAO (1e-6) de zero, vale como nula.
        let c = retangular_largo();
        let np = ErroCivil::EntradaInvalida(Invalida::NaoPositivo(Grandeza::Vazao));
        assert_eq!(c.profundidade_normal(5.0e-7).unwrap_err(), np);
        assert_eq!(c.profundidade_critica(5.0e-7).unwrap_err(), np);
        assert_eq!(c.velocidade(5.0e-7, 1.0).unwrap_err(), np);
        assert_eq!(c.froude(5.0e-7, 1.0).unwrap_err(), np);
        assert_eq!(c.energia_especifica(5.0e-7, 1.0).unwrap_err(), np);
        assert_eq!(c.estado(5.0e-7).unwrap_err(), np);
        // O limite é inclusivo (|q| <= tol::VAZAO é nulo); logo acima, aceita.
        assert_eq!(c.profundidade_normal(tol::VAZAO).unwrap_err(), np);
        assert!(c.profundidade_normal(2.0e-6).is_ok());
        assert!(c.profundidade_critica(2.0e-6).is_ok());
    }

    #[test]
    fn parada_relativa_a_altura_maxima_normal_e_critica() {
        // Seção baixa: altura máxima 0,001 m. A parada é 1e-10 · 0,001 = 1e-13 m (relativa à
        // altura máxima, não ao valor da raiz): o erro absoluto em y fica abaixo de 2e-13.
        let secao = Retangular::nova(1.0, 0.001).unwrap();
        // Crítica exata em yc = 0,0005 m: q = sqrt(g·yc³) ~ 3,5e-5 m³/s (acima de tol::VAZAO).
        let yc_exato = 0.0005_f64;
        let q = (GRAVIDADE * yc_exato.powi(3)).sqrt();
        assert!(q > 10.0 * tol::VAZAO);
        let yc = profundidade_critica(&secao, q).unwrap();
        assert!((yc - yc_exato).abs() <= 2.0e-13, "yc = {yc}");
        // Normal: q = vazão em y = 0,0007 m (~1,2e-4 m³/s, acima de tol::VAZAO).
        let canal = Canal::novo(secao, 0.014, 0.001).unwrap();
        let qn = canal.vazao(0.0007);
        assert!(qn > 10.0 * tol::VAZAO);
        let yn = canal.profundidade_normal(qn).unwrap();
        assert!((yn - 0.0007).abs() <= 2.0e-13, "yn = {yn}");
    }

    #[test]
    fn critica_exatamente_na_altura_maxima() {
        // Retangular b = 1, ymax = 1: yc = (q²/g)^(1/3) = 1 para q = sqrt(g). Q²·T/(g·A³) = 1
        // exatamente na altura máxima: cabe (só passa de 1 dá AcimaDaCapacidade).
        let secao = Retangular::nova(1.0, 1.0).unwrap();
        let yc = profundidade_critica(&secao, GRAVIDADE.sqrt()).unwrap();
        assert!((yc - 1.0).abs() <= 2.0e-10, "yc = {yc}");
        // Um pouco mais de vazão já não cabe.
        assert_eq!(
            profundidade_critica(&secao, GRAVIDADE.sqrt() * 1.001).unwrap_err(),
            ErroCivil::AcimaDaCapacidade
        );
    }

    #[test]
    fn critica_opcional_converte_so_acima_da_capacidade() {
        assert_eq!(critica_opcional(Ok(0.7)), Ok(Some(0.7)));
        assert_eq!(
            critica_opcional(Err(ErroCivil::AcimaDaCapacidade)),
            Ok(None)
        );
        assert_eq!(
            critica_opcional(Err(ErroCivil::NaoConvergiu { iteracoes: 200 })),
            Err(ErroCivil::NaoConvergiu { iteracoes: 200 })
        );
        assert_eq!(
            critica_opcional(Err(ErroCivil::ForaDoAlcance)),
            Err(ErroCivil::ForaDoAlcance)
        );
    }

    /// Seção de teste que devolve a altura máxima dada (pode ser infinita, NaN, zero...).
    #[derive(Debug)]
    struct ComAltura(f64);
    impl SecaoMolhada for ComAltura {
        fn area(&self, y: f64) -> f64 {
            y
        }
        fn perimetro(&self, _y: f64) -> f64 {
            1.0
        }
        fn largura_superficial(&self, _y: f64) -> f64 {
            1.0
        }
        fn altura_maxima(&self) -> f64 {
            self.0
        }
    }

    #[test]
    fn altura_maxima_invalida_da_secao_e_recusada() {
        let nf = ErroCivil::EntradaInvalida(Invalida::NaoFinito(Grandeza::Comprimento));
        let np = ErroCivil::EntradaInvalida(Invalida::NaoPositivo(Grandeza::Comprimento));
        for (altura, esperado) in [
            (f64::INFINITY, nf),
            (f64::NEG_INFINITY, nf),
            (f64::NAN, nf),
            (0.0, np),
            (-1.0, np),
        ] {
            let c = Canal::novo(ComAltura(altura), 0.01, 0.001).unwrap();
            assert_eq!(c.profundidade_normal(1.0).unwrap_err(), esperado);
            assert_eq!(c.profundidade_critica(1.0).unwrap_err(), esperado);
            assert_eq!(c.estado(1.0).unwrap_err(), esperado);
            assert_eq!(
                profundidade_critica(&ComAltura(altura), 1.0).unwrap_err(),
                esperado
            );
        }
        // Com altura válida a mesma seção funciona.
        let ok = Canal::novo(ComAltura(2.0), 0.01, 0.001).unwrap();
        assert!(ok.profundidade_normal(1.0).is_ok());
    }

    #[test]
    fn bisseccao_estoura_o_limite_de_iteracoes() {
        // Raiz em 0,3 de [0, 1] com alvo de 1e-12 não cabe em 5 iterações.
        let r = bisseccao(0.0, 1.0, 1.0e-12, 5, |y| y < 0.3);
        assert_eq!(r.unwrap_err(), ErroCivil::NaoConvergiu { iteracoes: 5 });
        // Com folga, converge e acha a raiz.
        let y = bisseccao(0.0, 1.0, 1.0e-12, 200, |y| y < 0.3).unwrap();
        assert!((y - 0.3).abs() < 1.0e-11);
    }

    #[derive(Debug)]
    struct Esquisita {
        area: f64,
        perimetro: f64,
    }
    impl SecaoMolhada for Esquisita {
        fn area(&self, _y: f64) -> f64 {
            self.area
        }
        fn perimetro(&self, _y: f64) -> f64 {
            self.perimetro
        }
        fn largura_superficial(&self, _y: f64) -> f64 {
            1.0
        }
        fn altura_maxima(&self) -> f64 {
            1.0
        }
    }

    #[test]
    fn secao_com_area_nan_nao_tem_capacidade() {
        let c = Canal::novo(
            Esquisita {
                area: f64::NAN,
                perimetro: 1.0,
            },
            0.01,
            0.001,
        )
        .unwrap();
        assert_eq!(
            c.profundidade_normal(1.0).unwrap_err(),
            ErroCivil::AcimaDaCapacidade
        );
    }

    #[test]
    fn froude_velocidade_energia_validam_entradas() {
        let c = retangular_largo();
        assert!(c.froude(0.0, 1.0).is_err());
        assert!(c.froude(f64::NAN, 1.0).is_err());
        assert!(c.froude(1.0, 0.0).is_err());
        assert!(c.froude(1.0, -1.0).is_err());
        assert!(c.froude(1.0, f64::NAN).is_err());
        assert_eq!(
            c.froude(1.0, 3.5).unwrap_err(),
            ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(Grandeza::Comprimento))
        );
        assert!(c.velocidade(1.0, 0.0).is_err());
        assert!(c.energia_especifica(1.0, -2.0).is_err());
    }

    #[test]
    fn velocidade_froude_energia_retangular_a_mao() {
        // b = 5, y = 1, q = 10: A = 5, V = 2, D = 1; Fr = 2 / sqrt(g); E = 1 + 4 / (2 g).
        let c = retangular_largo();
        assert!(rel(c.velocidade(10.0, 1.0).unwrap(), 2.0, 1e-12));
        assert!(rel(
            c.froude(10.0, 1.0).unwrap(),
            2.0 / GRAVIDADE.sqrt(),
            1e-12
        ));
        assert!(rel(
            c.energia_especifica(10.0, 1.0).unwrap(),
            1.0 + 4.0 / (2.0 * GRAVIDADE),
            1e-12
        ));
    }

    #[test]
    fn estado_completo() {
        let c = retangular_largo();
        let q = 8.0;
        let e = c.estado(q).unwrap();
        assert!(rel(c.vazao(e.profundidade_normal), q, 1e-8));
        let yc = e.profundidade_critica.unwrap();
        assert!(rel(yc, (q * q / (GRAVIDADE * 25.0)).powf(1.0 / 3.0), 1e-8));
        assert!(rel(e.area, 5.0 * e.profundidade_normal, 1e-12));
        assert!(rel(e.velocidade, q / e.area, 1e-12));
        assert!(rel(e.folga, 3.0 - e.profundidade_normal, 1e-12));
        assert!(rel(
            e.froude,
            c.froude(q, e.profundidade_normal).unwrap(),
            1e-12
        ));
        assert!(rel(
            e.energia_especifica,
            c.energia_especifica(q, e.profundidade_normal).unwrap(),
            1e-12
        ));
        assert!(rel(e.vazao, q, 0.0));
        assert_eq!(e.regime, Regime::de_froude(e.froude));
        // Declive fraco e rugosidade alta: escoamento lento.
        assert_eq!(e.regime, Regime::Subcritico);
    }

    #[test]
    fn estado_supercritico_e_critico() {
        // Declive forte: supercrítico (yn < yc).
        let c = Canal::novo(Retangular::nova(5.0, 3.0).unwrap(), 0.012, 0.05).unwrap();
        let e = c.estado(8.0).unwrap();
        assert_eq!(e.regime, Regime::Supercritico);
        assert!(e.profundidade_normal < e.profundidade_critica.unwrap());
        // Declividade crítica: dá Froude 1 em yn = yc. Para a retangular, Sc = n² g yc / R^(4/3);
        // aqui só se confere que um canal com a declividade crítica cai na faixa crítica.
        let q = 8.0;
        let yc = (q * q / (GRAVIDADE * 25.0)).powf(1.0 / 3.0);
        let raio = 5.0 * yc / (5.0 + 2.0 * yc);
        let n = 0.014;
        // Q = A R^(2/3) sqrt(S) / n, com yn = yc: S = (Q n / (A R^(2/3)))².
        let sc = (q * n / (5.0 * yc * raio.powf(2.0 / 3.0))).powi(2);
        let cc = Canal::novo(Retangular::nova(5.0, 3.0).unwrap(), n, sc).unwrap();
        let ec = cc.estado(q).unwrap();
        assert_eq!(ec.regime, Regime::Critico);
        assert!(rel(ec.froude, 1.0, 1e-6));
    }

    #[test]
    fn estado_sem_critica_quando_nao_cabe() {
        // Declive forte numa seção baixa: a normal cabe (supercrítico), mas a crítica fica
        // acima da altura máxima. Retangular b = 1, altura 0,6: a crítica passa de 0,6 quando
        // q > sqrt(g) * 0,6^1,5 ~ 1,455; a capacidade (n = 0,012, S = 0,1) é ~6,65.
        let c = Canal::novo(Retangular::nova(1.0, 0.6).unwrap(), 0.012, 0.1).unwrap();
        let q = 3.0;
        assert!(q > GRAVIDADE.sqrt() * 0.6_f64.powf(1.5));
        let e = c.estado(q).unwrap();
        assert!(e.profundidade_critica.is_none());
        assert_eq!(e.regime, Regime::Supercritico);
        assert_eq!(
            c.profundidade_critica(q).unwrap_err(),
            ErroCivil::AcimaDaCapacidade
        );
    }

    #[test]
    fn estado_propaga_erro_da_normal() {
        let c = retangular_largo();
        assert_eq!(c.estado(1.0e6).unwrap_err(), ErroCivil::AcimaDaCapacidade);
        assert!(c.estado(0.0).is_err());
    }
}

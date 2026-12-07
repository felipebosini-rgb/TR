//! Seções molhadas: a trait [`SecaoMolhada`] e as formas trapezoidal, retangular e circular
//! plena.
//!
//! `y` é a profundidade, em metros, a partir do fundo. Os métodos de [`SecaoMolhada`] só têm
//! sentido para `y` em `[0, altura_maxima]`; fora disso o resultado não tem significado e o
//! solver desta crate nunca chama a seção fora desse intervalo.
//!
//! **Fora do escopo**: seção circular parcialmente cheia e seção poligonal. Nelas a vazão
//! deixa de crescer sempre com `y` (a circular atinge um máximo antes de encher), e a
//! bisseção da profundidade normal poderia achar uma raiz errada. O conduto circular
//! funcionando cheio é [`CircularPlena`], que não implementa [`SecaoMolhada`].

use crate::entrada::{exigir_nao_negativo, exigir_positivo};
use civil_base::{Degeneracao, ErroCivil, Grandeza, Invalida, tol};
use std::f64::consts::PI;

/// Seção transversal de um canal de superfície livre, em função da profundidade `y`.
///
/// As quatro funções obrigatórias devem ser contínuas e crescentes com `y` em
/// `[0, altura_maxima]`. Fora desse intervalo o resultado não tem sentido.
pub trait SecaoMolhada {
    /// Área molhada, em m², na profundidade `y`.
    fn area(&self, y: f64) -> f64;
    /// Perímetro molhado, em m, na profundidade `y`.
    fn perimetro(&self, y: f64) -> f64;
    /// Largura da superfície livre, em m, na profundidade `y`.
    fn largura_superficial(&self, y: f64) -> f64;
    /// Maior profundidade, em m, até onde a seção é válida (primeira berma ou borda).
    fn altura_maxima(&self) -> f64;

    /// Raio hidráulico `A/P`, em m. `None` se o perímetro não for positivo e finito.
    fn raio_hidraulico(&self, y: f64) -> Option<f64> {
        let p = self.perimetro(y);
        if p.is_finite() && p > 0.0 {
            Some(self.area(y) / p)
        } else {
            None
        }
    }

    /// Profundidade hidráulica `A/T`, em m. `None` se a largura superficial não for positiva
    /// e finita.
    fn profundidade_hidraulica(&self, y: f64) -> Option<f64> {
        let t = self.largura_superficial(y);
        if t.is_finite() && t > 0.0 {
            Some(self.area(y) / t)
        } else {
            None
        }
    }
}

impl<S: SecaoMolhada + ?Sized> SecaoMolhada for &S {
    fn area(&self, y: f64) -> f64 {
        (**self).area(y)
    }
    fn perimetro(&self, y: f64) -> f64 {
        (**self).perimetro(y)
    }
    fn largura_superficial(&self, y: f64) -> f64 {
        (**self).largura_superficial(y)
    }
    fn altura_maxima(&self) -> f64 {
        (**self).altura_maxima()
    }
}

impl<S: SecaoMolhada + ?Sized> SecaoMolhada for Box<S> {
    fn area(&self, y: f64) -> f64 {
        (**self).area(y)
    }
    fn perimetro(&self, y: f64) -> f64 {
        (**self).perimetro(y)
    }
    fn largura_superficial(&self, y: f64) -> f64 {
        (**self).largura_superficial(y)
    }
    fn altura_maxima(&self) -> f64 {
        (**self).altura_maxima()
    }
}

/// Seção trapezoidal, com taludes possivelmente diferentes por lado.
///
/// Largura de fundo zero com algum talude positivo é uma seção triangular (válida). Sem
/// `PartialEq`: contém `f64`.
#[derive(Debug, Clone, Copy)]
pub struct Trapezoidal {
    largura_fundo: f64,
    talude_esquerdo: f64,
    talude_direito: f64,
    altura_maxima: f64,
}

impl Trapezoidal {
    /// Cria a seção. Os taludes são `h_por_v` (metros horizontais por 1 m vertical, como em
    /// `civil_base::Talude`), um por lado, e podem ser zero (parede vertical).
    ///
    /// # Erros
    /// - `EntradaInvalida(NaoFinito(g))` para NaN ou infinito, com `g` = `Comprimento` (largura
    ///   e altura) ou `Talude`;
    /// - `EntradaInvalida(ForaDaFaixa(Comprimento))` para largura de fundo negativa e
    ///   `EntradaInvalida(ForaDaFaixa(Talude))` para talude negativo;
    /// - `EntradaInvalida(NaoPositivo(Comprimento))` para altura máxima menor ou igual a zero;
    /// - `Degenerada(SegmentoNulo)` se a largura de fundo for nula (`tol::nulo_comprimento`)
    ///   e os dois taludes forem zero: a seção não tem área;
    /// - `EntradaInvalida(ForaDaFaixa(Comprimento))` se a área ou o perímetro na altura máxima
    ///   não forem finitos (valores absurdos).
    pub fn nova(
        largura_fundo: f64,
        talude_esquerdo: f64,
        talude_direito: f64,
        altura_maxima: f64,
    ) -> Result<Self, ErroCivil> {
        exigir_nao_negativo(largura_fundo, Grandeza::Comprimento)?;
        exigir_nao_negativo(talude_esquerdo, Grandeza::Talude)?;
        exigir_nao_negativo(talude_direito, Grandeza::Talude)?;
        exigir_positivo(altura_maxima, Grandeza::Comprimento)?;
        if tol::nulo_comprimento(largura_fundo) && talude_esquerdo <= 0.0 && talude_direito <= 0.0 {
            return Err(ErroCivil::Degenerada(Degeneracao::SegmentoNulo));
        }
        let secao = Self {
            largura_fundo,
            talude_esquerdo,
            talude_direito,
            altura_maxima,
        };
        let a = secao.area(altura_maxima);
        let p = secao.perimetro(altura_maxima);
        if !(a.is_finite() && p.is_finite()) {
            return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
                Grandeza::Comprimento,
            )));
        }
        Ok(secao)
    }

    /// Largura de fundo, em m.
    #[must_use]
    pub fn largura_fundo(&self) -> f64 {
        self.largura_fundo
    }

    /// Talude esquerdo (`h_por_v`).
    #[must_use]
    pub fn talude_esquerdo(&self) -> f64 {
        self.talude_esquerdo
    }

    /// Talude direito (`h_por_v`).
    #[must_use]
    pub fn talude_direito(&self) -> f64 {
        self.talude_direito
    }
}

impl SecaoMolhada for Trapezoidal {
    fn area(&self, y: f64) -> f64 {
        y * (self.largura_fundo + 0.5 * (self.talude_esquerdo + self.talude_direito) * y)
    }
    fn perimetro(&self, y: f64) -> f64 {
        self.largura_fundo
            + y * ((1.0 + self.talude_esquerdo * self.talude_esquerdo).sqrt()
                + (1.0 + self.talude_direito * self.talude_direito).sqrt())
    }
    fn largura_superficial(&self, y: f64) -> f64 {
        self.largura_fundo + (self.talude_esquerdo + self.talude_direito) * y
    }
    fn altura_maxima(&self) -> f64 {
        self.altura_maxima
    }
}

/// Seção retangular: trapezoidal com os dois taludes nulos.
///
/// Sem `PartialEq`: contém `f64`.
#[derive(Debug, Clone, Copy)]
pub struct Retangular {
    interna: Trapezoidal,
}

impl Retangular {
    /// Cria a seção.
    ///
    /// # Erros
    /// - `EntradaInvalida(NaoFinito(Comprimento))` para largura ou altura NaN ou infinita;
    /// - `EntradaInvalida(NaoPositivo(Comprimento))` para largura ou altura menor ou igual a
    ///   zero;
    /// - `Degenerada(SegmentoNulo)` para largura positiva mas dentro de `tol::COMPRIMENTO`
    ///   de zero;
    /// - `EntradaInvalida(ForaDaFaixa(Comprimento))` para valores que estouram a área.
    pub fn nova(largura: f64, altura_maxima: f64) -> Result<Self, ErroCivil> {
        exigir_positivo(largura, Grandeza::Comprimento)?;
        exigir_positivo(altura_maxima, Grandeza::Comprimento)?;
        Ok(Self {
            interna: Trapezoidal::nova(largura, 0.0, 0.0, altura_maxima)?,
        })
    }

    /// Largura, em m.
    #[must_use]
    pub fn largura(&self) -> f64 {
        self.interna.largura_fundo
    }
}

impl SecaoMolhada for Retangular {
    fn area(&self, y: f64) -> f64 {
        self.interna.area(y)
    }
    fn perimetro(&self, y: f64) -> f64 {
        self.interna.perimetro(y)
    }
    fn largura_superficial(&self, y: f64) -> f64 {
        self.interna.largura_superficial(y)
    }
    fn altura_maxima(&self) -> f64 {
        self.interna.altura_maxima
    }
}

/// Conduto circular funcionando cheio (seção plena).
///
/// Dá área, perímetro e raio hidráulico (`D/4`). **Não** implementa [`SecaoMolhada`]:
/// circular parcialmente cheia está fora do escopo (a vazão não cresce sempre com `y`).
///
/// Sem `PartialEq`: contém `f64`.
#[derive(Debug, Clone, Copy)]
pub struct CircularPlena {
    diametro: f64,
}

impl CircularPlena {
    /// Cria a seção a partir do diâmetro, em m.
    ///
    /// # Erros
    /// - `EntradaInvalida(NaoFinito(Comprimento))` para NaN ou infinito;
    /// - `EntradaInvalida(NaoPositivo(Comprimento))` para diâmetro menor ou igual a zero;
    /// - `Degenerada(SegmentoNulo)` para diâmetro positivo mas dentro de `tol::COMPRIMENTO`
    ///   de zero;
    /// - `EntradaInvalida(ForaDaFaixa(Comprimento))` se a área não for finita.
    pub fn nova(diametro: f64) -> Result<Self, ErroCivil> {
        exigir_positivo(diametro, Grandeza::Comprimento)?;
        if tol::nulo_comprimento(diametro) {
            return Err(ErroCivil::Degenerada(Degeneracao::SegmentoNulo));
        }
        let secao = Self { diametro };
        if !secao.area().is_finite() {
            return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
                Grandeza::Comprimento,
            )));
        }
        Ok(secao)
    }

    /// Diâmetro, em m.
    #[must_use]
    pub fn diametro(&self) -> f64 {
        self.diametro
    }

    /// Área da seção cheia, em m² (`πD²/4`).
    #[must_use]
    pub fn area(&self) -> f64 {
        PI * self.diametro * self.diametro / 4.0
    }

    /// Perímetro molhado da seção cheia, em m (`πD`).
    #[must_use]
    pub fn perimetro(&self) -> f64 {
        PI * self.diametro
    }

    /// Raio hidráulico da seção cheia, em m (`D/4`).
    #[must_use]
    pub fn raio_hidraulico(&self) -> f64 {
        self.diametro / 4.0
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn perto(a: f64, b: f64, tolerancia: f64) -> bool {
        (a - b).abs() <= tolerancia
    }

    fn nf(g: Grandeza) -> ErroCivil {
        ErroCivil::EntradaInvalida(Invalida::NaoFinito(g))
    }
    fn np(g: Grandeza) -> ErroCivil {
        ErroCivil::EntradaInvalida(Invalida::NaoPositivo(g))
    }
    fn fora(g: Grandeza) -> ErroCivil {
        ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(g))
    }

    #[test]
    fn trapezoidal_formulas() {
        // b = 4, zl = 1, zr = 2, y = 2: A = 2 * (4 + 1,5 * 2) = 14;
        // P = 4 + 2 * (sqrt(2) + sqrt(5)); T = 4 + 3 * 2 = 10.
        let s = Trapezoidal::nova(4.0, 1.0, 2.0, 3.0).unwrap();
        assert!(perto(s.area(2.0), 14.0, 1e-12));
        assert!(perto(
            s.perimetro(2.0),
            4.0 + 2.0 * (2.0_f64.sqrt() + 5.0_f64.sqrt()),
            1e-12
        ));
        assert!(perto(s.largura_superficial(2.0), 10.0, 1e-12));
        assert!(perto(s.altura_maxima(), 3.0, 0.0));
        assert!(perto(s.area(0.0), 0.0, 0.0));
        assert!(perto(
            s.raio_hidraulico(2.0).unwrap(),
            s.area(2.0) / s.perimetro(2.0),
            1e-12
        ));
        assert!(perto(s.profundidade_hidraulica(2.0).unwrap(), 1.4, 1e-12));
        assert!(perto(s.largura_fundo(), 4.0, 0.0));
        assert!(perto(s.talude_esquerdo(), 1.0, 0.0));
        assert!(perto(s.talude_direito(), 2.0, 0.0));
    }

    #[test]
    fn triangular_e_valida() {
        let s = Trapezoidal::nova(0.0, 1.5, 1.5, 2.0).unwrap();
        // A = z y^2 = 1,5 * 4 = 6; T = 2 z y = 6; P = 2 y sqrt(1 + z^2).
        assert!(perto(s.area(2.0), 6.0, 1e-12));
        assert!(perto(s.largura_superficial(2.0), 6.0, 1e-12));
        assert!(perto(
            s.perimetro(2.0),
            4.0 * (1.0_f64 + 2.25).sqrt(),
            1e-12
        ));
        // Só um lado inclinado também é válido.
        assert!(Trapezoidal::nova(0.0, 0.0, 1.0, 1.0).is_ok());
    }

    #[test]
    fn trapezoidal_degenerada_e_invalida() {
        assert_eq!(
            Trapezoidal::nova(0.0, 0.0, 0.0, 1.0).unwrap_err(),
            ErroCivil::Degenerada(Degeneracao::SegmentoNulo)
        );
        // Largura dentro da tolerância de comprimento e taludes nulos.
        assert_eq!(
            Trapezoidal::nova(5.0e-5, 0.0, 0.0, 1.0).unwrap_err(),
            ErroCivil::Degenerada(Degeneracao::SegmentoNulo)
        );
        for ruim in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(
                Trapezoidal::nova(ruim, 1.0, 1.0, 1.0).unwrap_err(),
                nf(Grandeza::Comprimento)
            );
            assert_eq!(
                Trapezoidal::nova(1.0, ruim, 1.0, 1.0).unwrap_err(),
                nf(Grandeza::Talude)
            );
            assert_eq!(
                Trapezoidal::nova(1.0, 1.0, ruim, 1.0).unwrap_err(),
                nf(Grandeza::Talude)
            );
            assert_eq!(
                Trapezoidal::nova(1.0, 1.0, 1.0, ruim).unwrap_err(),
                nf(Grandeza::Comprimento)
            );
        }
        assert_eq!(
            Trapezoidal::nova(-1.0, 1.0, 1.0, 1.0).unwrap_err(),
            fora(Grandeza::Comprimento)
        );
        assert_eq!(
            Trapezoidal::nova(1.0, -0.5, 1.0, 1.0).unwrap_err(),
            fora(Grandeza::Talude)
        );
        assert_eq!(
            Trapezoidal::nova(1.0, 1.0, -0.5, 1.0).unwrap_err(),
            fora(Grandeza::Talude)
        );
        assert_eq!(
            Trapezoidal::nova(1.0, 1.0, 1.0, 0.0).unwrap_err(),
            np(Grandeza::Comprimento)
        );
        assert_eq!(
            Trapezoidal::nova(1.0, 1.0, 1.0, -2.0).unwrap_err(),
            np(Grandeza::Comprimento)
        );
        // Valores que estouram a área.
        assert_eq!(
            Trapezoidal::nova(1.0e200, 1.0, 1.0, 1.0e200).unwrap_err(),
            fora(Grandeza::Comprimento)
        );
    }

    #[test]
    fn retangular() {
        let s = Retangular::nova(3.0, 2.0).unwrap();
        assert!(perto(s.area(1.5), 4.5, 1e-12));
        assert!(perto(s.perimetro(1.5), 6.0, 1e-12));
        assert!(perto(s.largura_superficial(1.5), 3.0, 1e-12));
        assert!(perto(s.altura_maxima(), 2.0, 0.0));
        assert!(perto(s.largura(), 3.0, 0.0));
        assert!(perto(s.raio_hidraulico(1.5).unwrap(), 4.5 / 6.0, 1e-12));
        assert!(perto(s.profundidade_hidraulica(1.5).unwrap(), 1.5, 1e-12));
    }

    #[test]
    fn retangular_invalida() {
        assert_eq!(
            Retangular::nova(0.0, 1.0).unwrap_err(),
            np(Grandeza::Comprimento)
        );
        assert_eq!(
            Retangular::nova(-1.0, 1.0).unwrap_err(),
            np(Grandeza::Comprimento)
        );
        assert_eq!(
            Retangular::nova(1.0, 0.0).unwrap_err(),
            np(Grandeza::Comprimento)
        );
        assert_eq!(
            Retangular::nova(f64::NAN, 1.0).unwrap_err(),
            nf(Grandeza::Comprimento)
        );
        assert_eq!(
            Retangular::nova(1.0, f64::INFINITY).unwrap_err(),
            nf(Grandeza::Comprimento)
        );
        assert_eq!(
            Retangular::nova(5.0e-5, 1.0).unwrap_err(),
            ErroCivil::Degenerada(Degeneracao::SegmentoNulo)
        );
    }

    #[test]
    fn derivados_devolvem_none_em_perimetro_ou_largura_nulos() {
        let s = Trapezoidal::nova(0.0, 1.0, 1.0, 1.0).unwrap();
        // Em y = 0 o perímetro e a largura superficial da triangular são nulos.
        assert!(s.raio_hidraulico(0.0).is_none());
        assert!(s.profundidade_hidraulica(0.0).is_none());
        assert!(s.raio_hidraulico(0.5).is_some());
        assert!(s.profundidade_hidraulica(0.5).is_some());
    }

    #[test]
    fn referencia_e_caixa_delegam() {
        let s = Retangular::nova(3.0, 2.0).unwrap();
        let por_ref: &Retangular = &s;
        assert!(perto(SecaoMolhada::area(&por_ref, 1.0), 3.0, 1e-12));
        let caixa: Box<dyn SecaoMolhada> = Box::new(s);
        assert!(perto(caixa.area(1.0), 3.0, 1e-12));
        assert!(perto(caixa.perimetro(1.0), 5.0, 1e-12));
        assert!(perto(caixa.largura_superficial(1.0), 3.0, 1e-12));
        assert!(perto(caixa.altura_maxima(), 2.0, 0.0));
    }

    #[test]
    fn circular_plena() {
        let s = CircularPlena::nova(0.8).unwrap();
        assert!(perto(s.diametro(), 0.8, 0.0));
        assert!(perto(s.area(), PI * 0.16, 1e-12));
        assert!(perto(s.perimetro(), PI * 0.8, 1e-12));
        assert!(perto(s.raio_hidraulico(), 0.2, 1e-12));
        // A razão A/P também dá D/4.
        assert!(perto(s.area() / s.perimetro(), s.raio_hidraulico(), 1e-12));
    }

    #[test]
    fn circular_plena_invalida() {
        assert_eq!(
            CircularPlena::nova(0.0).unwrap_err(),
            np(Grandeza::Comprimento)
        );
        assert_eq!(
            CircularPlena::nova(-1.0).unwrap_err(),
            np(Grandeza::Comprimento)
        );
        assert_eq!(
            CircularPlena::nova(f64::NAN).unwrap_err(),
            nf(Grandeza::Comprimento)
        );
        assert_eq!(
            CircularPlena::nova(f64::INFINITY).unwrap_err(),
            nf(Grandeza::Comprimento)
        );
        assert_eq!(
            CircularPlena::nova(5.0e-5).unwrap_err(),
            ErroCivil::Degenerada(Degeneracao::SegmentoNulo)
        );
        assert_eq!(
            CircularPlena::nova(1.0e200).unwrap_err(),
            fora(Grandeza::Comprimento)
        );
    }
}

//! Pontos, vetores e retângulo em 2D e 3D.
//!
//! Nenhum tipo deriva `PartialEq`: comparar coordenadas com `==` é proibido. Use
//! [`Ponto2::coincide`] / [`Ponto3::coincide`] (tolerância de comprimento) ou compare as
//! componentes com as funções de [`crate::tol`]. Todas as coordenadas são em metros.

use std::ops::{Add, Sub};

use crate::erro::{Degeneracao, ErroCivil, Grandeza, Invalida};
use crate::tol;

fn nao_finito() -> ErroCivil {
    ErroCivil::EntradaInvalida(Invalida::NaoFinito(Grandeza::Comprimento))
}

fn fora_da_faixa() -> ErroCivil {
    ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(Grandeza::Comprimento))
}

/// Ponto no plano, em metros.
#[derive(Debug, Clone, Copy, Default)]
pub struct Ponto2 {
    /// Coordenada x (leste), em metros.
    pub x: f64,
    /// Coordenada y (norte), em metros.
    pub y: f64,
}

/// Ponto no espaço, em metros.
#[derive(Debug, Clone, Copy, Default)]
pub struct Ponto3 {
    /// Coordenada x (leste), em metros.
    pub x: f64,
    /// Coordenada y (norte), em metros.
    pub y: f64,
    /// Coordenada z (cota), em metros.
    pub z: f64,
}

/// Vetor no plano (diferença entre pontos), em metros.
#[derive(Debug, Clone, Copy, Default)]
pub struct Vetor2 {
    /// Componente x, em metros.
    pub x: f64,
    /// Componente y, em metros.
    pub y: f64,
}

/// Vetor no espaço (diferença entre pontos), em metros.
#[derive(Debug, Clone, Copy, Default)]
pub struct Vetor3 {
    /// Componente x, em metros.
    pub x: f64,
    /// Componente y, em metros.
    pub y: f64,
    /// Componente z, em metros.
    pub z: f64,
}

impl Ponto2 {
    /// Cria um ponto. Não valida; use [`Ponto2::e_finito`] na fronteira.
    pub const fn novo(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    /// Distância euclidiana até `o`, em metros (NaN ou infinito se alguma coordenada não for finita).
    pub fn distancia(self, o: Ponto2) -> f64 {
        (self - o).comprimento()
    }

    /// Indica se os pontos distam no máximo [`tol::COMPRIMENTO`]; `false` se não finitos.
    pub fn coincide(self, o: Ponto2) -> bool {
        tol::nulo_comprimento(self.distancia(o))
    }

    /// Indica se as duas coordenadas são finitas.
    pub fn e_finito(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

impl Ponto3 {
    /// Cria um ponto. Não valida; use [`Ponto3::e_finito`] na fronteira.
    pub const fn novo(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    /// Projeção no plano (descarta z).
    pub fn xy(self) -> Ponto2 {
        Ponto2::novo(self.x, self.y)
    }

    /// Distância euclidiana 3D até `o`, em metros (NaN ou infinito se alguma coordenada não for finita).
    pub fn distancia(self, o: Ponto3) -> f64 {
        (self - o).comprimento()
    }

    /// Indica se os pontos distam no máximo [`tol::COMPRIMENTO`]; `false` se não finitos.
    pub fn coincide(self, o: Ponto3) -> bool {
        tol::nulo_comprimento(self.distancia(o))
    }

    /// Indica se as três coordenadas são finitas.
    pub fn e_finito(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
}

impl Vetor2 {
    /// Cria um vetor.
    pub const fn novo(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    /// Comprimento (norma euclidiana), calculado com `hypot` (sem estouro intermediário).
    pub fn comprimento(self) -> f64 {
        self.x.hypot(self.y)
    }

    /// Produto escalar.
    pub fn escalar(self, o: Vetor2) -> f64 {
        self.x * o.x + self.y * o.y
    }

    /// Produto vetorial 2D (componente z de `self × o`); o dobro da área orientada.
    pub fn vetorial(self, o: Vetor2) -> f64 {
        self.x * o.y - self.y * o.x
    }

    /// Vetor de mesma direção e comprimento 1.
    ///
    /// Erro: [`Invalida::NaoFinito`] se alguma componente não for finita;
    /// [`Invalida::ForaDaFaixa`] se as componentes são finitas mas o comprimento não cabe
    /// em `f64`; [`Degeneracao::VetorNulo`] se o comprimento for nulo pela tolerância de
    /// comprimento.
    pub fn unitario(self) -> Result<Vetor2, ErroCivil> {
        if !(self.x.is_finite() && self.y.is_finite()) {
            return Err(nao_finito());
        }
        let c = self.comprimento();
        if !c.is_finite() {
            return Err(fora_da_faixa());
        }
        if tol::nulo_comprimento(c) {
            return Err(ErroCivil::Degenerada(Degeneracao::VetorNulo));
        }
        Ok(Vetor2::novo(self.x / c, self.y / c))
    }
}

impl Vetor3 {
    /// Cria um vetor.
    pub const fn novo(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    /// Comprimento (norma euclidiana), calculado com `hypot` (sem estouro intermediário).
    pub fn comprimento(self) -> f64 {
        self.x.hypot(self.y).hypot(self.z)
    }

    /// Produto escalar.
    pub fn escalar(self, o: Vetor3) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    /// Produto vetorial `self × o`.
    pub fn vetorial(self, o: Vetor3) -> Vetor3 {
        Vetor3::novo(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    /// Vetor de mesma direção e comprimento 1.
    ///
    /// Erro: [`Invalida::NaoFinito`] se alguma componente não for finita;
    /// [`Invalida::ForaDaFaixa`] se as componentes são finitas mas o comprimento não cabe
    /// em `f64`; [`Degeneracao::VetorNulo`] se o comprimento for nulo pela tolerância de
    /// comprimento.
    pub fn unitario(self) -> Result<Vetor3, ErroCivil> {
        if !(self.x.is_finite() && self.y.is_finite() && self.z.is_finite()) {
            return Err(nao_finito());
        }
        let c = self.comprimento();
        if !c.is_finite() {
            return Err(fora_da_faixa());
        }
        if tol::nulo_comprimento(c) {
            return Err(ErroCivil::Degenerada(Degeneracao::VetorNulo));
        }
        Ok(Vetor3::novo(self.x / c, self.y / c, self.z / c))
    }
}

impl Sub for Ponto2 {
    type Output = Vetor2;
    fn sub(self, o: Ponto2) -> Vetor2 {
        Vetor2::novo(self.x - o.x, self.y - o.y)
    }
}

impl Sub for Ponto3 {
    type Output = Vetor3;
    fn sub(self, o: Ponto3) -> Vetor3 {
        Vetor3::novo(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl Add<Vetor2> for Ponto2 {
    type Output = Ponto2;
    fn add(self, v: Vetor2) -> Ponto2 {
        Ponto2::novo(self.x + v.x, self.y + v.y)
    }
}

impl Add<Vetor3> for Ponto3 {
    type Output = Ponto3;
    fn add(self, v: Vetor3) -> Ponto3 {
        Ponto3::novo(self.x + v.x, self.y + v.y, self.z + v.z)
    }
}

impl From<[f64; 3]> for Ponto3 {
    fn from(a: [f64; 3]) -> Self {
        let [x, y, z] = a;
        Ponto3::novo(x, y, z)
    }
}

impl From<Ponto3> for [f64; 3] {
    fn from(p: Ponto3) -> Self {
        [p.x, p.y, p.z]
    }
}

impl From<[f64; 2]> for Ponto2 {
    fn from(a: [f64; 2]) -> Self {
        let [x, y] = a;
        Ponto2::novo(x, y)
    }
}

/// Retângulo alinhado aos eixos, sempre com `min <= max` e cantos finitos.
///
/// Os campos são privados: só se constrói por [`Retangulo::novo`] ou
/// [`Retangulo::de_pontos`], que garantem a invariante.
#[derive(Debug, Clone, Copy)]
pub struct Retangulo {
    min: Ponto2,
    max: Ponto2,
}

impl Retangulo {
    /// Cria o retângulo de dois cantos opostos, em qualquer ordem (normaliza min e max).
    ///
    /// Erro: [`Invalida::NaoFinito`] se alguma coordenada for NaN ou infinita.
    pub fn novo(a: Ponto2, b: Ponto2) -> Result<Self, ErroCivil> {
        if !(a.e_finito() && b.e_finito()) {
            return Err(nao_finito());
        }
        Ok(Self {
            min: Ponto2::novo(a.x.min(b.x), a.y.min(b.y)),
            max: Ponto2::novo(a.x.max(b.x), a.y.max(b.y)),
        })
    }

    /// Menor retângulo que contém todos os pontos.
    ///
    /// Devolve `None` se não houver pontos **ou** se algum ponto não for finito
    /// (um limite com NaN seria inútil; o chamador deve filtrar com [`Ponto2::e_finito`]).
    pub fn de_pontos<I: IntoIterator<Item = Ponto2>>(it: I) -> Option<Self> {
        let mut acc: Option<Self> = None;
        for p in it {
            if !p.e_finito() {
                return None;
            }
            acc = Some(match acc {
                None => Self { min: p, max: p },
                Some(r) => Self {
                    min: Ponto2::novo(r.min.x.min(p.x), r.min.y.min(p.y)),
                    max: Ponto2::novo(r.max.x.max(p.x), r.max.y.max(p.y)),
                },
            });
        }
        acc
    }

    /// Canto inferior esquerdo (menores x e y).
    pub fn min(&self) -> Ponto2 {
        self.min
    }

    /// Canto superior direito (maiores x e y).
    pub fn max(&self) -> Ponto2 {
        self.max
    }

    /// Extensão em x, em metros (nunca negativa).
    pub fn largura(&self) -> f64 {
        self.max.x - self.min.x
    }

    /// Extensão em y, em metros (nunca negativa).
    pub fn altura(&self) -> f64 {
        self.max.y - self.min.y
    }

    /// Indica se o ponto está dentro do retângulo; a borda é inclusiva, exata (sem
    /// tolerância). `false` se o ponto tiver NaN.
    pub fn contem(&self, p: Ponto2) -> bool {
        p.x >= self.min.x && p.x <= self.max.x && p.y >= self.min.y && p.y <= self.max.y
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn p2(x: f64, y: f64) -> Ponto2 {
        Ponto2::novo(x, y)
    }

    fn igual_exato(a: f64, b: f64) -> bool {
        a.to_bits() == b.to_bits()
    }

    #[test]
    fn distancia_3_4_5() {
        assert!(tol::igual_comprimento(
            p2(0.0, 0.0).distancia(p2(3.0, 4.0)),
            5.0
        ));
        let d3 = Ponto3::novo(1.0, 2.0, 3.0).distancia(Ponto3::novo(1.0, 2.0, 3.0 + 7.0));
        assert!(tol::igual_comprimento(d3, 7.0));
        let d3b = Ponto3::novo(0.0, 0.0, 0.0).distancia(Ponto3::novo(2.0, 3.0, 6.0));
        assert!(tol::igual_comprimento(d3b, 7.0));
    }

    #[test]
    fn distancia_de_pontos_coincidentes_e_zero() {
        let p = p2(7_500_000.5, 1.0);
        assert!(igual_exato(p.distancia(p), 0.0));
        assert!(p.coincide(p));
        let q = Ponto3::novo(1.0, 2.0, 3.0);
        assert!(igual_exato(q.distancia(q), 0.0));
        assert!(q.coincide(q));
    }

    #[test]
    fn coincide_no_limite_da_tolerancia() {
        let o = p2(0.0, 0.0);
        assert!(o.coincide(p2(0.99 * tol::COMPRIMENTO, 0.0)));
        assert!(!o.coincide(p2(1.01 * tol::COMPRIMENTO, 0.0)));
        let o3 = Ponto3::novo(0.0, 0.0, 0.0);
        assert!(o3.coincide(Ponto3::novo(0.0, 0.0, 0.99 * tol::COMPRIMENTO)));
        assert!(!o3.coincide(Ponto3::novo(0.0, 0.0, 1.01 * tol::COMPRIMENTO)));
        // Distância é euclidiana: 0,8·tol em x e em y dá 1,13·tol.
        assert!(!o.coincide(p2(0.8 * tol::COMPRIMENTO, 0.8 * tol::COMPRIMENTO)));
    }

    #[test]
    fn coincide_e_falso_com_nao_finito() {
        let o = p2(0.0, 0.0);
        assert!(!o.coincide(p2(f64::NAN, 0.0)));
        assert!(!o.coincide(p2(f64::INFINITY, 0.0)));
        assert!(!Ponto3::default().coincide(Ponto3::novo(0.0, f64::NAN, 0.0)));
    }

    #[test]
    fn e_finito_com_nan_e_infinito() {
        assert!(p2(1.0, 2.0).e_finito());
        assert!(!p2(f64::NAN, 2.0).e_finito());
        assert!(!p2(1.0, f64::INFINITY).e_finito());
        assert!(Ponto3::novo(1.0, 2.0, 3.0).e_finito());
        assert!(!Ponto3::novo(1.0, 2.0, f64::NAN).e_finito());
        assert!(!Ponto3::novo(f64::NEG_INFINITY, 2.0, 3.0).e_finito());
        assert!(!Ponto3::novo(1.0, f64::NAN, 3.0).e_finito());
    }

    #[test]
    fn xy_descarta_z() {
        let p = Ponto3::novo(1.5, 2.5, 99.0).xy();
        assert!(igual_exato(p.x, 1.5) && igual_exato(p.y, 2.5));
    }

    #[test]
    fn unitario_normal() {
        let u = Vetor2::novo(3.0, 4.0).unitario();
        assert!(
            matches!(u, Ok(v) if tol::igual_comprimento(v.comprimento(), 1.0)
            && tol::igual_comprimento(v.x, 0.6) && tol::igual_comprimento(v.y, 0.8))
        );
        let u3 = Vetor3::novo(0.0, 0.0, -5.0).unitario();
        assert!(matches!(u3, Ok(v) if tol::igual_comprimento(v.z, -1.0)
            && tol::igual_comprimento(v.comprimento(), 1.0)));
    }

    #[test]
    fn unitario_de_vetor_nulo_e_erro() {
        let nulo = ErroCivil::Degenerada(Degeneracao::VetorNulo);
        assert_eq!(Vetor2::default().unitario().err(), Some(nulo));
        assert_eq!(Vetor3::default().unitario().err(), Some(nulo));
        // Abaixo da tolerância de comprimento também é nulo.
        let pequeno = 0.5 * tol::COMPRIMENTO;
        assert_eq!(Vetor2::novo(pequeno, 0.0).unitario().err(), Some(nulo));
        assert_eq!(Vetor3::novo(0.0, pequeno, 0.0).unitario().err(), Some(nulo));
        // Logo acima, é válido.
        assert!(Vetor2::novo(2.0 * tol::COMPRIMENTO, 0.0).unitario().is_ok());
    }

    #[test]
    fn unitario_de_nao_finito_e_entrada_invalida() {
        let e = ErroCivil::EntradaInvalida(Invalida::NaoFinito(Grandeza::Comprimento));
        assert_eq!(Vetor2::novo(f64::NAN, 1.0).unitario().err(), Some(e));
        assert_eq!(Vetor2::novo(f64::INFINITY, 1.0).unitario().err(), Some(e));
        assert_eq!(Vetor3::novo(1.0, 1.0, f64::NAN).unitario().err(), Some(e));
        assert_eq!(
            Vetor3::novo(f64::NEG_INFINITY, 0.0, 0.0).unitario().err(),
            Some(e)
        );
    }

    #[test]
    fn comprimento_grande_nao_estoura() {
        // O quadrado de 1e200 estoura f64; a soma de quadrados daria infinito.
        let c2 = Vetor2::novo(1e200, 1e200).comprimento();
        assert!(c2.is_finite());
        assert!(c2 > 1.4e200 && c2 < 1.5e200);
        let c3 = Vetor3::novo(1e200, 1e200, 1e200).comprimento();
        assert!(c3.is_finite());
        assert!(c3 > 1.7e200 && c3 < 1.8e200);
        // 1e154 ao quadrado, três vezes, passa de f64::MAX.
        let u = Vetor3::novo(1e154, 1e154, 1e154).unitario();
        assert!(matches!(u, Ok(v) if tol::igual_comprimento(v.comprimento(), 1.0)));
    }

    #[test]
    fn unitario_de_vetor_grande_tem_norma_1() {
        let u2 = Vetor2::novo(1e200, 1e200).unitario();
        assert!(
            matches!(u2, Ok(v) if tol::igual_comprimento(v.comprimento(), 1.0)
            && tol::igual_comprimento(v.x, v.y))
        );
        let u3 = Vetor3::novo(1e200, 1e200, 1e200).unitario();
        assert!(
            matches!(u3, Ok(v) if tol::igual_comprimento(v.comprimento(), 1.0)
            && tol::igual_comprimento(v.z, v.x))
        );
    }

    #[test]
    fn unitario_com_comprimento_nao_finito_e_fora_da_faixa() {
        let e = ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(Grandeza::Comprimento));
        assert_eq!(Vetor2::novo(f64::MAX, f64::MAX).unitario().err(), Some(e));
        assert_eq!(
            Vetor3::novo(f64::MAX, f64::MAX, f64::MAX).unitario().err(),
            Some(e)
        );
        assert_eq!(
            Vetor3::novo(-f64::MAX, 0.0, f64::MAX).unitario().err(),
            Some(e)
        );
    }

    #[test]
    fn distancia_com_coordenadas_grandes() {
        let d2 = p2(0.0, 0.0).distancia(p2(1e200, 1e200));
        assert!(d2.is_finite() && d2 > 1.4e200 && d2 < 1.5e200);
        let d3 = Ponto3::novo(0.0, 0.0, 0.0).distancia(Ponto3::novo(1e200, 1e200, 1e200));
        assert!(d3.is_finite() && d3 > 1.7e200 && d3 < 1.8e200);
        assert!(!Ponto3::default().coincide(Ponto3::novo(1e200, 0.0, 0.0)));
    }

    #[test]
    fn escalar_e_comprimento() {
        let a = Vetor2::novo(1.0, 2.0);
        let b = Vetor2::novo(3.0, -4.0);
        assert!(tol::igual_comprimento(a.escalar(b), -5.0));
        assert!(tol::igual_comprimento(
            Vetor2::novo(3.0, 4.0).comprimento(),
            5.0
        ));
        assert!(igual_exato(Vetor2::default().comprimento(), 0.0));
        let c = Vetor3::novo(1.0, 2.0, 3.0);
        let d = Vetor3::novo(4.0, -5.0, 6.0);
        assert!(tol::igual_comprimento(c.escalar(d), 12.0));
        assert!(tol::igual_comprimento(
            Vetor3::novo(2.0, 3.0, 6.0).comprimento(),
            7.0
        ));
        // Ortogonais.
        assert!(igual_exato(
            Vetor2::novo(1.0, 0.0).escalar(Vetor2::novo(0.0, 1.0)),
            0.0
        ));
    }

    #[test]
    fn vetorial_2d_normal_e_de_paralelos() {
        let x = Vetor2::novo(1.0, 0.0);
        let y = Vetor2::novo(0.0, 1.0);
        assert!(tol::igual_area(x.vetorial(y), 1.0));
        assert!(tol::igual_area(y.vetorial(x), -1.0));
        let a = Vetor2::novo(2.0, 3.0);
        let b = Vetor2::novo(4.0, 6.0);
        assert!(tol::nulo_area(a.vetorial(b)));
        assert!(tol::nulo_area(a.vetorial(a)));
    }

    #[test]
    fn vetorial_3d_normal_e_de_paralelos() {
        let x = Vetor3::novo(1.0, 0.0, 0.0);
        let y = Vetor3::novo(0.0, 1.0, 0.0);
        let z = x.vetorial(y);
        assert!(tol::igual_comprimento(z.z, 1.0));
        assert!(tol::nulo_comprimento(z.x) && tol::nulo_comprimento(z.y));
        let a = Vetor3::novo(1.0, 2.0, 3.0);
        let b = Vetor3::novo(2.0, 4.0, 6.0);
        assert!(tol::nulo_comprimento(a.vetorial(b).comprimento()));
        // Resultado ortogonal aos dois fatores.
        let c = Vetor3::novo(-2.0, 0.5, 4.0);
        let n = a.vetorial(c);
        assert!(tol::nulo_area(n.escalar(a)));
        assert!(tol::nulo_area(n.escalar(c)));
    }

    #[test]
    fn sub_e_add_entre_ponto_e_vetor() {
        let a = p2(5.0, 7.0);
        let b = p2(2.0, 3.0);
        let v = a - b;
        assert!(tol::igual_comprimento(v.x, 3.0) && tol::igual_comprimento(v.y, 4.0));
        assert!((b + v).coincide(a));
        let a3 = Ponto3::novo(5.0, 7.0, 9.0);
        let b3 = Ponto3::novo(2.0, 3.0, 4.0);
        let v3 = a3 - b3;
        assert!(tol::igual_comprimento(v3.z, 5.0));
        assert!((b3 + v3).coincide(a3));
    }

    #[test]
    fn from_ida_e_volta() {
        let p = Ponto3::from([1.25, -2.5, 300.125]);
        assert!(igual_exato(p.x, 1.25) && igual_exato(p.y, -2.5) && igual_exato(p.z, 300.125));
        let a: [f64; 3] = p.into();
        assert!(igual_exato(a[0], 1.25) && igual_exato(a[1], -2.5) && igual_exato(a[2], 300.125));
        let q = Ponto2::from([7_500_000.5, 0.25]);
        assert!(igual_exato(q.x, 7_500_000.5) && igual_exato(q.y, 0.25));
        // Valores não finitos atravessam a conversão (validar é com e_finito).
        let n = Ponto3::from([f64::NAN, 0.0, 0.0]);
        assert!(!n.e_finito());
    }

    #[test]
    fn retangulo_novo_normaliza_cantos_trocados() {
        let r = Retangulo::novo(p2(10.0, 8.0), p2(2.0, 3.0));
        assert!(
            matches!(r, Ok(r) if igual_exato(r.min().x, 2.0) && igual_exato(r.min().y, 3.0)
            && igual_exato(r.max().x, 10.0) && igual_exato(r.max().y, 8.0))
        );
        // Cantos misturados (x invertido, y não).
        let m = Retangulo::novo(p2(10.0, 3.0), p2(2.0, 8.0));
        assert!(matches!(m, Ok(r) if igual_exato(r.min().x, 2.0) && igual_exato(r.max().y, 8.0)));
    }

    #[test]
    fn retangulo_novo_rejeita_nao_finito() {
        let e = ErroCivil::EntradaInvalida(Invalida::NaoFinito(Grandeza::Comprimento));
        assert_eq!(
            Retangulo::novo(p2(f64::NAN, 0.0), p2(1.0, 1.0)).err(),
            Some(e)
        );
        assert_eq!(
            Retangulo::novo(p2(0.0, 0.0), p2(1.0, f64::NAN)).err(),
            Some(e)
        );
        assert_eq!(
            Retangulo::novo(p2(0.0, 0.0), p2(f64::INFINITY, 1.0)).err(),
            Some(e)
        );
        assert_eq!(
            Retangulo::novo(p2(f64::NEG_INFINITY, 0.0), p2(1.0, 1.0)).err(),
            Some(e)
        );
    }

    #[test]
    fn retangulo_de_pontos_vazio_e_none() {
        assert!(Retangulo::de_pontos(Vec::<Ponto2>::new()).is_none());
    }

    #[test]
    fn retangulo_de_pontos_com_um_ponto_e_degenerado_valido() {
        let r = Retangulo::de_pontos([p2(4.0, 5.0)]);
        assert!(matches!(r, Some(r) if igual_exato(r.largura(), 0.0)
            && igual_exato(r.altura(), 0.0) && r.contem(p2(4.0, 5.0))));
    }

    #[test]
    fn retangulo_de_pontos_varios() {
        let r = Retangulo::de_pontos([p2(1.0, 9.0), p2(-3.0, 2.0), p2(5.0, -4.0)]);
        assert!(
            matches!(r, Some(r) if igual_exato(r.min().x, -3.0) && igual_exato(r.min().y, -4.0)
            && igual_exato(r.max().x, 5.0) && igual_exato(r.max().y, 9.0))
        );
    }

    #[test]
    fn retangulo_de_pontos_com_nao_finito_e_none() {
        assert!(Retangulo::de_pontos([p2(0.0, 0.0), p2(f64::NAN, 1.0)]).is_none());
        assert!(Retangulo::de_pontos([p2(f64::INFINITY, 1.0)]).is_none());
    }

    #[test]
    fn retangulo_largura_e_altura() {
        let r = Retangulo::novo(p2(10.0, 8.0), p2(2.0, 3.0));
        assert!(
            matches!(r, Ok(r) if tol::igual_comprimento(r.largura(), 8.0)
            && tol::igual_comprimento(r.altura(), 5.0))
        );
    }

    #[test]
    fn retangulo_contem_borda_dentro_e_fora() {
        let r = Retangulo::novo(p2(0.0, 0.0), p2(10.0, 4.0));
        let Ok(r) = r else {
            assert!(r.is_ok());
            return;
        };
        assert!(r.contem(p2(5.0, 2.0)));
        // Bordas e cantos (inclusivo).
        assert!(r.contem(p2(0.0, 0.0)));
        assert!(r.contem(p2(10.0, 4.0)));
        assert!(r.contem(p2(10.0, 2.0)));
        assert!(r.contem(p2(5.0, 0.0)));
        // Fora, logo além da borda (sem tolerância).
        assert!(!r.contem(p2(10.0 + 1e-9, 2.0)));
        assert!(!r.contem(p2(-1.0, 2.0)));
        assert!(!r.contem(p2(5.0, 4.5)));
        assert!(!r.contem(p2(5.0, f64::NAN)));
        assert!(!r.contem(p2(f64::INFINITY, 2.0)));
    }
}

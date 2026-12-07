//! Origem local para reduzir coordenadas grandes sem perder precisão.
//!
//! Coordenadas UTM chegam a 7.500.000 m; produtos de duas delas passam de 5e13 e perdem
//! os decimais. Escolhe-se uma [`Origem`] por cálculo (por exemplo, o canto inferior do
//! limite da superfície), convertem-se as entradas com `para_local`, calcula-se perto de
//! zero e converte-se o resultado de volta com `para_global`. Nunca recalcular a origem
//! no meio de uma conta.

use crate::erro::{ErroCivil, Grandeza, Invalida};
use crate::ponto::{Ponto2, Ponto3, Retangulo};

/// Ponto de referência (em coordenadas globais) subtraído de x e y; z não é alterado.
///
/// Imutável e sem `Default`: não existe "origem zero" por acaso.
#[derive(Debug, Clone, Copy)]
pub struct Origem {
    o: Ponto2,
}

impl Origem {
    /// Cria a origem no ponto dado.
    ///
    /// Erro: [`Invalida::NaoFinito`] se alguma coordenada for NaN ou infinita.
    pub fn nova(p: Ponto2) -> Result<Self, ErroCivil> {
        if !p.e_finito() {
            return Err(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
                Grandeza::Comprimento,
            )));
        }
        Ok(Self { o: p })
    }

    /// Origem no canto inferior esquerdo (`min`) do retângulo.
    pub fn do_retangulo(r: &Retangulo) -> Self {
        Self { o: r.min() }
    }

    /// Coordenadas globais da origem.
    pub fn ponto(&self) -> Ponto2 {
        self.o
    }

    /// Global para local: subtrai a origem de x e y; z intacto.
    pub fn para_local(&self, p: Ponto3) -> Ponto3 {
        Ponto3::novo(p.x - self.o.x, p.y - self.o.y, p.z)
    }

    /// Local para global: soma a origem a x e y; z intacto.
    pub fn para_global(&self, p: Ponto3) -> Ponto3 {
        Ponto3::novo(p.x + self.o.x, p.y + self.o.y, p.z)
    }

    /// Versão 2D de [`Origem::para_local`].
    pub fn para_local2(&self, p: Ponto2) -> Ponto2 {
        Ponto2::novo(p.x - self.o.x, p.y - self.o.y)
    }

    /// Versão 2D de [`Origem::para_global`].
    pub fn para_global2(&self, p: Ponto2) -> Ponto2 {
        Ponto2::novo(p.x + self.o.x, p.y + self.o.y)
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::ponto::Vetor2;
    use crate::tol;

    const GRANDE: f64 = 7_500_000.0;

    fn p2(x: f64, y: f64) -> Ponto2 {
        Ponto2::novo(x, y)
    }

    fn igual_exato(a: f64, b: f64) -> bool {
        a.to_bits() == b.to_bits()
    }

    #[test]
    fn nova_com_ponto_valido() {
        let o = Origem::nova(p2(GRANDE, 1.5));
        assert!(
            matches!(o, Ok(o) if igual_exato(o.ponto().x, GRANDE) && igual_exato(o.ponto().y, 1.5))
        );
    }

    #[test]
    fn nova_rejeita_nao_finito() {
        let e = ErroCivil::EntradaInvalida(Invalida::NaoFinito(Grandeza::Comprimento));
        assert_eq!(Origem::nova(p2(f64::NAN, 0.0)).err(), Some(e));
        assert_eq!(Origem::nova(p2(0.0, f64::NAN)).err(), Some(e));
        assert_eq!(Origem::nova(p2(f64::INFINITY, 0.0)).err(), Some(e));
        assert_eq!(Origem::nova(p2(0.0, f64::NEG_INFINITY)).err(), Some(e));
    }

    #[test]
    fn do_retangulo_devolve_o_canto_inferior() {
        let r = Retangulo::novo(
            p2(GRANDE + 900.0, 7_400_000.0 + 50.0),
            p2(GRANDE, 7_400_000.0),
        );
        let Ok(r) = r else {
            assert!(r.is_ok());
            return;
        };
        let o = Origem::do_retangulo(&r);
        assert!(igual_exato(o.ponto().x, GRANDE));
        assert!(igual_exato(o.ponto().y, 7_400_000.0));
    }

    #[test]
    fn local_global_subtrai_so_x_e_y() {
        let o = Origem::nova(p2(100.0, 200.0));
        let Ok(o) = o else {
            assert!(o.is_ok());
            return;
        };
        let l = o.para_local(Ponto3::novo(103.0, 205.0, 42.5));
        assert!(tol::igual_comprimento(l.x, 3.0) && tol::igual_comprimento(l.y, 5.0));
        assert!(igual_exato(l.z, 42.5));
        let g = o.para_global(l);
        assert!(igual_exato(g.x, 103.0) && igual_exato(g.y, 205.0) && igual_exato(g.z, 42.5));
        let l2 = o.para_local2(p2(103.0, 205.0));
        assert!(tol::igual_comprimento(l2.x, 3.0) && tol::igual_comprimento(l2.y, 5.0));
        let g2 = o.para_global2(l2);
        assert!(igual_exato(g2.x, 103.0) && igual_exato(g2.y, 205.0));
    }

    #[test]
    fn ida_e_volta_em_7_500_000_m_nao_perde_1e6() {
        let o = Origem::nova(p2(GRANDE + 123.456, 7_400_000.0 + 789.012));
        let Ok(o) = o else {
            assert!(o.is_ok());
            return;
        };
        let pontos = [
            Ponto3::novo(
                GRANDE + 130.1234567,
                7_400_000.0 + 800.7654321,
                812.345_678_9,
            ),
            Ponto3::novo(GRANDE + 0.000_001, 7_400_000.0 - 3.3, -5.5),
            Ponto3::novo(GRANDE + 5_000.987_654_3, 7_400_000.0 + 4_000.123_456_7, 0.0),
        ];
        for p in pontos {
            let volta = o.para_global(o.para_local(p));
            // Tolerância pedida: 1e-6 m (muito menor que COMPRIMENTO).
            assert!((volta.x - p.x).abs() < 1e-6);
            assert!((volta.y - p.y).abs() < 1e-6);
            assert!(igual_exato(volta.z, p.z));
            let volta2 = o.para_global2(o.para_local2(p.xy()));
            assert!((volta2.x - p.x).abs() < 1e-6 && (volta2.y - p.y).abs() < 1e-6);
            // Local -> global -> local também.
            let l = Ponto3::novo(12.3456789, -45.6789012, 1.0);
            let l2 = o.para_local(o.para_global(l));
            assert!((l2.x - l.x).abs() < 1e-6 && (l2.y - l.y).abs() < 1e-6);
        }
    }

    /// Vetor de posição (a partir da origem do sistema de coordenadas) de um ponto.
    fn posicao(p: Ponto2) -> Vetor2 {
        Vetor2::novo(p.x, p.y)
    }

    /// Área do triângulo pela fórmula do cadarço (soma de produtos vetoriais de posição).
    fn area_cadarco(a: Ponto2, b: Ponto2, c: Ponto2) -> f64 {
        0.5 * (posicao(a).vetorial(posicao(b))
            + posicao(b).vetorial(posicao(c))
            + posicao(c).vetorial(posicao(a)))
        .abs()
    }

    #[test]
    fn produto_vetorial_em_local_erra_menos_que_em_absoluto() {
        // Deslocamentos em unidades de 2^-10 m a partir do vértice A: todas as coordenadas
        // absolutas são exatamente representáveis e a área exata é conhecida em inteiros.
        const U: f64 = 1.0 / 1024.0;
        let (bx, by) = (2999_i64, 13_i64);
        let (cx, cy) = (-41_i64, 1777_i64);
        // Dobro da área = |bx*cy - by*cx| em unidades de 2^-20 m².
        let dobro_unidades = (bx * cy - by * cx).abs();
        let area_exata = 0.5 * (dobro_unidades as f64) / (1024.0 * 1024.0);
        let a = p2(GRANDE, GRANDE);
        let b = p2(GRANDE + (bx as f64) * U, GRANDE + (by as f64) * U);
        let c = p2(GRANDE + (cx as f64) * U, GRANDE + (cy as f64) * U);

        let erro_absoluto = (area_cadarco(a, b, c) - area_exata).abs();

        let o = Origem::nova(a);
        let Ok(o) = o else {
            assert!(o.is_ok());
            return;
        };
        let erro_local =
            (area_cadarco(o.para_local2(a), o.para_local2(b), o.para_local2(c)) - area_exata).abs();

        println!(
            "area exata = {area_exata} m2; erro em coordenada absoluta = {erro_absoluto:e} m2; \
             erro em coordenada local = {erro_local:e} m2"
        );
        assert!(erro_local < erro_absoluto);
        // Local é (praticamente) exato; absoluto perde mais que a tolerância de área.
        assert!(erro_local < tol::AREA);
        assert!(erro_absoluto > tol::AREA);
    }
}

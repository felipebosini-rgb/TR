//! Tabela do canal de desvio: uma linha por trecho (rampa do perfil), com o escoamento
//! uniforme da vazão de projeto.
//!
//! Montar a lista de trechos a partir do perfil longitudinal é tarefa do plugin e da CLI;
//! aqui entram trechos já prontos. A vazão de projeto é digitada pelo usuário (decisão Q11).

use crate::canal::{Canal, EstadoDoCanal};
use crate::secao::SecaoMolhada;
use civil_base::{Degeneracao, ErroCivil, Estaca, Grandeza, Invalida, tol};

/// Um trecho do canal: uma rampa do perfil, com declividade, `n` e seção constantes.
///
/// A seção da tabela vai só até a primeira berma (`altura_maxima`).
#[derive(Debug, Clone, Copy)]
pub struct TrechoDoCanal<S> {
    /// Estaca de início do trecho.
    pub estaca_inicio: Estaca,
    /// Estaca de fim do trecho (a jusante do início).
    pub estaca_fim: Estaca,
    /// Declividade de fundo do trecho, em m/m.
    pub declividade: f64,
    /// Rugosidade de Manning do trecho.
    pub n: f64,
    /// Seção do trecho.
    pub secao: S,
}

/// Uma linha da tabela: estacas, comprimento e o resultado do trecho.
///
/// Cada trecho falha sozinho: o erro de um não afeta as outras linhas.
#[derive(Debug, Clone, Copy)]
pub struct LinhaDaTabela {
    /// Estaca de início do trecho.
    pub estaca_inicio: Estaca,
    /// Estaca de fim do trecho.
    pub estaca_fim: Estaca,
    /// Comprimento do trecho, em m (`estaca_fim - estaca_inicio`; pode ser NaN ou negativo
    /// se as estacas forem inválidas, caso em que `resultado` é erro).
    pub comprimento: f64,
    /// Declividade de fundo do trecho, em m/m.
    pub declividade: f64,
    /// Estado do escoamento uniforme, ou o erro do trecho.
    pub resultado: Result<EstadoDoCanal, ErroCivil>,
    /// Perda de carga do trecho em escoamento uniforme, em m (`declividade × comprimento`);
    /// `None` se o trecho falhou.
    pub perda: Option<f64>,
}

/// Calcula a tabela do canal para a vazão de projeto `vazao`, em m³/s.
///
/// Devolve uma [`LinhaDaTabela`] por trecho, na mesma ordem. Em cada linha, `resultado` traz:
/// - o estado do escoamento uniforme (profundidade normal, crítica, Froude etc.);
/// - `ForaDoAlcance` se a vazão não couber na seção do trecho (`AcimaDaCapacidade` do canal
///   vira `ForaDoAlcance` aqui, porque a seção da tabela vai só até a primeira berma);
/// - `EntradaInvalida(NaoFinito(Estaca))` se uma estaca for NaN ou infinita;
/// - `EntradaInvalida(ForaDaFaixa(Estaca))` se a estaca de fim for anterior à de início;
/// - `Degenerada(SegmentoNulo)` se o comprimento for nulo (`tol::nulo_comprimento`);
/// - os erros de entrada de [`Canal::novo`] (`n`, declividade) e de
///   [`Canal::profundidade_normal`] (vazão inválida).
///
/// A perda do trecho em uniforme é `declividade × comprimento`.
#[must_use]
pub fn tabela_do_canal<S: SecaoMolhada>(
    trechos: &[TrechoDoCanal<S>],
    vazao: f64,
) -> Vec<LinhaDaTabela> {
    trechos
        .iter()
        .map(|trecho| {
            let comprimento = trecho.estaca_fim.metros() - trecho.estaca_inicio.metros();
            let resultado = calcular_trecho(trecho, comprimento, vazao);
            let perda = resultado
                .is_ok()
                .then_some(trecho.declividade * comprimento);
            LinhaDaTabela {
                estaca_inicio: trecho.estaca_inicio,
                estaca_fim: trecho.estaca_fim,
                comprimento,
                declividade: trecho.declividade,
                resultado,
                perda,
            }
        })
        .collect()
}

fn calcular_trecho<S: SecaoMolhada>(
    trecho: &TrechoDoCanal<S>,
    comprimento: f64,
    vazao: f64,
) -> Result<EstadoDoCanal, ErroCivil> {
    if !(trecho.estaca_inicio.metros().is_finite() && trecho.estaca_fim.metros().is_finite()) {
        return Err(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
            Grandeza::Estaca,
        )));
    }
    if tol::nulo_comprimento(comprimento) {
        return Err(ErroCivil::Degenerada(Degeneracao::SegmentoNulo));
    }
    if comprimento < 0.0 {
        return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
            Grandeza::Estaca,
        )));
    }
    let canal = Canal::novo(&trecho.secao, trecho.n, trecho.declividade)?;
    match canal.estado(vazao) {
        Err(ErroCivil::AcimaDaCapacidade) => Err(ErroCivil::ForaDoAlcance),
        outro => outro,
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::secao::Retangular;

    fn trecho(ini: f64, fim: f64, decl: f64, altura: f64) -> TrechoDoCanal<Retangular> {
        TrechoDoCanal {
            estaca_inicio: Estaca(ini),
            estaca_fim: Estaca(fim),
            declividade: decl,
            n: 0.014,
            secao: Retangular::nova(5.0, altura).unwrap(),
        }
    }

    #[test]
    fn linhas_na_ordem_com_comprimento_e_perda() {
        let trechos = [
            trecho(0.0, 100.0, 0.001, 3.0),
            trecho(100.0, 250.0, 0.002, 3.0),
        ];
        let t = tabela_do_canal(&trechos, 8.0);
        assert_eq!(t.len(), 2);
        assert!((t[0].comprimento - 100.0).abs() < 1e-12);
        assert!((t[1].comprimento - 150.0).abs() < 1e-12);
        assert!((t[0].estaca_fim.metros() - 100.0).abs() < 1e-12);
        assert!((t[0].perda.unwrap() - 0.1).abs() < 1e-12);
        assert!((t[1].perda.unwrap() - 0.3).abs() < 1e-12);
        assert!((t[1].declividade - 0.002).abs() < 1e-15);
        let e0 = t[0].resultado.unwrap();
        let e1 = t[1].resultado.unwrap();
        // Declive maior, lâmina menor.
        assert!(e1.profundidade_normal < e0.profundidade_normal);
    }

    #[test]
    fn trecho_fora_do_alcance_nao_derruba_os_outros() {
        let trechos = [
            trecho(0.0, 100.0, 0.001, 3.0),
            trecho(100.0, 200.0, 0.001, 0.2), // seção baixa demais: não comporta a vazão
            trecho(200.0, 300.0, 0.001, 3.0),
        ];
        let t = tabela_do_canal(&trechos, 8.0);
        assert!(t[0].resultado.is_ok());
        assert_eq!(t[1].resultado.unwrap_err(), ErroCivil::ForaDoAlcance);
        assert!(t[1].perda.is_none());
        assert!(t[2].resultado.is_ok());
        assert!((t[1].comprimento - 100.0).abs() < 1e-12);
    }

    #[test]
    fn estacas_invalidas_falham_so_no_proprio_trecho() {
        let trechos = [
            trecho(100.0, 100.0, 0.001, 3.0),  // comprimento zero
            trecho(100.0, 50.0, 0.001, 3.0),   // invertido
            trecho(0.0, f64::NAN, 0.001, 3.0), // NaN
            trecho(0.0, f64::INFINITY, 0.001, 3.0),
            trecho(0.0, 100.0, 0.001, 3.0),
        ];
        let t = tabela_do_canal(&trechos, 8.0);
        assert_eq!(
            t[0].resultado.unwrap_err(),
            ErroCivil::Degenerada(Degeneracao::SegmentoNulo)
        );
        assert_eq!(
            t[1].resultado.unwrap_err(),
            ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(Grandeza::Estaca))
        );
        assert_eq!(
            t[2].resultado.unwrap_err(),
            ErroCivil::EntradaInvalida(Invalida::NaoFinito(Grandeza::Estaca))
        );
        assert_eq!(
            t[3].resultado.unwrap_err(),
            ErroCivil::EntradaInvalida(Invalida::NaoFinito(Grandeza::Estaca))
        );
        assert!(t[4].resultado.is_ok());
        assert!(t[0].perda.is_none() && t[1].perda.is_none() && t[2].perda.is_none());
    }

    #[test]
    fn declividade_nula_ou_adversa_e_vazao_invalida_por_trecho() {
        let trechos = [
            trecho(0.0, 100.0, 0.0, 3.0),
            trecho(0.0, 100.0, -0.001, 3.0),
            trecho(0.0, 100.0, 0.001, 3.0),
        ];
        let np = ErroCivil::EntradaInvalida(Invalida::NaoPositivo(Grandeza::Declividade));
        let t = tabela_do_canal(&trechos, 8.0);
        assert_eq!(t[0].resultado.unwrap_err(), np);
        assert_eq!(t[1].resultado.unwrap_err(), np);
        assert!(t[2].resultado.is_ok());
        let sem_vazao = tabela_do_canal(&trechos, 0.0);
        assert!(sem_vazao.iter().all(|l| l.resultado.is_err()));
        let nan = tabela_do_canal(&trechos, f64::NAN);
        assert!(nan[2].resultado.is_err());
    }

    #[test]
    fn tabela_vazia() {
        let vazia: [TrechoDoCanal<Retangular>; 0] = [];
        assert!(tabela_do_canal(&vazia, 8.0).is_empty());
    }
}

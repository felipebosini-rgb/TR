//! Corredor de ensecadeira: aplica [`SecaoTipoEnsecadeira`] ao longo do eixo, nas estacas
//! de cálculo, com cota de crista fixa ou interpolada de um perfil longitudinal.
//!
//! Não gera TIN nem superfície final nesta versão.

use std::fmt;

use civil_alinhamento::{Eixo, Perfil};
use civil_base::{ErroCivil, Estaca, ForaDoDominio, Invalida, Ponto2, tol};
use civil_superficie::Tin;

use crate::corredor::ErroNoCorredor;
use crate::ensecadeira::{
    AvisoEnsecadeira, CristaEnsecadeira, SecaoEnsecadeira, SecaoTipoEnsecadeira,
};
use crate::parametros::Lado;
use crate::perfil::PerfilTransversal;
use crate::secao::ErroNaSecao;

/// Uma seção de ensecadeira calculada no corredor.
#[derive(Debug, Clone)]
pub struct SecaoEnsecadeiraNoCorredor {
    /// Estaca da seção.
    pub estaca: Estaca,
    /// Ponto do eixo em coordenada local do terreno.
    pub ponto: Ponto2,
    /// Azimute do eixo, em rad, a partir do norte, sentido horário.
    pub azimute: f64,
    /// Cota da crista utilizada nesta estaca, em m.
    pub cota_crista: f64,
    /// Resultado do cálculo transversal da ensecadeira.
    pub secao: SecaoEnsecadeira,
}

/// Aviso emitido em uma estaca do corredor de ensecadeira.
#[derive(Debug, Clone, Copy)]
pub struct AvisoCorredorEnsecadeira {
    /// Estaca em que o aviso ocorreu.
    pub estaca: Estaca,
    /// Aviso da seção.
    pub aviso: AvisoEnsecadeira,
}

impl fmt::Display for AvisoCorredorEnsecadeira {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "estaca {:.3} m: {}", self.estaca.metros(), self.aviso)
    }
}

/// Corredor calculado de uma ensecadeira: seções por estaca e avisos.
#[derive(Debug, Clone)]
pub struct CorredorEnsecadeira {
    secoes: Vec<SecaoEnsecadeiraNoCorredor>,
    avisos: Vec<AvisoCorredorEnsecadeira>,
}

fn erro(estaca: Estaca, lado: Option<Lado>, erro: ErroCivil) -> ErroNoCorredor {
    ErroNoCorredor {
        estaca: Some(estaca),
        outra_estaca: None,
        lado,
        erro,
    }
}

/// Direção à direita (jusante, `x > 0`) do eixo para o azimute dado (norte = +y, horário).
fn direita(azimute: f64) -> (f64, f64) {
    (azimute.cos(), -azimute.sin())
}

impl CorredorEnsecadeira {
    /// Calcula as seções da ensecadeira nas estacas dadas, cortando o `terreno` e (se
    /// informada) a superfície de `rocha` pela normal ao eixo em cada estaca.
    ///
    /// - Quando `secao.crista()` é [`CristaEnsecadeira::CotaFixa`], `perfil` pode ser `None`.
    /// - Quando `secao.crista()` é [`CristaEnsecadeira::Perfil`], `perfil` deve ser `Some` e
    ///   cobrir todas as estacas.
    ///
    /// # Erros (com estaca e lado quando aplicável)
    /// - `EntradaInvalida(ElementosInsuficientes)`: menos de duas estacas, ou crista por perfil
    ///   sem perfil fornecido;
    /// - `EntradaInvalida(EstacasNaoCrescentes)`: estacas não finitas ou fora de ordem;
    /// - `TrincheiraSemRocha`: ensecadeira com trincheira sem superfície de rocha;
    /// - `ForaDoDominio(EstacaForaDoEixo)`: estaca fora do eixo ou do perfil;
    /// - `ForaDoDominio(PontoForaDaSuperficie)`: terreno (ou rocha sob a trincheira) não cobre
    ///   a seção na estaca;
    /// - `TaludeNaoFecha`: pé do talude ou parede da trincheira não fecha dentro de `faixa_busca`.
    pub fn calcular<E: Eixo + ?Sized, P: Perfil + ?Sized>(
        eixo: &E,
        perfil: Option<&P>,
        terreno: &Tin,
        rocha: Option<&Tin>,
        secao: &SecaoTipoEnsecadeira,
        estacas: &[Estaca],
    ) -> Result<CorredorEnsecadeira, ErroNoCorredor> {
        let primeira = estacas.first().copied();
        if estacas.len() < 2 {
            return Err(ErroNoCorredor {
                estaca: primeira,
                outra_estaca: None,
                lado: None,
                erro: ErroCivil::EntradaInvalida(Invalida::ElementosInsuficientes),
            });
        }
        for par in estacas.windows(2) {
            if let [a, b] = par
                && (b.metros() - a.metros() <= tol::COMPRIMENTO
                    || !(a.metros().is_finite() && b.metros().is_finite()))
            {
                return Err(erro(
                    *b,
                    None,
                    ErroCivil::EntradaInvalida(Invalida::EstacasNaoCrescentes),
                ));
            }
        }

        // Falha antecipada se trincheira foi pedida sem superfície de rocha no projeto.
        if secao.trincheira().is_some() && rocha.is_none() {
            return Err(ErroNoCorredor {
                estaca: None,
                outra_estaca: None,
                lado: None,
                erro: ErroCivil::TrincheiraSemRocha,
            });
        }

        if matches!(secao.crista(), CristaEnsecadeira::Perfil(_)) && perfil.is_none() {
            return Err(ErroNoCorredor {
                estaca: primeira,
                outra_estaca: None,
                lado: None,
                erro: ErroCivil::EntradaInvalida(Invalida::ElementosInsuficientes),
            });
        }

        let faixa = secao.faixa_busca();
        let origem = terreno.origem();
        let mut secoes = Vec::with_capacity(estacas.len());
        let mut avisos = Vec::new();

        for &e in estacas {
            let pe = eixo.ponto(e).map_err(|x| erro(e, None, x))?;
            let cota_crista = match secao.crista() {
                CristaEnsecadeira::CotaFixa(z_c) => *z_c,
                CristaEnsecadeira::Perfil(_) => {
                    perfil.and_then(|p| p.cota(e)).ok_or_else(|| {
                        erro(
                            e,
                            None,
                            ErroCivil::ForaDoDominio(ForaDoDominio::EstacaForaDoEixo),
                        )
                    })?
                }
            };

            let n = direita(pe.azimute);
            let a = Ponto2::novo(pe.ponto.x - faixa * n.0, pe.ponto.y - faixa * n.1);
            let b = Ponto2::novo(pe.ponto.x + faixa * n.0, pe.ponto.y + faixa * n.1);
            let para_afastamento = |l: Vec<Ponto2>| {
                l.into_iter()
                    .map(|p| Ponto2::novo(p.x - faixa, p.y))
                    .collect::<Vec<_>>()
            };

            let trechos = terreno.cortar(a, b).map_err(|x| erro(e, None, x))?;
            let t = trechos
                .into_iter()
                .map(para_afastamento)
                .find(|l| {
                    l.first().is_some_and(|p| p.x <= tol::COMPRIMENTO)
                        && l.last().is_some_and(|p| p.x >= -tol::COMPRIMENTO)
                })
                .ok_or_else(|| {
                    erro(
                        e,
                        None,
                        ErroCivil::ForaDoDominio(ForaDoDominio::PontoForaDaSuperficie),
                    )
                })?;

            let r: Vec<Vec<Ponto2>> = match rocha {
                Some(rocha_tin) => {
                    let conv = |p: Ponto2| rocha_tin.origem().para_local2(origem.para_global2(p));
                    rocha_tin
                        .cortar(conv(a), conv(b))
                        .map_err(|x| erro(e, None, x))?
                        .into_iter()
                        .map(para_afastamento)
                        .collect()
                }
                None => Vec::new(),
            };

            let perfil_t = PerfilTransversal::novo(t, r).map_err(|x| erro(e, None, x))?;
            let s = secao
                .montar(&perfil_t, cota_crista)
                .map_err(|ErroNaSecao { lado, erro: x }| erro(e, lado, x))?;

            for &aviso in s.avisos() {
                avisos.push(AvisoCorredorEnsecadeira { estaca: e, aviso });
            }

            secoes.push(SecaoEnsecadeiraNoCorredor {
                estaca: e,
                ponto: pe.ponto,
                azimute: pe.azimute,
                cota_crista,
                secao: s,
            });
        }

        Ok(CorredorEnsecadeira { secoes, avisos })
    }

    /// Seções calculadas, em ordem crescente de estaca.
    pub fn secoes(&self) -> &[SecaoEnsecadeiraNoCorredor] {
        &self.secoes
    }

    /// Avisos acumulados de todas as seções do corredor.
    pub fn avisos(&self) -> &[AvisoCorredorEnsecadeira] {
        &self.avisos
    }
}

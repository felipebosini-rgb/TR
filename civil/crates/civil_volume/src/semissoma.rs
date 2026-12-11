//! Semissoma por estaca.

use civil_base::{ErroCivil, Grandeza, Invalida, tol};
use civil_secao::AreasSecao;

use crate::entrada::EntradaVolume;
use crate::relatorio::{AvisoVolume, LinhaVolume, MetodoVolume, RelatorioVolume, Volumes};
use crate::soma::SomaCompensada;

/// Uma distância é "grande" se passa deste fator vezes a mediana das distâncias entre
/// seções vizinhas (sinal de estaca faltando).
pub const FATOR_DISTANCIA_GRANDE: f64 = 4.0;

/// Contrato de um método de volume.
pub trait MetodoDeVolume {
    /// Calcula o relatório de volume da entrada.
    ///
    /// # Erros
    /// Dependem do método; ver [`SemissomaPorEstaca`].
    fn calcular(&self, entrada: &EntradaVolume) -> Result<RelatorioVolume, ErroCivil>;
}

/// Semissoma por estaca: o volume entre duas seções vizinhas é a média das áreas vezes a
/// distância entre as estacas (no eixo, sem correção de curvatura), para corte total, corte
/// em solo, corte em rocha, aterro e revestimento. Os acumulados usam soma compensada
/// (Neumaier), então não dependem da ordem de grandeza das parcelas.
///
/// É exata se a área varia linearmente com a estaca entre as seções. Usa a área oficial da
/// seção (`SecaoCalculada::areas`), sem descontar a cunha da TIN. Sem empolamento.
#[derive(Debug, Clone, Copy, Default)]
pub struct SemissomaPorEstaca;

impl MetodoDeVolume for SemissomaPorEstaca {
    /// # Erros
    /// - `EntradaInvalida(ForaDaFaixa(Volume))`: algum volume (parcial ou acumulado) que
    ///   não cabe em `f64` (áreas ou distâncias absurdas).
    fn calcular(&self, entrada: &EntradaVolume) -> Result<RelatorioVolume, ErroCivil> {
        let secoes = entrada.secoes();
        let mut acumuladores = [SomaCompensada::nova(); 5];
        let mut linhas: Vec<LinhaVolume> = Vec::with_capacity(secoes.len());
        let mut distancias: Vec<f64> = Vec::with_capacity(secoes.len().saturating_sub(1));
        let mut anterior: Option<&(civil_base::Estaca, AreasSecao)> = None;
        for secao in secoes {
            let (estaca, areas) = secao;
            let parcial = match anterior {
                None => [0.0; 5],
                Some((estaca_anterior, areas_anteriores)) => {
                    let d = estaca.metros() - estaca_anterior.metros();
                    distancias.push(d);
                    let mut p = [0.0; 5];
                    for (valor, (a, b)) in p
                        .iter_mut()
                        .zip(em_lista(areas_anteriores).into_iter().zip(em_lista(areas)))
                    {
                        *valor = 0.5 * (a + b) * d;
                    }
                    p
                }
            };
            let mut acumulado = [0.0; 5];
            for ((acc, soma), p) in acumulado
                .iter_mut()
                .zip(acumuladores.iter_mut())
                .zip(parcial)
            {
                soma.somar(p);
                *acc = soma.valor();
            }
            if !parcial
                .iter()
                .chain(acumulado.iter())
                .all(|v| v.is_finite())
            {
                return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
                    Grandeza::Volume,
                )));
            }
            linhas.push(LinhaVolume {
                estaca: *estaca,
                areas: *areas,
                parcial: Volumes::de_lista(parcial),
                acumulado: Volumes::de_lista(acumulado),
            });
            anterior = Some(secao);
        }
        let totais = linhas.last().map_or_else(Volumes::default, |l| l.acumulado);
        Ok(RelatorioVolume {
            metodo: MetodoVolume::Semissoma,
            linhas,
            totais,
            avisos: avisos(entrada, &distancias),
            material_revestimento: entrada.material_revestimento().map(str::to_owned),
        })
    }
}

/// As cinco áreas na ordem de [`Volumes::como_lista`].
fn em_lista(a: &AreasSecao) -> [f64; 5] {
    [
        a.corte_total,
        a.corte_solo,
        a.corte_rocha,
        a.aterro,
        a.revestimento,
    ]
}

fn avisos(entrada: &EntradaVolume, distancias: &[f64]) -> Vec<AvisoVolume> {
    let secoes = entrada.secoes();
    let mut avisos = Vec::new();
    if secoes.len() == 1 {
        avisos.push(AvisoVolume::UmaEstacaSo);
    }
    if secoes.iter().all(|(_, a)| tol::nulo_area(a.revestimento)) {
        avisos.push(AvisoVolume::SemRevestimento);
    }
    if let Some(mediana) = mediana(distancias) {
        for (d, (estaca, _)) in distancias.iter().zip(secoes.iter().skip(1)) {
            if *d > FATOR_DISTANCIA_GRANDE * mediana {
                avisos.push(AvisoVolume::DistanciaGrande { estaca: *estaca });
            }
        }
    }
    avisos
}

/// Mediana (média dos dois do meio se o número de valores é par); `None` se vazio.
pub(crate) fn mediana(valores: &[f64]) -> Option<f64> {
    let mut ordenados = valores.to_vec();
    ordenados.sort_by(f64::total_cmp);
    let n = ordenados.len();
    let meio = n / 2;
    if n == 0 {
        None
    } else if n % 2 == 1 {
        ordenados.get(meio).copied()
    } else {
        let a = ordenados.get(meio - 1)?;
        let b = ordenados.get(meio)?;
        Some(0.5 * (a + b))
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn mediana_de_impar_par_e_vazio() {
        assert!(mediana(&[]).is_none());
        assert_eq!(mediana(&[3.0]).map(f64::to_bits), Some(3.0_f64.to_bits()));
        assert_eq!(
            mediana(&[5.0, 1.0, 3.0]).map(f64::to_bits),
            Some(3.0_f64.to_bits())
        );
        assert_eq!(
            mediana(&[4.0, 1.0, 2.0, 10.0]).map(f64::to_bits),
            Some(3.0_f64.to_bits())
        );
    }
}

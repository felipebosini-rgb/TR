//! Volumes de ensecadeira por semissoma por estaca, separados por material de aterro,
//! limpeza e escavação de trincheira, acumulados com soma compensada de Neumaier.

use civil_base::{ErroCivil, Estaca, Grandeza, Invalida, tol};
use civil_secao::CorredorEnsecadeira;

use crate::relatorio::{AvisoVolume, MetodoVolume};
use crate::semissoma::{FATOR_DISTANCIA_GRANDE, SemissomaPorEstaca, mediana};
use crate::soma::SomaCompensada;

/// Áreas de uma seção de ensecadeira, em m², alinhadas com a lista de materiais da entrada.
#[derive(Debug, Clone)]
pub struct AreasSecaoEnsecadeira {
    /// Áreas de aterro por material, em m² (mesma ordem de [`EntradaVolumeEnsecadeira::materiais`]).
    pub materiais: Vec<f64>,
    /// Área de limpeza do terreno, em m².
    pub limpeza: f64,
    /// Área de escavação da trincheira de vedação, em m².
    pub trincheira: f64,
}

impl AreasSecaoEnsecadeira {
    /// Soma das áreas de todos os materiais de aterro, em m².
    pub fn aterro_total(&self) -> f64 {
        let mut s = SomaCompensada::nova();
        for &a in &self.materiais {
            s.somar(a);
        }
        s.valor()
    }
}

/// Entrada validada para cálculo de volume de ensecadeira por semissoma.
#[derive(Debug, Clone)]
pub struct EntradaVolumeEnsecadeira {
    materiais: Vec<String>,
    secoes: Vec<(Estaca, AreasSecaoEnsecadeira)>,
}

impl EntradaVolumeEnsecadeira {
    /// Valida e guarda os nomes dos materiais e a lista de seções em ordem crescente de estaca.
    ///
    /// # Erros
    /// - `EntradaInvalida(ElementosInsuficientes)`: lista de seções vazia ou vetor de áreas de
    ///   materiais com tamanho diferente de `materiais.len()`;
    /// - `EntradaInvalida(EstacasNaoCrescentes)`: estaca não finita ou não estritamente crescente;
    /// - `EntradaInvalida(NaoFinito(Area))`: alguma área NaN ou infinita;
    /// - `EntradaInvalida(ForaDaFaixa(Area))`: alguma área menor que `-tol::AREA`.
    pub fn nova(
        materiais: Vec<String>,
        secoes: Vec<(Estaca, AreasSecaoEnsecadeira)>,
    ) -> Result<EntradaVolumeEnsecadeira, ErroCivil> {
        if secoes.is_empty() {
            return Err(ErroCivil::EntradaInvalida(Invalida::ElementosInsuficientes));
        }
        let n_mat = materiais.len();
        let mut limpas = Vec::with_capacity(secoes.len());
        for (estaca, areas) in secoes {
            let e = estaca.metros();
            let anterior = limpas
                .last()
                .map(|(a, _): &(Estaca, AreasSecaoEnsecadeira)| a.metros());
            if !(e.is_finite() && anterior.is_none_or(|a| e - a > tol::COMPRIMENTO)) {
                return Err(ErroCivil::EntradaInvalida(Invalida::EstacasNaoCrescentes));
            }
            if areas.materiais.len() != n_mat {
                return Err(ErroCivil::EntradaInvalida(Invalida::ElementosInsuficientes));
            }
            let mats = areas
                .materiais
                .into_iter()
                .map(area_valida)
                .collect::<Result<Vec<_>, _>>()?;
            let limpa = AreasSecaoEnsecadeira {
                materiais: mats,
                limpeza: area_valida(areas.limpeza)?,
                trincheira: area_valida(areas.trincheira)?,
            };
            limpas.push((estaca, limpa));
        }
        Ok(EntradaVolumeEnsecadeira {
            materiais,
            secoes: limpas,
        })
    }

    /// Constrói a entrada diretamente a partir de um [`CorredorEnsecadeira`] calculado.
    ///
    /// # Erros
    /// Os de [`EntradaVolumeEnsecadeira::nova`].
    pub fn do_corredor(
        corredor: &CorredorEnsecadeira,
    ) -> Result<EntradaVolumeEnsecadeira, ErroCivil> {
        let Some(primeira) = corredor.secoes().first() else {
            return Err(ErroCivil::EntradaInvalida(Invalida::ElementosInsuficientes));
        };
        let materiais: Vec<String> = primeira
            .secao
            .areas_materiais()
            .iter()
            .map(|a| a.material.clone())
            .collect();
        let secoes = corredor
            .secoes()
            .iter()
            .map(|s| {
                let mats = materiais.iter().map(|m| s.secao.area_material(m)).collect();
                (
                    s.estaca,
                    AreasSecaoEnsecadeira {
                        materiais: mats,
                        limpeza: s.secao.area_limpeza(),
                        trincheira: s.secao.area_trincheira(),
                    },
                )
            })
            .collect();
        EntradaVolumeEnsecadeira::nova(materiais, secoes)
    }

    /// Nomes dos materiais de aterro, em ordem determinística.
    pub fn materiais(&self) -> &[String] {
        &self.materiais
    }

    /// Seções validadas (estaca e áreas), em ordem crescente de estaca.
    pub fn secoes(&self) -> &[(Estaca, AreasSecaoEnsecadeira)] {
        &self.secoes
    }
}

/// Volumes de ensecadeira (parciais, acumulados ou totais), em m³.
#[derive(Debug, Clone)]
pub struct VolumesEnsecadeira {
    /// Volumes de aterro por material, em m³ (alinhados com [`RelatorioVolumeEnsecadeira::materiais`]).
    pub materiais: Vec<f64>,
    /// Volume de escavação da limpeza, em m³.
    pub limpeza: f64,
    /// Volume de escavação da trincheira de vedação, em m³.
    pub trincheira: f64,
}

impl VolumesEnsecadeira {
    fn zerado(n_mat: usize) -> Self {
        Self {
            materiais: vec![0.0; n_mat],
            limpeza: 0.0,
            trincheira: 0.0,
        }
    }

    /// Soma dos volumes de todos os materiais de aterro, em m³.
    pub fn aterro_total(&self) -> f64 {
        let mut s = SomaCompensada::nova();
        for &v in &self.materiais {
            s.somar(v);
        }
        s.valor()
    }
}

/// Uma linha do relatório de volume de ensecadeira (uma estaca).
#[derive(Debug, Clone)]
pub struct LinhaVolumeEnsecadeira {
    /// Estaca da seção.
    pub estaca: Estaca,
    /// Áreas da seção nesta estaca, em m².
    pub areas: AreasSecaoEnsecadeira,
    /// Volumes parciais entre a estaca anterior e esta, em m³ (zero na primeira).
    pub parcial: VolumesEnsecadeira,
    /// Volumes acumulados desde a primeira estaca até esta, em m³.
    pub acumulado: VolumesEnsecadeira,
}

/// Relatório de volume da ensecadeira por semissoma por estaca.
#[derive(Debug, Clone)]
pub struct RelatorioVolumeEnsecadeira {
    /// Método utilizado (sempre [`MetodoVolume::Semissoma`]).
    pub metodo: MetodoVolume,
    /// Nomes dos materiais de aterro, em ordem determinística.
    pub materiais: Vec<String>,
    /// Linhas por estaca, em ordem crescente.
    pub linhas: Vec<LinhaVolumeEnsecadeira>,
    /// Totais acumulados finais, em m³.
    pub totais: VolumesEnsecadeira,
    /// Avisos do cálculo de volume.
    pub avisos: Vec<AvisoVolume>,
}

impl RelatorioVolumeEnsecadeira {
    /// Volume total acumulado de um material de aterro específico, em m³ (`0.0` se ausente).
    pub fn total_material(&self, material: &str) -> f64 {
        self.materiais
            .iter()
            .position(|m| m == material)
            .and_then(|i| self.totais.materiais.get(i).copied())
            .unwrap_or(0.0)
    }

    /// Volume total acumulado de todos os materiais de aterro, em m³.
    pub fn total_aterro(&self) -> f64 {
        self.totais.aterro_total()
    }

    /// Volume total acumulado de limpeza, em m³.
    pub fn total_limpeza(&self) -> f64 {
        self.totais.limpeza
    }

    /// Volume total acumulado de escavação da trincheira, em m³.
    pub fn total_trincheira(&self) -> f64 {
        self.totais.trincheira
    }
}

impl SemissomaPorEstaca {
    /// Calcula os volumes de uma ensecadeira por semissoma por estaca, com soma compensada
    /// de Neumaier por material, limpeza e trincheira.
    ///
    /// # Erros
    /// - `EntradaInvalida(ForaDaFaixa(Volume))`: algum volume parcial ou acumulado não finito.
    pub fn calcular_ensecadeira(
        &self,
        entrada: &EntradaVolumeEnsecadeira,
    ) -> Result<RelatorioVolumeEnsecadeira, ErroCivil> {
        let secoes = entrada.secoes();
        let n_mat = entrada.materiais().len();
        let mut acc_mats = vec![SomaCompensada::nova(); n_mat];
        let mut acc_limpeza = SomaCompensada::nova();
        let mut acc_trincheira = SomaCompensada::nova();
        let mut linhas = Vec::with_capacity(secoes.len());
        let mut distancias = Vec::with_capacity(secoes.len().saturating_sub(1));
        let mut anterior: Option<&(Estaca, AreasSecaoEnsecadeira)> = None;

        for secao in secoes {
            let (estaca, areas) = secao;
            let parcial = match anterior {
                None => VolumesEnsecadeira::zerado(n_mat),
                Some((est_ant, areas_ant)) => {
                    let d = estaca.metros() - est_ant.metros();
                    distancias.push(d);
                    let mats: Vec<f64> = areas_ant
                        .materiais
                        .iter()
                        .zip(&areas.materiais)
                        .map(|(&a, &b)| 0.5 * (a + b) * d)
                        .collect();
                    VolumesEnsecadeira {
                        materiais: mats,
                        limpeza: 0.5 * (areas_ant.limpeza + areas.limpeza) * d,
                        trincheira: 0.5 * (areas_ant.trincheira + areas.trincheira) * d,
                    }
                }
            };

            let mut acum_mats = Vec::with_capacity(n_mat);
            for (acc, &p) in acc_mats.iter_mut().zip(&parcial.materiais) {
                acc.somar(p);
                acum_mats.push(acc.valor());
            }
            acc_limpeza.somar(parcial.limpeza);
            acc_trincheira.somar(parcial.trincheira);

            let acumulado = VolumesEnsecadeira {
                materiais: acum_mats,
                limpeza: acc_limpeza.valor(),
                trincheira: acc_trincheira.valor(),
            };

            let tudo_finito = parcial.materiais.iter().all(|v| v.is_finite())
                && parcial.limpeza.is_finite()
                && parcial.trincheira.is_finite()
                && acumulado.materiais.iter().all(|v| v.is_finite())
                && acumulado.limpeza.is_finite()
                && acumulado.trincheira.is_finite();
            if !tudo_finito {
                return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
                    Grandeza::Volume,
                )));
            }

            linhas.push(LinhaVolumeEnsecadeira {
                estaca: *estaca,
                areas: areas.clone(),
                parcial,
                acumulado,
            });
            anterior = Some(secao);
        }

        let totais = linhas.last().map_or_else(
            || VolumesEnsecadeira::zerado(n_mat),
            |l| l.acumulado.clone(),
        );

        let mut avisos = Vec::new();
        if secoes.len() == 1 {
            avisos.push(AvisoVolume::UmaEstacaSo);
        }
        if let Some(med) = mediana(&distancias) {
            for (d, (estaca, _)) in distancias.iter().zip(secoes.iter().skip(1)) {
                if *d > FATOR_DISTANCIA_GRANDE * med {
                    avisos.push(AvisoVolume::DistanciaGrande { estaca: *estaca });
                }
            }
        }

        Ok(RelatorioVolumeEnsecadeira {
            metodo: MetodoVolume::Semissoma,
            materiais: entrada.materiais().to_vec(),
            linhas,
            totais,
            avisos,
        })
    }
}

fn area_valida(a: f64) -> Result<f64, ErroCivil> {
    if !a.is_finite() {
        return Err(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
            Grandeza::Area,
        )));
    }
    if a < -tol::AREA {
        return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
            Grandeza::Area,
        )));
    }
    Ok(a.max(0.0))
}

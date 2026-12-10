//! Volumes de barragem de aterro por semissoma por estaca, separados por material de aterro
//! (tapete, zonas medidas/polilinha, proteções, trincheira e casca), limpeza, trincheira,
//! tapete, proteção de montante, proteção de jusante e casca, acumulados com soma compensada
//! de Neumaier.

use civil_base::{ErroCivil, Estaca, Grandeza, Invalida, tol};
use civil_secao::CorredorBarragemAterro;

use crate::relatorio::{AvisoVolume, MetodoVolume};
use crate::semissoma::{FATOR_DISTANCIA_GRANDE, SemissomaPorEstaca, mediana};
use crate::soma::SomaCompensada;

/// Áreas de uma seção de barragem de aterro, em m², alinhadas com a lista de materiais da entrada.
#[derive(Debug, Clone)]
pub struct AreasSecaoBarragemAterro {
    /// Áreas de aterro por material, em m² (mesma ordem de [`EntradaVolumeBarragemAterro::materiais`]).
    pub materiais: Vec<f64>,
    /// Área de limpeza do terreno, em m².
    pub limpeza: f64,
    /// Área de escavação da trincheira de vedação, em m².
    pub trincheira: f64,
    /// Área do tapete drenante na base, em m².
    pub tapete: f64,
    /// Área da proteção superficial de montante, em m².
    pub protecao_montante: f64,
    /// Área da proteção superficial de jusante, em m².
    pub protecao_jusante: f64,
    /// Área da casca externa, em m².
    pub casca: f64,
}

impl AreasSecaoBarragemAterro {
    /// Soma das áreas de todos os materiais de aterro (incluindo trincheira), em m².
    pub fn aterro_total(&self) -> f64 {
        let mut s = SomaCompensada::nova();
        for &a in &self.materiais {
            s.somar(a);
        }
        s.valor()
    }
}

/// Entrada validada para cálculo de volume de barragem de aterro por semissoma.
#[derive(Debug, Clone)]
pub struct EntradaVolumeBarragemAterro {
    materiais: Vec<String>,
    secoes: Vec<(Estaca, AreasSecaoBarragemAterro)>,
}

impl EntradaVolumeBarragemAterro {
    /// Valida e guarda os nomes dos materiais e a lista de seções em ordem crescente de estaca.
    pub fn nova(
        materiais: Vec<String>,
        secoes: Vec<(Estaca, AreasSecaoBarragemAterro)>,
    ) -> Result<EntradaVolumeBarragemAterro, ErroCivil> {
        if secoes.is_empty() {
            return Err(ErroCivil::EntradaInvalida(Invalida::ElementosInsuficientes));
        }
        let n_mat = materiais.len();
        let mut limpas = Vec::with_capacity(secoes.len());
        for (estaca, areas) in secoes {
            let e = estaca.metros();
            let anterior = limpas
                .last()
                .map(|(a, _): &(Estaca, AreasSecaoBarragemAterro)| a.metros());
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
            let limpa = AreasSecaoBarragemAterro {
                materiais: mats,
                limpeza: area_valida(areas.limpeza)?,
                trincheira: area_valida(areas.trincheira)?,
                tapete: area_valida(areas.tapete)?,
                protecao_montante: area_valida(areas.protecao_montante)?,
                protecao_jusante: area_valida(areas.protecao_jusante)?,
                casca: area_valida(areas.casca)?,
            };
            limpas.push((estaca, limpa));
        }
        Ok(EntradaVolumeBarragemAterro {
            materiais,
            secoes: limpas,
        })
    }

    /// Constrói a entrada diretamente a partir de um [`CorredorBarragemAterro`] calculado.
    pub fn do_corredor(
        corredor: &CorredorBarragemAterro,
    ) -> Result<EntradaVolumeBarragemAterro, ErroCivil> {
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
                    AreasSecaoBarragemAterro {
                        materiais: mats,
                        limpeza: s.secao.area_limpeza(),
                        trincheira: s.secao.area_trincheira(),
                        tapete: s.secao.area_tapete(),
                        protecao_montante: s.secao.area_protecao_montante(),
                        protecao_jusante: s.secao.area_protecao_jusante(),
                        casca: s.secao.area_casca(),
                    },
                )
            })
            .collect();
        EntradaVolumeBarragemAterro::nova(materiais, secoes)
    }

    /// Nomes dos materiais de aterro, em ordem determinística.
    pub fn materiais(&self) -> &[String] {
        &self.materiais
    }

    /// Seções validadas (estaca e áreas), em ordem crescente de estaca.
    pub fn secoes(&self) -> &[(Estaca, AreasSecaoBarragemAterro)] {
        &self.secoes
    }
}

/// Volumes de barragem de aterro (parciais, acumulados ou totais), em m³.
#[derive(Debug, Clone)]
pub struct VolumesBarragemAterro {
    /// Volumes de aterro por material, em m³.
    pub materiais: Vec<f64>,
    /// Volume de escavação da limpeza, em m³.
    pub limpeza: f64,
    /// Volume de escavação da trincheira de vedação, em m³.
    pub trincheira: f64,
    /// Volume do tapete drenante, em m³.
    pub tapete: f64,
    /// Volume da proteção superficial de montante, em m³.
    pub protecao_montante: f64,
    /// Volume da proteção superficial de jusante, em m³.
    pub protecao_jusante: f64,
    /// Volume da casca externa, em m³.
    pub casca: f64,
}

impl VolumesBarragemAterro {
    fn zerado(n_mat: usize) -> Self {
        Self {
            materiais: vec![0.0; n_mat],
            limpeza: 0.0,
            trincheira: 0.0,
            tapete: 0.0,
            protecao_montante: 0.0,
            protecao_jusante: 0.0,
            casca: 0.0,
        }
    }

    /// Soma dos volumes de todos os materiais de aterro (incluindo trincheira), em m³.
    pub fn aterro_total(&self) -> f64 {
        let mut s = SomaCompensada::nova();
        for &v in &self.materiais {
            s.somar(v);
        }
        s.valor()
    }
}

/// Uma linha do relatório de volume de barragem de aterro (uma estaca).
#[derive(Debug, Clone)]
pub struct LinhaVolumeBarragemAterro {
    /// Estaca da seção.
    pub estaca: Estaca,
    /// Áreas da seção nesta estaca, em m².
    pub areas: AreasSecaoBarragemAterro,
    /// Volumes parciais entre a estaca anterior e esta, em m³ (zero na primeira).
    pub parcial: VolumesBarragemAterro,
    /// Volumes acumulados desde a primeira estaca até esta, em m³.
    pub acumulado: VolumesBarragemAterro,
}

/// Relatório de volume da barragem de aterro por semissoma por estaca.
#[derive(Debug, Clone)]
pub struct RelatorioVolumeBarragemAterro {
    /// Método utilizado (sempre [`MetodoVolume::Semissoma`]).
    pub metodo: MetodoVolume,
    /// Nomes dos materiais de aterro, em ordem determinística.
    pub materiais: Vec<String>,
    /// Linhas por estaca, em ordem crescente.
    pub linhas: Vec<LinhaVolumeBarragemAterro>,
    /// Totais acumulados finais, em m³.
    pub totais: VolumesBarragemAterro,
    /// Avisos do cálculo de volume.
    pub avisos: Vec<AvisoVolume>,
}

impl RelatorioVolumeBarragemAterro {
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

    /// Volume total acumulado do tapete drenante, em m³.
    pub fn total_tapete(&self) -> f64 {
        self.totais.tapete
    }

    /// Volume total acumulado da proteção de montante, em m³.
    pub fn total_protecao_montante(&self) -> f64 {
        self.totais.protecao_montante
    }

    /// Volume total acumulado da proteção de jusante, em m³.
    pub fn total_protecao_jusante(&self) -> f64 {
        self.totais.protecao_jusante
    }

    /// Volume total acumulado da casca externa, em m³.
    pub fn total_casca(&self) -> f64 {
        self.totais.casca
    }
}

impl SemissomaPorEstaca {
    /// Calcula os volumes de uma barragem de aterro por semissoma por estaca, com soma
    /// compensada de Neumaier por material, limpeza, trincheira, tapete, proteções e casca.
    pub fn calcular_barragem_aterro(
        &self,
        entrada: &EntradaVolumeBarragemAterro,
    ) -> Result<RelatorioVolumeBarragemAterro, ErroCivil> {
        let secoes = entrada.secoes();
        let n_mat = entrada.materiais().len();
        let mut acc_mats = vec![SomaCompensada::nova(); n_mat];
        let mut acc_limpeza = SomaCompensada::nova();
        let mut acc_trincheira = SomaCompensada::nova();
        let mut acc_tapete = SomaCompensada::nova();
        let mut acc_prot_m = SomaCompensada::nova();
        let mut acc_prot_j = SomaCompensada::nova();
        let mut acc_casca = SomaCompensada::nova();
        let mut linhas = Vec::with_capacity(secoes.len());
        let mut distancias = Vec::with_capacity(secoes.len().saturating_sub(1));
        let mut anterior: Option<&(Estaca, AreasSecaoBarragemAterro)> = None;

        for secao in secoes {
            let (estaca, areas) = secao;
            let parcial = match anterior {
                None => VolumesBarragemAterro::zerado(n_mat),
                Some((est_ant, areas_ant)) => {
                    let d = estaca.metros() - est_ant.metros();
                    distancias.push(d);
                    let mats: Vec<f64> = areas_ant
                        .materiais
                        .iter()
                        .zip(&areas.materiais)
                        .map(|(&a, &b)| 0.5 * (a + b) * d)
                        .collect();
                    VolumesBarragemAterro {
                        materiais: mats,
                        limpeza: 0.5 * (areas_ant.limpeza + areas.limpeza) * d,
                        trincheira: 0.5 * (areas_ant.trincheira + areas.trincheira) * d,
                        tapete: 0.5 * (areas_ant.tapete + areas.tapete) * d,
                        protecao_montante: 0.5
                            * (areas_ant.protecao_montante + areas.protecao_montante)
                            * d,
                        protecao_jusante: 0.5
                            * (areas_ant.protecao_jusante + areas.protecao_jusante)
                            * d,
                        casca: 0.5 * (areas_ant.casca + areas.casca) * d,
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
            acc_tapete.somar(parcial.tapete);
            acc_prot_m.somar(parcial.protecao_montante);
            acc_prot_j.somar(parcial.protecao_jusante);
            acc_casca.somar(parcial.casca);

            let acumulado = VolumesBarragemAterro {
                materiais: acum_mats,
                limpeza: acc_limpeza.valor(),
                trincheira: acc_trincheira.valor(),
                tapete: acc_tapete.valor(),
                protecao_montante: acc_prot_m.valor(),
                protecao_jusante: acc_prot_j.valor(),
                casca: acc_casca.valor(),
            };

            let tudo_finito = parcial.materiais.iter().all(|v| v.is_finite())
                && parcial.limpeza.is_finite()
                && parcial.trincheira.is_finite()
                && parcial.tapete.is_finite()
                && parcial.protecao_montante.is_finite()
                && parcial.protecao_jusante.is_finite()
                && parcial.casca.is_finite()
                && acumulado.materiais.iter().all(|v| v.is_finite())
                && acumulado.limpeza.is_finite()
                && acumulado.trincheira.is_finite()
                && acumulado.tapete.is_finite()
                && acumulado.protecao_montante.is_finite()
                && acumulado.protecao_jusante.is_finite()
                && acumulado.casca.is_finite();
            if !tudo_finito {
                return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
                    Grandeza::Volume,
                )));
            }

            linhas.push(LinhaVolumeBarragemAterro {
                estaca: *estaca,
                areas: areas.clone(),
                parcial,
                acumulado,
            });
            anterior = Some(secao);
        }

        let totais = linhas.last().map_or_else(
            || VolumesBarragemAterro::zerado(n_mat),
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

        Ok(RelatorioVolumeBarragemAterro {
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

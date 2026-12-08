//! Volume entre superfícies (passo 3C2): terreno e rocha contra a superfície de escavação
//! do corredor, com o desconto da cunha da TIN, lado a lado com a semissoma.
//!
//! A superfície de escavação do corredor usa a envoltória inferior da linha E e por isso
//! conta como escavada a cunha sobre o topo do revestimento, que a seção não conta
//! (`SecaoCalculada::area_cunha_tin`). O relatório mostra o volume da TIN **bruto** e o
//! **descontado** (bruto − cunha).
//!
//! O volume da cunha é a **semissoma das áreas de cunha** (total e em rocha, somando os dois
//! lados) entre estacas vizinhas do corredor. É uma aproximação: a TIN liga as seções por
//! triângulos, não pela média das áreas; o erro é de segunda ordem na variação da cunha entre
//! estacas e some quando a seção é constante.

use std::fmt;

use civil_base::{ErroCivil, Grandeza, Invalida, tol};
use civil_secao::{Corredor, Lado};
use civil_superficie::{Tin, VolumesEntreSuperficies, integrar};

use crate::relatorio::{RelatorioVolume, Volumes};
use crate::soma::SomaCompensada;

/// Aviso do volume entre superfícies (não impede o resultado).
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum AvisoEntreSuperficies {
    /// Não foi dada a superfície de rocha: todo o corte entre superfícies é solo.
    SemRocha,
    /// Parte da superfície de escavação fica fora do terreno (sem volume ali).
    EscavacaoForaDoTerreno {
        /// Área em planta fora do terreno, em m².
        area: f64,
    },
    /// Parte da escavação dentro do terreno não tem rocha embaixo (tudo solo ali).
    AreaSemRocha {
        /// Área em planta sem rocha, em m².
        area: f64,
    },
    /// O volume entre superfícies descontado difere da semissoma além de
    /// [`tol::RELATIVA_METODOS`].
    MetodosDivergem {
        /// Grandeza: "corte total", "corte em solo", "corte em rocha" ou "aterro".
        grandeza: &'static str,
        /// (descontado − semissoma) / semissoma; infinita (com o sinal do descontado) se a
        /// semissoma for nula e o descontado não.
        relativa: f64,
    },
    /// A semissoma tem volume de revestimento, que o método entre superfícies não calcula.
    RevestimentoSoNaSemissoma,
}

impl fmt::Display for AvisoEntreSuperficies {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SemRocha => write!(f, "sem superfície de rocha: todo o corte é solo"),
            Self::EscavacaoForaDoTerreno { area } => write!(
                f,
                "superfície de escavação fora do terreno em {area:.3} m² (sem volume ali)"
            ),
            Self::AreaSemRocha { area } => write!(
                f,
                "escavação sem rocha embaixo em {area:.3} m² (corte em solo ali)"
            ),
            Self::MetodosDivergem { grandeza, relativa } => {
                if relativa.is_finite() {
                    write!(
                        f,
                        "{grandeza}: entre superfícies difere da semissoma em {:.3}%",
                        relativa * 100.0
                    )
                } else {
                    write!(
                        f,
                        "{grandeza}: semissoma nula e volume entre superfícies não nulo"
                    )
                }
            }
            Self::RevestimentoSoNaSemissoma => write!(
                f,
                "revestimento só na semissoma: o método entre superfícies não o calcula"
            ),
        }
    }
}

/// Relatório do volume entre superfícies, ao lado da semissoma.
#[derive(Debug, Clone)]
pub struct RelatorioEntreSuperficies {
    /// Volumes e áreas da integração entre as superfícies (TIN bruta, com a cunha).
    pub bruto: VolumesEntreSuperficies,
    /// Volume da cunha (semissoma das áreas de cunha): corte total, solo e rocha; aterro e
    /// revestimento 0.
    pub cunha: Volumes,
    /// Bruto − cunha, por material; aterro igual ao bruto; revestimento 0 (não se aplica).
    pub descontado: Volumes,
    /// Totais da semissoma dada.
    pub semissoma: Volumes,
    /// Avisos.
    pub avisos: Vec<AvisoEntreSuperficies>,
}

/// Nomes das grandezas comparadas, na ordem de [`RelatorioEntreSuperficies::diferenca_relativa`].
const GRANDEZAS: [&str; 4] = ["corte total", "corte em solo", "corte em rocha", "aterro"];

impl RelatorioEntreSuperficies {
    /// (descontado − semissoma) / semissoma para corte total, corte em solo, corte em rocha e
    /// aterro, nessa ordem; `None` quando o volume da semissoma é nulo dentro de
    /// [`tol::VOLUME`].
    pub fn diferenca_relativa(&self) -> [Option<f64>; 4] {
        let par = |d: f64, s: f64| {
            if tol::nulo_volume(s) {
                None
            } else {
                Some((d - s) / s)
            }
        };
        let (d, s) = (&self.descontado, &self.semissoma);
        [
            par(d.corte_total, s.corte_total),
            par(d.corte_solo, s.corte_solo),
            par(d.corte_rocha, s.corte_rocha),
            par(d.aterro, s.aterro),
        ]
    }
}

fn fora_da_faixa() -> ErroCivil {
    ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(Grandeza::Volume))
}

/// Volume da cunha: semissoma das áreas de cunha (total e rocha, dois lados) entre estacas
/// vizinhas, no eixo.
fn volume_da_cunha(corredor: &Corredor) -> Result<Volumes, ErroCivil> {
    let (mut total, mut rocha) = (SomaCompensada::nova(), SomaCompensada::nova());
    let areas = |s: &civil_secao::SecaoNoCorredor| {
        let sc = &s.secao;
        (
            sc.area_cunha_tin_total(),
            sc.area_cunha_tin_rocha(Lado::Esquerdo) + sc.area_cunha_tin_rocha(Lado::Direito),
        )
    };
    for par in corredor.secoes().windows(2) {
        let [a, b] = par else { continue };
        let d = b.estaca.metros() - a.estaca.metros();
        let ((ta, ra), (tb, rb)) = (areas(a), areas(b));
        total.somar(0.5 * (ta + tb) * d);
        rocha.somar(0.5 * (ra + rb) * d);
    }
    let (total, rocha) = (total.valor(), rocha.valor());
    if !(total.is_finite() && rocha.is_finite()) {
        return Err(fora_da_faixa());
    }
    Ok(Volumes {
        corte_total: total,
        corte_solo: nao_negativo(total - rocha)?,
        corte_rocha: rocha,
        aterro: 0.0,
        revestimento: 0.0,
    })
}

/// Volume que não pode ser negativo: negativo dentro de [`tol::VOLUME`] vira 0; além,
/// `AreaInconsistente`.
fn nao_negativo(v: f64) -> Result<f64, ErroCivil> {
    if !v.is_finite() {
        return Err(fora_da_faixa());
    }
    if v < -tol::VOLUME {
        return Err(ErroCivil::AreaInconsistente);
    }
    Ok(v.max(0.0))
}

/// Volume entre superfícies do corredor: integra o terreno (e a rocha) contra a superfície de
/// escavação do corredor ([`Corredor::escavacao`], com a origem do terreno), desconta a cunha
/// e compara com a semissoma dada.
///
/// `terreno` e `rocha` devem ser as mesmas superfícies usadas para calcular o corredor, e
/// `semissoma` o relatório da semissoma do mesmo corredor (não conferido aqui). A rocha pode ter
/// outra origem (convertida pela coordenada global em [`integrar`]).
///
/// # Erros
/// - os de [`integrar`] (`AreaInconsistente` com terreno ou rocha sobrepostos etc.);
/// - `AreaInconsistente`: cunha em rocha maior que a cunha total, ou volume descontado
///   negativo além de [`tol::VOLUME`] (cunha maior que o volume da TIN: superfícies que não
///   são as do corredor);
/// - `EntradaInvalida(ForaDaFaixa(Volume))`: volume da cunha não finito.
pub fn entre_superficies(
    corredor: &Corredor,
    terreno: &Tin,
    rocha: Option<&Tin>,
    semissoma: &RelatorioVolume,
) -> Result<RelatorioEntreSuperficies, ErroCivil> {
    let bruto = integrar(terreno, rocha, corredor.escavacao())?;
    let cunha = volume_da_cunha(corredor)?;
    let descontado = Volumes {
        corte_total: nao_negativo(bruto.corte_total - cunha.corte_total)?,
        corte_solo: nao_negativo(bruto.corte_solo - cunha.corte_solo)?,
        corte_rocha: nao_negativo(bruto.corte_rocha - cunha.corte_rocha)?,
        aterro: bruto.aterro,
        revestimento: 0.0,
    };
    let mut relatorio = RelatorioEntreSuperficies {
        bruto,
        cunha,
        descontado,
        semissoma: semissoma.totais,
        avisos: Vec::new(),
    };
    relatorio.avisos = avisos(&relatorio, rocha.is_some());
    Ok(relatorio)
}

fn avisos(r: &RelatorioEntreSuperficies, com_rocha: bool) -> Vec<AvisoEntreSuperficies> {
    let mut avisos = Vec::new();
    if !com_rocha {
        avisos.push(AvisoEntreSuperficies::SemRocha);
    }
    if r.bruto.area_fora_do_terreno > tol::AREA {
        avisos.push(AvisoEntreSuperficies::EscavacaoForaDoTerreno {
            area: r.bruto.area_fora_do_terreno,
        });
    }
    if com_rocha && r.bruto.area_sem_rocha > tol::AREA {
        avisos.push(AvisoEntreSuperficies::AreaSemRocha {
            area: r.bruto.area_sem_rocha,
        });
    }
    avisos.extend(avisos_de_divergencia(&r.semissoma, &r.descontado));
    if r.semissoma.revestimento > tol::VOLUME {
        avisos.push(AvisoEntreSuperficies::RevestimentoSoNaSemissoma);
    }
    avisos
}

/// Avisos `MetodosDivergem` do descontado contra a semissoma, por grandeza (corte total, solo,
/// rocha e aterro). Com semissoma não nula numa grandeza, avisa quando a diferença relativa
/// passa de [`tol::RELATIVA_METODOS`]. Com semissoma nula, a relativa seria infinita: nesse caso
/// avisa só quando o descontado passa de `tol::RELATIVA_METODOS · (semissoma.corte_total +
/// semissoma.aterro)`, a referência do volume total da semissoma. Se essa referência também for
/// nula dentro de [`tol::VOLUME`], o limite passa a ser [`tol::VOLUME`]. Sem número mágico.
fn avisos_de_divergencia(semissoma: &Volumes, descontado: &Volumes) -> Vec<AvisoEntreSuperficies> {
    let semis = [
        semissoma.corte_total,
        semissoma.corte_solo,
        semissoma.corte_rocha,
        semissoma.aterro,
    ];
    let descs = [
        descontado.corte_total,
        descontado.corte_solo,
        descontado.corte_rocha,
        descontado.aterro,
    ];
    let referencia = semissoma.corte_total + semissoma.aterro;
    let limite_se_nula = if tol::nulo_volume(referencia) {
        tol::VOLUME
    } else {
        tol::RELATIVA_METODOS * referencia
    };
    let mut avisos = Vec::new();
    for ((grandeza, s), d) in GRANDEZAS.into_iter().zip(semis).zip(descs) {
        let relativa = if tol::nulo_volume(s) {
            if d.abs() <= limite_se_nula {
                continue;
            }
            f64::INFINITY.copysign(d)
        } else {
            let rel = (d - s) / s;
            if tol::dentro_relativa_metodos(rel) {
                continue;
            }
            rel
        };
        avisos.push(AvisoEntreSuperficies::MetodosDivergem { grandeza, relativa });
    }
    avisos
}

#[cfg(test)]
mod testes {
    use super::*;

    fn volumes(total: f64, solo: f64, rocha: f64, aterro: f64, rev: f64) -> Volumes {
        Volumes {
            corte_total: total,
            corte_solo: solo,
            corte_rocha: rocha,
            aterro,
            revestimento: rev,
        }
    }

    fn relatorio(descontado: Volumes, semissoma: Volumes) -> RelatorioEntreSuperficies {
        RelatorioEntreSuperficies {
            bruto: VolumesEntreSuperficies::default(),
            cunha: Volumes::default(),
            descontado,
            semissoma,
            avisos: Vec::new(),
        }
    }

    #[test]
    fn diferenca_relativa_por_grandeza() {
        // corte total: (1010 − 1000)/1000 = 0,01; solo: (600 − 600)/600 = 0;
        // rocha: (410 − 400)/400 = 0,025; aterro: semissoma nula → None.
        let r = relatorio(
            volumes(1010.0, 600.0, 410.0, 5.0, 0.0),
            volumes(1000.0, 600.0, 400.0, 0.0, 0.0),
        );
        let d = r.diferenca_relativa();
        assert!((d[0].unwrap() - 0.01).abs() <= 1e-12);
        assert!(d[1].unwrap().abs() <= 1e-12);
        assert!((d[2].unwrap() - 0.025).abs() <= 1e-12);
        assert!(d[3].is_none());
    }

    #[test]
    fn semissoma_nula_so_avisa_acima_de_relativa_sobre_o_total() {
        // Semissoma: corte 1000 (todo solo), aterro 0. Limite do aterro = 0,005 · 1000 = 5.
        let semi = volumes(1000.0, 1000.0, 0.0, 0.0, 0.0);
        // Aterro 0,4 < 5: sem aviso.
        let pouco = volumes(1000.0, 1000.0, 0.0, 0.4, 0.0);
        assert!(avisos_de_divergencia(&semi, &pouco).is_empty());
        // Aterro 6 > 5: com aviso (relativa infinita, com o sinal do descontado).
        let muito = volumes(1000.0, 1000.0, 0.0, 6.0, 0.0);
        assert_eq!(
            avisos_de_divergencia(&semi, &muito),
            vec![AvisoEntreSuperficies::MetodosDivergem {
                grandeza: "aterro",
                relativa: f64::INFINITY
            }]
        );
    }

    #[test]
    fn semissoma_toda_nula_usa_tolerancia_de_volume() {
        // Semissoma nula em tudo: a referência é nula, então o limite é tol::VOLUME.
        let zero = volumes(0.0, 0.0, 0.0, 0.0, 0.0);
        let d = volumes(0.0, 0.0, 0.0, 0.5, 0.0);
        assert_eq!(
            avisos_de_divergencia(&zero, &d),
            vec![AvisoEntreSuperficies::MetodosDivergem {
                grandeza: "aterro",
                relativa: f64::INFINITY
            }]
        );
    }

    #[test]
    fn referencia_inclui_o_aterro() {
        // Semissoma só com aterro (1000): referência 0 + 1000, limite 5. O descontado de 4 em
        // corte total e solo (semissoma nula) está dentro de 5: sem aviso. Sem o aterro na
        // referência, o limite cairia para tol::VOLUME e avisaria.
        let semi = volumes(0.0, 0.0, 0.0, 1000.0, 0.0);
        let desc = volumes(4.0, 4.0, 0.0, 1000.0, 0.0);
        assert!(avisos_de_divergencia(&semi, &desc).is_empty());
    }

    #[test]
    fn limite_e_estrito_no_valor_exato() {
        // Limite 0,005 · 1000 = 5 (exato em f64). Aterro descontado de 5 com semissoma nula não
        // passa de 5: sem aviso. Fixa a decisão do diretor (limite estrito): com `<`, avisaria.
        let semi = volumes(1000.0, 1000.0, 0.0, 0.0, 0.0);
        let desc = volumes(1000.0, 1000.0, 0.0, 5.0, 0.0);
        assert!(avisos_de_divergencia(&semi, &desc).is_empty());
    }

    #[test]
    fn referencia_nula_tem_folga_de_volume() {
        // Semissoma toda nula: a referência é nula, então o limite é tol::VOLUME. Aterro de
        // metade de tol::VOLUME fica dentro dele: sem aviso. Com limite 0, avisaria.
        let zero = volumes(0.0, 0.0, 0.0, 0.0, 0.0);
        let desc = volumes(0.0, 0.0, 0.0, 0.5 * tol::VOLUME, 0.0);
        assert!(avisos_de_divergencia(&zero, &desc).is_empty());
    }

    #[test]
    fn avisos_e_textos() {
        // Sem rocha; 12,5 m² fora do terreno; corte total diverge 1% (> 0,5%), solo 0,4%
        // (dentro), rocha 2,5%; aterro só no entre superfícies (semissoma nula: infinita);
        // revestimento na semissoma. Aterro 6 > 0,005·(1000 + 0) = 5: o aviso sai (o limite do
        // aviso com semissoma nula é estrito; 5 exatos ficariam sem aviso).
        let mut r = relatorio(
            volumes(1010.0, 602.4, 410.0, 6.0, 0.0),
            volumes(1000.0, 600.0, 400.0, 0.0, 30.0),
        );
        r.bruto.area_fora_do_terreno = 12.5;
        r.bruto.area_sem_rocha = 99.0; // ignorada sem rocha
        let a = avisos(&r, false);
        assert_eq!(
            a,
            vec![
                AvisoEntreSuperficies::SemRocha,
                AvisoEntreSuperficies::EscavacaoForaDoTerreno { area: 12.5 },
                AvisoEntreSuperficies::MetodosDivergem {
                    grandeza: "corte total",
                    relativa: (1010.0 - 1000.0) / 1000.0
                },
                AvisoEntreSuperficies::MetodosDivergem {
                    grandeza: "corte em rocha",
                    relativa: (410.0 - 400.0) / 400.0
                },
                AvisoEntreSuperficies::MetodosDivergem {
                    grandeza: "aterro",
                    relativa: f64::INFINITY
                },
                AvisoEntreSuperficies::RevestimentoSoNaSemissoma,
            ]
        );
        let textos: Vec<String> = a.iter().map(ToString::to_string).collect();
        assert_eq!(
            textos,
            vec![
                "sem superfície de rocha: todo o corte é solo",
                "superfície de escavação fora do terreno em 12.500 m² (sem volume ali)",
                "corte total: entre superfícies difere da semissoma em 1.000%",
                "corte em rocha: entre superfícies difere da semissoma em 2.500%",
                "aterro: semissoma nula e volume entre superfícies não nulo",
                "revestimento só na semissoma: o método entre superfícies não o calcula",
            ]
        );
        // Com rocha: aviso da área sem rocha, sem o SemRocha.
        let a = avisos(&r, true);
        assert!(!a.contains(&AvisoEntreSuperficies::SemRocha));
        assert!(a.contains(&AvisoEntreSuperficies::AreaSemRocha { area: 99.0 }));
        assert_eq!(
            AvisoEntreSuperficies::AreaSemRocha { area: 99.0 }.to_string(),
            "escavação sem rocha embaixo em 99.000 m² (corte em solo ali)"
        );
    }

    #[test]
    fn volume_negativo_alem_da_tolerancia_e_inconsistente() {
        assert_eq!(nao_negativo(-1.0), Err(ErroCivil::AreaInconsistente));
        assert_eq!(nao_negativo(f64::NAN), Err(fora_da_faixa()));
        assert!(nao_negativo(-0.5 * tol::VOLUME).unwrap().abs() <= 0.0);
        assert!((nao_negativo(3.0).unwrap() - 3.0).abs() <= 0.0);
    }
}

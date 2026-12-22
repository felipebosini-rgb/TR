//! Armaduras associadas a elementos BIM, cálculo de taxa de aço (kg/m³) e resumo integrado.

use std::collections::BTreeMap;
use std::f64::consts::PI;
use std::fmt;

use civil_base::{constantes::GRAVIDADE, tol};

use crate::ErroBim;
use crate::ifc::ProjetoBim;

/// Densidade nominal do aço estrutural (kg/m³), NBR 7480.
const DENSIDADE_ACO_KG_M3: f64 = 7850.0;

/// Categoria do aço estrutural segundo a NBR 7480.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AcoTipoBim {
    /// Aço CA-50.
    Ca50,
    /// Aço CA-60.
    Ca60,
}

impl AcoTipoBim {
    /// Rótulo normativo (`"CA-50"` ou `"CA-60"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ca50 => "CA-50",
            Self::Ca60 => "CA-60",
        }
    }

    /// Converte texto (`"CA-50"`, `"CA50"`, `"CA-60"`, `"CA60"`) para [`AcoTipoBim`].
    pub fn de_texto(texto: &str) -> Result<Self, ErroBim> {
        let limpo = texto.trim().to_ascii_uppercase();
        match limpo.as_str() {
            "CA-50" | "CA50" => Ok(Self::Ca50),
            "CA-60" | "CA60" => Ok(Self::Ca60),
            _ => Err(ErroBim::ParametroInvalido {
                mensagem: format!("tipo de aço inválido: `{texto}` (esperado CA-50 ou CA-60)"),
            }),
        }
    }
}

impl fmt::Display for AcoTipoBim {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Grupo de barras de armadura associado opcionalmente a um elemento BIM.
#[derive(Debug, Clone, PartialEq)]
pub struct BarraBim {
    /// Identificador do elemento BIM hospedeiro (ex.: `"P1"`); vazio se não vinculado.
    pub id_elemento_bim: String,
    /// Identificador da posição na lista de ferros (ex.: `"N1"`).
    pub posicao: String,
    /// Categoria do aço (`CA-50` ou `CA-60`).
    pub aco_tipo: AcoTipoBim,
    /// Diâmetro nominal da barra, em milímetros.
    pub bitola_mm: f64,
    /// Quantidade total de barras do grupo.
    pub quantidade: u32,
    /// Comprimento unitário de cada barra, em centímetros.
    pub comprimento_cm: f64,
    /// Peso total do grupo de barras, em quilogramas.
    pub peso_kg: f64,
    /// Espaçamento entre barras (quando aplicável), em centímetros.
    pub espacamento_cm: Option<f64>,
    /// Eixo 3D de cada barra, em metros (coordenadas do desenho): uma polilinha por barra, com
    /// `quantidade` polilinhas quando preenchido. Vazio = barra sem eixo, que sai sem forma.
    pub eixos: Vec<Vec<[f64; 3]>>,
}

/// Comprimento de um trecho entre dois pontos 3D.
pub(crate) fn comprimento_trecho(a: &[f64; 3], b: &[f64; 3]) -> f64 {
    let &[ax, ay, az] = a;
    let &[bx, by, bz] = b;
    ((bx - ax).powi(2) + (by - ay).powi(2) + (bz - az).powi(2)).sqrt()
}

impl BarraBim {
    /// Calcula o peso teórico (kg) pela massa específica nominal do aço (`7850 kg/m³`).
    #[must_use]
    pub fn peso_teorico_kg(bitola_mm: f64, quantidade: u32, comprimento_cm: f64) -> f64 {
        let diam_m = bitola_mm / 1000.0;
        let area_m2 = 0.25 * PI * diam_m * diam_m;
        let comp_m = comprimento_cm / 100.0;
        area_m2 * DENSIDADE_ACO_KG_M3 * comp_m * f64::from(quantidade)
    }

    /// Valida os parâmetros geométricos e físicos do grupo de barras.
    pub fn validar(&self) -> Result<(), ErroBim> {
        if self.posicao.trim().is_empty() {
            return Err(ErroBim::ParametroInvalido {
                mensagem: "posição da barra não pode ser vazia".to_owned(),
            });
        }
        if !self.bitola_mm.is_finite()
            || self.bitola_mm <= 0.0
            || tol::nulo_comprimento(self.bitola_mm / 1000.0)
        {
            return Err(ErroBim::DimensaoInvalida {
                campo: "bitola_mm".to_owned(),
                valor: self.bitola_mm,
            });
        }
        if self.quantidade == 0 {
            return Err(ErroBim::ParametroInvalido {
                mensagem: format!(
                    "quantidade da posição `{}` deve ser maior que zero",
                    self.posicao
                ),
            });
        }
        if !self.comprimento_cm.is_finite()
            || self.comprimento_cm <= 0.0
            || tol::nulo_comprimento(self.comprimento_cm / 100.0)
        {
            return Err(ErroBim::DimensaoInvalida {
                campo: "comprimento_cm".to_owned(),
                valor: self.comprimento_cm,
            });
        }
        if !self.peso_kg.is_finite() || self.peso_kg < 0.0 {
            return Err(ErroBim::DimensaoInvalida {
                campo: "peso_kg".to_owned(),
                valor: self.peso_kg,
            });
        }
        if let Some(esp) = self.espacamento_cm
            && (!esp.is_finite() || esp <= 0.0 || tol::nulo_comprimento(esp / 100.0))
        {
            return Err(ErroBim::DimensaoInvalida {
                campo: "espacamento_cm".to_owned(),
                valor: esp,
            });
        }
        if !self.eixos.is_empty() {
            self.validar_eixos()?;
        }
        Ok(())
    }

    /// Valida os eixos (quando informados): um por barra, pelo menos 2 pontos, coordenadas
    /// finitas e cada trecho com comprimento acima de `tol::COMPRIMENTO`.
    fn validar_eixos(&self) -> Result<(), ErroBim> {
        if self.eixos.len() != usize::try_from(self.quantidade).unwrap_or(0) {
            return Err(ErroBim::ParametroInvalido {
                mensagem: format!(
                    "posição `{}`: {} eixo(s) para {} barra(s); deve haver um eixo por barra",
                    self.posicao,
                    self.eixos.len(),
                    self.quantidade
                ),
            });
        }
        for (indice, eixo) in self.eixos.iter().enumerate() {
            let erro = |motivo: &str| ErroBim::ParametroInvalido {
                mensagem: format!(
                    "posição `{}`, barra de índice {indice}: {motivo}",
                    self.posicao
                ),
            };
            if eixo.len() < 2 {
                return Err(erro("eixo com menos de 2 pontos"));
            }
            if eixo.iter().any(|p| !p.iter().all(|c| c.is_finite())) {
                return Err(erro("coordenada de eixo não finita"));
            }
            for par in eixo.windows(2) {
                if let [a, b] = par
                    && comprimento_trecho(a, b) <= tol::COMPRIMENTO
                {
                    return Err(erro("trecho de eixo de comprimento nulo"));
                }
            }
        }
        Ok(())
    }
}

/// Resumo integrado de concreto e armadura de um elemento BIM.
#[derive(Debug, Clone, PartialEq)]
pub struct ResumoArmaduraElemento {
    /// Identificador do elemento BIM.
    pub id_elemento_bim: String,
    /// Pavimento ou trecho do elemento.
    pub pavimento: String,
    /// Rótulo do tipo do elemento.
    pub rotulo_tipo: String,
    /// Volume de concreto, em m³.
    pub volume_concreto_m3: f64,
    /// Área de fôrma, em m².
    pub area_forma_m2: f64,
    /// Peso próprio do concreto, em toneladas.
    pub peso_concreto_t: f64,
    /// Peso total de aço associado ao elemento, em kg.
    pub peso_total_kg: f64,
    /// Taxa de aço do elemento, em kg/m³.
    pub taxa_aco_kg_m3: f64,
}

/// Resumo consolidado do projeto BIM integrado com armaduras.
#[derive(Debug, Clone, PartialEq)]
pub struct ResumoProjetoBimArmaduras {
    /// Resumo individual por elemento BIM.
    pub por_elemento: Vec<ResumoArmaduraElemento>,
    /// Peso de aço de barras não vinculadas a nenhum elemento do projeto, em kg.
    pub peso_aco_nao_vinculado_kg: f64,
    /// Volume total de concreto do projeto, em m³.
    pub volume_total_m3: f64,
    /// Área total de fôrma do projeto, em m².
    pub area_forma_total_m2: f64,
    /// Peso total de concreto do projeto, em toneladas.
    pub peso_concreto_t: f64,
    /// Peso total de aço do projeto (vinculado + não vinculado), em kg.
    pub peso_aco_total_kg: f64,
    /// Taxa média global de aço do projeto, em kg/m³.
    pub taxa_media_kg_m3: f64,
}

/// Calcula a taxa de armadura (`kg/m³`) dividindo o peso de aço pelo volume de concreto.
pub fn calcular_taxa_aco_kg_m3(peso_aco_kg: f64, volume_concreto_m3: f64) -> Result<f64, ErroBim> {
    if !peso_aco_kg.is_finite() || peso_aco_kg < 0.0 {
        return Err(ErroBim::DimensaoInvalida {
            campo: "peso_aco_kg".to_owned(),
            valor: peso_aco_kg,
        });
    }
    if !volume_concreto_m3.is_finite()
        || volume_concreto_m3 <= 0.0
        || tol::nulo_volume(volume_concreto_m3)
    {
        return Err(ErroBim::DimensaoInvalida {
            campo: "volume_concreto_m3".to_owned(),
            valor: volume_concreto_m3,
        });
    }
    Ok(peso_aco_kg / volume_concreto_m3)
}

/// Consolida quantitativos BIM de concreto, fôrma e aço por elemento e para o projeto inteiro.
pub fn resumir_projeto_com_armaduras(
    projeto: &ProjetoBim,
    barras: &[BarraBim],
) -> Result<ResumoProjetoBimArmaduras, ErroBim> {
    if projeto.elementos.is_empty() {
        return Err(ErroBim::ProjetoVazio);
    }

    for barra in barras {
        barra.validar()?;
    }

    let mut peso_por_id: BTreeMap<&str, f64> = BTreeMap::new();
    for el in &projeto.elementos {
        // Id aparado nos dois lados (m2): «L1 » e «L1» são o mesmo elemento.
        if peso_por_id.insert(el.id().trim(), 0.0).is_some() {
            return Err(ErroBim::IdDuplicado {
                id: el.id().to_owned(),
            });
        }
    }

    let mut peso_nao_vinculado_kg = 0.0;
    for barra in barras {
        let id_ref = barra.id_elemento_bim.trim();
        if !id_ref.is_empty()
            && let Some(acum) = peso_por_id.get_mut(id_ref)
        {
            *acum += barra.peso_kg;
        } else {
            peso_nao_vinculado_kg += barra.peso_kg;
        }
    }

    let mut por_elemento = Vec::with_capacity(projeto.elementos.len());
    let mut volume_total_m3 = 0.0;
    let mut area_forma_total_m2 = 0.0;
    let mut peso_concreto_kn = 0.0;
    let mut peso_aco_total_kg = peso_nao_vinculado_kg;

    for el in &projeto.elementos {
        let q = el.quantitativo()?;
        let peso_el_kg = peso_por_id.get(el.id().trim()).copied().unwrap_or(0.0);
        let taxa = calcular_taxa_aco_kg_m3(peso_el_kg, q.volume_m3)?;
        let peso_el_t = q.peso_kn / GRAVIDADE;

        volume_total_m3 += q.volume_m3;
        area_forma_total_m2 += q.area_forma_m2;
        peso_concreto_kn += q.peso_kn;
        peso_aco_total_kg += peso_el_kg;

        por_elemento.push(ResumoArmaduraElemento {
            id_elemento_bim: el.id().to_owned(),
            pavimento: q.pavimento,
            rotulo_tipo: q.tipo.rotulo().to_owned(),
            volume_concreto_m3: q.volume_m3,
            area_forma_m2: q.area_forma_m2,
            peso_concreto_t: peso_el_t,
            peso_total_kg: peso_el_kg,
            taxa_aco_kg_m3: taxa,
        });
    }

    let peso_concreto_t = peso_concreto_kn / GRAVIDADE;
    let taxa_media_kg_m3 = calcular_taxa_aco_kg_m3(peso_aco_total_kg, volume_total_m3)?;

    Ok(ResumoProjetoBimArmaduras {
        por_elemento,
        peso_aco_nao_vinculado_kg: peso_nao_vinculado_kg,
        volume_total_m3,
        area_forma_total_m2,
        peso_concreto_t,
        peso_aco_total_kg,
        taxa_media_kg_m3,
    })
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::elementos::{ElementoBim, MaterialConcreto};

    #[test]
    fn taxa_aco_normal_e_degenerada() {
        let taxa = calcular_taxa_aco_kg_m3(240.0, 2.0).expect("taxa válida");
        assert!((taxa - 120.0).abs() <= tol::RELATIVA_TESTE * 120.0);

        assert!(calcular_taxa_aco_kg_m3(100.0, 0.0).is_err());
        assert!(calcular_taxa_aco_kg_m3(100.0, -1.0).is_err());
        assert!(calcular_taxa_aco_kg_m3(-10.0, 1.0).is_err());
    }

    #[test]
    fn resumo_integrado_soma_vinculadas_e_nao_vinculadas() {
        let projeto = ProjetoBim {
            nome: "Teste".to_owned(),
            autor: "Eng".to_owned(),
            organizacao: "TRSul".to_owned(),
            elementos: vec![ElementoBim::PilarRetangular {
                id: "P1".to_owned(),
                pavimento: "Térreo".to_owned(),
                base: [0.0, 0.0, 0.0],
                largura: 0.40,
                profundidade: 0.50,
                altura: 3.00,
                rotacao_rad: 0.0,
                material: MaterialConcreto::padrao(),
            }],
        };
        // Volume = 0.4 * 0.5 * 3.0 = 0.6 m³; peso concreto = 0.6 * 25 / 9.80665 / 1000 t?
        // Atenção: 25 kN/m³ * 0.6 m³ = 15 kN = 15000 N -> 15000 / 9.80665 = 1529.57 kg = 1.52957 t!
        // Wait: q.peso_kn / GRAVIDADE is in tonnes! Because 1 kN = 1000 N, 1000 N / 9.80665 = 101.97 kg = 0.10197 t!
        // Let's check that unit!
        let barras = vec![
            BarraBim {
                id_elemento_bim: "P1".to_owned(),
                posicao: "N1".to_owned(),
                aco_tipo: AcoTipoBim::Ca50,
                bitola_mm: 12.5,
                quantidade: 8,
                comprimento_cm: 300.0,
                peso_kg: 24.0,
                espacamento_cm: None,
                eixos: Vec::new(),
            },
            BarraBim {
                id_elemento_bim: String::new(),
                posicao: "N2".to_owned(),
                aco_tipo: AcoTipoBim::Ca60,
                bitola_mm: 5.0,
                quantidade: 20,
                comprimento_cm: 140.0,
                peso_kg: 6.0,
                espacamento_cm: Some(15.0),
                eixos: Vec::new(),
            },
        ];

        let res = resumir_projeto_com_armaduras(&projeto, &barras).expect("resumo válido");
        assert_eq!(res.por_elemento.len(), 1);
        assert!((res.por_elemento[0].taxa_aco_kg_m3 - 40.0).abs() <= 1e-6);
        assert!((res.peso_aco_nao_vinculado_kg - 6.0).abs() <= 1e-9);
        assert!((res.peso_aco_total_kg - 30.0).abs() <= 1e-9);
        assert!((res.taxa_media_kg_m3 - 50.0).abs() <= 1e-6);
    }

    #[test]
    fn validar_eixos_recusa_eixo_curto_nulo_e_infinito() {
        let base = BarraBim {
            id_elemento_bim: String::new(),
            posicao: "N1".to_owned(),
            aco_tipo: AcoTipoBim::Ca50,
            bitola_mm: 12.5,
            quantidade: 1,
            comprimento_cm: 300.0,
            peso_kg: 1.0,
            espacamento_cm: None,
            eixos: Vec::new(),
        };
        let com = |eixo: Vec<[f64; 3]>| BarraBim {
            eixos: vec![eixo],
            ..base.clone()
        };
        assert!(
            com(vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]])
                .validar()
                .is_ok()
        );
        assert!(com(vec![[0.0, 0.0, 0.0]]).validar().is_err());
        assert!(
            com(vec![[0.0, 0.0, 0.0], [0.0, 0.0, 0.0]])
                .validar()
                .is_err()
        );
        assert!(
            com(vec![[0.0, 0.0, 0.0], [f64::INFINITY, 0.0, 0.0]])
                .validar()
                .is_err()
        );
        assert!(
            com(vec![[0.0, 0.0, 0.0], [f64::NAN, 0.0, 0.0]])
                .validar()
                .is_err()
        );
        // NaN no 1º ponto: o trecho daria NaN, e `NaN <= tol` é falso; a barra não pode passar.
        assert!(
            com(vec![[f64::NAN, 0.0, 0.0], [1.0, 0.0, 0.0]])
                .validar()
                .is_err()
        );
    }
}

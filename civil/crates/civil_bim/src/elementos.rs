//! Elementos paramétricos BIM, validação estrita, quantitativos e resumo de projeto.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;
use std::fmt;

use civil_base::{constantes::GRAVIDADE, tol};

use crate::ErroBim;
use crate::geometria::{MalhaBim, volume_malha_fechada};
use crate::livre::{centroide_e_caixa, validar_malha_solido};

/// Densidade padrão do concreto armado (kN/m³).
pub const DENSIDADE_CONCRETO_PADRAO_KN_M3: f64 = 25.0;

/// Propriedades do material de concreto de um elemento BIM.
#[derive(Debug, Clone, PartialEq)]
pub struct MaterialConcreto {
    /// Resistência característica à compressão (MPa).
    pub fck_mpa: f64,
    /// Peso específico aparente (kN/m³), padrão `25.0`.
    pub densidade_kn_m3: f64,
    /// Nome descritivo do concreto (ex.: `"C30"`).
    pub nome: String,
}

impl MaterialConcreto {
    /// Cria um material com densidade padrão de `25.0` kN/m³.
    pub fn novo(nome: impl Into<String>, fck_mpa: f64) -> Self {
        Self {
            fck_mpa,
            densidade_kn_m3: DENSIDADE_CONCRETO_PADRAO_KN_M3,
            nome: nome.into(),
        }
    }

    /// Material padrão C30 (`fck = 30 MPa`, `densidade = 25 kN/m³`).
    pub fn padrao() -> Self {
        Self::novo("Concreto C30", 30.0)
    }

    /// Valida os parâmetros do material.
    pub fn validar(&self) -> Result<(), ErroBim> {
        if self.nome.trim().is_empty() {
            return Err(ErroBim::ParametroInvalido {
                mensagem: "nome do material não pode ser vazio".to_owned(),
            });
        }
        exigir_positivo("fck_mpa", self.fck_mpa)?;
        exigir_positivo("densidade_kn_m3", self.densidade_kn_m3)?;
        Ok(())
    }
}

/// Classificação tipológica de um elemento BIM.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TipoElementoBim {
    /// Pilar de seção retangular.
    PilarRetangular,
    /// Pilar de seção circular.
    PilarCircular,
    /// Viga de seção retangular.
    VigaRetangular,
    /// Viga de seção T.
    VigaT,
    /// Laje maciça poligonal.
    LajeMacica,
    /// Sapata isolada (bloco retangular + tronco de pirâmide).
    SapataIsolada,
    /// Muro de arrimo (sapata + parede trapezoidal).
    MuroArrimo,
    /// Bueiro celular em concreto armado (1 ou mais células).
    BueiroCelular,
    /// Sólido livre de concreto: malha fechada vinda do CAD, com a fôrma já contada.
    SolidoLivre,
}

impl TipoElementoBim {
    /// Rótulo legível em português para relatórios.
    pub fn rotulo(self) -> &'static str {
        match self {
            Self::PilarRetangular => "Pilar Retangular",
            Self::PilarCircular => "Pilar Circular",
            Self::VigaRetangular => "Viga Retangular",
            Self::VigaT => "Viga T",
            Self::LajeMacica => "Laje Maciça",
            Self::SapataIsolada => "Sapata Isolada",
            Self::MuroArrimo => "Muro de Arrimo",
            Self::BueiroCelular => "Bueiro Celular",
            Self::SolidoLivre => "Concreto",
        }
    }
}

impl fmt::Display for TipoElementoBim {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.rotulo())
    }
}

/// Elemento paramétrico BIM de concreto armado ou infraestrutura.
#[derive(Debug, Clone, PartialEq)]
pub enum ElementoBim {
    /// Pilar retangular vertical com rotação em planta no centro da base.
    PilarRetangular {
        /// Identificador único do elemento.
        id: String,
        /// Nome do pavimento ou nível.
        pavimento: String,
        /// Coordenada `[x, y, z]` do centro da face inferior (m).
        base: [f64; 3],
        /// Largura local X antes da rotação (m).
        largura: f64,
        /// Profundidade local Y antes da rotação (m).
        profundidade: f64,
        /// Altura vertical (m).
        altura: f64,
        /// Rotação em planta ao redor de Z (rad).
        rotacao_rad: f64,
        /// Material de concreto.
        material: MaterialConcreto,
    },
    /// Pilar circular vertical com centro da base especificado.
    PilarCircular {
        /// Identificador único do elemento.
        id: String,
        /// Nome do pavimento ou nível.
        pavimento: String,
        /// Coordenada `[x, y, z]` do centro da face inferior (m).
        base: [f64; 3],
        /// Diâmetro da seção circular (m).
        diametro: f64,
        /// Altura vertical (m).
        altura: f64,
        /// Material de concreto.
        material: MaterialConcreto,
    },
    /// Viga prismática de seção retangular ao longo do eixo `inicio -> fim`.
    VigaRetangular {
        /// Identificador único do elemento.
        id: String,
        /// Nome do pavimento ou nível.
        pavimento: String,
        /// Ponto inicial do eixo `[x, y, z]` (m).
        inicio: [f64; 3],
        /// Ponto final do eixo `[x, y, z]` (m).
        fim: [f64; 3],
        /// Largura da seção transversal (m).
        largura: f64,
        /// Altura da seção transversal (m).
        altura: f64,
        /// Material de concreto.
        material: MaterialConcreto,
    },
    /// Viga de seção T ao longo do eixo `inicio -> fim`.
    VigaT {
        /// Identificador único do elemento.
        id: String,
        /// Nome do pavimento ou nível.
        pavimento: String,
        /// Ponto inicial do eixo `[x, y, z]` (m).
        inicio: [f64; 3],
        /// Ponto final do eixo `[x, y, z]` (m).
        fim: [f64; 3],
        /// Largura total da mesa superior (m).
        largura_mesa: f64,
        /// Espessura da mesa superior (m).
        espessura_mesa: f64,
        /// Largura da alma inferior (m).
        largura_alma: f64,
        /// Altura total da seção (m).
        altura_total: f64,
        /// Material de concreto.
        material: MaterialConcreto,
    },
    /// Laje maciça definida por polígono 2D em planta e cota do topo.
    LajeMacica {
        /// Identificador único do elemento.
        id: String,
        /// Nome do pavimento ou nível.
        pavimento: String,
        /// Vértices do contorno fechado em planta `[x, y]` (m).
        contorno_xy: Vec<[f64; 2]>,
        /// Cota Z da face superior da laje (m).
        cota_topo: f64,
        /// Espessura constante da laje (m).
        espessura: f64,
        /// Material de concreto.
        material: MaterialConcreto,
    },
    /// Sapata isolada composta por bloco retangular inferior e tronco de pirâmide superior.
    SapataIsolada {
        /// Identificador único do elemento.
        id: String,
        /// Nome do pavimento ou nível.
        pavimento: String,
        /// Centro da face inferior `[x, y, z]` (m).
        centro_base: [f64; 3],
        /// Dimensão da base na direção X (m).
        largura_x: f64,
        /// Dimensão da base na direção Y (m).
        largura_y: f64,
        /// Altura do bloco retangular inferior (m).
        altura_base: f64,
        /// Altura do tronco de pirâmide superior (m).
        altura_pescoco: f64,
        /// Dimensão do topo na direção X (m).
        topo_x: f64,
        /// Dimensão do topo na direção Y (m).
        topo_y: f64,
        /// Material de concreto.
        material: MaterialConcreto,
    },
    /// Muro de arrimo com sapata retangular e parede trapezoidal ao longo de `inicio -> fim`.
    MuroArrimo {
        /// Identificador único do elemento.
        id: String,
        /// Nome do pavimento ou nível.
        pavimento: String,
        /// Ponto inicial da base `[x, y, z]` (m).
        inicio: [f64; 3],
        /// Ponto final da base `[x, y, z]` (m).
        fim: [f64; 3],
        /// Espessura da parede junto ao topo da sapata (m).
        espessura_base: f64,
        /// Espessura da parede no coroamento (m).
        espessura_topo: f64,
        /// Altura da parede acima da sapata (m).
        altura: f64,
        /// Largura total da sapata de fundação (m).
        largura_sapata: f64,
        /// Espessura (altura) da sapata de fundação (m).
        espessura_sapata: f64,
        /// Material de concreto.
        material: MaterialConcreto,
    },
    /// Bueiro celular multicelular de concreto armado ao longo de `inicio -> fim`.
    BueiroCelular {
        /// Identificador único do elemento.
        id: String,
        /// Nome do pavimento ou nível.
        pavimento: String,
        /// Ponto inicial do eixo inferior `[x, y, z]` (m).
        inicio: [f64; 3],
        /// Ponto final do eixo inferior `[x, y, z]` (m).
        fim: [f64; 3],
        /// Número de células internas (`>= 1`).
        celulas: u32,
        /// Largura interna livre de cada célula (m).
        largura_interna: f64,
        /// Altura interna livre de cada célula (m).
        altura_interna: f64,
        /// Espessura das paredes verticais (m).
        espessura_parede: f64,
        /// Espessura das lajes inferior e superior (m).
        espessura_laje: f64,
        /// Material de concreto.
        material: MaterialConcreto,
    },
    /// Sólido livre: malha triangular fechada de um sólido desenhado no CAD (polígonos possivelmente não
    /// convexos), com a área de fôrma já contada por `civil_bim::livre`.
    SolidoLivre {
        /// Identificador único do elemento.
        id: String,
        /// Nome do pavimento ou nível.
        pavimento: String,
        /// Malha triangular fechada, normais para fora, em coordenadas do desenho (m).
        malha: MalhaBim,
        /// Área de fôrma já contada (m²), pela regra de `civil_bim::livre`.
        area_forma_m2: f64,
        /// Material de concreto.
        material: MaterialConcreto,
    },
}

/// Quantitativos e descritores espaciais de um elemento BIM.
#[derive(Debug, Clone, PartialEq)]
pub struct QuantitativoElemento {
    /// Identificador do elemento.
    pub id: String,
    /// Pavimento ou nível.
    pub pavimento: String,
    /// Tipo do elemento.
    pub tipo: TipoElementoBim,
    /// Volume de concreto (m³).
    pub volume_m3: f64,
    /// Área de fôrma estimada (m²).
    pub area_forma_m2: f64,
    /// Peso próprio em quilonewtons (kN).
    pub peso_kn: f64,
    /// Massa equivalente em toneladas (t).
    pub peso_ton: f64,
    /// Centroide geométrico `[x, y, z]` (m).
    pub centroide: [f64; 3],
    /// Canto mínimo da caixa envolvente alinhada aos eixos `[x, y, z]` (m).
    pub aabb_min: [f64; 3],
    /// Canto máximo da caixa envolvente alinhada aos eixos `[x, y, z]` (m).
    pub aabb_max: [f64; 3],
}

/// Totais agregados de um grupo (por tipo ou por pavimento).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TotaisGrupo {
    /// Quantidade de elementos no grupo.
    pub quantidade: usize,
    /// Volume total de concreto (m³).
    pub volume_m3: f64,
    /// Área total de fôrma (m²).
    pub area_forma_m2: f64,
    /// Peso total (kN).
    pub peso_kn: f64,
    /// Massa total (t).
    pub peso_ton: f64,
}

impl TotaisGrupo {
    fn acumular(&mut self, q: &QuantitativoElemento) {
        self.quantidade += 1;
        self.volume_m3 += q.volume_m3;
        self.area_forma_m2 += q.area_forma_m2;
        self.peso_kn += q.peso_kn;
        self.peso_ton += q.peso_ton;
    }
}

/// Resumo quantitativo agregado de um projeto BIM.
#[derive(Debug, Clone, PartialEq)]
pub struct ResumoProjetoBim {
    /// Quantidade total de elementos.
    pub total_elementos: usize,
    /// Volume total de concreto (m³).
    pub volume_total_m3: f64,
    /// Área total de fôrma (m²).
    pub area_forma_total_m2: f64,
    /// Peso próprio total (kN).
    pub peso_total_kn: f64,
    /// Massa total equivalente (t).
    pub peso_total_ton: f64,
    /// Totais agrupados por tipo de elemento.
    pub por_tipo: BTreeMap<TipoElementoBim, TotaisGrupo>,
    /// Totais agrupados por pavimento.
    pub por_pavimento: BTreeMap<String, TotaisGrupo>,
    /// Quantitativos individuais na ordem do projeto.
    pub elementos: Vec<QuantitativoElemento>,
}

impl ElementoBim {
    /// Retorna o identificador do elemento.
    pub fn id(&self) -> &str {
        match self {
            Self::PilarRetangular { id, .. }
            | Self::PilarCircular { id, .. }
            | Self::VigaRetangular { id, .. }
            | Self::VigaT { id, .. }
            | Self::LajeMacica { id, .. }
            | Self::SapataIsolada { id, .. }
            | Self::MuroArrimo { id, .. }
            | Self::BueiroCelular { id, .. }
            | Self::SolidoLivre { id, .. } => id,
        }
    }

    /// Retorna o pavimento ou nível do elemento.
    pub fn pavimento(&self) -> &str {
        match self {
            Self::PilarRetangular { pavimento, .. }
            | Self::PilarCircular { pavimento, .. }
            | Self::VigaRetangular { pavimento, .. }
            | Self::VigaT { pavimento, .. }
            | Self::LajeMacica { pavimento, .. }
            | Self::SapataIsolada { pavimento, .. }
            | Self::MuroArrimo { pavimento, .. }
            | Self::BueiroCelular { pavimento, .. }
            | Self::SolidoLivre { pavimento, .. } => pavimento,
        }
    }

    /// Retorna o material de concreto do elemento.
    pub fn material(&self) -> &MaterialConcreto {
        match self {
            Self::PilarRetangular { material, .. }
            | Self::PilarCircular { material, .. }
            | Self::VigaRetangular { material, .. }
            | Self::VigaT { material, .. }
            | Self::LajeMacica { material, .. }
            | Self::SapataIsolada { material, .. }
            | Self::MuroArrimo { material, .. }
            | Self::BueiroCelular { material, .. }
            | Self::SolidoLivre { material, .. } => material,
        }
    }

    /// Retorna a classificação tipológica do elemento.
    pub fn tipo(&self) -> TipoElementoBim {
        match self {
            Self::PilarRetangular { .. } => TipoElementoBim::PilarRetangular,
            Self::PilarCircular { .. } => TipoElementoBim::PilarCircular,
            Self::VigaRetangular { .. } => TipoElementoBim::VigaRetangular,
            Self::VigaT { .. } => TipoElementoBim::VigaT,
            Self::LajeMacica { .. } => TipoElementoBim::LajeMacica,
            Self::SapataIsolada { .. } => TipoElementoBim::SapataIsolada,
            Self::MuroArrimo { .. } => TipoElementoBim::MuroArrimo,
            Self::BueiroCelular { .. } => TipoElementoBim::BueiroCelular,
            Self::SolidoLivre { .. } => TipoElementoBim::SolidoLivre,
        }
    }

    /// Valida estritamente todos os parâmetros geométricos e materiais do elemento.
    pub fn validar(&self) -> Result<(), ErroBim> {
        if self.id().trim().is_empty() {
            return Err(ErroBim::ParametroInvalido {
                mensagem: "identificador do elemento não pode ser vazio".to_owned(),
            });
        }
        if self.pavimento().trim().is_empty() {
            return Err(ErroBim::ParametroInvalido {
                mensagem: format!("elemento `{}` sem pavimento informado", self.id()),
            });
        }
        self.material().validar()?;

        match self {
            Self::PilarRetangular {
                base,
                largura,
                profundidade,
                altura,
                rotacao_rad,
                ..
            } => {
                exigir_ponto3_finito("base", *base)?;
                exigir_positivo("largura", *largura)?;
                exigir_positivo("profundidade", *profundidade)?;
                exigir_positivo("altura", *altura)?;
                exigir_finito("rotacao_rad", *rotacao_rad)?;
            }
            Self::PilarCircular {
                base,
                diametro,
                altura,
                ..
            } => {
                exigir_ponto3_finito("base", *base)?;
                exigir_positivo("diametro", *diametro)?;
                exigir_positivo("altura", *altura)?;
            }
            Self::VigaRetangular {
                inicio,
                fim,
                largura,
                altura,
                ..
            } => {
                exigir_segmento_valido(*inicio, *fim)?;
                exigir_positivo("largura", *largura)?;
                exigir_positivo("altura", *altura)?;
            }
            Self::VigaT {
                inicio,
                fim,
                largura_mesa,
                espessura_mesa,
                largura_alma,
                altura_total,
                ..
            } => {
                exigir_segmento_valido(*inicio, *fim)?;
                exigir_positivo("largura_mesa", *largura_mesa)?;
                exigir_positivo("espessura_mesa", *espessura_mesa)?;
                exigir_positivo("largura_alma", *largura_alma)?;
                exigir_positivo("altura_total", *altura_total)?;
                if *largura_mesa < *largura_alma {
                    return Err(ErroBim::ParametroInvalido {
                        mensagem: "largura_mesa deve ser >= largura_alma".to_owned(),
                    });
                }
                if *altura_total <= *espessura_mesa {
                    return Err(ErroBim::ParametroInvalido {
                        mensagem: "altura_total deve ser > espessura_mesa".to_owned(),
                    });
                }
            }
            Self::LajeMacica {
                contorno_xy,
                cota_topo,
                espessura,
                ..
            } => {
                exigir_finito("cota_topo", *cota_topo)?;
                exigir_positivo("espessura", *espessura)?;
                if contorno_xy.len() < 3 {
                    return Err(ErroBim::GeometriaDegenerada {
                        mensagem: "laje maciça exige pelo menos 3 vértices no contorno".to_owned(),
                    });
                }
                for (idx, pt) in contorno_xy.iter().enumerate() {
                    let [x, y] = *pt;
                    if !x.is_finite() || !y.is_finite() {
                        return Err(ErroBim::DimensaoInvalida {
                            campo: format!("contorno_xy[{idx}]"),
                            valor: if !x.is_finite() { x } else { y },
                        });
                    }
                }
                let limpo = limpar_repetidos(contorno_xy);
                if limpo.len() < 3 {
                    return Err(ErroBim::GeometriaDegenerada {
                        mensagem: "contorno da laje exige 3 vértices distintos".to_owned(),
                    });
                }
                if !poligono_simples(&limpo) {
                    return Err(ErroBim::GeometriaDegenerada {
                        mensagem: "contorno da laje é autointersectante".to_owned(),
                    });
                }
                let (area, _) = area_e_centroide_shoelace(contorno_xy)?;
                if tol::nulo_area(area) {
                    return Err(ErroBim::GeometriaDegenerada {
                        mensagem: "contorno da laje possui área nula".to_owned(),
                    });
                }
            }
            Self::SapataIsolada {
                centro_base,
                largura_x,
                largura_y,
                altura_base,
                altura_pescoco,
                topo_x,
                topo_y,
                ..
            } => {
                exigir_ponto3_finito("centro_base", *centro_base)?;
                exigir_positivo("largura_x", *largura_x)?;
                exigir_positivo("largura_y", *largura_y)?;
                exigir_positivo("altura_base", *altura_base)?;
                exigir_positivo("altura_pescoco", *altura_pescoco)?;
                exigir_positivo("topo_x", *topo_x)?;
                exigir_positivo("topo_y", *topo_y)?;
                if *topo_x > *largura_x || *topo_y > *largura_y {
                    return Err(ErroBim::ParametroInvalido {
                        mensagem: "topo da sapata não pode ser maior que a base".to_owned(),
                    });
                }
            }
            Self::MuroArrimo {
                inicio,
                fim,
                espessura_base,
                espessura_topo,
                altura,
                largura_sapata,
                espessura_sapata,
                ..
            } => {
                exigir_segmento_valido(*inicio, *fim)?;
                exigir_positivo("espessura_base", *espessura_base)?;
                exigir_positivo("espessura_topo", *espessura_topo)?;
                exigir_positivo("altura", *altura)?;
                exigir_positivo("largura_sapata", *largura_sapata)?;
                exigir_positivo("espessura_sapata", *espessura_sapata)?;
            }
            Self::BueiroCelular {
                inicio,
                fim,
                celulas,
                largura_interna,
                altura_interna,
                espessura_parede,
                espessura_laje,
                ..
            } => {
                exigir_segmento_valido(*inicio, *fim)?;
                if *celulas == 0 {
                    return Err(ErroBim::ParametroInvalido {
                        mensagem: "bueiro celular exige celulas >= 1".to_owned(),
                    });
                }
                exigir_positivo("largura_interna", *largura_interna)?;
                exigir_positivo("altura_interna", *altura_interna)?;
                exigir_positivo("espessura_parede", *espessura_parede)?;
                exigir_positivo("espessura_laje", *espessura_laje)?;
            }
            Self::SolidoLivre {
                malha,
                area_forma_m2,
                ..
            } => {
                validar_malha_solido(malha)?;
                exigir_finito("area_forma_m2", *area_forma_m2)?;
                if *area_forma_m2 < 0.0 {
                    return Err(ErroBim::DimensaoInvalida {
                        campo: "area_forma_m2".to_owned(),
                        valor: *area_forma_m2,
                    });
                }
            }
        }
        Ok(())
    }

    /// Calcula os quantitativos analíticos, centroide e AABB do elemento.
    pub fn quantitativo(&self) -> Result<QuantitativoElemento, ErroBim> {
        self.validar()?;
        let mat = self.material();
        let (volume_m3, area_forma_m2, centroide, aabb_min, aabb_max) = match self {
            Self::PilarRetangular {
                base,
                largura,
                profundidade,
                altura,
                rotacao_rad,
                ..
            } => {
                let vol = largura * profundidade * altura;
                let area = 2.0 * (largura + profundidade) * altura;
                let [bx, by, bz] = *base;
                let centro = [bx, by, bz + 0.5 * altura];
                let (sin_r, cos_r) = rotacao_rad.sin_cos();
                let hx = 0.5 * largura;
                let hy = 0.5 * profundidade;
                let cantos = [
                    [
                        bx + (-hx * cos_r - -hy * sin_r),
                        by + (-hx * sin_r + -hy * cos_r),
                    ],
                    [
                        bx + (hx * cos_r - -hy * sin_r),
                        by + (hx * sin_r + -hy * cos_r),
                    ],
                    [
                        bx + (hx * cos_r - hy * sin_r),
                        by + (hx * sin_r + hy * cos_r),
                    ],
                    [
                        bx + (-hx * cos_r - hy * sin_r),
                        by + (-hx * sin_r + hy * cos_r),
                    ],
                ];
                let mut min_x = f64::INFINITY;
                let mut min_y = f64::INFINITY;
                let mut max_x = f64::NEG_INFINITY;
                let mut max_y = f64::NEG_INFINITY;
                for [px, py] in cantos {
                    min_x = min_x.min(px);
                    min_y = min_y.min(py);
                    max_x = max_x.max(px);
                    max_y = max_y.max(py);
                }
                (
                    vol,
                    area,
                    centro,
                    [min_x, min_y, bz],
                    [max_x, max_y, bz + altura],
                )
            }
            Self::PilarCircular {
                base,
                diametro,
                altura,
                ..
            } => {
                let r = 0.5 * diametro;
                let vol = PI * r * r * altura;
                let area = PI * diametro * altura;
                let [bx, by, bz] = *base;
                (
                    vol,
                    area,
                    [bx, by, bz + 0.5 * altura],
                    [bx - r, by - r, bz],
                    [bx + r, by + r, bz + altura],
                )
            }
            Self::VigaRetangular {
                inicio,
                fim,
                largura,
                altura,
                ..
            } => {
                let QuadroEixo { comprimento, v, w } = quadro_eixo(*inicio, *fim)?;
                let vol = largura * altura * comprimento;
                let area = (largura + 2.0 * altura) * comprimento;
                let centro = ponto_medio(*inicio, *fim);
                let hw = 0.5 * largura;
                let hh = 0.5 * altura;
                let perfil = [[-hw, -hh], [hw, -hh], [hw, hh], [-hw, hh]];
                let (min, max) = aabb_extrusao(*inicio, *fim, &perfil, v, w);
                (vol, area, centro, min, max)
            }
            Self::VigaT {
                inicio,
                fim,
                largura_mesa,
                espessura_mesa,
                largura_alma,
                altura_total,
                ..
            } => {
                let QuadroEixo { comprimento, v, w } = quadro_eixo(*inicio, *fim)?;
                let h_alma = altura_total - espessura_mesa;
                let a_mesa = largura_mesa * espessura_mesa;
                let a_alma = largura_alma * h_alma;
                let a_total = a_mesa + a_alma;
                let vol = a_total * comprimento;
                let area = (largura_mesa + 2.0 * altura_total) * comprimento;

                // Centroide local na direção w (eixo centrado em [-altura_total/2, +altura_total/2]).
                let w_mesa = 0.5 * altura_total - 0.5 * espessura_mesa;
                let w_alma = -0.5 * altura_total + 0.5 * h_alma;
                let w_c = (a_mesa * w_mesa + a_alma * w_alma) / a_total;
                let mid = ponto_medio(*inicio, *fim);
                let centro = [
                    mid[0] + w_c * w[0],
                    mid[1] + w_c * w[1],
                    mid[2] + w_c * w[2],
                ];

                let h_top = 0.5 * altura_total;
                let h_bot = -0.5 * altura_total;
                let h_junta = h_top - espessura_mesa;
                let hw_a = 0.5 * largura_alma;
                let hw_m = 0.5 * largura_mesa;
                let perfil = [
                    [-hw_a, h_bot],
                    [hw_a, h_bot],
                    [hw_a, h_junta],
                    [hw_m, h_junta],
                    [hw_m, h_top],
                    [-hw_m, h_top],
                    [-hw_m, h_junta],
                    [-hw_a, h_junta],
                ];
                let (min, max) = aabb_extrusao(*inicio, *fim, &perfil, v, w);
                (vol, area, centro, min, max)
            }
            Self::LajeMacica {
                contorno_xy,
                cota_topo,
                espessura,
                ..
            } => {
                let (area_planta, [cx, cy]) = area_e_centroide_shoelace(contorno_xy)?;
                let perimetro = perimetro_poligono(contorno_xy);
                let vol = area_planta * espessura;
                let area_forma = area_planta + perimetro * espessura;
                let mut min_x = f64::INFINITY;
                let mut min_y = f64::INFINITY;
                let mut max_x = f64::NEG_INFINITY;
                let mut max_y = f64::NEG_INFINITY;
                for &[px, py] in contorno_xy {
                    min_x = min_x.min(px);
                    min_y = min_y.min(py);
                    max_x = max_x.max(px);
                    max_y = max_y.max(py);
                }
                (
                    vol,
                    area_forma,
                    [cx, cy, cota_topo - 0.5 * espessura],
                    [min_x, min_y, cota_topo - espessura],
                    [max_x, max_y, *cota_topo],
                )
            }
            Self::SapataIsolada {
                centro_base,
                largura_x,
                largura_y,
                altura_base,
                altura_pescoco,
                topo_x,
                topo_y,
                ..
            } => {
                let v_base = largura_x * largura_y * altura_base;
                let a1 = largura_x * largura_y;
                let a2 = topo_x * topo_y;
                let v_tronco = (altura_pescoco / 6.0)
                    * (2.0 * a1 + 2.0 * a2 + largura_x * topo_y + topo_x * largura_y);
                let vol = v_base + v_tronco;

                let dx = 0.5 * (largura_x - topo_x);
                let dy = 0.5 * (largura_y - topo_y);
                let apotema_x = altura_pescoco.hypot(dx);
                let apotema_y = altura_pescoco.hypot(dy);
                let area_base_lat = 2.0 * (largura_x + largura_y) * altura_base;
                let area_tronco_lat =
                    (largura_x + topo_x) * apotema_y + (largura_y + topo_y) * apotema_x;
                let area_forma = area_base_lat + area_tronco_lat;

                let [cx, cy, bz] = *centro_base;
                let zc_base = bz + 0.5 * altura_base;
                let num_z = a1 + largura_x * topo_y + topo_x * largura_y + 3.0 * a2;
                let den_z = 2.0 * (2.0 * a1 + 2.0 * a2 + largura_x * topo_y + topo_x * largura_y);
                let zc_tronco = bz + altura_base + altura_pescoco * (num_z / den_z);
                let zc = (v_base * zc_base + v_tronco * zc_tronco) / vol;

                let hx = 0.5 * largura_x.max(*topo_x);
                let hy = 0.5 * largura_y.max(*topo_y);
                (
                    vol,
                    area_forma,
                    [cx, cy, zc],
                    [cx - hx, cy - hy, bz],
                    [cx + hx, cy + hy, bz + altura_base + altura_pescoco],
                )
            }
            Self::MuroArrimo {
                inicio,
                fim,
                espessura_base,
                espessura_topo,
                altura,
                largura_sapata,
                espessura_sapata,
                ..
            } => {
                let QuadroEixo { comprimento, v, w } = quadro_eixo(*inicio, *fim)?;
                let a_sapata = largura_sapata * espessura_sapata;
                let a_parede = 0.5 * (espessura_base + espessura_topo) * altura;
                let a_total = a_sapata + a_parede;
                let vol = a_total * comprimento;

                let incl_parede = altura.hypot(0.5 * (espessura_base - espessura_topo));
                let area_forma = (2.0 * espessura_sapata + 2.0 * incl_parede) * comprimento;

                let w_sap = 0.5 * espessura_sapata;
                let w_par = espessura_sapata
                    + (altura / 3.0) * (espessura_base + 2.0 * espessura_topo)
                        / (espessura_base + espessura_topo);
                let w_c = (a_sapata * w_sap + a_parede * w_par) / a_total;
                let mid = ponto_medio(*inicio, *fim);
                let centro = [
                    mid[0] + w_c * w[0],
                    mid[1] + w_c * w[1],
                    mid[2] + w_c * w[2],
                ];

                let h_sap = 0.5 * largura_sapata;
                let h_base = 0.5 * espessura_base;
                let h_topo = 0.5 * espessura_topo;
                let perfil = [
                    [-h_sap, 0.0],
                    [h_sap, 0.0],
                    [h_sap, *espessura_sapata],
                    [h_base, *espessura_sapata],
                    [h_topo, espessura_sapata + altura],
                    [-h_topo, espessura_sapata + altura],
                    [-h_base, *espessura_sapata],
                    [-h_sap, *espessura_sapata],
                ];
                let (min, max) = aabb_extrusao(*inicio, *fim, &perfil, v, w);
                (vol, area_forma, centro, min, max)
            }
            Self::BueiroCelular {
                inicio,
                fim,
                celulas,
                largura_interna,
                altura_interna,
                espessura_parede,
                espessura_laje,
                ..
            } => {
                let QuadroEixo { comprimento, v, w } = quadro_eixo(*inicio, *fim)?;
                let n = f64::from(*celulas);
                let w_ext = n * largura_interna + (n + 1.0) * espessura_parede;
                let h_ext = altura_interna + 2.0 * espessura_laje;
                let a_concreto = w_ext * h_ext - n * largura_interna * altura_interna;
                let vol = a_concreto * comprimento;
                let area_forma =
                    (2.0 * h_ext + n * 2.0 * (largura_interna + altura_interna)) * comprimento;

                let mid = ponto_medio(*inicio, *fim);
                let w_c = 0.5 * h_ext;
                let centro = [
                    mid[0] + w_c * w[0],
                    mid[1] + w_c * w[1],
                    mid[2] + w_c * w[2],
                ];
                let hw = 0.5 * w_ext;
                let perfil = [[-hw, 0.0], [hw, 0.0], [hw, h_ext], [-hw, h_ext]];
                let (min, max) = aabb_extrusao(*inicio, *fim, &perfil, v, w);
                (vol, area_forma, centro, min, max)
            }
            Self::SolidoLivre {
                malha,
                area_forma_m2,
                ..
            } => {
                let vol = volume_malha_fechada(malha)?;
                let (centro, min, max) = centroide_e_caixa(malha, vol)?;
                (vol, *area_forma_m2, centro, min, max)
            }
        };

        let peso_kn = volume_m3 * mat.densidade_kn_m3;
        let peso_ton = peso_kn / GRAVIDADE;
        Ok(QuantitativoElemento {
            id: self.id().to_owned(),
            pavimento: self.pavimento().to_owned(),
            tipo: self.tipo(),
            volume_m3,
            area_forma_m2,
            peso_kn,
            peso_ton,
            centroide,
            aabb_min,
            aabb_max,
        })
    }
}

/// Calcula os quantitativos e agrega totais por tipo, pavimento e geral.
pub fn resumir_projeto(elementos: &[ElementoBim]) -> Result<ResumoProjetoBim, ErroBim> {
    if elementos.is_empty() {
        return Err(ErroBim::ProjetoVazio);
    }
    let mut ids = BTreeSet::new();
    let mut por_tipo: BTreeMap<TipoElementoBim, TotaisGrupo> = BTreeMap::new();
    let mut por_pavimento: BTreeMap<String, TotaisGrupo> = BTreeMap::new();
    let mut lista = Vec::with_capacity(elementos.len());
    let mut vol_total = 0.0;
    let mut area_total = 0.0;
    let mut peso_kn_total = 0.0;
    let mut peso_ton_total = 0.0;

    for el in elementos {
        if !ids.insert(el.id().to_owned()) {
            return Err(ErroBim::IdDuplicado {
                id: el.id().to_owned(),
            });
        }
        let q = el.quantitativo()?;
        vol_total += q.volume_m3;
        area_total += q.area_forma_m2;
        peso_kn_total += q.peso_kn;
        peso_ton_total += q.peso_ton;
        por_tipo.entry(q.tipo).or_default().acumular(&q);
        por_pavimento
            .entry(q.pavimento.clone())
            .or_default()
            .acumular(&q);
        lista.push(q);
    }

    Ok(ResumoProjetoBim {
        total_elementos: lista.len(),
        volume_total_m3: vol_total,
        area_forma_total_m2: area_total,
        peso_total_kn: peso_kn_total,
        peso_total_ton: peso_ton_total,
        por_tipo,
        por_pavimento,
        elementos: lista,
    })
}

pub(crate) fn exigir_finito(campo: &str, valor: f64) -> Result<(), ErroBim> {
    if !valor.is_finite() {
        return Err(ErroBim::DimensaoInvalida {
            campo: campo.to_owned(),
            valor,
        });
    }
    Ok(())
}

pub(crate) fn exigir_positivo(campo: &str, valor: f64) -> Result<(), ErroBim> {
    if !valor.is_finite() || valor <= 0.0 {
        return Err(ErroBim::DimensaoInvalida {
            campo: campo.to_owned(),
            valor,
        });
    }
    Ok(())
}

pub(crate) fn exigir_ponto3_finito(campo: &str, p: [f64; 3]) -> Result<(), ErroBim> {
    for (idx, v) in p.into_iter().enumerate() {
        if !v.is_finite() {
            return Err(ErroBim::DimensaoInvalida {
                campo: format!("{campo}[{idx}]"),
                valor: v,
            });
        }
    }
    Ok(())
}

pub(crate) fn exigir_segmento_valido(inicio: [f64; 3], fim: [f64; 3]) -> Result<(), ErroBim> {
    exigir_ponto3_finito("inicio", inicio)?;
    exigir_ponto3_finito("fim", fim)?;
    let dx = fim[0] - inicio[0];
    let dy = fim[1] - inicio[1];
    let dz = fim[2] - inicio[2];
    let comp = (dx * dx + dy * dy + dz * dz).sqrt();
    if tol::nulo_comprimento(comp) {
        return Err(ErroBim::GeometriaDegenerada {
            mensagem: "eixo do elemento possui comprimento nulo".to_owned(),
        });
    }
    Ok(())
}

/// Base ortonormal direita ao longo de um eixo 3D.
pub(crate) struct QuadroEixo {
    pub comprimento: f64,
    pub v: [f64; 3],
    pub w: [f64; 3],
}

/// Retorna o comprimento e a base ortonormal direita `(v, w)` ao longo de `inicio -> fim`.
pub(crate) fn quadro_eixo(inicio: [f64; 3], fim: [f64; 3]) -> Result<QuadroEixo, ErroBim> {
    let dx = fim[0] - inicio[0];
    let dy = fim[1] - inicio[1];
    let dz = fim[2] - inicio[2];
    let comp = (dx * dx + dy * dy + dz * dz).sqrt();
    if tol::nulo_comprimento(comp) {
        return Err(ErroBim::GeometriaDegenerada {
            mensagem: "eixo do elemento possui comprimento nulo".to_owned(),
        });
    }
    let u = [dx / comp, dy / comp, dz / comp];
    let horiz = u[0].hypot(u[1]);
    let v = if tol::nulo_comprimento(horiz) {
        [1.0, 0.0, 0.0]
    } else {
        [-u[1] / horiz, u[0] / horiz, 0.0]
    };
    let w = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    Ok(QuadroEixo {
        comprimento: comp,
        v,
        w,
    })
}

fn ponto_medio(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        0.5 * (a[0] + b[0]),
        0.5 * (a[1] + b[1]),
        0.5 * (a[2] + b[2]),
    ]
}

fn aabb_extrusao(
    inicio: [f64; 3],
    fim: [f64; 3],
    perfil: &[[f64; 2]],
    v: [f64; 3],
    w: [f64; 3],
) -> ([f64; 3], [f64; 3]) {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for base in [inicio, fim] {
        for &[pv, pw] in perfil {
            let pt = [
                base[0] + pv * v[0] + pw * w[0],
                base[1] + pv * v[1] + pw * w[1],
                base[2] + pv * v[2] + pw * w[2],
            ];
            min[0] = min[0].min(pt[0]);
            min[1] = min[1].min(pt[1]);
            min[2] = min[2].min(pt[2]);
            max[0] = max[0].max(pt[0]);
            max[1] = max[1].max(pt[1]);
            max[2] = max[2].max(pt[2]);
        }
    }
    (min, max)
}

/// Área (positiva) e centroide 2D pela fórmula do cadarço (shoelace).
///
/// As contas são feitas em coordenadas relativas ao 1º vértice (coordenadas UTM grandes perdem
/// precisão na soma dos produtos cruzados); a origem é somada de volta ao centroide.
pub(crate) fn area_e_centroide_shoelace(contorno: &[[f64; 2]]) -> Result<(f64, [f64; 2]), ErroBim> {
    let n = contorno.len();
    if n < 3 {
        return Err(ErroBim::GeometriaDegenerada {
            mensagem: "polígono exige ao menos 3 vértices".to_owned(),
        });
    }
    let Some(&[ox, oy]) = contorno.first() else {
        return Err(ErroBim::GeometriaDegenerada {
            mensagem: "índice de contorno inválido".to_owned(),
        });
    };
    let mut soma_area = 0.0;
    let mut cx_acc = 0.0;
    let mut cy_acc = 0.0;
    for i in 0..n {
        let Some(&[x0, y0]) = contorno.get(i) else {
            return Err(ErroBim::GeometriaDegenerada {
                mensagem: "índice de contorno inválido".to_owned(),
            });
        };
        let Some(&[x1, y1]) = contorno.get((i + 1) % n) else {
            return Err(ErroBim::GeometriaDegenerada {
                mensagem: "índice de contorno inválido".to_owned(),
            });
        };
        let (x0, y0, x1, y1) = (x0 - ox, y0 - oy, x1 - ox, y1 - oy);
        let cruz = x0 * y1 - x1 * y0;
        soma_area += cruz;
        cx_acc += (x0 + x1) * cruz;
        cy_acc += (y0 + y1) * cruz;
    }
    let area_abs = 0.5 * soma_area.abs();
    if tol::nulo_area(area_abs) {
        return Err(ErroBim::GeometriaDegenerada {
            mensagem: "polígono com área nula".to_owned(),
        });
    }
    let fator = 1.0 / (3.0 * soma_area);
    Ok((area_abs, [ox + cx_acc * fator, oy + cy_acc * fator]))
}

/// Retira vértices consecutivos coincidentes (distância nula dentro de `tol::COMPRIMENTO`),
/// inclusive o último igual ao primeiro (fecho repetido de polilinha).
pub(crate) fn limpar_repetidos(contorno: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut saida: Vec<[f64; 2]> = Vec::with_capacity(contorno.len());
    for &p in contorno {
        if let Some(&ultimo) = saida.last()
            && tol::nulo_comprimento(distancia(ultimo, p))
        {
            continue;
        }
        saida.push(p);
    }
    while saida.len() > 1 {
        let (Some(&primeiro), Some(&ultimo)) = (saida.first(), saida.last()) else {
            break;
        };
        if !tol::nulo_comprimento(distancia(primeiro, ultimo)) {
            break;
        }
        saida.pop();
    }
    saida
}

/// Indica se o contorno fechado é simples: nenhum par de arestas não vizinhas se cruza nem se toca.
/// Espera o contorno já sem vértices repetidos.
pub(crate) fn poligono_simples(pts: &[[f64; 2]]) -> bool {
    let n = pts.len();
    let arestas: Vec<([f64; 2], [f64; 2])> = pts
        .iter()
        .copied()
        .zip(pts.iter().copied().cycle().skip(1))
        .collect();
    for (i, &(a, b)) in arestas.iter().enumerate() {
        for (j, &(c, d)) in arestas.iter().enumerate().skip(i + 1) {
            let vizinhas = j == i + 1 || (i == 0 && j + 1 == n);
            if !vizinhas && segmentos_tocam(a, b, c, d) {
                return false;
            }
        }
    }
    true
}

fn distancia(a: [f64; 2], b: [f64; 2]) -> f64 {
    let [ax, ay] = a;
    let [bx, by] = b;
    (bx - ax).hypot(by - ay)
}

/// Produto vetorial (b - a) x (c - a): positivo se `c` está à esquerda de `a -> b`.
fn orientacao(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    let [ax, ay] = a;
    let [bx, by] = b;
    let [cx, cy] = c;
    (bx - ax) * (cy - ay) - (by - ay) * (cx - ax)
}

fn distancia_ponto_segmento(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let [px, py] = p;
    let [ax, ay] = a;
    let [bx, by] = b;
    let (vx, vy) = (bx - ax, by - ay);
    let len2 = vx * vx + vy * vy;
    let t = if len2 > 0.0 {
        (((px - ax) * vx + (py - ay) * vy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (px - (ax + t * vx)).hypot(py - (ay + t * vy))
}

/// Segmentos `ab` e `cd` se cruzam (propriamente) ou se tocam (extremo de um sobre o outro).
fn segmentos_tocam(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    let o1 = orientacao(a, b, c);
    let o2 = orientacao(a, b, d);
    let o3 = orientacao(c, d, a);
    let o4 = orientacao(c, d, b);
    if o1 * o2 < 0.0 && o3 * o4 < 0.0 {
        return true;
    }
    tol::nulo_comprimento(distancia_ponto_segmento(c, a, b))
        || tol::nulo_comprimento(distancia_ponto_segmento(d, a, b))
        || tol::nulo_comprimento(distancia_ponto_segmento(a, c, d))
        || tol::nulo_comprimento(distancia_ponto_segmento(b, c, d))
}

fn perimetro_poligono(contorno: &[[f64; 2]]) -> f64 {
    let n = contorno.len();
    let mut perim = 0.0;
    for i in 0..n {
        if let (Some(&[x0, y0]), Some(&[x1, y1])) = (contorno.get(i), contorno.get((i + 1) % n)) {
            perim += (x1 - x0).hypot(y1 - y0);
        }
    }
    perim
}

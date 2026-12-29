//! Avisos de detalhamento (normas, Parte 1): conta pura sobre a peça já armada, sem erro e sem pânico.
//!
//! Cada função recebe os dados de uma peça (pilar, viga, face de laje, parede ou muro, sapata) e
//! devolve os avisos das regras de detalhamento que a peça não cumpre. Cada regra cita o item da
//! norma no texto do aviso. Os avisos não impedem nada e não são dimensionamento: dizem onde
//! conferir a peça. O cálculo de esforços e de resistência não entra aqui.
//!
//! Regras de registro: um aviso por código (fica o de maior razão entre valor e limite; no empate,
//! o primeiro registrado). As funções devolvem os avisos na ordem de [`CodigoAviso`]. Comprimentos
//! em centímetros e Ø em milímetros, como indicado em cada campo. Entrada inválida (número não
//! finito, medida ou brita não positiva, cobrimento negativo) devolve lista vazia.

use std::collections::BTreeMap;
use std::f64::consts::PI;

use aco_catalogo::formato::{AnguloGancho, UsoDobra, ponta_gancho_cm};
use aco_catalogo::{Aco, Bitola, aviso_aco_bitola};
use civil_base::tol;

use crate::traspasse::{
    Aderencia, Proporcao, cm_inteiro, emenda_por_traspasse, traspasse_exato_cm,
};

/// Lado maior acima de tantas vezes o menor: pilar-parede (NBR 6118, 18.4.1 e 18.5).
const PILAR_PAREDE_VEZES_LADO: f64 = 5.0;
/// Barra longitudinal mínima do pilar: 10 mm, em cm (NBR 6118, 18.4.2.1).
const BITOLA_MIN_PILAR_CM: f64 = 1.0;
/// Barra longitudinal máxima do pilar: 1/8 do lado menor (NBR 6118, 18.4.2.1).
const BITOLA_MAX_PILAR_DIVISOR: f64 = 8.0;
/// Estribo mínimo: 1/4 do diâmetro da barra longitudinal (NBR 6118, 18.4.3).
const ESTRIBO_MIN_DIVISOR: f64 = 4.0;
/// Exceção do estribo menor: passo até 90 000·(Øt²/Ø)/fyk mm, que em cm é 9000·(Øt²/Ø)/fyk (NBR 6118, 18.4.3).
const ESTRIBO_EXCECAO_CM: f64 = 9000.0;
/// Resistência característica do aço CA-50, em MPa (NBR 7480).
const FYK_CA50: f64 = 500.0;
/// Resistência característica do aço CA-60, em MPa (NBR 7480).
const FYK_CA60: f64 = 600.0;
/// Passo máximo do estribo do pilar: 20 cm, o lado menor e 12 Ø (NBR 6118, 18.4.3).
const PASSO_ESTRIBO_PILAR_MAX_CM: f64 = 20.0;
/// Passo máximo do estribo do pilar, em diâmetros da barra longitudinal (NBR 6118, 18.4.3).
const PASSO_ESTRIBO_PILAR_VEZES_DIAMETRO: f64 = 12.0;
/// Espaçamento máximo entre barras longitudinais do pilar: 40 cm (NBR 6118, 18.4.2.2).
const ESPACAMENTO_PILAR_MAX_CM: f64 = 40.0;
/// Espaçamento máximo entre barras longitudinais do pilar, em vezes o lado menor (NBR 6118, 18.4.2.2).
const ESPACAMENTO_PILAR_VEZES_LADO: f64 = 2.0;
/// Alcance do canto do estribo, em vezes o Ø do estribo em mm: 20 Øt em cm (NBR 6118, 18.2.4).
const ALCANCE_FLAMBAGEM_VEZES_DIAMETRO_MM: f64 = 2.0;
/// Vão livre mínimo entre barras, em cm (NBR 6118, 18.3.2.2 e 18.4.2.2).
const VAO_MIN_CM: f64 = 2.0;
/// Fator sobre a brita (e sobre o cobrimento, na brita): 1,2 vez (NBR 6118, 7.4.7.6 e 18.3.2.2).
const FATOR_BRITA: f64 = 1.2;
/// Taxa mínima de aço longitudinal do pilar, em % da seção (NBR 6118, 17.3.5.3).
const TAXA_MIN_PCT: f64 = 0.4;
/// Taxa máxima de aço longitudinal do pilar, em % da seção (NBR 6118, 17.3.5.3).
const TAXA_MAX_PCT: f64 = 8.0;
/// Cobrimento mínimo do pilar junto da fundação, em cm (NBR 6118, Tabela 7.2, nota d).
const COBRIMENTO_SOLO_CM: f64 = 4.5;
/// Estribo da viga: no máximo 1/10 da largura (NBR 6118, 18.3.3.2).
const DIVISOR_ESTRIBO_VIGA: f64 = 10.0;
/// Passo máximo do estribo da viga, em cm: o menor entre este valor e 0,6 d (NBR 6118, 18.3.3.2).
const PASSO_ESTRIBO_VIGA_MAX_CM: f64 = 30.0;
/// Fração da altura útil que limita o passo do estribo da viga (NBR 6118, 18.3.3.2).
const FRACAO_D_ESTRIBO_VIGA: f64 = 0.6;
/// Altura da viga acima da qual vale a armadura de pele, em cm (NBR 6118, 17.3.5.2.3).
const ALTURA_PELE_CM: f64 = 60.0;
/// Fração da área de concreto (b·h) mínima para a pele, por face (NBR 6118, 17.3.5.2.3).
const FRACAO_PELE: f64 = 0.001;
/// Teto da armadura de pele: 5 cm² por metro de altura (NBR 6118, 17.3.5.2.3).
const TETO_PELE_CM2_POR_M: f64 = 5.0;
/// Passo máximo das barras de pele, em cm (NBR 6118, 18.3.5).
const PASSO_PELE_MAX_CM: f64 = 20.0;
/// Divisor da altura útil para o passo das barras de pele: d/3 (NBR 6118, 18.3.5).
const DIVISOR_PASSO_PELE_D: f64 = 3.0;
/// Barra de laje: no máximo 1/8 da espessura (NBR 6118, 20.1).
const DIVISOR_BITOLA_LAJE: f64 = 8.0;
/// Passo máximo da armadura principal de laje, em cm, sem Ø de 20 mm ou mais (NBR 6118, 20.1).
const PASSO_LAJE_MAX_CM: f64 = 20.0;
/// Passo máximo da armadura principal de laje, em vezes a espessura (NBR 6118, 20.1).
const LAJE_VEZES_ESPESSURA: f64 = 2.0;
/// Diâmetro, em mm, a partir do qual o passo principal de laje é 15 Ø (NBR 6118, 20.1).
const DIAMETRO_PRINCIPAL_MIN_MM: f64 = 20.0;
/// Passo principal de laje com Ø de 20 mm ou mais: 15 Ø, que em cm é 1,5 vez o Ø em mm (NBR 6118, 20.1).
const PRINCIPAL_VEZES_DIAMETRO_MM: f64 = 1.5;
/// Passo máximo da armadura secundária de laje, em cm (NBR 6118, 20.1; decisão do diretor).
const PASSO_SECUNDARIA_MAX_CM: f64 = 33.0;

/// Código de um aviso de detalhamento. A ordem das variantes é a ordem de saída das funções.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CodigoAviso {
    /// Lado maior do pilar acima de 5 vezes o menor: pilar-parede.
    PilarParede,
    /// Barra longitudinal do pilar abaixo de 10 mm.
    PilarBitolaMin,
    /// Barra longitudinal do pilar acima de 1/8 do lado menor.
    PilarBitolaMax,
    /// Estribo do pilar menor que 1/4 da barra longitudinal.
    PilarEstriboMin,
    /// Passo real do estribo do pilar acima do máximo.
    PilarEstriboPasso,
    /// Vão livre entre barras abaixo do mínimo (pilar e viga).
    VaoMin,
    /// Espaçamento entre barras longitudinais do pilar acima do máximo.
    PilarEspacamentoMax,
    /// Barras longitudinais sem a segurança do canto do estribo (flambagem).
    PilarFlambagem,
    /// Taxa de aço longitudinal do pilar abaixo do mínimo.
    PilarTaxaMin,
    /// Taxa de aço longitudinal do pilar acima do máximo (em dobro com emenda).
    PilarTaxaMax,
    /// Cobrimento do pilar junto da fundação abaixo do mínimo.
    PilarCobrimentoSolo,
    /// Estribo da viga acima de 1/10 da largura.
    VigaEstriboMax,
    /// Passo real do estribo da viga acima do máximo.
    VigaEstriboPasso,
    /// Armadura de pele da viga abaixo do mínimo, por face.
    VigaPeleArea,
    /// Passo das barras de pele da viga acima do máximo.
    VigaPelePasso,
    /// Barra de laje acima de 1/8 da espessura.
    LajeBitolaMax,
    /// Passo da armadura principal de laje acima do máximo.
    LajePassoPrincipal,
    /// Passo da armadura secundária de laje acima do máximo.
    LajePassoSecundaria,
    /// Malha de sapata com pontas retas.
    SapataSemGancho,
    /// Ponta dobrada da malha de sapata menor que o mínimo.
    SapataGanchoCurto,
    /// Brita acima de 1,2 vez o cobrimento.
    BritaCobrimento,
    /// Fio de CA-60 com bitola acima de Ø10 mm.
    AcoFioGrosso,
    /// Barra de CA-50 com bitola abaixo de Ø6,3 mm.
    AcoBarraFina,
    /// Cobrimento até a face da barra menor que o diâmetro dela.
    CobrimentoBarra,
    /// Traspasse digitado abaixo do calculado para a barra na tensão máxima (NBR 6118, 9.5.2.2).
    /// Valor e limite em cm; o limite é o cm inteiro do calculado.
    TraspasseCurto,
    /// Barra acima de Ø32 mm com mais de 12 m: não se emenda por traspasse (NBR 6118, 9.5.2).
    /// Valor e limite em mm (diâmetro da barra e maior Ø que se emenda).
    TraspasseBitola,
}

impl CodigoAviso {
    /// Sigla do código, como nas listas de avisos (`PIL_PAREDE`, `VAO_MIN`, ...).
    #[must_use]
    pub const fn sigla(self) -> &'static str {
        match self {
            Self::PilarParede => "PIL_PAREDE",
            Self::PilarBitolaMin => "PIL_BITOLA_MIN",
            Self::PilarBitolaMax => "PIL_BITOLA_MAX",
            Self::PilarEstriboMin => "PIL_ESTRIBO_MIN",
            Self::PilarEstriboPasso => "PIL_ESTRIBO_PASSO",
            Self::VaoMin => "VAO_MIN",
            Self::PilarEspacamentoMax => "PIL_ESP_MAX",
            Self::PilarFlambagem => "PIL_FLAMBAGEM",
            Self::PilarTaxaMin => "PIL_TAXA_MIN",
            Self::PilarTaxaMax => "PIL_TAXA_MAX",
            Self::PilarCobrimentoSolo => "PIL_COB_SOLO",
            Self::VigaEstriboMax => "VIG_ESTRIBO_MAX",
            Self::VigaEstriboPasso => "VIG_ESTRIBO_PASSO",
            Self::VigaPeleArea => "VIG_PELE_AREA",
            Self::VigaPelePasso => "VIG_PELE_PASSO",
            Self::LajeBitolaMax => "LAJ_BITOLA_MAX",
            Self::LajePassoPrincipal => "LAJ_PASSO_PRINCIPAL",
            Self::LajePassoSecundaria => "LAJ_PASSO_SECUNDARIA",
            Self::SapataSemGancho => "SAP_SEM_GANCHO",
            Self::SapataGanchoCurto => "SAP_GANCHO_CURTO",
            Self::BritaCobrimento => "BRITA_COB",
            Self::AcoFioGrosso => "ACO_FIO_GROSSO",
            Self::AcoBarraFina => "ACO_BARRA_FINA",
            Self::CobrimentoBarra => "COB_BARRA",
            Self::TraspasseCurto => "TRASPASSE_CURTO",
            Self::TraspasseBitola => "TRASPASSE_BITOLA",
        }
    }

    /// Código de mínimo: o valor fica abaixo do limite, e a razão é `limite / valor`.
    const fn e_minimo(self) -> bool {
        matches!(
            self,
            Self::PilarBitolaMin
                | Self::PilarEstriboMin
                | Self::VaoMin
                | Self::PilarTaxaMin
                | Self::PilarCobrimentoSolo
                | Self::VigaPeleArea
                | Self::SapataGanchoCurto
                | Self::AcoBarraFina
                | Self::CobrimentoBarra
                | Self::TraspasseCurto
        )
    }

    /// Código cuja medida está guardada em cm e que o texto mostra em mm (×10).
    const fn texto_em_mm(self) -> bool {
        matches!(
            self,
            Self::PilarBitolaMin
                | Self::PilarBitolaMax
                | Self::PilarEstriboMin
                | Self::VigaEstriboMax
                | Self::LajeBitolaMax
                | Self::BritaCobrimento
        )
    }
}

/// Um aviso: código da regra, valor medido e limite, na unidade do código.
///
/// Unidades: cm para comprimento, % para taxa, cm² para área de pele, contagem para barras soltas,
/// mm para os dois códigos de aço (`AcoFioGrosso`, `AcoBarraFina`) e para `TraspasseBitola`;
/// cm para `TraspasseCurto`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aviso {
    /// Código da regra.
    pub codigo: CodigoAviso,
    /// Valor medido na peça, na unidade do código.
    pub valor: f64,
    /// Limite da regra, na mesma unidade do valor.
    pub limite: f64,
}

impl Aviso {
    /// Quanto o valor passa do limite: `valor / limite` nos máximos e `limite / valor` nos mínimos.
    ///
    /// Infinito se um mínimo tem valor não positivo; 1,0 se o limite de um máximo não é positivo.
    #[must_use]
    pub fn razao(&self) -> f64 {
        if self.codigo.e_minimo() {
            if self.valor <= 0.0 {
                f64::INFINITY
            } else {
                self.limite / self.valor
            }
        } else if self.limite <= 0.0 {
            1.0
        } else {
            self.valor / self.limite
        }
    }

    /// Texto do aviso, sem prefixo de comando. Números com 1 a 4 casas decimais, em vírgula.
    #[must_use]
    pub fn texto(&self) -> String {
        let fator = if self.codigo.texto_em_mm() { 10.0 } else { 1.0 };
        let (v, l) = par(self.valor * fator, self.limite * fator);
        match self.codigo {
            CodigoAviso::PilarParede => format!(
                "lado maior de {v} cm; acima de {l} cm (5 vezes o menor) o pilar é pilar-parede e pede conferência própria (NBR 6118, 18.4.1 e 18.5)"
            ),
            CodigoAviso::PilarBitolaMin => {
                format!("barra longitudinal de Ø{v} mm; o mínimo é Ø{l} mm (NBR 6118, 18.4.2.1)")
            }
            CodigoAviso::PilarBitolaMax => format!(
                "barra longitudinal de Ø{v} mm; o máximo é Ø{l} mm, 1/8 do lado menor (NBR 6118, 18.4.2.1)"
            ),
            CodigoAviso::PilarEstriboMin => format!(
                "estribo de Ø{v} mm; o mínimo é Ø{l} mm, 1/4 da barra longitudinal (NBR 6118, 18.4.3)"
            ),
            CodigoAviso::PilarEstriboPasso => {
                format!("estribos a cada {v} cm; o máximo é {l} cm (NBR 6118, 18.4.3)")
            }
            CodigoAviso::VaoMin => format!(
                "vão livre de {v} cm entre barras; o mínimo é {l} cm (NBR 6118, 18.3.2.2 na viga e 18.4.2.2 no pilar)"
            ),
            CodigoAviso::PilarEspacamentoMax => format!(
                "barras longitudinais a cada {v} cm, de eixo a eixo; o máximo é {l} cm (NBR 6118, 18.4.2.2)"
            ),
            CodigoAviso::PilarFlambagem => format!(
                "{v} barras longitudinais longe do canto do estribo, que segura até 2 barras a até {l} cm dele: ponha grampo suplementar (NBR 6118, 18.2.4)"
            ),
            CodigoAviso::PilarTaxaMin => {
                format!("aço longitudinal de {v} % da seção; o mínimo é {l} % (NBR 6118, 17.3.5.3)")
            }
            CodigoAviso::PilarTaxaMax => format!(
                "aço longitudinal de {v} % da seção, em dobro onde há emenda; o máximo é {l} % (NBR 6118, 17.3.5.3)"
            ),
            CodigoAviso::PilarCobrimentoSolo => format!(
                "cobrimento de {v} cm no pilar junto da fundação; o mínimo é {l} cm (NBR 6118, Tabela 7.2, nota d)"
            ),
            CodigoAviso::VigaEstriboMax => format!(
                "estribo de Ø{v} mm; o máximo é Ø{l} mm, 1/10 da largura (NBR 6118, 18.3.3.2)"
            ),
            CodigoAviso::VigaEstriboPasso => {
                format!("estribos a cada {v} cm; o máximo é {l} cm (NBR 6118, 18.3.3.2)")
            }
            CodigoAviso::VigaPeleArea => format!(
                "armadura de pele de {v} cm² por face; o mínimo é {l} cm² em viga com mais de 60 cm de altura (NBR 6118, 17.3.5.2.3)"
            ),
            CodigoAviso::VigaPelePasso => format!(
                "barras de pele a cada {v} cm; o máximo é {l} cm (NBR 6118, 17.3.5.2.3 e 18.3.5)"
            ),
            CodigoAviso::LajeBitolaMax => {
                format!("barra de Ø{v} mm; o máximo é Ø{l} mm, 1/8 da espessura (NBR 6118, 20.1)")
            }
            CodigoAviso::LajePassoPrincipal => {
                format!("barras principais a cada {v} cm; o máximo é {l} cm (NBR 6118, 20.1)")
            }
            CodigoAviso::LajePassoSecundaria => {
                format!("barras secundárias a cada {v} cm; o máximo é {l} cm (NBR 6118, 20.1)")
            }
            CodigoAviso::SapataSemGancho => {
                "malha com pontas retas; use as pontas dobradas para cima (NBR 6118, 22.6.4.1.1)"
                    .to_string()
            }
            CodigoAviso::SapataGanchoCurto => format!(
                "ponta dobrada da malha com {v} cm de altura; o mínimo é {l} cm (NBR 6118, 9.4.2.3 e 22.6.4.1.1)"
            ),
            CodigoAviso::BritaCobrimento => format!(
                "brita de {v} mm; o máximo é {l} mm, 1,2 vez o cobrimento (NBR 6118, 7.4.7.6)"
            ),
            CodigoAviso::AcoFioGrosso => {
                format!("CA-60 com Ø{v} mm; o fio CA-60 vai até Ø{l} mm (NBR 7480, 4.1)")
            }
            CodigoAviso::AcoBarraFina => {
                format!("CA-50 com Ø{v} mm; a barra CA-50 começa em Ø{l} mm (NBR 7480, 4.1)")
            }
            CodigoAviso::CobrimentoBarra => format!(
                "cobrimento de {v} cm até a face da barra; o mínimo é {l} cm, o diâmetro dela (NBR 6118, 7.4.7.5)"
            ),
            CodigoAviso::TraspasseCurto => format!(
                "traspasse de {v} cm; o calculado para a barra na tensão máxima é {l} cm (NBR 6118, 9.5.2.2)"
            ),
            CodigoAviso::TraspasseBitola => format!(
                "barra de Ø{v} mm com mais de 12 m ficou inteira; acima de Ø{l} mm não se emenda por traspasse: use luva ou solda (NBR 6118, 9.5.2)"
            ),
        }
    }
}

/// Um aviso por código, o de maior razão. No empate, fica o primeiro que chegou.
///
/// Devolve na ordem de [`CodigoAviso`]. Não confere a entrada: o registro só ordena os avisos.
#[must_use]
pub fn piores(avisos: impl IntoIterator<Item = Aviso>) -> Vec<Aviso> {
    let mut registro = Registro::default();
    for aviso in avisos {
        registro.registra(aviso);
    }
    registro.into_vec()
}

/// Maior vão entre posições vizinhas, em cm: as posições são ordenadas antes. Com menos de duas,
/// devolve 0.
#[must_use]
pub fn maior_vao_cm(posicoes_cm: &[f64]) -> f64 {
    let mut ordenadas = posicoes_cm.to_vec();
    ordenadas.sort_by(f64::total_cmp);
    ordenadas
        .iter()
        .zip(ordenadas.iter().skip(1))
        .map(|(antes, depois)| depois - antes)
        .fold(0.0_f64, f64::max)
}

/// Barra longitudinal: bitola e quantidade numa face ou fileira.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Barras {
    /// Bitola da barra.
    pub bitola: Bitola,
    /// Quantidade de barras (0 vale como ausente).
    pub n: u32,
}

/// Dados de um pilar retangular armado.
#[derive(Debug, Clone, PartialEq)]
pub struct DadosPilar {
    /// Largura, em cm.
    pub largura_cm: f64,
    /// Altura da seção (o outro lado), em cm.
    pub altura_cm: f64,
    /// Cobrimento do concreto ao estribo, em cm.
    pub cobrimento_cm: f64,
    /// Categoria do aço da barra longitudinal.
    pub aco: Aco,
    /// Bitola da barra longitudinal.
    pub barra: Bitola,
    /// Barras em cada face perpendicular à altura, com os cantos (menos de 2 vale 2).
    pub n: u32,
    /// Intermediárias em cada uma das outras duas faces.
    pub inter: u32,
    /// Categoria do aço do estribo.
    pub aco_estribo: Aco,
    /// Bitola do estribo.
    pub estribo: Bitola,
    /// Posições de TODOS os estribos ao longo do pilar, em cm, em qualquer ordem.
    pub posicoes_estribos_cm: Vec<f64>,
    /// Espera da barra longitudinal acima do pilar, em cm (0 se não há).
    pub espera_cm: f64,
    /// Se há emenda no pé da barra longitudinal.
    pub emenda_no_pe: bool,
    /// Diâmetro máximo da brita, em mm.
    pub brita_mm: f64,
    /// Se o pilar está sobre uma sapata armada.
    pub sobre_sapata: bool,
}

/// Dados de uma viga retangular armada.
#[derive(Debug, Clone, PartialEq)]
pub struct DadosViga {
    /// Largura, em cm.
    pub largura_cm: f64,
    /// Altura, em cm.
    pub altura_cm: f64,
    /// Cobrimento do concreto ao estribo, em cm.
    pub cobrimento_cm: f64,
    /// Categoria do aço longitudinal.
    pub aco: Aco,
    /// Fileira inferior (`None` ou `n = 0` = sem fileira).
    pub inferior: Option<Barras>,
    /// Fileira superior (`None` ou `n = 0` = sem fileira).
    pub superior: Option<Barras>,
    /// Armadura de pele: `n` barras por lado (`None` ou `n = 0` = sem pele).
    pub pele: Option<Barras>,
    /// Categoria do aço do estribo.
    pub aco_estribo: Aco,
    /// Bitola do estribo.
    pub estribo: Bitola,
    /// Posições de TODOS os estribos ao longo da viga, em cm, em qualquer ordem.
    pub posicoes_estribos_cm: Vec<f64>,
    /// Diâmetro máximo da brita, em mm.
    pub brita_mm: f64,
}

/// Direção de armadura de uma face de laje, parede ou muro.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DirecaoDaFace {
    /// Bitola das barras da direção.
    pub bitola: Bitola,
    /// Passo entre barras, em cm (só vale com mais de uma linha com barra).
    pub passo_cm: f64,
    /// Linhas com barra (0: a direção não tem barra).
    pub linhas_com_barra: u32,
}

/// Camada de uma face: a de fora (externa) ou a de dentro (interna).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Camada {
    /// Camada de fora, mais perto da face.
    Externa,
    /// Camada de dentro, mais longe da face.
    Interna,
}

/// Dados de uma face de malha (laje, parede ou muro).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DadosDaFace {
    /// Espessura da peça, em cm.
    pub espessura_cm: f64,
    /// Cobrimento do concreto à camada de fora, em cm.
    pub cobrimento_cm: f64,
    /// Categoria do aço da malha.
    pub aco: Aco,
    /// Direção da camada de fora (`None` = a face não tem essa camada).
    pub externa: Option<DirecaoDaFace>,
    /// Direção da camada de dentro (`None` = a face não tem essa camada).
    pub interna: Option<DirecaoDaFace>,
    /// Camada principal; `None`: a direção que cumpre melhor vale de principal.
    pub principal: Option<Camada>,
}

/// Arranque da sapata: barras que sobem para o pilar, com o aço da sapata na barra.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DadosArranque {
    /// Cobrimento do arranque, em cm.
    pub cobrimento_cm: f64,
    /// Categoria do aço do estribo do arranque.
    pub aco_estribo: Aco,
    /// Bitola do estribo do arranque.
    pub estribo: Bitola,
    /// Bitola da barra do arranque.
    pub barra: Bitola,
}

/// Dados de uma sapata com malha de duas direções.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DadosSapata {
    /// Altura do bloco, em cm.
    pub altura_bloco_cm: f64,
    /// Cobrimento do concreto, em cm.
    pub cobrimento_cm: f64,
    /// Categoria do aço da malha.
    pub aco: Aco,
    /// Bitola da direção 1 (a camada de fora, de baixo).
    pub direcao_1: Bitola,
    /// Bitola da direção 2.
    pub direcao_2: Bitola,
    /// Se as pontas da malha são dobradas para cima.
    pub dobrada: bool,
    /// Arranques do pilar, se houver (têm o aço da sapata na barra).
    pub arranque: Option<DadosArranque>,
}

/// Dados do traspasse de uma direção de barras, já armada (normas, Parte 2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DadosDoTraspasse {
    /// Categoria do aço.
    pub aco: Aco,
    /// Bitola da barra.
    pub bitola: Bitola,
    /// fck do concreto, em MPa.
    pub fck_mpa: f64,
    /// Aderência da barra.
    pub aderencia: Aderencia,
    /// Proporção de barras emendadas na seção (a medida na malha armada).
    pub proporcao: Proporcao,
    /// Traspasse digitado, em cm; `None` = calculado, ou sem emenda.
    pub digitado_cm: Option<f64>,
    /// Emendas da direção, numa face.
    pub emendas: u32,
    /// Barra com mais de 12 m, com as dobras (`ResumoDirecao::barra_longa`).
    pub barra_longa: bool,
}

/// Avisos do traspasse de uma direção de barras: no máximo um. Não impede nada.
///
/// Bitola que não se emenda (Ø40): `TraspasseBitola` com o Ø da barra e 32 mm, se a barra é longa,
/// seja qual for o digitado, as emendas ou o fck; senão, nada. Nas bitolas que se emendam,
/// `TraspasseCurto` só com traspasse digitado finito e positivo, emendas e digitado abaixo do
/// exato (folga de `tol::FOLGA_AVISO_CM`); o limite é o cm inteiro do exato. fck fora da faixa:
/// lista vazia.
#[must_use]
pub fn avisos_do_traspasse(dados: &DadosDoTraspasse) -> Vec<Aviso> {
    if !emenda_por_traspasse(dados.bitola) {
        if !dados.barra_longa {
            return Vec::new();
        }
        return vec![Aviso {
            codigo: CodigoAviso::TraspasseBitola,
            valor: dados.bitola.diametro_mm(),
            limite: Bitola::D32.diametro_mm(),
        }];
    }
    let Some(digitado) = dados.digitado_cm.filter(|d| d.is_finite() && *d > 0.0) else {
        return Vec::new();
    };
    if dados.emendas == 0 {
        return Vec::new();
    }
    let Ok(exato) = traspasse_exato_cm(
        dados.aco,
        dados.bitola,
        dados.fck_mpa,
        dados.aderencia,
        dados.proporcao,
    ) else {
        return Vec::new();
    };
    if digitado < exato - tol::FOLGA_AVISO_CM {
        vec![Aviso {
            codigo: CodigoAviso::TraspasseCurto,
            valor: digitado,
            limite: cm_inteiro(exato),
        }]
    } else {
        Vec::new()
    }
}

/// Avisos de um pilar, na ordem de [`CodigoAviso`].
#[must_use]
pub fn avisos_do_pilar(dados: &DadosPilar) -> Vec<Aviso> {
    let (a, b, c) = (dados.largura_cm, dados.altura_cm, dados.cobrimento_cm);
    let valido = medida_valida(a)
        && medida_valida(b)
        && cobrimento_valido(c)
        && medida_valida(dados.brita_mm)
        && dados.espera_cm.is_finite()
        && todos_finitos(&dados.posicoes_estribos_cm);
    if !valido {
        return Vec::new();
    }
    let mut reg = Registro::default();
    let m = a.min(b);
    let n = dados.n.max(2);
    let dl = dados.barra.diametro_mm();
    let dt = dados.estribo.diametro_mm();
    let dl_cm = dl / 10.0;
    let dt_cm = dt / 10.0;
    // Do concreto à face da barra longitudinal: cobrimento e estribo (cm).
    let f = c + dt_cm;
    let s = maior_vao_cm(&dados.posicoes_estribos_cm);

    reg.acima(
        CodigoAviso::PilarParede,
        a.max(b),
        PILAR_PAREDE_VEZES_LADO * m,
    );
    reg.abaixo(CodigoAviso::PilarBitolaMin, dl_cm, BITOLA_MIN_PILAR_CM);
    reg.acima(
        CodigoAviso::PilarBitolaMax,
        dl_cm,
        m / BITOLA_MAX_PILAR_DIVISOR,
    );
    // O Ø nominal do estribo vale sem folga; a exceção só com o mesmo aço e passo até o limite.
    if dt < dl / ESTRIBO_MIN_DIVISOR {
        let smax = ESTRIBO_EXCECAO_CM * (dt * dt / dl) / fyk(dados.aco);
        if dados.aco != dados.aco_estribo || s > smax + tol::FOLGA_AVISO_CM {
            reg.poe(
                CodigoAviso::PilarEstriboMin,
                dt_cm,
                dl / ESTRIBO_MIN_DIVISOR / 10.0,
            );
        }
    }
    reg.acima(
        CodigoAviso::PilarEstriboPasso,
        s,
        m.min(PASSO_ESTRIBO_PILAR_MAX_CM)
            .min(PASSO_ESTRIBO_PILAR_VEZES_DIAMETRO * dl_cm),
    );
    let pa = (a - 2.0 * f - dl_cm) / f64::from(n - 1);
    let pb = (b - 2.0 * f - dl_cm) / (f64::from(dados.inter) + 1.0);
    reg.abaixo(
        CodigoAviso::VaoMin,
        pa.min(pb) - dl_cm,
        vao_min_cm(dl, dados.brita_mm),
    );
    reg.acima(
        CodigoAviso::PilarEspacamentoMax,
        pa.max(pb),
        (ESPACAMENTO_PILAR_VEZES_LADO * m).min(ESPACAMENTO_PILAR_MAX_CM),
    );

    // Flambagem: alcance do canto do estribo (20 Øt em cm), medido até o eixo da barra.
    let alcance = ALCANCE_FLAMBAGEM_VEZES_DIAMETRO_MM * dt;
    let x0 = dt_cm + dl_cm / 2.0;
    let soltas =
        barras_soltas(n - 2, pa, x0, alcance) + barras_soltas(dados.inter, pb, x0, alcance);
    if soltas > 0.0 {
        reg.poe(CodigoAviso::PilarFlambagem, soltas, alcance);
    }

    let taxa = (2.0 * f64::from(n) + 2.0 * f64::from(dados.inter)) * area_barra_cm2(dados.barra)
        / (a * b)
        * 100.0;
    if taxa < TAXA_MIN_PCT * (1.0 - tol::FOLGA_RELATIVA_AVISO) {
        reg.poe(CodigoAviso::PilarTaxaMin, taxa, TAXA_MIN_PCT);
    }
    // Com espera ou emenda no pé, a taxa conta em dobro para o máximo.
    let taxa_max = if dados.espera_cm > 0.0 || dados.emenda_no_pe {
        2.0 * taxa
    } else {
        taxa
    };
    if taxa_max > TAXA_MAX_PCT * (1.0 + tol::FOLGA_RELATIVA_AVISO) {
        reg.poe(CodigoAviso::PilarTaxaMax, taxa_max, TAXA_MAX_PCT);
    }

    cobre(&mut reg, c, dados.estribo);
    cobre(&mut reg, f, dados.barra);
    if dados.sobre_sapata {
        reg.abaixo(CodigoAviso::PilarCobrimentoSolo, c, COBRIMENTO_SOLO_CM);
    }
    reg.acima(
        CodigoAviso::BritaCobrimento,
        dados.brita_mm / 10.0,
        FATOR_BRITA * c,
    );
    aco_bitola(&mut reg, dados.aco, dados.barra);
    aco_bitola(&mut reg, dados.aco_estribo, dados.estribo);
    reg.into_vec()
}

/// Avisos de uma viga, na ordem de [`CodigoAviso`].
#[must_use]
pub fn avisos_da_viga(dados: &DadosViga) -> Vec<Aviso> {
    let (b, h, c) = (dados.largura_cm, dados.altura_cm, dados.cobrimento_cm);
    let valido = medida_valida(b)
        && medida_valida(h)
        && cobrimento_valido(c)
        && medida_valida(dados.brita_mm)
        && todos_finitos(&dados.posicoes_estribos_cm);
    if !valido {
        return Vec::new();
    }
    let mut reg = Registro::default();
    let dt = dados.estribo.diametro_mm();
    let f = c + dt / 10.0;
    let inferior = dados.inferior.filter(|v| v.n > 0);
    let superior = dados.superior.filter(|v| v.n > 0);
    let fileiras: Vec<Barras> = inferior.into_iter().chain(superior).collect();
    // Altura útil: a fileira mais perto da face de dentro (Ø/2 de cada fileira).
    let d = fileiras.iter().fold(h - f, |menor, v| {
        menor.min(h - f - v.bitola.diametro_cm() / 2.0)
    });
    let pele = dados.pele.filter(|p| p.n > 0);

    reg.acima(
        CodigoAviso::VigaEstriboMax,
        dt / 10.0,
        b / DIVISOR_ESTRIBO_VIGA,
    );
    reg.acima(
        CodigoAviso::VigaEstriboPasso,
        maior_vao_cm(&dados.posicoes_estribos_cm),
        PASSO_ESTRIBO_VIGA_MAX_CM.min(FRACAO_D_ESTRIBO_VIGA * d),
    );
    for v in &fileiras {
        let x = v.bitola.diametro_mm();
        if v.n > 1 {
            let passo = (b - 2.0 * f - x / 10.0) / f64::from(v.n - 1) - x / 10.0;
            reg.abaixo(CodigoAviso::VaoMin, passo, vao_min_cm(x, dados.brita_mm));
        }
        cobre(&mut reg, f, v.bitola);
    }

    if h > ALTURA_PELE_CM + tol::FOLGA_AVISO_CM {
        let area_pele = pele.map_or(0.0, |p| f64::from(p.n) * area_barra_cm2(p.bitola));
        // Mínimo por face: 0,10 % de b·h, com teto de 5 cm² por metro de altura (h em cm, /100).
        let nec = (FRACAO_PELE * b * h).min(TETO_PELE_CM2_POR_M * h / 100.0);
        if area_pele < nec * (1.0 - tol::FOLGA_RELATIVA_AVISO) {
            reg.poe(CodigoAviso::VigaPeleArea, area_pele, nec);
        }
        if let (Some(p), Some(i), Some(s)) = (pele, inferior, superior) {
            let passo = (h - 2.0 * f - i.bitola.diametro_cm() / 2.0 - s.bitola.diametro_cm() / 2.0)
                / (f64::from(p.n) + 1.0);
            reg.acima(
                CodigoAviso::VigaPelePasso,
                passo,
                PASSO_PELE_MAX_CM.min(d / DIVISOR_PASSO_PELE_D),
            );
        }
    }

    cobre(&mut reg, c, dados.estribo);
    if let Some(p) = pele {
        cobre(&mut reg, f, p.bitola);
        aco_bitola(&mut reg, dados.aco, p.bitola);
    }
    reg.acima(
        CodigoAviso::BritaCobrimento,
        dados.brita_mm / 10.0,
        FATOR_BRITA * c,
    );
    aco_bitola(&mut reg, dados.aco_estribo, dados.estribo);
    for v in &fileiras {
        aco_bitola(&mut reg, dados.aco, v.bitola);
    }
    reg.into_vec()
}

/// Avisos de uma face de malha (laje, parede ou muro), na ordem de [`CodigoAviso`].
///
/// Cada face é conferida sozinha. Com duas direções que têm mais de uma linha, a principal é a
/// informada; sem ela, vale a que cumpre melhor (menor passo sobre o limite), e a de fora no empate.
#[must_use]
pub fn avisos_da_face(dados: &DadosDaFace) -> Vec<Aviso> {
    let (h, c) = (dados.espessura_cm, dados.cobrimento_cm);
    let passos_validos = [dados.externa, dados.interna]
        .iter()
        .flatten()
        .all(|d| d.passo_cm.is_finite());
    if !(medida_valida(h) && cobrimento_valido(c) && passos_validos) {
        return Vec::new();
    }
    let mut reg = Registro::default();
    let com_barra: Vec<(Camada, DirecaoDaFace)> = [
        (Camada::Externa, dados.externa),
        (Camada::Interna, dados.interna),
    ]
    .into_iter()
    .filter_map(|(camada, dir)| dir.filter(|d| d.linhas_com_barra > 0).map(|d| (camada, d)))
    .collect();

    for (camada, dir) in &com_barra {
        reg.acima(
            CodigoAviso::LajeBitolaMax,
            dir.bitola.diametro_cm(),
            h / DIVISOR_BITOLA_LAJE,
        );
        aco_bitola(&mut reg, dados.aco, dir.bitola);
        // Camada de dentro: cobrimento mais o Ø da de fora, mesmo que a de fora não tenha barra.
        let ate_a_face = match (*camada, dados.externa) {
            (Camada::Interna, Some(ext)) => c + ext.bitola.diametro_cm(),
            _ => c,
        };
        cobre(&mut reg, ate_a_face, dir.bitola);
    }

    let com_varias: Vec<(Camada, DirecaoDaFace)> = com_barra
        .iter()
        .copied()
        .filter(|(_, d)| d.linhas_com_barra > 1)
        .collect();
    let limite = |d: &DirecaoDaFace| limite_principal_cm(d.bitola, h);
    match dados.principal {
        Some(principal) => {
            for (camada, dir) in &com_varias {
                if *camada == principal {
                    reg.acima(CodigoAviso::LajePassoPrincipal, dir.passo_cm, limite(dir));
                } else if dir.passo_cm > limite(dir) + tol::FOLGA_AVISO_CM {
                    reg.acima(
                        CodigoAviso::LajePassoSecundaria,
                        dir.passo_cm,
                        PASSO_SECUNDARIA_MAX_CM,
                    );
                }
            }
        }
        None => {
            let mut ordenadas = com_varias;
            // Sort estável: com a mesma razão, a camada de fora (que vem primeiro) é a principal.
            ordenadas.sort_by(|(_, x), (_, y)| {
                (x.passo_cm / limite(x)).total_cmp(&(y.passo_cm / limite(y)))
            });
            let mut restantes = ordenadas.into_iter();
            if let Some((_, principal)) = restantes.next() {
                reg.acima(
                    CodigoAviso::LajePassoPrincipal,
                    principal.passo_cm,
                    limite(&principal),
                );
            }
            for (_, dir) in restantes {
                if dir.passo_cm > limite(&dir) + tol::FOLGA_AVISO_CM {
                    reg.acima(
                        CodigoAviso::LajePassoSecundaria,
                        dir.passo_cm,
                        PASSO_SECUNDARIA_MAX_CM,
                    );
                }
            }
        }
    }
    reg.into_vec()
}

/// Avisos de uma sapata com malha, na ordem de [`CodigoAviso`].
///
/// Pontas retas: um aviso de malha reta, sem conta de gancho. Pontas dobradas: a altura de cada
/// ponta é conferida contra o gancho mínimo da barra (raio do pino e Ø incluídos).
#[must_use]
pub fn avisos_da_sapata(dados: &DadosSapata) -> Vec<Aviso> {
    let (hb, c) = (dados.altura_bloco_cm, dados.cobrimento_cm);
    let arranque_valido = dados
        .arranque
        .is_none_or(|arr| cobrimento_valido(arr.cobrimento_cm));
    if !(medida_valida(hb) && cobrimento_valido(c) && arranque_valido) {
        return Vec::new();
    }
    let mut reg = Registro::default();
    if !dados.dobrada {
        reg.direto(CodigoAviso::SapataSemGancho, 0.0, 0.0);
    }
    // A direção 2 fica por cima da 1: seu cobrimento inclui o Ø da 1.
    let fora_da_direcao_2 = c + dados.direcao_1.diametro_cm();
    for (bitola, fora) in [(dados.direcao_1, c), (dados.direcao_2, fora_da_direcao_2)] {
        if dados.dobrada {
            let minimo = ponta_gancho_cm(bitola, UsoDobra::Barra, AnguloGancho::G90)
                + bitola.pino_dobra_cm(dados.aco) / 2.0
                + bitola.diametro_cm();
            reg.abaixo(CodigoAviso::SapataGanchoCurto, hb - c - fora, minimo);
        }
        cobre(&mut reg, fora, bitola);
        aco_bitola(&mut reg, dados.aco, bitola);
    }
    if let Some(arr) = dados.arranque {
        reg.abaixo(
            CodigoAviso::PilarCobrimentoSolo,
            arr.cobrimento_cm,
            COBRIMENTO_SOLO_CM,
        );
        cobre(&mut reg, arr.cobrimento_cm, arr.estribo);
        cobre(
            &mut reg,
            arr.cobrimento_cm + arr.estribo.diametro_cm(),
            arr.barra,
        );
        aco_bitola(&mut reg, arr.aco_estribo, arr.estribo);
        aco_bitola(&mut reg, dados.aco, arr.barra);
    }
    reg.into_vec()
}

/// Registro dos avisos de uma peça: um por código, o de maior razão (empate: o primeiro).
#[derive(Debug, Default)]
struct Registro {
    avisos: BTreeMap<CodigoAviso, Aviso>,
}

impl Registro {
    /// Guarda o aviso se o código ainda não tem um, ou se o novo tem razão maior.
    fn registra(&mut self, novo: Aviso) {
        let substitui = self
            .avisos
            .get(&novo.codigo)
            .is_none_or(|atual| atual.razao() < novo.razao());
        if substitui {
            self.avisos.insert(novo.codigo, novo);
        }
    }

    /// Registra um aviso com o código, o valor e o limite dados.
    fn poe(&mut self, codigo: CodigoAviso, valor: f64, limite: f64) {
        self.registra(Aviso {
            codigo,
            valor,
            limite,
        });
    }

    /// Registra se o valor passa do limite por mais que a folga de aviso (máximo).
    fn acima(&mut self, codigo: CodigoAviso, valor: f64, limite: f64) {
        if valor > limite + tol::FOLGA_AVISO_CM {
            self.poe(codigo, valor, limite);
        }
    }

    /// Registra se o valor fica abaixo do limite por mais que a folga de aviso (mínimo).
    fn abaixo(&mut self, codigo: CodigoAviso, valor: f64, limite: f64) {
        if valor < limite - tol::FOLGA_AVISO_CM {
            self.poe(codigo, valor, limite);
        }
    }

    /// Registra sem comparar: usado pela malha reta da sapata, que tem valor e limite zero.
    fn direto(&mut self, codigo: CodigoAviso, valor: f64, limite: f64) {
        self.avisos.insert(
            codigo,
            Aviso {
                codigo,
                valor,
                limite,
            },
        );
    }

    fn into_vec(self) -> Vec<Aviso> {
        self.avisos.into_values().collect()
    }
}

/// Entrada de medida: finita e positiva.
fn medida_valida(x: f64) -> bool {
    x.is_finite() && x > 0.0
}

/// Entrada de cobrimento: finita e não negativa.
fn cobrimento_valido(x: f64) -> bool {
    x.is_finite() && x >= 0.0
}

fn todos_finitos(xs: &[f64]) -> bool {
    xs.iter().all(|x| x.is_finite())
}

/// Resistência característica do aço, em MPa. `pub(crate)`: o traspasse (`crate::traspasse`) usa
/// o mesmo fyk, sem repetir 500 e 600.
pub(crate) fn fyk(aco: Aco) -> f64 {
    match aco {
        Aco::CA50 => FYK_CA50,
        Aco::CA60 => FYK_CA60,
    }
}

/// Área de uma barra, em cm².
fn area_barra_cm2(bitola: Bitola) -> f64 {
    let d = bitola.diametro_cm();
    PI * d * d / 4.0
}

/// Vão livre mínimo para uma barra de `d_mm` com brita de `brita_mm`, em cm.
fn vao_min_cm(d_mm: f64, brita_mm: f64) -> f64 {
    VAO_MIN_CM
        .max(d_mm / 10.0)
        .max(FATOR_BRITA * brita_mm / 10.0)
}

/// Limite do passo principal de laje, em cm: 15 Ø para Ø de 20 mm ou mais, senão o menor entre
/// 20 cm e 2 vezes a espessura.
fn limite_principal_cm(bitola: Bitola, espessura_cm: f64) -> f64 {
    if bitola.diametro_mm() >= DIAMETRO_PRINCIPAL_MIN_MM {
        PRINCIPAL_VEZES_DIAMETRO_MM * bitola.diametro_mm()
    } else {
        PASSO_LAJE_MAX_CM.min(LAJE_VEZES_ESPESSURA * espessura_cm)
    }
}

/// Barras de uma fileira interna do pilar que nenhum extremo segura. Em cada extremo do lado, se
/// há mais de 2 barras dentro do alcance, o extremo não segura nenhuma. O outro lado é igual, por
/// isso o total sai em dobro.
fn barras_soltas(nb: u32, passo: f64, x0: f64, alcance: f64) -> f64 {
    let limite = alcance + tol::FOLGA_AVISO_CM;
    // Os extremos são iguais por simetria. As posições crescem: 3 barras bastam para saber se passam de 2.
    let no_trecho = (0..nb.min(3))
        .filter(|&k| x0 + passo * (f64::from(k) + 1.0) <= limite)
        .count();
    let por_extremo = match no_trecho {
        1 => 1.0,
        2 => 2.0,
        _ => 0.0,
    };
    let nb = f64::from(nb);
    2.0 * (nb - nb.min(2.0 * por_extremo))
}

/// Cobrimento até a face da barra: `ext_cm` é o do concreto à face do que está fora, em cm.
fn cobre(reg: &mut Registro, ext_cm: f64, bitola: Bitola) {
    reg.abaixo(CodigoAviso::CobrimentoBarra, ext_cm, bitola.diametro_cm());
}

/// Aviso de aço e bitola que não existem juntos. Os valores registrados são em mm: o Ø da barra e o
/// limite da combinação (Ø10 para CA-60, Ø6,3 para CA-50).
fn aco_bitola(reg: &mut Registro, aco: Aco, bitola: Bitola) {
    if aviso_aco_bitola(aco, bitola).is_none() {
        return;
    }
    let (codigo, limite) = match aco {
        Aco::CA60 => (CodigoAviso::AcoFioGrosso, Bitola::D10.diametro_mm()),
        Aco::CA50 => (CodigoAviso::AcoBarraFina, Bitola::D6_3.diametro_mm()),
    };
    reg.poe(codigo, bitola.diametro_mm(), limite);
}

/// Número com `k` casas: arredonda (meio longe do zero), escreve com `k` casas, tira os zeros
/// à direita e o ponto que sobrar, e troca o ponto por vírgula. `-0` vira `0`.
fn numero(x: f64, k: u32) -> String {
    let escala = 10f64.powi(k as i32);
    let arredondado = (x * escala).round() / escala;
    let escrito = format!("{:.*}", k as usize, arredondado);
    let sem_zeros = if escrito.contains('.') {
        escrito.trim_end_matches('0').trim_end_matches('.')
    } else {
        escrito.as_str()
    };
    let limpo = if sem_zeros == "-0" { "0" } else { sem_zeros };
    limpo.replace('.', ",")
}

/// Valor e limite com 1 casa; se os dois textos ficam iguais, 2 casas, depois 3, no máximo 4.
fn par(valor: f64, limite: f64) -> (String, String) {
    let mut k = 1;
    loop {
        let (a, b) = (numero(valor, k), numero(limite, k));
        if a != b || k >= 4 {
            return (a, b);
        }
        k += 1;
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn numero_tira_zeros_e_menos_zero() {
        assert_eq!(numero(15.0, 1), "15");
        assert_eq!(numero(-0.01, 1), "0");
        assert_eq!(numero(12.25, 1), "12,3");
        assert_eq!(numero(0.3996, 4), "0,3996");
    }
}

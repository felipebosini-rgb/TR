//! Catálogo de aços para armadura (CA-50 e CA-60), bitolas nominais (NBR 7480),
//! diâmetros de pino de dobra (NBR 6118) e cálculo de comprimento pelo eixo a partir
//! de cotas externas.
//! O módulo `formato` leva da receita de cotas externas (fora a fora) ao eixo com arcos.
//!
//! Depende apenas de `civil_base` e da biblioteca padrão.
#![forbid(unsafe_code)]
pub mod formato;

use std::f64::consts::PI;
use std::fmt;

use civil_base::tol;

/// Comprimento máximo padrão de barra reta comercial (12 m = 1200 cm).
pub const COMPRIMENTO_MAXIMO_PADRAO_CM: u32 = 1200;

/// Categoria do aço para armadura passiva segundo a NBR 7480.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Aco {
    /// Aço CA-50 (barra nervurada).
    CA50,
    /// Aço CA-60 (fio liso ou entalhado).
    CA60,
}

impl Aco {
    /// Nome comercial padrão (`"CA-50"` ou `"CA-60"`).
    #[must_use]
    pub const fn nome(self) -> &'static str {
        match self {
            Self::CA50 => "CA-50",
            Self::CA60 => "CA-60",
        }
    }

    /// Categoria de aço escrita no texto do `SteelGrade` ou `ObjectType` do IFC, sem diferenciar
    /// maiúsculas: `CA-60`, `CA60` ou `CA 60` dão CA-60 (olhados primeiro); `CA-50`, `CA50` ou
    /// `CA 50` dão CA-50; qualquer outro texto dá `None`.
    #[must_use]
    pub fn escrito_no_ifc(texto: &str) -> Option<Self> {
        let maiusculo = texto.to_ascii_uppercase();
        if ["CA-60", "CA60", "CA 60"]
            .into_iter()
            .any(|padrao| maiusculo.contains(padrao))
        {
            Some(Self::CA60)
        } else if ["CA-50", "CA50", "CA 50"]
            .into_iter()
            .any(|padrao| maiusculo.contains(padrao))
        {
            Some(Self::CA50)
        } else {
            None
        }
    }

    /// Infere a categoria de aço a partir do texto do `SteelGrade` ou `ObjectType` do IFC.
    ///
    /// Só `CA-60`, `CA60` ou `CA 60` (sem diferenciar maiúsculas) viram CA-60; o resto é CA-50
    /// (ver [`Aco::escrito_no_ifc`] para o caso em que o texto não diz o aço).
    #[must_use]
    pub fn de_texto_ifc(texto: &str) -> Self {
        Self::escrito_no_ifc(texto).unwrap_or(Self::CA50)
    }
}

impl fmt::Display for Aco {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.nome())
    }
}

/// Bitola nominal de aço (diâmetro em milímetros).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Bitola {
    /// Ø 5,0 mm (0,154 kg/m).
    D5,
    /// Ø 6,3 mm (0,245 kg/m).
    D6_3,
    /// Ø 8,0 mm (0,395 kg/m).
    D8,
    /// Ø 10,0 mm (0,617 kg/m).
    D10,
    /// Ø 12,5 mm (0,963 kg/m).
    D12_5,
    /// Ø 16,0 mm (1,578 kg/m).
    D16,
    /// Ø 20,0 mm (2,466 kg/m).
    D20,
    /// Ø 22,0 mm (2,984 kg/m).
    D22,
    /// Ø 25,0 mm (3,853 kg/m).
    D25,
    /// Ø 32,0 mm (6,313 kg/m).
    D32,
    /// Ø 40,0 mm (9,865 kg/m).
    D40,
}

impl Bitola {
    /// Todas as bitolas cadastradas, em ordem crescente de diâmetro.
    pub const TODAS: [Self; 11] = [
        Self::D5,
        Self::D6_3,
        Self::D8,
        Self::D10,
        Self::D12_5,
        Self::D16,
        Self::D20,
        Self::D22,
        Self::D25,
        Self::D32,
        Self::D40,
    ];

    /// Diâmetro nominal em milímetros.
    #[must_use]
    pub const fn diametro_mm(self) -> f64 {
        match self {
            Self::D5 => 5.0,
            Self::D6_3 => 6.3,
            Self::D8 => 8.0,
            Self::D10 => 10.0,
            Self::D12_5 => 12.5,
            Self::D16 => 16.0,
            Self::D20 => 20.0,
            Self::D22 => 22.0,
            Self::D25 => 25.0,
            Self::D32 => 32.0,
            Self::D40 => 40.0,
        }
    }

    /// Diâmetro nominal em centímetros.
    #[must_use]
    pub const fn diametro_cm(self) -> f64 {
        self.diametro_mm() / 10.0
    }

    /// Massa linear nominal em kg/m (NBR 7480 / tabela de referência).
    #[must_use]
    pub const fn massa_nominal_kg_m(self) -> f64 {
        match self {
            Self::D5 => 0.154,
            Self::D6_3 => 0.245,
            Self::D8 => 0.395,
            Self::D10 => 0.617,
            Self::D12_5 => 0.963,
            Self::D16 => 1.578,
            Self::D20 => 2.466,
            Self::D22 => 2.984,
            Self::D25 => 3.853,
            Self::D32 => 6.313,
            Self::D40 => 9.865,
        }
    }

    /// Texto compacto da bitola em milímetros com vírgula decimal quando fracionária
    /// (ex.: `"5"`, `"6,3"`, `"12,5"`).
    #[must_use]
    pub const fn texto_mm(self) -> &'static str {
        match self {
            Self::D5 => "5",
            Self::D6_3 => "6,3",
            Self::D8 => "8",
            Self::D10 => "10",
            Self::D12_5 => "12,5",
            Self::D16 => "16",
            Self::D20 => "20",
            Self::D22 => "22",
            Self::D25 => "25",
            Self::D32 => "32",
            Self::D40 => "40",
        }
    }

    /// Converte um diâmetro em milímetros para a [`Bitola`] correspondente, usando a
    /// tolerância de comprimento de `civil_base::tol` (0,1 mm = 1e-4 m).
    pub fn de_mm(diam_mm: f64) -> Result<Self, ErroCatalogo> {
        if !diam_mm.is_finite() || diam_mm <= 0.0 {
            return Err(ErroCatalogo::BitolaDesconhecida);
        }
        let diam_m = diam_mm / 1000.0;
        for b in Self::TODAS {
            if tol::igual_comprimento(diam_m, b.diametro_mm() / 1000.0) {
                return Ok(b);
            }
        }
        Err(ErroCatalogo::BitolaDesconhecida)
    }

    /// Diâmetro interno do pino de dobra em centímetros (NBR 6118, Tabela 9.1).
    ///
    /// Para CA-50: `5 Ø` para bitolas abaixo de `20 mm` e `8 Ø` para `>= 20 mm`.
    /// Para CA-60: `6 Ø`.
    #[must_use]
    pub const fn pino_dobra_cm(self, aco: Aco) -> f64 {
        let d_cm = self.diametro_cm();
        match aco {
            Aco::CA60 => 6.0 * d_cm,
            Aco::CA50 => {
                if matches!(
                    self,
                    Self::D20 | Self::D22 | Self::D25 | Self::D32 | Self::D40
                ) {
                    8.0 * d_cm
                } else {
                    5.0 * d_cm
                }
            }
        }
    }
}

impl fmt::Display for Bitola {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.texto_mm())
    }
}

/// Aviso de aço e bitola que não existem juntos (NBR 7480, 4.1): CA-60 acima de Ø10 mm e CA-50
/// abaixo de Ø6,3 mm. `None` quando a combinação é normal.
#[must_use]
pub fn aviso_aco_bitola(aco: Aco, bitola: Bitola) -> Option<String> {
    match aco {
        Aco::CA60 if bitola > Bitola::D10 => Some(format!(
            "CA-60 com Ø{} mm; o fio CA-60 vai até Ø{} mm (NBR 7480, 4.1)",
            bitola.texto_mm(),
            Bitola::D10.texto_mm()
        )),
        Aco::CA50 if bitola < Bitola::D6_3 => Some(format!(
            "CA-50 com Ø{} mm; a barra CA-50 começa em Ø{} mm (NBR 7480, 4.1)",
            bitola.texto_mm(),
            Bitola::D6_3.texto_mm()
        )),
        _ => None,
    }
}

/// Erros de validação do catálogo e do cálculo de comprimento pelo eixo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErroCatalogo {
    /// Diâmetro não corresponde a nenhuma bitola cadastrada.
    BitolaDesconhecida,
    /// Dimensão ou gancho inválido (NaN, infinito ou não positivo onde se exige > 0).
    DimensaoInvalida,
    /// Cota externa menor que o mínimo exigido pelo raio externo de dobra.
    CotaMenorQueRaioDobra,
}

impl fmt::Display for ErroCatalogo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BitolaDesconhecida => {
                write!(f, "bitola desconhecida (não cadastrada no catálogo)")
            }
            Self::DimensaoInvalida => {
                write!(f, "dimensão inválida: deve ser finita e maior que zero")
            }
            Self::CotaMenorQueRaioDobra => {
                write!(
                    f,
                    "cota externa menor que o necessário para acomodar o raio de dobra"
                )
            }
        }
    }
}

impl std::error::Error for ErroCatalogo {}

fn validar_positiva(v: f64) -> Result<(), ErroCatalogo> {
    if v.is_finite() && v > 0.0 {
        Ok(())
    } else {
        Err(ErroCatalogo::DimensaoInvalida)
    }
}

fn raios_dobra_cm(bitola: Bitola, aco: Aco) -> (f64, f64) {
    let d_cm = bitola.diametro_cm();
    let pino_cm = bitola.pino_dobra_cm(aco);
    let r_eixo = 0.5 * pino_cm + 0.5 * d_cm;
    let r_ext = r_eixo + 0.5 * d_cm;
    (r_eixo, r_ext)
}

/// Comprimento pelo eixo (cm) de uma barra reta com cota externa `a_cm`.
pub fn comprimento_eixo_reta_cm(a_cm: f64) -> Result<f64, ErroCatalogo> {
    validar_positiva(a_cm)?;
    Ok(a_cm)
}

/// Comprimento pelo eixo (cm) de uma barra em L (uma dobra a 90°) a partir das cotas
/// externas `a_cm` e `b_cm`.
pub fn comprimento_eixo_l_cm(
    a_cm: f64,
    b_cm: f64,
    bitola: Bitola,
    aco: Aco,
) -> Result<f64, ErroCatalogo> {
    validar_positiva(a_cm)?;
    validar_positiva(b_cm)?;
    let (r_eixo, r_ext) = raios_dobra_cm(bitola, aco);
    if a_cm < r_ext || b_cm < r_ext {
        return Err(ErroCatalogo::CotaMenorQueRaioDobra);
    }
    let trechos = (a_cm - r_ext) + (b_cm - r_ext);
    let arco = 0.5 * PI * r_eixo;
    Ok(trechos + arco)
}

/// Comprimento pelo eixo (cm) de uma barra em U (duas dobras a 90°) a partir das cotas
/// externas `a_cm`, `b_cm` e `c_cm`.
pub fn comprimento_eixo_u_cm(
    a_cm: f64,
    b_cm: f64,
    c_cm: f64,
    bitola: Bitola,
    aco: Aco,
) -> Result<f64, ErroCatalogo> {
    validar_positiva(a_cm)?;
    validar_positiva(b_cm)?;
    validar_positiva(c_cm)?;
    let (r_eixo, r_ext) = raios_dobra_cm(bitola, aco);
    if a_cm < r_ext || b_cm < 2.0 * r_ext || c_cm < r_ext {
        return Err(ErroCatalogo::CotaMenorQueRaioDobra);
    }
    let trechos = (a_cm - r_ext) + (b_cm - 2.0 * r_ext) + (c_cm - r_ext);
    let arcos = 2.0 * (0.5 * PI * r_eixo);
    Ok(trechos + arcos)
}

/// Comprimento pelo eixo (cm) de um estribo retangular fechado (4 dobras a 90° e 2 ganchos)
/// a partir das cotas externas `a_cm`, `b_cm` e do comprimento de cada gancho `gancho_cm`.
pub fn comprimento_eixo_estribo_cm(
    a_cm: f64,
    b_cm: f64,
    gancho_cm: f64,
    bitola: Bitola,
    aco: Aco,
) -> Result<f64, ErroCatalogo> {
    validar_positiva(a_cm)?;
    validar_positiva(b_cm)?;
    if !gancho_cm.is_finite() || gancho_cm < 0.0 {
        return Err(ErroCatalogo::DimensaoInvalida);
    }
    let (r_eixo, r_ext) = raios_dobra_cm(bitola, aco);
    if a_cm < 2.0 * r_ext || b_cm < 2.0 * r_ext {
        return Err(ErroCatalogo::CotaMenorQueRaioDobra);
    }
    let trechos = 2.0 * (a_cm - 2.0 * r_ext) + 2.0 * (b_cm - 2.0 * r_ext);
    let arcos = 4.0 * (0.5 * PI * r_eixo);
    Ok(trechos + arcos + 2.0 * gancho_cm)
}

/// Verifica se o comprimento (em cm inteiros) excede o comprimento comercial padrão de 12 m.
#[must_use]
pub const fn excede_comprimento_padrao(comprimento_cm: u32) -> bool {
    comprimento_cm > COMPRIMENTO_MAXIMO_PADRAO_CM
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn n96_barra_u_phi_12_5_confere_com_gabarito() {
        let comp = comprimento_eixo_u_cm(56.0, 394.0, 56.0, Bitola::D12_5, Aco::CA50)
            .expect("N96 deve ser válida");
        assert!(
            (comp - 500.28).abs() <= 0.01,
            "esperado 500,28 cm (±0,01), obtido {comp:.4} cm"
        );
    }

    #[test]
    fn pino_dobra_ca50_muda_em_20_mm() {
        // Abaixo de Ø20: 5 * Ø
        assert!((Bitola::D16.pino_dobra_cm(Aco::CA50) - 8.0).abs() <= 1e-9);
        // A partir de Ø20: 8 * Ø
        assert!((Bitola::D20.pino_dobra_cm(Aco::CA50) - 16.0).abs() <= 1e-9);
        assert!((Bitola::D25.pino_dobra_cm(Aco::CA50) - 20.0).abs() <= 1e-9);
        // CA-60: 6 * Ø
        assert!((Bitola::D5.pino_dobra_cm(Aco::CA60) - 3.0).abs() <= 1e-9);
    }

    #[test]
    fn barra_u_phi_20_usa_pino_8_diametros() {
        // Para Ø20 CA-50: pino = 16 cm, d = 2 cm -> r_eixo = 9 cm, r_ext = 10 cm.
        // U 30 x 100 x 30 -> trechos = (30-10) + (100-20) + (30-10) = 120 cm
        // arcos = PI * 9 = 28.27433388 cm -> total = 148.27433388 cm.
        // Se errasse usando 5Ø (pino = 10, r_eixo = 6, r_ext = 7):
        // trechos = 23 + 86 + 23 = 132, arcos = PI * 6 = 18.84955 -> 150.85 cm.
        let comp =
            comprimento_eixo_u_cm(30.0, 100.0, 30.0, Bitola::D20, Aco::CA50).expect("U Ø20 válido");
        assert!((comp - 148.2743).abs() <= 0.01, "obtido {comp:.4}");
    }

    #[test]
    fn reta_l_e_estribo_funcionam() {
        let reta = comprimento_eixo_reta_cm(250.0).expect("reta válida");
        assert!((reta - 250.0).abs() <= 1e-9);

        let l = comprimento_eixo_l_cm(50.0, 100.0, Bitola::D10, Aco::CA50).expect("L válido");
        // d=1cm, pino=5cm -> r_eixo=3cm, r_ext=3.5cm -> (50-3.5)+(100-3.5)+0.5*PI*3 = 147.712389
        assert!((l - 147.7124).abs() <= 0.01, "obtido {l:.4}");

        let estribo = comprimento_eixo_estribo_cm(20.0, 40.0, 7.0, Bitola::D6_3, Aco::CA50)
            .expect("estribo válido");
        assert!(estribo > 100.0 && estribo < 135.0);
    }

    #[test]
    fn bitola_22_reconhecida_e_sem_aviso() {
        let b22 = Bitola::de_mm(22.0).expect("Ø22 deve ser reconhecida");
        assert_eq!(b22, Bitola::D22);
        assert_eq!(aviso_aco_bitola(Aco::CA50, Bitola::D22), None);
    }

    #[test]
    fn aco_escrito_no_ifc() {
        assert_eq!(Aco::escrito_no_ifc("CA-60"), Some(Aco::CA60));
        assert_eq!(Aco::escrito_no_ifc("ca60"), Some(Aco::CA60));
        assert_eq!(Aco::escrito_no_ifc("Aço CA 60"), Some(Aco::CA60));
        assert_eq!(Aco::escrito_no_ifc("ca 50"), Some(Aco::CA50));
        assert_eq!(Aco::escrito_no_ifc("CA50"), Some(Aco::CA50));
        assert_eq!(Aco::escrito_no_ifc(""), None);
        assert_eq!(Aco::escrito_no_ifc("$"), None);
        assert_eq!(Aco::escrito_no_ifc("S500"), None);
        assert_eq!(Aco::de_texto_ifc(""), Aco::CA50);
        assert_eq!(Aco::de_texto_ifc("$"), Aco::CA50);
        assert_eq!(Aco::de_texto_ifc("S500"), Aco::CA50);
    }

    #[test]
    fn aviso_de_aco_e_bitola() {
        let com_aviso_ca60 = [
            Bitola::D12_5,
            Bitola::D16,
            Bitola::D20,
            Bitola::D22,
            Bitola::D25,
            Bitola::D32,
            Bitola::D40,
        ];
        for bitola in Bitola::TODAS {
            let fio = aviso_aco_bitola(Aco::CA60, bitola);
            let barra = aviso_aco_bitola(Aco::CA50, bitola);
            assert_eq!(
                fio.is_some(),
                com_aviso_ca60.contains(&bitola),
                "CA-60 Ø{bitola}"
            );
            assert_eq!(barra.is_some(), bitola == Bitola::D5, "CA-50 Ø{bitola}");
        }
        assert_eq!(
            aviso_aco_bitola(Aco::CA60, Bitola::D12_5).as_deref(),
            Some("CA-60 com Ø12,5 mm; o fio CA-60 vai até Ø10 mm (NBR 7480, 4.1)")
        );
        assert_eq!(
            aviso_aco_bitola(Aco::CA50, Bitola::D5).as_deref(),
            Some("CA-50 com Ø5 mm; a barra CA-50 começa em Ø6,3 mm (NBR 7480, 4.1)")
        );
    }

    #[test]
    fn casos_degenerados_retornam_erro() {
        assert_eq!(Bitola::de_mm(13.0), Err(ErroCatalogo::BitolaDesconhecida));
        assert_eq!(
            Bitola::de_mm(f64::NAN),
            Err(ErroCatalogo::BitolaDesconhecida)
        );
        assert_eq!(
            comprimento_eixo_reta_cm(0.0),
            Err(ErroCatalogo::DimensaoInvalida)
        );
        assert_eq!(
            comprimento_eixo_u_cm(2.0, 100.0, 50.0, Bitola::D20, Aco::CA50),
            Err(ErroCatalogo::CotaMenorQueRaioDobra)
        );
        assert_eq!(
            comprimento_eixo_estribo_cm(20.0, 30.0, -1.0, Bitola::D8, Aco::CA50),
            Err(ErroCatalogo::DimensaoInvalida)
        );
    }

    #[test]
    fn comprimento_acima_12m_sinalizado() {
        assert!(!excede_comprimento_padrao(1200));
        assert!(excede_comprimento_padrao(1201));
    }

    #[test]
    fn massa_linear_tabela_nbr7480_literal() {
        let tabela = [
            (Bitola::D5, 0.154),
            (Bitola::D6_3, 0.245),
            (Bitola::D8, 0.395),
            (Bitola::D10, 0.617),
            (Bitola::D12_5, 0.963),
            (Bitola::D16, 1.578),
            (Bitola::D20, 2.466),
            (Bitola::D22, 2.984),
            (Bitola::D25, 3.853),
            (Bitola::D32, 6.313),
            (Bitola::D40, 9.865),
        ];
        for (bitola, kg_m) in tabela {
            let obtido = bitola.massa_nominal_kg_m();
            assert!(
                (obtido - kg_m).abs() <= 1e-9,
                "Ø{bitola}: esperado {kg_m}, obtido {obtido}"
            );
        }
    }

    #[test]
    fn estribo_20x40_gancho7_d63_ca50_confere_conta() {
        // d = 0,63 cm -> pino 5d = 3,15 cm -> r_eixo = 1,89 cm, r_ext = 2,205 cm.
        // trechos = 2*(20-4,41) + 2*(40-4,41) = 102,36 cm; arcos = 4 * (PI/2 * 1,89) = 11,87522 cm.
        let com_gancho = comprimento_eixo_estribo_cm(20.0, 40.0, 7.0, Bitola::D6_3, Aco::CA50)
            .expect("estribo válido");
        assert!(
            (com_gancho - 128.2352).abs() <= 0.001,
            "obtido {com_gancho:.4} cm"
        );
        let sem_gancho = comprimento_eixo_estribo_cm(20.0, 40.0, 0.0, Bitola::D6_3, Aco::CA50)
            .expect("estribo válido");
        assert!(
            (sem_gancho - 114.2352).abs() <= 0.001,
            "obtido {sem_gancho:.4} cm"
        );
    }

    #[test]
    fn estribo_cota_menor_que_dois_raios_externos_e_erro() {
        // Ø6,3 CA-50: r_ext = 2,205 cm, mínimo de cada cota = 2 * r_ext = 4,41 cm.
        assert_eq!(
            comprimento_eixo_estribo_cm(3.0, 40.0, 7.0, Bitola::D6_3, Aco::CA50),
            Err(ErroCatalogo::CotaMenorQueRaioDobra)
        );
        assert_eq!(
            comprimento_eixo_estribo_cm(40.0, 3.0, 7.0, Bitola::D6_3, Aco::CA50),
            Err(ErroCatalogo::CotaMenorQueRaioDobra)
        );
    }

    #[test]
    fn aco_texto_ifc_so_reconhece_ca60_pelos_padroes() {
        assert_eq!(Aco::de_texto_ifc("Vergalhao:16 CA-50 (L=600)"), Aco::CA50);
        assert_eq!(Aco::de_texto_ifc("Fio CA60"), Aco::CA60);
        assert_eq!(Aco::de_texto_ifc("ca-60"), Aco::CA60);
        assert_eq!(Aco::de_texto_ifc("CA 60"), Aco::CA60);
        assert_eq!(Aco::de_texto_ifc("CA-50"), Aco::CA50);
        assert_eq!(Aco::de_texto_ifc(""), Aco::CA50);
    }
}

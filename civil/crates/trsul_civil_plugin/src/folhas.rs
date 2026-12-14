//! Aritmética pura de pranchas (Parte 3): formatos de papel, divisão da planta em folhas com
//! sobreposição e grade de seções transversais. Sem `HostApi`.

/// Dimensões em milímetros de um formato de prancha (paisagem).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct FormatoFolha {
    /// Nome canônico (`"A1"` ou `"A3"`).
    pub nome: &'static str,
    /// Tamanho do papel `(largura, altura)` em mm.
    pub papel_mm: (f64, f64),
    /// Área útil dentro das margens `(largura, altura)` em mm.
    pub util_mm: (f64, f64),
    /// Área útil de viewport na folha de seções `(largura, altura)` em mm.
    pub viewport_secoes_mm: (f64, f64),
    /// Viewport da planta na folha de planta e perfil `(largura, altura)` em mm.
    pub planta_mm: (f64, f64),
    /// Viewport do perfil na folha de planta e perfil `(largura, altura)` em mm.
    pub perfil_mm: (f64, f64),
    /// Escala padrão da planta (`500` para A1, `1000` para A3).
    pub escala_planta_padrao: f64,
}

/// Margem esquerda em mm.
pub(crate) const MARGEM_ESQUERDA_MM: f64 = 20.0;
/// Margem direita, superior e inferior em mm.
pub(crate) const MARGEM_PADRAO_MM: f64 = 10.0;
/// Faixa inferior reservada ao carimbo e notas em mm.
pub(crate) const FAIXA_CARIMBO_MM: f64 = 65.0;
/// Recuo dos viewports em relação à moldura útil em mm.
pub(crate) const RECUO_VIEWPORT_MM: f64 = 5.0;
/// Intervalo vertical entre os viewports de planta e perfil em mm.
pub(crate) const INTERVALO_PLANTA_PERFIL_MM: f64 = 10.0;
/// Sobreposição padrão entre folhas de planta consecutivas, em metros de eixo.
pub(crate) const SOBREPOSICAO_PADRAO_M: f64 = 20.0;
/// Largura do carimbo padrão no canto inferior direito, em mm.
pub(crate) const CARIMBO_LARGURA_MM: f64 = 180.0;
/// Altura do carimbo padrão no canto inferior direito, em mm.
pub(crate) const CARIMBO_ALTURA_MM: f64 = 60.0;
/// Limite máximo de folhas de planta por rodada (e de folhas no total).
pub(crate) const MAX_FOLHAS: usize = 200;
/// Exageros verticais testados no perfil, do maior para o menor.
pub(crate) const EXAGEROS_PERFIL: [f64; 4] = [10.0, 5.0, 2.0, 1.0];
/// Folga, em metros de desenho, acima e abaixo da faixa de cotas do perfil: cobre o rótulo de
/// estaca (3 m abaixo) e o título (2 m acima), com altura de texto.
pub(crate) const FOLGA_PERFIL_M: f64 = 5.0;

/// Maior exagero vertical que cabe no quadro do perfil: o primeiro de [`EXAGEROS_PERFIL`] tal que
/// `faixa_cotas_m · e + 2 · folga_m <= altura_vista_m`.
///
/// Devolve `None` se nenhum couber, ou se algum argumento não for finito, se `faixa_cotas_m <= 0`
/// ou se `altura_vista_m <= 0`.
pub(crate) fn exagero_que_cabe(
    faixa_cotas_m: f64,
    altura_vista_m: f64,
    folga_m: f64,
) -> Option<f64> {
    if !faixa_cotas_m.is_finite() || !altura_vista_m.is_finite() || !folga_m.is_finite() {
        return None;
    }
    if faixa_cotas_m <= 0.0 || altura_vista_m <= 0.0 {
        return None;
    }
    EXAGEROS_PERFIL
        .iter()
        .copied()
        .find(|e| faixa_cotas_m * e + 2.0 * folga_m <= altura_vista_m)
}

/// Formato `"A1"` ou `"A3"` (paisagem), com medidas úteis e de viewports em mm.
///
/// # Erros
/// Formato diferente de `"A1"` ou `"A3"`.
pub(crate) fn formato(nome: &str) -> Result<FormatoFolha, String> {
    let normal = nome.trim();
    if normal.eq_ignore_ascii_case("A1") {
        Ok(FormatoFolha {
            nome: "A1",
            papel_mm: (841.0, 594.0),
            util_mm: (811.0, 574.0),
            viewport_secoes_mm: (801.0, 499.0),
            planta_mm: (801.0, 289.0),
            perfil_mm: (801.0, 200.0),
            escala_planta_padrao: 500.0,
        })
    } else if normal.eq_ignore_ascii_case("A3") {
        Ok(FormatoFolha {
            nome: "A3",
            papel_mm: (420.0, 297.0),
            util_mm: (390.0, 277.0),
            viewport_secoes_mm: (380.0, 202.0),
            planta_mm: (380.0, 112.0),
            perfil_mm: (380.0, 80.0),
            escala_planta_padrao: 1000.0,
        })
    } else {
        Err(format!("formato inválido «{normal}»; use A1 ou A3"))
    }
}

/// Trecho de eixo coberto por uma folha de planta e perfil, em metros a partir do início do eixo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TrechoFolha {
    /// Distância inicial ao longo do eixo (m >= 0).
    pub inicio_m: f64,
    /// Distância final ao longo do eixo (m <= comprimento_do_eixo).
    pub fim_m: f64,
}

/// Divide um eixo de `comprimento_do_eixo` metros em trechos para folhas de planta e perfil.
///
/// `W = largura_do_viewport_mm * escala / 1000.0` (metros de eixo por folha).
/// Se `L <= W`, devolve uma única folha `[0, L]`. Senão, devolve `teto((L - s) / (W - s))`
/// trechos de comprimento `W` avançando `W - s`, com o último encostado no fim `[L - W, L]`.
///
/// # Erros
/// `L <= 0`, parâmetros não finitos/não positivos, `W <= sobreposicao_m`, ou mais de
/// [`MAX_FOLHAS`] trechos (conferido antes de alocar a lista).
pub(crate) fn folhas_de_planta(
    comprimento_do_eixo: f64,
    escala: f64,
    largura_do_viewport_mm: f64,
    sobreposicao_m: f64,
) -> Result<Vec<TrechoFolha>, String> {
    if !comprimento_do_eixo.is_finite() || comprimento_do_eixo <= 0.0 {
        return Err("o comprimento do eixo deve ser positivo".to_owned());
    }
    if !escala.is_finite() || escala <= 0.0 {
        return Err("a escala da planta deve ser positiva".to_owned());
    }
    if !largura_do_viewport_mm.is_finite() || largura_do_viewport_mm <= 0.0 {
        return Err("a largura do viewport deve ser positiva".to_owned());
    }
    if !sobreposicao_m.is_finite() || sobreposicao_m < 0.0 {
        return Err("a sobreposição não pode ser negativa".to_owned());
    }
    let w = largura_do_viewport_mm * escala / 1000.0;
    if w <= sobreposicao_m {
        return Err(format!(
            "a largura útil na folha ({w:.1} m) deve ser maior que a sobreposição ({sobreposicao_m:.1} m)"
        ));
    }
    if comprimento_do_eixo <= w {
        return Ok(vec![TrechoFolha {
            inicio_m: 0.0,
            fim_m: comprimento_do_eixo,
        }]);
    }
    let passo = w - sobreposicao_m;
    let n_f = ((comprimento_do_eixo - sobreposicao_m) / passo).ceil();
    if n_f > MAX_FOLHAS as f64 {
        return Err(format!(
            "o eixo pede {n_f:.0} folhas de planta (limite de {MAX_FOLHAS}); use uma escala menor ou recorte as estacas"
        ));
    }
    let n = n_f as usize;
    let mut trechos = Vec::with_capacity(n);
    for i in 0..n {
        if i + 1 == n {
            trechos.push(TrechoFolha {
                inicio_m: (comprimento_do_eixo - w).max(0.0),
                fim_m: comprimento_do_eixo,
            });
        } else {
            let inicio_m = (i as f64) * passo;
            trechos.push(TrechoFolha {
                inicio_m,
                fim_m: inicio_m + w,
            });
        }
    }
    Ok(trechos)
}

/// Resultado do cálculo da grade de seções por folha.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct GradeSecoes {
    /// Área útil do viewport em metros de desenho `(largura_m, altura_m)`.
    pub util_m: (f64, f64),
    /// Colunas de células que cabem numa folha.
    pub colunas: usize,
    /// Linhas de células que cabem numa folha.
    pub linhas: usize,
    /// Quantidade total de folhas de seções.
    pub folhas: usize,
}

/// Calcula quantas colunas, linhas e folhas são necessárias para `n_secoes` células.
///
/// # Erros
/// Célula ou escala inválida, ou quando `colunas == 0` ou `linhas == 0`
/// (`"a seção não cabe na folha nessa escala"`).
pub(crate) fn grade_de_secoes(
    n_secoes: usize,
    largura_celula_m: f64,
    altura_celula_m: f64,
    escala: f64,
    util_mm: (f64, f64),
) -> Result<GradeSecoes, String> {
    if !largura_celula_m.is_finite()
        || largura_celula_m <= 0.0
        || !altura_celula_m.is_finite()
        || altura_celula_m <= 0.0
    {
        return Err("as dimensões da célula de seção devem ser positivas".to_owned());
    }
    if !escala.is_finite() || escala <= 0.0 {
        return Err("a escala das seções deve ser positiva".to_owned());
    }
    if !util_mm.0.is_finite() || util_mm.0 <= 0.0 || !util_mm.1.is_finite() || util_mm.1 <= 0.0 {
        return Err("a área útil do viewport deve ser positiva".to_owned());
    }
    let util_x_m = util_mm.0 * escala / 1000.0;
    let util_y_m = util_mm.1 * escala / 1000.0;
    let colunas = (util_x_m / largura_celula_m).floor() as usize;
    let linhas = (util_y_m / altura_celula_m).floor() as usize;
    if colunas == 0 || linhas == 0 {
        return Err("a seção não cabe na folha nessa escala".to_owned());
    }
    let por_folha = colunas * linhas;
    let folhas = if n_secoes == 0 {
        0
    } else {
        n_secoes.div_ceil(por_folha)
    };
    Ok(GradeSecoes {
        util_m: (util_x_m, util_y_m),
        colunas,
        linhas,
        folhas,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;

    const TOL: f64 = 1e-9;

    #[test]
    fn f1_formato_a1_exato() {
        let f = formato("A1").unwrap();
        assert_eq!(f.nome, "A1");
        assert!((f.papel_mm.0 - 841.0).abs() < TOL && (f.papel_mm.1 - 594.0).abs() < TOL);
        assert!((f.util_mm.0 - 811.0).abs() < TOL && (f.util_mm.1 - 574.0).abs() < TOL);
        assert!(
            (f.viewport_secoes_mm.0 - 801.0).abs() < TOL
                && (f.viewport_secoes_mm.1 - 499.0).abs() < TOL
        );
        assert!((f.planta_mm.0 - 801.0).abs() < TOL && (f.planta_mm.1 - 289.0).abs() < TOL);
        assert!((f.perfil_mm.0 - 801.0).abs() < TOL && (f.perfil_mm.1 - 200.0).abs() < TOL);
    }

    #[test]
    fn f2_formato_a3_exato() {
        let f = formato("A3").unwrap();
        assert_eq!(f.nome, "A3");
        assert!((f.papel_mm.0 - 420.0).abs() < TOL && (f.papel_mm.1 - 297.0).abs() < TOL);
        assert!((f.util_mm.0 - 390.0).abs() < TOL && (f.util_mm.1 - 277.0).abs() < TOL);
        assert!(
            (f.viewport_secoes_mm.0 - 380.0).abs() < TOL
                && (f.viewport_secoes_mm.1 - 202.0).abs() < TOL
        );
        assert!((f.planta_mm.0 - 380.0).abs() < TOL && (f.planta_mm.1 - 112.0).abs() < TOL);
        assert!((f.perfil_mm.0 - 380.0).abs() < TOL && (f.perfil_mm.1 - 80.0).abs() < TOL);
        assert!(formato("A4").is_err());
    }

    #[test]
    fn f3_eixo_1000m_a1_1_500_da_3_folhas() {
        let trechos = folhas_de_planta(1000.0, 500.0, 801.0, 20.0).unwrap();
        assert_eq!(trechos.len(), 3);
        assert!((trechos[0].inicio_m - 0.0).abs() < TOL);
        assert!((trechos[0].fim_m - 400.5).abs() < TOL);
        assert!((trechos[1].inicio_m - 380.5).abs() < TOL);
        assert!((trechos[1].fim_m - 781.0).abs() < TOL);
        assert!((trechos[2].inicio_m - 599.5).abs() < TOL);
        assert!((trechos[2].fim_m - 1000.0).abs() < TOL);
    }

    #[test]
    fn f4_eixo_400_5m_da_1_folha() {
        let trechos = folhas_de_planta(400.5, 500.0, 801.0, 20.0).unwrap();
        assert_eq!(trechos.len(), 1);
        assert!((trechos[0].inicio_m - 0.0).abs() < TOL);
        assert!((trechos[0].fim_m - 400.5).abs() < TOL);
    }

    #[test]
    fn f5_eixo_400_6m_da_2_folhas() {
        let trechos = folhas_de_planta(400.6, 500.0, 801.0, 20.0).unwrap();
        assert_eq!(trechos.len(), 2);
        assert!((trechos[1].fim_m - 400.6).abs() < TOL);
    }

    #[test]
    fn f6_limite_exato_781m_vs_781_1m() {
        let d2 = folhas_de_planta(781.0, 500.0, 801.0, 20.0).unwrap();
        assert_eq!(d2.len(), 2);
        let d3 = folhas_de_planta(781.1, 500.0, 801.0, 20.0).unwrap();
        assert_eq!(d3.len(), 3);
    }

    #[test]
    fn f7_eixo_1000m_1_1000_da_2_folhas() {
        let trechos = folhas_de_planta(1000.0, 1000.0, 801.0, 20.0).unwrap();
        assert_eq!(trechos.len(), 2);
        assert!((trechos[0].fim_m - 801.0).abs() < TOL);
        assert!((trechos[1].inicio_m - 199.0).abs() < TOL);
        assert!((trechos[1].fim_m - 1000.0).abs() < TOL);
    }

    #[test]
    fn f8_erros_de_entrada() {
        assert!(folhas_de_planta(0.0, 500.0, 801.0, 20.0).is_err());
        assert!(folhas_de_planta(-10.0, 500.0, 801.0, 20.0).is_err());
        // W = 801 * 24 / 1000 = 19.224 <= 20
        assert!(folhas_de_planta(100.0, 24.0, 801.0, 20.0).is_err());
        // W = 800 * 25 / 1000 = 20.0 <= 20
        assert!(folhas_de_planta(100.0, 25.0, 800.0, 20.0).is_err());
    }

    #[test]
    fn g1_21_secoes_a1_1_200() {
        let g = grade_de_secoes(21, 40.0, 24.0, 200.0, (801.0, 499.0)).unwrap();
        assert!((g.util_m.0 - 160.2).abs() < TOL);
        assert!((g.util_m.1 - 99.8).abs() < TOL);
        assert_eq!(g.colunas, 4);
        assert_eq!(g.linhas, 4);
        assert_eq!(g.folhas, 2);
    }

    #[test]
    fn g2_156_secoes_a1_1_200() {
        let g = grade_de_secoes(156, 40.0, 24.0, 200.0, (801.0, 499.0)).unwrap();
        assert_eq!(g.folhas, 10);
    }

    #[test]
    fn g3_celula_170m_nao_cabe_em_1_200() {
        let err = grade_de_secoes(5, 170.0, 24.0, 200.0, (801.0, 499.0)).unwrap_err();
        assert!(err.contains("não cabe"), "{err}");
    }

    #[test]
    fn g4_celula_170m_cabe_em_1_500() {
        let g = grade_de_secoes(5, 170.0, 24.0, 500.0, (801.0, 499.0)).unwrap();
        assert!((g.util_m.0 - 400.5).abs() < TOL);
        assert!((g.util_m.1 - 249.5).abs() < TOL);
        assert_eq!(g.colunas, 2);
        assert_eq!(g.linhas, 10);
        assert_eq!(g.folhas, 1);
    }

    #[test]
    fn e1_faixa_8_cabe_com_10() {
        assert_eq!(exagero_que_cabe(8.0, 100.0, 5.0), Some(10.0));
    }

    #[test]
    fn e2_faixa_9_cabe_com_10_na_borda() {
        assert_eq!(exagero_que_cabe(9.0, 100.0, 5.0), Some(10.0));
    }

    #[test]
    fn e3_faixa_10_cai_para_5() {
        assert_eq!(exagero_que_cabe(10.0, 100.0, 5.0), Some(5.0));
    }

    #[test]
    fn e4_faixa_45_cai_para_2_na_borda() {
        assert_eq!(exagero_que_cabe(45.0, 100.0, 5.0), Some(2.0));
    }

    #[test]
    fn e5_faixa_90_cai_para_1_na_borda() {
        assert_eq!(exagero_que_cabe(90.0, 100.0, 5.0), Some(1.0));
    }

    #[test]
    fn e6_faixa_91_nao_cabe() {
        assert_eq!(exagero_que_cabe(91.0, 100.0, 5.0), None);
    }

    #[test]
    fn e7_a3_1_1000_faixa_7_cabe_com_10() {
        assert_eq!(exagero_que_cabe(7.0, 80.0, 5.0), Some(10.0));
    }

    #[test]
    fn e8_entradas_invalidas_devolvem_none() {
        assert_eq!(exagero_que_cabe(0.0, 100.0, 5.0), None);
        assert_eq!(exagero_que_cabe(-1.0, 100.0, 5.0), None);
        assert_eq!(exagero_que_cabe(8.0, 0.0, 5.0), None);
        assert_eq!(exagero_que_cabe(f64::NAN, 100.0, 5.0), None);
    }

    #[test]
    fn e9_folga_conta_duas_vezes() {
        // 9,5 · 10 + 2 · 5 = 105 > 100; com a folga contada uma vez seria 100 e cabia.
        assert_eq!(exagero_que_cabe(9.5, 100.0, 5.0), Some(5.0));
    }

    #[test]
    fn e10_altura_infinita_devolve_none() {
        // Sem a checagem de finitude, 8 · 10 + 10 <= infinito daria 10.
        assert_eq!(exagero_que_cabe(8.0, f64::INFINITY, 5.0), None);
    }

    #[test]
    fn l1_eixo_gigante_recusa_sem_alocar() {
        let err = folhas_de_planta(1e9, 500.0, 801.0, 20.0).unwrap_err();
        assert!(err.contains("limite de 200"), "{err}");
    }

    #[test]
    fn l2_200_folhas_passam_201_recusam() {
        // W = 801 · 500 / 1000 = 400,5; passo = 380,5. L = 20 + 200 · 380,5 = 76120 dá 200 folhas.
        let d200 = folhas_de_planta(76120.0, 500.0, 801.0, 20.0).unwrap();
        assert_eq!(d200.len(), 200);
        // L = 76121 dá (76121 − 20) / 380,5 = 200,0026: 201 folhas.
        assert!(folhas_de_planta(76121.0, 500.0, 801.0, 20.0).is_err());
    }
}

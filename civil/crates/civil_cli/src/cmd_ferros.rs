//! Comando `ferros`: lê um arquivo IFC de armaduras e gera a lista de ferros em CSV (e, com
//! `--xlsx`, em `.xlsx`).

use std::fs;
use std::path::Path;

use aco_lista::ListaDeFerros;
use civil_xlsx::{Aba, Celula, Formato};

use crate::comum::{Corpo, ErroCli};
use crate::formato::ler_numero;

/// Larguras das colunas A..K da planilha da lista (K = resumo à direita).
const LARGURAS_LISTA: [f64; 11] = [8.0, 10.0, 9.0, 12.0, 12.0, 14.0, 3.0, 8.0, 14.0, 12.0, 12.0];

/// Executa o comando `trsul-civil ferros <arquivo.ifc> [--perda 10] [--saida <csv>] [--xlsx <xlsx>]`.
pub fn ferros(args: &[String]) -> Result<Corpo, ErroCli> {
    let mut arquivo_ifc: Option<&str> = None;
    let mut perda_pct: f64 = 10.0;
    let mut caminho_saida: Option<&str> = None;
    let mut caminho_xlsx: Option<&str> = None;

    let mut i: usize = 0;
    while let Some(arg) = args.get(i) {
        match arg.as_str() {
            "--perda" => {
                let Some(val_str) = args.get(i + 1) else {
                    return Err(ErroCli::uso("faltou o valor após `--perda`"));
                };
                let Some(val) = ler_numero(val_str) else {
                    return Err(ErroCli::uso(format!(
                        "`--perda`: número inválido «{val_str}»"
                    )));
                };
                if val < 0.0 {
                    return Err(ErroCli::uso("`--perda` não pode ser negativo"));
                }
                perda_pct = val;
                i += 2;
            }
            "--saida" => {
                let Some(val_str) = args.get(i + 1) else {
                    return Err(ErroCli::uso("faltou o caminho após `--saida`"));
                };
                caminho_saida = Some(val_str.as_str());
                i += 2;
            }
            "--xlsx" => {
                let Some(val_str) = args.get(i + 1) else {
                    return Err(ErroCli::uso("faltou o caminho após `--xlsx`"));
                };
                caminho_xlsx = Some(val_str.as_str());
                i += 2;
            }
            outro if outro.starts_with('-') => {
                return Err(ErroCli::uso(format!(
                    "opção desconhecida em `ferros`: `{outro}`"
                )));
            }
            caminho => {
                if arquivo_ifc.is_some() {
                    return Err(ErroCli::uso(
                        "`ferros` aceita apenas um arquivo `.ifc` de entrada",
                    ));
                }
                arquivo_ifc = Some(caminho);
                i += 1;
            }
        }
    }

    let Some(ifc_path) = arquivo_ifc else {
        return Err(ErroCli::uso(
            "faltou o arquivo IFC (`trsul-civil ferros <arquivo.ifc> [--perda 10] [--saida <csv>] [--xlsx <xlsx>]`)",
        ));
    };

    let lista = ListaDeFerros::ler_arquivo(Path::new(ifc_path))
        .map_err(|e| ErroCli::dados(e.to_string()))?;
    let perda_fracao = perda_pct / 100.0;
    let csv = lista
        .exportar_csv(perda_fracao)
        .map_err(|e| ErroCli::dados(e.to_string()))?;

    if let Some(saida) = caminho_saida {
        fs::write(saida, csv.as_bytes())
            .map_err(|e| ErroCli::dados(format!("não foi possível gravar `{saida}`: {e}")))?;
    }
    if let Some(saida) = caminho_xlsx {
        let bytes = xlsx_da_lista(&lista, perda_fracao)?;
        fs::write(saida, &bytes)
            .map_err(|e| ErroCli::dados(format!("não foi possível gravar `{saida}`: {e}")))?;
    }

    Ok(Corpo {
        csv,
        avisos: lista.avisos,
    })
}

/// Planilha `.xlsx` da lista de ferros: uma aba, `Lista de ferros`. À esquerda (A..F) as
/// posições, uma por linha a partir da 2; à direita (H..K) o resumo por aço e bitola, com o
/// total embaixo. Os valores vão sem arredondar: o formato só muda a exibição; nenhuma fórmula.
///
/// # Errors
///
/// Erro do resumo (perda inválida) ou da montagem do `.xlsx`, ambos como erro de dados.
pub fn xlsx_da_lista(lista: &ListaDeFerros, perda_fracao: f64) -> Result<Vec<u8>, ErroCli> {
    let aba = aba_da_lista(lista, perda_fracao)?;
    civil_xlsx::pasta(&[aba]).map_err(|e| ErroCli::dados(e.to_string()))
}

/// A aba `Lista de ferros` (células e larguras), antes de virar bytes.
fn aba_da_lista(lista: &ListaDeFerros, perda_fracao: f64) -> Result<Aba, ErroCli> {
    let resumo = lista
        .resumo(perda_fracao)
        .map_err(|e| ErroCli::dados(e.to_string()))?;
    let perda_pct = (perda_fracao * 100.0).round() as u32;

    // Grade 0-based: linha 0 é o cabeçalho; posições em 1..; resumo com cabeçalho na linha 1,
    // linhas a partir da 2 e TOTAL logo abaixo delas. Colunas: A=0 .. K=10 (G=6 fica vazia).
    let ultima = (1 + lista.posicoes.len()).max(3 + resumo.linhas.len());
    let mut grade: Vec<Vec<Celula>> = (0..ultima).map(|_| vec![Celula::Vazia; 11]).collect();

    let titulos = [
        "POS.",
        "BIT. (mm)",
        "QUANT.",
        "C.UNT. (cm)",
        "C.Tot. (cm)",
        "OBS.",
    ];
    for (coluna, titulo) in titulos.iter().enumerate() {
        por(&mut grade, 0, coluna, Celula::Titulo((*titulo).to_owned()));
    }
    por(
        &mut grade,
        0,
        7,
        Celula::Titulo(format!("RESUMO +{perda_pct}%")),
    );

    for (i, p) in lista.posicoes.iter().enumerate() {
        let linha = i + 1;
        por(
            &mut grade,
            linha,
            0,
            Celula::Numero(f64::from(p.pos), Formato::Geral),
        );
        por(
            &mut grade,
            linha,
            1,
            Celula::Numero(p.bitola.diametro_mm(), Formato::Geral),
        );
        por(
            &mut grade,
            linha,
            2,
            Celula::Numero(f64::from(p.quantidade), Formato::Geral),
        );
        por(
            &mut grade,
            linha,
            3,
            Celula::Numero(f64::from(p.c_unt_cm), Formato::Geral),
        );
        por(
            &mut grade,
            linha,
            4,
            Celula::Numero(p.c_tot_cm() as f64, Formato::Geral),
        );
        let obs = p.observacao();
        let celula = if obs.is_empty() {
            Celula::Vazia
        } else {
            Celula::Texto(obs.to_owned())
        };
        por(&mut grade, linha, 5, celula);
    }

    for (coluna, titulo) in ["Aço", "Diâmetro (mm)", "Total(m)", "Peso(kg)"]
        .iter()
        .enumerate()
    {
        por(
            &mut grade,
            1,
            7 + coluna,
            Celula::Titulo((*titulo).to_owned()),
        );
    }
    for (j, l) in resumo.linhas.iter().enumerate() {
        let linha = j + 2;
        por(&mut grade, linha, 7, Celula::Texto(l.aco.to_string()));
        por(
            &mut grade,
            linha,
            8,
            Celula::Numero(l.bitola.diametro_mm(), Formato::Geral),
        );
        por(
            &mut grade,
            linha,
            9,
            Celula::Numero(l.comprimento_com_perda_m, Formato::Casas2),
        );
        por(
            &mut grade,
            linha,
            10,
            Celula::Numero(l.massa_com_perda_kg, Formato::Casas2),
        );
    }
    let linha_total = resumo.linhas.len() + 2;
    por(
        &mut grade,
        linha_total,
        9,
        Celula::Titulo("TOTAL".to_owned()),
    );
    por(
        &mut grade,
        linha_total,
        10,
        Celula::Numero(resumo.total_com_perda_kg, Formato::Casas2),
    );

    Ok(Aba {
        nome: "Lista de ferros".to_owned(),
        larguras: LARGURAS_LISTA.to_vec(),
        linhas: grade,
    })
}

/// Põe `celula` na grade, na linha e coluna dadas (0-based); fora da grade, não faz nada.
fn por(grade: &mut [Vec<Celula>], linha: usize, coluna: usize, celula: Celula) {
    if let Some(alvo) = grade.get_mut(linha).and_then(|l| l.get_mut(coluna)) {
        *alvo = celula;
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use aco_lista::{Aco, Bitola, NovaAvulsa};

    fn avulsa(aco: Aco, bitola: Bitola, quantidade: u32, c_unt_cm: u32) -> NovaAvulsa {
        NovaAvulsa {
            aco,
            bitola,
            quantidade,
            c_unt_cm,
            formato: "11".to_owned(),
            parametros_cm: vec![('A', 40), ('B', 145)],
        }
    }

    /// Lista só com avulsas: CA-50 Ø10, 10 × 500 cm; CA-50 Ø12,5, 3 × 235 cm.
    fn lista_de_teste() -> ListaDeFerros {
        let mut lista = ListaDeFerros::default();
        lista
            .adicionar_avulsa(avulsa(Aco::CA50, Bitola::D10, 10, 500))
            .unwrap();
        lista
            .adicionar_avulsa(avulsa(Aco::CA50, Bitola::D12_5, 3, 235))
            .unwrap();
        lista
    }

    /// Célula da aba pela referência simples (`E2`, letra de A a K e linha 1-based).
    fn em<'a>(aba: &'a Aba, referencia: &str) -> &'a Celula {
        let b = referencia.as_bytes();
        let coluna = usize::from(b[0] - b'A');
        let linha: usize = referencia[1..].parse().unwrap();
        &aba.linhas[linha - 1][coluna]
    }

    fn e_numero(celula: &Celula, esperado: f64) -> bool {
        matches!(celula, Celula::Numero(v, _) if (v - esperado).abs() < 1e-9)
    }

    #[test]
    fn uso_invalido_devolve_codigo_2() {
        let e = ferros(&[]).expect_err("sem argumento deve falhar");
        assert_eq!(e.codigo, 2);
        let e2 = ferros(&["a.ifc".to_owned(), "--perda".to_owned()])
            .expect_err("--perda sem valor deve falhar");
        assert_eq!(e2.codigo, 2);
        let e3 = ferros(&["a.ifc".to_owned(), "--perda".to_owned(), "-5".to_owned()])
            .expect_err("--perda negativo deve falhar");
        assert_eq!(e3.codigo, 2);
    }

    #[test]
    fn l3_xlsx_sem_valor_devolve_codigo_2() {
        let e = ferros(&["a.ifc".to_owned(), "--xlsx".to_owned()])
            .expect_err("--xlsx sem caminho deve falhar");
        assert_eq!(e.codigo, 2);
        assert!(e.mensagem.contains("--xlsx"));
    }

    #[test]
    fn l1_valores_da_lista_de_avulsas_sem_arredondar() {
        let aba = aba_da_lista(&lista_de_teste(), 0.10).unwrap();
        assert!(e_numero(em(&aba, "E2"), 5000.0), "{:?}", em(&aba, "E2"));
        assert!(e_numero(em(&aba, "E3"), 705.0), "{:?}", em(&aba, "E3"));
        // Conta à mão: 50 m × 1,1 = 55,0 m; 55,0 × 0,617 = 33,935 kg; 7,05 m × 1,1 = 7,755 m;
        // 7,755 × 0,963 = 7,468065 kg; total 41,403065 kg.
        assert!(e_numero(em(&aba, "J3"), 55.0), "{:?}", em(&aba, "J3"));
        assert!(e_numero(em(&aba, "K3"), 33.935), "{:?}", em(&aba, "K3"));
        assert!(e_numero(em(&aba, "J4"), 7.755), "{:?}", em(&aba, "J4"));
        assert!(e_numero(em(&aba, "K4"), 7.468_065), "{:?}", em(&aba, "K4"));
        assert!(e_numero(em(&aba, "K5"), 41.403_065), "{:?}", em(&aba, "K5"));
        assert!(e_numero(em(&aba, "I3"), 10.0));
        assert!(e_numero(em(&aba, "I4"), 12.5));
        assert!(matches!(em(&aba, "J3"), Celula::Numero(_, Formato::Casas2)));
        assert!(matches!(em(&aba, "K5"), Celula::Numero(_, Formato::Casas2)));
        assert!(matches!(em(&aba, "E2"), Celula::Numero(_, Formato::Geral)));
    }

    #[test]
    fn l2b_perda_muda_o_titulo_e_o_total() {
        let aba = aba_da_lista(&lista_de_teste(), 0.05).unwrap();
        assert!(matches!(em(&aba, "H1"), Celula::Titulo(x) if x.as_str() == "RESUMO +5%"));
        assert!(e_numero(em(&aba, "J3"), 52.5), "{:?}", em(&aba, "J3"));
        let lista = lista_de_teste();
        assert_ne!(
            xlsx_da_lista(&lista, 0.05).unwrap(),
            xlsx_da_lista(&lista, 0.10).unwrap()
        );
    }

    /// 0,29 × 100 = 28,999999999999996: `round` dá 29 (como o CSV), `floor` daria 28.
    #[test]
    fn l2c_titulo_da_perda_arredonda_como_o_csv() {
        let lista = lista_de_teste();
        let csv = lista.exportar_csv(0.29).unwrap();
        assert!(csv.contains("RESUMO +29%"), "{csv}");
        let aba = aba_da_lista(&lista, 0.29).unwrap();
        assert!(
            matches!(em(&aba, "H1"), Celula::Titulo(x) if x.as_str() == "RESUMO +29%"),
            "{:?}",
            em(&aba, "H1")
        );
    }

    #[test]
    fn l2_cabecalhos_resumo_e_total_nas_linhas_certas() {
        let aba = aba_da_lista(&lista_de_teste(), 0.10).unwrap();
        let titulo = |r: &str, t: &str| matches!(em(&aba, r), Celula::Titulo(x) if x.as_str() == t);
        assert!(titulo("A1", "POS."));
        assert!(titulo("H2", "Aço"));
        assert!(titulo("H1", "RESUMO +10%"));
        assert!(titulo("J5", "TOTAL"));
        assert!(matches!(em(&aba, "H3"), Celula::Texto(x) if x.as_str() == "CA-50"));
        assert!(matches!(em(&aba, "H4"), Celula::Texto(x) if x.as_str() == "CA-50"));
        assert!(matches!(em(&aba, "F2"), Celula::Texto(x) if x.as_str() == "avulsa"));
        for r in [
            "A4", "B4", "C4", "D4", "E4", "F4", "A5", "B5", "C5", "D5", "E5", "F5",
        ] {
            assert!(
                matches!(em(&aba, r), Celula::Vazia),
                "{r} deveria estar vazia"
            );
        }
        assert_eq!(aba.larguras, LARGURAS_LISTA.to_vec());
    }

    /// IFC mínimo com uma armadura CA-50 (o mesmo da amostra do plugin).
    const IFC_SIMPLES: &str = "\
ISO-10303-21;
DATA;
#10=IFCSIUNIT(*,.LENGTHUNIT.,.CENTI.,.METRE.);
#20=IFCPRODUCTDEFINITIONSHAPE($,$,(#21));
#21=IFCSHAPEREPRESENTATION(#1,'Body','SweptSolid',(#22,#23));
#30=IFCREINFORCINGBAR('g1',#1,'B1',$,'CA-50',#1,#20,$,$,1.25,$,500.0,$,$);
#31=IFCRELDEFINESBYPROPERTIES('r1',#1,$,$,(#30),#32);
#32=IFCPROPERTYSET('p1',#1,'Pset',$,(#33,#34,#35,#36));
#33=IFCPROPERTYSINGLEVALUE('ISOCD3766ShapeCode',$,21,$);
#34=IFCPROPERTYSINGLEVALUE('ISOCD3766ShapeParameter_A',$,56.0,$);
#35=IFCPROPERTYSINGLEVALUE('ISOCD3766ShapeParameter_B',$,394.0,$);
#36=IFCPROPERTYSINGLEVALUE('ISOCD3766ShapeParameter_C',$,56.0,$);
ENDSEC;
END-ISO-10303-21;
";

    #[test]
    fn l4_xlsx_gravado_com_a_mesma_planilha_da_lista() {
        let pasta = std::env::temp_dir().join(format!("trsul-ferros-l4-{}", std::process::id()));
        let _ = fs::remove_dir_all(&pasta);
        fs::create_dir_all(&pasta).unwrap();
        let ifc = pasta.join("exemplo.ifc");
        fs::write(&ifc, IFC_SIMPLES).unwrap();
        let saida = pasta.join("lista.xlsx");
        let corpo = ferros(&[
            ifc.display().to_string(),
            "--xlsx".to_owned(),
            saida.display().to_string(),
        ])
        .unwrap();
        assert!(
            corpo
                .csv
                .starts_with("POS.;BIT.;QUANT.;C.UNT.;C.Tot.;OBS.\n")
        );
        let gravado = fs::read(&saida).unwrap();
        assert!(gravado.starts_with(b"PK\x03\x04"));
        let lista = ListaDeFerros::ler_arquivo(&ifc).unwrap();
        assert_eq!(gravado, xlsx_da_lista(&lista, 0.10).unwrap());
        let _ = fs::remove_dir_all(&pasta);
    }

    #[test]
    fn l5_xlsx_com_ifc_inexistente_devolve_erro_de_dados() {
        let e = ferros(&[
            "nao-existe.ifc".to_owned(),
            "--xlsx".to_owned(),
            "x.xlsx".to_owned(),
        ])
        .expect_err("IFC inexistente deve falhar");
        assert_eq!(e.codigo, 1);
    }

    #[test]
    fn l6_xlsx_da_lista_usa_a_perda_pedida() {
        let lista = lista_de_teste();
        let aba = aba_da_lista(&lista, 0.05).unwrap();
        let esperado = civil_xlsx::pasta(&[aba]).unwrap();
        assert_eq!(xlsx_da_lista(&lista, 0.05).unwrap(), esperado);
    }

    #[test]
    fn xlsx_da_lista_sem_posicoes_ainda_sai_planilha() {
        let bytes = xlsx_da_lista(&ListaDeFerros::default(), 0.10).unwrap();
        assert!(bytes.starts_with(b"PK\x03\x04"));
    }

    #[test]
    fn gabarito_ifc_pelo_comando_ferros() {
        let Ok(caminho) = std::env::var("TR_GABARITO_SFQ_IFC") else {
            return;
        };
        if !Path::new(&caminho).exists() {
            return;
        }
        let corpo = ferros(&[caminho, "--perda".to_owned(), "10".to_owned()])
            .expect("comando ferros no gabarito");
        assert!(
            corpo
                .csv
                .starts_with("POS.;BIT.;QUANT.;C.UNT.;C.Tot.;OBS.\n")
        );
        assert!(corpo.csv.contains("RESUMO +10%"));
        assert!(corpo.avisos.is_empty());
    }
}

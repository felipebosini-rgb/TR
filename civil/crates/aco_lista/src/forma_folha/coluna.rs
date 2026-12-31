//! Coluna da direita (C do contrato 2C2), na folha 1: quantitativos (`quadro` da 2B), locação (um ponto
//! por linha, quando há coordenadas e planta) e notas numeradas (M3 e M10). Largura de 95 mm, no canto
//! superior direito da área útil (3 mm para dentro). Só texto: não há traço nela.
//!
//! Layout: título com 3,5 mm; linhas de 2,5 mm com 4,75 mm entre elas; 8 mm entre blocos. Uma nota
//! ocupa tantas linhas quantas a largura pedir, e a continuação fica alinhada ao texto da nota. A largura
//! estimada é `caracteres · 0,65 · altura`; com 58 caracteres no máximo, nenhuma linha passa de 95 mm.

use crate::folha::FormatoFolha;
use crate::forma_cotas::quadro;

use super::{
    ALT_MARCA_MM, ALT_TEXTO_MM, AncoraForma, DadosDaFolha, Elemento, FOLGA_AREA_MM,
    FOLGA_BLOCOS_MM, LARG_NOTA, LARGURA_COLUNA_MM,
};

/// Distância entre as linhas de texto da coluna, em mm.
const PASSO_LINHA_MM: f64 = 4.75;
/// Folga extra, em mm, entre um título de bloco e a primeira linha dele: a cedilha do «Ç» de LOCAÇÃO encostava na
/// linha de baixo (2D, 30/12/2026).
const FOLGA_TITULO_MM: f64 = 1.0;

/// Largura estimada de uma nota ou de um valor da coluna, em mm: `caracteres · 0,80 · altura` (`LARG_NOTA`).
fn largura(texto: &str, altura: f64) -> f64 {
    texto.chars().count() as f64 * LARG_NOTA * altura
}

/// Caracteres de 2,5 mm que cabem na coluna, a partir de `recuo_mm`.
fn caracteres_que_cabem(recuo_mm: f64) -> usize {
    let livre = (LARGURA_COLUNA_MM - recuo_mm) / (LARG_NOTA * ALT_TEXTO_MM);
    if livre <= 0.0 {
        return 0;
    }
    livre.floor() as usize
}

/// Quebra por palavra em pedaços de no máximo `limite` caracteres. Palavra maior que o limite é
/// cortada, para que nenhuma linha passe da largura.
fn quebra(texto: &str, limite: usize) -> Vec<String> {
    let limite = limite.max(1);
    let mut linhas: Vec<String> = Vec::new();
    let mut atual = String::new();
    for palavra in texto.split_whitespace() {
        let mut pedacos: Vec<String> = Vec::new();
        let mut resto: Vec<char> = palavra.chars().collect();
        while resto.len() > limite {
            pedacos.push(resto.iter().take(limite).collect());
            resto = resto.into_iter().skip(limite).collect();
        }
        pedacos.push(resto.iter().collect());
        for p in pedacos {
            let cand = if atual.is_empty() {
                p.clone()
            } else {
                format!("{atual} {p}")
            };
            if cand.chars().count() <= limite {
                atual = cand;
            } else {
                linhas.push(std::mem::take(&mut atual));
                atual = p;
            }
        }
    }
    if !atual.is_empty() {
        linhas.push(atual);
    }
    linhas
}

/// Número com vírgula decimal e `casas` casas, sem separador de milhar. Arredondado antes de escrever,
/// e com `+ 0.0`, para que um valor de −1e-16 saia «0,000» e não «-0,000» (M6).
fn numero(x: f64, casas: usize) -> String {
    let p = 10f64.powi(i32::try_from(casas).unwrap_or(0));
    let r = (x * p).round() / p + 0.0;
    format!("{r:.casas$}").replace('.', ",")
}

/// Número como se digita (sem casas fixas), com vírgula decimal.
fn decimal(x: f64) -> String {
    format!("{x}").replace('.', ",")
}

/// Nome do formato como aparece na nota 8.
fn nome_do_formato(f: FormatoFolha) -> &'static str {
    match f {
        FormatoFolha::A1 => "A1",
        FormatoFolha::A2 => "A2",
        FormatoFolha::A3 => "A3",
    }
}

/// Escreve um título de bloco; devolve o cursor abaixo dele.
fn titulo(out: &mut Vec<Elemento>, x: f64, cursor: f64, texto: &str) -> f64 {
    out.push(Elemento::Texto {
        ponto: [x, cursor - ALT_MARCA_MM],
        altura: ALT_MARCA_MM,
        vertical: false,
        ancora: AncoraForma::BaseEsquerda,
        valor: texto.to_string(),
        titulo: true,
    });
    cursor - PASSO_LINHA_MM - FOLGA_TITULO_MM
}

/// Escreve uma linha de 2,5 mm em `(x, cursor − 2,5)`; devolve o cursor da próxima linha.
fn linha(out: &mut Vec<Elemento>, x: f64, cursor: f64, texto: &str) -> f64 {
    out.push(Elemento::Texto {
        ponto: [x, cursor - ALT_TEXTO_MM],
        altura: ALT_TEXTO_MM,
        vertical: false,
        ancora: AncoraForma::BaseEsquerda,
        valor: texto.to_string(),
        titulo: false,
    });
    cursor - PASSO_LINHA_MM
}

/// Textos das notas, na ordem do contrato: 1 fixa; 2 a 7 as que têm campo; 8 o formato; 9 em diante
/// as linhas do campo livre. Campo vazio não sai e a numeração não pula.
fn textos_das_notas(d: &DadosDaFolha, formato: &str) -> Vec<String> {
    let n = &d.notas;
    let mut v: Vec<String> = vec!["Cotas em centímetros; elevações em metros.".to_string()];
    if !n.referencia_de_nivel.trim().is_empty() {
        v.push(format!(
            "Referência de nível: {}",
            n.referencia_de_nivel.trim()
        ));
    }
    if let Some(fck) = d.fck_mpa {
        v.push(format!("fck = {} MPa", decimal(fck)));
    }
    if !n.agressividade.trim().is_empty() {
        v.push(format!(
            "Classe de agressividade: {}",
            n.agressividade.trim()
        ));
    }
    if !n.agua_cimento.trim().is_empty() {
        v.push(format!(
            "Relação água/cimento máxima: {}",
            n.agua_cimento.trim()
        ));
    }
    if !n.modulo.trim().is_empty() {
        v.push(format!("Módulo de elasticidade: {}", n.modulo.trim()));
    }
    if !n.tolerancias.trim().is_empty() {
        v.push(format!("Tolerâncias: {}", n.tolerancias.trim()));
    }
    v.push(format!("Imprimir em {formato}, sem reduzir."));
    for l in n.livre.lines() {
        if !l.trim().is_empty() {
            v.push(l.trim().to_string());
        }
    }
    v
}

/// Constrói a coluna com o canto superior esquerdo em `(x, topo)`. Devolve os elementos e a altura.
fn construir(
    d: &DadosDaFolha,
    locs: &[(String, f64, f64)],
    x: f64,
    topo: f64,
    formato: &str,
) -> (Vec<Elemento>, f64) {
    let mut out: Vec<Elemento> = Vec::new();
    let x_dir = x + LARGURA_COLUNA_MM;
    let mut cursor = topo;

    // Quantitativos (K12): rótulo à esquerda, valor alinhado à direita pela largura estimada.
    cursor = titulo(&mut out, x, cursor, "QUANTITATIVOS");
    for lin in quadro(d.volume_m3, d.forma_m2, d.fck_mpa) {
        let base = cursor - ALT_TEXTO_MM;
        out.push(Elemento::Texto {
            ponto: [x, base],
            altura: ALT_TEXTO_MM,
            vertical: false,
            ancora: AncoraForma::BaseEsquerda,
            valor: lin.rotulo.clone(),
            titulo: false,
        });
        out.push(Elemento::Texto {
            ponto: [x_dir - largura(&lin.valor, ALT_TEXTO_MM), base],
            altura: ALT_TEXTO_MM,
            vertical: false,
            ancora: AncoraForma::BaseEsquerda,
            valor: lin.valor.clone(),
            titulo: false,
        });
        cursor -= PASSO_LINHA_MM;
    }
    cursor -= FOLGA_BLOCOS_MM;

    // Locação (D13): uma linha por ponto, E e N com 3 casas.
    if !locs.is_empty() {
        cursor = titulo(&mut out, x, cursor, "LOCAÇÃO");
        for (nome, e, n) in locs {
            let texto = format!("{nome}   E {}   N {}", numero(*e, 3), numero(*n, 3));
            cursor = linha(&mut out, x, cursor, &texto);
        }
        cursor -= FOLGA_BLOCOS_MM;
    }

    // Notas (M3 e M10), numeradas.
    cursor = titulo(&mut out, x, cursor, "NOTAS");
    for (i, texto) in textos_das_notas(d, formato).iter().enumerate() {
        let prefixo = format!("{}. ", i + 1);
        let recuo = largura(&prefixo, ALT_TEXTO_MM);
        let cabe_primeira = caracteres_que_cabem(0.0).saturating_sub(prefixo.chars().count());
        let cabe_demais = caracteres_que_cabem(recuo);
        for (j, pedaco) in quebra(texto, cabe_primeira.min(cabe_demais))
            .iter()
            .enumerate()
        {
            cursor = if j == 0 {
                linha(&mut out, x, cursor, &format!("{prefixo}{pedaco}"))
            } else {
                linha(&mut out, x + recuo, cursor, pedaco)
            };
        }
    }
    (out, topo - cursor)
}

/// Coluna da direita na folha `formato`, em mm de papel (folha 1). Canto superior direito da área
/// útil, 3 mm para dentro.
pub(crate) fn coluna(
    formato: FormatoFolha,
    d: &DadosDaFolha,
    locs: &[(String, f64, f64)],
) -> Vec<Elemento> {
    let [w, h] = formato.papel_mm();
    let x = w - 10.0 - FOLGA_AREA_MM - LARGURA_COLUNA_MM;
    let topo = h - 10.0 - FOLGA_AREA_MM;
    construir(d, locs, x, topo, nome_do_formato(formato)).0
}

/// Altura da coluna, em mm. Não depende do formato: a largura é fixa.
pub(crate) fn altura(d: &DadosDaFolha, locs: &[(String, f64, f64)]) -> f64 {
    construir(d, locs, 0.0, 0.0, "A1").1
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::forma_folha::NotasDaFolha;

    #[test]
    fn quebra_nao_passa_do_limite() {
        let longo = "x".repeat(200);
        for l in quebra(&longo, 58) {
            assert!(l.chars().count() <= 58);
        }
        let frase = "uma frase com várias palavras que precisa quebrar em mais de uma linha";
        let linhas = quebra(frase, 12);
        assert!(linhas.len() > 1);
        for l in &linhas {
            assert!(l.chars().count() <= 12, "{l}");
        }
    }

    #[test]
    fn numeros_com_virgula() {
        assert_eq!(numero(500000.0, 3), "500000,000");
        assert_eq!(numero(7012.5, 3), "7012,500");
        assert_eq!(decimal(30.0), "30");
        assert_eq!(decimal(25.5), "25,5");
    }

    #[test]
    fn largura_caracteres_e_quebra_exatas() {
        // conta: 4 caracteres · 0,80 · 2,5 mm = 8,0 mm (`LARG_NOTA`, correção 2; antes 0,65: 6,5 mm)
        assert!((largura("abcd", 2.5) - 8.0).abs() <= 1e-12);
        // conta: (95 − 0) / (0,80 · 2,5) = 47,5 → 47 caracteres (antes 58); com recuo de 50 mm: 45 / 2,0 = 22,5 → 22
        // (antes 27)
        assert_eq!(caracteres_que_cabem(0.0), 47);
        assert_eq!(caracteres_que_cabem(50.0), 22);
        assert_eq!(caracteres_que_cabem(95.0), 0);
        // linha que cabe exatamente no limite não quebra
        assert_eq!(quebra("abcd", 4), vec!["abcd".to_string()]);
        assert_eq!(quebra("ab cd", 5), vec!["ab cd".to_string()]);
        assert_eq!(
            quebra("aa bb cc", 5),
            vec!["aa bb".to_string(), "cc".to_string()]
        );
    }

    #[test]
    fn nome_do_formato_na_nota() {
        assert_eq!(nome_do_formato(FormatoFolha::A1), "A1");
        assert_eq!(nome_do_formato(FormatoFolha::A2), "A2");
        assert_eq!(nome_do_formato(FormatoFolha::A3), "A3");
    }

    fn dados_para_coluna(notas: NotasDaFolha, fck: Option<f64>) -> DadosDaFolha {
        DadosDaFolha {
            volume_m3: 1.0,
            forma_m2: 2.0,
            fck_mpa: fck,
            notas,
            coordenadas: false,
        }
    }

    #[test]
    fn geometria_da_coluna_a1() {
        // A1: x = 841 − 10 − 3 − 95 = 733; topo = 594 − 10 − 3 = 581; x direito = 828
        let d = dados_para_coluna(NotasDaFolha::default(), Some(30.0));
        let papel = coluna(FormatoFolha::A1, &d, &[]);
        let mut titulo_quant = None;
        let mut rotulos: Vec<f64> = Vec::new();
        let mut notas_y: Option<f64> = None;
        let mut depois_das_notas: Vec<(f64, f64)> = Vec::new();
        for e in &papel {
            if let Elemento::Texto {
                ponto,
                altura,
                valor,
                ..
            } = e
            {
                if valor == "QUANTITATIVOS" {
                    titulo_quant = Some(*ponto);
                } else if valor == "NOTAS" {
                    notas_y = Some(ponto[1]);
                } else if notas_y.is_some() {
                    depois_das_notas.push((ponto[0], ponto[1]));
                } else if (*altura - ALT_TEXTO_MM).abs() <= 1e-9 {
                    if (ponto[0] - 733.0).abs() <= 1e-9 {
                        rotulos.push(ponto[1]);
                    } else {
                        // valor alinhado à direita: a borda direita cai em 828
                        let n = valor.chars().count() as f64;
                        assert!(
                            (ponto[0] + n * LARG_NOTA * ALT_TEXTO_MM - 828.0).abs() <= 1e-9,
                            "valor {valor} não alinha em 828"
                        );
                    }
                }
            }
        }
        // conta: título a 581 − 3,5 = 577,5; primeiro rótulo a 581 − 4,75 − 1 − 2,5 = 572,75 (1 mm de folga, 2D)
        let t = titulo_quant.expect("título QUANTITATIVOS");
        assert!(
            (t[0] - 733.0).abs() <= 1e-9 && (t[1] - 577.5).abs() <= 1e-9,
            "{t:?}"
        );
        assert!(rotulos.len() >= 2, "rótulos do quadro: {rotulos:?}");
        assert!(
            (rotulos[0] - 572.75).abs() <= 1e-9,
            "primeiro rótulo {}",
            rotulos[0]
        );
        // passo de 4,75 mm entre as linhas do quadro
        for w in rotulos.windows(2) {
            assert!((w[0] - w[1] - 4.75).abs() <= 1e-9, "passo do quadro {w:?}");
        }
        // conta: título de NOTAS = último rótulo − 2,5 − 4,75 − 8 − 3,5 = último rótulo − 13,75 (a folga nova de 1 mm
        // fica entre cada título e a sua 1ª linha, não antes do título)
        let last = *rotulos.last().expect("último rótulo");
        let ny = notas_y.expect("título NOTAS");
        assert!(
            (ny - (last - 13.75)).abs() <= 1e-9,
            "NOTAS a {ny}, último rótulo {last}"
        );
        // passo de 4,75 mm em todas as linhas das notas
        let ys: Vec<f64> = depois_das_notas.iter().map(|p| p.1).collect();
        // conta: nota 1, fck (há) e nota 8 (formato): três linhas
        assert_eq!(ys.len(), 3, "linhas das notas: {ys:?}");
        for w in ys.windows(2) {
            assert!((w[0] - w[1] - 4.75).abs() <= 1e-9, "passo das notas {w:?}");
        }
    }

    #[test]
    fn notas_numeradas_sem_pular_com_campos_vazios() {
        let n = NotasDaFolha {
            agua_cimento: "0,55".into(),
            ..NotasDaFolha::default()
        };
        let v = textos_das_notas(&dados_para_coluna(n, Some(30.0)), "A1");
        assert_eq!(
            v,
            vec![
                "Cotas em centímetros; elevações em metros.".to_string(),
                "fck = 30 MPa".to_string(),
                "Relação água/cimento máxima: 0,55".to_string(),
                "Imprimir em A1, sem reduzir.".to_string(),
            ]
        );
        // com todos os campos, a referência de nível é a segunda
        let cheio = NotasDaFolha {
            referencia_de_nivel: "laje, topo".into(),
            agressividade: "CAA II".into(),
            agua_cimento: "0,55".into(),
            modulo: "NBR 6118".into(),
            tolerancias: "NBR 14931".into(),
            livre: "Uma\n\n  \nDuas".into(),
        };
        let w = textos_das_notas(&dados_para_coluna(cheio, None), "A3");
        assert_eq!(w[1], "Referência de nível: laje, topo");
        assert_eq!(w.len(), 1 + 1 + 1 + 1 + 1 + 1 + 1 + 2);
        assert_eq!(w[w.len() - 2], "Uma");
        assert_eq!(w[w.len() - 1], "Duas");
    }

    #[test]
    fn numero_sem_menos_zero() {
        // -1e-16 arredondado a 3 casas é zero: sai «0,000», sem sinal (M6)
        assert_eq!(numero(-1e-16, 3), "0,000");
        assert_eq!(numero(-0.0004, 3), "0,000");
        assert_eq!(numero(-0.0006, 3), "-0,001");
    }

    #[test]
    fn locacao_entra_com_linha_de_4_75_e_8_mm_antes_de_notas() {
        // conta: a linha de cada ponto ocupa 4,75 mm de passo (topo − 2,5 é a linha de base); depois do
        // último ponto, 8 mm até o topo do título NOTAS (base + 3,5). Logo, NOTAS fica 13,75 mm abaixo
        // da base do último ponto: (topo_P2 − 4,75) − (base_NOTAS + 3,5) = 8.
        let locs = vec![
            ("P1".to_string(), 500000.0, 7000000.0),
            ("P2".to_string(), 500001.5, 7000002.25),
        ];
        let (els, _) = construir(
            &dados_para_coluna(NotasDaFolha::default(), None),
            &locs,
            0.0,
            0.0,
            "A1",
        );
        let ache = |valor: &str| -> ([f64; 2], f64) {
            els.iter()
                .find_map(|e| match e {
                    Elemento::Texto {
                        ponto,
                        altura,
                        valor: v,
                        ..
                    } if v == valor => Some((*ponto, *altura)),
                    _ => None,
                })
                .expect("texto da coluna")
        };
        let (p1, a1) = ache("P1   E 500000,000   N 7000000,000");
        let (p2, a2) = ache("P2   E 500001,500   N 7000002,250");
        let (notas, altura_notas) = ache("NOTAS");
        assert!((a1 - 2.5).abs() <= 1e-12 && (a2 - 2.5).abs() <= 1e-12);
        assert!((altura_notas - 3.5).abs() <= 1e-12);
        // passo de 4,75 entre as duas linhas de ponto: o topo de P1 está 4,75 acima do topo de P2
        let topo_p1 = p1[1] + 2.5;
        let topo_p2 = p2[1] + 2.5;
        assert!((topo_p1 - topo_p2 - 4.75).abs() <= 1e-9);
        // 8 mm entre o fim do bloco (topo de P2 menos o passo) e o topo do título NOTAS
        let fim_do_bloco = topo_p2 - 4.75;
        let topo_notas = notas[1] + 3.5;
        assert!((fim_do_bloco - topo_notas - 8.0).abs() <= 1e-9);
        // e, portanto, NOTAS fica 13,75 mm abaixo da base de P2
        assert!((notas[1] - (p2[1] - 13.75)).abs() <= 1e-9);
    }

    #[test]
    fn titulo_tem_1_mm_a_mais_ate_a_primeira_linha_nos_tres_blocos() {
        // Antes: título na base 3,5 mm acima do próximo texto, com 3,75 mm de base a base; o Ç de LOCAÇÃO
        // encostava na linha de baixo. Agora 1 mm a mais: 4,75 mm de base do título à base da 1ª linha.
        let locs = vec![("P1".to_string(), 500000.0, 7000000.0)];
        let (els, _) = construir(
            &dados_para_coluna(NotasDaFolha::default(), Some(30.0)),
            &locs,
            0.0,
            0.0,
            "A1",
        );
        let base_de = |valor: &str| -> f64 {
            els.iter()
                .find_map(|e| match e {
                    Elemento::Texto {
                        ponto, valor: v, ..
                    } if v == valor => Some(ponto[1]),
                    _ => None,
                })
                .expect("texto da coluna")
        };
        // A primeira linha de um bloco é o texto de 2,5 mm mais alto abaixo do título dele.
        let primeira_abaixo = |titulo_y: f64| -> f64 {
            els.iter()
                .filter_map(|e| match e {
                    Elemento::Texto { ponto, altura, .. }
                        if (*altura - ALT_TEXTO_MM).abs() <= 1e-9 && ponto[1] < titulo_y - 1e-9 =>
                    {
                        Some(ponto[1])
                    }
                    _ => None,
                })
                .fold(f64::NEG_INFINITY, f64::max)
        };
        for titulo in ["QUANTITATIVOS", "LOCAÇÃO", "NOTAS"] {
            let y = base_de(titulo);
            let primeira = primeira_abaixo(y);
            assert!(
                (y - primeira - 4.75).abs() <= 1e-9,
                "{titulo}: base {y} e 1ª linha {primeira}"
            );
        }
    }

    #[test]
    fn continuacao_de_nota_recua_o_prefixo_exato() {
        // conta: a nota 3 (sem campos de notas, a 3.ª linha) tem prefixo «3. »: 3 caracteres · 0,80 · 2,5
        // = 6,0 mm de recuo (antes 4,875 com 0,65); a continuação sai em x + 6,0 e a primeira linha em x.
        let texto = "palavra ".repeat(40);
        let n = NotasDaFolha {
            livre: texto,
            ..NotasDaFolha::default()
        };
        let (els, _) = construir(&dados_para_coluna(n, None), &[], 10.0, 0.0, "A1");
        let mut xs_da_nota: Vec<f64> = Vec::new();
        let mut primeira = None;
        for e in &els {
            if let Elemento::Texto { ponto, valor, .. } = e {
                if valor.starts_with("3. ") {
                    primeira = Some(ponto[0]);
                } else if valor.starts_with("palavra") {
                    xs_da_nota.push(ponto[0]);
                }
            }
        }
        assert!((primeira.expect("nota 3") - 10.0).abs() <= 1e-12);
        assert!(!xs_da_nota.is_empty(), "continuação sem linhas");
        for x in &xs_da_nota {
            assert!((x - (10.0 + 6.0)).abs() <= 1e-9, "continuação em {x}");
        }
    }
}

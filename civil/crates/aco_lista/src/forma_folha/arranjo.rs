//! Arranjo na folha (E1 a E3 do contrato 2C2): prateleiras da esquerda para a direita, alinhadas pelo
//! topo, com 8 mm entre blocos e entre prateleiras; na folha 1 a coluna da direita reduz a largura das
//! prateleiras que ainda a tocam. Também a escolha de escala que cabe e os avisos de escala.

use civil_base::tol::{FOLGA_RELATIVA_AVISO, FOLHA_MM};

use crate::folha::FormatoFolha;

use super::{ESCALAS_REDONDAS, FOLGA_AREA_MM, FOLGA_BLOCOS_MM, LARGURA_COLUNA_MM, P2};

/// Área de desenho do formato, `[x0, y0, x1, y1]` em mm de papel: a área útil menos 3 mm por lado.
pub(crate) fn area(f: FormatoFolha) -> [f64; 4] {
    let [x0, y0, x1, y1] = f.area_util_mm();
    [
        x0 + FOLGA_AREA_MM,
        y0 + FOLGA_AREA_MM,
        x1 - FOLGA_AREA_MM,
        y1 - FOLGA_AREA_MM,
    ]
}

/// Altura útil do formato, em mm.
pub(crate) fn altura_util(f: FormatoFolha) -> f64 {
    let [_, y0, _, y1] = area(f);
    y1 - y0
}

/// Encaixa os blocos `blocos` (largura, altura, em mm de papel) na ordem dada. Devolve, para cada
/// bloco, a folha (a partir de zero) e o canto inferior esquerdo, e o número de folhas usadas. Se um
/// bloco não cabe (maior que a área, ou além de `max_folhas`), devolve `Err` com o índice dele.
///
/// Na folha 1 a prateleira cujo topo ainda fica acima do fim da coluna (mais a folga de 8 mm) só vai
/// até 8 mm antes da coluna; abaixo disso, usa a largura inteira. (Pela leitura literal de E1, pelo
/// fundo, a prateleira que desce além do fim da coluna ocuparia a coluna: ver o relatório.)
pub(crate) fn encaixar(
    blocos: &[P2],
    f: FormatoFolha,
    coluna_h: Option<f64>,
    max_folhas: usize,
) -> Result<(Vec<(usize, P2)>, usize), usize> {
    let [x0, y0, x1, y1] = area(f);
    let coluna_faixa = coluna_h.map(|h| (x1 - LARGURA_COLUNA_MM, y1 - h));
    let mut res: Vec<(usize, P2)> = Vec::with_capacity(blocos.len());
    let mut folha = 0usize;
    let mut topo = y1;
    let mut x = x0;
    let mut altura = 0.0_f64;
    for (i, b) in blocos.iter().enumerate() {
        let [w, h] = *b;
        if w > x1 - x0 || h > y1 - y0 {
            return Err(i);
        }
        loop {
            if topo - h < y0 {
                folha += 1;
                if folha >= max_folhas {
                    return Err(i);
                }
                topo = y1;
                x = x0;
                altura = 0.0;
                continue;
            }
            let mut limite = x1;
            // A prateleira ocupa a faixa de `topo` para baixo: enquanto o topo estiver acima do fim da
            // coluna (mais a folga), ela pode bater na coluna e fica até 8 mm antes dela.
            if folha == 0
                && let Some((esq, fim)) = coluna_faixa
                && topo > fim - FOLGA_BLOCOS_MM
            {
                limite = esq - FOLGA_BLOCOS_MM;
            }
            if x + w <= limite {
                res.push((folha, [x, topo - h]));
                x += w + FOLGA_BLOCOS_MM;
                altura = altura.max(h);
                break;
            }
            if altura <= 0.0 {
                // Prateleira vazia que não cabe ao lado da coluna: desce para abaixo dela.
                match coluna_faixa {
                    Some((_, fim)) if folha == 0 => {
                        topo = fim - FOLGA_BLOCOS_MM - FOLHA_MM;
                    }
                    _ => return Err(i),
                }
                x = x0;
                continue;
            }
            topo -= altura + FOLGA_BLOCOS_MM;
            x = x0;
            altura = 0.0;
        }
    }
    Ok((res, folha + 1))
}

/// Menor escala redonda, maior que `escala_atual`, em que o desenho cabe numa folha do formato `f`
/// (E2). `tamanho_em(s)` dá o tamanho do desenho na escala `s`, medido de verdade (a cota e a letra
/// têm tamanho fixo em mm, não escalam). `None` se nenhuma cabe.
pub(crate) fn escala_que_cabe(
    escala_atual: f64,
    f: FormatoFolha,
    tamanho_em: impl Fn(f64) -> Option<P2>,
) -> Option<f64> {
    let [x0, y0, x1, y1] = area(f);
    ESCALAS_REDONDAS
        .iter()
        .copied()
        .filter(|s| *s > escala_atual)
        .find(|s| {
            tamanho_em(*s).is_some_and(|t| t[0] <= x1 - x0 + FOLHA_MM && t[1] <= y1 - y0 + FOLHA_MM)
        })
}

/// Avisos da escala (E3): menor que 1:100, ou 1:100 sozinha.
pub(crate) fn avisos_da_escala(escala: f64) -> Vec<String> {
    let mut v = Vec::new();
    if escala > 100.0 * (1.0 + FOLGA_RELATIVA_AVISO) {
        v.push(format!(
            "escala 1:{escala:.0}: a NBR 7191 recomenda 1:50 e aceita 1:100; confira se o desenho se lê"
        ));
    } else if (escala - 100.0).abs() <= 100.0 * FOLGA_RELATIVA_AVISO {
        v.push("escala 1:100: confira a clareza das cotas".to_string());
    }
    v
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn area_do_a1_e_do_a3() {
        assert_eq!(area(FormatoFolha::A1), [28.0, 48.0, 828.0, 581.0]);
        assert_eq!(area(FormatoFolha::A3), [28.0, 48.0, 407.0, 284.0]);
    }

    #[test]
    fn altura_util_do_a1_e_do_a3() {
        // conta: A1 tem 581 − 48 = 533 mm; A3 tem 284 − 48 = 236 mm (área menos 3 mm por lado)
        assert_eq!(altura_util(FormatoFolha::A1), 533.0);
        assert_eq!(altura_util(FormatoFolha::A3), 236.0);
    }

    #[test]
    fn bloco_no_limite_da_area_cabe() {
        // conta: a área do A1 tem 828 − 28 = 800 de largura e 581 − 48 = 533 de altura; o bloco desse
        // tamanho cabe numa folha, no canto de baixo (28, 48)
        assert_eq!(
            encaixar(&[[800.0, 533.0]], FormatoFolha::A1, None, 1),
            Ok((vec![(0, [28.0, 48.0])], 1))
        );
        assert_eq!(
            encaixar(&[[800.5, 10.0]], FormatoFolha::A1, None, 1),
            Err(0)
        );
        assert_eq!(
            encaixar(&[[10.0, 533.5]], FormatoFolha::A1, None, 1),
            Err(0)
        );
    }

    #[test]
    fn segunda_folha_quando_a_primeira_esta_cheia() {
        // dois blocos de 500 mm por 533 mm: lado a lado não cabem (500 + 8 + 500 > 800), e a
        // prateleira de baixo não tem altura; o segundo vai para a folha 2
        let dois = [[500.0, 533.0], [500.0, 533.0]];
        assert_eq!(
            encaixar(&dois, FormatoFolha::A1, None, 2),
            Ok((vec![(0, [28.0, 48.0]), (1, [28.0, 48.0])], 2))
        );
        // com uma folha só, o segundo bloco é o que não cabe
        assert_eq!(encaixar(&dois, FormatoFolha::A1, None, 1), Err(1));
    }

    #[test]
    fn prateleira_nova_quando_nao_cabe_na_largura() {
        // dois blocos de 500 mm num A1 (largura útil 800): o segundo vai para a prateleira de baixo
        match encaixar(&[[500.0, 100.0], [500.0, 100.0]], FormatoFolha::A1, None, 1) {
            Ok((pos, folhas)) => {
                assert_eq!(folhas, 1);
                assert_eq!(
                    pos.get(1).map(|p| p.1),
                    Some([28.0, 581.0 - 100.0 - FOLGA_BLOCOS_MM - 100.0])
                );
            }
            Err(i) => panic_bloco(i),
        }
    }

    #[test]
    fn escala_que_cabe_do_bloco_de_100_m() {
        // 100 m = 1000 mm de papel a 1:100; a 1:200 são 500 mm (cabe, sugere 200)
        assert_eq!(
            escala_que_cabe(100.0, FormatoFolha::A1, prop([1000.0, 10.0], 100.0)),
            Some(200.0)
        );
        // 200 m = 2000 mm a 1:100: a 1:200 são 1000 mm (não cabe em 800); a 1:250 são 800 (cabe)
        assert_eq!(
            escala_que_cabe(100.0, FormatoFolha::A1, prop([2000.0, 10.0], 100.0)),
            Some(250.0)
        );
    }

    #[test]
    fn escala_que_cabe_na_altura_e_sem_caber() {
        // 10 mm × 2000 mm a 1:100 são 200 m de altura; a 1:200 são 1000 mm (não cabe em 533), a 1:250
        // são 800 (não), a 1:500 são 400 (cabe)
        assert_eq!(
            escala_que_cabe(100.0, FormatoFolha::A1, prop([10.0, 2000.0], 100.0)),
            Some(500.0)
        );
        // 10 m de largura a 1:100 viram 10 000 mm a 1:1000 (não cabe em 800): nenhuma escala serve
        assert_eq!(
            escala_que_cabe(100.0, FormatoFolha::A1, prop([100000.0, 10.0], 100.0)),
            None
        );
    }

    #[test]
    fn prateleira_desce_quando_nao_cabe_ao_lado_da_coluna() {
        // A1, coluna de 400 mm: fim em 581 − 400 = 181; a faixa da coluna começa em 828 − 95 = 733.
        // Bloco de 750 mm não cabe ao lado (28 + 750 > 733 − 8); a prateleira desce para
        // 181 − 8 − 0,001 = 172,999, e lá cabe na largura inteira: y = 172,999 − 50 = 122,999.
        match encaixar(&[[750.0, 50.0]], FormatoFolha::A1, Some(400.0), 1) {
            Ok((pos, folhas)) => {
                assert_eq!(folhas, 1);
                let (folha, canto) = pos[0];
                assert_eq!(folha, 0);
                assert!((canto[0] - 28.0).abs() <= 1e-9);
                assert!((canto[1] - 122.999).abs() <= 1e-9, "y {}", canto[1]);
            }
            Err(i) => panic_bloco(i),
        }
    }

    /// Tamanho de um desenho de `t` mm na escala `e`, medido em outra escala `s` (proporcional).
    fn prop(t: P2, e: f64) -> impl Fn(f64) -> Option<P2> {
        move |s| Some([t[0] * e / s, t[1] * e / s])
    }

    #[test]
    fn escala_que_cabe_so_olha_escalas_maiores_e_o_formato() {
        // bloco de 900 mm × 300 mm a 1:100: a 1:200 tem 450 mm (cabe na A1, não na A3, de largura útil
        // menor que 450 mm); a 1:250 tem 360 mm (cabe na A3)
        let medir = |s: f64| Some([900.0 * 100.0 / s, 300.0 * 100.0 / s]);
        assert_eq!(escala_que_cabe(100.0, FormatoFolha::A1, medir), Some(200.0));
        assert_eq!(escala_que_cabe(100.0, FormatoFolha::A3, medir), Some(250.0));
        // nunca sugere a escala atual nem uma menor: só as maiores
        assert_eq!(escala_que_cabe(200.0, FormatoFolha::A1, medir), Some(250.0));
        // o tamanho que não se mede (None) não serve
        assert_eq!(escala_que_cabe(100.0, FormatoFolha::A1, |_| None), None);
    }

    #[test]
    fn escala_sugerida_pode_ser_a_de_50() {
        // a escala de 50 é candidata quando a tentada é menor que 50 (E2)
        let medir = |s: f64| Some([100.0 * 20.0 / s, 10.0 * 20.0 / s]);
        assert_eq!(escala_que_cabe(20.0, FormatoFolha::A1, medir), Some(50.0));
    }

    #[test]
    fn encaixe_coluna_topo_em_fim_menos_8() {
        // A1 (topo y1 = 581). Coluna de 400 mm: fim em 181, a coluna ocupa x 28..38 e a prateleira
        // seguinte começa em x 46 (coluna + 8 mm). Abaixo da coluna, a prateleira tem topo em
        // 581 − (400 + 8) = 173 = fim − 8, e começa de novo em x = 28: o bloco de 697,5 vai até 725,5
        // (limite 733 − 8 = 725 só vale para topo acima de fim − 8, e aqui o topo é igual a fim − 8).
        let um = encaixar(
            &[[10.0, 400.0], [697.5, 10.0]],
            FormatoFolha::A1,
            Some(400.0),
            1,
        );
        assert_eq!(um, Ok((vec![(0, [28.0, 181.0]), (0, [28.0, 163.0])], 1)));
    }

    #[test]
    fn encaixe_bloco_de_697_cabe_ao_lado_da_coluna_e_697_5_nao() {
        // A1, coluna de 400 mm: o limite da prateleira ao lado é 733 − 8 = 725; 28 + 697 = 725 cabe
        assert_eq!(
            encaixar(&[[697.0, 50.0]], FormatoFolha::A1, Some(400.0), 1),
            Ok((vec![(0, [28.0, 531.0])], 1))
        );
        // 697,5 passa de 725: a prateleira desce para 8 mm abaixo da coluna (172,999 − 50 = 122,999)
        match encaixar(&[[697.5, 50.0]], FormatoFolha::A1, Some(400.0), 1) {
            Ok((pos, _)) => {
                let (_, canto) = pos[0];
                assert!((canto[0] - 28.0).abs() <= 1e-9);
                assert!((canto[1] - 122.999).abs() <= 1e-9, "y {}", canto[1]);
            }
            Err(i) => panic_bloco(i),
        }
    }

    #[cfg(test)]
    fn panic_bloco(i: usize) {
        assert!(i == usize::MAX, "bloco {i} não coube");
    }

    #[test]
    fn avisos_de_escala() {
        assert_eq!(avisos_da_escala(50.0), Vec::<String>::new());
        assert_eq!(
            avisos_da_escala(100.0),
            vec!["escala 1:100: confira a clareza das cotas".to_string()]
        );
        assert_eq!(avisos_da_escala(200.0).len(), 1);
    }

    #[test]
    fn escala_de_50_nao_tem_aviso() {
        // conta: 1:50 é menor que 1:100 e não é 1:100: nenhum aviso (E3)
        assert!(avisos_da_escala(50.0).is_empty());
        assert_eq!(avisos_da_escala(100.0).len(), 1);
        assert_eq!(avisos_da_escala(200.0).len(), 1);
        // 1:100,5 já é mais que 1:100 (a folga é relativa, de 1e-9): aviso de escala maior
        assert_eq!(avisos_da_escala(100.5).len(), 1);
    }

    #[test]
    fn escala_que_cabe_na_fronteira_exata_e_fora_dela() {
        use civil_base::tol::FOLHA_MM;
        let f = FormatoFolha::A3;
        let [x0, y0, x1, y1] = area(f);
        // Exato: a folga de FOLHA_MM entra na conta da largura e da altura.
        assert_eq!(
            escala_que_cabe(50.0, f, |_| Some([x1 - x0 + FOLHA_MM, 1.0])),
            Some(100.0)
        );
        assert_eq!(
            escala_que_cabe(50.0, f, |_| Some([1.0, y1 - y0 + FOLHA_MM])),
            Some(100.0)
        );
        // Meio milímetro a mais: nenhuma cabe, em nenhum dos eixos.
        assert_eq!(
            escala_que_cabe(50.0, f, |_| Some([x1 - x0 + FOLHA_MM + 0.5, 1.0])),
            None
        );
        assert_eq!(
            escala_que_cabe(50.0, f, |_| Some([1.0, y1 - y0 + FOLHA_MM + 0.5])),
            None
        );
    }

    #[test]
    fn avisos_da_escala_no_limite_exato_nao_da_o_aviso_de_escala_maior() {
        use civil_base::tol::FOLGA_RELATIVA_AVISO;
        // Exatamente em 1:100 · (1 + folga) não é "maior que" o limite: o aviso de escala maior não sai.
        let limite = 100.0 * (1.0 + FOLGA_RELATIVA_AVISO);
        let v = avisos_da_escala(limite);
        assert!(!v.iter().any(|m| m.contains("recomenda 1:50")), "{v:?}");
    }
}

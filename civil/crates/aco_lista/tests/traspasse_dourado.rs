//! Arquivos dourados do traspasse (normas, Parte 2A): a conta do comprimento básico e do traspasse
//! (`dourado_da_conta`), e as 16 seções de emenda com as duas passadas (`secao_16_casos`).
//!
//! `tests/dados/traspasse_dourado.txt` é cópia sem edição de `prototipo/dourado.txt`, gerado por
//! `prototipo/traspasse.py`. Linhas `L` (traspasse exato e cm inteiro), `A` (aderência), `B`
//! (comprimento básico) e `M` (proporção na seção). `tests/dados/secao_casos.txt` é cópia de
//! `prototipo/secao.txt`, e os 16 casos do `secao.py` estão aqui na mesma ordem.
//!
//! Tolerâncias: valores da conta com `tol::igual_relativa_teste`; cm inteiro, aderência e
//! proporção exatos; a seção é exata.
//!
//! Arquivo de teste de integração: `expect` e índice aqui são asserções.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use aco_catalogo::{Aco, Bitola};
use aco_lista::encosto::RegraDistribuicao;
use aco_lista::malha::{BarrasDaDirecao, DobraDaPonta, Emenda, PedidoDirecao, barras_da_direcao};
use aco_lista::traspasse::{
    Aderencia, ErroTraspasse, Proporcao, aderencia, cm_inteiro, comprimento_basico_cm, proporcao,
    traspasse_exato_cm,
};
use civil_base::{Ponto2, Vetor2, tol};

const DOURADO: &str = include_str!("dados/traspasse_dourado.txt");
const SECAO: &str = include_str!("dados/secao_casos.txt");

const L_ESPERADAS: usize = 1320;
const L_SEM_EMENDA: usize = 120;
const A_ESPERADAS: usize = 522;
const B_ESPERADAS: usize = 220;
const M_ESPERADAS: usize = 147;
const SECAO_CASOS: usize = 16;

fn num(texto: &str) -> f64 {
    texto.parse().expect("número do dourado")
}

fn aco_de(texto: &str) -> Aco {
    match texto {
        "CA50" => Aco::CA50,
        "CA60" => Aco::CA60,
        outro => panic!("aço desconhecido: {outro}"),
    }
}

fn bitola_de(mm: f64) -> Bitola {
    const TODAS: [Bitola; 11] = [
        Bitola::D5,
        Bitola::D6_3,
        Bitola::D8,
        Bitola::D10,
        Bitola::D12_5,
        Bitola::D16,
        Bitola::D20,
        Bitola::D22,
        Bitola::D25,
        Bitola::D32,
        Bitola::D40,
    ];
    TODAS
        .iter()
        .copied()
        .find(|b| (b.diametro_mm() - mm).abs() <= 1e-9)
        .expect("bitola do dourado")
}

fn aderencia_de(boa: &str) -> Aderencia {
    if boa == "1" {
        Aderencia::Boa
    } else {
        Aderencia::Ma
    }
}

fn proporcao_de(metade: &str) -> Proporcao {
    if metade == "1" {
        Proporcao::AteMetade
    } else {
        Proporcao::AcimaDeMetade
    }
}

#[test]
fn dourado_da_conta() {
    let (mut nl, mut nl_sem, mut na, mut nb, mut nm) = (0usize, 0usize, 0usize, 0usize, 0usize);
    for linha in DOURADO.lines() {
        let c: Vec<&str> = linha.split_whitespace().collect();
        match c.first().copied() {
            Some("L") => {
                nl += 1;
                let aco = aco_de(c[1]);
                let bitola = bitola_de(num(c[2]));
                let fck = num(c[3]);
                let ader = aderencia_de(c[4]);
                let prop = proporcao_de(c[5]);
                match traspasse_exato_cm(aco, bitola, fck, ader, prop) {
                    Ok(exato) => {
                        assert!(
                            tol::igual_relativa_teste(exato, num(c[6])),
                            "L {linha}: exato {exato} != {}",
                            c[6]
                        );
                        assert_eq!(cm_inteiro(exato), num(c[7]), "L {linha}: cm inteiro");
                    }
                    Err(ErroTraspasse::BitolaSemTraspasse) => {
                        nl_sem += 1;
                        assert_eq!(c[6], "-", "L {linha}: deveria ser sem traspasse");
                        assert_eq!(c[7], "-", "L {linha}: deveria ser sem traspasse");
                    }
                    Err(outro) => panic!("L {linha}: erro inesperado {outro:?}"),
                }
            }
            Some("A") => {
                na += 1;
                let saida = aderencia(num(c[1]), num(c[2]), num(c[3]));
                assert_eq!(saida, aderencia_de(c[4]), "A {linha}");
            }
            Some("B") => {
                nb += 1;
                let aco = aco_de(c[1]);
                let bitola = bitola_de(num(c[2]));
                let fck = num(c[3]);
                let ader = aderencia_de(c[4]);
                let lb = comprimento_basico_cm(aco, bitola, fck, ader)
                    .unwrap_or_else(|e| panic!("B {linha}: {e}"));
                assert!(
                    tol::igual_relativa_teste(lb, num(c[5])),
                    "B {linha}: lb {lb} != {}",
                    c[5]
                );
            }
            Some("M") => {
                nm += 1;
                let saida = proporcao(num(c[1]) as u32, num(c[2]) as u32);
                assert_eq!(saida, proporcao_de(c[3]), "M {linha}");
            }
            _ => {}
        }
    }
    assert_eq!(nl, L_ESPERADAS, "linhas L");
    assert_eq!(nl_sem, L_SEM_EMENDA, "linhas L sem traspasse");
    assert_eq!(na, A_ESPERADAS, "linhas A");
    assert_eq!(nb, B_ESPERADAS, "linhas B");
    assert_eq!(nm, M_ESPERADAS, "linhas M");
}

fn ret(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Ponto2> {
    vec![
        Ponto2::novo(x0, y0),
        Ponto2::novo(x1, y0),
        Ponto2::novo(x1, y1),
        Ponto2::novo(x0, y1),
    ]
}

/// Laje em L com braço de `b` cm (a tabela da seção usa 45 e 75).
fn ele(b: f64) -> Vec<Ponto2> {
    [
        (0.0, 0.0),
        (1500.0, 0.0),
        (1500.0, b),
        (500.0, b),
        (500.0, 300.0),
        (0.0, 300.0),
    ]
    .iter()
    .map(|&(x, y)| Ponto2::novo(x, y))
    .collect()
}

/// O mesmo contorno deslocado para as coordenadas UTM dos casos (65 012 345,6; 712 345 678,9 cm).
fn utm(pontos: Vec<Ponto2>) -> Vec<Ponto2> {
    pontos
        .into_iter()
        .map(|p| Ponto2::novo(p.x + 65_012_345.6, p.y + 712_345_678.9))
        .collect()
}

/// Um caso de `secao.py` (`CASOS`): contorno, aberturas, Ø em mm, espaçamento, fck, boa aderência,
/// alternadas. Cobrimento 3 cm, comprimento mínimo 30 cm, sem dobra, direção x, CA-50.
struct Caso {
    nome: &'static str,
    contorno: Vec<Ponto2>,
    furos: Vec<Vec<Ponto2>>,
    diametro_mm: f64,
    espacamento_cm: f64,
    fck_mpa: f64,
    boa: bool,
    alterna: bool,
}

fn casos() -> Vec<Caso> {
    let c = |nome, contorno, furos, diametro_mm, espacamento_cm, fck_mpa, boa, alterna| Caso {
        nome,
        contorno,
        furos,
        diametro_mm,
        espacamento_cm,
        fck_mpa,
        boa,
        alterna,
    };
    vec![
        c(
            "S01",
            ret(0.0, 0.0, 1500.0, 400.0),
            vec![],
            10.0,
            15.0,
            25.0,
            true,
            true,
        ),
        c(
            "S02",
            ret(0.0, 0.0, 1500.0, 400.0),
            vec![],
            10.0,
            15.0,
            25.0,
            true,
            false,
        ),
        c(
            "S03",
            ret(0.0, 0.0, 1500.0, 155.0),
            vec![],
            10.0,
            15.0,
            25.0,
            true,
            true,
        ),
        c(
            "S04",
            ret(0.0, 0.0, 1500.0, 125.0),
            vec![],
            10.0,
            15.0,
            25.0,
            true,
            true,
        ),
        c(
            "S05",
            ret(0.0, 0.0, 1500.0, 36.0),
            vec![],
            10.0,
            15.0,
            25.0,
            true,
            true,
        ),
        c("S06", ele(45.0), vec![], 10.0, 15.0, 25.0, true, true),
        c("S07", ele(75.0), vec![], 10.0, 15.0, 25.0, true, true),
        c(
            "S08",
            ret(0.0, 0.0, 1500.0, 300.0),
            vec![ret(200.0, 75.0, 1300.0, 225.0)],
            10.0,
            15.0,
            25.0,
            true,
            true,
        ),
        c(
            "S08b",
            ret(0.0, 0.0, 1500.0, 300.0),
            vec![ret(200.0, 80.0, 1300.0, 230.0)],
            10.0,
            15.0,
            25.0,
            true,
            true,
        ),
        c(
            "S09",
            ret(0.0, 0.0, 2306.0, 400.0),
            vec![],
            10.0,
            15.0,
            25.0,
            true,
            true,
        ),
        c(
            "S10",
            ret(0.0, 0.0, 2206.0, 400.0),
            vec![],
            10.0,
            15.0,
            25.0,
            true,
            true,
        ),
        c(
            "S11",
            ret(0.0, 0.0, 2256.0, 400.0),
            vec![],
            10.0,
            15.0,
            25.0,
            false,
            true,
        ),
        c(
            "S12",
            ret(0.0, 0.0, 3006.0, 400.0),
            vec![],
            25.0,
            20.0,
            25.0,
            true,
            true,
        ),
        c(
            "S13",
            vec![
                Ponto2::novo(0.0, 0.0),
                Ponto2::novo(2400.0, 0.0),
                Ponto2::novo(1500.0, 400.0),
                Ponto2::novo(0.0, 400.0),
            ],
            vec![],
            12.5,
            15.0,
            30.0,
            true,
            true,
        ),
        c(
            "S14",
            ret(0.0, 0.0, 900.0, 400.0),
            vec![],
            10.0,
            15.0,
            25.0,
            true,
            true,
        ),
        c("S15", utm(ele(45.0)), vec![], 10.0, 15.0, 25.0, true, true),
    ]
}

/// Uma passada: traspasse calculado com α de 1,8 (`metade`) ou 2,0, e a barra armada com ele.
fn passada(caso: &Caso, metade: bool) -> (f64, BarrasDaDirecao) {
    let ader = if caso.boa {
        Aderencia::Boa
    } else {
        Aderencia::Ma
    };
    let prop = if metade {
        Proporcao::AteMetade
    } else {
        Proporcao::AcimaDeMetade
    };
    let bitola = bitola_de(caso.diametro_mm);
    let exato =
        traspasse_exato_cm(Aco::CA50, bitola, caso.fck_mpa, ader, prop).expect("traspasse do caso");
    let t = cm_inteiro(exato);
    let pedido = PedidoDirecao {
        direcao: Vetor2::novo(1.0, 0.0),
        cobrimento_cm: 3.0,
        diametro_cm: bitola.diametro_cm(),
        regra: RegraDistribuicao::Espacamento(caso.espacamento_cm),
        comprimento_minimo_cm: 30.0,
        dobra_borda: DobraDaPonta::default(),
        dobra_abertura: DobraDaPonta::default(),
        emenda: Some(Emenda {
            traspasse_cm: t,
            alternada: caso.alterna,
        }),
    };
    let r = barras_da_direcao(&caso.contorno, &caso.furos, &pedido).expect("barras do caso");
    (t, r)
}

/// As duas passadas do `secao.py`: a primeira com 1,8 (com alternadas) ou 2,0; se a seção tem mais
/// da metade, a segunda com 2,0. Sem barra longa não há emenda, e o traspasse usado é `None`.
fn duas_passadas(caso: &Caso) -> (Vec<f64>, Option<f64>, BarrasDaDirecao) {
    let primeira_metade = caso.alterna;
    let (t1, r1) = passada(caso, primeira_metade);
    if !r1.barra_longa {
        return (vec![t1], None, r1);
    }
    if !r1.mais_da_metade_na_secao || !primeira_metade {
        return (vec![t1], Some(t1), r1);
    }
    let (t2, r2) = passada(caso, false);
    (vec![t1, t2], Some(t2), r2)
}

/// Lê uma lista `[68, 76]` do arquivo de seções.
fn lista(texto: &str) -> Vec<f64> {
    texto
        .trim_matches(|c| c == '[' || c == ']')
        .split(',')
        .filter(|s| !s.trim().is_empty())
        .map(|s| num(s.trim()))
        .collect()
}

#[test]
fn secao_16_casos() {
    let linhas: Vec<&str> = SECAO
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .collect();
    assert_eq!(linhas.len(), SECAO_CASOS, "linhas de caso do secao.txt");
    let todos = casos();
    assert_eq!(todos.len(), SECAO_CASOS, "casos do secao.py");
    for (caso, linha) in todos.iter().zip(linhas.iter()) {
        let c: Vec<&str> = linha.split('|').map(str::trim).collect();
        let nome = c[0].split_whitespace().next().expect("nome");
        assert_eq!(nome, caso.nome, "ordem dos casos");
        let (usa, t_usado, r) = duas_passadas(caso);
        let t_esperado = if c[1] == "None" {
            None
        } else {
            Some(num(c[1]))
        };
        match (t_usado, t_esperado) {
            (None, None) => {}
            (Some(a), Some(b)) => assert!(
                tol::igual_relativa_teste(a, b),
                "{}: traspasse usado {a} != {b}",
                caso.nome
            ),
            (a, b) => panic!("{}: traspasse usado {a:?} != {b:?}", caso.nome),
        }
        let passadas = lista(c[2]);
        assert_eq!(usa.len(), passadas.len(), "{}: passadas", caso.nome);
        for (a, b) in usa.iter().zip(passadas.iter()) {
            assert!(
                tol::igual_relativa_teste(*a, *b),
                "{}: passada {a} != {b}",
                caso.nome
            );
        }
        assert_eq!(r.linhas, num(c[3]) as u32, "{}: linhas", caso.nome);
        assert_eq!(r.emendas, num(c[4]) as u32, "{}: emendas", caso.nome);
        assert_eq!(
            r.emendas_coincidentes,
            num(c[5]) as u32,
            "{}: coincidentes",
            caso.nome
        );
        let mais_esperado = c[6] == "True";
        assert_eq!(
            r.mais_da_metade_na_secao, mais_esperado,
            "{}: mais da metade",
            caso.nome
        );
        assert_eq!(
            r.barra_longa,
            caso.nome != "S14",
            "{}: barra longa",
            caso.nome
        );
    }
}

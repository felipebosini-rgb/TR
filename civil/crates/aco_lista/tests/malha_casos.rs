//! Casos dourados da armadura de área (Parte 4A, rodada 4): D01–D48 (barras de uma direção, com
//! alinhamento, lados, extremos, emenda e dente no lado), P01 e P16 (medidos no protótipo),
//! X1–X9 (recusas), A1–A8 (armadura de área em 3D), as
//! propriedades da emenda (D23–D28, D31 e A7), a propriedade da borda em 200 retângulos girados,
//! um teste para cada linha da tabela T1 da revisão e as regras do briefing.
//!
//! `tests/dados/malha_casos.txt` é cópia sem edição de `prototipo/casos.txt`, a saída do protótipo
//! (`prototipo/casos.py`). As entradas das D e das A vêm de `prototipo/casos.py`, refeitas aqui.
//!
//! Tolerâncias: D, t0, w e passo ± 0,001 cm (UTM D17 ± 0,001); L exato na casa de 0,01 cm;
//! A: origem, x, y, cotas, desvios, n, passo e pontas da 1ª barra por `eixos_m` ± 1e-5 m ou ± 0,001
//! cm; corpo na espessura ± 1e-4 cm; cobrimento − 0,006 cm; emenda: sobreposição ± 0,02 cm.
//!
//! Arquivo de teste de integração: `expect`, índice e `float_cmp` aqui são asserções.
#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::float_cmp,
    clippy::panic,
    clippy::too_many_lines
)]

use std::f64::consts::{FRAC_PI_2, PI};

use aco_catalogo::formato::{self, Receita, UsoDobra};
use aco_lista::conjunto::ConjuntoModelado;
use aco_lista::encosto::{Distribuicao, RegraDistribuicao};
use aco_lista::malha::{
    BarrasDaDirecao, DirecaoMalha, DobraDaPonta, Emenda, ErroMalha, FacesDaMalha, MAX_BARRAS_MALHA,
    PedidoDirecao, PedidoMalha, PlanoMalha, PontaDaBarra, aberturas_fora, armar, barras_da_direcao,
    direcao_alinhada,
};
use aco_lista::{Aco, Bitola};
use civil_base::{Ponto2, Vetor2};

const CASOS: &str = include_str!("dados/malha_casos.txt");
const TOL_COTA: f64 = 1e-3;
const TOL_L: f64 = 5e-3;
const TOL_M: f64 = 1e-5;
const TOL_EMENDA: f64 = 0.02;
const BARRA_12_M: f64 = 1200.0;

// ---------- geometria dos casos (espelho de `prototipo/casos.py`) ----------

fn p(x: f64, y: f64) -> Ponto2 {
    Ponto2::novo(x, y)
}

fn ret(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Ponto2> {
    vec![p(x0, y0), p(x1, y0), p(x1, y1), p(x0, y1)]
}

fn circ(x: f64, y: f64, r: f64, m: u32) -> Vec<Ponto2> {
    let m_f = f64::from(m);
    let fator = r / (PI / m_f).cos();
    (0..m)
        .map(|i| {
            let t = 2.0 * PI * (f64::from(i) + 0.5) / m_f;
            p(x + fator * t.cos(), y + fator * t.sin())
        })
        .collect()
}

fn lamina() -> Vec<Ponto2> {
    ret(0.0, 0.0, 600.0, 400.0)
}

fn lsh() -> Vec<Ponto2> {
    vec![
        p(0.0, 0.0),
        p(600.0, 0.0),
        p(600.0, 200.0),
        p(250.0, 200.0),
        p(250.0, 500.0),
        p(0.0, 500.0),
    ]
}

fn trapezio() -> Vec<Ponto2> {
    vec![p(0.0, 0.0), p(600.0, 0.0), p(400.0, 300.0), p(0.0, 300.0)]
}

fn utm(pontos: &[Ponto2]) -> Vec<Ponto2> {
    pontos
        .iter()
        .map(|q| p(q.x + 65_012_345.6, q.y + 712_345_678.9))
        .collect()
}

fn rot(pontos: &[Ponto2], a: f64) -> Vec<Ponto2> {
    pontos
        .iter()
        .map(|q| p(q.x * a.cos() - q.y * a.sin(), q.x * a.sin() + q.y * a.cos()))
        .collect()
}

/// Direção em graus como o `casos.py`: 0 e 90 exatos, o resto por cosseno e seno.
fn dir_de(graus: f64) -> Vetor2 {
    if graus == 0.0 {
        return Vetor2::novo(1.0, 0.0);
    }
    if graus == 90.0 {
        return Vetor2::novo(0.0, 1.0);
    }
    let a = graus.to_radians();
    Vetor2::novo(a.cos(), a.sin())
}

fn esp(e: f64) -> RegraDistribuicao {
    RegraDistribuicao::Espacamento(e)
}

/// Pedido de uma direção como o `casos.py`: cobrimento 5, comprimento mínimo 30, sem dobra e sem
/// emenda.
fn pd(direcao: Vetor2, diam: f64, regra: RegraDistribuicao) -> PedidoDirecao {
    PedidoDirecao {
        direcao,
        cobrimento_cm: 5.0,
        diametro_cm: diam,
        regra,
        comprimento_minimo_cm: 30.0,
        dobra_borda: DobraDaPonta::default(),
        dobra_abertura: DobraDaPonta::default(),
        emenda: None,
    }
}

fn com_emenda(mut pedido: PedidoDirecao, traspasse: f64, alternada: bool) -> PedidoDirecao {
    pedido.emenda = Some(Emenda {
        traspasse_cm: traspasse,
        alternada,
    });
    pedido
}

/// Caso D do `casos.py`: contorno, aberturas e pedido (a direção alinhada já resolvida).
fn caso_d(nome: &str) -> (Vec<Ponto2>, Vec<Vec<Ponto2>>, PedidoDirecao) {
    let furo_1 = ret(200.0, 120.0, 320.0, 250.0);
    match nome {
        "D01" => (lamina(), vec![], pd(dir_de(0.0), 1.0, esp(15.0))),
        "D02" => (lamina(), vec![], pd(dir_de(90.0), 1.0, esp(15.0))),
        "D03" => {
            let mut c = lamina();
            c.reverse();
            (c, vec![], pd(dir_de(0.0), 1.0, esp(15.0)))
        }
        "D04" => (lamina(), vec![furo_1], pd(dir_de(0.0), 1.0, esp(15.0))),
        "D05" => (lamina(), vec![furo_1], pd(dir_de(90.0), 1.0, esp(15.0))),
        "D06" => (
            lamina(),
            vec![ret(200.0, -20.0, 320.0, 100.0)],
            pd(dir_de(0.0), 1.0, esp(15.0)),
        ),
        "D07" => (
            lamina(),
            vec![furo_1, ret(280.0, 200.0, 400.0, 300.0)],
            pd(dir_de(0.0), 1.0, esp(15.0)),
        ),
        "D08" => (lsh(), vec![], pd(dir_de(0.0), 1.0, esp(15.0))),
        "D09" => (lsh(), vec![], pd(dir_de(90.0), 1.0, esp(15.0))),
        "D10" => (trapezio(), vec![], pd(dir_de(0.0), 1.25, esp(20.0))),
        "D11" => (trapezio(), vec![], pd(dir_de(90.0), 1.25, esp(20.0))),
        "D12" => (lamina(), vec![], pd(dir_de(30.0), 1.6, esp(20.0))),
        "D13" => (
            lamina(),
            vec![circ(300.0, 200.0, 40.0, 36)],
            pd(dir_de(0.0), 1.0, esp(15.0)),
        ),
        "D14" => (
            lamina(),
            vec![vec![p(200.0, 200.0), p(400.0, 190.0), p(400.0, 210.0)]],
            pd(dir_de(90.0), 1.0, esp(15.0)),
        ),
        "D15" => (
            lamina(),
            vec![],
            pd(dir_de(0.0), 1.0, RegraDistribuicao::Quantidade(11)),
        ),
        "D16" => (
            rot(&lamina(), 25f64.to_radians()),
            vec![],
            pd(dir_de(25.0), 1.0, esp(15.0)),
        ),
        "D17" => (
            utm(&lamina()),
            vec![utm(&furo_1)],
            pd(dir_de(0.0), 1.0, esp(15.0)),
        ),
        "D18" => {
            let c = rot(&lamina(), 0.01f64.to_radians());
            let dir = direcao_alinhada(&c, Some(dir_de(0.0))).expect("D18");
            (c, vec![], pd(dir, 1.0, esp(15.0)))
        }
        "D19" => (
            rot(&lamina(), 0.01f64.to_radians()),
            vec![],
            pd(dir_de(0.0), 1.0, esp(15.0)),
        ),
        "D20" => {
            let c = rot(&lamina(), 37.4182f64.to_radians());
            let dir = direcao_alinhada(&c, Some(dir_de(37.42))).expect("D20");
            (c, vec![], pd(dir, 1.0, esp(15.0)))
        }
        "D21" => {
            let c = ret(0.0, 0.0, 400.0, 600.0);
            let dir = direcao_alinhada(&c, None).expect("D21");
            (c, vec![], pd(dir, 1.0, esp(15.0)))
        }
        "D22" => {
            let c = ret(0.0, 0.0, 500.0, 500.0);
            let dir = direcao_alinhada(&c, None).expect("D22");
            (c, vec![], pd(dir, 1.0, esp(15.0)))
        }
        "D23" => (
            ret(0.0, 0.0, 2800.0, 100.0),
            vec![],
            com_emenda(pd(dir_de(0.0), 2.0, esp(15.0)), 60.0, true),
        ),
        "D24" => (
            ret(0.0, 0.0, 2800.0, 100.0),
            vec![],
            com_emenda(pd(dir_de(0.0), 2.0, esp(15.0)), 60.0, false),
        ),
        "D25" => (
            ret(0.0, 0.0, 2350.0, 100.0),
            vec![],
            com_emenda(pd(dir_de(0.0), 2.0, esp(15.0)), 60.0, true),
        ),
        "D26" => (
            ret(0.0, 0.0, 1270.0, 100.0),
            vec![],
            com_emenda(pd(dir_de(0.0), 2.0, esp(15.0)), 60.0, true),
        ),
        "D27" => {
            let mut pedido = com_emenda(pd(dir_de(0.0), 2.0, esp(15.0)), 80.0, true);
            pedido.dobra_borda = DobraDaPonta {
                acrescimo_cm: 30.0,
                ajuste_cm: 7.0,
            };
            (ret(0.0, 0.0, 4000.0, 100.0), vec![], pedido)
        }
        "D28" => (
            vec![
                p(0.0, 0.0),
                p(2000.0, 0.0),
                p(2000.0, 60.0),
                p(800.0, 60.0),
                p(800.0, 200.0),
                p(0.0, 200.0),
            ],
            vec![],
            com_emenda(pd(dir_de(0.0), 2.0, esp(15.0)), 60.0, true),
        ),
        "D29" => (
            ret(0.0, 0.0, 2800.0, 100.0),
            vec![],
            pd(dir_de(0.0), 2.0, esp(15.0)),
        ),
        "D30" => {
            let mut pedido = pd(dir_de(90.0), 1.25, esp(20.0));
            pedido.comprimento_minimo_cm = 0.0;
            (trapezio(), vec![], pedido)
        }
        "D31" => {
            let mut pedido = com_emenda(pd(dir_de(0.0), 2.0, esp(15.0)), 60.0, true);
            pedido.dobra_borda = DobraDaPonta {
                acrescimo_cm: 30.0,
                ajuste_cm: 7.0,
            };
            (ret(0.0, 0.0, 1190.0, 100.0), vec![], pedido)
        }
        "D32" => (
            vec![
                p(0.0, 0.0),
                p(600.0, 0.0),
                p(600.0, 399.99),
                p(300.0, 399.995),
                p(0.0, 400.0),
            ],
            vec![],
            pd(dir_de(0.0), 1.0, esp(15.0)),
        ),
        "D33" => (
            vec![
                p(0.0, 0.0),
                p(600.0, 0.0),
                p(600.0, 399.95),
                p(100.0, 400.0),
                p(0.0, 400.0),
            ],
            vec![],
            pd(dir_de(0.0), 1.0, esp(15.0)),
        ),
        "D34" => (
            vec![
                p(0.0, 0.0),
                p(300.0, 0.0),
                p(301.0, 0.001),
                p(600.0, 0.001),
                p(600.0, 400.0),
                p(0.0, 400.0),
            ],
            vec![],
            pd(dir_de(0.0), 1.0, esp(15.0)),
        ),
        "D35" => {
            let c = vec![
                p(0.0, 0.0),
                p(300.0, 0.0),
                p(600.0, 0.0),
                p(600.0, 400.0),
                p(300.0, 400.0),
                p(0.0, 400.0),
            ];
            let dir = direcao_alinhada(&c, None).expect("D35");
            (c, vec![], pd(dir, 1.0, esp(15.0)))
        }
        "D36" => {
            let c = vec![
                p(300.0, 0.0),
                p(600.0, 0.0),
                p(600.0, 400.0),
                p(300.0, 400.0),
                p(0.0, 400.0),
                p(0.0, 0.0),
            ];
            let dir = direcao_alinhada(&c, None).expect("D36");
            (c, vec![], pd(dir, 1.0, esp(15.0)))
        }
        "D37" => (
            vec![
                p(0.0, 0.0),
                p(300.0, 0.0),
                p(300.0, 5.0),
                p(600.0, 5.0),
                p(600.0, 400.0),
                p(0.0, 400.0),
            ],
            vec![],
            pd(dir_de(0.0), 1.0, esp(15.0)),
        ),
        "D38" => (
            circ(0.0, 0.0, 300.0, 1800),
            vec![],
            pd(dir_de(0.0), 1.0, esp(45.0)),
        ),
        "D39" => (
            vec![p(0.0, 0.0), p(2800.0, 0.0), p(3600.0, 400.0), p(0.0, 400.0)],
            vec![],
            com_emenda(pd(dir_de(0.0), 1.0, esp(15.0)), 60.0, true),
        ),
        "D40" => (
            vec![
                p(0.0, 0.0),
                p(2350.0, 0.0),
                p(2350.0, 20.0),
                p(1100.0, 20.0),
                p(1100.0, 400.0),
                p(0.0, 400.0),
            ],
            vec![],
            com_emenda(pd(dir_de(0.0), 1.0, esp(15.0)), 60.0, true),
        ),
        "D41" => (
            vec![
                p(0.0, 0.0),
                p(300.0, 0.0),
                p(300.01, 0.01),
                p(300.02, 0.0),
                p(600.0, 0.0),
                p(600.0, 400.0),
                p(0.0, 400.0),
            ],
            vec![],
            pd(dir_de(0.0), 1.0, esp(15.0)),
        ),
        "D42" => (
            vec![
                p(0.0, 0.0),
                p(299.0, 0.0),
                p(300.0, 0.1),
                p(301.0, 0.0),
                p(600.0, 0.0),
                p(600.0, 400.0),
                p(0.0, 400.0),
            ],
            vec![],
            pd(dir_de(0.0), 1.0, esp(15.0)),
        ),
        "D43" => (
            vec![
                p(0.0, 0.0),
                p(600.0, 0.0),
                p(600.0, 199.0),
                p(599.9, 200.0),
                p(600.0, 201.0),
                p(600.0, 400.0),
                p(0.0, 400.0),
            ],
            vec![],
            pd(dir_de(90.0), 1.0, esp(15.0)),
        ),
        "D44" => (
            vec![
                p(0.0, 0.4),
                p(300.0, 0.2),
                p(600.0, 0.0),
                p(600.0, 400.0),
                p(0.0, 400.0),
            ],
            vec![],
            pd(dir_de(0.0), 1.0, esp(15.0)),
        ),
        "D45" => (
            vec![
                p(0.0, 0.0),
                p(600.0, 0.0),
                p(600.0, 399.6),
                p(300.0, 399.8),
                p(0.0, 400.0),
            ],
            vec![],
            pd(dir_de(0.0), 1.0, esp(15.0)),
        ),
        "D46" => (
            vec![p(0.0, 0.0), p(2000.0, 0.0), p(2000.0, 402.5), p(0.0, 400.0)],
            vec![],
            pd(dir_de(0.0), 1.0, esp(15.0)),
        ),
        "D47" => (
            vec![p(0.0, 0.0), p(3000.0, 0.0), p(3000.0, 30.0), p(0.0, 34.0)],
            vec![],
            pd(dir_de(0.0), 1.0, esp(15.0)),
        ),
        "D48" => (
            ret(0.0, 0.0, 5250.0, 100.0),
            vec![ret(2350.0, -10.0, 2450.0, 110.0)],
            com_emenda(pd(dir_de(0.0), 1.0, esp(15.0)), 60.0, true),
        ),
        outro => panic!("caso D {outro} desconhecido"),
    }
}

// ---------- saída do protótipo (`casos.txt`) ----------

/// Grupo de uma D no `casos.txt`: linha, n, w, t0, L, pontas e salto.
#[derive(Debug)]
struct GrupoD {
    prim: u32,
    n: u32,
    w: f64,
    t0: f64,
    l: f64,
    p0: PontaDaBarra,
    p1: PontaDaBarra,
    salto: u32,
}

/// Bloco de uma D no `casos.txt`: cabeçalho e grupos.
#[derive(Debug)]
struct BlocoD {
    nome: String,
    linhas: u32,
    passo: f64,
    conjuntos: usize,
    barras: u32,
    curtos: u32,
    soma_l: f64,
    vazias: u32,
    emendas: u32,
    coincidentes: u32,
    grupos: Vec<GrupoD>,
}

fn campo_apos<'a>(texto: &'a str, chave: &str) -> &'a str {
    let resto = texto.split(chave).nth(1).expect("chave no cabeçalho");
    resto.split_whitespace().next().expect("valor")
}

fn ponta_do_texto(t: &str) -> PontaDaBarra {
    match t {
        "B" => PontaDaBarra::Borda,
        "A" => PontaDaBarra::Abertura,
        "E" => PontaDaBarra::Emenda,
        outro => panic!("ponta {outro}"),
    }
}

fn blocos_d() -> Vec<BlocoD> {
    let mut saida: Vec<BlocoD> = Vec::new();
    let mut em_d = false;
    for linha in CASOS.lines() {
        if linha.starts_with('#') || linha.starts_with('A') || linha.starts_with('X') {
            em_d = false;
        }
        if linha.starts_with('D') && linha.contains(": n=") {
            em_d = true;
            let partes: Vec<&str> = linha.split(" | ").collect();
            let nome = partes[0].split(':').next().expect("nome");
            let numeros: Vec<f64> = partes[1]
                .split_whitespace()
                .map(|t| t.parse::<f64>().expect("número do cabeçalho"))
                .collect();
            let extras: Vec<f64> = partes[2]
                .split_whitespace()
                .map(|t| t.parse::<f64>().expect("número do cabeçalho"))
                .collect();
            saida.push(BlocoD {
                nome: nome.split_whitespace().next().expect("código").to_owned(),
                linhas: campo_apos(linha, "n=").parse().expect("n"),
                passo: campo_apos(linha, "passo=").parse().expect("passo"),
                conjuntos: numeros[0] as usize,
                barras: numeros[1] as u32,
                curtos: numeros[2] as u32,
                soma_l: numeros[3],
                vazias: extras[0] as u32,
                emendas: extras[1] as u32,
                coincidentes: extras[2] as u32,
                grupos: Vec::new(),
            });
        } else if em_d && linha.starts_with("    ") {
            let c: Vec<&str> = linha.split_whitespace().collect();
            if let Some(bloco) = saida.last_mut() {
                bloco.grupos.push(GrupoD {
                    prim: c[0].parse().expect("prim"),
                    n: c[1].parse().expect("n"),
                    w: c[2].parse().expect("w"),
                    t0: c[3].parse().expect("t0"),
                    l: c[4].parse().expect("L"),
                    p0: ponta_do_texto(c[5]),
                    p1: ponta_do_texto(c[6]),
                    salto: c[7].parse().expect("salto"),
                });
            }
        }
    }
    saida
}

fn bloco_de<'a>(blocos: &'a [BlocoD], nome: &str) -> &'a BlocoD {
    blocos
        .iter()
        .find(|b| b.nome == nome)
        .unwrap_or_else(|| panic!("sem bloco {nome}"))
}

/// Confere uma D inteira com o bloco do protótipo: cabeçalho, grupos e pontas.
fn confere_d(nome: &str) {
    let (contorno, aberturas, pedido) = caso_d(nome);
    let blocos = blocos_d();
    let esperado = bloco_de(&blocos, nome);
    assert_eq!(
        esperado.grupos.len(),
        esperado.conjuntos,
        "{nome}: grupos lidos do protótipo"
    );
    let r = barras_da_direcao(&contorno, &aberturas, &pedido)
        .unwrap_or_else(|e| panic!("{nome}: {e:?}"));
    assert_eq!(r.linhas, esperado.linhas, "{nome}: linhas");
    assert!(
        (r.passo_cm - esperado.passo).abs() <= TOL_COTA,
        "{nome}: passo {} != {}",
        r.passo_cm,
        esperado.passo
    );
    assert_eq!(r.grupos.len(), esperado.conjuntos, "{nome}: grupos");
    assert_eq!(r.curtos, esperado.curtos, "{nome}: curtos");
    assert_eq!(r.linhas_vazias, esperado.vazias, "{nome}: linhas vazias");
    assert_eq!(r.emendas, esperado.emendas, "{nome}: emendas");
    assert_eq!(
        r.emendas_coincidentes, esperado.coincidentes,
        "{nome}: coincidentes"
    );
    let barras: u32 = r.grupos.iter().map(|g| g.n).sum();
    assert_eq!(barras, esperado.barras, "{nome}: barras");
    let soma: f64 = r
        .grupos
        .iter()
        .map(|g| f64::from(g.n) * g.comprimento_cm)
        .sum();
    assert!(
        (soma - esperado.soma_l).abs() <= 0.01,
        "{nome}: soma de L {soma} != {}",
        esperado.soma_l
    );
    for (g, e) in r.grupos.iter().zip(esperado.grupos.iter()) {
        assert_eq!(g.primeira_linha, e.prim, "{nome}: linha de {g:?}");
        assert_eq!(g.n, e.n, "{nome}: barras de {g:?}");
        assert!(
            (g.w_cm - e.w).abs() <= TOL_COTA,
            "{nome}: w {} != {}",
            g.w_cm,
            e.w
        );
        assert!(
            (g.t0_cm - e.t0).abs() <= TOL_COTA,
            "{nome}: t0 {} != {}",
            g.t0_cm,
            e.t0
        );
        assert!(
            (g.comprimento_cm - e.l).abs() <= TOL_L,
            "{nome}: L {} != {}",
            g.comprimento_cm,
            e.l
        );
        assert_eq!(g.ponta_inicio, e.p0, "{nome}: ponta de início");
        assert_eq!(g.ponta_fim, e.p1, "{nome}: ponta de fim");
        assert_eq!(g.salto, e.salto, "{nome}: salto");
    }
}

// ---------- D01–D31 ----------

#[test]
fn d01_laje_600x400() {
    confere_d("D01");
}

#[test]
fn d02_laje_a_90_graus() {
    confere_d("D02");
}

#[test]
fn d03_laje_sentido_horario() {
    confere_d("D03");
}

#[test]
fn d04_abertura() {
    confere_d("D04");
}

#[test]
fn d05_abertura_a_90_graus() {
    confere_d("D05");
}

#[test]
fn d06_abertura_na_borda() {
    confere_d("D06");
}

#[test]
fn d07_duas_aberturas_sobrepostas() {
    confere_d("D07");
}

#[test]
fn d08_l() {
    confere_d("D08");
}

#[test]
fn d09_l_a_90_graus() {
    confere_d("D09");
}

#[test]
fn d10_trapezio() {
    confere_d("D10");
}

#[test]
fn d11_trapezio_a_90_graus() {
    confere_d("D11");
}

#[test]
fn d12_laje_a_30_graus() {
    confere_d("D12");
}

#[test]
fn d13_furo_redondo() {
    confere_d("D13");
}

#[test]
fn d14_abertura_aguda() {
    confere_d("D14");
}

#[test]
fn d15_quantidade_11() {
    confere_d("D15");
}

#[test]
fn d16_laje_girada_25_barra_a_25() {
    confere_d("D16");
}

#[test]
fn d17_utm_abertura() {
    confere_d("D17");
}

#[test]
fn d18_laje_girada_0_01_alinhada_a_0() {
    confere_d("D18");
}

#[test]
fn d19_laje_girada_0_01_sem_alinhar() {
    confere_d("D19");
}

#[test]
fn d20_laje_a_37_4182_alinhada_a_37_42() {
    confere_d("D20");
}

#[test]
fn d21_lado_mais_comprido_400_por_600() {
    confere_d("D21");
}

#[test]
fn d22_quadrada_lado_mais_comprido() {
    confere_d("D22");
}

#[test]
fn d23_l_28_m_com_traspasse_alternado() {
    confere_d("D23");
}

#[test]
fn d24_mesma_secao_sem_alternar() {
    confere_d("D24");
}

#[test]
fn d25_23_41_m_alternar_nao_afasta() {
    confere_d("D25");
}

#[test]
fn d26_resto_curto_12_60_m() {
    confere_d("D26");
}

#[test]
fn d27_dobras_30_7_na_borda_40_m() {
    confere_d("D27");
}

#[test]
fn d28_so_parte_das_linhas_emenda() {
    confere_d("D28");
}

#[test]
fn d29_28_m_sem_traspasse() {
    confere_d("D29");
}

#[test]
fn d30_minimo_0_com_trapezio() {
    confere_d("D30");
}

#[test]
fn d31_l_cabe_mas_as_dobras_nao() {
    confere_d("D31");
}

// ---------- D32–D40 (rodada 3: lados, extremos, coincidentes e degraus) ----------

#[test]
fn d32_borda_de_cima_desce_0_1_mm_com_vertice_no_meio() {
    confere_d("D32");
}

#[test]
fn d33_borda_desce_0_5_mm_vertice_a_1_m_do_canto() {
    confere_d("D33");
}

#[test]
fn d34_degrau_de_0_01_mm_no_lado_de_baixo() {
    confere_d("D34");
}

#[test]
fn d35_lado_mais_comprido_com_vertice_no_meio() {
    // Também é o N19 da tabela T1: contorno com vértice colinear tem de ser aceito.
    confere_d("D35");
}

#[test]
fn d36_lado_mais_comprido_com_vertice_zero_no_meio() {
    confere_d("D36");
}

#[test]
fn d37_degrau_de_5_cm_continua_degrau() {
    confere_d("D37");
}

#[test]
fn d38_disco_de_1800_lados_sem_subir_pelo_arco() {
    confere_d("D38");
}

#[test]
fn d39_fim_inclinado_coincidentes_pela_vizinha() {
    confere_d("D39");
}

#[test]
fn d40_degrau_de_2350_1100_linha_sem_vizinha_emendada() {
    confere_d("D40");
}

// ---------- D41–D48 (rodada 4: dente no lado, extremos repetidos, teto, coincidentes) ----------

#[test]
fn d41_dente_de_0_1_mm_a_45_graus_no_lado_de_baixo_nao_corta_a_primeira_barra() {
    // R1: a cunha do vértice (canto vivo) cortava a barra 1 em 299,8–300,2; a 1ª barra vai de 5 a 595.
    confere_d("D41");
}

#[test]
fn d42_dente_de_1_mm_com_2_cm_de_base_nao_corta_a_primeira_barra() {
    // R1: dente de 1 mm, 2 cm de base, no lado de baixo: sem o corte, a 1ª barra vai de 5 a 595.
    confere_d("D42");
}

#[test]
fn d43_dente_de_1_mm_no_lado_de_cima_a_90_graus_nao_corta_a_ultima_barra() {
    // R1: o mesmo dente no lado de cima, com a direção a 90 graus.
    confere_d("D43");
}

#[test]
fn d44_b0_em_duas_subidas_repete_ate_estabilizar() {
    // P06 (T1): sem repetir, a 1ª barra vai para 302,5; com a repetição, fica em 590.
    confere_d("D44");
}

#[test]
fn d45_b1_em_duas_descidas_repete_ate_estabilizar() {
    // P07 (T1): sem repetir, a última barra vai para 302,5; com a repetição, fica em 590.
    confere_d("D45");
}

#[test]
fn d46_lado_a_0_07_grau_em_20_m_com_desnivel_entra_na_borda() {
    // P10 (T1): sem a regra de 0,1 grau para o desnível de até 0,15 cm, sobram 28 linhas, 1 vazia.
    confere_d("D46");
}

#[test]
fn d47_teto_da_borda_cresce_com_a_largura() {
    // P05 (T1): o teto é pela largura da peça (3 000 cm), não pela altura (34 cm).
    confere_d("D47");
}

#[test]
fn d48_coincidentes_com_abertura_pela_linha_vizinha_inteira() {
    // P19 (T1): 7 linhas coincidentes; se só o último trecho da linha contasse, sairiam 0.
    confere_d("D48");
}

// ---------- propriedades da emenda (D23–D28, D31 e A7) ----------

/// Peça de uma linha, expandida do grupo: linha, centro (w), início, comprimento e pontas.
#[derive(Debug, Clone, Copy)]
struct PecaT {
    k: u32,
    w: f64,
    t0: f64,
    l: f64,
    p0: PontaDaBarra,
    p1: PontaDaBarra,
}

fn pecas_de(r: &BarrasDaDirecao) -> Vec<PecaT> {
    let mut saida = Vec::new();
    for g in &r.grupos {
        for j in 0..g.n {
            saida.push(PecaT {
                k: g.primeira_linha + j * g.salto,
                w: g.w_cm + f64::from(j * g.salto) * r.passo_cm,
                t0: g.t0_cm,
                l: g.comprimento_cm,
                p0: g.ponta_inicio,
                p1: g.ponta_fim,
            });
        }
    }
    saida
}

/// Une intervalos em ordem; devolve os intervalos da união.
fn unir(mut intervalos: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    intervalos.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut saida: Vec<(f64, f64)> = Vec::new();
    for (a, b) in intervalos {
        match saida.last_mut() {
            Some(ultimo) if a <= ultimo.1 + 1e-6 => ultimo.1 = ultimo.1.max(b),
            _ => saida.push((a, b)),
        }
    }
    saida
}

/// Propriedades da emenda de uma direção: nenhuma peça com dobras passa de 12 m; cada emenda
/// sobrepõe o traspasse (± 0,02) com a peça seguinte, que está a um Ø de distância; a união das
/// peças de cada linha é o trecho sem emenda; e cada peça tem o cobrimento das arestas.
fn confere_propriedades_emenda(
    nome: &str,
    contorno: &[Ponto2],
    aberturas: &[Vec<Ponto2>],
    pedido: &PedidoDirecao,
) {
    let r =
        barras_da_direcao(contorno, aberturas, pedido).unwrap_or_else(|e| panic!("{nome}: {e}"));
    let emenda = pedido.emenda.expect("direção com emenda");
    let diam = pedido.diametro_cm;
    let pecas = pecas_de(&r);
    assert!(!pecas.is_empty(), "{nome}: nenhuma peça");

    // Comprimento de cada peça com as dobras das pontas.
    let acrescimo = |ponta: PontaDaBarra| match ponta {
        PontaDaBarra::Borda => pedido.dobra_borda.acrescimo_cm,
        PontaDaBarra::Abertura => pedido.dobra_abertura.acrescimo_cm,
        PontaDaBarra::Emenda => 0.0,
    };
    for pc in &pecas {
        let eixo = pc.l + acrescimo(pc.p0) + acrescimo(pc.p1);
        assert!(
            eixo <= BARRA_12_M + 1e-6,
            "{nome}: peça de {eixo} cm com dobras, linha {}",
            pc.k
        );
    }

    // Sobreposição: cada peça que termina em emenda tem a seguinte, a um Ø, começando no traspasse.
    let terminam = pecas
        .iter()
        .filter(|a| a.p1 == PontaDaBarra::Emenda)
        .count();
    let mut casadas = 0usize;
    for a in pecas.iter().filter(|a| a.p1 == PontaDaBarra::Emenda) {
        let fim = a.t0 + a.l;
        let seguintes: Vec<&PecaT> = pecas
            .iter()
            .filter(|b| {
                b.k == a.k
                    && b.p0 == PontaDaBarra::Emenda
                    && ((b.w - a.w).abs() - diam).abs() <= 1e-6
                    && (b.t0 - (fim - emenda.traspasse_cm)).abs() <= TOL_EMENDA
            })
            .collect();
        assert_eq!(seguintes.len(), 1, "{nome}: peça seguinte de {a:?}");
        let sobreposicao = fim - seguintes[0].t0;
        assert!(
            (sobreposicao - emenda.traspasse_cm).abs() <= TOL_EMENDA,
            "{nome}: sobreposição {sobreposicao} != {}",
            emenda.traspasse_cm
        );
        casadas += 1;
    }
    assert_eq!(casadas, terminam, "{nome}: emendas casadas");
    assert!(casadas > 0, "{nome}: nenhuma emenda conferida");

    // União das peças de cada linha = trecho sem emenda (mesmo Ø de corpo, 2Ø, como a 2ª passada).
    let referencia = barras_da_direcao(
        contorno,
        aberturas,
        &PedidoDirecao {
            diametro_cm: 2.0 * diam,
            emenda: None,
            ..*pedido
        },
    )
    .unwrap_or_else(|e| panic!("{nome}: referência {e}"));
    let trechos_ref = pecas_de(&referencia);
    assert_eq!(referencia.linhas, r.linhas, "{nome}: linhas da referência");
    for k in 0..r.linhas {
        let da_peca: Vec<(f64, f64)> = pecas
            .iter()
            .filter(|q| q.k == k)
            .map(|q| (q.t0, q.t0 + q.l))
            .collect();
        let da_ref: Vec<(f64, f64)> = trechos_ref
            .iter()
            .filter(|q| q.k == k)
            .map(|q| (q.t0, q.t0 + q.l))
            .collect();
        let uniao_peca = unir(da_peca);
        let uniao_ref = unir(da_ref);
        assert_eq!(
            uniao_peca.len(),
            uniao_ref.len(),
            "{nome}: trechos da linha {k}"
        );
        for ((a0, a1), (b0, b1)) in uniao_peca.iter().zip(uniao_ref.iter()) {
            assert!(
                (a0 - b0).abs() <= TOL_EMENDA && (a1 - b1).abs() <= TOL_EMENDA,
                "{nome}: linha {k}: união [{a0}, {a1}] != [{b0}, {b1}]"
            );
        }
    }

    // Cobrimento: cada canto do retângulo de cada peça a pelo menos cobr − 0,006 das arestas.
    let o = r.origem_local;
    let mut arestas_locais: Vec<(Ponto2, Ponto2)> = Vec::new();
    for anel in std::iter::once(contorno).chain(aberturas.iter().map(Vec::as_slice)) {
        let pts: Vec<Ponto2> = anel.iter().map(|q| p(q.x - o.x, q.y - o.y)).collect();
        for (i, a) in pts.iter().enumerate() {
            arestas_locais.push((*a, pts[(i + 1) % pts.len()]));
        }
    }
    for pc in &pecas {
        for (x, y) in [
            (pc.t0, pc.w - diam / 2.0),
            (pc.t0 + pc.l, pc.w - diam / 2.0),
            (pc.t0 + pc.l, pc.w + diam / 2.0),
            (pc.t0, pc.w + diam / 2.0),
        ] {
            let q = p(x, y);
            for (a, b) in &arestas_locais {
                let d = dist_ponto_segmento(q, *a, *b);
                assert!(
                    d >= pedido.cobrimento_cm - 0.006,
                    "{nome}: canto ({x}, {y}) a {d} de uma aresta"
                );
            }
        }
    }
}

#[test]
fn propriedades_da_emenda_em_d23_a_d28_e_d31() {
    for nome in ["D23", "D24", "D25", "D26", "D27", "D28", "D31"] {
        let (contorno, aberturas, pedido) = caso_d(nome);
        confere_propriedades_emenda(nome, &contorno, &aberturas, &pedido);
    }
}

// ---------- X1–X6: recusas ----------

#[test]
fn x1_laco_no_contorno_e_recusado() {
    let laco = vec![p(0.0, 0.0), p(100.0, 100.0), p(100.0, 0.0), p(0.0, 100.5)];
    let r = barras_da_direcao(&laco, &[], &pd(Vetor2::novo(1.0, 0.0), 1.0, esp(15.0)));
    assert_eq!(r.err(), Some(ErroMalha::ContornoCruzado));
}

#[test]
fn x2_estreito_nao_cabe() {
    let r = barras_da_direcao(
        &ret(0.0, 0.0, 600.0, 10.0),
        &[],
        &pd(Vetor2::novo(1.0, 0.0), 1.0, esp(15.0)),
    );
    assert_eq!(r.err(), Some(ErroMalha::NaoCabe));
}

#[test]
fn x3_abertura_em_laco_e_recusada() {
    let laco = vec![
        p(100.0, 100.0),
        p(200.0, 200.0),
        p(200.0, 100.0),
        p(100.0, 200.5),
    ];
    let r = barras_da_direcao(
        &lamina(),
        &[laco],
        &pd(Vetor2::novo(1.0, 0.0), 1.0, esp(15.0)),
    );
    assert_eq!(r.err(), Some(ErroMalha::AberturaCruzada(0)));
}

#[test]
fn x4_contorno_que_encosta_em_um_vertice_e_recusado() {
    let encosta = vec![
        p(0.0, 0.0),
        p(200.0, 200.0),
        p(500.0, 500.0),
        p(500.0, 50.0),
        p(200.0, 200.0),
        p(0.0, 300.0),
    ];
    let r = barras_da_direcao(&encosta, &[], &pd(Vetor2::novo(1.0, 0.0), 1.0, esp(15.0)));
    assert_eq!(r.err(), Some(ErroMalha::ContornoCruzado));
}

#[test]
fn x5_traspasse_grande_demais_e_recusado() {
    let r = barras_da_direcao(
        &ret(0.0, 0.0, 2800.0, 100.0),
        &[],
        &com_emenda(pd(Vetor2::novo(1.0, 0.0), 1.0, esp(15.0)), 350.0, true),
    );
    assert_eq!(r.err(), Some(ErroMalha::Traspasse));
}

#[test]
fn x6_lado_que_volta_sobre_o_anterior_e_recusado() {
    let volta = vec![p(0.0, 0.0), p(600.0, 0.0), p(300.0, 0.0), p(300.0, 300.0)];
    let r = barras_da_direcao(&volta, &[], &pd(Vetor2::novo(1.0, 0.0), 1.0, esp(15.0)));
    assert_eq!(r.err(), Some(ErroMalha::ContornoCruzado));
}

#[test]
fn x7_cabe_uma_barra_mas_nao_duas_lado_a_lado_na_emenda_e_recusado() {
    // Faixa de 12,4 cm com Ø2 e cobrimento 5: uma barra cabe (0,4 cm sobram), duas lado a lado não.
    // Sem emenda a faixa sai; com emenda, a segunda passada (2Ø) recusa.
    let faixa = ret(0.0, 0.0, 2000.0, 12.4);
    let sem = pd(Vetor2::novo(1.0, 0.0), 2.0, esp(15.0));
    assert!(barras_da_direcao(&faixa, &[], &sem).is_ok());
    let com = com_emenda(sem, 60.0, true);
    assert_eq!(
        barras_da_direcao(&faixa, &[], &com).err(),
        Some(ErroMalha::EmendaNaoCabe)
    );
}

#[test]
fn x8_perna_longa_demais_para_o_traspasse_e_recusada() {
    // Pernas de 5,45 m e traspasse de 1,50 m: a peça que sobra fica menor que o traspasse mais a
    // dobra. Sai `Traspasse`, sem peça de comprimento negativo.
    let mut pedido = com_emenda(pd(Vetor2::novo(1.0, 0.0), 1.0, esp(15.0)), 150.0, true);
    pedido.dobra_borda = DobraDaPonta {
        acrescimo_cm: 545.0,
        ajuste_cm: 3.5,
    };
    let r = barras_da_direcao(&ret(0.0, 0.0, 140.0, 100.0), &[], &pedido);
    assert_eq!(r.err(), Some(ErroMalha::Traspasse));
}

// ---------- A1–A8: armadura de área em 3D (golden de `armar`) ----------

/// Conjunto da saída do protótipo (linha `    face dir n passo [cotas] [desvios] …`).
#[derive(Debug)]
struct ConjuntoEsperado {
    face: u8,
    dir: u8,
    n: u32,
    passo: f64,
    cotas: Vec<f64>,
    desvios_graus: Vec<f64>,
    origem: [f64; 3],
    x: [f64; 3],
    y: [f64; 3],
    primeira_a: [f64; 3],
    primeira_b: [f64; 3],
    ultima_z: [f64; 3],
    comprimento: f64,
}

/// Valores entre `abre` e `fecha`, por grupo: `[1, 2] (3, 4)` vira `[[1,2],[3,4]]` conforme o char.
fn grupos_entre(texto: &str, abre: char, fecha: char) -> Vec<Vec<f64>> {
    texto
        .split(abre)
        .skip(1)
        .filter_map(|resto| resto.split(fecha).next())
        .map(|interno| {
            interno
                .split(',')
                .filter_map(|t| t.trim().parse::<f64>().ok())
                .collect()
        })
        .collect()
}

fn trio(v: &[f64]) -> [f64; 3] {
    match v {
        [a, b, c] => [*a, *b, *c],
        _ => panic!("trio esperado: {v:?}"),
    }
}

/// Conjuntos de um bloco `A…` do `casos.txt`, e o cabeçalho (conjuntos e barras por face).
fn conjuntos_a(nome: &str) -> (Vec<ConjuntoEsperado>, usize, usize) {
    let mut dentro = false;
    let mut saida = Vec::new();
    let mut cabecalho = (0usize, 0usize);
    for linha in CASOS.lines() {
        if linha.starts_with('A') {
            dentro = linha.starts_with(&format!("{nome} "));
            if dentro {
                let antes = linha.split(" [").next().expect("cabeçalho");
                let tokens: Vec<&str> = antes.split_whitespace().collect();
                let t = tokens.len();
                cabecalho = (
                    tokens[t - 2].parse().expect("conjuntos"),
                    tokens[t - 1].parse().expect("barras"),
                );
            }
            continue;
        }
        if !dentro || !linha.starts_with("    ") {
            continue;
        }
        let partes: Vec<&str> = linha.split('|').collect();
        let cabeca = partes[0];
        let topo: Vec<&str> = cabeca
            .split(['[', '('])
            .next()
            .expect("cabeça")
            .split_whitespace()
            .collect();
        let cotas_desvios = grupos_entre(cabeca, '[', ']');
        let tuplas = grupos_entre(cabeca, '(', ')');
        let pontas = grupos_entre(partes[1], '(', ')');
        let ultima = grupos_entre(partes[2], '(', ')');
        saida.push(ConjuntoEsperado {
            face: topo[0].parse().expect("face"),
            dir: topo[1].parse().expect("dir"),
            n: topo[2].parse().expect("n"),
            passo: topo[3].parse().expect("passo"),
            cotas: cotas_desvios[0].clone(),
            desvios_graus: cotas_desvios[1].clone(),
            origem: trio(&tuplas[0]),
            x: trio(&tuplas[1]),
            y: trio(&tuplas[2]),
            primeira_a: trio(&pontas[0]),
            primeira_b: trio(&pontas[1]),
            ultima_z: trio(&ultima[0]),
            comprimento: partes[3].trim().parse().expect("comprimento"),
        });
    }
    (saida, cabecalho.0, cabecalho.1)
}

fn direcao_malha(bitola: Bitola, regra: RegraDistribuicao) -> DirecaoMalha {
    DirecaoMalha {
        bitola,
        regra,
        traspasse_cm: None,
    }
}

/// Pedido base das A1–A4: laje 600×400 com uma abertura, cobrimento 5, espessura 30, ambas as
/// faces, direção 1 a 0 graus, dobras na borda, sem emenda.
fn pedido_base() -> PedidoMalha {
    PedidoMalha {
        contorno: lamina(),
        aberturas: vec![ret(200.0, 120.0, 320.0, 250.0)],
        aco: Aco::CA50,
        cobrimento_cm: 5.0,
        espessura_cm: 30.0,
        faces: FacesDaMalha::Ambas,
        angulo_rad: Some(0.0),
        direcao_1: direcao_malha(Bitola::D12_5, esp(15.0)),
        direcao_2: Some(direcao_malha(Bitola::D10, esp(20.0))),
        externa_e_a_2: false,
        dobra_na_borda: true,
        dobra_na_abertura: false,
        perna_cm: None,
        comprimento_minimo_cm: 30.0,
        emendas_alternadas: true,
    }
}

fn plano_planta() -> PlanoMalha {
    PlanoMalha {
        origem_m: [0.0, 0.0, 12.5],
        u: [1.0, 0.0, 0.0],
        v: [0.0, 1.0, 0.0],
        fundo_segue_uxv: true,
    }
}

fn plano_vertical() -> PlanoMalha {
    PlanoMalha {
        origem_m: [100.0, 200.0, 50.0],
        u: [0.6, 0.8, 0.0],
        v: [0.0, 0.0, 1.0],
        fundo_segue_uxv: false,
    }
}

fn pedido_a(caso: &str) -> (PedidoMalha, PlanoMalha) {
    let base = pedido_base();
    match caso {
        "A1" => (base, plano_planta()),
        "A2" => (base, plano_vertical()),
        "A3" => (
            PedidoMalha {
                faces: FacesDaMalha::Contorno,
                dobra_na_borda: false,
                ..pedido_base()
            },
            plano_planta(),
        ),
        "A4" => (
            PedidoMalha {
                faces: FacesDaMalha::Oposta,
                externa_e_a_2: true,
                perna_cm: Some(12.0),
                dobra_na_abertura: true,
                ..pedido_base()
            },
            plano_planta(),
        ),
        "A5" => (
            PedidoMalha {
                direcao_1: direcao_malha(Bitola::D16, esp(15.0)),
                direcao_2: None,
                aberturas: Vec::new(),
                ..pedido_base()
            },
            plano_vertical(),
        ),
        "A6" => {
            let deslocar = |q: Ponto2| p(q.x + 1234.5, q.y - 321.0);
            let contorno: Vec<Ponto2> = lamina().into_iter().rev().map(deslocar).collect();
            let aberturas = vec![
                ret(200.0, 120.0, 320.0, 250.0)
                    .into_iter()
                    .map(deslocar)
                    .collect(),
            ];
            (
                PedidoMalha {
                    contorno,
                    aberturas,
                    angulo_rad: None,
                    ..pedido_base()
                },
                plano_planta(),
            )
        }
        "A7" => (
            PedidoMalha {
                contorno: ret(0.0, 0.0, 2000.0, 400.0),
                aberturas: Vec::new(),
                direcao_1: DirecaoMalha {
                    traspasse_cm: Some(70.0),
                    ..direcao_malha(Bitola::D12_5, esp(15.0))
                },
                ..pedido_base()
            },
            plano_planta(),
        ),
        "A8" => (
            PedidoMalha {
                contorno: trapezio(),
                aberturas: Vec::new(),
                espessura_cm: 60.0,
                direcao_1: direcao_malha(Bitola::D32, esp(20.0)),
                direcao_2: Some(direcao_malha(Bitola::D10, esp(20.0))),
                faces: FacesDaMalha::Contorno,
                comprimento_minimo_cm: 5.0,
                ..pedido_base()
            },
            plano_planta(),
        ),
        outro => panic!("caso {outro} desconhecido"),
    }
}

/// Confere cada conjunto de `caso` com a saída do protótipo, na ordem dela.
fn confere_a(caso: &str) {
    let (esperados, conjuntos_cabecalho, barras_cabecalho) = conjuntos_a(caso);
    assert_eq!(
        esperados.len(),
        conjuntos_cabecalho,
        "{caso}: conjuntos do protótipo lidos"
    );
    let (pedido, plano) = pedido_a(caso);
    let malha = armar(&pedido, &plano).unwrap_or_else(|e| panic!("{caso}: {e}"));
    assert_eq!(malha.conjuntos.len(), esperados.len(), "{caso}: conjuntos");
    let barras: u32 = malha.conjuntos.iter().map(|c| c.novo.distribuicao.n).sum();
    // O cabeçalho do protótipo soma as barras das duas faces (A1: 148 = 2 × 74; A3: 74 numa face).
    assert_eq!(barras as usize, barras_cabecalho, "{caso}: barras");
    for (k, (got, e)) in malha.conjuntos.iter().zip(esperados.iter()).enumerate() {
        let rotulo = format!("{caso}[{k}]");
        assert_eq!(got.oposta, e.face == 1, "{rotulo}: face");
        assert_eq!(got.segunda_direcao, e.dir == 1, "{rotulo}: direção");
        let novo = &got.novo;
        assert_eq!(novo.distribuicao.n, e.n, "{rotulo}: n");
        assert!(
            (novo.distribuicao.passo_cm - e.passo).abs() <= TOL_COTA,
            "{rotulo}: passo {} != {}",
            novo.distribuicao.passo_cm,
            e.passo
        );
        assert_eq!(
            novo.receita.cotas_cm.len(),
            e.cotas.len(),
            "{rotulo}: nº de cotas"
        );
        for (a, b) in novo.receita.cotas_cm.iter().zip(e.cotas.iter()) {
            assert!((a - b).abs() <= TOL_COTA, "{rotulo}: cota {a} != {b}");
        }
        assert_eq!(
            novo.receita.desvios_rad.len(),
            e.desvios_graus.len(),
            "{rotulo}: desvios"
        );
        for (a, b) in novo.receita.desvios_rad.iter().zip(e.desvios_graus.iter()) {
            assert!(
                (a.to_degrees().round() - b).abs() < 0.5,
                "{rotulo}: desvio {} != {b} graus",
                a.to_degrees()
            );
        }
        for (a, b) in novo.origem_m.iter().zip(e.origem.iter()) {
            assert!((a - b).abs() <= TOL_M, "{rotulo}: origem {a} != {b}");
        }
        for (a, b) in novo.eixo_x.iter().zip(e.x.iter()) {
            assert!((a - b).abs() <= TOL_M, "{rotulo}: x {a} != {b}");
        }
        for (a, b) in novo.eixo_y.iter().zip(e.y.iter()) {
            assert!((a - b).abs() <= TOL_M, "{rotulo}: y {a} != {b}");
        }
        // Pontas da 1ª barra e ponta da última, pelo eixo 3D do próprio registro.
        let modelado = modelado_de(novo);
        let eixos = modelado.eixos_m(10f64.to_radians()).expect("eixos");
        let primeira = eixos.first().expect("primeira barra");
        let ultima = eixos.last().expect("última barra");
        let a = primeira.first().expect("ponta");
        let b = primeira.last().expect("ponta");
        let z = ultima.first().expect("ponta da última");
        for (got_p, want) in [(a, e.primeira_a), (b, e.primeira_b), (z, e.ultima_z)] {
            for (g, w) in got_p.iter().zip(want.iter()) {
                assert!((g - w).abs() <= TOL_M, "{rotulo}: ponta {g} != {w}");
            }
        }
        let comprimento = modelado.eixo().expect("eixo").comprimento_cm;
        assert!(
            (comprimento - e.comprimento).abs() <= TOL_COTA,
            "{rotulo}: comprimento {comprimento} != {}",
            e.comprimento
        );
    }
}

/// Conjunto modelado (com id e N fictícios) do conjunto novo, para `eixos_m` e `eixo`.
fn modelado_de(novo: &aco_lista::conjunto::NovoConjunto) -> ConjuntoModelado {
    ConjuntoModelado {
        id: 1,
        pos: 1,
        aco: novo.aco,
        bitola: novo.bitola,
        uso: UsoDobra::Barra,
        receita: novo.receita.clone(),
        origem_m: novo.origem_m,
        eixo_x: novo.eixo_x,
        eixo_y: novo.eixo_y,
        distribuicao: Distribuicao {
            inicio_cm: novo.distribuicao.inicio_cm,
            passo_cm: novo.distribuicao.passo_cm,
            n: novo.distribuicao.n,
        },
        cobrimento_cm: novo.cobrimento_cm,
    }
}

#[test]
fn a1_planta_u_l() {
    confere_a("A1");
}

#[test]
fn a2_vertical() {
    confere_a("A2");
}

#[test]
fn a3_retas_na_face_do_contorno() {
    confere_a("A3");
}

#[test]
fn a4_externa_2_na_face_oposta_com_perna_12() {
    confere_a("A4");
}

#[test]
fn a5_so_direcao_1() {
    confere_a("A5");
}

#[test]
fn a6_fora_da_origem_sentido_horario_lado_mais_comprido() {
    confere_a("A6");
}

#[test]
fn a7_emenda_alternada_nas_duas_faces_dobrada() {
    confere_a("A7");
}

#[test]
fn a8_l32_dobrada_minimo_5() {
    confere_a("A8");
}

#[test]
fn a7_propriedades_da_emenda_na_direcao_1() {
    // Direção 1 de A7: a perna da dobra é a mesma de `armar` (30 − 5 − 5 = 20 cm, Ø12,5 CA-50).
    let raio = formato::raio_eixo_cm(Bitola::D12_5, Aco::CA50, UsoDobra::Barra).expect("raio");
    let receita = Receita {
        cotas_cm: vec![20.0, 100.0],
        desvios_rad: vec![FRAC_PI_2],
        gancho_inicio: None,
        gancho_fim: None,
    };
    let eixo = formato::eixo_plano(&receita, raio, 1.25).expect("dobra");
    let dobra = DobraDaPonta {
        acrescimo_cm: eixo.comprimento_cm - 100.0,
        ajuste_cm: raio + 1.25 / 2.0,
    };
    let pedido = PedidoDirecao {
        direcao: Vetor2::novo(1.0, 0.0),
        cobrimento_cm: 5.0,
        diametro_cm: 1.25,
        regra: esp(15.0),
        comprimento_minimo_cm: 30.0,
        dobra_borda: dobra,
        dobra_abertura: DobraDaPonta::default(),
        emenda: Some(Emenda {
            traspasse_cm: 70.0,
            alternada: true,
        }),
    };
    confere_propriedades_emenda("A7 dir 1", &ret(0.0, 0.0, 2000.0, 400.0), &[], &pedido);
    // Nenhum conjunto de A7 passa de 12 m com as dobras.
    let (pedido_malha, plano) = pedido_a("A7");
    let malha = armar(&pedido_malha, &plano).expect("A7");
    for c in &malha.conjuntos {
        let comprimento = modelado_de(&c.novo).eixo().expect("eixo").comprimento_cm;
        assert!(
            comprimento <= BARRA_12_M + 1e-6,
            "conjunto de {comprimento} cm"
        );
    }
}

// ---------- propriedades das faces e do corpo ----------

/// Profundidade (cm) de um ponto 3D, medida a partir do contorno pelo sentido da peça.
fn profundidade_cm(ponto: [f64; 3], plano: &PlanoMalha) -> f64 {
    let [ux, uy, uz] = plano.u;
    let [vx, vy, vz] = plano.v;
    let n = [uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx];
    let fundo = if plano.fundo_segue_uxv { 1.0 } else { -1.0 };
    let d = [
        ponto[0] - plano.origem_m[0],
        ponto[1] - plano.origem_m[1],
        ponto[2] - plano.origem_m[2],
    ];
    100.0 * fundo * (d[0] * n[0] + d[1] * n[1] + d[2] * n[2])
}

#[test]
fn corpo_fica_na_espessura_em_a1_a2_a4() {
    let mut retos_verificados = 0usize;
    for caso in ["A1", "A2", "A4"] {
        let (pedido, plano) = pedido_a(caso);
        let c = pedido.cobrimento_cm;
        let e = pedido.espessura_cm;
        let malha = armar(&pedido, &plano).expect("armar");
        for conjunto in &malha.conjuntos {
            let novo = &conjunto.novo;
            let diam = novo.bitola.diametro_cm();
            for barra in modelado_de(novo)
                .eixos_m(10f64.to_radians())
                .expect("eixos")
            {
                let profs: Vec<f64> = barra.iter().map(|q| profundidade_cm(*q, &plano)).collect();
                for &pr in &profs {
                    assert!(
                        (c - 1e-4..=e - c + 1e-4).contains(&pr),
                        "{caso}: profundidade {pr} fora de [{c}; {}]",
                        e - c
                    );
                }
                for (i, par) in profs.windows(2).enumerate() {
                    let (p0, p1) = (par[0], par[1]);
                    if (p0 - p1).abs() <= 1e-7 {
                        let lo = c + diam / 2.0 - 1e-4;
                        let hi = e - c - diam / 2.0 + 1e-4;
                        assert!(
                            (lo..=hi).contains(&p0),
                            "{caso}: trecho reto na profundidade {p0} (ponto {i}) fora de [{lo}; {hi}]"
                        );
                        retos_verificados += 1;
                    }
                }
            }
        }
    }
    assert!(retos_verificados > 0, "nenhum trecho reto foi conferido");
}

/// Distância de um ponto a um segmento.
fn dist_ponto_segmento(q: Ponto2, a: Ponto2, b: Ponto2) -> f64 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let c2 = dx * dx + dy * dy;
    let t = (((q.x - a.x) * dx + (q.y - a.y) * dy) / c2).clamp(0.0, 1.0);
    let (px, py) = (a.x + t * dx, a.y + t * dy);
    ((q.x - px).powi(2) + (q.y - py).powi(2)).sqrt()
}

/// Cada canto do retângulo de cada barra fica a pelo menos `cobr − 0,006` de todas as arestas
/// (contorno e aberturas), no plano local.
fn confere_cobrimento(nome: &str) {
    let (contorno, aberturas, pedido) = caso_d(nome);
    let r = barras_da_direcao(&contorno, &aberturas, &pedido).expect("barras");
    let o = r.origem_local;
    let mut arestas: Vec<(Ponto2, Ponto2)> = Vec::new();
    for anel in std::iter::once(contorno.as_slice()).chain(aberturas.iter().map(Vec::as_slice)) {
        let pts: Vec<Ponto2> = anel.iter().map(|q| p(q.x - o.x, q.y - o.y)).collect();
        for (i, a) in pts.iter().enumerate() {
            arestas.push((*a, pts[(i + 1) % pts.len()]));
        }
    }
    let diam = pedido.diametro_cm;
    let mut conferidos = 0usize;
    for g in &r.grupos {
        for j in 0..g.n {
            let w = g.w_cm + f64::from(j * g.salto) * r.passo_cm;
            let (t0, t1) = (g.t0_cm, g.t0_cm + g.comprimento_cm);
            for (x, y) in [
                (t0, w - diam / 2.0),
                (t1, w - diam / 2.0),
                (t1, w + diam / 2.0),
                (t0, w + diam / 2.0),
            ] {
                let q = p(x, y);
                for (a, b) in &arestas {
                    let d = dist_ponto_segmento(q, *a, *b);
                    assert!(
                        d >= pedido.cobrimento_cm - 0.006,
                        "{nome}: canto ({x}, {y}) a {d} de uma aresta (cobr {})",
                        pedido.cobrimento_cm
                    );
                }
                conferidos += 1;
            }
        }
    }
    assert!(conferidos > 0, "{nome}: nenhum canto conferido");
}

#[test]
fn cobrimento_em_d04_d10_d13() {
    confere_cobrimento("D04");
    confere_cobrimento("D10");
    confere_cobrimento("D13");
}

#[test]
fn abertura_fora_nao_muda_as_barras() {
    let contorno = lamina();
    let longe = vec![ret(1000.0, 1000.0, 1100.0, 1100.0)];
    assert_eq!(aberturas_fora(&contorno, &longe).expect("fora"), vec![0]);
    let pedido = pd(Vetor2::novo(1.0, 0.0), 1.0, esp(15.0));
    let sem = barras_da_direcao(&contorno, &[], &pedido).expect("sem");
    let com = barras_da_direcao(&contorno, &longe, &pedido).expect("com");
    assert_eq!(sem.linhas, com.linhas);
    assert_eq!(sem.passo_cm, com.passo_cm);
    assert_eq!(sem.curtos, com.curtos);
    assert_eq!(sem.grupos, com.grupos);
}

#[test]
fn abertura_dentro_nao_esta_fora() {
    let fora = aberturas_fora(&lamina(), &[ret(200.0, 120.0, 320.0, 250.0)]).expect("fora");
    assert!(fora.is_empty());
}

#[test]
fn contorno_com_vertice_repetido_e_sentido_trocado_da_o_mesmo_resultado() {
    let limpo = lamina();
    let mut sujo = lamina();
    sujo.insert(1, p(0.0, 0.0));
    sujo.reverse();
    let pedido = pd(Vetor2::novo(1.0, 0.0), 1.0, esp(15.0));
    let a = barras_da_direcao(&limpo, &[], &pedido).expect("limpo");
    let b = barras_da_direcao(&sujo, &[], &pedido).expect("sujo");
    // A origem do plano local é o 1º vértice, que muda com o sentido: compara-se em coordenadas
    // locais deslocadas pela origem (a mesma barra no mesmo lugar).
    assert_eq!(a.linhas, b.linhas);
    assert_eq!(a.grupos.len(), b.grupos.len());
    for (ga, gb) in a.grupos.iter().zip(b.grupos.iter()) {
        assert_eq!(ga.primeira_linha, gb.primeira_linha);
        assert_eq!(ga.n, gb.n);
        assert_eq!(ga.comprimento_cm, gb.comprimento_cm);
        assert!((ga.t0_cm + a.origem_local.x - (gb.t0_cm + b.origem_local.x)).abs() < 1e-9);
        assert!((ga.w_cm + a.origem_local.y - (gb.w_cm + b.origem_local.y)).abs() < 1e-9);
    }
}

#[test]
fn laje_de_600_por_400_metros_com_s_1_cm_e_muitas_barras() {
    // 40 000 cm de altura com espaçamento de 1 cm: mais de 10 000 linhas, recusado sem travar.
    let laje = ret(0.0, 0.0, 60_000.0, 40_000.0);
    let pedido = pd(Vetor2::novo(1.0, 0.0), 1.0, esp(1.0));
    assert_eq!(
        barras_da_direcao(&laje, &[], &pedido).err(),
        Some(ErroMalha::MuitasBarras)
    );
    let malha = armar(
        &PedidoMalha {
            contorno: laje,
            aberturas: Vec::new(),
            direcao_1: direcao_malha(Bitola::D10, esp(1.0)),
            direcao_2: None,
            ..pedido_base()
        },
        &plano_planta(),
    );
    assert_eq!(malha.err(), Some(ErroMalha::MuitasBarras));
}

#[test]
fn muitas_barras_somando_as_direcoes_e_as_faces_sao_recusadas() {
    // Quadrado de 100 m: 9 990 barras por direção e face; 2 × 2 × 9 990 > 20 000.
    let quadrado = ret(0.0, 0.0, 10_000.0, 10_000.0);
    let direcao = direcao_malha(Bitola::D10, esp(1.0));
    let pedido = PedidoMalha {
        contorno: quadrado,
        aberturas: Vec::new(),
        faces: FacesDaMalha::Ambas,
        direcao_1: direcao,
        direcao_2: Some(direcao),
        dobra_na_borda: false,
        ..pedido_base()
    };
    assert_eq!(
        armar(&pedido, &plano_planta()).err(),
        Some(ErroMalha::MuitasBarras)
    );
}

#[test]
fn limite_de_barras_e_inclusivo_numa_direcao_so() {
    // 9 990 barras por face: 19 980 no total, dentro de MAX_BARRAS_MALHA (20 000).
    let quadrado = ret(0.0, 0.0, 10_000.0, 10_000.0);
    let pedido = PedidoMalha {
        contorno: quadrado,
        aberturas: Vec::new(),
        faces: FacesDaMalha::Ambas,
        direcao_1: direcao_malha(Bitola::D10, esp(1.0)),
        direcao_2: None,
        dobra_na_borda: false,
        ..pedido_base()
    };
    let malha = armar(&pedido, &plano_planta()).expect("19 980 barras cabem");
    let total: u32 = malha.conjuntos.iter().map(|c| c.novo.distribuicao.n).sum();
    assert_eq!(total, 19_980);
    assert_eq!(MAX_BARRAS_MALHA, 20_000);
}

#[test]
fn pedido_invalido_e_recusado_antes_de_calcular() {
    let plano = plano_planta();
    let zero_cobr = PedidoMalha {
        cobrimento_cm: 0.0,
        ..pedido_base()
    };
    assert_eq!(
        armar(&zero_cobr, &plano).err(),
        Some(ErroMalha::ValorInvalido)
    );
    let nao_unitario = PlanoMalha {
        u: [2.0, 0.0, 0.0],
        ..plano
    };
    assert_eq!(
        armar(&pedido_base(), &nao_unitario).err(),
        Some(ErroMalha::ValorInvalido)
    );
    let fina = PedidoMalha {
        espessura_cm: 10.0,
        ..pedido_base()
    };
    assert_eq!(
        armar(&fina, &plano).err(),
        Some(ErroMalha::EspessuraInsuficiente)
    );
}

#[test]
fn mensagens_de_erro_numeram_a_abertura_a_partir_de_1() {
    assert_eq!(
        ErroMalha::AberturaCruzada(0).to_string(),
        "a abertura 1 cruza ou encosta em si mesma"
    );
    assert_eq!(
        ErroMalha::Traspasse.to_string(),
        "traspasse grande demais para barras de 12 m"
    );
    assert!(
        ErroMalha::Formato(aco_catalogo::formato::ErroFormato::ReceitaInvalida)
            .to_string()
            .starts_with("formato:")
    );
}

#[test]
fn barra_de_comprimento_igual_ao_minimo_entra() {
    // Contorno de 40 cm de largura: o trecho livre é 40 − 2·5 − 1 = 29 cm no centro, então 40 cm
    // de largura dá trecho de 30 cm sem a folga do Ø: a barra de 30 cm entra no mínimo.
    let r = barras_da_direcao(
        &ret(0.0, 0.0, 40.0, 200.0),
        &[],
        &pd(Vetor2::novo(1.0, 0.0), 1.0, esp(15.0)),
    )
    .expect("barras");
    assert_eq!(r.grupos.len(), 1);
    assert_eq!(r.grupos[0].comprimento_cm, 30.0);
    assert_eq!(r.curtos, 0);
}

#[test]
fn exatamente_20000_barras_passam() {
    // Quantidade 10 000 por face, duas faces: 20 000, no limite (inclusive).
    let pedido = PedidoMalha {
        contorno: ret(0.0, 0.0, 10_000.0, 10_000.0),
        aberturas: Vec::new(),
        faces: FacesDaMalha::Ambas,
        direcao_1: direcao_malha(Bitola::D10, RegraDistribuicao::Quantidade(10_000)),
        direcao_2: None,
        dobra_na_borda: false,
        ..pedido_base()
    };
    let malha = armar(&pedido, &plano_planta()).expect("20 000 barras cabem");
    let total: u32 = malha.conjuntos.iter().map(|c| c.novo.distribuicao.n).sum();
    assert_eq!(total, 20_000);
}

#[test]
fn grupo_de_uma_barra_tem_passo_zero_e_os_outros_nao() {
    let pedido = PedidoMalha {
        contorno: lamina(),
        aberturas: vec![circ(300.0, 200.0, 40.0, 36)],
        faces: FacesDaMalha::Contorno,
        direcao_1: direcao_malha(Bitola::D10, esp(15.0)),
        direcao_2: None,
        dobra_na_borda: false,
        ..pedido_base()
    };
    let malha = armar(&pedido, &plano_planta()).expect("armar");
    let unicos = malha
        .conjuntos
        .iter()
        .filter(|c| c.novo.distribuicao.n == 1)
        .count();
    assert!(unicos > 0, "o furo redondo deve deixar grupos de uma barra");
    for c in &malha.conjuntos {
        let d = c.novo.distribuicao;
        if d.n == 1 {
            assert_eq!(d.passo_cm, 0.0);
        } else {
            assert!(d.passo_cm > 0.0);
        }
    }
}

#[test]
fn espessura_igual_as_camadas_passa_e_menos_que_isso_nao() {
    // Cobrimento 5 e Ø 12,5 numa face: 2·5 + 1,25 = 11,25 cm.
    let base = PedidoMalha {
        contorno: lamina(),
        aberturas: Vec::new(),
        faces: FacesDaMalha::Contorno,
        direcao_1: direcao_malha(Bitola::D12_5, esp(15.0)),
        direcao_2: None,
        dobra_na_borda: false,
        espessura_cm: 11.25,
        ..pedido_base()
    };
    assert!(armar(&base, &plano_planta()).is_ok());
    let fina = PedidoMalha {
        espessura_cm: 11.24,
        ..base
    };
    assert_eq!(
        armar(&fina, &plano_planta()).err(),
        Some(ErroMalha::EspessuraInsuficiente)
    );
}

#[test]
fn ambas_as_faces_contam_duas_camadas_na_espessura() {
    // Cobrimento 5, Ø 1 numa direção só, duas faces: 2·5 + 2·1 = 12 cm. Com 11,5 cm não cabe,
    // mesmo que uma face coubesse.
    // Sem dobra: a perna de 2 cm (12 − 2·5) não comportaria o próprio dobramento.
    let pedido = PedidoMalha {
        espessura_cm: 11.5,
        faces: FacesDaMalha::Ambas,
        direcao_1: direcao_malha(Bitola::D10, esp(15.0)),
        direcao_2: None,
        dobra_na_borda: false,
        ..pedido_base()
    };
    assert_eq!(
        armar(&pedido, &plano_planta()).err(),
        Some(ErroMalha::EspessuraInsuficiente)
    );
    let ok = PedidoMalha {
        espessura_cm: 12.0,
        ..pedido
    };
    armar(&ok, &plano_planta()).expect("12 cm cabe com duas camadas de Ø 1");
}

#[test]
fn perna_de_2_cm_sem_dobra_na_borda_e_formato_com_dobra() {
    // Mesma laje, espessura 12 cm: sem dobra cabe; com dobra na borda, a perna de 2 cm não
    // comporta o próprio dobramento e o motor recusa com Formato.
    let base = PedidoMalha {
        espessura_cm: 12.0,
        faces: FacesDaMalha::Ambas,
        direcao_1: direcao_malha(Bitola::D10, esp(15.0)),
        direcao_2: None,
        dobra_na_borda: false,
        ..pedido_base()
    };
    armar(&base, &plano_planta()).expect("sem dobra cabe");
    let com_dobra = PedidoMalha {
        dobra_na_borda: true,
        ..base
    };
    assert!(matches!(
        armar(&com_dobra, &plano_planta()).err(),
        Some(ErroMalha::Formato(_))
    ));
}

#[test]
fn plano_com_eixos_nao_perpendiculares_e_recusado() {
    let plano = PlanoMalha {
        origem_m: [0.0, 0.0, 0.0],
        u: [1.0, 0.0, 0.0],
        v: [0.6, 0.8, 0.0],
        fundo_segue_uxv: true,
    };
    assert_eq!(
        armar(&pedido_base(), &plano).err(),
        Some(ErroMalha::ValorInvalido)
    );
}

#[test]
fn angulo_de_90_graus_da_direcao_exata() {
    let pedido = PedidoMalha {
        angulo_rad: Some(FRAC_PI_2),
        aberturas: Vec::new(),
        direcao_2: None,
        faces: FacesDaMalha::Contorno,
        dobra_na_borda: false,
        ..pedido_base()
    };
    let malha = armar(&pedido, &plano_planta()).expect("armar");
    assert!(!malha.conjuntos.is_empty());
    for c in &malha.conjuntos {
        assert_eq!(c.novo.eixo_x[0], 0.0);
    }
}

#[test]
fn validacao_do_pedido_vem_antes_do_calculo() {
    // Cobrimento nulo com espessura menor que uma camada: o erro é o do pedido, não o da espessura.
    let pedido = PedidoMalha {
        cobrimento_cm: 0.0,
        espessura_cm: 0.5,
        ..pedido_base()
    };
    assert_eq!(
        armar(&pedido, &plano_planta()).err(),
        Some(ErroMalha::ValorInvalido)
    );
}

#[test]
fn abertura_que_atravessa_o_contorno_nao_esta_fora() {
    // Faixa horizontal que corta a laje de lado a lado: nenhum vértice dentro do outro, mas os
    // lados se cruzam.
    let faixa = ret(-100.0, 190.0, 700.0, 210.0);
    assert_eq!(
        aberturas_fora(&lamina(), &[faixa]).expect("fora"),
        Vec::<usize>::new()
    );
}

#[test]
fn vertice_da_abertura_sobre_a_borda_do_contorno_esta_fora() {
    // Triângulo com um vértice sobre a aresta direita (600, 200) e o resto fora: está fora.
    let triangulo = vec![p(600.0, 200.0), p(700.0, 100.0), p(700.0, 300.0)];
    assert_eq!(
        aberturas_fora(&lamina(), &[triangulo]).expect("fora"),
        vec![0]
    );
}

#[test]
fn vertices_sobre_a_borda_com_lado_por_dentro_nao_esta_fora() {
    // Triângulo com os três vértices sobre a borda (dois cantos e um ponto do topo) e os lados
    // por dentro da laje: o toque dos vértices não basta para estar fora; o ponto médio do lado
    // (450, 200) está dentro.
    let triangulo = vec![p(0.0, 0.0), p(600.0, 0.0), p(300.0, 400.0)];
    assert_eq!(
        aberturas_fora(&lamina(), &[triangulo]).expect("fora"),
        Vec::<usize>::new()
    );
}

#[test]
fn abertura_que_contem_o_contorno_inteiro_nao_esta_fora() {
    let grande = ret(-100.0, -100.0, 700.0, 500.0);
    assert_eq!(
        aberturas_fora(&lamina(), &[grande]).expect("fora"),
        Vec::<usize>::new()
    );
}

#[test]
fn grupo_quebra_quando_o_comprimento_muda_um_centesimo() {
    // Aresta direita inclinada (0,01 cm por cm de altura) e passo de 1 cm: cada linha é 0,01 cm
    // mais comprida que a anterior, então cada linha forma o seu próprio grupo.
    let contorno = vec![
        p(0.0, 0.0),
        p(595.003, 0.0),
        p(599.003, 400.0),
        p(0.0, 400.0),
    ];
    let pedido = pd(
        Vetor2::novo(1.0, 0.0),
        1.0,
        RegraDistribuicao::Quantidade(390),
    );
    let r = barras_da_direcao(&contorno, &[], &pedido).expect("barras");
    assert_eq!(r.linhas, 390);
    assert_eq!(r.passo_cm, 1.0);
    assert_eq!(r.grupos.len(), 390);
    assert!(r.grupos.iter().all(|g| g.n == 1));
}

#[test]
fn vertice_da_abertura_sobre_a_linha_nao_muda_a_barra() {
    // Ponta inferior do triângulo sobre a linha y = 200 (Quantidade 3: linhas 5,5; 200; 394,5).
    // O resultado tem de ser o de um vértice logo acima ou abaixo da linha, até 1e-6 cm.
    let triangulo = |y: f64| vec![p(250.0, y), p(300.0, 300.0), p(200.0, 300.0)];
    let pedido = pd(
        Vetor2::novo(1.0, 0.0),
        1.0,
        RegraDistribuicao::Quantidade(3),
    );
    let sobre = barras_da_direcao(&lamina(), &[triangulo(200.0)], &pedido).expect("sobre");
    let acima = barras_da_direcao(&lamina(), &[triangulo(200.0 + 1e-7)], &pedido).expect("acima");
    assert_eq!(sobre.linhas, acima.linhas);
    assert_eq!(sobre.grupos.len(), acima.grupos.len());
    assert_eq!(sobre.curtos, acima.curtos);
    for (a, b) in sobre.grupos.iter().zip(acima.grupos.iter()) {
        assert_eq!(a.primeira_linha, b.primeira_linha);
        assert_eq!(a.n, b.n);
        assert_eq!(a.ponta_inicio, b.ponta_inicio);
        assert_eq!(a.ponta_fim, b.ponta_fim);
        assert!((a.t0_cm - b.t0_cm).abs() <= 1e-6);
        assert!((a.comprimento_cm - b.comprimento_cm).abs() <= 1e-6);
    }
}

// ---------- alinhamento da direção ----------

#[test]
fn direcao_alinhada_sem_pedido_e_o_lado_mais_comprido() {
    let c = ret(0.0, 0.0, 400.0, 600.0);
    let d = direcao_alinhada(&c, None).expect("lado mais comprido");
    assert!(
        d.x.abs() <= 1e-9 && (d.y.abs() - 1.0).abs() <= 1e-9,
        "{d:?}"
    );
}

#[test]
fn direcao_pedida_sem_lado_alinhado_volta_como_veio() {
    let d_pedida = Vetor2::novo(
        std::f64::consts::FRAC_1_SQRT_2,
        std::f64::consts::FRAC_1_SQRT_2,
    );
    let d = direcao_alinhada(&lamina(), Some(d_pedida)).expect("pedida");
    assert!(
        (d.x - d_pedida.x).abs() <= 1e-12 && (d.y - d_pedida.y).abs() <= 1e-12,
        "{d:?}"
    );
}

#[test]
fn direcao_pedida_nao_unitaria_e_recusada() {
    assert!(matches!(
        direcao_alinhada(&lamina(), Some(Vetor2::novo(2.0, 0.0))),
        Err(ErroMalha::ValorInvalido)
    ));
}

// ---------- um teste para cada linha da tabela de mutantes da revisão (T1) ----------

#[test]
fn r10_ponta_de_inicio_diferente_separa_o_grupo() {
    // Degrau: contorno de (200, 0) a (600, 400), e ao lado esquerdo do patamar, uma abertura de
    // x 0 a 200 de y 200 a 370. As linhas de baixo começam em 205 e acabam em 595 (borda); as de
    // cima começam na face da abertura (205, ponta de abertura) e acabam em 595 (borda). Mesmo
    // início e mesmo comprimento (390), pontas de início diferentes: dois grupos.
    let contorno = vec![
        p(200.0, 0.0),
        p(600.0, 0.0),
        p(600.0, 400.0),
        p(0.0, 400.0),
        p(0.0, 200.0),
        p(200.0, 200.0),
    ];
    let abertura = ret(0.0, 200.0, 200.0, 370.0);
    let pedido = pd(
        Vetor2::novo(1.0, 0.0),
        1.0,
        RegraDistribuicao::Quantidade(12),
    );
    let r = barras_da_direcao(&contorno, &[abertura], &pedido).expect("degrau");
    let de_390: Vec<_> = r
        .grupos
        .iter()
        .filter(|g| (g.comprimento_cm - 390.0).abs() <= 1e-6)
        .collect();
    assert_eq!(de_390.len(), 2, "dois grupos de 390 cm: {:?}", r.grupos);
    assert_eq!(de_390[0].n, 6);
    assert_eq!(de_390[0].ponta_inicio, PontaDaBarra::Borda);
    assert_eq!(de_390[1].n, 5);
    assert_eq!(de_390[1].ponta_inicio, PontaDaBarra::Abertura);
}

#[test]
fn r11_ponta_de_fim_diferente_separa_o_grupo() {
    // Degrau espelhado: a abertura de x 400 a 600 de y 200 a 370. As linhas de baixo acabam na
    // face do degrau (borda, x = 395) e as de cima na face da abertura (x = 395): as duas com
    // início de borda e 390 cm, mas a ponta de fim muda (borda, depois abertura). Dois grupos de
    // 6 e 5 barras.
    let contorno = vec![
        p(0.0, 0.0),
        p(400.0, 0.0),
        p(400.0, 200.0),
        p(600.0, 200.0),
        p(600.0, 400.0),
        p(0.0, 400.0),
    ];
    let abertura = ret(400.0, 200.0, 600.0, 370.0);
    let pedido = pd(
        Vetor2::novo(1.0, 0.0),
        1.0,
        RegraDistribuicao::Quantidade(12),
    );
    let r = barras_da_direcao(&contorno, &[abertura], &pedido).expect("degrau");
    let de_390: Vec<_> = r
        .grupos
        .iter()
        .filter(|g| (g.comprimento_cm - 390.0).abs() <= 1e-6)
        .collect();
    assert_eq!(de_390.len(), 2, "dois grupos de 390 cm: {:?}", r.grupos);
    assert_eq!(de_390[0].n, 6);
    assert_eq!(de_390[0].ponta_fim, PontaDaBarra::Borda);
    assert_eq!(de_390[1].n, 5);
    assert_eq!(de_390[1].ponta_fim, PontaDaBarra::Abertura);
}

#[test]
fn r13_perna_zero_e_valor_invalido() {
    let pedido = PedidoMalha {
        perna_cm: Some(0.0),
        ..pedido_base()
    };
    assert_eq!(
        armar(&pedido, &plano_planta()).err(),
        Some(ErroMalha::ValorInvalido)
    );
}

#[test]
fn r22_linhas_curtas_por_face_vem_da_direcao() {
    // Trapézio de D11 a 90 graus (Ø 1,25, espaçamento 20): uma barra curta, no resumo da direção.
    let pedido = PedidoMalha {
        contorno: trapezio(),
        aberturas: Vec::new(),
        angulo_rad: Some(FRAC_PI_2),
        direcao_1: direcao_malha(Bitola::D12_5, esp(20.0)),
        direcao_2: None,
        faces: FacesDaMalha::Contorno,
        dobra_na_borda: false,
        espessura_cm: 30.0,
        ..pedido_base()
    };
    let malha = armar(&pedido, &plano_planta()).expect("armar");
    assert_eq!(malha.resumos[0].curtos_por_face, 1);
}

#[test]
fn r23_perna_que_nao_comporta_a_propria_dobra_da_formato() {
    // Perna de 2 cm com Ø 12,5: a dobra come mais que a perna, e o motor recusa.
    let pedido = PedidoMalha {
        perna_cm: Some(2.0),
        dobra_na_borda: true,
        ..pedido_base()
    };
    assert!(matches!(
        armar(&pedido, &plano_planta()).err(),
        Some(ErroMalha::Formato(_))
    ));
}

#[test]
fn r25_direcao_nao_unitaria_em_barras_da_direcao_e_recusada() {
    let r = barras_da_direcao(&lamina(), &[], &pd(Vetor2::novo(2.0, 0.0), 1.0, esp(15.0)));
    assert_eq!(r.err(), Some(ErroMalha::ValorInvalido));
}

#[test]
fn r26_r27_contorno_fora_da_origem_leva_a_barra_ao_lugar() {
    // A6: contorno deslocado de (1234,5; −321) e no sentido horário: o conjunto sai no lugar do
    // golden (origem da 1ª barra fora de zero), não na origem do plano.
    confere_a("A6");
    let (pedido, plano) = pedido_a("A6");
    let malha = armar(&pedido, &plano).expect("A6");
    let origem = malha.conjuntos[0].novo.origem_m;
    assert!((origem[0] - 0.05625).abs() > 1.0, "origem {origem:?}");
}

#[test]
fn r30_origem_do_plano_nao_finita_e_valor_invalido() {
    let plano = PlanoMalha {
        origem_m: [f64::NAN, 0.0, 0.0],
        ..plano_planta()
    };
    assert_eq!(
        armar(&pedido_base(), &plano).err(),
        Some(ErroMalha::ValorInvalido)
    );
}

#[test]
fn r31_abertura_que_contem_o_contorno_nao_esta_fora() {
    assert!(
        aberturas_fora(&lamina(), &[ret(-100.0, -100.0, 700.0, 500.0)])
            .expect("fora")
            .is_empty()
    );
}

#[test]
fn r33_cobrimento_do_conjunto_e_o_do_pedido() {
    let malha = armar(&pedido_base(), &plano_planta()).expect("A1");
    assert!(!malha.conjuntos.is_empty());
    for c in &malha.conjuntos {
        assert_eq!(c.novo.cobrimento_cm, 5.0);
    }
}

#[test]
fn r34_aco_do_conjunto_e_o_do_pedido() {
    let pedido = PedidoMalha {
        aco: Aco::CA60,
        ..pedido_base()
    };
    let malha = armar(&pedido, &plano_planta()).expect("CA-60");
    assert!(!malha.conjuntos.is_empty());
    for c in &malha.conjuntos {
        assert_eq!(c.novo.aco, Aco::CA60);
    }
}

#[test]
fn r36_barras_por_face_sao_as_barras_e_nao_as_linhas() {
    // A1, direção 1: 27 linhas, mas 36 barras por face (a abertura quebra as linhas).
    let malha = armar(&pedido_base(), &plano_planta()).expect("A1");
    assert_eq!(malha.resumos[0].linhas, 27);
    assert_eq!(malha.resumos[0].barras_por_face, 36);
    assert_eq!(malha.resumos[1].barras_por_face, 38);
}

// ---------- testes que matam os mutantes de borda, passada e centésimos ----------

#[test]
fn direcao_pedida_empate_dentro_da_tolerancia_fica_com_o_primeiro_lado() {
    // Lado de baixo horizontal de (0; 0) a (100; 0). Um canto o separa do lado da direita, de 100,00005 cm a 90,05°
    // (alinha com a direção pedida, módulo 90°, dentro da tolerância), e o contorno fecha em (0; 100). Lados
    // separados (regra M2 da biblioteca): a diferença de comprimento não passa de `tol::COMPRIMENTO`, então vale
    // o primeiro, e a direção pedida sai exatamente horizontal.
    let t = 90.05f64.to_radians();
    let l = 100.000_05;
    let contorno = vec![
        p(0.0, 0.0),
        p(100.0, 0.0),
        p(100.0 + l * t.cos(), l * t.sin()),
        p(0.0, 100.0),
    ];
    let d = direcao_alinhada(&contorno, Some(dir_de(0.0))).expect("pedida");
    assert!(d.y.abs() <= 1e-12 && d.x > 0.0, "{d:?}");
}

#[test]
fn trecho_livre_menor_que_1_cm_nao_vira_barra() {
    // Faixa de 10,5 cm: o trecho livre de cada linha é 10,5 − 2·5 = 0,5 cm. Com mínimo 0, o
    // comprimento efetivo de 1 cm deixa esse trecho de fora; nenhuma barra tem menos de 1 cm.
    let pedido = PedidoDirecao {
        comprimento_minimo_cm: 0.0,
        ..pd(dir_de(0.0), 1.0, esp(15.0))
    };
    let r = barras_da_direcao(&ret(0.0, 0.0, 10.5, 400.0), &[], &pedido).expect("barras");
    assert!(r.linhas > 0);
    assert!(
        r.grupos.iter().all(|g| g.comprimento_cm >= 1.0),
        "{:?}",
        r.grupos
    );
}

#[test]
fn traspasse_arredondado_a_centesimo_de_cm() {
    // 60,004 cm vira 60,00 (dois centésimos, como o protótipo): as barras saem iguais às de 60,00.
    let contorno = ret(0.0, 0.0, 2800.0, 100.0);
    let com = |t: f64| {
        barras_da_direcao(
            &contorno,
            &[],
            &com_emenda(pd(dir_de(0.0), 2.0, esp(15.0)), t, true),
        )
        .expect("barras")
    };
    let a = com(60.004);
    let b = com(60.0);
    assert_eq!(a.grupos, b.grupos);
    assert_eq!(a.emendas, b.emendas);
}

// ---------- rodada 3: propriedade da borda, abertura igual e as linhas T1 da revisão ----------

/// Gerador determinístico (xorshift64): mesmos casos a cada execução, sem crate nova.
struct Sorteio(u64);

impl Sorteio {
    fn proximo(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    /// Número em [0, 1).
    fn uniforme(&mut self) -> f64 {
        (self.proximo() >> 11) as f64 / (1u64 << 53) as f64
    }
}

#[test]
fn propriedades_da_borda_em_200_retangulos_girados() {
    // Retângulo W × H girado, com de 0 a 5 vértices sorteados em cada lado; metade exato, metade
    // arredondado a 0,1 mm. Nenhuma recusa, nenhuma linha vazia, e toda barra tem W − 2·cobrimento
    // ± 0,1 cm (o modelo é `prototipo/varrer_borda.py`).
    let mut sorteio = Sorteio(0x9E37_79B9_7F4A_7C15);
    for i in 0..200 {
        let w = 200.0 + 800.0 * sorteio.uniforme();
        let h = 150.0 + 500.0 * sorteio.uniforme();
        let angulo = 2.0 * PI * sorteio.uniforme();
        let cantos = [p(0.0, 0.0), p(w, 0.0), p(w, h), p(0.0, h)];
        let mut sem_girar: Vec<Ponto2> = Vec::new();
        for k in 0..4 {
            let (a, b) = (cantos[k], cantos[(k + 1) % 4]);
            sem_girar.push(a);
            let extras = [0usize, 1, 2, 5][(sorteio.proximo() % 4) as usize];
            let mut ts: Vec<f64> = (0..extras).map(|_| sorteio.uniforme()).collect();
            ts.sort_by(f64::total_cmp);
            for t in ts {
                sem_girar.push(p(a.x + t * (b.x - a.x), a.y + t * (b.y - a.y)));
            }
        }
        let mut contorno = rot(&sem_girar, angulo);
        if i % 2 == 1 {
            contorno = contorno
                .iter()
                .map(|q| p((q.x * 100.0).round() / 100.0, (q.y * 100.0).round() / 100.0))
                .collect();
        }
        let direcao = direcao_alinhada(&contorno, Some(Vetor2::novo(angulo.cos(), angulo.sin())))
            .expect("direção alinhada");
        let r = barras_da_direcao(&contorno, &[], &pd(direcao, 1.0, esp(15.0)))
            .unwrap_or_else(|e| panic!("retângulo {i}: {e:?}"));
        assert_eq!(r.linhas_vazias, 0, "retângulo {i}: linhas vazias");
        assert_eq!(r.curtos, 0, "retângulo {i}: barras curtas");
        for barra in &r.grupos {
            assert!(
                (barra.comprimento_cm - (w - 10.0)).abs() <= 0.1,
                "retângulo {i}: barra de {} cm, esperado {}",
                barra.comprimento_cm,
                w - 10.0
            );
        }
    }
}

#[test]
fn abertura_igual_ao_contorno_nao_esta_fora() {
    // Abertura igual ao contorno cobre a peça (todos os pontos de prova estão na borda): não é
    // `fora`, que tirava todas as barras.
    assert_eq!(
        aberturas_fora(&lamina(), &[lamina()]).expect("fora"),
        Vec::<usize>::new()
    );
}

#[test]
fn direcao_pedida_oposta_ao_lado_em_trapezio_sai_no_sentido_do_pedido() {
    // T1 N17: o lado de baixo, (1, 0), e o pedido (−1, 0) são opostos; vale o lado virado para o
    // pedido.
    let d = direcao_alinhada(&trapezio(), Some(Vetor2::novo(-1.0, 0.0))).expect("pedida");
    assert!((d.x + 1.0).abs() <= 1e-12 && d.y.abs() <= 1e-12, "{d:?}");
}

#[test]
fn direcao_pedida_oposta_ao_lado_em_triangulo_sai_no_sentido_do_pedido() {
    // T1 N17: o mesmo em triângulo.
    let triangulo = vec![p(0.0, 0.0), p(600.0, 0.0), p(0.0, 300.0)];
    let d = direcao_alinhada(&triangulo, Some(Vetor2::novo(-1.0, 0.0))).expect("pedida");
    assert!((d.x + 1.0).abs() <= 1e-12 && d.y.abs() <= 1e-12, "{d:?}");
}

#[test]
fn direcao_pedida_270_graus_usa_o_lado_alinhado_na_quarta_volta() {
    // T1 N18: o lado de baixo, quase horizontal (0,003°), só se alinha a (0, −1) depois de três
    // quartos de volta. O lado vertical, de 300 cm, não ganha dele (1 000 cm).
    let triangulo = vec![p(0.0, 0.0), p(1000.0, 0.05), p(0.0, 300.0)];
    let d = direcao_alinhada(&triangulo, Some(Vetor2::novo(0.0, -1.0))).expect("pedida");
    assert!(
        (d.x - 5.0e-5).abs() <= 1e-9 && (d.y + 1.0).abs() <= 1e-7,
        "{d:?}"
    );
}

#[test]
fn traspasse_com_dobra_so_na_abertura_e_recusado() {
    // T1 N04 (mutante que só olha a borda): o limite vale para a dobra da abertura sozinha (1 000 cm: 200 cm
    // sobram para o traspasse de 60 com as duas emendas, 240 cm).
    let mut pedido = com_emenda(pd(Vetor2::novo(1.0, 0.0), 1.0, esp(15.0)), 60.0, true);
    pedido.dobra_abertura = DobraDaPonta {
        acrescimo_cm: 1000.0,
        ajuste_cm: 0.0,
    };
    let r = barras_da_direcao(&ret(0.0, 0.0, 2800.0, 100.0), &[], &pedido);
    assert_eq!(r.err(), Some(ErroMalha::Traspasse));
}

#[test]
fn traspasse_com_dobra_so_na_borda_e_recusado() {
    // T1 N05 (mutante que só olha a abertura): o mesmo com a dobra só na borda.
    let mut pedido = com_emenda(pd(Vetor2::novo(1.0, 0.0), 1.0, esp(15.0)), 60.0, true);
    pedido.dobra_borda = DobraDaPonta {
        acrescimo_cm: 1000.0,
        ajuste_cm: 0.0,
    };
    let r = barras_da_direcao(&ret(0.0, 0.0, 2800.0, 100.0), &[], &pedido);
    assert_eq!(r.err(), Some(ErroMalha::Traspasse));
}

#[test]
fn barra_de_1200_cm_exatos_sozinha_nao_emenda_nem_muda_a_passada() {
    // T1 N09: retângulo de 1 210 cm, cobrimento 5: barras de 1 200,00 cm, que não passam de 12 m.
    // Sem emenda, a passada é a da espessura (89 cm para 6 intervalos); com a segunda passada, o
    // passo seria 88/6.
    let pedido = com_emenda(pd(Vetor2::novo(1.0, 0.0), 1.0, esp(15.0)), 60.0, true);
    let r = barras_da_direcao(&ret(0.0, 0.0, 1210.0, 100.0), &[], &pedido).expect("barras");
    assert_eq!(r.emendas, 0);
    assert!((r.passo_cm - 89.0 / 6.0).abs() <= 1e-9, "{}", r.passo_cm);
    assert!(
        r.grupos
            .iter()
            .all(|g| (g.comprimento_cm - 1200.0).abs() <= 1e-9)
    );
}

#[test]
fn barra_de_1200_cm_exatos_nao_e_partida_quando_outra_linha_emenda() {
    // T1 N08: L de 2 500 cm. As linhas de baixo passam de 12 m e emendam; as de cima têm
    // 1 200,00 cm exatos entre as bordas e não podem ser partidas.
    let contorno = vec![
        p(0.0, 0.0),
        p(2500.0, 0.0),
        p(2500.0, 50.0),
        p(1210.0, 50.0),
        p(1210.0, 150.0),
        p(0.0, 150.0),
    ];
    let pedido = com_emenda(pd(Vetor2::novo(1.0, 0.0), 1.0, esp(15.0)), 60.0, true);
    let r = barras_da_direcao(&contorno, &[], &pedido).expect("barras");
    assert!(r.emendas > 0, "as linhas de baixo emendam");
    // As linhas de cima são de borda a borda: um grupo de 1 200 cm com as duas pontas de borda.
    // (Uma peça de 1 200 cm com emenda numa ponta, das linhas de baixo, não conta.)
    let inteiras = r
        .grupos
        .iter()
        .filter(|g| {
            (g.comprimento_cm - 1200.0).abs() <= 1e-9
                && g.ponta_inicio == PontaDaBarra::Borda
                && g.ponta_fim == PontaDaBarra::Borda
        })
        .count();
    assert!(
        inteiras > 0,
        "barra de 1 200 cm, de borda a borda, não partida"
    );
}

/// Pedido de uma direção, sem malha nas faces de dentro, com emenda de traspasse 60 e espessura
/// 15: a D39 (e a D40) em `armar`.
fn pedido_d39(alternadas: bool) -> PedidoMalha {
    PedidoMalha {
        contorno: vec![p(0.0, 0.0), p(2800.0, 0.0), p(3600.0, 400.0), p(0.0, 400.0)],
        aberturas: Vec::new(),
        espessura_cm: 15.0,
        faces: FacesDaMalha::Contorno,
        direcao_1: DirecaoMalha {
            bitola: Bitola::D10,
            regra: esp(15.0),
            traspasse_cm: Some(60.0),
        },
        direcao_2: None,
        dobra_na_borda: false,
        emendas_alternadas: alternadas,
        ..pedido_base()
    }
}

#[test]
fn resumo_da_armar_separa_emendas_de_linhas_coincidentes() {
    // T1 N23 e N24: a D39 tem 58 emendas e 7 linhas coincidentes (casos.txt).
    let malha = armar(&pedido_d39(true), &plano_planta()).expect("armar");
    let r = malha.resumos.first().copied().expect("resumo");
    assert_eq!(r.linhas, 27);
    assert_eq!(r.emendas_por_face, 58);
    assert_eq!(r.coincidentes_por_face, 7);
}

#[test]
fn resumo_da_armar_conta_as_linhas_vazias() {
    // T1 N25: o trapézio a 90° (D11) tem 31 linhas, e 2 delas não têm barra.
    let pedido = PedidoMalha {
        contorno: trapezio(),
        aberturas: Vec::new(),
        angulo_rad: Some(FRAC_PI_2),
        direcao_1: direcao_malha(Bitola::D12_5, esp(20.0)),
        direcao_2: None,
        faces: FacesDaMalha::Contorno,
        dobra_na_borda: false,
        ..pedido_base()
    };
    let malha = armar(&pedido, &plano_planta()).expect("armar");
    let r = malha.resumos.first().copied().expect("resumo");
    assert_eq!(r.linhas, 31);
    assert_eq!(r.linhas_vazias, 2);
}

#[test]
fn armar_sem_alternar_as_emendas_nao_tem_linha_coincidente() {
    // T1 N31: `emendas_alternadas = false` chega ao `armar`; sem alternância não há coincidência.
    let malha = armar(&pedido_d39(false), &plano_planta()).expect("armar");
    assert_eq!(
        malha.resumos.first().map(|r| r.coincidentes_por_face),
        Some(0)
    );
}

#[test]
fn teto_de_barras_conta_as_duas_faces_com_uma_direcao_so() {
    // T1 N35: quadrado de 100 m com um furo que parte as linhas da metade de baixo: mais de
    // 10 000 barras por face, e mais de 20 000 nas duas faces com uma direção só.
    let pedido = PedidoMalha {
        contorno: ret(0.0, 0.0, 10_000.0, 10_000.0),
        aberturas: vec![ret(4_990.0, 100.0, 5_010.0, 5_000.0)],
        faces: FacesDaMalha::Ambas,
        direcao_1: direcao_malha(Bitola::D10, esp(1.0)),
        direcao_2: None,
        dobra_na_borda: false,
        ..pedido_base()
    };
    assert_eq!(
        armar(&pedido, &plano_planta()).err(),
        Some(ErroMalha::MuitasBarras)
    );
}

#[test]
fn direcao_alinhada_nao_parte_o_lado_mais_comprido_com_vertice_no_meio() {
    // Lado de baixo de 1 000 cm com o vértice 0 no meio (500 cm), quase horizontal (0,003°). O lado
    // de cima, de 900 cm, é horizontal: se o de baixo fosse partido, ele ganharia.
    let contorno = vec![
        p(0.0, 0.0),
        p(500.0, 0.025),
        p(1000.0, 0.05),
        p(900.0, 800.0),
        p(0.0, 800.0),
    ];
    let d = direcao_alinhada(&contorno, None).expect("lado mais comprido");
    assert!((d.y - 5.0e-5).abs() <= 1e-7 && d.x > 0.0, "{d:?}");
}

#[test]
fn extremo_de_cima_com_lado_a_menos_de_folga_do_topo_conta() {
    // Lado de 50 cm a 0,1 cm do topo (100 cm), ligado a um pico. A borda sobe só até 99,9: com 100,
    // as linhas seriam de 89 cm, e não de 88,9 (6 intervalos de 14,8167 cm).
    let contorno = vec![
        p(0.0, 0.0),
        p(200.0, 0.0),
        p(200.0, 99.9),
        p(150.0, 99.9),
        p(140.0, 99.0),
        p(130.0, 100.0),
        p(120.0, 99.0),
        p(0.0, 99.0),
    ];
    let r = barras_da_direcao(&contorno, &[], &pd(Vetor2::novo(1.0, 0.0), 1.0, esp(15.0)))
        .expect("barras");
    assert_eq!(r.linhas, 7);
    assert!((r.passo_cm - 88.9 / 6.0).abs() <= 1e-9, "{}", r.passo_cm);
}

#[test]
fn extremo_de_baixo_com_lado_a_menos_de_folga_do_fundo_conta() {
    // Espelho do anterior: o lado de baixo fica a 0,1 cm do fundo (0 cm), ligado a um pico para
    // baixo. A borda sobe a 0,1 cm: com 0, as linhas seriam de 89 cm, e não de 88,9.
    let contorno = vec![
        p(0.0, 0.1),
        p(60.0, 0.1),
        p(120.0, 0.5),
        p(130.0, 0.0),
        p(140.0, 0.5),
        p(200.0, 0.5),
        p(200.0, 100.0),
        p(0.0, 100.0),
    ];
    let r = barras_da_direcao(&contorno, &[], &pd(Vetor2::novo(1.0, 0.0), 1.0, esp(15.0)))
        .expect("barras");
    assert_eq!(r.linhas, 7);
    assert!((r.passo_cm - 88.9 / 6.0).abs() <= 1e-9, "{}", r.passo_cm);
}

#[test]
fn x9_penultima_menor_que_o_traspasse_mais_a_dobra_e_recusada() {
    // Pernas de 5,45 m e traspasse de 1,50 m numa barra de 2 m: a penúltima peça fica com 50 cm, e o
    // mínimo é o traspasse mais a dobra (153,5 cm). Sai `Traspasse`, e não uma peça curta.
    let mut pedido = com_emenda(pd(Vetor2::novo(1.0, 0.0), 1.0, esp(15.0)), 150.0, true);
    pedido.dobra_borda = DobraDaPonta {
        acrescimo_cm: 545.0,
        ajuste_cm: 3.5,
    };
    let r = barras_da_direcao(&ret(0.0, 0.0, 210.0, 100.0), &[], &pedido);
    assert_eq!(r.err(), Some(ErroMalha::Traspasse));
}

// ---------- P01 e P16 (rodada 4: casos sem arquivo, medidos no protótipo) ----------

/// Arredonda a 4 casas, como o `round(x, 4)` do protótipo.
fn casas4(v: f64) -> f64 {
    (v * 1e4).round() / 1e4
}

#[test]
fn p01_base_em_arco_suave_a_direcao_automatica_e_o_eixo_x() {
    // T1 P01: base em arco de 10 trechos de 200 cm, cada um girando 0,08 grau, coordenadas a 4
    // casas, fechada em y = 1 200. O lado mais comprido é o topo: a direção automática sai (1; 0)
    // a 1e-3 (protótipo v3: (1,0; −0,0)), e a passada a 81 linhas. Com o lado comparado ao último
    // trecho, sairia (0,99998; 0,0063).
    let mut contorno = vec![p(0.0, 0.0)];
    for k in 0..10 {
        let t = (0.08 * f64::from(k)).to_radians();
        let ult = *contorno.last().expect("vértice");
        contorno.push(p(
            casas4(ult.x + 200.0 * t.cos()),
            casas4(ult.y + 200.0 * t.sin()),
        ));
    }
    let ult = *contorno.last().expect("vértice");
    contorno.push(p(ult.x, 1200.0));
    contorno.push(p(0.0, 1200.0));
    let d = direcao_alinhada(&contorno, None).expect("direção automática");
    assert!(
        (d.x - 1.0).abs() <= 1e-3 && d.y.abs() <= 1e-3,
        "direção ({}, {})",
        d.x,
        d.y
    );
    let r = barras_da_direcao(&contorno, &[], &pd(d, 1.0, esp(15.0))).expect("barras");
    assert_eq!(r.linhas, 81);
}

#[test]
fn p16_penultima_peca_sem_o_ajuste_da_dobra_recusa_com_traspasse() {
    // T1 P16: 370 × 60, dobra na borda (430; 16), traspasse 174, mínimo 1. As pernas (430 cm
    // a mais) passam de 12 m com a emenda; a peça que sobra fica menor que o traspasse mais o
    // ajuste da dobra: `Traspasse`. Sem o ajuste na penúltima, o protótipo cria a barra.
    let mut pedido = com_emenda(pd(Vetor2::novo(1.0, 0.0), 1.0, esp(15.0)), 174.0, true);
    pedido.comprimento_minimo_cm = 1.0;
    pedido.dobra_borda = DobraDaPonta {
        acrescimo_cm: 430.0,
        ajuste_cm: 16.0,
    };
    let r = barras_da_direcao(&ret(0.0, 0.0, 370.0, 60.0), &[], &pedido);
    assert_eq!(r.err(), Some(ErroMalha::Traspasse));
}

// ---------- mutantes S1b, S2a, S2b e S2c (rodada 4: vivos no primeiro rodízio) ----------

#[test]
fn vertice_reentrante_acima_da_borda_do_extremo_nao_corta_a_barra_do_topo() {
    // S1b: o canto reentrante (590; 399,48) está 0,48 cm acima de b1 = 399,0, e a barra do topo fica
    // a 5 cm abaixo de b1. A cunha em canto agudo (mitra) desce a 392,65 e cortaria a barra; o
    // vértice acima de b1 não entra nas cunhas. Todas as 27 barras ficam inteiras, de 590 cm.
    let contorno = vec![
        p(0.0, 0.0),
        p(600.0, 0.0),
        p(600.0, 400.0),
        p(590.3, 400.0),
        p(590.0, 399.48),
        p(589.7, 400.0),
        p(0.0, 399.0),
    ];
    let r = barras_da_direcao(&contorno, &[], &pd(Vetor2::novo(1.0, 0.0), 1.0, esp(15.0)))
        .expect("barras");
    assert_eq!(r.linhas, 27);
    assert_eq!(r.curtos, 0);
    assert_eq!(r.linhas_vazias, 0);
    for g in &r.grupos {
        assert!(
            (g.comprimento_cm - 590.0).abs() <= 0.01,
            "barra de {} cm na linha {}, esperado 590",
            g.comprimento_cm,
            g.primeira_linha
        );
    }
}

#[test]
fn trecho_de_3_cm_a_2_graus_entra_pelo_afastamento_e_o_lado_de_600_cm_ganha() {
    // S2a e S2b: lado de 600 cm a 30 graus, com um trecho de 3 cm a 32 graus no meio (vértice
    // arredondado). O trecho se afasta 3·sen 2° = 0,10 cm, menos que 0,15 cm: entra no lado. Sem
    // isso, o lado de 400 cm a 0 grau ganharia e a direção sairia a 0 grau.
    let a30 = 30f64.to_radians();
    let a32 = 32f64.to_radians();
    let p1 = p(300.0 * a30.cos(), 300.0 * a30.sin());
    let k = p(p1.x + 3.0 * a32.cos(), p1.y + 3.0 * a32.sin());
    let p3 = p(600.0 * a30.cos(), 600.0 * a30.sin());
    let contorno = vec![p(0.0, 0.0), p1, k, p3, p(p3.x - 400.0, p3.y)];
    let d = direcao_alinhada(&contorno, None).expect("direção automática");
    assert!(
        (d.x - a30.cos()).abs() <= 1e-6 && (d.y - a30.sin()).abs() <= 1e-6,
        "direção ({}, {})",
        d.x,
        d.y
    );
}

#[test]
fn referencia_do_lado_e_o_trecho_mais_comprido_e_nao_o_primeiro() {
    // S2c: lado de baixo de 1 cm a 0 grau, 100 cm a 0 grau e 300 cm a 0,15 grau. Com a referência
    // no trecho mais comprido (100 cm), o de 300 cm não entra: 100·sen 0,15° = 0,26 cm > 0,15 cm.
    // O lado fica em 101 e 300 cm, e o topo de 380 cm ganha: direção (1; 0). Com a referência no 1º
    // trecho (1 cm), o lado inteiro de 401 cm ganharia, com direção a 0,112 grau.
    let a = 0.15f64.to_radians();
    let p3 = p(101.0 + 300.0 * a.cos(), 300.0 * a.sin());
    let contorno = vec![
        p(0.0, 0.0),
        p(1.0, 0.0),
        p(101.0, 0.0),
        p3,
        p(401.0, 200.0),
        p(21.0, 200.0),
    ];
    let d = direcao_alinhada(&contorno, None).expect("direção automática");
    assert!(
        (d.x - 1.0).abs() <= 1e-9 && d.y.abs() <= 1e-9,
        "direção ({}, {})",
        d.x,
        d.y
    );
}

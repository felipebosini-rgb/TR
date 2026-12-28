//! Arquivo dourado da armadura de área (Parte 4A, rodada 3): 360 casos sorteados e a saída do
//! protótipo, com emenda por traspasse, dobras e alinhamento.
//!
//! `tests/dados/malha_dourado.txt` é cópia sem edição de `prototipo/malha_dourado.txt`, gerado por
//! `prototipo/dourado.py` (formato no topo dele). Cada `K` traz o contorno, as aberturas, a
//! direção (`auto` = lado mais comprido, `al:` = alinhada ao ângulo, senão direta), o cobrimento,
//! o diâmetro, a regra, o comprimento mínimo, as dobras de borda e de abertura, o traspasse (ou
//! `-`) e a alternância; a `R` traz as linhas, o passo, as barras curtas, as aberturas fora, as
//! linhas vazias, as emendas e as coincidentes; cada `G` é um grupo, na ordem do protótipo.
//!
//! Tolerâncias: t0 e passo ± 0,001 cm; comprimento ± 0,0001 cm; número de linhas, linha inicial,
//! número de barras, pontas e contagens exatas. Os totais (360 casos e 8 428 grupos) são
//! afirmados.
//!
//! Arquivo de teste de integração: `expect` e índice aqui são asserções.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use aco_lista::encosto::RegraDistribuicao;
use aco_lista::malha::{
    DobraDaPonta, Emenda, PedidoDirecao, PontaDaBarra, aberturas_fora, barras_da_direcao,
    direcao_alinhada,
};
use civil_base::{Ponto2, Vetor2};

const DOURADO: &str = include_str!("dados/malha_dourado.txt");
const CASOS_ESPERADOS: usize = 360;
const GRUPOS_ESPERADOS: usize = 8428;
const TOL_COTA: f64 = 1e-3;
const TOL_L: f64 = 1e-4;

/// Grupo esperado: (primeira linha, n, w, t0, L, pontas, salto).
#[derive(Debug)]
struct GrupoEsperado {
    prim: u32,
    n: u32,
    w: f64,
    t0: f64,
    l: f64,
    p0: PontaDaBarra,
    p1: PontaDaBarra,
    salto: u32,
}

/// Um caso do dourado: entrada e saída do protótipo.
#[derive(Debug)]
struct Caso {
    contorno: Vec<Ponto2>,
    aberturas: Vec<Vec<Ponto2>>,
    pedido: PedidoDirecao,
    linhas: u32,
    passo: f64,
    curtos: u32,
    fora: usize,
    vazias: u32,
    emendas: u32,
    coincidentes: u32,
    grupos: Vec<GrupoEsperado>,
}

fn ponto(par: &str) -> Ponto2 {
    let (x, y) = par.split_once(',').expect("par x,y");
    Ponto2::novo(x.parse::<f64>().expect("x"), y.parse::<f64>().expect("y"))
}

fn anel(texto: &str) -> Vec<Ponto2> {
    texto.split(';').map(ponto).collect()
}

fn ponta(texto: &str) -> PontaDaBarra {
    match texto {
        "B" => PontaDaBarra::Borda,
        "A" => PontaDaBarra::Abertura,
        "E" => PontaDaBarra::Emenda,
        outro => panic!("ponta desconhecida: {outro}"),
    }
}

fn dobra(texto: &str) -> DobraDaPonta {
    let (acr, aj) = texto.split_once(',').expect("acréscimo,ajuste");
    DobraDaPonta {
        acrescimo_cm: acr.parse().expect("acréscimo"),
        ajuste_cm: aj.parse().expect("ajuste"),
    }
}

/// Contorno, aberturas e pedido de um `K`, com a direção já resolvida (alinhada, se for o caso).
fn caso_de(campos: &[&str]) -> (Vec<Ponto2>, Vec<Vec<Ponto2>>, PedidoDirecao) {
    let contorno = anel(campos[11]);
    let aberturas: Vec<Vec<Ponto2>> = campos[12..].iter().map(|f| anel(f)).collect();
    let direcao = if campos[2] == "auto" {
        direcao_alinhada(&contorno, None).expect("lado mais comprido")
    } else if let Some(alvo) = campos[2].strip_prefix("al:") {
        let (ca, sa) = alvo.split_once(',').expect("direção");
        let pedida = Vetor2::novo(ca.parse().expect("ca"), sa.parse().expect("sa"));
        direcao_alinhada(&contorno, Some(pedida)).expect("alinhada")
    } else {
        let (ca, sa) = campos[2].split_once(',').expect("direção");
        Vetor2::novo(ca.parse().expect("ca"), sa.parse().expect("sa"))
    };
    let regra_texto = campos[5];
    let regra = if let Some(esp) = regra_texto.strip_prefix("s:") {
        RegraDistribuicao::Espacamento(esp.parse().expect("espaçamento"))
    } else {
        let q = regra_texto.strip_prefix("q:").expect("quantidade");
        RegraDistribuicao::Quantidade(q.parse().expect("quantidade"))
    };
    let emenda = if campos[9] == "-" {
        None
    } else {
        Some(Emenda {
            traspasse_cm: campos[9].parse().expect("traspasse"),
            alternada: campos[10] == "1",
        })
    };
    let pedido = PedidoDirecao {
        direcao,
        cobrimento_cm: campos[3].parse().expect("cobr"),
        diametro_cm: campos[4].parse().expect("diam"),
        regra,
        comprimento_minimo_cm: campos[6].parse().expect("lmin"),
        dobra_borda: dobra(campos[7]),
        dobra_abertura: dobra(campos[8]),
        emenda,
    };
    (contorno, aberturas, pedido)
}

fn ler_casos() -> Vec<Caso> {
    let mut saida: Vec<Caso> = Vec::new();
    for linha in DOURADO.lines() {
        let campos: Vec<&str> = linha.split('|').collect();
        match campos.first().copied() {
            Some("K") => {
                let (contorno, aberturas, pedido) = caso_de(&campos);
                saida.push(Caso {
                    contorno,
                    aberturas,
                    pedido,
                    linhas: 0,
                    passo: 0.0,
                    curtos: 0,
                    fora: 0,
                    vazias: 0,
                    emendas: 0,
                    coincidentes: 0,
                    grupos: Vec::new(),
                });
            }
            Some("R") => {
                let caso = saida.last_mut().expect("R depois de K");
                caso.linhas = campos[1].parse().expect("n");
                caso.passo = campos[2].parse().expect("passo");
                caso.curtos = campos[3].parse().expect("curtos");
                caso.fora = campos[4].parse().expect("fora");
                caso.vazias = campos[5].parse().expect("vazias");
                caso.emendas = campos[6].parse().expect("emendas");
                caso.coincidentes = campos[7].parse().expect("coincidentes");
            }
            Some("G") => {
                let caso = saida.last_mut().expect("G depois de K");
                caso.grupos.push(GrupoEsperado {
                    prim: campos[1].parse().expect("prim"),
                    n: campos[2].parse().expect("n"),
                    w: campos[3].parse().expect("w"),
                    t0: campos[4].parse().expect("t0"),
                    l: campos[5].parse().expect("L"),
                    p0: ponta(campos[6]),
                    p1: ponta(campos[7]),
                    salto: campos[8].parse().expect("salto"),
                });
            }
            _ => {}
        }
    }
    saida
}

#[test]
fn dourado_tem_360_casos_e_8428_grupos() {
    let casos = ler_casos();
    assert_eq!(casos.len(), CASOS_ESPERADOS);
    let grupos: usize = casos.iter().map(|c| c.grupos.len()).sum();
    assert_eq!(grupos, GRUPOS_ESPERADOS);
}

#[test]
fn dourado_bate_com_o_prototipo_caso_a_caso() {
    for (i, caso) in ler_casos().iter().enumerate() {
        let r = barras_da_direcao(&caso.contorno, &caso.aberturas, &caso.pedido)
            .unwrap_or_else(|e| panic!("caso {}: {e:?}", i + 1));
        assert_eq!(r.linhas, caso.linhas, "caso {}: linhas", i + 1);
        assert!(
            (r.passo_cm - caso.passo).abs() <= TOL_COTA,
            "caso {}: passo {} != {}",
            i + 1,
            r.passo_cm,
            caso.passo
        );
        assert_eq!(r.curtos, caso.curtos, "caso {}: curtos", i + 1);
        assert_eq!(
            r.linhas_vazias,
            caso.vazias,
            "caso {}: linhas vazias",
            i + 1
        );
        assert_eq!(r.emendas, caso.emendas, "caso {}: emendas", i + 1);
        assert_eq!(
            r.emendas_coincidentes,
            caso.coincidentes,
            "caso {}: coincidentes",
            i + 1
        );
        assert_eq!(
            r.grupos.len(),
            caso.grupos.len(),
            "caso {}: número de grupos",
            i + 1
        );
        for (g, e) in r.grupos.iter().zip(caso.grupos.iter()) {
            assert_eq!(g.primeira_linha, e.prim, "caso {}: linha", i + 1);
            assert_eq!(g.n, e.n, "caso {}: barras do grupo", i + 1);
            assert!(
                (g.w_cm - e.w).abs() <= TOL_COTA,
                "caso {}: w {} != {}",
                i + 1,
                g.w_cm,
                e.w
            );
            assert!(
                (g.t0_cm - e.t0).abs() <= TOL_COTA,
                "caso {}: t0 {} != {}",
                i + 1,
                g.t0_cm,
                e.t0
            );
            assert!(
                (g.comprimento_cm - e.l).abs() <= TOL_L,
                "caso {}: L {} != {}",
                i + 1,
                g.comprimento_cm,
                e.l
            );
            assert_eq!(g.ponta_inicio, e.p0, "caso {}: ponta de início", i + 1);
            assert_eq!(g.ponta_fim, e.p1, "caso {}: ponta de fim", i + 1);
            assert_eq!(g.salto, e.salto, "caso {}: salto", i + 1);
        }
        let fora = aberturas_fora(&caso.contorno, &caso.aberturas)
            .expect("aberturas_fora do caso")
            .len();
        assert_eq!(fora, caso.fora, "caso {}: aberturas fora", i + 1);
    }
}

/// Mais da metade na seção e barra longa dos 360 casos, do gerente (`prototipo/gerente/
/// secao_dos_casos.py`): uma linha por `K`, na mesma ordem, com o nome, 0/1 de cada e o pior par.
/// Só as duas colunas 0/1 são comparadas. Espera 9 casos com mais da metade e 114 com barra longa.
#[test]
fn secao_e_barra_longa_dos_360_casos() {
    const SECAO: &str = include_str!("dados/malha_secao.txt");
    let esperados: Vec<Vec<&str>> = SECAO
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| l.split('|').collect())
        .collect();
    assert_eq!(
        esperados.len(),
        CASOS_ESPERADOS,
        "linhas do malha_secao.txt"
    );
    let mut mais_da_metade = 0usize;
    let mut barra_longa = 0usize;
    let mut i = 0usize;
    for linha in DOURADO.lines() {
        let campos: Vec<&str> = linha.split('|').collect();
        if campos.first().copied() != Some("K") {
            continue;
        }
        let esperado = &esperados[i];
        assert_eq!(esperado[0], campos[1], "caso {}: nome", i + 1);
        let (contorno, aberturas, pedido) = caso_de(&campos);
        let r = barras_da_direcao(&contorno, &aberturas, &pedido)
            .unwrap_or_else(|e| panic!("caso {}: {e:?}", i + 1));
        let mais = esperado[1] == "1";
        let longa = esperado[2] == "1";
        assert_eq!(
            r.mais_da_metade_na_secao,
            mais,
            "caso {}: mais da metade",
            i + 1
        );
        assert_eq!(r.barra_longa, longa, "caso {}: barra longa", i + 1);
        mais_da_metade += usize::from(mais);
        barra_longa += usize::from(longa);
        i += 1;
    }
    assert_eq!(i, CASOS_ESPERADOS, "casos do dourado");
    assert_eq!(mais_da_metade, 9, "casos com mais da metade");
    assert_eq!(barra_longa, 114, "casos com barra longa");
}

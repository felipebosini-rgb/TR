//! Arquivo dourado dos cortes automáticos de uma peça armada (Parte 7D1): 22 peças e 55 cortes do
//! protótipo do diretor (`cortes_peca.py`, 24/12/2026), com invariância a giro e a UTM, embaralhamento
//! dos conjuntos e casos degenerados.
//!
//! `tests/dados/cortes_peca_dourado.txt` é cópia sem edição de `prototipo/cortes_peca_dourado.txt`,
//! gerada por `prototipo/dourado.py`. Linhas: `T|nome|tipo`; `J|pos|diam_m|c_cm|esp` (`esp` é `None`
//! sem espaçamento); `B|x|y|z|…` (um eixo de barra, pontos em sequência); `K|papel|V|ax|ay|bx|by|prof|z0|z1`
//! ou `K|papel|H|z|prof|x0|x1|y0|y1`; `X|i,j,…` os conjuntos vistos pelo corte, na ordem do protótipo.
//!
//! Tolerância: planos com 2e-6 m (coordenadas, profundidade e cotas). Papéis, ordem, número de cortes
//! e conjuntos vistos são exatos. Os totais (22 peças e 55 cortes) são afirmados.
//!
//! Arquivo de teste de integração: `expect`, `panic` e índice aqui são asserções.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use aco_lista::corte::{ConjuntoBarras, ConjuntoNoCorte, cortar};
use aco_lista::cortes_da_peca::{
    CorteProposto, ErroCortesDaPeca, PlanoProposto, TipoDaPeca, cortes_da_peca,
};

const DOURADO: &str = include_str!("dados/cortes_peca_dourado.txt");
const TOL: f64 = 2e-6;
const PECAS_ESPERADAS: usize = 22;
const CORTES_ESPERADOS: usize = 55;
const PECAS_GIRADAS_ESPERADAS: usize = 12;
const GIROS_GRAUS: [f64; 2] = [33.0, 201.0];
const TRANSLACAO_UTM: [f64; 3] = [650_000.0, 7_000_000.0, 300.0];

/// Corte esperado, na ordem do protótipo.
struct Esperado {
    papel: String,
    plano: PlanoProposto,
    vistos: Vec<usize>,
}

/// Peça do dourado: nome, tipo, conjuntos e cortes do protótipo.
struct Peca {
    nome: String,
    tipo: TipoDaPeca,
    conjuntos: Vec<ConjuntoBarras>,
    cortes: Vec<Esperado>,
}

fn tipo_de(texto: &str) -> TipoDaPeca {
    match texto {
        "pilar" => TipoDaPeca::Pilar,
        "viga" => TipoDaPeca::Viga,
        "laje" => TipoDaPeca::Laje,
        "sapata" => TipoDaPeca::Sapata,
        "muro" => TipoDaPeca::Muro,
        "parede" => TipoDaPeca::Parede,
        outro => panic!("tipo de peça desconhecido: {outro}"),
    }
}

fn numero(texto: &str) -> f64 {
    texto.parse().expect("número do dourado")
}

fn ler_dourado(texto: &str) -> Vec<Peca> {
    let mut pecas: Vec<Peca> = Vec::new();
    for linha in texto.lines() {
        let campos: Vec<&str> = linha.split('|').collect();
        match campos.as_slice() {
            ["T", nome, tipo] => pecas.push(Peca {
                nome: (*nome).to_owned(),
                tipo: tipo_de(tipo),
                conjuntos: Vec::new(),
                cortes: Vec::new(),
            }),
            ["J", pos, diam, c_cm, esp] => {
                let peca = pecas.last_mut().expect("J depois de T");
                peca.conjuntos.push(ConjuntoBarras {
                    pos: pos.parse().expect("N"),
                    diametro_m: numero(diam),
                    c_unt_cm: c_cm.parse().expect("comprimento"),
                    espacamento_cm: if *esp == "None" {
                        None
                    } else {
                        Some(numero(esp))
                    },
                    barras: Vec::new(),
                });
            }
            ["B", resto @ ..] => {
                let valores: Vec<f64> = resto.iter().map(|s| numero(s)).collect();
                let barra: Vec<[f64; 3]> = valores
                    .chunks(3)
                    .map(|c| match c {
                        [x, y, z] => [*x, *y, *z],
                        _ => panic!("ponto sem três coordenadas"),
                    })
                    .collect();
                let peca = pecas.last_mut().expect("B depois de T");
                let conjunto = peca.conjuntos.last_mut().expect("B depois de J");
                conjunto.barras.push(barra);
            }
            ["K", papel, "V", ax, ay, bx, by, prof, z0, z1] => {
                let plano = PlanoProposto::Vertical {
                    a: [numero(ax), numero(ay)],
                    b: [numero(bx), numero(by)],
                    profundidade: numero(prof),
                    cotas: [numero(z0), numero(z1)],
                };
                pecas
                    .last_mut()
                    .expect("K depois de T")
                    .cortes
                    .push(Esperado {
                        papel: (*papel).to_owned(),
                        plano,
                        vistos: Vec::new(),
                    });
            }
            ["K", papel, "H", z, prof, x0, x1, y0, y1] => {
                let plano = PlanoProposto::Planta {
                    z: numero(z),
                    profundidade: numero(prof),
                    janela: [numero(x0), numero(x1), numero(y0), numero(y1)],
                };
                pecas
                    .last_mut()
                    .expect("K depois de T")
                    .cortes
                    .push(Esperado {
                        papel: (*papel).to_owned(),
                        plano,
                        vistos: Vec::new(),
                    });
            }
            ["X", lista] => {
                let vistos: Vec<usize> = if lista.is_empty() {
                    Vec::new()
                } else {
                    lista
                        .split(',')
                        .map(|i| i.parse().expect("índice"))
                        .collect()
                };
                let corte = pecas
                    .last_mut()
                    .and_then(|p| p.cortes.last_mut())
                    .expect("X depois de K");
                corte.vistos = vistos;
            }
            _ => {}
        }
    }
    pecas
}

fn achar<'a>(pecas: &'a [Peca], nome: &str) -> &'a Peca {
    pecas
        .iter()
        .find(|p| p.nome == nome)
        .unwrap_or_else(|| panic!("peça {nome} não está no dourado"))
}

/// Maior diferença entre dois planos do mesmo tipo; infinito se os tipos não batem.
fn desvio(obtido: &PlanoProposto, esperado: &PlanoProposto) -> f64 {
    match (obtido, esperado) {
        (
            PlanoProposto::Vertical {
                a: a1,
                b: b1,
                profundidade: p1,
                cotas: c1,
            },
            PlanoProposto::Vertical {
                a: a2,
                b: b2,
                profundidade: p2,
                cotas: c2,
            },
        ) => {
            let mut maior = (p1 - p2).abs();
            for i in 0..2 {
                maior = maior
                    .max((a1[i] - a2[i]).abs())
                    .max((b1[i] - b2[i]).abs())
                    .max((c1[i] - c2[i]).abs());
            }
            maior
        }
        (
            PlanoProposto::Planta {
                z: z1,
                profundidade: p1,
                janela: j1,
            },
            PlanoProposto::Planta {
                z: z2,
                profundidade: p2,
                janela: j2,
            },
        ) => {
            let mut maior = (z1 - z2).abs().max((p1 - p2).abs());
            for i in 0..4 {
                maior = maior.max((j1[i] - j2[i]).abs());
            }
            maior
        }
        _ => f64::INFINITY,
    }
}

/// Conjuntos vistos por um plano, com o corte de verdade (índice em `conjuntos`).
fn vistos_de(plano: &PlanoProposto, conjuntos: &[ConjuntoBarras]) -> Vec<usize> {
    let pl = plano.plano().expect("plano do dourado");
    cortar(conjuntos, &pl).iter().map(|c| c.indice).collect()
}

/// Resumo de cada corte: (conjuntos vistos, pontos cortados, linhas), como o `meta.py` do protótipo.
fn resumo(cortes: &[CorteProposto], conjuntos: &[ConjuntoBarras]) -> Vec<(usize, usize, usize)> {
    cortes
        .iter()
        .map(|c| {
            let pl = c.plano.plano().expect("plano proposto");
            let vis: Vec<ConjuntoNoCorte> = cortar(conjuntos, &pl);
            let pontos = vis.iter().map(|v| v.cortados.len()).sum();
            let linhas = vis
                .iter()
                .map(|v| v.linhas.len() + v.linhas_cortadas.len())
                .sum();
            (vis.len(), pontos, linhas)
        })
        .collect()
}

/// Giro em torno de z (graus, anti-horário) e soma da translação UTM, ponto a ponto.
fn girar_e_transladar(conjuntos: &[ConjuntoBarras], graus: f64) -> Vec<ConjuntoBarras> {
    let (seno, cosseno) = graus.to_radians().sin_cos();
    let [tx, ty, tz] = TRANSLACAO_UTM;
    conjuntos
        .iter()
        .map(|c| {
            let mut girado = c.clone();
            girado.barras = c
                .barras
                .iter()
                .map(|b| {
                    b.iter()
                        .map(|p| {
                            let [x, y, z] = *p;
                            [
                                cosseno * x - seno * y + tx,
                                seno * x + cosseno * y + ty,
                                z + tz,
                            ]
                        })
                        .collect()
                })
                .collect();
            girado
        })
        .collect()
}

fn girada_ok(nome: &str) -> bool {
    nome != "pilar_espera" && !nome.starts_with("sapata") && !nome.starts_with("laje")
}

#[test]
fn dourado_passa_inteiro() {
    let pecas = ler_dourado(DOURADO);
    assert_eq!(pecas.len(), PECAS_ESPERADAS);
    let total: usize = pecas.iter().map(|p| p.cortes.len()).sum();
    assert_eq!(total, CORTES_ESPERADOS);
    let mut maior = 0.0_f64;
    for peca in &pecas {
        let obtidos = cortes_da_peca(peca.tipo, &peca.conjuntos)
            .unwrap_or_else(|e| panic!("{}: {e}", peca.nome));
        assert_eq!(
            obtidos.len(),
            peca.cortes.len(),
            "{}: nº de cortes",
            peca.nome
        );
        for (ob, es) in obtidos.iter().zip(&peca.cortes) {
            assert_eq!(ob.papel, es.papel, "{}: papel", peca.nome);
            let d = desvio(&ob.plano, &es.plano);
            assert!(d <= TOL, "{} / {}: plano difere {d}", peca.nome, es.papel);
            maior = maior.max(d);
            assert_eq!(
                vistos_de(&ob.plano, &peca.conjuntos),
                es.vistos,
                "{} / {}: conjuntos vistos",
                peca.nome,
                es.papel
            );
        }
    }
    assert!(maior <= TOL, "maior desvio {maior}");
}

#[test]
fn girada_e_em_utm_mantem_cortes_e_contagens() {
    let pecas = ler_dourado(DOURADO);
    let girar: Vec<&Peca> = pecas.iter().filter(|p| girada_ok(&p.nome)).collect();
    assert_eq!(girar.len(), PECAS_GIRADAS_ESPERADAS);
    for peca in girar {
        let base_cortes = cortes_da_peca(peca.tipo, &peca.conjuntos).expect("base");
        let base = resumo(&base_cortes, &peca.conjuntos);
        for graus in GIROS_GRAUS {
            let giradas = girar_e_transladar(&peca.conjuntos, graus);
            let cortes = cortes_da_peca(peca.tipo, &giradas)
                .unwrap_or_else(|e| panic!("{} a {graus}°: {e}", peca.nome));
            assert_eq!(
                cortes.len(),
                base_cortes.len(),
                "{} a {graus}°: nº de cortes",
                peca.nome
            );
            assert_eq!(resumo(&cortes, &giradas), base, "{} a {graus}°", peca.nome);
        }
    }
}

#[test]
fn com_conjuntos_embaralhados_todos_aparecem() {
    let pecas = ler_dourado(DOURADO);
    for peca in &pecas {
        let mut embaralhados = peca.conjuntos.clone();
        embaralhados.reverse();
        if embaralhados.len() > 1 {
            embaralhados.rotate_left(1);
        }
        let cortes = cortes_da_peca(peca.tipo, &embaralhados)
            .unwrap_or_else(|e| panic!("{}: {e}", peca.nome));
        let mut uniao = std::collections::BTreeSet::new();
        for c in &cortes {
            let pl = c.plano.plano().expect("plano");
            uniao.extend(cortar(&embaralhados, &pl).iter().map(|v| v.indice));
        }
        assert_eq!(
            uniao.len(),
            embaralhados.len(),
            "{}: conjuntos sem corte",
            peca.nome
        );
    }
}

#[test]
fn zonas_da_viga_e_do_pilar() {
    let pecas = ler_dourado(DOURADO);
    let viga = achar(&pecas, "viga_zonas");
    let cortes = cortes_da_peca(viga.tipo, &viga.conjuntos).expect("viga");
    let papeis: Vec<&str> = cortes.iter().map(|c| c.papel.as_str()).collect();
    assert_eq!(
        papeis,
        ["longitudinal", "seção início", "seção meio", "seção fim"]
    );
    let esperados = [
        ("seção início", 10.0),
        ("seção meio", 15.0),
        ("seção fim", 6.7),
    ];
    for (papel, esp) in esperados {
        let corte = cortes
            .iter()
            .find(|c| c.papel == papel)
            .expect("seção da viga");
        let pl = corte.plano.plano().expect("plano");
        let achou = cortar(&viga.conjuntos, &pl)
            .iter()
            .filter_map(|v| v.espacamento_cm)
            .any(|e| (e - esp).abs() < 1e-9);
        assert!(achou, "{papel} não mostra c/{esp} cm");
    }
    let pilar = achar(&pecas, "pilar_zonas");
    let cortes = cortes_da_peca(pilar.tipo, &pilar.conjuntos).expect("pilar");
    let papeis: Vec<&str> = cortes.iter().map(|c| c.papel.as_str()).collect();
    assert_eq!(papeis, ["elevação", "seção meio", "seção base"]);
}

#[test]
fn vista_complementar_mostra_a_barra_de_cima() {
    // Sapata sem arranque: malha horizontal a cota 0, e uma barra horizontal a 1 m de altura, longe
    // da malha (y = 5 m). A planta (até 1 cm acima da malha) não a pega, e a seção do meio também
    // não: ela só aparece na vista complementar, que é o último corte.
    let malha: Vec<Vec<[f64; 3]>> = (0..5)
        .map(|i| {
            let y = 0.1 + 0.2 * f64::from(i);
            vec![[0.0, y, 0.0], [2.0, y, 0.0]]
        })
        .collect();
    let alta = vec![vec![[0.0, 5.0, 1.0], [2.0, 5.0, 1.0]]];
    let conjuntos = vec![conjunto(malha, 0.01, 1), conjunto(alta, 0.01, 2)];
    let cortes = cortes_da_peca(TipoDaPeca::Sapata, &conjuntos).expect("sapata");
    let ultimo = cortes.last().expect("há cortes");
    assert_eq!(ultimo.papel, "vista complementar");
    assert!(
        vistos_de(&ultimo.plano, &conjuntos).contains(&1),
        "a complementar não mostra a barra de cima"
    );
    for c in &cortes[..cortes.len() - 1] {
        assert!(
            !vistos_de(&c.plano, &conjuntos).contains(&1),
            "{} mostra a barra de cima",
            c.papel
        );
    }
}

#[test]
fn arranque_pega_a_barra_solta_e_nao_ha_complementar() {
    // Malha horizontal a cota 0, arranque em pé (trechos de 0,6 m) e uma barra vertical curta e solta,
    // longe da malha e do arranque (x = 5 m, y = 5 m, cota 0,5 a 0,65 m; abaixo do limite de trecho em
    // pé). Com arranque, a seção leva a extensão de todas as barras acima da planta, e por isso mostra
    // a barra solta (é a regra do protótipo). Sem complementar.
    let malha: Vec<Vec<[f64; 3]>> = (0..5)
        .map(|i| {
            let y = 0.1 + 0.2 * f64::from(i);
            vec![[0.0, y, 0.0], [2.0, y, 0.0]]
        })
        .collect();
    let arranque: Vec<Vec<[f64; 3]>> = (0..3)
        .map(|i| {
            let y = 0.3 + 0.2 * f64::from(i);
            vec![[0.5, y, 0.0], [0.5, y, 0.6]]
        })
        .collect();
    let solta = vec![vec![[5.0, 5.0, 0.5], [5.0, 5.0, 0.65]]];
    let conjuntos = vec![
        conjunto(malha, 0.01, 1),
        conjunto(arranque, 0.01, 2),
        conjunto(solta, 0.01, 3),
    ];
    let cortes = cortes_da_peca(TipoDaPeca::Sapata, &conjuntos).expect("sapata");
    assert!(cortes.iter().all(|c| c.papel != "vista complementar"));
    let secao = cortes
        .iter()
        .find(|c| c.papel == "seção")
        .expect("seção do arranque");
    assert!(
        vistos_de(&secao.plano, &conjuntos).contains(&2),
        "a seção não mostra a barra solta"
    );
}

#[test]
fn degenerados_nunca_entram_em_panico() {
    let tipos = [
        TipoDaPeca::Pilar,
        TipoDaPeca::Viga,
        TipoDaPeca::Laje,
        TipoDaPeca::Sapata,
        TipoDaPeca::Muro,
        TipoDaPeca::Parede,
    ];
    let vazio: Vec<ConjuntoBarras> = Vec::new();
    let um_ponto = vec![conjunto(vec![vec![[0.0, 0.0, 0.0]]], 0.01, 1)];
    let nao_finito = vec![conjunto(
        vec![vec![[f64::NAN, 0.0, 0.0], [1.0, 0.0, 0.0]]],
        0.01,
        1,
    )];
    let diam_nan = vec![conjunto(
        vec![vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]]],
        f64::NAN,
        1,
    )];
    let diam_zero = vec![conjunto(
        vec![vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]]],
        0.0,
        1,
    )];
    let diam_neg = vec![conjunto(
        vec![vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]]],
        -0.01,
        1,
    )];
    let so_vertical = vec![conjunto(
        vec![vec![[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]],
        0.01,
        1,
    )];
    let so_horizontal = vec![conjunto(
        vec![vec![[0.0, 0.0, 1.0], [1.0, 0.0, 1.0]]],
        0.01,
        1,
    )];
    for tipo in tipos {
        for caso in [
            &vazio,
            &um_ponto,
            &nao_finito,
            &diam_nan,
            &diam_zero,
            &diam_neg,
        ] {
            assert_eq!(
                cortes_da_peca(tipo, caso),
                Err(ErroCortesDaPeca::SemBarras),
                "{tipo:?}"
            );
        }
        for caso in [&so_vertical, &so_horizontal] {
            let cortes = cortes_da_peca(tipo, caso).unwrap_or_else(|e| panic!("{tipo:?}: {e}"));
            assert!(!cortes.is_empty(), "{tipo:?}: sem corte para a barra única");
            let mut uniao = std::collections::BTreeSet::new();
            for c in &cortes {
                let pl = c.plano.plano().expect("plano");
                uniao.extend(cortar(caso, &pl).iter().map(|v| v.indice));
            }
            assert_eq!(uniao.len(), 1, "{tipo:?}: a barra única não aparece");
        }
    }
}

#[test]
fn mensagem_de_erro_em_portugues() {
    assert_eq!(
        ErroCortesDaPeca::SemBarras.to_string(),
        "a peça não tem barra válida para cortar"
    );
}

fn conjunto(barras: Vec<Vec<[f64; 3]>>, diametro_m: f64, pos: u32) -> ConjuntoBarras {
    ConjuntoBarras {
        pos,
        diametro_m,
        c_unt_cm: 100,
        espacamento_cm: None,
        barras,
    }
}

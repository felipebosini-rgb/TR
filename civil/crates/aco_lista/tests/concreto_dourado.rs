//! Arquivo dourado do contorno do concreto no corte (Parte C1a, regra v2): cenas densas e a saída do protótipo.
//!
//! `tests/dados/concreto_dourado.txt` é cópia sem edição de `prototipo/concreto_dourado.txt`, gerado
//! por `prototipo/dourado_concreto.py` (diretor, v2). Cada `CENA … FIM` traz o plano, as peças
//! (`PECA`, `SOLIDO`, `ABERTURA`, `FACE`) e o esperado: `RES indice soltas` (`soltas` é `pontas_soltas`)
//! seguido das `PL F|A u,v;…` dele. Compara nº de resultados, `peca`, `pontas_soltas`, nº de polilinhas,
//! `fechada`, nº de pontos e cada coordenada a até 4,5e-7 m, na ordem do arquivo.
//!
//! Os totais (428 cenas, 418 resultados, 543 polilinhas, 21 abertas) são afirmados: um leitor que
//! lê zero cenas não passa.
//!
//! Arquivo de teste de integração: `expect` e índice aqui são asserções (as opções
//! `allow-*-in-tests` do clippy só cobrem `#[cfg(test)]`, não a pasta `tests/`).
#![allow(clippy::expect_used, clippy::indexing_slicing)]

use aco_lista::concreto::{FaceConcreto, Laco, PecaConcreto, cortar_concreto};
use aco_lista::corte::PlanoDeCorte;

const DOURADO: &str = include_str!("dados/concreto_dourado.txt");
const TOL: f64 = 0.00000045;
const CENAS_ESPERADAS: usize = 428;
const RESULTADOS_ESPERADOS: usize = 418;
const POLILINHAS_ESPERADAS: usize = 543;
const ABERTAS_ESPERADAS: usize = 21;

/// Um resultado esperado: `RES` e as `PL` que vêm depois dele.
#[derive(Debug)]
struct Resultado {
    peca: usize,
    soltas: usize,
    polilinhas: Vec<(bool, Vec<[f64; 2]>)>,
}

/// Uma cena do arquivo, já montada para o corte.
struct Cena {
    nome: String,
    plano: PlanoDeCorte,
    pecas: Vec<PecaConcreto>,
    esperado: Vec<Resultado>,
}

/// Cena em montagem: as linhas da cena vão entrando até o `FIM`.
#[derive(Default)]
struct Montagem {
    nome: String,
    plano: Option<PlanoDeCorte>,
    pecas: Vec<PecaConcreto>,
    esperado: Vec<Resultado>,
    /// `true` quando a última lista de sólidos aberta é de `ABERTURA` (e não de `SOLIDO`).
    na_abertura: bool,
}

fn num(texto: &str) -> Result<f64, String> {
    texto
        .parse::<f64>()
        .map_err(|e| format!("número inválido «{texto}»: {e}"))
}

fn inteiro(texto: &str) -> Result<usize, String> {
    texto
        .parse::<usize>()
        .map_err(|e| format!("inteiro inválido «{texto}»: {e}"))
}

fn ponto3(texto: &str) -> Result<[f64; 3], String> {
    let c: Vec<f64> = texto.split(',').map(num).collect::<Result<_, _>>()?;
    match c.as_slice() {
        [x, y, z] => Ok([*x, *y, *z]),
        _ => Err(format!("ponto com {} coordenadas: «{texto}»", c.len())),
    }
}

fn ponto2(texto: &str) -> Result<[f64; 2], String> {
    let c: Vec<f64> = texto.split(',').map(num).collect::<Result<_, _>>()?;
    match c.as_slice() {
        [u, v] => Ok([*u, *v]),
        _ => Err(format!("ponto com {} coordenadas: «{texto}»", c.len())),
    }
}

fn laco(texto: &str) -> Result<Laco, String> {
    texto.split(';').map(ponto3).collect()
}

fn face(texto: &str) -> Result<FaceConcreto, String> {
    texto.split('|').map(laco).collect()
}

fn plano(resto: &str) -> Result<PlanoDeCorte, String> {
    let c: Vec<&str> = resto.split_whitespace().collect();
    match c.as_slice() {
        ["V", ax, ay, bx, by, prof, zmin, zmax] => {
            let cotas = if *zmin == "-" {
                None
            } else {
                Some([num(zmin)?, num(zmax)?])
            };
            PlanoDeCorte::vertical(
                [num(ax)?, num(ay)?],
                [num(bx)?, num(by)?],
                num(prof)?,
                cotas,
            )
            .map_err(|e| e.to_string())
        }
        ["H", z, prof, u0, u1, v0, v1] => {
            let janela = if *u0 == "-" {
                None
            } else {
                Some([num(u0)?, num(u1)?, num(v0)?, num(v1)?])
            };
            PlanoDeCorte::horizontal(num(z)?, num(prof)?, janela).map_err(|e| e.to_string())
        }
        _ => Err(format!("PLANO inválido: {c:?}")),
    }
}

/// Fecha a cena em montagem; falta de `PLANO` é erro de arquivo.
fn fechar(m: Montagem) -> Result<Cena, String> {
    let nome = m.nome.clone();
    Ok(Cena {
        plano: m.plano.ok_or_else(|| format!("{nome}: sem PLANO"))?,
        nome,
        pecas: m.pecas,
        esperado: m.esperado,
    })
}

/// Lê todas as cenas do arquivo dourado. Erro com o número da linha.
fn ler_cenas(texto: &str) -> Result<Vec<Cena>, String> {
    let mut cenas = Vec::new();
    let mut atual: Option<Montagem> = None;
    for (n, linha) in texto.lines().enumerate().map(|(i, l)| (i + 1, l)) {
        let linha = linha.trim_end();
        if linha.is_empty() || linha.starts_with('#') {
            continue;
        }
        let erro = |e: String| format!("linha {n}: {e}");
        let (chave, resto) = linha.split_once(' ').unwrap_or((linha, ""));
        if chave == "CENA" {
            if atual.is_some() {
                return Err(erro("CENA sem FIM antes".to_owned()));
            }
            atual = Some(Montagem {
                nome: resto.to_owned(),
                ..Montagem::default()
            });
            continue;
        }
        if chave == "FIM" {
            let m = atual
                .take()
                .ok_or_else(|| erro("FIM sem CENA".to_owned()))?;
            cenas.push(fechar(m).map_err(erro)?);
            continue;
        }
        let m = atual
            .as_mut()
            .ok_or_else(|| erro(format!("«{chave}» fora de CENA")))?;
        match chave {
            "PLANO" => m.plano = Some(plano(resto).map_err(erro)?),
            "PECA" => m.pecas.push(PecaConcreto::default()),
            "SOLIDO" | "ABERTURA" => {
                let peca = m
                    .pecas
                    .last_mut()
                    .ok_or_else(|| erro("sólido antes de PECA".to_owned()))?;
                m.na_abertura = chave == "ABERTURA";
                if m.na_abertura {
                    peca.aberturas.push(Vec::new());
                } else {
                    peca.solidos.push(Vec::new());
                }
            }
            "FACE" => {
                let peca = m
                    .pecas
                    .last_mut()
                    .ok_or_else(|| erro("FACE antes de PECA".to_owned()))?;
                let lista = if m.na_abertura {
                    peca.aberturas.last_mut()
                } else {
                    peca.solidos.last_mut()
                };
                let lista = lista.ok_or_else(|| erro("FACE antes de SOLIDO".to_owned()))?;
                lista.push(face(resto).map_err(erro)?);
            }
            "RES" => {
                let c: Vec<&str> = resto.split_whitespace().collect();
                let [indice, soltas] = c.as_slice() else {
                    return Err(erro(format!("RES com {} campos", c.len())));
                };
                m.esperado.push(Resultado {
                    peca: inteiro(indice).map_err(erro)?,
                    soltas: inteiro(soltas).map_err(erro)?,
                    polilinhas: Vec::new(),
                });
            }
            "PL" => {
                let mut partes = resto.splitn(2, ' ');
                let fechada = match partes.next() {
                    Some("F") => true,
                    Some("A") => false,
                    outro => return Err(erro(format!("PL com flag «{outro:?}»"))),
                };
                let pontos = partes.next().unwrap_or("");
                let pts: Vec<[f64; 2]> = if pontos.is_empty() {
                    Vec::new()
                } else {
                    pontos
                        .split(';')
                        .map(ponto2)
                        .collect::<Result<_, _>>()
                        .map_err(erro)?
                };
                let res = m
                    .esperado
                    .last_mut()
                    .ok_or_else(|| erro("PL antes de RES".to_owned()))?;
                res.polilinhas.push((fechada, pts));
            }
            outro => return Err(erro(format!("linha desconhecida «{outro}»"))),
        }
    }
    if atual.is_some() {
        return Err("arquivo acaba com CENA sem FIM".to_owned());
    }
    Ok(cenas)
}

fn perto(a: f64, b: f64) -> bool {
    (a - b).abs() <= TOL
}

/// Roda uma cena e confere tudo contra o esperado. Devolve (resultados, polilinhas, abertas).
fn conferir_cena(cena: &Cena) -> (usize, usize, usize) {
    let obtido = cortar_concreto(&cena.pecas, &cena.plano);
    let nome = &cena.nome;
    assert_eq!(
        obtido.len(),
        cena.esperado.len(),
        "{nome}: nº de resultados"
    );
    let mut polilinhas = 0;
    let mut abertas = 0;
    for (o, e) in obtido.iter().zip(&cena.esperado) {
        assert_eq!(o.peca, e.peca, "{nome}: peça");
        assert_eq!(o.pontas_soltas, e.soltas, "{nome}: pontas soltas");
        assert_eq!(
            o.polilinhas.len(),
            e.polilinhas.len(),
            "{nome}: nº de polilinhas"
        );
        for (po, (fechada, pontos)) in o.polilinhas.iter().zip(&e.polilinhas) {
            assert_eq!(po.fechada, *fechada, "{nome}: fechada");
            assert_eq!(po.pontos.len(), pontos.len(), "{nome}: nº de pontos");
            for (k, (a, b)) in po.pontos.iter().zip(pontos).enumerate() {
                assert!(
                    perto(a[0], b[0]) && perto(a[1], b[1]),
                    "{nome}: ponto {k}: {a:?} != {b:?}"
                );
            }
            polilinhas += 1;
            if !po.fechada {
                abertas += 1;
            }
        }
    }
    (cena.esperado.len(), polilinhas, abertas)
}

#[test]
fn concreto_dourado_passa_inteiro() {
    let cenas = ler_cenas(DOURADO).expect("arquivo dourado legível");
    assert_eq!(
        cenas.len(),
        CENAS_ESPERADAS,
        "nº de cenas no arquivo dourado"
    );
    let (mut resultados, mut polilinhas, mut abertas) = (0, 0, 0);
    for cena in &cenas {
        let (r, p, a) = conferir_cena(cena);
        resultados += r;
        polilinhas += p;
        abertas += a;
    }
    assert_eq!(resultados, RESULTADOS_ESPERADOS, "nº de resultados (RES)");
    assert_eq!(polilinhas, POLILINHAS_ESPERADAS, "nº de polilinhas (PL)");
    assert_eq!(abertas, ABERTAS_ESPERADAS, "nº de polilinhas abertas");
}

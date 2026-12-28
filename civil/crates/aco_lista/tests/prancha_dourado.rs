//! Arquivo dourado do aço das pranchas (Parte 7A): 157 cenas sintéticas e a saída do protótipo.
//!
//! `tests/dados/prancha_dourado.txt` é cópia sem edição de `prototipo/prancha_dourado.txt`, gerado por
//! `prototipo/dourado.py` com `testar_prancha.py`. Cada `cena` traz as posições (`pos`), os pedidos
//! (`pedido`) e então `erro` ou o resultado: `linha` (prancha, posição, quantidade, `ver`, barras sem
//! prancha), `sobra` e `fim` (conjuntos sem prancha e as posições divididas, que viram o aviso (a)).
//!
//! Igualdade exata, campo a campo. As posições são montadas com eixos fictícios (um por barra); o
//! protótipo não tem eixo, então o `conjuntos` da lista é a mesma divisão. Os totais (157 cenas e 3
//! erros) são afirmados.
//!
//! Arquivo de teste de integração: `expect` e índice aqui são asserções.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use aco_lista::prancha::{ErroPrancha, PedidoPrancha, distribuir_aco};
use aco_lista::{Aco, Bitola, ListaDeFerros, PosicaoLista};

const DOURADO: &str = include_str!("dados/prancha_dourado.txt");
const CENAS_ESPERADAS: usize = 157;
const ERROS_ESPERADOS: usize = 3;

/// Linha esperada: (posição, quantidade, `ver`, barras sem prancha).
type LinhaEsperada = (u32, u32, Vec<usize>, u32);

/// Cena lida do arquivo.
#[derive(Debug)]
struct Cena {
    posicoes: Vec<(u32, u32, Vec<usize>)>,
    pedidos: Vec<PedidoPrancha>,
    erro: Option<String>,
    linhas: Vec<Vec<LinhaEsperada>>,
    sobra: Vec<(u32, u32)>,
    conjuntos_sem: u32,
    partidas: Vec<u32>,
}

/// Lista de inteiros separados por vírgula; `-` é vazia.
fn lista(t: &str) -> Vec<usize> {
    if t == "-" {
        return Vec::new();
    }
    t.split(',')
        .map(|x| x.parse().expect("índice do dourado"))
        .collect()
}

fn lista_u32(t: &str) -> Vec<u32> {
    lista(t).into_iter().map(|x| x as u32).collect()
}

fn ler(texto: &str) -> Vec<Cena> {
    let mut cenas: Vec<Cena> = Vec::new();
    for linha in texto.lines() {
        let p: Vec<&str> = linha.split_whitespace().collect();
        let Some((&marca, r)) = p.split_first() else {
            continue;
        };
        if marca == "cena" {
            cenas.push(Cena {
                posicoes: Vec::new(),
                pedidos: Vec::new(),
                erro: None,
                linhas: Vec::new(),
                sobra: Vec::new(),
                conjuntos_sem: 0,
                partidas: Vec::new(),
            });
            continue;
        }
        let cena = cenas.last_mut().expect("linha antes de cena");
        match marca {
            "pos" => {
                let n = if r[2] == "-" {
                    Vec::new()
                } else {
                    lista_u32(r[2])
                };
                cena.posicoes.push((
                    r[0].parse().expect("N"),
                    r[1].parse().expect("quantidade"),
                    n.into_iter().map(|x| x as usize).collect(),
                ));
            }
            "pedido" => {
                let contam = if r[1] == "todos" {
                    None
                } else {
                    Some(lista(r[1]))
                };
                cena.pedidos.push(PedidoPrancha {
                    nome: format!("P{}", cena.pedidos.len()),
                    mostrados: lista(r[0]),
                    contam,
                    sem_barra: lista_u32(r[2]),
                });
            }
            "erro" => cena.erro = Some(r[0].to_owned()),
            "linha" => {
                let k: usize = r[0].parse().expect("prancha");
                while cena.linhas.len() <= k {
                    cena.linhas.push(Vec::new());
                }
                cena.linhas[k].push((
                    r[1].parse().expect("N"),
                    r[2].parse().expect("quantidade"),
                    lista(r[3]),
                    r[4].parse().expect("barras sem prancha"),
                ));
            }
            "sobra" => cena
                .sobra
                .push((r[0].parse().expect("N"), r[1].parse().expect("quantidade"))),
            "fim" => {
                cena.conjuntos_sem = r[0].parse().expect("conjuntos sem prancha");
                cena.partidas = lista_u32(r[1]);
            }
            _ => {}
        }
    }
    cenas
}

/// Lista de aço de uma cena: uma posição por `pos`, com um eixo fictício por barra do conjunto.
fn lista_da_cena(posicoes: &[(u32, u32, Vec<usize>)]) -> ListaDeFerros {
    let posicoes = posicoes
        .iter()
        .map(|(pos, q, n)| {
            let total: usize = n.iter().sum();
            let eixos: Vec<Vec<[f64; 3]>> = (0..total)
                .map(|_| vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]])
                .collect();
            PosicaoLista {
                pos: *pos,
                aco: Aco::CA50,
                bitola: Bitola::D10,
                quantidade: *q,
                c_unt_cm: 100,
                formato: "00".to_owned(),
                parametros_cm: vec![('A', 100)],
                avulsa: false,
                ajustada: false,
                quant_modelo: None,
                c_unt_modelo_cm: None,
                bitola_modelo: None,
                eixos,
                conjuntos: n.iter().map(|&x| x as u32).collect(),
            }
        })
        .collect();
    ListaDeFerros {
        posicoes,
        avisos: Vec::new(),
    }
}

/// Confere uma cena; devolve a primeira diferença.
fn conferir(cena: &Cena) -> Result<(), String> {
    let lista = lista_da_cena(&cena.posicoes);
    let resultado = distribuir_aco(&lista, &cena.pedidos);
    if let Some(esperado) = &cena.erro {
        let bate = matches!(
            (&resultado, esperado.as_str()),
            (Err(ErroPrancha::ConjuntoInexistente(_)), "indice")
                | (Err(ErroPrancha::PosicaoInexistente(_)), "inexistente")
                | (Err(ErroPrancha::PosicaoComBarras(_)), "com_barras")
        );
        return if bate {
            Ok(())
        } else {
            Err(format!("erro {resultado:?}, esperado {esperado}"))
        };
    }
    let r = resultado.map_err(|e| format!("erro inesperado {e}"))?;
    if r.pranchas.len() != cena.linhas.len().max(cena.pedidos.len()) {
        return Err("número de pranchas".to_owned());
    }
    for (k, prancha) in r.pranchas.iter().enumerate() {
        let obtido: Vec<LinhaEsperada> = prancha
            .linhas
            .iter()
            .map(|l| (l.pos, l.quantidade, l.ver.clone(), l.barras_sem_prancha))
            .collect();
        let esperado = cena.linhas.get(k).cloned().unwrap_or_default();
        if obtido != esperado {
            return Err(format!(
                "prancha {k}: linhas {obtido:?}, esperado {esperado:?}"
            ));
        }
        let lista_pranchas: Vec<(u32, u32)> = prancha
            .lista
            .posicoes
            .iter()
            .map(|p| (p.pos, p.quantidade))
            .collect();
        let da_linha: Vec<(u32, u32)> = obtido
            .iter()
            .filter(|l| l.1 > 0)
            .map(|l| (l.0, l.1))
            .collect();
        if lista_pranchas != da_linha {
            return Err(format!(
                "prancha {k}: lista {lista_pranchas:?} não bate com as linhas"
            ));
        }
    }
    let sobra: Vec<(u32, u32)> = r
        .sobra
        .posicoes
        .iter()
        .map(|p| (p.pos, p.quantidade))
        .collect();
    if sobra != cena.sobra {
        return Err(format!("sobra {sobra:?}, esperado {:?}", cena.sobra));
    }
    if r.conjuntos_sem_prancha != cena.conjuntos_sem {
        return Err(format!(
            "conjuntos sem prancha {}, esperado {}",
            r.conjuntos_sem_prancha, cena.conjuntos_sem
        ));
    }
    // Avisos (a): uma linha por posição dividida cuja quantidade adotada difere das barras.
    let divididas: Vec<u32> = r
        .avisos
        .iter()
        .filter(|a| a.contains("a quantidade ajustada"))
        .filter_map(|a| a.strip_prefix('N')?.split(':').next()?.parse().ok())
        .collect();
    if divididas != cena.partidas {
        return Err(format!(
            "partidas {divididas:?}, esperado {:?}",
            cena.partidas
        ));
    }
    Ok(())
}

#[test]
fn aco_das_pranchas_bate_com_o_prototipo_nas_157_cenas() {
    let cenas = ler(DOURADO);
    assert_eq!(cenas.len(), CENAS_ESPERADAS, "cenas lidas do dourado");
    let erros = cenas.iter().filter(|c| c.erro.is_some()).count();
    assert_eq!(erros, ERROS_ESPERADOS, "cenas com erro");
    let falhas: Vec<String> = cenas
        .iter()
        .enumerate()
        .filter_map(|(i, c)| conferir(c).err().map(|e| format!("cena {i}: {e}")))
        .collect();
    assert!(
        falhas.is_empty(),
        "{} cenas diferem:\n{}",
        falhas.len(),
        falhas.join("\n")
    );
}

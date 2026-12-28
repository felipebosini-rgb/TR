//! Sorteio da revisão Opus da 7D2 (2ª rodada, B1): nomes, números e sólidos repetidos, renumeração do IFC, ordem dos
//! sólidos trocada e tipo trocado. Semente fixa. O oráculo é a peça de origem do cenário (a da posição X = 5 m × índice),
//! nunca a função do produto. Critérios: 0 aço alheio, 0 recusa falsa, toda prancha vazia com aviso, e até 5 s em
//! depuração.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::collections::BTreeMap;

use aco_lista::concreto::{PecaConcreto, SolidoConcreto};

use super::*;
use crate::conjunto_dwg;

/// Conferências de um sorteio: o que cada prancha mostra contra o aço da peça de origem dela.
#[derive(Debug, Default, PartialEq, Eq)]
struct Contagem {
    conferidas: usize,
    certo: usize,
    alheio: usize,
    vazio: usize,
    vazio_sem_aviso: usize,
    recusa_falsa: usize,
    diferente: usize,
}

/// Gerador de números de semente fixa (xorshift).
struct Rng(u64);

impl Rng {
    fn n(&mut self, k: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % k
    }
}

/// Sólido `i` do cenário: cada um 5 m depois do anterior, com altura diferente.
fn caixa_p(i: usize) -> SolidoConcreto {
    prisma(
        [5.0 * i as f64, 0.0, 0.0],
        [0.3, 0.3, 3.0 + 0.25 * i as f64],
    )
}

fn aco_da_armacao(h: &FakeHost, id: u32) -> BTreeMap<u32, u32> {
    let lido = crate::armar_dwg::ler(h).unwrap();
    let reg = conjunto_dwg::ler_registro(h).unwrap();
    let mut m = BTreeMap::new();
    if let Some(p) = lido.legiveis.iter().find(|p| p.id == id) {
        for c in reg.conjuntos.iter().filter(|c| p.contem(c.id)) {
            *m.entry(c.pos).or_insert(0) += c.distribuicao.n;
        }
    }
    m
}

/// Armação física da peça de índice `i` (a de posição X = 5 m × i, pela 1ª barra), a de maior `ultimo`.
fn armacao_fisica(h: &FakeHost, i: usize) -> Option<u32> {
    let lido = crate::armar_dwg::ler(h).unwrap();
    let reg = conjunto_dwg::ler_registro(h).unwrap();
    // Sem lista (todas as armações apagadas) não há armação física: o aço de hoje é vazio.
    let lista = ler_lista_completa(h, "x").ok()?;
    let conjuntos = aco_lista::corte::conjuntos_da_lista(&lista);
    lido.legiveis
        .iter()
        .filter(|p| reg.conjuntos.iter().any(|c| p.contem(c.id)))
        .filter(|p| {
            let ind = crate::prancha_peca::conjuntos_da_peca(&reg, &lista, p);
            ind.first().is_some_and(|k| {
                let x = conjuntos[*k].barras[0][0][0];
                (x - 5.0 * i as f64) > -0.5 && (x - 5.0 * i as f64) < 1.5
            })
        })
        .max_by_key(|p| p.ultimo)
        .map(|p| p.id)
}

/// Um sorteio de `casos` cenários com a semente `semente`. Cada cenário: 2 a 4 sólidos em elementos (um ou dois
/// sólidos por número), nomes que repetem (`Pilar:555`, `P1`, `Pilar X…`), prancha da peça de um sólido, e seis
/// passos ao acaso: reimportar com outros números (às vezes com a ordem dos sólidos trocada), trocar o tipo, rearmar,
/// desarmar e refazer «Todas», conferindo a prancha depois de cada passo.
fn sorteia(casos: usize, semente: u64) -> Contagem {
    let mut c = Contagem::default();
    for caso in 0..casos {
        let mut r = Rng(0x9E37_79B9 ^ ((semente * 1_000_003 + caso as u64) * 2_654_435_761));
        for _ in 0..5 {
            r.n(2);
        }
        let n = 2 + r.n(3);
        let mut elems: Vec<(Vec<usize>, String)> = Vec::new();
        let mut i = 0;
        while i < n {
            let s = if i + 1 < n && r.n(3) == 0 {
                vec![i, i + 1]
            } else {
                vec![i]
            };
            i += s.len();
            let nome = match r.n(4) {
                0 => "Pilar:555".to_owned(),
                1 => format!("Pilar:{}", 600 + i),
                2 => "P1".to_owned(),
                _ => format!("Pilar X{i}"),
            };
            elems.push((s, nome));
        }
        let ids = |r: &mut Rng, m: usize| -> Vec<String> {
            let mut v: Vec<usize> = Vec::new();
            while v.len() < m {
                let x = 1 + r.n(5);
                if !v.contains(&x) {
                    v.push(x);
                }
            }
            v.iter().map(|x| format!("#{x}")).collect()
        };
        let monta = |elems: &[(Vec<usize>, String)], ids: &[String]| -> Vec<PecaConcreto> {
            elems
                .iter()
                .zip(ids)
                .map(|((s, nome), id)| peca_ifc(id, nome, s.iter().map(|k| caixa_p(*k)).collect()))
                .collect()
        };
        let acha = |elems: &[(Vec<usize>, String)], f: usize| {
            elems
                .iter()
                .enumerate()
                .find_map(|(e, (s, _))| s.iter().position(|x| *x == f).map(|k| (e, k)))
        };
        let mut h = FakeHost::default();
        let mut idv = ids(&mut r, elems.len());
        grava_ifc(&mut h, &monta(&elems, &idv));
        for f in 0..n {
            let Some((e, k)) = acha(&elems, f) else {
                continue;
            };
            let a = aresta(&h, &idv[e], k);
            arma(&mut h, a, &[]);
        }
        let f0 = r.n(n);
        let Some((e0, k0)) = acha(&elems, f0) else {
            continue;
        };
        let a0 = aresta(&h, &idv[e0], k0);
        prancha_de(&mut h, a0, &[]);
        let Ok(reg) = ler_registro(&h) else {
            continue;
        };
        let Some(nome) = reg.pranchas.first().map(|p| p.nome.clone()) else {
            continue;
        };
        let alvo: Vec<(String, usize)> = vec![(nome, f0)];
        for _ in 0..6 {
            match r.n(7) {
                0 | 1 => {
                    idv = ids(&mut r, elems.len());
                    if r.n(3) == 0 {
                        for (s, _) in &mut elems {
                            s.reverse();
                        }
                    }
                    limpa(&mut h);
                    grava_ifc(&mut h, &monta(&elems, &idv));
                }
                2 => {
                    let e = r.n(elems.len());
                    let novo = match elems[e].1.rsplit_once(':') {
                        Some((_, num)) => format!("Tipo{}:{num}", r.n(3)),
                        None => format!("Pilar Y{}", r.n(3)),
                    };
                    elems[e].1 = novo;
                    limpa(&mut h);
                    grava_ifc(&mut h, &monta(&elems, &idv));
                }
                3 | 4 => {
                    let f = r.n(n);
                    if let Some((e, k)) = acha(&elems, f) {
                        let a = aresta(&h, &idv[e], k);
                        h.janela_aberta = None;
                        limpa(&mut h);
                        arma(&mut h, a, &[]);
                    }
                }
                5 => {
                    let f = r.n(n);
                    if let Some((e, k)) = acha(&elems, f) {
                        let a = aresta(&h, &idv[e], k);
                        apaga_armacao(&mut h, a);
                    }
                }
                _ => {}
            }
            limpa(&mut h);
            refaz_todas(&mut h, true);
            for (nome, f) in &alvo {
                c.conferidas += 1;
                let papel = aco_do_papel(&h, nome);
                let meu = armacao_fisica(&h, *f)
                    .map(|i| aco_da_armacao(&h, i))
                    .unwrap_or_default();
                if papel == meu {
                    c.certo += 1;
                    continue;
                }
                let outro = (0..n).any(|g| {
                    g != *f && armacao_fisica(&h, g).is_some_and(|i| aco_da_armacao(&h, i) == papel)
                });
                let com_aviso = h
                    .infos
                    .iter()
                    .any(|m| m.starts_with("aviso") && m.contains("peça"));
                if outro && !papel.is_empty() {
                    c.alheio += 1;
                } else if papel.is_empty() {
                    c.vazio += 1;
                    if !com_aviso {
                        c.vazio_sem_aviso += 1;
                    }
                } else {
                    c.diferente += 1;
                }
            }
            // Recusa falsa: clicar em outra peça armada não pode dizer que ela já está na prancha.
            let g = r.n(n);
            if g != alvo[0].1
                && let Some((e, k)) = acha(&elems, g)
                && armacao_fisica(&h, g).is_some()
            {
                let a = aresta(&h, &idv[e], k);
                limpa(&mut h);
                clica(&mut h, a);
                if h.erros.iter().any(|m| m.contains("já está na prancha")) {
                    c.recusa_falsa += 1;
                }
                h.janela_aberta = None;
            }
        }
    }
    c
}

/// Semente e número de cenários do sorteio de pré-entrega. Com 12 cenários (≈ 70 conferências) o teste leva ≈ 3,5 s
/// em depuração, dentro do limite de 5 s; 600 cenários dão ≈ 3 600 conferências (medida manual).
const SEMENTE: u64 = 1;
const CASOS: usize = 12;
const CASOS_3600: usize = 600;
/// Medida do sorteio antigo com 2 100 conferências (350 cenários, 6 por cenário).
const CASOS_2100: usize = 350;

#[test]
fn sorteio_com_semente_fixa_nao_mostra_aco_alheio() {
    let _t = trava();
    let c = sorteia(CASOS, SEMENTE);
    assert_eq!(c.alheio, 0, "aço de outra peça na prancha: {c:?}");
    assert_eq!(c.recusa_falsa, 0, "recusa falsa: {c:?}");
    assert_eq!(c.vazio_sem_aviso, 0, "prancha vazia sem aviso: {c:?}");
    assert!(c.conferidas > 0, "o sorteio não conferiu nada: {c:?}");
}

/// Medida de 3 600 conferências (manual: `cargo test -- --ignored sorteio_com_3600`). Não roda no `cargo test` comum.
#[test]
#[ignore = "medida manual: cargo test -- --ignored sorteio_com_3600"]
fn sorteio_com_3600_conferencias() {
    let _t = trava();
    let c = sorteia(CASOS_3600, SEMENTE);
    assert_eq!(c.alheio, 0, "aço de outra peça na prancha: {c:?}");
    assert_eq!(c.recusa_falsa, 0, "recusa falsa: {c:?}");
    assert_eq!(c.vazio_sem_aviso, 0, "prancha vazia sem aviso: {c:?}");
}

/// Medida manual de 2 100 conferências, para comparar com a da 7G: `cargo test -- --ignored sorteio_com_2100`.
#[test]
#[ignore = "medida manual: cargo test -- --ignored sorteio_com_2100"]
fn sorteio_com_2100_conferencias() {
    let _t = trava();
    let c = sorteia(CASOS_2100, SEMENTE);
    println!("MEDIDA 2100 {c:?}");
    assert_eq!(c.alheio, 0, "aço de outra peça na prancha: {c:?}");
    assert_eq!(c.recusa_falsa, 0, "recusa falsa: {c:?}");
    assert_eq!(c.vazio_sem_aviso, 0, "prancha vazia sem aviso: {c:?}");
}

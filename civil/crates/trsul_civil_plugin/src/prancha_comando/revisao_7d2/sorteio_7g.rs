//! Sorteio da 7G (porte do `t02_sorteio_caixas_cruzadas` da revisão Opus, r3): peças em L com caixas que se cruzam,
//! elementos com dois sólidos ou nome repetido, peça que muda de altura, peça que sai do IFC, peça desarmada e
//! armada de novo, várias pranchas e reimportação com outros números (às vezes com a ordem dos sólidos trocada).
//! Semente fixa. O oráculo é a peça de origem do cenário, nunca a função do produto. Critérios: aço alheio 0, prancha
//! vazia sem aviso 0, recusa falsa 0, e até 5 s em depuração no teste comum.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::collections::BTreeMap;

use aco_lista::concreto::{PecaConcreto, SolidoConcreto};

use super::*;

/// Caixa de um sólido: (x0, y0, z0, x1, y1, z1).
type Cx = [f64; 6];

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

fn cx(c: Cx) -> SolidoConcreto {
    prisma([c[0], c[1], c[2]], [c[3] - c[0], c[4] - c[1], c[5] - c[2]])
}

/// Caixa guardada na `_forma` de um texto de 14 números.
fn caixa_do_texto(t: &str) -> Option<Cx> {
    let v: Vec<f64> = t
        .split_whitespace()
        .filter_map(|x| x.parse().ok())
        .collect();
    (v.len() == 14).then(|| [v[0], v[1], v[2], v[3], v[4], v[5]])
}

fn perto(a: &Cx, b: &Cx) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-3)
}

/// Aço da armação que foi feita na caixa `c` (oráculo: só `_forma` e o registro de conjuntos).
fn aco_da_caixa(h: &FakeHost, c: &Cx) -> BTreeMap<u32, u32> {
    let lido = crate::armar_dwg::ler(h).unwrap();
    let reg = crate::conjunto_dwg::ler_registro(h).unwrap();
    let mut m = BTreeMap::new();
    let Some(p) = lido
        .legiveis
        .iter()
        .filter(|p| reg.conjuntos.iter().any(|k| p.contem(k.id)))
        .filter(|p| {
            caixa_do_texto(&crate::armar_revit::forma_texto(p)).is_some_and(|x| perto(&x, c))
        })
        .max_by_key(|p| p.ultimo)
    else {
        return m;
    };
    for k in reg.conjuntos.iter().filter(|k| p.contem(k.id)) {
        *m.entry(k.pos).or_insert(0) += k.distribuicao.n;
    }
    m
}

/// Resultado do sorteio: as conferências de prancha (contadas por categoria) e as de clique.
#[derive(Debug, Default)]
struct Tabela {
    pranchas: usize,
    cliques: usize,
    cont: BTreeMap<String, usize>,
}

impl Tabela {
    fn conta(&mut self, rotulo: String) {
        *self.cont.entry(rotulo).or_insert(0) += 1;
    }

    fn soma(&self, prefixo: &str) -> usize {
        self.cont
            .iter()
            .filter(|(k, _)| k.starts_with(prefixo))
            .map(|(_, v)| *v)
            .sum()
    }
}

/// Um sorteio de `casos` cenários com a semente `semente` (o `t02` da r3, sem impressão).
fn sorteia_cruzadas(casos: usize, semente: u64) -> Tabela {
    let mut tab = Tabela::default();
    for caso in 0..casos {
        let mut r = Rng(0xD1B5_4A32
            ^ ((semente * 7_919 + caso as u64).wrapping_mul(2_862_933_555_777_941_757) >> 7));
        for _ in 0..8 {
            r.n(2);
        }
        let n = 2 + r.n(3);
        // Caixa da física f: grupo de 2 cruzadas em L, grupos a 6 m; cada uma com altura própria.
        let mut caixas: Vec<Cx> = (0..n)
            .map(|f| {
                let x = 6.0 * (f / 2) as f64;
                let z = 3.0 + 0.25 * f as f64;
                if f % 2 == 0 {
                    [x, 0.0, 0.0, x + 1.5, 0.2, z]
                } else {
                    [x, 0.0, 0.0, x + 0.2, 1.2, z]
                }
            })
            .collect();
        let mut elems: Vec<(Vec<usize>, String)> = Vec::new();
        let mut i = 0;
        while i < n {
            let s = if i + 1 < n && r.n(2) == 0 {
                vec![i, i + 1]
            } else {
                vec![i]
            };
            i += s.len();
            let nome = match r.n(5) {
                0 => "Pilar:555".to_owned(),
                1 => format!("Pilar:{}", 600 + i),
                2 => "Parede".to_owned(),
                3 => String::new(),
                _ => format!("Pilar X{i}"),
            };
            elems.push((s, nome));
        }
        let elem0: Vec<Vec<usize>> = elems
            .iter()
            .filter(|(_, nm)| nm.contains(':'))
            .map(|(s, _)| s.clone())
            .collect();
        let ids = |r: &mut Rng, m: usize| -> Vec<String> {
            let mut v: Vec<usize> = Vec::new();
            while v.len() < m {
                let x = 1 + r.n(6);
                if !v.contains(&x) {
                    v.push(x);
                }
            }
            v.iter().map(|x| format!("#{x}")).collect()
        };
        let monta = |elems: &[(Vec<usize>, String)],
                     ids: &[String],
                     cs: &[Cx]|
         -> Vec<PecaConcreto> {
            elems
                .iter()
                .zip(ids)
                .filter(|((s, _), _)| !s.is_empty())
                .map(|((s, nome), id)| peca_ifc(id, nome, s.iter().map(|k| cx(cs[*k])).collect()))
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
        grava_ifc(&mut h, &monta(&elems, &idv, &caixas));
        // Caixa em que cada física foi armada por último (None = desarmada).
        let mut armada: Vec<Option<Cx>> = vec![None; n];
        for f in 0..n {
            let (e, k) = acha(&elems, f).unwrap();
            let a = aresta(&h, &idv[e], k);
            arma(&mut h, a, &[]);
            armada[f] = Some(caixas[f]);
        }
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        let mut alvos: Vec<(String, usize)> = Vec::new();
        for f in 0..n {
            if (f == 0 && n == 2) || r.n(2) == 0 || (f + 1 == n && alvos.is_empty()) {
                let (e, k) = acha(&elems, f).unwrap();
                let a = aresta(&h, &idv[e], k);
                limpa(&mut h);
                prancha_de(&mut h, a, &[]);
                assert!(h.erros.is_empty(), "{:?}", h.erros);
                let nome = crate::prancha_registro::ler_registro(&h)
                    .unwrap()
                    .pranchas
                    .last()
                    .unwrap()
                    .nome
                    .clone();
                alvos.push((nome, f));
            }
        }
        for _ in 0..7 {
            let op = r.n(11);
            match op {
                0 | 1 => {
                    idv = ids(&mut r, elems.len());
                    if r.n(3) == 0 {
                        for (s, _) in &mut elems {
                            s.reverse();
                        }
                    }
                }
                2 => {
                    let e = r.n(elems.len());
                    elems[e].1 = match elems[e].1.rsplit_once(':') {
                        Some((_, num)) => format!("Tipo{}:{num}", r.n(3)),
                        None => format!("Pilar Y{}", r.n(3)),
                    };
                }
                3 | 4 => {
                    // rearma
                    let f = r.n(n);
                    if let Some((e, k)) = acha(&elems, f) {
                        limpa(&mut h);
                        let a = aresta(&h, &idv[e], k);
                        arma(&mut h, a, &[]);
                        if h.erros.is_empty() {
                            armada[f] = Some(caixas[f]);
                        }
                    }
                }
                5 | 6 => {
                    // desarma
                    let f = r.n(n);
                    if let Some((e, k)) = acha(&elems, f) {
                        limpa(&mut h);
                        let a = aresta(&h, &idv[e], k);
                        apaga_armacao(&mut h, a);
                        if armada[f].is_none_or(|c| aco_da_caixa(&h, &c).is_empty()) {
                            armada[f] = None;
                        }
                    }
                }
                7 | 8 => {
                    // a peça muda de altura no modelo
                    let f = r.n(n);
                    caixas[f][5] += 0.07 * (1 + r.n(5)) as f64;
                }
                9 => {
                    // sai do IFC
                    let f = r.n(n);
                    if let Some((e, k)) = acha(&elems, f) {
                        elems[e].0.remove(k);
                    }
                }
                _ => {
                    // desarma e sai do IFC
                    let f = r.n(n);
                    if let Some((e, k)) = acha(&elems, f) {
                        limpa(&mut h);
                        let a = aresta(&h, &idv[e], k);
                        apaga_armacao(&mut h, a);
                        if armada[f].is_none_or(|c| aco_da_caixa(&h, &c).is_empty()) {
                            armada[f] = None;
                        }
                        elems[e].0.remove(k);
                    }
                }
            }
            if matches!(op, 0 | 1 | 2 | 7 | 8 | 9 | 10) {
                let m = monta(&elems, &idv, &caixas);
                limpa(&mut h);
                if m.is_empty() {
                    break;
                }
                grava_ifc(&mut h, &m);
            }
            h.janela_aberta = None;
            limpa(&mut h);
            let antes: Vec<_> = alvos.iter().map(|(nm, _)| aco_do_papel(&h, nm)).collect();
            refaz_todas(&mut h, true);
            for (j, (nome, f)) in alvos.iter().enumerate() {
                let papel = aco_do_papel(&h, nome);
                let meu = armada[*f].map(|c| aco_da_caixa(&h, &c)).unwrap_or_default();
                let quem = h
                    .infos
                    .iter()
                    .chain(&h.erros)
                    .filter(|m| m.contains(&format!("prancha {nome}")) && m.contains("peça"))
                    .cloned()
                    .collect::<Vec<_>>();
                let outro = (0..n)
                    .find(|g| g != f && armada[*g].is_some_and(|c| aco_da_caixa(&h, &c) == papel));
                tab.pranchas += 1;
                let rotulo = if papel == meu {
                    "certo".to_owned()
                } else if h.erros.iter().chain(&h.infos).any(|m| {
                    m.contains("não está mais no desenho")
                        && m.contains(&format!("prancha {nome} "))
                }) {
                    format!("pulada (papel mantido {})", papel == antes[j])
                } else if !h.erros.is_empty() {
                    format!("erro {}", h.erros[0].chars().take(60).collect::<String>())
                } else if papel.is_empty() {
                    format!("vazio aviso={}", !quem.is_empty())
                } else if outro.is_some_and(|g| {
                    let e = |f: usize| elem0.iter().position(|s| s.contains(&f));
                    e(g).is_some()
                        && e(g) == e(*f)
                        && acha(&elems, *f).is_none()
                        && !quem.is_empty()
                }) {
                    "segue o outro sólido do mesmo elemento, que ficou só".to_owned()
                } else if outro.is_some() {
                    format!("ALHEIO aviso={}", !quem.is_empty())
                } else {
                    "DIFERENTE".to_owned()
                };
                tab.conta(rotulo);
            }
            // Clique em peça armada: outra peça armada não pode dizer que já está na prancha.
            let g = r.n(n);
            if armada[g].is_some()
                && let Some((e, k)) = acha(&elems, g)
            {
                let a = aresta(&h, &idv[e], k);
                limpa(&mut h);
                clica(&mut h, a);
                let recusou = h.erros.iter().any(|m| m.contains("já está na prancha"));
                let abriu = h.janela_aberta.is_some();
                let tem = alvos.iter().any(|(_, f)| *f == g);
                tab.cliques += 1;
                let rotulo = match (tem, recusou) {
                    (true, true) | (false, false) => "clique certo",
                    (false, true) => "RECUSA FALSA",
                    (true, false) if abriu => "clique abre 2ª prancha",
                    _ => "clique: não armada (órfã)",
                };
                tab.conta(rotulo.to_owned());
                h.janela_aberta = None;
            }
        }
    }
    tab
}

/// Semente e número de cenários do sorteio de pré-entrega (12 cenários, ≈ 70 conferências de prancha).
const SEMENTE: u64 = 20_261_225;
const CASOS: usize = 12;
/// Medida manual: 3 400 conferências de prancha (ver o relatório da 7G).
const CASOS_3400: usize = 311;

#[test]
fn sorteio_cruzadas_com_semente_fixa_nao_mostra_aco_alheio() {
    let _t = trava();
    let tab = sorteia_cruzadas(CASOS, SEMENTE);
    assert!(tab.pranchas > 0, "o sorteio não conferiu nada: {tab:?}");
    assert_eq!(
        tab.soma("ALHEIO"),
        0,
        "aço de outra peça na prancha: {tab:?}"
    );
    assert_eq!(tab.soma("RECUSA FALSA"), 0, "recusa falsa: {tab:?}");
    assert_eq!(
        tab.cont.get("vazio aviso=false").copied().unwrap_or(0),
        0,
        "prancha vazia sem aviso: {tab:?}"
    );
}

/// Medida manual de 3 400 conferências: `cargo test -- --ignored sorteio_cruzadas_3400`.
#[test]
#[ignore = "medida manual: cargo test -- --ignored sorteio_cruzadas_3400"]
fn sorteio_cruzadas_3400() {
    let _t = trava();
    let tab = sorteia_cruzadas(CASOS_3400, SEMENTE);
    println!("MEDIDA 7G {tab:?}");
    assert_eq!(
        tab.soma("ALHEIO"),
        0,
        "aço de outra peça na prancha: {tab:?}"
    );
    assert_eq!(tab.soma("RECUSA FALSA"), 0, "recusa falsa: {tab:?}");
    assert_eq!(
        tab.cont.get("vazio aviso=false").copied().unwrap_or(0),
        0,
        "prancha vazia sem aviso: {tab:?}"
    );
}

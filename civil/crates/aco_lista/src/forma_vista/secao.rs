//! Seção da peça pelo plano (V3 do protótipo `forma_vista.py`, função `secao`).
//!
//! A seção sai da própria malha (V3a, contrato 4 K1): cada triângulo cortado dá um segmento na grade
//! de 1 µm, orientado pelo próprio triângulo (material à esquerda). Cada aresta cortada é calculada
//! sempre de cá para lá (vértice com `d·p − plano <= 0`), e guardada por aresta, para que dois
//! triângulos vizinhos cortem a mesma aresta no mesmo ponto da grade. Pares de segmentos iguais e
//! contrários se anulam (V3b). Os segmentos que sobram são ligados em laços; laço mais fino que
//! `LACO_FINO_EM_QUANTA` casas é descartado (V3c). O resto (limpeza, sentido, regiões e vazios) é o
//! mesmo de antes.
//!
//! A9 (só para as cotas): cada nó da grade vai para a superfície exata, sem sair do plano. Cada
//! face do nó dá a normal e a distância com sinal do ponto atual à superfície (`com_sinal`); o nó
//! anda e a conta se refaz (até `PASSOS` vezes). Face sem leitor ou plana entra com `h = 0`. A10: os
//! cumes das faces curvas da seção (`candidatos`), com a normal da superfície no nó final.
//!
//! Erro `SecaoAberta` se a malha não fecha (segmentos sem par de pontas), e `VazioForaDoConcreto` se
//! um vazio não está dentro de nenhuma região.

use std::collections::BTreeMap;

use civil_base::tol;

use super::ErroFormaVista;
use super::contorno::{Base, canto};
use super::cumes::cume;
use super::peca::PecaForma;
use super::plano::{Grade, P2, area_laco, cmp_f, cmp_pontos, dentro_par_impar, lacos_orientados};
use super::superficie::{V3, escala, produto, soma, sub, unitaria};
use crate::concreto;

/// Regiões de concreto: `(fora, vazios)`, o contorno de fora anti-horário e os vazios horários.
type Regioes = Vec<(Vec<P2>, Vec<Vec<P2>>)>;

/// Seção da peça: regiões (contorno de fora e vazios dentro dele), área com sinal e todos os laços.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SecaoPeca {
    /// Regiões de concreto: `(fora, vazios)`, o contorno de fora anti-horário e os vazios horários.
    pub(crate) regioes: Regioes,
    /// Área da seção, em metros quadrados: soma dos laços com sinal.
    pub(crate) area: f64,
    /// Todos os laços, na ordem das regiões (cada contorno de fora seguido dos seus vazios).
    pub(crate) lacos: Vec<Vec<P2>>,
    /// A9: os mesmos laços de `lacos` (mesma ordem e mesmos tamanhos), com cada ponto na superfície
    /// exata; o ponto que não é nó da grade fica como está.
    pub(crate) exatos: Vec<Vec<P2>>,
    /// A10: os cumes das faces curvas da seção, `(ponto, eixo k)`, antes do filtro do desenho.
    pub(crate) candidatos: Vec<(P2, usize)>,
}

/// Casa da grade de 1 µm de um número em metros: arredonda para par, como `concreto::q` e o `round`
/// do protótipo. Valor não finito satura (ou vira zero, para NaN): não entra em pânico.
fn casa(x: f64) -> i64 {
    (x / tol::QUANTUM_ORDEM_CORTE).round_ties_even() as i64
}

/// Área do laço na grade de 1 µm, exata (`area_laco` do protótipo com inteiros, vezes 2). Só o sinal
/// importa para orientar; o valor também serve à regra de laço fino.
fn area2_exata(l: &[Grade]) -> i128 {
    let Some(&ultimo) = l.last() else {
        return 0;
    };
    let mut ant = ultimo;
    let mut soma: i128 = 0;
    for &p in l {
        soma += i128::from(ant.0) * i128::from(p.1) - i128::from(p.0) * i128::from(ant.1);
        ant = p;
    }
    soma
}

/// Perímetro do laço na grade de 1 µm, em casas.
fn perimetro_em_casas(l: &[Grade]) -> f64 {
    let Some(&ultimo) = l.last() else {
        return 0.0;
    };
    let mut ant = ultimo;
    let mut soma = 0.0_f64;
    for &p in l {
        let dx = p.0.saturating_sub(ant.0) as f64;
        let dy = p.1.saturating_sub(ant.1) as f64;
        soma += dx.hypot(dy);
        ant = p;
    }
    soma
}

/// Norma de um vetor do papel.
fn norma2(v: P2) -> f64 {
    (v[0] * v[0] + v[1] * v[1]).sqrt()
}

/// Ponto `i` da peça, em metros (sem a origem); índice inexistente vira a origem.
fn ponto_v(pc: &PecaForma, i: usize) -> V3 {
    pc.vertices.get(i).copied().unwrap_or([0.0; 3])
}

/// Saída do corte da malha: os pedaços orientados (V3a e V3b), por nó da grade os pontos de A9 (em
/// ordem de triângulo, o de `sai` antes do de `entra`) e os cortes de face curva, `(sai, entra, face,
/// normal de sai, normal de entra)`, para os cumes candidatos (A10).
struct Cortes {
    pedacos: Vec<(Grade, Grade)>,
    ex: BTreeMap<Grade, Vec<PontoNo>>,
    curvos: Vec<(Grade, Grade, usize, V3, V3)>,
}

/// Um ponto de A9 num nó da grade: normal interpolada (unitária, no espaço), ponto da corda (no
/// espaço) e a face do triângulo.
#[derive(Clone, Copy)]
struct PontoNo {
    n: V3,
    p: V3,
    face: usize,
}

/// Ponto de A9 do triângulo `t` no nó da aresta `a -> b`: `a` é o vértice de cá (canto `i`) e `b` o de
/// lá (canto `j`). `w` é a posição do corte na aresta, e `n` a normal interpolada nos cantos.
fn ponto_no(
    pc: &PecaForma,
    h: &[f64],
    t: usize,
    (i, j): (usize, usize),
    (a, b): (usize, usize),
) -> PontoNo {
    let ha = h.get(a).copied().unwrap_or(0.0);
    let hb = h.get(b).copied().unwrap_or(0.0);
    let den = ha - hb;
    let w = if den.abs() > 0.0 {
        (ha / den).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let pa = ponto_v(pc, a);
    let pb = ponto_v(pc, b);
    let p = soma(pa, escala(sub(pb, pa), w));
    let nc = pc.normais.get(t).copied().unwrap_or([[0.0; 3]; 3]);
    let n = unitaria(soma(escala(canto(nc, i), 1.0 - w), escala(canto(nc, j), w)));
    let face = pc.face_do_triangulo.get(t).copied().unwrap_or(0);
    PontoNo { n, p, face }
}

/// Seção da malha pelo plano (V3a, V3b), com os dados de A9 e A10 de cada corte.
fn cortes_da_malha(pc: &PecaForma, base: &Base, plano: f64) -> Cortes {
    let (r, u, d) = (base.r, base.u, base.d);
    let mut xy: Vec<P2> = Vec::with_capacity(pc.vertices.len());
    let mut h: Vec<f64> = Vec::with_capacity(pc.vertices.len());
    for p in &pc.vertices {
        xy.push([produto(*p, r), produto(*p, u)]);
        h.push(produto(*p, d) - plano);
    }
    let de_ca: Vec<bool> = h.iter().map(|&x| casa(x) <= 0).collect();
    let ca = |i: usize| de_ca.get(i).copied().unwrap_or(false);

    // Ponto da grade de cada aresta, calculado uma vez, com `a` de cá e `b` de lá.
    let mut cortes: BTreeMap<(usize, usize), Grade> = BTreeMap::new();
    let mut ponto_da_aresta = |a: usize, b: usize| -> Grade {
        *cortes.entry((a, b)).or_insert_with(|| {
            let ha = h.get(a).copied().unwrap_or(0.0);
            let hb = h.get(b).copied().unwrap_or(0.0);
            let den = ha - hb;
            let t = if den.abs() > 0.0 {
                (ha / den).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let pa = xy.get(a).copied().unwrap_or([0.0; 2]);
            let pb = xy.get(b).copied().unwrap_or([0.0; 2]);
            let x = pa[0] + t * (pb[0] - pa[0]);
            let y = pa[1] + t * (pb[1] - pa[1]);
            (casa(x), casa(y))
        })
    };

    // V3b: `conta[(entra, sai)]` desconta um contrário já visto; senão soma em `(sai, entra)`.
    let mut conta: BTreeMap<(Grade, Grade), usize> = BTreeMap::new();
    let mut ex: BTreeMap<Grade, Vec<PontoNo>> = BTreeMap::new();
    let mut curvos: Vec<(Grade, Grade, usize, V3, V3)> = Vec::new();
    for (t, tr) in pc.triangulos.iter().enumerate() {
        let verts = *tr;
        let mut sai: Option<(Grade, PontoNo)> = None;
        let mut entra: Option<(Grade, PontoNo)> = None;
        for (i, j) in [(0_usize, 1_usize), (1, 2), (2, 0)] {
            let (a, b) = (canto(verts, i), canto(verts, j));
            if ca(a) && !ca(b) {
                let g = ponto_da_aresta(a, b);
                sai = Some((g, ponto_no(pc, &h, t, (i, j), (a, b))));
            } else if ca(b) && !ca(a) {
                let g = ponto_da_aresta(b, a);
                entra = Some((g, ponto_no(pc, &h, t, (j, i), (b, a))));
            }
        }
        let (Some((s, ps)), Some((e, pe))) = (sai, entra) else {
            continue;
        };
        if s == e {
            continue;
        }
        ex.entry(s).or_default().push(ps);
        ex.entry(e).or_default().push(pe);
        let face = pc.face_do_triangulo.get(t).copied().unwrap_or(0);
        let plana = pc.plana.get(face).copied().unwrap_or(false);
        if !plana {
            curvos.push((s, e, ps.face, ps.n, pe.n));
        }
        let contrario = conta.get(&(e, s)).copied().unwrap_or(0);
        if contrario > 0 {
            if let Some(c) = conta.get_mut(&(e, s)) {
                *c -= 1;
            }
        } else {
            *conta.entry((s, e)).or_insert(0) += 1;
        }
    }
    let mut pedacos: Vec<(Grade, Grade)> = Vec::new();
    for (&(a, b), &n) in &conta {
        for _ in 0..n {
            pedacos.push((a, b));
        }
    }
    Cortes {
        pedacos,
        ex,
        curvos,
    }
}

/// Um passo do nó exato (A9): soma ao deslocamento `dsl` o que resolve `d·m1 = h1` e `d·m2 = h2`.
/// Normais paralelas (`|m1 × m2| < PARALELAS_VISTA`) deslocam só ao longo de `m1`.
fn passo_do_no(dsl: P2, (m1, h1): (P2, f64), (m2, h2): (P2, f64)) -> P2 {
    let det = m1[0] * m2[1] - m1[1] * m2[0];
    if det.abs() < tol::PARALELAS_VISTA * norma2(m1) * norma2(m2) {
        let mm = m1[0] * m1[0] + m1[1] * m1[1];
        [dsl[0] + h1 * m1[0] / mm, dsl[1] + h1 * m1[1] / mm]
    } else {
        [
            dsl[0] + (h1 * m2[1] - h2 * m1[1]) / det,
            dsl[1] + (m1[0] * h2 - m2[0] * h1) / det,
        ]
    }
}

/// Passos do nó exato (A9): `PASSOS` do protótipo.
const PASSOS: usize = 4;

/// Vetor do papel de módulo 1 (`UNI` do protótipo): o módulo tem de ser não nulo.
fn unitario2(v: P2) -> P2 {
    let n = norma2(v);
    [v[0] / n, v[1] / n]
}

/// Ponto exato de cada nó da grade (A9, rodada 2 do protótipo). Cada face do nó responde com a normal
/// e a distância COM SINAL do ponto atual à superfície (`com_sinal`); o nó anda `dsl` no plano e a
/// conta refaz-se, até `PASSOS` vezes ou até a distância ficar abaixo de `PARADO_NO_EXATO`. Face
/// plana, sem leitor ou com normal indefinida entra com `h = 0` e a normal interpolada da malha. Se a
/// maior distância no fim é maior que a da malha, o nó fica na malha. Devolve o ponto exato de cada nó
/// e, por `(nó, face)`, a normal da superfície no ponto final (para os cumes do corte).
fn exato_dos_nos(
    pc: &PecaForma,
    base: &Base,
    ex: &BTreeMap<Grade, Vec<PontoNo>>,
    quantum: f64,
) -> (BTreeMap<Grade, P2>, BTreeMap<(Grade, usize), V3>) {
    let mut exato: BTreeMap<Grade, P2> = BTreeMap::new();
    let mut mf: BTreeMap<(Grade, usize), V3> = BTreeMap::new();
    // Grade de amostras de cada face de spline, calculada uma vez por face.
    let mut grades: BTreeMap<usize, Vec<(f64, f64, V3)>> = BTreeMap::new();
    for pontos in ex.values() {
        for pn in pontos {
            grades.entry(pn.face).or_insert_with(|| {
                pc.sup
                    .get(pn.face)
                    .map(|s| s.amostras_da_face())
                    .unwrap_or_default()
            });
        }
    }
    let proj = |v: V3| -> P2 { [produto(v, base.r), produto(v, base.u)] };
    let aproximada = pc.faces_aproximadas();
    let na_superficie = |f: usize, x: V3| -> Option<(V3, f64)> {
        if pc.plana.get(f).copied().unwrap_or(true) || aproximada.get(f).copied().unwrap_or(true) {
            return None;
        }
        let s = pc.sup.get(f)?;
        let grade: &[(f64, f64, V3)] = grades.get(&f).map(Vec::as_slice).unwrap_or(&[]);
        s.com_sinal(x, grade)
    };
    for (&no, pontos) in ex {
        let Some(primeiro) = pontos.first() else {
            continue;
        };
        let x0 = primeiro.p;
        let mut faces: Vec<usize> = Vec::new();
        for pn in pontos {
            if !faces.contains(&pn.face) {
                faces.push(pn.face);
            }
        }
        let mut dsl = [0.0_f64; 2];
        let mut ini: Option<f64> = None;
        let mut res = 0.0_f64;
        let mut med: BTreeMap<usize, Option<(V3, f64)>> = BTreeMap::new();
        for passo in 0..=PASSOS {
            let x = soma(x0, soma(escala(base.r, dsl[0]), escala(base.u, dsl[1])));
            med = faces.iter().map(|&f| (f, na_superficie(f, x))).collect();
            res = med
                .values()
                .filter_map(|v| v.map(|(_, d)| d.abs()))
                .fold(0.0_f64, f64::max);
            ini.get_or_insert(res);
            if passo == PASSOS || res < tol::PARADO_NO_EXATO {
                break;
            }
            // (m, h) no papel: a normal da superfície com h = -d; sem leitor, a normal do triângulo, h = 0.
            let mut mh: Vec<(P2, f64)> = Vec::new();
            for pn in pontos {
                let par = match med.get(&pn.face).copied().flatten() {
                    Some((n, d)) => (proj(n), -d),
                    None => (proj(pn.n), 0.0),
                };
                if norma2(par.0) >= tol::RASANTE_VISTA {
                    mh.push(par);
                }
            }
            let Some(&(m1, h1)) = mh.first() else {
                break;
            };
            // `max` do protótipo: no empate vale o primeiro.
            let mut melhor: Option<(f64, (P2, f64))> = None;
            for &x2 in &mh {
                let k = (m1[0] * x2.0[1] - m1[1] * x2.0[0]).abs() / norma2(m1) / norma2(x2.0);
                match melhor {
                    None => melhor = Some((k, x2)),
                    Some((bk, _)) if k > bk => melhor = Some((k, x2)),
                    Some(_) => {}
                }
            }
            let Some((_, (m2, h2))) = melhor else {
                break;
            };
            dsl = passo_do_no(dsl, (m1, h1), (m2, h2));
        }
        let ini0 = ini.unwrap_or(0.0);
        // Não melhorou: fica na malha (e a normal sai do ponto da corda).
        if res > ini0 {
            dsl = [0.0; 2];
            med = faces.iter().map(|&f| (f, na_superficie(f, x0))).collect();
        }
        for (&f, v) in &med {
            if let Some((n, _)) = v {
                mf.insert((no, f), *n);
            }
        }
        exato.insert(
            no,
            [
                no.0 as f64 * quantum + dsl[0],
                no.1 as f64 * quantum + dsl[1],
            ],
        );
    }
    (exato, mf)
}

/// Regiões: contorno de fora e os vazios dentro dele, por índice em `todos`. Cada vazio vai para o
/// contorno de fora que o contém. Vazio sem dono é `VazioForaDoConcreto`. Ordenadas como o protótipo
/// (pelo contorno de fora, lexicograficamente).
fn agrupa_regioes(todos: &[(Vec<P2>, f64)]) -> Result<Vec<(usize, Vec<usize>)>, ErroFormaVista> {
    let mut fora: Vec<(f64, usize)> = Vec::new();
    let mut vazios: Vec<usize> = Vec::new();
    for (k, (_, a)) in todos.iter().enumerate() {
        if *a > 0.0 {
            fora.push((*a, k));
        } else if *a < 0.0 {
            vazios.push(k);
        }
    }
    fora.sort_by(|x, y| cmp_f(x.0, y.0));
    let mut reg: Vec<(usize, Vec<usize>)> = fora.iter().map(|&(_, k)| (k, Vec::new())).collect();
    for v in vazios {
        let Some((laco, _)) = todos.get(v) else {
            continue;
        };
        let (Some(a), Some(b)) = (laco.first(), laco.get(1)) else {
            continue;
        };
        let p: P2 = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        let dono = reg.iter().position(|x| {
            todos
                .get(x.0)
                .is_some_and(|(f, _)| dentro_par_impar(std::slice::from_ref(f), p))
        });
        match dono.and_then(|k| reg.get_mut(k)) {
            Some(x) => x.1.push(v),
            None => return Err(ErroFormaVista::VazioForaDoConcreto),
        }
    }
    reg.sort_by(|x, y| {
        let lx: &[P2] = todos.get(x.0).map_or(&[], |t| t.0.as_slice());
        let ly: &[P2] = todos.get(y.0).map_or(&[], |t| t.0.as_slice());
        cmp_pontos(lx, ly)
    });
    Ok(reg)
}

/// Seção da peça pelo plano `plano` (local, ao longo do olhar `base.d`) (V3). Erro `SecaoAberta` se a
/// malha não fecha, e `VazioForaDoConcreto` se um vazio não está dentro de nenhuma região.
pub(crate) fn secao(pc: &PecaForma, base: Base, plano: f64) -> Result<SecaoPeca, ErroFormaVista> {
    let Cortes {
        pedacos,
        ex,
        curvos,
    } = cortes_da_malha(pc, &base, plano);
    let brutos = lacos_orientados(&pedacos)?;

    // Laços: fino demais sai (V3c); os demais, limpos e com o sentido do laço original; depois
    // convertidos para metros, guardando também a grade de cada ponto (para A9).
    let mut todos: Vec<(Vec<P2>, f64, Vec<Grade>)> = Vec::new();
    let q = tol::QUANTUM_ORDEM_CORTE;
    for l in brutos {
        let area2 = area2_exata(&l);
        let per = perimetro_em_casas(&l);
        if (area2 as f64).abs() / 2.0 <= tol::LACO_FINO_EM_QUANTA * per {
            continue;
        }
        let positivo = area2 > 0;
        let limpo = concreto::limpar(&l, true);
        if limpo.len() < 3 {
            continue;
        }
        let orientado: Vec<Grade> = if (area2_exata(&limpo) > 0) != positivo {
            let mut v: Vec<Grade> = Vec::with_capacity(limpo.len());
            if let Some((&primeiro, resto)) = limpo.split_first() {
                v.push(primeiro);
                v.extend(resto.iter().rev().copied());
            }
            v
        } else {
            limpo
        };
        let metros: Vec<P2> = orientado
            .iter()
            .map(|&(x, y)| [x as f64 * q, y as f64 * q])
            .collect();
        let a = area_laco(&metros);
        todos.push((metros, a, orientado));
    }

    let area = todos.iter().fold(0.0_f64, |acc, (_, a, _)| acc + a);
    let pares: Vec<(Vec<P2>, f64)> = todos.iter().map(|(m, a, _)| (m.clone(), *a)).collect();
    let agrupados = agrupa_regioes(&pares)?;

    // A9: cada laço com a superfície exata nos nós da grade (ponto sem nó fica como está).
    let (exato, mf) = exato_dos_nos(pc, &base, &ex, q);
    let exatos_de: Vec<Vec<P2>> = todos
        .iter()
        .map(|(m, _, g)| {
            g.iter()
                .zip(m.iter())
                .map(|(gr, p)| exato.get(gr).copied().unwrap_or(*p))
                .collect()
        })
        .collect();

    // A10: cumes das faces curvas, na superfície exata.
    let mut candidatos: Vec<(P2, usize)> = Vec::new();
    for (s, e, f, ns, ne) in curvos {
        let mx3 = mf.get(&(s, f)).copied().unwrap_or(ns);
        let my3 = mf.get(&(e, f)).copied().unwrap_or(ne);
        let mx = [produto(mx3, base.r), produto(mx3, base.u)];
        let my = [produto(my3, base.r), produto(my3, base.u)];
        if norma2(mx).min(norma2(my)) < tol::RASANTE_VISTA {
            continue;
        }
        let (mx, my) = (unitario2(mx), unitario2(my));
        if let (Some(&ps), Some(&pe)) = (exato.get(&s), exato.get(&e)) {
            let l3 = norma2([pe[0] - ps[0], pe[1] - ps[1]]);
            candidatos.extend(cume(ps, pe, [-mx[1], mx[0]], [-my[1], my[0]], l3));
        }
    }

    let laco_de = |k: usize| -> Vec<P2> { todos.get(k).map(|t| t.0.clone()).unwrap_or_default() };
    let exato_laco = |k: usize| -> Vec<P2> { exatos_de.get(k).cloned().unwrap_or_default() };
    let mut reg: Regioes = Vec::with_capacity(agrupados.len());
    let mut lacos: Vec<Vec<P2>> = Vec::new();
    let mut exatos: Vec<Vec<P2>> = Vec::new();
    for (f, vs) in &agrupados {
        let mut ordem: Vec<usize> = vec![*f];
        ordem.extend(vs.iter().copied());
        for &k in &ordem {
            lacos.push(laco_de(k));
            exatos.push(exato_laco(k));
        }
        reg.push((laco_de(*f), vs.iter().map(|&v| laco_de(v)).collect()));
    }
    Ok(SecaoPeca {
        regioes: reg,
        area,
        lacos,
        exatos,
        candidatos,
    })
}

#[cfg(test)]
mod testes {

    /// Superfície de uma linha `S` do dourado (formato de `tests/forma_vista_comum/mod.rs`).
    fn sup_da_linha(t: &[&str]) -> SuperficieFace {
        let v: Vec<f64> = t[1..]
            .iter()
            .filter_map(|c| c.parse::<f64>().ok())
            .collect();
        match t.first().copied().unwrap_or("") {
            "plano" => SuperficieFace::Plano {
                ponto: [v[0], v[1], v[2]],
                normal: [v[3], v[4], v[5]],
            },
            "cone" => SuperficieFace::Cone {
                centro: [v[0], v[1], v[2]],
                eixo: [v[3], v[4], v[5]],
                raio: v[6],
                seno_semi: v[7],
                cos_semi: v[8],
            },
            "esfera" => SuperficieFace::Esfera {
                centro: [v[0], v[1], v[2]],
                raio: v[3],
            },
            "toro" => SuperficieFace::Toro {
                centro: [v[0], v[1], v[2]],
                normal: [v[3], v[4], v[5]],
                raio_maior: v[6],
                raio_menor: v[7],
            },
            "spline" => {
                let g: Vec<usize> = t[1..5].iter().filter_map(|c| c.parse().ok()).collect();
                let (grau_u, grau_v, nu, nv) = (g[0], g[1], g[2], g[3]);
                let resto: Vec<f64> = t[5..]
                    .iter()
                    .filter_map(|c| c.parse::<f64>().ok())
                    .collect();
                let nu_nos = nu + grau_u + 1;
                let nv_nos = nv + grau_v + 1;
                SuperficieFace::Spline(super::super::superficie::SplineRacional {
                    grau_u,
                    grau_v,
                    nu,
                    nv,
                    u_nos: resto[..nu_nos].to_vec(),
                    v_nos: resto[nu_nos..nu_nos + nv_nos].to_vec(),
                    pontos: resto[nu_nos + nv_nos..]
                        .chunks(4)
                        .map(|p| [p[0], p[1], p[2], p[3]])
                        .collect(),
                })
            }
            _ => SuperficieFace::SemLeitor,
        }
    }

    /// Malha de um dourado: `V`, `T` (com a face) e `S` na ordem das faces.
    fn malha_do_dourado(texto: &str) -> MalhaForma {
        let mut m = MalhaForma {
            vertices: Vec::new(),
            triangulos: Vec::new(),
            face_do_triangulo: Vec::new(),
            superficies: Vec::new(),
        };
        for linha in texto.lines() {
            let t: Vec<&str> = linha.split_whitespace().collect();
            match t.first().copied() {
                Some("V") => {
                    let v: Vec<f64> = t[1..].iter().filter_map(|c| c.parse().ok()).collect();
                    m.vertices.push([v[0], v[1], v[2]]);
                }
                Some("T") => {
                    let v: Vec<usize> = t[1..].iter().filter_map(|c| c.parse().ok()).collect();
                    m.triangulos.push([v[0], v[1], v[2]]);
                    m.face_do_triangulo.push(v[3]);
                }
                Some("S") => m.superficies.push(sup_da_linha(&t[1..])),
                _ => {}
            }
        }
        m
    }

    /// Base (r, u, d) de um olhar unitário: `r` é horizontal (ou `e1` se o olhar é quase vertical).
    fn base_de(d: V3) -> Base {
        let up = if d[2].abs() > 0.99 {
            [0.0, 1.0, 0.0]
        } else {
            [0.0, 0.0, 1.0]
        };
        let r = unitaria(cruz(d, up));
        let u = cruz(r, d);
        Base { r, u, d }
    }

    fn produto3(a: V3, b: V3) -> f64 {
        a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
    }

    /// B1 «todo nó na superfície» (correção 4a): cada ponto exato da seção está a até 2 µm de alguma
    /// superfície da peça, com `com_sinal`. Tomada, cilindro_cone, ancora e caixa_furo_cego; quatro
    /// olhares e nove planos de 3 % a 97 % da altura ao longo do olhar.
    #[test]
    fn todo_no_esta_na_superficie() {
        let pecas: [(&str, &str); 4] = [
            (
                "tomada",
                include_str!("../../tests/dados/forma_vista/tomada.txt"),
            ),
            (
                "cilindro_cone",
                include_str!("../../tests/dados/forma_vista/cilindro_cone.txt"),
            ),
            (
                "ancora",
                include_str!("../../tests/dados/forma_vista/ancora.txt"),
            ),
            (
                "caixa_furo_cego",
                include_str!("../../tests/dados/forma_vista/caixa_furo_cego.txt"),
            ),
        ];
        let olhares: [V3; 4] = [
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.6, 0.64, 0.48],
        ];
        for (nome, texto) in pecas {
            let pc = PecaForma::nova(&malha_do_dourado(texto)).expect("malha");
            let grades: Vec<Vec<(f64, f64, V3)>> =
                pc.sup.iter().map(|s| s.amostras_da_face()).collect();
            for olhar in olhares {
                let d = unitaria(olhar);
                let base = base_de(d);
                let prof: Vec<f64> = pc.vertices.iter().map(|v| produto3(*v, d)).collect();
                let lo = prof.iter().copied().fold(f64::INFINITY, f64::min);
                let hi = prof.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                for k in 0..9 {
                    let frac = 0.03 + 0.94 * (k as f64) / 8.0;
                    let pl = lo + frac * (hi - lo);
                    let sec = secao(
                        &pc,
                        Base {
                            r: base.r,
                            u: base.u,
                            d: base.d,
                        },
                        pl,
                    )
                    .expect("seção");
                    let mut pior = 0.0_f64;
                    for laco in &sec.exatos {
                        for p in laco {
                            let x3 = [
                                base.r[0] * p[0] + base.u[0] * p[1] + d[0] * pl,
                                base.r[1] * p[0] + base.u[1] * p[1] + d[1] * pl,
                                base.r[2] * p[0] + base.u[2] * p[1] + d[2] * pl,
                            ];
                            let melhor = pc
                                .sup
                                .iter()
                                .enumerate()
                                .filter_map(|(f, s)| {
                                    s.com_sinal(x3, &grades[f]).map(|(_, dist)| dist.abs())
                                })
                                .fold(f64::INFINITY, f64::min);
                            if melhor.is_finite() {
                                pior = pior.max(melhor);
                            }
                            assert!(
                                melhor <= 2e-6,
                                "{nome} olhar {olhar:?} plano {pl}: ponto {x3:?} a {melhor:e} m da superfície"
                            );
                        }
                    }
                }
            }
        }
    }

    /// Prisma de `n` lados (raio 1, altura 3, eixo z): lados como cilindro (cone de semiângulo 0).
    fn prisma_cilindro(n: usize) -> MalhaForma {
        let mut m = MalhaForma {
            vertices: Vec::new(),
            triangulos: Vec::new(),
            face_do_triangulo: Vec::new(),
            superficies: Vec::new(),
        };
        let ang = |k: usize| std::f64::consts::TAU * (k as f64) / (n as f64);
        for k in 0..n {
            m.vertices.push([ang(k).cos(), ang(k).sin(), 0.0]);
        }
        for k in 0..n {
            m.vertices.push([ang(k).cos(), ang(k).sin(), 3.0]);
        }
        let c0 = m.vertices.len();
        m.vertices.push([0.0, 0.0, 0.0]);
        let ct = m.vertices.len();
        m.vertices.push([0.0, 0.0, 3.0]);
        let (b, t) = (|k: usize| k % n, |k: usize| n + k % n);
        for k in 0..n {
            m.triangulos.push([b(k), b(k + 1), t(k + 1)]);
            m.face_do_triangulo.push(k);
            m.triangulos.push([b(k), t(k + 1), t(k)]);
            m.face_do_triangulo.push(k);
            m.triangulos.push([c0, b(k + 1), b(k)]);
            m.face_do_triangulo.push(n);
            m.triangulos.push([ct, t(k), t(k + 1)]);
            m.face_do_triangulo.push(n + 1);
        }
        for _ in 0..n {
            m.superficies.push(SuperficieFace::Cone {
                centro: [0.0, 0.0, 0.0],
                eixo: [0.0, 0.0, 1.0],
                raio: 1.0,
                seno_semi: 0.0,
                cos_semi: 1.0,
            });
        }
        m.superficies.push(SuperficieFace::Plano {
            ponto: [0.0, 0.0, 0.0],
            normal: [0.0, 0.0, -1.0],
        });
        m.superficies.push(SuperficieFace::Plano {
            ponto: [0.0, 0.0, 3.0],
            normal: [0.0, 0.0, 1.0],
        });
        m
    }

    /// Volta à malha (correção 4a): cilindro R = 1, 24 lados, planos a várias distâncias do eixo. Conta
    /// os nós que saem da malha e os que ficam na grade com a superfície longe (2 µm), que é a volta.
    #[test]
    fn volta_a_malha_no_cilindro_perto_do_eixo() {
        let pc = PecaForma::nova(&prisma_cilindro(24)).expect("prisma");
        let grades: Vec<Vec<(f64, f64, V3)>> =
            pc.sup.iter().map(|s| s.amostras_da_face()).collect();
        let d = [1.0, 0.0, 0.0];
        let base = base_de(d);
        for dist in [
            0.5, 0.9, 0.95, 0.97, 0.98, 0.985, 0.99, 0.995, 0.998, 0.999, 0.9995,
        ] {
            let sec = secao(
                &pc,
                Base {
                    r: base.r,
                    u: base.u,
                    d,
                },
                dist,
            )
            .expect("seção");
            let (mut movidos, mut na_grade_longe, mut na_grade_perto) = (0usize, 0usize, 0usize);
            for (laco_ex, laco_gr) in sec.exatos.iter().zip(&sec.lacos) {
                for (p, g) in laco_ex.iter().zip(laco_gr) {
                    let x3 = [
                        base.r[0] * p[0] + base.u[0] * p[1] + d[0] * dist,
                        base.r[1] * p[0] + base.u[1] * p[1] + d[1] * dist,
                        base.r[2] * p[0] + base.u[2] * p[1] + d[2] * dist,
                    ];
                    let cil = pc.sup[..24]
                        .iter()
                        .enumerate()
                        .filter_map(|(f, s)| s.com_sinal(x3, &grades[f]).map(|(_, dd)| dd.abs()))
                        .fold(f64::INFINITY, f64::min);
                    // Normal do cilindro no nó, projetada no plano do corte: |m| < RASANTE não desloca.
                    let nrm = (x3[0] * x3[0] + x3[1] * x3[1]).sqrt();
                    let mx = (x3[0] * base.r[0] + x3[1] * base.r[1]) / nrm;
                    let my = (x3[0] * base.u[0] + x3[1] * base.u[1]) / nrm;
                    let m_abs = mx.hypot(my);
                    if (p[0] - g[0]).abs() > 1e-12 || (p[1] - g[1]).abs() > 1e-12 {
                        movidos += 1;
                    } else if cil > 2e-6 {
                        // Nó parado na malha, longe da superfície: só é aceito se for rasante (sem
                        // passo). Nó longe e não rasante seria volta indevida.
                        assert!(
                            m_abs < tol::RASANTE_VISTA,
                            "plano {dist}: nó {g:?} parado a {cil:e} m com |m| = {m_abs}"
                        );
                        na_grade_longe += 1;
                    } else {
                        na_grade_perto += 1;
                    }
                }
            }
            let _ = (movidos, na_grade_longe, na_grade_perto);
        }
    }

    /// I6 (A9): o par `(m, h)` à mão. Normais ortogonais: d = (h1, h2). Normais paralelas: só ao longo
    /// de `m1`, d = h1·m1/|m1|². Normais em 45°: a solução de `d·m1 = h1`, `d·m2 = h2`.
    #[test]
    fn passo_do_no_com_pares_a_mao() {
        let ortogonais = passo_do_no([0.0, 0.0], ([1.0, 0.0], 0.001), ([0.0, 1.0], 0.002));
        assert!((ortogonais[0] - 0.001).abs() <= 1e-12 && (ortogonais[1] - 0.002).abs() <= 1e-12);
        let paralelas = passo_do_no([0.0, 0.0], ([1.0, 0.0], 0.001), ([2.0, 0.0], 0.003));
        assert!((paralelas[0] - 0.001).abs() <= 1e-12 && paralelas[1].abs() <= 1e-12);
        let r = std::f64::consts::FRAC_1_SQRT_2;
        let d = passo_do_no([0.0, 0.0], ([1.0, 0.0], 0.001), ([r, r], 0.002));
        // d·(1,0) = d_x = 0,001; d·(r,r) = r(d_x + d_y) = 0,002.
        assert!((d[0] - 0.001).abs() <= 1e-12, "dx {}", d[0]);
        assert!((d[1] - (0.002 / r - 0.001)).abs() <= 1e-9, "dy {}", d[1]);
    }
    use super::super::peca::MalhaForma;
    use super::super::superficie::{SuperficieFace, V3, cruz};
    use super::*;

    /// T-G: um vazio (laço de área negativa) sem contorno de fora que o contenha é erro, e não some.
    #[test]
    fn vazio_sem_dono_e_erro() {
        let quadrado_horario: Vec<P2> = vec![[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]];
        let area = area_laco(&quadrado_horario);
        assert!(area < 0.0, "o quadrado horário tem de ter área negativa");
        let sozinho = agrupa_regioes(&[(quadrado_horario, area)]);
        assert_eq!(sozinho.err(), Some(ErroFormaVista::VazioForaDoConcreto));
    }

    /// V3c (K1): uma tira de 3 µm de largura (1 m × 3 µm, cortada ao meio no plano z = 0,5) é laço fino
    /// e sai da seção: não há região nem área. Sem a regra, a tira viraria região de 3 mm².
    #[test]
    fn laco_fino_de_3_micrometros_sai_da_secao() {
        let l = 1.0;
        let w = 3e-6;
        let vertices: Vec<V3> = vec![
            [0.0, 0.0, 0.0],
            [l, 0.0, 0.0],
            [l, w, 0.0],
            [0.0, w, 0.0],
            [0.0, 0.0, 1.0],
            [l, 0.0, 1.0],
            [l, w, 1.0],
            [0.0, w, 1.0],
        ];
        // Faces: fundo z0, topo z1, frente y0, costas y1, esquerda x0, direita x1; dois triângulos cada.
        let triangulos: [[usize; 3]; 12] = [
            [0, 2, 1],
            [0, 3, 2],
            [4, 5, 6],
            [4, 6, 7],
            [0, 1, 5],
            [0, 5, 4],
            [3, 7, 6],
            [3, 6, 2],
            [0, 4, 7],
            [0, 7, 3],
            [1, 2, 6],
            [1, 6, 5],
        ];
        let normais: [V3; 6] = [
            [0.0, 0.0, -1.0],
            [0.0, 0.0, 1.0],
            [0.0, -1.0, 0.0],
            [0.0, 1.0, 0.0],
            [-1.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
        ];
        let pontos: [V3; 6] = [
            [0.0; 3],
            [0.0, 0.0, 1.0],
            [0.0; 3],
            [0.0, w, 0.0],
            [0.0; 3],
            [l, 0.0, 0.0],
        ];
        let mut m = crate::forma_vista::MalhaForma {
            vertices,
            triangulos: Vec::new(),
            face_do_triangulo: Vec::new(),
            superficies: Vec::new(),
        };
        for (k, (ponto, normal)) in pontos.iter().zip(normais.iter()).enumerate() {
            m.superficies.push(SuperficieFace::Plano {
                ponto: *ponto,
                normal: *normal,
            });
            for t in triangulos.iter().skip(2 * k).take(2) {
                m.triangulos.push(*t);
                m.face_do_triangulo.push(k);
            }
        }
        let pc = PecaForma::nova(&m).expect("tira fina");
        let base = Base {
            r: [1.0, 0.0, 0.0],
            u: [0.0, 1.0, 0.0],
            d: [0.0, 0.0, 1.0],
        };
        let sec = secao(&pc, base, 0.5).expect("seção da tira");
        assert!(
            sec.regioes.is_empty(),
            "a tira de 3 µm virou região: {:?}",
            sec.regioes.len()
        );
        assert_eq!(sec.area, 0.0, "área da tira");
    }

    /// Um vazio dentro de um contorno de fora vai para esse contorno, sem erro.
    #[test]
    fn vazio_com_dono_vai_para_o_contorno_de_fora() {
        let fora: Vec<P2> = vec![[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]];
        let vazio: Vec<P2> = vec![[0.5, 0.5], [0.5, 1.5], [1.5, 1.5], [1.5, 0.5]];
        let a_fora = area_laco(&fora);
        let a_vazio = area_laco(&vazio);
        let reg = agrupa_regioes(&[(fora, a_fora), (vazio, a_vazio)]).expect("vazio com dono");
        assert_eq!(reg.len(), 1);
        assert_eq!(reg.first().map(|r| r.1.len()), Some(1));
    }

    /// I2e (correção 5): dois sólidos encostados (caixas de 1 m, a de cá em x de 0 a 1 e a de lá de 1 a
    /// 2), cortados em z = 0,5. Os triângulos da face comum se anulam aos pares (V3b), mas entram na
    /// lista de nós (`ex`) antes da anulação: o ponto da diagonal da face comum, (1; 0,5; 0,5), tem
    /// quatro passagens (uma por triângulo, dos dois lados), e não é ponta de nenhum pedaço do contorno.
    #[test]
    fn triangulo_anulado_por_v3b_entra_na_lista_de_nos() {
        const VS: [[f64; 3]; 8] = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
        ];
        // Triângulos e planos das seis faces de uma caixa (f0 fundo, f1 topo, f2 frente, f3 fundo do
        // y, f4 esquerda, f5 direita), com a normal para fora.
        const TRIS: [([usize; 3], usize); 12] = [
            ([0, 3, 2], 0),
            ([0, 2, 1], 0),
            ([4, 5, 6], 1),
            ([4, 6, 7], 1),
            ([0, 1, 5], 2),
            ([0, 5, 4], 2),
            ([3, 7, 6], 3),
            ([3, 6, 2], 3),
            ([0, 4, 7], 4),
            ([0, 7, 3], 4),
            ([1, 2, 6], 5),
            ([1, 6, 5], 5),
        ];
        const PLANOS: [([f64; 3], [f64; 3]); 6] = [
            ([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
            ([0.0, 0.0, 1.0], [0.0, 0.0, 1.0]),
            ([0.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
            ([0.0, 1.0, 0.0], [0.0, 1.0, 0.0]),
            ([0.0, 0.0, 0.0], [-1.0, 0.0, 0.0]),
            ([1.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
        ];
        let mut texto = String::new();
        for dx in [0.0, 1.0] {
            for v in VS {
                texto += &format!("V {} {} {}\n", v[0] + dx, v[1], v[2]);
            }
        }
        for (k, dx) in [0usize, 1].into_iter().enumerate() {
            for (t, f) in TRIS {
                let off = 8 * k;
                texto += &format!(
                    "T {} {} {} {}\n",
                    t[0] + off,
                    t[1] + off,
                    t[2] + off,
                    f + 6 * dx
                );
            }
        }
        for dx in [0.0, 1.0] {
            for (p, n) in PLANOS {
                texto += &format!(
                    "S plano {} {} {} {} {} {}\n",
                    p[0] + dx,
                    p[1],
                    p[2],
                    n[0],
                    n[1],
                    n[2]
                );
            }
        }
        let pc = PecaForma::nova(&malha_do_dourado(&texto)).expect("dois sólidos encostados");
        let d = [0.0, 0.0, 1.0];
        let base = base_de(d);
        let cortes = cortes_da_malha(&pc, &base, 0.5);
        let no = |p: V3| (casa(produto3(p, base.r)), casa(produto3(p, base.u)));
        let diagonal = no([1.0, 0.5, 0.5]);
        // Cada um dos quatro triângulos da face comum (dois de cada caixa) põe a diagonal na lista, e
        // o que se anula em V3b também põe: 4 passagens, não 2.
        assert_eq!(
            cortes.ex.get(&diagonal).map_or(0, Vec::len),
            4,
            "a diagonal da face comum não entrou na lista de cada triângulo"
        );
        assert!(
            cortes
                .pedacos
                .iter()
                .all(|(a, b)| *a != diagonal && *b != diagonal),
            "o nó da diagonal saiu como ponta do contorno"
        );
    }
}

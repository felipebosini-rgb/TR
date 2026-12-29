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
//! Erro `SecaoAberta` se a malha não fecha (segmentos sem par de pontas), e `VazioForaDoConcreto` se
//! um vazio não está dentro de nenhuma região.

use std::collections::BTreeMap;

use civil_base::tol;

use super::ErroFormaVista;
use super::contorno::Base;
use super::peca::PecaForma;
use super::plano::{Grade, P2, area_laco, cmp_f, cmp_pontos, dentro_par_impar, lacos_orientados};
use super::superficie::produto;
use crate::concreto;

/// Seção da peça: regiões (contorno de fora e vazios dentro dele), área com sinal e todos os laços.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SecaoPeca {
    /// Regiões de concreto: `(fora, vazios)`, o contorno de fora anti-horário e os vazios horários.
    pub(crate) regioes: Vec<(Vec<P2>, Vec<Vec<P2>>)>,
    /// Área da seção, em metros quadrados: soma dos laços com sinal.
    pub(crate) area: f64,
    /// Todos os laços, na ordem das regiões (cada contorno de fora seguido dos seus vazios).
    pub(crate) lacos: Vec<Vec<P2>>,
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

/// Segmentos orientados da seção (V3a e V3b), já com a contagem de pares iguais e contrários
/// anulada. Cada aresta cortada tem um só ponto na grade, nas duas faces que a dividem.
fn segmentos_da_malha(pc: &PecaForma, base: &Base, plano: f64) -> Vec<(Grade, Grade)> {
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
    for t in &pc.triangulos {
        let mut sai: Option<Grade> = None;
        let mut entra: Option<Grade> = None;
        let [t0, t1, t2] = *t;
        for (a, b) in [(t0, t1), (t1, t2), (t2, t0)] {
            if ca(a) && !ca(b) {
                sai = Some(ponto_da_aresta(a, b));
            } else if ca(b) && !ca(a) {
                entra = Some(ponto_da_aresta(b, a));
            }
        }
        let (Some(s), Some(e)) = (sai, entra) else {
            continue;
        };
        if s == e {
            continue;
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
    pedacos
}

/// Regiões: contorno de fora e os vazios dentro dele.
type Regioes = Vec<(Vec<P2>, Vec<Vec<P2>>)>;

/// Regiões a partir dos laços já em metros: contorno de fora (área positiva) e vazios (negativa),
/// cada vazio no contorno de fora que o contém. Vazio sem dono é `VazioForaDoConcreto`.
fn agrupa_regioes(todos: &[(Vec<P2>, f64)]) -> Result<Regioes, ErroFormaVista> {
    let mut fora: Vec<(f64, Vec<P2>)> = Vec::new();
    let mut vazios: Vec<Vec<P2>> = Vec::new();
    for (l, a) in todos {
        if *a > 0.0 {
            fora.push((*a, l.clone()));
        } else if *a < 0.0 {
            vazios.push(l.clone());
        }
    }
    fora.sort_by(|x, y| cmp_f(x.0, y.0));
    let mut reg: Vec<(Vec<P2>, Vec<Vec<P2>>)> =
        fora.into_iter().map(|(_, l)| (l, Vec::new())).collect();
    for v in vazios {
        let (Some(a), Some(b)) = (v.first(), v.get(1)) else {
            continue;
        };
        let p: P2 = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        let dono = reg
            .iter()
            .position(|x| dentro_par_impar(std::slice::from_ref(&x.0), p));
        match dono.and_then(|k| reg.get_mut(k)) {
            Some(x) => x.1.push(v),
            None => return Err(ErroFormaVista::VazioForaDoConcreto),
        }
    }
    reg.sort_by(|x, y| cmp_pontos(&x.0, &y.0));
    Ok(reg)
}

/// Seção da peça pelo plano `plano` (local, ao longo do olhar `base.d`) (V3). Erro `SecaoAberta` se a
/// malha não fecha, e `VazioForaDoConcreto` se um vazio não está dentro de nenhuma região.
pub(crate) fn secao(pc: &PecaForma, base: Base, plano: f64) -> Result<SecaoPeca, ErroFormaVista> {
    let pedacos = segmentos_da_malha(pc, &base, plano);
    let brutos = lacos_orientados(&pedacos)?;

    // Laços: fino demais sai (V3c); os demais, limpos e com o sentido do laço original; depois
    // convertidos para metros.
    let mut todos: Vec<(Vec<P2>, f64)> = Vec::new();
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
        todos.push((metros, a));
    }

    let area = todos.iter().fold(0.0_f64, |acc, (_, a)| acc + a);
    let reg = agrupa_regioes(&todos)?;
    let lacos: Vec<Vec<P2>> = reg
        .iter()
        .flat_map(|(f, vs)| std::iter::once(f.clone()).chain(vs.iter().cloned()))
        .collect();
    Ok(SecaoPeca {
        regioes: reg,
        area,
        lacos,
    })
}

#[cfg(test)]
mod testes {
    use super::super::superficie::{SuperficieFace, V3};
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
}

//! Contorno aparente e lado alto da vista (A3 a A7 e V5 do protótipo `forma_vista.py`).
//!
//! A3: o contorno aparente das faces curvas é a linha em que a normal exata troca de lado com o
//! olhar; A4 leva cada ponto da corda para a superfície; A5 afasta o segmento para fora da face (com
//! a flecha da face, na conta por face); A6 põe o ponto da aresta viva na curva comum às duas faces;
//! A7 emenda e simplifica a cadeia (Douglas-Peucker, com a profundidade valendo `FUNDO_CONTORNO_VISTA`).
//! V5: o lado alto de cada linha desenhada, `+1` à esquerda da direção `a -> b`, `-1` à direita, `0`.
//!
//! Os nós são numerados na ordem em que aparecem (como as chaves do `dict` do protótipo), e as
//! listas de ligação mantêm a ordem de inserção: os inícios das cadeias dependem disso.

use std::collections::{BTreeSet, HashMap};

use civil_base::tol;

use super::peca::PecaForma;
use super::superficie::{V3, cruz, escala, norma, produto, soma, sub, unitaria};

/// Sistema de olhar da vista: direita `r`, cima `u` e profundidade `d` (unitários, em metros).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Base {
    /// Direita do desenho.
    pub(crate) r: V3,
    /// Cima do desenho.
    pub(crate) u: V3,
    /// Sentido do olhar (unitário).
    pub(crate) d: V3,
}

/// Nó do contorno aparente: um canto de costas com `f` zerado, ou um ponto sobre uma aresta cruzada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum No {
    /// Canto de costas zerado: o ponto é o próprio vértice (`(face, vb)` do protótipo).
    Vertice {
        /// Face do triângulo.
        face: usize,
        /// Vértice de costas.
        vertice: usize,
    },
    /// Ponto sobre a aresta entre `menor` e `maior` (`(face, va, vb)` do protótipo).
    Aresta {
        /// Face do triângulo.
        face: usize,
        /// Vértice de menor número.
        menor: usize,
        /// Vértice de maior número.
        maior: usize,
    },
}

impl No {
    /// Face do nó.
    fn face(self) -> usize {
        match self {
            No::Vertice { face, .. } | No::Aresta { face, .. } => face,
        }
    }
}

/// Segmento do contorno aparente, já emendado e simplificado (A7): pontas no espaço da malha, lado
/// alto (V5) e o afastamento para o teste de visibilidade (A5).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SegContorno {
    /// Ponta inicial, no espaço da malha (sem a rotação da vista).
    pub(crate) a: V3,
    /// Ponta final.
    pub(crate) b: V3,
    /// Lado alto em relação a `a -> b` (V5).
    pub(crate) alto: i8,
    /// Afastamento para fora da face (A5), usado só no teste de visibilidade.
    pub(crate) afastamento: V3,
}

/// Contorno aparente: os segmentos (A7) e, por aresta viva, os pontos de quebra da curva (A6), com o
/// peso de cada ponto do vértice de menor número para o de maior.
#[derive(Debug, Clone, Default)]
pub(crate) struct Contorno {
    /// Segmentos do contorno, na ordem das cadeias.
    pub(crate) segs: Vec<SegContorno>,
    /// Pontos de quebra por aresta viva, `(menor, maior)`.
    pub(crate) quebra: HashMap<(usize, usize), Vec<(f64, V3)>>,
}

/// Um lado de uma aresta viva: ponto oposto ao lado, normal interpolada e tipo (V5).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Lado {
    op: V3,
    n: V3,
    tipo: Tipo,
}

/// Tipo de face em relação ao olhar: de perfil, de frente (normal contra o olhar) ou de costas.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Tipo {
    Perfil,
    Frente,
    Costas,
}

/// Elemento `i` (0, 1 ou 2) de um trio.
pub(crate) fn canto<T: Copy>(v: [T; 3], i: usize) -> T {
    let [a, b, c] = v;
    match i % 3 {
        0 => a,
        1 => b,
        _ => c,
    }
}

/// Vértice `i` da peça, em metros (sem a origem); índice inexistente vira a origem.
fn ponto(pc: &PecaForma, i: usize) -> V3 {
    pc.vertices.get(i).copied().unwrap_or([0.0; 3])
}

/// Simplificação de cadeia (Douglas-Peucker, `simplificar` do protótipo). Devolve os índices que
/// ficam, em ordem. O ponto mais longe do segmento é o primeiro que chega ao máximo menos `empate`
/// (o contorno aparente usa `EMPATE_SIMPLIFICAR_VISTA`; o laço do corte, `EMPATE_LACO_VISTA`).
pub(crate) fn simplificar(q: &[V3], tolerancia: f64, empate: f64) -> Vec<usize> {
    let n = q.len();
    if n == 0 {
        return Vec::new();
    }
    let mut fica: BTreeSet<usize> = BTreeSet::from([0, n - 1]);
    let mut pilha: Vec<(usize, usize)> = vec![(0, n - 1)];
    while let Some((i, j)) = pilha.pop() {
        if j < i + 2 {
            continue;
        }
        let (Some(&qi), Some(&qj)) = (q.get(i), q.get(j)) else {
            continue;
        };
        let e = sub(qj, qi);
        let l2 = produto(e, e);
        let mut hs: Vec<f64> = Vec::with_capacity(j - i - 1);
        for &qm in q.iter().take(j).skip(i + 1) {
            let m = sub(qm, qi);
            let dvec = if l2 < tol::FECHADA_VISTA {
                m
            } else {
                let t = (produto(m, e) / l2).clamp(0.0, 1.0);
                sub(m, escala(e, t))
            };
            hs.push(norma(dvec));
        }
        let hmax = hs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let Some(k_rel) = hs.iter().position(|&h| h >= hmax - empate) else {
            continue;
        };
        let hk = hs.get(k_rel).copied().unwrap_or(0.0);
        let k = i + 1 + k_rel;
        if hk > tolerancia {
            fica.insert(k);
            pilha.push((i, k));
            pilha.push((k, j));
        }
    }
    fica.into_iter().collect()
}

/// Contorno aparente da peça para a vista `base` (A3 a A7). Só as faces curvas entram (as planas
/// não têm contorno).
pub(crate) fn contorno_aparente(pc: &PecaForma, base: Base) -> Contorno {
    // Face aproximada (sem leitor, ou normal média): A4 e A6 não tiram o ponto da corda (h = 0).
    let aproximada = pc.faces_aproximadas();
    let aprox_de_tri = |tri: usize| -> bool {
        pc.face_do_triangulo
            .get(tri)
            .and_then(|&f| aproximada.get(f))
            .copied()
            .unwrap_or(false)
    };
    let Base { r, u, d } = base;
    let viva_idx: HashMap<(usize, usize), usize> = pc
        .arestas
        .iter()
        .enumerate()
        .map(|(k, a)| (a.chave, k))
        .collect();
    let mut nos: Vec<(No, V3, V3)> = Vec::new();
    let mut indice: HashMap<No, usize> = HashMap::new();
    let mut em: Vec<Vec<usize>> = Vec::new();
    let mut em_ordem: Vec<usize> = Vec::new();
    let mut lados: Vec<(usize, usize)> = Vec::new();
    let mut quebra: HashMap<(usize, usize), Vec<(f64, V3)>> = HashMap::new();

    for (t, tr) in pc.triangulos.iter().enumerate() {
        let face = pc.face_do_triangulo.get(t).copied().unwrap_or(0);
        let plana = pc.plana.get(face).copied().unwrap_or(false);
        if plana {
            continue;
        }
        let nc3 = pc.normais.get(t).copied().unwrap_or([[0.0; 3]; 3]);
        // f = -(normal . olhar) em cada canto; |f| < PERFIL_VISTA vale 0; de frente tem f > 0.
        let mut f = [0.0_f64; 3];
        for (slot, nc) in f.iter_mut().zip(nc3.iter()) {
            let v = -produto(*nc, d);
            *slot = if v.abs() < tol::PERFIL_VISTA { 0.0 } else { v };
        }
        let fr = [f[0] > 0.0, f[1] > 0.0, f[2] > 0.0];
        let algum = fr.iter().any(|&x| x);
        let todos = fr.iter().all(|&x| x);
        if !(algum && !todos) {
            continue;
        }
        let tri = *tr;
        let mut nos_do_tri: Vec<usize> = Vec::new();
        for i in 0..3 {
            let j = (i + 1) % 3;
            if canto(fr, i) == canto(fr, j) {
                continue;
            }
            let (a, b) = if canto(fr, i) { (i, j) } else { (j, i) };
            let va = canto(tri, a);
            let vb = canto(tri, b);
            let fa = canto(f, a);
            let fb = canto(f, b);
            let w = fa / (fa - fb);
            let ch = (va.min(vb), va.max(vb));
            // `w == 1` no protótipo: o f do canto de costas foi zerado.
            let zerado = fb.abs() < tol::PERFIL_VISTA;
            let no = if zerado {
                No::Vertice { face, vertice: vb }
            } else {
                No::Aresta {
                    face,
                    menor: ch.0,
                    maior: ch.1,
                }
            };
            let id = match indice.get(&no) {
                Some(&id) => id,
                None => {
                    let ap = ponto(pc, va);
                    let bp = ponto(pc, vb);
                    let p0 = if zerado {
                        bp
                    } else {
                        soma(ap, escala(sub(bp, ap), w))
                    };
                    // A6: aresta viva com dois triângulos (e não zerada) leva o ponto para a curva.
                    let viz: Vec<(usize, usize, usize)> =
                        match viva_idx.get(&ch).and_then(|k| pc.arestas.get(*k)) {
                            Some(ar) if !zerado && ar.viva && ar.entradas.len() == 2 => {
                                ar.entradas.clone()
                            }
                            _ => Vec::new(),
                        };
                    let p: V3 = if let [(z1, c1, c2), (z2, d1, d2)] = viz.as_slice() {
                        let par = |z: usize, cmin: usize, cmax: usize| -> (V3, V3) {
                            let nz = pc.normais.get(z).copied().unwrap_or([[0.0; 3]; 3]);
                            if va < vb {
                                (canto(nz, cmin), canto(nz, cmax))
                            } else {
                                (canto(nz, cmax), canto(nz, cmin))
                            }
                        };
                        let (xa1, ya1) = par(*z1, *c1, *c2);
                        let (xa2, ya2) = par(*z2, *d1, *d2);
                        let n1 = unitaria(soma(escala(xa1, 1.0 - w), escala(ya1, w)));
                        let n2 = unitaria(soma(escala(xa2, 1.0 - w), escala(ya2, w)));
                        let h1 = if aprox_de_tri(*z1) {
                            0.0
                        } else {
                            0.5 * ((1.0 - w) * produto(sub(ap, p0), xa1)
                                + w * produto(sub(bp, p0), ya1))
                        };
                        let h2 = if aprox_de_tri(*z2) {
                            0.0
                        } else {
                            0.5 * ((1.0 - w) * produto(sub(ap, p0), xa2)
                                + w * produto(sub(bp, p0), ya2))
                        };
                        let c = produto(n1, n2);
                        let den = 1.0 - c * c;
                        let corr = soma(escala(n1, h1 - c * h2), escala(n2, h2 - c * h1));
                        let p = soma(p0, escala(corr, 1.0 / den));
                        quebra
                            .entry(ch)
                            .or_default()
                            .push((if va < vb { w } else { 1.0 - w }, p));
                        p
                    } else {
                        // A4: sai da corda e vai para a superfície, com as normais das duas pontas.
                        let na = canto(nc3, a);
                        let nb = canto(nc3, b);
                        let v = soma(
                            escala(na, (1.0 - w) * produto(sub(ap, p0), na)),
                            escala(nb, w * produto(sub(bp, p0), nb)),
                        );
                        if aproximada.get(face).copied().unwrap_or(false) {
                            p0
                        } else {
                            soma(p0, escala(v, 0.5))
                        }
                    };
                    let normal = unitaria(soma(
                        escala(canto(nc3, a), 1.0 - w),
                        escala(canto(nc3, b), w),
                    ));
                    let id = nos.len();
                    nos.push((no, p, normal));
                    em.push(Vec::new());
                    indice.insert(no, id);
                    id
                }
            };
            nos_do_tri.push(id);
        }
        let (n0, n1) = match nos_do_tri.as_slice() {
            [x, y] if x != y => (*x, *y),
            _ => continue,
        };
        for no in [n0, n1] {
            if em.get(no).is_some_and(|v| v.is_empty()) {
                em_ordem.push(no);
            }
            if let Some(v) = em.get_mut(no) {
                v.push(lados.len());
            }
        }
        lados.push((n0, n1));
    }

    // A7: cadeias de ligação, da ponta solta (ou do primeiro lado) até o fim.
    let mut feito = vec![false; lados.len()];
    let mut inicios: Vec<(usize, usize)> = Vec::new();
    for &no in &em_ordem {
        if let Some(ks) = em.get(no).filter(|ks| ks.len() != 2) {
            for &k in ks {
                inicios.push((k, no));
            }
        }
    }
    for (k, &(x, _)) in lados.iter().enumerate() {
        inicios.push((k, x));
    }
    let mut segs: Vec<SegContorno> = Vec::new();
    for (k0, n0) in inicios {
        if feito.get(k0).copied().unwrap_or(true) {
            continue;
        }
        let mut k = k0;
        let mut n = n0;
        let mut cad: Vec<usize> = vec![n0];
        loop {
            if let Some(v) = feito.get_mut(k) {
                *v = true;
            }
            let Some(&(x, y)) = lados.get(k) else {
                break;
            };
            let nxt = if x != n { x } else { y };
            cad.push(nxt);
            n = nxt;
            let prox = match em.get(n) {
                Some(lista) if lista.len() == 2 => lista
                    .iter()
                    .copied()
                    .find(|&z| !feito.get(z).copied().unwrap_or(true)),
                _ => None,
            };
            match prox {
                Some(z) => k = z,
                None => break,
            }
        }
        let pts: Vec<V3> = cad
            .iter()
            .map(|&no| nos.get(no).map(|x| x.1).unwrap_or([0.0; 3]))
            .collect();
        let pts3: Vec<V3> = pts
            .iter()
            .map(|p| {
                [
                    produto(*p, r),
                    produto(*p, u),
                    produto(*p, d) * tol::FUNDO_CONTORNO_VISTA,
                ]
            })
            .collect();
        let fica = simplificar(
            &pts3,
            tol::RETO_CONTORNO_VISTA,
            tol::EMPATE_SIMPLIFICAR_VISTA,
        );
        for (&i, &j) in fica.iter().zip(fica.iter().skip(1)) {
            let (Some(&a), Some(&b)) = (pts.get(i), pts.get(j)) else {
                continue;
            };
            let (Some(ni), Some(nj)) = (
                cad.get(i).and_then(|&no| nos.get(no)),
                cad.get(j).and_then(|&no| nos.get(no)),
            ) else {
                continue;
            };
            // Lado alto do trecho (V5, K3): `n` é a normal da A5 (soma das normais das pontas) e
            // `e = Qj - Qi`; o sinal de `(e·u)(n·r) - (e·r)(n·u)` diz de que lado fica o material.
            let n = unitaria(soma(ni.2, nj.2));
            let e = sub(b, a);
            let sinal = produto(e, u) * produto(n, r) - produto(e, r) * produto(n, u);
            let alto: i8 = if sinal.abs() < tol::NULO_VISTA {
                0
            } else if sinal > 0.0 {
                1
            } else {
                -1
            };
            let face_i = ni.0.face();
            let flecha = pc.flecha.get(face_i).copied().unwrap_or(0.0);
            let afastamento = escala(n, 2.0 * flecha + tol::COBERTURA_VISTA);
            segs.push(SegContorno {
                a,
                b,
                alto,
                afastamento,
            });
        }
    }
    Contorno { segs, quebra }
}

/// Lado alto de uma linha `a -> b` (V5), a partir das faces `entradas` da aresta: `+1` se o lado de
/// cá (ou o material contra o vazio) fica à esquerda de `a -> b`, `-1` à direita, `0` sem degrau.
/// `w` é onde a normal é tomada ao longo da aresta (o meio do pedaço, se ela foi quebrada).
pub(crate) fn lado_alto(
    pc: &PecaForma,
    a: V3,
    b: V3,
    entradas: &[(usize, usize, usize)],
    base: Base,
    w: f64,
) -> i8 {
    let Base { r, u, d } = base;
    if entradas.len() != 2 {
        return 0;
    }
    let (ax, ay) = (produto(a, r), produto(a, u));
    let (ex, ey) = (produto(b, r) - ax, produto(b, u) - ay);
    let mut lados: Vec<Lado> = Vec::with_capacity(2);
    for &(t, i, j) in entradas {
        let tri = pc.triangulos.get(t).copied().unwrap_or([0; 3]);
        let vop = canto(tri, 3usize.saturating_sub(i).saturating_sub(j));
        let op = ponto(pc, vop);
        let nc = pc.normais.get(t).copied().unwrap_or([[0.0; 3]; 3]);
        let n = unitaria(soma(escala(canto(nc, i), 1.0 - w), escala(canto(nc, j), w)));
        let x = produto(n, d);
        let tipo = if x.abs() < tol::PERFIL_VISTA {
            Tipo::Perfil
        } else if x < 0.0 {
            Tipo::Frente
        } else {
            Tipo::Costas
        };
        lados.push(Lado { op, n, tipo });
    }
    let [l0, l1] = match lados.as_slice() {
        [x, y] => [*x, *y],
        _ => return 0,
    };
    // Lado de um ponto `o` em relação à aresta: +1 à esquerda, -1 à direita, 0 se está na reta.
    let lado = |o: V3| -> i8 {
        let qx = produto(o, r) - ax;
        let qy = produto(o, u) - ay;
        let c = ex * qy - ey * qx;
        if c.abs() < tol::NULO_VISTA {
            0
        } else if c > 0.0 {
            1
        } else {
            -1
        }
    };
    if l0.tipo == Tipo::Perfil || l1.tipo == Tipo::Perfil {
        if l0.tipo == l1.tipo {
            return 0;
        }
        // A face de perfil sai da aresta para o fundo (aresta na ponta de cá) ou para cá?
        let (lk, lx) = if l0.tipo == Tipo::Perfil {
            (l0, l1)
        } else {
            (l1, l0)
        };
        let t = sub(b, a);
        let mut m = cruz(lk.n, t);
        if produto(m, sub(lk.op, a)) < 0.0 {
            m = escala(m, -1.0);
        }
        let nm = norma(m);
        let nm = if nm > 0.0 { nm } else { 1.0 };
        let md = produto(m, d) / nm;
        if md.abs() < tol::PERFIL_VISTA {
            return 0;
        }
        return if lx.tipo == Tipo::Costas || md > 0.0 {
            lado(lx.op)
        } else {
            -lado(lx.op)
        };
    }
    if l0.tipo == l1.tipo {
        return 0;
    }
    let (frente, costas) = if l0.tipo == Tipo::Frente {
        (l0, l1)
    } else {
        (l1, l0)
    };
    let x = lado(frente.op);
    if x != 0 { x } else { lado(costas.op) }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Empate da simplificação, conta à mão (tolerância 0,0005 m). Pontos (0,0), (1; 0,001),
    /// (2; 0,0010000005), (3; 0). Primeira divisão no segmento (0,0)-(3,0): h do ponto 1 é 0,001 e
    /// h do ponto 2 é 0,0010000005, diferença 5e-10 m. Com empate 1e-10 o 1 não entra no empate:
    /// fica o 2. Depois o (0,2) tem h = 0,00049999969 < 0,0005 e cai: [0, 2, 3]. Com empate 1e-9
    /// ou 1e-5 o 1 entra no empate e vence por ser o primeiro: fica o 1, e o (1,3) tem h =
    /// 0,000500000375 > 0,0005, então fica também o 2: [0, 1, 2, 3].
    #[test]
    fn simplificar_empate_escolhe_o_primeiro() {
        let q = [
            [0.0, 0.0, 0.0],
            [1.0, 0.001, 0.0],
            [2.0, 0.0010000005, 0.0],
            [3.0, 0.0, 0.0],
        ];
        assert_eq!(simplificar(&q, 0.0005, 1e-10), vec![0, 2, 3]);
        assert_eq!(simplificar(&q, 0.0005, 1e-9), vec![0, 1, 2, 3]);
        assert_eq!(simplificar(&q, 0.0005, 1e-5), vec![0, 1, 2, 3]);
    }
}

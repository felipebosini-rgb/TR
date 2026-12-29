//! Contorno do concreto cortado por um plano (Parte C1a: biblioteca pura).
//!
//! Espelha, função por função, o protótipo do diretor, versão 2
//! (`armadura-corte/concreto/prototipo/corte_concreto.py`, fora do repositório). O arquivo dourado
//! `tests/dados/concreto_dourado.txt` é cópia sem edição de `prototipo/concreto_dourado.txt`.
//!
//! Recebe peças dadas por faces planas (sólidos e aberturas) e devolve, para cada peça cortada,
//! polilinhas em `(u, v)`, em metros, no plano de [`PlanoDeCorte`]. Não fala com o CAD nem com o IFC.
//!
//! Regras:
//! - C1 (plano): origem `O`, eixos `u` e `v`, vista `w`; `d = (p - O)·w`. Vértice é NEGATIVO se
//!   `q(d) <= 0`. Face no plano não é cortada; peça que só encosta pela frente é cortada na face.
//! - C2 (seção de um sólido): cruzamentos das arestas que trocam de lado, calculados sempre do
//!   vértice negativo para o positivo, encaixados na grade e ligados aos pares.
//! - C3 (contorno da peça): nós comuns (pontas e cruzamentos de todos os segmentos), com solda de
//!   3 µm; cada segmento é cortado pelos nós que estão a até 4 µm dele; pedaço é borda se os dois
//!   lados diferem em "dentro" (sólidos menos aberturas), tudo da mesma peça.
//! - C4 (janela): recorte Liang-Barsky ao retângulo `(u0, u1, v0, v1)`.
//! - C5 (polilinhas): emenda nós de grau 2; tira vértice colinear em sequência (4 µm), normaliza e
//!   ordena.
//! - Pontas soltas: por sólido e por abertura, contam-se os pontos da grade com número ímpar de
//!   segmentos. É INDÍCIO de sólido aberto, não prova: dá 0 quando as faces vizinhas dividem a
//!   aresta com as mesmas duas pontas; uma face com vértice no meio da aresta da vizinha pode dar
//!   falso positivo. Sólido fechado, em geral, dá 0; caixa sem uma face dá 2.
//!
//! Toda posição usa a grade de 1 micrômetro (`q`), nunca o `f64` cru. Constantes: `QUANTUM` (1 µm,
//! `civil_base::tol::QUANTUM_ORDEM_CORTE`) e, em casas da grade, as quatro de `civil_base::tol`:
//! `SOLDA_CONCRETO_EM_QUANTA` (3 µm), `TOL_PONTO_CONCRETO_EM_QUANTA` (4 µm),
//! `EPS_LADO_CONCRETO_EM_QUANTA` (10 µm) e `DIST_COLINEAR_CONCRETO_EM_QUANTA` (4 µm). `t`, distância
//! e lado são `f64`.
//!
//! Detalhe mínimo da regra de contorno: até 3 µm os nós se juntam; faces paralelas da MESMA peça a
//! menos de 11 µm uma da outra (vão ou película de 4 a 10 µm) podem fazer sumir uma face inteira,
//! sem aviso (limitação conhecida, I1 da 2ª revisão; não ocorre no IFC do Revit medido).

use std::collections::{BTreeMap, BTreeSet};

use civil_base::tol;

use crate::corte::PlanoDeCorte;

/// Grade de 1 micrômetro: tamanho de uma casa, em metros.
const QUANTUM: f64 = tol::QUANTUM_ORDEM_CORTE;
/// Nós a até esta distância, em casas, viram um só (solda, 3 µm). Valor em `civil_base::tol`.
const SOLDA_EM_QUANTA: f64 = tol::SOLDA_CONCRETO_EM_QUANTA;
/// Ponto a até esta distância, em casas, de um segmento conta como em cima dele (4 µm). Valor em
/// `civil_base::tol`.
const TOL_PONTO_EM_QUANTA: f64 = tol::TOL_PONTO_CONCRETO_EM_QUANTA;
/// Afastamento, em casas, das amostras de cada lado de um pedaço (10 µm). Valor em
/// `civil_base::tol`.
const EPS_LADO_EM_QUANTA: f64 = tol::EPS_LADO_CONCRETO_EM_QUANTA;
/// Vértice a até esta distância, em casas, da reta dos vizinhos é colinear (4 µm). Valor em
/// `civil_base::tol`.
const DIST_COLINEAR_EM_QUANTA: f64 = tol::DIST_COLINEAR_CONCRETO_EM_QUANTA;
/// Folga, em casas, da busca por faixa de `u` (maior que a solda e a tolerância de ponto).
const FOLGA_BUSCA: i64 = 5;

/// Laço de uma face: pontos `[x, y, z]` em metros, sem repetir o primeiro no fim.
pub type Laco = Vec<[f64; 3]>;
/// Face plana: o 1º laço é o de fora, os outros são furos.
pub type FaceConcreto = Vec<Laco>;
/// Sólido fechado dado pelas faces.
pub type SolidoConcreto = Vec<FaceConcreto>;

/// Peça de concreto: sólidos e aberturas (vazios que tiram do sólido).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PecaConcreto {
    /// Identificador da peça no desenho.
    pub id: String,
    /// Tipo da peça (pilar, viga, laje, ...).
    pub tipo: String,
    /// Nome da peça para o usuário.
    pub nome: String,
    /// Sólidos da peça.
    pub solidos: Vec<SolidoConcreto>,
    /// Aberturas da peça (furos e vazios que tiram do sólido).
    pub aberturas: Vec<SolidoConcreto>,
}

/// Polilinha no plano de corte, em metros.
#[derive(Debug, Clone, PartialEq)]
pub struct PolilinhaConcreto {
    /// `true` se a polilinha é um laço fechado.
    pub fechada: bool,
    /// Pontos `(u, v)` em metros.
    pub pontos: Vec<[f64; 2]>,
}

/// Contorno do concreto de uma peça cortada pelo plano.
#[derive(Debug, Clone, PartialEq)]
pub struct ContornoConcreto {
    /// Índice da peça em `pecas`.
    pub peca: usize,
    /// Polilinhas do contorno.
    pub polilinhas: Vec<PolilinhaConcreto>,
    /// Pontos da grade em que chega um número ímpar de segmentos, somados sobre os sólidos e as
    /// aberturas da peça. É indício de sólido aberto, não prova (ver o módulo): sólido fechado
    /// costuma dar 0; sólido com face faltando costuma dar mais de 0.
    pub pontas_soltas: usize,
}

/// Casa da grade `(u, v)` de um ponto: cada coordenada em micrômetros.
type Grade = (i64, i64);
/// Segmento entre duas casas da grade.
type Segmento = (Grade, Grade);
/// Vetor de três componentes, em metros.
type Vetor = [f64; 3];
/// Seção de uma peça: sólidos com seção, aberturas com seção e pontas soltas.
type Secao = (Vec<Vec<Segmento>>, Vec<Vec<Segmento>>, usize);

/// Casa da grade de 1 micrômetro de um número em metros. Arredonda para par, como o `round` do
/// protótipo. Valor não finito satura (ou vira zero, para NaN): não entra em pânico.
fn q(x: f64) -> i64 {
    (x / QUANTUM).round_ties_even() as i64
}

/// Diferença `b - a` de duas casas, em casas, já como `f64` (a subtração é em `i64`, saturada).
fn dif(b: i64, a: i64) -> f64 {
    b.saturating_sub(a) as f64
}

/// Distância entre duas casas da grade, em casas.
fn distancia(a: Grade, b: Grade) -> f64 {
    let dx = dif(a.0, b.0);
    let dy = dif(a.1, b.1);
    (dx * dx + dy * dy).sqrt()
}

/// Segmento com as pontas em ordem crescente.
fn normal(a: Grade, b: Grade) -> Segmento {
    if a <= b { (a, b) } else { (b, a) }
}

/// Ponto de `pontos` na posição `i`; índice fora da lista (não acontece nas chamadas) vira a origem.
fn ponto_em(pontos: &[Grade], i: usize) -> Grade {
    pontos.get(i).copied().unwrap_or((0, 0))
}

/// Posição do menor ponto da lista (o primeiro, se houver empate).
fn indice_do_menor(pontos: &[Grade]) -> Option<usize> {
    pontos
        .iter()
        .enumerate()
        .min_by_key(|(_, p)| **p)
        .map(|(i, _)| i)
}

/// Ponto que fica a `t` do caminho `a` mais `(dx, dy)`, arredondado à grade.
fn ponto_a_t(a: Grade, dx: f64, dy: f64, t: f64) -> Grade {
    (
        a.0.saturating_add((t * dx).round_ties_even() as i64),
        a.1.saturating_add((t * dy).round_ties_even() as i64),
    )
}

/// Produto escalar de dois vetores, na ordem `x*x' + y*y' + z*z'`.
fn produto(a: Vetor, b: Vetor) -> f64 {
    let [a0, a1, a2] = a;
    let [b0, b1, b2] = b;
    a0 * b0 + a1 * b1 + a2 * b2
}

/// Diferença de vetores `a - b`.
fn subtrai(a: Vetor, b: Vetor) -> Vetor {
    let [a0, a1, a2] = a;
    let [b0, b1, b2] = b;
    [a0 - b0, a1 - b1, a2 - b2]
}

// ---------------------------------------------------------------------------------------------
// C2: seção de um sólido
// ---------------------------------------------------------------------------------------------

/// Seção de um sólido pelo plano (C2): segmentos já ligados aos pares. Sólido com coordenada não
/// finita é ignorado inteiro.
fn secao_solido(
    solido: &SolidoConcreto,
    origem: Vetor,
    u: Vetor,
    v: Vetor,
    w: Vetor,
) -> Vec<Segmento> {
    if !solido
        .iter()
        .flatten()
        .flatten()
        .all(|p| p.iter().all(|c| c.is_finite()))
    {
        return Vec::new();
    }
    let mut segs = Vec::new();
    for face in solido {
        let mut pts: Vec<Grade> = Vec::new();
        for laco in face {
            // Sem filtro de tamanho, como no protótipo: laço de 2 pontos gera cruzamentos repetidos.
            let vertices: Vec<(Vetor, f64, bool)> = laco
                .iter()
                .map(|p| {
                    let r = subtrai(*p, origem);
                    let d = produto(r, w);
                    (r, d, q(d) <= 0)
                })
                .collect();
            for (&(ra, da, na), &(rb, db, nb)) in
                vertices.iter().zip(vertices.iter().cycle().skip(1))
            {
                if na == nb {
                    continue;
                }
                // `a` é sempre o negativo e `b` o positivo: o cruzamento sai de `a` para `b`.
                let ((rs, ds), (rf, df)) = if na {
                    ((ra, da), (rb, db))
                } else {
                    ((rb, db), (ra, da))
                };
                let den = ds - df;
                let t = if den.abs() > 0.0 {
                    (ds / den).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let [s0, s1, s2] = rs;
                let [f0, f1, f2] = rf;
                let p = [s0 + t * (f0 - s0), s1 + t * (f1 - s1), s2 + t * (f2 - s2)];
                pts.push((q(produto(p, u)), q(produto(p, v))));
            }
        }
        if pts.len() < 2 {
            continue;
        }
        let umin = pts.iter().map(|p| p.0).min().unwrap_or(0);
        let umax = pts.iter().map(|p| p.0).max().unwrap_or(0);
        let vmin = pts.iter().map(|p| p.1).min().unwrap_or(0);
        let vmax = pts.iter().map(|p| p.1).max().unwrap_or(0);
        let du = umax.saturating_sub(umin);
        let dv = vmax.saturating_sub(vmin);
        if du >= dv {
            pts.sort_unstable();
        } else {
            pts.sort_unstable_by_key(|p| (p.1, p.0));
        }
        if pts.len() % 2 == 1 {
            pts.pop();
        }
        for par in pts.as_chunks::<2>().0 {
            if let [a, b] = par
                && a != b
            {
                segs.push((*a, *b));
            }
        }
    }
    segs
}

/// Nº de pontos da grade em que chega um número ímpar de segmentos (pontas soltas de uma seção).
/// Indício de sólido aberto, não prova: dá 0 quando as faces vizinhas dividem a aresta com as
/// mesmas duas pontas, e uma face com vértice no meio da aresta da vizinha pode dar falso positivo.
fn pontas_soltas(segs: &[Segmento]) -> usize {
    let mut grau: BTreeMap<Grade, usize> = BTreeMap::new();
    for &(a, b) in segs {
        *grau.entry(a).or_default() += 1;
        *grau.entry(b).or_default() += 1;
    }
    grau.values().filter(|g| *g % 2 == 1).count()
}

// ---------------------------------------------------------------------------------------------
// C3: contorno da peça
// ---------------------------------------------------------------------------------------------

/// Regra par-ímpar com raio para `+u`: `p` está dentro dos segmentos (fechados) se cruza um número
/// ímpar de vezes. Pontas dos segmentos em casas; `p` em casas (µm), como `f64`.
fn dentro_par_impar(segs: &[Segmento], p: [f64; 2]) -> bool {
    let [pu, pv] = p;
    let mut dentro = false;
    for &((au, av), (bu, bv)) in segs {
        let (av_f, bv_f) = (av as f64, bv as f64);
        if (av_f <= pv) != (bv_f <= pv) {
            let x = au as f64 + (pv - av_f) * dif(bu, au) / dif(bv, av);
            if x > pu {
                dentro = !dentro;
            }
        }
    }
    dentro
}

/// Parâmetro `t` de `p` na reta `a -> b` e distância de `p` à reta, em casas.
fn parametro(a: Grade, b: Grade, p: Grade) -> (f64, f64) {
    let dx = dif(b.0, a.0);
    let dy = dif(b.1, a.1);
    let px = dif(p.0, a.0);
    let py = dif(p.1, a.1);
    let l2 = dx * dx + dy * dy;
    let t = (px * dx + py * dy) / l2;
    let dist = (px * dy - py * dx).abs() / l2.sqrt();
    (t, dist)
}

/// Quebra os segmentos em nós comuns (C3). Devolve os pedaços únicos, com as pontas em ordem
/// crescente, ordenados.
///
/// 1) Nós = todas as pontas e o cruzamento próprio de cada par `i < j`.
/// 2) Solda: os nós em ordem crescente; um nó a até 3 µm de um representante já aceito passa a valer
///    o primeiro representante (o menor) que estiver nessa distância; senão vira representante.
/// 3) Cada segmento, com as pontas trocadas pelos representantes (se ficarem iguais, some), é cortado
///    por TODO representante que não é ponta dele, está a até 4 µm da reta dele e tem `0 < t < 1`.
fn quebrar(segs: &[Segmento]) -> Vec<Segmento> {
    // 1) nós.
    let mut nos: BTreeSet<Grade> = BTreeSet::new();
    for &(a, b) in segs {
        nos.insert(a);
        nos.insert(b);
    }
    for (i, &(a, b)) in segs.iter().enumerate() {
        let r = (dif(b.0, a.0), dif(b.1, a.1));
        for &(c, d) in segs.iter().skip(i + 1) {
            let s = (dif(d.0, c.0), dif(d.1, c.1));
            let den = r.0 * s.1 - r.1 * s.0;
            let den_nao_nulo = den.abs() > 0.0;
            if !den_nao_nulo {
                continue;
            }
            let ca = (dif(c.0, a.0), dif(c.1, a.1));
            let t = (ca.0 * s.1 - ca.1 * s.0) / den;
            let w = (ca.0 * r.1 - ca.1 * r.0) / den;
            if t > 0.0 && t < 1.0 && w > 0.0 && w < 1.0 {
                nos.insert(ponto_a_t(a, r.0, r.1, t));
            }
        }
    }
    // 2) solda. `reps` sai em ordem crescente de (u, v), então o `u` nunca decresce: a busca começa
    // na faixa de `u` do nó e o primeiro representante a até 3 µm é o menor.
    let mut reps: Vec<Grade> = Vec::new();
    let mut rep: BTreeMap<Grade, Grade> = BTreeMap::new();
    for &p in &nos {
        let inicio = reps.partition_point(|z| z.0 < p.0.saturating_sub(FOLGA_BUSCA));
        let escolhido = reps
            .iter()
            .skip(inicio)
            .find(|z| distancia(**z, p) <= SOLDA_EM_QUANTA)
            .copied();
        match escolhido {
            Some(z) => {
                rep.insert(p, z);
            }
            None => {
                reps.push(p);
                rep.insert(p, p);
            }
        }
    }
    // 3) cortes por representante e pedaços.
    let mut pedacos: BTreeSet<Segmento> = BTreeSet::new();
    for &(a0, b0) in segs {
        let a = rep.get(&a0).copied().unwrap_or(a0);
        let b = rep.get(&b0).copied().unwrap_or(b0);
        if a == b {
            continue;
        }
        let (umin, umax) = (a.0.min(b.0), a.0.max(b.0));
        let inicio = reps.partition_point(|z| z.0 < umin.saturating_sub(FOLGA_BUSCA));
        let fim = reps.partition_point(|z| z.0 <= umax.saturating_add(FOLGA_BUSCA));
        let mut cortes: Vec<(f64, Grade)> = Vec::new();
        for &p in reps.iter().skip(inicio).take(fim.saturating_sub(inicio)) {
            if p == a || p == b {
                continue;
            }
            let (t, dist) = parametro(a, b, p);
            if dist <= TOL_PONTO_EM_QUANTA && t > 0.0 && t < 1.0 {
                cortes.push((t, p));
            }
        }
        cortes.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
        let mut pts = vec![a];
        pts.extend(cortes.iter().map(|(_, p)| *p));
        pts.push(b);
        for par in pts.windows(2) {
            if let [p0, p1] = par
                && p0 != p1
            {
                pedacos.insert(normal(*p0, *p1));
            }
        }
    }
    pedacos.into_iter().collect()
}

/// Um pedaço `a-b` é borda se os dois lados dele, a `EPS_LADO` do meio, diferem em `dentro`.
fn e_borda<F: Fn([f64; 2]) -> bool>(a: Grade, b: Grade, dentro: &F) -> bool {
    let dx = dif(b.0, a.0);
    let dy = dif(b.1, a.1);
    let l = (dx * dx + dy * dy).sqrt();
    let nx = -dy / l;
    let ny = dx / l;
    let mx = a.0 as f64 + dx / 2.0;
    let my = a.1 as f64 + dy / 2.0;
    dentro([mx + EPS_LADO_EM_QUANTA * nx, my + EPS_LADO_EM_QUANTA * ny])
        != dentro([mx - EPS_LADO_EM_QUANTA * nx, my - EPS_LADO_EM_QUANTA * ny])
}

/// Contorno de uma peça (C3): borda de (união dos sólidos) menos (união das aberturas).
fn contorno_peca(solidos: &[Vec<Segmento>], aberturas: &[Vec<Segmento>]) -> Vec<Segmento> {
    let todos: Vec<Segmento> = solidos
        .iter()
        .chain(aberturas.iter())
        .flatten()
        .copied()
        .collect();
    let dentro = |p: [f64; 2]| {
        solidos.iter().any(|sec| dentro_par_impar(sec, p))
            && !aberturas.iter().any(|sec| dentro_par_impar(sec, p))
    };
    quebrar(&todos)
        .into_iter()
        .filter(|&(a, b)| e_borda(a, b, &dentro))
        .collect()
}

// ---------------------------------------------------------------------------------------------
// C4: janela
// ---------------------------------------------------------------------------------------------

/// Recorte Liang-Barsky dos pedaços ao retângulo `(u0, u1, v0, v1)` em metros (C4). Sem janela,
/// nada muda. Os limites podem ser infinitos; as pontas novas são encaixadas na grade.
fn recortar_janela(pedacos: &[Segmento], janela: Option<[f64; 4]>) -> Vec<Segmento> {
    let Some(limites) = janela else {
        return pedacos.to_vec();
    };
    let [u0, u1, v0, v1] = limites.map(|x| x / QUANTUM);
    let mut out = Vec::new();
    for &(a, b) in pedacos {
        let dx = dif(b.0, a.0);
        let dy = dif(b.1, a.1);
        let ax = a.0 as f64;
        let ay = a.1 as f64;
        let testes = [(-dx, ax - u0), (dx, u1 - ax), (-dy, ay - v0), (dy, v1 - ay)];
        let mut t0 = 0.0_f64;
        let mut t1 = 1.0_f64;
        let mut fora = false;
        for (p, qq) in testes {
            if p.abs() > 0.0 {
                let r = qq / p;
                if p < 0.0 {
                    t0 = t0.max(r);
                } else {
                    t1 = t1.min(r);
                }
            } else if qq < 0.0 {
                fora = true;
            }
        }
        if fora || t0 >= t1 {
            continue;
        }
        let p0 = if t0 > 0.0 {
            ponto_a_t(a, dx, dy, t0)
        } else {
            a
        };
        let p1 = if t1 < 1.0 {
            ponto_a_t(a, dx, dy, t1)
        } else {
            b
        };
        if p0 != p1 {
            out.push(normal(p0, p1));
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// C5: polilinhas
// ---------------------------------------------------------------------------------------------

/// `b` é colinear se está na reta `a -> c` a até 4 µm e entre `a` e `c`.
fn colinear(a: Grade, b: Grade, c: Grade) -> bool {
    let dx = dif(c.0, a.0);
    let dy = dif(c.1, a.1);
    let l = (dx * dx + dy * dy).sqrt();
    let l_positivo = l > 0.0;
    if !l_positivo {
        return false;
    }
    let bx = dif(b.0, a.0);
    let by = dif(b.1, a.1);
    let dist = (bx * dy - by * dx).abs() / l;
    let entre = bx * dif(c.0, b.0) + by * dif(c.1, b.1) > 0.0;
    dist <= DIST_COLINEAR_EM_QUANTA && entre
}

/// Tira os vértices colineares EM SEQUÊNCIA (B2): cada vértice é testado contra o ÚLTIMO QUE FICOU
/// e o próximo da lista. Fechada: a lista é girada para começar no menor vértice, que sempre fica, e
/// o próximo do último é o primeiro. Aberta: as duas pontas ficam.
pub(crate) fn limpar(pts: &[Grade], fechada: bool) -> Vec<Grade> {
    let mut seq: Vec<Grade> = pts.to_vec();
    if fechada {
        if let Some(k) = indice_do_menor(pts) {
            seq.rotate_left(k);
        }
        if let Some(&primeiro) = seq.first() {
            seq.push(primeiro);
        }
    }
    let n = seq.len();
    let mut out: Vec<Grade> = Vec::with_capacity(n);
    if let Some(&primeiro) = seq.first() {
        out.push(primeiro);
    }
    for i in 1..n.saturating_sub(1) {
        let (Some(&ultimo), Some(&meio), Some(&prox)) = (out.last(), seq.get(i), seq.get(i + 1))
        else {
            continue;
        };
        if !colinear(ultimo, meio, prox) {
            out.push(meio);
        }
    }
    if let (false, true, Some(&final_)) = (fechada, n > 1, seq.last()) {
        out.push(final_);
    }
    out
}

/// Anda pelo grafo a partir da aresta `ini -> prox`, seguindo nós de grau 2 pelo primeiro vizinho
/// de aresta não usada, até parar.
fn andar(
    viz: &BTreeMap<Grade, Vec<Grade>>,
    usados: &mut BTreeSet<Segmento>,
    ini: Grade,
    prox: Grade,
) -> Vec<Grade> {
    let mut pts = vec![ini, prox];
    usados.insert(normal(ini, prox));
    while let Some(&ultimo) = pts.last() {
        let Some(vizinhos) = viz.get(&ultimo) else {
            break;
        };
        if vizinhos.len() != 2 || ultimo == ini {
            break;
        }
        let cand = vizinhos
            .iter()
            .find(|x| !usados.contains(&normal(ultimo, **x)));
        let Some(&x) = cand else {
            break;
        };
        usados.insert(normal(ultimo, x));
        pts.push(x);
    }
    pts
}

/// Converte casas em metros.
fn converter(pl: Vec<(bool, Vec<Grade>)>) -> Vec<PolilinhaConcreto> {
    pl.into_iter()
        .map(|(fechada, pts)| PolilinhaConcreto {
            fechada,
            pontos: pts
                .iter()
                .map(|&(x, y)| [x as f64 * QUANTUM, y as f64 * QUANTUM])
                .collect(),
        })
        .collect()
}

/// Pedaços viram polilinhas (C5): emenda em nó de grau 2, tira vértice colinear em sequência,
/// normaliza e ordena. Devolve `(fechada, pontos em casas)`.
fn polilinhas(pedacos: &[Segmento]) -> Vec<(bool, Vec<Grade>)> {
    let unicos: BTreeSet<Segmento> = pedacos.iter().copied().collect();
    let mut viz: BTreeMap<Grade, Vec<Grade>> = BTreeMap::new();
    for &(a, b) in &unicos {
        viz.entry(a).or_default().push(b);
        viz.entry(b).or_default().push(a);
    }
    let mut usados: BTreeSet<Segmento> = BTreeSet::new();
    let mut cadeias: Vec<Vec<Grade>> = Vec::new();
    // 1ª passada: nós de grau diferente de 2 (abertas e encontros). 2ª: laços simples.
    for pular_grau_dois in [true, false] {
        for (no, vizinhos) in &viz {
            if pular_grau_dois && vizinhos.len() == 2 {
                continue;
            }
            let mut ordenados = vizinhos.clone();
            ordenados.sort_unstable();
            for x in ordenados {
                if !usados.contains(&normal(*no, x)) {
                    cadeias.push(andar(&viz, &mut usados, *no, x));
                }
            }
        }
    }
    let mut out: Vec<(bool, Vec<Grade>)> = Vec::new();
    for pts in cadeias {
        let fechada = pts.len() > 3 && pts.first() == pts.last();
        if fechada {
            let mut ciclo = pts;
            ciclo.pop();
            let mut pts2 = limpar(&ciclo, true);
            if pts2.len() < 3 {
                continue;
            }
            if let Some(k) = indice_do_menor(&pts2) {
                pts2.rotate_left(k);
            }
            let n2 = pts2.len();
            if ponto_em(&pts2, n2 - 1) < ponto_em(&pts2, 1) {
                let mut invertida = vec![ponto_em(&pts2, 0)];
                invertida.extend(pts2.iter().skip(1).rev().copied());
                pts2 = invertida;
            }
            out.push((true, pts2));
        } else {
            let mut pts2 = limpar(&pts, false);
            let inverter = match (pts2.first(), pts2.last()) {
                (Some(f), Some(l)) => l < f,
                _ => false,
            };
            if inverter {
                pts2.reverse();
            }
            out.push((false, pts2));
        }
    }
    out.sort_by(|x, y| x.1.cmp(&y.1).then(x.0.cmp(&y.0)));
    out
}

// ---------------------------------------------------------------------------------------------
// Tudo junto
// ---------------------------------------------------------------------------------------------

/// Seção de uma peça: sólidos e aberturas com seção (vazios ficam de fora) e as pontas soltas, somadas
/// sobre todos os sólidos e aberturas da peça, mesmo os que não têm seção.
fn secao_peca(peca: &PecaConcreto, origem: Vetor, u: Vetor, v: Vetor, w: Vetor) -> Secao {
    let mut ss = Vec::new();
    let mut aa = Vec::new();
    let mut soltas = 0;
    for solido in &peca.solidos {
        let sg = secao_solido(solido, origem, u, v, w);
        soltas += pontas_soltas(&sg);
        if !sg.is_empty() {
            ss.push(sg);
        }
    }
    for solido in &peca.aberturas {
        let sg = secao_solido(solido, origem, u, v, w);
        soltas += pontas_soltas(&sg);
        if !sg.is_empty() {
            aa.push(sg);
        }
    }
    (ss, aa, soltas)
}

/// Contorno do concreto de cada peça cortada pelo plano. Uma peça entra no resultado se tem seção de
/// sólido E pelo menos uma polilinha; as demais peças não aparecem no resultado. A ordem é a de
/// `pecas`.
#[must_use]
pub fn cortar_concreto(pecas: &[PecaConcreto], plano: &PlanoDeCorte) -> Vec<ContornoConcreto> {
    let origem = plano.origem();
    let (u, v, w) = (plano.u(), plano.v(), plano.w());
    let janela = plano.janela();
    let mut out = Vec::new();
    for (i, peca) in pecas.iter().enumerate() {
        let (ss, aa, soltas) = secao_peca(peca, origem, u, v, w);
        if ss.is_empty() {
            continue;
        }
        let pl = polilinhas(&recortar_janela(&contorno_peca(&ss, &aa), janela));
        if !pl.is_empty() {
            out.push(ContornoConcreto {
                peca: i,
                polilinhas: converter(pl),
                pontas_soltas: soltas,
            });
        }
    }
    out
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Eixos do corte horizontal: `u = +X`, `v = +Y`, vista `w = -Z`.
    const U: Vetor = [1.0, 0.0, 0.0];
    const V: Vetor = [0.0, 1.0, 0.0];
    const W: Vetor = [0.0, 0.0, -1.0];
    /// Origem do plano horizontal em `z = 1`.
    const PLANO_Z1: Vetor = [0.0, 0.0, 1.0];
    /// Origem do plano horizontal em `z = 1,5`.
    const PLANO_Z15: Vetor = [0.0, 0.0, 1.5];

    /// Caixa `[x0, x1] x [y0, y1] x [z0, z1]` com 6 faces, na ordem do protótipo.
    fn caixa(x0: f64, x1: f64, y0: f64, y1: f64, z0: f64, z1: f64) -> SolidoConcreto {
        vec![
            vec![vec![[x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0]]],
            vec![vec![[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]]],
            vec![vec![[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]]],
            vec![vec![[x0, y1, z0], [x1, y1, z0], [x1, y1, z1], [x0, y1, z1]]],
            vec![vec![[x0, y0, z0], [x0, y1, z0], [x0, y1, z1], [x0, y0, z1]]],
            vec![vec![[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]]],
        ]
    }

    /// Quadrado de 2 mm em casas, para testes de ponto dentro.
    fn quadrado_2mm() -> Vec<Segmento> {
        vec![
            ((0, 0), (2000, 0)),
            ((2000, 0), (2000, 2000)),
            ((2000, 2000), (0, 2000)),
            ((0, 2000), (0, 0)),
        ]
    }

    /// Laço vertical (z de 0 a 3) que o plano z = 1,5 corta em `p` e `q`.
    fn laco_em(p: [f64; 2], q: [f64; 2]) -> Laco {
        vec![
            [p[0], p[1], 0.0],
            [q[0], q[1], 0.0],
            [q[0], q[1], 3.0],
            [p[0], p[1], 3.0],
        ]
    }

    #[test]
    fn secao_caixa_cortada_ao_meio_da_4_segmentos() {
        let segs = secao_solido(&caixa(0.0, 2.0, 0.0, 2.0, 0.0, 2.0), PLANO_Z1, U, V, W);
        assert_eq!(
            segs,
            vec![
                ((0, 0), (2_000_000, 0)),
                ((0, 2_000_000), (2_000_000, 2_000_000)),
                ((0, 0), (0, 2_000_000)),
                ((2_000_000, 0), (2_000_000, 2_000_000)),
            ]
        );
    }

    #[test]
    fn secao_t_limitado_quando_o_vertice_esta_a_menos_de_1_um_do_plano() {
        // Vértice a 0,4 µm do plano (lado negativo pela grade) e outro a 0,6 µm (positivo):
        // t = -2, limitado a 0, então o cruzamento cai sobre o primeiro vértice.
        let solido = vec![vec![vec![
            [0.0, 0.0, -0.0000004],
            [1.0, 0.0, -0.0000006],
            [1.0, 0.0, 1.0],
            [0.0, 0.0, 1.0],
        ]]];
        let segs = secao_solido(&solido, [0.0, 0.0, 0.0], U, V, W);
        assert_eq!(segs, vec![((0, 0), (1_000_000, 0))]);
    }

    #[test]
    fn secao_face_com_furo_usa_os_dois_lacos_juntos() {
        let exterior = vec![
            [0.0, 0.0, 0.0],
            [0.0, 4.0, 0.0],
            [0.0, 4.0, 3.0],
            [0.0, 0.0, 3.0],
        ];
        let furo = vec![
            [0.0, 1.0, 1.0],
            [0.0, 2.0, 1.0],
            [0.0, 2.0, 2.0],
            [0.0, 1.0, 2.0],
        ];
        let solido = vec![vec![exterior, furo]];
        let segs = secao_solido(&solido, PLANO_Z15, U, V, W);
        assert_eq!(
            segs,
            vec![((0, 0), (0, 1_000_000)), ((0, 2_000_000), (0, 4_000_000))]
        );
    }

    #[test]
    fn secao_laco_com_2_pontos_sozinho_nao_gera_segmento() {
        let solido = vec![vec![vec![[0.0, 0.0, 0.0], [0.0, 0.0, 3.0]]]];
        assert!(secao_solido(&solido, PLANO_Z15, U, V, W).is_empty());
    }

    #[test]
    fn secao_laco_de_2_pontos_junto_de_outro_segue_o_prototipo() {
        // Os dois cruzamentos do laço de 2 pontos caem em (0, 2): o pareamento os trata como os
        // demais, e o protótipo devolve 2 segmentos. O briefing pedia ignorar; ver relatório.
        let exterior = vec![
            [0.0, 0.0, 0.0],
            [0.0, 4.0, 0.0],
            [0.0, 4.0, 3.0],
            [0.0, 0.0, 3.0],
        ];
        let dois = vec![[0.0, 2.0, 0.0], [0.0, 2.0, 3.0]];
        let solido = vec![vec![exterior, dois]];
        let segs = secao_solido(&solido, PLANO_Z15, U, V, W);
        assert_eq!(
            segs,
            vec![((0, 0), (0, 2_000_000)), ((0, 2_000_000), (0, 4_000_000))]
        );
    }

    #[test]
    fn secao_laco_vazio_e_ignorado() {
        let solido = vec![vec![Vec::new()]];
        assert!(secao_solido(&solido, PLANO_Z15, U, V, W).is_empty());
    }

    #[test]
    fn secao_coordenada_nan_ignora_o_solido_inteiro() {
        let mut solido = caixa(0.0, 2.0, 0.0, 2.0, 0.0, 2.0);
        solido[0][0][0][0] = f64::NAN;
        let segs = secao_solido(&solido, PLANO_Z1, U, V, W);
        assert!(segs.is_empty());
        // Sem o NaN, a mesma caixa dá os 4 segmentos (controle).
        let ok = secao_solido(&caixa(0.0, 2.0, 0.0, 2.0, 0.0, 2.0), PLANO_Z1, U, V, W);
        assert_eq!(ok.len(), 4);
    }

    #[test]
    fn secao_coordenada_infinita_ignora_o_solido_inteiro() {
        for x in [f64::INFINITY, f64::NEG_INFINITY] {
            let solido = vec![
                vec![laco_em([0.0, 0.0], [1.0, 0.0])],
                vec![vec![[x, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.0, 3.0]]],
            ];
            assert!(secao_solido(&solido, PLANO_Z15, U, V, W).is_empty());
        }
    }

    #[test]
    fn secao_quase_vertical_ordena_por_v() {
        // Cruzamentos (1 µm; 0) (0; 1) (0; 2) (0; 4) m: por (u, v) o par sairia do furo.
        let face = vec![
            laco_em([0.000001, 0.0], [0.0, 4.0]),
            laco_em([0.0, 1.0], [0.0, 2.0]),
        ];
        assert_eq!(
            secao_solido(&vec![face], PLANO_Z15, U, V, W),
            vec![((1, 0), (0, 1_000_000)), ((0, 2_000_000), (0, 4_000_000))]
        );
    }

    #[test]
    fn secao_empate_de_extensao_ordena_por_u_como_o_prototipo() {
        // Extensões iguais em u e v (1 m): o protótipo ordena por (u, v) e pareia (0,0)-(0,1) e (1,0)-(1,1).
        let laco = vec![
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 2.0],
            [0.0, 2.0, 0.0],
            [2.0, 0.0, 2.0],
        ];
        let solido = vec![vec![laco]];
        let segs = secao_solido(&solido, PLANO_Z1, U, V, W);
        assert_eq!(
            segs,
            vec![
                ((0, 0), (0, 1_000_000)),
                ((1_000_000, 0), (1_000_000, 1_000_000)),
            ]
        );
    }

    #[test]
    fn pontas_soltas_de_caixa_fechada_sao_zero() {
        let segs = secao_solido(&caixa(0.0, 2.0, 0.0, 2.0, 0.0, 2.0), PLANO_Z1, U, V, W);
        assert_eq!(pontas_soltas(&segs), 0);
    }

    #[test]
    fn pontas_soltas_de_caixa_sem_a_face_x1_sao_2() {
        // Caixa sem a face x = 1 (a 6ª): sobram 3 segmentos (y0, y1 e x0), e as pontas (1, 0) e (1, 1)
        // ficam com um segmento só cada.
        let mut solido = caixa(0.0, 1.0, 0.0, 1.0, 0.0, 1.0);
        solido.remove(5);
        let segs = secao_solido(&solido, [0.0, 0.0, 0.5], U, V, W);
        assert_eq!(segs.len(), 3);
        assert_eq!(pontas_soltas(&segs), 2);
    }

    #[test]
    fn q_arredonda_ao_par_no_empate() {
        assert_eq!(q(2.5 * QUANTUM), 2);
        assert_eq!(q(3.5 * QUANTUM), 4);
    }

    #[test]
    fn dentro_par_impar_com_ponto_na_altura_de_um_vertice() {
        let s = quadrado_2mm();
        assert!(dentro_par_impar(&s, [1000.0, 0.0]));
        assert!(!dentro_par_impar(&s, [3000.0, 0.0]));
        assert!(!dentro_par_impar(&s, [1000.0, 2000.0]));
        assert!(dentro_par_impar(&s, [500.0, 1000.0]));
    }

    #[test]
    fn dentro_par_impar_ponto_sobre_a_aresta_nao_conta() {
        // O protótipo usa `x > p.u`: a aresta em x = 2 m não conta para o ponto em x = 2 m.
        let s = quadrado_2mm();
        assert!(!dentro_par_impar(&s, [2000.0, 1000.0]));
    }

    #[test]
    fn quebrar_cruz_corta_os_dois_segmentos_no_centro() {
        let segs = vec![((0, 1000), (2000, 1000)), ((1000, 0), (1000, 2000))];
        assert_eq!(
            quebrar(&segs),
            vec![
                ((0, 1000), (1000, 1000)),
                ((1000, 0), (1000, 1000)),
                ((1000, 1000), (1000, 2000)),
                ((1000, 1000), (2000, 1000)),
            ]
        );
    }

    #[test]
    fn quebrar_t_corta_o_segmento_pela_ponta_do_outro() {
        let segs = vec![((0, 0), (2000, 0)), ((1000, 0), (1000, 1000))];
        assert_eq!(
            quebrar(&segs),
            vec![
                ((0, 0), (1000, 0)),
                ((1000, 0), (1000, 1000)),
                ((1000, 0), (2000, 0)),
            ]
        );
    }

    #[test]
    fn quebrar_sobreposicao_colinear_parcial() {
        let segs = vec![((0, 0), (2000, 0)), ((1000, 0), (3000, 0))];
        assert_eq!(
            quebrar(&segs),
            vec![
                ((0, 0), (1000, 0)),
                ((1000, 0), (2000, 0)),
                ((2000, 0), (3000, 0)),
            ]
        );
    }

    #[test]
    fn quebrar_dois_segmentos_iguais_viram_um_pedaco() {
        let segs = vec![((0, 0), (1000, 0)), ((0, 0), (1000, 0))];
        assert_eq!(quebrar(&segs), vec![((0, 0), (1000, 0))]);
    }

    #[test]
    fn quebrar_ponta_a_1_um_da_reta_conta_como_em_cima() {
        let segs = vec![((0, 0), (2000, 0)), ((1000, 1), (1000, 1000))];
        assert_eq!(
            quebrar(&segs),
            vec![
                ((0, 0), (1000, 1)),
                ((1000, 1), (1000, 1000)),
                ((1000, 1), (2000, 0)),
            ]
        );
    }

    #[test]
    fn quebrar_paralelos_nao_se_cortam() {
        let segs = vec![((0, 0), (1000, 0)), ((0, 1000), (1000, 1000))];
        assert_eq!(
            quebrar(&segs),
            vec![((0, 0), (1000, 0)), ((0, 1000), (1000, 1000))]
        );
    }

    #[test]
    fn quebrar_tolerancia_de_4_um() {
        // Revisão B1 (regra v2): ponta a 4 µm da reta corta; a 5 µm não (protótipo v2, antes → depois:
        // antes 2 µm cortava e 3 µm não; agora 4 µm corta e 5 µm não).
        let base = ((0, 0), (2000, 0));
        assert_eq!(quebrar(&[base, ((1000, 4), (1000, 900))]).len(), 3);
        assert_eq!(quebrar(&[base, ((1000, 5), (1000, 900))]).len(), 2);
    }

    #[test]
    fn quebrar_solda_de_3_um_junta_dois_nos_e_4_um_nao() {
        // Dois nós a 3 µm viram um (o menor, (1000, 0)); a 4 µm ficam separados.
        assert_eq!(
            quebrar(&[((0, 0), (1000, 0)), ((1000, 3), (2000, 3))]),
            vec![((0, 0), (1000, 0)), ((1000, 0), (2000, 3))]
        );
        assert_eq!(
            quebrar(&[((0, 0), (1000, 0)), ((1000, 4), (2000, 4))]),
            vec![((0, 0), (1000, 0)), ((1000, 4), (2000, 4))]
        );
    }

    #[test]
    fn quebrar_no_de_terceiro_segmento_em_cima_de_dois_que_se_cruzam() {
        // A e B se cruzam em (1000, 1000); C passa por esse nó. C tem de ser cortado nele.
        let a = ((0, 0), (2000, 2000));
        let b = ((0, 2000), (2000, 0));
        let c = ((1000, 0), (1000, 2000));
        let pedacos = quebrar(&[a, b, c]);
        assert!(pedacos.contains(&((1000, 0), (1000, 1000))));
        assert!(pedacos.contains(&((1000, 1000), (1000, 2000))));
        assert_eq!(pedacos.len(), 6);
    }

    #[test]
    fn contorno_dois_solidos_encostados_sem_linha_no_meio() {
        let s1 = secao_solido(&caixa(0.0, 2.0, 0.0, 2.0, 0.0, 2.0), PLANO_Z1, U, V, W);
        let s2 = secao_solido(&caixa(2.0, 4.0, 0.0, 2.0, 0.0, 2.0), PLANO_Z1, U, V, W);
        assert_eq!(
            contorno_peca(&[s1, s2], &[]),
            vec![
                ((0, 0), (0, 2_000_000)),
                ((0, 0), (2_000_000, 0)),
                ((0, 2_000_000), (2_000_000, 2_000_000)),
                ((2_000_000, 0), (4_000_000, 0)),
                ((2_000_000, 2_000_000), (4_000_000, 2_000_000)),
                ((4_000_000, 0), (4_000_000, 2_000_000)),
            ]
        );
    }

    #[test]
    fn contorno_abertura_rente_a_face_tira_so_o_que_esta_dentro() {
        let sol = secao_solido(&caixa(0.0, 4.0, 0.0, 4.0, 0.0, 2.0), PLANO_Z1, U, V, W);
        let ab = secao_solido(&caixa(0.0, 1.0, 0.0, 1.0, 0.0, 2.0), PLANO_Z1, U, V, W);
        assert_eq!(
            contorno_peca(&[sol], &[ab]),
            vec![
                ((0, 1_000_000), (0, 4_000_000)),
                ((0, 1_000_000), (1_000_000, 1_000_000)),
                ((0, 4_000_000), (4_000_000, 4_000_000)),
                ((1_000_000, 0), (1_000_000, 1_000_000)),
                ((1_000_000, 0), (4_000_000, 0)),
                ((4_000_000, 0), (4_000_000, 4_000_000)),
            ]
        );
    }

    #[test]
    fn recortar_janela_sem_janela_ou_com_limite_infinito_nao_muda() {
        let p = vec![((0, 0), (5000, 0))];
        assert_eq!(recortar_janela(&p, None), p);
        assert_eq!(
            recortar_janela(&p, Some([0.0, f64::INFINITY, 0.0, 0.001])),
            p
        );
        assert_eq!(
            recortar_janela(&p, Some([f64::NEG_INFINITY, f64::INFINITY, 0.0, 0.001])),
            p
        );
    }

    #[test]
    fn recortar_janela_corta_o_inicio_que_esta_fora() {
        // A ponta (0, 0) fica fora do limite u0 = 0,5 mm: o pedaço começa em (500, 0).
        assert_eq!(
            recortar_janela(&[((0, 0), (2000, 0))], Some([0.0005, 0.002, 0.0, 0.001])),
            vec![((500, 0), (2000, 0))]
        );
    }

    #[test]
    fn recortar_janela_segmento_na_borda_fica_e_paralelo_fora_sai() {
        let pedacos = vec![
            ((0, 0), (2000, 0)),
            ((0, 2000), (2000, 2000)),
            ((500, 0), (3000, 0)),
        ];
        assert_eq!(
            recortar_janela(&pedacos, Some([0.0, 0.002, 0.0, 0.001])),
            vec![((0, 0), (2000, 0)), ((500, 0), (2000, 0))]
        );
    }

    #[test]
    fn polilinhas_tira_o_vertice_colinear() {
        let pedacos = vec![((0, 0), (1000, 0)), ((1000, 0), (2000, 0))];
        assert_eq!(polilinhas(&pedacos), vec![(false, vec![(0, 0), (2000, 0)])]);
    }

    #[test]
    fn polilinhas_vertice_a_4_um_da_reta_sai() {
        // Protótipo v2: vértice a 4 µm da reta dos vizinhos é colinear (antes, a 2 µm ficava).
        let p = [((0, 0), (1000, 4)), ((1000, 4), (2000, 0))];
        assert_eq!(polilinhas(&p), vec![(false, vec![(0, 0), (2000, 0)])]);
    }

    #[test]
    fn polilinhas_vertice_a_5_um_da_reta_fica() {
        let p = [((0, 0), (1000, 5)), ((1000, 5), (2000, 0))];
        assert_eq!(
            polilinhas(&p),
            vec![(false, vec![(0, 0), (1000, 5), (2000, 0)])]
        );
    }

    #[test]
    fn polilinhas_vertice_colinear_fora_do_trecho_fica() {
        // (0,0) está na reta de (1000,0) e (2000,0), mas fora do trecho entre eles: não sai.
        let pedacos = vec![((0, 0), (1000, 0)), ((0, 0), (2000, 0))];
        assert_eq!(
            polilinhas(&pedacos),
            vec![(false, vec![(1000, 0), (0, 0), (2000, 0)])]
        );
    }

    #[test]
    fn polilinhas_laco_que_sobra_com_2_vertices_some() {
        let pedacos = vec![
            ((0, 0), (1000, 0)),
            ((1000, 0), (2000, 0)),
            ((2000, 0), (1000, 1)),
            ((0, 0), (1000, 1)),
        ];
        assert!(polilinhas(&pedacos).is_empty());
    }

    #[test]
    fn polilinhas_ordem_e_sentido_do_laco_fechado() {
        let pedacos = vec![
            ((0, 0), (2000, 0)),
            ((2000, 0), (2000, 2000)),
            ((2000, 2000), (0, 2000)),
            ((0, 0), (0, 2000)),
        ];
        assert_eq!(
            polilinhas(&pedacos),
            vec![(true, vec![(0, 0), (0, 2000), (2000, 2000), (2000, 0)])]
        );
    }

    #[test]
    fn polilinhas_aberta_comeca_pela_ponta_menor() {
        let pedacos = vec![((1000, 0), (2000, 0)), ((0, 0), (1000, 0))];
        assert_eq!(polilinhas(&pedacos), vec![(false, vec![(0, 0), (2000, 0)])]);
    }

    #[test]
    fn polilinhas_triangulo_e_laco_fechado() {
        let p = [
            ((0, 0), (1000, 0)),
            ((0, 1000), (1000, 0)),
            ((0, 0), (0, 1000)),
        ];
        assert_eq!(
            polilinhas(&p),
            vec![(true, vec![(0, 0), (0, 1000), (1000, 0)])]
        );
    }

    #[test]
    fn polilinhas_param_em_no_de_grau_4() {
        // Dois nós de grau 4 ligados por 4 caminhos: 4 abertas, nenhuma atravessa o nó.
        let (p, q) = ((1000, 0), (1000, 2000));
        let xs = [0, 900, 1100, 2000];
        let ped: Vec<Segmento> = xs
            .iter()
            .flat_map(|&x| [normal(p, (x, 1000)), normal((x, 1000), q)])
            .collect();
        let esperado: Vec<_> = xs.iter().map(|&x| (false, vec![p, (x, 1000), q])).collect();
        assert_eq!(polilinhas(&ped), esperado);
    }

    #[test]
    fn polilinhas_canto_dividido_em_dois_pontos_nao_perde_o_canto() {
        // Revisão B2: retângulo 5 mm x 3 mm com o canto (5000, 0) dividido em (5000, 0) e (5001, 1).
        let ped = [
            ((0, 0), (5000, 0)),
            ((5000, 0), (5001, 1)),
            ((5000, 3000), (5001, 1)),
            ((0, 3000), (5000, 3000)),
            ((0, 0), (0, 3000)),
        ];
        let r = polilinhas(&ped);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].1.len(), 4, "{:?}", r[0].1);
    }

    #[test]
    fn limpar_canto_dividido_em_dois_pontos_fica_com_4_vertices() {
        let lista = [(0, 0), (0, 3000), (5000, 3000), (5001, 1), (5000, 0)];
        assert_eq!(
            limpar(&lista, true),
            vec![(0, 0), (0, 3000), (5000, 3000), (5000, 0)]
        );
    }

    #[test]
    fn limpar_aberta_mantem_as_duas_pontas() {
        assert_eq!(
            limpar(&[(0, 0), (1000, 0), (2000, 0)], false),
            vec![(0, 0), (2000, 0)]
        );
    }

    #[test]
    fn e_borda_amostra_a_10_um_do_pedaco() {
        // Mais que 1 µm: o que muda a 5 µm do pedaço é visto.
        assert!(e_borda((0, 0), (1000, 0), &|p: [f64; 2]| p[1] > 5.0));
        assert!(!e_borda((0, 0), (1000, 0), &|p: [f64; 2]| p[1] > 15.0));
        // Menos que 1 mm: uma lâmina de 0,5 mm ainda tem duas faces.
        assert!(e_borda((0, 0), (1000, 0), &|p: [f64; 2]| p[1] > 0.0 && p[1] < 500.0));
    }

    #[test]
    fn ponto_a_t_arredonda_ao_mais_perto_e_ao_par_no_empate() {
        assert_eq!(ponto_a_t((0, 0), 10.0, -10.0, 0.27), (3, -3));
        assert_eq!(ponto_a_t((0, 0), 5.0, 5.0, 0.5), (2, 2)); // 2,5 -> 2
    }

    #[test]
    fn quebrar_solda_escolhe_o_menor_representante() {
        // (2,2) está a 2,8 µm de (0,0) e de (0,4): vira (0,0), o menor (protótipo v2).
        let segs = [((0, 0), (10, 0)), ((0, 4), (10, 4)), ((2, 2), (20, 2))];
        assert_eq!(
            quebrar(&segs),
            vec![
                ((0, 0), (0, 4)),
                ((0, 0), (10, 0)),
                ((0, 4), (10, 0)),
                ((0, 4), (10, 4)),
                ((10, 0), (10, 4)),
                ((10, 4), (20, 2)),
            ]
        );
    }

    #[test]
    fn cortar_concreto_soma_as_pontas_soltas_das_aberturas() {
        // Sólido fechado (sem pontas) com abertura sem a face x = 2: a abertura dá 2 pontas soltas.
        let plano = PlanoDeCorte::horizontal(1.0, 0.5, None).expect("plano");
        let mut abertura = caixa(1.0, 2.0, 1.0, 2.0, 0.0, 2.0);
        abertura.remove(5);
        let peca = PecaConcreto {
            solidos: vec![caixa(0.0, 4.0, 0.0, 4.0, 0.0, 2.0)],
            aberturas: vec![abertura],
            ..PecaConcreto::default()
        };
        let r = cortar_concreto(&[peca], &plano);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].pontas_soltas, 2);
        assert_eq!(r[0].polilinhas.len(), 2);
    }

    #[test]
    fn peca_com_solido_aberto_e_abertura_igual_nao_sai_mesmo_com_pontas() {
        // Sólido aberto e abertura igual: não há borda (protótipo v2 dá vazio), embora haja pontas soltas.
        let plano = PlanoDeCorte::horizontal(1.0, 0.5, None).expect("plano");
        let mut aberto = caixa(0.0, 4.0, 0.0, 4.0, 0.0, 2.0);
        aberto.remove(5);
        let peca = PecaConcreto {
            solidos: vec![aberto.clone()],
            aberturas: vec![aberto],
            ..PecaConcreto::default()
        };
        assert!(cortar_concreto(&[peca], &plano).is_empty());
    }

    #[test]
    fn cortar_concreto_com_lista_vazia_nao_devolve_nada() {
        let plano = PlanoDeCorte::horizontal(1.0, 0.5, None).expect("plano");
        assert!(cortar_concreto(&[], &plano).is_empty());
    }

    #[test]
    fn peca_so_com_abertura_nao_sai() {
        let plano = PlanoDeCorte::horizontal(1.0, 0.5, None).expect("plano");
        let peca = PecaConcreto {
            aberturas: vec![caixa(0.0, 1.0, 0.0, 1.0, 0.0, 2.0)],
            ..PecaConcreto::default()
        };
        assert!(cortar_concreto(&[peca], &plano).is_empty());
    }

    // Testes sugeridos na 2ª revisão (Opus, I2 e menores): passam no código atual.

    #[test]
    fn quebrar_no_ao_lado_de_segmento_vertical_fora_da_faixa_de_u_corta() {
        // O nó está a 4 µm em `u`, fora de [umin, umax] do segmento: só a folga da busca o acha.
        let base = ((0, 0), (0, 2000));
        assert_eq!(quebrar(&[base, ((4, 1000), (900, 1000))]).len(), 3);
        assert_eq!(quebrar(&[base, ((-900, 1000), (-4, 1000))]).len(), 3);
        assert_eq!(quebrar(&[base, ((5, 1000), (900, 1000))]).len(), 2);
        assert_eq!(quebrar(&[base, ((-900, 1000), (-5, 1000))]).len(), 2);
    }

    #[test]
    fn quebrar_solda_ao_longo_de_u_e_so_ate_3_um() {
        // 3 µm em `u`: um nó só. A (1, 3), que dá 3,16 µm: dois nós.
        let a = ((0, 0), (0, 2000));
        assert_eq!(
            quebrar(&[a, ((3, 0), (900, 0))]),
            vec![((0, 0), (0, 2000)), ((0, 0), (900, 0))]
        );
        assert_eq!(
            quebrar(&[((0, 0), (1000, 0)), ((1001, 3), (2000, 3))]),
            vec![((0, 0), (1000, 0)), ((1001, 3), (2000, 3))]
        );
    }

    #[test]
    fn quebrar_devolve_as_pontas_em_ordem() {
        let esperado = vec![((0, 1000), (1000, 0))];
        assert_eq!(quebrar(&[((1000, 0), (0, 1000))]), esperado);
        // A mesma face vinda nos dois sentidos é um pedaço só.
        let dois = [((1000, 0), (0, 1000)), ((0, 1000), (1000, 0))];
        assert_eq!(quebrar(&dois), esperado);
    }

    #[test]
    fn limpar_fechada_que_comeca_em_vertice_colinear_tira_esse_vertice() {
        let lista = [(1000, 0), (2000, 0), (2000, 2000), (0, 2000), (0, 0)];
        assert_eq!(
            limpar(&lista, true),
            vec![(0, 0), (2000, 0), (2000, 2000), (0, 2000)]
        );
    }

    #[test]
    fn pontas_soltas_somam_todos_os_solidos_e_contam_grau_3() {
        let plano = PlanoDeCorte::horizontal(1.0, 0.5, None).expect("plano");
        let aberto = |x: f64| {
            let mut s = caixa(x, x + 1.0, 0.0, 1.0, 0.0, 2.0);
            s.remove(5);
            s
        };
        let peca = PecaConcreto {
            solidos: vec![aberto(0.0), aberto(3.0)],
            ..PecaConcreto::default()
        };
        assert_eq!(cortar_concreto(&[peca], &plano)[0].pontas_soltas, 4);
        let t = [((0, 0), (9, 0)), ((0, 0), (0, 9)), ((-9, 0), (0, 0))];
        assert_eq!(pontas_soltas(&t), 4);
    }

    #[test]
    fn e_borda_amostra_entre_9_e_11_um() {
        assert!(e_borda((0, 0), (1000, 0), &|p: [f64; 2]| p[1] > 9.0));
        assert!(!e_borda((0, 0), (1000, 0), &|p: [f64; 2]| p[1] > 11.0));
    }
}

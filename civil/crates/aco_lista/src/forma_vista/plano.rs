//! Geometria 2D da vista, sem shapely (G1 a G3 e G6 a G8 do protótipo `geo2d.py`).
//!
//! Só `f64` e `std`; as contas são as do protótipo, na mesma ordem. Medidas em metros; a grade de
//! inteiros é de 1 µm (`civil_base::tol::QUANTUM_ORDEM_CORTE`). Igualdade de float do Python vira
//! `<`, `>` ou `<=`; a ordenação de tuplas de float compara `-0,0` e `0,0` como iguais (`cmp_f`).
//!
//! G1 retas: dois segmentos estão na mesma reta quando as duas pontas do segundo ficam a até
//! `RETA_VISTA` da reta do primeiro. Os segmentos entram do mais comprido para o mais curto; o
//! primeiro de cada reta dá a origem e a direção dela (canônica: dx > 0, ou dx = 0 e dy > 0).
//! G2 união: intervalos da mesma reta que se tocam ou se cobrem viram um. Subtração: intervalo a
//! intervalo.
//! G3 fora da região: de um segmento sai o que está dentro da região (par-ímpar) ou a até `dist`
//! da borda dela.
//! G6 laços: segmentos orientados (material à esquerda); em nó com mais de uma saída segue a de maior
//! giro à esquerda. Laço de área positiva é contorno de fora; negativa, vazio.
//! G7 toco: o limite de comprimento vale para o conjunto de segmentos ligados pelas pontas (nós a até
//! `NO_VISTA`), não para cada segmento.
//! G8 cadeia: segmentos ligados num nó de exatamente 2 pontas, com giro de até `GIRO_CADEIA_GRAUS`,
//! viram uma linha contínua.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};

use civil_base::tol;

use super::ErroFormaVista;

/// Ponto do plano, `[x, y]`, em metros.
pub(crate) type P2 = [f64; 2];
/// Segmento, com as pontas `[a, b]`, em metros.
pub(crate) type Seg = [P2; 2];
/// Casa da grade de 1 µm: `(i, j)`, em micrômetros.
pub(crate) type Grade = (i64, i64);

/// Grade de 1 micrômetro, em metros.
const QUANTUM: f64 = tol::QUANTUM_ORDEM_CORTE;

/// Ordem de dois floats como a do Python: `-0,0` e `0,0` são iguais, e NaN empata.
pub(crate) fn cmp_f(a: f64, b: f64) -> Ordering {
    if a < b {
        Ordering::Less
    } else if a > b {
        Ordering::Greater
    } else {
        Ordering::Equal
    }
}

/// Ordem lexicográfica de dois pontos.
pub(crate) fn cmp_p(a: P2, b: P2) -> Ordering {
    cmp_f(a[0], b[0]).then(cmp_f(a[1], b[1]))
}

/// Ordem lexicográfica de dois segmentos.
fn cmp_seg(a: Seg, b: Seg) -> Ordering {
    cmp_p(a[0], b[0]).then(cmp_p(a[1], b[1]))
}

/// Ordem lexicográfica de duas cadeias de pontos (lista de tuplas, como no Python).
pub(crate) fn cmp_pontos(a: &[P2], b: &[P2]) -> Ordering {
    for (x, y) in a.iter().zip(b.iter()) {
        let o = cmp_p(*x, *y);
        if o != Ordering::Equal {
            return o;
        }
    }
    a.len().cmp(&b.len())
}

/// Casa de `x` metros na grade de 1 µm, arredondando para par (`round` do Python).
fn q(x: f64) -> i64 {
    (x / QUANTUM).round_ties_even() as i64
}

/// Pares `(l[i-1], l[i])` de um laço fechado, para `i` de 0 a `n - 1`.
pub(crate) fn arestas(l: &[P2]) -> impl Iterator<Item = (P2, P2)> + '_ {
    l.last()
        .into_iter()
        .chain(l.iter().take(l.len().saturating_sub(1)))
        .copied()
        .zip(l.iter().copied())
}

/// Uma reta: origem, direção canônica unitária e intervalos (em µm) por rótulo.
#[derive(Debug)]
struct Reta {
    o: P2,
    u: P2,
    d: BTreeMap<i32, Vec<Grade>>,
}

/// Segmentos agrupados por reta (G1, G2).
#[derive(Debug, Default)]
pub(crate) struct Retas {
    retas: Vec<Reta>,
    por_angulo: HashMap<i64, Vec<usize>>,
}

/// Une intervalos (em µm) que se tocam ou se cobrem. Ordena a lista antes.
fn unir(iv: &mut [Grade]) -> Vec<Grade> {
    iv.sort();
    let mut out: Vec<Grade> = Vec::new();
    for &(a, b) in iv.iter() {
        match out.last_mut().filter(|u| a <= u.1) {
            Some(ultimo) => ultimo.1 = ultimo.1.max(b),
            None => out.push((a, b)),
        }
    }
    out
}

/// Tira de `iv` (já unido) o que está em `tirar` (já unido).
fn menos(iv: &[Grade], tirar: &[Grade]) -> Vec<Grade> {
    let mut out = Vec::new();
    for &(a, b) in iv {
        let mut c = a;
        for &(x, y) in tirar {
            if y <= c || x >= b {
                continue;
            }
            if x > c {
                out.push((c, x));
            }
            c = c.max(y);
        }
        if c < b {
            out.push((c, b));
        }
    }
    out
}

/// Acrescenta `x` a `acc` como intervalo `[lo, hi]` (`junta` do protótipo).
fn junta(acc: &mut Option<(f64, f64)>, x: f64, y: f64) {
    if x <= y {
        *acc = Some(match *acc {
            None => (x, y),
            Some((lo, hi)) => (lo.min(x), hi.max(y)),
        });
    }
}

impl Retas {
    /// Conjunto vazio de retas.
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Acha a reta do segmento `a-b` (com `a` o ponto menor) ou cria uma nova (`_achar`).
    fn achar(&mut self, a: P2, b: P2) -> usize {
        let ang = (b[1] - a[1])
            .atan2(b[0] - a[0])
            .rem_euclid(std::f64::consts::PI);
        let casa = (ang / tol::CASA_ANGULO_VISTA) as i64;
        let n = (std::f64::consts::PI / tol::CASA_ANGULO_VISTA) as i64 + 1;
        for c in [casa - 1, casa, casa + 1] {
            let lista = self
                .por_angulo
                .get(&c.rem_euclid(n))
                .cloned()
                .unwrap_or_default();
            for i in lista {
                if let Some(r) = self.retas.get(i) {
                    let (o, u) = (r.o, r.u);
                    let da = (a[0] - o[0]) * u[1] - (a[1] - o[1]) * u[0];
                    let db = (b[0] - o[0]) * u[1] - (b[1] - o[1]) * u[0];
                    if da.abs() <= tol::RETA_VISTA && db.abs() <= tol::RETA_VISTA {
                        return i;
                    }
                }
            }
        }
        let l = (b[0] - a[0]).hypot(b[1] - a[1]);
        self.retas.push(Reta {
            o: a,
            u: [(b[0] - a[0]) / l, (b[1] - a[1]) / l],
            d: BTreeMap::new(),
        });
        let i = self.retas.len() - 1;
        self.por_angulo.entry(casa).or_default().push(i);
        i
    }

    /// Junta os segmentos `segs` (em metros) com o rótulo `rotulo`. Com `com_sinal`, o rótulo vira o
    /// oposto se o segmento corre contra a direção canônica da reta (`+1`, `-1` ou `0`).
    pub(crate) fn juntar(&mut self, segs: &[Seg], rotulo: i32, com_sinal: bool) {
        // (-comprimento, ponta menor, ponta maior, ponta original, trocou)
        let mut lista: Vec<(f64, P2, P2, P2, bool)> = Vec::new();
        for &[a0, b0] in segs {
            let l = (b0[0] - a0[0]).hypot(b0[1] - a0[1]);
            if l > 0.0 {
                let (mn, mx) = if cmp_p(a0, b0) == Ordering::Greater {
                    (b0, a0)
                } else {
                    (a0, b0)
                };
                let trocou = cmp_p(a0, mn) != Ordering::Equal;
                lista.push((-l, mn, mx, a0, trocou));
            }
        }
        lista.sort_by(|x, y| {
            cmp_f(x.0, y.0)
                .then(cmp_p(x.1, y.1))
                .then(cmp_p(x.2, y.2))
                .then(cmp_p(x.3, y.3))
        });
        for (_, a, b, _, trocou) in lista {
            let i = self.achar(a, b);
            let Some(r) = self.retas.get(i) else {
                continue;
            };
            let (o, u) = (r.o, r.u);
            let mut t0 = q((a[0] - o[0]) * u[0] + (a[1] - o[1]) * u[1]);
            let mut t1 = q((b[0] - o[0]) * u[0] + (b[1] - o[1]) * u[1]);
            let mut rot = rotulo;
            if com_sinal && ((t1 < t0) != trocou) {
                rot = -rotulo;
            }
            if t1 < t0 {
                std::mem::swap(&mut t0, &mut t1);
            }
            if let Some(r) = self.retas.get_mut(i).filter(|_| t1 > t0) {
                r.d.entry(rot).or_default().push((t0, t1));
            }
        }
    }

    /// União dos rótulos em `mais` menos a união dos rótulos em `menos_`, em segmentos ordenados
    /// (`resultado` do protótipo). Só sai o que tem comprimento de pelo menos `comp_min`.
    pub(crate) fn resultado(&self, mais: &[i32], menos_: &[i32], comp_min: f64) -> Vec<Seg> {
        let mut out = Vec::new();
        for r in &self.retas {
            let mut todos: Vec<Grade> = mais
                .iter()
                .filter_map(|k| r.d.get(k))
                .flatten()
                .copied()
                .collect();
            let mut iv = unir(&mut todos);
            if !menos_.is_empty() {
                let mut tirar: Vec<Grade> = menos_
                    .iter()
                    .filter_map(|k| r.d.get(k))
                    .flatten()
                    .copied()
                    .collect();
                iv = menos(&iv, &unir(&mut tirar));
            }
            let [ox, oy] = r.o;
            let [ux, uy] = r.u;
            let ponto = |x: i64| {
                [
                    ox + ux * (x as f64) * QUANTUM,
                    oy + uy * (x as f64) * QUANTUM,
                ]
            };
            for (a, b) in iv {
                if ((b - a) as f64) * QUANTUM >= comp_min {
                    out.push([ponto(a), ponto(b)]);
                }
            }
        }
        out.sort_by(|x, y| cmp_seg(*x, *y));
        out
    }
}

/// União de segmentos (G2): cada reta vira intervalos unidos.
pub(crate) fn uniao(segs: &[Seg], comp_min: f64) -> Vec<Seg> {
    let mut r = Retas::new();
    r.juntar(segs, 0, false);
    r.resultado(&[0], &[], comp_min)
}

/// `segs` menos o trecho coberto por `tirar` na mesma reta (G2).
pub(crate) fn subtrair(segs: &[Seg], tirar: &[Seg], comp_min: f64) -> Vec<Seg> {
    let mut r = Retas::new();
    r.juntar(tirar, 1, false);
    r.juntar(segs, 0, false);
    r.resultado(&[0], &[1], comp_min)
}

/// Nós de pontas: pontas a até `NO_VISTA` viram o mesmo nó (G7, G8). O primeiro achado na
/// varredura das 9 casas vale, na ordem do protótipo.
#[derive(Debug)]
pub(crate) struct Nos {
    casa: HashMap<Grade, Vec<usize>>,
    pts: Vec<P2>,
    /// Solda: pontas a até isto são o mesmo nó (e a casa da grade tem 4 vezes isto).
    solda: f64,
}

impl Nos {
    /// Lista de nós vazia, com a solda da vista (`NO_VISTA`).
    pub(crate) fn novo() -> Self {
        Self::com_solda(tol::NO_VISTA)
    }

    /// Lista de nós vazia, com a solda dada (a do círculo na Parte 1 é `SOLDA_CIRCULO`).
    pub(crate) fn com_solda(solda: f64) -> Self {
        Self {
            casa: HashMap::new(),
            pts: Vec::new(),
            solda,
        }
    }

    /// Índice do nó de `p`, criando um se não há nó a até a solda.
    pub(crate) fn no(&mut self, p: P2) -> usize {
        let passo = 4.0 * self.solda;
        let c = ((p[0] / passo).floor() as i64, (p[1] / passo).floor() as i64);
        for i in -1..=1 {
            for j in -1..=1 {
                let Some(lista) = self.casa.get(&(c.0 + i, c.1 + j)) else {
                    continue;
                };
                for &k in lista {
                    if self
                        .pts
                        .get(k)
                        .is_some_and(|z| (z[0] - p[0]).hypot(z[1] - p[1]) <= self.solda)
                    {
                        return k;
                    }
                }
            }
        }
        self.pts.push(p);
        let k = self.pts.len() - 1;
        self.casa.entry(c).or_default().push(k);
        k
    }

    /// Posição de cada nó, na ordem em que foram criados (o índice é o devolvido por `no`).
    pub(crate) fn pontos(&self) -> &[P2] {
        &self.pts
    }
}

/// Raiz do nó `i` na floresta de união, com compressão de caminho (metade).
fn raiz(pai: &mut [usize], mut i: usize) -> usize {
    while let Some(&p) = pai.get(i) {
        if p == i {
            break;
        }
        let gp = pai.get(p).copied().unwrap_or(p);
        if let Some(slot) = pai.get_mut(i) {
            *slot = gp;
        }
        i = gp;
    }
    i
}

/// Tira os tocos (G7): um segmento fica se o conjunto de segmentos ligados a ele, pelas pontas,
/// tem comprimento de pelo menos `minimo`.
pub(crate) fn sem_tocos(segs: &[Seg], minimo: f64) -> Vec<Seg> {
    let mut nos = Nos::novo();
    let mut pai: Vec<usize> = Vec::new();
    let mut ns = Vec::with_capacity(segs.len());
    for &[a, b] in segs {
        let i = nos.no(a);
        let j = nos.no(b);
        while pai.len() < nos.pts.len() {
            pai.push(pai.len());
        }
        let ri = raiz(&mut pai, i);
        let rj = raiz(&mut pai, j);
        if let Some(slot) = pai.get_mut(ri) {
            *slot = rj;
        }
        ns.push(i);
    }
    let mut soma: HashMap<usize, f64> = HashMap::new();
    for (&[a, b], &i) in segs.iter().zip(ns.iter()) {
        let r = raiz(&mut pai, i);
        *soma.entry(r).or_insert(0.0) += (b[0] - a[0]).hypot(b[1] - a[1]);
    }
    let mut out = Vec::new();
    for (&s, &i) in segs.iter().zip(ns.iter()) {
        let r = raiz(&mut pai, i);
        if soma.get(&r).copied().unwrap_or(0.0) >= minimo {
            out.push(s);
        }
    }
    out
}

/// Grafo de segmentos ligados pelos nós, para as cadeias (G8).
struct Grafo {
    pts: Vec<P2>,
    lados: Vec<(usize, usize)>,
    em: HashMap<usize, Vec<usize>>,
}

impl Grafo {
    /// Lado seguinte ao lado `k` no nó `n`, se o nó tem exatamente 2 pontas e o giro cabe em
    /// `GIRO_CADEIA_GRAUS` (`segue` do protótipo).
    fn segue(&self, k: usize, n: usize) -> Option<usize> {
        let ligados = self.em.get(&n)?;
        if ligados.len() != 2 {
            return None;
        }
        let o = if ligados.get(1).copied() == Some(k) {
            ligados.first().copied()?
        } else {
            ligados.get(1).copied()?
        };
        if o == k {
            return None;
        }
        let (i_k, j_k) = *self.lados.get(k)?;
        let (i_o, j_o) = *self.lados.get(o)?;
        let p = *self.pts.get(n)?;
        let x = *self.pts.get(i_k + j_k - n)?;
        let y = *self.pts.get(i_o + j_o - n)?;
        let u = [p[0] - x[0], p[1] - x[1]];
        let v = [y[0] - p[0], y[1] - p[1]];
        let giro = (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]);
        if giro.abs() <= tol::GIRO_CADEIA_GRAUS.to_radians() {
            Some(o)
        } else {
            None
        }
    }
}

/// Cadeias (G8): cada uma é a lista de pontos da linha contínua, e a lista sai ordenada.
pub(crate) fn cadeias(segs: &[Seg]) -> Vec<Vec<P2>> {
    let mut nos = Nos::novo();
    let mut g = Grafo {
        pts: Vec::new(),
        lados: Vec::new(),
        em: HashMap::new(),
    };
    for &[a, b] in segs {
        let i = nos.no(a);
        let j = nos.no(b);
        if i == j {
            continue;
        }
        let k = g.lados.len();
        g.em.entry(i).or_default().push(k);
        g.em.entry(j).or_default().push(k);
        g.lados.push((i, j));
    }
    g.pts = nos.pts.clone();
    // Pontas soltas primeiro (ordem de ponto, lado, nó), depois os demais pontos.
    let mut pontas: Vec<(P2, usize, usize)> = Vec::new();
    let mut restos: Vec<(P2, usize, usize)> = Vec::new();
    for (k, &(i, j)) in g.lados.iter().enumerate() {
        for n in [i, j] {
            let p = g.pts.get(n).copied().unwrap_or([0.0, 0.0]);
            restos.push((p, k, n));
            if g.segue(k, n).is_none() {
                pontas.push((p, k, n));
            }
        }
    }
    let ordem = |v: &mut Vec<(P2, usize, usize)>| {
        v.sort_by(|x, y| cmp_p(x.0, y.0).then(x.1.cmp(&y.1)).then(x.2.cmp(&y.2)));
    };
    ordem(&mut pontas);
    ordem(&mut restos);
    let mut feito: HashSet<usize> = HashSet::new();
    let mut out: Vec<Vec<P2>> = Vec::new();
    for (_, k0, n0) in pontas.into_iter().chain(restos) {
        if feito.contains(&k0) {
            continue;
        }
        let mut c = vec![g.pts.get(n0).copied().unwrap_or([0.0, 0.0])];
        let mut k = Some(k0);
        let mut n = n0;
        while let Some(kk) = k {
            if feito.contains(&kk) {
                break;
            }
            feito.insert(kk);
            let (i, j) = g.lados.get(kk).copied().unwrap_or((0, 0));
            n = i + j - n;
            c.push(g.pts.get(n).copied().unwrap_or([0.0, 0.0]));
            k = g.segue(kk, n);
        }
        out.push(c);
    }
    out.sort_by(|x, y| cmp_pontos(x, y));
    out
}

/// Par-ímpar: o ponto `p` está dentro da região formada pelos laços (`dentro_par_impar`).
pub(crate) fn dentro_par_impar(lacos: &[Vec<P2>], p: P2) -> bool {
    let mut c = false;
    for l in lacos {
        for (a, b) in arestas(l) {
            if (a[1] <= p[1]) != (b[1] <= p[1])
                && a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) > p[0]
            {
                c = !c;
            }
        }
    }
    c
}

/// Intervalo de `t` em que o ponto `a + t (b - a)` fica a até `dist` do segmento `c-d` (cápsula).
/// `None` se não há (`_perto` do protótipo).
fn perto(a: P2, b: P2, c: P2, d: P2, dist: f64) -> Option<(f64, f64)> {
    let r = [b[0] - a[0], b[1] - a[1]];
    let mut acc: Option<(f64, f64)> = None;
    let e = [d[0] - c[0], d[1] - c[1]];
    let l = e[0].hypot(e[1]);
    if l > 0.0 {
        let e = [e[0] / l, e[1] / l];
        let (mut t0, mut t1) = (f64::NEG_INFINITY, f64::INFINITY);
        let faixas = [
            (
                (a[0] - c[0]) * -e[1] + (a[1] - c[1]) * e[0],
                r[0] * -e[1] + r[1] * e[0],
                -dist,
                dist,
            ),
            (
                (a[0] - c[0]) * e[0] + (a[1] - c[1]) * e[1],
                r[0] * e[0] + r[1] * e[1],
                0.0,
                l,
            ),
        ];
        for (f0, df, mn, mx) in faixas {
            if df.abs() < tol::PARALELO_CAPSULA {
                if f0 < mn || f0 > mx {
                    t0 = 1.0;
                    t1 = 0.0;
                }
            } else {
                let x = (mn - f0) / df;
                let y = (mx - f0) / df;
                t0 = t0.max(x.min(y));
                t1 = t1.min(x.max(y));
            }
        }
        junta(&mut acc, t0, t1);
    }
    let rr = r[0] * r[0] + r[1] * r[1];
    for p in [c, d] {
        let w = [a[0] - p[0], a[1] - p[1]];
        let bq = w[0] * r[0] + w[1] * r[1];
        let disc = bq * bq - rr * (w[0] * w[0] + w[1] * w[1] - dist * dist);
        if disc >= 0.0 && rr > 0.0 {
            let s = disc.sqrt();
            junta(&mut acc, (-bq - s) / rr, (-bq + s) / rr);
        }
    }
    acc
}

/// Número de faixas em y das arestas dos laços (K6b).
const FAIXAS_Y: usize = 256;

/// Arestas dos laços por faixas de y, para `fora_da_regiao` (K6b). Cada aresta entra em toda faixa
/// que o seu intervalo de y toca. O par-ímpar de um ponto só olha a faixa dele: toda aresta que cruza
/// a altura do ponto está nela.
struct Faixas {
    arestas: Vec<(P2, P2)>,
    y0: f64,
    vao: f64,
    lista: Vec<Vec<usize>>,
}

impl Faixas {
    fn nova(arestas: Vec<(P2, P2)>) -> Self {
        let y0 = arestas
            .iter()
            .map(|(a, b)| a[1].min(b[1]))
            .fold(f64::INFINITY, f64::min);
        let y1 = arestas
            .iter()
            .map(|(a, b)| a[1].max(b[1]))
            .fold(f64::NEG_INFINITY, f64::max);
        let vao = y1 - y0;
        let mut f = Self {
            arestas: Vec::new(),
            y0,
            vao,
            lista: vec![Vec::new(); FAIXAS_Y],
        };
        for (k, (a, b)) in arestas.iter().enumerate() {
            let (f0, f1) = (f.faixa(a[1].min(b[1])), f.faixa(a[1].max(b[1])));
            for x in f0..=f1 {
                if let Some(lista) = f.lista.get_mut(x) {
                    lista.push(k);
                }
            }
        }
        f.arestas = arestas;
        f
    }

    /// Faixa de `y`, com as bordas presas nas faixas de fora (a função é crescente).
    fn faixa(&self, y: f64) -> usize {
        if self.vao.is_nan() || self.vao <= 0.0 {
            return 0;
        }
        let i = ((y - self.y0) / self.vao * FAIXAS_Y as f64).floor();
        if i.is_nan() {
            0
        } else {
            (i.max(0.0) as usize).min(FAIXAS_Y - 1)
        }
    }

    /// Arestas que tocam o intervalo de `y` entre `y_min` e `y_max`, sem repetir, em ordem.
    fn perto_de(&self, y_min: f64, y_max: f64) -> Vec<usize> {
        let mut out: Vec<usize> = Vec::new();
        for f in self.faixa(y_min)..=self.faixa(y_max) {
            if let Some(lista) = self.lista.get(f) {
                out.extend(lista.iter().copied());
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Par-ímpar de `p`, como `dentro_par_impar` sobre todas as arestas, olhando só a faixa de `p`.
    fn dentro(&self, p: P2) -> bool {
        let mut c = false;
        if let Some(lista) = self.lista.get(self.faixa(p[1])) {
            for &k in lista {
                let Some(&(a, b)) = self.arestas.get(k) else {
                    continue;
                };
                if (a[1] <= p[1]) != (b[1] <= p[1])
                    && a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) > p[0]
                {
                    c = !c;
                }
            }
        }
        c
    }
}

/// Tira de cada segmento o que está dentro da região (par-ímpar) ou a até `dist` da borda dela
/// (G3). Segmentos menores que `comp_min` somem. As arestas vêm por faixas de y (K6b): o resultado é o
/// mesmo da versão simples (`fora_da_regiao_simples`, nos testes).
pub(crate) fn fora_da_regiao(
    segs: &[Seg],
    lacos: &[Vec<P2>],
    dist: f64,
    comp_min: f64,
) -> Vec<Seg> {
    let faixas = Faixas::nova(lacos.iter().flat_map(|l| arestas(l)).collect());
    let mut out = Vec::new();
    for &[a, b] in segs {
        let l = (b[0] - a[0]).hypot(b[1] - a[1]);
        if l <= 0.0 {
            continue;
        }
        let lo = [a[0].min(b[0]) - dist, a[1].min(b[1]) - dist];
        let hi = [a[0].max(b[0]) + dist, a[1].max(b[1]) + dist];
        let mut tirar: Vec<(f64, f64)> = Vec::new();
        let mut cortes: Vec<f64> = vec![0.0, 1.0];
        let r = [b[0] - a[0], b[1] - a[1]];
        for k in faixas.perto_de(lo[1], hi[1]) {
            let Some(&(c, d)) = faixas.arestas.get(k) else {
                continue;
            };
            if c[0].max(d[0]) < lo[0]
                || c[0].min(d[0]) > hi[0]
                || c[1].max(d[1]) < lo[1]
                || c[1].min(d[1]) > hi[1]
            {
                continue;
            }
            if let Some((i0, i1)) =
                perto(a, b, c, d, dist).filter(|(i0, i1)| *i1 > 0.0 && *i0 < 1.0)
            {
                tirar.push((i0.max(0.0), i1.min(1.0)));
                cortes.push(i0.max(0.0));
                cortes.push(i1.min(1.0));
            }
            let s = [d[0] - c[0], d[1] - c[1]];
            let den = r[0] * s[1] - r[1] * s[0];
            if den.abs() > 0.0 {
                let t = ((c[0] - a[0]) * s[1] - (c[1] - a[1]) * s[0]) / den;
                let w = ((c[0] - a[0]) * r[1] - (c[1] - a[1]) * r[0]) / den;
                if 0.0 < t && t < 1.0 && (0.0..=1.0).contains(&w) {
                    cortes.push(t);
                }
            }
        }
        cortes.sort_by(|x, y| cmp_f(*x, *y));
        cortes.dedup_by(|x, y| cmp_f(*x, *y) == Ordering::Equal);
        for w in cortes.windows(2) {
            if let [x, y] = w {
                let m = (x + y) / 2.0;
                if faixas.dentro([a[0] + r[0] * m, a[1] + r[1] * m]) {
                    tirar.push((*x, *y));
                }
            }
        }
        tirar.sort_by(|x, y| cmp_f(x.0, y.0).then(cmp_f(x.1, y.1)));
        let mut c = 0.0;
        for &(x, y) in &tirar {
            if (x - c) * l >= comp_min {
                out.push([
                    [a[0] + r[0] * c, a[1] + r[1] * c],
                    [a[0] + r[0] * x, a[1] + r[1] * x],
                ]);
            }
            c = c.max(y);
        }
        if (1.0 - c) * l >= comp_min {
            out.push([[a[0] + r[0] * c, a[1] + r[1] * c], b]);
        }
    }
    out
}

/// Versão simples de `fora_da_regiao`: todas as arestas para cada segmento (referência dos testes).
#[cfg(test)]
fn fora_da_regiao_simples(segs: &[Seg], lacos: &[Vec<P2>], dist: f64, comp_min: f64) -> Vec<Seg> {
    let arestas_todas: Vec<(P2, P2)> = lacos.iter().flat_map(|l| arestas(l)).collect();
    let mut out = Vec::new();
    for &[a, b] in segs {
        let l = (b[0] - a[0]).hypot(b[1] - a[1]);
        if l <= 0.0 {
            continue;
        }
        let lo = [a[0].min(b[0]) - dist, a[1].min(b[1]) - dist];
        let hi = [a[0].max(b[0]) + dist, a[1].max(b[1]) + dist];
        let mut tirar: Vec<(f64, f64)> = Vec::new();
        let mut cortes: Vec<f64> = vec![0.0, 1.0];
        let r = [b[0] - a[0], b[1] - a[1]];
        for &(c, d) in &arestas_todas {
            if c[0].max(d[0]) < lo[0]
                || c[0].min(d[0]) > hi[0]
                || c[1].max(d[1]) < lo[1]
                || c[1].min(d[1]) > hi[1]
            {
                continue;
            }
            if let Some((i0, i1)) =
                perto(a, b, c, d, dist).filter(|(i0, i1)| *i1 > 0.0 && *i0 < 1.0)
            {
                tirar.push((i0.max(0.0), i1.min(1.0)));
                cortes.push(i0.max(0.0));
                cortes.push(i1.min(1.0));
            }
            let s = [d[0] - c[0], d[1] - c[1]];
            let den = r[0] * s[1] - r[1] * s[0];
            if den.abs() > 0.0 {
                let t = ((c[0] - a[0]) * s[1] - (c[1] - a[1]) * s[0]) / den;
                let w = ((c[0] - a[0]) * r[1] - (c[1] - a[1]) * r[0]) / den;
                if 0.0 < t && t < 1.0 && (0.0..=1.0).contains(&w) {
                    cortes.push(t);
                }
            }
        }
        cortes.sort_by(|x, y| cmp_f(*x, *y));
        cortes.dedup_by(|x, y| cmp_f(*x, *y) == Ordering::Equal);
        for w in cortes.windows(2) {
            if let [x, y] = w {
                let m = (x + y) / 2.0;
                if dentro_par_impar(lacos, [a[0] + r[0] * m, a[1] + r[1] * m]) {
                    tirar.push((*x, *y));
                }
            }
        }
        tirar.sort_by(|x, y| cmp_f(x.0, y.0).then(cmp_f(x.1, y.1)));
        let mut c = 0.0;
        for &(x, y) in &tirar {
            if (x - c) * l >= comp_min {
                out.push([
                    [a[0] + r[0] * c, a[1] + r[1] * c],
                    [a[0] + r[0] * x, a[1] + r[1] * x],
                ]);
            }
            c = c.max(y);
        }
        if (1.0 - c) * l >= comp_min {
            out.push([[a[0] + r[0] * c, a[1] + r[1] * c], b]);
        }
    }
    out
}

/// Área com sinal de um laço (positiva se anti-horário), pela fórmula de Gauss (`area_laco`).
pub(crate) fn area_laco(l: &[P2]) -> f64 {
    arestas(l)
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum::<f64>()
        / 2.0
}

/// Laços orientados (G6): `pedacos` são arestas com o material à esquerda. Erro `SecaoAberta` se
/// algum nó tem entradas e saídas em número diferente.
pub(crate) fn lacos_orientados(
    pedacos: &[(Grade, Grade)],
) -> Result<Vec<Vec<Grade>>, ErroFormaVista> {
    let mut sai: BTreeMap<Grade, Vec<Grade>> = BTreeMap::new();
    let mut grau: BTreeMap<Grade, i64> = BTreeMap::new();
    // Segmento repetido vale tantas vezes quantas aparece (`falta` do protótipo).
    let mut falta: BTreeMap<(Grade, Grade), usize> = BTreeMap::new();
    for &(a, b) in pedacos {
        sai.entry(a).or_default().push(b);
        *grau.entry(a).or_insert(0) += 1;
        *grau.entry(b).or_insert(0) -= 1;
        *falta.entry((a, b)).or_insert(0) += 1;
    }
    if grau.values().any(|&g| g != 0) {
        return Err(ErroFormaVista::SecaoAberta);
    }
    let mut ordenados: Vec<(Grade, Grade)> = pedacos.to_vec();
    ordenados.sort();
    let mut out: Vec<Vec<Grade>> = Vec::new();
    for &(a0, b0) in &ordenados {
        if falta.get(&(a0, b0)).copied().unwrap_or(0) == 0 {
            continue;
        }
        let mut laco = vec![a0];
        let (mut a, mut b) = (a0, b0);
        loop {
            if let Some(f) = falta.get_mut(&(a, b)) {
                *f -= 1;
            }
            laco.push(b);
            if b == a0 {
                break;
            }
            let ent = ((b.1 - a.1) as f64).atan2((b.0 - a.0) as f64);
            let saidas: Vec<Grade> = sai.get(&b).cloned().unwrap_or_default();
            let mut melhor: Option<(f64, Grade)> = None;
            for c in saidas {
                if falta.get(&(b, c)).copied().unwrap_or(0) == 0 {
                    continue;
                }
                let g = ((c.1 - b.1) as f64).atan2((c.0 - b.0) as f64);
                let g = (g - ent + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU)
                    - std::f64::consts::PI;
                melhor = Some(match melhor {
                    None => (g, c),
                    Some((gm, cm)) => {
                        let ordem = cmp_f(g, gm).then(c.cmp(&cm));
                        if ordem == Ordering::Greater {
                            (g, c)
                        } else {
                            (gm, cm)
                        }
                    }
                });
            }
            match melhor {
                Some((_, c)) => {
                    a = b;
                    b = c;
                }
                None => return Err(ErroFormaVista::SecaoAberta),
            }
        }
        laco.pop();
        out.push(laco);
    }
    Ok(out)
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Diferença máxima entre dois segmentos (pontas na mesma ordem).
    fn perto_seg(a: Seg, b: Seg) -> bool {
        perto_seg_tol(a, b, 1e-9)
    }

    /// Dois segmentos com as pontas a até `t` uma da outra (na mesma ordem).
    fn perto_seg_tol(a: Seg, b: Seg, t: f64) -> bool {
        (0..2).all(|k| (a[k][0] - b[k][0]).abs() <= t && (a[k][1] - b[k][1]).abs() <= t)
    }

    fn quadrado(lado: f64) -> Vec<P2> {
        vec![[0.0, 0.0], [lado, 0.0], [lado, lado], [0.0, lado]]
    }

    #[test]
    fn t7_uniao_e_subtracao() {
        let u = uniao(
            &[
                [[0.0, 0.0], [1.0, 0.0]],
                [[0.5, 1e-6], [2.0, 1e-6]],
                [[3.0, 0.0], [4.0, 0.0]],
                [[0.0, 0.0], [0.0, 1.0]],
                [[0.0, 1.0], [0.0, 0.2]],
            ],
            tol::LINHA_MINIMA_VISTA,
        );
        // A reta sai da origem do segmento mais comprido, a 1 µm do eixo: a tolerância é a da
        // comparação de metros (1e-5), como no protótipo, que arredonda a 5 casas.
        let esperado = [
            [[0.0, 0.0], [0.0, 1.0]],
            [[0.0, 0.0], [2.0, 0.0]],
            [[3.0, 0.0], [4.0, 0.0]],
        ];
        assert_eq!(u.len(), esperado.len());
        for (x, y) in u.iter().zip(esperado.iter()) {
            assert!(perto_seg_tol(*x, *y, 1e-5), "união: {x:?} != {y:?}");
        }
        let s = subtrair(
            &[[[0.0, 0.0], [10.0, 0.0]]],
            &[
                [[2.0, 0.0], [3.0, 0.0]],
                [[2.5, 0.0], [4.0, 0.0]],
                [[9.0, 0.0], [12.0, 0.0]],
                [[5.0, 0.01], [6.0, 0.01]],
            ],
            tol::LINHA_MINIMA_VISTA,
        );
        let xs: Vec<(f64, f64)> = s.iter().map(|[a, b]| (a[0], b[0])).collect();
        assert_eq!(xs.len(), 2);
        assert!((xs[0].0 - 0.0).abs() <= 1e-9 && (xs[0].1 - 2.0).abs() <= 1e-9);
        assert!((xs[1].0 - 4.0).abs() <= 1e-9 && (xs[1].1 - 9.0).abs() <= 1e-9);
    }

    #[test]
    fn retas_distintas_nao_se_fundem() {
        // Duas retas paralelas a 1 mm: nada de fundir (a tolerância de reta é de 2 µm).
        let u = uniao(
            &[[[0.0, 0.0], [1.0, 0.0]], [[0.0, 0.001], [1.0, 0.001]]],
            tol::LINHA_MINIMA_VISTA,
        );
        assert_eq!(u.len(), 2);
    }

    #[test]
    fn com_sinal_troca_o_rotulo_no_sentido_contrario() {
        let mut direto = Retas::new();
        direto.juntar(&[[[0.0, 0.0], [1.0, 0.0]]], 1, true);
        assert_eq!(direto.resultado(&[1], &[], 0.0).len(), 1);
        assert!(direto.resultado(&[-1], &[], 0.0).is_empty());
        let mut contrario = Retas::new();
        contrario.juntar(&[[[1.0, 0.0], [0.0, 0.0]]], 1, true);
        assert!(contrario.resultado(&[1], &[], 0.0).is_empty());
        assert_eq!(contrario.resultado(&[-1], &[], 0.0).len(), 1);
    }

    #[test]
    fn t15_tocos_e_cadeias() {
        let n = 128;
        let raio = 0.05;
        let pt = |i: usize| {
            let t = 2.0 * std::f64::consts::PI * (i as f64) / (n as f64);
            [raio * t.cos(), raio * t.sin()]
        };
        let circulo: Vec<Seg> = (0..n).map(|i| [pt(i), pt(i + 1)]).collect();
        assert_eq!(sem_tocos(&circulo, 5e-3).len(), 128);
        assert!(sem_tocos(&circulo[..1], 5e-3).is_empty());
        let c = cadeias(&circulo);
        assert_eq!(c.len(), 1);
        assert_eq!(c.first().map(Vec::len), Some(129));
        assert_eq!(
            c.first().and_then(|v| v.first()),
            c.first().and_then(|v| v.last())
        );
        let canto = cadeias(&[
            [[0.0, 0.0], [1.0, 0.0]],
            [[1.0, 0.0], [1.0, 1.0]],
            [[1.0, 1.0], [1.1, 2.0]],
        ]);
        assert_eq!(canto.len(), 2);
    }

    #[test]
    fn fora_da_regiao_quadrado() {
        let lados = [quadrado(4.0)];
        let segs = [[[-1.0, 2.0], [6.0, 2.0]]];
        let f = fora_da_regiao(&segs, &lados, 0.002, tol::LINHA_NULA_VISTA);
        assert_eq!(f.len(), 2);
        assert!(perto_seg(f[0], [[-1.0, 2.0], [-0.002, 2.0]]));
        assert!(perto_seg(f[1], [[4.002, 2.0], [6.0, 2.0]]));

        let com_vazio = [
            quadrado(4.0),
            vec![[1.0, 1.0], [1.0, 3.0], [3.0, 3.0], [3.0, 1.0]],
        ];
        let g = fora_da_regiao(&segs, &com_vazio, 0.002, tol::LINHA_NULA_VISTA);
        assert_eq!(g.len(), 3);
        assert!(perto_seg(g[0], [[-1.0, 2.0], [-0.002, 2.0]]));
        assert!(perto_seg(g[1], [[1.002, 2.0], [2.998, 2.0]]));
        assert!(perto_seg(g[2], [[4.002, 2.0], [6.0, 2.0]]));

        let borda = [[[0.0, 0.0], [4.0, 0.0]]];
        assert!(fora_da_regiao(&borda, &lados, 0.002, tol::LINHA_NULA_VISTA).is_empty());
    }

    #[test]
    fn fora_da_regiao_pelo_canto_usa_a_ponta_da_capsula() {
        // Segmento na diagonal, fora do canto (0, 0): só a cápsula do canto tira o trecho junto a ele.
        let lados = [quadrado(4.0)];
        let segs = [[[-1.0, -1.0], [-0.001, -0.001]]];
        let f = fora_da_regiao(&segs, &lados, 0.002, tol::LINHA_NULA_VISTA);
        assert_eq!(f.len(), 1);
        let s = 0.002 / std::f64::consts::SQRT_2;
        assert!(perto_seg(f[0], [[-1.0, -1.0], [-s, -s]]));
    }

    #[test]
    fn par_impar_com_vertice_na_altura_do_ponto() {
        let losango = [vec![[0.0, 2.0], [2.0, 0.0], [4.0, 2.0], [2.0, 4.0]]];
        assert!(dentro_par_impar(&losango, [1.0, 2.0]));
        assert!(!dentro_par_impar(&losango, [-1.0, 2.0]));
    }

    #[test]
    fn par_impar_convencao_da_borda() {
        // Convenção do protótipo (`a.y <= p.y`): a borda inferior conta como dentro, a superior como fora.
        let quadrado = [quadrado(4.0)];
        assert!(dentro_par_impar(&quadrado, [2.0, 0.0]));
        assert!(!dentro_par_impar(&quadrado, [2.0, 4.0]));
    }

    #[test]
    fn lacos_quadrado_dois_e_secao_aberta() {
        let quad = |x0: i64, y0: i64, s: i64| -> Vec<(Grade, Grade)> {
            let p = [(x0, y0), (x0 + s, y0), (x0 + s, y0 + s), (x0, y0 + s)];
            (0..4).map(|i| (p[i], p[(i + 1) % 4])).collect()
        };
        let um = lacos_orientados(&quad(0, 0, 4)).expect("fechado");
        assert_eq!(um.len(), 1);
        let mut dois = quad(0, 0, 4);
        dois.extend(quad(4, 4, 4));
        let l = lacos_orientados(&dois).expect("dois laços");
        assert_eq!(l.len(), 2);
        let mut falta = quad(0, 0, 4);
        falta.pop();
        assert_eq!(lacos_orientados(&falta), Err(ErroFormaVista::SecaoAberta));
    }

    /// M4: o mesmo quadrado anti-horário duas vezes na lista (8 segmentos, cada um repetido) devolve
    /// dois laços iguais. Segmento repetido vale tantas vezes quantas aparece: um só não pode bastar.
    #[test]
    fn lacos_segmento_repetido_vale_duas_vezes() {
        let quad = |x0: i64, y0: i64, s: i64| -> Vec<(Grade, Grade)> {
            let p = [(x0, y0), (x0 + s, y0), (x0 + s, y0 + s), (x0, y0 + s)];
            (0..4).map(|i| (p[i], p[(i + 1) % 4])).collect()
        };
        let mut repetido = quad(0, 0, 4);
        repetido.extend(quad(0, 0, 4));
        let l = lacos_orientados(&repetido).expect("dois laços iguais");
        assert_eq!(l.len(), 2, "laços: {l:?}");
        for laco in &l {
            assert_eq!(laco.len(), 4, "laço: {laco:?}");
            let mut ordenado = laco.clone();
            ordenado.sort();
            assert_eq!(ordenado, vec![(0, 0), (0, 4), (4, 0), (4, 4)]);
        }
    }

    #[test]
    fn area_do_laco_tem_sinal() {
        let anti = quadrado(4.0);
        let mut horario = anti.clone();
        horario.reverse();
        assert!((area_laco(&anti) - 16.0).abs() <= 1e-12);
        assert!((area_laco(&horario) + 16.0).abs() <= 1e-12);
    }

    /// K6b: as faixas de y dão o mesmo resultado que a versão simples, em 200 segmentos contra laços
    /// variados (gerador determinístico, sem dependência): polígonos de vários tamanhos e sentidos,
    /// e segmentos de todos os comprimentos.
    #[test]
    fn faixas_dao_o_mesmo_que_a_versao_simples() {
        let mut estado: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut sorteio = move || {
            estado = estado
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (estado >> 11) as f64 / (1u64 << 53) as f64
        };
        let mut lacos: Vec<Vec<P2>> = Vec::new();
        for k in 0..6 {
            let (cx, cy) = (sorteio() * 4.0 - 2.0, sorteio() * 4.0 - 2.0);
            let raio = 0.2 + sorteio() * 1.5;
            let n = 5 + k * 3;
            let mut l: Vec<P2> = Vec::new();
            for i in 0..n {
                let ang = std::f64::consts::TAU * i as f64 / n as f64;
                let r = raio * (0.6 + 0.4 * sorteio());
                l.push([cx + r * ang.cos(), cy + r * ang.sin()]);
            }
            if k % 2 == 1 {
                l.reverse();
            }
            lacos.push(l);
        }
        let mut segs: Vec<Seg> = Vec::new();
        for _ in 0..200 {
            let a = [sorteio() * 6.0 - 3.0, sorteio() * 6.0 - 3.0];
            let comprimento = sorteio() * 2.0;
            let ang = sorteio() * std::f64::consts::TAU;
            let b = [
                a[0] + comprimento * ang.cos(),
                a[1] + comprimento * ang.sin(),
            ];
            segs.push([a, b]);
        }
        let rapida = fora_da_regiao(&segs, &lacos, 0.01, 1e-9);
        let simples = fora_da_regiao_simples(&segs, &lacos, 0.01, 1e-9);
        assert_eq!(rapida, simples, "faixas de y e versão simples diferem");
        assert!(!simples.is_empty(), "o caso de teste não cortou nada");
    }
}

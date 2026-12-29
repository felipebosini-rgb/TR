//! Vista da peça (V4 e V5, e a montagem de `vista` do protótipo `forma_vista.py`).
//!
//! V4: arestas e triângulos recortados em `d·p >= plano`; o que cai dentro da seção, ou a até
//! `JUNTO_AO_CORTE_VISTA` do contorno dela, some. Corte não tem linhas ocultas. Visibilidade: cada
//! linha (com o afastamento de A5) é cortada pelos triângulos que estão na frente dela, e o trecho
//! coberto vai para as ocultas. Os candidatos vêm de uma grade de 256 faixas por eixo (diferença 1
//! do contrato 2): o filtro de caixa e de `zmin` do protótipo continua, em cada candidato.
//!
//! Coordenadas: o desenho sai em `(p·direita, p·cima)` com `p` já sem a origem de trabalho. O plano
//! do pedido é local (ver [`PecaForma::plano_local`]).

use civil_base::tol;

use super::ErroFormaVista;
use super::contorno::{Base, SegContorno, canto, contorno_aparente, lado_alto, simplificar};
use super::cumes::{cumes_das_arestas, cumes_do_desenho};
use super::peca::PecaForma;
use super::plano::{P2, Retas, Seg, cadeias, cmp_f, fora_da_regiao, sem_tocos, subtrair, uniao};
use super::referencial::Referencial;
use super::secao::{SecaoPeca, secao};
use super::superficie::{V3, cruz, escala, norma, produto, soma, sub, unitaria};

/// Pedido de uma vista: sentido do olhar, plano de corte (local, ao longo do olhar) e se as linhas
/// ocultas entram. O olhar não precisa vir unitário.
#[derive(Debug, Clone, PartialEq)]
pub struct PedidoDeVista {
    /// Sentido do olhar (qualquer módulo não nulo).
    pub olhar: [f64; 3],
    /// Plano de corte, local, ao longo do olhar (`None` para a vista sem corte).
    pub plano: Option<f64>,
    /// Se `false`, as linhas ocultas não são calculadas (ficam vazias).
    pub ocultas: bool,
}

/// Linha para as cotas (V5): pontas `a` e `b` no desenho e o lado alto: `+1` se o lado alto fica à
/// esquerda de `a -> b`, `-1` à direita, `0` sem degrau.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LinhaDaVista {
    /// Primeira ponta, no desenho (metros, sem a origem).
    pub a: [f64; 2],
    /// Segunda ponta.
    pub b: [f64; 2],
    /// Lado alto em relação a `a -> b`.
    pub alto: i8,
}

/// Cume da vista (A10): ponto em que uma linha curva é extrema no eixo `eixo` do papel. Só as cotas
/// usam; o desenho não muda.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CumeDaVista {
    /// Ponto do cume, em metros, no desenho (sem a origem).
    pub ponto: [f64; 2],
    /// Eixo do papel em que a linha é extrema: `0` horizontal, `1` vertical.
    pub eixo: u8,
    /// Sentido: `+1` se o lado alto está do lado de `+` do eixo, `-1` do lado de `-`, `0` sem lado.
    pub sentido: i8,
}

/// Região de concreto cortada: contorno de fora (anti-horário) e vazios dentro dele (horários).
#[derive(Debug, Clone, PartialEq)]
pub struct RegiaoCortada {
    /// Contorno de fora, anti-horário.
    pub fora: Vec<[f64; 2]>,
    /// Vazios dentro do contorno de fora, horários.
    pub vazios: Vec<Vec<[f64; 2]>>,
}

/// Resultado de uma vista. As coordenadas são no referencial local (`p − origem`), em metros: um
/// ponto `p` da peça sai em `((p − origem)·direita, (p − origem)·cima)`. `visiveis` e `ocultas` são
/// segmentos `[a, b]`; `linhas` é o que vai para as cotas; `regioes` e `area_m2` só existem com plano.
#[derive(Debug, Clone, PartialEq)]
pub struct VistaDaPeca {
    /// Direita do desenho, no espaço da peça (unitário).
    pub direita: [f64; 3],
    /// Cima do desenho (unitário).
    pub cima: [f64; 3],
    /// Sentido do olhar usado (unitário).
    pub olhar: [f64; 3],
    /// Linhas visíveis (ou o contorno de uma vista com corte), unidas por reta.
    pub visiveis: Vec<[[f64; 2]; 2]>,
    /// Linhas ocultas, sem as que estão sobre as visíveis.
    pub ocultas: Vec<[[f64; 2]; 2]>,
    /// As ocultas emendadas em linhas contínuas (G8).
    pub cadeias_ocultas: Vec<Vec<[f64; 2]>>,
    /// Linhas para as cotas (V5), com o lado alto.
    pub linhas: Vec<LinhaDaVista>,
    /// Cumes para as cotas (A10): só os que estão numa linha de `linhas`.
    pub cumes: Vec<CumeDaVista>,
    /// Maior flecha da peça, em metros (`flecha_maxima_m`): a folga das cotas é conta dela.
    pub flecha_m: f64,
    /// Regiões da seção (vazio sem plano).
    pub regioes: Vec<RegiaoCortada>,
    /// Área da seção, em metros quadrados (`None` sem plano).
    pub area_m2: Option<f64>,
}

/// Um triângulo da vista, já no espaço do desenho `(r, u, d)`, com a caixa e a conta do plano.
#[derive(Debug, Clone, Copy)]
struct TrianguloVista {
    v: [V3; 3],
    lo: [f64; 2],
    hi: [f64; 2],
    zmin: f64,
    gx: f64,
    gy: f64,
    /// Triângulo de perfil (quase paralelo ao olhar): fica de fora da segunda passada de cobertura.
    perfil: bool,
}

/// Parâmetros de uma passada de cobertura (V6): fundo e folga do teste, e se os triângulos de perfil
/// saem (segunda passada, com a linha deslocada).
#[derive(Clone, Copy)]
struct Passada {
    fundo: f64,
    folga: f64,
    sem_perfil: bool,
}

/// Número de faixas da grade de candidatos, por eixo.
const FAIXAS: usize = 256;

/// Elemento `k` (0 ou 1) de um par.
fn eixo2<T: Copy>(v: [T; 2], k: usize) -> T {
    let [a, b] = v;
    if k == 0 { a } else { b }
}

/// Faixa de `v` numa grade de `FAIXAS` faixas entre `minimo` e `minimo + vao`, com as bordas
/// presas nas faixas de fora (a função é crescente, então o alargamento não muda o resultado).
fn faixa_de(v: f64, minimo: f64, vao: f64) -> usize {
    if vao.is_nan() || vao <= 0.0 {
        return 0;
    }
    let f = ((v - minimo) / vao * FAIXAS as f64).floor();
    if f.is_nan() {
        0
    } else {
        (f.max(0.0) as usize).min(FAIXAS - 1)
    }
}

/// Grade de candidatos: para cada eixo, as faixas com os triângulos que as tocam.
struct Grade {
    minimo: [f64; 2],
    vao: [f64; 2],
    faixas: Vec<Vec<Vec<usize>>>,
}

impl Grade {
    /// Monta a grade dos triângulos (cada um entra nas faixas que a sua caixa, alargada, toca).
    fn nova(tris: &[TrianguloVista]) -> Self {
        let minimo = [
            tris.iter()
                .map(|t| eixo2(t.lo, 0))
                .fold(f64::INFINITY, f64::min),
            tris.iter()
                .map(|t| eixo2(t.lo, 1))
                .fold(f64::INFINITY, f64::min),
        ];
        let maximo = [
            tris.iter()
                .map(|t| eixo2(t.hi, 0))
                .fold(f64::NEG_INFINITY, f64::max),
            tris.iter()
                .map(|t| eixo2(t.hi, 1))
                .fold(f64::NEG_INFINITY, f64::max),
        ];
        let vao = [
            eixo2(maximo, 0) - eixo2(minimo, 0),
            eixo2(maximo, 1) - eixo2(minimo, 1),
        ];
        let mut faixas: Vec<Vec<Vec<usize>>> = vec![vec![Vec::new(); FAIXAS]; 2];
        for (c, t) in tris.iter().enumerate() {
            for k in 0..2 {
                let f0 = faixa_de(
                    eixo2(t.lo, k) - tol::JUNTA_VISTA,
                    eixo2(minimo, k),
                    eixo2(vao, k),
                );
                let f1 = faixa_de(
                    eixo2(t.hi, k) + tol::JUNTA_VISTA,
                    eixo2(minimo, k),
                    eixo2(vao, k),
                );
                if let Some(eixo) = faixas.get_mut(k) {
                    for f in f0..=f1 {
                        if let Some(lista) = eixo.get_mut(f) {
                            lista.push(c);
                        }
                    }
                }
            }
        }
        Self {
            minimo,
            vao,
            faixas,
        }
    }

    /// Candidatos de um segmento de caixa `[smin, smax]` (já alargada pela cobertura): as faixas do
    /// eixo com menos triângulos somados. Sem repetição (cada consulta tem a sua marca em `marcas`);
    /// a ordem não importa, porque os intervalos são ordenados depois (K6a, `marcas.patch`).
    fn candidatos(&self, smin: [f64; 2], smax: [f64; 2], marcas: &mut Marcas) -> Vec<usize> {
        let marca = marcas.proxima();
        let mut escolhido: Option<(usize, usize, usize, usize)> = None;
        for k in 0..2 {
            let f0 = faixa_de(eixo2(smin, k), eixo2(self.minimo, k), eixo2(self.vao, k));
            let f1 = faixa_de(eixo2(smax, k), eixo2(self.minimo, k), eixo2(self.vao, k));
            let eixo = self.faixas.get(k);
            let custo: usize = (f0..=f1)
                .map(|f| eixo.and_then(|e| e.get(f)).map_or(0, Vec::len))
                .sum();
            let melhor = match escolhido {
                None => true,
                Some((c, _, _, _)) => custo < c,
            };
            if melhor {
                escolhido = Some((custo, k, f0, f1));
            }
        }
        let Some((_, k, f0, f1)) = escolhido else {
            return Vec::new();
        };
        let mut out: Vec<usize> = Vec::new();
        if let Some(eixo) = self.faixas.get(k) {
            for f in f0..=f1 {
                if let Some(lista) = eixo.get(f) {
                    for &c in lista {
                        if let Some(m) = marcas.visto.get_mut(c)
                            && *m != marca
                        {
                            *m = marca;
                            out.push(c);
                        }
                    }
                }
            }
        }
        out
    }
}

/// Marcas de triângulos já vistos numa consulta da grade: uma marca nova por consulta, em vez de
/// ordenar e tirar repetidos (K6a).
struct Marcas {
    visto: Vec<usize>,
    ultima: usize,
}

impl Marcas {
    fn nova(triangulos: usize) -> Self {
        Self {
            visto: vec![0; triangulos],
            ultima: 0,
        }
    }

    fn proxima(&mut self) -> usize {
        self.ultima += 1;
        self.ultima
    }
}

/// Corta o intervalo `[t0, t1]` pela condição linear `f(t) >= 0` (a parte que fica): `f0` e `f1` são
/// os valores nas pontas. Parte da conta do protótipo `corta`.
fn corta(t0: &mut f64, t1: &mut f64, f0: f64, f1: f64) {
    let df = f1 - f0;
    let z = df.abs() < tol::NULO_VISTA;
    let t = -f0 / df;
    if !z && df > 0.0 {
        *t0 = t0.max(t);
    }
    if !z && df < 0.0 {
        *t1 = t1.min(t);
    }
    if z && f0 < 0.0 {
        *t1 = -1.0;
    }
}

/// Intervalo de `t` em que a linha `a -> b` (no espaço do desenho) fica coberta pelo triângulo: a
/// folga é tirada na largura, e o fundo na profundidade (V6).
fn intervalo(tv: &TrianguloVista, a: V3, b: V3, passada: Passada) -> (f64, f64) {
    let eps = passada.folga;
    let mut t0 = 0.0_f64;
    let mut t1 = 1.0_f64;
    let [p0, p1, p2] = tv.v;
    for (p, q) in [(p0, p1), (p1, p2), (p2, p0)] {
        let ex = q[0] - p[0];
        let ey = q[1] - p[1];
        let c = ex.hypot(ey);
        let f = |w: V3| (ex * (w[1] - p[1]) - ey * (w[0] - p[0])) / c - eps;
        corta(&mut t0, &mut t1, f(a), f(b));
    }
    let zt = |w: V3| tv.v[0][2] + tv.gx * (w[0] - tv.v[0][0]) + tv.gy * (w[1] - tv.v[0][1]);
    corta(
        &mut t0,
        &mut t1,
        a[2] - zt(a) - passada.fundo,
        b[2] - zt(b) - passada.fundo,
    );
    (t0, t1)
}

/// Une intervalos que se tocam, a menos da junta de `JUNTA_COBERTURA_VISTA` (em metros sobre `l`).
fn une(mut iv: Vec<(f64, f64)>, l: f64) -> Vec<(f64, f64)> {
    iv.sort_by(|x, y| cmp_f(x.0, y.0).then(cmp_f(x.1, y.1)));
    let junta = tol::JUNTA_COBERTURA_VISTA;
    let mut m: Vec<(f64, f64)> = Vec::new();
    for (x, y) in iv {
        if let Some(ult) = m.last_mut()
            && x <= ult.1 + junta / l
        {
            ult.1 = ult.1.max(y);
            continue;
        }
        m.push((x, y));
    }
    m
}

/// Intervalos de `t` em que a linha `a -> b` fica coberta por algum triângulo, unidos (V6). Os
/// candidatos vêm da grade pela caixa alargada de `JUNTA_VISTA`, que cobre as duas passadas.
fn cobre(
    grade: &Grade,
    tris: &[TrianguloVista],
    a: V3,
    b: V3,
    passada: Passada,
    l: f64,
    marcas: &mut Marcas,
) -> Vec<(f64, f64)> {
    let alarga = tol::JUNTA_VISTA;
    let smin = [a[0].min(b[0]) - alarga, a[1].min(b[1]) - alarga];
    let smax = [a[0].max(b[0]) + alarga, a[1].max(b[1]) + alarga];
    let zlim = a[2].max(b[2]) - tol::LINHA_TESTE_VISTA;
    let mut iv: Vec<(f64, f64)> = Vec::new();
    for c in grade.candidatos(smin, smax, marcas) {
        let Some(tv) = tris.get(c) else {
            continue;
        };
        if passada.sem_perfil && tv.perfil {
            continue;
        }
        // Filtro do protótipo: caixa (alargada) e zmin.
        let passa = tv.lo[0] <= smax[0]
            && tv.lo[1] <= smax[1]
            && tv.hi[0] >= smin[0]
            && tv.hi[1] >= smin[1]
            && tv.zmin < zlim;
        if !passa {
            continue;
        }
        let (t0, t1) = intervalo(tv, a, b, passada);
        if t1 - t0 > tol::TRECHO_COBERTO_VISTA {
            iv.push((t0, t1));
        }
    }
    une(iv, l)
}

/// Recorte de um triângulo pelo plano `z >= plano` (V4): mantém ou tira o triângulo, ou devolve o
/// polígono cortado em leque de triângulos.
fn recorta(t: [V3; 3], plano: f64, saida: &mut Vec<[V3; 3]>) {
    let hs = [t[0][2] - plano, t[1][2] - plano, t[2][2] - plano];
    if hs.iter().all(|&h| h >= -tol::RECORTE_VISTA) {
        saida.push(t);
        return;
    }
    if hs.iter().all(|&h| h <= tol::RECORTE_VISTA) {
        return;
    }
    let mut qq: Vec<V3> = Vec::new();
    for i in 0..3 {
        let ia = (i + 2) % 3;
        let a = canto(t, ia);
        let b = canto(t, i);
        let x = canto(hs, ia);
        let y = canto(hs, i);
        if x * y < 0.0 {
            qq.push(soma(a, escala(sub(b, a), x / (x - y))));
        }
        if y >= 0.0 {
            qq.push(b);
        }
    }
    if let Some(&p0) = qq.first() {
        for i in 1..qq.len().saturating_sub(1) {
            if let (Some(&pi), Some(&pj)) = (qq.get(i), qq.get(i + 1)) {
                saida.push([p0, pi, pj]);
            }
        }
    }
}

/// Corte de um segmento pelo plano `d·p >= c` (`corta_seg` do protótipo). `None` se fica do lado de cá.
fn corta_seg(a: V3, b: V3, d: V3, c: f64) -> Option<(V3, V3)> {
    let x = produto(a, d) - c;
    let y = produto(b, d) - c;
    if x < 0.0 && y < 0.0 {
        return None;
    }
    if x >= 0.0 && y >= 0.0 {
        return Some((a, b));
    }
    let m = soma(a, escala(sub(b, a), x / (x - y)));
    if x < 0.0 { Some((m, b)) } else { Some((a, m)) }
}

/// Sistema de olhar da vista (V1): `direita = d × cima`, com `cima = e1` na vertical e Z no resto.
fn base_do_olhar(d: V3, referencial: &Referencial) -> Result<Base, ErroFormaVista> {
    let [_, _, dz] = d;
    let up = if dz.abs() > 0.99 {
        referencial.e1
    } else {
        [0.0, 0.0, 1.0]
    };
    let r0 = cruz(d, up);
    let nr0 = norma(r0);
    if nr0.is_nan() || nr0 <= tol::NULO_VISTA {
        return Err(ErroFormaVista::OlharInvalido);
    }
    let r = unitaria(r0);
    let u = cruz(r, d);
    Ok(Base { r, u, d })
}

/// Olhar unitário, ou `OlharInvalido` se o vetor não é finito ou é nulo (módulo < `SUPERFICIE_NULA`).
fn olhar_unitario(olhar: [f64; 3]) -> Result<V3, ErroFormaVista> {
    if !olhar.iter().all(|c| c.is_finite()) {
        return Err(ErroFormaVista::OlharInvalido);
    }
    let m = norma(olhar);
    if m.is_nan() || m < tol::SUPERFICIE_NULA {
        return Err(ErroFormaVista::OlharInvalido);
    }
    Ok(unitaria(olhar))
}

/// Posição de um lado alto na lista de linhas visíveis: `1`, `-1` e `0` vão para 0, 1 e 2, a mesma
/// ordem do dicionário do protótipo (`{1: [], -1: [], 0: []}`).
fn posicao_do_alto(alto: i8) -> usize {
    match alto {
        1 => 0,
        -1 => 1,
        _ => 2,
    }
}

impl PecaForma {
    /// Plano local (`plano − (olhar unitário)·origem`) de um plano dado no espaço do arquivo. O plano
    /// que a vista recebe é sempre local.
    pub fn plano_local(&self, olhar: [f64; 3], plano: f64) -> Result<f64, ErroFormaVista> {
        let d = olhar_unitario(olhar)?;
        if !plano.is_finite() {
            return Err(ErroFormaVista::OlharInvalido);
        }
        Ok(plano - produto(d, self.origem()))
    }

    /// Vista da peça (V4 e V5): linhas visíveis e ocultas, cadeias ocultas, linhas para as cotas e,
    /// com plano, a seção (regiões e área).
    pub fn vista(
        &self,
        referencial: &Referencial,
        pedido: &PedidoDeVista,
    ) -> Result<VistaDaPeca, ErroFormaVista> {
        let d = olhar_unitario(pedido.olhar)?;
        if let Some(pl) = pedido.plano
            && !pl.is_finite()
        {
            return Err(ErroFormaVista::OlharInvalido);
        }
        let base = base_do_olhar(d, referencial)?;
        let Base { r, u, d } = base;
        let contorno = contorno_aparente(self, base);

        // Linhas: as arestas vivas (com os pontos de quebra A6) e o contorno aparente (A3 a A7).
        let mut segs: Vec<SegContorno> = Vec::new();
        for ar in self.arestas.iter().filter(|a| a.viva) {
            let (va, vb) = ar.chave;
            let mut meio = contorno.quebra.get(&ar.chave).cloned().unwrap_or_default();
            meio.sort_by(|x, y| cmp_f(x.0, y.0));
            let mut pts: Vec<(f64, V3)> = vec![(0.0, ponto(self, va))];
            pts.extend(meio);
            pts.push((1.0, ponto(self, vb)));
            for pares in pts.windows(2) {
                if let [(w0, x), (w1, y)] = pares {
                    let alto = lado_alto(self, *x, *y, &ar.entradas, base, (w0 + w1) / 2.0);
                    segs.push(SegContorno {
                        a: *x,
                        b: *y,
                        alto,
                        afastamento: [0.0; 3],
                    });
                }
            }
        }
        segs.extend(contorno.segs.iter().copied());

        let sec: Option<SecaoPeca> = match pedido.plano {
            Some(pl) => Some(secao(self, base, pl)?),
            None => None,
        };
        if let Some(pl) = pedido.plano {
            segs = segs
                .into_iter()
                .filter_map(|s| {
                    corta_seg(s.a, s.b, d, pl).map(|(a2, b2)| SegContorno {
                        a: a2,
                        b: b2,
                        alto: s.alto,
                        afastamento: s.afastamento,
                    })
                })
                .collect();
        }

        // Triângulos no espaço do desenho, recortados pelo plano (V4) e com área de projeção não nula.
        let mut recortados: Vec<[V3; 3]> = Vec::with_capacity(self.triangulos.len());
        for tr in &self.triangulos {
            let [i0, i1, i2] = *tr;
            let proj = |i: usize| {
                let p = ponto(self, i);
                [produto(p, r), produto(p, u), produto(p, d)]
            };
            let t = [proj(i0), proj(i1), proj(i2)];
            match pedido.plano {
                Some(pl) => recorta(t, pl, &mut recortados),
                None => recortados.push(t),
            }
        }
        let mut tris: Vec<TrianguloVista> = Vec::with_capacity(recortados.len());
        for t in recortados {
            let e1 = sub(t[1], t[0]);
            let e2 = sub(t[2], t[0]);
            let ar = e1[0] * e2[1] - e1[1] * e2[0];
            let aar = ar.abs();
            if aar.is_nan() || aar <= tol::AREA_PROJETADA_VISTA {
                continue;
            }
            let perfil = aar < tol::PERFIL_JUNTA_VISTA * norma(cruz(e1, e2));
            let t = if ar < 0.0 { [t[0], t[2], t[1]] } else { t };
            let e1 = sub(t[1], t[0]);
            let e2 = sub(t[2], t[0]);
            let ar = (e1[0] * e2[1] - e1[1] * e2[0]).abs();
            let gx = (e1[2] * e2[1] - e2[2] * e1[1]) / ar;
            let gy = (e2[2] * e1[0] - e1[2] * e2[0]) / ar;
            let lo = [
                t[0][0].min(t[1][0]).min(t[2][0]),
                t[0][1].min(t[1][1]).min(t[2][1]),
            ];
            let hi = [
                t[0][0].max(t[1][0]).max(t[2][0]),
                t[0][1].max(t[1][1]).max(t[2][1]),
            ];
            let zmin = t[0][2].min(t[1][2]).min(t[2][2]);
            tris.push(TrianguloVista {
                v: t,
                lo,
                hi,
                zmin,
                gx,
                gy,
                perfil,
            });
        }
        let grade = Grade::nova(&tris);
        let eps = tol::COBERTURA_VISTA;
        let junta = tol::JUNTA_COBERTURA_VISTA;

        // Visibilidade: cada linha, já afastada (A5), é cortada pelos triângulos que a cobrem.
        let mut vis: [Vec<Seg>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        let mut ocu: Vec<Seg> = Vec::new();
        let mut marcas = Marcas::nova(tris.len());
        for s in &segs {
            let o = [produto(s.a, r), produto(s.a, u)];
            let dx = produto(s.b, r) - o[0];
            let dy = produto(s.b, u) - o[1];
            let l = dx.hypot(dy);
            if l < tol::LINHA_TESTE_VISTA {
                continue;
            }
            let a2 = soma(s.a, s.afastamento);
            let b2 = soma(s.b, s.afastamento);
            let av = [produto(a2, r), produto(a2, u), produto(a2, d)];
            let bv = [produto(b2, r), produto(b2, u), produto(b2, d)];
            // V6, primeira passada: na própria linha, com folga e fundo de COBERTURA_VISTA.
            let primeira = Passada {
                fundo: tol::COBERTURA_VISTA,
                folga: eps,
                sem_perfil: false,
            };
            let mut m = cobre(&grade, &tris, av, bv, primeira, l, &mut marcas);
            let coberta: f64 = m.iter().map(|(x, y)| y - x).sum();
            if coberta < 1.0 - tol::COBERTA_INTEIRA_VISTA {
                // V6, segunda passada, só se sobrou trecho visível: a linha deslocada JUNTA_VISTA
                // para cada lado do papel, sem os triângulos de perfil e com fundo de 1 mm. A
                // interseção do que cobrem os dois lados entra na união (fecha a fresta da emenda).
                let n2 = [-dy / l * tol::JUNTA_VISTA, dx / l * tol::JUNTA_VISTA, 0.0];
                let desloca =
                    |p: V3, sinal: f64| [p[0] + sinal * n2[0], p[1] + sinal * n2[1], p[2]];
                let segunda = Passada {
                    fundo: tol::FUNDO_JUNTA_VISTA,
                    folga: 0.0,
                    sem_perfil: true,
                };
                let esq = cobre(
                    &grade,
                    &tris,
                    desloca(av, 1.0),
                    desloca(bv, 1.0),
                    segunda,
                    l,
                    &mut marcas,
                );
                let dir = if esq.is_empty() {
                    Vec::new()
                } else {
                    cobre(
                        &grade,
                        &tris,
                        desloca(av, -1.0),
                        desloca(bv, -1.0),
                        segunda,
                        l,
                        &mut marcas,
                    )
                };
                let mut uniao_de = m.clone();
                for &(x, y) in &esq {
                    for &(z, w) in &dir {
                        if w.min(y) - z.max(x) > tol::TRECHO_COBERTO_VISTA {
                            uniao_de.push((x.max(z), y.min(w)));
                        }
                    }
                }
                m = une(uniao_de, l);
            }
            let pt = |t: f64| -> [f64; 2] { [o[0] + dx * t, o[1] + dy * t] };
            let folga_do_trecho = junta.min(l / 2.0);
            let pos = posicao_do_alto(s.alto);
            let mut c = 0.0_f64;
            for (x, y) in m {
                if (x - c) * l > folga_do_trecho
                    && let Some(lista) = vis.get_mut(pos)
                {
                    lista.push([pt(c), pt(x)]);
                }
                ocu.push([pt(x), pt(y)]);
                c = y;
            }
            if (1.0 - c) * l > folga_do_trecho
                && let Some(lista) = vis.get_mut(pos)
            {
                lista.push([pt(c), pt(1.0)]);
            }
        }

        // Com corte: o que está dentro da seção, ou junto dela, some; corte não tem ocultas.
        let lacos: Vec<Vec<P2>> = sec.as_ref().map(|s| s.lacos.clone()).unwrap_or_default();
        let exatos: Vec<Vec<P2>> = sec.as_ref().map(|s| s.exatos.clone()).unwrap_or_default();
        let candidatos: Vec<(P2, usize)> = sec
            .as_ref()
            .map(|s| s.candidatos.clone())
            .unwrap_or_default();
        if sec.is_some() {
            for v in vis.iter_mut() {
                let novo =
                    fora_da_regiao(v, &lacos, tol::JUNTO_AO_CORTE_VISTA, tol::LINHA_NULA_VISTA);
                *v = novo;
            }
            ocu.clear();
        }

        let z = tol::LINHA_NULA_VISTA;
        let flecha_m = self.flecha_maxima_m();
        let mut rs = Retas::new();
        for (lista, rotulo) in vis.iter().zip([1, -1, 0]) {
            rs.juntar(lista, rotulo, true);
        }
        // K5 (M4): os tocos (o que a união tinha e `sem_tocos` tirou) saem também de `mais` e `menos`,
        // para `linhas` levar só o que é desenhado, como o protótipo.
        let bruto = rs.resultado(&[1, -1, 0], &[], z);
        let todas = sem_tocos(&bruto, tol::LINHA_MINIMA_VISTA);
        let tocos = subtrair(&bruto, &todas, z);
        let mut mais = rs.resultado(&[1], &[-1], z);
        let mut menos = rs.resultado(&[-1], &[1], z);
        if !tocos.is_empty() {
            mais = subtrair(&mais, &tocos, z);
            menos = subtrair(&menos, &tocos, z);
        }
        let mut tirar = mais.clone();
        tirar.extend(menos.iter().copied());
        let zero = subtrair(&todas, &tirar, z);
        let mut linhas: Vec<LinhaDaVista> = Vec::new();
        for (lista, alto) in [(&mais, 1_i8), (&menos, -1), (&zero, 0)] {
            for [a, b] in lista.iter().copied() {
                linhas.push(LinhaDaVista { a, b, alto });
            }
        }
        // Contorno do corte, para as cotas (A8, A9): sai dos laços na superfície exata, começando no
        // primeiro ponto mais longe do meio da caixa do laço (`EMPATE_LACO_VISTA`). A folga é a do
        // RETO, e sobe para a maior flecha só se alguma face é aproximada.
        let aproximada = self.faces_aproximadas().iter().any(|&x| x);
        let folga = if aproximada {
            tol::RETO_CONTORNO_VISTA.max(flecha_m)
        } else {
            tol::RETO_CONTORNO_VISTA
        };
        for l in &exatos {
            let Some(k) = inicio_do_laco(l) else {
                continue;
            };
            let rot: Vec<P2> = l
                .iter()
                .skip(k)
                .chain(l.iter().take(k + 1))
                .copied()
                .collect();
            let pts3: Vec<V3> = rot.iter().map(|p| [p[0], p[1], 0.0]).collect();
            let mut fica = simplificar(&pts3, folga, tol::EMPATE_LACO_VISTA);
            fica.pop();
            let pontos: Vec<P2> = fica.iter().filter_map(|&i| rot.get(i).copied()).collect();
            let m = pontos.len();
            for i in 0..m {
                if let (Some(&a), Some(&b)) = (pontos.get((i + m - 1) % m), pontos.get(i))
                    && dist2(a, b) > 0.0
                {
                    linhas.push(LinhaDaVista { a, b, alto: 1 });
                }
            }
        }

        // Cumes (A10): das faces curvas da seção e das arestas vivas curvas, só os que estão numa
        // linha do desenho (com as linhas já completas).
        let mut candidatos_cume = candidatos;
        candidatos_cume.extend(cumes_das_arestas(self, &base, pedido.plano));
        let cumes = cumes_do_desenho(
            &candidatos_cume,
            &linhas,
            2.0 * flecha_m + tol::RETO_CONTORNO_VISTA + tol::CUME_REPETIDO_VISTA,
        );

        let ocultas: Vec<Seg> = if pedido.ocultas && !ocu.is_empty() {
            sem_tocos(
                &subtrair(&uniao(&ocu, z), &todas, z),
                tol::OCULTA_MINIMA_VISTA,
            )
        } else {
            Vec::new()
        };
        let cadeias_ocultas = cadeias(&ocultas);
        let (regioes, area_m2) = match sec {
            Some(s) => (
                s.regioes
                    .into_iter()
                    .map(|(fora, vazios)| RegiaoCortada { fora, vazios })
                    .collect(),
                Some(s.area),
            ),
            None => (Vec::new(), None),
        };
        Ok(VistaDaPeca {
            direita: r,
            cima: u,
            olhar: d,
            visiveis: todas,
            ocultas,
            cadeias_ocultas,
            linhas,
            cumes,
            flecha_m,
            regioes,
            area_m2,
        })
    }

    /// Planta de teto (M8 do protótipo): a vista para cima (`olhar` = (0, 0, 1)), espelhada em `x`
    /// para ficar na direção da planta. `direita` é a da planta (`−r`), `cima` é `u`. O sentido de
    /// cada linha fica, e o lado alto troca de sinal; cume do eixo horizontal troca de sentido.
    /// Sem corte. `ocultas` liga as linhas ocultas.
    pub fn planta_de_teto(
        &self,
        referencial: &Referencial,
        ocultas: bool,
    ) -> Result<VistaDaPeca, ErroFormaVista> {
        let pedido = PedidoDeVista {
            olhar: [0.0, 0.0, 1.0],
            plano: None,
            ocultas,
        };
        let mut v = self.vista(referencial, &pedido)?;
        let espelho = |p: [f64; 2]| -> [f64; 2] { [-p[0], p[1]] };
        v.direita = [-v.direita[0], -v.direita[1], -v.direita[2]];
        v.visiveis = v
            .visiveis
            .iter()
            .map(|s| [espelho(s[0]), espelho(s[1])])
            .collect();
        v.ocultas = v
            .ocultas
            .iter()
            .map(|s| [espelho(s[0]), espelho(s[1])])
            .collect();
        v.cadeias_ocultas = v
            .cadeias_ocultas
            .iter()
            .map(|c| c.iter().map(|p| espelho(*p)).collect())
            .collect();
        v.linhas = v
            .linhas
            .iter()
            .map(|l| LinhaDaVista {
                a: espelho(l.a),
                b: espelho(l.b),
                alto: -l.alto,
            })
            .collect();
        v.cumes = v
            .cumes
            .iter()
            .map(|c| CumeDaVista {
                ponto: espelho(c.ponto),
                eixo: c.eixo,
                sentido: if c.eixo == 0 { -c.sentido } else { c.sentido },
            })
            .collect();
        let lac =
            |l: &[[f64; 2]]| -> Vec<[f64; 2]> { l.iter().rev().map(|p| espelho(*p)).collect() };
        v.regioes = v
            .regioes
            .iter()
            .map(|reg| RegiaoCortada {
                fora: lac(&reg.fora),
                vazios: reg.vazios.iter().map(|z| lac(z)).collect(),
            })
            .collect();
        Ok(v)
    }
}

/// Distância entre dois pontos do papel, em metros.
fn dist2(a: P2, b: P2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Ponto em que o laço do corte começa (A8): o primeiro mais longe do meio da caixa do laço,
/// com empate de `EMPATE_LACO_VISTA`. Laço vazio não tem início.
fn inicio_do_laco(l: &[P2]) -> Option<usize> {
    let (mut x0, mut y0, mut x1, mut y1) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for p in l {
        x0 = x0.min(p[0]);
        y0 = y0.min(p[1]);
        x1 = x1.max(p[0]);
        y1 = y1.max(p[1]);
    }
    let (mx, my) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let dm: Vec<f64> = l.iter().map(|p| (p[0] - mx).hypot(p[1] - my)).collect();
    let dmax = dm.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    dm.iter().position(|&x| x >= dmax - tol::EMPATE_LACO_VISTA)
}

/// Ponto `i` da peça, em metros (sem a origem); índice inexistente vira a origem.
fn ponto(pc: &PecaForma, i: usize) -> V3 {
    pc.vertices.get(i).copied().unwrap_or([0.0; 3])
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Vértice exatamente em cima do plano (z = 0) fica do lado de cá e conta: o triângulo
    /// (0,0,-1), (1,0,0), (0,1,1) cortado em z >= 0 dá o triângulo (1,0,0), (0,0.5,0), (0,1,1),
    /// de área sqrt(1,5) / 2. Sem o vértice em cima, a parte sobrava em um quadrilátero errado.
    #[test]
    fn recorta_mantem_vertice_em_cima_do_plano() {
        let t = [[0.0, 0.0, -1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 1.0]];
        let mut saida: Vec<[V3; 3]> = Vec::new();
        recorta(t, 0.0, &mut saida);
        let area: f64 = saida
            .iter()
            .map(|tr| norma(cruz(sub(tr[1], tr[0]), sub(tr[2], tr[0]))) / 2.0)
            .sum();
        let esperado = 1.5_f64.sqrt() / 2.0;
        assert!(
            (area - esperado).abs() <= 1e-9,
            "área {area}, esperado {esperado}"
        );
    }

    /// Laço de 60 pontos (elipse com ondulação) em que a regra da caixa e a da média começam
    /// em vértices diferentes: a caixa escolhe o 27 (único dentro do empate) e a média, o 3.
    /// Pega a troca da regra de partida, que o dourado não pegou.
    #[test]
    fn laco_comeca_no_ponto_mais_longe_do_meio_da_caixa() {
        let l: Vec<P2> = vec![
            [1.044798, 0.0],
            [1.068959, 0.067411],
            [1.077571, 0.137427],
            [1.067757, 0.208161],
            [1.037843, 0.277246],
            [0.987653, 0.342133],
            [0.918577, 0.400431],
            [0.833392, 0.450234],
            [0.735884, 0.490369],
            [0.630322, 0.520539],
            [0.520876, 0.54131],
            [0.41108, 0.55398],
            [0.303429, 0.560315],
            [0.199175, 0.562226],
            [0.098347, 0.561424],
            [0.0, 0.559124],
            [-0.097368, 0.555836],
            [-0.195302, 0.551293],
            [-0.294873, 0.544516],
            [-0.396257, 0.534005],
            [-0.498477, 0.518032],
            [-0.599368, 0.494975],
            [-0.695769, 0.463638],
            [-0.783911, 0.423502],
            [-0.859935, 0.374868],
            [-0.920456, 0.318855],
            [-0.963068, 0.257271],
            [-0.986716, 0.192362],
            [-0.991848, 0.126494],
            [-0.980341, 0.061823],
            [-0.955202, 0.0],
            [-0.920085, -0.058023],
            [-0.878724, -0.112067],
            [-0.834356, -0.162659],
            [-0.789248, -0.210838],
            [-0.744398, -0.257867],
            [-0.699457, -0.304911],
            [-0.652898, -0.352723],
            [-0.602377, -0.401404],
            [-0.545248, -0.450282],
            [-0.479124, -0.49792],
            [-0.402394, -0.542274],
            [-0.314605, -0.580953],
            [-0.216649, -0.611551],
            [-0.11071, -0.632002],
            [-0.0, -0.640876],
            [0.111689, -0.63759],
            [0.220522, -0.622484],
            [0.323161, -0.596752],
            [0.417216, -0.562249],
            [0.501523, -0.521198],
            [0.576203, -0.475845],
            [0.642492, -0.428136],
            [0.702379, -0.379455],
            [0.758099, -0.330475],
            [0.811595, -0.281145],
            [0.864022, -0.230813],
            [0.915397, -0.178458],
            [0.964448, -0.123],
            [1.008703, -0.063611],
        ];
        assert_eq!(inicio_do_laco(&l), Some(27));
        // a regra da média, que o mutante usa, cairia em outro vértice
        let n = l.len() as f64;
        let mx = l.iter().map(|p| p[0]).sum::<f64>() / n;
        let my = l.iter().map(|p| p[1]).sum::<f64>() / n;
        let dm: Vec<f64> = l.iter().map(|p| (p[0] - mx).hypot(p[1] - my)).collect();
        let dmax = dm.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let pela_media = dm.iter().position(|&x| x >= dmax - tol::EMPATE_LACO_VISTA);
        assert_eq!(pela_media, Some(3));
    }
}

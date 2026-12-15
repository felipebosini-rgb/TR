//! Malha refeita da superfície colada (a cava): a sopa de triângulos de `colar` e de
//! `envoltoria_inferior` vira uma malha conforme por triangulação de Delaunay com restrições (CDT).
//!
//! # Por que refazer
//!
//! A sopa sai de recortes: vértices a micrômetros uns dos outros, junções em T e arestas que se
//! cruzam. A base (`add_tin_surface_from_triangles`, a mesma regra do LANDXMLIMPORT) recusa essa
//! malha com «boundary cannot be filled». A malha refeita passa na regra sem borda: pontos de mesma
//! planta proibidos, triângulo anti-horário com área2 acima de `tol::FORMA_TRIANGULO` vezes o maior
//! lado² e aresta dirigida única. NÃO confere o preenchimento da borda, que é o passo da base que
//! recusa (`tin_fill::fill`). Esse passo fica como risco residual: a base pode recusar a borda em
//! sopas degeneradas (componentes que se tocam num vértice, ilhas finas), com 0 casos nos dados
//! reais (80 cavas e C2).
//!
//! # Passos
//!
//! a. Âncora: o cálculo usa `p − âncora` (menor x e menor y da sopa), para não perder precisão em
//!    UTM; a saída soma a âncora de volta.
//! b. Solda: pontos a até `tol::SOLDA_PLANTA` em planta viram um. O representante é o de menor índice
//!    na ordem de chegada da sopa (na colagem, a escavação vem antes do terreno).
//! c. Faces: os cantos viram os representantes; descartam-se as faces com índice repetido ou
//!    degeneradas por `tol::FORMA_TRIANGULO`; orientam-se anti-horárias.
//! d. Quebras: toda aresta de toda face da sopa soldada é quebra. Não há teste de coplanaridade: a
//!    CDT só acrescenta arestas dentro dos triângulos da sopa, e não refaz regiões planas.
//! e. Partição: vértice soldado a até `tol::SOLDA_PLANTA` do interior de uma quebra a parte. Resolve
//!    junções em T e vértices a micrômetros de uma aresta. Com `SOLDA_PLANTA` (e não
//!    `COMPRIMENTO`), um vértice a 2e-7 m da reta não parte a quebra e não tira área (o g12).
//!    Degrau (só na envoltória, `degrau = true`, e só na 1ª rodada): se a aresta da quebra chegou na
//!    sopa antes do vértice (ordem da aresta menor que a do ponto), o vértice recebe a cota da quebra
//!    no parâmetro `t`. A aresta que chegou antes manda: na envoltória, a de menor cota entre as de
//!    entrada. Mudança de cota acima de `tol::COMPRIMENTO` conta em `AvisosMalha::degraus`. Na colagem
//!    (`degrau = false`) não há degrau: a escavação já impõe a cota da borda em `cotar`, e o degrau
//!    mudaria também vértices do terreno que não estão na escavação (C2: até 1,14 m).
//! f. CDT (spade): insere os pontos e as quebras como restrições. Vértice novo de cruzamento recebe
//!    a cota da sopa no ponto, e é encaixado na grade da soma da âncora, `(p + â) − â`, antes de entrar
//!    em `pts`: a ida e a volta são exatas em UTM, e a CDT da rodada seguinte vê a posição final
//!    (achado 1 da revisão Opus 2).
//! f2. Se a CDT criou vértice novo, as arestas de restrição da CDT viram as quebras e os passos b, e
//!    e f se repetem, até uma rodada sem vértice novo ou a [`RODADAS_MALHA`]-ésima.
//! g. Exterior: inundação a partir das faces internas vizinhas das arestas do fecho convexo que não
//!    são restrição, atravessando só arestas que não são restrição.
//! h. Dentro: face não exterior cujo centróide cai na sopa. Os componentes de faces nem exteriores
//!    nem dentro são furos: área total abaixo de `tol::AREA_FURO` entra; senão fica de fora.
//! i. Saída: os triângulos de dentro, na coordenada local de `origem`.
//!
//! A mesma sopa dá a mesma malha: todas as ordens vêm de índices, nunca da iteração de um mapa.

use std::collections::{BTreeSet, HashMap};
use std::panic::{AssertUnwindSafe, catch_unwind};

use civil_base::{
    Degeneracao, ErroCivil, Grandeza, Invalida, Origem, Ponto2, Ponto3, Retangulo, tol,
};
use spade::handles::FixedVertexHandle;
use spade::{ConstrainedDelaunayTriangulation, HasPosition, Point2, Triangulation};

use crate::grade::Grade;
use crate::tin::{Tin, dobro_area};

/// Rodadas máximas de solda, partição e CDT (passo f2). Nas 178 malhas do protótipo bastou uma; no
/// M2b e no M6 de teste, duas. A 2ª rodada é essencial na sopa do M11 (1075): com uma só, a saída
/// fica fora da regra da base sem borda (triângulo horário ou degenerado na mesma planta).
const RODADAS_MALHA: usize = 6;

/// O que a malha refeita fez com a sopa.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct AvisosMalha {
    /// Cantos da sopa que se fundiram num representante na solda inicial.
    pub soldados: usize,
    /// Faces descartadas por índice repetido ou por `tol::FORMA_TRIANGULO`, e triângulos de saída
    /// que a volta da âncora deixou horários ou finos demais (a conferência depois da soma).
    pub faces_degeneradas: usize,
    /// Arestas da sopa soldada, todas quebras, antes da partição (sem repetição).
    pub quebras: usize,
    /// Pontos inseridos em quebras pela partição (junções em T), somando as rodadas.
    pub quebras_partidas: usize,
    /// Pontos cuja cota mudou pelo degrau (a aresta que chegou antes na sopa manda) mais de
    /// `tol::COMPRIMENTO`. Só com `degrau` (a envoltória) e só na 1ª rodada.
    pub degraus: usize,
    /// Vértices novos de cruzamento criados pela CDT, somando as rodadas.
    pub vertices_de_cruzamento: usize,
    /// Furos fechados de área abaixo de `tol::AREA_FURO`, preenchidos.
    pub furos_fechados: usize,
    /// Furos mantidos (área de `tol::AREA_FURO` ou mais).
    pub furos_mantidos: usize,
    /// Cotas de vértice novo tomadas do vértice mais próximo da sopa (sem triângulo que o contenha).
    pub cotas_aproximadas: usize,
}

/// Vértice da CDT: só a posição em planta. A cota fica na lista de pontos de [`refazer_malha`].
#[derive(Clone, Copy)]
struct Vertice {
    p: Point2<f64>,
}

impl HasPosition for Vertice {
    type Scalar = f64;

    fn position(&self) -> Point2<f64> {
        self.p
    }
}

type Cdt = ConstrainedDelaunayTriangulation<Vertice>;

/// Sopa soldada: triângulos com os cantos nos representantes, e índice espacial para localizar um
/// ponto de planta.
struct Sopa {
    tris: Vec<[Ponto3; 3]>,
    grade: Grade,
}

impl Sopa {
    fn nova(tris: Vec<[Ponto3; 3]>) -> Result<Self, ErroCivil> {
        let limite =
            Retangulo::de_pontos(tris.iter().flatten().map(|p| p.xy())).ok_or_else(sem_faces)?;
        let grade = Grade::nova(&tris, &limite)?;
        Ok(Self { tris, grade })
    }

    /// Cota da sopa no ponto: a do triângulo que o contém com maior margem, com
    /// `tol::FOLGA_BARICENTRICA`. `None` se nenhum triângulo o contém.
    fn cota(&self, p: Ponto2) -> Option<f64> {
        let caixa = Retangulo::de_pontos([p])?;
        let mut melhor: Option<(f64, f64)> = None;
        for k in self.grade.candidatos_retangulo(&caixa) {
            let Some(t) = self.tris.get(k) else {
                continue;
            };
            let Some([l0, l1, l2]) = baricentricas(t, p) else {
                continue;
            };
            let margem = l0.min(l1).min(l2);
            if margem < -tol::FOLGA_BARICENTRICA {
                continue;
            }
            let [a, b, c] = *t;
            let z = l0 * a.z + l1 * b.z + l2 * c.z;
            if melhor.is_none_or(|(m, _)| margem > m) {
                melhor = Some((margem, z));
            }
        }
        melhor.map(|(_, z)| z)
    }

    /// Cota do vértice da sopa mais próximo de `p`.
    fn cota_mais_proxima(&self, p: Ponto2) -> Option<f64> {
        self.tris
            .iter()
            .flatten()
            .min_by(|a, b| a.xy().distancia(p).total_cmp(&b.xy().distancia(p)))
            .map(|v| v.z)
    }
}

fn nao_finito() -> ErroCivil {
    ErroCivil::EntradaInvalida(Invalida::NaoFinito(Grandeza::Comprimento))
}

fn sem_faces() -> ErroCivil {
    ErroCivil::Degenerada(Degeneracao::SuperficieVazia)
}

/// Índice que deveria existir e não existe: uma invariante interna quebrada.
fn indice_invalido() -> ErroCivil {
    ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(Grandeza::Comprimento))
}

fn ponto(pts: &[Ponto3], i: usize) -> Option<Ponto3> {
    pts.get(i).copied()
}

fn triangulo(faces_pts: &[Ponto3], f: &[usize; 3]) -> Option<[Ponto3; 3]> {
    let [i, j, k] = *f;
    Some([
        ponto(faces_pts, i)?,
        ponto(faces_pts, j)?,
        ponto(faces_pts, k)?,
    ])
}

/// Célula de lado `lado` da grade que contém o ponto de planta.
fn celula(p: Ponto2, lado: f64) -> (i64, i64) {
    ((p.x / lado).floor() as i64, (p.y / lado).floor() as i64)
}

fn ordenado(a: usize, b: usize) -> (usize, usize) {
    (a.min(b), a.max(b))
}

/// Arestas (a, b) de um triângulo de índices, em sentido anti-horário.
fn arestas(f: &[usize; 3]) -> [(usize, usize); 3] {
    let [i, j, k] = *f;
    [(i, j), (j, k), (k, i)]
}

fn dist2(p: Ponto3, q: Ponto3) -> f64 {
    let (dx, dy) = (q.x - p.x, q.y - p.y);
    dx * dx + dy * dy
}

/// Coordenadas baricêntricas de `p` no triângulo `t`. `None` se o triângulo for degenerado.
fn baricentricas(t: &[Ponto3; 3], p: Ponto2) -> Option<[f64; 3]> {
    let [a, b, c] = *t;
    let det = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    if det.is_nan() || det.abs() <= 0.0 {
        return None;
    }
    let l1 = ((p.x - a.x) * (c.y - a.y) - (p.y - a.y) * (c.x - a.x)) / det;
    let l2 = ((b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x)) / det;
    Some([1.0 - l1 - l2, l1, l2])
}

/// Raiz do conjunto de `i` no vetor de pais, com compressão de caminho. A raiz é o menor índice
/// do conjunto.
fn raiz(pai: &mut [usize], i: usize) -> usize {
    let mut r = i;
    while let Some(&p) = pai.get(r) {
        if p == r {
            break;
        }
        r = p;
    }
    let mut k = i;
    while k != r {
        let Some(&p) = pai.get(k) else {
            break;
        };
        if let Some(s) = pai.get_mut(k) {
            *s = r;
        }
        k = p;
    }
    r
}

/// Une os conjuntos de `i` e `j`; `true` se eram conjuntos diferentes.
fn unir(pai: &mut [usize], i: usize, j: usize) -> bool {
    let (ri, rj) = (raiz(pai, i), raiz(pai, j));
    if ri == rj {
        return false;
    }
    if let Some(s) = pai.get_mut(ri.max(rj)) {
        *s = ri.min(rj);
    }
    true
}

/// Solda (passo b): dentre os pontos de `ativos`, os que estão a até `tol::SOLDA_PLANTA` em planta
/// (por cadeia) viram um, com o representante de menor índice. Devolve o representante de cada
/// ponto de `pts` (identidade fora de `ativos`) e o número de uniões feitas.
fn soldar(pts: &[Ponto3], ativos: &[usize]) -> (Vec<usize>, usize) {
    let lado = tol::SOLDA_PLANTA;
    let mut pai: Vec<usize> = (0..pts.len()).collect();
    let mut grade: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for &i in ativos {
        if let Some(p) = ponto(pts, i) {
            grade.entry(celula(p.xy(), lado)).or_default().push(i);
        }
    }
    let mut unioes = 0;
    for &i in ativos {
        let Some(p) = ponto(pts, i) else {
            continue;
        };
        let (cx, cy) = celula(p.xy(), lado);
        for dx in -1..=1 {
            for dy in -1..=1 {
                let Some(lista) = grade.get(&(cx + dx, cy + dy)) else {
                    continue;
                };
                for &j in lista {
                    let Some(q) = ponto(pts, j) else {
                        continue;
                    };
                    if j > i
                        && p.xy().distancia(q.xy()) <= tol::SOLDA_PLANTA
                        && unir(&mut pai, i, j)
                    {
                        unioes += 1;
                    }
                }
            }
        }
    }
    let rep = (0..pts.len()).map(|i| raiz(&mut pai, i)).collect();
    (rep, unioes)
}

/// Faces (passo c) a partir dos representantes de cada canto: `rep[3t + k]` é o representante do
/// canto `k` do triângulo `t`. Descarta faces com índice repetido ou degeneradas.
fn faces_da_sopa(pts: &[Ponto3], rep: &[usize], avisos: &mut AvisosMalha) -> Vec<[usize; 3]> {
    let mut faces = Vec::with_capacity(rep.len() / 3);
    for trio in rep.chunks_exact(3) {
        let &[i, j, k] = trio else {
            continue;
        };
        if i == j || j == k || i == k {
            avisos.faces_degeneradas += 1;
            continue;
        }
        let Some([a, b, c]) = triangulo(pts, &[i, j, k]) else {
            continue;
        };
        let maior2 = dist2(a, b).max(dist2(b, c)).max(dist2(c, a));
        let dobro = dobro_area(a.xy(), b.xy(), c.xy());
        if dobro.abs() <= tol::FORMA_TRIANGULO * maior2 {
            avisos.faces_degeneradas += 1;
            continue;
        }
        faces.push(if dobro < 0.0 { [i, k, j] } else { [i, j, k] });
    }
    faces
}

/// Quebras (passo d), como pares ordenados sem repetição: todas as arestas das faces. Não há teste
/// de coplanaridade: a aresta entre duas faces coplanares também vira restrição, e a CDT só cria
/// arestas dentro dos triângulos da sopa.
fn quebras_da_sopa(faces: &[[usize; 3]]) -> Vec<(usize, usize)> {
    faces
        .iter()
        .flat_map(arestas)
        .map(|(a, b)| ordenado(a, b))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// Ordem de cada ponto e de cada aresta não orientada na sopa: a da primeira face que os usa
/// (passo c). Só a 1ª rodada da partição a usa, para o degrau.
struct Ordens {
    pontos: HashMap<usize, usize>,
    arestas: HashMap<(usize, usize), usize>,
}

fn ordens_da_sopa(faces: &[[usize; 3]]) -> Ordens {
    let mut pontos = HashMap::new();
    let mut aresta_ordem = HashMap::new();
    for (k, f) in faces.iter().enumerate() {
        for &i in f {
            pontos.entry(i).or_insert(k);
        }
        for (a, b) in arestas(f) {
            aresta_ordem.entry(ordenado(a, b)).or_insert(k);
        }
    }
    Ordens {
        pontos,
        arestas: aresta_ordem,
    }
}

/// Partição (passo e): cada quebra (a, b) é cortada nos vértices `vivos` a até `tol::SOLDA_PLANTA`
/// da reta ab, com parâmetro em (0, 1), ordenados por parâmetro. Devolve as quebras finais (pares
/// ordenados sem repetição) e o número de pontos inseridos. A célula da grade é a média dos lados
/// das quebras, com piso `tol::COMPRIMENTO` (a grade só acha candidatos; o corte é por
/// `SOLDA_PLANTA`).
///
/// Com `ordens` (1ª rodada), o degrau: se a aresta da quebra tem ordem menor que a do ponto cortado,
/// o ponto recebe a cota da quebra em `t`, e a mudança acima de `tol::COMPRIMENTO` é contada.
fn particao(
    pts: &mut [Ponto3],
    vivos: &[usize],
    quebras: &[(usize, usize)],
    ordens: Option<&Ordens>,
    avisos: &mut AvisosMalha,
) -> (Vec<(usize, usize)>, usize) {
    let comprimentos: Vec<f64> = quebras
        .iter()
        .filter_map(|&(a, b)| Some(ponto(pts, a)?.xy().distancia(ponto(pts, b)?.xy())))
        .collect();
    let media = comprimentos.iter().sum::<f64>() / comprimentos.len().max(1) as f64;
    let lado = media.max(tol::COMPRIMENTO);
    let mut grade: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for &v in vivos {
        if let Some(p) = ponto(pts, v) {
            grade.entry(celula(p.xy(), lado)).or_default().push(v);
        }
    }
    let mut finais = BTreeSet::new();
    let mut inseridos = 0;
    for &(a, b) in quebras {
        let (Some(pa), Some(pb)) = (ponto(pts, a), ponto(pts, b)) else {
            continue;
        };
        let (ex, ey) = (pb.x - pa.x, pb.y - pa.y);
        let l2 = ex * ex + ey * ey;
        let comp = l2.sqrt();
        if comp.is_nan() || comp <= 0.0 {
            finais.insert(ordenado(a, b));
            continue;
        }
        // Candidatos: amostras a cada meia célula da reta (espaçamento abaixo de `lado / 2`), cada uma
        // com a vizinhança 3 × 3 de células. Basta 3 × 3: um vértice a até `SOLDA_PLANTA` da reta
        // fica a menos de `lado / 4 + 1e-7` de uma amostra, e `lado ≥ tol::COMPRIMENTO = 1e-4`, logo
        // a menos de um lado em cada eixo, ou seja numa célula vizinha da amostra. Cada célula entra
        // uma só vez na mesma quebra (ordenar e tirar repetidas), e o corte por `SOLDA_PLANTA` é o
        // mesmo de antes: a malha sai igual à da vizinhança 5 × 5.
        let passos = (comp / (lado / 2.0)).ceil() as usize + 1;
        let mut visitadas: Vec<(i64, i64)> = Vec::with_capacity((passos + 1) * 9);
        for s in 0..=passos {
            let f = s as f64 / passos as f64;
            let (cx, cy) = celula(Ponto2::novo(pa.x + ex * f, pa.y + ey * f), lado);
            for dx in -1..=1 {
                for dy in -1..=1 {
                    visitadas.push((cx + dx, cy + dy));
                }
            }
        }
        visitadas.sort_unstable();
        visitadas.dedup();
        let mut candidatos: Vec<usize> = Vec::new();
        for chave in &visitadas {
            if let Some(lista) = grade.get(chave) {
                candidatos.extend_from_slice(lista);
            }
        }
        candidatos.sort_unstable();
        candidatos.dedup();
        let mut achados: Vec<(f64, usize)> = Vec::new();
        for k in candidatos {
            if k == a || k == b {
                continue;
            }
            let Some(pk) = ponto(pts, k) else {
                continue;
            };
            let (wx, wy) = (pk.x - pa.x, pk.y - pa.y);
            let t = (wx * ex + wy * ey) / l2;
            let distancia = (ex * wy - ey * wx).abs() / comp;
            if distancia <= tol::SOLDA_PLANTA && t > 0.0 && t < 1.0 {
                achados.push((t, k));
            }
        }
        achados.sort_by(|p, q| p.0.total_cmp(&q.0).then(p.1.cmp(&q.1)));
        inseridos += achados.len();
        if let Some(ord) = ordens
            && let Some(&ordem_aresta) = ord.arestas.get(&ordenado(a, b))
        {
            for &(t, k) in &achados {
                let Some(&ordem_ponto) = ord.pontos.get(&k) else {
                    continue;
                };
                if ordem_aresta < ordem_ponto {
                    let z = pa.z + t * (pb.z - pa.z);
                    if let Some(p) = pts.get_mut(k) {
                        if !tol::igual_comprimento(p.z, z) {
                            avisos.degraus += 1;
                        }
                        p.z = z;
                    }
                }
            }
        }
        let mut anterior = a;
        for (_, k) in achados {
            finais.insert(ordenado(anterior, k));
            anterior = k;
        }
        finais.insert(ordenado(anterior, b));
    }
    (finais.into_iter().collect(), inseridos)
}

/// CDT (passo f): insere os vértices `vivos` e as restrições `finais`. Devolve a CDT e o índice de
/// `pts` de cada vértice, pelo handle.
fn construir_cdt(
    pts: &[Ponto3],
    vivos: &[usize],
    finais: &[(usize, usize)],
) -> Result<(Cdt, HashMap<FixedVertexHandle, usize>), ErroCivil> {
    let mut cdt: Cdt = ConstrainedDelaunayTriangulation::new();
    let mut handles: HashMap<usize, FixedVertexHandle> = HashMap::new();
    for &v in vivos {
        let p = ponto(pts, v).ok_or_else(indice_invalido)?;
        let vh = cdt
            .insert(Vertice {
                p: Point2::new(p.x, p.y),
            })
            .map_err(|_| nao_finito())?;
        handles.insert(v, vh);
    }
    for &(a, b) in finais {
        let (Some(&ha), Some(&hb)) = (handles.get(&a), handles.get(&b)) else {
            return Err(indice_invalido());
        };
        cdt.add_constraint_and_split(ha, hb, |p| Vertice { p });
    }
    let hinv = handles.into_iter().map(|(v, vh)| (vh, v)).collect();
    Ok((cdt, hinv))
}

/// Arestas de restrição da CDT, como pares ordenados de índices de `pts`, sem repetição.
fn restricoes(cdt: &Cdt, hinv: &HashMap<FixedVertexHandle, usize>) -> Vec<(usize, usize)> {
    let conjunto: BTreeSet<(usize, usize)> = cdt
        .undirected_edges()
        .filter(|e| cdt.is_constraint_edge(e.fix()))
        .filter_map(|e| {
            let [a, b] = e.vertices();
            Some(ordenado(*hinv.get(&a.fix())?, *hinv.get(&b.fix())?))
        })
        .collect();
    conjunto.into_iter().collect()
}

/// Cota de um vértice novo de cruzamento: a da sopa no ponto; se nenhum triângulo o contém, a do
/// vértice da sopa mais próximo (contado em `cotas_aproximadas`).
fn cota_da_sopa(sopa: &Sopa, p: Ponto2, avisos: &mut AvisosMalha) -> f64 {
    match sopa.cota(p) {
        Some(z) => z,
        None => {
            avisos.cotas_aproximadas += 1;
            sopa.cota_mais_proxima(p).unwrap_or(0.0)
        }
    }
}

/// Marca `k` como visto e o põe na pilha, se ainda não estava marcado.
fn marcar(marcados: &mut [bool], pilha: &mut Vec<usize>, k: usize) {
    if let Some(s) = marcados.get_mut(k)
        && !*s
    {
        *s = true;
        pilha.push(k);
    }
}

fn le(v: &[bool], k: usize) -> bool {
    v.get(k).copied().unwrap_or(false)
}

fn area_do(t: &[Ponto2; 3]) -> f64 {
    let [a, b, c] = *t;
    0.5 * dobro_area(a, b, c).abs()
}

/// Triângulos de dentro (passos g, h): faces da CDT que não são exteriores e cujo centróide cai na
/// sopa, mais os furos de área abaixo de `tol::AREA_FURO`. Devolve os índices de `pts`.
fn triangulos_de_dentro(
    cdt: &Cdt,
    sopa: &Sopa,
    hinv: &HashMap<FixedVertexHandle, usize>,
    avisos: &mut AvisosMalha,
) -> Vec<[usize; 3]> {
    let fh: Vec<_> = cdt.inner_faces().collect();
    let ind: HashMap<_, usize> = fh.iter().enumerate().map(|(k, f)| (f.fix(), k)).collect();
    let n = fh.len();
    let geo: Vec<[Ponto2; 3]> = fh
        .iter()
        .map(|f| {
            f.vertices().map(|v| {
                let q = v.position();
                Ponto2::novo(q.x, q.y)
            })
        })
        .collect();
    let vizinhos: Vec<Vec<usize>> = fh
        .iter()
        .map(|f| {
            f.adjacent_edges()
                .into_iter()
                .filter_map(|e| {
                    let g = e.rev().face().as_inner()?;
                    ind.get(&g.fix()).copied()
                })
                .collect()
        })
        .collect();

    // g. exterior: a partir das faces internas das arestas do fecho que não são restrição
    let mut externo = vec![false; n];
    let mut pilha: Vec<usize> = Vec::new();
    for e in cdt.convex_hull() {
        if cdt.is_constraint_edge(e.as_undirected().fix()) {
            continue;
        }
        if let Some(k) = e
            .rev()
            .face()
            .as_inner()
            .and_then(|f| ind.get(&f.fix()).copied())
        {
            marcar(&mut externo, &mut pilha, k);
        }
    }
    while let Some(k) = pilha.pop() {
        let Some(f) = fh.get(k) else {
            continue;
        };
        for e in f.adjacent_edges() {
            if cdt.is_constraint_edge(e.as_undirected().fix()) {
                continue;
            }
            if let Some(j) = e
                .rev()
                .face()
                .as_inner()
                .and_then(|g| ind.get(&g.fix()).copied())
            {
                marcar(&mut externo, &mut pilha, j);
            }
        }
    }

    // h. dentro: não exterior e centróide na sopa
    let mut dentro: Vec<bool> = geo
        .iter()
        .zip(&externo)
        .map(|(t, &ext)| {
            if ext {
                return false;
            }
            let [a, b, c] = *t;
            let centro = Ponto2::novo((a.x + b.x + c.x) / 3.0, (a.y + b.y + c.y) / 3.0);
            sopa.cota(centro).is_some()
        })
        .collect();
    // h. furos: componentes de faces nem exteriores nem dentro
    let mut visto = vec![false; n];
    for s in 0..n {
        if le(&dentro, s) || le(&externo, s) || le(&visto, s) {
            continue;
        }
        let mut componente: Vec<usize> = Vec::new();
        let mut pilha_furo = vec![s];
        if let Some(x) = visto.get_mut(s) {
            *x = true;
        }
        while let Some(k) = pilha_furo.pop() {
            componente.push(k);
            if let Some(lista) = vizinhos.get(k) {
                for &j in lista {
                    if !le(&dentro, j) && !le(&externo, j) && !le(&visto, j) {
                        marcar(&mut visto, &mut pilha_furo, j);
                    }
                }
            }
        }
        let area: f64 = componente
            .iter()
            .filter_map(|&k| geo.get(k))
            .map(area_do)
            .sum();
        if area < tol::AREA_FURO {
            avisos.furos_fechados += 1;
            for &k in &componente {
                if let Some(x) = dentro.get_mut(k) {
                    *x = true;
                }
            }
        } else {
            avisos.furos_mantidos += 1;
        }
    }

    // i. saída: os índices de `pts` dos triângulos de dentro
    let mut saida = Vec::new();
    for (f, &de_dentro) in fh.iter().zip(&dentro) {
        if !de_dentro {
            continue;
        }
        let idx: Vec<usize> = f
            .vertices()
            .iter()
            .filter_map(|v| hinv.get(&v.fix()).copied())
            .collect();
        if let &[a, b, c] = idx.as_slice() {
            saida.push([a, b, c]);
        }
    }
    saida
}

/// Usados (faces e restrições), ordenados e sem repetição.
fn usados(faces: &[[usize; 3]], quebras: &[(usize, usize)]) -> Vec<usize> {
    let mut u: Vec<usize> = faces
        .iter()
        .flatten()
        .copied()
        .chain(quebras.iter().flat_map(|&(a, b)| [a, b]))
        .collect();
    u.sort_unstable();
    u.dedup();
    u
}

/// Triângulo de saída (já com a âncora somada) que a regra sem borda aceita: anti-horário e com
/// `área2 > tol::FORMA_TRIANGULO · maior lado²`, a mesma conta de `faces_da_sopa`. NaN não passa.
fn forma_valida(t: &[Ponto3; 3]) -> bool {
    let [a, b, c] = *t;
    let maior2 = dist2(a, b).max(dist2(b, c)).max(dist2(c, a));
    let dobro = dobro_area(a.xy(), b.xy(), c.xy());
    dobro > 0.0 && dobro > tol::FORMA_TRIANGULO * maior2
}

/// Refaz a malha da sopa `tri` (triângulos em coordenada local de `origem`, anti-horários ou não).
/// Devolve a [`Tin`] conforme e os avisos da montagem.
///
/// `degrau`: se `true` (a envoltória), o passo e impõe a cota da aresta que chegou antes na sopa;
/// se `false` (a colagem), as junções em T ficam com a própria cota. Ver o cabeçalho do módulo.
///
/// Erros:
/// - [`Invalida::NaoFinito`] (comprimento) se algum vértice não for finito;
/// - [`Degeneracao::SuperficieVazia`] se a sopa não tiver nenhuma face que sobreviva;
/// - [`Degeneracao::TrianguloDegenerado`] se a CDT do spade entrar em pânico (o pânico é pego por
///   `catch_unwind`). Risco conhecido: o spade também pode travar (laço em
///   `spade::intersection_iterator::trace_direction_out_of_vertex`) com sopa degenerada, e isso
///   não tem conserto aqui; a partição é a única defesa. A mensagem do pânico sai no stderr.
///
/// Riscos residuais: (i) a soma da origem na exportação arredonda de novo, fora deste módulo, então
/// a conferência daqui não é a última palavra. (ii) Se a CDT ainda criar vértice novo na última
/// rodada, o triângulo que o usa pode ser descartado depois da soma e deixar um furo; a base pode
/// recusar um furo desses (preenchimento da borda, não conferido aqui). (iii) A base pode recusar a
/// borda em sopas degeneradas (componentes que se tocam num vértice, ilhas finas); 0 casos nos dados
/// reais (80 cavas e C2), 21 de 4.289 sopas aleatórias pela base real (as 23 de antes do encaixe, menos a s213 e
/// a s3723, que o encaixe corrigiu).
pub(crate) fn refazer_malha(
    origem: Origem,
    tri: &[[Ponto3; 3]],
    degrau: bool,
) -> Result<(Tin, AvisosMalha), ErroCivil> {
    if tri.is_empty() {
        return Err(sem_faces());
    }
    if !tri.iter().flatten().all(|p| p.e_finito()) {
        return Err(nao_finito());
    }
    let mut avisos = AvisosMalha::default();

    // a. âncora: o cálculo é feito em `p − âncora`
    let (ax, ay) = tri
        .iter()
        .flatten()
        .fold((f64::INFINITY, f64::INFINITY), |(mx, my), p| {
            (mx.min(p.x), my.min(p.y))
        });
    let mut pts: Vec<Ponto3> = tri
        .iter()
        .flatten()
        .map(|p| Ponto3::novo(p.x - ax, p.y - ay, p.z))
        .collect();

    // b. solda de todos os cantos, na ordem de chegada da sopa
    let todos: Vec<usize> = (0..pts.len()).collect();
    let (rep, soldados) = soldar(&pts, &todos);
    avisos.soldados = soldados;

    // c. faces e sopa para as cotas
    let faces = faces_da_sopa(&pts, &rep, &mut avisos);
    if faces.is_empty() {
        return Err(sem_faces());
    }
    let sopa = Sopa::nova(faces.iter().filter_map(|f| triangulo(&pts, f)).collect())?;

    // d. quebras
    let mut quebras = quebras_da_sopa(&faces);
    avisos.quebras = quebras.len();
    let ordens = ordens_da_sopa(&faces);

    // e, f, f2. partição e CDT, repetidas enquanto a CDT criar vértice novo
    let mut rodadas = 0;
    let (cdt, hinv) = loop {
        rodadas += 1;
        let uso = usados(&faces, &quebras);
        let (rep_uso, _) = soldar(&pts, &uso);
        let mut vivos: Vec<usize> = uso
            .iter()
            .filter_map(|&i| rep_uso.get(i).copied())
            .collect();
        vivos.sort_unstable();
        vivos.dedup();
        let mut quebras_rep: Vec<(usize, usize)> = quebras
            .iter()
            .filter_map(|&(a, b)| Some(ordenado(*rep_uso.get(a)?, *rep_uso.get(b)?)))
            .filter(|&(a, b)| a != b)
            .collect();
        quebras_rep.sort_unstable();
        quebras_rep.dedup();

        // O degrau só com `degrau` (envoltória) e só na 1ª rodada: as quebras da f2 são as arestas da
        // CDT, sem ordem da sopa.
        let so_primeira = (degrau && rodadas == 1).then_some(&ordens);
        let (finais, partidas) = particao(&mut pts, &vivos, &quebras_rep, so_primeira, &mut avisos);
        avisos.quebras_partidas += partidas;
        // Pânico do spade (`resolve_splitting_constraint_request`, spade 2.15.1) vira erro. A
        // mensagem do pânico ainda sai no stderr (risco conhecido, sem conserto aqui).
        let (cdt, mut hinv) =
            catch_unwind(AssertUnwindSafe(|| construir_cdt(&pts, &vivos, &finais)))
                .map_err(|_| ErroCivil::Degenerada(Degeneracao::TrianguloDegenerado))??;

        let novos: Vec<FixedVertexHandle> = cdt
            .fixed_vertices()
            .filter(|vh| !hinv.contains_key(vh))
            .collect();
        avisos.vertices_de_cruzamento += novos.len();
        for vh in &novos {
            let q = cdt.vertex(*vh).position();
            let p = Ponto2::novo(q.x, q.y);
            let z = cota_da_sopa(&sopa, p, &mut avisos);
            hinv.insert(*vh, pts.len());
            // Encaixe na grade das coordenadas somadas (achado 1 da revisão Opus 2). A volta da
            // âncora arredonda em UTM: se o vértice novo entrasse com a posição crua, o triângulo de
            // saída podia ficar horário ou fino depois da soma, e o descarte deixava um furo que a
            // base recusa. Encaixado antes, a ida e a volta são exatas e a CDT da rodada seguinte já
            // vê a posição final. A conferência depois da soma continua (é a última linha de defesa).
            pts.push(Ponto3::novo((p.x + ax) - ax, (p.y + ay) - ay, z));
        }
        if novos.is_empty() || rodadas >= RODADAS_MALHA {
            break (cdt, hinv);
        }
        quebras = restricoes(&cdt, &hinv);
    };

    // g, h, i. dentro e saída, na coordenada local de `origem`
    let idx = triangulos_de_dentro(&cdt, &sopa, &hinv, &mut avisos);
    let mut tris: Vec<[Ponto3; 3]> = Vec::with_capacity(idx.len());
    for [i, j, k] in idx {
        let Some([a, b, c]) = triangulo(&pts, &[i, j, k]) else {
            continue;
        };
        // A orientação é feita antes da soma da âncora; depois dela, o triângulo que ficou horário
        // ou fino demais (o arredondamento de UTM no ulp de ~1e-9) sai e conta, sem reorientar.
        let [a, b, c] = if dobro_area(a.xy(), b.xy(), c.xy()) < 0.0 {
            [a, c, b]
        } else {
            [a, b, c]
        };
        let soma = [a, b, c].map(|p| Ponto3::novo(p.x + ax, p.y + ay, p.z));
        if !forma_valida(&soma) {
            avisos.faces_degeneradas += 1;
            continue;
        }
        tris.push(soma);
    }
    let tin = Tin::de_locais_conformes(origem, tris)?;
    Ok((tin, avisos))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use std::collections::{HashMap, HashSet};

    use super::*;
    use crate::Superficie;

    type Bits = (u64, u64);

    fn p3(x: f64, y: f64, z: f64) -> Ponto3 {
        Ponto3::novo(x, y, z)
    }

    fn bits(p: Ponto3) -> Bits {
        (p.x.to_bits(), p.y.to_bits())
    }

    fn origem_zero() -> Origem {
        Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap()
    }

    fn triangulos(tin: &Tin) -> Vec<[Ponto3; 3]> {
        tin.triangulos().collect()
    }

    fn area_total(tin: &Tin) -> f64 {
        triangulos(tin)
            .iter()
            .map(|t| {
                let [a, b, c] = *t;
                0.5 * dobro_area(a.xy(), b.xy(), c.xy())
            })
            .sum()
    }

    fn pontos_unicos(tin: &Tin) -> usize {
        triangulos(tin)
            .iter()
            .flatten()
            .map(|p| bits(*p))
            .collect::<HashSet<_>>()
            .len()
    }

    /// Verificador de conformidade: a regra sem borda e a ausência de junção em T.
    fn conforme(tin: &Tin) -> Result<(), String> {
        verifica(tin, true)
    }

    /// Só a regra sem borda: pontos de mesma planta com cotas diferentes, triângulo degenerado ou
    /// horário, aresta dirigida repetida. NÃO confere o preenchimento da borda (o passo da base que
    /// recusa a s3723 e a s213 em UTM); quem confere isso é o teste pela base real do plugin (A9).
    fn regra_da_base_sem_borda(tin: &Tin) -> Result<(), String> {
        verifica(tin, false)
    }

    /// Regra da base sem borda e, se `junções_em_t`, aresta sem par com ponto da malha a até
    /// `tol::SOLDA_PLANTA` do seu interior (a mesma distância da solda e da partição).
    fn verifica(tin: &Tin, junções_em_t: bool) -> Result<(), String> {
        let mut cota_de: HashMap<Bits, u64> = HashMap::new();
        let mut dirigidas: HashSet<(Bits, Bits)> = HashSet::new();
        let mut arestas_dirigidas: Vec<(Ponto2, Ponto2)> = Vec::new();
        let mut pontos: Vec<Ponto2> = Vec::new();
        for t in triangulos(tin) {
            let [a, b, c] = t;
            let maior2 = dist2(a, b).max(dist2(b, c)).max(dist2(c, a));
            let dobro = dobro_area(a.xy(), b.xy(), c.xy());
            if dobro.is_nan() || dobro <= tol::FORMA_TRIANGULO * maior2 {
                return Err(format!("triângulo degenerado ou horário: {t:?}"));
            }
            for p in t {
                match cota_de.get(&bits(p)) {
                    Some(&z) if z != p.z.to_bits() => {
                        return Err(format!("mesma planta, cotas diferentes: {p:?}"));
                    }
                    Some(_) => {}
                    None => {
                        cota_de.insert(bits(p), p.z.to_bits());
                        pontos.push(p.xy());
                    }
                }
            }
            for (u, v) in [(a, b), (b, c), (c, a)] {
                if !dirigidas.insert((bits(u), bits(v))) {
                    return Err(format!("aresta dirigida repetida: {u:?} -> {v:?}"));
                }
                arestas_dirigidas.push((u.xy(), v.xy()));
            }
        }
        if !junções_em_t {
            return Ok(());
        }
        for &(u, v) in &arestas_dirigidas {
            if dirigidas.contains(&(bits3(v), bits3(u))) {
                continue;
            }
            let (ex, ey) = (v.x - u.x, v.y - u.y);
            let l2 = ex * ex + ey * ey;
            for p in &pontos {
                if bits3(*p) == bits3(u) || bits3(*p) == bits3(v) {
                    continue;
                }
                let t = ((p.x - u.x) * ex + (p.y - u.y) * ey) / l2;
                if t <= 0.0 || t >= 1.0 {
                    continue;
                }
                let (px, py) = (u.x + t * ex - p.x, u.y + t * ey - p.y);
                if (px * px + py * py).sqrt() <= tol::SOLDA_PLANTA {
                    return Err(format!(
                        "aresta sem par com ponto no interior: {u:?} -> {v:?} e {p:?}"
                    ));
                }
            }
        }
        Ok(())
    }

    fn bits3(p: Ponto2) -> Bits {
        (p.x.to_bits(), p.y.to_bits())
    }

    fn dist2(p: Ponto3, q: Ponto3) -> f64 {
        let (dx, dy) = (q.x - p.x, q.y - p.y);
        dx * dx + dy * dy
    }

    // ---- M1: junção em T ----

    /// Quadrado [0,2]², z = x: a metade esquerda em 2 triângulos e a direita em leque de 3 a partir
    /// de (1,1), que fica no meio da aresta (1,0)-(1,2) da esquerda.
    fn m1_tris() -> Vec<[Ponto3; 3]> {
        vec![
            [p3(0.0, 0.0, 0.0), p3(1.0, 0.0, 1.0), p3(1.0, 2.0, 1.0)],
            [p3(0.0, 0.0, 0.0), p3(1.0, 2.0, 1.0), p3(0.0, 2.0, 0.0)],
            [p3(1.0, 0.0, 1.0), p3(2.0, 0.0, 2.0), p3(1.0, 1.0, 1.0)],
            [p3(2.0, 0.0, 2.0), p3(2.0, 2.0, 2.0), p3(1.0, 1.0, 1.0)],
            [p3(2.0, 2.0, 2.0), p3(1.0, 2.0, 1.0), p3(1.0, 1.0, 1.0)],
        ]
    }

    #[test]
    fn m1_junção_em_t_vira_malha_conforme() {
        let (tin, av) = refazer_malha(origem_zero(), &m1_tris(), true).unwrap();
        conforme(&tin).unwrap();
        assert_eq!(tin.numero_de_triangulos(), 6);
        assert_eq!(pontos_unicos(&tin), 7);
        assert!((area_total(&tin) - 4.0).abs() <= 1e-12);
        for (x, y) in [(0.3, 1.1), (1.0, 1.0), (1.5, 0.4)] {
            let z = tin.cota(Ponto2::novo(x, y)).unwrap();
            assert!((z - x).abs() <= 1e-12, "cota em ({x}; {y}) = {z}");
        }
        assert_eq!(av.vertices_de_cruzamento, 0);
        assert!(av.quebras_partidas >= 1);
    }

    // ---- M2: solda e sem solda ----

    /// Dois triângulos com o vértice (1 + `d`; 1) no segundo, z = x. A aresta (0,0)-(1+d; 1) cruza
    /// a aresta (1,0)-(1,1) do primeiro em (1; 1/(1 + d)).
    fn duas_faces_com_desvio(d: f64) -> Vec<[Ponto3; 3]> {
        vec![
            [p3(0.0, 0.0, 0.0), p3(1.0, 0.0, 1.0), p3(1.0, 1.0, 1.0)],
            [
                p3(0.0, 0.0, 0.0),
                p3(1.0 + d, 1.0, 1.0 + d),
                p3(0.0, 1.0, 0.0),
            ],
        ]
    }

    #[test]
    fn m2_solda_de_cinco_centesimos_de_micrometro() {
        // 5e-8 m, abaixo de `SOLDA_PLANTA` (1e-7 m): o vértice se funde ao de (1; 1).
        let (tin, av) = refazer_malha(origem_zero(), &duas_faces_com_desvio(5e-8), true).unwrap();
        conforme(&tin).unwrap();
        assert_eq!(pontos_unicos(&tin), 4);
        assert_eq!(tin.numero_de_triangulos(), 2);
        // duas uniões: a origem repetida (0 com 3) e o par (1,1) com (1+5e-8; 1)
        assert_eq!(av.soldados, 2);
    }

    /// Sem solda (desvio acima de `SOLDA_PLANTA`): as duas faces se sobrepõem numa lasca, e a CDT
    /// faz um vértice de cruzamento na aresta vertical (1; 1/(1 + d)), com cota x. Confere a regra
    /// da base sem borda e as contagens; `conforme` (junção em T a `COMPRIMENTO`) fica com o chamador.
    fn confere_sem_solda(d: f64) -> Tin {
        let (tin, av) = refazer_malha(origem_zero(), &duas_faces_com_desvio(d), true).unwrap();
        regra_da_base_sem_borda(&tin).unwrap();
        assert_eq!(pontos_unicos(&tin), 6);
        assert_eq!(tin.numero_de_triangulos(), 4);
        assert_eq!(av.vertices_de_cruzamento, 1);
        let esperado_y = 1.0 / (1.0 + d);
        let cruzamento = triangulos(&tin)
            .iter()
            .flatten()
            .any(|p| (p.x - 1.0).abs() <= 1e-6 && (p.y - esperado_y).abs() <= 1e-6);
        assert!(cruzamento, "falta o vértice perto de (1; {esperado_y})");
        for t in triangulos(&tin) {
            for p in t {
                assert!((p.z - p.x).abs() <= 1e-12, "cota de {p:?} não é x");
            }
        }
        tin
    }

    /// `m2.xml`. O vértice (1; 1) fica a 3,5e-5 m do interior da aresta (1; 0,99995)-(1,00005; 1),
    /// que sai do cruzamento. Essa junção em T está acima de `SOLDA_PLANTA`, então não é partida: a
    /// regra da base sem borda a aceita, e `conforme` exige só a distância de `SOLDA_PLANTA`.
    #[test]
    fn m2b_sem_solda_com_cinquenta_micrometros() {
        let tin = confere_sem_solda(5e-5);
        conforme(&tin).unwrap();
    }

    #[test]
    fn m2b_sem_solda_com_duzentos_micrometros() {
        let tin = confere_sem_solda(2e-4);
        conforme(&tin).unwrap();
    }

    // ---- M3: furo pequeno e furo grande ----

    /// Anel entre o quadrado externo [0,10]² e o interno [5; 5 + lado]², 8 triângulos, z = 0,5x + 0,2y.
    fn anel(lado: f64) -> Vec<[Ponto3; 3]> {
        let z = |x: f64, y: f64| 0.5 * x + 0.2 * y;
        let o = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
        let i = [
            (5.0, 5.0),
            (5.0 + lado, 5.0),
            (5.0 + lado, 5.0 + lado),
            (5.0, 5.0 + lado),
        ];
        let p = |(x, y): (f64, f64)| p3(x, y, z(x, y));
        let mut saida = Vec::new();
        for k in 0..4 {
            let j = (k + 1) % 4;
            saida.push([p(o[k]), p(o[j]), p(i[j])]);
            saida.push([p(o[k]), p(i[j]), p(i[k])]);
        }
        saida
    }

    #[test]
    fn m3_furo_pequeno_e_preenchido() {
        let (tin, av) = refazer_malha(origem_zero(), &anel(0.005), true).unwrap();
        conforme(&tin).unwrap();
        assert_eq!(pontos_unicos(&tin), 8);
        assert_eq!(tin.numero_de_triangulos(), 10);
        assert!((area_total(&tin) - 100.0).abs() <= 1e-9);
        let z = tin.cota(Ponto2::novo(5.0025, 5.0025)).unwrap();
        assert!((z - 0.7 * 5.0025).abs() <= 1e-9, "cota no centro = {z}");
        assert_eq!(av.furos_fechados, 1);
        assert_eq!(av.furos_mantidos, 0);
    }

    #[test]
    fn m3b_furo_grande_e_mantido() {
        let (tin, av) = refazer_malha(origem_zero(), &anel(0.1), true).unwrap();
        conforme(&tin).unwrap();
        assert_eq!(tin.numero_de_triangulos(), 8);
        assert!((area_total(&tin) - (100.0 - 0.01)).abs() <= 1e-9);
        assert_eq!(av.furos_fechados, 0);
        assert_eq!(av.furos_mantidos, 1);
    }

    // ---- M5: triângulo pequeno ----

    #[test]
    fn m5_triangulo_pequeno_nao_some() {
        let z = 0.0;
        let e = 1e-3;
        let tris = [
            [p3(0.0, 0.0, z), p3(e, 0.0, z), p3(0.0, e, z)],
            [p3(e, 0.0, z), p3(1.0, 0.0, z), p3(1.0, 1.0, z)],
            [p3(e, 0.0, z), p3(1.0, 1.0, z), p3(0.0, e, z)],
            [p3(0.0, e, z), p3(1.0, 1.0, z), p3(0.0, 1.0, z)],
        ];
        let (tin, _) = refazer_malha(origem_zero(), &tris, true).unwrap();
        conforme(&tin).unwrap();
        assert_eq!(pontos_unicos(&tin), 6);
        assert_eq!(tin.numero_de_triangulos(), 4);
        assert!((area_total(&tin) - 1.0).abs() <= 1e-12);
        let pequeno = triangulos(&tin)
            .iter()
            .any(|t| (0.5 * dobro_area(t[0].xy(), t[1].xy(), t[2].xy()) - 5e-7).abs() <= 1e-12);
        assert!(pequeno, "o triângulo pequeno sumiu");
    }

    // ---- M6: cruzamento de dois triângulos coplanares ----

    #[test]
    fn m6_cruzamento_de_dois_triangulos() {
        let z = |x: f64, y: f64| x + y;
        let p = |x: f64, y: f64| p3(x, y, z(x, y));
        let tris = [
            [p(0.0, 0.0), p(4.0, 0.0), p(0.0, 4.0)],
            [p(1.0, -1.0), p(3.0, 1.0), p(1.0, 3.0)],
        ];
        let (tin, av) = refazer_malha(origem_zero(), &tris, true).unwrap();
        conforme(&tin).unwrap();
        assert_eq!(av.vertices_de_cruzamento, 2);
        assert_eq!(pontos_unicos(&tin), 8);
        assert_eq!(tin.numero_de_triangulos(), 6);
        assert!((area_total(&tin) - 8.5).abs() <= 1e-12);
        for t in triangulos(&tin) {
            for q in t {
                assert!((q.z - (q.x + q.y)).abs() <= 1e-12);
            }
        }
        for (x, y) in [(1.0, 0.0), (2.0, 0.0)] {
            assert!(tin.cota(Ponto2::novo(x, y)).is_some(), "falta ({x}; {y})");
        }
    }

    // ---- M8: degrau (e17, a sopa da envoltória antiga) ----

    /// `e17.xml` (sopa da envoltória antiga): uma parede vertical de `u` (cota 0) e a face de `t`
    /// (cota 10) quase no mesmo ponto de planta, a 1e-5 m. Não há solda (acima de `SOLDA_PLANTA`).
    /// Pelo passo e, a aresta que chegou antes na sopa manda na cota dos vértices que partem as
    /// arestas: `degraus = 2`.
    fn e17_tris() -> Vec<[Ponto3; 3]> {
        vec![
            [
                p3(5.0, 4.99999, 0.0),
                p3(15.0, 15.0, 0.0),
                p3(5.0, 15.0, 0.0),
            ],
            [
                p3(5.0, 4.99999, 0.0),
                p3(1.5000432001058592e-05, 0.0, 10.0),
                p3(10.0, 0.0, 10.0),
            ],
            [
                p3(10.0, 0.0, 10.0),
                p3(5.0000049999975, 4.9999950000025, 10.0),
                p3(5.0, 4.99999, 0.0),
            ],
            [
                p3(0.0, 0.0, 10.0),
                p3(1.5000432001058592e-05, 0.0, 10.0),
                p3(5.0, 4.99999, 0.0),
            ],
            [
                p3(0.0, 0.0, 10.0),
                p3(5.0, 4.99999, 0.0),
                p3(5.0, 5.0, 10.0),
            ],
            [p3(0.0, 0.0, 10.0), p3(5.0, 5.0, 10.0), p3(0.0, 10.0, 10.0)],
        ]
    }

    #[test]
    fn m8_degrau_leva_a_cota_da_aresta_que_chegou_antes() {
        let (tin, av) = refazer_malha(origem_zero(), &e17_tris(), true).unwrap();
        conforme(&tin).unwrap();
        assert_eq!(pontos_unicos(&tin), 9);
        assert_eq!(tin.numero_de_triangulos(), 8);
        assert_eq!(av.degraus, 2);
        for (x, y) in [(5.0, 5.0), (5.000005, 4.999995)] {
            let z = tin.cota(Ponto2::novo(x, y)).unwrap();
            assert!(z.abs() <= 1e-9, "cota em ({x}; {y}) = {z}");
        }
    }

    // ---- M7: UTM, com origem zero e com origem no canto ----

    fn m1_utm() -> Vec<[Ponto3; 3]> {
        m1_tris()
            .iter()
            .map(|t| t.map(|p| p3(p.x + 500_000.0, p.y + 7_400_000.0, p.z)))
            .collect()
    }

    #[test]
    fn m7_utm_com_origem_zero() {
        let (tin, _) = refazer_malha(origem_zero(), &m1_utm(), true).unwrap();
        conforme(&tin).unwrap();
        assert!((area_total(&tin) - 4.0).abs() <= 1e-6);
        let z = tin.cota(Ponto2::novo(500_000.3, 7_400_001.1)).unwrap();
        assert!((z - 0.3).abs() <= 1e-6);
    }

    #[test]
    fn m7_utm_com_origem_no_canto() {
        let canto = Origem::nova(Ponto2::novo(500_000.0, 7_400_000.0)).unwrap();
        let (tin, _) = refazer_malha(canto, &m1_tris(), true).unwrap();
        conforme(&tin).unwrap();
        assert!((area_total(&tin) - 4.0).abs() <= 1e-6);
        let z = tin.cota(Ponto2::novo(0.3, 1.1)).unwrap();
        assert!((z - 0.3).abs() <= 1e-6);
    }

    // ---- outros: degeneradas, entradas, determinismo ----

    #[test]
    fn faces_degeneradas_sao_descartadas_e_contadas() {
        let mut tris = m1_tris();
        tris.push([p3(0.0, 3.0, 0.0), p3(1.0, 3.0, 0.0), p3(2.0, 3.0, 0.0)]);
        let (tin, av) = refazer_malha(origem_zero(), &tris, true).unwrap();
        conforme(&tin).unwrap();
        assert_eq!(av.faces_degeneradas, 1);
        assert!((area_total(&tin) - 4.0).abs() <= 1e-12);
    }

    #[test]
    fn entradas_invalidas_viram_erro() {
        assert_eq!(
            refazer_malha(origem_zero(), &[], true).unwrap_err(),
            sem_faces()
        );
        let nan = [[p3(0.0, 0.0, 0.0), p3(f64::NAN, 0.0, 0.0), p3(0.0, 1.0, 0.0)]];
        assert_eq!(
            refazer_malha(origem_zero(), &nan, true).unwrap_err(),
            nao_finito()
        );
    }

    // ---- M7b, M9, M10, M11: sopas reais de `tests/dados` (uma `TRI` por linha; o resto é ignorado) ----

    const SOPA_S1075: &str = include_str!("../tests/dados/sopa_s1075_mata_O2.txt");
    const SOPA_S2347: &str = include_str!("../tests/dados/sopa_s2347_panico.txt");
    const SOPA_S3147: &str = include_str!("../tests/dados/sopa_s3147_utm.txt");
    const SOPA_S3723: &str = include_str!("../tests/dados/sopa_s3723_utm_invertido.txt");
    const SOPA_R14: &str = include_str!("../tests/dados/sopa_r14_solda.txt");
    const SOPA_R1: &str = include_str!("../tests/dados/sopa_r1_degrau_rodada2.txt");

    /// Triângulos de um `.txt` de sopa: `TRI [(x, y, z), (x, y, z), (x, y, z)]` por linha.
    fn sopa_de(texto: &str) -> Vec<[Ponto3; 3]> {
        texto
            .lines()
            .filter(|l| l.starts_with("TRI"))
            .map(|l| {
                let limpo = l.replace(['T', 'R', 'I', '[', ']', '(', ')'], "");
                let v: Vec<f64> = limpo
                    .split(',')
                    .map(|s| s.trim().parse::<f64>().unwrap())
                    .collect();
                [
                    p3(v[0], v[1], v[2]),
                    p3(v[3], v[4], v[5]),
                    p3(v[6], v[7], v[8]),
                ]
            })
            .collect()
    }

    /// M7b: sopa UTM de 6 triângulos, origem zero. Sem a âncora o spade entra em pânico (16 de 900
    /// sementes do parecer); com ela, `Ok` na regra da base sem borda, nenhuma face descartada e 5 cruzamentos.
    #[test]
    fn m7b_ancora_evita_panico_em_utm() {
        let (tin, av) = refazer_malha(origem_zero(), &sopa_de(SOPA_S3147), true).unwrap();
        regra_da_base_sem_borda(&tin).unwrap();
        assert_eq!(av.faces_degeneradas, 0);
        assert_eq!(av.vertices_de_cruzamento, 5);
    }

    /// M9: a sopa 2347 entra em pânico no spade. Pelo `catch_unwind`, o resultado é `Err` com
    /// `TrianguloDegenerado`, ou `Ok` na regra da base sem borda. Nunca pânico.
    #[test]
    fn m9_panico_do_spade_vira_erro_sem_panico() {
        match refazer_malha(origem_zero(), &sopa_de(SOPA_S2347), true) {
            Ok((tin, _)) => regra_da_base_sem_borda(&tin).unwrap(),
            Err(e) => assert_eq!(e, ErroCivil::Degenerada(Degeneracao::TrianguloDegenerado)),
        }
    }

    /// M10: sopa UTM de 27 triângulos (origem zero). Antes do encaixe do vértice novo (achado 1 da
    /// revisão Opus 2), um triângulo de saída ficava horário depois da soma da âncora e o descarte
    /// deixava um furo que a base recusa. Com o encaixe, nenhuma face é descartada. A regra sem borda
    /// confere só o que está nesta função; o preenchimento da borda, que a base recusava, é conferido
    /// pelo A9 (`cava_testes_malha.rs`, pela base real).
    #[test]
    fn m10_encaixe_do_vertice_novo_evita_descarte_depois_da_soma() {
        let (tin, av) = refazer_malha(origem_zero(), &sopa_de(SOPA_S3723), true).unwrap();
        regra_da_base_sem_borda(&tin).unwrap();
        assert_eq!(av.faces_degeneradas, 0, "{av:?}");
    }

    /// M11: sopa de 6 triângulos (locais). Com uma rodada só, 206 de 900 saídas saem da regra da
    /// base sem borda; com `RODADAS_MALHA`, `Ok` e 28 cruzamentos.
    #[test]
    fn m11_segunda_rodada_da_cdt_e_necessaria() {
        let (tin, av) = refazer_malha(origem_zero(), &sopa_de(SOPA_S1075), true).unwrap();
        regra_da_base_sem_borda(&tin).unwrap();
        assert_eq!(av.faces_degeneradas, 0);
        assert_eq!(av.vertices_de_cruzamento, 28);
    }

    /// M12: aresta longa (0,0)-(100,0) de um triângulo grande, e do outro lado um leque com os
    /// vértices (30,0), (50,0) e (70,0) sobre ela. As 60 faces pequenas longe (de 1 m) baixam a média
    /// dos lados para uns 5 m: a célula fica bem menor que a aresta, e a partição só acha os três
    /// pontos amostrando a reta, não pelas pontas. Sem amostras (MD8), a junção em T fica.
    #[test]
    fn m12_particao_amostra_a_aresta_longa() {
        let p = |x: f64, y: f64| p3(x, y, 0.0);
        let mut tris = vec![
            [p(0.0, 0.0), p(100.0, 0.0), p(50.0, 100.0)],
            [p(0.0, 0.0), p(30.0, 0.0), p(50.0, -40.0)],
            [p(30.0, 0.0), p(50.0, 0.0), p(50.0, -40.0)],
            [p(50.0, 0.0), p(70.0, 0.0), p(50.0, -40.0)],
            [p(70.0, 0.0), p(100.0, 0.0), p(50.0, -40.0)],
        ];
        for k in 0..60 {
            let x = 3.0 * k as f64;
            tris.push([p(x, 500.0), p(x + 1.0, 500.0), p(x, 501.0)]);
        }
        let (tin, av) = refazer_malha(origem_zero(), &tris, true).unwrap();
        conforme(&tin).unwrap();
        assert!(av.quebras_partidas >= 3, "{av:?}");
    }

    // ---- R1, R3 (parecer 5B): degrau só na 1ª rodada; cota do cruzamento pelo triângulo de maior margem ----

    /// M6 com as duas faces deslocadas em `dx` no eixo x. A 1ª tem z = x + y; a 2ª, z = x + y + `dz`.
    /// Com `dx = 0` e `dz = 0`, é o M6.
    fn m6_com_cota_do_segundo(dx: f64, dz: f64) -> Vec<[Ponto3; 3]> {
        let p1 = |x: f64, y: f64| p3(x + dx, y, x + dx + y);
        let p2 = |x: f64, y: f64| p3(x + dx, y, x + dx + y + dz);
        vec![
            [p1(0.0, 0.0), p1(4.0, 0.0), p1(0.0, 4.0)],
            [p2(1.0, -1.0), p2(3.0, 1.0), p2(1.0, 3.0)],
        ]
    }

    /// R1: o degrau do e17 (2 pontos, na 1ª rodada) e o M6 deslocado em x + 100 (dois cruzamentos na
    /// 1ª rodada, que força a 2ª). Os degraus são só os da 1ª rodada, e os cruzamentos têm a cota da
    /// sopa (x + y do M6 deslocado), não a de um degrau. Mutante: degrau em todas as rodadas.
    #[test]
    fn r1_degrau_so_na_primeira_rodada() {
        let mut tris = e17_tris();
        tris.extend(m6_com_cota_do_segundo(100.0, 0.0));
        let (tin, av) = refazer_malha(origem_zero(), &tris, true).unwrap();
        assert_eq!(av.vertices_de_cruzamento, 2, "{av:?}");
        assert_eq!(av.degraus, 2, "{av:?}");
        for (x, y) in [(5.0, 5.0), (5.000005, 4.999995)] {
            let z = tin.cota(Ponto2::novo(x, y)).unwrap();
            assert!(z.abs() <= 1e-9, "cota em ({x}; {y}) = {z}");
        }
        for (x, y) in [(101.0, 0.0), (102.0, 0.0)] {
            let z = tin.cota(Ponto2::novo(x, y)).unwrap();
            assert!((z - (x + y)).abs() <= 1e-9, "cruzamento ({x}; {y}) = {z}");
        }
    }

    /// R1, sopa de 14 triângulos (semente 1536 do sondador, `eps = 1e-7`): a CDT faz 155 cruzamentos em
    /// duas ou mais rodadas e a 1ª rodada aplica 8 degraus. Com o degrau em todas as rodadas, a conta
    /// sobe para 9 (a malha de saída é a mesma, medida no sondador). `Ok` na regra da base sem borda.
    #[test]
    fn r1_degraus_contam_so_a_primeira_rodada() {
        let (tin, av) = refazer_malha(origem_zero(), &sopa_de(SOPA_R1), true).unwrap();
        regra_da_base_sem_borda(&tin).unwrap();
        assert_eq!(av.vertices_de_cruzamento, 155, "{av:?}");
        assert_eq!(av.degraus, 8, "{av:?}");
    }

    /// R3: no cruzamento (2; 0) do M6, a face A (z = x + y) e a C (z = x + y + 1) têm esse ponto na
    /// borda (margem zero). A face B, grande, o tem por dentro (margem positiva), com cota 7. O
    /// vértice recebe a cota de B, a de maior margem; o mutante (cota do 1º triângulo encontrado)
    /// daria a de A ou a de C. Os dois cruzamentos (1; 0) e (2; 0) saem com cota 7.
    #[test]
    fn r3_cota_do_cruzamento_vem_do_triangulo_de_maior_margem() {
        let mut tris = m6_com_cota_do_segundo(0.0, 1.0);
        tris.push([
            p3(-10.0, -10.0, 7.0),
            p3(10.0, -10.0, 7.0),
            p3(0.0, 10.0, 7.0),
        ]);
        let (tin, av) = refazer_malha(origem_zero(), &tris, true).unwrap();
        regra_da_base_sem_borda(&tin).unwrap();
        assert_eq!(av.vertices_de_cruzamento, 2, "{av:?}");
        for (x, y) in [(1.0, 0.0), (2.0, 0.0)] {
            let z = triangulos(&tin)
                .iter()
                .flatten()
                .find(|p| (p.x - x).abs() <= 1e-12 && (p.y - y).abs() <= 1e-12)
                .map(|p| p.z)
                .unwrap_or(f64::NAN);
            assert!(
                (z - 7.0).abs() <= 1e-9,
                "cota de ({x}; {y}) = {z}, esperada 7"
            );
        }
    }

    /// R14: sopa aleatória de 19 triângulos (semente 41 de um sondador de sopas com `eps = 5e-8`).
    /// Na 2ª rodada da CDT nasce um vértice de cruzamento a menos de `SOLDA_PLANTA` de um vértice
    /// existente; a solda das rodadas o funde a ele. Sem a solda das rodadas, os dois ficam como
    /// pontos distintos a 1e-8 m. O resultado com a solda: `Ok` na regra da base sem borda e `conforme`.
    #[test]
    fn r14_solda_nas_rodadas() {
        let (tin, av) = refazer_malha(origem_zero(), &sopa_de(SOPA_R14), true).unwrap();
        regra_da_base_sem_borda(&tin).unwrap();
        conforme(&tin).unwrap();
        assert_eq!(av.faces_degeneradas, 0, "{av:?}");
        assert_eq!(av.vertices_de_cruzamento, 292, "{av:?}");
    }

    #[test]
    fn mesma_sopa_mesma_malha() {
        let (a, av_a) = refazer_malha(origem_zero(), &anel(0.005), true).unwrap();
        let (b, av_b) = refazer_malha(origem_zero(), &anel(0.005), true).unwrap();
        let chaves =
            |tin: &Tin| -> Vec<[Bits; 3]> { triangulos(tin).iter().map(|t| t.map(bits)).collect() };
        assert_eq!(chaves(&a), chaves(&b));
        assert_eq!(av_a, av_b);
    }

    /// X9 (achado 2 da revisão Opus 3): `forma_valida` recusa também a lasca anti-horária, que passa
    /// pela orientação e cai pela área2 abaixo de `FORMA_TRIANGULO` vezes o maior lado². Um
    /// `forma_valida` só por orientação: este teste cai (medido pelo revisor).
    #[test]
    fn x9_forma_valida_recusa_lasca_anti_horaria_e_horario() {
        let p = |x: f64, y: f64| p3(x, y, 0.0);
        assert!(forma_valida(&[p(0.0, 0.0), p(1.0, 0.0), p(0.0, 1.0)]));
        assert!(!forma_valida(&[p(0.0, 0.0), p(1.0, 0.0), p(0.5, 1e-13)]));
        assert!(!forma_valida(&[p(0.0, 0.0), p(0.0, 1.0), p(1.0, 0.0)]));
    }
}

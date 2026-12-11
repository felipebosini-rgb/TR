//! Colagem de uma superfície sobre outra (o Paste Surface do Civil 3D): a superfície de
//! escavação é colada sobre o terreno, e o resultado é a TIN do terreno final.
//!
//! # Regra
//!
//! Dentro da planta de `sobre` e na borda vale `sobre`; fora dela, `base`. Cada triângulo da
//! base que toca a planta de `sobre` é recortado em planta (os pedaços fora de `sobre` viram
//! leque de triângulos); os triângulos de `sobre` entram sem mudança. Todo vértice que sai da
//! colagem, em pedaço recortado ou em triângulo intacto da base, recebe a cota da superfície
//! colada se ela tem o ponto (dentro, na borda, ou a até `tol::COMPRIMENTO` dela); senão, a da
//! base naquele ponto. Assim, como no Paste Surface do Civil 3D, a borda da escavação fica com a
//! cota da escavação, e os pedaços da base em volta ligam o terreno a essa borda: perto da borda,
//! o terreno final não é mais o terreno original, só nos triângulos da base que foram recortados
//! ou que tocam a borda. Fora dessa faixa, o terreno não muda nem um ulp.
//!
//! # Borda
//!
//! Na borda da escavação, o terreno pode estar em cota diferente da escavação (onde ela não
//! acompanha o terreno, entre estacas e nas pontas do canal). Os vértices de recorte sobre a
//! borda recebem a cota da escavação; a colagem conta os que trocaram uma cota diferente por
//! mais de [`civil_base::tol::COMPRIMENTO`] (`AvisosColagem::pontos_ajustados_na_borda`).
//!
//! # Origem
//!
//! O cálculo é feito na origem de `sobre`: `base` é convertida para ela pela coordenada global
//! (`Tin::na_origem`, sem cópia se a origem for a mesma). O resultado fica na origem de `sobre`.
//!
//! # Custo
//!
//! Para cada triângulo da base, os candidatos vêm do índice em grade de `sobre`; o trabalho é
//! proporcional aos pares que se tocam em planta. A checagem de sobreposição de `sobre` antes
//! do recorte é par a par, pelo mesmo índice.
//!
//! # Limitações
//!
//! - (a) Pontos quase coincidentes: a solda é por bits de x, y e z locais e, além disso, um
//!   ponto a até `tol::SOLDA_PLANTA` em planta (qualquer cota) de um já visto vira o mesmo
//!   ponto, com a cota que `cotar` deu ao primeiro visto (os da escavação entram primeiro).
//! - (b) Pedaços de recorte com área em planta até `tol::AREA` ficam de fora (contados em
//!   `pedacos_descartados` quando positivos). Uma lasca sai sem deixar fenda (o resolvedor de
//!   junções fecha a malha), mas um pedaço "gordo" menor que `tol::AREA` deixa um furo do
//!   tamanho dele (ex.: canto da escavação a menos de 1 mm de uma aresta do terreno; no C2, um
//!   furo de 3,1e-7 m², aceito pelo LANDXMLIMPORT, efeito no volume < 1e-6 m³).
//! - (c) Faixa fina: um vértice a até `10 · tol::SOLDA_PLANTA` do interior de uma aresta é
//!   inserido nela; o que não puder ser triangulado com área acima de `tol::AREA` fica em
//!   `AvisosColagem::juncoes_restantes`, com aviso.
//!
//! # Junções em T
//!
//! Depois da solda, um vértice que cai no meio de uma aresta sem par de outro triângulo (um
//! vértice de pedaço sobre a aresta de um vizinho que não foi cortado) é inserido nessa aresta, e
//! o triângulo vira polígono convexo, triangulado por corte de orelha. Assim a malha fica
//! conforme: cada aresta interna aparece uma vez em cada sentido, e as arestas sem par formam o
//! contorno externo (e os furos da limitação (b)). A inserção vale para vértices a até `10 · tol::SOLDA_PLANTA` da aresta. São
//! até `PASSADAS_JUNCOES` passadas; o que sobrar fica em `AvisosColagem::juncoes_restantes`, sem
//! erro. As faces que a `Tin` descartaria (área em planta abaixo de `tol::AREA` ou índice
//! repetido da solda) saem antes das junções, para que a carga da `Tin` não abra fendas depois da
//! resolução.

use std::collections::{HashMap, HashSet};

use civil_base::{Degeneracao, ErroCivil, Grandeza, Invalida, Origem, Ponto2, Ponto3, tol};

use crate::Superficie;
use crate::integracao::{area_poligono, caixa, recortar, se_sobrepoe};
use crate::tin::{AvisosTin, Tin, cota_no_triangulo, dobro_area};

/// O que a colagem cortou, descartou e encontrou.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AvisosColagem {
    /// Triângulos da base que tocam a superfície colada e foram recortados.
    pub triangulos_cortados: usize,
    /// Pedaços de recorte com área em planta até `tol::AREA`, descartados.
    pub pedacos_descartados: usize,
    /// Vértices de recorte da base sobre a borda da superfície colada cuja cota foi trocada pela
    /// dela, com diferença acima de `tol::COMPRIMENTO`; aproximado.
    pub pontos_ajustados_na_borda: usize,
    /// Pontos inseridos em arestas de triângulos vizinhos para resolver junções em T (um vértice
    /// no meio da aresta sem par de outro triângulo); conta uma vez por triângulo e aresta.
    pub juncoes_resolvidas: usize,
    /// Junções em T que ficaram na malha colada depois de `PASSADAS_JUNCOES` passadas (pares de
    /// aresta sem par e vértice no interior dela). Não dão erro; a exportação avisa.
    pub juncoes_restantes: usize,
    /// Avisos da montagem da TIN final.
    pub tin: AvisosTin,
}

/// Cola `sobre` em `base` (o Paste Surface do Civil 3D): dentro da planta de `sobre` vale
/// `sobre`; fora, `base`. O resultado fica na origem de `sobre`.
///
/// Erros:
/// - [`ErroCivil::AreaInconsistente`] se `sobre` tiver triângulos que se sobrepõem em planta;
/// - `EntradaInvalida` (comprimento) se a conversão de origem ou o índice de face não couberem.
pub fn colar(base: &Tin, sobre: &Tin) -> Result<(Tin, AvisosColagem), ErroCivil> {
    let origem = sobre.origem();
    let base = base.na_origem(origem)?;
    if se_sobrepoe(sobre, None) {
        return Err(ErroCivil::AreaInconsistente);
    }
    let mut avisos = AvisosColagem::default();
    let mut ajustados: HashSet<(u64, u64)> = HashSet::new();
    let mut tri: Vec<[Ponto3; 3]> = sobre.lista_de_triangulos().to_vec();
    for t in base.lista_de_triangulos() {
        let [a, b, c] = *t;
        let vertices = [a.xy(), b.xy(), c.xy()];
        let candidatos = caixa(&vertices)
            .map(|cx| sobre.grade().candidatos_retangulo(&cx))
            .unwrap_or_default();
        if candidatos.is_empty() {
            tri.push(cotar_triangulo(t, sobre, &mut ajustados));
            continue;
        }
        let mut pecas: Vec<Vec<Ponto2>> = vec![vertices.to_vec()];
        for k in candidatos {
            let Some(s) = sobre.triangulo(k) else {
                continue;
            };
            let mut proximas = Vec::new();
            for peca in &pecas {
                proximas.extend(subtrair(peca, s, &mut avisos.pedacos_descartados));
            }
            pecas = proximas;
        }
        if intacto(&pecas, &vertices) {
            tri.push(cotar_triangulo(t, sobre, &mut ajustados));
            continue;
        }
        avisos.triangulos_cortados += 1;
        for peca in &pecas {
            let Some(&p0) = peca.first() else {
                continue;
            };
            let resto = peca.get(1..).unwrap_or(&[]);
            for par in resto.windows(2) {
                if let [pi, pj] = par {
                    tri.push([
                        cotar(t, sobre, p0, &mut ajustados),
                        cotar(t, sobre, *pi, &mut ajustados),
                        cotar(t, sobre, *pj, &mut ajustados),
                    ]);
                }
            }
        }
    }
    avisos.pontos_ajustados_na_borda = ajustados.len();
    let (tin, av, juncoes, restantes) = soldar_e_conformar(origem, &tri)?;
    avisos.juncoes_resolvidas = juncoes;
    avisos.juncoes_restantes = restantes;
    avisos.tin = av;
    Ok((tin, avisos))
}

/// Solda vértices próximos, descarta faces degeneradas, resolve junções em T e monta a [`Tin`].
///
/// Os triângulos de entrada `tri` devem estar em coordenada local relativa a `origem`.
/// Devolve `(tin, avisos_tin, juncoes_resolvidas, juncoes_restantes)`.
pub(crate) fn soldar_e_conformar(
    origem: Origem,
    tri: &[[Ponto3; 3]],
) -> Result<(Tin, AvisosTin, usize, usize), ErroCivil> {
    // solda por bits de x, y, z locais, com zero negativo trocado por zero; depois, ponto a até
    // tol::SOLDA_PLANTA em planta (qualquer cota) de um já visto vira o mesmo ponto, com a cota
    // que `cotar` deu ao primeiro visto (a grade olha a célula do ponto e as 8 vizinhas)
    let celula = |p: &Ponto3| {
        (
            (p.x / tol::SOLDA_PLANTA).floor() as i64,
            (p.y / tol::SOLDA_PLANTA).floor() as i64,
        )
    };
    let mut indice: HashMap<(u64, u64, u64), usize> = HashMap::new();
    let mut grade: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let mut locais: Vec<Ponto3> = Vec::new();
    let mut globais: Vec<Ponto3> = Vec::new();
    let mut faces: Vec<[u32; 3]> = Vec::with_capacity(tri.len());
    for t in tri {
        let mut face = [0_u32; 3];
        for (slot, p) in face.iter_mut().zip(t) {
            let chave = (
                sem_zero(p.x).to_bits(),
                sem_zero(p.y).to_bits(),
                sem_zero(p.z).to_bits(),
            );
            let n = match indice.get(&chave) {
                Some(&n) => n,
                None => {
                    let (cx, cy) = celula(p);
                    let vizinhos =
                        (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (cx + dx, cy + dy)));
                    let achado = vizinhos
                        .filter_map(|c| grade.get(&c))
                        .flatten()
                        .copied()
                        .find(|&m| {
                            locais
                                .get(m)
                                .is_some_and(|q| p.xy().distancia(q.xy()) <= tol::SOLDA_PLANTA)
                        });
                    let n = match achado {
                        Some(m) => m,
                        None => {
                            let n = globais.len();
                            globais.push(origem.para_global(*p));
                            locais.push(*p);
                            grade.entry((cx, cy)).or_default().push(n);
                            n
                        }
                    };
                    indice.insert(chave, n);
                    n
                }
            };
            *slot = u32::try_from(n).map_err(|_| fora_da_faixa())?;
        }
        faces.push(face);
    }
    // faces que a `Tin` descartaria (índice repetido da solda, ou área em planta abaixo de
    // tol::AREA, a mesma regra de `Tin::de_triangulos`) saem ANTES das junções em T; se saíssem
    // depois, na carga da `Tin`, deixariam fendas sem par que ninguém conserta
    let xy_soldados: Vec<Ponto2> = locais.iter().map(|p| p.xy()).collect();
    let faces: Vec<[u32; 3]> = faces
        .into_iter()
        .filter(|&[i, j, k]| {
            match (
                no(&xy_soldados, i),
                no(&xy_soldados, j),
                no(&xy_soldados, k),
            ) {
                (Some(a), Some(b), Some(c)) => 0.5 * dobro_area(a, b, c).abs() >= tol::AREA,
                _ => true,
            }
        })
        .collect();
    let (faces, juncoes, restantes) = resolver_juncoes_t(&faces, &locais);
    let (tin, av) = Tin::de_triangulos(origem, &globais, &faces)?;
    Ok((tin, av, juncoes, restantes))
}

/// Passadas de inserção de vértices em arestas antes de desistir.
const PASSADAS_JUNCOES: usize = 3;

/// Resolve as junções em T da malha colada. A passada insere cada vértice que cai no meio de uma
/// aresta sem par de outro triângulo, e o triângulo vira polígono convexo, triangulado por corte
/// de orelha. Devolve as faces, o número de pontos inseridos em arestas e o de junções que ficaram
/// (contadas por `contar_juncoes` no fim). Não dá erro: o que ficar é avisado na exportação.
fn resolver_juncoes_t(faces: &[[u32; 3]], pontos: &[Ponto3]) -> (Vec<[u32; 3]>, usize, usize) {
    let mut atuais = faces.to_vec();
    let mut inseridos = 0;
    for _ in 0..PASSADAS_JUNCOES {
        let (novas, n) = passada_juncoes(pontos, &atuais);
        if n == 0 {
            break;
        }
        atuais = novas;
        inseridos += n;
    }
    let restantes = contar_juncoes(pontos, &atuais);
    (atuais, inseridos, restantes)
}

/// Ponto de planta do índice `i` da lista, ou `None` se o índice não existe.
fn no(xy: &[Ponto2], i: u32) -> Option<Ponto2> {
    xy.get(usize::try_from(i).ok()?).copied()
}

/// Arestas (a, b) da malha, uma vez cada, como aparecem nos triângulos.
fn arestas_da_malha(faces: &[[u32; 3]]) -> HashSet<(u32, u32)> {
    faces
        .iter()
        .flat_map(|&[i, j, k]| [(i, j), (j, k), (k, i)])
        .collect()
}

/// Arestas sem par (a, b sem b, a na malha), em ordem.
fn arestas_sem_par(arestas: &HashSet<(u32, u32)>) -> Vec<(u32, u32)> {
    let mut sem_par: Vec<(u32, u32)> = arestas
        .iter()
        .filter(|&&(a, b)| !arestas.contains(&(b, a)))
        .copied()
        .collect();
    sem_par.sort_unstable();
    sem_par
}

/// Comprimento médio das arestas da malha: o lado da célula da grade de vértices.
fn media_das_arestas(xy: &[Ponto2], arestas: &HashSet<(u32, u32)>) -> f64 {
    let soma: f64 = arestas
        .iter()
        .filter_map(|&(a, b)| Some(no(xy, a)?.distancia(no(xy, b)?)))
        .sum();
    soma / arestas.len().max(1) as f64
}

/// Célula da grade de vértices de lado `media`.
fn celula_da_grade(p: Ponto2, media: f64) -> (i64, i64) {
    ((p.x / media).floor() as i64, (p.y / media).floor() as i64)
}

/// Grade dos vértices usados pelas faces, por célula de lado `media`.
fn grade_de_vertices(
    xy: &[Ponto2],
    faces: &[[u32; 3]],
    media: f64,
) -> HashMap<(i64, i64), Vec<u32>> {
    let usados: HashSet<u32> = faces.iter().flatten().copied().collect();
    let mut grade: HashMap<(i64, i64), Vec<u32>> = HashMap::new();
    for i in usados {
        if let Some(p) = no(xy, i) {
            grade.entry(celula_da_grade(p, media)).or_default().push(i);
        }
    }
    grade
}

/// Vértices da malha no interior da aresta `(a, b)` (sem as pontas), a até
/// `10 · tol::SOLDA_PLANTA` da reta, com parâmetro `t` em (ε, 1 − ε): devolve `(t, vértice)`
/// ordenados por `t`.
fn vertices_na_aresta(
    xy: &[Ponto2],
    grade: &HashMap<(i64, i64), Vec<u32>>,
    media: f64,
    a: u32,
    b: u32,
) -> Vec<(f64, u32)> {
    let (Some(pa), Some(pb)) = (no(xy, a), no(xy, b)) else {
        return Vec::new();
    };
    let (ex, ey) = (pb.x - pa.x, pb.y - pa.y);
    let comprimento = pa.distancia(pb);
    if comprimento <= 0.0 {
        return Vec::new();
    }
    // amostras a cada meia célula: todo vértice a até um lado de célula do segmento cai nas
    // 3 × 3 células em volta de alguma amostra
    let passos = (comprimento / (media / 2.0)).ceil() as usize + 1;
    let mut candidatos: Vec<u32> = Vec::new();
    for s in 0..=passos {
        let f = s as f64 / passos as f64;
        let (cx, cy) = celula_da_grade(Ponto2::novo(pa.x + ex * f, pa.y + ey * f), media);
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(lista) = grade.get(&(cx + dx, cy + dy)) {
                    candidatos.extend(lista.iter().copied());
                }
            }
        }
    }
    candidatos.sort_unstable();
    candidatos.dedup();
    let eps = tol::SOLDA_PLANTA / comprimento;
    let mut achados: Vec<(f64, u32)> = Vec::new();
    for v in candidatos {
        if v == a || v == b {
            continue;
        }
        let Some(pv) = no(xy, v) else {
            continue;
        };
        let (wx, wy) = (pv.x - pa.x, pv.y - pa.y);
        let t = (wx * ex + wy * ey) / (comprimento * comprimento);
        let distancia = (ex * wy - ey * wx).abs() / comprimento;
        // distância à reta: até 10 solda de planta (vértice que a malha já tem, com erro de
        // arredondamento na interseção)
        if distancia <= tol::SOLDA_PLANTA * 10.0 && t > eps && t < 1.0 - eps {
            achados.push((t, v));
        }
    }
    achados.sort_by(|p, q| p.0.total_cmp(&q.0));
    achados
}

/// Número de junções que restam na malha: pares (aresta sem par, vértice no interior dela).
fn contar_juncoes(pontos: &[Ponto3], faces: &[[u32; 3]]) -> usize {
    let xy: Vec<Ponto2> = pontos.iter().map(|p| p.xy()).collect();
    let arestas = arestas_da_malha(faces);
    let media = media_das_arestas(&xy, &arestas);
    if !(media.is_finite() && media > 0.0) {
        return 0;
    }
    let grade = grade_de_vertices(&xy, faces, media);
    arestas_sem_par(&arestas)
        .into_iter()
        .map(|(a, b)| vertices_na_aresta(&xy, &grade, media, a, b).len())
        .sum()
}

/// Uma passada: para cada aresta sem par, acha os vértices no interior dela e refaz o triângulo
/// com eles. Devolve as faces e o número de pontos inseridos. Um triângulo que não tem corte de
/// orelha com área acima de `tol::AREA` fica como está (a junção resta, e `contar_juncoes` a
/// conta).
fn passada_juncoes(pontos: &[Ponto3], faces: &[[u32; 3]]) -> (Vec<[u32; 3]>, usize) {
    let xy: Vec<Ponto2> = pontos.iter().map(|p| p.xy()).collect();
    let arestas = arestas_da_malha(faces);
    let media = media_das_arestas(&xy, &arestas);
    if !(media.is_finite() && media > 0.0) {
        return (faces.to_vec(), 0);
    }
    let grade = grade_de_vertices(&xy, faces, media);
    let mut novas: Vec<[u32; 3]> = Vec::with_capacity(faces.len());
    let mut inseridos = 0;
    for &[i, j, k] in faces {
        let lados = [(i, j), (j, k), (k, i)];
        let por_lado: Vec<Vec<u32>> = lados
            .iter()
            .map(|&(a, b)| {
                if arestas.contains(&(b, a)) {
                    Vec::new()
                } else {
                    vertices_na_aresta(&xy, &grade, media, a, b)
                        .into_iter()
                        .map(|(_, v)| v)
                        .collect()
                }
            })
            .collect();
        let n: usize = por_lado.iter().map(Vec::len).sum();
        if n == 0 {
            novas.push([i, j, k]);
            continue;
        }
        // anel: a, pontos de ab, b, pontos de bc, c, pontos de ca
        let mut anel: Vec<u32> = Vec::with_capacity(n + 3);
        for ((a, _), pts) in lados.iter().zip(&por_lado) {
            anel.push(*a);
            anel.extend(pts.iter().copied());
        }
        match cortar_orelhas(&xy, &anel) {
            Ok(tris) => {
                inseridos += n;
                novas.extend(tris);
            }
            Err(_) => novas.push([i, j, k]),
        }
    }
    (novas, inseridos)
}

/// Triangula o polígono convexo `anel` (anti-horário, com vértices colineares nas arestas) por
/// corte de orelha: a cada passo corta a orelha de maior área, só com área acima de `tol::AREA`
/// (triângulo menor que isso some na carga de `Tin::de_triangulos` e deixaria um buraco). Uma
/// orelha só vale se o que sobra também tem área acima de `tol::AREA`: cortar o ápice de um
/// triângulo com pontos numa aresta deixa esses pontos colineares.
fn cortar_orelhas(xy: &[Ponto2], anel: &[u32]) -> Result<Vec<[u32; 3]>, ErroCivil> {
    let sem_orelha = || ErroCivil::Degenerada(Degeneracao::TrianguloDegenerado);
    let area = |a: u32, b: u32, c: u32| -> Option<f64> {
        Some(0.5 * dobro_area(no(xy, a)?, no(xy, b)?, no(xy, c)?))
    };
    let mut anel = anel.to_vec();
    let mut saida: Vec<[u32; 3]> = Vec::with_capacity(anel.len().saturating_sub(2));
    while anel.len() > 3 {
        let n = anel.len();
        let contorno: Vec<Ponto2> = anel.iter().filter_map(|&i| no(xy, i)).collect();
        let total = area_poligono(&contorno);
        let mut melhor: Option<(usize, f64)> = None;
        for i in 0..n {
            let (Some(&a), Some(&b), Some(&c)) = (
                anel.get((i + n - 1) % n),
                anel.get(i),
                anel.get((i + 1) % n),
            ) else {
                continue;
            };
            let Some(ar) = area(a, b, c) else {
                continue;
            };
            if ar > tol::AREA && total - ar > tol::AREA && melhor.is_none_or(|(_, m)| ar > m) {
                melhor = Some((i, ar));
            }
        }
        let Some((i, _)) = melhor else {
            return Err(sem_orelha());
        };
        let (Some(&a), Some(&b), Some(&c)) = (
            anel.get((i + n - 1) % n),
            anel.get(i),
            anel.get((i + 1) % n),
        ) else {
            return Err(sem_orelha());
        };
        saida.push([a, b, c]);
        anel.remove(i);
    }
    match anel.as_slice() {
        [a, b, c] if area(*a, *b, *c).is_some_and(|ar| ar > tol::AREA) => {
            saida.push([*a, *b, *c]);
            Ok(saida)
        }
        _ => Err(sem_orelha()),
    }
}

fn fora_da_faixa() -> ErroCivil {
    ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(Grandeza::Comprimento))
}

/// Zero negativo vira zero (para a chave da solda e dos ajustes na borda).
fn sem_zero(v: f64) -> f64 {
    if v.abs() > 0.0 { v } else { 0.0 }
}

/// Indica se a lista de pedaços é o próprio triângulo da base, bit a bit, sem corte.
fn intacto(pecas: &[Vec<Ponto2>], vertices: &[Ponto2; 3]) -> bool {
    match pecas {
        [unica] => {
            unica.len() == 3
                && unica
                    .iter()
                    .zip(vertices)
                    .all(|(p, q)| p.x.to_bits() == q.x.to_bits() && p.y.to_bits() == q.y.to_bits())
        }
        _ => false,
    }
}

/// Todo vértice que sai da colagem (pedaço recortado ou triângulo intacto) passa por aqui: a
/// cota é a da superfície colada, se ela tem o ponto; senão, a da base.
fn cotar_triangulo(
    t: &[Ponto3; 3],
    sobre: &Tin,
    ajustados: &mut HashSet<(u64, u64)>,
) -> [Ponto3; 3] {
    let [a, b, c] = *t;
    [
        cotar(t, sobre, a.xy(), ajustados),
        cotar(t, sobre, b.xy(), ajustados),
        cotar(t, sobre, c.xy(), ajustados),
    ]
}

/// Cota de um vértice de pedaço: a da superfície colada, se ela tem o ponto (dentro, na borda
/// ou a até `tol::COMPRIMENTO` dela); senão, a da base no ponto. Conta o ajuste na borda se a
/// cota da colada difere da base além de `tol::COMPRIMENTO`.
fn cotar(t: &[Ponto3; 3], sobre: &Tin, q: Ponto2, ajustados: &mut HashSet<(u64, u64)>) -> Ponto3 {
    let zb = cota_da_base(t, q);
    let z = match sobre.cota(q) {
        Some(zs) => {
            if (zs - zb).abs() > tol::COMPRIMENTO {
                ajustados.insert((sem_zero(q.x).to_bits(), sem_zero(q.y).to_bits()));
            }
            zs
        }
        None => zb,
    };
    Ponto3::novo(q.x, q.y, z)
}

/// Cota da base em `q`: a própria cota do vértice de `t` quando `q` é um deles (bit a bit),
/// para que o mesmo ponto de planta tenha a mesma cota em todos os triângulos; senão, a do
/// plano de `t` (`cota_no_triangulo`).
fn cota_da_base(t: &[Ponto3; 3], q: Ponto2) -> f64 {
    t.iter()
        .find(|v| v.x.to_bits() == q.x.to_bits() && v.y.to_bits() == q.y.to_bits())
        .map_or_else(|| cota_no_triangulo(t, q), |v| v.z)
}

/// Diferença `poli` menos o triângulo anti-horário `s`, em pedaços convexos anti-horários.
/// Sem interseção de área positiva com `s`, devolve `poli` sem mudança. Pedaços com área
/// até `tol::AREA` são descartados e contados em `descartados`.
fn subtrair(poli: &[Ponto2], s: &[Ponto3; 3], descartados: &mut usize) -> Vec<Vec<Ponto2>> {
    let [a, b, c] = *s;
    let arestas = [(a.xy(), b.xy()), (b.xy(), c.xy()), (c.xy(), a.xy())];
    let mut dentro = poli.to_vec();
    for (u, v) in arestas {
        let e = v - u;
        dentro = recortar(&dentro, |p| e.vetorial(p - u));
    }
    if dentro.len() < 3 || area_poligono(&dentro) <= 0.0 {
        return vec![poli.to_vec()];
    }
    let mut resto = poli.to_vec();
    let mut saida = Vec::new();
    for (u, v) in arestas {
        let e = v - u;
        // lado de fora da aresta
        let fora = recortar(&resto, |p| -e.vetorial(p - u));
        if fora.len() >= 3 {
            let area = area_poligono(&fora);
            if area > tol::AREA {
                saida.push(fora);
            } else if area > 0.0 {
                *descartados += 1;
            }
        }
        // lado de dentro da aresta: o que sobra fica dentro de `s` e sai
        resto = recortar(&resto, |p| e.vetorial(p - u));
        if resto.len() < 3 || area_poligono(&resto) <= tol::AREA {
            break;
        }
    }
    saida
}

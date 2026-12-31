//! Peça da vista: a malha de entrada, as normais exatas por canto e as arestas (N3, N4, A1, A2 do
//! protótipo `forma_vista.py`, classe `Peca`).
//!
//! `PecaForma::nova` confere a malha, tira a origem de trabalho, descarta triângulo de vértice
//! repetido, vira a malha se o volume sair negativo e mede: volume, arestas abertas e vivas, flecha
//! (por face), faces aproximadas e desvio da malha em cada face. A normal de cada canto vem da
//! fórmula da face (N1), com o sinal da malha (N3); sem fórmula ou no ponto indefinido, vem da média
//! dos triângulos da mesma face (N4), e a face fica `aproximada`. Guarda também o que a vista usa:
//! vértices sem a origem, triângulos virados, face de cada triângulo, normais de canto, arestas entre
//! faces e faces planas.

use std::collections::HashMap;

use civil_base::tol;

use super::superficie::{V3, cruz, escala, norma, produto, soma, sub, unitaria};
use super::{ErroFormaVista, SuperficieFace};

/// Limite de origem: acima disto em módulo, a peça sai de uma origem de trabalho (metros). Era 10 000 m
/// (M1 da revisão): com coordenadas de obra logo abaixo disso a origem não saía e o volume errava.
pub(crate) const ORIGEM_ACIMA_DE_M: f64 = 100.0;

/// Módulo máximo de um vértice já sem a origem de trabalho, em metros: acima disto a conta de volume,
/// de corte e de cotas estoura. Coordenada de arquivo grande (UTM, milhões de metros) passa, porque a
/// origem a tira antes (M2 da revisão).
const LIMITE_VERTICE_M: f64 = 1e6;

/// Malha de entrada da peça: vértices, triângulos, face de cada triângulo e superfície de cada face.
/// Os vértices têm de vir soldados (o mesmo ponto com o mesmo índice): senão toda aresta fica aberta e
/// sai desenhada (M6 da revisão).
///
/// A malha tem de ser de UM sólido já unido, como o CAD entrega. Isto é obrigação de quem chama
/// (decisão do gerente, revisão 2): o código não une sólidos. Se vierem sólidos separados encostados,
/// o corte sai com a junta desenhada (a borda entre as duas peças aparece como contorno); se vierem
/// sólidos que se atravessam, a área e o volume contam a parte comum em dobro (dois cubos de 2 m
/// sobrepostos dão 8,0 m² onde o certo é 7,0). Nenhum dos dois casos é tratado aqui.
#[derive(Debug, Clone, PartialEq)]
pub struct MalhaForma {
    /// Vértices, em metros (coordenadas do arquivo).
    pub vertices: Vec<[f64; 3]>,
    /// Triângulos, com índices em `vertices`.
    pub triangulos: Vec<[usize; 3]>,
    /// Face de cada triângulo (índice em `superficies`).
    pub face_do_triangulo: Vec<usize>,
    /// Superfície de cada face.
    pub superficies: Vec<SuperficieFace>,
}

impl MalhaForma {
    /// A mesma malha com `t` somado a cada vértice e a cada superfície (translação do sólido do CAD, em metros).
    /// Ponto de superfície ganha `t`; direção não muda; na spline, `x·w` ganha `w·t`, e `w` não muda.
    pub fn com_translacao(&self, t: [f64; 3]) -> MalhaForma {
        let [tx, ty, tz] = t;
        let o = [-tx, -ty, -tz];
        MalhaForma {
            vertices: self
                .vertices
                .iter()
                .map(|&[x, y, z]| [x + tx, y + ty, z + tz])
                .collect(),
            triangulos: self.triangulos.clone(),
            face_do_triangulo: self.face_do_triangulo.clone(),
            superficies: self.superficies.iter().map(|s| s.deslocada(o)).collect(),
        }
    }
}

/// Peça pronta para as vistas: as medidas da Parte 1 (volume, arestas, flecha, faces, desvio) e o
/// que a vista usa (vértices sem a origem, triângulos virados, normais de canto, arestas e faces
/// planas).
#[derive(Debug, Clone, PartialEq)]
pub struct PecaForma {
    origem: [f64; 3],
    volume: f64,
    abertas: usize,
    pub(crate) flecha: Vec<f64>,
    aproximadas: Vec<bool>,
    desvio: Vec<f64>,
    /// Vértices da peça, em metros, já sem a origem de trabalho.
    pub(crate) vertices: Vec<V3>,
    /// Triângulos já virados para fora, com índices em `vertices` (sem os de vértice repetido).
    pub(crate) triangulos: Vec<[usize; 3]>,
    /// Face de cada triângulo de `triangulos`.
    pub(crate) face_do_triangulo: Vec<usize>,
    /// Normal exata de cada canto de cada triângulo (N1, N3, N4).
    pub(crate) normais: Vec<[V3; 3]>,
    /// Arestas entre faces (A1), na ordem de aparição; `viva` diz se é desenhada (A2).
    pub(crate) arestas: Vec<Aresta>,
    /// `true` para as faces de plano (`SuperficieFace::Plano`).
    pub(crate) plana: Vec<bool>,
    /// Superfície de cada face, já sem a origem de trabalho (A9: `com_sinal` no corte).
    pub(crate) sup: Vec<SuperficieFace>,
}

/// Aresta entre triângulos (A1), com as pontas, o ângulo das normais (A2) e se é viva.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Aresta {
    /// Pontas da aresta, `(menor, maior)`, em número de vértice.
    pub(crate) chave: (usize, usize),
    /// `(triângulo, canto do vértice menor, canto do vértice maior)`, na ordem em que aparecem.
    pub(crate) entradas: Vec<(usize, usize, usize)>,
    /// Face de cada entrada.
    pub(crate) faces: Vec<usize>,
    /// Maior ângulo, em graus, nas duas pontas; `None` se a aresta não tem dois triângulos.
    pub(crate) angulo: Option<f64>,
    /// `true` se a aresta é desenhada (viva).
    pub(crate) viva: bool,
}

/// Resultado da análise de uma peça já sem origem.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Analise {
    /// Volume em módulo, em m³.
    pub(crate) volume: f64,
    /// Vértices sem a origem de trabalho, em metros.
    pub(crate) vertices: Vec<V3>,
    /// Triângulos já virados para fora.
    pub(crate) triangulos: Vec<[usize; 3]>,
    /// Face de cada triângulo.
    pub(crate) face_do_triangulo: Vec<usize>,
    /// Normal exata de cada canto de cada triângulo.
    pub(crate) normais: Vec<[V3; 3]>,
    /// Arestas de faces (A1) na ordem de aparição; as que não são de dois triângulos da mesma face.
    pub(crate) arestas: Vec<Aresta>,
    /// Arestas com número de triângulos diferente de 2, entre todas as arestas da malha.
    pub(crate) abertas: usize,
    /// Arestas com número PAR de triângulos em que a ida `(a, b)` e a volta `(b, a)` não aparecem o
    /// mesmo número de vezes: faces de sentidos misturados (K4). Malha toda virada não conta.
    pub(crate) misturadas: usize,
    /// Maior distância da corda à superfície, por face, em metros (A4, na conta da flecha).
    pub(crate) flecha: Vec<f64>,
    /// Faces com normal aproximada (sem leitor ou com normal indefinida na malha).
    pub(crate) aproximadas: Vec<bool>,
    /// Maior distância dos vértices da malha à superfície, por face, em metros.
    pub(crate) desvio: Vec<f64>,
}

/// Vértice `i` (0, 1 ou 2) de um triângulo.
fn canto(tri: [usize; 3], i: usize) -> usize {
    let [a, b, c] = tri;
    match i % 3 {
        0 => a,
        1 => b,
        _ => c,
    }
}

/// Canto `i` de um triângulo de pontos.
fn canto_v3(xt: [V3; 3], i: usize) -> V3 {
    let [a, b, c] = xt;
    match i % 3 {
        0 => a,
        1 => b,
        _ => c,
    }
}

/// Ponto `i` da lista, em metros; índice inexistente vira a origem (não acontece depois da conferência).
fn ponto(p: &[V3], i: usize) -> V3 {
    p.get(i).copied().unwrap_or([0.0; 3])
}

/// Normal do canto `i` do triângulo `t`.
fn normal_do_canto(nc: &[[V3; 3]], t: usize, i: usize) -> V3 {
    nc.get(t).map(|c| canto_v3(*c, i)).unwrap_or([0.0; 3])
}

/// Maior ângulo, em graus, entre as normais exatas das duas faces nas duas pontas da aresta (A2).
/// `v` tem dois triângulos: `(t, i, j)` e `(u, h, g)`, com `i`/`h` nos vértices menores.
pub(crate) fn angulo_da_aresta(nc: &[[V3; 3]], v: &[(usize, usize, usize)]) -> f64 {
    let (Some(&(t, i, j)), Some(&(u, h, g))) = (v.first(), v.get(1)) else {
        return 0.0;
    };
    let mut maior = f64::NEG_INFINITY;
    for (x, y) in [(i, h), (j, g)] {
        let d = norma(sub(normal_do_canto(nc, t, x), normal_do_canto(nc, u, y)));
        let graus = 2.0 * (d / 2.0).min(1.0).asin().to_degrees();
        maior = maior.max(graus);
    }
    maior
}

/// Normais exatas por canto (N1, N3, N4), de um triângulo da face `tf[t]`.
/// Devolve `(NC, aproximada por face, desvio por face)`. Os triângulos de cada face são agrupados
/// uma vez, na ordem dos triângulos (não se varre a malha inteira por face).
pub(crate) fn normais_de_canto(
    p: &[V3],
    tri: &[[usize; 3]],
    tf: &[usize],
    sup: &[SuperficieFace],
) -> (Vec<[V3; 3]>, Vec<bool>, Vec<f64>) {
    let x: Vec<[V3; 3]> = tri
        .iter()
        .map(|t| {
            [
                ponto(p, canto(*t, 0)),
                ponto(p, canto(*t, 1)),
                ponto(p, canto(*t, 2)),
            ]
        })
        .collect();
    let un: Vec<V3> = x
        .iter()
        .map(|xt| {
            let [a, b, c] = *xt;
            unitaria(cruz(sub(b, a), sub(c, a)))
        })
        .collect();
    let mut por_face: Vec<Vec<usize>> = vec![Vec::new(); sup.len()];
    for (t, &f) in tf.iter().enumerate() {
        if let Some(lista) = por_face.get_mut(f) {
            lista.push(t);
        }
    }
    let mut nc: Vec<[V3; 3]> = vec![[[0.0; 3]; 3]; tri.len()];
    let mut aprox = vec![false; sup.len()];
    let mut desvio = vec![0.0_f64; sup.len()];
    for (j, s) in sup.iter().enumerate() {
        let sem_leitor = matches!(s, SuperficieFace::SemLeitor);
        let ts: &[usize] = por_face.get(j).map(Vec::as_slice).unwrap_or(&[]);
        if ts.is_empty() {
            if let Some(a) = aprox.get_mut(j) {
                *a = sem_leitor;
            }
            continue;
        }
        let mut vs: Vec<usize> = ts
            .iter()
            .flat_map(|&t| tri.get(t).copied().unwrap_or([0; 3]))
            .collect();
        vs.sort_unstable();
        vs.dedup();
        let posicao = |v: usize| vs.binary_search(&v).unwrap_or(0);
        // Média dos triângulos da face em volta de cada vértice, com peso do ângulo (N4).
        let mut med = vec![[0.0_f64; 3]; vs.len()];
        for i in 0..3 {
            for &t in ts {
                let xt = x.get(t).copied().unwrap_or([[0.0; 3]; 3]);
                let xi = canto_v3(xt, i);
                let a = unitaria(sub(canto_v3(xt, i + 1), xi));
                let b = unitaria(sub(canto_v3(xt, i + 2), xi));
                let ang = produto(a, b).clamp(-1.0, 1.0).acos();
                let k = posicao(canto(tri.get(t).copied().unwrap_or([0; 3]), i));
                let uno = un.get(t).copied().unwrap_or([0.0; 3]);
                if let Some(m) = med.get_mut(k) {
                    *m = soma(*m, escala(uno, ang));
                }
            }
        }
        for m in med.iter_mut() {
            *m = unitaria(*m);
        }
        // Normal exata, uma vez por (face, vértice) (N1). Sem leitor, vale a média (N4).
        let mut exata: Vec<Option<V3>> = vec![None; vs.len()];
        let mut maior_desvio = 0.0_f64;
        if !sem_leitor {
            // A grade de amostras da spline sai uma vez por face (K6c), não por vértice.
            let grade = s.amostras_da_face();
            for (k, v) in vs.iter().enumerate() {
                if let Some((n, d)) = s.normal_e_distancia_com(ponto(p, *v), &grade) {
                    maior_desvio = maior_desvio.max(d);
                    if let Some(slot) = exata.get_mut(k) {
                        *slot = n;
                    }
                }
            }
        }
        let normais: Vec<V3> = exata
            .iter()
            .zip(med.iter())
            .map(|(e, m)| e.unwrap_or(*m))
            .collect();
        if sem_leitor {
            if let Some(a) = aprox.get_mut(j) {
                *a = true;
            }
        } else if let Some(d) = desvio.get_mut(j) {
            *d = maior_desvio;
        }
        // Sinal pela malha (N3): a normal vira para o lado do triângulo.
        for &t in ts {
            let tr = tri.get(t).copied().unwrap_or([0; 3]);
            let uno = un.get(t).copied().unwrap_or([0.0; 3]);
            let corner = |i: usize| {
                let c = normais
                    .get(posicao(canto(tr, i)))
                    .copied()
                    .unwrap_or([0.0; 3]);
                let sinal = if produto(c, uno) < 0.0 { -1.0 } else { 1.0 };
                escala(c, sinal)
            };
            let novo = [corner(0), corner(1), corner(2)];
            if let Some(slot) = nc.get_mut(t) {
                *slot = novo;
            }
        }
    }
    (nc, aprox, desvio)
}

/// Análise completa de uma malha já conferida e sem origem: N1 a N4, A1 e A2, medidas.
/// `p` são os vértices sem a origem de trabalho; a análise os devolve junto, para a vista.
pub(crate) fn calcular(
    p: Vec<V3>,
    mut tri: Vec<[usize; 3]>,
    tf: Vec<usize>,
    sup: &[SuperficieFace],
) -> Analise {
    let vol = tri
        .iter()
        .map(|t| {
            produto(
                ponto(&p, canto(*t, 0)),
                cruz(ponto(&p, canto(*t, 1)), ponto(&p, canto(*t, 2))),
            )
        })
        .sum::<f64>()
        / 6.0;
    if vol < 0.0 {
        for t in tri.iter_mut() {
            let [a, b, c] = *t;
            *t = [a, c, b];
        }
    }
    let (nc, aprox, desvio) = normais_de_canto(&p, &tri, &tf, sup);

    // Arestas por chave (menor, maior), na ordem de aparição (`cont` do protótipo).
    type Ordem = Vec<((usize, usize), Vec<(usize, usize, usize)>)>;
    let mut ordem: Ordem = Vec::new();
    let mut indice: HashMap<(usize, usize), usize> = HashMap::new();
    for (t, tr) in tri.iter().enumerate() {
        for i in 0..3 {
            let j = (i + 1) % 3;
            let (a, b) = (canto(*tr, i), canto(*tr, j));
            let chave = (a.min(b), a.max(b));
            let entrada = if a < b { (t, i, j) } else { (t, j, i) };
            match indice.get(&chave) {
                Some(&k) => {
                    if let Some((_, v)) = ordem.get_mut(k) {
                        v.push(entrada);
                    }
                }
                None => {
                    indice.insert(chave, ordem.len());
                    ordem.push((chave, vec![entrada]));
                }
            }
        }
    }
    let abertas = ordem.iter().filter(|(_, v)| v.len() != 2).count();
    let mut sentidos: HashMap<(usize, usize), usize> = HashMap::new();
    for tr in &tri {
        for i in 0..3 {
            let chave = (canto(*tr, i), canto(*tr, (i + 1) % 3));
            *sentidos.entry(chave).or_insert(0) += 1;
        }
    }
    let misturadas = ordem
        .iter()
        .filter(|(chave, v)| {
            let ida = sentidos.get(&(chave.0, chave.1)).copied().unwrap_or(0);
            let volta = sentidos.get(&(chave.1, chave.0)).copied().unwrap_or(0);
            v.len() % 2 == 0 && ida != volta
        })
        .count();
    let mut arestas = Vec::new();
    for (chave, v) in &ordem {
        let faces: Vec<usize> = v
            .iter()
            .map(|(t, _, _)| tf.get(*t).copied().unwrap_or(0))
            .collect();
        if matches!(faces.as_slice(), [a, b] if a == b) {
            continue;
        }
        let (angulo, viva) = if v.len() == 2 {
            let g = angulo_da_aresta(&nc, v);
            let limite = if faces
                .iter()
                .any(|f| aprox.get(*f).copied().unwrap_or(false))
            {
                tol::ARESTA_LISA_APROXIMADA_GRAUS
            } else {
                tol::ARESTA_LISA_GRAUS
            };
            (Some(g), g > limite)
        } else {
            (None, true)
        };
        arestas.push(Aresta {
            chave: *chave,
            entradas: v.clone(),
            faces,
            angulo,
            viva,
        });
    }

    // Flecha por face: maior distância da corda à superfície, por aresta de triângulo (A4 do protótipo).
    let mut flecha = vec![0.0_f64; sup.len()];
    for (t, tr) in tri.iter().enumerate() {
        let f = tf.get(t).copied().unwrap_or(0);
        for i in 0..3 {
            let j = (i + 1) % 3;
            let e = sub(ponto(&p, canto(*tr, j)), ponto(&p, canto(*tr, i)));
            let na = normal_do_canto(&nc, t, i);
            let nb = normal_do_canto(&nc, t, j);
            let l = escala(
                soma(escala(na, -produto(e, na)), escala(nb, produto(e, nb))),
                0.125,
            );
            if let Some(slot) = flecha.get_mut(f) {
                *slot = slot.max(norma(l));
            }
        }
    }

    Analise {
        volume: vol.abs(),
        vertices: p,
        triangulos: tri,
        face_do_triangulo: tf,
        normais: nc,
        arestas,
        abertas,
        misturadas,
        flecha,
        aproximadas: aprox,
        desvio,
    }
}

/// Confere a malha, tira a origem e analisa. Devolve a origem e a análise (`nova` do protótipo).
pub(crate) fn analisar(malha: &MalhaForma) -> Result<([f64; 3], Analise), ErroFormaVista> {
    if malha.face_do_triangulo.len() != malha.triangulos.len() {
        return Err(ErroFormaVista::TamanhosDiferentes);
    }
    // Triângulo com vértice repetido sai antes de tudo, com a face dele.
    let uteis: Vec<(usize, [usize; 3], usize)> = malha
        .triangulos
        .iter()
        .zip(malha.face_do_triangulo.iter())
        .enumerate()
        .filter_map(|(t, (tri, f))| {
            let [a, b, c] = *tri;
            if a == b || b == c || a == c {
                None
            } else {
                Some((t, *tri, *f))
            }
        })
        .collect();
    let nv = malha.vertices.len();
    for (t, tri, _) in &uteis {
        if tri.iter().any(|&v| v >= nv) {
            return Err(ErroFormaVista::VerticeInexistente { triangulo: *t });
        }
    }
    for (t, _, f) in &uteis {
        if *f >= malha.superficies.len() {
            return Err(ErroFormaVista::FaceInexistente { triangulo: *t });
        }
    }
    for (k, v) in malha.vertices.iter().enumerate() {
        if !v.iter().all(|c| c.is_finite()) {
            return Err(ErroFormaVista::CoordenadaNaoFinita { vertice: k });
        }
    }
    for (j, s) in malha.superficies.iter().enumerate() {
        if !s.valida() {
            return Err(ErroFormaVista::SuperficieInvalida { face: j });
        }
    }
    if uteis.is_empty() {
        return Err(ErroFormaVista::MalhaVazia);
    }

    // Origem de trabalho: só para coordenadas grandes (UTM).
    let m = malha
        .vertices
        .iter()
        .flat_map(|v| v.iter())
        .fold(0.0_f64, |acc, c| acc.max(c.abs()));
    let mut origem = [0.0_f64; 3];
    if m > ORIGEM_ACIMA_DE_M {
        for (eixo, o) in origem.iter_mut().enumerate() {
            let menor = malha
                .vertices
                .iter()
                .map(|v| v.get(eixo).copied().unwrap_or(0.0))
                .fold(f64::INFINITY, f64::min);
            *o = menor.floor();
        }
    }
    let p: Vec<V3> = malha.vertices.iter().map(|v| sub(*v, origem)).collect();
    for (k, v) in p.iter().enumerate() {
        if norma(*v) > LIMITE_VERTICE_M {
            return Err(ErroFormaVista::CoordenadaNaoFinita { vertice: k });
        }
    }
    let sup: Vec<SuperficieFace> = malha
        .superficies
        .iter()
        .map(|s| s.deslocada(origem))
        .collect();
    let tri: Vec<[usize; 3]> = uteis.iter().map(|(_, t, _)| *t).collect();
    let tf: Vec<usize> = uteis.iter().map(|(_, _, f)| *f).collect();
    let analise = calcular(p, tri, tf, &sup);
    if analise.misturadas > 0 {
        return Err(ErroFormaVista::FacesEmSentidosMisturados {
            arestas: analise.misturadas,
        });
    }
    Ok((origem, analise))
}

impl PecaForma {
    /// Confere a malha e mede a peça (`Peca.__init__` do protótipo, com a origem de trabalho).
    pub fn nova(malha: &MalhaForma) -> Result<PecaForma, ErroFormaVista> {
        let (origem, an) = analisar(malha)?;
        let plana = malha.superficies.iter().map(|s| s.plana()).collect();
        let sup = malha
            .superficies
            .iter()
            .map(|s| s.deslocada(origem))
            .collect();
        Ok(PecaForma {
            origem,
            volume: an.volume,
            abertas: an.abertas,
            flecha: an.flecha,
            aproximadas: an.aproximadas,
            desvio: an.desvio,
            vertices: an.vertices,
            triangulos: an.triangulos,
            face_do_triangulo: an.face_do_triangulo,
            normais: an.normais,
            arestas: an.arestas,
            plana,
            sup,
        })
    }

    /// Origem de trabalho, em metros (zero para peça perto da origem do arquivo).
    pub fn origem(&self) -> [f64; 3] {
        self.origem
    }

    /// Volume da peça, em metros cúbicos (módulo).
    pub fn volume_m3(&self) -> f64 {
        self.volume
    }

    /// Arestas com número de triângulos diferente de 2.
    pub fn arestas_abertas(&self) -> usize {
        self.abertas
    }

    /// Arestas desenhadas (vivas).
    pub fn arestas_vivas(&self) -> usize {
        self.arestas.iter().filter(|a| a.viva).count()
    }

    /// Maior flecha da peça, em metros: o máximo das flechas por face.
    pub fn flecha_maxima_m(&self) -> f64 {
        self.flecha.iter().copied().fold(0.0_f64, f64::max)
    }

    /// Uma marca por face: `true` se a normal da face é aproximada.
    pub fn faces_aproximadas(&self) -> &[bool] {
        &self.aproximadas
    }

    /// Por face, a maior distância dos vértices da malha à superfície, em metros. O plugin deve recusar
    /// (ou tratar como sem leitor) a face com desvio acima de 1e-3 m; a malha do CAD real mede menos
    /// de 1e-6 (K8 da revisão).
    pub fn desvio_das_faces_m(&self) -> &[f64] {
        &self.desvio
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::forma_vista::comum;

    /// Converte o arquivo dourado para a malha da vista (sem nada além do tipo).
    fn malha_de(arq: &comum::Peca) -> MalhaForma {
        MalhaForma {
            vertices: arq.vertices.clone(),
            triangulos: arq.triangulos.clone(),
            face_do_triangulo: arq.faces.clone(),
            superficies: arq.superficies.iter().map(sup_de).collect(),
        }
    }

    fn sup_de(s: &comum::Sup) -> SuperficieFace {
        match s {
            comum::Sup::Plano { ponto, normal } => SuperficieFace::Plano {
                ponto: *ponto,
                normal: *normal,
            },
            comum::Sup::Cone {
                centro,
                eixo,
                raio,
                seno_semi,
                cos_semi,
            } => SuperficieFace::Cone {
                centro: *centro,
                eixo: *eixo,
                raio: *raio,
                seno_semi: *seno_semi,
                cos_semi: *cos_semi,
            },
            comum::Sup::Esfera { centro, raio } => SuperficieFace::Esfera {
                centro: *centro,
                raio: *raio,
            },
            comum::Sup::Toro {
                centro,
                normal,
                raio_maior,
                raio_menor,
            } => SuperficieFace::Toro {
                centro: *centro,
                normal: *normal,
                raio_maior: *raio_maior,
                raio_menor: *raio_menor,
            },
            comum::Sup::Spline {
                grau_u,
                grau_v,
                nu,
                nv,
                u_nos,
                v_nos,
                pontos,
            } => SuperficieFace::Spline(super::super::SplineRacional {
                grau_u: *grau_u,
                grau_v: *grau_v,
                nu: *nu,
                nv: *nv,
                u_nos: u_nos.clone(),
                v_nos: v_nos.clone(),
                pontos: pontos.clone(),
            }),
            comum::Sup::SemLeitor => SuperficieFace::SemLeitor,
        }
    }

    #[test]
    fn t9_pares_lisos_e_vivos() {
        let casos = [
            ("retangulo_arredondado", 8, 16),
            ("ancora", 2, 17),
            ("tomada", 12, 82),
            ("cilindro_cone", 0, 3),
            ("rampa_10", 0, 9),
            ("duas_caixas", 0, 12),
        ];
        for (nome, liso_esp, vivo_esp) in casos {
            let arq = comum::carregar(nome);
            let (_, an) = analisar(&malha_de(&arq)).expect("malha válida");
            assert!(
                an.arestas.iter().all(|a| a.entradas.len() == 2),
                "{nome}: aresta com outro número de triângulos"
            );
            // Maior ângulo por par de faces (sorted), como o T9 do protótipo.
            let mut pares: HashMap<(usize, usize), f64> = HashMap::new();
            for a in &an.arestas {
                let (f, g) = match a.faces.as_slice() {
                    [f, g] => (*f.min(g), *f.max(g)),
                    _ => continue,
                };
                let ang = a.angulo.expect("aresta de dois triângulos");
                let e = pares.entry((f, g)).or_insert(f64::NEG_INFINITY);
                *e = e.max(ang);
            }
            let maximos: Vec<f64> = pares.values().copied().collect();
            let lisos: Vec<f64> = maximos
                .iter()
                .copied()
                .filter(|m| *m <= tol::ARESTA_LISA_GRAUS)
                .collect();
            let vivos: Vec<f64> = maximos
                .iter()
                .copied()
                .filter(|m| *m > tol::ARESTA_LISA_GRAUS)
                .collect();
            let maior_liso = lisos.iter().copied().fold(0.0_f64, f64::max);
            let menor_vivo = vivos.iter().copied().fold(f64::INFINITY, f64::min);
            assert_eq!(
                (lisos.len(), vivos.len()),
                (liso_esp, vivo_esp),
                "{nome}: pares lisos e vivos"
            );
            assert!(maior_liso < 1e-6, "{nome}: liso até {maior_liso:e} grau");
            assert!(menor_vivo > 7.0, "{nome}: vivo de {menor_vivo} grau");
            assert!(
                an.aproximadas.iter().all(|a| !a),
                "{nome}: há face aproximada"
            );
            let desvio_max = an.desvio.iter().copied().fold(0.0_f64, f64::max);
            assert!(desvio_max < 1e-6, "{nome}: desvio {desvio_max:e}");
        }
    }

    #[test]
    fn aresta_lisa_numa_ponta_e_viva() {
        // Duas faces que coincidem numa ponta (ângulo 0) e divergem na outra (90 graus).
        let n_a = [1.0, 0.0, 0.0];
        let n_b = [0.0, 1.0, 0.0];
        let n_c = [0.0, 0.0, 1.0];
        let z = [0.0, 0.0, 0.0];
        let nc = vec![[n_a, n_b, z], [n_a, n_c, z]];
        let v = [(0, 0, 1), (1, 0, 1)];
        assert!((angulo_da_aresta(&nc, &v) - 90.0).abs() <= 1e-9);
        let nc_trocada = vec![[n_a, n_b, z], [n_c, n_b, z]];
        assert!((angulo_da_aresta(&nc_trocada, &v) - 90.0).abs() <= 1e-9);
        assert!(angulo_da_aresta(&nc, &v) > tol::ARESTA_LISA_GRAUS);
    }
}

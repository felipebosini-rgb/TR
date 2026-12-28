//! Sólido livre de concreto: malha de faces planas e curvas (vinda do CAD, com polígonos possivelmente não
//! convexos) transformada em malha triangular fechada, volume e área de fôrma por classe de face.
//!
//! Regra da fôrma (decisão do Felipe, 26/12/2026): laterais, tetos e toda curva contam; topo, piso, fundo
//! no terreno e inclinada até 45° não contam. Logo, a inclinada de mais de 45° voltada para cima conta
//! (íngreme) e a voltada para baixo conta como teto. A regra segue `forma.py` do protótipo, com uma
//! diferença: a classe usa a normal do plano do CAD que casou, e não a dos vértices, para que a peça girada
//! no desenho saia com a mesma fôrma.

use std::collections::HashMap;
use std::f64::consts::FRAC_PI_4;

use civil_base::tol;

use crate::ErroBim;
use crate::geometria::{MalhaBim, volume_malha_fechada};

/// Número máximo de triângulos de um sólido livre (malha triangulada que sai do CAD).
pub const MAX_TRIANGULOS_SOLIDO: usize = 100_000;
/// Número máximo de lados de uma face do sólido livre (a triangulação por orelhas é cúbica no número de lados).
pub const MAX_LADOS_FACE: usize = 1000;

/// Plano de uma face plana do sólido, vindo do CAD: um ponto e a normal (normalizada na entrada).
#[derive(Debug, Clone, PartialEq)]
pub struct PlanoFace {
    /// Ponto do plano `[x, y, z]` (m).
    pub ponto: [f64; 3],
    /// Normal do plano (adimensional; `preparar_solido` a normaliza).
    pub normal: [f64; 3],
}

/// Áreas de fôrma (m²) do sólido por classe de face.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AreasForma {
    /// Faces planas verticais (parede, `|nz|` até a folga vertical).
    pub vertical: f64,
    /// Faces planas viradas para baixo, exceto o fundo no terreno (inclui a inclinada virada para baixo).
    pub teto: f64,
    /// Faces que não são planas (curvas), para cima ou para baixo.
    pub curva: f64,
    /// Faces planas inclinadas mais de 45° (íngremes).
    pub inclinada_ingreme: f64,
    /// Faces planas inclinadas até 45° (suaves; 45° exatos são suaves).
    pub inclinada_suave: f64,
    /// Faces planas viradas para cima (topo).
    pub topo: f64,
    /// Face plana virada para baixo na cota do terreno (fundo).
    pub fundo: f64,
}

impl AreasForma {
    /// Área de fôrma (m²): vertical + teto + curva + inclinada íngreme.
    pub fn forma_m2(&self) -> f64 {
        self.vertical + self.teto + self.curva + self.inclinada_ingreme
    }

    /// Soma das sete classes (m²).
    pub fn total_m2(&self) -> f64 {
        self.vertical
            + self.teto
            + self.curva
            + self.inclinada_ingreme
            + self.inclinada_suave
            + self.topo
            + self.fundo
    }
}

/// Sólido preparado: malha fechada com normais para fora, volume (m³) e áreas por classe.
#[derive(Debug, Clone, PartialEq)]
pub struct SolidoPreparado {
    /// Malha triangular fechada; os vértices são os do CAD, sem deslocamento.
    pub malha: MalhaBim,
    /// Volume (m³) pelos polígonos (não pela malha triangulada).
    pub volume_m3: f64,
    /// Áreas de fôrma por classe de face.
    pub areas: AreasForma,
}

/// Classe de uma face do sólido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Classe {
    Curva,
    Vertical,
    Teto,
    Fundo,
    Topo,
    Suave,
    Ingreme,
}

type Vetor = [f64; 3];

fn sub(a: Vetor, b: Vetor) -> Vetor {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn escala(a: Vetor, f: f64) -> Vetor {
    [a[0] * f, a[1] * f, a[2] * f]
}

fn dot(a: Vetor, b: Vetor) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cruz(a: Vetor, b: Vetor) -> Vetor {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norma(a: Vetor) -> f64 {
    dot(a, a).sqrt()
}

fn finito(a: Vetor) -> bool {
    a.iter().all(|v| v.is_finite())
}

fn geo(mensagem: impl Into<String>) -> ErroBim {
    ErroBim::GeometriaDegenerada {
        mensagem: mensagem.into(),
    }
}

/// Canto mínimo e máximo da caixa envolvente dos vértices.
fn caixa(vertices: &[Vetor]) -> (Vetor, Vetor) {
    let mut minimo = [f64::INFINITY; 3];
    let mut maximo = [f64::NEG_INFINITY; 3];
    for &[x, y, z] in vertices {
        minimo = [minimo[0].min(x), minimo[1].min(y), minimo[2].min(z)];
        maximo = [maximo[0].max(x), maximo[1].max(y), maximo[2].max(z)];
    }
    (minimo, maximo)
}

/// Pontos do polígono, na ordem dele, já em coordenadas relativas.
fn pontos(poli: &[usize], rel: &[Vetor]) -> Vec<Vetor> {
    poli.iter().filter_map(|&i| rel.get(i).copied()).collect()
}

/// Volume (sem o 1/6) do polígono por leque a partir do 1º vértice (relativo à origem).
fn volume_poligono(pts: &[Vetor]) -> f64 {
    let Some(&p0) = pts.first() else {
        return 0.0;
    };
    let mut soma = 0.0;
    for (i, &pi) in pts.iter().enumerate().skip(1) {
        if let Some(&pj) = pts.get(i + 1) {
            soma += dot(p0, cruz(pi, pj));
        }
    }
    soma
}

/// Normal de Newell (vetor área, sem normalizar) do polígono.
fn normal_newell(pts: &[Vetor]) -> Vetor {
    let mut soma = [0.0; 3];
    for (&p, &q) in pts.iter().zip(pts.iter().cycle().skip(1)) {
        let c = cruz(p, q);
        soma = [soma[0] + c[0], soma[1] + c[1], soma[2] + c[2]];
    }
    escala(soma, 0.5)
}

/// Triangulação em leque a partir do 1º vértice (faces degeneradas): `k - 2` triângulos.
fn leque(poli: &[usize]) -> Vec<[usize; 3]> {
    let mut saida = Vec::new();
    if let Some((&primeiro, resto)) = poli.split_first() {
        for w in resto.windows(2) {
            if let [a, b] = w {
                saida.push([primeiro, *a, *b]);
            }
        }
    }
    saida
}

/// Número de arestas dirigidas sem par: uma por chave `(a, b)` cujo número de ocorrências difere do de
/// `(b, a)`. Vale para as faces do CAD e para os triângulos da malha; o fechamento exige zero.
fn arestas_sem_par<'a>(faces: impl Iterator<Item = &'a [usize]>) -> usize {
    let mut contagem: HashMap<(usize, usize), usize> = HashMap::new();
    for poli in faces {
        for (&a, &b) in poli.iter().zip(poli.iter().cycle().skip(1)) {
            *contagem.entry((a, b)).or_insert(0) += 1;
        }
    }
    contagem
        .iter()
        .filter(|&(&(a, b), &n_ab)| n_ab != contagem.get(&(b, a)).copied().unwrap_or(0))
        .count()
}

/// Classe de uma face: plana (com um plano do CAD que casa com ela) ou curva. Para a plana, a normal usada é
/// a do plano que casou (o de maior `|n·w|` entre os que casam), com o sinal de `n·w`: o ruído dos vértices
/// não entra na inclinação.
fn classificar(
    normal: Vetor,
    pts: &[Vetor],
    planos: &[(Vetor, Vetor)],
    folga: f64,
    fundo_no_terreno: bool,
) -> Classe {
    let mut casado: Option<(f64, Vetor)> = None;
    for &(r, w) in planos {
        let d = dot(normal, w);
        let casa = (d.abs() - 1.0).abs() < tol::PARALELO_SOLIDO
            && pts.iter().all(|&p| dot(sub(p, r), w).abs() < folga);
        if casa && casado.is_none_or(|(maior, _)| d.abs() > maior) {
            let orientado = if d < 0.0 { escala(w, -1.0) } else { w };
            casado = Some((d.abs(), orientado));
        }
    }
    let Some((_, w)) = casado else {
        return Classe::Curva;
    };
    let nz = w[2];
    if nz.abs() <= tol::VERTICAL_SOLIDO {
        return Classe::Vertical;
    }
    if nz < 0.0 {
        let fundo = nz < -1.0 + tol::PARALELO_SOLIDO
            && fundo_no_terreno
            && pts.iter().all(|p| p[2] < folga);
        return if fundo { Classe::Fundo } else { Classe::Teto };
    }
    if nz >= 1.0 - tol::PARALELO_SOLIDO {
        return Classe::Topo;
    }
    if nz >= FRAC_PI_4.cos() - tol::PARALELO_SOLIDO {
        Classe::Suave
    } else {
        Classe::Ingreme
    }
}

fn acumular(areas: &mut AreasForma, classe: Classe, area: f64) {
    match classe {
        Classe::Curva => areas.curva += area,
        Classe::Vertical => areas.vertical += area,
        Classe::Teto => areas.teto += area,
        Classe::Fundo => areas.fundo += area,
        Classe::Topo => areas.topo += area,
        Classe::Suave => areas.inclinada_suave += area,
        Classe::Ingreme => areas.inclinada_ingreme += area,
    }
}

/// Projeção 2D de um ponto, no plano coordenado em que a normal é maior (`k` = 0, 1 ou 2).
fn projecao(p: Vetor, k: usize) -> [f64; 2] {
    match k {
        0 => [p[1], p[2]],
        1 => [p[2], p[0]],
        _ => [p[0], p[1]],
    }
}

/// Dobro da área orientada do triângulo `abc` no sentido `s` (positivo se anti-horário).
fn area2d(a: [f64; 2], b: [f64; 2], c: [f64; 2], s: f64) -> f64 {
    let [ax, ay] = a;
    let [bx, by] = b;
    let [cx, cy] = c;
    s * ((bx - ax) * (cy - ay) - (by - ay) * (cx - ax))
}

/// Indica se `p` está dentro do triângulo `abc` ou na borda (tolerância `tol::AREA_INTERSECAO`).
fn dentro_ou_borda(p: [f64; 2], a: [f64; 2], b: [f64; 2], c: [f64; 2], s: f64) -> bool {
    let eps = tol::AREA_INTERSECAO;
    area2d(a, b, p, s) >= -eps && area2d(b, c, p, s) >= -eps && area2d(c, a, p, s) >= -eps
}

/// Maior lado do triângulo `abc` no plano de projeção.
fn lado_maximo(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    let lado = |p: [f64; 2], q: [f64; 2]| (q[0] - p[0]).hypot(q[1] - p[1]);
    lado(a, b).max(lado(b, c)).max(lado(c, a))
}

/// Triangula uma face por orelhas, sem tirar vértice colinear (ele é de outro polígono vizinho).
/// Polígono de 3 vértices vai direto. Usa a normal de Newell `n` para escolher o plano e o sentido.
///
/// Sem orelha válida, tira o vértice de menor `|área2|` entre os que têm `|área2| ≤ ruido · maior lado`:
/// é vértice quase na reta, de ruído da coordenada. O triângulo de área nula entra na malha, que precisa
/// fechar. Sem nenhum vértice assim, a face não tem como ser triangulada: erro.
fn triangular(
    poli: &[usize],
    pts: &[Vetor],
    n: Vetor,
    ruido: f64,
) -> Result<Vec<[usize; 3]>, ErroBim> {
    let lados = poli.len();
    let k = if n[0].abs() >= n[1].abs() && n[0].abs() >= n[2].abs() {
        0
    } else if n[1].abs() >= n[2].abs() {
        1
    } else {
        2
    };
    let nk = match k {
        0 => n[0],
        1 => n[1],
        _ => n[2],
    };
    let s = if nk > 0.0 { 1.0 } else { -1.0 };
    let pts2: Vec<[f64; 2]> = pts.iter().map(|&p| projecao(p, k)).collect();
    let global = |loc: usize| -> Result<usize, ErroBim> {
        poli.get(loc)
            .copied()
            .ok_or_else(|| geo(format!("índice local {loc} fora da face de {lados} lados")))
    };

    let mut restantes: Vec<usize> = (0..lados).collect();
    let mut saida = Vec::with_capacity(lados.saturating_sub(2));
    while restantes.len() > 3 {
        let m = restantes.len();
        let mut melhor: Option<(f64, usize)> = None;
        let mut quase_reta: Option<(f64, usize)> = None;
        for pos in 0..m {
            let (Some(&ia), Some(&ib), Some(&ic)) = (
                restantes.get((pos + m - 1) % m),
                restantes.get(pos),
                restantes.get((pos + 1) % m),
            ) else {
                continue;
            };
            let (Some(&a), Some(&b), Some(&c)) = (pts2.get(ia), pts2.get(ib), pts2.get(ic)) else {
                continue;
            };
            let ar = area2d(a, b, c, s);
            let l = lado_maximo(a, b, c);
            if ar.abs() <= ruido * l && quase_reta.is_none_or(|(am, _)| ar.abs() < am) {
                quase_reta = Some((ar.abs(), pos));
            }
            if ar <= tol::AREA_INTERSECAO {
                continue;
            }
            // Compara vértices (índice da face), não posições: um vértice repetido na face (ponte de furo) é o
            // mesmo ponto e não bloqueia a orelha.
            let (Some(&ga), Some(&gb), Some(&gc)) = (poli.get(ia), poli.get(ib), poli.get(ic))
            else {
                continue;
            };
            let vazio = !restantes.iter().any(|&j| {
                let Some(&gj) = poli.get(j) else {
                    return false;
                };
                gj != ga
                    && gj != gb
                    && gj != gc
                    && pts2.get(j).is_some_and(|&p| dentro_ou_borda(p, a, b, c, s))
            });
            if !vazio {
                continue;
            }
            let g = ar / (l * l);
            if melhor.is_none_or(|(gm, _)| g > gm) {
                melhor = Some((g, pos));
            }
        }
        let pos = match (melhor, quase_reta) {
            (Some((_, pos)), _) | (None, Some((_, pos))) => pos,
            (None, None) => {
                return Err(geo(format!(
                    "face de {lados} lados sem orelha válida: não dá para triangular"
                )));
            }
        };
        let (Some(&ia), Some(&ib), Some(&ic)) = (
            restantes.get((pos + m - 1) % m),
            restantes.get(pos),
            restantes.get((pos + 1) % m),
        ) else {
            return Err(geo("índice de orelha inválido na triangulação"));
        };
        saida.push([global(ia)?, global(ib)?, global(ic)?]);
        restantes.remove(pos);
    }
    match restantes.as_slice() {
        [a, b, c] => saida.push([global(*a)?, global(*b)?, global(*c)?]),
        _ => return Err(geo("triangulação da face não sobrou com três vértices")),
    }
    Ok(saida)
}

/// Prepara um sólido livre a partir da malha do CAD: valida, fecha, orienta para fora, classifica as faces
/// pela regra da fôrma e triangula. Os vértices de `vertices` são os da malha devolvida, sem deslocamento.
///
/// `poligonos` são índices em `vertices` (a partir de 0), possivelmente não convexos; `planos` são os
/// planos das faces planas do CAD; `fundo_no_terreno` diz se a face plana virada para baixo na cota mínima
/// é o fundo da peça (não conta na fôrma).
pub fn preparar_solido(
    vertices: &[[f64; 3]],
    poligonos: &[Vec<usize>],
    planos: &[PlanoFace],
    fundo_no_terreno: bool,
) -> Result<SolidoPreparado, ErroBim> {
    // a. Recusas de entrada, e o número de triângulos previsto (Σ(lados − 2)) antes de triangular.
    if poligonos.is_empty() {
        return Err(geo("o sólido não tem polígonos (nenhuma face)"));
    }
    let mut triangulos_previstos = 0usize;
    for (k, poli) in poligonos.iter().enumerate() {
        if poli.len() < 3 {
            return Err(geo(format!(
                "polígono {k} tem {} vértices; exige pelo menos 3",
                poli.len()
            )));
        }
        if poli.len() > MAX_LADOS_FACE {
            return Err(geo(format!(
                "polígono {k} tem {} lados; o limite é {MAX_LADOS_FACE}",
                poli.len()
            )));
        }
        for &i in poli {
            if i >= vertices.len() {
                return Err(geo(format!(
                    "polígono {k} usa o vértice {i}, fora dos {} vértices",
                    vertices.len()
                )));
            }
        }
        triangulos_previstos += poli.len().saturating_sub(2);
    }
    if triangulos_previstos > MAX_TRIANGULOS_SOLIDO {
        return Err(geo(format!(
            "sólido com {triangulos_previstos} triângulos; o limite é {MAX_TRIANGULOS_SOLIDO}"
        )));
    }
    for (k, p) in vertices.iter().enumerate() {
        if !finito(*p) {
            return Err(geo(format!("vértice {k} tem coordenada não finita")));
        }
    }
    let mut planos_unitarios = Vec::with_capacity(planos.len());
    for (k, pl) in planos.iter().enumerate() {
        if !finito(pl.ponto) || !finito(pl.normal) {
            return Err(geo(format!("plano {k} tem ponto ou normal não finito")));
        }
        let m = norma(pl.normal);
        if m <= tol::PARALELO_SOLIDO {
            return Err(geo(format!("plano {k} tem normal nula")));
        }
        planos_unitarios.push((pl.ponto, escala(pl.normal, 1.0 / m)));
    }

    // c. Fechamento: cada aresta dirigida (a, b) precisa da (b, a) com o mesmo número de vezes.
    let sem_par = arestas_sem_par(poligonos.iter().map(Vec::as_slice));
    if sem_par > 0 {
        return Err(geo(format!("malha aberta: {sem_par} arestas sem par")));
    }

    // b. Coordenadas relativas ao canto mínimo da caixa dos vértices USADOS por alguma face (UTM perde casas
    // no produto vetorial; vértice solto não entra na caixa nem na conta).
    let usados: Vec<Vetor> = poligonos
        .iter()
        .flatten()
        .filter_map(|&i| vertices.get(i).copied())
        .collect();
    let (minimo, maximo) = caixa(&usados);
    let tam = norma(sub(maximo, minimo));
    let folga = tol::PLANO_SOLIDO_RELATIVA * tam.max(1.0);
    let maior_abs = usados
        .iter()
        .flatten()
        .fold(0.0_f64, |m, &c| m.max(c.abs()));
    let ruido = tol::RUIDO_COORDENADA * f64::EPSILON * maior_abs.max(tam);
    let rel: Vec<Vetor> = vertices.iter().map(|&p| sub(p, minimo)).collect();
    let planos_rel: Vec<(Vetor, Vetor)> = planos_unitarios
        .iter()
        .map(|&(p, w)| (sub(p, minimo), w))
        .collect();

    // d. Volume assinado pelos polígonos; V < 0 inverte todos os sentidos.
    let mut soma_volume = 0.0;
    for poli in poligonos {
        soma_volume += volume_poligono(&pontos(poli, &rel));
    }
    let v_assinado = soma_volume / 6.0;
    if tol::nulo_volume(v_assinado) {
        return Err(geo(format!(
            "volume nulo: os polígonos não delimitam um sólido ({v_assinado} m³)"
        )));
    }
    let orientados: Vec<Vec<usize>> = if v_assinado < 0.0 {
        poligonos
            .iter()
            .map(|p| p.iter().rev().copied().collect())
            .collect()
    } else {
        poligonos.to_vec()
    };

    // e, f, g. Por polígono: área de Newell, classe da face e triangulação.
    let mut triangulos: Vec<[usize; 3]> = Vec::with_capacity(triangulos_previstos);
    let mut areas = AreasForma::default();
    for poli in &orientados {
        let pts = pontos(poli, &rel);
        let n = normal_newell(&pts);
        let area = norma(n);
        if area < tol::AREA_INTERSECAO {
            triangulos.extend(leque(poli));
            continue;
        }
        let normal = escala(n, 1.0 / area);
        let classe = classificar(normal, &pts, &planos_rel, folga, fundo_no_terreno);
        acumular(&mut areas, classe, area);
        triangulos.extend(triangular(poli, &pts, n, ruido)?);
    }

    // i. Volume dos polígonos, em módulo.
    Ok(SolidoPreparado {
        malha: MalhaBim {
            vertices: vertices.to_vec(),
            faces_triangulares: triangulos,
        },
        volume_m3: v_assinado.abs(),
        areas,
    })
}

/// Confere a malha de um sólido livre antes de usá-la: pelo menos 4 faces, índices dentro dos vértices,
/// vértices finitos, fechamento (toda aresta dirigida com par) e volume positivo acima de `tol::VOLUME`.
pub(crate) fn validar_malha_solido(malha: &MalhaBim) -> Result<(), ErroBim> {
    if malha.faces_triangulares.len() < 4 {
        return Err(geo(format!(
            "malha do sólido livre tem {} faces; exige pelo menos 4",
            malha.faces_triangulares.len()
        )));
    }
    for (k, p) in malha.vertices.iter().enumerate() {
        if !finito(*p) {
            return Err(geo(format!(
                "vértice {k} da malha tem coordenada não finita"
            )));
        }
    }
    let total = malha.vertices.len();
    for (f, tri) in malha.faces_triangulares.iter().enumerate() {
        for &i in tri {
            if i >= total {
                return Err(geo(format!(
                    "face {f} da malha usa o vértice {i}, fora dos {total} vértices"
                )));
            }
        }
    }
    let sem_par = arestas_sem_par(malha.faces_triangulares.iter().map(|t| t.as_slice()));
    if sem_par > 0 {
        return Err(geo(format!("malha aberta: {sem_par} arestas sem par")));
    }
    let volume = volume_malha_fechada(malha)?;
    if !volume.is_finite() || volume <= tol::VOLUME {
        return Err(geo(format!(
            "volume da malha do sólido livre não positivo ({volume} m³)"
        )));
    }
    Ok(())
}

/// Volume (m³), centroide e caixa dos vértices usados pelas faces de uma malha fechada. O centroide sai
/// pela divergência, em coordenadas relativas ao canto mínimo dos vértices usados.
pub(crate) fn centroide_e_caixa(
    malha: &MalhaBim,
    volume: f64,
) -> Result<(Vetor, Vetor, Vetor), ErroBim> {
    let pega = |i: usize| -> Result<Vetor, ErroBim> {
        malha
            .vertices
            .get(i)
            .copied()
            .ok_or_else(|| geo(format!("índice de vértice inválido na malha: {i}")))
    };
    let mut faces: Vec<[Vetor; 3]> = Vec::with_capacity(malha.faces_triangulares.len());
    for &[ia, ib, ic] in &malha.faces_triangulares {
        faces.push([pega(ia)?, pega(ib)?, pega(ic)?]);
    }
    let usados: Vec<Vetor> = faces.iter().flatten().copied().collect();
    let (minimo, maximo) = caixa(&usados);
    let mut acumulado = [0.0; 3];
    for [a, b, c] in &faces {
        let pa = sub(*a, minimo);
        let pb = sub(*b, minimo);
        let pc = sub(*c, minimo);
        let v_tet = dot(pa, cruz(pb, pc)) / 6.0;
        let soma = [
            pa[0] + pb[0] + pc[0],
            pa[1] + pb[1] + pc[1],
            pa[2] + pb[2] + pc[2],
        ];
        acumulado = [
            acumulado[0] + v_tet * soma[0],
            acumulado[1] + v_tet * soma[1],
            acumulado[2] + v_tet * soma[2],
        ];
    }
    let rel = escala(acumulado, 0.25 / volume);
    let centroide = [minimo[0] + rel[0], minimo[1] + rel[1], minimo[2] + rel[2]];
    Ok((centroide, minimo, maximo))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;

    /// Losango de lados de centenas de metros e meia altura 2^-50 (≈ 8,9e-16 m). Nenhum vértice é orelha (|área2|
    /// de cada um ≈ 5,3e-13, abaixo de `tol::AREA_INTERSECAO`): a face só se triangula pelo vértice quase na reta,
    /// que tem de caber em `ruido · maior lado`.
    #[test]
    fn face_quase_reta_so_triangula_se_cabe_no_ruido_vezes_o_maior_lado() {
        let e = 2f64.powi(-50);
        let pts: [Vetor; 4] = [
            [0.0, 0.0, 0.0],
            [300.0, e, 0.0],
            [600.0, 0.0, 0.0],
            [300.0, -e, 0.0],
        ];
        let n: Vetor = [0.0, 0.0, 1.0];
        let poli = [0usize, 1, 2, 3];
        // ruido · maior lado ≈ 3e-12 > 5,3e-13: o vértice quase na reta entra e a face sai em dois triângulos.
        let triangulos = triangular(&poli, &pts, n, 1e-14).expect("quase reta dentro do ruído");
        assert_eq!(triangulos.len(), 2);
        // ruido · maior lado ≈ 3e-14 < 5,3e-13: o mesmo vértice já não cabe, e a face é recusada.
        assert!(triangular(&poli, &pts, n, 1e-16).is_err());
    }
}

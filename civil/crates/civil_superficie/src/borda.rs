//! Borda externa da malha: os laços de aresta de borda de uma TIN, em planta. É onde a
//! superfície encontra o terreno (a linha de encontro da cava).

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use civil_base::{Ponto3, tol};

use crate::Superficie;
use crate::tin::Tin;

/// Identificador de vértice: os bits de `x` e `y` (a mesma chave que a envoltória usa).
type Chave = (u64, u64);

fn chave(p: Ponto3) -> Chave {
    (p.x.to_bits(), p.y.to_bits())
}

fn cmp_xy(a: &Ponto3, b: &Ponto3) -> Ordering {
    a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y))
}

/// Área em planta do laço (fórmula do polígono, em módulo).
fn area_em_planta(laco: &[Ponto3]) -> f64 {
    let soma: f64 = laco
        .iter()
        .zip(laco.iter().cycle().skip(1))
        .map(|(a, b)| a.x * b.y - b.x * a.y)
        .sum();
    0.5 * soma.abs()
}

/// Laços fechados da borda externa da malha, em coordenada local da `Tin`.
///
/// Uma aresta dirigida de triângulo vale na ordem dos vértices do triângulo (a `Tin` já
/// entrega os triângulos em sentido anti-horário em planta). Aresta de borda é a aresta cuja
/// inversa não existe. Cada laço começa no vértice de menor `(x, y)` e os laços saem
/// ordenados por esse primeiro ponto. Laço de área em planta `≤ tol::AREA` é descartado: é o
/// resto de uma junção em T interna (três arestas colineares).
///
/// Devolve `None` se algum vértice tem mais de uma aresta de borda saindo (junção em T
/// encostada na borda): quem chama não desenha a linha.
pub fn bordas_externas(tin: &Tin) -> Option<Vec<Vec<Ponto3>>> {
    let mut pontos: HashMap<Chave, Ponto3> = HashMap::new();
    let mut arestas: HashSet<(Chave, Chave)> = HashSet::new();
    for [a, b, c] in tin.triangulos() {
        for (u, v) in [(a, b), (b, c), (c, a)] {
            pontos.entry(chave(u)).or_insert(u);
            pontos.entry(chave(v)).or_insert(v);
            arestas.insert((chave(u), chave(v)));
        }
    }

    let mut saida: HashMap<Chave, Chave> = HashMap::new();
    for &(u, v) in &arestas {
        if !arestas.contains(&(v, u)) && saida.insert(u, v).is_some() {
            return None;
        }
    }

    let mut inicios: Vec<Chave> = saida.keys().copied().collect();
    inicios.sort_by(|a, b| match (pontos.get(a), pontos.get(b)) {
        (Some(p), Some(q)) => cmp_xy(p, q),
        _ => Ordering::Equal,
    });

    let mut visitados: HashSet<Chave> = HashSet::new();
    let mut lacos: Vec<Vec<Ponto3>> = Vec::new();
    for inicio in inicios {
        if visitados.contains(&inicio) {
            continue;
        }
        let mut laco: Vec<Ponto3> = Vec::new();
        let mut atual = inicio;
        loop {
            // a saída tem no máximo um vértice por chave: um laço que não volta ao início é
            // inconsistente (vértice repetido na cadeia), e não há laço a devolver
            if !visitados.insert(atual) {
                return None;
            }
            laco.push(*pontos.get(&atual)?);
            let prox = *saida.get(&atual)?;
            if prox == inicio {
                break;
            }
            atual = prox;
        }
        if area_em_planta(&laco) <= tol::AREA {
            continue;
        }
        let Some(i_min) = laco
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| cmp_xy(a, b))
            .map(|(i, _)| i)
        else {
            continue;
        };
        laco.rotate_left(i_min);
        lacos.push(laco);
    }

    lacos.sort_by(|a, b| match (a.first(), b.first()) {
        (Some(p), Some(q)) => cmp_xy(p, q),
        _ => Ordering::Equal,
    });
    Some(lacos)
}

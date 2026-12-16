//! Polilinha com arcos (bulge do DXF) convertida em cordas. Os arcos do contorno viram cordas
//! pela flecha (`2·acos(1 − flecha/R)` por corda), para que o arco e o polígono digitado com os
//! mesmos pontos deem o mesmo volume. O leque dos cantos da cava usa ângulo e passo.

use civil_base::{ErroCivil, Grandeza, Invalida, Ponto2, tol};

/// Teto próprio de cordas por arco. Só barra número absurdo (flecha minúscula em arco grande);
/// não é tolerância e não é o teto do leque (`MAX_PASSOS_LEQUE`, de 90).
const MAX_CORDAS_ARCO: usize = 720;

/// Vértice de uma polilinha, com o bulge do trecho que sai dele.
#[derive(Debug, Clone, Copy)]
pub struct VerticePolilinha {
    /// Posição em planta, em metros.
    pub ponto: Ponto2,
    /// Bulge do trecho `i → i+1` (`tan(θ/4)`; zero = reto). Com `fechada`, o do último
    /// vértice vale para o trecho `último → primeiro`.
    pub bulge: f64,
}

fn nao_finito(grandeza: Grandeza) -> ErroCivil {
    ErroCivil::EntradaInvalida(Invalida::NaoFinito(grandeza))
}

/// Converte a polilinha em pontos (vértices e intermediários dos arcos), na ordem.
///
/// `flecha` é a distância máxima, em metros, entre o arco e a corda que o aproxima. Um arco
/// com flecha `≤ flecha` vira uma corda só; senão `n = ceil(θ / (2·acos(1 − flecha/R)) − tol)`
/// cordas, entre 1 e `MAX_CORDAS_ARCO`. A saída não repete ponto em sequência (distância
/// `≤ tol::COMPRIMENTO`), inclusive o último com o primeiro quando `fechada`. Não reorienta a
/// polilinha.
///
/// Erros: coordenada ou bulge não finitos (`NaoFinito`), `flecha` não finita ou
/// `≤ tol::COMPRIMENTO` (`NaoFinito` / `NaoPositivo`), e menos de 3 pontos na saída quando
/// `fechada` ou menos de 2 quando aberta (`ElementosInsuficientes`).
pub fn cordas_da_polilinha(
    vertices: &[VerticePolilinha],
    fechada: bool,
    flecha: f64,
) -> Result<Vec<Ponto2>, ErroCivil> {
    if !flecha.is_finite() {
        return Err(nao_finito(Grandeza::Comprimento));
    }
    if flecha <= tol::COMPRIMENTO {
        return Err(ErroCivil::EntradaInvalida(Invalida::NaoPositivo(
            Grandeza::Comprimento,
        )));
    }
    if vertices.iter().any(|v| !v.ponto.e_finito()) {
        return Err(nao_finito(Grandeza::Comprimento));
    }
    if vertices.iter().any(|v| !v.bulge.is_finite()) {
        return Err(nao_finito(Grandeza::Angulo));
    }

    let n = vertices.len();
    let mut bruta: Vec<Ponto2> = Vec::with_capacity(n);
    for (i, v) in vertices.iter().enumerate() {
        bruta.push(v.ponto);
        let proximo = if fechada {
            vertices.get((i + 1) % n)
        } else {
            vertices.get(i + 1)
        };
        if let Some(prox) = proximo {
            arco_em_cordas(v.ponto, prox.ponto, v.bulge, flecha, &mut bruta);
        }
    }

    let mut pontos: Vec<Ponto2> = Vec::with_capacity(bruta.len());
    for p in bruta {
        if pontos
            .last()
            .is_none_or(|u| u.distancia(p) > tol::COMPRIMENTO)
        {
            pontos.push(p);
        }
    }
    if fechada
        && pontos.len() > 1
        && let (Some(primeiro), Some(ultimo)) = (pontos.first().copied(), pontos.last().copied())
        && primeiro.distancia(ultimo) <= tol::COMPRIMENTO
    {
        pontos.pop();
    }

    let minimo = if fechada { 3 } else { 2 };
    if pontos.len() < minimo {
        return Err(ErroCivil::EntradaInvalida(Invalida::ElementosInsuficientes));
    }
    Ok(pontos)
}

/// Empilha os intermediários do arco de `p0` a `p1` (sem `p0` nem `p1`). Reto (bulge ou corda
/// nulos, dentro de `tol`) e arco de flecha `≤ flecha` não empilham nada.
fn arco_em_cordas(p0: Ponto2, p1: Ponto2, bulge: f64, flecha: f64, saida: &mut Vec<Ponto2>) {
    let b = bulge.abs();
    let corda = p0.distancia(p1);
    if b <= tol::ANGULO || corda <= tol::COMPRIMENTO {
        return;
    }
    // flecha do arco: b·c/2 (metade da corda vezes o bulge)
    if b * corda / 2.0 <= flecha {
        return;
    }
    let raio = corda * (1.0 + b * b) / (4.0 * b);
    let theta = 4.0 * b.atan();
    let cos_arg = (1.0 - flecha / raio).clamp(-1.0, 1.0);
    let passo = 2.0 * cos_arg.acos();
    let cordas = if passo > tol::ANGULO {
        ((theta / passo - tol::ANGULO).ceil()).clamp(1.0, MAX_CORDAS_ARCO as f64) as usize
    } else {
        1
    };

    // centro: no meio da corda, deslocado ao longo da normal esquerda de p0→p1; o sinal de
    // (1 − b²)/(2b) põe o centro do lado oposto à barriga (bulge > 0: barriga à direita)
    let (mx, my) = (0.5 * (p0.x + p1.x), 0.5 * (p0.y + p1.y));
    let (nx, ny) = (-(p1.y - p0.y) / corda, (p1.x - p0.x) / corda);
    let deslocamento = 0.5 * corda * (1.0 - bulge * bulge) / (2.0 * bulge);
    let centro = Ponto2::novo(mx + nx * deslocamento, my + ny * deslocamento);
    let a0 = (p0.y - centro.y).atan2(p0.x - centro.x);
    let sentido = if bulge > 0.0 { 1.0 } else { -1.0 };
    for k in 1..cordas {
        let angulo = a0 + sentido * theta * (k as f64) / (cordas as f64);
        let (s, c) = angulo.sin_cos();
        saida.push(Ponto2::novo(centro.x + raio * c, centro.y + raio * s));
    }
}

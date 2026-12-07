//! Perfil (corte) da superfície ao longo de um segmento em planta.

use civil_base::{Degeneracao, ErroCivil, Grandeza, Invalida, Ponto2, Ponto3, Vetor2, tol};

use crate::tin::{Tin, contem_com_folga, cota_no_triangulo, distancia_ao_triangulo};

/// Polilinha em duas dimensões: x = distância desde o início do segmento (`a`) e
/// y = cota.
pub type Polilinha2 = Vec<Ponto2>;

/// Parte do segmento dentro de um triângulo: distâncias desde `a` e cotas nas pontas.
#[derive(Debug, Clone, Copy)]
struct Trecho {
    s0: f64,
    z0: f64,
    s1: f64,
    z1: f64,
}

/// Recorte do segmento `a + t d` (t em 0..=1) contra o triângulo anti-horário. Com
/// `atalho`, aresta paralela ao segmento (ângulo menor que [`tol::ANGULO`]) não limita `t`
/// e só exige que `a` fique a no máximo [`tol::COMPRIMENTO`] dela. Sem `atalho`, só a aresta
/// exatamente paralela (`n1` nulo) usa essa folga e não limita `t`. Devolve também se alguma
/// aresta foi tratada como paralela, caso em que o intervalo pode passar do que está a
/// [`tol::COMPRIMENTO`] do triângulo e precisa ser conferido nas pontas.
fn recorte(t: &[Ponto3; 3], a: Ponto2, d: Vetor2, atalho: bool) -> (Option<(f64, f64)>, bool) {
    let [p, q, r] = *t;
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    let mut usou = false;
    for (u, v) in [(p, q), (q, r), (r, p)] {
        let e = v.xy() - u.xy();
        // distância com sinal (vezes |e|) ao longo do segmento: n0 + t * n1 >= 0 é dentro
        let n0 = e.vetorial(a - u.xy());
        let n1 = e.vetorial(d);
        // `n1` nulo exige tratamento à parte só para não dividir por zero abaixo; o teste
        // `<= 0.0` sobre o módulo é o "igual a zero" exato, sem `==` em float.
        let paralelo = if atalho {
            n1.abs() <= tol::ANGULO * e.comprimento() * d.comprimento()
        } else {
            n1.abs() <= 0.0
        };
        if paralelo {
            usou = true;
            if n0 < -tol::COMPRIMENTO * e.comprimento() {
                return (None, usou);
            }
        } else if n1 > 0.0 {
            t0 = t0.max(-n0 / n1);
        } else {
            t1 = t1.min(-n0 / n1);
        }
    }
    ((t0 <= t1).then_some((t0, t1)), usou)
}

/// Aperta `[t0, t1]` ao conjunto de `t` cujo ponto do segmento fica a no máximo
/// [`tol::COMPRIMENTO`] do triângulo (conjunto convexo, pois a distância a um convexo é
/// convexa). Devolve `None` se esse conjunto for vazio dentro do intervalo.
///
/// As buscas (ternária e bisseções) param quando o comprimento real do intervalo,
/// `(hi - lo) * |d|`, fica abaixo de [`tol::COMPRIMENTO`] dividido por `FATOR_PARADA`, ou
/// ao atingir o teto de `PASSOS` iterações (que cobre o caso de intervalo que não
/// encolhe por falta de resolução em ponto flutuante).
fn apertar(t: &[Ponto3; 3], a: Ponto2, d: Vetor2, t0: f64, t1: f64) -> Option<(f64, f64)> {
    const PASSOS: u32 = 80;
    // as bordas ficam a menos de `tol::COMPRIMENTO / FATOR_PARADA` do limite exato, bem
    // abaixo da tolerância, sem pagar os ~80 passos fixos
    const FATOR_PARADA: f64 = 64.0;
    let parada = tol::COMPRIMENTO / FATOR_PARADA;
    let escala = d.comprimento();
    let em = |s: f64| Ponto2::novo(a.x + d.x * s, a.y + d.y * s);
    let dentro = |s: f64| contem_com_folga(t, em(s));
    if dentro(t0) && dentro(t1) {
        return Some((t0, t1));
    }
    // ponto de menor distância (busca ternária), de onde partem as buscas das bordas
    let dist = |s: f64| distancia_ao_triangulo(t, em(s));
    let (mut lo, mut hi) = (t0, t1);
    for _ in 0..PASSOS {
        if (hi - lo) * escala < parada {
            break;
        }
        let (m1, m2) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
        if dist(m1) <= dist(m2) {
            hi = m2;
        } else {
            lo = m1;
        }
    }
    let centro = 0.5 * (lo + hi);
    if !dentro(centro) {
        return None;
    }
    // bisseção de cada borda: `bom` está dentro, `mau` fora
    let borda = |bom: f64, mau: f64| {
        let (mut bom, mut mau) = (bom, mau);
        for _ in 0..PASSOS {
            if (mau - bom).abs() * escala < parada {
                break;
            }
            let meio = 0.5 * (bom + mau);
            if dentro(meio) {
                bom = meio;
            } else {
                mau = meio;
            }
        }
        bom
    };
    let novo0 = if dentro(t0) { t0 } else { borda(centro, t0) };
    let novo1 = if dentro(t1) { t1 } else { borda(centro, t1) };
    Some((novo0, novo1))
}

/// Recorta o segmento `a + t d` (t em 0..=1) contra o triângulo anti-horário e devolve o
/// intervalo de `t` dentro dele (com folga de [`tol::COMPRIMENTO`] só nas pontas).
///
/// O recorte é exato, para que os cruzamentos de aresta caiam onde de fato estão. O atalho
/// para aresta paralela ao segmento (ângulo menor que [`tol::ANGULO`]), que evita que o
/// segmento ao longo de uma aresta compartilhada falhe pelo ruído de arredondamento, só
/// vale se as pontas do trecho resultante ficarem a no máximo [`tol::COMPRIMENTO`]
/// (distância euclidiana) do triângulo; em agulha, onde o atalho deixaria o trecho passar
/// da ponta, vale o recorte exato. Mesmo o recorte exato, quando há aresta exatamente
/// paralela (que não limita `t`), pode deixar o trecho passar da ponta: então ele é
/// apertado até o que de fato está a no máximo [`tol::COMPRIMENTO`] do triângulo.
fn recortar(t: &[Ponto3; 3], a: Ponto2, d: Vetor2) -> Option<(f64, f64)> {
    let (com_atalho, usou) = recorte(t, a, d, true);
    if !usou {
        return com_atalho;
    }
    let em = |s: f64| Ponto2::novo(a.x + d.x * s, a.y + d.y * s);
    if let Some((t0, t1)) = com_atalho
        && contem_com_folga(t, em(t0))
        && contem_com_folga(t, em(t1))
    {
        return com_atalho;
    }
    let (exato, usou_exato) = recorte(t, a, d, false);
    let (t0, t1) = exato?;
    if usou_exato {
        apertar(t, a, d, t0, t1)
    } else {
        Some((t0, t1))
    }
}

/// Acrescenta o ponto se ele ficar a mais de [`tol::COMPRIMENTO`] do último.
fn acrescentar(linha: &mut Polilinha2, s: f64, z: f64) {
    let distinto = linha.last().is_none_or(|u| s - u.x > tol::COMPRIMENTO);
    if distinto {
        linha.push(Ponto2::novo(s, z));
    }
}

impl Tin {
    /// Perfil da superfície ao longo do segmento `a`-`b` (coordenadas locais).
    ///
    /// Cada polilinha tem x = distância desde `a` e y = cota, com vértice em cada
    /// cruzamento de aresta e nas pontas do segmento que estiverem dentro da superfície.
    /// O segmento que atravessa buraco ou sai da superfície dá vários trechos, em ordem
    /// crescente de distância e sem pontos a menos de [`tol::COMPRIMENTO`] um do outro
    /// (o ponto que ficaria dentro dessa folga é omitido). Segmento inteiramente fora
    /// dá `Ok(vec![])`.
    ///
    /// Trechos de um único ponto (segmento que só toca um vértice ou sai exatamente por
    /// um vértice) são descartados: o resultado nunca tem polilinha com menos de dois
    /// pontos. Intervalos separados por menos de [`tol::COMPRIMENTO`] formam um só trecho.
    ///
    /// Erros: [`Invalida::NaoFinito`] se `a` ou `b` não for finito;
    /// [`Degeneracao::SegmentoNulo`] se `a` e `b` coincidirem dentro de
    /// [`tol::COMPRIMENTO`].
    pub fn cortar(&self, a: Ponto2, b: Ponto2) -> Result<Vec<Polilinha2>, ErroCivil> {
        let d = b - a;
        let comprimento = d.comprimento();
        if !(a.e_finito() && b.e_finito() && comprimento.is_finite()) {
            return Err(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
                Grandeza::Comprimento,
            )));
        }
        if a.coincide(b) {
            return Err(ErroCivil::Degenerada(Degeneracao::SegmentoNulo));
        }
        let mut trechos: Vec<Trecho> = Vec::new();
        for i in self.grade().candidatos_segmento(a, b) {
            let Some(tri) = self.triangulo(i) else {
                continue;
            };
            let Some((t0, t1)) = recortar(tri, a, d) else {
                continue;
            };
            let em = |t: f64| Ponto2::novo(a.x + d.x * t, a.y + d.y * t);
            trechos.push(Trecho {
                s0: t0 * comprimento,
                z0: cota_no_triangulo(tri, em(t0)),
                s1: t1 * comprimento,
                z1: cota_no_triangulo(tri, em(t1)),
            });
        }
        trechos.sort_by(|p, q| p.s0.total_cmp(&q.s0));

        let mut saida: Vec<Polilinha2> = Vec::new();
        let mut atual: Polilinha2 = Vec::new();
        let mut fim = f64::NEG_INFINITY;
        for tr in trechos {
            if !atual.is_empty() && tr.s0 <= fim + tol::COMPRIMENTO {
                if tr.s1 > fim {
                    acrescentar(&mut atual, tr.s1, tr.z1);
                    fim = tr.s1;
                }
                continue;
            }
            if atual.len() >= 2 {
                saida.push(std::mem::take(&mut atual));
            } else {
                atual.clear();
            }
            acrescentar(&mut atual, tr.s0, tr.z0);
            acrescentar(&mut atual, tr.s1, tr.z1);
            fim = tr.s1;
        }
        if atual.len() >= 2 {
            saida.push(atual);
        }
        Ok(saida)
    }
}

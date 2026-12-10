//! Envoltória inferior de uma sopa de triângulos em planta: em cada ponto `(x, y)`
//! coberto pela malha, prevalece a menor cota `z` entre todos os triângulos que contêm o ponto.

use civil_base::{
    Degeneracao, ErroCivil, Grandeza, Invalida, Origem, Ponto2, Ponto3, Retangulo, tol,
};

use crate::colagem::soldar_e_conformar;
use crate::grade::Grade;
use crate::integracao::{area_poligono, caixa, recortar};
use crate::tin::{AvisosTin, Tin, cota_no_triangulo, dobro_area};

/// Contagens do que a envoltória inferior cortou, descartou e conformou.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AvisosEnvoltoria {
    /// Triângulos de entrada que perderam alguma parte por ficarem acima de outro triângulo.
    pub triangulos_cortados: usize,
    /// Pedaços de recorte com área em planta até `tol::AREA`, descartados.
    pub pedacos_descartados: usize,
    /// Pontos inseridos em arestas de triângulos vizinhos para resolver junções em T.
    pub juncoes_resolvidas: usize,
    /// Junções em T que ficaram na malha final depois das passadas de resolução.
    pub juncoes_restantes: usize,
    /// Avisos da montagem da TIN final.
    pub tin: AvisosTin,
}

/// Calcula a envoltória inferior (`min z`) de uma lista de triângulos em coordenadas globais,
/// devolvendo uma [`Tin`] conforme na `origem` dada.
///
/// Para cada par de triângulos `(t, u)` que se sobrepõem em planta (`q0 = t ∩ u`), a decisão
/// sobre qual superfície prevalece é tomada sempre sobre os dois triângulos inteiros `t` e `u`
/// (com folga `f = tol::COMPRIMENTO`; em empate `mx <= f && mn >= -f`, vence o menor índice).
///
/// # Erros
/// - [`Invalida::NaoFinito`] (comprimento) se algum vértice tiver coordenada NaN ou infinita;
/// - [`Invalida::ForaDaFaixa`] (comprimento) se a conversão para `origem`, a área ou o índice
///   espacial estourarem `f64`/limites;
/// - [`Degeneracao::SuperficieVazia`] se `triangulos` for vazio ou nenhum triângulo válido restar.
pub fn envoltoria_inferior(
    origem: Origem,
    triangulos: &[[Ponto3; 3]],
) -> Result<(Tin, AvisosEnvoltoria), ErroCivil> {
    if triangulos.is_empty() {
        return Err(ErroCivil::Degenerada(Degeneracao::SuperficieVazia));
    }

    let mut tris: Vec<[Ponto3; 3]> = Vec::with_capacity(triangulos.len());
    for &[a, b, c] in triangulos {
        if !(a.e_finito() && b.e_finito() && c.e_finito()) {
            return Err(ErroCivil::EntradaInvalida(Invalida::NaoFinito(
                Grandeza::Comprimento,
            )));
        }
        let (la, lb, lc) = (
            origem.para_local(a),
            origem.para_local(b),
            origem.para_local(c),
        );
        if !(la.e_finito() && lb.e_finito() && lc.e_finito()) {
            return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
                Grandeza::Comprimento,
            )));
        }
        let dobro = dobro_area(la.xy(), lb.xy(), lc.xy());
        if !dobro.is_finite() {
            return Err(ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(
                Grandeza::Comprimento,
            )));
        }
        if dobro.abs() * 0.5 < tol::AREA {
            continue;
        }
        if dobro > 0.0 {
            tris.push([la, lb, lc]);
        } else {
            tris.push([la, lc, lb]);
        }
    }

    let limite = Retangulo::de_pontos(tris.iter().flatten().map(|p| p.xy()))
        .ok_or(ErroCivil::Degenerada(Degeneracao::SuperficieVazia))?;
    let grade = Grade::nova(&tris, &limite)?;
    let caixas: Vec<Option<Retangulo>> = tris
        .iter()
        .map(|t| caixa(&[t[0].xy(), t[1].xy(), t[2].xy()]))
        .collect();

    let mut avisos = AvisosEnvoltoria::default();
    let mut saida: Vec<[Ponto3; 3]> = Vec::with_capacity(tris.len());
    let f = tol::COMPRIMENTO;

    for (i, t) in tris.iter().enumerate() {
        let Some(cx_t) = caixas.get(i).and_then(|c| *c) else {
            continue;
        };
        let t_xy = [t[0].xy(), t[1].xy(), t[2].xy()];
        let mut pecas: Vec<Vec<Ponto2>> = vec![t_xy.to_vec()];

        for j in grade.candidatos_retangulo(&cx_t) {
            if j == i || pecas.is_empty() {
                continue;
            }
            let (Some(u), Some(Some(cx_u))) = (tris.get(j), caixas.get(j)) else {
                continue;
            };
            if !caixas_se_tocam(&cx_t, cx_u) {
                continue;
            }

            let q0 = recortar_por_triangulo(&t_xy, u);
            if q0.len() < 3 || area_poligono(&q0) <= tol::AREA {
                continue;
            }

            let mut mn = f64::INFINITY;
            let mut mx = f64::NEG_INFINITY;
            for &p in &q0 {
                let d = cota_no_triangulo(t, p) - cota_no_triangulo(u, p);
                if d < mn {
                    mn = d;
                }
                if d > mx {
                    mx = d;
                }
            }

            let regiao_perde: Option<Vec<Ponto2>> = if mx <= f && mn >= -f {
                // Empate dentro da folga: vence o menor índice.
                if i < j { None } else { Some(q0) }
            } else if mn >= -f {
                // `t >= u - f` em todo `q0` e `t > u + f` em algum ponto: `u` vence em `q0`.
                Some(q0)
            } else if mx <= f {
                // `t <= u + f` em todo `q0` e `t < u - f` em algum ponto: `t` vence em `q0`.
                None
            } else {
                // Planos se cruzam dentro de `q0`: `t` perde onde `d = z_t - z_u >= 0`.
                let sub = recortar(&q0, |p| cota_no_triangulo(t, p) - cota_no_triangulo(u, p));
                if sub.len() >= 3 && area_poligono(&sub) > tol::AREA {
                    Some(sub)
                } else {
                    None
                }
            };

            let Some(regiao_bruta) = regiao_perde else {
                continue;
            };
            let regiao = limpar_poligono(&regiao_bruta);
            if regiao.len() < 3 || area_poligono(&regiao) <= tol::AREA {
                continue;
            }

            let mut proximas = Vec::with_capacity(pecas.len());
            for peca in &pecas {
                proximas.extend(subtrair_convexo(
                    peca,
                    &regiao,
                    &mut avisos.pedacos_descartados,
                ));
            }
            pecas = proximas;
        }

        if intacto(&pecas, &t_xy) {
            saida.push(*t);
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
                    saida.push([
                        cotar_no_plano(t, p0),
                        cotar_no_plano(t, *pi),
                        cotar_no_plano(t, *pj),
                    ]);
                }
            }
        }
    }

    saida.sort_by(|a, b| {
        let min_a = a[0].z.min(a[1].z).min(a[2].z);
        let min_b = b[0].z.min(b[1].z).min(b[2].z);
        min_a.total_cmp(&min_b).then_with(|| {
            let med_a = a[0].z + a[1].z + a[2].z;
            let med_b = b[0].z + b[1].z + b[2].z;
            med_a.total_cmp(&med_b)
        })
    });
    let (tin, av_tin, juncoes, restantes) = soldar_e_conformar(origem, &saida)?;
    avisos.juncoes_resolvidas = juncoes;
    avisos.juncoes_restantes = restantes;
    avisos.tin = av_tin;
    Ok((tin, avisos))
}

fn caixas_se_tocam(a: &Retangulo, b: &Retangulo) -> bool {
    a.min().x <= b.max().x
        && a.max().x >= b.min().x
        && a.min().y <= b.max().y
        && a.max().y >= b.min().y
}

fn recortar_por_triangulo(poli: &[Ponto2], t: &[Ponto3; 3]) -> Vec<Ponto2> {
    let [a, b, c] = *t;
    let arestas = [(a.xy(), b.xy()), (b.xy(), c.xy()), (c.xy(), a.xy())];
    let mut atual = poli.to_vec();
    for (u, v) in arestas {
        if atual.len() < 3 {
            return Vec::new();
        }
        let e = v - u;
        atual = recortar(&atual, |p| e.vetorial(p - u));
    }
    atual
}

/// Remove vértices consecutivos (inclusive entre o último e o primeiro) a menos de
/// `tol::SOLDA_PLANTA`.
fn limpar_poligono(poli: &[Ponto2]) -> Vec<Ponto2> {
    let mut limpo: Vec<Ponto2> = Vec::with_capacity(poli.len());
    for &p in poli {
        if limpo
            .last()
            .is_none_or(|&q| p.distancia(q) > tol::SOLDA_PLANTA)
        {
            limpo.push(p);
        }
    }
    while limpo.len() > 1 {
        if let (Some(&primeiro), Some(&ultimo)) = (limpo.first(), limpo.last())
            && primeiro.distancia(ultimo) <= tol::SOLDA_PLANTA
        {
            limpo.pop();
            continue;
        }
        break;
    }
    limpo
}

/// Diferença `poli` menos a região convexa anti-horária `regiao`, em pedaços convexos
/// anti-horários. Sem interseção de área acima de `tol::AREA`, devolve `poli` sem mudança.
fn subtrair_convexo(
    poli: &[Ponto2],
    regiao: &[Ponto2],
    descartados: &mut usize,
) -> Vec<Vec<Ponto2>> {
    let n = regiao.len();
    let mut dentro = poli.to_vec();
    for i in 0..n {
        let (Some(&u), Some(&v)) = (regiao.get(i), regiao.get((i + 1) % n)) else {
            return vec![poli.to_vec()];
        };
        let e = v - u;
        dentro = recortar(&dentro, |p| e.vetorial(p - u));
        if dentro.len() < 3 {
            return vec![poli.to_vec()];
        }
    }
    if area_poligono(&dentro) <= tol::AREA {
        return vec![poli.to_vec()];
    }

    let mut resto = poli.to_vec();
    let mut saida = Vec::new();
    for i in 0..n {
        let (Some(&u), Some(&v)) = (regiao.get(i), regiao.get((i + 1) % n)) else {
            break;
        };
        let e = v - u;
        let fora = recortar(&resto, |p| -e.vetorial(p - u));
        if fora.len() >= 3 {
            let area = area_poligono(&fora);
            if area > tol::AREA {
                saida.push(fora);
            } else if area > 0.0 {
                *descartados += 1;
            }
        }
        resto = recortar(&resto, |p| e.vetorial(p - u));
        if resto.len() < 3 || area_poligono(&resto) <= tol::AREA {
            break;
        }
    }
    saida
}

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

fn cotar_no_plano(t: &[Ponto3; 3], q: Ponto2) -> Ponto3 {
    let z = t
        .iter()
        .find(|v| v.x.to_bits() == q.x.to_bits() && v.y.to_bits() == q.y.to_bits())
        .map_or_else(|| cota_no_triangulo(t, q), |v| v.z);
    Ponto3::novo(q.x, q.y, z)
}

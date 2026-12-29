//! Círculos achados nos segmentos da vista (G4 e G5 do protótipo `geo2d.py`, funções `circulos`,
//! `corda_de_circulo`, `ajustar_circulo` e `casco_convexo`).
//!
//! Um círculo inteiro é um anel de lados curtos (até `CORDA_CIRCULO` do raio, com folga de
//! `FOLGA_CIRCULO`) que dá a volta com no máximo `FALTA_CIRCULO_GRAUS` sem lado, em pelo menos
//! `LADOS_CIRCULO` lados. O centro sai de um ajuste de mínimos quadrados (Kåsa) nos nós do anel.
//! Pontas a até `SOLDA_CIRCULO` são o mesmo nó. Usado pela locação (K11) e pelos círculos das cotas (K0).

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::{PI, TAU};

use civil_base::tol;

use super::plano::{Nos, P2, Seg, cmp_f, cmp_p};

/// Lados mínimos de um círculo inteiro (G5 do protótipo): com 11 não é círculo.
const LADOS_CIRCULO: usize = 12;

/// Círculo achado nos segmentos: centro e raio, em metros, no papel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Circulo {
    /// Centro, em metros.
    pub centro: [f64; 2],
    /// Raio, em metros.
    pub raio: f64,
}

/// Casco convexo de uma nuvem de pontos (cadeia monótona), anti-horário. Pontos repetidos saem uma
/// vez. Com menos de três pontos distintos, devolve os que há.
pub(crate) fn casco_convexo(pts: &[P2]) -> Vec<P2> {
    let mut ord: Vec<P2> = pts.to_vec();
    ord.sort_by(|a, b| cmp_p(*a, *b));
    ord.dedup_by(|a, b| cmp_p(*a, *b) == Ordering::Equal);
    if ord.len() < 3 {
        return ord;
    }
    let mut a = meio_do_casco(&ord);
    let rev: Vec<P2> = ord.iter().rev().copied().collect();
    let b = meio_do_casco(&rev);
    a.truncate(a.len().saturating_sub(1));
    a.extend(b.iter().take(b.len().saturating_sub(1)).copied());
    a
}

/// Uma das duas cadeias do casco monótono: tira o ponto enquanto o último não faz curva à esquerda.
fn meio_do_casco(ps: &[P2]) -> Vec<P2> {
    let mut h: Vec<P2> = Vec::new();
    for &p in ps {
        while h.len() >= 2 {
            let n = h.len();
            let (Some(&o), Some(&q)) = (h.get(n - 2), h.get(n - 1)) else {
                break;
            };
            let giro = (q[0] - o[0]) * (p[1] - o[1]) - (q[1] - o[1]) * (p[0] - o[0]);
            if giro <= 0.0 {
                h.pop();
            } else {
                break;
            }
        }
        h.push(p);
    }
    h
}

/// Ajuste de círculo por mínimos quadrados (Kåsa). Devolve `(centro, raio, maior desvio relativo)`,
/// ou `None` se a conta é nula (pontos alinhados ou sem pontos).
pub(crate) fn ajustar_circulo(pts: &[P2]) -> Option<(P2, f64, f64)> {
    if pts.is_empty() {
        return None;
    }
    let n = pts.len() as f64;
    let mx = pts.iter().map(|p| p[0]).sum::<f64>() / n;
    let my = pts.iter().map(|p| p[1]).sum::<f64>() / n;
    let (mut suu, mut suv, mut svv) = (0.0_f64, 0.0_f64, 0.0_f64);
    let (mut suuu, mut svvv, mut suvv, mut svuu) = (0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64);
    for p in pts {
        let u = p[0] - mx;
        let v = p[1] - my;
        suu += u * u;
        suv += u * v;
        svv += v * v;
        suuu += u * u * u;
        svvv += v * v * v;
        suvv += u * v * v;
        svuu += v * u * u;
    }
    let den = suu * svv - suv * suv;
    if den.abs() < tol::AJUSTE_CIRCULO_NULO {
        return None;
    }
    let b1 = (suuu + suvv) / 2.0;
    let b2 = (svvv + svuu) / 2.0;
    let uc = (b1 * svv - b2 * suv) / den;
    let vc = (b2 * suu - b1 * suv) / den;
    let r = (uc * uc + vc * vc + (suu + svv) / n).sqrt();
    let c = [mx + uc, my + vc];
    let desvio = pts
        .iter()
        .map(|p| ((p[0] - c[0]).hypot(p[1] - c[1]) - r).abs())
        .fold(0.0_f64, f64::max)
        / r;
    Some((c, r, desvio))
}

/// O segmento `a-b` é um lado de algum dos círculos? Lado: as duas pontas a até `FOLGA_CIRCULO` do
/// raio da circunferência, e o comprimento até `CORDA_CIRCULO` do raio.
pub(crate) fn corda_de_circulo(a: P2, b: P2, circ: &[Circulo]) -> bool {
    circ.iter().any(|c| {
        let folga = tol::FOLGA_CIRCULO * c.raio;
        let desvio_a = ((a[0] - c.centro[0]).hypot(a[1] - c.centro[1]) - c.raio).abs();
        let desvio_b = ((b[0] - c.centro[0]).hypot(b[1] - c.centro[1]) - c.raio).abs();
        desvio_a <= folga
            && desvio_b <= folga
            && (b[0] - a[0]).hypot(b[1] - a[1]) <= tol::CORDA_CIRCULO * c.raio
    })
}

/// Círculos inteiros achados nos segmentos (G4, G5), ordenados por (centro x, centro y, raio).
/// Pontas a até `SOLDA_CIRCULO` são o mesmo nó; os vizinhos são percorridos em ordem de nó.
pub(crate) fn circulos(segs: &[Seg]) -> Vec<Circulo> {
    let mut nos = Nos::com_solda(tol::SOLDA_CIRCULO);
    let mut viz: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for s in segs {
        let [a, b] = *s;
        let i = nos.no(a);
        let j = nos.no(b);
        if i != j {
            viz.entry(i).or_default().insert(j);
            viz.entry(j).or_default().insert(i);
        }
    }
    let pts = nos.pontos();
    let p = |k: usize| pts.get(k).copied().unwrap_or([0.0; 2]);

    // Três pontos (a, b, c) definem um círculo, se não são retos (`por_tres`).
    let por_tres = |a: usize, b: usize, c: usize| -> Option<(P2, f64)> {
        let (pa, pb, pc) = (p(a), p(b), p(c));
        let ax = pb[0] - pa[0];
        let ay = pb[1] - pa[1];
        let bx = pc[0] - pa[0];
        let by = pc[1] - pa[1];
        let den = 2.0 * (ax * by - ay * bx);
        if den.abs() < tol::TRES_PONTOS_RETOS {
            return None;
        }
        let ux = (by * (ax * ax + ay * ay) - ay * (bx * bx + by * by)) / den;
        let uy = (ax * (bx * bx + by * by) - bx * (ax * ax + ay * ay)) / den;
        Some(([pa[0] + ux, pa[1] + uy], ux.hypot(uy)))
    };
    // Lados do círculo LIGADOS a `b` pelos nós (I2): percorre os vizinhos a partir de `b`, e só
    // anda por lado de corda. Dois círculos quase iguais não se misturam por ter nós perto.
    let lados = |b: usize, cen: P2, r: f64| -> Vec<(usize, usize)> {
        let c = Circulo {
            centro: cen,
            raio: r,
        };
        let mut visto: BTreeSet<usize> = BTreeSet::from([b]);
        let mut fila: Vec<usize> = vec![b];
        let mut ls: Vec<(usize, usize)> = Vec::new();
        while let Some(i) = fila.pop() {
            for &j in viz.get(&i).into_iter().flatten() {
                if corda_de_circulo(p(i), p(j), std::slice::from_ref(&c)) {
                    ls.push((i.min(j), i.max(j)));
                    if visto.insert(j) {
                        fila.push(j);
                    }
                }
            }
        }
        ls.sort_unstable();
        ls.dedup();
        ls
    };
    // Graus da volta sem lado nenhum.
    let falta_em_graus = |cen: P2, ls: &[(usize, usize)]| -> f64 {
        let mut iv: Vec<(f64, f64)> = Vec::new();
        for &(i, j) in ls {
            let mut x = (p(i)[1] - cen[1]).atan2(p(i)[0] - cen[0]);
            let y = (p(j)[1] - cen[1]).atan2(p(j)[0] - cen[0]);
            let mut d = (y - x + PI).rem_euclid(TAU) - PI;
            if d < 0.0 {
                x += d;
                d = -d;
            }
            x = x.rem_euclid(TAU);
            iv.push((x, x + d));
            if x + d > TAU {
                iv.push((x - TAU, x + d - TAU));
            }
        }
        iv.sort_by(|u, v| cmp_f(u.0, v.0).then(cmp_f(u.1, v.1)));
        let mut falta = 0.0_f64;
        let mut c = 0.0_f64;
        for &(x, y) in &iv {
            if x > c {
                falta += x - c;
            }
            c = c.max(y);
        }
        (falta + (TAU - c).max(0.0)).to_degrees()
    };

    let mut achados: Vec<Circulo> = Vec::new();
    // Lados já usados por um círculo achado: um lado não entra em dois círculos (I2).
    let mut usados: BTreeSet<(usize, usize)> = BTreeSet::new();
    let par = |i: usize, j: usize| (i.min(j), i.max(j));
    for (&b, vizinhos) in &viz {
        let vs: Vec<usize> = vizinhos.iter().copied().collect();
        for (m, &a) in vs.iter().enumerate() {
            for &c in vs.iter().skip(m + 1) {
                if usados.contains(&par(a, b)) && usados.contains(&par(b, c)) {
                    continue;
                }
                let Some((cen, r)) = por_tres(a, b, c) else {
                    continue;
                };
                let ls = lados(b, cen, r);
                if ls.len() < LADOS_CIRCULO
                    || !ls.contains(&par(a, b))
                    || !ls.contains(&par(b, c))
                    || falta_em_graus(cen, &ls) > tol::FALTA_CIRCULO_GRAUS
                {
                    continue;
                }
                let mut nos_do_anel: BTreeSet<usize> = BTreeSet::new();
                for &(i, j) in &ls {
                    nos_do_anel.insert(i);
                    nos_do_anel.insert(j);
                }
                let mut nuvem: Vec<P2> = nos_do_anel.iter().map(|&k| p(k)).collect();
                nuvem.sort_by(|x, y| cmp_p(*x, *y));
                let Some((c2, r2, desvio)) = ajustar_circulo(&nuvem) else {
                    continue;
                };
                if desvio > tol::FOLGA_CIRCULO {
                    continue;
                }
                usados.extend(ls.iter().copied());
                let repetido = achados.iter().any(|z| {
                    (z.centro[0] - c2[0]).hypot(z.centro[1] - c2[1]) < tol::CIRCULO_REPETIDO
                        && (z.raio - r2).abs() < tol::CIRCULO_REPETIDO
                });
                if !repetido {
                    achados.push(Circulo {
                        centro: c2,
                        raio: r2,
                    });
                }
            }
        }
    }
    achados.sort_by(|x, y| {
        cmp_f(x.centro[0], y.centro[0])
            .then(cmp_f(x.centro[1], y.centro[1]))
            .then(cmp_f(x.raio, y.raio))
    });
    achados
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Segmentos ligando os pontos de um polígono de `n` lados sobre um círculo de centro `c` e raio
    /// `r`, de `a0` a `a1` (radianos), em `passos` partes iguais, abertos (sem fechar o anel).
    fn arco(c: P2, r: f64, a0: f64, a1: f64, passos: usize) -> Vec<Seg> {
        let ponto = |k: usize| -> P2 {
            let a = a0 + (a1 - a0) * (k as f64) / (passos as f64);
            [c[0] + r * a.cos(), c[1] + r * a.sin()]
        };
        (0..passos).map(|k| [ponto(k), ponto(k + 1)]).collect()
    }

    /// Anel fechado de `n` lados.
    fn anel(c: P2, r: f64, n: usize) -> Vec<Seg> {
        arco(c, r, 0.0, TAU, n)
    }

    /// Área com sinal de um laço (cadarço), em m².
    fn area(l: &[P2]) -> f64 {
        let n = l.len();
        let mut s = 0.0;
        for i in 0..n {
            let a = l[(i + n - 1) % n];
            let b = l[i];
            s += a[0] * b[1] - b[0] * a[1];
        }
        s / 2.0
    }

    /// T7 do protótipo: 48 lados sobre o círculo de centro (3, 2) e raio 0,5 m dão um círculo.
    #[test]
    fn t7_circulo_de_48_lados() {
        let c = circulos(&anel([3.0, 2.0], 0.5, 48));
        assert_eq!(c.len(), 1, "um círculo: {c:?}");
        let achado = c.first().copied().expect("o círculo");
        assert!((achado.raio - 0.5).abs() <= 1e-9, "raio {}", achado.raio);
        assert!(
            (achado.centro[0] - 3.0).abs() <= 1e-9,
            "centro x {}",
            achado.centro[0]
        );
        assert!(
            (achado.centro[1] - 2.0).abs() <= 1e-9,
            "centro y {}",
            achado.centro[1]
        );
    }

    /// T7 do protótipo: um octógono não é círculo (com 8 lados, abaixo de 12).
    #[test]
    fn t7_octogono_nao_e_circulo() {
        assert!(circulos(&anel([0.0, 0.0], 1.0, 8)).is_empty());
    }

    /// T7 do protótipo: o casco convexo de seis pontos (dois por dentro) tem área 12.
    #[test]
    fn t7_casco_convexo() {
        let h = casco_convexo(&[
            [0.0, 0.0],
            [4.0, 0.0],
            [4.0, 3.0],
            [0.0, 3.0],
            [2.0, 1.0],
            [1.0, 1.0],
        ]);
        assert!(
            (area(&h) - 12.0).abs() <= 1e-9,
            "área do casco {}",
            area(&h)
        );
        assert!(area(&h) > 0.0, "o casco sai anti-horário");
    }

    /// Um círculo desenhado em duas metades, cada uma repetida duas vezes, dá um círculo só.
    #[test]
    fn circulo_em_duas_metades_repetidas_e_um_so() {
        let c0 = [3.0, 2.0];
        let mut segs = arco(c0, 0.5, 0.0, PI, 24);
        segs.extend(arco(c0, 0.5, PI, TAU, 24));
        let repetido: Vec<Seg> = segs.iter().chain(segs.iter()).copied().collect();
        let c = circulos(&repetido);
        assert_eq!(c.len(), 1, "um círculo: {c:?}");
    }

    /// Um arco de 350 graus não é círculo: a falta de 10 graus passa de 2.
    #[test]
    fn arco_de_350_graus_nao_e_circulo() {
        let segs = arco([0.0, 0.0], 1.0, 0.0, 350.0_f64.to_radians(), 35);
        assert!(circulos(&segs).is_empty());
    }

    /// Anel de 48 lados com o raio variando como cos(2θ), em 0,1 % (dentro da folga de 0,5 %): o
    /// centro sai do ajuste dos mínimos quadrados, que fica em (3, 2) (esse desvio não tem a harmônica
    /// que desloca o centro), e não do triângulo de três pontos vizinhos, que sai deslocado.
    #[test]
    fn centro_vem_do_ajuste_e_nao_do_triangulo() {
        let n = 48;
        let c0 = [3.0, 2.0];
        let ponto = |k: usize| -> P2 {
            let a = TAU * (k as f64) / (n as f64);
            let r = 0.5 * (1.0 + 0.001 * (2.0 * a).cos());
            [c0[0] + r * a.cos(), c0[1] + r * a.sin()]
        };
        let segs: Vec<Seg> = (0..n).map(|k| [ponto(k), ponto(k + 1)]).collect();
        let c = circulos(&segs);
        assert_eq!(c.len(), 1, "um círculo: {c:?}");
        let achado = c.first().copied().expect("o círculo");
        assert!(
            (achado.centro[0] - 3.0).abs() <= 1e-6,
            "centro x {}",
            achado.centro[0]
        );
        assert!(
            (achado.centro[1] - 2.0).abs() <= 1e-6,
            "centro y {}",
            achado.centro[1]
        );
    }

    /// Um anel de 11 lados não é círculo (G5: no mínimo 12 lados).
    #[test]
    fn onze_lados_nao_e_circulo() {
        assert!(circulos(&anel([0.0, 0.0], 0.5, 11)).is_empty());
    }

    /// `corda_de_circulo`: o lado de um anel de 48 lados é corda; a diagonal de meio círculo, não.
    #[test]
    fn corda_do_anel() {
        let circ = [Circulo {
            centro: [0.0, 0.0],
            raio: 1.0,
        }];
        let passo = TAU / 48.0;
        assert!(corda_de_circulo(
            [1.0, 0.0],
            [passo.cos(), passo.sin()],
            &circ
        ));
        assert!(
            !corda_de_circulo([1.0, 0.0], [-1.0, 0.0], &circ),
            "diâmetro não é lado"
        );
    }
}

#[cfg(test)]
mod golden {
    use super::*;

    /// Casos sorteados do protótipo (`tests/dados/forma_circulos.txt`): `N nome`, `s` segmentos,
    /// `o cx cy r` o círculo esperado (sem `o`, nenhum).
    const CASOS: &str = include_str!("../../tests/dados/forma_circulos.txt");

    /// Um caso: segmentos e círculos esperados, na ordem do arquivo.
    struct Caso {
        nome: String,
        segs: Vec<Seg>,
        esperados: Vec<Circulo>,
    }

    fn numeros(linha: &str) -> Vec<f64> {
        linha
            .split_whitespace()
            .skip(1)
            .filter_map(|t| t.parse::<f64>().ok())
            .collect()
    }

    fn casos() -> Vec<Caso> {
        let mut out: Vec<Caso> = Vec::new();
        for linha in CASOS.lines() {
            if linha.starts_with("N ") {
                let nome = linha.trim_start_matches("N ").to_string();
                out.push(Caso {
                    nome,
                    segs: Vec::new(),
                    esperados: Vec::new(),
                });
            } else if let Some(caso) = out.last_mut() {
                if linha.starts_with("s ") {
                    let v = numeros(linha);
                    if let [x1, y1, x2, y2] = v[..] {
                        caso.segs.push([[x1, y1], [x2, y2]]);
                    }
                } else if linha.starts_with("o ") {
                    let v = numeros(linha);
                    if let [cx, cy, r] = v[..] {
                        caso.esperados.push(Circulo {
                            centro: [cx, cy],
                            raio: r,
                        });
                    }
                }
            }
        }
        out
    }

    /// Cada caso do arquivo acha os círculos esperados, na mesma ordem, a 1 µm no centro e no raio.
    #[test]
    fn casos_sorteados_batem_com_o_protótipo() {
        let todos = casos();
        assert_eq!(todos.len(), 30, "30 casos no arquivo");
        for caso in &todos {
            let achados = circulos(&caso.segs);
            assert_eq!(
                achados.len(),
                caso.esperados.len(),
                "{}: {} círculos achados, {} esperados",
                caso.nome,
                achados.len(),
                caso.esperados.len()
            );
            for (a, e) in achados.iter().zip(&caso.esperados) {
                let dc = (a.centro[0] - e.centro[0]).hypot(a.centro[1] - e.centro[1]);
                assert!(
                    dc <= 1e-6 && (a.raio - e.raio).abs() <= 1e-6,
                    "{}: centro {:?} raio {} contra {:?} raio {}",
                    caso.nome,
                    a.centro,
                    a.raio,
                    e.centro,
                    e.raio
                );
            }
        }
    }

    /// Anel fechado de 16 lados, percorrido ao contrário: o mesmo círculo.
    #[test]
    fn anel_ao_contrario_e_o_mesmo_circulo() {
        let n = 16usize;
        let r = 2.0;
        let mut segs: Vec<Seg> = (0..n)
            .map(|k| {
                let a0 = TAU * (k as f64) / (n as f64);
                let a1 = TAU * ((k + 1) as f64) / (n as f64);
                [[r * a0.cos(), r * a0.sin()], [r * a1.cos(), r * a1.sin()]]
            })
            .collect();
        segs.reverse();
        for s in &mut segs {
            s.swap(0, 1);
        }
        let achados = circulos(&segs);
        assert_eq!(achados.len(), 1, "um círculo no anel ao contrário");
        let c = achados[0];
        assert!(
            c.centro[0].hypot(c.centro[1]) <= 1e-6,
            "centro {:?}",
            c.centro
        );
        assert!((c.raio - r).abs() <= 1e-6, "raio {}", c.raio);
    }

    /// Anel de `n` lados de raio `r` e centro `c`, em volta de todo o círculo.
    fn anel_em(c: P2, r: f64, n: usize) -> Vec<Seg> {
        (0..n)
            .map(|k| {
                let a0 = TAU * (k as f64) / (n as f64);
                let a1 = TAU * ((k + 1) as f64) / (n as f64);
                [
                    [c[0] + r * a0.cos(), c[1] + r * a0.sin()],
                    [c[0] + r * a1.cos(), c[1] + r * a1.sin()],
                ]
            })
            .collect()
    }

    /// I2: dois círculos concêntricos quase iguais (Ø 4000 e 4016, Ø 5000 e 5024, Ø 2000 e 2008, com
    /// 122 lados cada) não viram um só: saem os dois, com os diâmetros certos.
    #[test]
    fn dois_circulos_quase_iguais_saem_os_dois() {
        for (d1, d2) in [(4000.0, 4016.0), (5000.0, 5024.0), (2000.0, 2008.0)] {
            let mut segs = anel_em([0.0, 0.0], d1 / 2000.0, 122);
            segs.extend(anel_em([0.0, 0.0], d2 / 2000.0, 122));
            // Diâmetros em mm (raio de metros × 2000).
            let mut diametros: Vec<f64> = circulos(&segs).iter().map(|c| 2000.0 * c.raio).collect();
            diametros.sort_by(f64::total_cmp);
            assert_eq!(diametros.len(), 2, "Ø {d1} e Ø {d2}: {diametros:?}");
            assert!(
                (diametros[0] - d1).abs() <= 1e-3 && (diametros[1] - d2).abs() <= 1e-3,
                "Ø {d1} e Ø {d2}: achados {diametros:?}"
            );
        }
    }

    /// I4: 12 lados aceito (é círculo); 11 não (já coberto em `onze_lados_nao_e_circulo`).
    #[test]
    fn doze_lados_e_circulo() {
        let segs = anel_em([0.0, 0.0], 1.5, 12);
        let achados = circulos(&segs);
        assert_eq!(achados.len(), 1, "12 lados: {achados:?}");
        assert!(
            (achados[0].raio - 1.5).abs() <= 1e-6,
            "raio {}",
            achados[0].raio
        );
    }

    /// I4: ruído radial de 1 % (raio 2 m, nós deslocados em 2 cm) não é círculo.
    #[test]
    fn ruido_radial_de_um_por_cento_e_recusado() {
        let n = 48usize;
        let segs: Vec<Seg> = (0..n)
            .map(|k| {
                let ruido = |j: usize| if j.is_multiple_of(2) { 1.01 } else { 0.99 };
                let a0 = TAU * (k as f64) / (n as f64);
                let a1 = TAU * ((k + 1) as f64) / (n as f64);
                [
                    [2.0 * ruido(k) * a0.cos(), 2.0 * ruido(k) * a0.sin()],
                    [2.0 * ruido(k + 1) * a1.cos(), 2.0 * ruido(k + 1) * a1.sin()],
                ]
            })
            .collect();
        let achados = circulos(&segs);
        assert!(achados.is_empty(), "ruído de 1 %: {achados:?}");
    }

    /// I4: nós com raio alternado de ±0,8 % (16 lados): o desvio do ajuste passa de `FOLGA_CIRCULO`
    /// (0,5 %) e não é círculo.
    #[test]
    fn ruido_de_oito_decimos_por_cento_nao_e_circulo() {
        let n = 16usize;
        let segs: Vec<Seg> = (0..n)
            .map(|k| {
                let f = |j: usize| if j.is_multiple_of(2) { 1.008 } else { 0.992 };
                let a0 = TAU * (k as f64) / (n as f64);
                let a1 = TAU * ((k + 1) as f64) / (n as f64);
                [
                    [f(k) * a0.cos(), f(k) * a0.sin()],
                    [f(k + 1) * a1.cos(), f(k + 1) * a1.sin()],
                ]
            })
            .collect();
        let achados = circulos(&segs);
        assert!(achados.is_empty(), "ruído de 0,8 %: {achados:?}");
    }

    /// I4: dois círculos tangentes (raios 1 e 1 m, centros a 2 m) saem como dois.
    #[test]
    fn dois_circulos_tangentes_saem_os_dois() {
        let mut segs = anel_em([0.0, 0.0], 1.0, 24);
        segs.extend(anel_em([2.0, 0.0], 1.0, 24));
        let achados = circulos(&segs);
        assert_eq!(achados.len(), 2, "tangentes: {achados:?}");
    }

    /// I4: um anel cujo lado cruza o ângulo 0 (o primeiro vértice fica em −π/16) é o mesmo círculo.
    #[test]
    fn lado_que_cruza_o_angulo_zero() {
        let n = 16usize;
        let r = 2.0;
        let off = -TAU / (2.0 * n as f64);
        let segs: Vec<Seg> = (0..n)
            .map(|k| {
                let a0 = off + TAU * (k as f64) / (n as f64);
                let a1 = off + TAU * ((k + 1) as f64) / (n as f64);
                [[r * a0.cos(), r * a0.sin()], [r * a1.cos(), r * a1.sin()]]
            })
            .collect();
        let achados = circulos(&segs);
        assert_eq!(achados.len(), 1, "anel que cruza 0: {achados:?}");
        assert!(
            (achados[0].raio - r).abs() <= 1e-6,
            "raio {}",
            achados[0].raio
        );
    }

    /// I4: lado mais longo que `CORDA_CIRCULO` do raio não é círculo: seis lados de 0,6 rad (corda de
    /// 0,596 r) e seis curtos, em 12 lados, ficam de fora.
    #[test]
    fn lado_longo_demais_nao_e_circulo() {
        let grande = 0.6_f64;
        let curto = (TAU - 6.0 * grande) / 6.0;
        let mut a = 0.0_f64;
        let mut segs: Vec<Seg> = Vec::new();
        for k in 0..12 {
            let passo = if k % 2 == 0 { grande } else { curto };
            let b = a + passo;
            segs.push([[a.cos(), a.sin()], [b.cos(), b.sin()]]);
            a = b;
        }
        let achados = circulos(&segs);
        assert!(achados.is_empty(), "lado de 0,6 rad: {achados:?}");
    }

    /// Casco de um quadrado com um ponto no meio de cada lado: só os quatro cantos são vértices.
    #[test]
    fn casco_com_ponto_no_meio_do_lado() {
        let pts: Vec<P2> = vec![
            [0.0, 0.0],
            [1.0, 0.0],
            [2.0, 0.0],
            [2.0, 1.0],
            [2.0, 2.0],
            [1.0, 2.0],
            [0.0, 2.0],
            [0.0, 1.0],
        ];
        let casco = casco_convexo(&pts);
        assert_eq!(
            casco.len(),
            4,
            "casco com {} vértices, esperado 4",
            casco.len()
        );
    }
}

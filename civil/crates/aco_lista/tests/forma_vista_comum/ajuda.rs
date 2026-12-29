//! Ajudas dos testes de integração da vista (Parte 2A): malha a partir do dourado, giro e comparação
//! com o dourado. Depende da crate (por isso fica fora de `forma_vista_comum/mod.rs`, que é só `std`).
//!
//! A comparação é de conjunto contra conjunto, nos dois sentidos: cada linha de um lado tem no outro
//! uma linha com as quatro coordenadas a até `TOL_DOURADO` (2 µm), em qualquer dos dois sentidos. Em
//! `linhas`, inverter o sentido troca o sinal de `alto`, e `alto` tem de ser igual depois disso.

use aco_lista::forma_vista::{
    LinhaDaVista, MalhaForma, Referencial, RegiaoCortada, SplineRacional, SuperficieFace,
    VistaDaPeca,
};

use crate::forma_vista_comum as comum;

/// Tolerância de cada coordenada de um segmento do dourado com giro: 2 µm.
pub const TOL_DOURADO: f64 = 0.000002;
/// Tolerância de cada coordenada sem giro (contrato 4, T-F): 1 µm por ponta.
pub const TOL_SEM_GIRO: f64 = 0.000001;
/// Tolerância do comprimento de uma cadeia oculta: 1e-5 m.
pub const TOL_CADEIA: f64 = 0.00001;
/// Tolerância da área, em metros quadrados.
pub const TOL_AREA: f64 = 0.0001;

/// Segmento `[a, b]` no desenho.
pub type Seg = [[f64; 2]; 2];

/// Região do dourado ou da API: contorno de fora e os vazios dentro dele.
pub type Regiao = (Vec<[f64; 2]>, Vec<Vec<[f64; 2]>>);

/// Superfície do arquivo para a superfície da API.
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
        } => SuperficieFace::Spline(SplineRacional {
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

/// Malha da API a partir do arquivo dourado (sem nada além do tipo).
pub fn malha_de(arq: &comum::Peca) -> MalhaForma {
    MalhaForma {
        vertices: arq.vertices.clone(),
        triangulos: arq.triangulos.clone(),
        face_do_triangulo: arq.faces.clone(),
        superficies: arq.superficies.iter().map(sup_de).collect(),
    }
}

/// Matriz de giro em torno de Z, de `graus` (anti-horário visto de cima).
pub fn giro_z(graus: f64) -> [[f64; 3]; 3] {
    let t = graus.to_radians();
    let (c, s) = (t.cos(), t.sin());
    [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]]
}

/// `m · v`.
pub fn aplica(m: &[[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    let [m0, m1, m2] = *m;
    [
        m0[0] * v[0] + m0[1] * v[1] + m0[2] * v[2],
        m1[0] * v[0] + m1[1] * v[1] + m1[2] * v[2],
        m2[0] * v[0] + m2[1] * v[1] + m2[2] * v[2],
    ]
}

/// `a + b`.
fn soma(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// Produto escalar.
pub fn produto(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Gira a malha em torno de Z (`graus`) e desloca por `o`: pontos `R p + o`, normais e eixos `R n`,
/// e na spline o homogêneo `(R xyz + o w, w)`.
pub fn gira_malha(m: &MalhaForma, graus: f64, o: [f64; 3]) -> MalhaForma {
    let r = giro_z(graus);
    let vertices = m.vertices.iter().map(|p| soma(aplica(&r, *p), o)).collect();
    let superficies = m
        .superficies
        .iter()
        .map(|s| match s {
            SuperficieFace::Plano { ponto, normal } => SuperficieFace::Plano {
                ponto: soma(aplica(&r, *ponto), o),
                normal: aplica(&r, *normal),
            },
            SuperficieFace::Cone {
                centro,
                eixo,
                raio,
                seno_semi,
                cos_semi,
            } => SuperficieFace::Cone {
                centro: soma(aplica(&r, *centro), o),
                eixo: aplica(&r, *eixo),
                raio: *raio,
                seno_semi: *seno_semi,
                cos_semi: *cos_semi,
            },
            SuperficieFace::Esfera { centro, raio } => SuperficieFace::Esfera {
                centro: soma(aplica(&r, *centro), o),
                raio: *raio,
            },
            SuperficieFace::Toro {
                centro,
                normal,
                raio_maior,
                raio_menor,
            } => SuperficieFace::Toro {
                centro: soma(aplica(&r, *centro), o),
                normal: aplica(&r, *normal),
                raio_maior: *raio_maior,
                raio_menor: *raio_menor,
            },
            SuperficieFace::Spline(sp) => {
                let pontos = sp
                    .pontos
                    .iter()
                    .map(|[x, y, z, w]| {
                        let g = aplica(&r, [*x, *y, *z]);
                        [g[0] + o[0] * w, g[1] + o[1] * w, g[2] + o[2] * w, *w]
                    })
                    .collect();
                SuperficieFace::Spline(SplineRacional {
                    grau_u: sp.grau_u,
                    grau_v: sp.grau_v,
                    nu: sp.nu,
                    nv: sp.nv,
                    u_nos: sp.u_nos.clone(),
                    v_nos: sp.v_nos.clone(),
                    pontos,
                })
            }
            SuperficieFace::SemLeitor => SuperficieFace::SemLeitor,
        })
        .collect();
    MalhaForma {
        vertices,
        triangulos: m.triangulos.clone(),
        face_do_triangulo: m.face_do_triangulo.clone(),
        superficies,
    }
}

/// Distância de dois segmentos com o sentido livre: a maior coordenada, no melhor dos dois sentidos.
pub fn dist_seg(a: &Seg, b: &Seg) -> f64 {
    let d = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).abs().max((p[1] - q[1]).abs());
    let direto = d(a[0], b[0]).max(d(a[1], b[1]));
    let inverso = d(a[0], b[1]).max(d(a[1], b[0]));
    direto.min(inverso)
}

/// Distância de duas linhas de `linhas`: o sentido direto exige o mesmo `alto`; o inverso exige o
/// `alto` com o sinal trocado.
pub fn dist_linha(a: (&Seg, i8), b: (&Seg, i8)) -> f64 {
    let d = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).abs().max((p[1] - q[1]).abs());
    let direto = if a.1 == b.1 {
        Some(d(a.0[0], b.0[0]).max(d(a.0[1], b.0[1])))
    } else {
        None
    };
    let inverso = if a.1 == -b.1 {
        Some(d(a.0[0], b.0[1]).max(d(a.0[1], b.0[0])))
    } else {
        None
    };
    match (direto, inverso) {
        (Some(x), Some(y)) => x.min(y),
        (Some(x), None) => x,
        (None, Some(y)) => y,
        (None, None) => f64::INFINITY,
    }
}

/// Maior distância, nos dois sentidos, entre dois conjuntos (cada item tem o mais parecido no outro).
pub fn maior_distancia<T>(a: &[T], b: &[T], dist: impl Fn(&T, &T) -> f64) -> f64 {
    let um_lado = |x: &[T], y: &[T]| -> f64 {
        x.iter()
            .map(|p| y.iter().map(|q| dist(p, q)).fold(f64::INFINITY, f64::min))
            .fold(0.0_f64, f64::max)
    };
    um_lado(a, b).max(um_lado(b, a))
}

/// Comprimento de uma cadeia (soma dos segmentos).
fn comprimento(c: &[[f64; 2]]) -> f64 {
    c.windows(2)
        .map(|w| {
            if let [p, q] = w {
                (q[0] - p[0]).hypot(q[1] - p[1])
            } else {
                0.0
            }
        })
        .sum()
}

/// Cadeias batem: mesmo número, e cada cadeia tem, do outro lado, uma com o mesmo nº de pontos e
/// comprimento a `TOL_CADEIA`, nos dois sentidos.
pub fn cadeias_batem(a: &[Vec<[f64; 2]>], b: &[Vec<[f64; 2]>]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let um_lado = |x: &[Vec<[f64; 2]>], y: &[Vec<[f64; 2]>]| {
        x.iter().all(|p| {
            y.iter().any(|q| {
                p.len() == q.len() && (comprimento(p) - comprimento(q)).abs() <= TOL_CADEIA
            })
        })
    };
    um_lado(a, b) && um_lado(b, a)
}

/// Regiões do dourado: cada `f` começa uma região (contorno de fora), e cada `z` é um vazio dela.
pub fn regioes_do_arquivo(contornos: &[(bool, Vec<[f64; 2]>)]) -> Vec<Regiao> {
    let mut out: Vec<Regiao> = Vec::new();
    for (vazio, pts) in contornos {
        if *vazio {
            if let Some(ult) = out.last_mut() {
                ult.1.push(pts.clone());
            }
        } else {
            out.push((pts.clone(), Vec::new()));
        }
    }
    out
}

/// Regiões batem: mesmo número de regiões, e em cada uma o mesmo contorno de fora (conjunto de
/// pontos a `TOL_DOURADO`), o mesmo número de vazios, e cada vazio do outro lado.
pub fn regioes_batem(nossas: &[RegiaoCortada], dourado: &[Regiao], tol: f64) -> bool {
    if nossas.len() != dourado.len() {
        return false;
    }
    let pontos = |a: &[[f64; 2]], b: &[[f64; 2]]| {
        maior_distancia(a, b, |p, q| (p[0] - q[0]).abs().max((p[1] - q[1]).abs()))
    };
    nossas.iter().zip(dourado.iter()).all(|(n, (f, vs))| {
        if pontos(&n.fora, f) > tol || n.vazios.len() != vs.len() {
            return false;
        }
        n.vazios
            .iter()
            .all(|v| vs.iter().any(|w| pontos(v, w) <= tol))
            && vs
                .iter()
                .all(|w| n.vazios.iter().any(|v| pontos(v, w) <= tol))
    })
}

/// Maior diferença medida (em metros) de cada família de linhas, depois de conferir a contagem.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Diferenca {
    /// Linhas visíveis.
    pub visiveis: f64,
    /// Linhas ocultas.
    pub ocultas: f64,
    /// Linhas para as cotas.
    pub linhas: f64,
    /// Linhas sem par a `tol` nos dois lados (aqui e no dourado).
    pub sem_par: usize,
}

/// Converte as linhas `x1 y1 x2 y2` do arquivo para segmentos.
fn seg_de(l: &[f64; 4]) -> Seg {
    [[l[0], l[1]], [l[2], l[3]]]
}

/// Mínimo (x, y) de um conjunto de pontos, de `visiveis` e das regiões.
fn canto_minimo(vistas: &[Seg], regioes: &[Vec<[f64; 2]>]) -> [f64; 2] {
    let mut m = [f64::INFINITY, f64::INFINITY];
    let pontos = vistas
        .iter()
        .flat_map(|s| s.iter().copied())
        .chain(regioes.iter().flat_map(|r| r.iter().copied()));
    for p in pontos {
        m[0] = m[0].min(p[0]);
        m[1] = m[1].min(p[1]);
    }
    m
}

/// Desloca um segmento por `-c`.
fn desloca(s: &Seg, c: [f64; 2]) -> Seg {
    [
        [s[0][0] - c[0], s[0][1] - c[1]],
        [s[1][0] - c[0], s[1][1] - c[1]],
    ]
}

/// Compara a vista calculada com um bloco `D` do dourado. Com `ajustar`, cada desenho é levado ao
/// seu canto mínimo antes (é o caso dos giros, que saem com outra origem). Devolve a maior diferença
/// por família, ou a primeira contagem que não bate.
/// Oculta com comprimento a partir deste tem par no outro lado, com giro (contrato 2, rodada 2).
pub const TOL_OCULTA_MINIMA_GIRO: f64 = 0.001;
/// Soma dos comprimentos das ocultas e das cadeias, com giro.
pub const TOL_SOMA_GIRO: f64 = 0.001;
/// Ponta de linha sem par, com giro: a até esta distância de alguma linha do outro lado.
pub const TOL_PONTA_LINHA_GIRO: f64 = 0.0001;
/// Contorno da seção com giro: cada ponto a esta distância do contorno do outro lado.
pub const TOL_CONTORNO_GIRO: f64 = 0.000006;

/// Comprimento de um segmento.
fn comprimento_seg(s: &Seg) -> f64 {
    (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])
}

/// Distância euclidiana de um ponto a um segmento.
fn dist_ponto_seg(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (a[0] + t * dx - p[0]).hypot(a[1] + t * dy - p[1])
}

/// Distância de um ponto a um contorno fechado (inclui a aresta de volta ao início).
fn dist_ao_contorno(p: [f64; 2], c: &[[f64; 2]]) -> f64 {
    let n = c.len();
    if n < 2 {
        return f64::INFINITY;
    }
    (0..n)
        .map(|i| dist_ponto_seg(p, c[i], c[(i + 1) % n]))
        .fold(f64::INFINITY, f64::min)
}

/// Maior distância de um ponto de um lado ao contorno mais perto do outro, nos dois sentidos.
fn contornos_com_giro(a: &[Vec<[f64; 2]>], b: &[Vec<[f64; 2]>]) -> f64 {
    let um_lado = |x: &[Vec<[f64; 2]>], y: &[Vec<[f64; 2]>]| -> f64 {
        x.iter()
            .flat_map(|c| c.iter().copied())
            .map(|p| {
                y.iter()
                    .map(|c| dist_ao_contorno(p, c))
                    .fold(f64::INFINITY, f64::min)
            })
            .fold(0.0_f64, f64::max)
    };
    um_lado(a, b).max(um_lado(b, a))
}

/// Ocultas com giro: cada oculta de comprimento a partir de `TOL_OCULTA_MINIMA_GIRO` tem par a
/// `TOL_DOURADO` no outro lado (o par procura-se entre todas as ocultas dele), nos dois sentidos.
/// Devolve a maior distância do par.
///
/// Motivo: um toco oculto de 0,137 mm da tomada aparece ou some com o giro, na fronteira das folgas
/// de 0,3 mm da cobertura, então as curtas não entram no par, mas a conta de comprimento pega.
fn ocultas_com_giro(nossas: &[Seg], golds: &[Seg]) -> Result<f64, String> {
    let um_lado = |x: &[Seg], y: &[Seg]| -> Result<f64, String> {
        let mut pior = 0.0_f64;
        for s in x
            .iter()
            .filter(|s| comprimento_seg(s) >= TOL_OCULTA_MINIMA_GIRO)
        {
            let d = y
                .iter()
                .map(|t| dist_seg(s, t))
                .fold(f64::INFINITY, f64::min);
            if d > TOL_DOURADO {
                return Err(format!(
                    "oculta de {:.4} m sem par a 2 µm (mais perto a {d:.3e} m)",
                    comprimento_seg(s)
                ));
            }
            pior = pior.max(d);
        }
        Ok(pior)
    };
    Ok(um_lado(nossas, golds)?.max(um_lado(golds, nossas)?))
}

/// Linhas sem par a `tol` (de `de`, nas linhas de `para`), pelo índice.
fn linhas_sem_par(de: &[(Seg, i8)], para: &[(Seg, i8)], tol: f64) -> Vec<usize> {
    de.iter()
        .enumerate()
        .filter(|(_, a)| {
            para.iter()
                .map(|b| dist_linha((&a.0, a.1), (&b.0, b.1)))
                .fold(f64::INFINITY, f64::min)
                > tol
        })
        .map(|(k, _)| k)
        .collect()
}

/// Maior distância mínima entre as linhas de `de` que têm par em `para` (as sem par não contam).
fn maior_par_de_linhas(de: &[(Seg, i8)], para: &[(Seg, i8)], tol: f64) -> f64 {
    de.iter()
        .map(|a| {
            para.iter()
                .map(|b| dist_linha((&a.0, a.1), (&b.0, b.1)))
                .fold(f64::INFINITY, f64::min)
        })
        .filter(|d| *d <= tol)
        .fold(0.0_f64, f64::max)
}

/// Maior distância, ao longo da linha `s` (21 pontos, das pontas ao meio), até a linha mais perto de
/// `ys` com o mesmo lado alto (contrato 4, T-E). Se a linha `y` corre ao contrário de `s`, o `alto`
/// dela vale com o sinal trocado. Sem linha de mesmo lado alto, a distância é infinita.
fn distancia_dura(s: &(Seg, i8), ys: &[(Seg, i8)]) -> f64 {
    let d = [s.0[1][0] - s.0[0][0], s.0[1][1] - s.0[0][1]];
    (0..=20)
        .map(|k| {
            let t = k as f64 / 20.0;
            let p = [s.0[0][0] + t * d[0], s.0[0][1] + t * d[1]];
            ys.iter()
                .filter(|y| {
                    let e = [y.0[1][0] - y.0[0][0], y.0[1][1] - y.0[0][1]];
                    let c = d[0] * e[0] + d[1] * e[1];
                    let alto = if c < 0.0 { -y.1 } else { y.1 };
                    alto == s.1
                })
                .map(|y| dist_ponto_seg(p, y.0[0], y.0[1]))
                .fold(f64::INFINITY, f64::min)
        })
        .fold(0.0_f64, f64::max)
}

/// Compara a vista da peça com o dourado. Sem giro (`ajustar = false`), tudo exato: contagem igual
/// de visíveis, ocultas e linhas, conjunto a 2 µm nos dois sentidos, cadeias e regiões como o
/// contrato. Com giro (`ajustar = true`): visíveis e linhas como antes; ocultas pelo par de
/// `ocultas_com_giro`; soma das ocultas e das cadeias a `TOL_SOMA_GIRO`; regiões com o mesmo número
/// de contornos e de vazios, e cada ponto de contorno a `TOL_CONTORNO_GIRO` do contorno do outro.
pub fn compara(
    nossa: &VistaDaPeca,
    gold: &comum::Vista,
    ajustar: bool,
) -> Result<Diferenca, String> {
    let nv: Vec<Seg> = nossa.visiveis.clone();
    let gv: Vec<Seg> = gold.visiveis.iter().map(seg_de).collect();
    let no: Vec<Seg> = nossa.ocultas.clone();
    let go: Vec<Seg> = gold.ocultas.iter().map(seg_de).collect();
    let nl: Vec<(Seg, i8)> = nossa
        .linhas
        .iter()
        .map(|l: &LinhaDaVista| ([l.a, l.b], l.alto))
        .collect();
    let gl: Vec<(Seg, i8)> = gold
        .linhas
        .iter()
        .map(|(l, alto)| (seg_de(l), *alto as i8))
        .collect();
    let gold_regioes = regioes_do_arquivo(&gold.contornos);
    let (c_nossa, c_gold) = if ajustar {
        let nr: Vec<Vec<[f64; 2]>> = nossa
            .regioes
            .iter()
            .flat_map(|r| std::iter::once(r.fora.clone()).chain(r.vazios.iter().cloned()))
            .collect();
        let gr: Vec<Vec<[f64; 2]>> = gold_regioes
            .iter()
            .flat_map(|(f, vs)| std::iter::once(f.clone()).chain(vs.iter().cloned()))
            .collect();
        (canto_minimo(&nv, &nr), canto_minimo(&gv, &gr))
    } else {
        ([0.0, 0.0], [0.0, 0.0])
    };
    let nv: Vec<Seg> = nv.iter().map(|s| desloca(s, c_nossa)).collect();
    let gv: Vec<Seg> = gv.iter().map(|s| desloca(s, c_gold)).collect();
    let no: Vec<Seg> = no.iter().map(|s| desloca(s, c_nossa)).collect();
    let go: Vec<Seg> = go.iter().map(|s| desloca(s, c_gold)).collect();
    let nl: Vec<(Seg, i8)> = nl.iter().map(|(s, a)| (desloca(s, c_nossa), *a)).collect();
    let gl: Vec<(Seg, i8)> = gl.iter().map(|(s, a)| (desloca(s, c_gold), *a)).collect();

    // Contagem de visíveis e de linhas: sempre igual. A de ocultas só sem giro (com giro vale o par).
    if nv.len() != gv.len() {
        return Err(format!(
            "visíveis: {} aqui, {} no dourado",
            nv.len(),
            gv.len()
        ));
    }
    if nl.len() != gl.len() {
        return Err(format!(
            "linhas: {} aqui, {} no dourado",
            nl.len(),
            gl.len()
        ));
    }
    let tol = if ajustar { TOL_DOURADO } else { TOL_SEM_GIRO };
    let visiveis = maior_distancia(&nv, &gv, dist_seg);
    if visiveis > tol {
        return Err(format!(
            "visíveis: distância {visiveis:.3e} m, limite {tol:e} m"
        ));
    }
    // Linhas: mesma contagem (acima). Sem giro, todas têm par a 2 µm. Com giro, até 2 de cada lado
    // sem par, só em desenho com plano, e as duas pontas de cada uma a até 0,1 mm de alguma linha
    // do outro lado.
    let sem_par_n = linhas_sem_par(&nl, &gl, tol);
    let sem_par_g = linhas_sem_par(&gl, &nl, tol);
    let linhas = maior_par_de_linhas(&nl, &gl, tol).max(maior_par_de_linhas(&gl, &nl, tol));
    if !ajustar {
        if !sem_par_n.is_empty() || !sem_par_g.is_empty() {
            return Err(format!(
                "linhas: {} aqui e {} no dourado sem par a {tol:e} m",
                sem_par_n.len(),
                sem_par_g.len()
            ));
        }
    } else {
        if sem_par_n.len() > 2 || sem_par_g.len() > 2 {
            return Err(format!(
                "linhas sem par: {} aqui e {} no dourado (no máximo 2 de cada lado)",
                sem_par_n.len(),
                sem_par_g.len()
            ));
        }
        if (!sem_par_n.is_empty() || !sem_par_g.is_empty()) && gold.plano.is_none() {
            return Err("linhas sem par num desenho sem plano".into());
        }
        for &k in &sem_par_n {
            if let Some(a) = nl.get(k) {
                let d = distancia_dura(a, &gl);
                if d > TOL_PONTA_LINHA_GIRO {
                    return Err(format!(
                        "linha sem par: {d:.3e} m de linha do dourado com o mesmo lado alto (limite 0,1 mm)"
                    ));
                }
            }
        }
        for &k in &sem_par_g {
            if let Some(a) = gl.get(k) {
                let d = distancia_dura(a, &nl);
                if d > TOL_PONTA_LINHA_GIRO {
                    return Err(format!(
                        "linha do dourado sem par: {d:.3e} m de linha aqui com o mesmo lado alto (limite 0,1 mm)"
                    ));
                }
            }
        }
    }

    if !ajustar {
        if no.len() != go.len() {
            return Err(format!(
                "ocultas: {} aqui, {} no dourado",
                no.len(),
                go.len()
            ));
        }
        let ocultas = maior_distancia(&no, &go, dist_seg);
        if ocultas > tol {
            return Err(format!(
                "ocultas: distância {ocultas:.3e} m, limite {tol:e} m"
            ));
        }
        if !cadeias_batem(&nossa.cadeias_ocultas, &gold.cadeias) {
            return Err("cadeias ocultas não batem".into());
        }
        let nregs: Vec<RegiaoCortada> = nossa
            .regioes
            .iter()
            .map(|r| RegiaoCortada {
                fora: r
                    .fora
                    .iter()
                    .map(|p| [p[0] - c_nossa[0], p[1] - c_nossa[1]])
                    .collect(),
                vazios: r
                    .vazios
                    .iter()
                    .map(|v| {
                        v.iter()
                            .map(|p| [p[0] - c_nossa[0], p[1] - c_nossa[1]])
                            .collect()
                    })
                    .collect(),
            })
            .collect();
        let gregs: Vec<Regiao> = gold_regioes
            .iter()
            .map(|(f, vs)| {
                (
                    f.iter()
                        .map(|p| [p[0] - c_gold[0], p[1] - c_gold[1]])
                        .collect(),
                    vs.iter()
                        .map(|v| {
                            v.iter()
                                .map(|p| [p[0] - c_gold[0], p[1] - c_gold[1]])
                                .collect()
                        })
                        .collect(),
                )
            })
            .collect();
        if !regioes_batem(&nregs, &gregs, tol) {
            return Err("regiões da seção não batem".into());
        }
        return Ok(Diferenca {
            visiveis,
            ocultas,
            linhas,
            sem_par: sem_par_n.len() + sem_par_g.len(),
        });
    }

    // Com giro: regras de rodada 2.
    let ocultas = ocultas_com_giro(&no, &go)?;
    let soma_n: f64 = no.iter().map(comprimento_seg).sum();
    let soma_g: f64 = go.iter().map(comprimento_seg).sum();
    if (soma_n - soma_g).abs() > TOL_SOMA_GIRO {
        return Err(format!(
            "soma das ocultas: {soma_n:.6} m aqui, {soma_g:.6} m no dourado"
        ));
    }
    let cad_n: f64 = nossa.cadeias_ocultas.iter().map(|c| comprimento(c)).sum();
    let cad_g: f64 = gold.cadeias.iter().map(|c| comprimento(c)).sum();
    if (cad_n - cad_g).abs() > TOL_SOMA_GIRO {
        return Err(format!(
            "soma das cadeias: {cad_n:.6} m aqui, {cad_g:.6} m no dourado"
        ));
    }
    let vazios_n: usize = nossa.regioes.iter().map(|r| r.vazios.len()).sum();
    let vazios_g: usize = gold_regioes.iter().map(|(_, vs)| vs.len()).sum();
    if nossa.regioes.len() != gold_regioes.len() || vazios_n != vazios_g {
        return Err(format!(
            "regiões: {} e {} vazios aqui, {} e {} no dourado",
            nossa.regioes.len(),
            vazios_n,
            gold_regioes.len(),
            vazios_g
        ));
    }
    let contornos_n: Vec<Vec<[f64; 2]>> = nossa
        .regioes
        .iter()
        .flat_map(|r| std::iter::once(r.fora.clone()).chain(r.vazios.iter().cloned()))
        .map(|c| {
            c.iter()
                .map(|p| [p[0] - c_nossa[0], p[1] - c_nossa[1]])
                .collect()
        })
        .collect();
    let contornos_g: Vec<Vec<[f64; 2]>> = gold_regioes
        .iter()
        .flat_map(|(f, vs)| std::iter::once(f.clone()).chain(vs.iter().cloned()))
        .map(|c| {
            c.iter()
                .map(|p| [p[0] - c_gold[0], p[1] - c_gold[1]])
                .collect()
        })
        .collect();
    let contorno = contornos_com_giro(&contornos_n, &contornos_g);
    if contorno > TOL_CONTORNO_GIRO {
        return Err(format!(
            "contorno da seção: {:.3e} m do contorno do dourado, limite 6 µm",
            contorno
        ));
    }
    Ok(Diferenca {
        visiveis,
        ocultas,
        linhas,
        sem_par: sem_par_n.len() + sem_par_g.len(),
    })
}

/// Área da seção: as duas ausentes ou as duas presentes e a diferença de no máximo `TOL_AREA`.
pub fn area_bate(nossa: Option<f64>, gold: Option<f64>) -> bool {
    match (nossa, gold) {
        (None, None) => true,
        (Some(a), Some(b)) => (a - b).abs() <= TOL_AREA,
        _ => false,
    }
}

/// Referencial do dourado (e0, e1, e2 e a face), em `Referencial` da API.
pub fn referencial_de(r: &comum::Referencial) -> Referencial {
    Referencial {
        e0: r.eixos[0],
        e1: r.eixos[1],
        e2: r.eixos[2],
        frente: None,
    }
}

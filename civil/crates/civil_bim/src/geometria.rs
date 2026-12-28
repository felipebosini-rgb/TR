//! Geração de malha triangular 3D fechada e cálculo de volume por divergência.

use std::f64::consts::PI;

use civil_base::tol;

use crate::ErroBim;
use crate::elementos::{ElementoBim, QuadroEixo, limpar_repetidos, quadro_eixo};

/// Número de segmentos da aproximação poligonal para pilares circulares.
const SEGMENTOS_PILAR_CIRCULAR: usize = 64;

/// Malha triangular 3D fechada e orientada com normais apontando para fora.
#[derive(Debug, Clone, PartialEq)]
pub struct MalhaBim {
    /// Lista de vértices `[x, y, z]` em metros.
    pub vertices: Vec<[f64; 3]>,
    /// Índices de triângulos `[i, j, k]` em sentido anti-horário visto de fora.
    pub faces_triangulares: Vec<[usize; 3]>,
}

/// Gera a malha triangular 3D fechada e orientada para um [`ElementoBim`].
pub fn gerar_malha(elemento: &ElementoBim) -> Result<MalhaBim, ErroBim> {
    elemento.validar()?;
    match elemento {
        ElementoBim::PilarRetangular {
            base,
            largura,
            profundidade,
            altura,
            rotacao_rad,
            ..
        } => {
            let [bx, by, bz] = *base;
            let (sin_r, cos_r) = rotacao_rad.sin_cos();
            let hx = 0.5 * largura;
            let hy = 0.5 * profundidade;
            let locais = [[-hx, -hy], [hx, -hy], [hx, hy], [-hx, hy]];
            let mut contorno = Vec::with_capacity(4);
            for [lx, ly] in locais {
                contorno.push([bx + lx * cos_r - ly * sin_r, by + lx * sin_r + ly * cos_r]);
            }
            extrusao_vertical_poligono(&contorno, bz, bz + altura)
        }
        ElementoBim::PilarCircular {
            base,
            diametro,
            altura,
            ..
        } => {
            let [bx, by, bz] = *base;
            let r = 0.5 * diametro;
            let mut contorno = Vec::with_capacity(SEGMENTOS_PILAR_CIRCULAR);
            let passo = 2.0 * PI / (SEGMENTOS_PILAR_CIRCULAR as f64);
            for i in 0..SEGMENTOS_PILAR_CIRCULAR {
                let ang = (i as f64) * passo;
                let (s, c) = ang.sin_cos();
                contorno.push([bx + r * c, by + r * s]);
            }
            extrusao_vertical_poligono(&contorno, bz, bz + altura)
        }
        ElementoBim::VigaRetangular {
            inicio,
            fim,
            largura,
            altura,
            ..
        } => {
            let QuadroEixo { v, w, .. } = quadro_eixo(*inicio, *fim)?;
            let hw = 0.5 * largura;
            let hh = 0.5 * altura;
            let perfil = [[-hw, -hh], [hw, -hh], [hw, hh], [-hw, hh]];
            extrusao_eixo_poligono(*inicio, *fim, v, w, &perfil)
        }
        ElementoBim::VigaT {
            inicio,
            fim,
            largura_mesa,
            espessura_mesa,
            largura_alma,
            altura_total,
            ..
        } => {
            let QuadroEixo { v, w, .. } = quadro_eixo(*inicio, *fim)?;
            let h_top = 0.5 * altura_total;
            let h_bot = -0.5 * altura_total;
            let h_junta = h_top - espessura_mesa;
            let hw_a = 0.5 * largura_alma;
            let hw_m = 0.5 * largura_mesa;
            let perfil = [
                [-hw_a, h_bot],
                [hw_a, h_bot],
                [hw_a, h_junta],
                [hw_m, h_junta],
                [hw_m, h_top],
                [-hw_m, h_top],
                [-hw_m, h_junta],
                [-hw_a, h_junta],
            ];
            extrusao_eixo_poligono(*inicio, *fim, v, w, &perfil)
        }
        ElementoBim::LajeMacica {
            contorno_xy,
            cota_topo,
            espessura,
            ..
        } => extrusao_vertical_poligono(contorno_xy, cota_topo - espessura, *cota_topo),
        ElementoBim::SapataIsolada {
            centro_base,
            largura_x,
            largura_y,
            altura_base,
            altura_pescoco,
            topo_x,
            topo_y,
            ..
        } => gerar_malha_sapata(
            *centro_base,
            *largura_x,
            *largura_y,
            *altura_base,
            *altura_pescoco,
            *topo_x,
            *topo_y,
        ),
        ElementoBim::MuroArrimo {
            inicio,
            fim,
            espessura_base,
            espessura_topo,
            altura,
            largura_sapata,
            espessura_sapata,
            ..
        } => {
            let QuadroEixo { v, w, .. } = quadro_eixo(*inicio, *fim)?;
            let h_sap = 0.5 * largura_sapata;
            let h_base = 0.5 * espessura_base;
            let h_topo = 0.5 * espessura_topo;
            let perfil = [
                [-h_sap, 0.0],
                [h_sap, 0.0],
                [h_sap, *espessura_sapata],
                [h_base, *espessura_sapata],
                [h_topo, espessura_sapata + altura],
                [-h_topo, espessura_sapata + altura],
                [-h_base, *espessura_sapata],
                [-h_sap, *espessura_sapata],
            ];
            extrusao_eixo_poligono(*inicio, *fim, v, w, &perfil)
        }
        ElementoBim::BueiroCelular {
            inicio,
            fim,
            celulas,
            largura_interna,
            altura_interna,
            espessura_parede,
            espessura_laje,
            ..
        } => gerar_malha_bueiro(
            *inicio,
            *fim,
            *celulas,
            *largura_interna,
            *altura_interna,
            *espessura_parede,
            *espessura_laje,
        ),
        ElementoBim::SolidoLivre { malha, .. } => Ok(malha.clone()),
    }
}

/// Calcula o volume assinado de uma malha fechada pelo teorema da divergência
/// (soma dos volumes dos tetraedros em relação ao primeiro vértice).
pub fn volume_malha_fechada(malha: &MalhaBim) -> Result<f64, ErroBim> {
    if malha.faces_triangulares.is_empty() {
        return Err(ErroBim::GeometriaDegenerada {
            mensagem: "malha sem faces triangulares".to_owned(),
        });
    }
    // Origem: o primeiro vértice USADO pela primeira face (um vértice solto na lista não entra na conta).
    let Some(&origem) = malha
        .faces_triangulares
        .first()
        .and_then(|&[i, _, _]| malha.vertices.get(i))
    else {
        return Err(ErroBim::GeometriaDegenerada {
            mensagem: "malha sem vértices".to_owned(),
        });
    };

    let mut soma = 0.0;
    for &[i, j, k] in &malha.faces_triangulares {
        let Some(&vi) = malha.vertices.get(i) else {
            return Err(ErroBim::GeometriaDegenerada {
                mensagem: format!("índice de vértice inválido na malha: {i}"),
            });
        };
        let Some(&vj) = malha.vertices.get(j) else {
            return Err(ErroBim::GeometriaDegenerada {
                mensagem: format!("índice de vértice inválido na malha: {j}"),
            });
        };
        let Some(&vk) = malha.vertices.get(k) else {
            return Err(ErroBim::GeometriaDegenerada {
                mensagem: format!("índice de vértice inválido na malha: {k}"),
            });
        };
        let a = sub3(vi, origem);
        let b = sub3(vj, origem);
        let c = sub3(vk, origem);
        let cruz = cross3(b, c);
        soma += dot3(a, cruz);
    }
    Ok(soma / 6.0)
}

fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Garante orientação anti-horária (CCW) no plano 2D e triangula por ear-clipping.
struct PoligonoTriangulado {
    pts: Vec<[f64; 2]>,
    tris: Vec<[usize; 3]>,
}

fn triangular_poligono_2d(contorno: &[[f64; 2]]) -> Result<PoligonoTriangulado, ErroBim> {
    // Vértices consecutivos repetidos (fecho de polilinha, perfis com mesa = alma) saem antes.
    let mut pts = limpar_repetidos(contorno);
    let n = pts.len();
    if n < 3 {
        return Err(ErroBim::GeometriaDegenerada {
            mensagem: "polígono exige pelo menos 3 vértices".to_owned(),
        });
    }
    // Contas de triangulação em coordenadas relativas ao 1º vértice (UTM).
    let Some(&[ox, oy]) = pts.first() else {
        return Err(ErroBim::GeometriaDegenerada {
            mensagem: "índice de polígono inválido".to_owned(),
        });
    };
    let mut rel: Vec<[f64; 2]> = pts.iter().map(|&[x, y]| [x - ox, y - oy]).collect();
    let mut area2 = 0.0;
    for i in 0..n {
        let Some(&[x0, y0]) = rel.get(i) else {
            return Err(ErroBim::GeometriaDegenerada {
                mensagem: "índice de polígono inválido".to_owned(),
            });
        };
        let Some(&[x1, y1]) = rel.get((i + 1) % n) else {
            return Err(ErroBim::GeometriaDegenerada {
                mensagem: "índice de polígono inválido".to_owned(),
            });
        };
        area2 += x0 * y1 - x1 * y0;
    }
    if tol::nulo_area(0.5 * area2.abs()) {
        return Err(ErroBim::GeometriaDegenerada {
            mensagem: "polígono 2D com área nula".to_owned(),
        });
    }
    if area2 < 0.0 {
        pts.reverse();
        rel.reverse();
    }

    let mut restantes: Vec<usize> = (0..n).collect();
    let mut tris = Vec::with_capacity(n.saturating_sub(2));
    let mut guarda = 0usize;
    let limite = n * n + n;

    while restantes.len() > 3 {
        guarda += 1;
        if guarda > limite {
            return Err(ErroBim::GeometriaDegenerada {
                mensagem: "polígono auto-intersectante ou inválido para triangulação".to_owned(),
            });
        }
        let m = restantes.len();
        let mut achou = None;
        for pos in 0..m {
            let prev_idx = restantes.get((pos + m - 1) % m).copied();
            let curr_idx = restantes.get(pos).copied();
            let next_idx = restantes.get((pos + 1) % m).copied();
            let (Some(ip), Some(ic), Some(inext)) = (prev_idx, curr_idx, next_idx) else {
                continue;
            };
            let (Some(&a), Some(&b), Some(&c)) = (rel.get(ip), rel.get(ic), rel.get(inext)) else {
                continue;
            };
            if cross2(a, b, c) <= 0.0 {
                continue;
            }
            let mut contem_outro = false;
            for &outro in &restantes {
                if outro == ip || outro == ic || outro == inext {
                    continue;
                }
                if let Some(&p) = rel.get(outro)
                    && ponto_em_triangulo_2d(p, a, b, c)
                {
                    contem_outro = true;
                    break;
                }
            }
            if !contem_outro {
                tris.push([ip, ic, inext]);
                achou = Some(pos);
                break;
            }
        }
        if let Some(pos) = achou {
            restantes.remove(pos);
        } else {
            return Err(ErroBim::GeometriaDegenerada {
                mensagem: "não foi possível triangular o polígono (possível auto-interseção)"
                    .to_owned(),
            });
        }
    }
    if let (Some(&i0), Some(&i1), Some(&i2)) =
        (restantes.first(), restantes.get(1), restantes.get(2))
    {
        tris.push([i0, i1, i2]);
    }
    Ok(PoligonoTriangulado { pts, tris })
}

fn cross2(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn ponto_em_triangulo_2d(p: [f64; 2], a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> bool {
    let c1 = cross2(a, b, p);
    let c2 = cross2(b, c, p);
    let c3 = cross2(c, a, p);
    c1 >= 0.0 && c2 >= 0.0 && c3 >= 0.0
}

fn extrusao_vertical_poligono(
    contorno: &[[f64; 2]],
    z_bot: f64,
    z_top: f64,
) -> Result<MalhaBim, ErroBim> {
    let PoligonoTriangulado { pts, tris } = triangular_poligono_2d(contorno)?;
    let n = pts.len();
    let mut vertices = Vec::with_capacity(2 * n);
    for &[x, y] in &pts {
        vertices.push([x, y, z_bot]);
    }
    for &[x, y] in &pts {
        vertices.push([x, y, z_top]);
    }
    let mut faces = Vec::with_capacity(2 * tris.len() + 2 * n);
    for &[a, b, c] in &tris {
        faces.push([a, c, b]);
        faces.push([n + a, n + b, n + c]);
    }
    for i in 0..n {
        let j = (i + 1) % n;
        faces.push([i, j, n + j]);
        faces.push([i, n + j, n + i]);
    }
    Ok(MalhaBim {
        vertices,
        faces_triangulares: faces,
    })
}

fn extrusao_eixo_poligono(
    inicio: [f64; 3],
    fim: [f64; 3],
    v: [f64; 3],
    w: [f64; 3],
    perfil: &[[f64; 2]],
) -> Result<MalhaBim, ErroBim> {
    let PoligonoTriangulado { pts, tris } = triangular_poligono_2d(perfil)?;
    let n = pts.len();
    let mut vertices = Vec::with_capacity(2 * n);
    for base in [inicio, fim] {
        for &[pv, pw] in &pts {
            vertices.push([
                base[0] + pv * v[0] + pw * w[0],
                base[1] + pv * v[1] + pw * w[1],
                base[2] + pv * v[2] + pw * w[2],
            ]);
        }
    }
    let mut faces = Vec::with_capacity(2 * tris.len() + 2 * n);
    for &[a, b, c] in &tris {
        faces.push([a, c, b]);
        faces.push([n + a, n + b, n + c]);
    }
    for i in 0..n {
        let j = (i + 1) % n;
        faces.push([i, j, n + j]);
        faces.push([i, n + j, n + i]);
    }
    Ok(MalhaBim {
        vertices,
        faces_triangulares: faces,
    })
}

fn gerar_malha_sapata(
    centro_base: [f64; 3],
    largura_x: f64,
    largura_y: f64,
    altura_base: f64,
    altura_pescoco: f64,
    topo_x: f64,
    topo_y: f64,
) -> Result<MalhaBim, ErroBim> {
    let [cx, cy, z0] = centro_base;
    let z1 = z0 + altura_base;
    let z2 = z1 + altura_pescoco;
    let hx1 = 0.5 * largura_x;
    let hy1 = 0.5 * largura_y;
    let hx2 = 0.5 * topo_x;
    let hy2 = 0.5 * topo_y;

    let vertices = vec![
        // Base inferior (0..4)
        [cx - hx1, cy - hy1, z0],
        [cx + hx1, cy - hy1, z0],
        [cx + hx1, cy + hy1, z0],
        [cx - hx1, cy + hy1, z0],
        // Topo do bloco / base do tronco (4..8)
        [cx - hx1, cy - hy1, z1],
        [cx + hx1, cy - hy1, z1],
        [cx + hx1, cy + hy1, z1],
        [cx - hx1, cy + hy1, z1],
        // Topo do tronco (8..12)
        [cx - hx2, cy - hy2, z2],
        [cx + hx2, cy - hy2, z2],
        [cx + hx2, cy + hy2, z2],
        [cx - hx2, cy + hy2, z2],
    ];

    let mut faces = Vec::with_capacity(20);
    // Tampa inferior (-Z)
    faces.push([0, 2, 1]);
    faces.push([0, 3, 2]);
    // Laterais do bloco e do tronco
    for i in 0..4 {
        let j = (i + 1) % 4;
        faces.push([i, j, 4 + j]);
        faces.push([i, 4 + j, 4 + i]);
        faces.push([4 + i, 4 + j, 8 + j]);
        faces.push([4 + i, 8 + j, 8 + i]);
    }
    // Tampa superior (+Z)
    faces.push([8, 9, 10]);
    faces.push([8, 10, 11]);

    Ok(MalhaBim {
        vertices,
        faces_triangulares: faces,
    })
}

fn gerar_malha_bueiro(
    inicio: [f64; 3],
    fim: [f64; 3],
    celulas: u32,
    largura_interna: f64,
    altura_interna: f64,
    espessura_parede: f64,
    espessura_laje: f64,
) -> Result<MalhaBim, ErroBim> {
    let QuadroEixo { v, w, .. } = quadro_eixo(inicio, fim)?;
    let n = f64::from(celulas);
    let w_ext = n * largura_interna + (n + 1.0) * espessura_parede;
    let h_ext = altura_interna + 2.0 * espessura_laje;
    let hw = 0.5 * w_ext;

    // Grade da seção: X = [-hw, vc0_0, vc1_0, ..., vc1_{n-1}, +hw] e W = [0, e_laje, e_laje + h_int, h_ext].
    // Intervalos ímpares de X são os vãos das células; o intervalo j = 1 de W é a altura interna.
    let mut xs: Vec<f64> = Vec::with_capacity(2 * celulas as usize + 2);
    xs.push(-hw);
    for c in 0..celulas {
        let vc0 = -hw + espessura_parede + f64::from(c) * (largura_interna + espessura_parede);
        xs.push(vc0);
        xs.push(vc0 + largura_interna);
    }
    xs.push(hw);
    let ys = [0.0, espessura_laje, espessura_laje + altura_interna, h_ext];
    let nx = xs.len();
    let ny = ys.len();

    // Um vértice por (ponto da grade, ponta): índice = ponta * nx * ny + k * ny + m.
    let mut vertices = Vec::with_capacity(2 * nx * ny);
    for base in [inicio, fim] {
        for &pv in &xs {
            for &pw in &ys {
                vertices.push([
                    base[0] + pv * v[0] + pw * w[0],
                    base[1] + pv * v[1] + pw * w[1],
                    base[2] + pv * v[2] + pw * w[2],
                ]);
            }
        }
    }
    let vid = |k: usize, m: usize, ponta: usize| -> usize { ponta * nx * ny + k * ny + m };

    // Casa (i, j) cheia, salvo o vão de uma célula (intervalo ímpar de X e j = 1).
    let cheia =
        |i: usize, j: usize| -> bool { i + 1 < nx && j + 1 < ny && !(i % 2 == 1 && j == 1) };

    let mut faces: Vec<[usize; 3]> = Vec::new();
    for i in 0..nx - 1 {
        for j in 0..ny - 1 {
            if !cheia(i, j) {
                continue;
            }
            // Tampas: 2 triângulos no início (normal -u) e 2 no fim (normal +u), em torno da casa.
            let (a0, b0, c0, d0) = (
                vid(i, j, 0),
                vid(i + 1, j, 0),
                vid(i + 1, j + 1, 0),
                vid(i, j + 1, 0),
            );
            let (a1, b1, c1, d1) = (
                vid(i, j, 1),
                vid(i + 1, j, 1),
                vid(i + 1, j + 1, 1),
                vid(i, j + 1, 1),
            );
            faces.push([a0, c0, b0]);
            faces.push([a0, d0, c0]);
            faces.push([a1, b1, c1]);
            faces.push([a1, c1, d1]);

            // Laterais: arestas da casa (sentido anti-horário em (v, w)) voltadas para casa vazia ou fora.
            let abaixo_vazia = j == 0 || !cheia(i, j - 1);
            let direita_vazia = !cheia(i + 1, j);
            let acima_vazia = !cheia(i, j + 1);
            let esquerda_vazia = i == 0 || !cheia(i - 1, j);
            let arestas = [
                (abaixo_vazia, (i, j), (i + 1, j)),
                (direita_vazia, (i + 1, j), (i + 1, j + 1)),
                (acima_vazia, (i + 1, j + 1), (i, j + 1)),
                (esquerda_vazia, (i, j + 1), (i, j)),
            ];
            for (vazia, (ka, ma), (kb, mb)) in arestas {
                if !vazia {
                    continue;
                }
                let a_ini = vid(ka, ma, 0);
                let b_ini = vid(kb, mb, 0);
                let b_fim = vid(kb, mb, 1);
                let a_fim = vid(ka, ma, 1);
                faces.push([a_ini, b_ini, b_fim]);
                faces.push([a_ini, b_fim, a_fim]);
            }
        }
    }

    Ok(MalhaBim {
        vertices,
        faces_triangulares: faces,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes_volume_origem {
    use super::*;

    /// Caixa 4×3×2 em UTM, com um vértice solto na origem (o primeiro da lista, sem face). As coordenadas de UTM são
    /// fracionárias: com inteiros os produtos são exatos e a origem não muda a conta; com 0,1 o arredondamento sai.
    #[test]
    fn vertice_solto_na_origem_nao_mexe_no_volume_de_peca_em_utm() {
        let (x0, y0) = (650_000.1, 7_000_000.1);
        let mut vertices = vec![[0.0, 0.0, 0.0]];
        for (x, y, z) in [
            (0.0, 0.0, 0.0),
            (4.0, 0.0, 0.0),
            (4.0, 3.0, 0.0),
            (0.0, 3.0, 0.0),
            (0.0, 0.0, 2.0),
            (4.0, 0.0, 2.0),
            (4.0, 3.0, 2.0),
            (0.0, 3.0, 2.0),
        ] {
            vertices.push([x0 + x, y0 + y, z]);
        }
        let tri: [[usize; 3]; 12] = [
            [0, 2, 1],
            [0, 3, 2],
            [4, 5, 6],
            [4, 6, 7],
            [0, 1, 5],
            [0, 5, 4],
            [2, 3, 7],
            [2, 7, 6],
            [1, 2, 6],
            [1, 6, 5],
            [0, 4, 7],
            [0, 7, 3],
        ];
        let faces_triangulares: Vec<[usize; 3]> =
            tri.iter().map(|&[a, b, c]| [a + 1, b + 1, c + 1]).collect();
        let malha = MalhaBim {
            vertices,
            faces_triangulares,
        };
        let volume = volume_malha_fechada(&malha).expect("volume");
        assert!((volume.abs() - 24.0).abs() < 1e-6, "volume {volume}");
    }
}

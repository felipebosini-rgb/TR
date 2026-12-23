//! A que peça de concreto pertence um conjunto de barras.
//!
//! Espelho do protótipo do diretor (`parte5/prototipo/vinculo.py`): a fração do comprimento do
//! conjunto que cai dentro de cada malha de peça, por amostragem e número de voltas (soma dos
//! ângulos sólidos / 4π). Vence a peça de maior fração; em empate, a de menor volume; em novo
//! empate, a de menor id. Abaixo de `FRACAO_MINIMA` em todas, não há peça.

use std::f64::consts::PI;

use civil_base::tol;

use crate::geometria::{MalhaBim, volume_malha_fechada};

/// Passo de amostragem ao longo do eixo, em metros: cada pedaço de até isto tem uma amostra no meio.
const PASSO_AMOSTRA_M: f64 = 0.05;
/// Número de barras do conjunto amostradas. Com mais barras, escolhem-se igualmente espaçadas.
const MAX_BARRAS_AMOSTRADAS: usize = 5;
/// Fração mínima do comprimento do conjunto dentro de uma peça para ela contar como vínculo.
const FRACAO_MINIMA: f64 = 0.10;

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn produto_escalar(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn produto_misto(a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> f64 {
    a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
        + a[2] * (b[0] * c[1] - b[1] * c[0])
}

fn norma(a: [f64; 3]) -> f64 {
    produto_escalar(a, a).sqrt()
}

/// Ponto na reta de `a` a `c`, no parâmetro `t` (0 em `a`, 1 em `c`).
fn interpola(a: [f64; 3], c: [f64; 3], t: f64) -> [f64; 3] {
    [
        a[0] + t * (c[0] - a[0]),
        a[1] + t * (c[1] - a[1]),
        a[2] + t * (c[2] - a[2]),
    ]
}

/// Caixa envolvente dos vértices, ou `None` sem vértice.
fn caixa_envolvente(vertices: &[[f64; 3]]) -> Option<([f64; 3], [f64; 3])> {
    let mut pontos = vertices.iter().copied();
    let primeiro = pontos.next()?;
    let (lo, hi) = pontos.fold((primeiro, primeiro), |(lo, hi), p| {
        (
            [lo[0].min(p[0]), lo[1].min(p[1]), lo[2].min(p[2])],
            [hi[0].max(p[0]), hi[1].max(p[1]), hi[2].max(p[2])],
        )
    });
    Some((lo, hi))
}

/// Número de voltas do ponto `p` em torno da malha: soma dos ângulos sólidos dos triângulos dividida
/// por 4π. Perto de 1 dentro de malha fechada orientada para fora; perto de 0 fora. Face com índice
/// inválido é pulada, sem pânico.
fn voltas(p: [f64; 3], malha: &MalhaBim) -> f64 {
    let mut soma = 0.0;
    for &[i, j, k] in &malha.faces_triangulares {
        let (Some(&vi), Some(&vj), Some(&vk)) = (
            malha.vertices.get(i),
            malha.vertices.get(j),
            malha.vertices.get(k),
        ) else {
            continue;
        };
        let a = sub(vi, p);
        let b = sub(vj, p);
        let c = sub(vk, p);
        let denominador = norma(a) * norma(b) * norma(c)
            + produto_escalar(a, b) * norma(c)
            + produto_escalar(b, c) * norma(a)
            + produto_escalar(c, a) * norma(b);
        soma += 2.0 * produto_misto(a, b, c).atan2(denominador);
    }
    soma / (4.0 * PI)
}

/// Índices dos conjuntos amostrados: todos até `MAX_BARRAS_AMOSTRADAS`; senão, igualmente espaçados.
fn barras_amostradas(total: usize) -> Vec<usize> {
    if total <= MAX_BARRAS_AMOSTRADAS {
        (0..total).collect()
    } else {
        (0..MAX_BARRAS_AMOSTRADAS)
            .map(|k| k * (total - 1) / (MAX_BARRAS_AMOSTRADAS - 1))
            .collect()
    }
}

/// Fração (0 a 1) do comprimento do conjunto de eixos que cai dentro da malha da peça. Sem eixo,
/// sem vértice ou sem comprimento, 0. Eixo com ponto não finito é pulado no que não tem conta.
///
/// Amostra o meio de cada pedaço de até `PASSO_AMOSTRA_M` de até `MAX_BARRAS_AMOSTRADAS` eixos.
/// Antes do teste de voltas, filtra pela caixa envolvente da malha.
#[must_use]
pub fn fracao_dentro(eixos: &[Vec<[f64; 3]>], malha: &MalhaBim) -> f64 {
    let Some((lo, hi)) = caixa_envolvente(&malha.vertices) else {
        return 0.0;
    };
    let mut total = 0.0;
    let mut dentro = 0.0;
    for indice in barras_amostradas(eixos.len()) {
        let Some(eixo) = eixos.get(indice) else {
            continue;
        };
        for par in eixo.windows(2) {
            let [a, c] = par else {
                continue;
            };
            let comprimento = norma(sub(*c, *a));
            if !comprimento.is_finite() || comprimento <= 0.0 {
                continue;
            }
            let n = (comprimento / PASSO_AMOSTRA_M).ceil().max(1.0) as usize;
            let peso = comprimento / n as f64;
            for q in 0..n {
                let t = (q as f64 + 0.5) / n as f64;
                let p = interpola(*a, *c, t);
                total += peso;
                let na_caixa = lo[0] <= p[0]
                    && p[0] <= hi[0]
                    && lo[1] <= p[1]
                    && p[1] <= hi[1]
                    && lo[2] <= p[2]
                    && p[2] <= hi[2];
                if na_caixa && voltas(p, malha) > 0.5 {
                    dentro += peso;
                }
            }
        }
    }
    if total > 0.0 { dentro / total } else { 0.0 }
}

/// Id da peça a que o conjunto pertence, pela regra de maior fração do comprimento. `None` sem eixo,
/// ou se nenhuma peça chega a `FRACAO_MINIMA`. Empate (até `tol::EMPATE_FRACAO`) vai à peça de
/// menor volume (`volume_malha_fechada`); novo empate, à de menor id.
#[must_use]
pub fn peca_do_conjunto<'a>(
    eixos: &[Vec<[f64; 3]>],
    pecas: &'a [(String, MalhaBim)],
) -> Option<&'a str> {
    if eixos.is_empty() {
        return None;
    }
    // (fração, volume, id) das peças que passam do mínimo.
    let mut candidatas: Vec<(f64, f64, &'a str)> = Vec::new();
    for (id, malha) in pecas {
        let fracao = fracao_dentro(eixos, malha);
        if fracao >= FRACAO_MINIMA {
            let volume = volume_malha_fechada(malha).unwrap_or(f64::INFINITY);
            candidatas.push((fracao, volume, id.as_str()));
        }
    }
    let maior = candidatas
        .iter()
        .map(|c| c.0)
        .fold(f64::NEG_INFINITY, f64::max);
    candidatas
        .into_iter()
        .filter(|c| c.0 >= maior - tol::EMPATE_FRACAO)
        .min_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.2.cmp(b.2)))
        .map(|c| c.2)
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::elementos::{ElementoBim, MaterialConcreto};

    /// Prisma de base poligonal `pts` entre `z0` e `z1`, com a mesma orientação do protótipo.
    fn prisma(pts: &[[f64; 2]], z0: f64, z1: f64) -> MalhaBim {
        let n = pts.len();
        let mut vertices: Vec<[f64; 3]> = pts.iter().map(|&[x, y]| [x, y, z0]).collect();
        vertices.extend(pts.iter().map(|&[x, y]| [x, y, z1]));
        let mut faces: Vec<[usize; 3]> = Vec::new();
        for i in 1..n.saturating_sub(1) {
            faces.push([0, i + 1, i]);
            faces.push([n, n + i, n + i + 1]);
        }
        for i in 0..n {
            let j = (i + 1) % n;
            faces.push([i, j, n + j]);
            faces.push([i, n + j, n + i]);
        }
        MalhaBim {
            vertices,
            faces_triangulares: faces,
        }
    }

    /// Caixa retangular de centro `(cx, cy)`, lados `lx` × `ly`, girada de `rot` rad.
    fn caixa(cx: f64, cy: f64, lx: f64, ly: f64, z0: f64, z1: f64, rot: f64) -> MalhaBim {
        let (c, s) = (rot.cos(), rot.sin());
        let cantos = [
            (-lx / 2.0, -ly / 2.0),
            (lx / 2.0, -ly / 2.0),
            (lx / 2.0, ly / 2.0),
            (-lx / 2.0, ly / 2.0),
        ];
        let pts: Vec<[f64; 2]> = cantos
            .iter()
            .map(|&(x, y)| [cx + c * x - s * y, cy + s * x + c * y])
            .collect();
        prisma(&pts, z0, z1)
    }

    /// Caso: nome, eixos do conjunto e peças (id, malha).
    type Caso = (&'static str, Vec<Vec<[f64; 3]>>, Vec<(String, MalhaBim)>);

    /// Os dez casos do protótipo, com origem `(ox, oy)` (local ou UTM).
    fn casos(ox: f64, oy: f64) -> Vec<Caso> {
        let sap = ("S1".to_owned(), caixa(ox, oy, 2.0, 2.0, 0.0, 0.5, 0.0));
        let pil = (
            "P1".to_owned(),
            caixa(ox, oy, 0.4, 0.4, 0.5, 3.5, 30f64.to_radians()),
        );
        let laje = (
            "L1".to_owned(),
            prisma(
                &[
                    [ox, oy],
                    [ox + 6.0, oy],
                    [ox + 4.0, oy + 3.0],
                    [ox, oy + 3.0],
                ],
                0.0,
                0.3,
            ),
        );
        let v = (
            "V1".to_owned(),
            caixa(ox + 2.0, oy + 1.0, 3.0, 0.3, -0.3, 0.3, 0.0),
        );
        let vert = |z0: f64, z1: f64| vec![[ox + 0.05, oy + 0.05, z0], [ox + 0.05, oy + 0.05, z1]];
        let hor = |y: f64| vec![[ox + 1.0, oy + y, 0.15], [ox + 3.0, oy + y, 0.15]];
        vec![
            ("laje", vec![hor(1.5)], vec![laje.clone()]),
            (
                "arranque_pilar",
                vec![vert(0.05, 1.05)],
                vec![sap.clone(), pil.clone()],
            ),
            (
                "arranque_sapata",
                vec![vert(0.05, 0.85)],
                vec![sap.clone(), pil],
            ),
            (
                "espera_sem_pilar",
                vec![vert(0.05, 2.05)],
                vec![sap.clone()],
            ),
            ("raspa", vec![vert(0.45, 2.05)], vec![sap]),
            ("viga_na_laje", vec![hor(1.0)], vec![laje.clone(), v]),
            ("fora", vec![hor(5.0)], vec![laje.clone()]),
            (
                "uma_de_tres",
                vec![hor(1.5), hor(5.0), hor(6.0)],
                vec![laje.clone()],
            ),
            (
                "sete_barras_4_dentro",
                (0..7).map(|k| hor(1.0 + 0.6 * f64::from(k))).collect(),
                vec![laje.clone()],
            ),
            ("sem_eixo", Vec::new(), vec![laje]),
        ]
    }

    /// Resultado esperado por caso: (peça, fração da peça principal).
    fn esperado(nome: &str) -> (Option<&'static str>, f64) {
        match nome {
            "laje" => (Some("L1"), 1.0),
            "arranque_pilar" => (Some("P1"), 0.55),
            "arranque_sapata" => (Some("S1"), 0.5625),
            "espera_sem_pilar" => (Some("S1"), 0.225),
            "raspa" => (None, 0.03125),
            "viga_na_laje" => (Some("V1"), 1.0),
            "fora" => (None, 0.0),
            "uma_de_tres" => (Some("L1"), 0.333_333),
            "sete_barras_4_dentro" => (Some("L1"), 0.6),
            _ => (None, 0.0),
        }
    }

    #[test]
    fn casos_do_prototipo_local_e_utm() {
        for (ox, oy) in [(0.0, 0.0), (650_000.0, 7_000_000.0)] {
            for (nome, eixos, pecas) in casos(ox, oy) {
                let (peca, fracao) = esperado(nome);
                let vencedora = peca_do_conjunto(&eixos, &pecas);
                assert_eq!(vencedora, peca, "{nome} em ({ox}, {oy})");
                // A fração da peça esperada (ou da primeira, quando não há vencedora).
                let alvo = match (peca, pecas.first()) {
                    (Some(id), _) => pecas.iter().find(|(p, _)| p == id),
                    (None, Some(primeira)) => Some(primeira),
                    (None, None) => None,
                };
                if let Some((_, malha)) = alvo {
                    let medida = fracao_dentro(&eixos, malha);
                    assert!(
                        (medida - fracao).abs() <= 1e-6,
                        "{nome} em ({ox}, {oy}): fração {medida} != {fracao}"
                    );
                }
            }
        }
    }

    #[test]
    fn sem_eixo_e_sem_peca_sao_none() {
        let laje = (
            "L1".to_owned(),
            prisma(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]], 0.0, 1.0),
        );
        assert_eq!(peca_do_conjunto(&[], std::slice::from_ref(&laje)), None);
        assert_eq!(
            peca_do_conjunto(&[vec![[0.5, 0.5, 0.5], [0.6, 0.5, 0.5]]], &[]),
            None
        );
    }

    #[test]
    fn bueiro_barra_no_vao_de_uma_celula_e_none() {
        // Bueiro celular de duas células; a barra corre pelo meio do vão da 1ª célula, por dentro do
        // concreto apenas nas paredes, então a fração dentro do bueiro é zero.
        let bueiro = ElementoBim::BueiroCelular {
            id: "BC1".to_owned(),
            pavimento: "Fundação".to_owned(),
            inicio: [20.0, 1.0, -3.0],
            fim: [20.0, 15.0, -3.0],
            celulas: 2,
            largura_interna: 2.0,
            altura_interna: 1.5,
            espessura_parede: 0.25,
            espessura_laje: 0.3,
            material: MaterialConcreto::padrao(),
        };
        let malha = crate::geometria::gerar_malha(&bueiro).expect("malha do bueiro");
        // Vão central da primeira célula, no meio da altura interna (z do piso + 0,75 m).
        let x_vao = 20.0 - 0.25 - 1.0;
        let z_meio = -3.0 + 0.3 + 0.75;
        let eixo = vec![vec![[x_vao, 3.0, z_meio], [x_vao, 9.0, z_meio]]];
        let pecas = vec![("BC1".to_owned(), malha.clone())];
        assert_eq!(peca_do_conjunto(&eixo, &pecas), None);
        assert!(fracao_dentro(&eixo, &malha).abs() <= tol::RELATIVA_TESTE);
        // Controle: a mesma barra dentro da parede (deslocamento de -2,25 m do eixo) é concreto.
        let x_parede = 20.0 - 2.25;
        let na_parede = vec![vec![[x_parede, 3.0, z_meio], [x_parede, 9.0, z_meio]]];
        assert_eq!(peca_do_conjunto(&na_parede, &pecas), Some("BC1"));
    }

    #[test]
    fn empate_de_fracao_vence_menor_volume_depois_menor_id() {
        let pequena = prisma(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]], 0.0, 0.5);
        let grande = prisma(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]], 0.0, 2.0);
        let eixo = vec![vec![[0.1, 0.5, 0.25], [0.9, 0.5, 0.25]]];
        let pecas = vec![
            ("G".to_owned(), grande.clone()),
            ("P".to_owned(), pequena.clone()),
        ];
        assert_eq!(peca_do_conjunto(&eixo, &pecas), Some("P"));
        // Mesmo volume: o menor id.
        let pecas = vec![("Z".to_owned(), pequena.clone()), ("A".to_owned(), pequena)];
        assert_eq!(peca_do_conjunto(&eixo, &pecas), Some("A"));
    }

    #[test]
    fn indice_invalido_e_ponto_nao_finito_nao_entram_em_panico() {
        let mut malha = prisma(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]], 0.0, 1.0);
        malha.faces_triangulares.push([0, 1, 99]);
        let eixo = vec![vec![[0.5, 0.5, 0.5], [0.6, 0.5, 0.5]]];
        let f = fracao_dentro(&eixo, &malha);
        assert!((f - 1.0).abs() <= 1e-6, "{f}");
        let ruim = vec![vec![[f64::NAN, 0.5, 0.5], [f64::INFINITY, 0.5, 0.5]]];
        assert!(fracao_dentro(&ruim, &malha).abs() <= tol::RELATIVA_TESTE);
        assert_eq!(peca_do_conjunto(&ruim, &[("A".to_owned(), malha)]), None);
    }

    #[test]
    fn limite_de_fracao_e_inclusivo() {
        // Eixo de 0,46875 m em 10 pedaços de 0,046875 m; só o 1º está dentro da peça (x ≤ 0,05).
        // A soma em ponto flutuante dá fração exatamente 0,10: a peça tem de contar (`>=`).
        let peca = prisma(
            &[[-1.0, -1.0], [0.05, -1.0], [0.05, 1.0], [-1.0, 1.0]],
            -1.0,
            1.0,
        );
        let eixo = vec![vec![[0.0, 0.0, 0.0], [0.46875, 0.0, 0.0]]];
        let fracao = fracao_dentro(&eixo, &peca);
        assert_eq!(fracao.to_bits(), 0.1_f64.to_bits(), "fração {fracao:?}");
        assert_eq!(
            peca_do_conjunto(&eixo, &[("P".to_owned(), peca)]),
            Some("P")
        );
    }

    #[test]
    fn volume_ilegivel_perde_o_empate() {
        // Mesma fração (1,0) nas duas; a malha «A» tem uma face com índice inválido, então o volume
        // não se lê e ela perde para «P», mesmo com o id menor.
        let valida = prisma(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]], 0.0, 1.0);
        let mut ilegivel = valida.clone();
        ilegivel.faces_triangulares.push([0, 1, 99]);
        let eixo = vec![vec![[0.1, 0.5, 0.5], [0.9, 0.5, 0.5]]];
        let pecas = vec![("A".to_owned(), ilegivel), ("P".to_owned(), valida)];
        assert_eq!(peca_do_conjunto(&eixo, &pecas), Some("P"));
    }

    #[test]
    fn malha_sem_vertice_da_zero() {
        let vazia = MalhaBim {
            vertices: Vec::new(),
            faces_triangulares: Vec::new(),
        };
        let eixo = vec![vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]]];
        assert!(fracao_dentro(&eixo, &vazia).abs() <= tol::RELATIVA_TESTE);
    }

    #[test]
    fn amostragem_escolhe_cinco_barras_igualmente_espacadas() {
        assert_eq!(barras_amostradas(3), vec![0, 1, 2]);
        assert_eq!(barras_amostradas(7), vec![0, 1, 3, 4, 6]);
        assert_eq!(barras_amostradas(0), Vec::<usize>::new());
    }

    #[test]
    fn malha_invertida_nao_conta_como_dentro() {
        // Mesma caixa com as faces viradas (orientação para dentro): fração 0, como no protótipo.
        let m = caixa(0.0, 0.0, 2.0, 2.0, 0.0, 1.0, 0.0);
        let mut invertida = m.clone();
        for f in &mut invertida.faces_triangulares {
            f.swap(1, 2);
        }
        let eixo = vec![vec![[-0.5, 0.0, 0.5], [0.5, 0.0, 0.5]]];
        assert!(
            (fracao_dentro(&eixo, &m) - 1.0).abs() <= 1e-9,
            "{}",
            fracao_dentro(&eixo, &m)
        );
        assert!(fracao_dentro(&eixo, &invertida).abs() <= 1e-12);
        let pecas = vec![("C1".to_owned(), invertida)];
        assert_eq!(peca_do_conjunto(&eixo, &pecas), None);
    }
}

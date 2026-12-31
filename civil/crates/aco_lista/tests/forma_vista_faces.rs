//! Atribuição de face da malha do sólido (`aco_lista::forma_vista::faces_da_malha`, regras F1 a F6b), Tabela 1 da
//! Etapa 2C1. Entrada: os arquivos dourados `tests/dados/forma_vista/*.txt`, lidos pelo leitor comum. Os números
//! esperados (vivas, abertas, volume, faixas e contagens) vêm do protótipo `rotulo.py` e do próprio arquivo.
#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr,
    clippy::float_cmp
)]

mod forma_vista_comum;

#[allow(dead_code)]
#[path = "forma_vista_comum/ajuda.rs"]
mod ajuda;

use std::time::Instant;

use aco_lista::forma_vista::{
    ErroFormaVista, FacesDaMalha, MalhaForma, PecaForma, SuperficieFace, faces_da_malha,
};
use ajuda::malha_de;
use forma_vista_comum as comum;

/// Tolerância de distância, em metros, para «as duas superfícies são iguais» na conta à parte (1 µm).
const TOL_IGUAL: f64 = 1e-6;

/// Nomes dos 39 arquivos dourados, na ordem do diretório.
fn nomes_dourados() -> Vec<String> {
    let pasta = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/dados/forma_vista");
    let mut nomes: Vec<String> = std::fs::read_dir(pasta)
        .expect("pasta dos dourados")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter_map(|n| n.strip_suffix(".txt").map(str::to_owned))
        .collect();
    nomes.sort();
    nomes
}

/// Atribui faces à malha do arquivo, com as superfícies na ordem do arquivo.
fn atribui(m: &MalhaForma) -> FacesDaMalha {
    faces_da_malha(&m.vertices, &m.triangulos, m.superficies.clone()).expect("malha do arquivo")
}

/// Peça da malha com as faces achadas (`PecaForma::nova`).
fn peca_com(m: &MalhaForma, f: &FacesDaMalha) -> PecaForma {
    let nova = MalhaForma {
        vertices: m.vertices.clone(),
        triangulos: m.triangulos.clone(),
        face_do_triangulo: f.face_do_triangulo.clone(),
        superficies: f.superficies.clone(),
    };
    PecaForma::nova(&nova).expect("peça com as faces achadas")
}

/// Distância de `p` a uma superfície (conta à parte do teste, para planos, cones, esferas e toros). `None` para
/// spline, que a conta à parte não calcula.
fn distancia(s: &SuperficieFace, p: [f64; 3]) -> Option<f64> {
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let norm = |a: [f64; 3]| dot(a, a).sqrt();
    let scale = |a: [f64; 3], k: f64| [a[0] * k, a[1] * k, a[2] * k];
    match s {
        SuperficieFace::Plano { ponto, normal } => {
            let n = scale(*normal, 1.0 / norm(*normal));
            Some(dot(sub(p, *ponto), n).abs())
        }
        SuperficieFace::Cone {
            centro,
            eixo,
            raio,
            seno_semi,
            cos_semi,
        } => {
            let a = scale(*eixo, 1.0 / norm(*eixo));
            let w = sub(p, *centro);
            let h = dot(w, a);
            let rad = sub(w, scale(a, h));
            let tg = seno_semi / cos_semi;
            let d = (norm(rad) - (raio.abs() + h * tg).abs()).abs();
            Some(d / (1.0 + tg * tg).sqrt())
        }
        SuperficieFace::Esfera { centro, raio } => Some((norm(sub(p, *centro)) - raio.abs()).abs()),
        SuperficieFace::Toro {
            centro,
            normal,
            raio_maior,
            raio_menor,
        } => {
            let a = scale(*normal, 1.0 / norm(*normal));
            let w = sub(p, *centro);
            let rad = sub(w, scale(a, dot(w, a)));
            let t = sub(w, scale(scale(rad, 1.0 / norm(rad)), raio_maior.abs()));
            Some((norm(t) - raio_menor.abs()).abs())
        }
        SuperficieFace::Spline(_) | SuperficieFace::SemLeitor => None,
    }
}

/// «As duas superfícies são iguais» para o triângulo de cantos `cantos`: a mesma superfície, ou cada canto a até
/// `TOL_IGUAL` das duas (conta à parte).
fn iguais(a: &SuperficieFace, b: &SuperficieFace, cantos: &[[f64; 3]; 3]) -> bool {
    if a == b {
        return true;
    }
    cantos.iter().all(|&c| {
        matches!((distancia(a, c), distancia(b, c)), (Some(da), Some(db)) if da <= TOL_IGUAL && db <= TOL_IGUAL)
    })
}

/// Os três cantos do triângulo `t` da malha.
fn cantos_do(m: &MalhaForma, t: usize) -> [[f64; 3]; 3] {
    let tri = m.triangulos[t];
    [m.vertices[tri[0]], m.vertices[tri[1]], m.vertices[tri[2]]]
}

/// Caixa 1 m x 1 m x 1 m: 6 faces planas, 12 triângulos. Faces na ordem: fundo, topo, frente, trás, esquerda, direita.
fn caixa() -> MalhaForma {
    let vertices = vec![
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 1.0],
        [1.0, 1.0, 1.0],
        [0.0, 1.0, 1.0],
    ];
    let quads: [([usize; 4], usize); 6] = [
        ([0, 3, 2, 1], 0),
        ([4, 5, 6, 7], 1),
        ([0, 1, 5, 4], 2),
        ([3, 7, 6, 2], 3),
        ([0, 4, 7, 3], 4),
        ([1, 2, 6, 5], 5),
    ];
    let normais = [
        ([0.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
        ([0.0, 0.0, 1.0], [0.0, 0.0, 1.0]),
        ([0.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
        ([0.0, 1.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, 0.0], [-1.0, 0.0, 0.0]),
        ([1.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
    ];
    let mut triangulos = Vec::new();
    let mut face = Vec::new();
    for (q, f) in quads {
        triangulos.push([q[0], q[1], q[2]]);
        triangulos.push([q[0], q[2], q[3]]);
        face.push(f);
        face.push(f);
    }
    let superficies = normais
        .iter()
        .map(|(p, n)| SuperficieFace::Plano {
            ponto: *p,
            normal: *n,
        })
        .collect();
    MalhaForma {
        vertices,
        triangulos,
        face_do_triangulo: face,
        superficies,
    }
}

/// Arquivo dourado `nome` como malha.
fn dourado(nome: &str) -> MalhaForma {
    malha_de(&comum::carregar(nome))
}

#[test]
fn todas_as_pecas_dao_as_arestas_e_o_volume_do_arquivo() {
    let nomes = nomes_dourados();
    assert_eq!(nomes.len(), 39, "são 39 peças de fôrma");
    for nome in &nomes {
        let arq = comum::carregar(nome);
        let m = malha_de(&arq);
        let f = atribui(&m);
        assert_eq!(f.sem_face, 0, "{nome}: sem_face");
        let peca = peca_com(&m, &f);
        let Some(esp) = &arq.peca else {
            continue;
        };
        if nome == "ancora_sem_leitor" {
            let diff = peca.arestas_vivas().abs_diff(239);
            assert!(
                diff <= 3,
                "{nome}: vivas {} fora de 239 ± 3",
                peca.arestas_vivas()
            );
        } else {
            assert_eq!(peca.arestas_vivas(), esp.vivas, "{nome}: vivas");
        }
        assert_eq!(peca.arestas_abertas(), esp.abertas, "{nome}: abertas");
        let erro = (peca.volume_m3() - esp.volume).abs();
        assert!(
            erro <= 1e-9 * esp.volume.abs(),
            "{nome}: volume {} x {}",
            peca.volume_m3(),
            esp.volume
        );
    }
}

#[test]
fn rotulo_diferente_do_arquivo_so_com_superficies_iguais() {
    for nome in nomes_dourados() {
        let arq = comum::carregar(&nome);
        let m = malha_de(&arq);
        let f = atribui(&m);
        for t in 0..m.triangulos.len() {
            let do_arquivo = m.face_do_triangulo[t];
            let nosso = f.face_do_triangulo[t];
            if do_arquivo == nosso {
                continue;
            }
            let a = m
                .superficies
                .get(do_arquivo)
                .cloned()
                .unwrap_or(SuperficieFace::SemLeitor);
            let b = f.superficies[nosso].clone();
            assert!(
                iguais(&a, &b, &cantos_do(&m, t)),
                "{nome}: triângulo {t} com rótulo {nosso}, arquivo {do_arquivo}, superfícies diferentes"
            );
        }
    }
}

#[test]
fn tomada_tem_644_rotulos_diferentes_nos_pares_medidos() {
    // Medido em 29/12/2026 (2C1). O protótipo dá 644 no total; o par (37, 38) e (37, 39) não estava na lista do
    // contrato: as faces 37, 38 e 39 são TRÊS registros do mesmo plano (mesmo ponto e normal), então o triângulo
    // de 38 ou 39 cabe em 37 (a primeira) e fica lá. A conta à parte (`rotulo_...`) confirma a igualdade.
    let m = dourado("tomada");
    let f = atribui(&m);
    let mut contagem: std::collections::BTreeMap<(usize, usize), usize> = Default::default();
    let mut diferentes = 0_usize;
    for t in 0..m.triangulos.len() {
        let do_arquivo = m.face_do_triangulo[t];
        let nosso = f.face_do_triangulo[t];
        if do_arquivo != nosso {
            diferentes += 1;
            *contagem.entry((do_arquivo, nosso)).or_insert(0) += 1;
        }
    }
    assert_eq!(diferentes, 644, "triângulos com rótulo diferente");
    let esperado: std::collections::BTreeMap<(usize, usize), usize> = [
        ((7, 6), 258),
        ((24, 23), 4),
        ((36, 35), 258),
        ((38, 37), 62),
        ((39, 37), 62),
    ]
    .into_iter()
    .collect();
    assert_eq!(
        contagem, esperado,
        "pares (arquivo, nosso) e quantos triângulos"
    );
}

#[test]
fn ordem_invertida_mantem_as_arestas_e_conta_fora_de_ordem() {
    for (nome, fora) in [("caixa_furo", 1166_usize), ("ancora", 11739_usize)] {
        let arq = comum::carregar(nome);
        let mut m = malha_de(&arq);
        let normal = atribui(&m);
        let peca_normal = peca_com(&m, &normal);
        m.superficies.reverse();
        let invertida = atribui(&m);
        assert_eq!(invertida.fora_de_ordem, fora, "{nome}: fora_de_ordem");
        let peca = peca_com(&m, &invertida);
        assert_eq!(
            peca.arestas_vivas(),
            peca_normal.arestas_vivas(),
            "{nome}: vivas"
        );
    }
}

#[test]
fn superficie_sem_leitor_no_meio_nao_muda_os_rotulos() {
    let arq = comum::carregar("caixa_furo");
    let mut m = malha_de(&arq);
    let f_arquivo = m.face_do_triangulo.clone();
    let indice = m
        .superficies
        .iter()
        .position(|s| matches!(s, SuperficieFace::Cone { .. }))
        .expect("caixa_furo tem o cilindro");
    m.superficies[indice] = SuperficieFace::SemLeitor;
    let f = atribui(&m);
    assert_eq!(
        f.face_do_triangulo, f_arquivo,
        "rótulos iguais aos do arquivo"
    );
}

#[test]
fn vertice_folgado_entra_com_a_folga_de_um_milimetro() {
    let mut m = caixa();
    m.vertices[0][2] += 0.0003;
    let f = atribui(&m);
    assert!(f.folgados > 0, "folgados");
    assert_eq!(f.sem_face, 0, "sem_face");
}

#[test]
fn face_sem_superficie_vai_para_a_extra() {
    let mut m = caixa();
    let topo = m
        .superficies
        .iter()
        .position(|s| matches!(s, SuperficieFace::Plano { normal, .. } if normal[2] > 0.5))
        .expect("caixa tem o topo");
    m.superficies.remove(topo);
    for face in m.face_do_triangulo.iter_mut() {
        if *face == topo {
            *face = usize::MAX;
        } else if *face > topo {
            *face -= 1;
        }
    }
    let f = atribui(&m);
    assert_eq!(f.sem_face, 2, "sem_face");
    let extra = f.superficies.len() - 1;
    let na_extra = f.face_do_triangulo.iter().filter(|&&x| x == extra).count();
    assert_eq!(na_extra, 2, "dois triângulos na face extra");
    assert_eq!(f.superficies[extra], SuperficieFace::SemLeitor);
}

#[test]
fn utm_nao_muda_os_rotulos() {
    let arq = comum::carregar("caixa_furo");
    let m = malha_de(&arq);
    let f_arquivo = m.face_do_triangulo.clone();
    let u = m.com_translacao([650_000.0, 7_100_000.0, 100.0]);
    let f = atribui(&u);
    assert_eq!(
        f.face_do_triangulo, f_arquivo,
        "rótulos iguais aos do arquivo"
    );
}

#[test]
fn entradas_ruins_dao_erro_ou_sem_leitor_sem_panico() {
    let vazio = faces_da_malha(&[[0.0; 3]], &[], Vec::new());
    assert_eq!(vazio, Err(ErroFormaVista::MalhaVazia));

    let fora = faces_da_malha(&[[0.0; 3]], &[[0, 0, 1]], Vec::new());
    assert_eq!(
        fora,
        Err(ErroFormaVista::VerticeInexistente { triangulo: 0 })
    );

    let m = caixa();
    let mut com_nan = m.superficies.clone();
    com_nan[0] = SuperficieFace::Plano {
        ponto: [f64::NAN, 0.0, 0.0],
        normal: [0.0, 0.0, 1.0],
    };
    let r = faces_da_malha(&m.vertices, &m.triangulos, com_nan).expect("NaN não é erro");
    assert_eq!(r.superficies[0], SuperficieFace::SemLeitor);

    let nenhuma = faces_da_malha(&m.vertices, &m.triangulos, Vec::new()).expect("sem superfície");
    assert_eq!(nenhuma.sem_face, m.triangulos.len());
    assert!(nenhuma.face_do_triangulo.iter().all(|&f| f == 0));
}

/// 200 faces planas (z = k), 17 x 17 pontos cada: 102 400 triângulos. Cada triângulo tem a face k.
fn malha_grande() -> (MalhaForma, Vec<usize>) {
    let lado = 17_usize;
    let faces = 200_usize;
    let mut vertices = Vec::new();
    let mut triangulos = Vec::new();
    let mut esperado = Vec::new();
    for k in 0..faces {
        let base = vertices.len();
        for j in 0..lado {
            for i in 0..lado {
                vertices.push([i as f64 * 0.1, j as f64 * 0.1, k as f64]);
            }
        }
        for j in 0..lado - 1 {
            for i in 0..lado - 1 {
                let a = base + j * lado + i;
                let b = a + 1;
                let c = a + lado + 1;
                let d = a + lado;
                triangulos.push([a, b, c]);
                triangulos.push([a, c, d]);
                esperado.push(k);
                esperado.push(k);
            }
        }
    }
    let superficies = (0..faces)
        .map(|k| SuperficieFace::Plano {
            ponto: [0.0, 0.0, k as f64],
            normal: [0.0, 0.0, 1.0],
        })
        .collect();
    let m = MalhaForma {
        vertices,
        triangulos,
        face_do_triangulo: esperado.clone(),
        superficies,
    };
    (m, esperado)
}

#[test]
#[ignore = "tempo: rodar com --release"]
fn cem_mil_triangulos_em_duzentas_faces_em_ate_dois_segundos() {
    let (m, esperado) = malha_grande();
    assert!(m.triangulos.len() >= 100_000);
    let inicio = Instant::now();
    let f = faces_da_malha(&m.vertices, &m.triangulos, m.superficies.clone()).expect("malha");
    let tempo = inicio.elapsed();
    eprintln!("tempo: {tempo:?} para {} triângulos", m.triangulos.len());
    assert_eq!(f.face_do_triangulo, esperado, "rótulos da malha grande");
    if !cfg!(debug_assertions) {
        assert!(tempo.as_secs_f64() <= 2.0, "tempo {tempo:?} acima de 2 s");
    }
}

/// Os três cantos do triângulo `t` a até `TOL_IGUAL` da superfície `s` (conta à parte).
fn cabe_por_conta(s: &SuperficieFace, cantos: &[[f64; 3]; 3]) -> bool {
    cantos
        .iter()
        .all(|&c| distancia(s, c).is_some_and(|d| d <= TOL_IGUAL))
}

#[test]
fn triangulos_que_cabem_em_duas_faces_ficam_com_o_rotulo_do_arquivo() {
    // Âncora: o triângulo 10279 cabe nas faces 7 e 8, e o 10591, nas faces 8 e 9 (conta à parte: cada canto a até 1 µm).
    // O arquivo (CAD) põe os dois na 8. A repartição de F4 olha o triângulo anterior (`k - 1`) e muda esses dois
    // rótulos se o corte errar a conta.
    let arq = comum::carregar("ancora");
    let m = malha_de(&arq);
    let f = atribui(&m);
    for (t, a, b) in [(10279_usize, 7_usize, 8_usize), (10591, 8, 9)] {
        let cantos = cantos_do(&m, t);
        assert!(
            cabe_por_conta(&m.superficies[a], &cantos),
            "triângulo {t} deve caber na face {a}"
        );
        assert!(
            cabe_por_conta(&m.superficies[b], &cantos),
            "triângulo {t} deve caber na face {b}"
        );
        assert_eq!(
            f.face_do_triangulo[t], m.face_do_triangulo[t],
            "triângulo {t}: rótulo igual ao do arquivo"
        );
    }
}

/// Produto vetorial (conta à parte do teste).
fn cruz3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Vetor unitário (conta à parte do teste).
fn unit3(a: [f64; 3]) -> [f64; 3] {
    let n = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    [a[0] / n, a[1] / n, a[2] / n]
}

#[test]
fn reparticao_nao_leva_para_a_face_seguinte_quem_nao_cabe_nela() {
    // Cilindro de raio 1 (face 0) e plano (face 1). Triângulos: t0 e t1 cabem no cilindro. t1 tem a normal igual à do
    // plano, mas os cantos a 1 mm dele: não cabe no plano. t2 está no plano, longe do cilindro.
    // F4 em t2: não cabe na 0, cabe na 1. t1 não cabe na 1, então o corte fica em t2 e o rótulo esperado é [0, 0, 1].
    // Se a conta olhar o triângulo anterior sem conferir se ele cabe na 1, t1 vai para a 1 (a normal dele bate mais
    // com o plano do que com o cilindro): é esse o erro que o teste pega.
    let a = 1e-3_f64;
    let (s, c) = (a.sin(), a.cos());
    let p1 = [c, -s, 0.0];
    let p2 = [c, s, 0.0];
    let p3 = [1.0, 0.0, 1e-3];
    let gira90 = |p: [f64; 3]| [-p[1], p[0], p[2]];
    let normal_t1 = unit3(cruz3(
        [p2[0] - p1[0], p2[1] - p1[1], p2[2] - p1[2]],
        [p3[0] - p1[0], p3[1] - p1[1], p3[2] - p1[2]],
    ));
    let p0 = [10.0, 0.0, 0.0];
    let eixo_y = [0.0, 1.0, 0.0];
    let w = cruz3(normal_t1, eixo_y);
    let q = [
        p0,
        [p0[0], p0[1] + 1.0, p0[2]],
        [p0[0] + w[0], p0[1] + w[1], p0[2] + w[2]],
    ];
    let vertices = vec![
        gira90(p1),
        gira90(p2),
        gira90(p3),
        p1,
        p2,
        p3,
        q[0],
        q[1],
        q[2],
    ];
    let triangulos = vec![[0, 1, 2], [3, 4, 5], [6, 7, 8]];
    let cilindro = SuperficieFace::Cone {
        centro: [0.0; 3],
        eixo: [0.0, 0.0, 1.0],
        raio: 1.0,
        seno_semi: 0.0,
        cos_semi: 1.0,
    };
    let plano = SuperficieFace::Plano {
        ponto: p0,
        normal: normal_t1,
    };
    let superficies = vec![cilindro.clone(), plano.clone()];
    let cantos_t1 = [p1, p2, p3];
    assert!(cabe_por_conta(&cilindro, &cantos_t1), "t1 cabe no cilindro");
    assert!(
        cantos_t1
            .iter()
            .all(|&c| distancia(&plano, c).is_some_and(|d| d > 1e-4)),
        "t1 não cabe no plano"
    );
    let f = faces_da_malha(&vertices, &triangulos, superficies).expect("malha");
    assert_eq!(
        f.face_do_triangulo,
        vec![0, 0, 1],
        "rótulos pela conta de F4"
    );
}

/// Insere uma `SemLeitor` na posição `pos` da lista de superfícies e desloca os rótulos das faces de `pos` para a
/// frente (a face que ficava em `pos` passa a `pos + 1`).
fn com_sem_leitor_em(m: &MalhaForma, pos: usize) -> MalhaForma {
    let mut out = m.clone();
    out.superficies.insert(pos, SuperficieFace::SemLeitor);
    for face in out.face_do_triangulo.iter_mut() {
        if *face >= pos {
            *face += 1;
        }
    }
    out
}

/// Ruído determinístico (semente fixa, LCG de 64 bits) de amplitude `amp` em cada coordenada dos vértices.
fn ruidar(vertices: &mut [[f64; 3]], semente: u64, amp: f64) {
    let mut estado = semente;
    for v in vertices.iter_mut() {
        for c in v.iter_mut() {
            estado = estado
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let u = (estado >> 11) as f64 / (1_u64 << 53) as f64;
            *c += (2.0 * u - 1.0) * amp;
        }
    }
}

#[test]
fn caixa_com_vertice_a_2_micrometros_e_sem_leitor_nao_zera_as_arestas() {
    // Vértice 0 (fundo) 2 µm acima do plano do fundo: nenhuma face cabe nele com 1 µm, só com 1 mm. A `SemLeitor`
    // fica no fim, no começo e no meio da lista (entre o trás e a esquerda). As 12 arestas da caixa continuam vivas.
    let mut base = caixa();
    base.vertices[0][2] += 0.000_002;
    for pos in [0_usize, 4, 6] {
        let m = com_sem_leitor_em(&base, pos);
        let f = atribui(&m);
        let peca = peca_com(&m, &f);
        assert_eq!(
            peca.arestas_vivas(),
            12,
            "SemLeitor na posição {pos}: arestas vivas"
        );
        assert_eq!(
            peca.arestas_abertas(),
            0,
            "SemLeitor na posição {pos}: abertas"
        );
    }
}

#[test]
fn ancora_com_ruido_de_3_micrometros_e_face_curva_sem_leitor_da_239() {
    // Âncora com ruído de ±3 µm (semente fixa) em todos os vértices, e uma das três faces curvas com mais triângulos
    // trocada por `SemLeitor`. As arestas vivas da peça são as da própria peça: 239 (dourado).
    let base = malha_de(&comum::carregar("ancora"));
    let mut curvas: Vec<(usize, usize)> = (0..base.superficies.len())
        .filter(|&k| !matches!(base.superficies[k], SuperficieFace::Plano { .. }))
        .map(|k| {
            (
                base.face_do_triangulo.iter().filter(|&&x| x == k).count(),
                k,
            )
        })
        .collect();
    curvas.sort_by(|a, b| b.cmp(a));
    assert!(curvas.len() >= 3, "a âncora tem três faces curvas");
    for (triangulos, k) in curvas.into_iter().take(3) {
        let mut m = base.clone();
        ruidar(&mut m.vertices, 0x2C1_0001, 3e-6);
        m.superficies[k] = SuperficieFace::SemLeitor;
        let f = atribui(&m);
        let peca = peca_com(&m, &f);
        assert_eq!(
            peca.arestas_vivas(),
            239,
            "face curva {k} ({triangulos} triângulos) sem leitor: arestas vivas"
        );
    }
}

#[test]
fn dezesseis_mil_triangulos_em_duas_faces_quase_iguais_em_ate_dois_segundos() {
    // Duas faces planas a 0,7 µm uma da outra (z = 0,8 µm e z = 1,5 µm): quase todo triângulo cabe nas duas. O último
    // triângulo fica em z = 1,6 µm, só cabe na segunda: a F4 repartiria os 16 mil triângulos de trás, com a conta
    // antiga, que é quadrática.
    let lado = 90_usize;
    let mut vertices: Vec<[f64; 3]> = Vec::new();
    let mut triangulos: Vec<[usize; 3]> = Vec::new();
    for j in 0..=lado {
        for i in 0..=lado {
            vertices.push([i as f64 * 0.01, j as f64 * 0.01, 0.000_000_8]);
        }
    }
    for j in 0..lado {
        for i in 0..lado {
            let a = j * (lado + 1) + i;
            let (b, c, d) = (a + 1, a + lado + 2, a + lado + 1);
            triangulos.push([a, b, c]);
            triangulos.push([a, c, d]);
        }
    }
    let base = vertices.len();
    vertices.extend([
        [0.0, 0.0, 0.000_001_6],
        [0.01, 0.0, 0.000_001_6],
        [0.0, 0.01, 0.000_001_6],
    ]);
    triangulos.push([base, base + 1, base + 2]);
    let superficies = vec![
        SuperficieFace::Plano {
            ponto: [0.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
        },
        SuperficieFace::Plano {
            ponto: [0.0, 0.0, 0.000_001_5],
            normal: [0.0, 0.0, 1.0],
        },
    ];
    assert!(
        triangulos.len() >= 16_000,
        "{} triângulos",
        triangulos.len()
    );
    let inicio = Instant::now();
    let f = faces_da_malha(&vertices, &triangulos, superficies).expect("malha");
    let tempo = inicio.elapsed();
    eprintln!("tempo: {tempo:?} para {} triângulos", triangulos.len());
    let ultimo = triangulos.len() - 1;
    assert!(
        f.face_do_triangulo[..ultimo].iter().all(|&x| x == 0),
        "os de trás ficam na primeira face"
    );
    assert_eq!(
        f.face_do_triangulo[ultimo], 1,
        "o último vai para a segunda"
    );
    assert!(tempo.as_secs_f64() <= 2.0, "tempo {tempo:?} acima de 2 s");
}

/// Estádio extrudado (comprimento reto 2 m, raio `r`, `n` cordas por meia volta, altura 1 m). Faces: fundo, topo, plano
/// y = −r, cilindro +X, plano y = +r, cilindro −X. Os cilindros são tangentes aos planos.
fn estadio(r: f64, n: usize) -> MalhaForma {
    use std::f64::consts::PI;
    let ponto = |x: f64, a: f64| [x + r * a.cos(), r * a.sin()];
    let mut anel: Vec<[f64; 2]> = Vec::new();
    for (x, inicio) in [(1.0, -PI / 2.0), (-1.0, PI / 2.0)] {
        for i in 0..=n {
            anel.push(ponto(x, inicio + PI * i as f64 / n as f64));
        }
    }
    let m = anel.len();
    let vertices: Vec<[f64; 3]> = [0.0, 1.0]
        .iter()
        .flat_map(|&z| anel.iter().map(move |p| [p[0], p[1], z]))
        .collect();
    let mut faces: Vec<Vec<[usize; 3]>> = vec![Vec::new(); 6];
    for i in 0..n {
        let (a, b, c, d) = (i, i + 1, m - 2 - i, m - 1 - i);
        faces[0].extend([[a, c, b], [a, d, c]]);
        faces[1].extend([[m + a, m + b, m + c], [m + a, m + c, m + d]]);
    }
    for i in 0..m {
        let j = (i + 1) % m;
        let f = match i {
            _ if i < n => 3,
            _ if i == n => 4,
            _ if i < m - 1 => 5,
            _ => 2,
        };
        faces[f].extend([[i, j, m + j], [i, m + j, m + i]]);
    }
    let plano = |ponto: [f64; 3], normal: [f64; 3]| SuperficieFace::Plano { ponto, normal };
    let cilindro = |x: f64| SuperficieFace::Cone {
        centro: [x, 0.0, 0.0],
        eixo: [0.0, 0.0, 1.0],
        raio: r,
        seno_semi: 0.0,
        cos_semi: 1.0,
    };
    MalhaForma {
        vertices,
        face_do_triangulo: (0..6).flat_map(|k| vec![k; faces[k].len()]).collect(),
        triangulos: faces.into_iter().flatten().collect(),
        superficies: vec![
            plano([0.0; 3], [0.0, 0.0, -1.0]),
            plano([0.0, 0.0, 1.0], [0.0, 0.0, 1.0]),
            plano([0.0, -r, 0.0], [0.0, -1.0, 0.0]),
            cilindro(1.0),
            plano([0.0, r, 0.0], [0.0, 1.0, 0.0]),
            cilindro(-1.0),
        ],
    }
}

#[test]
fn sem_leitor_tangente_a_plano_em_peca_exata_nao_perde_tira() {
    // R 0,2 m e 32 cordas: a 1ª tira do cilindro fica a 0,96 mm do plano tangente. Com a folga de 1 mm e alinhamento
    // 0,5 ela ia para o plano, e aparecia uma aresta falsa (133 em vez de 132).
    for (r, n) in [(0.05, 32_usize), (0.2, 32), (0.2, 64)] {
        for sem in [vec![3_usize], vec![3, 5]] {
            let mut m = estadio(r, n);
            for &k in &sem {
                m.superficies[k] = SuperficieFace::SemLeitor;
            }
            let f = atribui(&m);
            assert_eq!(
                f.face_do_triangulo, m.face_do_triangulo,
                "R {r}, n {n}, {sem:?}"
            );
            assert_eq!((f.fora_de_ordem, f.folgados, f.sem_face), (0, 0, 0));
        }
    }
}

#[test]
fn faces_com_ruido_depois_da_sem_leitor_nao_ficam_nela() {
    // Todos os vértices com ruído de mais de 1 µm: depois da `SemLeitor` não há triângulo que caiba a 1 µm.
    // (peça, face trocada, ruído, arestas vivas com os rótulos do arquivo, medidas na própria malha com ruído).
    for (nome, k, amp) in [
        ("cilindro", 0_usize, 8e-6),
        ("cilindro_cone", 2, 8e-6),
        ("retangulo_arredondado", 2, 8e-6),
        ("tomada", 19, 3e-6),
        ("tomada", 13, 8e-6),
    ] {
        let mut m = dourado(nome);
        ruidar(&mut m.vertices, 3 * 7919, amp);
        m.superficies[k] = SuperficieFace::SemLeitor;
        let certo = PecaForma::nova(&m)
            .expect("peça do arquivo")
            .arestas_vivas();
        let nosso = peca_com(&m, &atribui(&m)).arestas_vivas();
        assert_eq!(nosso, certo, "{nome}, face {k}, ruído {amp}");
    }
}

#[test]
fn caixa_toda_com_ruido_e_sem_leitor_em_cada_posicao_da_os_rotulos_e_os_contadores() {
    // Fundo em 2 µm: os 12 rótulos certos em qualquer posição da `SemLeitor`, também na 0, e os 2 do fundo folgados.
    for pos in 0..=6_usize {
        let mut base = caixa();
        for v in base.vertices.iter_mut().take(4) {
            v[2] = 0.000_002;
        }
        let m = com_sem_leitor_em(&base, pos);
        let f = atribui(&m);
        assert_eq!(f.face_do_triangulo, m.face_do_triangulo, "posição {pos}");
        assert_eq!(f.sem_face, 0, "posição {pos}");
        assert_eq!((f.folgados, f.fora_de_ordem), (2, 0), "posição {pos}");
    }
}

#[test]
fn face_anterior_achada_a_partir_da_sem_leitor_conta_fora_de_ordem() {
    // Topo, `SemLeitor` (com um triângulo dela) e de novo o topo: o último é da face 0, já passada.
    let vertices = vec![
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 1.0],
        [1.0, 1.0, 1.0],
        [0.0, 1.0, 1.0],
        [5.0, 0.0, 0.0],
        [5.0, 1.0, 0.3],
        [6.0, 0.0, 0.7],
    ];
    let topo = SuperficieFace::Plano {
        ponto: [0.0, 0.0, 1.0],
        normal: [0.0, 0.0, 1.0],
    };
    let f = faces_da_malha(
        &vertices,
        &[[0, 1, 2], [4, 5, 6], [0, 2, 3]],
        vec![topo, SuperficieFace::SemLeitor],
    )
    .expect("malha");
    assert_eq!(f.face_do_triangulo, vec![0, 1, 0]);
    assert_eq!((f.fora_de_ordem, f.folgados, f.sem_face), (1, 0, 0));
}

#[test]
fn sem_leitor_grande_depois_de_muitas_faces_em_ate_dois_segundos() {
    // 100 planos de 2 triângulos e uma face sem leitor de 60 mil: a conta de cada triângulo dela olha todas as faces.
    let (mut vertices, mut triangulos, mut superficies) = (Vec::new(), Vec::new(), Vec::new());
    for k in 0..100 {
        let (b, z) = (vertices.len(), k as f64);
        vertices.extend([[0.0, 0.0, z], [1.0, 0.0, z], [1.0, 1.0, z], [0.0, 1.0, z]]);
        triangulos.extend([[b, b + 1, b + 2], [b, b + 2, b + 3]]);
        superficies.push(SuperficieFace::Plano {
            ponto: [0.0, 0.0, z],
            normal: [0.0, 0.0, 1.0],
        });
    }
    let (b, nu, nv) = (vertices.len(), 240_usize, 125_usize);
    for i in 0..=nu {
        for j in 0..=nv {
            let a = i as f64 / nu as f64 * 6.0;
            vertices.push([5.0 + 2.0 * a.cos(), a.sin(), j as f64 * 0.013 + 0.37]);
        }
    }
    for i in 0..nu {
        for j in 0..nv {
            let p = b + i * (nv + 1) + j;
            triangulos.extend([[p, p + nv + 1, p + 1], [p + 1, p + nv + 1, p + nv + 2]]);
        }
    }
    superficies.push(SuperficieFace::SemLeitor);
    let inicio = Instant::now();
    let f = faces_da_malha(&vertices, &triangulos, superficies).expect("malha");
    let tempo = inicio.elapsed();
    assert!(f.face_do_triangulo[200..].iter().all(|&x| x == 100));
    assert!(tempo.as_secs_f64() <= 2.0, "tempo {tempo:?} acima de 2 s");
}

#[test]
fn folga_para_outra_face_troca_a_atual_e_a_volta_conta_fora_de_ordem() {
    // Faces 0 e 1: planos z = 0 e z = 0,5, ambos com leitor; face 2 sem leitor. O triângulo 1 está 5 µm acima do plano 1:
    // só cabe nele com a folga de 10 µm, e a face 0 fica a 0,5 m. Ele passa para a face 1, que vira a atual. O triângulo
    // 2 está no plano 0: não cabe na 1, e volta para a 0 pela regra b. A face 0 já ficou para trás: conta fora de ordem.
    // Valores pela geometria (não pela saída do programa): rótulos [0, 1, 0]; 1 folgado; 1 fora de ordem; 0 sem face.
    let vertices = vec![
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 0.500_005],
        [1.0, 0.0, 0.500_005],
        [0.0, 1.0, 0.500_005],
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
    ];
    let triangulos = [[0, 1, 2], [3, 4, 5], [6, 7, 8]];
    let superficies = vec![
        SuperficieFace::Plano {
            ponto: [0.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
        },
        SuperficieFace::Plano {
            ponto: [0.0, 0.0, 0.5],
            normal: [0.0, 0.0, 1.0],
        },
        SuperficieFace::SemLeitor,
    ];
    let f = faces_da_malha(&vertices, &triangulos, superficies).expect("malha");
    assert_eq!(f.face_do_triangulo, vec![0, 1, 0]);
    assert_eq!((f.folgados, f.fora_de_ordem, f.sem_face), (1, 1, 0));
}

#[test]
fn triangulo_a_exatamente_um_milimetro_da_face_cabe_na_folga_de_um_milimetro() {
    // Face 0 sem leitor; face 1 com leitor (plano z = 0). O triângulo está em z = 0,001 exato, a 1 mm da face 1: não cabe
    // a 1 µm nem a 10 µm, e cabe com a folga de 1 mm quase paralela (o limite conta: `<=`). Sem outra face, sai em 1.
    // Valores pela geometria: rótulo [1]; 1 folgado; 0 fora de ordem; 0 sem face.
    let vertices = vec![[0.0, 0.0, 0.001], [1.0, 0.0, 0.001], [0.0, 1.0, 0.001]];
    let superficies = vec![
        SuperficieFace::SemLeitor,
        SuperficieFace::Plano {
            ponto: [0.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
        },
    ];
    let f = faces_da_malha(&vertices, &[[0, 1, 2]], superficies).expect("malha");
    assert_eq!(f.face_do_triangulo, vec![1]);
    assert_eq!((f.folgados, f.fora_de_ordem, f.sem_face), (1, 0, 0));
}

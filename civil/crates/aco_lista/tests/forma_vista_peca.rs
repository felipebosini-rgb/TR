//! Testes de integração da peça da vista (Parte 2A, parte 1): só a API pública.
//!
//! Os 23 arquivos dourados de `tests/dados/forma_vista/` dão a linha `PECA` de cada peça (volume,
//! arestas abertas e vivas, flecha, faces aproximadas) e o desvio da malha em cada face.
//! Os testes que precisam de ângulo por aresta ou de normal por fórmula estão em `#[cfg(test)]`
//! dentro de `src/forma_vista/` (não têm acesso público).
#![allow(clippy::expect_used, clippy::indexing_slicing)]

mod forma_vista_comum;

use aco_lista::forma_vista::{
    ErroFormaVista, MalhaForma, PecaForma, SplineRacional, SuperficieFace,
};
use forma_vista_comum::{Peca as Arquivo, Sup};

/// As 23 peças da primeira leva do dourado (hoje são 28), na ordem alfabética dos arquivos (o total é afirmado no teste).
const NOMES: [&str; 23] = [
    "ancora",
    "ancora_sem_leitor",
    "arco_quina",
    "aresta_comum",
    "barragem",
    "bloco_vao",
    "caimento_01",
    "caimento_05",
    "caixa",
    "caixa_furo",
    "caixa_furo_cego",
    "cilindro",
    "cilindro_cone",
    "cilindro_cone_apice",
    "cone_aberto",
    "consolo",
    "cunha",
    "duas_caixas",
    "esfera_64",
    "rampa_10",
    "retangulo_arredondado",
    "tomada",
    "toro_96",
];

/// Superfície do arquivo para a API pública.
fn sup_de(s: &Sup) -> SuperficieFace {
    match s {
        Sup::Plano { ponto, normal } => SuperficieFace::Plano {
            ponto: *ponto,
            normal: *normal,
        },
        Sup::Cone {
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
        Sup::Esfera { centro, raio } => SuperficieFace::Esfera {
            centro: *centro,
            raio: *raio,
        },
        Sup::Toro {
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
        Sup::Spline {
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
        Sup::SemLeitor => SuperficieFace::SemLeitor,
    }
}

/// Malha da vista a partir do arquivo dourado.
fn malha_de(arq: &Arquivo) -> MalhaForma {
    MalhaForma {
        vertices: arq.vertices.clone(),
        triangulos: arq.triangulos.clone(),
        face_do_triangulo: arq.faces.clone(),
        superficies: arq.superficies.iter().map(sup_de).collect(),
    }
}

/// Carrega o arquivo dourado de uma peça e monta a malha da vista.
fn malha_do_arquivo(nome: &str) -> MalhaForma {
    malha_de(&forma_vista_comum::carregar(nome))
}

/// Superfície deslocada por `o` (translação de todos os pontos, inclusive a spline em `x·w`).
fn desloca(s: &SuperficieFace, o: [f64; 3]) -> SuperficieFace {
    let [o0, o1, o2] = o;
    let mais = |p: [f64; 3]| [p[0] + o0, p[1] + o1, p[2] + o2];
    match s {
        SuperficieFace::Plano { ponto, normal } => SuperficieFace::Plano {
            ponto: mais(*ponto),
            normal: *normal,
        },
        SuperficieFace::Cone {
            centro,
            eixo,
            raio,
            seno_semi,
            cos_semi,
        } => SuperficieFace::Cone {
            centro: mais(*centro),
            eixo: *eixo,
            raio: *raio,
            seno_semi: *seno_semi,
            cos_semi: *cos_semi,
        },
        SuperficieFace::Esfera { centro, raio } => SuperficieFace::Esfera {
            centro: mais(*centro),
            raio: *raio,
        },
        SuperficieFace::Toro {
            centro,
            normal,
            raio_maior,
            raio_menor,
        } => SuperficieFace::Toro {
            centro: mais(*centro),
            normal: *normal,
            raio_maior: *raio_maior,
            raio_menor: *raio_menor,
        },
        SuperficieFace::Spline(sp) => {
            let mut nova = sp.clone();
            nova.pontos = sp
                .pontos
                .iter()
                .map(|&[x, y, z, w]| [x + w * o0, y + w * o1, z + w * o2, w])
                .collect();
            SuperficieFace::Spline(nova)
        }
        SuperficieFace::SemLeitor => SuperficieFace::SemLeitor,
    }
}

/// Une duas malhas numa só (vértices, triângulos e faces com deslocamento de índice).
fn juntar(a: &MalhaForma, b: &MalhaForma) -> MalhaForma {
    let nv = a.vertices.len();
    let nf = a.superficies.len();
    let mut vertices = a.vertices.clone();
    vertices.extend(b.vertices.iter().copied());
    let mut triangulos = a.triangulos.clone();
    triangulos.extend(
        b.triangulos
            .iter()
            .map(|t| [t[0] + nv, t[1] + nv, t[2] + nv]),
    );
    let mut face_do_triangulo = a.face_do_triangulo.clone();
    face_do_triangulo.extend(b.face_do_triangulo.iter().map(|f| f + nf));
    let mut superficies = a.superficies.clone();
    superficies.extend(b.superficies.iter().cloned());
    MalhaForma {
        vertices,
        triangulos,
        face_do_triangulo,
        superficies,
    }
}

/// Igual com tolerância relativa `rel` (e 1e-12 de folga absoluta).
fn perto(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * b.abs() + 1e-12
}

#[test]
fn peca_dourado() {
    assert_eq!(NOMES.len(), 23, "lista de peças do dourado");
    for nome in NOMES {
        let arq = forma_vista_comum::carregar(nome);
        let esperado = arq.peca.clone().expect("linha PECA no arquivo");
        let peca = PecaForma::nova(&malha_de(&arq)).expect("peça válida");
        assert!(
            perto(peca.volume_m3(), esperado.volume, 1e-9),
            "{nome}: volume {} != {}",
            peca.volume_m3(),
            esperado.volume
        );
        assert!(
            perto(peca.flecha_maxima_m(), esperado.flecha, 1e-9),
            "{nome}: flecha {} != {}",
            peca.flecha_maxima_m(),
            esperado.flecha
        );
        assert_eq!(peca.arestas_abertas(), esperado.abertas, "{nome}: abertas");
        assert_eq!(peca.arestas_vivas(), esperado.vivas, "{nome}: vivas");
        let aproximadas = peca.faces_aproximadas().iter().filter(|a| **a).count();
        assert_eq!(aproximadas, esperado.aproximadas, "{nome}: aproximadas");
    }
}

#[test]
fn desvio_da_malha() {
    for nome in NOMES {
        if nome == "ancora_sem_leitor" {
            continue;
        }
        let peca = PecaForma::nova(&malha_do_arquivo(nome)).expect("peça válida");
        for (f, d) in peca.desvio_das_faces_m().iter().enumerate() {
            assert!(*d < 1e-6, "{nome}: face {f} desvia {d:e} m");
        }
    }
}

#[test]
fn utm_nao_muda_a_peca() {
    let ancora = malha_do_arquivo("ancora");
    let tomada = malha_do_arquivo("tomada");
    let sem = juntar(&ancora, &tomada);
    let o = [712_345.67, 7_012_345.67, 812.3];
    let mut com = sem.clone();
    com.vertices = sem
        .vertices
        .iter()
        .map(|v| [v[0] + o[0], v[1] + o[1], v[2] + o[2]])
        .collect();
    com.superficies = sem.superficies.iter().map(|s| desloca(s, o)).collect();
    let a = PecaForma::nova(&sem).expect("sem deslocar");
    let b = PecaForma::nova(&com).expect("deslocada para UTM");
    assert_eq!(a.arestas_vivas(), b.arestas_vivas(), "vivas");
    assert_eq!(a.arestas_abertas(), b.arestas_abertas(), "abertas");
    assert!(
        perto(b.volume_m3(), a.volume_m3(), 1e-6),
        "volume {} != {}",
        b.volume_m3(),
        a.volume_m3()
    );
    let menor: Vec<f64> = (0..3)
        .map(|k| {
            com.vertices
                .iter()
                .map(|v| v[k])
                .fold(f64::INFINITY, f64::min)
        })
        .collect();
    let esperada = [menor[0].floor(), menor[1].floor(), menor[2].floor()];
    assert_eq!(b.origem(), esperada, "origem = floor do mínimo");
    assert_eq!(
        a.origem(),
        [0.0; 3],
        "peça perto da origem não sai de origem"
    );
}

/// M1 (revisão, K7): com coordenadas de obra a 9 900 m, abaixo do antigo limite de 10 000 m, a origem
/// de trabalho sai e o volume da âncora não muda a 1e-6 relativo.
#[test]
fn ancora_a_9900_m_tem_o_mesmo_volume() {
    let sem = malha_do_arquivo("ancora");
    let o = [9_900.0, 9_900.0, 9.0];
    let mut com = sem.clone();
    com.vertices = sem
        .vertices
        .iter()
        .map(|v| [v[0] + o[0], v[1] + o[1], v[2] + o[2]])
        .collect();
    com.superficies = sem.superficies.iter().map(|s| desloca(s, o)).collect();
    let a = PecaForma::nova(&sem).expect("sem deslocar");
    let b = PecaForma::nova(&com).expect("a 9 900 m");
    assert!(
        perto(b.volume_m3(), a.volume_m3(), 1e-6),
        "volume a 9 900 m {} != {}",
        b.volume_m3(),
        a.volume_m3()
    );
    assert_ne!(
        b.origem(),
        [0.0; 3],
        "a 9 900 m a origem de trabalho tem de sair"
    );
}

#[test]
fn malha_virada_mesmo_volume_e_vivas() {
    let normal = malha_do_arquivo("caixa");
    let mut virada = normal.clone();
    virada.triangulos = normal
        .triangulos
        .iter()
        .map(|t| [t[0], t[2], t[1]])
        .collect();
    let a = PecaForma::nova(&normal).expect("caixa");
    let b = PecaForma::nova(&virada).expect("caixa virada");
    assert!(
        perto(b.volume_m3(), a.volume_m3(), 1e-12),
        "volume {} != {}",
        b.volume_m3(),
        a.volume_m3()
    );
    assert!(b.volume_m3() > 0.0, "volume em módulo");
    assert_eq!(a.arestas_vivas(), b.arestas_vivas(), "vivas");
    assert_eq!(a.arestas_abertas(), b.arestas_abertas(), "abertas");
}

#[test]
fn sinal_da_normal_vem_da_malha() {
    // Dois triângulos coplanares, no plano z = 0, com a face de cima pela normal (0, 0, 1) e a de
    // baixo pela normal oposta (0, 0, -1): o sinal sai da malha (N3), então a aresta comum é lisa.
    // Ficam as 4 arestas do contorno, e nenhuma a mais.
    let plano = |normal: [f64; 3]| SuperficieFace::Plano {
        ponto: [0.0; 3],
        normal,
    };
    let malha = MalhaForma {
        vertices: vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ],
        triangulos: vec![[0, 1, 2], [0, 2, 3]],
        face_do_triangulo: vec![0, 1],
        superficies: vec![plano([0.0, 0.0, 1.0]), plano([0.0, 0.0, -1.0])],
    };
    let peca = PecaForma::nova(&malha).expect("duas faces coplanares");
    assert_eq!(peca.arestas_vivas(), 4, "só o contorno é viva");
    assert_eq!(
        peca.arestas_abertas(),
        4,
        "o contorno tem uma aresta de um triângulo cada"
    );
}

#[test]
fn triangulo_repetido_some_com_a_face() {
    let base = malha_do_arquivo("caixa");
    let normal = PecaForma::nova(&base).expect("caixa");
    let mut com = base.clone();
    com.triangulos.push([0, 0, 1]);
    com.face_do_triangulo.push(0);
    let c = PecaForma::nova(&com).expect("caixa com triângulo repetido");
    assert_eq!(c.arestas_vivas(), normal.arestas_vivas(), "vivas");
    assert!(perto(c.volume_m3(), normal.volume_m3(), 1e-12), "volume");
    let mut so = base.clone();
    so.triangulos = vec![[0, 0, 1]];
    so.face_do_triangulo = vec![0];
    assert_eq!(PecaForma::nova(&so).err(), Some(ErroFormaVista::MalhaVazia));
}

#[test]
fn erros_de_nova_com_o_indice_certo() {
    let base = malha_do_arquivo("caixa");
    let mut tam = base.clone();
    tam.face_do_triangulo.pop();
    assert_eq!(
        PecaForma::nova(&tam).err(),
        Some(ErroFormaVista::TamanhosDiferentes)
    );

    let mut vazia = base.clone();
    vazia.triangulos.clear();
    vazia.face_do_triangulo.clear();
    assert_eq!(
        PecaForma::nova(&vazia).err(),
        Some(ErroFormaVista::MalhaVazia)
    );

    let mut vertice = base.clone();
    vertice.triangulos[2] = [0, 1, 99];
    assert_eq!(
        PecaForma::nova(&vertice).err(),
        Some(ErroFormaVista::VerticeInexistente { triangulo: 2 })
    );

    let mut face = base.clone();
    face.face_do_triangulo[3] = 77;
    assert_eq!(
        PecaForma::nova(&face).err(),
        Some(ErroFormaVista::FaceInexistente { triangulo: 3 })
    );

    let mut nao_finita = base.clone();
    nao_finita.vertices[5][1] = f64::NAN;
    assert_eq!(
        PecaForma::nova(&nao_finita).err(),
        Some(ErroFormaVista::CoordenadaNaoFinita { vertice: 5 })
    );

    let mut superficie = base.clone();
    superficie.superficies[1] = SuperficieFace::Plano {
        ponto: [0.0; 3],
        normal: [0.0; 3],
    };
    assert_eq!(
        PecaForma::nova(&superficie).err(),
        Some(ErroFormaVista::SuperficieInvalida { face: 1 })
    );
}

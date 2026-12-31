//! Movimento da peça (Parte 2C2, D13): a marca gravada e a peça atual dizem se ela ficou no lugar, foi movida (giro
//! em Z e translação) ou não dá para dizer. As peças são montadas à mão aqui (prisma de polígono, caixa, cubo e
//! cilindro) e a tomada vem do dourado; o valor esperado sai da conta à mão no teste, não da saída do programa.
#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr
)]

mod forma_vista_comum;

// Cada teste usa só parte do auxiliar.
#[allow(dead_code)]
#[path = "forma_vista_comum/ajuda.rs"]
mod ajuda;

use aco_lista::forma_vista::{
    Certeza, MalhaForma, MarcaDaPeca, Movimento, PecaForma, Referencial, SuperficieFace,
};
use ajuda::{aplica, gira_malha, giro_z, malha_de};
use forma_vista_comum as comum;

/// Tolerância de posição de um canto levado: 1 mm, como o contrato.
const MM: f64 = 1e-3;
/// Tolerância de conta de ponto (giro e translação em UTM): 1e-6 m.
const FINO: f64 = 1e-6;

/// Distância entre dois pontos.
fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    let (x, y, z) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]);
    (x * x + y * y + z * z).sqrt()
}

/// Prisma de um polígono de base (CCW visto de cima) com a triangulação `tris` da base, de altura `altura`.
/// Faces: 0 = topo, 1 = base, depois uma por lado (na ordem do polígono). Lados planos, normal para fora.
fn prisma(base: &[[f64; 2]], tris: &[[usize; 3]], altura: f64) -> MalhaForma {
    let n = base.len();
    let mut vertices: Vec<[f64; 3]> = base.iter().map(|p| [p[0], p[1], 0.0]).collect();
    vertices.extend(base.iter().map(|p| [p[0], p[1], altura]));
    let mut triangulos: Vec<[usize; 3]> = Vec::new();
    let mut faces: Vec<usize> = Vec::new();
    for t in tris {
        triangulos.push([t[0] + n, t[1] + n, t[2] + n]);
        faces.push(0);
    }
    for t in tris {
        triangulos.push([t[0], t[2], t[1]]);
        faces.push(1);
    }
    let mut superficies = vec![
        SuperficieFace::Plano {
            ponto: [0.0, 0.0, altura],
            normal: [0.0, 0.0, 1.0],
        },
        SuperficieFace::Plano {
            ponto: [0.0, 0.0, 0.0],
            normal: [0.0, 0.0, -1.0],
        },
    ];
    for i in 0..n {
        let j = (i + 1) % n;
        let (p, q) = (base[i], base[j]);
        let d = [q[0] - p[0], q[1] - p[1]];
        let m = (d[0] * d[0] + d[1] * d[1]).sqrt();
        superficies.push(SuperficieFace::Plano {
            ponto: [p[0], p[1], 0.0],
            normal: [d[1] / m, -d[0] / m, 0.0],
        });
        let f = superficies.len() - 1;
        triangulos.push([i, j, j + n]);
        faces.push(f);
        triangulos.push([i, j + n, i + n]);
        faces.push(f);
    }
    MalhaForma {
        vertices,
        triangulos,
        face_do_triangulo: faces,
        superficies,
    }
}

/// Peça em L: 4 m × 1 m mais 1 m × 2 m, de 3 m de altura. Área de base 6 m² (2 + 1,5 + 1,5 + 1, conta à mão).
fn peca_em_l() -> MalhaForma {
    let base = [
        [0.0, 0.0],
        [4.0, 0.0],
        [4.0, 1.0],
        [1.0, 1.0],
        [1.0, 3.0],
        [0.0, 3.0],
    ];
    let tris = [[0, 1, 2], [0, 2, 3], [0, 3, 5], [3, 4, 5]];
    prisma(&base, &tris, 3.0)
}

/// Caixa de `w` × `d` × `h`, com um canto em (0, 0, 0).
fn caixa(w: f64, d: f64, h: f64) -> MalhaForma {
    let base = [[0.0, 0.0], [w, 0.0], [w, d], [0.0, d]];
    prisma(&base, &[[0, 1, 2], [0, 2, 3]], h)
}

/// Cilindro de raio `r` e altura `h`, com a lateral como uma face de cone de semiângulo zero (como o CAD entrega) e
/// as tampas planas. Sem quina: a borda tem só duas faces (lateral e tampa).
fn cilindro(r: f64, h: f64, lados: usize) -> MalhaForma {
    let mut vertices: Vec<[f64; 3]> = Vec::new();
    for k in 0..lados {
        let a = k as f64 * std::f64::consts::TAU / lados as f64;
        vertices.push([r * a.cos(), r * a.sin(), 0.0]);
    }
    for k in 0..lados {
        let a = k as f64 * std::f64::consts::TAU / lados as f64;
        vertices.push([r * a.cos(), r * a.sin(), h]);
    }
    let centro_base = vertices.len();
    vertices.push([0.0, 0.0, 0.0]);
    let centro_topo = vertices.len();
    vertices.push([0.0, 0.0, h]);
    let mut triangulos: Vec<[usize; 3]> = Vec::new();
    let mut faces: Vec<usize> = Vec::new();
    for k in 0..lados {
        let j = (k + 1) % lados;
        // Lateral (face 0): dois triângulos por lado, para fora.
        triangulos.push([k, j, j + lados]);
        faces.push(0);
        triangulos.push([k, j + lados, k + lados]);
        faces.push(0);
        // Tampa de baixo (face 1) e de cima (face 2).
        triangulos.push([centro_base, j, k]);
        faces.push(1);
        triangulos.push([centro_topo, k + lados, j + lados]);
        faces.push(2);
    }
    let superficies = vec![
        SuperficieFace::Cone {
            centro: [0.0, 0.0, 0.0],
            eixo: [0.0, 0.0, 1.0],
            raio: r,
            seno_semi: 0.0,
            cos_semi: 1.0,
        },
        SuperficieFace::Plano {
            ponto: [0.0, 0.0, 0.0],
            normal: [0.0, 0.0, -1.0],
        },
        SuperficieFace::Plano {
            ponto: [0.0, 0.0, h],
            normal: [0.0, 0.0, 1.0],
        },
    ];
    MalhaForma {
        vertices,
        triangulos,
        face_do_triangulo: faces,
        superficies,
    }
}

/// Pontos da malha no sistema do desenho (sem a origem de trabalho): o que a marca e o teste comparam.
fn no_desenho(m: &MalhaForma) -> Vec<[f64; 3]> {
    m.vertices.clone()
}

/// Aplica o giro `graus` em Z e a translação `o` a cada ponto (conta à parte: `R p + o`).
fn leva(p: [f64; 3], graus: f64, o: [f64; 3]) -> [f64; 3] {
    let q = aplica(&giro_z(graus), p);
    [q[0] + o[0], q[1] + o[1], q[2] + o[2]]
}

/// Malha levada pelo mesmo `R p + o` do teste.
fn leva_malha(m: &MalhaForma, graus: f64, o: [f64; 3]) -> MalhaForma {
    gira_malha(m, graus, o)
}

/// Marca da peça montada a partir de `malha`.
fn marca_de(malha: &MalhaForma) -> MarcaDaPeca {
    PecaForma::nova(malha).expect("malha válida").marca()
}

/// Movimento de `malha_nova` desde a marca de `malha_antiga`.
fn movimento(malha_antiga: &MalhaForma, malha_nova: &MalhaForma) -> Movimento {
    let antes = marca_de(malha_antiga);
    PecaForma::nova(malha_nova)
        .expect("malha nova válida")
        .movimento_desde(&antes)
}

#[test]
fn movimento_da_peca_em_l_girada_e_transladada() {
    // Giros e translações do contrato; a base em (0, 0) e em UTM (a origem de trabalho sai sozinha).
    let giros = [0.0, 37.437, 90.0, 180.0, -100.0];
    let translacoes = [[3.0, -7.0, 1.5], [500_000.0, 7_000_000.0, 0.0]];
    for base_o in [[0.0, 0.0, 0.0], [650_000.0, 7_000_000.0, 0.0]] {
        let base = leva_malha(&peca_em_l(), 0.0, base_o);
        for graus in giros {
            for o in translacoes {
                let nova = leva_malha(&base, graus, o);
                let mov = movimento(&base, &nova);
                assert_eq!(
                    mov.certeza,
                    Certeza::Movida,
                    "giro {graus}, base {base_o:?}"
                );
                for v in no_desenho(&base) {
                    let esperado = leva(v, graus, o);
                    let levado = mov.ponto(v);
                    assert!(
                        dist(levado, esperado) <= MM,
                        "giro {graus}: canto {v:?} foi a {levado:?}, esperado {esperado:?}"
                    );
                }
                // O plano levado contém o ponto levado: o canto (0, 3) da base está no plano y = base_o.y + 3.
                let olhar = [0.0, 1.0, 0.0];
                let plano_base = base_o[1] + 3.0;
                let p_plano = [base_o[0], base_o[1] + 3.0, 0.0];
                let plano_novo = mov.plano(olhar, plano_base);
                let levado = mov.ponto(p_plano);
                assert!(
                    dist(levado, leva(p_plano, graus, o)) <= MM,
                    "canto do plano fora do lugar"
                );
                let dir = mov.direcao(olhar);
                let valor = dir[0] * levado[0] + dir[1] * levado[1] + dir[2] * levado[2];
                assert!(
                    (valor - plano_novo).abs() <= FINO,
                    "plano: {valor} != {plano_novo}"
                );
            }
        }
    }
}

#[test]
fn peca_parada_tem_identidade_exata() {
    let base = leva_malha(&peca_em_l(), 0.0, [650_000.0, 7_000_000.0, 0.0]);
    let mov = movimento(&base, &base);
    assert_eq!(mov.certeza, Certeza::NoLugar);
    for p in [
        [650_000.5, 7_000_001.25, 0.3],
        [650_004.0, 7_000_000.0, 3.0],
        [1.0, -2.0, 3.0],
    ] {
        let q = mov.ponto(p);
        for k in 0..3 {
            assert!((q[k] - p[k]).abs() <= 0.0, "identidade falhou em {p:?}");
        }
        let d = mov.direcao(p);
        for k in 0..3 {
            assert!((d[k] - p[k]).abs() <= 0.0, "direção falhou em {p:?}");
        }
    }
}

#[test]
fn caixa_que_muda_de_altura_no_lugar_fica_no_lugar() {
    // Caixa 4 × 3 × 2 passa a 4 × 3 × 2,5: 4 das 8 quinas (a base) ficam, e nenhuma face de área 8 (frente) bate.
    let antes = caixa(4.0, 3.0, 2.0);
    let depois = caixa(4.0, 3.0, 2.5);
    let mov = movimento(&antes, &depois);
    assert_eq!(mov.certeza, Certeza::MudouNoLugar);
    let p = [1.0, 1.0, 0.5];
    assert!((mov.ponto(p)[2] - p[2]).abs() <= 0.0);
}

#[test]
fn caixa_quadrada_girada_leva_quina_em_quina() {
    // Não exige o ângulo (é simétrica): cada canto antigo tem de cair num canto novo.
    let antes = leva_malha(&caixa(3.0, 3.0, 2.0), 0.0, [10.0, 20.0, 0.0]);
    let nova = leva_malha(&caixa(3.0, 3.0, 2.0), 90.0, [10.0, 20.0, 0.0]);
    let mov = movimento(&antes, &nova);
    assert_eq!(mov.certeza, Certeza::Movida);
    let quinas_novas = no_desenho(&nova);
    for p in no_desenho(&antes) {
        let levado = mov.ponto(p);
        let perto = quinas_novas.iter().any(|q| dist(levado, *q) <= MM);
        assert!(perto, "canto {p:?} foi a {levado:?}, sem canto novo perto");
    }
}

#[test]
fn outra_peca_50_m_adiante_e_incerta_sem_panico() {
    let antes = marca_de(&peca_em_l());
    let cubo = leva_malha(&caixa(1.0, 1.0, 1.0), 0.0, [50.0, 0.0, 0.0]);
    let mov = PecaForma::nova(&cubo)
        .expect("cubo")
        .movimento_desde(&antes);
    assert_eq!(mov.certeza, Certeza::Incerta);
}

#[test]
fn cilindro_de_pe_sem_quina_anda_so_pelo_centro() {
    // Medida, não conta: um cilindro de pé não tem quina (a borda tem só duas faces), então a marca não tem pontos.
    let base = cilindro(0.5, 2.0, 24);
    let marca = marca_de(&base);
    assert!(
        marca.pontos.is_empty(),
        "cilindro de pé tem {} quinas",
        marca.pontos.len()
    );
    // Parado: NoLugar.
    assert_eq!(movimento(&base, &base).certeza, Certeza::NoLugar);
    // Andou 1 m em X (girado 30°): sem pontos, o centro andou mais de 1 mm, então Incerta com translação pelo centro.
    let nova = leva_malha(&base, 30.0, [1.0, 0.0, 0.0]);
    let mov = movimento(&base, &nova);
    assert_eq!(mov.certeza, Certeza::Incerta);
    assert!(
        mov.cos > 1.0 - FINO && mov.sen.abs() <= FINO,
        "sem giro: cos {} sen {}",
        mov.cos,
        mov.sen
    );
}

#[test]
fn marca_de_caixa_tem_as_oito_quinas_e_a_frente_da_maior_face() {
    let marca = marca_de(&caixa(4.0, 3.0, 2.0));
    assert_eq!(marca.pontos.len(), 8);
    let (normal, area) = marca.frente.expect("frente");
    assert!((area - 8.0).abs() <= FINO, "área da frente {area}");
    // Caixa de frente em -Y (face de 4 × 2 em y = 0), ou +Y (também 8): a normal é (0, ±1).
    assert!(normal[0].abs() <= FINO && (normal[1].abs() - 1.0).abs() <= FINO);
    assert!((marca.centro[0] - 2.0).abs() <= FINO && (marca.centro[2] - 1.0).abs() <= FINO);
}

#[test]
fn marca_com_origem_de_trabalho_esta_em_coordenada_de_desenho() {
    let base = leva_malha(&caixa(4.0, 3.0, 2.0), 0.0, [650_000.0, 7_000_000.0, 0.0]);
    let marca = marca_de(&base);
    assert!((marca.centro[0] - 650_002.0).abs() <= FINO);
    assert!((marca.centro[1] - 7_000_001.5).abs() <= FINO);
    for p in &marca.pontos {
        assert!(
            p[0] >= 650_000.0 - FINO && p[1] >= 7_000_000.0 - FINO,
            "{p:?}"
        );
    }
}

#[test]
fn com_frente_bate_com_o_referencial_da_tomada() {
    let arq = comum::carregar("tomada");
    let pc = PecaForma::nova(&malha_de(&arq)).expect("tomada");
    let r = pc.referencial();
    let f = Referencial::com_frente([r.e1[0], r.e1[1]]).expect("olhar válido");
    for k in 0..3 {
        assert!((f.e0[k] - r.e0[k]).abs() <= 1e-12, "e0[{k}]");
        assert!((f.e1[k] - r.e1[k]).abs() <= 1e-12, "e1[{k}]");
        assert!((f.e2[k] - r.e2[k]).abs() <= 1e-12, "e2[{k}]");
    }
    assert!(f.frente.is_none());
}

#[test]
fn com_frente_bate_com_o_referencial_da_ancora() {
    let arq = comum::carregar("ancora");
    let pc = PecaForma::nova(&malha_de(&arq)).expect("âncora");
    let r = pc.referencial();
    let f = Referencial::com_frente([r.e1[0], r.e1[1]]).expect("olhar válido");
    for k in 0..3 {
        assert!((f.e0[k] - r.e0[k]).abs() <= 1e-12, "e0[{k}]");
        assert!((f.e1[k] - r.e1[k]).abs() <= 1e-12, "e1[{k}]");
        assert!((f.e2[k] - r.e2[k]).abs() <= 1e-12, "e2[{k}]");
    }
}

#[test]
fn com_frente_bate_com_o_referencial_da_peca_em_l_girada() {
    let nova = leva_malha(&peca_em_l(), 123.0, [5.0, -2.0, 0.0]);
    let r = PecaForma::nova(&nova).expect("L").referencial();
    let f = Referencial::com_frente([r.e1[0], r.e1[1]]).expect("olhar válido");
    for k in 0..3 {
        assert!((f.e0[k] - r.e0[k]).abs() <= 1e-12);
        assert!((f.e1[k] - r.e1[k]).abs() <= 1e-12);
        assert!((f.e2[k] - r.e2[k]).abs() <= 1e-12);
    }
}

#[test]
fn com_frente_recusa_o_olhar_de_modulo_igual_ao_nulo_da_vista() {
    // m = NULO_VISTA não é acima dele: recusado (a condição é `m > NULO_VISTA`).
    let nulo = civil_base::tol::NULO_VISTA;
    assert!(Referencial::com_frente([nulo, 0.0]).is_err());
    assert!(Referencial::com_frente([nulo * 2.0, 0.0]).is_ok());
}

#[test]
fn com_frente_recusa_vetor_nulo_ou_nao_finito() {
    assert!(Referencial::com_frente([0.0, 0.0]).is_err());
    assert!(Referencial::com_frente([f64::NAN, 1.0]).is_err());
    assert!(Referencial::com_frente([f64::INFINITY, 0.0]).is_err());
}

/// Marca sem a frente: só o giro nulo é candidato, então a nota é a da parada mais a translação pelo centro.
fn marca_sem_frente(malha: &MalhaForma) -> MarcaDaPeca {
    let mut m = marca_de(malha);
    m.frente = None;
    m
}

#[test]
fn plano_com_olhar_obliquo_contem_o_ponto_levado() {
    // Olhar que não é de eixo (módulo 1). p = olhar·c + 2·perp está no plano olhar·x = c, com perp perpendicular a olhar.
    let casos = [
        ([0.6, 0.8, 0.0], [-0.8, 0.6, 0.0]),
        ([0.0, 0.6, 0.8], [1.0, 0.0, 0.0]),
    ];
    let base = caixa(4.0, 3.0, 2.0);
    for graus in [0.0, 37.437, 90.0, -100.0] {
        let nova = leva_malha(&base, graus, [3.0, -7.0, 1.5]);
        let mov = movimento(&base, &nova);
        for (olhar, perp) in casos {
            let c = 2.5;
            let p = [
                olhar[0] * c + 2.0 * perp[0],
                olhar[1] * c + 2.0 * perp[1],
                olhar[2] * c + 2.0 * perp[2],
            ];
            let levado = mov.ponto(p);
            let dir = mov.direcao(olhar);
            let valor = dir[0] * levado[0] + dir[1] * levado[1] + dir[2] * levado[2];
            let plano_novo = mov.plano(olhar, c);
            assert!(
                (valor - plano_novo).abs() <= FINO,
                "giro {graus}, olhar {olhar:?}: {valor} != {plano_novo}"
            );
        }
    }
}

#[test]
fn com_frente_normaliza_o_olhar_e_faz_e0_pelo_produto() {
    // [3, 4] unitário é [0.6, 0.8]; e0 = e1 × e2 com e2 = Z: (0.8·1 − 0, 0 − 0.6·1, 0) = (0.8, −0.6, 0).
    let r = Referencial::com_frente([3.0, 4.0]).expect("olhar não nulo");
    let perto =
        |a: [f64; 3], b: [f64; 3]| a.iter().zip(b.iter()).all(|(x, y)| (x - y).abs() <= 1e-12);
    assert!(perto(r.e1, [0.6, 0.8, 0.0]), "e1 {:?}", r.e1);
    assert!(perto(r.e0, [0.8, -0.6, 0.0]), "e0 {:?}", r.e0);
    assert!(perto(r.e2, [0.0, 0.0, 1.0]), "e2 {:?}", r.e2);
}

#[test]
fn parada_de_dois_em_oito_pontos_e_no_lugar_e_de_um_nao() {
    let base = caixa(4.0, 3.0, 2.0);
    let peca = PecaForma::nova(&base).expect("malha válida");
    let marca = marca_sem_frente(&base);
    assert_eq!(marca.pontos.len(), 8, "a caixa tem 8 quinas");
    // Seis de oito saem 2 mm: dois batem, 25 % exatos (PARTE_NO_LUGAR), e a peça mudou de forma no lugar.
    let mut dois = marca.clone();
    for p in dois.pontos.iter_mut().skip(2) {
        p[2] += 0.002;
    }
    assert_eq!(peca.movimento_desde(&dois).certeza, Certeza::MudouNoLugar);
    // Só um bate (12,5 %): abaixo de 25 %, sobra a translação pelo centro.
    let mut um = marca.clone();
    for p in um.pontos.iter_mut().skip(1) {
        p[2] += 0.002;
    }
    assert_eq!(peca.movimento_desde(&um).certeza, Certeza::Incerta);
}

#[test]
fn movida_so_com_quatro_pontos_ou_mais() {
    let base = caixa(4.0, 3.0, 2.0);
    let nova = leva_malha(&base, 0.0, [3.0, -7.0, 1.5]);
    let peca = PecaForma::nova(&nova).expect("malha nova válida");
    let marca = marca_sem_frente(&base);
    let tres = MarcaDaPeca {
        pontos: marca.pontos.iter().take(3).copied().collect(),
        ..marca.clone()
    };
    assert_eq!(peca.movimento_desde(&tres).certeza, Certeza::Incerta);
    let quatro = MarcaDaPeca {
        pontos: marca.pontos.iter().take(4).copied().collect(),
        ..marca.clone()
    };
    assert_eq!(peca.movimento_desde(&quatro).certeza, Certeza::Movida);
}

#[test]
fn caixa_so_transladada_fica_com_o_giro_nulo() {
    // A caixa é igual a si girada em 180°: as duas notas empatam, e vence o menor giro, o nulo.
    let base = caixa(4.0, 3.0, 2.0);
    let nova = leva_malha(&base, 0.0, [3.0, -7.0, 1.5]);
    let mov = movimento(&base, &nova);
    assert_eq!(mov.certeza, Certeza::Movida);
    assert!(
        (mov.cos - 1.0).abs() <= FINO && mov.sen.abs() <= FINO,
        "cos {} sen {}",
        mov.cos,
        mov.sen
    );
}

#[test]
fn caixa_simetrica_girada_100_graus_fica_com_o_giro_de_menor_angulo() {
    // A caixa é simétrica por meia volta: o giro de 100° e o de −80° (= 100° − 180°) levam os cantos a cantos, com a
    // mesma nota. O empate fica com o de menor ângulo em módulo: −80°. Valor pela regra, não pela saída do programa.
    // A marca gravada está girada 90° (a nova, 190°): a ordem dos candidatos põe o de 100° antes do de −80°, e só o
    // desempate por ângulo troca para o de −80°. Com a marca em 0° o de −80° já vem primeiro e o desempate não roda.
    let o = [10.0, 20.0, 0.0];
    let antes = leva_malha(&caixa(3.0, 2.0, 2.0), 90.0, o);
    let nova = leva_malha(&caixa(3.0, 2.0, 2.0), 190.0, o);
    let mov = movimento(&antes, &nova);
    assert_eq!(mov.certeza, Certeza::Movida);
    let (c, s) = (
        (-80.0_f64).to_radians().cos(),
        (-80.0_f64).to_radians().sin(),
    );
    assert!(
        (mov.cos - c).abs() < FINO && (mov.sen - s).abs() < FINO,
        "giro {} {} (esperado {c} {s})",
        mov.cos,
        mov.sen
    );
    let quinas_novas = no_desenho(&nova);
    for p in no_desenho(&antes) {
        let levado = mov.ponto(p);
        assert!(
            quinas_novas.iter().any(|q| dist(levado, *q) <= MM),
            "canto {p:?} foi a {levado:?}"
        );
    }
}

// --- revisão B1 ---

/// Bloco `w` × `d` × `h` (canto na origem) com furo redondo vertical passante de raio `r` em `(hx, hy)`. Faces: 0 topo,
/// 1 base, 2 a 5 os lados, 6 o furo. O furo não tem quina: as quinas são as 8 do bloco.
fn bloco_furado([w, d, h]: [f64; 3], [hx, hy]: [f64; 2], r: f64) -> MalhaForma {
    let volta = std::f64::consts::TAU;
    let cantos = [[0.0, 0.0], [w, 0.0], [w, d], [0.0, d]];
    // Raios do centro do furo: 32 iguais e os 4 dos cantos do bloco.
    let mut raios: Vec<(f64, [f64; 2])> = (0..32)
        .map(|k| {
            let a = f64::from(k) * volta / 32.0;
            let (c, s) = (a.cos(), a.sin());
            let t = |u: f64, p: f64, lim: f64| {
                if u.abs() < 1e-12 {
                    f64::INFINITY
                } else if u > 0.0 {
                    (lim - p) / u
                } else {
                    -p / u
                }
            };
            let (tx, ty) = (t(c, hx, w), t(s, hy, d));
            let p = if tx <= ty {
                [if c > 0.0 { w } else { 0.0 }, hy + tx * s]
            } else {
                [hx + ty * c, if s > 0.0 { d } else { 0.0 }]
            };
            (a, p)
        })
        .collect();
    raios.extend(
        cantos
            .iter()
            .map(|&[x, y]| ((y - hy).atan2(x - hx).rem_euclid(volta), [x, y])),
    );
    raios.sort_by(|a, b| a.0.total_cmp(&b.0));
    raios.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-9);
    let m = raios.len();
    let mut vertices = Vec::new();
    for z in [0.0, h] {
        vertices.extend(raios.iter().map(|(_, p)| [p[0], p[1], z]));
        vertices.extend(
            raios
                .iter()
                .map(|(a, _)| [hx + r * a.cos(), hy + r * a.sin(), z]),
        );
    }
    let (mut triangulos, mut faces) = (Vec::new(), Vec::new());
    let igual = |a: f64, b: f64| (a - b).abs() < 1e-9;
    for k in 0..m {
        let j = (k + 1) % m;
        let (p, q) = (raios[k].1, raios[j].1);
        let lado = if igual(p[1], 0.0) && igual(q[1], 0.0) {
            2
        } else if igual(p[0], w) && igual(q[0], w) {
            3
        } else if igual(p[1], d) && igual(q[1], d) {
            4
        } else {
            5
        };
        let (c, e, cima) = (m + k, m + j, 2 * m);
        for (t, f) in [
            ([k + cima, j + cima, c + cima], 0),
            ([c + cima, j + cima, e + cima], 0),
            ([k, c, j], 1),
            ([c, e, j], 1),
            ([k, j, j + cima], lado),
            ([k, j + cima, k + cima], lado),
            ([e, c, c + cima], 6),
            ([e, c + cima, e + cima], 6),
        ] {
            triangulos.push(t);
            faces.push(f);
        }
    }
    let plano = |ponto, normal| SuperficieFace::Plano { ponto, normal };
    MalhaForma {
        vertices,
        triangulos,
        face_do_triangulo: faces,
        superficies: vec![
            plano([0.0, 0.0, h], [0.0, 0.0, 1.0]),
            plano([0.0; 3], [0.0, 0.0, -1.0]),
            plano([0.0; 3], [0.0, -1.0, 0.0]),
            plano([w, 0.0, 0.0], [1.0, 0.0, 0.0]),
            plano([0.0, d, 0.0], [0.0, 1.0, 0.0]),
            plano([0.0; 3], [-1.0, 0.0, 0.0]),
            SuperficieFace::Cone {
                centro: [hx, hy, 0.0],
                eixo: [0.0, 0.0, 1.0],
                raio: r,
                seno_semi: 0.0,
                cos_semi: 1.0,
            },
        ],
    }
}

/// Giro em volta do ponto `c` (planta) e translação `t`.
fn gira_em(m: &MalhaForma, graus: f64, c: [f64; 2], t: [f64; 3]) -> MalhaForma {
    let na_origem = leva_malha(m, 0.0, [-c[0], -c[1], 0.0]);
    leva_malha(&na_origem, graus, [c[0] + t[0], c[1] + t[1], t[2]])
}

/// Cada vértice de `antes` vai ao de mesmo número de `nova`, a até 1 mm.
fn leva_vertice_a_vertice(caso: &str, antes: &MalhaForma, nova: &MalhaForma) {
    let mov = movimento(antes, nova);
    assert_eq!(mov.certeza, Certeza::Movida, "{caso}");
    for (p, q) in antes.vertices.iter().zip(&nova.vertices) {
        let levado = mov.ponto(*p);
        assert!(
            dist(levado, *q) <= MM,
            "{caso}: {p:?} foi a {levado:?}, não a {q:?}"
        );
    }
}

#[test]
fn bloco_com_furo_redondo_girado_no_lugar_leva_o_furo_junto() {
    // As 8 quinas do bloco caem nas de antes; só o furo diz que a peça girou.
    let quadrado = bloco_furado([4.0, 4.0, 2.0], [1.0, 2.0], 0.3);
    let retangular = bloco_furado([4.0, 3.0, 2.0], [1.0, 1.5], 0.3);
    let pequeno = bloco_furado([3.0, 3.0, 1.5], [0.45, 0.45], 0.05);
    let comprida = bloco_furado([100.0, 5.0, 0.2], [1.0, 2.5], 0.3);
    for o in [[0.0; 3], [650_000.0, 7_000_000.0, 100.0]] {
        for (caso, peca, graus, centro) in [
            ("quadrado, 90", &quadrado, 90.0, [2.0, 2.0]),
            ("quadrado, 180", &quadrado, 180.0, [2.0, 2.0]),
            ("quadrado, -90", &quadrado, -90.0, [2.0, 2.0]),
            ("retangular, 180", &retangular, 180.0, [2.0, 1.5]),
            ("furo de 10 cm, 90", &pequeno, 90.0, [1.5, 1.5]),
            ("laje de 100 m, 180", &comprida, 180.0, [50.0, 2.5]),
            ("laje de 100 m, 37,437", &comprida, 37.437, [50.0, 2.5]),
        ] {
            let base = leva_malha(peca, 0.0, o);
            let nova = gira_em(&base, graus, [centro[0] + o[0], centro[1] + o[1]], [0.0; 3]);
            leva_vertice_a_vertice(caso, &base, &nova);
            assert_eq!(movimento(&base, &base).certeza, Certeza::NoLugar, "{caso}");
        }
    }
}

#[test]
fn cubo_com_tubo_central_girado_90_no_lugar_leva_o_tubo_junto() {
    // Nem as quinas nem o centro de massa mudam: só a inércia diz que o tubo, que ia em X, agora vai em Y.
    let em_pe = bloco_furado([4.0, 4.0, 4.0], [2.0, 2.0], 0.5);
    let deitado = [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let base = ajuda::transforma_malha(&em_pe, &deitado, [0.0; 3]);
    leva_vertice_a_vertice("tubo", &base, &gira_em(&base, 90.0, [2.0, 2.0], [0.0; 3]));
}

#[test]
fn furo_novo_no_lugar_nao_e_movimento() {
    let furado = bloco_furado([4.0, 4.0, 2.0], [1.0, 2.0], 0.3);
    let mov = movimento(&caixa(4.0, 4.0, 2.0), &furado);
    assert_eq!(mov.certeza, Certeza::MudouNoLugar);
    assert_eq!(mov.ponto([1.0, 2.0, 0.5]), [1.0, 2.0, 0.5]);
}

#[test]
fn peca_mudada_e_levada_do_proprio_tamanho_e_incerta() {
    // Um lado da peça nova encosta onde era o outro lado da antiga: um quarto ou metade das quinas coincide.
    let base = caixa(4.0, 3.0, 2.0);
    for (nova, o) in [
        (caixa(4.0, 3.0, 2.5), [4.0, 0.0, 0.0]),
        (caixa(5.0, 3.0, 2.0), [4.0, 0.0, 0.0]),
        (caixa(4.0, 3.0, 3.0), [0.0, 0.0, 2.0]),
    ] {
        let mov = movimento(&base, &leva_malha(&nova, 0.0, o));
        assert_eq!(mov.certeza, Certeza::Incerta, "levada {o:?}");
    }
}

/// Laje com `n` nervuras de 0,5 m a cada 1 m, com a mesa de 1 m: polígono em planta, extrudado 1 m.
fn nervurada(n: usize) -> MalhaForma {
    let l = n as f64 + 0.5;
    let mut base = vec![[0.0, 2.0], [0.0, 1.0], [0.0, 0.0], [0.5, 0.0], [0.5, 1.0]];
    let mut tris = vec![[1, 2, 3], [1, 3, 4]];
    for k in 1..=n {
        let (x, i) = (k as f64, base.len());
        base.extend([[x, 1.0], [x, 0.0], [x + 0.5, 0.0], [x + 0.5, 1.0]]);
        tris.extend([[i, i + 1, i + 2], [i, i + 2, i + 3]]);
    }
    base.push([l, 2.0]);
    // A mesa em leque a partir de (0, 2).
    let de_cima: Vec<usize> = (1..base.len()).filter(|i| base[*i][1] >= 1.0).collect();
    tris.extend(de_cima.windows(2).map(|p| [0, p[0], p[1]]));
    prisma(&base, &tris, 1.0)
}

#[test]
fn laje_nervurada_que_cresce_dois_passos_nao_anda_um() {
    // O centro anda um passo, e quase toda quina levada um passo cai noutra; mais ainda batem com a peça parada.
    for n in [6, 20, 40] {
        let mov = movimento(&nervurada(n), &nervurada(n + 2));
        assert_eq!(mov.certeza, Certeza::MudouNoLugar, "{n} nervuras");
    }
}

#[test]
fn tomada_e_ancora_levadas_vertice_a_vertice() {
    for nome in ["tomada", "ancora"] {
        let base = malha_de(&comum::carregar(nome));
        for graus in [0.0, 37.437, 90.0, 180.0, -100.0] {
            for o in [[3.0, -7.0, 1.5], [500_000.0, 7_000_000.0, 0.0]] {
                let caso = format!("{nome}, giro {graus}, {o:?}");
                leva_vertice_a_vertice(&caso, &base, &leva_malha(&base, graus, o));
            }
        }
    }
}

#[test]
fn tomada_com_os_pedacos_do_cilindro_juntados_pelo_giro_e_movida() {
    // Medido no CAD (2C1): girada, a tomada sai com 37 faces e não 40, porque o ACIS junta os pedaços do conduto.
    let base = malha_de(&comum::carregar("tomada"));
    let conduto: Vec<usize> = (0..base.superficies.len())
        .filter(|k| {
            matches!(base.superficies[*k], SuperficieFace::Cone { eixo, .. } if eixo[1].abs() > 0.5)
        })
        .collect();
    assert_eq!(conduto.len(), 4, "pedaços do conduto na tomada");
    let mut nova = leva_malha(&base, 30.0, [5.0, 0.0, 0.0]);
    for f in nova.face_do_triangulo.iter_mut() {
        if conduto.contains(f) {
            *f = conduto[0];
        }
    }
    leva_vertice_a_vertice("juntada", &base, &nova);
    leva_vertice_a_vertice("partida de novo", &nova, &base);
}

#[test]
fn plano_vale_para_olhar_de_qualquer_modulo_e_nao_muda_na_peca_parada() {
    let base = leva_malha(&peca_em_l(), 0.0, [650_000.0, 7_000_000.0, 0.0]);
    let mov = movimento(&base, &leva_malha(&base, 0.0, [10.0, 0.0, 0.0]));
    for m in [1.0, 0.999, 2.0] {
        // O plano x = 650 001 vai a x = 650 011.
        let novo = mov.plano([m, 0.0, 0.0], m * 650_001.0);
        assert!((novo - m * 650_011.0).abs() <= FINO, "módulo {m}: {novo}");
    }
    let parada = movimento(&base, &base);
    let olhar = [0.6_f64.sqrt(), 0.4_f64.sqrt(), 0.0];
    let plano = 7_123_456.789_f64;
    assert_eq!(parada.plano(olhar, plano).to_bits(), plano.to_bits());
}

#[test]
fn inercia_da_caixa_e_o_lado_ao_quadrado_sobre_doze() {
    for o in [[0.0; 3], [650_000.0, 7_000_000.0, 100.0]] {
        let marca = marca_de(&leva_malha(&caixa(4.0, 3.0, 2.0), 0.0, o));
        let esperado = [16.0 / 12.0, 9.0 / 12.0, 4.0 / 12.0, 0.0, 0.0, 0.0];
        for (a, b) in marca.inercia.iter().zip(esperado) {
            assert!((a - b).abs() <= FINO, "{:?}", marca.inercia);
        }
    }
}

#[test]
fn caixa_longe_da_origem_que_muda_de_altura_fica_no_lugar() {
    let o = [10.0, 20.0, 5.0];
    let antes = leva_malha(&caixa(4.0, 3.0, 2.0), 0.0, o);
    let depois = leva_malha(&caixa(4.0, 3.0, 2.5), 0.0, o);
    assert_eq!(movimento(&antes, &depois).certeza, Certeza::MudouNoLugar);
}

#[test]
fn cilindro_que_engorda_no_lugar_mudou_no_lugar() {
    let mov = movimento(&cilindro(0.5, 2.0, 24), &cilindro(0.6, 2.0, 24));
    assert_eq!(mov.certeza, Certeza::MudouNoLugar);
}

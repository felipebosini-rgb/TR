//! Testes da 2ª revisão da Parte 6D1 (Opus, 23/12/2026): todos verdes no código revisado; cada um mata um
//! mutante que estava vivo (o código está no comentário).
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use aco_lista::concreto::SolidoConcreto;
use aco_lista::forma::{
    AberturaNaoServe, AberturaRecusada, Caixa, Forma, NaoReconhecido, PrismaReto, entalhar,
    reconhecer,
};

type P2 = [f64; 2];

/// Faces do prisma de tampas `baixo` (em `z0`) e `cima` (em `z1`), com os lados de `baixo`.
fn prisma(baixo: &[P2], cima: &[P2], z0: f64, z1: f64) -> SolidoConcreto {
    let tampa = |t: &[P2], z: f64| -> Vec<Vec<[f64; 3]>> {
        vec![t.iter().map(|q| [q[0], q[1], z]).collect()]
    };
    let mut faces = vec![tampa(baixo, z0), tampa(cima, z1)];
    for i in 0..baixo.len() {
        let (a, b) = (baixo[i], baixo[(i + 1) % baixo.len()]);
        faces.push(vec![vec![
            [a[0], a[1], z0],
            [b[0], b[1], z0],
            [b[0], b[1], z1],
            [a[0], a[1], z1],
        ]]);
    }
    faces
}

fn ret(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<P2> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

fn vao(p: Vec<P2>) -> SolidoConcreto {
    prisma(&p, &p, -0.1, 0.5)
}

fn placa(p: Vec<P2>) -> PrismaReto {
    reconhecer(&prisma(&p, &p, 0.0, 0.3))
        .expect("placa")
        .como_placa()
}

fn area(p: &[P2]) -> f64 {
    (0..p.len())
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            a[0] * b[1] - a[1] * b[0]
        })
        .sum::<f64>()
        / 2.0
}

fn perto(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() < 1e-12)
}

fn recusa(indice: usize, motivo: AberturaNaoServe) -> AberturaRecusada {
    AberturaRecusada { indice, motivo }
}

/// S28: o 2º entalhe parte do contorno já entalhado, não do original.
#[test]
fn duas_portas_dao_dois_entalhes() {
    let p = placa(ret(0.0, 0.0, 6.0, 4.0))
        .com_aberturas(&[vao(ret(1.0, 0.0, 2.0, 2.1)), vao(ret(3.0, 0.0, 4.0, 2.1))])
        .expect("duas portas");
    assert_eq!(p.contorno_m.len(), 12);
    assert!((area(&p.contorno_m) - (24.0 - 4.2)).abs() < 1e-3);
    assert!(p.furos_m.is_empty());
}

/// S28: portas encostadas com vergas diferentes viram um entalhe só, em degrau.
#[test]
fn portas_encostadas_de_vergas_diferentes_viram_um_entalhe() {
    let p = placa(ret(0.0, 0.0, 6.0, 4.0))
        .com_aberturas(&[vao(ret(1.0, 0.0, 2.0, 2.1)), vao(ret(2.0, 0.0, 3.0, 2.4))])
        .expect("portas encostadas");
    assert_eq!(p.contorno_m.len(), 10);
    assert!((area(&p.contorno_m) - (24.0 - 4.5)).abs() < 1e-3);
}

/// S36: vão que tira uma ponta inteira, ou um canto em diagonal, nos quatro lados (a abertura não deixa
/// vértice dentro da peça).
#[test]
fn vao_que_tira_ponta_ou_canto_nos_quatro_lados() {
    let pl = placa(ret(0.0, 0.0, 6.0, 4.0));
    let pontas = [
        (ret(5.0, -1.0, 7.0, 5.0), 20.0),
        (ret(-1.0, -1.0, 1.0, 5.0), 20.0),
        (ret(-1.0, 3.0, 7.0, 5.0), 18.0),
        (ret(-1.0, -1.0, 7.0, 1.0), 18.0),
        (ret(5.0, 0.0, 6.0, 4.0), 20.0),
        (vec![[5.0, 4.5], [6.5, 3.0], [8.0, 4.5], [6.5, 6.0]], 23.875),
        (
            vec![[5.0, -0.5], [6.5, 1.0], [8.0, -0.5], [6.5, -2.0]],
            23.875,
        ),
        (
            vec![[1.0, 4.5], [-0.5, 3.0], [-2.0, 4.5], [-0.5, 6.0]],
            23.875,
        ),
        (
            vec![[1.0, -0.5], [-0.5, 1.0], [-2.0, -0.5], [-0.5, -2.0]],
            23.875,
        ),
    ];
    for (v, a) in pontas {
        let p = pl
            .com_aberturas(&[vao(v.clone())])
            .unwrap_or_else(|e| panic!("{v:?}: {e}"));
        assert!((area(&p.contorno_m) - a).abs() < 1e-3, "{v:?}");
    }
}

/// S19 e S20: abertura inclinada inteira à esquerda, ou abaixo, da peça é ignorada.
#[test]
fn abertura_que_nao_atravessa_antes_da_peca_e_ignorada() {
    let pl = placa(ret(0.0, 0.0, 6.0, 4.0));
    for v in [ret(-3.0, 1.0, -1.0, 2.0), ret(1.0, -3.0, 2.0, -1.0)] {
        // só entra 10 cm na espessura: se não fosse ignorada, daria NaoAtravessa
        let s = prisma(&v, &v, -0.1, 0.1);
        assert_eq!(pl.com_aberturas(&[s]).as_ref(), Ok(&pl));
    }
}

/// S16 e S17: vão da peça de baixo (ou de cima) que encosta na face, com ruído de UTM, é ignorado.
#[test]
fn vao_que_encosta_na_face_com_ruido_e_ignorado() {
    let pl = placa(ret(0.0, 0.0, 6.0, 4.0));
    for (z0, z1) in [(-1.0, 1e-9), (0.3 - 1e-9, 1.0)] {
        let v = ret(1.0, 1.0, 2.0, 2.0);
        let s = prisma(&v, &v, z0, z1);
        assert_eq!(pl.com_aberturas(&[s]).as_ref(), Ok(&pl));
    }
}

/// S15: abertura com coordenada não finita é recusada, não ignorada.
#[test]
fn abertura_com_nan_e_recusada() {
    let mut s = vao(ret(1.0, 1.0, 2.0, 2.0));
    s[0][0][0][0] = f64::NAN;
    assert_eq!(
        placa(ret(0.0, 0.0, 6.0, 4.0)).com_aberturas(&[s]),
        Err(recusa(0, AberturaNaoServe::NaoEPrismaReto))
    );
}

/// S24: vão que entra 0,5 mm na peça vira entalhe de 0,5 mm (não é «encostado por fora»).
#[test]
fn vao_que_entra_meio_milimetro_vira_entalhe() {
    let p = placa(ret(0.0, 0.0, 6.0, 4.0))
        .com_aberturas(&[vao(ret(1.0, -1.0, 2.0, 0.0005))])
        .expect("entalhe raso");
    assert_eq!(p.contorno_m.len(), 8);
}

/// S27: vão a 0,5 mm da borda, sem tocar, é furo.
#[test]
fn vao_a_meio_milimetro_da_borda_e_furo() {
    let p = placa(ret(0.0, 0.0, 6.0, 4.0))
        .com_aberturas(&[vao(ret(1.0, 0.0005, 2.0, 2.0))])
        .expect("furo rente");
    assert_eq!((p.contorno_m.len(), p.furos_m.len()), (4, 1));
}

/// S31: `entalhar` direto com abertura no meio da peça: não cruza e não cobre.
#[test]
fn entalhar_abertura_no_meio_e_na_borda() {
    assert_eq!(
        entalhar(&ret(0.0, 0.0, 6.0, 4.0), &ret(2.0, 1.0, 3.0, 2.0)),
        Err(AberturaNaoServe::NaBorda)
    );
}

/// S40: o que sobra é um canto de 20 µm: a abertura cobre a peça.
#[test]
fn entalhar_que_deixa_so_um_farelo_cobre_a_peca() {
    let k = 2e-5 + 1e-5 * 2.0_f64.sqrt();
    let v = [[8.0, k - 8.0], [8.0, 8.0], [k - 8.0, 8.0]];
    assert_eq!(
        entalhar(&ret(0.0, 0.0, 6.0, 4.0), &v),
        Err(AberturaNaoServe::CobreAPeca)
    );
}

/// S47: vértice colinear na abertura dada direto a `entalhar`: não é estritamente convexa.
#[test]
fn entalhar_abertura_com_vertice_colinear_e_na_borda() {
    let v = [[1.0, 0.0], [1.5, 0.0], [2.0, 0.0], [2.0, 2.0], [1.0, 2.0]];
    assert_eq!(
        entalhar(&ret(0.0, 0.0, 6.0, 4.0), &v),
        Err(AberturaNaoServe::NaBorda)
    );
}

/// S48: o texto conta a partir de 1.
#[test]
fn texto_da_abertura_recusada() {
    let e = recusa(1, AberturaNaoServe::NaoAtravessa);
    assert_eq!(
        e.to_string(),
        "abertura 2: abertura que não atravessa a peça"
    );
}

/// S04: laço repetido numa tampa só de um prisma em L (nenhuma outra direção serve).
#[test]
fn laco_repetido_numa_tampa_so_do_l_e_recusado() {
    let l = vec![
        [0.0, 0.0],
        [4.0, 0.0],
        [4.0, 1.0],
        [1.0, 1.0],
        [1.0, 3.0],
        [0.0, 3.0],
    ];
    let ok = prisma(&l, &l, 0.0, 1.0);
    assert!(reconhecer(&ok).is_ok());
    let mut s = ok;
    let repetido = s[1][0].clone();
    s[1].push(repetido);
    assert_eq!(reconhecer(&s), Err(NaoReconhecido::TampasDiferentes));
}

/// S05: a tampa de cima tem todos os vértices da de baixo e mais um, fora do lado.
#[test]
fn tampa_de_cima_com_vertice_a_mais_fora_do_lado_e_recusada() {
    let b = ret(0.0, 0.0, 6.0, 4.0);
    let mut c = b.clone();
    c.insert(2, [6.5, 2.0]);
    assert_eq!(
        reconhecer(&prisma(&b, &c, 0.0, 1.0)),
        Err(NaoReconhecido::TampasDiferentes)
    );
}

/// S13 e S14: espessura da caixa sem escolha: no empate vale o eixo mais vertical; entre dois
/// horizontais iguais, o primeiro.
#[test]
fn espessura_da_caixa_nos_empates() {
    let cx = |m: [f64; 3]| {
        Caixa {
            centro_m: [0.0; 3],
            eixos: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            medidas_m: m,
        }
        .como_placa(None)
        .w
    };
    assert!(perto(cx([0.5 - 1e-9, 0.5, 0.5]), [0.0, 0.0, 1.0]));
    assert!(perto(cx([0.2, 0.2, 3.0]), [1.0, 0.0, 0.0]));
    // e a forma toda, pelo caminho público
    let f = Forma::Caixa(Caixa {
        centro_m: [0.0; 3],
        eixos: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        medidas_m: [3.0, 0.2, 0.2 + 1e-9],
    });
    assert!(perto(f.como_placa().w, [0.0, 0.0, 1.0]));
}

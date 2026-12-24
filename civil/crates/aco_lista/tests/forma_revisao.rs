//! Testes da revisão do Opus (Parte 6D1): matam os mutantes que ficaram vivos em `forma.rs` e conferem as
//! receitas contra o sólido de ENTRADA (não contra a forma devolvida), com placa também em UTM.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use aco_lista::concreto::SolidoConcreto;
use aco_lista::conjunto::RegistroConjuntos;
use aco_lista::encosto::RegraDistribuicao;
use aco_lista::forma::{
    AberturaNaoServe, AberturaRecusada, Caixa, Forma, NaoReconhecido, PrismaReto, ReceitaProposta,
    propor, reconhecer,
};
use aco_lista::malha::DirecaoMalha;
use aco_lista::peca_malha::{MalhaDeFace, PedidoLaje, armar_laje};
use aco_lista::{Aco, Bitola, ListaDeFerros};

type V3 = [f64; 3];
type Pol = Vec<[f64; 2]>;
const ID: [V3; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

fn ponto(o: V3, b: [V3; 3], q: [f64; 2], z: f64) -> V3 {
    std::array::from_fn(|i| o[i] + q[0] * b[0][i] + q[1] * b[1][i] + z * b[2][i])
}

/// Prisma de contorno `pol` e furos, de `z0` a `z1` na base `b` com origem `o`.
fn prisma(o: V3, b: [V3; 3], pol: &Pol, furos: &[Pol], z0: f64, z1: f64) -> SolidoConcreto {
    let mut lacos = vec![pol.clone()];
    lacos.extend(furos.iter().cloned());
    let tampa = |z: f64| {
        lacos
            .iter()
            .map(|l| l.iter().map(|q| ponto(o, b, *q, z)).collect())
            .collect()
    };
    let mut s: SolidoConcreto = vec![tampa(z0), tampa(z1)];
    for l in &lacos {
        for (k, q) in l.iter().enumerate() {
            let r = l[(k + 1) % l.len()];
            s.push(vec![vec![
                ponto(o, b, *q, z0),
                ponto(o, b, r, z0),
                ponto(o, b, r, z1),
                ponto(o, b, *q, z1),
            ]]);
        }
    }
    s
}

fn ret(x: f64, y: f64, a: f64, b: f64) -> Pol {
    vec![[x, y], [x + a, y], [x + a, y + b], [x, y + b]]
}

/// Placa 6 × 4 × `e` na origem, com os furos dados.
fn placa(e: f64, furos: &[Pol]) -> PrismaReto {
    reconhecer(&prisma(
        [0.0; 3],
        ID,
        &ret(0.0, 0.0, 6.0, 4.0),
        furos,
        0.0,
        e,
    ))
    .expect("placa")
    .como_placa()
}

fn vazio(pol: &Pol) -> SolidoConcreto {
    prisma([0.0; 3], ID, pol, &[], -0.1, 1.0)
}

fn iguais(a: &Pol, b: &Pol) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(p, q)| (p[0] - q[0]).abs() < 1e-9 && (p[1] - q[1]).abs() < 1e-9)
}

// ---------------------------------------------------------------- aberturas

/// R53: abertura mais funda que larga (0,2 × 0,2 numa peça de 0,5): o eixo é o da peça, não o menor.
#[test]
fn abertura_estreita_e_funda_vira_furo_pelo_eixo_da_peca() {
    let com = placa(0.5, &[])
        .com_aberturas(&[vazio(&ret(1.0, 1.0, 0.2, 0.3))])
        .expect("furo");
    assert_eq!(com.furos_m.len(), 1);
    assert!(
        iguais(&com.furos_m[0], &ret(1.0, 1.0, 0.2, 0.3)),
        "{:?}",
        com.furos_m
    );
}

/// R58: a placa que já tem furo próprio continua com ele; o novo entra na ordem.
#[test]
fn abertura_nova_nao_apaga_o_furo_que_a_placa_ja_tem() {
    let com = placa(0.3, &[ret(4.0, 1.0, 1.0, 1.0)])
        .com_aberturas(&[vazio(&ret(1.0, 1.0, 1.0, 1.0))])
        .expect("furo");
    assert_eq!(com.furos_m.len(), 2);
    assert!(iguais(&com.furos_m[0], &ret(1.0, 1.0, 1.0, 1.0)));
    assert!(iguais(&com.furos_m[1], &ret(4.0, 1.0, 1.0, 1.0)));
}

/// R59 e R60: uma abertura dentro da outra, sem encostar, nas duas ordens.
#[test]
fn abertura_dentro_da_outra_e_recusada_nas_duas_ordens() {
    let (g, p) = (
        vazio(&ret(1.0, 1.0, 2.0, 2.0)),
        vazio(&ret(1.5, 1.5, 0.5, 0.5)),
    );
    let pl = placa(0.3, &[]);
    // a 2ª da lista é a que toca: índice 1, nas duas ordens
    let toca = AberturaRecusada {
        indice: 1,
        motivo: AberturaNaoServe::TocaOutroFuro,
    };
    assert_eq!(pl.com_aberturas(&[g.clone(), p.clone()]), Err(toca));
    assert_eq!(pl.com_aberturas(&[p, g]), Err(toca));
}

/// R62: a abertura em L tem o `u` dela (lado mais comprido, aqui em y); o furo sai no plano da peça,
/// anti-horário e a partir do menor x.
#[test]
fn abertura_em_l_com_u_proprio_sai_normalizada_no_plano_da_peca() {
    let l: Pol = vec![
        [1.0, 1.0],
        [2.0, 1.0],
        [2.0, 1.5],
        [1.4, 1.5],
        [1.4, 3.0],
        [1.0, 3.0],
    ];
    let com = placa(0.3, &[])
        .com_aberturas(&[vazio(&l)])
        .expect("furo em L");
    assert!(iguais(&com.furos_m[0], &l), "{:?}", com.furos_m);
}

/// R63: rasgo que atravessa a peça de lado a lado: nenhum vértice perto da borda, só cruzamento.
#[test]
fn rasgo_que_cruza_a_peca_e_abertura_na_borda() {
    // motivo ParteAPeca (antes NaBorda): o rasgo cruza a borda em 4 pontos
    assert_eq!(
        placa(0.3, &[]).com_aberturas(&[vazio(&ret(-1.0, 1.0, 8.0, 1.0))]),
        Err(AberturaRecusada {
            indice: 0,
            motivo: AberturaNaoServe::ParteAPeca,
        })
    );
}

/// R54: placa com `w` para baixo (montada à mão) e abertura com `w` para cima.
#[test]
fn abertura_com_w_oposto_ao_da_placa_atravessa() {
    let pl = PrismaReto {
        origem_m: [0.0, 0.0, 0.3],
        u: [0.0, 1.0, 0.0],
        v: [1.0, 0.0, 0.0],
        w: [0.0, 0.0, -1.0],
        comprimento_m: 0.3,
        contorno_m: ret(0.0, 0.0, 4.0, 6.0),
        furos_m: Vec::new(),
    };
    let l: Pol = vec![
        [1.0, 1.0],
        [2.0, 1.0],
        [2.0, 1.5],
        [1.4, 1.5],
        [1.4, 3.0],
        [1.0, 3.0],
    ];
    let s = prisma([0.0; 3], ID, &l, &[], -0.1, 0.4);
    assert_eq!(pl.com_aberturas(&[s]).expect("furo").furos_m.len(), 1);
}

// ---------------------------------------------------------------- reconhecer, propor, placa

/// R20: furo de 20 µm de lado (4e-10 m²) na tampa: recusa, não some calado.
#[test]
fn furo_sem_area_recusa_a_tampa() {
    let s = prisma(
        [0.0; 3],
        ID,
        &ret(0.0, 0.0, 6.0, 4.0),
        &[ret(1.0, 1.0, 2e-5, 2e-5)],
        0.0,
        0.3,
    );
    assert_eq!(reconhecer(&s), Err(NaoReconhecido::TampaDegenerada));
}

/// R16: tampa de cima deslocada 0,5 mm em relação às laterais: não é o mesmo laço. (Substitui
/// `nao_reconhecido_tampas_diferentes` quando a I5 entrar: lá o vértice a mais é colinear.)
#[test]
fn tampa_de_cima_deslocada_meio_milimetro_e_recusada() {
    let l: Pol = vec![
        [0.0, 0.0],
        [2.0, 0.0],
        [2.0, 1.0],
        [1.0, 1.0],
        [1.0, 2.0],
        [0.0, 2.0],
    ];
    let mut s = prisma([0.0; 3], ID, &l, &[], 0.0, 0.3);
    for p in &mut s[1][0] {
        p[0] += 5e-4;
    }
    assert_eq!(reconhecer(&s), Err(NaoReconhecido::TampasDiferentes));
}

/// R33: prisma com comprimento igual ao menor lado do contorno ainda é laje.
#[test]
fn propor_prisma_na_fronteira() {
    let pr = PrismaReto {
        origem_m: [0.0; 3],
        u: ID[0],
        v: ID[1],
        w: ID[2],
        comprimento_m: 2.0,
        contorno_m: vec![
            [0.0, 0.0],
            [3.0, 0.0],
            [3.0, 1.0],
            [1.0, 1.0],
            [1.0, 2.0],
            [0.0, 2.0],
        ],
        furos_m: Vec::new(),
    };
    assert_eq!(propor(&Forma::Prisma(pr)), Some(ReceitaProposta::Laje));
}

/// R48: o 1º índice fora da faixa é 3 (o teste atual usa 7).
#[test]
fn como_placa_com_indice_3_vale_como_none() {
    let cx = Caixa {
        centro_m: [0.0; 3],
        eixos: ID,
        medidas_m: [4.0, 2.0, 0.3],
    };
    assert_eq!(cx.como_placa(Some(3)), cx.como_placa(None));
}

// ---------------------------------------------------------------- ponta a ponta contra a entrada

fn giro(a: f64, t: f64) -> [V3; 3] {
    // planta `a` e inclinação `t` em torno do 1º eixo
    let (c, s, ct, st) = (a.cos(), a.sin(), t.cos(), t.sin());
    [[c, s, 0.0], [-s * ct, c * ct, st], [s * st, -c * st, ct]]
}

fn face(b1: Bitola, b2: Bitola, e: f64) -> MalhaDeFace {
    let d = |bitola| DirecaoMalha {
        bitola,
        regra: RegraDistribuicao::Espacamento(e),
        traspasse_cm: None,
    };
    MalhaDeFace {
        direcao_1: d(b1),
        direcao_2: Some(d(b2)),
        externa_e_a_2: false,
        dobra_na_borda: false,
        dobra_na_abertura: false,
        perna_cm: None,
    }
}

/// Placa em L com abertura, deitada, em pé e inclinada, na origem e em UTM: cada ponto de eixo é levado de
/// volta ao referencial do GERADOR e tem de estar dentro do L de entrada, fora da abertura de entrada, e a
/// nuvem tem de chegar às duas faces. (A4 e A5 medem contra a própria forma devolvida e só na origem.)
#[test]
fn laje_com_abertura_cai_dentro_do_solido_de_entrada_tambem_em_utm() {
    let l: Pol = vec![
        [0.0, 0.0],
        [6.0, 0.0],
        [6.0, 2.5],
        [3.0, 2.5],
        [3.0, 5.0],
        [0.0, 5.0],
    ];
    let (e, c) = (0.25, 0.03);
    let pedido = PedidoLaje {
        aco: Aco::CA50,
        cobrimento_cm: 100.0 * c,
        angulo_rad: None,
        comprimento_minimo_cm: 30.0,
        emendas_alternadas: false,
        face_do_contorno: Some(face(Bitola::D12_5, Bitola::D10, 15.0)),
        face_oposta: Some(face(Bitola::D10, Bitola::D16, 20.0)),
    };
    let meio = std::f64::consts::FRAC_PI_2;
    for o in [[1.0, -2.0, 3.0], [650_123.4, 7_000_321.0, 310.0]] {
        for b in [
            giro(0.0, 0.0),
            giro(0.7, 0.0),
            giro(0.7, meio),
            giro(2.1, 0.6),
            giro(4.0, 2.5),
        ] {
            let ab = prisma(o, b, &ret(1.0, 1.0, 1.2, 0.8), &[], -0.2, 0.5);
            let pl = reconhecer(&prisma(o, b, &l, &[], 0.0, e))
                .expect("L")
                .como_placa()
                .com_aberturas(&[ab])
                .expect("abertura");
            let (laje, plano) = pl.laje();
            let peca = armar_laje(&laje, &pedido, &plano).expect("armação");
            let (mut zmin, mut zmax) = (f64::INFINITY, f64::NEG_INFINITY);
            for conj in &peca.conjuntos {
                let mut reg = RegistroConjuntos::default();
                reg.inserir(&ListaDeFerros::default(), conj.novo.clone())
                    .expect("inserir");
                for p in reg.conjuntos[0]
                    .eixos_m(0.05)
                    .expect("eixos")
                    .iter()
                    .flatten()
                {
                    let d: V3 = std::array::from_fn(|i| p[i] - o[i]);
                    let [x, y, z]: V3 =
                        std::array::from_fn(|k| d[0] * b[k][0] + d[1] * b[k][1] + d[2] * b[k][2]);
                    let f = c - 0.0002;
                    let no_l = x >= f
                        && y >= f
                        && x <= 6.0 - f
                        && y <= 5.0 - f
                        && (x <= 3.0 - f || y <= 2.5 - f);
                    let no_furo = x > 1.0 - f && x < 2.2 + f && y > 1.0 - f && y < 1.8 + f;
                    assert!(
                        no_l && !no_furo && z >= f && z <= e - f,
                        "{o:?} ({x}, {y}, {z})"
                    );
                    (zmin, zmax) = (zmin.min(z), zmax.max(z));
                }
            }
            assert!(
                zmin < c + 0.02 && zmax > e - c - 0.02,
                "faces: {zmin} {zmax}"
            );
        }
    }
}

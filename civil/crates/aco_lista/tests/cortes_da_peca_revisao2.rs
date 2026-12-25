//! Testes da 2ª revisão da Parte 7D1 (Opus): camada da laje, sapata com dobra e com malha fina, muro de uma
//! face com outras barras, e a janela aumentada.
//!
//! Arquivo de teste de integração: `expect`, `panic` e índice aqui são asserções.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::f64::consts::PI;

use aco_lista::conjunto::RegistroConjuntos;
use aco_lista::corte::{ConjuntoBarras, conjuntos_da_lista, cortar};
use aco_lista::cortes_da_peca::{CorteProposto, PlanoProposto, TipoDaPeca, cortes_da_peca};
use aco_lista::encosto::RegraDistribuicao;
use aco_lista::malha::DirecaoMalha;
use aco_lista::peca_malha::{
    BarrasDoPilar, MalhaDeFace, PedidoSapata, PilarSobreASapata, PoseDaPeca, Sapata, armar_sapata,
};
use aco_lista::{Aco, Bitola, ListaDeFerros};

type P = [f64; 3];

fn conj(pos: u32, barras: Vec<Vec<P>>) -> ConjuntoBarras {
    ConjuntoBarras {
        pos,
        diametro_m: 0.01,
        c_unt_cm: 100,
        espacamento_cm: None,
        barras,
    }
}

fn perto(x: f64, y: f64) {
    assert!((x - y).abs() < 1e-9, "{x} != {y}");
}

fn achar<'a>(cortes: &'a [CorteProposto], papel: &str) -> &'a CorteProposto {
    cortes
        .iter()
        .find(|c| c.papel == papel)
        .unwrap_or_else(|| panic!("sem «{papel}» em {cortes:?}"))
}

fn vertical(plano: &PlanoProposto) -> ([f64; 2], [f64; 2], f64, [f64; 2]) {
    match plano {
        PlanoProposto::Vertical {
            a,
            b,
            profundidade,
            cotas,
        } => (*a, *b, *profundidade, *cotas),
        PlanoProposto::Planta { .. } => panic!("esperava corte vertical"),
    }
}

/// Plano (y) e profundidade da seção da laje.
fn secao_da_laje(conjuntos: &[ConjuntoBarras]) -> (f64, f64) {
    let cortes = cortes_da_peca(TipoDaPeca::Laje, conjuntos).expect("laje");
    let (a, _, p, _) = vertical(&achar(&cortes, "seção").plano);
    (a[1], p)
}

/// Barra ao longo de X em `(y, z)`, com comprimento próprio (cada uma é um conjunto).
fn ao_longo(y: f64, z: f64) -> Vec<P> {
    vec![[0.0, y, z], [6.0 - 0.1 * y, y, z]]
}

/// Uma camada de `n` barras c/20 a partir de `y0`: um conjunto por barra, com o ruído `r` alternado na cota.
fn camada(pos: u32, y0: f64, n: u32, z: f64, r: f64) -> Vec<ConjuntoBarras> {
    (0..n)
        .map(|i| {
            let sinal = if i % 2 == 0 { 1.0 } else { -1.0 };
            conj(
                pos + i,
                vec![ao_longo(y0 + 0.2 * f64::from(i), z + sinal * r)],
            )
        })
        .collect()
}

#[test]
fn camada_da_laje_em_meio_milimetro_exato_nao_se_parte_com_o_ruido() {
    // Ø5 e Ø12,5 põem o eixo em meio milímetro exato: com grade de 1 mm, um ruído de 1e-12 m separava as barras
    // em duas camadas e a seção ia até a barra errada. Plano em 2,0 m (mirada), camada de cima em 2,1 m.
    for r in [0.0, 1e-12] {
        let mut c = camada(1, 0.0, 21, 0.0, 0.0);
        c.extend(camada(100, 0.1, 20, 0.0875, r));
        // Também com os conjuntos das duas camadas intercalados na lista (a mirada continua antes).
        let mut trocados = c.clone();
        trocados.sort_by_key(|k| (k.pos % 100, k.pos));
        for c in [c, trocados] {
            let (y, p) = secao_da_laje(&c);
            perto(y, 1.99);
            perto(p, 0.12);
        }
    }
}

#[test]
fn secao_da_laje_nao_vai_ate_a_barra_longe_da_mesma_camada() {
    // Negativos: a camada de cima só tem barra nas faixas de 1 m das bordas. A seção no meio não vai até a faixa
    // da outra borda. Com a próxima barra a 30 cm, vai; a 40 cm, não.
    let secao = |y_da_proxima: f64| {
        let mut c = camada(1, 0.0, 21, 0.0, 0.0);
        c.extend(camada(100, 0.0, 6, 0.0875, 0.0));
        c.extend(camada(200, y_da_proxima, 6, 0.0875, 0.0));
        secao_da_laje(&c)
    };
    let (y, p) = secao(3.0);
    perto(y, 1.99);
    perto(p, 0.02);
    perto(secao(2.3).1, 0.32);
    perto(secao(2.4).1, 0.02);
    // Num conjunto só, o vão é o espaçamento dele, qualquer que seja: c/50, próxima barra em 2,4 m.
    let mut c = camada(1, 0.0, 21, 0.0, 0.0);
    c.push(conj(
        100,
        (0..8)
            .map(|i| ao_longo(0.4 + 0.5 * f64::from(i), 0.0875))
            .collect(),
    ));
    perto(secao_da_laje(&c).1, 0.42);
}

#[test]
fn secao_da_laje_com_caimento_nao_mistura_as_camadas() {
    // Caimento de 2% em Y: as barras da camada de baixo em Y grande têm a cota da camada de cima em Y pequeno. A
    // seção não passa de um vão de camada.
    let caida = |pos: u32, z: f64| {
        (0..21)
            .map(|i| {
                let y = 0.2 * f64::from(i);
                conj(pos + i, vec![ao_longo(y, z + 0.02 * y)])
            })
            .collect::<Vec<_>>()
    };
    let mut c = caida(1, 0.0);
    c.extend(caida(100, 0.06));
    let (_, p) = secao_da_laje(&c);
    assert!(p < 0.36, "profundidade {p}");
}

/// Sapata 160 x 120 x 60 com pilar de 40 x 20 no centro e a malha dada.
fn sapata(bitola: Bitola, dobra: bool, com_pilar: bool, origem: P) -> Vec<ConjuntoBarras> {
    let direcao = DirecaoMalha {
        bitola,
        regra: RegraDistribuicao::Espacamento(15.0),
        traspasse_cm: None,
    };
    let fileira = Some(BarrasDoPilar { bitola, n: 2 });
    let peca = armar_sapata(
        &Sapata {
            largura_x_cm: 160.0,
            largura_y_cm: 120.0,
            altura_bloco_cm: 60.0,
            altura_pescoco_cm: 0.0,
            topo_x_cm: 160.0,
            topo_y_cm: 120.0,
        },
        &PedidoSapata {
            aco: Aco::CA50,
            cobrimento_cm: 5.0,
            malha: MalhaDeFace {
                direcao_1: direcao,
                direcao_2: Some(direcao),
                externa_e_a_2: false,
                dobra_na_borda: dobra,
                dobra_na_abertura: false,
                perna_cm: None,
            },
            pilar: com_pilar.then_some(PilarSobreASapata {
                largura_cm: 40.0,
                altura_cm: 20.0,
                centro_x_cm: 0.0,
                centro_y_cm: 0.0,
                angulo_rad: 0.0,
                cobrimento_cm: 3.0,
                estribo: Bitola::D6_3,
                aco_estribo: Aco::CA50,
                inferior: fileira,
                superior: fileira,
                pele: None,
                pe_cm: 30.0,
                espera_cm: 60.0,
                estribos: 2,
            }),
        },
        &PoseDaPeca {
            origem_m: origem,
            e1: [1.0, 0.0, 0.0],
            e2: [0.0, 1.0, 0.0],
        },
    )
    .expect("sapata");
    let vazia = ListaDeFerros::default();
    let mut registro = RegistroConjuntos::default();
    for c in peca.conjuntos {
        registro.inserir(&vazia, c.novo).expect("inserir");
    }
    conjuntos_da_lista(&registro.compor(&vazia, PI / 18.0).expect("compor"))
}

#[test]
fn pe_do_arranque_nao_conta_como_malha_na_secao_da_sapata() {
    // Malha e arranque Ø10: o pé do arranque fica exatamente na cota da planta. Ele não é malha: a seção não vai
    // até a ponta do pé (30 cm além do pilar), nem na origem nem em UTM.
    for origem in [[0.0; 3], [650_000.13, 7_000_000.77, 812.3457]] {
        let c = sapata(Bitola::D10, false, true, origem);
        let cortes = cortes_da_peca(TipoDaPeca::Sapata, &c).expect("cortes");
        let (_, _, p, _) = vertical(&achar(&cortes, "seção").plano);
        assert!(p < 0.20, "origem {origem:?}: profundidade {p}");
    }
}

#[test]
fn perna_da_malha_dobrada_nao_e_arranque_da_sapata() {
    // Com as pontas da malha dobradas (pernas de 50 cm) a seção continua no pilar (|y| < 10 cm), ou no meio se não
    // há pilar, e não na borda da sapata (y = -55 cm). Mostra as duas direções da malha.
    for com_pilar in [true, false] {
        let c = sapata(Bitola::D12_5, true, com_pilar, [0.0; 3]);
        let cortes = cortes_da_peca(TipoDaPeca::Sapata, &c).expect("cortes");
        let corte = achar(&cortes, "seção");
        let (a, _, p, _) = vertical(&corte.plano);
        assert!(
            a[1].abs() < 0.10 && p < 0.25,
            "pilar {com_pilar}: y {} prof {p}",
            a[1]
        );
        let vistos = cortar(&c, &corte.plano.plano().expect("plano"));
        assert_eq!(vistos.len(), c.len(), "pilar {com_pilar}");
    }
}

#[test]
fn proxima_barra_da_malha_da_sapata_e_so_a_paralela_ao_corte() {
    // Pilar de 2 x 5 cm entre barras c/20 (y = -0,1 e 0,1): a seção vai até y = 0,1 mais Ø/2 e 5 mm. Um reforço
    // ao longo de Y, de 0,3 a 1,3 m, não puxa a profundidade.
    let c = [
        conj(
            1,
            (0..10)
                .map(|i| {
                    let y = -0.9 + 0.2 * f64::from(i);
                    vec![[-1.5, y, 0.0], [1.5, y, 0.0]]
                })
                .collect(),
        ),
        conj(2, vec![vec![[1.0, 0.3, 0.01], [1.0, 1.3, 0.01]]]),
        conj(
            3,
            [-0.05, 0.05]
                .map(|y| vec![[0.0, y, 0.02], [0.0, y, 1.0]])
                .to_vec(),
        ),
    ];
    let cortes = cortes_da_peca(TipoDaPeca::Sapata, &c).expect("sapata");
    let (a, _, p, _) = vertical(&achar(&cortes, "seção").plano);
    perto(a[1], -0.06);
    perto(p, 0.17);
}

/// Parede de 3 m, de 40 cm na base a 20 cm no topo, armada só na face de Y negativo (face em -0,20 -> -0,10 m).
fn parede_de_uma_face() -> Vec<ConjuntoBarras> {
    let y = |z: f64| -0.16 + z / 30.0;
    vec![
        conj(
            1,
            (0..21)
                .map(|i| {
                    let x = 0.2 * f64::from(i);
                    vec![[x, y(0.03), 0.03], [x, y(2.97), 2.97]]
                })
                .collect(),
        ),
        conj(
            2,
            (0..15)
                .map(|i| {
                    let z = 0.05 + 0.2 * f64::from(i);
                    vec![[0.0, y(z) + 0.01, z], [4.0, y(z) + 0.01, z]]
                })
                .collect(),
        ),
    ]
}

#[test]
fn espera_e_u_do_topo_nao_mudam_a_elevacao_de_uma_face() {
    let so = parede_de_uma_face();
    let elevacao = |c: &[ConjuntoBarras]| {
        let cortes = cortes_da_peca(TipoDaPeca::Parede, c).expect("parede");
        vertical(&achar(&cortes, "elevação").plano)
    };
    let (a, b, prof, _) = elevacao(&so);
    perto(prof, 0.159 - 0.045 + 0.01);
    // Horizontal mais de dentro em z = 2,85 m, vertical em 2,97 m: y máximo = -0,16 + 0,095 + 0,01 = -0,055 m;
    // o plano fica 1 cm além e olha para -Y (A tem X maior).
    perto(a[1], -0.045);
    perto(b[1], -0.045);
    assert!(a[0] > b[0], "olha para a malha: {a:?} {b:?}");
    let xs = || (0..9).map(|i| 0.2 + 0.4 * f64::from(i));
    let espera = conj(
        0,
        xs().map(|x| vec![[x, 0.16, 0.03], [x, 0.16, 0.8]])
            .collect(),
    );
    let u = conj(
        0,
        xs().map(|x| {
            vec![
                [x, 0.06, 2.6],
                [x, 0.06, 2.96],
                [x, -0.06, 2.96],
                [x, -0.06, 2.6],
            ]
        })
        .collect(),
    );
    for outra in [espera, u] {
        let mut antes = vec![outra.clone()];
        antes.extend(so.iter().cloned());
        let mut depois = so.clone();
        depois.push(outra);
        for c in [antes, depois] {
            let (a, b, _, _) = elevacao(&c);
            perto(a[1], -0.045);
            assert!(a[0] > b[0], "olha para a malha: {a:?} {b:?}");
        }
    }
}

#[test]
fn face_unica_do_outro_lado_olha_para_mais_y() {
    // A mesma parede espelhada em Y: plano em +0,045 m, olhando para +Y (A tem X menor), até o fundo da malha.
    let espelho: Vec<ConjuntoBarras> = parede_de_uma_face()
        .into_iter()
        .map(|mut c| {
            for p in c.barras.iter_mut().flatten() {
                p[1] = -p[1];
            }
            c
        })
        .collect();
    let cortes = cortes_da_peca(TipoDaPeca::Parede, &espelho).expect("parede");
    let (a, b, p, _) = vertical(&achar(&cortes, "elevação").plano);
    perto(a[1], 0.045);
    assert!(a[0] < b[0], "{a:?} {b:?}");
    // Fundo: vertical em z = 0,03 m, y = 0,159 m, mais Ø/2 + 5 mm.
    perto(p, 0.159 - 0.045 + 0.01);
}

#[test]
fn sem_horizontal_no_alto_ou_com_ela_no_plano_da_vertical_vale_a_vista_inteira() {
    // Vista inteira: plano em y = -0,159 (vertical no pé) - 0,01. Meio micrômetro não decide o lado de dentro.
    let mut no_plano = parede_de_uma_face();
    for p in no_plano[1].barras.iter_mut().flatten() {
        p[1] -= 0.01 - 5e-7;
    }
    let mut so_embaixo = parede_de_uma_face();
    so_embaixo[1].barras.truncate(3);
    for c in [no_plano, so_embaixo] {
        let cortes = cortes_da_peca(TipoDaPeca::Parede, &c).expect("parede");
        perto(
            vertical(&achar(&cortes, "elevação").plano).0[1],
            -0.159 - 0.01,
        );
    }
}

#[test]
fn janela_aumentada_vale_em_qualquer_giro_e_nao_encolhe() {
    // Plano a 33°, em UTM, de 2 m: um ponto 1 m antes de A e um 0,5 m depois de B, fora do plano. A janela cresce
    // até eles mais 15 cm, na direção do plano; o plano, o sentido e a profundidade ficam.
    let (s, c) = 33_f64.to_radians().sin_cos();
    let o = [650_000.0, 7_000_000.0];
    let pt = |u: f64, w: f64, z: f64| [o[0] + u * c - w * s, o[1] + u * s + w * c, z];
    let em = |u: f64| [o[0] + u * c, o[1] + u * s];
    let plano = |a: f64, b: f64| PlanoProposto::Vertical {
        a: em(a),
        b: em(b),
        profundidade: 0.1,
        cotas: [10.0, 11.0],
    };
    let pontos = [pt(-1.0, 3.0, 9.0), pt(2.5, -4.0, 12.0)];
    let igual = |x: f64, y: f64| assert!((x - y).abs() < 2e-8, "{x} != {y}");
    for (a, b, ea, eb) in [(0.0, 2.0, -1.15, 2.65), (2.0, 0.0, 2.65, -1.15)] {
        let (na, nb, p, z) = vertical(&plano(a, b).com_janela_em(&pontos));
        igual(na[0], em(ea)[0]);
        igual(na[1], em(ea)[1]);
        igual(nb[0], em(eb)[0]);
        igual(nb[1], em(eb)[1]);
        perto(p, 0.1);
        perto(z[0], 8.85);
        perto(z[1], 12.15);
        // Ponto de dentro, com folga: nada muda.
        let (na, nb, _, z) = vertical(&plano(a, b).com_janela_em(&[pt(1.0, 9.0, 10.5)]));
        igual(na[0], em(a)[0]);
        igual(nb[1], em(b)[1]);
        perto(z[0], 10.0);
        perto(z[1], 11.0);
    }
    // A = B não tem direção: volta igual. Ponto com uma coordenada infinita sai da conta.
    let nulo = plano(1.0, 1.0);
    assert_eq!(nulo.com_janela_em(&pontos), nulo);
    let planta = PlanoProposto::Planta {
        z: 1.0,
        profundidade: 0.3,
        janela: [0.0, 1.0, 2.0, 3.0],
    };
    assert_eq!(planta.com_janela_em(&[[9.0, 9.0, f64::INFINITY]]), planta);
    let PlanoProposto::Planta { janela, .. } =
        planta.com_janela_em(&[[2.0, 5.0, -9.0], [-1.0, -2.0, 7.0]])
    else {
        panic!("planta continua planta");
    };
    for (x, y) in janela.iter().zip([-1.15, 2.15, -2.15, 5.15]) {
        perto(*x, y);
    }
}

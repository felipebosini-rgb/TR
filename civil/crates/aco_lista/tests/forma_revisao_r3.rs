//! Testes da 3ª revisão da Parte 6D1 (Opus, 24/12/2026): todos verdes no código revisado (protótipo v3). Os três
//! primeiros substituem os três de `forma_revisao_r2.rs` que esperavam a v2; os demais matam, cada um, um
//! mutante que estava vivo (o código está no comentário).
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use aco_lista::concreto::SolidoConcreto;
use aco_lista::forma::{
    AberturaNaoServe, AberturaRecusada, Caixa, Forma, PrismaReto, ReceitaProposta, entalhar,
    propor, reconhecer,
};

type P2 = [f64; 2];

/// Prisma reto de contorno `p` e furos `furos`, de `z0` a `z1`.
fn prisma(p: &[P2], furos: &[Vec<P2>], z0: f64, z1: f64) -> SolidoConcreto {
    let mut lacos = vec![p.to_vec()];
    lacos.extend(furos.iter().cloned());
    let tampa = |z: f64| -> Vec<Vec<[f64; 3]>> {
        lacos
            .iter()
            .map(|l| l.iter().map(|q| [q[0], q[1], z]).collect())
            .collect()
    };
    let mut faces = vec![tampa(z0), tampa(z1)];
    for l in &lacos {
        for i in 0..l.len() {
            let (a, b) = (l[i], l[(i + 1) % l.len()]);
            faces.push(vec![vec![
                [a[0], a[1], z0],
                [b[0], b[1], z0],
                [b[0], b[1], z1],
                [a[0], a[1], z1],
            ]]);
        }
    }
    faces
}

fn ret(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<P2> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

fn vao(x0: f64, y0: f64, x1: f64, y1: f64) -> SolidoConcreto {
    prisma(&ret(x0, y0, x1, y1), &[], -0.1, 0.5)
}

/// Placa 6 × 4 × 0,3 com os furos `furos` já no sólido.
fn placa(furos: &[Vec<P2>]) -> PrismaReto {
    reconhecer(&prisma(&ret(0.0, 0.0, 6.0, 4.0), furos, 0.0, 0.3))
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

/// O contorno não se cruza: nenhum par de lados não vizinhos se corta ou se toca.
fn simples(p: &[P2]) -> bool {
    let n = p.len();
    let lado = |a: P2, b: P2, c: P2| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    // caixas separadas em x ou em y: não se tocam (é o caso dos lados na mesma reta)
    let longe = |a: P2, b: P2, c: P2, d: P2| {
        (0..2).any(|k| a[k].max(b[k]) < c[k].min(d[k]) || c[k].max(d[k]) < a[k].min(b[k]))
    };
    (0..n).all(|i| {
        (i + 2..n).filter(|j| (j + 1) % n != i).all(|j| {
            let (a, b, c, d) = (p[i], p[(i + 1) % n], p[j], p[(j + 1) % n]);
            longe(a, b, c, d)
                || lado(a, b, c) * lado(a, b, d) > 0.0
                || lado(c, d, a) * lado(c, d, b) > 0.0
        })
    })
}

fn recusa<T>(indice: usize, motivo: AberturaNaoServe) -> Result<T, AberturaRecusada> {
    Err(AberturaRecusada { indice, motivo })
}

// ---------------------------------------------------------------- no lugar dos três da 2ª revisão

/// No lugar de `porta_que_corta_janela_existente_e_recusada`: janela e porta NA MESMA LISTA que se cortam
/// viram um entalhe só, nas duas ordens; área 24 − (2,1 + 1,0 − 0,5) = 21,4 m².
#[test]
fn porta_que_corta_janela_da_mesma_lista_vira_um_entalhe() {
    let (janela, porta) = (vao(0.5, 1.0, 1.5, 2.0), vao(1.0, 0.0, 2.0, 2.1));
    for lista in [[janela.clone(), porta.clone()], [porta, janela]] {
        let p = placa(&[])
            .com_aberturas(&lista)
            .expect("a peça menos a união dos dois vãos");
        assert_eq!(p.contorno_m.len(), 12, "{:?}", p.contorno_m);
        assert!(p.furos_m.is_empty());
        assert!((area(&p.contorno_m) - 21.4).abs() < 1e-3);
        assert!(simples(&p.contorno_m));
    }
}

/// S26 / T21: o que o teste antigo travava, agora pelo único caminho que resta: furo que JÁ ESTAVA na placa,
/// cortado por porta, com o 1º vértice do furo ainda dentro da peça (só a distância acusa).
#[test]
fn porta_que_corta_furo_que_ja_estava_na_placa_e_recusada() {
    let r = placa(&[ret(0.5, 1.0, 1.5, 2.0)]).com_aberturas(&[vao(1.0, 0.0, 2.0, 2.1)]);
    assert_eq!(r, recusa(0, AberturaNaoServe::TocaOutroFuro));
}

/// No lugar de `entalhar_lado_quase_paralelo_que_cruza_a_borda_e_na_borda` (S44): o lado quase paralelo
/// (9e-7 rad) sai com 2 × ALARGA; a lasca de até 12 µm embaixo do vão sai junto. Sem o teste de paralelos em
/// `cruzamentos`, a 1ª tentativa passaria, com 9 vértices e uma cunha de 2,3 µm: o que trava é o nº de vértices.
#[test]
fn entalhar_lado_quase_paralelo_sai_com_o_2o_alargamento() {
    let d = 2.3e-6;
    let v = [[0.5, 1e-5 - d], [5.5, 1e-5 + d], [5.5, 1.0], [0.5, 1.0]];
    let c = entalhar(&ret(0.0, 0.0, 6.0, 4.0), &v).expect("sai com 2 × ALARGA");
    assert_eq!(c.len(), 8, "{c:?}");
    // 24 − (5 + 4e-5) · (1 + 2e-5)
    assert!((area(&c) - 18.999_86).abs() < 1e-6, "{}", area(&c));
    assert!(simples(&c));
}

/// No lugar de `entalhar_vertice_da_abertura_sobre_a_borda_e_na_borda` (S42): o losango sai pela direita e o
/// vértice de baixo fica a 14 µm da borda de baixo; o canto ficaria preso por um pescoço de 14 µm.
#[test]
fn entalhar_que_deixa_um_canto_preso_por_14_um_parte_a_peca() {
    let h = 1e-5 * 2.0_f64.sqrt();
    let v = [[5.5, h], [6.5, 1.0 + h], [5.5, 2.0 + h], [4.5, 1.0 + h]];
    assert_eq!(
        entalhar(&ret(0.0, 0.0, 6.0, 4.0), &v),
        Err(AberturaNaoServe::ParteAPeca)
    );
}

/// T53 (S42, a parte que o teste antigo travava): vértice da abertura, já alargada, em cima do lado da peça é
/// posição degenerada; sai com 2 × ALARGA, por uma fresta de 28 µm. Sem conferir o vértice da abertura, o
/// contorno sairia encostando nele mesmo.
#[test]
fn entalhar_com_vertice_da_abertura_sobre_o_lado_repete() {
    let h = 1e-5 * 2.0_f64.sqrt();
    let v = [[3.0, h], [4.0, 1.0 + h], [3.0, 2.0 + h], [2.0, 1.0 + h]];
    let c = entalhar(&ret(0.0, 0.0, 6.0, 4.0), &v).expect("sai com 2 × ALARGA");
    assert!(simples(&c), "{c:?}");
    assert!((area(&c) - 22.0).abs() < 1e-3);
}

// ---------------------------------------------------------------- `com_aberturas`

/// T28 e T29: janela de outro tamanho, ou de outra forma, com o mesmo canto da que já está furada NÃO é a
/// mesma: sem isso o vão maior some calado e a malha passa por ele.
#[test]
fn janela_diferente_com_o_mesmo_canto_nao_e_a_mesma() {
    let p = placa(&[ret(1.0, 1.0, 2.0, 2.0)]);
    let maior = vao(1.0, 1.0, 3.0, 2.0);
    assert_eq!(
        p.com_aberturas(&[maior]),
        recusa(0, AberturaNaoServe::TocaOutroFuro)
    );
    // os quatro primeiros vértices são os do furo; o quinto não
    let cinco = prisma(
        &[[1.0, 1.0], [2.0, 1.0], [2.0, 2.0], [1.0, 2.0], [1.2, 1.5]],
        &[],
        -0.1,
        0.5,
    );
    assert_eq!(
        p.com_aberturas(&[cinco]),
        recusa(0, AberturaNaoServe::TocaOutroFuro)
    );
}

/// T30 e T31: a janela repetida a 0,5 µm é a mesma; a 5 µm, não.
#[test]
fn janela_repetida_vale_ate_2_um() {
    let p = placa(&[ret(1.0, 1.0, 2.0, 2.0)]);
    let r = p
        .com_aberturas(&[vao(1.0 + 5e-7, 1.0, 2.0 + 5e-7, 2.0)])
        .expect("a mesma janela");
    assert_eq!(r, p);
    assert_eq!(
        p.com_aberturas(&[vao(1.0 + 5e-6, 1.0, 2.0 + 5e-6, 2.0)]),
        recusa(0, AberturaNaoServe::TocaOutroFuro)
    );
}

/// T27: a repetida é procurada entre todos os furos, não só no último.
#[test]
fn janela_repetida_depois_de_outra_vira_dois_furos() {
    let (a, b) = (vao(1.0, 1.0, 2.0, 2.0), vao(3.0, 1.0, 4.0, 2.0));
    let p = placa(&[])
        .com_aberturas(&[a.clone(), b, a])
        .expect("a 3ª é a 1ª");
    assert_eq!(p.furos_m.len(), 2);
}

/// T15: cadeia de vãos encostados na ordem contrária: cada passada só entalha um. Porta em x de 0,5 a 1,5 e
/// quatro janelas de 1,0 × 1,0, todas encostadas na anterior.
#[test]
fn cadeia_de_vaos_encostados_na_ordem_contraria() {
    let lista = [
        vao(4.5, 1.0, 5.5, 2.0),
        vao(3.5, 1.0, 4.5, 2.0),
        vao(2.5, 1.0, 3.5, 2.0),
        vao(1.5, 1.0, 2.5, 2.0),
        vao(0.5, 0.0, 1.5, 2.1),
    ];
    let p = placa(&[]).com_aberturas(&lista).expect("cadeia");
    assert!(p.furos_m.is_empty(), "{:?}", p.furos_m);
    assert!((area(&p.contorno_m) - (24.0 - 6.1)).abs() < 1e-3);
    assert!(simples(&p.contorno_m));
}

/// T17: a passada vai até o fim da lista antes de recomeçar: as duas portas entram antes da bandeira.
#[test]
fn bandeira_antes_das_duas_portas_entra_por_ultimo() {
    let lista = [
        vao(2.0, 2.1, 3.0, 2.6),
        vao(1.0, 0.0, 2.0, 2.1),
        vao(2.0, 0.0, 3.0, 2.1),
    ];
    let p = placa(&[])
        .com_aberturas(&lista)
        .expect("duas portas e a bandeira da 2ª");
    assert!((area(&p.contorno_m) - (24.0 - 4.7)).abs() < 1e-3);
    assert!(p.furos_m.is_empty());
}

/// T23: vão do tamanho do entalhe da porta (10 µm maior de cada lado) só encosta nele por dentro do vão: o
/// contorno sai igual ao da porta sozinha.
#[test]
fn vao_do_tamanho_do_entalhe_da_porta_e_descartado() {
    let porta = vao(1.0, 0.0, 2.0, 2.1);
    let bruto = vao(1.0 - 1e-5, 0.0, 2.0 + 1e-5, 2.1 + 1e-5);
    let so = placa(&[])
        .com_aberturas(std::slice::from_ref(&porta))
        .expect("porta");
    let duas = placa(&[])
        .com_aberturas(&[porta, bruto])
        .expect("porta e vão bruto");
    assert_eq!(so, duas);
}

// ---------------------------------------------------------------- `entalhar`

/// Peça 6 × 3 com quatro lados paralelos aos da abertura `ret(2, −0,5, 3, 1)`: batente esquerdo a 10 µm, direito
/// a 20 µm, rasgo do topo a 30 µm e rasgo da esquerda a `quarto` (o 4º alargamento é de 40 µm).
fn peca_que_esgota(quarto: f64) -> Vec<P2> {
    let e = 1e-5;
    vec![
        [0.0, 0.0],
        [2.0 - e, 0.0],
        [2.0 - e, -0.2],
        [3.0 + 2.0 * e, -0.2],
        [3.0 + 2.0 * e, 0.0],
        [6.0, 0.0],
        [6.0, 3.0],
        [2.7, 3.0],
        [2.7, 1.0 + 3.0 * e],
        [2.3, 1.0 + 3.0 * e],
        [2.3, 3.0],
        [0.0, 3.0],
        [0.0, 0.6],
        [2.0 - quarto, 0.6],
        [2.0 - quarto, 0.4],
        [0.0, 0.4],
    ]
}

/// T37 e T49: as quatro tentativas caem em posição degenerada, uma em cada lado da abertura.
#[test]
fn entalhar_esgota_as_quatro_tentativas_e_na_borda() {
    assert_eq!(
        entalhar(&peca_que_esgota(4e-5), &ret(2.0, -0.5, 3.0, 1.0)),
        Err(AberturaNaoServe::NaBorda)
    );
    // o mesmo por uma placa 1 × 1 com sobras de 10, 20, 30 e 40 µm
    let e = 1e-5;
    let peca = ret(-4.0 * e, -e, 1.0 + 2.0 * e, 1.0 + 3.0 * e);
    assert_eq!(
        entalhar(&peca, &ret(0.0, 0.0, 1.0, 1.0)),
        Err(AberturaNaoServe::NaBorda)
    );
}

/// T36: a 4ª tentativa existe: sobras de 10, 20 e 30 µm em três lados, e o 4º lado passa da peça.
#[test]
fn entalhar_sai_na_quarta_tentativa() {
    let e = 1e-5;
    let peca = ret(0.0, -e, 1.0 + 2.0 * e, 1.0 + 3.0 * e);
    let c = entalhar(&peca, &ret(0.5, 0.0, 1.0, 1.0)).expect("sai com 4 × ALARGA");
    assert_eq!(c.len(), 4);
    assert!((area(&c) - 0.5).abs() < 1e-3);
}

/// T43: abertura com infinito que passa no teste de convexa.
#[test]
fn entalhar_com_abertura_infinita_e_na_borda() {
    let v = [[1.0, 0.0], [f64::INFINITY, 1.0], [1.0, 2.0]];
    assert_eq!(
        entalhar(&ret(0.0, 0.0, 6.0, 4.0), &v),
        Err(AberturaNaoServe::NaBorda)
    );
}

// ---------------------------------------------------------------- `propor`

/// T01 e T03: as fronteiras novas da regra 1 têm a folga relativa: o ruído de 1e-9 não muda a proposta.
#[test]
fn fronteiras_da_regra_do_pilar_nao_dependem_do_ruido() {
    let receita = |m: [f64; 3]| {
        propor(&Forma::Caixa(Caixa {
            centro_m: [0.0; 3],
            eixos: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            medidas_m: m,
        }))
    };
    for r in [-1e-9, 0.0, 1e-9] {
        // dv = 2·dh1, com dh1 < 5·dh2: pilar
        assert_eq!(
            receita([1.0, 0.3, 2.0 + r]),
            Some(ReceitaProposta::Pilar),
            "{r}"
        );
        // dh1 = 5·dh2: já é parede
        assert_eq!(
            receita([1.0 + r, 0.2, 2.8]),
            Some(ReceitaProposta::Parede),
            "{r}"
        );
    }
}

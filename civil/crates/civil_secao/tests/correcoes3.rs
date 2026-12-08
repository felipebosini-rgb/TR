//! Testes da terceira rodada de correções (revisão 3: achado E e mutantes N5 e N11), com o
//! resultado esperado refeito à mão no comentário de cada teste.
//!
//! Convenção: fundo na cota 0, b = 4 (meia largura 2), faixa de 200 m, seção simétrica
//! (área total = 2 × lado direito). k = 0,5·√2 é o deslocamento horizontal de uma paralela a
//! 45° com espessura 0,5. Áreas em m².

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use civil_base::{Material, Ponto2, Talude, TipoTalude};
use civil_secao::{
    Bermas, FAIXA_PADRAO, ParametrosLado, PerfilTransversal, Revestimento, SecaoCalculada,
    SecaoTipoCanal,
};

const TOL: f64 = 1e-6;

fn p(x: f64, y: f64) -> Ponto2 {
    Ponto2::novo(x, y)
}

fn solo(h: f64) -> ParametrosLado {
    ParametrosLado {
        talude_rocha: Talude::novo(0.5, TipoTalude::Corte, Material::Rocha).unwrap(),
        bermas_rocha: Bermas::NENHUMA,
        largura_transicao: 0.0,
        talude_solo: Talude::novo(h, TipoTalude::Corte, Material::Solo).unwrap(),
        bermas_solo: Bermas::NENHUMA,
        talude_aterro: Talude::novo(2.0, TipoTalude::Aterro, Material::Solo).unwrap(),
    }
}

fn secao_rev(ef: f64, et: f64, h: f64) -> SecaoTipoCanal {
    let r = Revestimento {
        espessura_fundo: ef,
        espessura_taludes: et,
        altura: h,
        material: "concreto".into(),
    };
    SecaoTipoCanal::nova(4.0, solo(1.0), solo(1.0), Some(r), FAIXA_PADRAO).unwrap()
}

/// Espelha uma polilinha dada só do lado direito (x ≥ 0), em ordem crescente de x.
fn simetrico(direita: &[(f64, f64)]) -> Vec<Ponto2> {
    let mut v: Vec<Ponto2> = direita
        .iter()
        .rev()
        .filter(|q| q.0 > 0.0)
        .map(|&(x, y)| p(-x, y))
        .collect();
    v.extend(direita.iter().map(|&(x, y)| p(x, y)));
    v
}

fn montar(s: &SecaoTipoCanal, t: Vec<Ponto2>) -> SecaoCalculada {
    s.montar(&PerfilTransversal::novo(t, vec![]).unwrap(), 0.0)
        .unwrap()
}

fn perto(a: f64, b: f64) {
    assert!((a - b).abs() <= TOL, "esperado {b}, obtido {a}");
}

fn tem(e: &[Ponto2], x: f64, y: f64) -> bool {
    e.iter()
        .any(|q| (q.x - x).abs() <= TOL && (q.y - y).abs() <= TOL)
}

fn lado_direito_de_e(s: &SecaoCalculada) -> Vec<Ponto2> {
    s.escavacao()
        .iter()
        .filter(|q| q.x >= 0.0)
        .copied()
        .collect()
}

// ---------------------------------------------------------------------------------------
// E. Lombada de T entre dois cruzamentos do mesmo segmento: E = mín(caminho, T)
// ---------------------------------------------------------------------------------------

#[test]
fn lombada_de_t_na_volta_h_q() {
    // Prova 1 da revisão 3. b = 4, 1:1, ef = et = 0,5, altura revestida 3. T = 3,2 até 5,2;
    // 2,9 / 3,3 / 2,9 em 5,3 / 5,4 / 5,5; sobe a 4 em 5,8 e segue plano.
    // Face (direita): borda (2; 0) sobe 1:1 até o pé (5,2; 3,2); Q = (5; 3). Paralela do
    // talude: x = y + 2 + k; com o fundo y = −0,5 dá C1 = (1,5 + k; −0,5) = (2,2071; −0,5),
    // além da borda (E começa em (2; −0,5)). H = (5 + k; 3) = (5,7071; 3). A paralela fica
    // abaixo de T até H (em 5,5: 2,7929 < 2,9; em H: T = 2,9 + 0,2071·11/3 = 3,6595 > 3).
    // Volta H→Q em y = 3; T cruza y = 3 em 5,2 + 0,2/3 = 5,2666667 (desce), 5,325 (sobe),
    // 5,475 (desce) e 5,5 + 0,1·3/11 = 5,5272727 (sobe). E = mín(caminho, T): y = 3 de H a
    // 5,5273; T pelo vale (5,5; 2,9) até 5,475; y = 3 de 5,475 a 5,325 (SOB a lombada,
    // não por cima de (5,4; 3,3)); T pelo vale (5,3; 2,9) até 5,2667; y = 3 até Q.
    // Revestimento por lado:
    //   fundo [0; 2] × 0,5 = 1;
    //   faixa do talude entre a face e a paralela: y ∈ [0; 3] largura k → 3k = 2,1213203;
    //     y ∈ [−0,5; 0] largura de 2k − 1 (0,2071) a k: 0,5·(2k − 0,5)·0,5 = 0,2285534;
    //   menos os vales de T abaixo de y = 3 (fora de E): 0,5·0,0583333·0,1 = 0,0029167 e
    //     0,5·0,0522727·0,1 = 0,0026136 → 0,0055303.
    //   → 3,3443434 por lado; total 6,6886869 (crate antes: 6,733687, com 2 × 0,0225 da
    //   lombada 0,5·0,15·0,3 sobre y = 3).
    // Corte por lado = vazio sob T acima da face: [0; 2] 3,2·2 = 6,4; [2; 5,2] 0,5·3,2² =
    //   5,12 → 11,52; mais o revestimento → 14,8643434; total 29,7286869. Aterro 0.
    let k = 0.5 * 2.0_f64.sqrt();
    let s = montar(
        &secao_rev(0.5, 0.5, 3.0),
        simetrico(&[
            (0.0, 3.2),
            (5.2, 3.2),
            (5.3, 2.9),
            (5.4, 3.3),
            (5.5, 2.9),
            (5.8, 4.0),
            (300.0, 4.0),
        ]),
    );
    let vales = 0.5 * (5.325 - (5.2 + 0.2 / 3.0)) * 0.1 + 0.5 * (5.5 + 0.3 / 11.0 - 5.475) * 0.1;
    let lado_rev = 1.0 + 3.0 * k + 0.5 * (2.0 * k - 0.5) * 0.5 - vales;
    assert!((lado_rev - 3.344_343_4).abs() <= 1e-6);
    let a = s.areas();
    perto(a.revestimento, 2.0 * lado_rev);
    perto(a.corte_total, 2.0 * (11.52 + lado_rev));
    perto(a.aterro, 0.0);
    let e = lado_direito_de_e(&s);
    assert!(!tem(&e, 5.4, 3.3), "E não passa por cima da lombada: {e:?}");
    assert!(
        tem(&e, 5.325, 3.0) && tem(&e, 5.475, 3.0),
        "E segue y = 3 sob a lombada: {e:?}"
    );
    assert!(
        tem(&e, 5.3, 2.9) && tem(&e, 5.5, 2.9),
        "E segue T pelos vales: {e:?}"
    );
}

/// b = 4, fundo sem revestimento (ef = 0), talude 1:1 revestido 0,5 até `h`.
/// T = 0,3 até |x| = 2,3, desce em reta até −0,05 em 2,5 e segue plano (sonda A da
/// revisão 2), com os vértices `extra` acrescentados depois de 2,5.
fn sonda_a(h: f64, extra: &[(f64, f64)]) -> SecaoCalculada {
    let mut t = vec![(0.0, 0.3), (2.3, 0.3), (2.5, -0.05)];
    t.extend_from_slice(extra);
    t.push((300.0, -0.05));
    montar(&secao_rev(0.0, 0.5, h), simetrico(&t))
}

#[test]
fn lombada_de_t_no_fundo_alem_da_borda() {
    // Prova 2 da revisão 3: sonda A (altura revestida 10, acima de tudo) com lombada de T
    // −0,05 / 0,2 / −0,05 em 2,55 / 2,6 / 2,65.
    // Face: (2; 0) até o pé (2,3; 0,3). C1 = (2 + k; 0) = (2,7071; 0), além da borda: o
    // caminho é o fundo y = 0 de (2; 0) a C1 e a paralela 1:1 dali para cima. T cruza y = 0
    // em 2,3 + 0,3/1,75 = 2,4714286 (desce), em 2,55 + 0,05/5 = 2,56 (sobe a lombada) e em
    // 2,64 (desce); depois fica em −0,05, abaixo de todo o caminho.
    // E = mín(caminho, T): y = 0 até 2,4714; T por (2,5; −0,05) e (2,55; −0,05) até 2,56;
    // y = 0 de 2,56 a 2,64 (sob a lombada); daí em diante E seguiria T até o fim: E acaba em
    // (2,64; 0) (antes: acabava no primeiro contato, 2,4714, e o bolsão sob a lombada se
    // perdia).
    // Revestimento por lado: triângulo (2; 0), (2,3; 0,3), (2,4714; 0) = 0,5·0,4714286·0,3
    //   = 0,0707143, mais o bolsão entre y = 0 e a lombada: 0,5·0,08·0,2 = 0,008
    //   → 0,0787143; total 0,1574286 (crate antes: 0,1414286).
    // Corte por lado = 0,645 (vazio sobre a face: 0,3·2 + 0,5·0,3²) + 0,0787143
    //   → total 1,4474286. Aterro 0.
    let s = sonda_a(10.0, &[(2.55, -0.05), (2.6, 0.2), (2.65, -0.05)]);
    let lado_rev = 0.5 * (0.3 / 1.75 + 0.3) * 0.3 + 0.008;
    let a = s.areas();
    perto(a.revestimento, 2.0 * lado_rev);
    perto(a.revestimento, 0.157_428_571_4);
    perto(a.corte_total, 2.0 * (0.645 + lado_rev));
    perto(a.aterro, 0.0);
    let e = lado_direito_de_e(&s);
    assert!(tem(&e, 2.56, 0.0), "E volta ao caminho em 2,56: {e:?}");
    let u = *e.last().unwrap();
    assert!(
        (u.x - 2.64).abs() <= TOL && u.y.abs() <= TOL,
        "E acaba em (2,64; 0): {e:?}"
    );
}

// ---------------------------------------------------------------------------------------
// N5. Ramo com Q (altura revestida alcançada) com o canto C1 além da borda e T descendo
// ---------------------------------------------------------------------------------------

#[test]
fn ramo_com_q_e_canto_alem_da_borda_com_t_descendo() {
    // Sonda A com altura revestida 0,2. Face: (2; 0) até o pé (2,3; 0,3); Q = (2,2; 0,2).
    // C1 = (2,7071; 0) além da borda: o caminho começa na vertical da borda, (2; 0), segue o
    // fundo até C1, sobe pela paralela até H = (2,2 + k; 0,2) = (2,9071; 0,2) e volta a Q
    // em y = 0,2. T (0,3 − 1,75·(x − 2,3) entre 2,3 e 2,5): cruza y = 0 em 2,4714286 e
    // y = 0,2 em 2,3 + 0,1/1,75 = 2,3571429; de 2,4714 até H e de volta até 2,3571, T fica
    // abaixo do caminho. E: (2; 0), (2,4714286; 0), por T até (2,3571429; 0,2) (sem ida e
    // volta), (2,2; 0,2) = Q, face até o pé.
    // Revestimento por lado = trapézio (2; 0), (2,4714; 0), (2,3571; 0,2), (2,2; 0,2)
    //   = 0,5·(0,4714286 + 0,1571429)·0,2 = 0,0628571; total 0,1257143.
    // Corte por lado = 0,645 + 0,0628571 → total 1,4157143. Aterro 0.
    let s = sonda_a(0.2, &[]);
    let (x0, x2) = (2.3 + 0.3 / 1.75, 2.3 + 0.1 / 1.75);
    let lado_rev = 0.5 * ((x0 - 2.0) + (x2 - 2.2)) * 0.2;
    let a = s.areas();
    perto(a.revestimento, 2.0 * lado_rev);
    perto(a.revestimento, 0.125_714_285_7);
    perto(a.corte_total, 2.0 * (0.645 + lado_rev));
    perto(a.aterro, 0.0);
    let e = lado_direito_de_e(&s);
    assert!(
        tem(&e, 2.0, 0.0) && tem(&e, x0, 0.0) && tem(&e, x2, 0.2) && tem(&e, 2.2, 0.2),
        "E: {e:?}"
    );
}

// ---------------------------------------------------------------------------------------
// N11. Canto C1 pouco além da borda (menos de 0,05 m)
// ---------------------------------------------------------------------------------------

#[test]
fn canto_do_fundo_pouco_alem_da_borda() {
    // ef = et = 0,1, 1:1. Paralela do talude: x = y + 2 + 0,1·√2; no fundo y = −0,1:
    // C1 = (2 − 0,1 + 0,1414214; −0,1) = (2,0414214; −0,1), só 0,0414 além da borda.
    // T = 0,02 até 2,02 (o pé é (2,02; 0,02)), desce a −0,5 em 2,03 (inclinação −52) e
    // segue plano. T cruza y = −0,1 em 2,02 + 0,12/52 = 2,0223077, antes de C1; depois fica
    // abaixo de todo o caminho (altura revestida 10). E (direita): (2; −0,1) até
    // (2,0223077; −0,1) e acaba.
    // Revestimento por lado: fundo [0; 2] 0,1·2 = 0,2; [2; 2,02] entre −0,1 e a face:
    //   0,1·0,02 + 0,5·0,02² = 0,0022; [2,02; 2,0223077] entre −0,1 e T: triângulo
    //   0,5·0,0023077·0,12 = 0,0001385 → 0,2023385; total 0,4046769.
    // Corte por lado: vazio sobre a face [0; 2] 0,02·2 = 0,04 e [2; 2,02] 0,5·0,02² =
    //   0,0002 → 0,0402; mais o revestimento → 0,2425385; total 0,4850769. Aterro 0.
    let s = montar(
        &secao_rev(0.1, 0.1, 10.0),
        simetrico(&[(0.0, 0.02), (2.02, 0.02), (2.03, -0.5), (300.0, -0.5)]),
    );
    let xc = 2.02 + 0.12 / 52.0;
    let lado_rev = 0.2 + 0.0022 + 0.5 * (xc - 2.02) * 0.12;
    let a = s.areas();
    perto(a.revestimento, 2.0 * lado_rev);
    perto(a.corte_total, 2.0 * (0.0402 + lado_rev));
    perto(a.aterro, 0.0);
    let e = lado_direito_de_e(&s);
    assert!(tem(&e, 2.0, -0.1), "E começa na vertical da borda: {e:?}");
    let u = *e.last().unwrap();
    assert!(
        (u.x - xc).abs() <= TOL && (u.y + 0.1).abs() <= TOL,
        "E acaba em T: {e:?}"
    );
}

// ---------------------------------------------------------------------------------------
// Divergência de 1,1e-5 em aterro (revisão 3): degrau de E menor que a tolerância
// ---------------------------------------------------------------------------------------

#[test]
fn degrau_de_e_menor_que_a_tolerancia_em_aterro() {
    // Aterro 1:1 dos dois lados: zf = 0, T = −1 plano. et = 0,5 → k = 0,5·√2/2 = 0,3535534
    // (deslocamento da paralela do talude em x e em y). ef = k − 0,00005: a paralela do
    // talude começa em B' = (2 − k; −k), 0,00005 ABAIXO da paralela do fundo (menos que a
    // tolerância de comprimento, 0,0001). E (direita): fundo y = −ef até x = 2 − k, degrau
    // vertical de 0,00005 até B', paralela até T em x = 2 − k + (1 − k) = 2,2928932; segue T.
    // Revestimento por lado (face menos E):
    //   [0; 2 − k] ef·(2 − k) = 0,5820376;
    //   [2 − k; 2] entre y = 0 e a paralela (−k a −2k): k·1,5k = 1,5k² = 0,1875;
    //   [2; 2 + 1 − 2k] face e paralela a 2k na vertical: (1 − 2k)·2k = 0,2071068;
    //   [2,2929; 3] entre a face e T: 0,5·(2k)² = 2k² = 0,25
    //   → 1,2266444 por lado; total 2,4532888. Antes, o degrau (ponto a 0,00005 do canto
    //   do fundo) era tirado como coincidente e E ia reto do canto do fundo à paralela:
    //   faltava 0,5·0,00005·(1 − k) = 1,6e-5 por lado.
    // Corte 0 (E acima de T). Aterro por lado = face acima de T (2·1 + 0,5) − revestimento
    //   = 1,2733556; total 2,5467112.
    let k = 0.25 * 2.0_f64.sqrt();
    let ef = k - 0.000_05;
    let r = Revestimento {
        espessura_fundo: ef,
        espessura_taludes: 0.5,
        altura: 10.0,
        material: "concreto".into(),
    };
    let s = SecaoTipoCanal::nova(4.0, aterro_1(), aterro_1(), Some(r), FAIXA_PADRAO).unwrap();
    let m = montar(&s, simetrico(&[(0.0, -1.0), (300.0, -1.0)]));
    let lado_rev = ef * (2.0 - k) + 1.5 * k * k + (1.0 - 2.0 * k) * 2.0 * k + 2.0 * k * k;
    let a = m.areas();
    perto(a.revestimento, 2.0 * lado_rev);
    perto(a.corte_total, 0.0);
    perto(a.aterro, 2.0 * (2.5 - lado_rev));
    let e = lado_direito_de_e(&m);
    assert!(
        tem(&e, 2.0 - k, -ef) && tem(&e, 2.0 - k, -k),
        "E tem o degrau: {e:?}"
    );
}

fn aterro_1() -> ParametrosLado {
    ParametrosLado {
        talude_aterro: Talude::novo(1.0, TipoTalude::Aterro, Material::Solo).unwrap(),
        ..solo(1.0)
    }
}

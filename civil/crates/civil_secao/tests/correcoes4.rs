//! Testes da quarta rodada de correções (revisão 4: achados F e G e mutante M7), com o
//! resultado esperado refeito à mão no comentário de cada teste.
//!
//! Regras do diretor (ver `docs/civil_secao.md`): (i) sob a face acabada do fundo
//! (afastamento ≤ meia largura) o caminho de E nunca é recortado por T — o revestimento é
//! integral, T só separa corte de aterro abaixo de E; (ii) quando a face não alcança a
//! altura revestida, E termina no primeiro encontro com T da última paralela prolongada,
//! procurado só a partir da vertical da borda para fora (a regra (i) prevalece sob o fundo).
//! G: E do lado em corte começa no eixo, em (0; zf − ef).
//!
//! Talude 2,5:1: direção d = (2,5; 1)/√7,25 = (0,9284767; 0,3713907). Paralela com
//! espessura 0,15: deslocamento (0,15·0,3713907; −0,15·0,9284767) = (0,0557086; −0,1392715).
//! Áreas em m².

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

fn lado(corte: f64, aterro: Option<f64>) -> ParametrosLado {
    ParametrosLado {
        talude_rocha: Talude::novo(0.5, TipoTalude::Corte, Material::Rocha).unwrap(),
        bermas_rocha: Bermas::NENHUMA,
        largura_transicao: 0.0,
        talude_solo: Talude::novo(corte, TipoTalude::Corte, Material::Solo).unwrap(),
        bermas_solo: Bermas::NENHUMA,
        talude_aterro: Talude::novo(aterro.unwrap_or(2.0), TipoTalude::Aterro, Material::Solo)
            .unwrap(),
    }
}

fn rev(ef: f64, et: f64, h: f64) -> Option<Revestimento> {
    Some(Revestimento {
        espessura_fundo: ef,
        espessura_taludes: et,
        altura: h,
        material: "concreto".into(),
    })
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

fn montar(s: &SecaoTipoCanal, t: Vec<Ponto2>, zf: f64) -> SecaoCalculada {
    s.montar(&PerfilTransversal::novo(t, vec![]).unwrap(), zf)
        .unwrap()
}

fn perto(a: f64, b: f64) {
    assert!((a - b).abs() <= TOL, "esperado {b}, obtido {a}");
}

fn tem(e: &[Ponto2], x: f64, y: f64) -> bool {
    e.iter()
        .any(|q| (q.x - x).abs() <= TOL && (q.y - y).abs() <= TOL)
}

/// b = 6, 2,5:1 nos dois lados, ef = 0,7, et = 0,15, fundo em 0.
fn secao_f(h: f64) -> SecaoTipoCanal {
    SecaoTipoCanal::nova(
        6.0,
        lado(2.5, None),
        lado(2.5, None),
        rev(0.7, 0.15, h),
        FAIXA_PADRAO,
    )
    .unwrap()
}

// ---------------------------------------------------------------------------------------
// F. Regra (i) prevalece sob o fundo
// ---------------------------------------------------------------------------------------

#[test]
fn vale_de_t_sob_c1_nao_recorta_e_e_o_encontro_e_alem_da_borda() {
    // Mínimo 1 da revisão 4 (também o M7: C1 acima de T). T = 0,5 com um vale de 0,2 m
    // (0,5 em 1,55; −0,9 em 1,65; 0,5 em 1,75); altura revestida 10 (a face, que sobe de
    // (3; 0) a 0,4/m e encontra T em (4,25; 0,5), não a alcança).
    // Paralela do talude: y = 0,4·(x − 3,0557086) − 0,1392715. Com o fundo y = −0,7 dá
    // C1 = (3,0557086 − 0,5607285/0,4; −0,7) = (1,6538874; −0,7), sob o fundo e ACIMA de T
    // (T em 1,6538874 = −0,9 + 14·0,0038874 = −0,8456). Regra (i): até a borda E não é
    // recortada; na vertical da borda a paralela está em 0,4·(−0,0557086) − 0,1392715 =
    // −0,1615549 (abaixo de T = 0,5); o primeiro encontro dali para fora é com T = 0,5 em
    // X = 3,0557086 + 0,6392715/0,4 = 4,6538874. E (lado) = (0; −0,7), C1, (3; −0,1615549), X.
    // Revestimento por lado: laço (0;0), (0;−0,7), C1, X, (4,25;0,5), (3;0) (fórmula do
    //   laço) = 1,9721648 → total 3,9443297. Conferência por partes: retângulo até C1
    //   0,7·1,6538874 = 1,1577212; de C1 à borda, entre y = 0 e a paralela, trapézio
    //   ½·(0,7 + 0,1615549)·1,3461126 = 0,5798750; além da borda, laço da faixa (3;0),
    //   (3;−0,1615549), X, (4,25;0,5) = 0,2345687; soma 1,9721649.
    // Aterro por lado: o vale abaixo de E. Flanco esquerdo T = 0,5 − 14(x − 1,55) cruza
    //   −0,7 em 1,6357143; o direito, T = −0,9 + 14(x − 1,65), cruza a paralela
    //   y = −0,7 + 0,4(x − 1,6538874) em 13,6x = 23,3 − 0,4·1,6538874 = 22,6384451,
    //   x = 1,6645915 (y = −0,6957183). Laço (1,6357143; −0,7), (1,65; −0,9), (1,6645915; −0,6957183),
    //   (1,6538874; −0,7): 0,0028794 → total 0,0057588 (crate antes: 0,0042005).
    // Corte por lado = ∫(T − E) + aterro: ∫T de 0 a X = 0,5·4,6538874 − 0,14 (vale
    //   ½·0,2·1,4) = 2,1869437; ∫E = −0,7·1,6538874 − 0,1·3 = −1,4577212 → 3,6446648;
    //   + 0,0028794 = 3,6475442 → total 7,2950885 (crate antes: corte 3,8228571,
    //   revestimento 0,4736566, menos que o retângulo do fundo até C1, 2,316).
    let s = montar(
        &secao_f(10.0),
        simetrico(&[
            (0.0, 0.5),
            (1.55, 0.5),
            (1.65, -0.9),
            (1.75, 0.5),
            (300.0, 0.5),
        ]),
        0.0,
    );
    let a = s.areas();
    perto(a.revestimento, 3.944_329_7);
    perto(a.aterro, 0.005_758_8);
    perto(a.corte_total, 7.295_088_5);
    let e = s.escavacao();
    for (x, y) in [(1.653_887_4, -0.7), (3.0, -0.161_554_9), (4.653_887_4, 0.5)] {
        assert!(tem(e, x, y), "falta ({x}; {y}) em E: {e:?}");
        assert!(tem(e, -x, y), "falta ({}; {y}) em E: {e:?}", -x);
    }
    // M7: o último ponto de E (cada lado) é o encontro X, não o ponto sobre T sob C1
    let (u0, u1) = (e[0], e[e.len() - 1]);
    perto(u0.x, -4.653_887_4);
    perto(u0.y, 0.5);
    perto(u1.x, 4.653_887_4);
    perto(u1.y, 0.5);
    // sob o fundo, E nunca desce abaixo da paralela do fundo
    assert!(e.iter().all(|q| q.x.abs() > 3.0 || q.y >= -0.7 - TOL));
}

#[test]
fn vale_de_t_entre_c1_e_a_borda_no_ramo_com_q() {
    // Mínimo 2 da revisão 4. Mesmo canal, altura revestida 0,3 (Q = (3,75; 0,3) na face);
    // T = 0,5 com um vale entre C1 (1,6538874) e a borda: 0,5 em 2,1; −0,9 em 2,2; 0,5 em
    // 2,3. H = paralela em y = 0,3: x = 3,0557086 + 0,4392715/0,4 = 4,1538874.
    // Regra (i): a paralela entre C1 e a borda não é recortada pelo vale.
    // E (lado) = (0; −0,7), C1, (3; −0,1615549), H, Q, face até (4,25; 0,5).
    // Revestimento por lado: laço (0;0), (0;−0,7), C1, H, Q, (3;0) = 1,8913874 → total
    //   3,7827747 (crate antes: 3,8078089, E descia pelo vale).
    // Aterro por lado: vale abaixo da paralela y = −0,7 + 0,4(x − 1,6538874). Flanco
    //   esquerdo 0,5 − 14(x − 2,1): 14,4x = 30,6 + 0,4·1,6538874 → x = 2,1709413
    //   (y = −0,4931784); direito −0,9 + 14(x − 2,2): x = (31 − 0,4·1,6538874)/13,6 =
    //   2,2307680 (y = −0,4692477). Triângulo com o fundo do vale (2,2; −0,9): ½·|…| =
    //   0,0125171 → total 0,0250342 (crate antes: 0).
    // Corte por lado: laço (0;−0,7), C1, H, Q, (4,25;0,5), (0;0,5) = 3,7038874, menos o
    //   vale acima de E (0,14 − 0,0125171) = 3,5764045 → total 7,1528089.
    let s = montar(
        &secao_f(0.3),
        simetrico(&[
            (0.0, 0.5),
            (2.1, 0.5),
            (2.2, -0.9),
            (2.3, 0.5),
            (300.0, 0.5),
        ]),
        0.0,
    );
    let a = s.areas();
    perto(a.revestimento, 3.782_774_7);
    perto(a.aterro, 0.025_034_2);
    perto(a.corte_total, 7.152_808_9);
    let e = s.escavacao();
    assert!(tem(e, 3.0, -0.161_554_9));
    assert!(tem(e, 4.153_887_4, 0.3));
    assert!(tem(e, 3.75, 0.3));
    assert!(e.iter().all(|q| q.x.abs() > 3.0 || q.y >= -0.7 - TOL));
}

#[test]
fn c1_alem_da_borda_acima_de_t_e_acaba_no_encontro_da_paralela_do_fundo() {
    // M7, o outro caso de C1 acima de T: C1 além da borda. b = 4, 1:1, ef = et = 0,5,
    // altura revestida 10. C1 = (1,5 + 0,5·√2; −0,5) = (2,2071068; −0,5), além da borda (2).
    // T = 0,5 até 2; desce a −1 em 2,1; plano até 2,5; sobe a 5 em 3. A face (y = x − 2)
    // encontra T (0,5 − 15(x − 2)) em x = 2,03125 (y = 0,03125). Além da borda E é
    // mín(caminho, T): a paralela do fundo, de (2; −0,5), encontra T em 2 + 1/15 =
    // 2,0666667 e daí até C1 está acima de T: E termina ali (primeiro encontro).
    // Revestimento por lado: fundo 2·0,5 = 1 + laço (2;0), (2;−0,5), (2,0666667;−0,5),
    //   (2,03125;0,03125) = ½·|…| = 0,0255208 → 1,0255208; total 2,0510417.
    // Corte por lado: [0;2] 1·2 = 2 + triângulo sob T até o encontro ½·(1/15)·1 = 0,0333333
    //   → total 4,0666667. Aterro 0.
    let s = SecaoTipoCanal::nova(
        4.0,
        lado(1.0, None),
        lado(1.0, None),
        rev(0.5, 0.5, 10.0),
        FAIXA_PADRAO,
    )
    .unwrap();
    let s = montar(
        &s,
        simetrico(&[
            (0.0, 0.5),
            (2.0, 0.5),
            (2.1, -1.0),
            (2.5, -1.0),
            (3.0, 5.0),
            (300.0, 5.0),
        ]),
        0.0,
    );
    let a = s.areas();
    perto(a.revestimento, 2.051_041_7);
    perto(a.corte_total, 4.066_666_7);
    perto(a.aterro, 0.0);
    let e = s.escavacao();
    let (u0, u1) = (e[0], e[e.len() - 1]);
    perto(u0.x, -2.066_666_7);
    perto(u0.y, -0.5);
    perto(u1.x, 2.066_666_7);
    perto(u1.y, -0.5);
}

#[test]
fn caso_356372_alta_frequencia() {
    // Caso da busca de sementes da rodada 3 (solo/solo, T de alta frequência cruzando o
    // fundo e a paralela entre C1 e a borda). Números do oráculo 4 (oraculo4.py, regras (i)
    // e (ii)): corte 3,262820152, aterro 0,002117372, revestimento 3,066459283.
    // Crate antes: 2,9307641 / 0,0021156 / 2,7344049.
    let s = SecaoTipoCanal::nova(
        4.312_502,
        lado(2.392_837e-1, None),
        lado(1.563_275, None),
        rev(
            0.740_729_318_660_268,
            0.157_877_212_677_956_8,
            8.774_415_951_704_723,
        ),
        200.0,
    )
    .unwrap();
    let t = vec![
        p(-4.248_952, -1.230_211e-1),
        p(-3.330_805, -6.092_234e-2),
        p(-2.771_655, -4.999_077e-1),
        p(-2.067_525, 8.485_535e-1),
        p(-1.378_282, 2.112_086e-1),
        p(-1.064_807, -2.407_952e-2),
        p(-3.391_676e-1, -3.349_351e-1),
        p(-1.339_384e-1, 5.394_671e-1),
        p(7.515_461e-1, 1.366_775),
        p(1.650_858, -6.623_242e-2),
        p(2.066_619, 1.025_363),
        p(2.935_268, -2.470_471e-1),
        p(3.931_66, -1.412_468),
        p(4.135_435, -1.858_976),
        p(4.341_263, -4.116_586e-1),
    ];
    let a = montar(&s, t, 4.463_779e-1).areas();
    perto(a.corte_total, 3.262_820_152);
    perto(a.aterro, 0.002_117_372);
    perto(a.revestimento, 3.066_459_283);
}

#[test]
fn caso_197992_alta_frequencia() {
    // Caso da busca de sementes da rodada 3 (aterro à esquerda, solo à direita). Números do
    // oráculo 4: corte 1,467609047, aterro 7,815175433, revestimento 4,603432765.
    // Crate antes: 0,6236482 / 7,8148568 / 3,7597905.
    let s = SecaoTipoCanal::nova(
        6.385_186,
        lado(1.0, Some(1.391_407)),
        lado(2.640_458, None),
        rev(
            0.718_722_493_117_393_3,
            0.139_958_334_426_492_47,
            14.184_356_631_872_47,
        ),
        200.0,
    )
    .unwrap();
    let t = vec![
        p(-7.347_705, 14.178_59),
        p(-7.132_245, 15.056_62),
        p(-6.881_45, 14.487_34),
        p(-6.692_493, 13.616_32),
        p(-6.352_886, 13.098_52),
        p(-5.871_69, 12.538_43),
        p(-5.451_192, 13.349_19),
        p(-5.317_952, 12.697_26),
        p(-5.211_132, 12.615_71),
        p(-4.869_609, 13.601_47),
        p(-4.628_165, 12.907_39),
        p(-4.129_606, 12.299_16),
        p(-3.651_462, 12.474_17),
        p(-3.181_886, 12.230_95),
        p(-2.806_304, 12.134_47),
        p(-2.388_73, 11.849_97),
        p(-2.116_412, 12.550_04),
        p(-1.829_954, 11.999_01),
        p(-1.574_448, 12.246_17),
        p(-1.372_177, 12.346_12),
        p(-1.230_424, 12.181_17),
        p(-8.470_303e-1, 13.037),
        p(-7.048_906e-1, 13.092_38),
        p(-4.152_971e-1, 13.829_15),
        p(-7.509_553e-2, 14.434_53),
        p(3.793_223e-1, 14.592_2),
        p(5.617_169e-1, 14.528_13),
        p(9.966_742e-1, 14.611_04),
        p(1.223_939, 14.766_41),
        p(1.680_555, 14.119_58),
        p(1.969_975, 15.038_69),
        p(2.277_719, 14.714_74),
        p(2.511_231, 14.958_64),
        p(2.950_139, 14.915_29),
        p(3.312_153, 15.631_2),
        p(3.479_945, 15.359_97),
        p(3.643_711, 14.917_5),
        p(3.856_852, 15.031_62),
        p(4.175_725, 15.090_29),
        p(4.448_186, 15.909_06),
        p(4.630_94, 15.736_32),
        p(5.090_361, 16.469_36),
        p(5.344_149, 16.321_08),
        p(5.526_19, 16.225_04),
    ];
    let a = montar(&s, t, 14.910_53).areas();
    perto(a.corte_total, 1.467_609_047);
    perto(a.aterro, 7.815_175_433);
    perto(a.revestimento, 4.603_432_765);
}

// ---------------------------------------------------------------------------------------
// G. E do lado em corte começa no eixo
// ---------------------------------------------------------------------------------------

#[test]
fn e_do_lado_em_corte_comeca_no_eixo() {
    // Mínimo da revisão 4. b = 0,8, ef = 0,2, et = 0,7, altura revestida 5, fundo em 0.
    // Esquerda corte 2,5:1; direita aterro vertical. T = 0,1 até −0,5; desce a −0,5 em 0,5
    // (T = −0,2 − 0,6x); plano depois.
    // Direita (aterro): borda (0,4; 0), T = −0,44 → face vertical até (0,4; −0,44). Faixa
    //   do talude vertical deslocada 0,7 para o eixo: de x = −0,3 a 0,4, fundo em −0,44;
    //   limitada a x ≥ 0, E = (0; −0,44), (0,4; −0,44) (abaixo da paralela do fundo −0,2).
    // Esquerda (corte, coordenada do lado, T = −0,2 + 0,6x até 0,5, depois 0,1): face de
    //   (0,4; 0) a 0,4/m encontra T = 0,1 em 0,65. Paralela: deslocamento
    //   (0,7·0,3713907; −0,7·0,9284767) = (0,2599735; −0,6499337); y = 0,4(x − 0,6599735)
    //   − 0,6499337; C1 em y = −0,2: x = 1,7848077, além da borda; encontro com T = 0,1
    //   em 2,5348077. E = (0; −0,2) [G], (0,4; −0,2), C1, (2,5348077; 0,1).
    // Sem G, E ligava (−0,4; −0,2) a (0; −0,44) por uma reta inclinada: triângulo
    // ½·0,4·0,24 = 0,048 a mais em corte e em revestimento.
    // Revestimento: esquerda laço (0;0), (0;−0,2), C1, (2,5348077;0,1), (0,65;0,1), (0,4;0)
    //   = 0,5954423; direita 0,4·0,44 = 0,176 → 0,7714423 (antes 0,8194423).
    // Corte: esquerda ∫(T − E) de 0 a 2,5348077: ∫T = −0,025 + 0,1·2,0348077 = 0,1784808;
    //   ∫E = −0,2·1,7848077 − 0,05·0,75 = −0,3944615 → 0,5729423; direita
    //   ∫(−0,2 − 0,6x + 0,44) de 0 a 0,4 = 0,096 − 0,048 = 0,048 → 0,6209423 (antes
    //   0,6689423). Aterro 0.
    let s = SecaoTipoCanal::nova(
        0.8,
        lado(2.5, None),
        lado(1.0, Some(0.0)),
        rev(0.2, 0.7, 5.0),
        FAIXA_PADRAO,
    )
    .unwrap();
    let t = vec![p(-300.0, 0.1), p(-0.5, 0.1), p(0.5, -0.5), p(300.0, -0.5)];
    let s = montar(&s, t, 0.0);
    let a = s.areas();
    perto(a.revestimento, 0.771_442_3);
    perto(a.corte_total, 0.620_942_3);
    perto(a.aterro, 0.0);
    let e = s.escavacao();
    let i = e
        .iter()
        .position(|q| q.x.abs() <= 0.0 && (q.y + 0.2).abs() <= TOL)
        .expect("E passa por (0; −0,2)");
    assert!((e[i - 1].x + 0.4).abs() <= TOL && (e[i - 1].y + 0.2).abs() <= TOL);
    assert!(e[i + 1].x.abs() <= 0.0 && (e[i + 1].y + 0.44).abs() <= TOL);
}

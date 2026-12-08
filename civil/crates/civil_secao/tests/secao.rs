//! Testes da seção-tipo do canal com áreas calculadas à mão (no comentário de cada teste).
//!
//! Convenção: fundo na cota 0, terreno em polilinhas de −300 a 300 m, faixa de busca de
//! 200 m. "Meia" área é a do lado direito, do eixo para fora; a total é o dobro quando o
//! perfil é simétrico.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use civil_base::{ErroCivil, Material, Ponto2, Talude, TipoTalude};
use civil_secao::{
    AvisoSecao, Bermas, FAIXA_PADRAO, Lado, ParametrosLado, PerfilTransversal, Regime,
    Revestimento, SecaoCalculada, SecaoTipo, SecaoTipoCanal,
};

const TOL: f64 = 1e-6;

fn p(x: f64, y: f64) -> Ponto2 {
    Ponto2::novo(x, y)
}

fn corte(h: f64, m: Material) -> Talude {
    Talude::novo(h, TipoTalude::Corte, m).unwrap()
}

fn aterro(h: f64) -> Talude {
    Talude::novo(h, TipoTalude::Aterro, Material::Solo).unwrap()
}

/// Lado só em solo, sem bermas, aterro 2H:1V.
fn lado_solo(h: f64) -> ParametrosLado {
    ParametrosLado {
        talude_rocha: corte(0.5, Material::Rocha),
        bermas_rocha: Bermas::NENHUMA,
        largura_transicao: 0.0,
        talude_solo: corte(h, Material::Solo),
        bermas_solo: Bermas::NENHUMA,
        talude_aterro: aterro(2.0),
    }
}

fn secao(b: f64, lado: ParametrosLado, rev: Option<Revestimento>) -> SecaoTipoCanal {
    SecaoTipoCanal::nova(b, lado, lado, rev, FAIXA_PADRAO).unwrap()
}

fn plano(z: f64) -> Vec<Ponto2> {
    vec![p(-300.0, z), p(300.0, z)]
}

fn perfil(t: Vec<Ponto2>, r: Vec<Vec<Ponto2>>) -> PerfilTransversal {
    PerfilTransversal::novo(t, r).unwrap()
}

fn rev(ef: f64, et: f64, h: f64) -> Revestimento {
    Revestimento {
        espessura_fundo: ef,
        espessura_taludes: et,
        altura: h,
        material: "concreto".into(),
    }
}

fn perto(a: f64, b: f64) {
    assert!((a - b).abs() <= TOL, "esperado {b}, obtido {a}");
}

/// Laço direto: E da esquerda para a direita e o terreno de volta (outro caminho de
/// código que o da crate). Dá corte − aterro.
fn laco_direto(s: &SecaoCalculada) -> f64 {
    let e = s.escavacao();
    let t = s.terreno();
    let (e0, e1) = (e[0].x, e[e.len() - 1].x);
    let cota = |x: f64| {
        let i = t.iter().position(|q| q.x >= x).unwrap().max(1);
        let (a, b) = (t[i - 1], t[i]);
        a.y + (x - a.x) / (b.x - a.x) * (b.y - a.y)
    };
    let mut l: Vec<Ponto2> = e.to_vec();
    l.push(p(e1, cota(e1)));
    for q in t.iter().rev() {
        if q.x < e1 && q.x > e0 {
            l.push(*q);
        }
    }
    l.push(p(e0, cota(e0)));
    let n = l.len();
    let mut s2 = 0.0;
    for i in 0..n {
        let (a, b) = (l[i], l[(i + 1) % n]);
        s2 += a.x * b.y - b.x * a.y;
    }
    0.5 * s2
}

fn conferir_laco(s: &SecaoCalculada) {
    let a = s.areas();
    perto(a.corte_total - a.aterro, laco_direto(s));
    perto(a.corte_solo + a.corte_rocha, a.corte_total);
}

#[test]
fn trapezio_simples() {
    // b = 4, talude 1H:1V, terreno plano na cota 5: (4 + 14)/2 · 5 = 45 m².
    let s = secao(4.0, lado_solo(1.0), None)
        .montar(&perfil(plano(5.0), vec![]), 0.0)
        .unwrap();
    let a = s.areas();
    perto(a.corte_total, 45.0);
    perto(a.corte_solo, 45.0);
    perto(a.corte_rocha, 0.0);
    perto(a.aterro, 0.0);
    perto(a.revestimento, 0.0);
    perto(s.offset(Lado::Esquerdo), -7.0);
    perto(s.offset(Lado::Direito), 7.0);
    assert_eq!(s.avisos(), &[AvisoSecao::SemRocha]);
    assert_eq!(s.regime(Lado::Direito), Regime::Solo);
    conferir_laco(&s);
}

#[test]
fn trait_aplicar_igual_a_montar() {
    let sec = secao(4.0, lado_solo(1.0), None);
    let pt = perfil(plano(5.0), vec![]);
    perto(sec.aplicar(&pt, 0.0).unwrap().areas().corte_total, 45.0);
}

#[test]
fn bermas_em_solo() {
    // b = 4, talude 1:1, berma a cada 4 m de altura com 2 m, terreno na cota 10.
    // Lado direito: (2,0)→(6,4) berma →(8,4) →(12,8) berma →(14,8) →(16,10).
    // Meia largura w(z): 2+z em [0,4]; 4+z em [4,8]; 6+z em [8,10].
    // Meia área = (8+8) + (16+24) + (12+18) = 86; total 172 m².
    let mut l = lado_solo(1.0);
    l.bermas_solo = Bermas {
        altura: 4.0,
        largura: 2.0,
    };
    let s = secao(4.0, l, None)
        .montar(&perfil(plano(10.0), vec![]), 0.0)
        .unwrap();
    perto(s.areas().corte_total, 172.0);
    perto(s.offset(Lado::Direito), 16.0);
    assert_eq!(s.face().len(), 2 * 6);
    conferir_laco(&s);
}

fn lado_rocha(h_rocha: f64, bermas: Bermas, transicao: f64, h_solo: f64) -> ParametrosLado {
    ParametrosLado {
        talude_rocha: corte(h_rocha, Material::Rocha),
        bermas_rocha: bermas,
        largura_transicao: transicao,
        talude_solo: corte(h_solo, Material::Solo),
        bermas_solo: Bermas::NENHUMA,
        talude_aterro: aterro(2.0),
    }
}

#[test]
fn bermas_em_rocha() {
    // Rocha na cota 20 (acima do terreno, vale o terreno, cota 10). Talude 0,5H:1V,
    // berma a cada 4 m com 1 m. Lado direito: (2,0)→(4,4)→(5,4)→(7,8)→(8,8)→(9,10).
    // Meia largura: 2+z/2 em [0,4]; 3+z/2 em [4,8]; 4+z/2 em [8,10].
    // Meia área = (8+4) + (12+12) + (8+9) = 53; total 106 m², tudo rocha.
    let l = lado_rocha(
        0.5,
        Bermas {
            altura: 4.0,
            largura: 1.0,
        },
        2.0,
        1.0,
    );
    let s = secao(4.0, l, None)
        .montar(&perfil(plano(10.0), vec![plano(20.0)]), 0.0)
        .unwrap();
    let a = s.areas();
    perto(a.corte_total, 106.0);
    perto(a.corte_rocha, 106.0);
    perto(a.corte_solo, 0.0);
    perto(s.offset(Lado::Direito), 9.0);
    assert_eq!(s.regime(Lado::Direito), Regime::Rocha);
    assert!(s.avisos().is_empty());
    conferir_laco(&s);
}

#[test]
fn transicao_rocha_solo() {
    // Terreno 10, rocha 4. Rocha 0,5H:1V até (4,4); berma de transição de 2 m até (6,4);
    // solo 1:1 até (12,10). Meia largura: 2+z/2 em [0,4] (área 12); 2+z em [4,10]
    // (área 12 + 42 = 54). Meia área 66, total 132 m². Rocha: abaixo de 4 = 2·12 = 24 m²;
    // solo 108 m².
    let l = lado_rocha(0.5, Bermas::NENHUMA, 2.0, 1.0);
    let s = secao(4.0, l, None)
        .montar(&perfil(plano(10.0), vec![plano(4.0)]), 0.0)
        .unwrap();
    let a = s.areas();
    perto(a.corte_total, 132.0);
    perto(a.corte_rocha, 24.0);
    perto(a.corte_solo, 108.0);
    perto(s.offset(Lado::Direito), 12.0);
    let f = s.face();
    // vértices do lado direito: borda, topo da rocha, fim da transição, terreno
    assert_eq!(f.len(), 8);
    perto(f[5].x, 4.0);
    perto(f[5].y, 4.0);
    perto(f[6].x, 6.0);
    conferir_laco(&s);
}

#[test]
fn revestimento_em_trapezio() {
    // b = 4, talude 1:1, terreno 5, revestimento 0,5 m no fundo e nos taludes, altura
    // revestida 3 m. k = 0,5·√2 (deslocamento vertical da paralela a 45°).
    // Lado direito: E = (0;−0,5) → canto (1,5+k; −0,5) → (5+k; 3) → volta horizontal a
    // Q = (5; 3) → face até (7; 5).
    // Meio revestimento = fundo 2·0,5 = 1 + faixa inclinada 3k + trapézio sob o canto
    // ((k − 0,5) + k)/2 · 0,5 = 0,5k − 0,125 → 0,875 + 3,5k. Total 1,75 + 7k = 6,699748 m².
    // Corte total = 45 + revestimento (todo abaixo do terreno) = 51,699748 m².
    let k = 0.5 * 2.0_f64.sqrt();
    let s = secao(4.0, lado_solo(1.0), Some(rev(0.5, 0.5, 3.0)))
        .montar(&perfil(plano(5.0), vec![]), 0.0)
        .unwrap();
    let a = s.areas();
    perto(a.revestimento, 1.75 + 7.0 * k);
    perto(a.corte_total, 45.0 + 1.75 + 7.0 * k);
    perto(a.aterro, 0.0);
    // a reentrância no topo do revestimento
    let e = s.escavacao();
    assert!(
        e.iter()
            .any(|q| (q.x - (5.0 + k)).abs() < TOL && (q.y - 3.0).abs() < TOL)
    );
    conferir_laco(&s);
}

#[test]
fn revestimento_mais_alto_que_o_talude() {
    // Igual ao anterior com altura revestida 10 m (> 5 m do talude): a paralela sobe até o
    // terreno em s = 5 + 2 + k = 7 + k. Meio revestimento = 1 + (0,5k − 0,125) + 5k =
    // 0,875 + 5,5k; total 1,75 + 11k = 9,528175 m². Corte = 45 + 9,528175 m².
    let k = 0.5 * 2.0_f64.sqrt();
    let s = secao(4.0, lado_solo(1.0), Some(rev(0.5, 0.5, 10.0)))
        .montar(&perfil(plano(5.0), vec![]), 0.0)
        .unwrap();
    let a = s.areas();
    perto(a.revestimento, 1.75 + 11.0 * k);
    perto(a.corte_total, 45.0 + 1.75 + 11.0 * k);
    let e = s.escavacao();
    perto(e[e.len() - 1].x, 7.0 + k);
    perto(e[e.len() - 1].y, 5.0);
    conferir_laco(&s);
}

#[test]
fn espessura_zero_desliga_revestimento() {
    let s = secao(4.0, lado_solo(1.0), Some(rev(0.0, 0.0, 3.0)))
        .montar(&perfil(plano(5.0), vec![]), 0.0)
        .unwrap();
    perto(s.areas().revestimento, 0.0);
    perto(s.areas().corte_total, 45.0);
}

#[test]
fn revestimento_em_aterro_e_corta_o_terreno_antes() {
    // Terreno −3, aterro 2H:1V nos dois lados, revestimento 0,5 m, altura 10 m.
    // Face direita: (2,0)→(8,−3). Paralela da face a 0,5 m: z = −(s−2)/2 − c, c = √5/4.
    // Canto com o fundo (z = −0,5): s_c = 3 − 2c. A paralela encontra o terreno ANTES da
    // face: s_X = 8 − 2c (< 8). E termina aí; o revestimento fecha pelo terreno até (8,−3).
    // Meio aterro (E acima de T) = 2,5·s_c + 2,5·(s_X − s_c)/2 = 13,75 − 5c.
    // Material abaixo da face e acima do terreno, meio: 3·2 + 6·3/2 = 15.
    // Meio revestimento = 15 − (13,75 − 5c) = 1,25 + 5c. Totais: aterro 27,5 − 10c =
    // 21,909830; revestimento 2,5 + 10c = 8,090170; corte 0.
    let c = 5.0_f64.sqrt() / 4.0;
    let s = secao(4.0, lado_solo(1.0), Some(rev(0.5, 0.5, 10.0)))
        .montar(&perfil(plano(-3.0), vec![]), 0.0)
        .unwrap();
    let a = s.areas();
    perto(a.aterro, 27.5 - 10.0 * c);
    perto(a.revestimento, 2.5 + 10.0 * c);
    perto(a.corte_total, 0.0);
    let e = s.escavacao();
    perto(e[e.len() - 1].x, 8.0 - 2.0 * c);
    assert!(
        s.avisos()
            .contains(&AvisoSecao::MargemSemContencao(Lado::Direito))
    );
    conferir_laco(&s);
}

#[test]
fn talude_vertical_em_solo() {
    // b = 4, vertical, terreno 5: retângulo 4 · 5 = 20 m².
    let s = secao(4.0, lado_solo(0.0), None)
        .montar(&perfil(plano(5.0), vec![]), 0.0)
        .unwrap();
    perto(s.areas().corte_total, 20.0);
    perto(s.offset(Lado::Direito), 2.0);
    conferir_laco(&s);
}

#[test]
fn talude_vertical_em_rocha_com_transicao() {
    // Rocha 4, terreno 10, rocha e solo verticais, transição de 1 m.
    // Direito: (2,0)→(2,4)→(3,4)→(3,10). Meia área 2·4 + 3·6 = 26; total 52 m².
    // Rocha: 4 · 4 = 16 m²; solo 36 m².
    let l = lado_rocha(0.0, Bermas::NENHUMA, 1.0, 0.0);
    let s = secao(4.0, l, None)
        .montar(&perfil(plano(10.0), vec![plano(4.0)]), 0.0)
        .unwrap();
    let a = s.areas();
    perto(a.corte_total, 52.0);
    perto(a.corte_rocha, 16.0);
    perto(a.corte_solo, 36.0);
    conferir_laco(&s);
}

#[test]
fn talude_vertical_em_aterro() {
    // Terreno −3, aterro vertical: E acima de T é o retângulo 4 · 3 = 12 m².
    let mut l = lado_solo(1.0);
    l.talude_aterro = aterro(0.0);
    let s = secao(4.0, l, None)
        .montar(&perfil(plano(-3.0), vec![]), 0.0)
        .unwrap();
    perto(s.areas().aterro, 12.0);
    perto(s.areas().corte_total, 0.0);
    perto(s.offset(Lado::Direito), 2.0);
    assert_eq!(s.regime(Lado::Direito), Regime::Aterro);
    conferir_laco(&s);
}

#[test]
fn largura_de_fundo_zero() {
    // b = 0, talude 1:1, terreno 5: triângulo 10 · 5 / 2 = 25 m².
    let s = secao(0.0, lado_solo(1.0), None)
        .montar(&perfil(plano(5.0), vec![]), 0.0)
        .unwrap();
    perto(s.areas().corte_total, 25.0);
    conferir_laco(&s);
}

#[test]
fn largura_de_fundo_zero_com_revestimento() {
    // b = 0, 1:1, espessuras iguais 0,5: E é a face deslocada, o "V" a 0,5 m da face.
    // Revestimento até o terreno (altura 10 > 5): faixa de largura horizontal 2k (k =
    // 0,5·√2) em cada lado entre as retas z = |u| e z = |u| − 2k... conferido por
    // diferença: corte com revestimento = triângulo deslocado de altura 5 + 2k e
    // abertura 1:1 → (5 + 2k)²; menos 25 da face = revestimento.
    let k = 0.5 * 2.0_f64.sqrt();
    let s = secao(0.0, lado_solo(1.0), Some(rev(0.5, 0.5, 10.0)))
        .montar(&perfil(plano(5.0), vec![]), 0.0)
        .unwrap();
    let a = s.areas();
    // a paralela de z = |u| a 0,5 m fica em z = |u| − 2k·0,5·√2 = |u| − 2k/... :
    // deslocamento vertical de uma reta a 45° é e·√2 = k·... = 0,7071 = 2k·0,5·√2? Conta
    // direta: e·√2 = 0,5·√2 = k. O fundo deslocado (z = −0,5) corta o V deslocado
    // (z = |u| − k) em |u| = k − 0,5: E = (−(k−0,5); −0,5) a ((k−0,5); −0,5) e retas até
    // z = 5 em |u| = 5 + k. Corte = área entre z = 5 e E:
    // trapézio de −0,5 a 5 com base inferior 2(k − 0,5) e superior 2(5 + k):
    // (2(k−0,5) + 2(5+k))/2 · 5,5 = (2k + 4,5) · 5,5.
    let corte_esperado = (2.0 * k + 4.5) * 5.5;
    perto(a.corte_total, corte_esperado);
    perto(a.revestimento, corte_esperado - 25.0);
    conferir_laco(&s);
}

#[test]
fn regra2_aterro_de_um_lado_so() {
    // Terreno: 5 até u = 0, desce em linha reta até −1 em u = 2, depois −1.
    // Esquerdo em corte (1:1): (−2,0)→(−7,5). Direito em aterro (2H:1V): (2,0)→(4,−1).
    // Corte: ∫ de −7 a −2 de (7+u) = 12,5; de −2 a 0: 10; de 0 a 5/3 de (5−3u) = 25/6.
    // Total 80/3. Aterro: de 5/3 a 2 de (3u−5) = 1/6; de 2 a 4 de (1 − (u−2)/2) = 1.
    // Total 7/6.
    let t = vec![p(-300.0, 5.0), p(0.0, 5.0), p(2.0, -1.0), p(300.0, -1.0)];
    let s = secao(4.0, lado_solo(1.0), None)
        .montar(&perfil(t, vec![]), 0.0)
        .unwrap();
    let a = s.areas();
    perto(a.corte_total, 80.0 / 3.0);
    perto(a.aterro, 7.0 / 6.0);
    perto(s.offset(Lado::Direito), 4.0);
    perto(s.offset(Lado::Esquerdo), -7.0);
    assert!(
        s.avisos()
            .contains(&AvisoSecao::MargemSemContencao(Lado::Direito))
    );
    assert!(
        !s.avisos()
            .contains(&AvisoSecao::MargemSemContencao(Lado::Esquerdo))
    );
    assert_eq!(s.regime(Lado::Esquerdo), Regime::Solo);
    assert_eq!(s.regime(Lado::Direito), Regime::Aterro);
    conferir_laco(&s);
}

#[test]
fn regra3_rocha_aflorante() {
    // Rocha 15 acima do terreno 6: R = T. b = 2, rocha 0,25H:1V: (1,0)→(2,5;6).
    // Meia área ∫0^6 (1 + z/4) = 6 + 4,5 = 10,5; total 21 m², tudo rocha.
    let l = lado_rocha(0.25, Bermas::NENHUMA, 3.0, 1.0);
    let s = secao(2.0, l, None)
        .montar(&perfil(plano(6.0), vec![plano(15.0)]), 0.0)
        .unwrap();
    let a = s.areas();
    perto(a.corte_total, 21.0);
    perto(a.corte_rocha, 21.0);
    perto(s.offset(Lado::Direito), 2.5);
    assert_eq!(s.face().len(), 4);
    conferir_laco(&s);
}

#[test]
fn regra4_borda_sobre_a_rocha_sem_berma_no_fundo() {
    // Rocha a 5e-5 m acima do fundo (dentro da tolerância): regime de solo desde a borda,
    // sem berma de transição no fundo. Mesmo trapézio de 45 m²; rocha desprezível
    // (≤ 4·5e-5 + cunhas).
    let l = lado_rocha(0.5, Bermas::NENHUMA, 3.0, 1.0);
    let s = secao(4.0, l, None)
        .montar(&perfil(plano(5.0), vec![plano(5e-5)]), 0.0)
        .unwrap();
    perto(s.areas().corte_total, 45.0);
    assert!(s.areas().corte_rocha < 3e-4);
    assert_eq!(s.regime(Lado::Direito), Regime::Solo);
    assert_eq!(s.face().len(), 4);
    conferir_laco(&s);
}

#[test]
fn regra5_berma_que_termina_no_terreno() {
    // Terreno 3 até |u| = 5, desce a 1,5 em |u| = 6. Solo 1:1, berma a cada 2 m com 4 m.
    // Direito: (2,0)→(4,2), berma sai no ar: T = 2 em s = 5 + 2/3 → termina aí.
    // Meia área: 3·2 = 6; ∫0^2 (3 − v) = 4; 1·1 = 1; triângulo ½·(2/3)·1 = 1/3.
    // Meia 34/3, total 68/3.
    let t = vec![
        p(-300.0, 1.5),
        p(-6.0, 1.5),
        p(-5.0, 3.0),
        p(5.0, 3.0),
        p(6.0, 1.5),
        p(300.0, 1.5),
    ];
    let mut l = lado_solo(1.0);
    l.bermas_solo = Bermas {
        altura: 2.0,
        largura: 4.0,
    };
    let s = secao(4.0, l, None).montar(&perfil(t, vec![]), 0.0).unwrap();
    perto(s.areas().corte_total, 68.0 / 3.0);
    perto(s.offset(Lado::Direito), 5.0 + 2.0 / 3.0);
    conferir_laco(&s);
}

#[test]
fn regra6_rocha_que_reaparece() {
    // Terreno 10. Rocha −1 até |u| = 3, sobe a 8 em |u| = 6, depois 8. Borda acima da
    // rocha: regime de solo (1:1) desde a borda; a rocha passa acima do talude → aviso.
    // Corte = (4 + 24)/2 · 10 = 140. Rocha acima de E, meio: ∫4^6 (2s − 8) = 4 e
    // ∫6^10 (10 − s) = 8 → 12; total 24. Solo 116.
    let r = vec![
        p(-300.0, 8.0),
        p(-6.0, 8.0),
        p(-3.0, -1.0),
        p(3.0, -1.0),
        p(6.0, 8.0),
        p(300.0, 8.0),
    ];
    let l = lado_rocha(0.5, Bermas::NENHUMA, 1.0, 1.0);
    let s = secao(4.0, l, None)
        .montar(&perfil(plano(10.0), vec![r]), 0.0)
        .unwrap();
    let a = s.areas();
    perto(a.corte_total, 140.0);
    perto(a.corte_rocha, 24.0);
    perto(a.corte_solo, 116.0);
    assert!(
        s.avisos()
            .contains(&AvisoSecao::RochaAcimaDoTaludeEmSolo(Lado::Direito))
    );
    assert_eq!(s.regime(Lado::Direito), Regime::Solo);
    conferir_laco(&s);
}

#[test]
fn regra7_fim_da_cobertura_da_rocha() {
    // Rocha 6 só em |u| ≤ 3; terreno 10. Rocha 0,5H:1V desde a borda; em s = 3 (z = 2)
    // a cobertura acaba: conta como topo de rocha (sem transição), aviso, solo 1:1 até
    // (11,10). Meia largura: 2 + z/2 em [0,2] (área 5); 1 + z em [2,10] (área 56).
    // Total 122. Rocha (abaixo de 6, |u| ≤ 3): meio 2·6 + ∫0^1 (6 − 2v) = 12 + 5 = 17;
    // total 34.
    let l = lado_rocha(0.5, Bermas::NENHUMA, 0.0, 1.0);
    let s = secao(4.0, l, None)
        .montar(
            &perfil(plano(10.0), vec![vec![p(-3.0, 6.0), p(3.0, 6.0)]]),
            0.0,
        )
        .unwrap();
    let a = s.areas();
    perto(a.corte_total, 122.0);
    perto(a.corte_rocha, 34.0);
    perto(s.offset(Lado::Direito), 11.0);
    assert!(
        s.avisos()
            .contains(&AvisoSecao::FimDaCoberturaDaRocha(Lado::Direito))
    );
    conferir_laco(&s);
}

#[test]
fn regra7_sem_rocha_tudo_solo() {
    let l = lado_rocha(0.5, Bermas::NENHUMA, 1.0, 1.0);
    let s = secao(4.0, l, None)
        .montar(&perfil(plano(5.0), vec![]), 0.0)
        .unwrap();
    perto(s.areas().corte_solo, 45.0);
    assert_eq!(s.avisos(), &[AvisoSecao::SemRocha]);
}

#[test]
fn regra8_talude_que_nao_fecha() {
    // Terreno 5 à esquerda; à direita sobe 2 m por metro (mais íngreme que o talude 1:1):
    // não fecha na faixa de 200 m, só no lado direito.
    let t = vec![p(-300.0, 5.0), p(0.0, 5.0), p(300.0, 605.0)];
    let e = secao(4.0, lado_solo(1.0), None)
        .montar(&perfil(t, vec![]), 0.0)
        .unwrap_err();
    assert_eq!(e.lado, Some(Lado::Direito));
    assert_eq!(e.erro, ErroCivil::TaludeNaoFecha);
    // a trait devolve o mesmo erro, sem o lado
    let t = vec![p(-300.0, 5.0), p(0.0, 5.0), p(300.0, 605.0)];
    let e = secao(4.0, lado_solo(1.0), None)
        .aplicar(&perfil(t, vec![]), 0.0)
        .unwrap_err();
    assert_eq!(e, ErroCivil::TaludeNaoFecha);
}

#[test]
fn terreno_que_acaba_antes_e_erro_explicito() {
    // Terreno só até u = 5, subindo menos que o talude: a face sai do terreno.
    let t = vec![p(-300.0, 5.0), p(0.0, 5.0), p(5.0, 5.0)];
    let e = secao(4.0, lado_solo(10.0), None)
        .montar(&perfil(t, vec![]), 0.0)
        .unwrap_err();
    assert_eq!(e.lado, Some(Lado::Direito));
    assert!(matches!(e.erro, ErroCivil::ForaDoDominio(_)));
}

#[test]
fn revestimento_que_nao_cabe() {
    // b = 0, fundo 1 m e talude 0,1 m: os cantos do fundo deslocado se cruzam no eixo.
    let e = secao(0.0, lado_solo(1.0), Some(rev(1.0, 0.1, 10.0)))
        .montar(&perfil(plano(5.0), vec![]), 0.0)
        .unwrap_err();
    assert_eq!(e.erro, ErroCivil::RevestimentoNaoCabe);
}

#[test]
fn entradas_invalidas_sem_panico() {
    let l = lado_solo(1.0);
    assert!(SecaoTipoCanal::nova(f64::NAN, l, l, None, 200.0).is_err());
    assert!(SecaoTipoCanal::nova(-1.0, l, l, None, 200.0).is_err());
    assert!(SecaoTipoCanal::nova(4.0, l, l, None, 1.0).is_err());
    assert!(SecaoTipoCanal::nova(4.0, l, l, Some(rev(-0.1, 0.0, 1.0)), 200.0).is_err());
    let mut trocado = l;
    trocado.talude_rocha = corte(1.0, Material::Solo);
    assert!(SecaoTipoCanal::nova(4.0, trocado, l, None, 200.0).is_err());
    assert!(PerfilTransversal::novo(vec![p(0.0, 0.0)], vec![]).is_err());
    assert!(PerfilTransversal::novo(vec![p(0.0, 0.0), p(f64::NAN, 1.0)], vec![]).is_err());
    assert!(PerfilTransversal::novo(vec![p(1.0, 0.0), p(0.0, 1.0)], vec![]).is_err());
    let s = secao(4.0, l, None);
    assert!(s.montar(&perfil(plano(5.0), vec![]), f64::NAN).is_err());
    assert!(
        s.montar(&perfil(plano(5.0), vec![]), f64::INFINITY)
            .is_err()
    );
    // terreno que não cobre a borda
    let t = vec![p(-1.0, 5.0), p(1.0, 5.0)];
    assert!(s.montar(&perfil(t, vec![]), 0.0).is_err());
}

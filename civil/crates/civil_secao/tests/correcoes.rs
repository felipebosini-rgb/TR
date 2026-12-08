//! Testes da rodada de correções da revisão 1 (achados 1 a 7, 10 e 11), com o resultado
//! esperado refeito à mão no comentário de cada teste.
//!
//! Convenção igual à de `secao.rs`: fundo na cota 0, b = 4 (meia largura 2), talude de
//! solo 1H:1V, aterro 2H:1V, faixa de 200 m. k = 0,5·√2 é o deslocamento horizontal de
//! uma paralela a 45° com espessura 0,5.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use civil_base::{ErroCivil, Grandeza, Invalida, Material, Ponto2, Talude, TipoTalude};
use civil_secao::{
    AvisoSecao, Bermas, FAIXA_PADRAO, Lado, ParametrosLado, PerfilTransversal, Regime,
    Revestimento, SecaoCalculada, SecaoTipoCanal,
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

fn lado_rocha(h_rocha: f64, transicao: f64, h_solo: f64, bermas_solo: Bermas) -> ParametrosLado {
    ParametrosLado {
        talude_rocha: corte(h_rocha, Material::Rocha),
        bermas_rocha: Bermas::NENHUMA,
        largura_transicao: transicao,
        talude_solo: corte(h_solo, Material::Solo),
        bermas_solo,
        talude_aterro: aterro(2.0),
    }
}

fn secao(b: f64, lado: ParametrosLado, rev: Option<Revestimento>) -> SecaoTipoCanal {
    SecaoTipoCanal::nova(b, lado, lado, rev, FAIXA_PADRAO).unwrap()
}

fn plano(z: f64) -> Vec<Ponto2> {
    vec![p(-300.0, z), p(300.0, z)]
}

/// Espelha uma polilinha dada só do lado direito (x > 0), em ordem crescente de x.
fn simetrico(direita: &[(f64, f64)]) -> Vec<Ponto2> {
    let mut v: Vec<Ponto2> = direita.iter().rev().map(|&(x, y)| p(-x, y)).collect();
    v.extend(direita.iter().map(|&(x, y)| p(x, y)));
    v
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

fn perto_p(q: Ponto2, x: f64, y: f64) {
    assert!(
        (q.x - x).abs() <= TOL && (q.y - y).abs() <= TOL,
        "esperado ({x}, {y}), obtido ({}, {})",
        q.x,
        q.y
    );
}

/// Laço direto (outro caminho de código): E da esquerda para a direita e o terreno de
/// volta. Dá corte − aterro.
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

// ---------------------------------------------------------------- achado 1 (regra 5)

#[test]
fn borda_sobre_terreno_plano_na_cota_do_fundo() {
    // T plano na cota 0 = fundo: a borda está sobre T e é o ponto mais alto do terreno.
    // Regra 5: o lado acaba na borda. Face = (−2,0)–(2,0); nenhuma área.
    let s = secao(4.0, lado_solo(1.0), None)
        .montar(&perfil(plano(0.0), vec![]), 0.0)
        .unwrap();
    let a = s.areas();
    perto(a.corte_total, 0.0);
    perto(a.aterro, 0.0);
    perto(s.offset(Lado::Esquerdo), -2.0);
    perto(s.offset(Lado::Direito), 2.0);
    assert_eq!(s.face().len(), 2);
    assert_eq!(s.regime(Lado::Direito), Regime::Solo);
    conferir_laco(&s);
}

#[test]
fn borda_5e5_acima_do_terreno_esta_dentro_da_folga() {
    // T plano em −5e-5: a borda está 5e-5 acima de T, dentro da folga (1e-4). Não é aterro
    // (regra 2 exige "além da folga"): regime de solo, sem aviso de margem, lado acaba na
    // borda. Aterro = E acima de T = 4 · 5e-5 = 2e-4 m²; corte 0.
    let s = secao(4.0, lado_solo(1.0), None)
        .montar(&perfil(plano(-5e-5), vec![]), 0.0)
        .unwrap();
    let a = s.areas();
    perto(a.aterro, 2e-4);
    perto(a.corte_total, 0.0);
    perto(s.offset(Lado::Direito), 2.0);
    perto(s.offset(Lado::Esquerdo), -2.0);
    assert_eq!(s.regime(Lado::Direito), Regime::Solo);
    assert_eq!(s.regime(Lado::Esquerdo), Regime::Solo);
    assert!(
        !s.avisos()
            .iter()
            .any(|a| matches!(a, AvisoSecao::MargemSemContencao(_)))
    );
    conferir_laco(&s);
}

#[test]
fn borda_no_topo_com_terreno_descendo_para_fora() {
    // T = 0 entre −2 e 2 e desce para fora dos dois lados (até −10 em ±300): a borda é o
    // topo do terreno. O lado acaba na borda; nenhuma área.
    let t = simetrico(&[(2.0, 0.0), (300.0, -10.0)]);
    let s = secao(4.0, lado_solo(1.0), None)
        .montar(&perfil(t, vec![]), 0.0)
        .unwrap();
    perto(s.areas().corte_total, 0.0);
    perto(s.areas().aterro, 0.0);
    perto(s.offset(Lado::Direito), 2.0);
    perto(s.offset(Lado::Esquerdo), -2.0);
    conferir_laco(&s);
}

#[test]
fn borda_sobre_terreno_que_desce_e_depois_sobe() {
    // T = 0 na borda, desce para −10 em |x| = 50 e sobe a 50 em |x| = 300: a borda não é o
    // topo, mas logo para fora T fica abaixo do talude. O encontro é o próprio ponto de
    // partida (borda): offsets ±2, nenhuma área.
    let t = simetrico(&[(2.0, 0.0), (50.0, -10.0), (300.0, 50.0)]);
    let s = secao(4.0, lado_solo(1.0), None)
        .montar(&perfil(t, vec![]), 0.0)
        .unwrap();
    perto(s.offset(Lado::Direito), 2.0);
    perto(s.offset(Lado::Esquerdo), -2.0);
    perto(s.areas().corte_total, 0.0);
    perto(s.areas().aterro, 0.0);
}

#[test]
fn borda_sobre_terreno_que_sobe_pouco_acima_da_folga() {
    // T = 0 até |x| = 2; (3; 1 + δ) com δ = 5e-5; (5; 10); plano 10 até 300. O talude 1:1
    // sai da borda sobre T; em x = 3 está δ abaixo de T (passou para baixo) e só reencontra
    // T no plano 10, em x = 12.
    // Meia área = ∫ (T − E): [2,3]: δ/2; [3,5]: (δ + 7)/2 · 2 = 7 + δ; [5,12]: 7·7/2 = 24,5.
    // Meia = 31,5 + 1,5δ; total 63 + 3δ = 63,00015.
    let d = 5e-5;
    let t = simetrico(&[(2.0, 0.0), (3.0, 1.0 + d), (5.0, 10.0), (300.0, 10.0)]);
    let s = secao(4.0, lado_solo(1.0), None)
        .montar(&perfil(t, vec![]), 0.0)
        .unwrap();
    perto(s.offset(Lado::Direito), 12.0);
    perto(s.offset(Lado::Esquerdo), -12.0);
    perto(s.areas().corte_total, 63.0 + 3.0 * d);
    conferir_laco(&s);
}

// ---------------------------------------------------------------- achado 2

#[test]
fn lado_que_acaba_na_borda_fecha_e_na_vertical() {
    // Fundo na cota do terreno; à esquerda T sobe 50/298 por metro (menos que o talude 1:1),
    // à direita desce 10/298: os dois lados acabam na borda. Revestimento 0,5/0,5, altura 3.
    // Sem talude revestido, E = paralela do fundo e vertical até a borda:
    // E = (−2;0) (−2;−0,5) (0;−0,5) (2;−0,5) (2;0) (cada lado começa no eixo, revisão 4,
    // G). Revestimento = corte = 4 · 0,5 = 2,0 m².
    let t = vec![p(-300.0, 50.0), p(-2.0, 0.0), p(2.0, 0.0), p(300.0, -10.0)];
    let s = secao(4.0, lado_solo(1.0), Some(rev(0.5, 0.5, 3.0)))
        .montar(&perfil(t, vec![]), 0.0)
        .unwrap();
    let a = s.areas();
    perto(a.revestimento, 2.0);
    perto(a.corte_total, 2.0);
    perto(a.aterro, 0.0);
    let e = s.escavacao();
    assert_eq!(e.len(), 5, "{e:?}");
    perto_p(e[0], -2.0, 0.0);
    perto_p(e[1], -2.0, -0.5);
    perto_p(e[2], 0.0, -0.5);
    perto_p(e[3], 2.0, -0.5);
    perto_p(e[4], 2.0, 0.0);
    conferir_laco(&s);
}

// ---------------------------------------------------------------- achado 3

#[test]
fn aterro_mais_baixo_que_o_revestimento_fecha() {
    // T plano em −t (aterro de t), revestimento 0,5/0,5, altura 3 (talude de aterro todo
    // revestido). Lado direito: face (2;0)→(2+2t;−t). Faixa do talude: paralela a 0,5 por
    // baixo, fechada pela normal no pé: N = pé + 0,5·(−1;−2)/√5 = (2+2t−0,2236; −t−0,4472).
    // Para t = 0,05: N.y = −0,497 > −0,5 (a faixa não desce abaixo da paralela do fundo).
    // Envoltória inferior: −0,5 até x = 2; além da borda (x > 2) E é recortada por T
    // (máx(faixa, T) = T) e termina em (2; −t).
    // Meio revestimento = retângulo 2·0,5 + triângulo entre a face e T (2t·t/2 = t²).
    // Meio corte = (0,5 − t)·2. Aterro 0.
    for t in [0.05, 2e-4] {
        let s = secao(4.0, lado_solo(1.0), Some(rev(0.5, 0.5, 3.0)))
            .montar(&perfil(plano(-t), vec![]), 0.0)
            .unwrap();
        let a = s.areas();
        perto(a.revestimento, 2.0 * (1.0 + t * t));
        perto(a.corte_total, 2.0 * (0.5 - t) * 2.0);
        perto(a.aterro, 0.0);
        let e = s.escavacao();
        perto_p(e[e.len() - 1], 2.0, -t);
        assert_eq!(s.regime(Lado::Direito), Regime::Aterro);
        conferir_laco(&s);
    }
}

#[test]
fn aterro_com_revestimento_mais_espesso_que_o_aterro() {
    // T = −0,2, revestimento 0,5/0,5, altura 10. Face (2;0)→(2,4;−0,2).
    // Paralela do talude: y = −0,4472 − (x − 1,7764)/2; encontra a do fundo (−0,5) em
    // C = 3 − 2c (c = √5/4), x = 1,8820. N = (2,1764; −0,6472) fica além de C: entre C e
    // x = 2 a faixa desce abaixo do fundo (cunha sob a borda, w = 2 − C.x = 2c − 1).
    // Além de x = 2 a faixa está abaixo de T: E = T e termina em (2; −0,2).
    // Meio revestimento = 1 + w²/4 + 0,4·0,2/2 = 1,043483; total 2,086966.
    // Meio corte = 0,3·2 + w²/4 = 0,603483; total 1,206966. Aterro 0.
    let w = 5.0_f64.sqrt() / 2.0 - 1.0;
    let s = secao(4.0, lado_solo(1.0), Some(rev(0.5, 0.5, 10.0)))
        .montar(&perfil(plano(-0.2), vec![]), 0.0)
        .unwrap();
    let a = s.areas();
    perto(a.revestimento, 2.0 * (1.0 + w * w / 4.0 + 0.04));
    perto(a.corte_total, 2.0 * (0.6 + w * w / 4.0));
    perto(a.aterro, 0.0);
    let e = s.escavacao();
    perto_p(e[e.len() - 1], 2.0, -0.2);
    conferir_laco(&s);
}

// ---------------------------------------------------------------- achado 4

#[test]
fn aterro_com_altura_revestida_zero() {
    // Altura revestida 0: só o fundo é revestido. E = paralela do fundo (−0,5) até x = 2,
    // vertical até a borda (2;0) e depois a face (talude de aterro sem revestimento).
    // T = −0,2: aterro = 2 triângulos 0,4·0,2/2 = 0,08; revestimento 2·2·0,5 = 2,0;
    // corte = 4·0,3 = 1,2.
    // T = −0,5 − δ: aterro = 2(2δ + (1+2δ)(0,5+δ)/2) = 0,5 + 6δ + 2δ²; corte 0; rev 2,0.
    // T = −0,5 + δ: aterro = 2(1−2δ)(0,5−δ)/2 = 0,5 − 2δ + 2δ²; corte = 4δ; rev 2,0.
    let d = 1e-6;
    let sec = secao(4.0, lado_solo(1.0), Some(rev(0.5, 0.5, 0.0)));
    let casos = [
        (-0.2, 0.08, 1.2),
        (-0.5 - d, 0.5 + 6.0 * d + 2.0 * d * d, 0.0),
        (-0.5 + d, 0.5 - 2.0 * d + 2.0 * d * d, 4.0 * d),
    ];
    for (t, aterro, corte) in casos {
        let s = sec.montar(&perfil(plano(t), vec![]), 0.0).unwrap();
        let a = s.areas();
        perto(a.aterro, aterro);
        perto(a.corte_total, corte);
        perto(a.revestimento, 2.0);
        conferir_laco(&s);
    }
}

#[test]
fn aterro_revestido_e_continuo_quando_t_passa_pelo_canto() {
    // Altura 10 (talude revestido), T = −0,5 ± δ: o canto C (1,8820; −0,5) está sobre T.
    // Para T = −0,5: E = fundo até C, paralela até x = 2 (cunha w²/4 por lado) e T além.
    // Corte = w²/2 = 0,006966; revestimento = 2(1 + w²/4 + 1·0,5/2) = 2,506966; aterro 0.
    // A variação de δ = 1e-6 muda as áreas em menos de 1e-5 (sem salto).
    let w = 5.0_f64.sqrt() / 2.0 - 1.0;
    let sec = secao(4.0, lado_solo(1.0), Some(rev(0.5, 0.5, 10.0)));
    for t in [-0.5 - 1e-6, -0.5 + 1e-6] {
        let s = sec.montar(&perfil(plano(t), vec![]), 0.0).unwrap();
        let a = s.areas();
        assert!((a.corte_total - w * w / 2.0).abs() < 1e-5, "{a:?}");
        assert!((a.revestimento - (2.5 + w * w / 2.0)).abs() < 1e-5, "{a:?}");
        assert!(a.aterro < 1e-5, "{a:?}");
        conferir_laco(&s);
    }
}

// ---------------------------------------------------------------- achado 5

#[test]
fn encosta_limita_o_revestimento_na_altura_revestida() {
    // T = 3,1 em |x| ≤ 5,1 e desce 1:1 para fora (encosta). Face 1:1 de (2;0) a (5,1;3,1);
    // altura revestida 3: Q = (5;3). Paralela: z = x − 2 − k; canto com o fundo em
    // C = (1,5 + k; −0,5). A paralela encontra T (z = 8,2 − x) em X = ((10,2 + k)/2;
    // 3,1 − k/2) = (5,4536; 2,7464), abaixo da altura revestida. E segue T de X até a
    // cota 3 em A = (5,2; 3) e volta a Q pela horizontal; depois, a face até o pé.
    // Meio revestimento = faixa normal até a cota 3 (0,875 + 3,5k) menos o triângulo acima
    // de T entre A, X e H = (5 + k; 3): (k − 0,2)²/4 = 0,064289 → 3,285585; total 6,571170.
    // Meio canal (face até T) = 3,1·2 + 3,1²/2 = 11,005. Corte = 2·11,005 + 6,571170 =
    // 28,581170. Aterro 0.
    let k = 0.5 * 2.0_f64.sqrt();
    let t = simetrico(&[(5.1, 3.1), (300.0, 3.1 - 294.9)]);
    let s = secao(4.0, lado_solo(1.0), Some(rev(0.5, 0.5, 3.0)))
        .montar(&perfil(t, vec![]), 0.0)
        .unwrap();
    let a = s.areas();
    let meio_rev = 0.875 + 3.5 * k - (k - 0.2) * (k - 0.2) / 4.0;
    perto(a.revestimento, 2.0 * meio_rev);
    perto(a.corte_total, 2.0 * 11.005 + 2.0 * meio_rev);
    perto(a.aterro, 0.0);
    let e = s.escavacao();
    let tem = |x: f64, y: f64| {
        e.iter()
            .any(|q| (q.x - x).abs() < TOL && (q.y - y).abs() < TOL)
    };
    assert!(tem((10.2 + k) / 2.0, 3.1 - k / 2.0), "X ausente: {e:?}");
    assert!(tem(5.2, 3.0), "A ausente: {e:?}");
    assert!(tem(5.0, 3.0), "Q ausente: {e:?}");
    conferir_laco(&s);
}

// ---------------------------------------------------------------- achado 6

#[test]
fn escavacao_que_sai_do_terreno_e_erro() {
    // Revestimento mais alto que o talude: a paralela sobe até T = 5 em x = 7 + k = 7,707,
    // mas o terreno à direita acaba em 7,2 (0,2 m depois do pé (7;5)). Não pode fechar em
    // silêncio: ForaDoDominio no lado direito.
    let t = vec![p(-300.0, 5.0), p(7.2, 5.0)];
    let e = secao(4.0, lado_solo(1.0), Some(rev(0.5, 0.5, 10.0)))
        .montar(&perfil(t, vec![]), 0.0)
        .unwrap_err();
    assert_eq!(e.lado, Some(Lado::Direito));
    assert!(matches!(e.erro, ErroCivil::ForaDoDominio(_)), "{e:?}");
}

// ---------------------------------------------------------------- achado 10 (mutantes)

#[test]
fn bermas_em_solo_depois_da_transicao_contam_do_inicio_do_regime() {
    // Terreno 10, rocha 3. Rocha 0,5H:1V de (2;0) a (3,5;3); transição 1 m até (4,5;3);
    // solo 1:1 com bermas a cada 4 m contadas de 3 (início do regime): berma em 7.
    // Face: (2;0) (3,5;3) (4,5;3) (8,5;7) (10,5;7) (13,5;10).
    // Meia largura: 2 + z/2 em [0,3] (8,25); 4,5 + (z−3) em [3,7] (26); 10,5 + (z−7) em
    // [7,10] (36). Meia 70,25, total 140,5. Rocha (abaixo de 3): 2·8,25 = 16,5; solo 124.
    let l = lado_rocha(
        0.5,
        1.0,
        1.0,
        Bermas {
            altura: 4.0,
            largura: 2.0,
        },
    );
    let s = secao(4.0, l, None)
        .montar(&perfil(plano(10.0), vec![plano(3.0)]), 0.0)
        .unwrap();
    let a = s.areas();
    perto(a.corte_total, 140.5);
    perto(a.corte_rocha, 16.5);
    perto(a.corte_solo, 124.0);
    perto(s.offset(Lado::Direito), 13.5);
    assert_eq!(s.face().len(), 12);
    conferir_laco(&s);
}

#[test]
fn dois_trechos_de_rocha_somam_na_area() {
    // Terreno 5, rocha 3 só em |x| ≥ 3 (dois trechos). Sem rocha na borda: solo 1:1 de
    // (2;0) a (7;5). Rocha acima de E em cada lado: ∫3^5 (3 − (x − 2)) dx = 2; total 4.
    // Corte 45; solo 41. A rocha aparece acima do talude em solo: aviso nos dois lados.
    let r = vec![
        vec![p(-300.0, 3.0), p(-3.0, 3.0)],
        vec![p(3.0, 3.0), p(300.0, 3.0)],
    ];
    let s = secao(4.0, lado_solo(1.0), None)
        .montar(&perfil(plano(5.0), r), 0.0)
        .unwrap();
    let a = s.areas();
    perto(a.corte_total, 45.0);
    perto(a.corte_rocha, 4.0);
    perto(a.corte_solo, 41.0);
    assert!(
        s.avisos()
            .contains(&AvisoSecao::RochaAcimaDoTaludeEmSolo(Lado::Esquerdo))
    );
    assert!(
        s.avisos()
            .contains(&AvisoSecao::RochaAcimaDoTaludeEmSolo(Lado::Direito))
    );
    conferir_laco(&s);
}

#[test]
fn rocha_meio_metro_acima_da_berma_em_solo_da_aviso() {
    // Terreno 5, solo 1:1, bermas a cada 2 m com 4 m. Face: (2;0) (4;2) (8;2) (10;4)
    // (14;4) (15;5). Rocha −5, com um ressalto a 2,5 só sobre a primeira berma
    // (x de 4,5 a 7,5; rampas de 0,1 m): 0,5 m acima da berma, nada acima dos taludes.
    // Aviso da regra 6 (só a berma o dispara). Corte: meia ∫ w(z) = 6 + 18 + 14,5 = 38,5,
    // total 77. Rocha acima da berma (z = 2): trapézio de topo 3 e base 3 + 1/75, altura
    // 0,5 → 1,5 + 1/300 por lado; total 3 + 1/150.
    let r = simetrico(&[
        (4.4, -5.0),
        (4.5, 2.5),
        (7.5, 2.5),
        (7.6, -5.0),
        (300.0, -5.0),
    ]);
    let mut l = lado_solo(1.0);
    l.bermas_solo = Bermas {
        altura: 2.0,
        largura: 4.0,
    };
    let s = secao(4.0, l, None)
        .montar(&perfil(plano(5.0), vec![r]), 0.0)
        .unwrap();
    let a = s.areas();
    perto(a.corte_total, 77.0);
    perto(a.corte_rocha, 3.0 + 1.0 / 150.0);
    perto(s.offset(Lado::Direito), 15.0);
    assert!(
        s.avisos()
            .contains(&AvisoSecao::RochaAcimaDoTaludeEmSolo(Lado::Direito))
    );
    assert!(
        s.avisos()
            .contains(&AvisoSecao::RochaAcimaDoTaludeEmSolo(Lado::Esquerdo))
    );
    conferir_laco(&s);
}

#[test]
fn transicao_estreita_dobra_a_paralela_e_erro() {
    // Rocha vertical até 4, transição de 0,2 m, solo 1:1; revestimento 0,5 até 8.
    // Paralelas: vertical em x = 2,5; transição em z = 3,5; solo z = x + 1,0929.
    // Cantos: (2,5; 3,5) e (2,4071; 3,5): a paralela da transição anda para trás
    // (0,2 − 0,2929 < 0): RevestimentoNaoCabe.
    let l = lado_rocha(0.0, 0.2, 1.0, Bermas::NENHUMA);
    let e = secao(4.0, l, Some(rev(0.5, 0.5, 8.0)))
        .montar(&perfil(plano(10.0), vec![plano(4.0)]), 0.0)
        .unwrap_err();
    assert_eq!(e.erro, ErroCivil::RevestimentoNaoCabe);
    assert!(e.lado.is_some());
}

#[test]
fn terreno_com_vertice_entre_o_fim_de_e_e_o_pe() {
    // T = 5 em |x| ≤ 7, sobe 1:1 até (7,3; 5,3), depois 5,3. Face 1:1 de (2;0) a (7;5).
    // Revestimento 0,5 até 10 (mais alto que o talude): a paralela z = x − 2 − k encontra
    // T em X = (7,3 + k; 5,3). O revestimento fecha por T de X ao pé, passando por
    // (7,3; 5,3).
    // Meio revestimento = fundo (0,875 + 0,5k) + faixa de largura k entre z = 0 e 5,3
    // (5,3k) = 0,875 + 5,8k; total 1,75 + 11,6k = 9,952439. Corte = 45 + 9,952439.
    let k = 0.5 * 2.0_f64.sqrt();
    let t = simetrico(&[(7.0, 5.0), (7.3, 5.3), (300.0, 5.3)]);
    let s = secao(4.0, lado_solo(1.0), Some(rev(0.5, 0.5, 10.0)))
        .montar(&perfil(t, vec![]), 0.0)
        .unwrap();
    let a = s.areas();
    perto(a.revestimento, 1.75 + 11.6 * k);
    perto(a.corte_total, 45.0 + 1.75 + 11.6 * k);
    let e = s.escavacao();
    perto_p(e[e.len() - 1], 7.3 + k, 5.3);
    conferir_laco(&s);
}

// ---------------------------------------------------------------- achado 11

#[test]
fn rocha_acima_da_berma_de_transicao_da_aviso() {
    // Terreno 10. Rocha 4 em |x| ≤ 4, sobe a 5 em 5,5, volta a 4 em 7 e cai a 3,5 em 8.
    // Rocha 0,5H:1V de (2;0) a (4;4); transição de 3 m até (7;4); solo 1:1 até (13;10).
    // Sobre a transição a rocha sobe 1 m acima da face: aviso da regra 6.
    // Corte: meia 2 + z/2 em [0,4] (12) e 7 + (z−4) em [4,10] (60) → 72; total 144.
    // Rocha: [0,2] 8; [2,4] 8 − 4 = 4; triângulo sobre a transição 3·1/2 = 1,5 → 13,5 por
    // lado; total 27; solo 117.
    let r = simetrico(&[(4.0, 4.0), (5.5, 5.0), (7.0, 4.0), (8.0, 3.5), (300.0, 3.5)]);
    let l = lado_rocha(0.5, 3.0, 1.0, Bermas::NENHUMA);
    let s = secao(4.0, l, None)
        .montar(&perfil(plano(10.0), vec![r]), 0.0)
        .unwrap();
    let a = s.areas();
    perto(a.corte_total, 144.0);
    perto(a.corte_rocha, 27.0);
    perto(a.corte_solo, 117.0);
    perto(s.offset(Lado::Direito), 13.0);
    assert_eq!(s.regime(Lado::Direito), Regime::Rocha);
    assert!(
        s.avisos()
            .contains(&AvisoSecao::RochaAcimaDoTaludeEmSolo(Lado::Direito))
    );
    conferir_laco(&s);
}

// ---------------------------------------------------------------- achado 12

#[test]
fn berma_estreita_demais_e_rejeitada() {
    // Cada berma avança pelo menos a largura: com faixa de 200 m e largura 1e-3 seriam
    // até 200 000 bermas por regime (acima do limite de 100 000). Erro de entrada.
    let mut l = lado_solo(1.0);
    l.bermas_solo = Bermas {
        altura: 1.0,
        largura: 1e-3,
    };
    let e = SecaoTipoCanal::nova(4.0, l, l, None, FAIXA_PADRAO).unwrap_err();
    assert_eq!(
        e,
        ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(Grandeza::Comprimento))
    );
    // largura 0,01 m: até 20 000 bermas, aceita
    l.bermas_solo.largura = 0.01;
    assert!(SecaoTipoCanal::nova(4.0, l, l, None, FAIXA_PADRAO).is_ok());
}

#[test]
fn berma_baixa_nao_explode() {
    // Altura entre bermas logo acima da folga (1,0001e-4) com bermas de 1 m: o talude sobe
    // 1e-4 a cada metro e não alcança T = 5 dentro de 200 m (≈ 200 bermas): TaludeNaoFecha,
    // sem gerar milhões de vértices.
    let mut l = lado_solo(1.0);
    l.bermas_solo = Bermas {
        altura: 1.0001e-4,
        largura: 1.0,
    };
    let e = secao(4.0, l, None)
        .montar(&perfil(plano(5.0), vec![]), 0.0)
        .unwrap_err();
    assert_eq!(e.erro, ErroCivil::TaludeNaoFecha);
}

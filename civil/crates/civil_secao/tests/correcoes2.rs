//! Testes da segunda rodada de correções (revisão 2, achados A, B e C), com o resultado
//! esperado refeito à mão no comentário de cada teste.
//!
//! Convenção: fundo na cota 0, b = 4 (meia largura 2), faixa de 200 m. k = 0,5·√2 é o
//! deslocamento horizontal de uma paralela a 45° com espessura 0,5. Áreas em m².

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use civil_alinhamento::{EixoPlanta, ElementoPlanta, PerfilProjeto, Piv};
use civil_base::{Estaca, Material, Origem, Ponto2, Ponto3, Talude, TipoTalude};
use civil_secao::{
    Bermas, Corredor, FAIXA_PADRAO, Lado, ParametrosLado, PerfilTransversal, Regime, Revestimento,
    SecaoCalculada, SecaoTipoCanal,
};
use civil_superficie::{Superficie, Tin};

const TOL: f64 = 1e-6;

fn p(x: f64, y: f64) -> Ponto2 {
    Ponto2::novo(x, y)
}

fn lado(h_solo: f64, h_aterro: f64, bermas: Bermas) -> ParametrosLado {
    ParametrosLado {
        talude_rocha: Talude::novo(0.5, TipoTalude::Corte, Material::Rocha).unwrap(),
        bermas_rocha: Bermas::NENHUMA,
        largura_transicao: 0.0,
        talude_solo: Talude::novo(h_solo, TipoTalude::Corte, Material::Solo).unwrap(),
        bermas_solo: bermas,
        talude_aterro: Talude::novo(h_aterro, TipoTalude::Aterro, Material::Solo).unwrap(),
    }
}

fn solo(h: f64) -> ParametrosLado {
    lado(h, 2.0, Bermas::NENHUMA)
}

fn rev(ef: f64, et: f64, h: f64) -> Option<Revestimento> {
    Some(Revestimento {
        espessura_fundo: ef,
        espessura_taludes: et,
        altura: h,
        material: "concreto".into(),
    })
}

fn secao(
    b: f64,
    esq: ParametrosLado,
    dir: ParametrosLado,
    r: Option<Revestimento>,
) -> SecaoTipoCanal {
    SecaoTipoCanal::nova(b, esq, dir, r, FAIXA_PADRAO).unwrap()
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

fn perto_p(q: Ponto2, x: f64, y: f64) {
    assert!(
        (q.x - x).abs() <= TOL && (q.y - y).abs() <= TOL,
        "esperado ({x}, {y}), obtido ({}, {})",
        q.x,
        q.y
    );
}

fn lado_direito_de_e(s: &SecaoCalculada) -> Vec<Ponto2> {
    s.escavacao()
        .iter()
        .filter(|q| q.x >= 0.0)
        .copied()
        .collect()
}

// ---------------------------------------------------------------------------------------
// A. Paralela do fundo além do pé recortada por T
// ---------------------------------------------------------------------------------------

/// b = 4, fundo sem revestimento (ef = 0), talude 1:1 revestido 0,5 até 10 (acima de tudo).
/// T = 0,3 até |x| = 2,3, desce em reta até `zq` em 2,5 e segue plano.
fn sonda_a(zq: f64) -> SecaoCalculada {
    let s = secao(4.0, solo(1.0), solo(1.0), rev(0.0, 0.5, 10.0));
    montar(
        &s,
        simetrico(&[(0.0, 0.3), (2.3, 0.3), (2.5, zq), (300.0, zq)]),
    )
}

#[test]
fn paralela_do_fundo_alem_do_pe_e_recortada_por_t_queda_rasa() {
    // Face: borda (2; 0), sobe 1:1 até T = 0,3 em (2,3; 0,3). Paralela do talude: x = y + 2
    // + k = y + 2,7071; com o fundo y = 0 (ef = 0) dá o canto C1 = (2,7071; 0), além do pé.
    // T desce de 0,3 a −0,05 entre 2,3 e 2,5 (inclinação −1,75): cruza y = 0 em
    // x = 2,3 + 0,3/1,75 = 2,4714286. E (lado direito) = fundo de (2; 0) até esse ponto, onde
    // passa a seguir T até o fim: termina ali.
    // Revestimento por lado = triângulo (2; 0), (2,3; 0,3), (2,4714286; 0)
    //   = 0,5·0,4714286·0,3 = 0,0707143 (= 0,045 + 0,3·0,1714/2) → total 0,1414286.
    // Corte por lado = vazio sobre a face (0,3·2 + 0,5·0,3·0,3 = 0,645) + revestimento
    //   = 0,7157143 → total 1,4314286. Aterro 0 (antes: aterro falso 0,022139).
    let s = sonda_a(-0.05);
    let x = 2.3 + 0.3 / 1.75;
    let a = s.areas();
    perto(a.revestimento, 2.0 * 0.5 * (x - 2.0) * 0.3);
    perto(a.aterro, 0.0);
    perto(a.corte_total, 2.0 * (0.645 + 0.5 * (x - 2.0) * 0.3));
    let e = lado_direito_de_e(&s);
    perto_p(*e.last().unwrap(), x, 0.0);
    assert!(e.iter().all(|q| q.y.abs() <= TOL), "E fica no fundo: {e:?}");
}

#[test]
fn paralela_do_fundo_alem_do_pe_e_recortada_por_t_queda_funda() {
    // Igual ao anterior com T caindo a −1 em 2,5 (inclinação −6,5): cruza y = 0 em
    // x = 2,3 + 0,3/6,5 = 2,3461538. Revestimento por lado = 0,5·0,3461538·0,3 = 0,0519231
    // → total 0,1038462. Corte por lado = 0,645 + 0,0519231 → total 1,3938462. Aterro 0
    // (antes: AreaInconsistente).
    let s = sonda_a(-1.0);
    let x = 2.3 + 0.3 / 6.5;
    let a = s.areas();
    perto(a.revestimento, 2.0 * 0.5 * (x - 2.0) * 0.3);
    perto(a.aterro, 0.0);
    perto(a.corte_total, 2.0 * (0.645 + 0.5 * (x - 2.0) * 0.3));
    perto_p(*lado_direito_de_e(&s).last().unwrap(), x, 0.0);
}

#[test]
fn paralela_do_fundo_alem_do_pe_com_fundo_revestido() {
    // ef = 0,1, et = 0,3, talude 1,5:1 (direção (1,5; 1)/√3,25). Paralela do talude passa
    // por (2 + 0,3·0,5547; −0,3·0,8321) = (2,16641; −0,24962) com inclinação 1/1,5; no fundo
    // revestido y = −0,1 dá C1 = (2,16641 + 1,5·0,14962; −0,1) = (2,39083; −0,1), além da
    // borda. T = 0,2 até 2,3 (o pé da face 1,5:1 é (2,3; 0,2)), desce a −0,12 em 2,35
    // (inclinação −6,4) e segue plano: cruza y = −0,1 em 2,3 + 0,3/6,4 = 2,346875 < C1.
    // E (direito) = (0; −0,1), (2; −0,1) até (2,346875; −0,1) e acaba (segue T daí em diante).
    // Revestimento por lado: [0; 2] 0,1·2 = 0,2; [2; 2,3] 0,1·0,3 + 0,5·0,3·0,2 = 0,06;
    //   [2,3; 2,346875] triângulo 0,5·0,046875·0,3 = 0,00703125 → 0,26703125; total 0,5340625.
    // Corte por lado: [0; 2] 0,3·2 = 0,6; [2; 2,3] 0,3·0,3 = 0,09; + 0,00703125
    //   = 0,69703125; total 1,3940625. Aterro 0.
    let s = secao(4.0, solo(1.5), solo(1.5), rev(0.1, 0.3, 10.0));
    let s = montar(
        &s,
        simetrico(&[(0.0, 0.2), (2.3, 0.2), (2.35, -0.12), (300.0, -0.12)]),
    );
    let a = s.areas();
    perto(a.revestimento, 0.534_062_5);
    perto(a.corte_total, 1.394_062_5);
    perto(a.aterro, 0.0);
    let e = lado_direito_de_e(&s);
    // E começa no eixo (revisão 4, G) e passa pela vertical da borda
    perto_p(e[0], 0.0, -0.1);
    perto_p(e[1], 2.0, -0.1);
    perto_p(*e.last().unwrap(), 2.346_875, -0.1);
}

#[test]
fn vale_de_t_abaixo_da_paralela_do_fundo_segue_os_vertices_de_t() {
    // ef = 0, et = 0,5, 1:1 (C1 = (2,7071; 0)). T = 0,3 até 2,3, desce a −0,1 em 2,5
    // (inclinação −2: cruza y = 0 em 2,45), sobe a 0,3 em 2,7 (inclinação 2: cruza y = 0 em
    // 2,55) e segue plano. O vale fica abaixo da paralela do fundo: E segue T por ele, com o
    // vértice (2,5; −0,1); depois volta ao fundo até C1 e sobe pela paralela até T = 0,3 em
    // x = 0,3 + 2 + k = 3,0071.
    // Revestimento por lado: triângulo (2; 0), (2,3; 0,3), (2,45; 0) = 0,5·0,45·0,3 = 0,0675;
    //   vale: E = T, nada; trapézio entre y = 0 e y = 0,3, de largura 2,7071 − 2,55 = 0,1571
    //   embaixo e 3,0071 − 2,7 = 0,3071 em cima: 0,5·(0,1571 + 0,3071)·0,3 = 0,0696320
    //   → 0,1371320 por lado; total 0,2742641.
    // Corte por lado = 0,645 + 0,1371320 → total 1,5642641. Aterro 0.
    let k = 0.5 * 2.0_f64.sqrt();
    let s = secao(4.0, solo(1.0), solo(1.0), rev(0.0, 0.5, 10.0));
    let s = montar(
        &s,
        simetrico(&[
            (0.0, 0.3),
            (2.3, 0.3),
            (2.5, -0.1),
            (2.7, 0.3),
            (300.0, 0.3),
        ]),
    );
    let lado_rev = 0.0675 + 0.5 * ((k - 0.55) + (k - 0.4)) * 0.3;
    let a = s.areas();
    perto(a.revestimento, 2.0 * lado_rev);
    perto(a.corte_total, 2.0 * (0.645 + lado_rev));
    perto(a.aterro, 0.0);
    let e = lado_direito_de_e(&s);
    assert!(
        e.iter()
            .any(|q| (q.x - 2.5).abs() <= TOL && (q.y + 0.1).abs() <= TOL),
        "E passa pelo vértice do vale: {e:?}"
    );
    perto_p(*e.last().unwrap(), 2.3 + k, 0.3);
}

// ---------------------------------------------------------------------------------------
// B. Cunha da TIN = corte sob a envoltória − corte sob E, recortadas por T
// ---------------------------------------------------------------------------------------

/// b = 4, 1:1, revestimento 0,5 até 3; T = 3,3 até |x| = 5,3 e depois sobe 0,5 por metro.
fn t_sobe(x: f64) -> f64 {
    if x.abs() <= 5.3 {
        3.3
    } else {
        3.3 + 0.5 * (x.abs() - 5.3)
    }
}

fn secao_b() -> SecaoTipoCanal {
    secao(4.0, solo(1.0), solo(1.0), rev(0.5, 0.5, 3.0))
}

#[test]
fn cunha_com_t_subindo_depois_do_pe() {
    // Face: (2; 0) sobe 1:1 até o pé (5,3; 3,3). Q = (5; 3). Paralela x = y + 2 + k; H =
    // (5 + k; 3) = (5,7071; 3), além do pé. E: ..., H, Q, pé. A envoltória sobe na vertical em
    // x = 5,7071 até T = 3,3 + 0,5·0,4071 = 3,5035534 (não até 3,3, abaixo de T).
    // Cunha por lado = região sob T entre a envoltória e E:
    //   [5; 5,3] entre y = 3 e a face: 0,5·0,3·0,3 = 0,045;
    //   [5,3; 5,7071] entre y = 3 e T: 0,3·0,4071 + 0,25·0,4071² = 0,1635660
    //   → 0,2085660 (antes: 0,167132).
    // Corte por lado (E contra T): [0; 2,2071] 3,8·2,2071 = 8,38698; [2,2071; 5,3] entre a
    //   paralela e 3,3: 0,5·(3,8 + 0,7071)·3,0929 = 6,97001; menos [5; 5,3] entre y = 3 e a
    //   face (fora do laço): −0,045; mais [5,3; 5,7071] entre a paralela e y = 3:
    //   0,5·0,4071² = 0,08287 → 15,3948737; total 30,7897475.
    let k = 0.5 * 2.0_f64.sqrt();
    let t: Vec<Ponto2> = {
        let mut xs: Vec<f64> = vec![0.0, 5.3, 300.0];
        xs.sort_by(f64::total_cmp);
        simetrico(&xs.iter().map(|&x| (x, t_sobe(x))).collect::<Vec<_>>())
    };
    let s = montar(&secao_b(), t);
    let d = 5.0 + k - 5.3;
    let cunha = 0.045 + 0.3 * d + 0.25 * d * d;
    perto(s.area_cunha_tin(Lado::Esquerdo), cunha);
    perto(s.area_cunha_tin(Lado::Direito), cunha);
    let lado_corte = 3.8 * (1.5 + k) + 0.5 * (3.8 + (3.3 - (5.3 - 2.0 - k))) * (5.3 - 1.5 - k)
        - 0.045
        + 0.5 * d * d;
    perto(s.areas().corte_total, 2.0 * lado_corte);
    // a envoltória não termina abaixo de T
    let env = s.linha_de_superficie(Lado::Direito);
    perto_p(*env.last().unwrap(), 5.0 + k, t_sobe(5.0 + k));
}

#[test]
fn cunha_com_t_plano_no_pe() {
    // Mesmo caso com T = 3,3 plano: a envoltória sobe em 5,7071 até 3,3 (= T). Cunha por
    // lado = [5; 5,3] 0,045 + [5,3; 5,7071] 0,3·0,4071 = 0,1671320.
    let k = 0.5 * 2.0_f64.sqrt();
    let s = montar(&secao_b(), simetrico(&[(0.0, 3.3), (300.0, 3.3)]));
    let d = 5.0 + k - 5.3;
    perto(s.area_cunha_tin(Lado::Direito), 0.045 + 0.3 * d);
    perto_p(
        *s.linha_de_superficie(Lado::Direito).last().unwrap(),
        5.0 + k,
        3.3,
    );
}

#[test]
fn cunhas_assimetricas_por_lado() {
    // Esquerdo 1:1, direito 2:1; revestimento 0,5 até 3; T = 10 (bem acima). A cunha sobre
    // o topo é o triângulo Q, H, face na vertical de H: e²/sen 2θ.
    //   1:1: θ = 45°, sen 90° = 1 → 0,25.
    //   2:1: tg θ = 0,5, sen 2θ = 2·(1/√5)·(2/√5) = 0,8 → 0,25/0,8 = 0,3125.
    let s = secao(4.0, solo(1.0), solo(2.0), rev(0.5, 0.5, 3.0));
    let s = montar(&s, simetrico(&[(0.0, 10.0), (300.0, 10.0)]));
    perto(s.area_cunha_tin(Lado::Esquerdo), 0.25);
    perto(s.area_cunha_tin(Lado::Direito), 0.3125);
    perto(s.area_cunha_tin_total(), 0.5625);
}

fn origem() -> Origem {
    Origem::nova(Ponto2::novo(500_000.0, 7_000_000.0)).unwrap()
}

/// TIN em grade (coordenadas locais xs × ys), com cota z(x, y), carregada em global.
fn grade(xs: &[f64], ys: &[f64], z: impl Fn(f64, f64) -> f64) -> Tin {
    let o = origem().ponto();
    let mut pts = Vec::new();
    for &y in ys {
        for &x in xs {
            pts.push(Ponto3::novo(x + o.x, y + o.y, z(x, y)));
        }
    }
    let n = xs.len() as u32;
    let mut faces = Vec::new();
    for j in 0..ys.len() as u32 - 1 {
        for i in 0..n - 1 {
            let a = j * n + i;
            faces.push([a, a + 1, a + n + 1]);
            faces.push([a, a + n + 1, a + n]);
        }
    }
    Tin::de_triangulos(origem(), &pts, &faces).unwrap().0
}

#[test]
fn corredor_tin_igual_a_areas_mais_cunha_com_terreno_que_sobe() {
    // Eixo reto para o norte (x = 0, y de 0 a 100), fundo na cota 0, seção de
    // `cunha_com_t_subindo_depois_do_pe`. Terreno só depende de x (t_sobe), com vértices em
    // ±5,3 e a cada 5 m. As três seções são iguais; entre elas a TIN é a linha de superfície
    // arrastada. Em y = 25, ∫ max(0, T − TIN) dx = corte + cunhas
    //   = 30,7897475 + 2·0,2085660 = 31,2068795 m²/m (antes: áreas + cunha = 31,12401,
    //   TIN 31,20697).
    let k = 0.5 * 2.0_f64.sqrt();
    let mut xs: Vec<f64> = (-60..=60).map(|i| f64::from(i) * 5.0).collect();
    xs.extend([-5.3, 5.3]);
    xs.sort_by(f64::total_cmp);
    xs.dedup();
    let terreno = grade(&xs, &[-50.0, 150.0], |x, _| t_sobe(x));
    let eixo = EixoPlanta::novo(
        Estaca(0.0),
        vec![ElementoPlanta::Reta {
            a: p(0.0, 0.0),
            b: p(0.0, 100.0),
        }],
    )
    .unwrap()
    .0;
    let perfil = PerfilProjeto::novo(vec![
        Piv {
            estaca: Estaca(0.0),
            cota: 0.0,
            curva: None,
        },
        Piv {
            estaca: Estaca(100.0),
            cota: 0.0,
            curva: None,
        },
    ])
    .unwrap();
    let c = Corredor::calcular(
        &eixo,
        &perfil,
        &terreno,
        None,
        &secao_b(),
        &[Estaca(0.0), Estaca(50.0), Estaca(100.0)],
    )
    .unwrap();
    let d = 5.0 + k - 5.3;
    let cunha = 0.045 + 0.3 * d + 0.25 * d * d;
    let corte = 2.0
        * (3.8 * (1.5 + k) + 0.5 * (3.8 + (3.3 - (5.3 - 2.0 - k))) * (5.3 - 1.5 - k) - 0.045
            + 0.5 * d * d);
    for s in c.secoes() {
        perto(s.secao.areas().corte_total, corte);
        perto(s.secao.area_cunha_tin_total(), 2.0 * cunha);
    }
    // integral numérica pela TIN (ponto médio, passo 1 mm): erro < 1e-3 m²
    let tin = c.escavacao();
    let dx = 1e-3;
    let mut v = 0.0;
    let mut x = -10.0;
    while x < 10.0 {
        let xm = x + 0.5 * dx;
        if let Some(z) = tin.cota(p(xm, 25.0)) {
            v += (t_sobe(xm) - z).max(0.0) * dx;
        }
        x += dx;
    }
    assert!(
        (v - (corte + 2.0 * cunha)).abs() < 1e-3,
        "TIN {v} contra {}",
        corte + 2.0 * cunha
    );
}

// ---------------------------------------------------------------------------------------
// C. Casos que matam mutantes vivos da revisão 2
// ---------------------------------------------------------------------------------------

#[test]
fn altura_revestida_exatamente_na_cota_da_berma() {
    // (M3) 1:1 com bermas de 2 m de largura a cada 2 m de altura; revestimento 0,5/0,5 até 2,
    // exatamente a cota da primeira berma; T = 5. Q = (4; 2) (início da berma), H = (4 + k; 2).
    // A berma NÃO é revestida. Revestimento por lado: fundo [0; 2] 0,5·2 = 1; paralelogramo
    // (2; 0), (4; 2), (4,7071; 2), (2,7071; 0): base 0,7071 × altura 2 = 1,4142136; trapézio
    // entre y = −0,5 e 0 de larguras 0,2071 (C1 = (2,2071; −0,5)) e 0,7071:
    // 0,5·(0,2071 + 0,7071)·0,5 = 0,2285534 → 2,6427670; total 5,2855339. A face segue a
    // berma na cota 2 por cima de H: a cunha é nula.
    let k = 0.5 * 2.0_f64.sqrt();
    let l = lado(
        1.0,
        2.0,
        Bermas {
            altura: 2.0,
            largura: 2.0,
        },
    );
    let s = secao(4.0, l, l, rev(0.5, 0.5, 2.0));
    let s = montar(&s, simetrico(&[(0.0, 5.0), (300.0, 5.0)]));
    let por_lado = 1.0 + 2.0 * k + 0.5 * ((k - 0.5) + k) * 0.5;
    perto(s.areas().revestimento, 2.0 * por_lado);
    perto(s.area_cunha_tin_total(), 0.0);
    let e = lado_direito_de_e(&s);
    assert!(
        e.iter()
            .any(|q| (q.x - 4.0).abs() <= TOL && (q.y - 2.0).abs() <= TOL)
    );
    assert!(
        e.iter()
            .any(|q| (q.x - 6.0).abs() <= TOL && (q.y - 2.0).abs() <= TOL)
    );
}

#[test]
fn q_abaixo_das_bermas_mantem_a_face_inteira() {
    // (M5) Mesmo lado com bermas, revestimento até 1 (abaixo da berma em 2). Q = (3; 1)
    // no meio do primeiro talude; depois de Q, E segue a face: (4; 2), (6; 2), (8; 4), (10; 4), (11; 5)
    // (bermas a cada 2 m; pé no terreno).
    // Revestimento por lado: 1 + 0,7071·1 + 0,2285534 = 1,9356602; total 3,8713203.
    let k = 0.5 * 2.0_f64.sqrt();
    let l = lado(
        1.0,
        2.0,
        Bermas {
            altura: 2.0,
            largura: 2.0,
        },
    );
    let s = secao(4.0, l, l, rev(0.5, 0.5, 1.0));
    let s = montar(&s, simetrico(&[(0.0, 5.0), (300.0, 5.0)]));
    let por_lado = 1.0 + 2.0 * k * 0.5 + 0.5 * ((k - 0.5) + k) * 0.5;
    perto(s.areas().revestimento, 2.0 * por_lado);
    let e = lado_direito_de_e(&s);
    for (x, y) in [
        (3.0, 1.0),
        (4.0, 2.0),
        (6.0, 2.0),
        (8.0, 4.0),
        (10.0, 4.0),
        (11.0, 5.0),
    ] {
        assert!(
            e.iter()
                .any(|q| (q.x - x).abs() <= TOL && (q.y - y).abs() <= TOL),
            "E sem ({x}; {y}): {e:?}"
        );
    }
}

#[test]
fn talude_de_aterro_vertical_revestido() {
    // (M13) Aterro vertical, T = −2 plano, revestimento 0,5/0,5 até 10. Face: (0; 0), (2; 0),
    // (2; −2). Faixa do talude: paralela x = 1,5 de y = 0 a −2 e a normal no pé até (2; −2);
    // vale o ponto mais baixo da vertical. E = envoltória inferior: (0; −0,5), (1,5; −0,5),
    // (1,5; −2), (2; −2).
    // Revestimento por lado: 1,5·0,5 + 0,5·2 = 1,75 → total 3,5.
    // Aterro (E acima de T) por lado: 1,5·1,5 = 2,25 → total 4,5. Corte 0.
    let l = lado(1.0, 0.0, Bermas::NENHUMA);
    let s = secao(4.0, l, l, rev(0.5, 0.5, 10.0));
    let s = montar(&s, simetrico(&[(0.0, -2.0), (300.0, -2.0)]));
    assert_eq!(s.regime(Lado::Direito), Regime::Aterro);
    let a = s.areas();
    perto(a.revestimento, 3.5);
    perto(a.aterro, 4.5);
    perto(a.corte_total, 0.0);
    let e = lado_direito_de_e(&s);
    perto_p(e[e.len() - 2], 1.5, -2.0);
    perto_p(*e.last().unwrap(), 2.0, -2.0);
}

#[test]
fn talude_vertical_revestido_mais_alto_que_o_talude_com_t_subindo() {
    // (M25) Corte vertical, revestimento 0,5/0,5 até 10; T = 3 até 2,2, sobe a 4 em 2,4 e
    // segue plano. A face sobe de (2; 0) a (2; 3); a paralela x = 2,5 sai de C1 = (2,5; −0,5)
    // e é prolongada até T = 4 (a busca vertical vai até a cota máxima do terreno).
    // Revestimento por lado: [0; 2] 0,5·2 = 1; [2; 2,5] de −0,5 até T: 0,5·0,5 + ∫T
    // = 0,25 + (0,2·3 + 0,2·3,5 + 0,1·4) = 0,25 + 1,7 = 1,95 → 2,95; total 5,9.
    let l = solo(0.0);
    let s = secao(4.0, l, l, rev(0.5, 0.5, 10.0));
    let s = montar(
        &s,
        simetrico(&[(0.0, 3.0), (2.2, 3.0), (2.4, 4.0), (300.0, 4.0)]),
    );
    perto(s.areas().revestimento, 5.9);
    perto_p(*lado_direito_de_e(&s).last().unwrap(), 2.5, 4.0);
}

#[test]
fn canto_do_fundo_alem_do_eixo_de_um_lado_so() {
    // (M35) b = 1 (meia largura 0,5); esquerdo 1:1, direito vertical; revestimento ef = 1,
    // et = 0,1, até 10; T = 2 plano. s = 0,1·√2 = 0,1414214.
    // Esquerdo (coordenada do lado): paralela x = y + 0,5 + s; no fundo y = −1 o canto fica
    // em x = −0,3585786 (além do eixo). Direito: paralela x = 0,6, canto (0,6; −1).
    // Soma dos cantos = 0,2414 ≥ 0: os cantos não se cruzam e a seção sai.
    // Revestimento (em afastamento): faixa [0,5; 0,6] × [−1; 2] = 0,3; sob o fundo, entre a
    // paralela esquerda (x = −(y + 0,6414)) e x = 0,5, para y de −1 a 0: ∫(1 + s + y) dy
    // = 0,5 + s; acima do fundo, faixa de largura horizontal s até y = 2: 2s.
    // Total = 0,8 + 3s = 1,2242641. Corte = face (trapézio de larguras 1 e 3, altura 2: 4)
    // + revestimento = 5,2242641.
    let s2 = 0.1 * 2.0_f64.sqrt();
    let s = secao(1.0, solo(1.0), solo(0.0), rev(1.0, 0.1, 10.0));
    let s = montar(&s, simetrico(&[(0.0, 2.0), (300.0, 2.0)]));
    perto(s.areas().revestimento, 0.8 + 3.0 * s2);
    perto(s.areas().corte_total, 4.8 + 3.0 * s2);
    perto(s.areas().aterro, 0.0);
}

// ---------------------------------------------------------------------------------------
// D. Comportamento documentado na folga da borda
// ---------------------------------------------------------------------------------------

#[test]
fn terreno_paralelo_ao_talude_dentro_da_folga_nao_fecha() {
    // T = 5e-5 até |x| = 2 e depois sobe 1:1, paralelo ao talude 1:1 e 5e-5 acima dele
    // (menos que tol::COMPRIMENTO = 1e-4). A borda conta como corte (T ≥ fundo), mas a face
    // nunca cruza T: dentro da faixa de busca não há encontro, e o lado é TaludeNaoFecha (o
    // primeiro lado montado é o esquerdo). Documentado em docs/civil_secao.md.
    let s = secao(4.0, solo(1.0), solo(1.0), rev(0.5, 0.5, 3.0));
    let t = simetrico(&[(0.0, 5e-5), (2.0, 5e-5), (300.0, 298.0 + 5e-5)]);
    let e = s
        .montar(&PerfilTransversal::novo(t, vec![]).unwrap(), 0.0)
        .unwrap_err();
    assert_eq!(e.erro, civil_base::ErroCivil::TaludeNaoFecha);
    assert_eq!(e.lado, Some(Lado::Esquerdo));
}

//! Cava em terreno íngreme, ligação por lance (rodada 2 do briefing 1 da parte 1): I4 (a escavação
//! não afunda abaixo do modelo de raios), I6 (raios e avisos iguais ao código antigo) e I7 (linhas
//! de lance). Terreno TIN plano z = 3 + gx·x + gy·y, cava `I`: retângulo (0,0)-(20,10), cota 0,
//! talude H:V 1 em solo e rocha, bermas de solo 2 x 1, passo 2, flecha 0,002, faixa 200.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::float_cmp
)]

use civil_base::{Material, Origem, Ponto2, Ponto3, Talude, TipoTalude};
use civil_secao::{
    AvisoCava, Bermas, CavaCalculada, ParametrosCava, ParametrosLado, Patamar, calcular_cava,
};
use civil_superficie::{Superficie, Tin};

fn terreno(gx: f64, gy: f64) -> Tin {
    let f = |x: f64, y: f64| Ponto3::novo(x, y, 3.0 + gx * x + gy * y);
    let pts = [
        f(-100.0, -100.0),
        f(150.0, -100.0),
        f(150.0, 150.0),
        f(-100.0, 150.0),
    ];
    Tin::de_triangulos(
        Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap(),
        &pts,
        &[[0, 1, 2], [0, 2, 3]],
    )
    .unwrap()
    .0
}

fn lado_i() -> ParametrosLado {
    ParametrosLado {
        talude_rocha: Talude::novo(1.0, TipoTalude::Corte, Material::Rocha).unwrap(),
        bermas_rocha: Bermas::NENHUMA,
        largura_transicao: 0.0,
        talude_solo: Talude::novo(1.0, TipoTalude::Corte, Material::Solo).unwrap(),
        bermas_solo: Bermas {
            altura: 2.0,
            largura: 1.0,
        },
        talude_aterro: Talude::novo(1.5, TipoTalude::Aterro, Material::Solo).unwrap(),
    }
}

fn cava_i(gx: f64, gy: f64) -> (CavaCalculada, Tin) {
    let t = terreno(gx, gy);
    let contorno = vec![
        Ponto2::novo(0.0, 0.0),
        Ponto2::novo(20.0, 0.0),
        Ponto2::novo(20.0, 10.0),
        Ponto2::novo(0.0, 10.0),
    ];
    let pats = [Patamar::novo("i", contorno, 0.0)];
    let mut par = ParametrosCava::com_talude(lado_i());
    par.passo = 2.0;
    par.flecha = 0.002;
    let cava = calcular_cava(&pats, &t, None, &par).unwrap();
    (cava, t)
}

/// Vértices do gabarito do modelo de raios (talude 1:1 sobe 2, berma 1 plana, repete), sem (0, 0).
fn vertices_do_gabarito() -> Vec<(f64, f64)> {
    (0..=20)
        .flat_map(|k| {
            let k = f64::from(k);
            [
                (3.0 * k + 2.0, 2.0 * k + 2.0),
                (3.0 * k + 3.0, 2.0 * k + 2.0),
            ]
        })
        .collect()
}

/// Interpolação do gabarito: `T(d)` sobe 2 em 2 m de talude e fica 1 m plano.
fn gabarito_em(d: f64) -> f64 {
    let k = (d / 3.0).floor();
    let r = d - 3.0 * k;
    2.0 * k + r.min(2.0)
}

/// `Zr(p)`: superfície verdadeira do modelo de raios (`superficie_raio` do `oraculo_raio.py`).
fn zr(x: f64, y: f64, zt: &dyn Fn(f64, f64) -> f64, vertices: &[(f64, f64)]) -> f64 {
    let qx = x.clamp(0.0, 20.0);
    let qy = y.clamp(0.0, 10.0);
    let (dx, dy) = (x - qx, y - qy);
    let d = dx.hypot(dy);
    let (nx, ny) = if d > 0.0 {
        (dx / d, dy / d)
    } else {
        (0.0, 0.0)
    };
    let mut vivo = true;
    for &(dk, zk) in vertices {
        if dk < d && zk >= zt(qx + dk * nx, qy + dk * ny) {
            vivo = false;
        }
    }
    let zp = gabarito_em(d);
    let zt_p = zt(x, y);
    if vivo && zp < zt_p { zp } else { zt_p }
}

/// I4: nos pontos de grade de 0,25 m em x ∈ [−30, 50], y ∈ [−30, 40] onde Zr < Zt − 0,01 e a
/// escavação tem cota, |cota − Zr| ≤ 0,01 m. Medido: I1 máx 0,002137 m, I2 máx 0,001717 m
/// (antigo: 0,625000 e 0,656566).
fn confere_sem_afundar(gx: f64, gy: f64) -> f64 {
    let (cava, _) = cava_i(gx, gy);
    let zt = move |x: f64, y: f64| 3.0 + gx * x + gy * y;
    let vertices = vertices_do_gabarito();
    let mut pior = 0.0_f64;
    let mut verificados = 0_usize;
    for i in 0..=320 {
        let x = -30.0 + 0.25 * f64::from(i);
        for j in 0..=280 {
            let y = -30.0 + 0.25 * f64::from(j);
            let r = zr(x, y, &zt, &vertices);
            if r >= zt(x, y) - 0.01 {
                continue;
            }
            let Some(cota) = cava.escavacao().cota(Ponto2::novo(x, y)) else {
                continue;
            };
            verificados += 1;
            pior = pior.max((cota - r).abs());
        }
    }
    assert!(verificados > 20_000, "pontos verificados {verificados}");
    assert!(pior <= 0.01, "maior |cota - Zr| = {pior} m");
    pior
}

#[test]
fn i4_escavacao_nao_afunda_no_terreno_inclinado() {
    let i1 = confere_sem_afundar(0.3, 0.1);
    let i2 = confere_sem_afundar(0.5, 0.1);
    eprintln!("I4 maior |cota - Zr|: I1 {i1} m, I2 {i2} m");
    assert!(i1 <= 0.01 && i2 <= 0.01);
}

#[test]
fn i6_raios_e_avisos_iguais_ao_codigo_antigo() {
    let (cava, _) = cava_i(0.3, 0.1);
    // Medido de novo nesta rodada, código antigo (f47673b) e novo: 210 raios e nenhum aviso.
    // (O relatório da rodada 1 dizia 124; não reproduz com este caso, ver o relatório r2.)
    assert_eq!(cava.raios().len(), 210);
    assert!(cava.avisos().is_empty(), "{:?}", cava.avisos());
}

#[test]
fn i7_linhas_de_lance_so_medidas() {
    let (cava, _) = cava_i(0.3, 0.1);
    // Só medido: 43 linhas no código antigo (f47673b), 18 no novo (flecha 0,002, passo 2).
    assert_eq!(cava.linhas_de_lance().len(), 18);
}

/// Juntas restantes da envoltória num caso de cava em L (contorno (0,0)-(20,0)-(20,10)-(10,10)-
/// (10,20)-(0,20), canto côncavo em (10,10)), com o talude de I e terreno z = 3 + gx·x + gy·y.
fn juntas_em_l(gx: f64, gy: f64, flecha: f64) -> usize {
    let t = terreno(gx, gy);
    let contorno = vec![
        Ponto2::novo(0.0, 0.0),
        Ponto2::novo(20.0, 0.0),
        Ponto2::novo(20.0, 10.0),
        Ponto2::novo(10.0, 10.0),
        Ponto2::novo(10.0, 20.0),
        Ponto2::novo(0.0, 20.0),
    ];
    let pats = [Patamar::novo("l", contorno, 0.0)];
    let mut par = ParametrosCava::com_talude(lado_i());
    par.passo = 2.0;
    par.flecha = flecha;
    let cava = calcular_cava(&pats, &t, None, &par).unwrap();
    cava.avisos()
        .iter()
        .find_map(|a| match a {
            AvisoCava::JuncoesRestantes { quantidade } => Some(*quantidade),
            _ => None,
        })
        .unwrap_or(0)
}

/// D1 (a): cava em L com rampa 0,3 e −0,2 e flecha 0,05 (padrão do plugin): sem juntas restantes.
#[test]
fn d1_l_com_flecha_padrao_sem_juntas_restantes() {
    assert_eq!(juntas_em_l(0.3, -0.2, 0.05), 0);
}

/// D1 (b): cava em L com rampa 0,4 e 0,1 e flecha 0,002: sem juntas restantes (a malha CDT).
#[test]
fn d1_l_com_flecha_fina_sem_juntas_restantes() {
    assert_eq!(juntas_em_l(0.4, 0.1, 0.002), 0);
}

/// Cava de contorno qualquer com o talude de I, passo 2, fundo 0 e terreno z = 3 + gx·x + gy·y.
fn cava_contorno(contorno: &[(f64, f64)], gx: f64, gy: f64, flecha: f64) -> CavaCalculada {
    let t = terreno(gx, gy);
    let pontos: Vec<Ponto2> = contorno.iter().map(|&(x, y)| Ponto2::novo(x, y)).collect();
    let pats = [Patamar::novo("c", pontos, 0.0)];
    let mut par = ParametrosCava::com_talude(lado_i());
    par.passo = 2.0;
    par.flecha = flecha;
    calcular_cava(&pats, &t, None, &par).unwrap()
}

/// `true` se `p` está dentro do polígono (regra par-ímpar).
fn dentro(p: (f64, f64), c: &[(f64, f64)]) -> bool {
    let mut dentro = false;
    let n = c.len();
    for i in 0..n {
        let (x1, y1) = c[i];
        let (x2, y2) = c[(i + 1) % n];
        if (y1 > p.1) != (y2 > p.1) {
            let xc = x1 + (p.1 - y1) * (x2 - x1) / (y2 - y1);
            if p.0 < xc {
                dentro = !dentro;
            }
        }
    }
    dentro
}

/// Ponto do contorno mais próximo de `p` (mínimo sobre os segmentos, com clamp) e a distância.
fn mais_proximo(p: (f64, f64), c: &[(f64, f64)]) -> ((f64, f64), f64) {
    let n = c.len();
    let mut melhor = ((0.0, 0.0), f64::INFINITY);
    for i in 0..n {
        let (ax, ay) = c[i];
        let (bx, by) = c[(i + 1) % n];
        let (dx, dy) = (bx - ax, by - ay);
        let quad = dx * dx + dy * dy;
        let s = if quad > 0.0 {
            (((p.0 - ax) * dx + (p.1 - ay) * dy) / quad).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let q = (ax + s * dx, ay + s * dy);
        let d = (p.0 - q.0).hypot(p.1 - q.1);
        if d < melhor.1 {
            melhor = (q, d);
        }
    }
    melhor
}

/// Oráculo generalizado de `zr` (briefing r4): fora do contorno, q é o ponto do contorno mais
/// próximo, d = |P − q| e n = (P − q)/d. O gabarito T(d) vale se nenhum vértice com dk < d está
/// acima ou no terreno em q + dk·n; senão vale Zt(P). Dentro do contorno a escavação está no fundo (0).
fn zr_contorno(
    p: (f64, f64),
    c: &[(f64, f64)],
    zt: &dyn Fn(f64, f64) -> f64,
    vertices: &[(f64, f64)],
) -> f64 {
    if dentro(p, c) {
        return 0.0;
    }
    let (q, d) = mais_proximo(p, c);
    let (nx, ny) = if d > 0.0 {
        ((p.0 - q.0) / d, (p.1 - q.1) / d)
    } else {
        (0.0, 0.0)
    };
    let mut vivo = true;
    for &(dk, zk) in vertices {
        if dk < d && zk >= zt(q.0 + dk * nx, q.1 + dk * ny) {
            vivo = false;
        }
    }
    let zp = gabarito_em(d);
    let zt_p = zt(p.0, p.1);
    if vivo && zp < zt_p { zp } else { zt_p }
}

/// Afunda e sobe da escavação contra o oráculo `zr_contorno`, em grade de 0,25 m com x, y em
/// [−30, 60]: só pontos onde Zr < Zt − 0,01 e a escavação tem cota. Retorna (afunda, sobe, pontos).
fn afunda_e_sobe(contorno: &[(f64, f64)], gx: f64, gy: f64, flecha: f64) -> (f64, f64, usize) {
    let cava = cava_contorno(contorno, gx, gy, flecha);
    let zt = move |x: f64, y: f64| 3.0 + gx * x + gy * y;
    let vertices = vertices_do_gabarito();
    let (mut afunda, mut sobe, mut pontos) = (0.0_f64, 0.0_f64, 0_usize);
    for i in 0..=360 {
        let x = -30.0 + 0.25 * f64::from(i);
        for j in 0..=360 {
            let y = -30.0 + 0.25 * f64::from(j);
            let r = zr_contorno((x, y), contorno, &zt, &vertices);
            if r >= zt(x, y) - 0.01 {
                continue;
            }
            let Some(cota) = cava.escavacao().cota(Ponto2::novo(x, y)) else {
                continue;
            };
            pontos += 1;
            afunda = afunda.max(r - cota);
            sobe = sobe.max(cota - r);
        }
    }
    (afunda, sobe, pontos)
}

/// I4-L: cava em L (canto côncavo em (10,10)), terreno z = 3 + 0,4·x + 0,1·y. A escavação não
/// afunda (afunda ≤ 0,01) e sobe no máximo 0,003 com flecha 0,002 e 0,06 com flecha 0,05.
/// Medido: afunda 2,737809978725636e-12; sobe 0,0019960265020841916 (0,002) e 0,04592303403929776 (0,05).
/// Oráculo do revisor (campo): sobe 0,0021 / 0,0489; a diferença vem do oráculo de contorno deste teste.
#[test]
fn i4_l_escavacao_nao_afunda_e_sobe_pouco() {
    let l = [
        (0.0, 0.0),
        (20.0, 0.0),
        (20.0, 10.0),
        (10.0, 10.0),
        (10.0, 20.0),
        (0.0, 20.0),
    ];
    let (afunda, sobe_fina, pontos) = afunda_e_sobe(&l, 0.4, 0.1, 0.002);
    let (afunda_padrao, sobe_padrao, _) = afunda_e_sobe(&l, 0.4, 0.1, 0.05);
    eprintln!(
        "I4-L: afunda {afunda} m, sobe {sobe_fina} m (flecha 0,002), sobe {sobe_padrao} m (flecha 0,05), {pontos} pontos"
    );
    assert!(pontos > 20_000, "pontos verificados {pontos}");
    assert!(
        afunda <= 0.01 && afunda_padrao <= 0.01,
        "afunda {afunda} / {afunda_padrao}"
    );
    assert!(sobe_fina <= 0.003, "sobe {sobe_fina} com flecha 0,002");
    assert!(sobe_padrao <= 0.06, "sobe {sobe_padrao} com flecha 0,05");
}

/// I4-LAGUDO: canto côncavo raso em (12,10), terreno z = 3 + 0,4·x − 0,2·y. Mesmos limites de I4-L.
/// Medido: afunda 5,329070518200751e-15; sobe 0,0022992882705210604 (0,002) e 0,05572764347481396 (0,05).
#[test]
fn i4_lagudo_escavacao_nao_afunda_e_sobe_pouco() {
    let lagudo = [
        (0.0, 0.0),
        (20.0, 0.0),
        (20.0, 10.0),
        (12.0, 10.0),
        (4.0, 22.0),
        (0.0, 20.0),
    ];
    let (afunda, sobe_fina, pontos) = afunda_e_sobe(&lagudo, 0.4, -0.2, 0.002);
    let (afunda_padrao, sobe_padrao, _) = afunda_e_sobe(&lagudo, 0.4, -0.2, 0.05);
    eprintln!(
        "I4-LAGUDO: afunda {afunda} m, sobe {sobe_fina} m (flecha 0,002), sobe {sobe_padrao} m (flecha 0,05), {pontos} pontos"
    );
    assert!(pontos > 20_000, "pontos verificados {pontos}");
    assert!(
        afunda <= 0.01 && afunda_padrao <= 0.01,
        "afunda {afunda} / {afunda_padrao}"
    );
    assert!(sobe_fina <= 0.003, "sobe {sobe_fina} com flecha 0,002");
    assert!(sobe_padrao <= 0.06, "sobe {sobe_padrao} com flecha 0,05");
}

/// TIN plano com a caixa da sonda do diretor, (−150, −150)-(250, 250), z = z0 + gx·x + gy·y.
fn tin_caixa_sonda(z0: f64, gx: f64, gy: f64) -> Tin {
    let f = |x: f64, y: f64| Ponto3::novo(x, y, z0 + gx * x + gy * y);
    let pts = [
        f(-150.0, -150.0),
        f(250.0, -150.0),
        f(250.0, 250.0),
        f(-150.0, 250.0),
    ];
    Tin::de_triangulos(
        Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap(),
        &pts,
        &[[0, 1, 2], [0, 2, 3]],
    )
    .unwrap()
    .0
}

/// M3 (mutante, escala do leque = `giro·alcance`): cava em L com terreno z = 3 + 0,45·x + 0,1·y e
/// rocha z = −2 − 0,3·x (talude 1:1, sem transição), caixa da sonda. Há mudança de assinatura sem
/// prefixo dentro de um leque de canto convexo; o vão de cada raio extra é Δθ·alcance. Medido: 16330
/// triângulos na escavação (com o mutante M3, 16332).
#[test]
fn leque_com_mudanca_no_meio_usa_vao_de_alcance() {
    let t = tin_caixa_sonda(3.0, 0.45, 0.1);
    let r = tin_caixa_sonda(-2.0, -0.3, 0.0);
    let contorno = vec![
        Ponto2::novo(0.0, 0.0),
        Ponto2::novo(20.0, 0.0),
        Ponto2::novo(20.0, 10.0),
        Ponto2::novo(10.0, 10.0),
        Ponto2::novo(10.0, 20.0),
        Ponto2::novo(0.0, 20.0),
    ];
    let pats = [Patamar::novo("l", contorno, 0.0)];
    let mut par = ParametrosCava::com_talude(lado_i());
    par.passo = 2.0;
    par.flecha = 0.002;
    let cava = calcular_cava(&pats, &t, Some(&r), &par).unwrap();
    assert_eq!(cava.escavacao().triangulos().count(), 16330);
}

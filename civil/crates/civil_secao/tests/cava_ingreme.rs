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

/// Terreno ondulado em TIN regular de 0,5 m, como `Terr::tin` da sonda: z = z0 + gx·x + gy·y +
/// amp·sen(x/4)·cos(y/5), na grade da sonda: x ∈ [−80, 160], y ∈ [−80, 130] (os raios da faixa de
/// 200 m saem do TIN menor e a cava recusa com `ForaDoDominio`).
fn terreno_ondulado(z0: f64, gx: f64, gy: f64, amp: f64) -> Tin {
    let h = 0.5_f64;
    let (nx, ny) = (481_usize, 421_usize);
    let mut pts = Vec::with_capacity(nx * ny);
    for j in 0..ny {
        for i in 0..nx {
            let x = -80.0 + h * i as f64;
            let y = -80.0 + h * j as f64;
            let z = z0 + gx * x + gy * y + amp * (x / 4.0).sin() * (y / 5.0).cos();
            pts.push(Ponto3::novo(x, y, z));
        }
    }
    let mut faces: Vec<[u32; 3]> = Vec::with_capacity(2 * (nx - 1) * (ny - 1));
    for j in 0..ny - 1 {
        for i in 0..nx - 1 {
            let a = (j * nx + i) as u32;
            let b = a + 1;
            let c = a + nx as u32 + 1;
            let d = a + nx as u32;
            faces.push([a, b, c]);
            faces.push([a, c, d]);
        }
    }
    Tin::de_triangulos(Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap(), &pts, &faces)
        .unwrap()
        .0
}

/// I4-TRI (D13, revisão 3): triângulo (0,0)-(24,0)-(4,8) em terreno ondulado (Onda z0 3, gx 0,5, gy 0,1,
/// amp 1; TIN de 0,5 m), talude `lado_i()`, flecha 0,05. A r4 afundava 0,565 m em 10,27 m² (ponto
/// (117,95; 13,95) da sonda). O revisor mede 0,0000 com a correção de regulares a no máximo `passo`.
/// Oráculo sem campo: a própria cava com flecha 0,002 no mesmo terreno: a flecha grossa não pode baixar
/// mais de 0,02 m que a fina nos pontos de grade de 0,25 m onde as duas têm cota. Por que 0,02 e não
/// 0,01: a fina sobe até 0,0108 m acima do oráculo de campo (medido com o TIN exato na revisão 4, e com
/// o TIN de 0,5 m na rodada 4), e a grossa herda esse erro quando o leque tem regulares a no máximo
/// `passo` no alcance montado. Medido na rodada 4: no pior ponto (111; 25,75) o campo dá 60,730714; a
/// fina dá 60,741107 (sobe 0,0104) e a grossa, que na rodada 3 ficava no campo (60,731038), também dá
/// 60,741107. Então a diferença entre as duas cavas é o erro da fina, e não um afundamento da grossa.
/// Medido: 0,000636 m na rodada 4 (0,010069 m na rodada 3, com a grossa no campo e a fina acima). A r4 dá
/// 0,55 m, então o limite de 0,02 continua matando a r4.
#[test]
fn i4_tri_ondulado_escavacao_nao_afunda_contra_flecha_fina() {
    let t = terreno_ondulado(3.0, 0.5, 0.1, 1.0);
    let tri = vec![
        Ponto2::novo(0.0, 0.0),
        Ponto2::novo(24.0, 0.0),
        Ponto2::novo(4.0, 8.0),
    ];
    let pats = [Patamar::novo("tri", tri, 0.0)];
    let mut par = ParametrosCava::com_talude(lado_i());
    par.passo = 2.0;
    par.flecha = 0.05;
    let grossa = calcular_cava(&pats, &t, None, &par).unwrap();
    par.flecha = 0.002;
    let fina = calcular_cava(&pats, &t, None, &par).unwrap();
    let (mut pior, mut pontos) = (0.0_f64, 0_usize);
    // Grade de x −30 a 150 e y −30 a 70: o afunda da r4 fica em x ≈ 118, longe do triângulo.
    for i in 0..=720 {
        let x = -30.0 + 0.25 * f64::from(i);
        for j in 0..=400 {
            let y = -30.0 + 0.25 * f64::from(j);
            let p = Ponto2::novo(x, y);
            let (Some(cg), Some(cf)) = (grossa.escavacao().cota(p), fina.escavacao().cota(p))
            else {
                continue;
            };
            pontos += 1;
            pior = pior.max(cf - cg);
        }
    }
    eprintln!("I4-TRI: afunda {pior} m contra flecha 0,002, {pontos} pontos");
    assert!(pontos > 5_000, "pontos verificados {pontos}");
    assert!(pior <= 0.02, "afunda {pior} m contra a flecha 0,002");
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

/// Leque (M3, D13, D16): cava em L com terreno z = 3 + 0,45·x + 0,1·y e rocha z = −2 − 0,3·x (talude
/// 1:1, sem transição), caixa da sonda. Propriedade, não contagem: os raios regulares de cada leque de
/// canto convexo ficam a no máximo `passo` no fim do raio (Δθ·alcance). Os extras da mudança no meio
/// (vão de 0,05 m em Δθ·alcance) são medidos na unidade `leque_com_mudanca_no_meio_tem_raio_a_cada_no_maximo_cinco_centimetros_de_arco`,
/// onde mora a sequência dos raios.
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
    let comprimento_no_fim = |x: &civil_secao::RaioDaCava| {
        x.linha
            .last()
            .map_or(0.0, |p| (p.x - x.origem.x).hypot(p.y - x.origem.y))
    };
    let mut pior = 0.0_f64;
    let mut pares = 0_usize;
    for w in cava.raios().windows(2) {
        let (a, b) = (&w[0], &w[1]);
        if !(a.em_leque && b.em_leque) || a.origem.distancia(b.origem) > 1e-9 {
            continue;
        }
        let (da, db) = (a.direcao, b.direcao);
        let dtheta = (da.0 * db.1 - da.1 * db.0)
            .atan2(da.0 * db.0 + da.1 * db.1)
            .abs();
        let alcance = comprimento_no_fim(a).max(comprimento_no_fim(b));
        pares += 1;
        pior = pior.max(dtheta * alcance);
    }
    eprintln!(
        "leque: {pares} pares, maior Δθ·alcance {pior} m (passo {})",
        par.passo
    );
    assert!(pares > 40, "pares {pares}");
    assert!(pior <= par.passo + 1e-9, "Δθ·alcance {pior} m");
}

/// Direção do raio do leque (D19a, Parte 1b rodada 4). `RaioDaCava.direcao` é a direção com que a linha foi
/// montada: cada ponto da linha, depois da origem, fica sobre a semirreta da origem nessa direção. Se a
/// direção guardada vier de outra normal (com `n_prox` no lugar de `n_ant`, a linha sai girada de `giro`),
/// o produto vetorial entre o ponto e a direção não dá zero e o teste falha. Δθ entre vizinhos não pega isso.
#[test]
fn raio_do_leque_tem_a_direcao_da_linha_que_montou() {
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
    let mut conferidos = 0_usize;
    for x in cava.raios().iter().filter(|x| x.em_leque) {
        let (ux, uy) = x.direcao;
        assert!(
            (ux.hypot(uy) - 1.0).abs() <= 1e-12,
            "direção não unitária: {:?}",
            x.direcao
        );
        for p in &x.linha {
            let (dx, dy) = (p.x - x.origem.x, p.y - x.origem.y);
            let d = dx.hypot(dy);
            if d <= 1e-9 {
                continue;
            }
            conferidos += 1;
            assert!(
                (dx * uy - dy * ux).abs() <= 1e-9 * d,
                "ponto {p:?} fora da semirreta {:?} da origem {:?}",
                x.direcao,
                x.origem
            );
            assert!(dx * ux + dy * uy > 0.0, "ponto {p:?} atrás da origem");
        }
    }
    assert!(conferidos > 200, "pontos conferidos {conferidos}");
}

//! Testes do corredor: eixo reto sobre terreno plano (volume conferido pela superfície de
//! escavação), seções que se cruzam em curva fechada, triângulo nulo descartado e erro com
//! estaca e lado.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use civil_alinhamento::{EixoPlanta, ElementoPlanta, PerfilProjeto, Piv};
use civil_base::{
    ErroCivil, Estaca, Invalida, Material, Origem, Ponto2, Ponto3, Talude, TipoTalude,
};
use civil_secao::{
    AvisoCorredor, Bermas, Corredor, Lado, ParametrosLado, Revestimento, SecaoTipoCanal,
};
use civil_superficie::{Superficie, Tin};

/// Origem UTM típica: o eixo e as consultas usam coordenada local.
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

fn lado(h: f64) -> ParametrosLado {
    ParametrosLado {
        talude_rocha: Talude::novo(0.5, TipoTalude::Corte, Material::Rocha).unwrap(),
        bermas_rocha: Bermas::NENHUMA,
        largura_transicao: 0.0,
        talude_solo: Talude::novo(h, TipoTalude::Corte, Material::Solo).unwrap(),
        bermas_solo: Bermas::NENHUMA,
        talude_aterro: Talude::novo(2.0, TipoTalude::Aterro, Material::Solo).unwrap(),
    }
}

fn secao(h: f64) -> SecaoTipoCanal {
    SecaoTipoCanal::nova(4.0, lado(h), lado(h), None, 200.0).unwrap()
}

fn eixo_reto() -> EixoPlanta {
    EixoPlanta::novo(
        Estaca(0.0),
        vec![ElementoPlanta::Reta {
            a: Ponto2::novo(0.0, 0.0),
            b: Ponto2::novo(0.0, 100.0),
        }],
    )
    .unwrap()
    .0
}

fn perfil_plano(fim: f64) -> PerfilProjeto {
    PerfilProjeto::novo(vec![
        Piv {
            estaca: Estaca(0.0),
            cota: 0.0,
            curva: None,
        },
        Piv {
            estaca: Estaca(fim),
            cota: 0.0,
            curva: None,
        },
    ])
    .unwrap()
}

fn estacas(v: &[f64]) -> Vec<Estaca> {
    v.iter().map(|&e| Estaca(e)).collect()
}

/// Volume entre o plano z = `zt` e a superfície, somado triângulo a triângulo.
fn volume_abaixo_de(tin: &Tin, zt: f64) -> f64 {
    tin.triangulos()
        .map(|[a, b, c]| {
            let area = 0.5 * ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs();
            area * (zt - (a.z + b.z + c.z) / 3.0)
        })
        .sum()
}

#[test]
fn eixo_reto_terreno_plano_volume_pela_superficie() {
    // Terreno plano na cota 5, fundo na cota 0, b = 4, talude 1:1: seção de 45 m² em
    // todas as estacas. Volume em 100 m = 45 · 100 = 4500 m³, conferido pela TIN de
    // escavação (prisma entre o plano do terreno e a superfície).
    let terreno = grade(&[-300.0, 300.0], &[-50.0, 150.0], |_, _| 5.0);
    let c = Corredor::calcular(
        &eixo_reto(),
        &perfil_plano(100.0),
        &terreno,
        None,
        &secao(1.0),
        &estacas(&[0.0, 20.0, 40.0, 60.0, 80.0, 100.0]),
    )
    .unwrap();
    assert_eq!(c.secoes().len(), 6);
    for s in c.secoes() {
        assert!((s.secao.areas().corte_total - 45.0).abs() < 1e-9);
    }
    let v = volume_abaixo_de(c.escavacao(), 5.0);
    assert!((v - 4500.0).abs() < 1e-6, "volume {v}");
    assert_eq!(c.triangulos_nulos(), 0);
    // a TIN responde a cota do fundo no eixo (coordenada local)
    let z = c.escavacao().cota(Ponto2::novo(0.0, 50.0)).unwrap();
    assert!(z.abs() < 1e-9);
    // e a do talude a 4 m do eixo (para leste é a direita, eixo indo para o norte)
    let z = c.escavacao().cota(Ponto2::novo(4.0, 50.0)).unwrap();
    assert!((z - 2.0).abs() < 1e-9);
}

#[test]
fn talude_vertical_vira_talude_de_1_mm_na_tin() {
    // Talude vertical: a parede vira um talude de 1 mm em planta (`DEGRAU_TIN`) na TIN, sem
    // triângulo nulo. Volume = 4 · 5 · 100 = 2000 m³, mais a cunha de 0,5 · 0,001 · 5 = 0,0025 m²
    // por parede em 100 m, nos dois lados: 0,5 m³. Total 2000,5 m³.
    let terreno = grade(&[-300.0, 300.0], &[-50.0, 150.0], |_, _| 5.0);
    let c = Corredor::calcular(
        &eixo_reto(),
        &perfil_plano(100.0),
        &terreno,
        None,
        &secao(0.0),
        &estacas(&[0.0, 50.0, 100.0]),
    )
    .unwrap();
    assert_eq!(c.triangulos_nulos(), 0);
    let v = volume_abaixo_de(c.escavacao(), 5.0);
    assert!((v - 2000.5).abs() < 1e-6, "volume {v}");
}

#[test]
fn secoes_se_cruzam_em_curva_fechada() {
    // Curva à direita de raio 10 m; a seção vai 22 m para a direita (2 + 1·4·5): as
    // seções vizinhas se cruzam do lado de dentro.
    let (eixo, _) = EixoPlanta::novo(
        Estaca(0.0),
        vec![ElementoPlanta::Arco {
            inicio: Ponto2::novo(0.0, 0.0),
            centro: Ponto2::novo(10.0, 0.0),
            fim: Ponto2::novo(10.0, 10.0),
            horario: true,
        }],
    )
    .unwrap();
    let terreno = grade(&[-300.0, 300.0], &[-300.0, 300.0], |_, _| 5.0);
    let e = Corredor::calcular(
        &eixo,
        &perfil_plano(20.0),
        &terreno,
        None,
        &secao(4.0),
        &estacas(&[0.0, 5.0, 10.0, 15.0]),
    )
    .unwrap_err();
    assert_eq!(e.erro, ErroCivil::SecoesSeCruzam);
    assert_eq!(e.lado, Some(Lado::Direito));
    assert!(e.estaca.unwrap().metros().abs() < 1e-9);
    assert!((e.outra_estaca.unwrap().metros() - 5.0).abs() < 1e-9);
}

#[test]
fn curva_aberta_nao_cruza() {
    // Raio 200 m e seção de 7 m para cada lado: nada se cruza.
    let (eixo, _) = EixoPlanta::novo(
        Estaca(0.0),
        vec![ElementoPlanta::Arco {
            inicio: Ponto2::novo(0.0, 0.0),
            centro: Ponto2::novo(200.0, 0.0),
            fim: Ponto2::novo(200.0, 200.0),
            horario: true,
        }],
    )
    .unwrap();
    let terreno = grade(&[-400.0, 400.0], &[-400.0, 400.0], |_, _| 5.0);
    let c = Corredor::calcular(
        &eixo,
        &perfil_plano(320.0),
        &terreno,
        None,
        &secao(1.0),
        &estacas(&[0.0, 20.0, 40.0, 60.0]),
    )
    .unwrap();
    assert_eq!(c.secoes().len(), 4);
}

#[test]
fn talude_nao_fecha_com_estaca_e_lado() {
    // Para y > 50 o terreno sobe 2 m por metro à direita (mais que o talude 1:1): a estaca
    // 60 não fecha do lado direito. As estacas 0 a 40 ficam no trecho plano.
    let terreno = grade(
        &[-300.0, 0.0, 300.0],
        &[-50.0, 45.0, 55.0, 150.0],
        |x, y| {
            if x > 0.0 && y > 50.0 {
                5.0 + 2.0 * x
            } else {
                5.0
            }
        },
    );
    let e = Corredor::calcular(
        &eixo_reto(),
        &perfil_plano(100.0),
        &terreno,
        None,
        &secao(1.0),
        &estacas(&[0.0, 20.0, 40.0, 60.0, 80.0]),
    )
    .unwrap_err();
    assert_eq!(e.erro, ErroCivil::TaludeNaoFecha);
    assert_eq!(e.lado, Some(Lado::Direito));
    assert!((e.estaca.unwrap().metros() - 60.0).abs() < 1e-9);
    assert!(e.outra_estaca.is_none());
    assert!(e.to_string().contains("60.000"));
}

#[test]
fn rocha_com_outra_origem_e_corte_por_material() {
    // Rocha numa TIN com outra origem (deslocada de (100; 50) m), plana em x e inclinada
    // em y: z = 3 + 0,02·y (y local do terreno). Terreno 5.
    // Estaca 0 (y = 0, rocha 3): rocha 0,5H:1V de (2;0) a (3,5;3); sem transição; solo
    // 1:1 de (3,5;3) a (5,5;5). Meia largura 2 + z/2 em [0,3] (8,25) e 0,5 + z em [3,5]
    // (9): total 34,5; rocha 16,5.
    // Estaca 100 (y = 100, rocha 5 = T): rocha até o terreno, (2;0) a (4,5;5).
    // Meia ∫0^5 (2 + z/2) = 16,25: total 32,5, tudo rocha.
    // (Sem a conversão de origem a estaca 0 leria a rocha em y = 50: cota 4, total 33.)
    let terreno = grade(&[-300.0, 300.0], &[-50.0, 150.0], |_, _| 5.0);
    let o2 = Origem::nova(Ponto2::novo(500_100.0, 7_000_050.0)).unwrap();
    let pts: Vec<Ponto3> = [
        (-300.0, -50.0),
        (300.0, -50.0),
        (300.0, 150.0),
        (-300.0, 150.0),
    ]
    .iter()
    .map(|&(x, y)| Ponto3::novo(x + 500_000.0, y + 7_000_000.0, 3.0 + 0.02 * y))
    .collect();
    let rocha = Tin::de_triangulos(o2, &pts, &[[0, 1, 2], [0, 2, 3]])
        .unwrap()
        .0;
    let c = Corredor::calcular(
        &eixo_reto(),
        &perfil_plano(100.0),
        &terreno,
        Some(&rocha),
        &secao(1.0),
        &estacas(&[0.0, 100.0]),
    )
    .unwrap();
    let a = c.secoes()[0].secao.areas();
    assert!((a.corte_total - 34.5).abs() < 1e-9, "{}", a.corte_total);
    assert!((a.corte_rocha - 16.5).abs() < 1e-9, "{}", a.corte_rocha);
    let a = c.secoes()[1].secao.areas();
    assert!((a.corte_total - 32.5).abs() < 1e-9, "{}", a.corte_total);
    assert!((a.corte_rocha - 32.5).abs() < 1e-9, "{}", a.corte_rocha);
}

#[test]
fn secoes_de_lados_opostos_que_se_sobrepoem_em_espiral() {
    // Eixo: reta x = 0 (y 0→100), arco R20 horário até (40;100), reta x = 40 descendo até
    // y = 50, arco R15 horário (centro (25;50)) até (10;50), reta x = 10 subindo até 80.
    // Seções de 7 m para cada lado (b = 4, 1:1, terreno 5) a cada 5 m.
    // Nenhuma seção cruza outra (as retas x = 0 e x = 10 dão seções paralelas em y
    // diferentes), mas as faixas da TIN se sobrepõem: o lado direito da reta x = 0 vai até
    // x = 7 e o lado esquerdo (externo) do arco R15 desce a x = 25 − 22 = 3.
    // Primeira sobreposição (menor estaca): a faixa direita entre as estacas 35 e 40 (y de
    // 35 a 40, x de 0 a 7) com a faixa esquerda do arco entre as estacas 250 e 255, cujas
    // pontas externas (raio 22) são (7,66; 36,46) e (4,20; 42,84): em y = 38 a corda passa
    // em x = 6,82 < 7. Antes da estaca 35 nada se toca (a corda 245–250 fica em x ≥ 7,66).
    let e = vec![
        ElementoPlanta::Reta {
            a: Ponto2::novo(0.0, 0.0),
            b: Ponto2::novo(0.0, 100.0),
        },
        ElementoPlanta::Arco {
            inicio: Ponto2::novo(0.0, 100.0),
            centro: Ponto2::novo(20.0, 100.0),
            fim: Ponto2::novo(40.0, 100.0),
            horario: true,
        },
        ElementoPlanta::Reta {
            a: Ponto2::novo(40.0, 100.0),
            b: Ponto2::novo(40.0, 50.0),
        },
        ElementoPlanta::Arco {
            inicio: Ponto2::novo(40.0, 50.0),
            centro: Ponto2::novo(25.0, 50.0),
            fim: Ponto2::novo(10.0, 50.0),
            horario: true,
        },
        ElementoPlanta::Reta {
            a: Ponto2::novo(10.0, 50.0),
            b: Ponto2::novo(10.0, 80.0),
        },
    ];
    let (eixo, _) = EixoPlanta::novo(Estaca(0.0), e).unwrap();
    let total = 100.0 + std::f64::consts::PI * 35.0 + 80.0;
    let terreno = grade(&[-150.0, 200.0], &[-150.0, 300.0], |_, _| 5.0);
    let mut est = Vec::new();
    let mut s = 0.0;
    while s < total - 0.01 {
        est.push(s);
        s += 5.0;
    }
    let e = Corredor::calcular(
        &eixo,
        &perfil_plano(total),
        &terreno,
        None,
        &secao(1.0),
        &estacas(&est),
    )
    .unwrap_err();
    assert_eq!(e.erro, ErroCivil::SecoesSeCruzam);
    assert_eq!(e.lado, Some(Lado::Direito));
    assert!((e.estaca.unwrap().metros() - 35.0).abs() < 1e-9, "{e}");
    assert!(
        (e.outra_estaca.unwrap().metros() - 250.0).abs() < 1e-9,
        "{e}"
    );
}

#[test]
fn corredor_com_revestimento_cunha_na_superficie() {
    // Terreno 5, b = 4, 1:1, revestimento 0,5 até 3: seção de 45 + 1,75 + 7k = 51,699748 m²
    // (k = 0,5·√2). A TIN usa a envoltória inferior de E, que inclui a cunha sobre o topo
    // do revestimento: e²/sen 2θ = 0,25 por lado. Volume pela TIN em 100 m =
    // (51,699748 + 0,5)·100 = 5219,9748 m³. Aviso de cunha em cada estaca e lado (6).
    // Com o trecho vertical afastado 1 mm na TIN (tol::DEGRAU_TIN), o volume ganha ≈ 0,2 m³.
    let k = 0.5 * 2.0_f64.sqrt();
    let terreno = grade(&[-300.0, 300.0], &[-50.0, 150.0], |_, _| 5.0);
    let sec = SecaoTipoCanal::nova(
        4.0,
        lado(1.0),
        lado(1.0),
        Some(Revestimento {
            espessura_fundo: 0.5,
            espessura_taludes: 0.5,
            altura: 3.0,
            material: "concreto".into(),
        }),
        200.0,
    )
    .unwrap();
    let c = Corredor::calcular(
        &eixo_reto(),
        &perfil_plano(100.0),
        &terreno,
        None,
        &sec,
        &estacas(&[0.0, 50.0, 100.0]),
    )
    .unwrap();
    let area = 45.0 + 1.75 + 7.0 * k;
    for s in c.secoes() {
        assert!((s.secao.areas().corte_total - area).abs() < 1e-9);
        assert!((s.secao.area_cunha_tin_total() - 0.5).abs() < 1e-9);
    }
    let v = volume_abaixo_de(c.escavacao(), 5.0);
    assert!(
        (v - ((area + 0.5) * 100.0 + 0.2)).abs() < 1e-3,
        "volume {v}"
    );
    let av = c.avisos();
    assert_eq!(av.len(), 6, "{av:?}");
    for (i, a) in av.iter().enumerate() {
        let AvisoCorredor::CunhaNaSuperficie { estaca, lado, area } = *a else {
            panic!("aviso inesperado {a:?}");
        };
        assert!((estaca.metros() - [0.0, 50.0, 100.0][i / 2]).abs() < 1e-9);
        assert_eq!(lado, [Lado::Esquerdo, Lado::Direito][i % 2]);
        assert!((area - 0.25).abs() < 1e-9);
    }
}

#[test]
fn ligacao_entre_secoes_com_numero_de_bermas_diferente() {
    // Terreno z = 3 + 0,4·y. Bermas a cada 4 m com 2 m. Lado direito:
    // estaca 0 (T = 3): A = a0 (0;0;0), a1 (2;0;0), a2 (5;0;3); comprimentos 2 e 3√2,
    //   relativas 0; 0,32037; 1.
    // estaca 10 (T = 7): B = b0 (0;10;0), b1 (2;10;0), b2 (6;10;4), b3 (8;10;4), b4 (11;10;7);
    //   comprimentos 2, 4√2, 2, 3√2 (total 13,8995), relativas 0; 0,14389; 0,55087;
    //   0,69477; 1.
    // Avanço pela menor relativa: B (a0 b1 b0), A (a0 a1 b1), B (a1 b2 b1), B (a1 b3 b2),
    // empate 1 = 1 → A (a1 a2 b3), B (a2 b4 b3).
    // O ponto (6,5; 9,5) cai no triângulo a1 b2 b3, plano z = 0,4·y → cota 3,8.
    // (Com distâncias absolutas, A acaba em 6,24 < 7,66 e B faz leque em a2: o ponto cairia
    // em a2 b2 b3, plano z = 3 + 0,1·y → 3,95.)
    let terreno = grade(&[-300.0, 300.0], &[-50.0, 150.0], |_, y| 3.0 + 0.4 * y);
    let mut l = lado(1.0);
    l.bermas_solo = Bermas {
        altura: 4.0,
        largura: 2.0,
    };
    let sec = SecaoTipoCanal::nova(4.0, l, l, None, 200.0).unwrap();
    let c = Corredor::calcular(
        &eixo_reto(),
        &perfil_plano(100.0),
        &terreno,
        None,
        &sec,
        &estacas(&[0.0, 10.0]),
    )
    .unwrap();
    assert_eq!(
        c.secoes()[0].secao.linha_de_superficie(Lado::Direito).len(),
        3
    );
    assert_eq!(
        c.secoes()[1].secao.linha_de_superficie(Lado::Direito).len(),
        5
    );
    let z = c.escavacao().cota(Ponto2::novo(6.5, 9.5)).unwrap();
    assert!((z - 3.8).abs() < 1e-9, "cota {z}");
}

#[test]
fn terreno_com_buraco_usa_o_trecho_que_contem_o_eixo() {
    // Terreno 5 em duas peças: x de −300 a −100 e de −50 a 300 (buraco entre −100 e −50).
    // A normal na estaca corta primeiro a peça da esquerda (afastamento −200 a −100), que
    // não contém o eixo; vale a segunda (−50 a 200). Seção de 45 m².
    let o = origem().ponto();
    let mut pts = Vec::new();
    let mut faces = Vec::new();
    for (x0, x1) in [(-300.0, -100.0), (-50.0, 300.0)] {
        let i = pts.len() as u32;
        for (x, y) in [(x0, -50.0), (x1, -50.0), (x1, 150.0), (x0, 150.0)] {
            pts.push(Ponto3::novo(x + o.x, y + o.y, 5.0));
        }
        faces.push([i, i + 1, i + 2]);
        faces.push([i, i + 2, i + 3]);
    }
    let terreno = Tin::de_triangulos(origem(), &pts, &faces).unwrap().0;
    let c = Corredor::calcular(
        &eixo_reto(),
        &perfil_plano(100.0),
        &terreno,
        None,
        &secao(1.0),
        &estacas(&[0.0, 100.0]),
    )
    .unwrap();
    assert!((c.secoes()[0].secao.areas().corte_total - 45.0).abs() < 1e-9);
}

#[test]
fn erros_de_entrada_do_corredor() {
    let terreno = grade(&[-300.0, 300.0], &[-50.0, 150.0], |_, _| 5.0);
    let calc = |es: &[f64]| {
        Corredor::calcular(
            &eixo_reto(),
            &perfil_plano(50.0),
            &terreno,
            None,
            &secao(1.0),
            &estacas(es),
        )
    };
    let e = calc(&[]).unwrap_err();
    assert_eq!(
        e.erro,
        ErroCivil::EntradaInvalida(Invalida::ElementosInsuficientes)
    );
    assert!(e.estaca.is_none());
    let e = calc(&[20.0, 10.0]).unwrap_err();
    assert_eq!(
        e.erro,
        ErroCivil::EntradaInvalida(Invalida::EstacasNaoCrescentes)
    );
    let e = calc(&[0.0, f64::NAN]).unwrap_err();
    assert_eq!(
        e.erro,
        ErroCivil::EntradaInvalida(Invalida::EstacasNaoCrescentes)
    );
    // estaca 80 fora do perfil (que vai até 50)
    let e = calc(&[0.0, 80.0]).unwrap_err();
    assert!(matches!(e.erro, ErroCivil::ForaDoDominio(_)));
    assert!((e.estaca.unwrap().metros() - 80.0).abs() < 1e-9);
}

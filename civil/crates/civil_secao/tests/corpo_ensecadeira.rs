//! Corpo 3D por zona da ensecadeira, com corredores reais (`CorredorEnsecadeira::calcular`):
//! casos C1, C2, C6 (arco), C6b, C6c, C6d e C7 do protótipo, fechamento de todas as malhas e
//! propriedade (Σ volume por material contra a semissoma feita no teste) nos corredores de
//! T11, T12 e limpeza/trincheira.
//!
//! Os casos com polígonos sintéticos (C3, C4, C5, C8) estão nos testes do próprio módulo
//! `corpo_ensecadeira.rs`, porque o construtor de `SecaoEnsecadeira` não é público.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use civil_alinhamento::{EixoPlanta, ElementoPlanta, PerfilProjeto, Piv};
use civil_base::{Estaca, Origem, Ponto2, Ponto3};
use civil_secao::{
    CorpoZona, CorposEnsecadeira, CorredorEnsecadeira, CristaEnsecadeira, MalhaFechada,
    ParametrosEnsecadeira, SecaoTipoEnsecadeira, TipoCorpo, TrincheiraEnsecadeira, ZonaEnsecadeira,
    corpos_por_zona, corpos_por_zona_limitado, malha_fechada, volume_malha,
};
use civil_superficie::Tin;

/// Tolerância relativa dos casos com gabarito (protótipo).
const REL: f64 = 1e-9;
/// Tolerância da propriedade por material (regra D5, 0,5 %).
const REL_PROPRIEDADE: f64 = 0.005;

fn origem() -> Origem {
    Origem::nova(Ponto2::novo(500_000.0, 7_000_000.0)).unwrap()
}

fn tin_plano(z: f64) -> Tin {
    let o = origem().ponto();
    let meio = 300.0;
    let pts = [
        Ponto3::novo(o.x - meio, o.y - meio, z),
        Ponto3::novo(o.x + meio, o.y - meio, z),
        Ponto3::novo(o.x + meio, o.y + meio, z),
        Ponto3::novo(o.x - meio, o.y + meio, z),
    ];
    Tin::de_triangulos(origem(), &pts, &[[0, 1, 2], [0, 2, 3]])
        .unwrap()
        .0
}

fn eixo_reto_100m() -> EixoPlanta {
    let seg = ElementoPlanta::Reta {
        a: Ponto2::novo(0.0, 0.0),
        b: Ponto2::novo(0.0, 100.0),
    };
    EixoPlanta::novo(Estaca(0.0), vec![seg]).unwrap().0
}

/// Arco de raio 200 e comprimento 100 m, saindo de (0, 0) para +x. Curva à esquerda se
/// `horario` for falso (centro em (0, R)); à direita, se verdadeiro (centro em (0, -R)).
fn eixo_arco_200(horario: bool) -> EixoPlanta {
    let r = 200.0;
    let t = 100.0 / r;
    let (centro, fim) = if horario {
        (
            Ponto2::novo(0.0, -r),
            Ponto2::novo(r * t.sin(), -(r - r * t.cos())),
        )
    } else {
        (
            Ponto2::novo(0.0, r),
            Ponto2::novo(r * t.sin(), r - r * t.cos()),
        )
    };
    let arco = ElementoPlanta::Arco {
        inicio: Ponto2::novo(0.0, 0.0),
        centro,
        fim,
        horario,
    };
    EixoPlanta::novo(Estaca(0.0), vec![arco]).unwrap().0
}

fn perfil_linear(z0: f64, z1: f64) -> PerfilProjeto {
    PerfilProjeto::novo(vec![
        Piv {
            estaca: Estaca(0.0),
            cota: z0,
            curva: None,
        },
        Piv {
            estaca: Estaca(100.0),
            cota: z1,
            curva: None,
        },
    ])
    .unwrap()
}

/// Ensecadeira de trapézio: crista de 4 m, taludes 1:1, casca "casca" sobre o terreno.
fn tipo_trapezio(crista: CristaEnsecadeira, afastamento: f64) -> SecaoTipoEnsecadeira {
    SecaoTipoEnsecadeira::nova(ParametrosEnsecadeira {
        nome: "Ensecadeira trapézio".to_string(),
        crista,
        largura_crista: 4.0,
        afastamento_crista: afastamento,
        talude_montante: 1.0,
        talude_jusante: 1.0,
        material_casca: "casca".to_string(),
        zonas: vec![],
        espessura_limpeza: 0.0,
        trincheira: None,
        faixa_busca: 200.0,
    })
    .unwrap()
}

/// Corpos do resultado, com a garantia de que não houve aviso.
fn estacas(valores: &[f64]) -> Vec<Estaca> {
    valores.iter().map(|&s| Estaca(s)).collect()
}

fn passo_20() -> Vec<Estaca> {
    estacas(&[0.0, 20.0, 40.0, 60.0, 80.0, 100.0])
}

fn passo_5() -> Vec<Estaca> {
    (0..=20).map(|i| Estaca(f64::from(i) * 5.0)).collect()
}

/// Confere: todas as malhas fechadas, volumes positivos e soma igual ao gabarito.
fn verifica(corpos: &[CorpoZona], esperado: f64, rotulo: &str) {
    assert!(
        corpos.iter().all(|c| malha_fechada(&c.malha)),
        "{rotulo}: há malha aberta"
    );
    assert!(
        corpos.iter().all(|c| volume_malha(&c.malha) > 0.0),
        "{rotulo}: há volume não positivo"
    );
    for c in corpos {
        for &t in &c.malha.triangulos {
            assert!(
                area_3d(&c.malha, t) > 1e-9,
                "{rotulo}: triângulo degenerado"
            );
        }
    }
    let total: f64 = corpos.iter().map(|c| volume_malha(&c.malha)).sum();
    assert!(
        (total - esperado).abs() <= esperado.abs() * REL,
        "{rotulo}: medido = {total:.10}, esperado = {esperado:.10}"
    );
}

fn corredor(
    tipo: &SecaoTipoEnsecadeira,
    eixo: &EixoPlanta,
    perfil: Option<&PerfilProjeto>,
    rocha: Option<&Tin>,
    estacas: &[Estaca],
) -> CorredorEnsecadeira {
    CorredorEnsecadeira::calcular(eixo, perfil, &tin_plano(0.0), rocha, tipo, estacas).unwrap()
}

#[test]
fn c1_prisma_reto_2100() {
    let tipo = tipo_trapezio(CristaEnsecadeira::CotaFixa(3.0), 0.0);
    let c = corredor(&tipo, &eixo_reto_100m(), None, None, &passo_20());
    let corpos = sem_avisos(corpos_por_zona(&c));
    verifica(&corpos, 2100.0, "C1");
    assert_eq!(corpos.len(), 1);
    assert_eq!(corpos[0].tipo, TipoCorpo::Ligado);
}

#[test]
fn c2_altura_linear_3233_3333() {
    let tipo = tipo_trapezio(CristaEnsecadeira::Perfil("Linear".to_string()), 0.0);
    let perfil = perfil_linear(3.0, 5.0);
    let c = corredor(&tipo, &eixo_reto_100m(), Some(&perfil), None, &passo_20());
    let corpos = sem_avisos(corpos_por_zona(&c));
    verifica(&corpos, 3_233.333_333_333_3, "C2");
    assert_eq!(corpos.len(), 1);
}

#[test]
fn c6_arco_r200_centrado_pappus_seno_sobre_teta() {
    let tipo = tipo_trapezio(CristaEnsecadeira::CotaFixa(3.0), 0.0);
    let c = corredor(&tipo, &eixo_arco_200(false), None, None, &passo_5());
    let corpos = sem_avisos(corpos_por_zona(&c));
    verifica(&corpos, 2_099.781_256_835_836, "C6");
}

#[test]
fn c6b_arco_r200_secao_deslocada_para_o_centro() {
    // Curva à esquerda: afastamento negativo é à esquerda, ou seja, para o centro.
    let tipo = tipo_trapezio(CristaEnsecadeira::CotaFixa(3.0), -6.0);
    let c = corredor(&tipo, &eixo_arco_200(false), None, None, &passo_5());
    let corpos = sem_avisos(corpos_por_zona(&c));
    verifica(&corpos, 2_036.787_819_130_760_7, "C6b");
}

#[test]
fn c6c_arco_para_o_outro_lado_mesmo_volume() {
    // Curva à direita com a seção centrada: o volume é o mesmo, com corpos positivos.
    let tipo = tipo_trapezio(CristaEnsecadeira::CotaFixa(3.0), 0.0);
    let c = corredor(&tipo, &eixo_arco_200(true), None, None, &passo_5());
    let corpos = sem_avisos(corpos_por_zona(&c));
    verifica(&corpos, 2_099.781_256_835_836, "C6c");
}

#[test]
fn c6d_arco_para_o_outro_lado_secao_deslocada_para_fora() {
    // Curva à direita; afastamento -6 é à esquerda, para fora do centro: (1 + 6/R) · k · A · L.
    // Conta à mão: 21 · 100 · 1,03 · sen(0,025)/0,025 = 2162,774694540911.
    let tipo = tipo_trapezio(CristaEnsecadeira::CotaFixa(3.0), -6.0);
    let c = corredor(&tipo, &eixo_arco_200(true), None, None, &passo_5());
    let corpos = sem_avisos(corpos_por_zona(&c));
    verifica(&corpos, 2_162.774_694_540_911, "C6d");
}

#[test]
fn c7_duas_estacas_420() {
    let tipo = tipo_trapezio(CristaEnsecadeira::CotaFixa(3.0), 0.0);
    let c = corredor(&tipo, &eixo_reto_100m(), None, None, &estacas(&[0.0, 20.0]));
    let corpos = sem_avisos(corpos_por_zona(&c));
    verifica(&corpos, 420.0, "C7");
    assert_eq!(corpos.len(), 1);
}

/// Σ volume por material contra a semissoma Σ (A_k + A_{k+1})/2 · (s_{k+1} − s_k), feita aqui.
fn propriedade(c: &CorredorEnsecadeira, rotulo: &str) {
    propriedade_com(c, rotulo, REL_PROPRIEDADE);
}

fn propriedade_com(c: &CorredorEnsecadeira, rotulo: &str, tolerancia: f64) {
    let corpos = sem_avisos(corpos_por_zona(c));
    assert!(
        corpos.iter().all(|x| malha_fechada(&x.malha)),
        "{rotulo}: há malha aberta"
    );
    let secoes = c.secoes();
    let mut materiais: Vec<String> = Vec::new();
    for s in secoes {
        for a in s.secao.areas_materiais() {
            if !materiais.contains(&a.material) {
                materiais.push(a.material.clone());
            }
        }
    }
    assert!(!materiais.is_empty(), "{rotulo}: nenhum material");
    for material in &materiais {
        let mut semissoma = 0.0;
        for par in secoes.windows(2) {
            if let [a, b] = par {
                semissoma += 0.5
                    * (a.secao.area_material(material) + b.secao.area_material(material))
                    * (b.estaca.metros() - a.estaca.metros());
            }
        }
        let volume: f64 = corpos
            .iter()
            .filter(|x| &x.material == material)
            .map(|x| volume_malha(&x.malha))
            .sum();
        assert!(
            (volume - semissoma).abs() <= semissoma.abs() * tolerancia,
            "{rotulo} material {material}: volume = {volume:.6}, semissoma = {semissoma:.6}"
        );
    }
}

#[test]
fn propriedade_t11_prisma_reto_100m() {
    let tipo = SecaoTipoEnsecadeira::nova(ParametrosEnsecadeira {
        nome: "Ensecadeira T11".to_string(),
        crista: CristaEnsecadeira::CotaFixa(10.0),
        largura_crista: 6.0,
        afastamento_crista: 0.0,
        talude_montante: 2.0,
        talude_jusante: 1.5,
        material_casca: "enrocamento".to_string(),
        zonas: vec![ZonaEnsecadeira {
            nome: "nucleo".to_string(),
            material: "nucleo".to_string(),
            afastamento: 0.0,
            largura_topo: 3.0,
            rebaixo_topo: 0.0,
            talude_montante: 0.5,
            talude_jusante: 0.5,
        }],
        espessura_limpeza: 0.0,
        trincheira: None,
        faixa_busca: 200.0,
    })
    .unwrap();
    let rocha = tin_plano(-3.5);
    let c = corredor(&tipo, &eixo_reto_100m(), None, Some(&rocha), &passo_20());
    propriedade(&c, "T11");
}

#[test]
fn propriedade_t12_perfil_inclinado() {
    let tipo = SecaoTipoEnsecadeira::nova(ParametrosEnsecadeira {
        nome: "Ensecadeira T12".to_string(),
        crista: CristaEnsecadeira::Perfil("CristaInclinada".to_string()),
        largura_crista: 6.0,
        afastamento_crista: 0.0,
        talude_montante: 2.0,
        talude_jusante: 1.5,
        material_casca: "enrocamento".to_string(),
        zonas: vec![],
        espessura_limpeza: 0.0,
        trincheira: None,
        faixa_busca: 200.0,
    })
    .unwrap();
    let perfil = perfil_linear(10.0, 11.0);
    let c = corredor(&tipo, &eixo_reto_100m(), Some(&perfil), None, &passo_20());
    propriedade(&c, "T12");
}

#[test]
fn propriedade_limpeza_e_trincheira() {
    let tipo = SecaoTipoEnsecadeira::nova(ParametrosEnsecadeira {
        nome: "Ensecadeira T5".to_string(),
        crista: CristaEnsecadeira::CotaFixa(10.0),
        largura_crista: 6.0,
        afastamento_crista: 0.0,
        talude_montante: 2.0,
        talude_jusante: 1.5,
        material_casca: "enrocamento".to_string(),
        zonas: vec![ZonaEnsecadeira {
            nome: "nucleo".to_string(),
            material: "nucleo".to_string(),
            afastamento: 0.0,
            largura_topo: 3.0,
            rebaixo_topo: 0.0,
            talude_montante: 0.5,
            talude_jusante: 0.5,
        }],
        espessura_limpeza: 0.5,
        trincheira: Some(TrincheiraEnsecadeira {
            largura_fundo: 4.0,
            talude: 1.0,
            afastamento: 0.0,
            material: "nucleo".to_string(),
        }),
        faixa_busca: 200.0,
    })
    .unwrap();
    let rocha = tin_plano(-3.5);
    let c = corredor(&tipo, &eixo_reto_100m(), None, Some(&rocha), &passo_20());
    propriedade(&c, "limpeza e trincheira");
}

/// Corpos do resultado, com a garantia de que não houve aviso.
fn sem_avisos(r: CorposEnsecadeira) -> Vec<CorpoZona> {
    assert!(r.avisos.is_empty(), "avisos: {:?}", r.avisos);
    r.corpos
}

/// Área de um triângulo 3D (metade da norma do produto vetorial).
fn area_3d(m: &MalhaFechada, t: [usize; 3]) -> f64 {
    let [a, b, c] = t;
    let (p, q, r) = (m.vertices[a], m.vertices[b], m.vertices[c]);
    let u = (q.x - p.x, q.y - p.y, q.z - p.z);
    let v = (r.x - p.x, r.y - p.y, r.z - p.z);
    let (x, y, z) = (
        u.1 * v.2 - u.2 * v.1,
        u.2 * v.0 - u.0 * v.2,
        u.0 * v.1 - u.1 * v.0,
    );
    0.5 * (x * x + y * y + z * z).sqrt()
}

fn sem_triangulo_degenerado(corpos: &[CorpoZona]) {
    for c in corpos {
        for &t in &c.malha.triangulos {
            assert!(
                area_3d(&c.malha, t) > 1e-9,
                "triângulo degenerado {t:?} em {}",
                c.material
            );
        }
    }
}

/// TIN em grade, z = fz(x, y) em coordenadas locais (x, y) a partir da origem (como `rev_dump.rs`).
fn tin_grade(
    origem: Origem,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    n: usize,
    fz: &dyn Fn(f64, f64) -> f64,
) -> Tin {
    let o = origem.ponto();
    let mut pts = Vec::new();
    for j in 0..=n {
        for i in 0..=n {
            let x = x0 + (x1 - x0) * i as f64 / n as f64;
            let y = y0 + (y1 - y0) * j as f64 / n as f64;
            pts.push(Ponto3::novo(o.x + x, o.y + y, fz(x, y)));
        }
    }
    let mut faces = Vec::new();
    let w = (n + 1) as u32;
    for j in 0..n as u32 {
        for i in 0..n as u32 {
            let a = j * w + i;
            faces.push([a, a + 1, a + w + 1]);
            faces.push([a, a + w + 1, a + w]);
        }
    }
    Tin::de_triangulos(origem, &pts, &faces).unwrap().0
}

/// Ensecadeira dos corredores reais do revisor (`rev_dump.rs`, `tipo_completo`).
fn tipo_completo(
    crista: f64,
    nucleo: bool,
    limpeza: f64,
    trincheira: bool,
) -> SecaoTipoEnsecadeira {
    SecaoTipoEnsecadeira::nova(ParametrosEnsecadeira {
        nome: "rev".to_string(),
        crista: CristaEnsecadeira::CotaFixa(crista),
        largura_crista: 6.0,
        afastamento_crista: 0.0,
        talude_montante: 2.0,
        talude_jusante: 1.5,
        material_casca: "enrocamento".to_string(),
        zonas: if nucleo {
            vec![ZonaEnsecadeira {
                nome: "nucleo".to_string(),
                material: "nucleo".to_string(),
                afastamento: 0.0,
                largura_topo: 3.0,
                rebaixo_topo: 0.0,
                talude_montante: 0.5,
                talude_jusante: 0.5,
            }]
        } else {
            vec![]
        },
        espessura_limpeza: limpeza,
        trincheira: if trincheira {
            Some(TrincheiraEnsecadeira {
                largura_fundo: 4.0,
                talude: 1.0,
                afastamento: 0.0,
                material: "nucleo".to_string(),
            })
        } else {
            None
        },
        faixa_busca: 200.0,
    })
    .unwrap()
}

/// Estacas de `a` a `b` a cada `d` (como `rev_dump.rs`, `passo`).
fn passo_de(a: f64, b: f64, d: f64) -> Vec<f64> {
    let n = ((b - a) / d).round() as usize;
    (0..=n).map(|i| a + d * i as f64).collect()
}

fn eixo_reta(a: (f64, f64), b: (f64, f64)) -> EixoPlanta {
    let seg = ElementoPlanta::Reta {
        a: Ponto2::novo(a.0, a.1),
        b: Ponto2::novo(b.0, b.1),
    };
    EixoPlanta::novo(Estaca(0.0), vec![seg]).unwrap().0
}

/// Terreno ondulado (rio) e rocha de R1 e R2 (`rev_dump.rs`).
fn terreno_ondulado() -> (Tin, Tin) {
    let orig = origem();
    let ond =
        |x: f64, y: f64| 0.02 * x.abs() + 1.5 * (y / 23.0).sin() + 0.8 * (x / 7.0 + y / 31.0).cos();
    let terreno = tin_grade(orig, -400.0, -400.0, 400.0, 400.0, 80, &ond);
    let rocha = tin_grade(orig, -400.0, -400.0, 400.0, 400.0, 40, &|x, y| {
        -4.0 + 1.2 * (y / 17.0).sin() - 0.01 * x
    });
    (terreno, rocha)
}

fn contagem_ligados(corpos: &[CorpoZona], material: &str) -> (usize, usize) {
    let ligados = corpos
        .iter()
        .filter(|c| c.material == material && c.tipo == TipoCorpo::Ligado)
        .count();
    let blocos = corpos
        .iter()
        .filter(|c| c.material == material && c.tipo == TipoCorpo::Bloco)
        .count();
    (ligados, blocos)
}

/// R1 (revisor): reta de -100 a 200 sobre terreno ondulado, núcleo, limpeza e trincheira.
#[test]
fn real_r1_terreno_ondulado_liga_e_propriedade() {
    let (terreno, rocha) = terreno_ondulado();
    let reto = eixo_reta((0.0, -100.0), (0.0, 200.0));
    let tipo = tipo_completo(10.0, true, 0.5, true);
    let est = estacas(&passo_de(0.0, 300.0, 10.0));
    let c = CorredorEnsecadeira::calcular(
        &reto,
        None::<&PerfilProjeto>,
        &terreno,
        Some(&rocha),
        &tipo,
        &est,
    )
    .unwrap();
    let corpos = sem_avisos(corpos_por_zona(&c));
    assert!(corpos.iter().all(|c| malha_fechada(&c.malha)));
    sem_triangulo_degenerado(&corpos);
    assert_eq!(contagem_ligados(&corpos, "enrocamento"), (2, 0));
    assert_eq!(contagem_ligados(&corpos, "nucleo").0, 1);
    propriedade_com(&c, "R1", REL_PROPRIEDADE);
}

/// R4 (revisor): morro transversal; a casca divide em montante e jusante.
#[test]
fn real_r4_morro_casca_divide_e_propriedade() {
    let orig = origem();
    let morro =
        |x: f64, y: f64| 9.5 * (-(y - 60.0).powi(2) / 400.0).exp() * (-(x * x) / 2000.0).exp();
    let terreno = tin_grade(orig, -400.0, -400.0, 400.0, 400.0, 160, &morro);
    let reto = eixo_reta((0.0, -100.0), (0.0, 200.0));
    let tipo = tipo_completo(10.0, true, 0.0, false);
    let est = estacas(&passo_de(0.0, 200.0, 5.0));
    let c =
        CorredorEnsecadeira::calcular(&reto, None::<&PerfilProjeto>, &terreno, None, &tipo, &est)
            .unwrap();
    let corpos = sem_avisos(corpos_por_zona(&c));
    assert!(corpos.iter().all(|c| malha_fechada(&c.malha)));
    sem_triangulo_degenerado(&corpos);
    let ligados = corpos
        .iter()
        .filter(|c| c.tipo == TipoCorpo::Ligado)
        .count();
    assert_eq!(ligados, 9);
    propriedade_com(&c, "R4", REL_PROPRIEDADE);
}

/// Caixa (mínimo e máximo por eixo) de um triângulo da malha.
fn caixa_do_triangulo(m: &MalhaFechada, t: [usize; 3]) -> ([f64; 3], [f64; 3]) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for k in t {
        let p = m.vertices[k];
        for (e, v) in [p.x, p.y, p.z].into_iter().enumerate() {
            lo[e] = lo[e].min(v);
            hi[e] = hi[e].max(v);
        }
    }
    (lo, hi)
}

/// O segmento `p0 p1` cruza o interior do triângulo `abc` (estrito; só para os testes, como
/// `_seg_tri` do oráculo do revisor).
fn segmento_cruza_triangulo(
    p0: [f64; 3],
    p1: [f64; 3],
    a: [f64; 3],
    b: [f64; 3],
    c: [f64; 3],
) -> bool {
    let eps = 1e-9;
    let sub = |u: [f64; 3], w: [f64; 3]| [u[0] - w[0], u[1] - w[1], u[2] - w[2]];
    let cross = |u: [f64; 3], w: [f64; 3]| {
        [
            u[1] * w[2] - u[2] * w[1],
            u[2] * w[0] - u[0] * w[2],
            u[0] * w[1] - u[1] * w[0],
        ]
    };
    let dot = |u: [f64; 3], w: [f64; 3]| u[0] * w[0] + u[1] * w[1] + u[2] * w[2];
    let n = cross(sub(b, a), sub(c, a));
    let nn = dot(n, n).sqrt();
    if nn < 1e-12 {
        return false;
    }
    let d0 = dot(n, sub(p0, a)) / nn;
    let d1 = dot(n, sub(p1, a)) / nn;
    if d0 * d1 >= 0.0 || d0.abs() < eps || d1.abs() < eps {
        return false;
    }
    let t = d0 / (d0 - d1);
    let x = [
        p0[0] + t * (p1[0] - p0[0]),
        p0[1] + t * (p1[1] - p0[1]),
        p0[2] + t * (p1[2] - p0[2]),
    ];
    let s1 = dot(n, cross(sub(b, a), sub(x, a)));
    let s2 = dot(n, cross(sub(c, b), sub(x, b)));
    let s3 = dot(n, cross(sub(a, c), sub(x, c)));
    let lim = eps * nn;
    (s1 > lim && s2 > lim && s3 > lim) || (s1 < -lim && s2 < -lim && s3 < -lim)
}

/// Pares de triângulos da malha em que uma aresta de um cruza o outro. Pares com dois vértices
/// comuns ficam de fora; a caixa de cada triângulo filtra os pares antes (só para os testes).
fn autointersecoes(m: &MalhaFechada) -> usize {
    let tris = &m.triangulos;
    let coord = |k: usize| {
        let p = m.vertices[k];
        [p.x, p.y, p.z]
    };
    let cruza = |tri: [usize; 3], alvo: [usize; 3], comuns: &[usize]| {
        (0..3).any(|x| {
            let (u, w) = (tri[x], tri[(x + 1) % 3]);
            if comuns.contains(&u) || comuns.contains(&w) {
                return false;
            }
            segmento_cruza_triangulo(
                coord(u),
                coord(w),
                coord(alvo[0]),
                coord(alvo[1]),
                coord(alvo[2]),
            )
        })
    };
    let mut n = 0;
    for i in 0..tris.len() {
        for j in (i + 1)..tris.len() {
            let (ta, tb) = (tris[i], tris[j]);
            let (la, ha) = caixa_do_triangulo(m, ta);
            let (lb, hb) = caixa_do_triangulo(m, tb);
            let sobrepoe = (0..3).all(|e| la[e] <= hb[e] + 1e-9 && lb[e] <= ha[e] + 1e-9);
            if !sobrepoe {
                continue;
            }
            let comuns: Vec<usize> = ta.iter().copied().filter(|k| tb.contains(k)).collect();
            if comuns.len() >= 2 {
                continue;
            }
            if cruza(ta, tb, &comuns) || cruza(tb, ta, &comuns) {
                n += 1;
            }
        }
    }
    n
}

/// Eixo em S de dois arcos de raio `r` e ângulo `t` (mesmas fórmulas de `arco_s` em `rev2_dump.rs`).
fn eixo_em_s(r: f64, t: f64) -> EixoPlanta {
    let p1 = Ponto2::novo(-r + r * t.cos(), r * t.sin());
    let (dx, dy) = (-t.sin(), t.cos());
    let c2 = Ponto2::novo(p1.x + r * dy, p1.y - r * dx);
    let (vx, vy) = (p1.x - c2.x, p1.y - c2.y);
    let p2 = Ponto2::novo(
        c2.x + vx * (-t).cos() - vy * (-t).sin(),
        c2.y + vx * (-t).sin() + vy * (-t).cos(),
    );
    EixoPlanta::novo(
        Estaca(0.0),
        vec![
            ElementoPlanta::Arco {
                inicio: Ponto2::novo(0.0, 0.0),
                centro: Ponto2::novo(-r, 0.0),
                fim: p1,
                horario: false,
            },
            ElementoPlanta::Arco {
                inicio: p1,
                centro: c2,
                fim: p2,
                horario: true,
            },
        ],
    )
    .unwrap()
    .0
}

/// Autointerseção (só para os testes): nenhum triângulo de nenhum corpo cruza outro.
fn sem_autointersecao(corpos: &[CorpoZona]) {
    for c in corpos {
        let n = autointersecoes(&c.malha);
        assert_eq!(
            n, 0,
            "autointerseção em {:.3}..{:.3} ({n} pares)",
            c.estaca_inicial, c.estaca_final
        );
    }
}

/// R2 (revisor): curva em S de R = 60 sobre o terreno de R1, com a mesma seção.
#[test]
fn real_r2_curva_em_s_propriedade() {
    let (terreno, rocha) = terreno_ondulado();
    let r = 60.0;
    let t = 1.2_f64;
    let eixo_s = eixo_em_s(r, t);
    let tipo = tipo_completo(10.0, true, 0.5, true);
    let est = estacas(&passo_de(0.0, 2.0 * r * t, 4.0));
    let c = CorredorEnsecadeira::calcular(
        &eixo_s,
        None::<&PerfilProjeto>,
        &terreno,
        Some(&rocha),
        &tipo,
        &est,
    )
    .unwrap();
    let corpos = sem_avisos(corpos_por_zona(&c));
    assert!(corpos.iter().all(|c| malha_fechada(&c.malha)));
    sem_triangulo_degenerado(&corpos);
    propriedade_com(&c, "R2", 0.015);
}

/// R1c (revisor, passo de 1 m): reta de 0 a 120 sobre o terreno de R1. Protótipo: 6 corpos, 4
/// Ligado; o núcleo é um Ligado só, de 0 a 120. Malha vs semissoma: ±0,5 % (protótipo: −0,0006 %
/// e +0,0001 %).
#[test]
fn real_r1c_passo_1_m_nucleo_num_ligado_so() {
    let (terreno, rocha) = terreno_ondulado();
    let reto = eixo_reta((0.0, -100.0), (0.0, 200.0));
    let tipo = tipo_completo(10.0, true, 0.5, true);
    let est = estacas(&passo_de(0.0, 120.0, 1.0));
    let c = CorredorEnsecadeira::calcular(
        &reto,
        None::<&PerfilProjeto>,
        &terreno,
        Some(&rocha),
        &tipo,
        &est,
    )
    .unwrap();
    let corpos = sem_avisos(corpos_por_zona(&c));
    assert_eq!(corpos.len(), 6);
    assert_eq!(
        corpos
            .iter()
            .filter(|x| x.tipo == TipoCorpo::Ligado)
            .count(),
        4
    );
    let nucleo: Vec<&CorpoZona> = corpos.iter().filter(|x| x.material == "nucleo").collect();
    assert_eq!(nucleo.len(), 1);
    assert_eq!(nucleo[0].tipo, TipoCorpo::Ligado);
    assert!(nucleo[0].estaca_inicial.abs() <= REL);
    assert!((nucleo[0].estaca_final - 120.0).abs() <= REL);
    verifica(&corpos, 34229.6349075043, "R1c");
    propriedade_com(&c, "R1c", REL_PROPRIEDADE);
}

/// R2b (revisor, S de R = 60, passo de 20 m: ~19° por intervalo). Protótipo: 6 corpos, 4 Ligado.
/// Antes da correção, a faixa em curva era costurada em 3D e podia se cruzar.
#[test]
fn real_r2b_curva_passo_20_fecha_e_nao_se_cruza() {
    let (terreno, rocha) = terreno_ondulado();
    let (r, t) = (60.0, 1.2_f64);
    let tipo = tipo_completo(10.0, true, 0.5, true);
    let est = estacas(&passo_de(0.0, 2.0 * r * t, 20.0));
    let c = CorredorEnsecadeira::calcular(
        &eixo_em_s(r, t),
        None::<&PerfilProjeto>,
        &terreno,
        Some(&rocha),
        &tipo,
        &est,
    )
    .unwrap();
    let corpos = sem_avisos(corpos_por_zona(&c));
    assert_eq!(corpos.len(), 6);
    assert_eq!(
        corpos
            .iter()
            .filter(|x| x.tipo == TipoCorpo::Ligado)
            .count(),
        4
    );
    verifica(&corpos, 33795.7105974222, "R2b");
    sem_autointersecao(&corpos);
}

/// R2c (revisor, S de R = 30, passo de 6 m). Protótipo: 9 corpos, 5 Ligado.
#[test]
fn real_r2c_curva_fechada_passo_6_fecha_e_nao_se_cruza() {
    let (terreno, rocha) = terreno_ondulado();
    let (r, t) = (30.0, 1.4_f64);
    let tipo = tipo_completo(10.0, true, 0.5, true);
    let est = estacas(&passo_de(0.0, 2.0 * r * t, 6.0));
    let c = CorredorEnsecadeira::calcular(
        &eixo_em_s(r, t),
        None::<&PerfilProjeto>,
        &terreno,
        Some(&rocha),
        &tipo,
        &est,
    )
    .unwrap();
    let corpos = sem_avisos(corpos_por_zona(&c));
    assert_eq!(corpos.len(), 9);
    assert_eq!(
        corpos
            .iter()
            .filter(|x| x.tipo == TipoCorpo::Ligado)
            .count(),
        5
    );
    verifica(&corpos, 18665.5868029743, "R2c");
    sem_autointersecao(&corpos);
}

/// Corredores reais de R1, R2 e R4 (as mesmas montagens dos casos acima), para o corpus do limite.
fn corredores_do_corpus() -> Vec<(&'static str, CorredorEnsecadeira)> {
    let (terreno, rocha) = terreno_ondulado();
    let reto = eixo_reta((0.0, -100.0), (0.0, 200.0));
    let tipo = tipo_completo(10.0, true, 0.5, true);
    let est = estacas(&passo_de(0.0, 300.0, 10.0));
    let r1 = CorredorEnsecadeira::calcular(
        &reto,
        None::<&PerfilProjeto>,
        &terreno,
        Some(&rocha),
        &tipo,
        &est,
    )
    .unwrap();

    let (r, t) = (60.0, 1.2_f64);
    let est2 = estacas(&passo_de(0.0, 2.0 * r * t, 4.0));
    let r2 = CorredorEnsecadeira::calcular(
        &eixo_em_s(r, t),
        None::<&PerfilProjeto>,
        &terreno,
        Some(&rocha),
        &tipo,
        &est2,
    )
    .unwrap();

    let orig = origem();
    let morro =
        |x: f64, y: f64| 9.5 * (-(y - 60.0).powi(2) / 400.0).exp() * (-(x * x) / 2000.0).exp();
    let terreno_morro = tin_grade(orig, -400.0, -400.0, 400.0, 400.0, 160, &morro);
    let tipo4 = tipo_completo(10.0, true, 0.0, false);
    let est4 = estacas(&passo_de(0.0, 200.0, 5.0));
    let r4 = CorredorEnsecadeira::calcular(
        &reto,
        None::<&PerfilProjeto>,
        &terreno_morro,
        None,
        &tipo4,
        &est4,
    )
    .unwrap();

    vec![("R1", r1), ("R2", r2), ("R4", r4)]
}

/// Σ volume por material dos corpos (ordem de aparição dos materiais).
fn volume_por_material(corpos: &[CorpoZona]) -> Vec<(String, f64)> {
    let mut somas: Vec<(String, f64)> = Vec::new();
    for c in corpos {
        let v = volume_malha(&c.malha);
        match somas.iter_mut().find(|(m, _)| *m == c.material) {
            Some((_, acumulado)) => *acumulado += v,
            None => somas.push((c.material.clone(), v)),
        }
    }
    somas
}

/// Valores fixos de um corpo: material, tipo, estaca inicial e final, nº de vértices, nº de
/// triângulos e volume.
type Fixo = (&'static str, TipoCorpo, f64, f64, usize, usize, f64);

/// P2 com valores fixos, nos casos R1 e R2 do corpus: `usize::MAX` (a montagem sem limite, que
/// `corpos_por_zona` usa) dá exatamente as contagens, vértices, triângulos e volumes medidos nesta
/// rodada. Não compara a função com ela mesma.
#[test]
fn p2_sem_limite_r1_e_r2_valores_fixos() {
    let casos = corredores_do_corpus();
    let r1: Vec<Fixo> = vec![
        (
            "nucleo",
            TipoCorpo::Ligado,
            0.0,
            300.0,
            789,
            1574,
            34484.19324708742,
        ),
        (
            "enrocamento",
            TipoCorpo::Ligado,
            0.0,
            300.0,
            646,
            1288,
            28386.316982629407,
        ),
        (
            "enrocamento",
            TipoCorpo::Ligado,
            0.0,
            300.0,
            582,
            1160,
            19927.214945026277,
        ),
    ];
    let r2: Vec<Fixo> = vec![
        (
            "nucleo",
            TipoCorpo::Ligado,
            0.0,
            144.0,
            1093,
            2182,
            15569.785760602887,
        ),
        (
            "enrocamento",
            TipoCorpo::Ligado,
            0.0,
            144.0,
            902,
            1800,
            11187.125945204163,
        ),
        (
            "enrocamento",
            TipoCorpo::Ligado,
            0.0,
            60.0,
            371,
            738,
            3766.8154620584496,
        ),
        (
            "enrocamento",
            TipoCorpo::Bloco,
            60.0,
            62.0,
            56,
            108,
            122.39520362473736,
        ),
        (
            "enrocamento",
            TipoCorpo::Bloco,
            62.0,
            66.0,
            78,
            152,
            266.2912064749075,
        ),
        (
            "enrocamento",
            TipoCorpo::Ligado,
            68.0,
            76.0,
            75,
            146,
            517.2416997394679,
        ),
        (
            "enrocamento",
            TipoCorpo::Bloco,
            66.0,
            68.0,
            56,
            108,
            144.0184005445232,
        ),
        (
            "enrocamento",
            TipoCorpo::Bloco,
            76.0,
            78.0,
            50,
            96,
            113.56037449402378,
        ),
        (
            "enrocamento",
            TipoCorpo::Ligado,
            80.0,
            144.0,
            402,
            800,
            3580.9004838918445,
        ),
        (
            "enrocamento",
            TipoCorpo::Bloco,
            78.0,
            80.0,
            56,
            108,
            115.11218029334832,
        ),
    ];
    for (rotulo, esperado) in [("R1", r1), ("R2", r2)] {
        let (_, c) = casos
            .iter()
            .find(|(r, _)| *r == rotulo)
            .expect("caso do corpus");
        let medidos = corpos_por_zona_limitado(c, usize::MAX).corpos;
        assert_eq!(medidos.len(), esperado.len(), "{rotulo}: nº de corpos");
        for (x, e) in medidos.iter().zip(&esperado) {
            assert_eq!(x.material, e.0, "{rotulo}");
            assert_eq!(x.tipo, e.1, "{rotulo}");
            assert!((x.estaca_inicial - e.2).abs() <= 1e-9, "{rotulo}");
            assert!((x.estaca_final - e.3).abs() <= 1e-9, "{rotulo}");
            assert_eq!(x.malha.vertices.len(), e.4, "{rotulo}: vértices");
            assert_eq!(x.malha.triangulos.len(), e.5, "{rotulo}: triângulos");
            let v = volume_malha(&x.malha);
            assert!(
                (v - e.6).abs() <= 1e-9 * e.6.abs(),
                "{rotulo}: volume {v:.12}"
            );
        }
    }
}

/// P5 no corpus real: com limite de 200 vértices, o volume de cada material fica igual (1e-9
/// relativo), todo corpo fecha e há pelo menos tantos corpos quanto sem limite.
#[test]
fn p5_corpus_real_com_limite_200_preserva_volume_e_fecha() {
    for (rotulo, c) in corredores_do_corpus() {
        let sem = corpos_por_zona(&c);
        let com = corpos_por_zona_limitado(&c, 200);
        assert!(
            com.corpos.iter().all(|x| malha_fechada(&x.malha)),
            "{rotulo}: há malha aberta"
        );
        assert!(
            com.corpos.len() >= sem.corpos.len(),
            "{rotulo}: {} < {}",
            com.corpos.len(),
            sem.corpos.len()
        );
        let vol_sem = volume_por_material(&sem.corpos);
        let vol_com = volume_por_material(&com.corpos);
        assert_eq!(vol_sem.len(), vol_com.len(), "{rotulo}");
        for ((m1, v1), (m2, v2)) in vol_sem.iter().zip(&vol_com) {
            assert_eq!(m1, m2, "{rotulo}");
            assert!(
                (v1 - v2).abs() <= 1e-9 * v1.abs(),
                "{rotulo} {m1}: sem limite = {v1:.12}, com limite = {v2:.12}"
            );
        }
    }
}

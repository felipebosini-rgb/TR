//! Canal, parte 1: ligação das seções do corredor lance a lance, com estacas extras onde a
//! berma aflora (briefing haiku-1). Geometria igual à do protótipo do diretor
//! (`sonda/src/main.rs`): terreno em grade, rocha opcional, eixo reto ou com curva, perfil
//! plano, talude de solo 1 (H:V), bermas de solo 2 × 1, aterro 1,5.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::float_cmp
)]

use civil_alinhamento::{EixoPlanta, ElementoPlanta, PerfilProjeto, Piv};
use civil_base::{Estaca, Material, Origem, Ponto2, Ponto3, Talude, TipoTalude, tol};
use civil_secao::{
    AvisoCorredor, Bermas, Corredor, Lado, ParametrosLado, Revestimento, SecaoTipoCanal,
};
use civil_superficie::{Superficie, Tin, colar, integrar};

/// Origem UTM usada pela sonda: as coordenadas do eixo e do terreno são locais a ela.
fn origem() -> Origem {
    Origem::nova(Ponto2::novo(500_000.0, 7_000_000.0)).unwrap()
}

/// TIN em grade: x de −300 a 300 e y de −100 a 500, a cada 10 m, com cota `z(x, y)` local.
fn grade(z: impl Fn(f64, f64) -> f64) -> Tin {
    grade_em(-300.0, 300.0, -100.0, 500.0, 10.0, z)
}

/// TIN em grade de `x0` a `x1` e de `y0` a `y1`, a cada `d` m, com cota `z(x, y)` local.
fn grade_em(x0: f64, x1: f64, y0: f64, y1: f64, d: f64, z: impl Fn(f64, f64) -> f64) -> Tin {
    let o = origem().ponto();
    let nx = ((x1 - x0) / d).round() as u32;
    let ny = ((y1 - y0) / d).round() as u32;
    let mut pts = Vec::new();
    for j in 0..=ny {
        for i in 0..=nx {
            let x = x0 + d * f64::from(i);
            let y = y0 + d * f64::from(j);
            pts.push(Ponto3::novo(x + o.x, y + o.y, z(x, y)));
        }
    }
    let n = nx + 1;
    let mut faces = Vec::new();
    for j in 0..ny {
        for i in 0..nx {
            let a = j * n + i;
            faces.push([a, a + 1, a + n + 1]);
            faces.push([a, a + n + 1, a + n]);
        }
    }
    Tin::de_triangulos(origem(), &pts, &faces).unwrap().0
}

/// Caso da tabela: terreno z = z0 + gx·x + gy·y; rocha opcional a `dz` abaixo do terreno com
/// inclinação `ry` em y; revestimento opcional; curva opcional.
#[derive(Clone, Copy)]
struct Caso {
    gx: f64,
    gy: f64,
    z0: f64,
    rocha: Option<(f64, f64)>,
    rev: bool,
    curva: bool,
}

impl Caso {
    fn novo(gx: f64, gy: f64, z0: f64) -> Caso {
        Caso {
            gx,
            gy,
            z0,
            rocha: None,
            rev: false,
            curva: false,
        }
    }

    fn terreno(&self) -> Tin {
        grade(|x, y| self.z0 + self.gx * x + self.gy * y)
    }

    fn rocha(&self) -> Option<Tin> {
        self.rocha
            .map(|(dz, ry)| grade(|x, y| self.z0 + self.gx * x + self.gy * y - dz - ry * y))
    }
}

fn lado(com_rocha: bool) -> ParametrosLado {
    ParametrosLado {
        talude_rocha: Talude::novo(0.25, TipoTalude::Corte, Material::Rocha).unwrap(),
        bermas_rocha: if com_rocha {
            Bermas {
                altura: 5.0,
                largura: 1.0,
            }
        } else {
            Bermas::NENHUMA
        },
        largura_transicao: if com_rocha { 2.0 } else { 0.0 },
        talude_solo: Talude::novo(1.0, TipoTalude::Corte, Material::Solo).unwrap(),
        bermas_solo: Bermas {
            altura: 2.0,
            largura: 1.0,
        },
        talude_aterro: Talude::novo(1.5, TipoTalude::Aterro, Material::Solo).unwrap(),
    }
}

fn secao(c: &Caso) -> SecaoTipoCanal {
    let com_rocha = c.rocha.is_some();
    let rev = c.rev.then(|| Revestimento {
        espessura_fundo: 0.3,
        espessura_taludes: 0.3,
        altura: 3.0,
        material: "concreto".to_string(),
    });
    SecaoTipoCanal::nova(4.0, lado(com_rocha), lado(com_rocha), rev, 200.0).unwrap()
}

/// Eixo reto de (0;0) a (0;250), ou com curva: reta de 60 m, arco de raio 80 m em 90° e reta
/// de 200 m (horário).
fn eixo(curva: bool) -> EixoPlanta {
    let els = if curva {
        let r = 80.0;
        vec![
            ElementoPlanta::Reta {
                a: Ponto2::novo(0.0, 0.0),
                b: Ponto2::novo(0.0, 60.0),
            },
            ElementoPlanta::Arco {
                inicio: Ponto2::novo(0.0, 60.0),
                centro: Ponto2::novo(r, 60.0),
                fim: Ponto2::novo(r, 60.0 + r),
                horario: true,
            },
            ElementoPlanta::Reta {
                a: Ponto2::novo(r, 60.0 + r),
                b: Ponto2::novo(r + 200.0, 60.0 + r),
            },
        ]
    } else {
        vec![ElementoPlanta::Reta {
            a: Ponto2::novo(0.0, 0.0),
            b: Ponto2::novo(0.0, 250.0),
        }]
    };
    EixoPlanta::novo(Estaca(0.0), els).unwrap().0
}

fn perfil() -> PerfilProjeto {
    PerfilProjeto::novo(vec![
        Piv {
            estaca: Estaca(0.0),
            cota: 0.0,
            curva: None,
        },
        Piv {
            estaca: Estaca(240.0),
            cota: 0.0,
            curva: None,
        },
    ])
    .unwrap()
}

/// Estacas de 10 a 210 com o passo dado.
fn estacas(passo: f64) -> Vec<Estaca> {
    let n = (200.0 / passo).round() as usize;
    (0..=n).map(|i| Estaca(10.0 + i as f64 * passo)).collect()
}

/// Corredor do caso com as estacas dadas, e o terreno usado.
fn corredor_com(c: &Caso, est: &[Estaca]) -> (Corredor, Tin) {
    let terreno = c.terreno();
    let rocha = c.rocha();
    let corr = Corredor::calcular(
        &eixo(c.curva),
        &perfil(),
        &terreno,
        rocha.as_ref(),
        &secao(c),
        est,
    )
    .unwrap();
    (corr, terreno)
}

/// Corredor do caso com estacas de passo `passo`.
fn corredor(c: &Caso, passo: f64) -> (Corredor, Tin) {
    corredor_com(c, &estacas(passo))
}

/// Corte e aterro entre o terreno e a superfície de escavação, pela integração do `civil_superficie`.
fn volumes(corr: &Corredor, terreno: &Tin) -> (f64, f64) {
    let v = integrar(terreno, None, corr.escavacao()).unwrap();
    (v.corte_total, v.aterro)
}

/// Maior |cota da TIN − cota da seção| em 10 pontos por trecho de cada linha de superfície
/// (frações 0 a 0,9), nas seções de um corredor denso de 0,25 m (oráculo de campo). Pulam-se as
/// amostras a até 2 mm de um trecho vertical da seção (parede): ali a cota da TIN é a de uma das
/// duas faces da parede, e a comparação não diz nada. Sem o filtro, o caso C6 daria 0,42 m falso.
fn desvio_contra_secoes(c: &Caso, corr: &Corredor) -> f64 {
    let densas: Vec<Estaca> = (0..=800)
        .map(|i| Estaca(10.0 + 0.25 * f64::from(i)))
        .collect();
    let (denso, _) = corredor_com(c, &densas);
    let mut pior = 0.0_f64;
    for s in denso.secoes() {
        let (cos, sen) = (s.azimute.cos(), -s.azimute.sin());
        for lado in [Lado::Esquerdo, Lado::Direito] {
            let sinal = if matches!(lado, Lado::Esquerdo) {
                -1.0
            } else {
                1.0
            };
            let linha = s.secao.linha_de_superficie(lado);
            let paredes: Vec<f64> = linha
                .windows(2)
                .filter(|w| (w[1].x - w[0].x).abs() <= 1e-4 && (w[1].y - w[0].y).abs() > 1e-4)
                .map(|w| w[0].x)
                .collect();
            for par in linha.windows(2) {
                let [a, b] = par else { continue };
                for k in 0..10 {
                    let f = f64::from(k) / 10.0;
                    let x = a.x + f * (b.x - a.x);
                    let y = a.y + f * (b.y - a.y);
                    if paredes.iter().any(|&w| (x - w).abs() <= 2e-3) {
                        continue;
                    }
                    let u = sinal * x;
                    let p = Ponto2::novo(s.ponto.x + u * cos, s.ponto.y + u * sen);
                    if let Some(z) = corr.escavacao().cota(p) {
                        pior = pior.max((z - y).abs());
                    }
                }
            }
        }
    }
    pior
}

/// Pares de vértices distintos a menos de `tol::SOLDA_PLANTA` em planta.
fn pares_proximos(tin: &Tin) -> usize {
    let mut pts: Vec<Ponto2> = tin
        .triangulos()
        .flat_map(|t| t.into_iter().map(|p| Ponto2::novo(p.x, p.y)))
        .collect();
    pts.sort_by(|a, b| a.x.total_cmp(&b.x));
    let mut n = 0;
    for (i, p) in pts.iter().enumerate() {
        for q in pts.iter().skip(i + 1) {
            if q.x - p.x >= tol::SOLDA_PLANTA {
                break;
            }
            let d = (q.x - p.x).hypot(q.y - p.y);
            if d > 0.0 && d < tol::SOLDA_PLANTA {
                n += 1;
            }
        }
    }
    n
}

/// `true` se `v` está no interior da aresta `a`–`b`, a 1e-9 m.
fn no_interior_da_aresta(v: Ponto3, a: Ponto3, b: Ponto3) -> bool {
    let (abx, aby) = (b.x - a.x, b.y - a.y);
    let l2 = abx * abx + aby * aby;
    if l2 <= 0.0 {
        return false;
    }
    let comp = l2.sqrt();
    let (avx, avy) = (v.x - a.x, v.y - a.y);
    let t = (avx * abx + avy * aby) / l2;
    let eps = 1e-9 / comp;
    if !(t > eps && t < 1.0 - eps) {
        return false;
    }
    (avx * aby - avy * abx).abs() / comp <= 1e-9
}

/// Vértices que caem no interior de aresta de outro triângulo (junção em T). Os vértices entram
/// numa grade de 1 m em planta; cada aresta confere só as células da sua caixa (com folga de 1e-6 m,
/// maior que os 1e-9 m do teste). Conta a mesma coisa que a varredura de todos contra todos, que era
/// O(T²): com 20 mil triângulos (mutante K22) levava minutos em debug.
fn juncoes_em_t(tin: &Tin) -> usize {
    let tris: Vec<[Ponto3; 3]> = tin.triangulos().collect();
    juncoes_em_triangulos(&tris)
}

/// Junções em T de uma lista de triângulos (ver [`juncoes_em_t`]).
fn juncoes_em_triangulos(tris: &[[Ponto3; 3]]) -> usize {
    use std::collections::HashMap;
    const CELULA: f64 = 1.0;
    let celula = |x: f64, y: f64| ((x / CELULA).floor() as i64, (y / CELULA).floor() as i64);
    let mut grade: HashMap<(i64, i64), Vec<Ponto3>> = HashMap::new();
    for t in tris {
        for &v in t {
            grade.entry(celula(v.x, v.y)).or_default().push(v);
        }
    }
    let mut n = 0;
    for t in tris {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let folga = 1e-6;
            let (i0, j0) = celula(a.x.min(b.x) - folga, a.y.min(b.y) - folga);
            let (i1, j1) = celula(a.x.max(b.x) + folga, a.y.max(b.y) + folga);
            for i in i0..=i1 {
                for j in j0..=j1 {
                    for &v in grade.get(&(i, j)).map(Vec::as_slice).unwrap_or_default() {
                        if no_interior_da_aresta(v, a, b) {
                            n += 1;
                        }
                    }
                }
            }
        }
    }
    n
}

/// Valores da tabela, com a faixa de ±0,05 m³ (ou o valor da faixa do próprio caso).
fn perto(medido: f64, esperado: f64, faixa: f64) -> bool {
    (medido - esperado).abs() <= faixa
}

#[test]
fn c1_reta_encosta() {
    let (corr, terreno) = corredor(&Caso::novo(0.3, 0.05, 3.0), 20.0);
    let (corte, _) = volumes(&corr, &terreno);
    assert!(perto(corte, 36850.808216556, 0.05), "corte {corte:.9}");
}

#[test]
fn c2_encosta_oposta() {
    let (corr, terreno) = corredor(&Caso::novo(-0.2, 0.08, 3.0), 20.0);
    let (corte, _) = volumes(&corr, &terreno);
    assert!(perto(corte, 60812.776777578, 0.05), "corte {corte:.9}");
}

#[test]
fn c3_terreno_descendo() {
    let (corr, terreno) = corredor(&Caso::novo(0.3, -0.05, 13.0), 20.0);
    let (corte, _) = volumes(&corr, &terreno);
    assert!(perto(corte, 30077.282586998, 0.05), "corte {corte:.9}");
}

#[test]
fn c4_rocha_surge_no_fundo() {
    let c = Caso {
        rocha: Some((4.0, 0.0)),
        ..Caso::novo(0.3, 0.05, 3.0)
    };
    let (corr, terreno) = corredor(&c, 20.0);
    let (corte, _) = volumes(&corr, &terreno);
    assert!(perto(corte, 20386.675049515, 0.05), "corte {corte:.9}");
}

#[test]
fn c5_aterro_de_um_lado() {
    let (corr, terreno) = corredor(&Caso::novo(0.3, 0.05, -2.0), 20.0);
    let (corte, aterro) = volumes(&corr, &terreno);
    assert!(perto(corte, 10542.511799058, 0.05), "corte {corte:.9}");
    assert!(perto(aterro, 181.504702194, 0.05), "aterro {aterro:.9}");
}

#[test]
fn c6_revestimento() {
    let c = Caso {
        rev: true,
        ..Caso::novo(0.3, 0.05, 3.0)
    };
    let (corr, terreno) = corredor(&c, 20.0);
    let (corte, _) = volumes(&corr, &terreno);
    assert!(perto(corte, 37780.196214608, 0.05), "corte {corte:.9}");
}

#[test]
fn c7_rocha_e_revestimento() {
    let c = Caso {
        rocha: Some((3.0, 0.02)),
        rev: true,
        ..Caso::novo(0.3, 0.05, 3.0)
    };
    let (corr, terreno) = corredor(&c, 20.0);
    let (corte, _) = volumes(&corr, &terreno);
    assert!(perto(corte, 25662.911792953, 0.05), "corte {corte:.9}");
}

#[test]
fn c8_curva_passo_20_e_5() {
    let c = Caso {
        curva: true,
        ..Caso::novo(0.3, 0.05, 3.0)
    };
    let (corr20, terreno) = corredor(&c, 20.0);
    let (corte20, _) = volumes(&corr20, &terreno);
    let (corr5, _) = corredor(&c, 5.0);
    let (corte5, _) = volumes(&corr5, &terreno);
    assert!(
        perto(corte20, 135236.091883346, 0.05),
        "passo 20: {corte20:.9}"
    );
    assert!(
        perto(corte5, 135236.641219806, 0.05),
        "passo 5: {corte5:.9}"
    );
    assert!(
        (corte20 - corte5).abs() <= 1e-4 * corte5,
        "diferença {:.9}",
        (corte20 - corte5).abs()
    );
}

/// D1 (oráculo de campo, eixo reto, estacas de 20 m): a TIN contra as seções densas de 0,25 m.
/// C1, C2 e C4 a 1e-3 m; com revestimento, C6 a 2e-3 m, e C7 e C4R (rocha e revestimento) a 1e-2 m.
/// C4R ficou em 2,0 m antes da linha monótona e do regime na assinatura (relatório da revisão, D3).
#[test]
fn d1_oraculo_de_campo_reto() {
    let casos = [
        (Caso::novo(0.3, 0.05, 3.0), 1e-3),
        (Caso::novo(-0.2, 0.08, 3.0), 1e-3),
        (
            Caso {
                rocha: Some((4.0, 0.0)),
                ..Caso::novo(0.3, 0.05, 3.0)
            },
            1e-3,
        ),
        (
            Caso {
                rev: true,
                ..Caso::novo(0.3, 0.05, 3.0)
            },
            2e-3,
        ),
        (
            Caso {
                rocha: Some((3.0, 0.02)),
                rev: true,
                ..Caso::novo(0.3, 0.05, 3.0)
            },
            1e-2,
        ),
        (
            Caso {
                rocha: Some((4.0, 0.0)),
                rev: true,
                ..Caso::novo(0.3, 0.05, 3.0)
            },
            1e-2,
        ),
    ];
    for (c, limite) in casos {
        let (corr, _) = corredor(&c, 20.0);
        let d = desvio_contra_secoes(&c, &corr);
        assert!(
            d <= limite,
            "desvio {d:.9} m acima de {limite} (gx {}, gy {}, rocha {:?}, rev {})",
            c.gx,
            c.gy,
            c.rocha,
            c.rev
        );
    }
}

/// D1 (regressão, relatório da revisão): com revestimento, a bissecção caía na configuração em que
/// o terreno corta o talude a ~1e-5 m do topo do revestimento, e a linha voltava 1e-4 m em
/// afastamento. O triângulo saía invertido e o corredor falhava com `SecoesSeCruzam`, enquanto o
/// main calculava. O caso 108 da revisão: eixo reto, estacas 185 e 210, sem rocha, com revestimento.
#[test]
fn d1_caso_108_da_revisao_calcula_sem_secoes_que_se_cruzam() {
    let c = Caso {
        gx: 0.060_021_330_007_586_25,
        gy: -0.023_727_408_382_068_95,
        z0: 8.363_477_719_602_287,
        rocha: None,
        rev: true,
        curva: false,
    };
    let terreno = c.terreno();
    let r = Corredor::calcular(
        &eixo(false),
        &perfil(),
        &terreno,
        None,
        &secao(&c),
        &[Estaca(185.0), Estaca(210.0)],
    );
    assert!(r.is_ok(), "caso 108: {:?}", r.err());
}

/// D2: C7 só com as estacas 10 e 210 (a busca de extras de um par de 200 m). O limite antigo de 32
/// extras deixava 0,09 m de desvio e −2,7 m³; com 64 o volume fecha, e sem aviso de ligação
/// incompleta. Volume de referência: o C7 com passo 20 (25662,912).
#[test]
fn d2_c7_so_duas_estacas_fecha_sem_aviso_de_ligacao_incompleta() {
    let c = Caso {
        rocha: Some((3.0, 0.02)),
        rev: true,
        ..Caso::novo(0.3, 0.05, 3.0)
    };
    let (corr, terreno) = corredor_com(&c, &[Estaca(10.0), Estaca(210.0)]);
    let (corte, _) = volumes(&corr, &terreno);
    assert!(perto(corte, 25662.912, 0.1), "corte {corte:.9}");
    let incompletas = corr
        .avisos()
        .iter()
        .filter(|a| matches!(a, AvisoCorredor::LigacaoIncompleta { .. }))
        .count();
    assert_eq!(incompletas, 0, "avisos: {:?}", corr.avisos());
}

/// E1 simétrico (gx = 0): os dois lados têm a mesma geometria e acham as mesmas estacas extras, com
/// os mesmos bits. A saída tem de vir sem repetidas (`estacas_extras` estritamente crescente), e a
/// ligação sem seções iguais. Sem tirar as repetidas exatas, o corredor falha ou repete estacas.
#[test]
fn e1_simetrico_sem_estacas_repetidas() {
    let c = Caso::novo(0.0, 0.05, 3.0);
    let (corr, _) = corredor(&c, 20.0);
    let extras = corr.estacas_extras();
    assert!(!extras.is_empty(), "nenhuma estaca extra no caso simétrico");
    for par in extras.windows(2) {
        assert!(
            par[1].metros() > par[0].metros(),
            "repetida ou fora de ordem: {} e {}",
            par[0].metros(),
            par[1].metros()
        );
    }
}

#[test]
fn d2_oraculo_de_campo_curva() {
    let c = Caso {
        curva: true,
        ..Caso::novo(0.3, 0.05, 3.0)
    };
    let (corr, _) = corredor(&c, 20.0);
    let d = desvio_contra_secoes(&c, &corr);
    assert!(d <= 0.25, "desvio {d:.9} m");
    assert!(d >= 0.20, "desvio {d:.9} m abaixo da faixa");
}

#[test]
fn m1_malha_conforme() {
    let casos = [
        Caso::novo(0.3, 0.05, 3.0),
        Caso {
            rocha: Some((4.0, 0.0)),
            ..Caso::novo(0.3, 0.05, 3.0)
        },
        Caso {
            curva: true,
            ..Caso::novo(0.3, 0.05, 3.0)
        },
    ];
    for c in casos {
        let (corr, terreno) = corredor(&c, 20.0);
        let esc = corr.escavacao();
        assert!(
            colar(&terreno, esc).is_ok(),
            "colagem recusou (gx {})",
            c.gx
        );
        assert_eq!(pares_proximos(esc), 0, "pares a menos de SOLDA_PLANTA");
        assert_eq!(juncoes_em_t(esc), 0, "junções em T");
    }
}

#[test]
fn e1_estacas_extras() {
    let (corr, _) = corredor(&Caso::novo(0.3, 0.05, 3.0), 20.0);
    let extras = corr.estacas_extras();
    assert!(!extras.is_empty(), "nenhuma estaca extra");
    assert_eq!(extras.len(), 40, "extras do C1 (medido na rodada 3)");
    // Ordenado e sem repetidas (estritamente crescente); pontos a 1e-7 m um do outro são
    // permitidos: quem os sola é a malha conforme.
    let mut anterior = f64::NEG_INFINITY;
    for e in extras {
        assert!(e.metros() > 10.0 && e.metros() < 210.0, "{}", e.metros());
        assert!(
            e.metros() > anterior,
            "fora de ordem ou repetida: {}",
            e.metros()
        );
        anterior = e.metros();
    }
    assert_eq!(corr.secoes().len(), 11);
}

#[test]
fn s1_sem_bermas_volume_de_hoje() {
    // Terreno 5 plano, talude 1, sem bermas: seção de 45 m² em 100 m (estacas 10 a 110).
    let c = Caso::novo(0.0, 0.0, 5.0);
    let terreno = c.terreno();
    let l = ParametrosLado {
        talude_rocha: Talude::novo(0.25, TipoTalude::Corte, Material::Rocha).unwrap(),
        bermas_rocha: Bermas::NENHUMA,
        largura_transicao: 0.0,
        talude_solo: Talude::novo(1.0, TipoTalude::Corte, Material::Solo).unwrap(),
        bermas_solo: Bermas::NENHUMA,
        talude_aterro: Talude::novo(1.5, TipoTalude::Aterro, Material::Solo).unwrap(),
    };
    let sec = SecaoTipoCanal::nova(4.0, l, l, None, 200.0).unwrap();
    let est: Vec<Estaca> = (0..=5)
        .map(|i| Estaca(10.0 + 20.0 * f64::from(i)))
        .collect();
    let corr = Corredor::calcular(&eixo(false), &perfil(), &terreno, None, &sec, &est).unwrap();
    let (corte, _) = volumes(&corr, &terreno);
    assert!((corte - 4500.0).abs() <= 4500.0 * 1e-6, "corte {corte:.9}");
    assert!(corr.estacas_extras().is_empty());
}

/// Terreno só em faixas de 1 m em volta de cada estaca (y de e − 0,5 a e + 0,5), com a cota
/// `z(x, y)` local. Entre duas estacas não há terreno.
fn faixas_nas_estacas(z: impl Fn(f64, f64) -> f64) -> Tin {
    let o = origem().ponto();
    let mut pts = Vec::new();
    let mut faces = Vec::new();
    for e in estacas(20.0) {
        let (y0, y1) = (e.metros() - 0.5, e.metros() + 0.5);
        let i = pts.len() as u32;
        for (x, y) in [(-300.0, y0), (300.0, y0), (300.0, y1), (-300.0, y1)] {
            pts.push(Ponto3::novo(x + o.x, y + o.y, z(x, y)));
        }
        faces.push([i, i + 1, i + 2]);
        faces.push([i, i + 2, i + 3]);
    }
    Tin::de_triangulos(origem(), &pts, &faces).unwrap().0
}

/// F2: a busca de extras sonda o meio de um par (y = e + 10), fora do terreno. O par fica sem
/// extras e o aviso `LigacaoSemSecoesExtras` tem de sair no corredor (não só na busca).
#[test]
fn f2_falha_da_busca_de_extras_vira_aviso_do_corredor() {
    let c = Caso::novo(0.3, 0.05, 3.0);
    let terreno = faixas_nas_estacas(|x, y| c.z0 + c.gx * x + c.gy * y);
    let corr = Corredor::calcular(
        &eixo(false),
        &perfil(),
        &terreno,
        None,
        &secao(&c),
        &estacas(20.0),
    )
    .unwrap();
    let sem_extras = corr
        .avisos()
        .iter()
        .filter(|a| matches!(a, AvisoCorredor::LigacaoSemSecoesExtras { .. }))
        .count();
    assert!(sem_extras >= 1, "avisos: {:?}", corr.avisos());
}

/// Estresse curto e fixo: 30 casos do gerador do revisor (N = 300, xorshift `0x9E3779B97F4A7C15`,
/// geometria e estacas do `estresse` do anexo `zz_rev_borda.rs`). Entre os 299 em que o main dá `Ok`
/// (o caso 242 falha no main, com curva e passo 40, e fica de fora): os cinco da revisão que a
/// ligação anterior falhava com `SecoesSeCruzam` (108, 152, 215, 226 e 262) e 25 espaçados entre os
/// casos de passo 20, 25 e 40 (os de passo 5 e 10 custam de 2 a 4 s cada em debug). Todos têm de
/// calcular e colar. Colunas: índice, gx, gy, z0, rocha (dz, ry), revestimento, curva, passo.
#[test]
fn estresse_curto_casos_fixos_que_o_main_calcula() {
    type Caso8 = (usize, f64, f64, f64, Option<(f64, f64)>, bool, bool, f64);
    const CASOS: &[Caso8] = &[
        (
            0,
            0.3597941207808165,
            -0.021139732328732647,
            5.650581732890853,
            Some((2.228235253231464, 0.009008966719419212)),
            false,
            false,
            40.0,
        ),
        (
            16,
            -0.046041478702026684,
            0.0025219408128017984,
            7.770093048423785,
            None,
            true,
            false,
            20.0,
        ),
        (
            25,
            -0.44082113662064937,
            -0.0862429453424465,
            9.199028736434034,
            Some((3.967167970581685, 0.01993810295150608)),
            false,
            false,
            40.0,
        ),
        (
            37,
            0.34237272190118073,
            0.08057554001156295,
            2.9950190532267342,
            Some((7.914602462493908, -0.042211674069816865)),
            true,
            true,
            20.0,
        ),
        (
            46,
            -0.39592587678111946,
            0.06109563445161453,
            8.559436305136577,
            Some((2.356167309691927, -0.02571090019675868)),
            true,
            false,
            25.0,
        ),
        (
            60,
            -0.06307230707186928,
            -0.022474938031153607,
            11.508706296343675,
            None,
            true,
            false,
            40.0,
        ),
        (
            70,
            -0.3668412266251435,
            -0.055558534237125916,
            4.40827198547078,
            Some((3.469622633848885, 0.029159412807033838)),
            true,
            false,
            25.0,
        ),
        (
            85,
            -0.29673221306887765,
            -0.09271181465384888,
            0.9823447779584287,
            Some((4.0140526883923116, -0.04622113749813898)),
            false,
            true,
            20.0,
        ),
        (
            99,
            -0.3413379845987622,
            -0.08422197196407999,
            8.554641253894584,
            None,
            true,
            false,
            25.0,
        ),
        (
            108,
            0.06002133000758625,
            -0.02372740838206895,
            8.363477719602287,
            None,
            true,
            false,
            25.0,
        ),
        (
            110,
            -0.35511974380531774,
            -0.05341814138653711,
            9.417118428132147,
            None,
            true,
            true,
            40.0,
        ),
        (
            123,
            0.19778480912595287,
            0.09515230052214735,
            6.07499746813976,
            None,
            false,
            true,
            40.0,
        ),
        (
            135,
            -0.2037183571802874,
            -0.0640717706014143,
            2.8305378786411453,
            Some((1.119922483562553, -0.03445328369293918)),
            false,
            true,
            20.0,
        ),
        (
            145,
            0.46933785840886433,
            0.055202213457749394,
            2.7689170889720387,
            Some((5.927013867423784, 0.0020831973209770732)),
            false,
            true,
            20.0,
        ),
        (
            152,
            0.17626713707965047,
            -0.06697360537661641,
            10.177979889625751,
            Some((3.320730353002156, -0.04303157941860563)),
            true,
            false,
            25.0,
        ),
        (
            153,
            0.43607268240353403,
            -0.013352750618611672,
            -2.1701310695176095,
            Some((6.736009617731412, 0.04472184270469143)),
            false,
            false,
            20.0,
        ),
        (
            162,
            -0.2684002391384739,
            -0.025585005296095184,
            4.403166369059652,
            Some((5.040193079071167, -0.041391908447403994)),
            false,
            false,
            40.0,
        ),
        (
            172,
            0.45234586856225767,
            -0.01825607367969269,
            -0.7711811875971635,
            Some((7.554927873245495, -0.004406563302876587)),
            false,
            true,
            20.0,
        ),
        (
            187,
            -0.2879023326382927,
            0.023955466685664256,
            -1.1116817837417217,
            Some((4.243489692328579, 0.024815369915283353)),
            false,
            false,
            40.0,
        ),
        (
            201,
            0.011252332605226734,
            0.04763768680284958,
            2.466706644536395,
            Some((4.6836918234710305, -0.04757854304468846)),
            false,
            false,
            25.0,
        ),
        (
            212,
            0.1883828825982483,
            -0.09211454258191881,
            2.680153741817673,
            None,
            true,
            false,
            20.0,
        ),
        (
            215,
            0.07653592067086323,
            -0.045177415503905194,
            5.904774851317837,
            Some((4.201121269362338, 0.03171886934274058)),
            true,
            false,
            40.0,
        ),
        (
            221,
            -0.38831119558377714,
            0.09681410026793821,
            5.959063598890829,
            None,
            true,
            false,
            40.0,
        ),
        (
            226,
            0.3628309732381543,
            -0.06516752272496798,
            8.170345046980033,
            Some((2.5004037922313365, -0.04373796314422425)),
            true,
            true,
            10.0,
        ),
        (
            240,
            -0.06552084076943632,
            -0.0007805046273279687,
            14.35412709317719,
            Some((3.6068970226836807, 0.004630196874258322)),
            true,
            true,
            25.0,
        ),
        (
            250,
            0.36987492652851617,
            0.028248974889628853,
            12.163971349409639,
            Some((1.3748576703114672, -0.0014587351222731665)),
            true,
            false,
            25.0,
        ),
        (
            262,
            -0.1802641296039572,
            -0.03113447404482761,
            5.885370510162801,
            None,
            true,
            true,
            10.0,
        ),
        (
            264,
            0.35668464113860754,
            0.0561284646189672,
            4.960344287362386,
            Some((5.617527662842563, 0.009961385387376828)),
            false,
            false,
            40.0,
        ),
        (
            274,
            -0.34723654910214674,
            0.08107492804929892,
            -2.522483020327291,
            Some((2.574712784452587, -0.03930565346842932)),
            false,
            true,
            20.0,
        ),
        (
            285,
            -0.43717113350576753,
            0.07720381072747601,
            12.778011398324287,
            Some((3.931638115572445, 0.04557639986977251)),
            false,
            true,
            40.0,
        ),
    ];
    for (i, gx, gy, z0, rocha, rev, curva, passo) in CASOS.iter().copied() {
        let c = Caso {
            gx,
            gy,
            z0,
            rocha,
            rev,
            curva,
        };
        let terreno = c.terreno();
        let rocha_t = c.rocha();
        let corr = Corredor::calcular(
            &eixo(c.curva),
            &perfil(),
            &terreno,
            rocha_t.as_ref(),
            &secao(&c),
            &estacas(passo),
        );
        let corr = corr.unwrap_or_else(|e| panic!("caso {i}: {e}"));
        assert!(
            colar(&terreno, corr.escavacao()).is_ok(),
            "caso {i}: colagem recusou"
        );
    }
}

/// D7 (teste da própria conta): a grade de `juncoes_em_triangulos` acha a junção em T e só ela. Um
/// vértice (1; 0) no meio da aresta (0; 0)–(2; 0) de um triângulo, com a face de cima de outro
/// triângulo que não o encosta: uma junção. Sem o vértice, nenhuma. Sem a grade (varredura de todos
/// contra todos) a conta é a mesma; o teste pega a grade errada (célula de fim, folga).
#[test]
fn m1_juncao_em_t_conhecida_acha_uma_so() {
    let p = |x: f64, y: f64, z: f64| Ponto3::novo(x, y, z);
    let t1 = [p(0.0, 0.0, 0.0), p(2.0, 0.0, 0.0), p(0.0, 2.0, 0.0)];
    let t2 = [p(1.0, 0.0, 0.0), p(3.0, -2.0, 0.0), p(-1.0, -2.0, 0.0)];
    assert_eq!(juncoes_em_triangulos(&[t1, t2]), 1);
    assert_eq!(juncoes_em_triangulos(&[t1]), 0);
    // junção sobre a divisa de células (x = −1 m separa as células −2 e −1). O vértice está a
    // 5e-10 m do lado da aresta, dentro da tolerância de 1e-9, e cai na célula −2: só a folga da
    // caixa da aresta o acha. Conta uma vez.
    let t3 = [p(-1.0, 0.0, 0.0), p(-1.0, 4.0, 0.0), p(-3.0, 0.0, 0.0)];
    let t4 = [
        p(-1.0, 0.0, 0.0),
        p(-2.0, -1.0, 0.0),
        p(-1.0 - 5e-10, 2.0, 0.0),
    ];
    assert_eq!(juncoes_em_triangulos(&[t3, t4]), 1);
}

/// D3 (regime por lado): no C4R a rocha já está no lado direito desde a estaca 10, e o lado esquerdo
/// só entra em rocha perto de y = 44. Cada lado tem de achar as suas trocas: o número de extras do
/// C4R é o medido (rodada 3), e nenhum aviso de ligação incompleta.
#[test]
fn d3_c4r_extras_de_cada_lado_e_sem_aviso() {
    let c = Caso {
        rocha: Some((4.0, 0.0)),
        rev: true,
        ..Caso::novo(0.3, 0.05, 3.0)
    };
    let (corr, _) = corredor(&c, 20.0);
    let incompletas = corr
        .avisos()
        .iter()
        .filter(|a| matches!(a, AvisoCorredor::LigacaoIncompleta { .. }))
        .count();
    assert_eq!(incompletas, 0, "avisos: {:?}", corr.avisos());
    assert_eq!(
        corr.estacas_extras().len(),
        98,
        "extras do C4R (medido na rodada 3)"
    );
}

/// E2 (ponta a ponta do aviso `LigacaoIncompleta`): um par de 500 m (estacas 10 e 510) bate no
/// limite de 64 trocas nos dois lados. Rocha em onda (0,3x + 1,5 sen(2πy/97)) com revestimento sobre
/// terreno ondulado (6 + 0,3x + 3 sen(2πy/300)); grade de 10 m em x de −40 a 40 e faixa de 30 m. Cada
/// lado fica com 128 extras (256 no total, medido) e sai um aviso com as duas estacas, o lado e o
/// texto do `Display`, nessa ordem (esquerdo, depois direito). Medido ao procurar o caso: com 400 m,
/// 300 m e 200 m o par não bate no limite.
#[test]
fn e2_ligacao_que_bate_no_limite_sai_um_aviso_por_lado() {
    let terreno = grade_em(-40.0, 40.0, -10.0, 560.0, 10.0, |x, y| {
        6.0 + 0.3 * x + 3.0 * (2.0 * std::f64::consts::PI * y / 300.0).sin()
    });
    let rocha = grade_em(-40.0, 40.0, -10.0, 560.0, 10.0, |x, y| {
        0.3 * x + 1.5 * (2.0 * std::f64::consts::PI * y / 97.0).sin()
    });
    let eixo = EixoPlanta::novo(
        Estaca(0.0),
        vec![ElementoPlanta::Reta {
            a: Ponto2::novo(0.0, 0.0),
            b: Ponto2::novo(0.0, 550.0),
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
            estaca: Estaca(550.0),
            cota: 0.0,
            curva: None,
        },
    ])
    .unwrap();
    let rev = Revestimento {
        espessura_fundo: 0.3,
        espessura_taludes: 0.3,
        altura: 3.0,
        material: "concreto".to_string(),
    };
    let secao = SecaoTipoCanal::nova(4.0, lado(true), lado(true), Some(rev), 30.0).unwrap();
    let corr = Corredor::calcular(
        &eixo,
        &perfil,
        &terreno,
        Some(&rocha),
        &secao,
        &[Estaca(10.0), Estaca(510.0)],
    )
    .unwrap();
    let incompletas: Vec<&AvisoCorredor> = corr
        .avisos()
        .iter()
        .filter(|a| matches!(a, AvisoCorredor::LigacaoIncompleta { .. }))
        .collect();
    assert_eq!(incompletas.len(), 2, "avisos: {:?}", corr.avisos());
    let quem: Vec<(f64, f64, Lado)> = incompletas
        .iter()
        .filter_map(|a| match a {
            AvisoCorredor::LigacaoIncompleta {
                estaca,
                outra_estaca,
                lado: l,
            } => Some((estaca.metros(), outra_estaca.metros(), *l)),
            _ => None,
        })
        .collect();
    assert_eq!(
        quem,
        vec![(10.0, 510.0, Lado::Esquerdo), (10.0, 510.0, Lado::Direito)]
    );
    assert_eq!(
        incompletas[0].to_string(),
        "ligação incompleta entre as estacas 10.000 m e 510.000 m (lado esquerdo): limite de \
         seções extras atingido"
    );
    assert_eq!(
        corr.estacas_extras().len(),
        256,
        "extras (medido na rodada 5)"
    );
}

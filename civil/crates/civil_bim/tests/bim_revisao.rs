#![allow(missing_docs)]

//! Casos da revisão do motor BIM (sapata, viga T, muro, bueiro, laje em UTM, contornos com
//! repetidos e autointerseção, dimensões nulas, IFC válido e malha fechada em 1.600 elementos
//! pseudo-aleatórios).

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

use civil_base::tol;
use civil_bim::{
    AcoTipoBim, BarraBim, ElementoBim, ErroBim, MalhaBim, MaterialConcreto, ProjetoBim,
    TipoElementoBim, VersaoIfc, exportar_ifc_com_armaduras, gerar_malha, volume_malha_fechada,
};

fn mat() -> MaterialConcreto {
    MaterialConcreto::padrao()
}

fn assert_rel(calculado: f64, esperado: f64, contexto: &str) {
    assert!(
        tol::igual_relativa_teste(calculado, esperado),
        "{contexto}: calculado={calculado}, esperado={esperado}"
    );
}

/// Malha fechada e orientada: sem vértices de mesma posição, sem triângulo degenerado, cada aresta
/// dirigida `(i, j)` aparece uma vez e `(j, i)` também uma vez, e o volume com origem no centro
/// da caixa envolvente é positivo.
fn malha_fechada_orientada(malha: &MalhaBim) -> bool {
    let vs = &malha.vertices;
    for (i, a) in vs.iter().enumerate() {
        for b in vs.iter().skip(i + 1) {
            let [ax, ay, az] = *a;
            let [bx, by, bz] = *b;
            let d = (ax - bx).hypot(ay - by).hypot(az - bz);
            if d < 1e-9 {
                return false;
            }
        }
    }
    let n = vs.len();
    let mut arestas: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for &[i, j, k] in &malha.faces_triangulares {
        if i == j || j == k || i == k || i >= n || j >= n || k >= n {
            return false;
        }
        for par in [(i, j), (j, k), (k, i)] {
            *arestas.entry(par).or_insert(0) += 1;
        }
    }
    for (&(x, y), &c) in &arestas {
        if c != 1 || arestas.get(&(y, x)) != Some(&1) {
            return false;
        }
    }
    if vs.is_empty() {
        return false;
    }
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for p in vs {
        for ((m, mx), &c) in min.iter_mut().zip(max.iter_mut()).zip(p.iter()) {
            *m = m.min(c);
            *mx = mx.max(c);
        }
    }
    let origem = [0, 1, 2].map(|k| {
        let (lo, hi) = (
            min.get(k).copied().unwrap_or(0.0),
            max.get(k).copied().unwrap_or(0.0),
        );
        0.5 * (lo + hi)
    });
    let mut vol = 0.0;
    for &[i, j, k] in &malha.faces_triangulares {
        let (Some(&vi), Some(&vj), Some(&vk)) = (vs.get(i), vs.get(j), vs.get(k)) else {
            return false;
        };
        let a = sub(vi, origem);
        let b = sub(vj, origem);
        let c = sub(vk, origem);
        vol += dot(a, cross(b, c)) / 6.0;
    }
    vol > 0.0
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    let [ax, ay, az] = a;
    let [bx, by, bz] = b;
    [ax - bx, ay - by, az - bz]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    let [ax, ay, az] = a;
    let [bx, by, bz] = b;
    ax * bx + ay * by + az * bz
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    let [ax, ay, az] = a;
    let [bx, by, bz] = b;
    [ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx]
}

/// Gerador congruencial linear (sem crate externa).
struct Lcg(u64);

impl Lcg {
    /// Uniforme em [0, 1).
    fn prox(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Uniforme em [a, b).
    fn faixa(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.prox()
    }

    /// Sinal aleatório, +1.0 ou -1.0.
    fn sinal(&mut self) -> f64 {
        if self.prox() < 0.5 { -1.0 } else { 1.0 }
    }

    /// Origem dentro de um terço dos casos, em coordenadas UTM.
    fn origem(&mut self) -> [f64; 3] {
        if self.prox() < 1.0 / 3.0 {
            [
                650_000.0 + self.faixa(0.0, 50.0),
                7_100_000.0 + self.faixa(0.0, 50.0),
                self.faixa(-5.0, 5.0),
            ]
        } else {
            [
                self.faixa(-50.0, 50.0),
                self.faixa(-50.0, 50.0),
                self.faixa(-5.0, 5.0),
            ]
        }
    }

    /// Eixo com comprimento de pelo menos 2 m.
    fn eixo(&mut self, a: [f64; 3]) -> [f64; 3] {
        let dx = self.sinal() * self.faixa(2.0, 10.0);
        let dy = self.faixa(-8.0, 8.0);
        let dz = self.faixa(-2.0, 2.0);
        [a[0] + dx, a[1] + dy, a[2] + dz]
    }
}

/// Elemento pseudo-aleatório válido do tipo `t` (0..8).
fn elemento_aleatorio(t: usize, g: &mut Lcg, id: usize) -> ElementoBim {
    let id = format!("R{t}-{id}");
    let pav = "Pav".to_owned();
    match t {
        0 => ElementoBim::PilarRetangular {
            id,
            pavimento: pav,
            base: g.origem(),
            largura: g.faixa(0.2, 2.0),
            profundidade: g.faixa(0.2, 2.0),
            altura: g.faixa(0.3, 6.0),
            rotacao_rad: g.faixa(-PI, PI),
            material: mat(),
        },
        1 => ElementoBim::PilarCircular {
            id,
            pavimento: pav,
            base: g.origem(),
            diametro: g.faixa(0.2, 2.0),
            altura: g.faixa(0.3, 6.0),
            material: mat(),
        },
        2 => {
            let inicio = g.origem();
            let fim = g.eixo(inicio);
            ElementoBim::VigaRetangular {
                id,
                pavimento: pav,
                inicio,
                fim,
                largura: g.faixa(0.15, 1.0),
                altura: g.faixa(0.2, 1.5),
                material: mat(),
            }
        }
        3 => {
            let inicio = g.origem();
            let fim = g.eixo(inicio);
            let alma = g.faixa(0.15, 0.6);
            let espessura_mesa = g.faixa(0.08, 0.5);
            ElementoBim::VigaT {
                id,
                pavimento: pav,
                inicio,
                fim,
                largura_mesa: alma + g.faixa(0.0, 1.0),
                espessura_mesa,
                largura_alma: alma,
                altura_total: espessura_mesa + g.faixa(0.1, 1.5),
                material: mat(),
            }
        }
        4 => {
            // Contorno estrelado: ângulos crescentes ao redor do centro, com intervalos menores que
            // pi (perturbação de +-20% do passo), o que garante um polígono simples.
            let centro = g.origem();
            let n = 3 + (g.prox() * 7.0) as usize;
            let passo = 2.0 * PI / n as f64;
            let contorno: Vec<[f64; 2]> = (0..n)
                .map(|k| {
                    let a = passo * (k as f64 + g.faixa(-0.2, 0.2));
                    let r = g.faixa(1.0, 5.0);
                    [centro[0] + r * a.cos(), centro[1] + r * a.sin()]
                })
                .collect();
            ElementoBim::LajeMacica {
                id,
                pavimento: pav,
                contorno_xy: contorno,
                cota_topo: g.faixa(0.0, 10.0),
                espessura: g.faixa(0.1, 0.6),
                material: mat(),
            }
        }
        5 => {
            let lx = g.faixa(0.5, 3.0);
            let ly = g.faixa(0.5, 3.0);
            ElementoBim::SapataIsolada {
                id,
                pavimento: pav,
                centro_base: g.origem(),
                largura_x: lx,
                largura_y: ly,
                altura_base: g.faixa(0.2, 1.0),
                altura_pescoco: g.faixa(0.2, 1.5),
                topo_x: lx * g.faixa(0.2, 1.0),
                topo_y: ly * g.faixa(0.2, 1.0),
                material: mat(),
            }
        }
        6 => {
            let inicio = g.origem();
            let fim = g.eixo(inicio);
            ElementoBim::MuroArrimo {
                id,
                pavimento: pav,
                inicio,
                fim,
                espessura_base: g.faixa(0.3, 1.0),
                espessura_topo: g.faixa(0.2, 0.6),
                altura: g.faixa(1.0, 5.0),
                largura_sapata: g.faixa(0.8, 3.0),
                espessura_sapata: g.faixa(0.2, 0.8),
                material: mat(),
            }
        }
        _ => {
            let inicio = g.origem();
            let fim = g.eixo(inicio);
            ElementoBim::BueiroCelular {
                id,
                pavimento: pav,
                inicio,
                fim,
                celulas: 1 + (g.prox() * 3.0) as u32,
                largura_interna: g.faixa(0.5, 3.0),
                altura_interna: g.faixa(0.5, 3.0),
                espessura_parede: g.faixa(0.15, 0.6),
                espessura_laje: g.faixa(0.15, 0.6),
                material: mat(),
            }
        }
    }
}

fn todos_os_8_elementos() -> Vec<ElementoBim> {
    vec![
        ElementoBim::PilarRetangular {
            id: "P1".to_owned(),
            pavimento: "Térreo".to_owned(),
            base: [10.0, 20.0, 0.0],
            largura: 0.4,
            profundidade: 0.6,
            altura: 3.0,
            rotacao_rad: PI / 4.0,
            material: mat(),
        },
        ElementoBim::PilarCircular {
            id: "P2".to_owned(),
            pavimento: "Térreo".to_owned(),
            base: [15.0, 20.0, 0.0],
            diametro: 0.5,
            altura: 3.2,
            material: mat(),
        },
        ElementoBim::VigaRetangular {
            id: "V1".to_owned(),
            pavimento: "1º Pavimento".to_owned(),
            inicio: [0.0, 0.0, 3.0],
            fim: [6.0, 8.0, 3.0],
            largura: 0.25,
            altura: 0.6,
            material: mat(),
        },
        ElementoBim::VigaT {
            id: "VT1".to_owned(),
            pavimento: "1º Pavimento".to_owned(),
            inicio: [0.0, 5.0, 3.0],
            fim: [8.0, 5.0, 4.0],
            largura_mesa: 0.8,
            espessura_mesa: 0.15,
            largura_alma: 0.25,
            altura_total: 0.75,
            material: mat(),
        },
        ElementoBim::LajeMacica {
            id: "L1".to_owned(),
            pavimento: "1º Pavimento".to_owned(),
            contorno_xy: vec![
                [0.0, 0.0],
                [10.0, 0.0],
                [10.0, 4.0],
                [4.0, 4.0],
                [4.0, 8.0],
                [0.0, 8.0],
            ],
            cota_topo: 3.15,
            espessura: 0.15,
            material: mat(),
        },
        ElementoBim::SapataIsolada {
            id: "S1".to_owned(),
            pavimento: "Fundação".to_owned(),
            centro_base: [10.0, 20.0, -1.5],
            largura_x: 2.0,
            largura_y: 1.6,
            altura_base: 0.4,
            altura_pescoco: 0.6,
            topo_x: 0.6,
            topo_y: 0.8,
            material: mat(),
        },
        ElementoBim::MuroArrimo {
            id: "M1".to_owned(),
            pavimento: "Fundação".to_owned(),
            inicio: [0.0, 0.0, -2.0],
            fim: [12.0, 0.0, -2.0],
            espessura_base: 0.5,
            espessura_topo: 0.25,
            altura: 3.0,
            largura_sapata: 1.8,
            espessura_sapata: 0.4,
            material: mat(),
        },
        ElementoBim::BueiroCelular {
            id: "BC1".to_owned(),
            pavimento: "Fundação".to_owned(),
            inicio: [20.0, 0.0, -3.0],
            fim: [20.0, 15.0, -3.0],
            celulas: 2,
            largura_interna: 2.0,
            altura_interna: 1.5,
            espessura_parede: 0.25,
            espessura_laje: 0.3,
            material: mat(),
        },
    ]
}

#[test]
fn sapata_retangular() -> Result<(), ErroBim> {
    let el = ElementoBim::SapataIsolada {
        id: "S".to_owned(),
        pavimento: "F".to_owned(),
        centro_base: [0.0, 0.0, 0.0],
        largura_x: 2.0,
        largura_y: 1.2,
        altura_base: 0.5,
        altura_pescoco: 0.6,
        topo_x: 0.5,
        topo_y: 0.4,
        material: mat(),
    };
    let q = el.quantitativo()?;
    assert_rel(q.volume_m3, 1.86, "sapata volume");
    assert_rel(q.area_forma_m2, 6.539_525_454_715_879, "sapata forma");
    assert_rel(q.centroide[2], 0.409_677_419_354_838_7, "sapata zc");
    let malha = gerar_malha(&el)?;
    assert!(malha_fechada_orientada(&malha));
    assert_rel(volume_malha_fechada(&malha)?, 1.86, "sapata volume malha");
    Ok(())
}

#[test]
fn viga_t_centroide() -> Result<(), ErroBim> {
    let el = ElementoBim::VigaT {
        id: "VT".to_owned(),
        pavimento: "P".to_owned(),
        inicio: [0.0, 0.0, 0.0],
        fim: [6.0, 0.0, 0.0],
        largura_mesa: 1.2,
        espessura_mesa: 0.15,
        largura_alma: 0.25,
        altura_total: 0.8,
        material: mat(),
    };
    let q = el.quantitativo()?;
    assert_rel(q.volume_m3, 2.055, "viga T volume");
    assert_rel(q.area_forma_m2, 16.8, "viga T forma");
    assert_rel(
        q.centroide[2],
        0.135_218_978_102_189_75,
        "viga T centroide z",
    );
    Ok(())
}

#[test]
fn muro_centroide_forma() -> Result<(), ErroBim> {
    let el = ElementoBim::MuroArrimo {
        id: "M".to_owned(),
        pavimento: "P".to_owned(),
        inicio: [0.0, 0.0, 0.0],
        fim: [12.0, 0.0, 0.0],
        espessura_base: 0.6,
        espessura_topo: 0.3,
        altura: 4.0,
        largura_sapata: 2.5,
        espessura_sapata: 0.5,
        material: mat(),
    };
    let q = el.quantitativo()?;
    assert_rel(q.volume_m3, 36.6, "muro volume");
    assert_rel(q.area_forma_m2, 108.067_476_286_202_08, "muro forma");
    assert_rel(q.centroide[2], 1.446_721_311_475_409_8, "muro centroide z");
    Ok(())
}

#[test]
fn bueiro_2_celulas() -> Result<(), ErroBim> {
    let el = ElementoBim::BueiroCelular {
        id: "B".to_owned(),
        pavimento: "P".to_owned(),
        inicio: [0.0, 0.0, 0.0],
        fim: [15.0, 0.0, 0.0],
        celulas: 2,
        largura_interna: 2.0,
        altura_interna: 1.5,
        espessura_parede: 0.25,
        espessura_laje: 0.3,
        material: mat(),
    };
    let q = el.quantitativo()?;
    assert_rel(q.volume_m3, 59.625, "bueiro volume");
    assert_rel(q.area_forma_m2, 273.0, "bueiro forma");
    let malha = gerar_malha(&el)?;
    assert!(
        malha_fechada_orientada(&malha),
        "bueiro: malha não fechada/orientada"
    );
    assert_rel(
        volume_malha_fechada(&malha)?,
        59.625,
        "bueiro volume da malha",
    );
    Ok(())
}

#[test]
fn pilar_girado_caixa() -> Result<(), ErroBim> {
    let el = ElementoBim::PilarRetangular {
        id: "PG".to_owned(),
        pavimento: "P".to_owned(),
        base: [10.0, 5.0, 0.0],
        largura: 0.4,
        profundidade: 0.6,
        altura: 3.0,
        rotacao_rad: 0.5,
        material: mat(),
    };
    let q = el.quantitativo()?;
    let esp_min = [9.680_655_826_040_665, 4.640_840_123_712_048, 0.0];
    let esp_max = [10.319_344_173_959_335, 5.359_159_876_287_952, 3.0];
    for (c, e) in q.aabb_min.iter().zip(esp_min.iter()) {
        assert_rel(*c, *e, "pilar girado aabb_min");
    }
    for (c, e) in q.aabb_max.iter().zip(esp_max.iter()) {
        assert_rel(*c, *e, "pilar girado aabb_max");
    }
    Ok(())
}

#[test]
fn laje_utm() -> Result<(), ErroBim> {
    let contorno = vec![
        [650_317.557_197_793_9, 7_100_302.392_288_367],
        [650_311.583_322_169_4, 7_100_298.400_498_575],
        [650_305.139_392_989_5, 7_100_304.809_466_802_5],
        [650_303.834_180_875_8, 7_100_307.301_017_619],
        [650_293.954_262_676_3, 7_100_303.103_973_317],
        [650_300.984_626_602_6, 7_100_309.561_711_314],
        [650_297.003_774_333_4, 7_100_314.258_812_935],
        [650_300.131_545_345_3, 7_100_318.235_557_87],
        [650_305.139_392_989_5, 7_100_313.577_906_756],
        [650_306.544_605_981_9, 7_100_311.995_611_613],
        [650_309.405_490_742_6, 7_100_312.024_744],
        [650_314.392_141_118, 7_100_309.561_711_314],
    ];
    let el = ElementoBim::LajeMacica {
        id: "LU".to_owned(),
        pavimento: "P".to_owned(),
        contorno_xy: contorno,
        cota_topo: 80.693_148_874_636_62,
        espessura: 0.323_470_235_251_215_15,
        material: mat(),
    };
    let q = el.quantitativo()?;
    let area = 180.638_605_205_606_35;
    let vol = 58.431_212_121_308_87;
    let espessura = 0.323_470_235_251_215_15;
    assert_rel(q.volume_m3, vol, "laje UTM volume");
    assert_rel(q.volume_m3 / espessura, area, "laje UTM área");
    assert!(
        tol::igual_comprimento(q.centroide[0], 650_307.117_410),
        "centroide x: {}",
        q.centroide[0]
    );
    assert!(
        tol::igual_comprimento(q.centroide[1], 7_100_307.792_050),
        "centroide y: {}",
        q.centroide[1]
    );
    let malha = gerar_malha(&el)?;
    assert!(malha_fechada_orientada(&malha));
    assert_rel(
        volume_malha_fechada(&malha)?,
        vol,
        "laje UTM volume da malha",
    );
    Ok(())
}

#[test]
fn viga_t_mesa_igual_alma() -> Result<(), ErroBim> {
    let el = ElementoBim::VigaT {
        id: "VT".to_owned(),
        pavimento: "P".to_owned(),
        inicio: [0.0, 0.0, 0.0],
        fim: [5.0, 0.0, 0.0],
        largura_mesa: 0.3,
        espessura_mesa: 0.1,
        largura_alma: 0.3,
        altura_total: 0.6,
        material: mat(),
    };
    let malha = gerar_malha(&el)?;
    assert!(malha_fechada_orientada(&malha));
    assert_rel(volume_malha_fechada(&malha)?, 0.9, "viga T mesa = alma");
    Ok(())
}

#[test]
fn muro_parede_igual_sapata() -> Result<(), ErroBim> {
    let el = ElementoBim::MuroArrimo {
        id: "M".to_owned(),
        pavimento: "P".to_owned(),
        inicio: [0.0, 0.0, 0.0],
        fim: [5.0, 0.0, 0.0],
        espessura_base: 1.0,
        espessura_topo: 0.3,
        altura: 3.0,
        largura_sapata: 1.0,
        espessura_sapata: 0.4,
        material: mat(),
    };
    let malha = gerar_malha(&el)?;
    assert!(malha_fechada_orientada(&malha));
    assert_rel(volume_malha_fechada(&malha)?, 11.75, "muro parede = sapata");
    Ok(())
}

#[test]
fn laje_fecho_repetido() -> Result<(), ErroBim> {
    let el = ElementoBim::LajeMacica {
        id: "LF".to_owned(),
        pavimento: "P".to_owned(),
        contorno_xy: vec![[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 3.0], [0.0, 0.0]],
        cota_topo: 3.0,
        espessura: 0.2,
        material: mat(),
    };
    let malha = gerar_malha(&el)?;
    assert!(malha_fechada_orientada(&malha));
    assert_rel(
        volume_malha_fechada(&malha)?,
        2.4,
        "laje com fecho repetido",
    );
    Ok(())
}

#[test]
fn laje_borboleta_recusada() {
    let el = ElementoBim::LajeMacica {
        id: "LB".to_owned(),
        pavimento: "P".to_owned(),
        contorno_xy: vec![[0.0, 0.0], [6.0, 3.0], [6.0, 0.0], [0.0, 1.0]],
        cota_topo: 3.0,
        espessura: 0.2,
        material: mat(),
    };
    assert!(matches!(
        el.validar(),
        Err(ErroBim::GeometriaDegenerada { .. })
    ));
    assert!(matches!(
        gerar_malha(&el),
        Err(ErroBim::GeometriaDegenerada { .. })
    ));
}

#[test]
fn sapata_topo_maior_recusada() {
    let el = ElementoBim::SapataIsolada {
        id: "S".to_owned(),
        pavimento: "F".to_owned(),
        centro_base: [0.0, 0.0, 0.0],
        largura_x: 1.0,
        largura_y: 1.0,
        altura_base: 0.4,
        altura_pescoco: 0.5,
        topo_x: 3.0,
        topo_y: 0.5,
        material: mat(),
    };
    assert!(matches!(
        el.validar(),
        Err(ErroBim::ParametroInvalido { .. })
    ));
    // Topo igual à base é aceito (só recusa topo maior).
    let igual = ElementoBim::SapataIsolada {
        id: "S".to_owned(),
        pavimento: "F".to_owned(),
        centro_base: [0.0, 0.0, 0.0],
        largura_x: 1.0,
        largura_y: 1.0,
        altura_base: 0.4,
        altura_pescoco: 0.5,
        topo_x: 1.0,
        topo_y: 1.0,
        material: mat(),
    };
    assert!(igual.validar().is_ok(), "topo igual à base deve ser aceito");
}

#[test]
fn dimensao_zero_recusada_em_cada_tipo() {
    let zeros = [
        ElementoBim::PilarRetangular {
            id: "a".to_owned(),
            pavimento: "P".to_owned(),
            base: [0.0; 3],
            largura: 0.0,
            profundidade: 0.4,
            altura: 3.0,
            rotacao_rad: 0.0,
            material: mat(),
        },
        ElementoBim::PilarCircular {
            id: "b".to_owned(),
            pavimento: "P".to_owned(),
            base: [0.0; 3],
            diametro: 0.0,
            altura: 3.0,
            material: mat(),
        },
        ElementoBim::VigaRetangular {
            id: "c".to_owned(),
            pavimento: "P".to_owned(),
            inicio: [0.0; 3],
            fim: [5.0, 0.0, 0.0],
            largura: 0.0,
            altura: 0.5,
            material: mat(),
        },
        ElementoBim::VigaT {
            id: "d".to_owned(),
            pavimento: "P".to_owned(),
            inicio: [0.0; 3],
            fim: [5.0, 0.0, 0.0],
            largura_mesa: 0.0,
            espessura_mesa: 0.1,
            largura_alma: 0.2,
            altura_total: 0.5,
            material: mat(),
        },
        ElementoBim::LajeMacica {
            id: "e".to_owned(),
            pavimento: "P".to_owned(),
            contorno_xy: vec![[0.0, 0.0], [2.0, 0.0], [2.0, 2.0]],
            cota_topo: 3.0,
            espessura: 0.0,
            material: mat(),
        },
        ElementoBim::SapataIsolada {
            id: "f".to_owned(),
            pavimento: "P".to_owned(),
            centro_base: [0.0; 3],
            largura_x: 0.0,
            largura_y: 1.0,
            altura_base: 0.4,
            altura_pescoco: 0.5,
            topo_x: 0.3,
            topo_y: 0.3,
            material: mat(),
        },
        ElementoBim::MuroArrimo {
            id: "g".to_owned(),
            pavimento: "P".to_owned(),
            inicio: [0.0; 3],
            fim: [5.0, 0.0, 0.0],
            espessura_base: 0.5,
            espessura_topo: 0.3,
            altura: 2.0,
            largura_sapata: 0.0,
            espessura_sapata: 0.4,
            material: mat(),
        },
        ElementoBim::BueiroCelular {
            id: "h".to_owned(),
            pavimento: "P".to_owned(),
            inicio: [0.0; 3],
            fim: [5.0, 0.0, 0.0],
            celulas: 1,
            largura_interna: 0.0,
            altura_interna: 1.5,
            espessura_parede: 0.2,
            espessura_laje: 0.25,
            material: mat(),
        },
    ];
    for el in &zeros {
        assert!(
            matches!(el.validar(), Err(ErroBim::DimensaoInvalida { .. })),
            "{}: esperado DimensaoInvalida, veio {:?}",
            el.id(),
            el.validar()
        );
    }
}

/// Referências `#n` de uma linha STEP, em ordem.
fn refs(linha: &str) -> Vec<usize> {
    linha
        .split('#')
        .skip(1)
        .filter_map(|t| {
            let digitos: String = t.chars().take_while(char::is_ascii_digit).collect();
            digitos.parse::<usize>().ok()
        })
        .collect()
}

/// Número da entidade de uma linha `#n=...`.
fn id_da_linha(linha: &str) -> Option<usize> {
    linha
        .split('=')
        .next()?
        .strip_prefix('#')?
        .parse::<usize>()
        .ok()
}

/// Primeiro atributo texto (GUID) de uma entidade `#n=IFCXXX('guid', ...`.
fn guid_da_linha(linha: &str) -> Option<&str> {
    let partes: Vec<&str> = linha.split('\'').collect();
    let guid = partes.get(1).copied()?;
    let formato_guid = guid.len() == 22
        && guid
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$');
    if linha.contains("=IFC") && formato_guid && linha.contains("('") {
        Some(guid)
    } else {
        None
    }
}

fn todos_guids(ifc: &str) -> Vec<String> {
    ifc.lines()
        .filter_map(|l| guid_da_linha(l).map(str::to_owned))
        .collect()
}

/// GUID por nome dos elementos BIM (linhas de entidade de elemento, nome no 3º atributo).
fn guid_por_elemento(ifc: &str) -> BTreeMap<String, String> {
    const TIPOS: [&str; 7] = [
        "=IFCCOLUMN(",
        "=IFCBEAM(",
        "=IFCSLAB(",
        "=IFCFOOTING(",
        "=IFCWALL(",
        "=IFCCIVILELEMENT(",
        "=IFCBUILDINGELEMENTPROXY(",
    ];
    let mut mapa = BTreeMap::new();
    for linha in ifc.lines() {
        if !TIPOS.iter().any(|t| linha.contains(t)) {
            continue;
        }
        let partes: Vec<&str> = linha.split('\'').collect();
        if let (Some(guid), Some(nome)) = (partes.get(1), partes.get(3)) {
            mapa.insert((*nome).to_owned(), (*guid).to_owned());
        }
    }
    mapa
}

/// Real como o exportador grava: 9 casas no máximo, sem expoente, sempre com ponto.
fn real_stp(x: f64) -> String {
    let arredondado = (x * 1e9).round() / 1e9;
    let texto = format!("{arredondado}");
    if texto.contains('.') {
        texto
    } else {
        format!("{texto}.")
    }
}

fn projeto_ifc(elementos: Vec<ElementoBim>) -> ProjetoBim {
    ProjetoBim {
        nome: "Casa de Força \\ 'A'".to_owned(),
        autor: "Engenharia TRSul".to_owned(),
        organizacao: "TRSul".to_owned(),
        elementos,
    }
}

fn barras_teste() -> Vec<BarraBim> {
    vec![
        BarraBim {
            id_elemento_bim: "P1".to_owned(),
            posicao: "N1".to_owned(),
            aco_tipo: AcoTipoBim::Ca50,
            bitola_mm: 12.5,
            quantidade: 4,
            comprimento_cm: 300.0,
            peso_kg: BarraBim::peso_teorico_kg(12.5, 4, 300.0),
            espacamento_cm: Some(15.0),
            eixos: Vec::new(),
        },
        BarraBim {
            id_elemento_bim: String::new(),
            posicao: "N2".to_owned(),
            aco_tipo: AcoTipoBim::Ca60,
            bitola_mm: 6.3,
            quantidade: 10,
            comprimento_cm: 200.0,
            peso_kg: BarraBim::peso_teorico_kg(6.3, 10, 200.0),
            espacamento_cm: None,
            eixos: Vec::new(),
        },
    ]
}

#[test]
fn ifc_valido() -> Result<(), ErroBim> {
    let elementos = todos_os_8_elementos();
    let projeto = projeto_ifc(elementos.clone());
    let barras = barras_teste();
    let ifc4 = exportar_ifc_com_armaduras(&projeto, &barras, VersaoIfc::Ifc4)?;
    let ifc2 = exportar_ifc_com_armaduras(&projeto, &barras, VersaoIfc::Ifc2x3)?;

    // Arquivos para validação externa (ifcopenshell.validate), em target/tmp.
    let pasta = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    assert!(std::fs::write(pasta.join("revisao_ifc4.ifc"), &ifc4).is_ok());
    assert!(std::fs::write(pasta.join("revisao_ifc2x3.ifc"), &ifc2).is_ok());

    for (nome, ifc) in [("IFC4", &ifc4), ("IFC2X3", &ifc2)] {
        assert!(ifc.is_ascii(), "{nome}: byte fora de ASCII");
        assert!(
            ifc.contains("T\\X2\\00E9\\X0\\rreo"),
            "{nome}: Térreo sem escape"
        );
        assert!(
            ifc.contains("Funda\\X2\\00E700E3\\X0\\o"),
            "{nome}: Fundação sem escape"
        );
        assert!(
            ifc.contains("Casa de For\\X2\\00E7\\X0\\a \\\\ ''A''"),
            "{nome}: nome sem escape"
        );
        let guids = todos_guids(ifc);
        let distintos: BTreeSet<&String> = guids.iter().collect();
        assert_eq!(distintos.len(), guids.len(), "{nome}: GUIDs repetidos");
        assert!(guids.len() > 40, "{nome}: poucos GUIDs");
        for el in &elementos {
            let q = el.quantitativo()?;
            let esperado = format!(
                "IFCPROPERTYSINGLEVALUE('VolumeConcreto_m3',$,IFCREAL({}),$)",
                real_stp(q.volume_m3)
            );
            assert!(
                ifc.contains(&esperado),
                "{nome}: Pset de {} divergente",
                el.id()
            );
        }
    }
    assert!(ifc4.contains("ViewDefinition [ReferenceView_V1.2]"));
    assert!(ifc2.contains("ViewDefinition [CoordinationView_V2.0]"));
    assert!(!ifc4.contains("IFCSWEPTDISKSOLID("));
    assert!(!ifc4.contains("'SweptSolid'"));
    assert!(!ifc2.contains("IFCSWEPTDISKSOLID("));
    assert!(ifc2.contains("IFCBUILDINGELEMENTPROXY('"));
    assert!(!ifc2.contains("IFCCIVILELEMENT("));

    // Barra com hospedeiro entra em IFCRELAGGREGATES; barra sem hospedeiro, só na relação espacial.
    for ifc in [&ifc4, &ifc2] {
        let linhas: Vec<&str> = ifc.lines().collect();
        let mut barra_n1 = None;
        let mut barra_n2 = None;
        let mut storey_terreo = None;
        for linha in &linhas {
            if linha.contains("=IFCREINFORCINGBAR(") {
                let partes: Vec<&str> = linha.split('\'').collect();
                match partes.get(3) {
                    Some(&"N1") => barra_n1 = id_da_linha(linha),
                    Some(&"N2") => barra_n2 = id_da_linha(linha),
                    _ => {}
                }
            }
            if linha.contains("=IFCBUILDINGSTOREY(") && linha.contains("T\\X2\\00E9\\X0\\rreo") {
                storey_terreo = id_da_linha(linha);
            }
        }
        let (Some(n1), Some(n2), Some(st)) = (barra_n1, barra_n2, storey_terreo) else {
            return Err(ErroBim::ParametroInvalido {
                mensagem: "IFC sem barras N1/N2 ou sem pavimento Térreo".to_owned(),
            });
        };
        let agregada_n1 = linhas
            .iter()
            .any(|l| l.contains("=IFCRELAGGREGATES(") && refs(l).contains(&n1));
        let agregada_n2 = linhas
            .iter()
            .any(|l| l.contains("=IFCRELAGGREGATES(") && refs(l).contains(&n2));
        assert!(
            agregada_n1,
            "barra com hospedeiro deve estar em IFCRELAGGREGATES"
        );
        assert!(
            !agregada_n2,
            "barra sem hospedeiro não pode estar em IFCRELAGGREGATES"
        );
        let contida_n2 = linhas.iter().any(|l| {
            l.contains("=IFCRELCONTAINEDINSPATIALSTRUCTURE(")
                && refs(l).contains(&n2)
                && refs(l).contains(&st)
        });
        assert!(
            contida_n2,
            "barra sem hospedeiro deve estar no pavimento (relação espacial)"
        );
    }

    // Reordenar os elementos não muda o GUID de nenhum; conjunto de GUIDs igual.
    let mut invertidos = elementos.clone();
    invertidos.reverse();
    let projeto_inv = projeto_ifc(invertidos);
    let ifc4_inv = exportar_ifc_com_armaduras(&projeto_inv, &barras, VersaoIfc::Ifc4)?;
    let ifc2_inv = exportar_ifc_com_armaduras(&projeto_inv, &barras, VersaoIfc::Ifc2x3)?;
    let g4 = guid_por_elemento(&ifc4);
    assert_eq!(g4.len(), 8, "IFC4: elementos sem GUID identificado");
    assert_eq!(
        g4,
        guid_por_elemento(&ifc4_inv),
        "IFC4: reordenar mudou GUID"
    );
    assert_eq!(
        guid_por_elemento(&ifc2),
        guid_por_elemento(&ifc2_inv),
        "IFC2X3: reordenar mudou GUID"
    );
    let conjunto4: BTreeSet<String> = todos_guids(&ifc4).into_iter().collect();
    let conjunto4_inv: BTreeSet<String> = todos_guids(&ifc4_inv).into_iter().collect();
    assert_eq!(
        conjunto4, conjunto4_inv,
        "IFC4: conjunto de GUIDs mudou com a ordem"
    );
    Ok(())
}

#[test]
fn malha_fechada_todos_os_tipos_e_1600_aleatorios() -> Result<(), ErroBim> {
    for el in todos_os_8_elementos() {
        let malha = gerar_malha(&el)?;
        assert!(
            malha_fechada_orientada(&malha),
            "{}: malha não fechada/orientada",
            el.id()
        );
    }
    let mut g = Lcg(0x5EED_B1D1);
    for t in 0..8 {
        for i in 0..200 {
            let el = elemento_aleatorio(t, &mut g, i);
            let q = el.quantitativo()?;
            let malha = gerar_malha(&el)?;
            assert!(
                malha_fechada_orientada(&malha),
                "{} ({}): malha não fechada/orientada",
                el.id(),
                q.tipo
            );
            let vol = volume_malha_fechada(&malha)?;
            if el.tipo() == TipoElementoBim::PilarCircular {
                let rel = (vol - q.volume_m3).abs() / q.volume_m3;
                assert!(
                    tol::dentro_relativa_metodos(rel),
                    "{}: volume da malha {rel}",
                    el.id()
                );
            } else {
                // Coordenadas UTM (~7e6 m) limitam o erro relativo a ~1e-9 em peças pequenas: a
                // comparação é por volume absoluto (tol::VOLUME).
                assert!(
                    tol::igual_volume(vol, q.volume_m3),
                    "{}: volume da malha {vol} != analítico {}",
                    el.id(),
                    q.volume_m3
                );
            }
        }
    }
    Ok(())
}

/// Número de atributos de topo de uma linha `#n=ENTIDADE(...)`, ignorando texto entre apóstrofos.
fn atributos_de_topo(linha: &str) -> usize {
    let Some((_, corpo)) = linha.split_once('(') else {
        return 0;
    };
    let mut profundidade = 0usize;
    let mut em_texto = false;
    let mut virgulas = 0usize;
    for ch in corpo.chars() {
        match ch {
            '\'' => em_texto = !em_texto,
            _ if em_texto => {}
            '(' => profundidade += 1,
            ')' => {
                if profundidade == 0 {
                    break;
                }
                profundidade -= 1;
            }
            ',' if profundidade == 0 => virgulas += 1,
            _ => {}
        }
    }
    virgulas + 1
}

#[test]
fn contagem_de_atributos_por_esquema() -> Result<(), ErroBim> {
    let projeto = projeto_ifc(todos_os_8_elementos());
    let barras = barras_teste();
    let ifc4 = exportar_ifc_com_armaduras(&projeto, &barras, VersaoIfc::Ifc4)?;
    let ifc2 = exportar_ifc_com_armaduras(&projeto, &barras, VersaoIfc::Ifc2x3)?;
    let esperado4: &[(&str, usize)] = &[
        ("=IFCCIVILELEMENT(", 8),
        ("=IFCCOLUMN(", 9),
        ("=IFCBEAM(", 9),
        ("=IFCSLAB(", 9),
        ("=IFCFOOTING(", 9),
        ("=IFCWALL(", 9),
        ("=IFCREINFORCINGBAR(", 14),
    ];
    let esperado2: &[(&str, usize)] = &[
        ("=IFCBUILDINGELEMENTPROXY(", 9),
        ("=IFCCOLUMN(", 8),
        ("=IFCBEAM(", 8),
        ("=IFCSLAB(", 9),
        ("=IFCFOOTING(", 9),
        ("=IFCWALL(", 8),
        ("=IFCREINFORCINGBAR(", 14),
    ];
    for (ifc, tabela) in [(&ifc4, esperado4), (&ifc2, esperado2)] {
        for &(prefixo, n) in tabela {
            let linhas: Vec<&str> = ifc.lines().filter(|l| l.contains(prefixo)).collect();
            assert!(!linhas.is_empty(), "sem entidade {prefixo}");
            for linha in linhas {
                assert_eq!(atributos_de_topo(linha), n, "{prefixo}: {linha}");
            }
        }
    }
    // IFC2X3: CompositionType do proxy é `$`; CrossSectionArea da barra = pi d^2/4 (m²).
    assert!(
        ifc2.lines()
            .any(|l| l.contains("=IFCBUILDINGELEMENTPROXY(") && l.ends_with(",$);"))
    );
    assert!(
        ifc2.contains("IFCREINFORCINGBAR('") && ifc2.contains("'CA-50',0.0125,0.000122718,3.,")
    );
    // IFC4: CrossSectionArea fica `$` (opcional no esquema).
    assert!(ifc4.contains("'CA-50',0.0125,$,3.,"));
    Ok(())
}

#[test]
fn escapes_dos_limites_do_alfabeto() -> Result<(), ErroBim> {
    let mut projeto = projeto_ifc(todos_os_8_elementos());
    projeto.nome = "Projeto \\ X".to_owned();
    projeto.autor = "Ana~\u{7f}\tJosé😀".to_owned();
    projeto.organizacao = "TRSul\nLtda".to_owned();
    let ifc = exportar_ifc_com_armaduras(&projeto, &[], VersaoIfc::Ifc4)?;
    // ~ (126) sai cru; DEL (127) e tab (9) formam um bloco \X2\, fechado por J; é (E9) abre outro; emoji vai em \X4\.
    let linha_pessoa = ifc
        .lines()
        .find(|l| l.contains("=IFCPERSON("))
        .unwrap_or("");
    assert!(
        linha_pessoa.contains("'Ana~\\X2\\007F0009\\X0\\Jos\\X2\\00E9\\X0\\\\X4\\0001F600\\X0\\'"),
        "autor sem escape correto: {linha_pessoa}"
    );
    assert!(
        ifc.contains("IFCORGANIZATION($,'TRSul Ltda',$,$,$)"),
        "quebra de linha não virou espaço"
    );
    assert!(ifc.contains("IFCPROJECT('"), "projeto ausente");
    assert!(
        ifc.contains("'Projeto \\\\ X'"),
        "barra invertida sem escape"
    );
    assert!(ifc.is_ascii());
    Ok(())
}

#[test]
fn guids_de_barras_identicas_sao_distintos() -> Result<(), ErroBim> {
    let uma = barras_teste()
        .into_iter()
        .next()
        .ok_or(ErroBim::ProjetoVazio)?;
    let barras = vec![uma.clone(), uma.clone(), uma];
    let ifc = exportar_ifc_com_armaduras(
        &projeto_ifc(todos_os_8_elementos()),
        &barras,
        VersaoIfc::Ifc2x3,
    )?;
    let guids = todos_guids(&ifc);
    let distintos: BTreeSet<&String> = guids.iter().collect();
    assert_eq!(
        distintos.len(),
        guids.len(),
        "GUIDs repetidos entre barras idênticas"
    );
    Ok(())
}

#[test]
fn zero_negativo_sai_como_zero() -> Result<(), ErroBim> {
    let el = ElementoBim::PilarCircular {
        id: "Z".to_owned(),
        pavimento: "P".to_owned(),
        base: [0.0, 0.0, -0.0],
        diametro: 0.4,
        altura: 2.0,
        material: mat(),
    };
    let ifc = exportar_ifc_com_armaduras(&projeto_ifc(vec![el]), &[], VersaoIfc::Ifc4)?;
    assert!(!ifc.contains("-0."), "zero negativo vazou para o IFC");
    assert!(ifc.contains(",0.))"), "vértice da base sem zero");
    Ok(())
}

#[test]
fn laje_triangulo_fino_em_utm() -> Result<(), ErroBim> {
    // Triângulo de 1 m por 1,5e-4 m (largura acima de tol::COMPRIMENTO) em UTM: a soma shoelace
    // com coordenadas cruas cancela até zero e o contorno seria recusado como de área nula; com
    // coordenadas relativas ao 1º vértice a área sai certa.
    let (ax, ay) = (650_000.0, 7_100_000.0);
    let (bx, by) = (650_001.0, 7_100_000.0);
    let (cx, cy) = (650_001.0, 7_100_000.000_15);
    let espessura = 0.1;
    let el = ElementoBim::LajeMacica {
        id: "LF".to_owned(),
        pavimento: "P".to_owned(),
        contorno_xy: vec![[ax, ay], [bx, by], [cx, cy]],
        cota_topo: 3.0,
        espessura,
        material: mat(),
    };
    let esperado = 0.5 * (bx - ax) * (cy - ay) * espessura;
    let q = el.quantitativo()?;
    assert_rel(q.volume_m3, esperado, "triângulo fino UTM volume");
    let malha = gerar_malha(&el)?;
    assert!(malha_fechada_orientada(&malha));
    assert_rel(
        volume_malha_fechada(&malha)?,
        esperado,
        "triângulo fino UTM malha",
    );
    Ok(())
}

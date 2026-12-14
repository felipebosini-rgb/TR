//! Testes obrigatórios da Parte A (ensecadeira): T1 a T10, casos de borda (face vertical,
//! rocha rasa, ombreira parcial) e teste de propriedade com terreno aleatório determinístico.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use civil_base::{ErroCivil, Grandeza, Invalida, Ponto2};
use civil_secao::{
    AvisoEnsecadeira, CristaEnsecadeira, Lado, ParametrosEnsecadeira, PerfilTransversal,
    SecaoEnsecadeira, SecaoTipo, SecaoTipoEnsecadeira, TrincheiraEnsecadeira, ZonaEnsecadeira,
};

const TOL_AREA: f64 = 1e-6;
const TOL_COMP: f64 = 1e-6;

fn p(x: f64, y: f64) -> Ponto2 {
    Ponto2::novo(x, y)
}

fn perto(medido: f64, esperado: f64, tol: f64, rotulo: &str) {
    assert!(
        (medido - esperado).abs() <= tol,
        "{rotulo}: medido = {medido:.9}, esperado = {esperado:.9}, diff = {:.3e} (tol = {tol:.1e})",
        (medido - esperado).abs()
    );
}

fn area_orientada(pts: &[Ponto2]) -> f64 {
    let Some(&o) = pts.first() else {
        return 0.0;
    };
    let n = pts.len();
    let mut soma = 0.0;
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        soma += (a.x - o.x) * (b.y - o.y) - (b.x - o.x) * (a.y - o.y);
    }
    0.5 * soma
}

fn soma_areas_poligonos(sec: &SecaoEnsecadeira, material: &str) -> f64 {
    sec.poligonos_material(material)
        .iter()
        .map(|poli| {
            let a = area_orientada(poli);
            assert!(
                a > 0.0,
                "polígono de '{material}' deveria ser anti-horário (área > 0), obtido {a}"
            );
            a
        })
        .sum()
}

fn conferir_poligonos(sec: &SecaoEnsecadeira) {
    for am in sec.areas_materiais() {
        let ap = soma_areas_poligonos(sec, &am.material);
        perto(
            ap,
            am.area,
            TOL_AREA,
            &format!("área dos polígonos de '{}'", am.material),
        );
    }
}

fn params_base() -> ParametrosEnsecadeira {
    ParametrosEnsecadeira {
        nome: "Ensecadeira Principal".to_string(),
        crista: CristaEnsecadeira::CotaFixa(10.0),
        largura_crista: 6.0,
        afastamento_crista: 0.0,
        talude_montante: 2.0,
        talude_jusante: 1.5,
        material_casca: "enrocamento".to_string(),
        zonas: vec![],
        espessura_limpeza: 0.0,
        trincheira: None,
        faixa_busca: 200.0,
    }
}

fn zona_nucleo(rebaixo: f64) -> ZonaEnsecadeira {
    ZonaEnsecadeira {
        nome: "nucleo".to_string(),
        material: "nucleo".to_string(),
        afastamento: 0.0,
        largura_topo: 3.0,
        rebaixo_topo: rebaixo,
        talude_montante: 0.5,
        talude_jusante: 0.5,
    }
}

fn zona_transicao() -> ZonaEnsecadeira {
    ZonaEnsecadeira {
        nome: "transicao".to_string(),
        material: "transicao".to_string(),
        afastamento: 0.0,
        largura_topo: 5.0,
        rebaixo_topo: 0.0,
        talude_montante: 0.7,
        talude_jusante: 0.7,
    }
}

fn perfil_plano_com_rocha(z_t: f64, z_r: f64) -> PerfilTransversal {
    PerfilTransversal::novo(
        vec![p(-250.0, z_t), p(250.0, z_t)],
        vec![vec![p(-250.0, z_r), p(250.0, z_r)]],
    )
    .unwrap()
}

fn perfil_plano_sem_rocha(z_t: f64) -> PerfilTransversal {
    PerfilTransversal::novo(vec![p(-250.0, z_t), p(250.0, z_t)], vec![]).unwrap()
}

#[test]
fn t1_homogenea_sem_limpeza() {
    let tipo = SecaoTipoEnsecadeira::nova(params_base()).unwrap();
    let perf = perfil_plano_com_rocha(0.0, -3.5);
    let sec = tipo.montar_cota_fixa(&perf).unwrap();

    assert!(!sec.vazia());
    perto(
        sec.area_material("enrocamento"),
        235.0,
        TOL_AREA,
        "T1 casca",
    );
    perto(sec.area_limpeza(), 0.0, TOL_AREA, "T1 limpeza");
    perto(sec.area_trincheira(), 0.0, TOL_AREA, "T1 trincheira");
    let pe_m = sec.pe_montante().unwrap();
    let pe_j = sec.pe_jusante().unwrap();
    perto(pe_m.x, -23.0, TOL_COMP, "T1 pé montante x");
    perto(pe_m.y, 0.0, TOL_COMP, "T1 pé montante z");
    perto(pe_j.x, 18.0, TOL_COMP, "T1 pé jusante x");
    perto(pe_j.y, 0.0, TOL_COMP, "T1 pé jusante z");
    assert_eq!(sec.poligonos_material("enrocamento").len(), 1);
    conferir_poligonos(&sec);

    // Conferência via trait SecaoTipo::aplicar
    let via_trait = tipo.aplicar(&perf, 10.0).unwrap();
    perto(
        via_trait.area_material("enrocamento"),
        235.0,
        TOL_AREA,
        "T1 via SecaoTipo::aplicar",
    );
}

#[test]
fn t2_nucleo_ate_a_crista() {
    let mut prm = params_base();
    prm.zonas = vec![zona_nucleo(0.0)];
    let tipo = SecaoTipoEnsecadeira::nova(prm).unwrap();
    let sec = tipo
        .montar(&perfil_plano_com_rocha(0.0, -3.5), 10.0)
        .unwrap();

    perto(sec.area_material("nucleo"), 80.0, TOL_AREA, "T2 núcleo");
    perto(
        sec.area_material("enrocamento"),
        155.0,
        TOL_AREA,
        "T2 casca",
    );
    // Casca dividida em dois polígonos desconexos (montante e jusante)
    assert_eq!(sec.poligonos_material("enrocamento").len(), 2);
    assert_eq!(sec.poligonos_material("nucleo").len(), 1);
    conferir_poligonos(&sec);
}

#[test]
fn t3_nucleo_rebaixado_1m() {
    let mut prm = params_base();
    prm.zonas = vec![zona_nucleo(1.0)];
    let tipo = SecaoTipoEnsecadeira::nova(prm).unwrap();
    let sec = tipo
        .montar(&perfil_plano_com_rocha(0.0, -3.5), 10.0)
        .unwrap();

    perto(sec.area_material("nucleo"), 67.5, TOL_AREA, "T3 núcleo");
    perto(
        sec.area_material("enrocamento"),
        167.5,
        TOL_AREA,
        "T3 casca",
    );
    assert_eq!(sec.poligonos_material("enrocamento").len(), 1);
    assert_eq!(sec.poligonos_material("nucleo").len(), 1);
    conferir_poligonos(&sec);
}

#[test]
fn t4_homogenea_com_limpeza() {
    let mut prm = params_base();
    prm.espessura_limpeza = 0.5;
    let tipo = SecaoTipoEnsecadeira::nova(prm).unwrap();
    let sec = tipo
        .montar(&perfil_plano_com_rocha(0.0, -3.5), 10.0)
        .unwrap();

    perto(
        sec.area_material("enrocamento"),
        255.9375,
        TOL_AREA,
        "T4 casca",
    );
    perto(sec.area_limpeza(), 21.375, TOL_AREA, "T4 limpeza");
    perto(
        sec.pe_montante().unwrap().x,
        -24.0,
        TOL_COMP,
        "T4 pé montante",
    );
    perto(
        sec.pe_jusante().unwrap().x,
        18.75,
        TOL_COMP,
        "T4 pé jusante",
    );
    conferir_poligonos(&sec);
}

#[test]
fn t5_nucleo_limpeza_e_trincheira() {
    let mut prm = params_base();
    prm.espessura_limpeza = 0.5;
    prm.zonas = vec![zona_nucleo(0.0)];
    prm.trincheira = Some(TrincheiraEnsecadeira {
        largura_fundo: 4.0,
        talude: 1.0,
        afastamento: 0.0,
        material: "nucleo".to_string(),
    });
    let tipo = SecaoTipoEnsecadeira::nova(prm).unwrap();
    let sec = tipo
        .montar(&perfil_plano_com_rocha(0.0, -3.5), 10.0)
        .unwrap();

    perto(sec.area_material("nucleo"), 107.625, TOL_AREA, "T5 núcleo");
    perto(
        sec.area_material("enrocamento"),
        169.3125,
        TOL_AREA,
        "T5 casca",
    );
    perto(sec.area_limpeza(), 21.375, TOL_AREA, "T5 limpeza");
    perto(sec.area_trincheira(), 21.0, TOL_AREA, "T5 trincheira");
    assert!(sec.avisos().is_empty());
    conferir_poligonos(&sec);
}

#[test]
fn t6_nucleo_antes_da_transicao() {
    let mut prm = params_base();
    prm.zonas = vec![zona_nucleo(0.0), zona_transicao()];
    let tipo = SecaoTipoEnsecadeira::nova(prm).unwrap();
    let sec = tipo
        .montar(&perfil_plano_com_rocha(0.0, -3.5), 10.0)
        .unwrap();

    perto(sec.area_material("nucleo"), 80.0, TOL_AREA, "T6 núcleo");
    perto(
        sec.area_material("transicao"),
        40.0,
        TOL_AREA,
        "T6 transição",
    );
    perto(
        sec.area_material("enrocamento"),
        115.0,
        TOL_AREA,
        "T6 casca",
    );
    assert_eq!(sec.poligonos_material("transicao").len(), 2);
    assert_eq!(sec.poligonos_material("enrocamento").len(), 2);
    conferir_poligonos(&sec);
}

#[test]
fn t7_transicao_antes_do_nucleo() {
    let mut prm = params_base();
    prm.zonas = vec![zona_transicao(), zona_nucleo(0.0)];
    let tipo = SecaoTipoEnsecadeira::nova(prm).unwrap();
    let sec = tipo
        .montar(&perfil_plano_com_rocha(0.0, -3.5), 10.0)
        .unwrap();

    perto(
        sec.area_material("transicao"),
        120.0,
        TOL_AREA,
        "T7 transição",
    );
    perto(sec.area_material("nucleo"), 0.0, TOL_AREA, "T7 núcleo");
    perto(
        sec.area_material("enrocamento"),
        115.0,
        TOL_AREA,
        "T7 casca",
    );
    assert!(sec.poligonos_material("nucleo").is_empty());
    conferir_poligonos(&sec);
}

#[test]
fn t8_terreno_inclinado_sem_rocha() {
    let tipo = SecaoTipoEnsecadeira::nova(params_base()).unwrap();
    let perf = PerfilTransversal::novo(vec![p(-200.0, -20.0), p(200.0, 20.0)], vec![]).unwrap();
    let sec = tipo.montar(&perf, 10.0).unwrap();

    perto(
        sec.area_material("enrocamento"),
        253.975_543,
        1e-5,
        "T8 casca",
    );
    perto(
        sec.pe_montante().unwrap().x,
        -28.75,
        TOL_COMP,
        "T8 pé montante",
    );
    perto(
        sec.pe_jusante().unwrap().x,
        360.0 / 23.0,
        TOL_COMP,
        "T8 pé jusante",
    );
    conferir_poligonos(&sec);
}

#[test]
fn t9_ombreira_terreno_acima_da_crista() {
    let tipo = SecaoTipoEnsecadeira::nova(params_base()).unwrap();
    let sec = tipo
        .montar(&perfil_plano_com_rocha(12.0, 5.0), 10.0)
        .unwrap();

    assert!(sec.vazia());
    perto(sec.area_material("enrocamento"), 0.0, TOL_AREA, "T9 casca");
    perto(sec.area_aterro_total(), 0.0, TOL_AREA, "T9 total");
    perto(sec.area_limpeza(), 0.0, TOL_AREA, "T9 limpeza");
    perto(sec.area_trincheira(), 0.0, TOL_AREA, "T9 trincheira");
    assert!(sec.pe_montante().is_none());
    assert!(sec.pe_jusante().is_none());
    assert!(sec.avisos().contains(&AvisoEnsecadeira::SecaoEmOmbreira));
}

#[test]
fn t10_erros_avisos_face_vertical_e_rocha_rasa() {
    // 1. L = 0 -> erro NaoPositivo(Comprimento)
    let mut prm = params_base();
    prm.largura_crista = 0.0;
    assert_eq!(
        SecaoTipoEnsecadeira::nova(prm).unwrap_err(),
        ErroCivil::EntradaInvalida(Invalida::NaoPositivo(Grandeza::Comprimento))
    );

    // 2. Talude = 0 -> erro NaoPositivo(Talude)
    let mut prm = params_base();
    prm.talude_montante = 0.0;
    assert_eq!(
        SecaoTipoEnsecadeira::nova(prm).unwrap_err(),
        ErroCivil::EntradaInvalida(Invalida::NaoPositivo(Grandeza::Talude))
    );
    let mut prm = params_base();
    prm.talude_jusante = 0.0;
    assert_eq!(
        SecaoTipoEnsecadeira::nova(prm).unwrap_err(),
        ErroCivil::EntradaInvalida(Invalida::NaoPositivo(Grandeza::Talude))
    );

    // 3. Pé fora da faixa de busca -> TaludeNaoFecha com lado
    let mut prm = params_base();
    prm.faixa_busca = 20.0; // pé montante estaria em -23 (fora), jusante em +18 (dentro)
    let tipo = SecaoTipoEnsecadeira::nova(prm).unwrap();
    let err = tipo
        .montar(&perfil_plano_com_rocha(0.0, -3.5), 10.0)
        .unwrap_err();
    assert_eq!(err.erro, ErroCivil::TaludeNaoFecha);
    assert_eq!(err.lado, Some(Lado::Esquerdo));

    let mut prm = params_base();
    prm.talude_montante = 1.0; // pé montante em -13 (dentro)
    prm.talude_jusante = 3.0; // pé jusante em +33 (fora de 20)
    prm.faixa_busca = 20.0;
    let tipo = SecaoTipoEnsecadeira::nova(prm).unwrap();
    let err = tipo
        .montar(&perfil_plano_com_rocha(0.0, -3.5), 10.0)
        .unwrap_err();
    assert_eq!(err.erro, ErroCivil::TaludeNaoFecha);
    assert_eq!(err.lado, Some(Lado::Direito));

    // 4. Trincheira sem rocha -> erro claro antes de calcular
    let mut prm = params_base();
    prm.trincheira = Some(TrincheiraEnsecadeira {
        largura_fundo: 4.0,
        talude: 1.0,
        afastamento: 0.0,
        material: "nucleo".to_string(),
    });
    let tipo = SecaoTipoEnsecadeira::nova(prm).unwrap();
    let err = tipo.montar(&perfil_plano_sem_rocha(0.0), 10.0).unwrap_err();
    assert_eq!(err.erro, ErroCivil::TrincheiraSemRocha);

    // 5. Rocha acima da limpeza -> aviso sem erro, trincheira = 0
    let sec = tipo
        .montar(&perfil_plano_com_rocha(0.0, 0.5), 10.0)
        .unwrap();
    perto(
        sec.area_trincheira(),
        0.0,
        TOL_AREA,
        "T10 trincheira dispensada",
    );
    assert!(
        sec.avisos()
            .contains(&AvisoEnsecadeira::RochaAcimaDaLimpeza)
    );

    // 6. Face vertical em zona (a_m = 0 e a_j = 0): núcleo retangular de largura 3, altura 10 -> área 30
    let mut prm = params_base();
    prm.zonas = vec![ZonaEnsecadeira {
        nome: "parede_diafragma".to_string(),
        material: "concreto_plastico".to_string(),
        afastamento: 0.0,
        largura_topo: 3.0,
        rebaixo_topo: 0.0,
        talude_montante: 0.0,
        talude_jusante: 0.0,
    }];
    let tipo = SecaoTipoEnsecadeira::nova(prm).unwrap();
    let sec = tipo
        .montar(&perfil_plano_com_rocha(0.0, -3.5), 10.0)
        .unwrap();
    perto(
        sec.area_material("concreto_plastico"),
        30.0,
        TOL_AREA,
        "T10 face vertical (ambos)",
    );
    perto(
        sec.area_material("enrocamento"),
        205.0,
        TOL_AREA,
        "T10 casca com face vertical",
    );
    conferir_poligonos(&sec);

    // Face vertical só de um lado (a_m = 0, a_j = 0.5): retângulo 3x10 + triângulo 0.5*5*10 = 55
    let mut prm = params_base();
    prm.zonas = vec![ZonaEnsecadeira {
        nome: "nucleo_misto".to_string(),
        material: "nucleo".to_string(),
        afastamento: 0.0,
        largura_topo: 3.0,
        rebaixo_topo: 0.0,
        talude_montante: 0.0,
        talude_jusante: 0.5,
    }];
    let tipo = SecaoTipoEnsecadeira::nova(prm).unwrap();
    let sec = tipo
        .montar(&perfil_plano_com_rocha(0.0, -3.5), 10.0)
        .unwrap();
    perto(
        sec.area_material("nucleo"),
        55.0,
        TOL_AREA,
        "T10 face vertical só montante",
    );
    perto(
        sec.area_material("enrocamento"),
        180.0,
        TOL_AREA,
        "T10 casca com face vertical só montante",
    );
    conferir_poligonos(&sec);

    // 7. Limpeza com rocha rasa: t = 0, e = 1.0, rocha em z = -0.3 -> limpeza só desce 0.3 m!
    // Pés com zl = -0.3 (H = 10.3): montante -3 - 20.6 = -23.6, jusante 3 + 15.45 = 18.45.
    // Largura base = 42.05; limpeza = 42.05 * 0.3 = 12.615; casca = (42.05 + 6) * 10.3 / 2 = 247.4575.
    let mut prm = params_base();
    prm.espessura_limpeza = 1.0;
    let tipo = SecaoTipoEnsecadeira::nova(prm).unwrap();
    let sec = tipo
        .montar(&perfil_plano_com_rocha(0.0, -0.3), 10.0)
        .unwrap();
    perto(
        sec.area_limpeza(),
        12.615,
        TOL_AREA,
        "T10 limpeza com rocha rasa",
    );
    perto(
        sec.area_material("enrocamento"),
        247.4575,
        TOL_AREA,
        "T10 casca com rocha rasa",
    );
    conferir_poligonos(&sec);
}

/// Gerador pseudoaleatório determinístico (xorshift64) para o teste de propriedade.
struct Rng(u64);

impl Rng {
    fn prox_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn faixa(&mut self, lo: f64, hi: f64) -> f64 {
        let u = (self.prox_u64() >> 11) as f64 / ((1_u64 << 53) as f64);
        lo + u * (hi - lo)
    }
}

/// Integra `topo(x) - nb(x)` diretamente sobre a linha externa e a linha de base da seção,
/// servindo de oráculo independente para a soma das áreas de todos os materiais.
fn area_contorno_menos_base(sec: &SecaoEnsecadeira) -> f64 {
    if sec.vazia() {
        return 0.0;
    }
    let ext = sec.contorno_externo();
    let base = sec.linha_base();
    // Polígono fechado: base da esquerda para a direita + contorno externo da direita para a esquerda.
    let mut poli = Vec::with_capacity(ext.len() + base.len());
    poli.extend_from_slice(base);
    poli.extend(ext.iter().rev().copied());
    area_orientada(&poli)
}

#[test]
fn propriedade_terreno_aleatorio_deterministico() {
    let mut rng = Rng(0x5EED_E15E_CADE_1234);
    let mut verificadas = 0_usize;

    for caso in 0..120 {
        // Gera terreno poligonal com vértices entre -150 e +150
        let mut pts_t = Vec::new();
        let mut x = -150.0;
        let mut z = rng.faixa(-2.0, 2.0);
        pts_t.push(p(x, z));
        while x < 150.0 {
            x = (x + rng.faixa(4.0, 18.0)).min(150.0);
            z = (z + rng.faixa(-1.2, 1.2)).clamp(-3.0, 3.0);
            pts_t.push(p(x, z));
        }

        // Gera rocha abaixo (ou localmente próxima/acima) do terreno
        let tem_rocha = caso % 4 != 0;
        let rocha = if tem_rocha {
            let mut pts_r = Vec::new();
            for pt in &pts_t {
                let prof = rng.faixa(-0.2, 5.0);
                pts_r.push(p(pt.x, pt.y - prof));
            }
            vec![pts_r]
        } else {
            vec![]
        };

        let perf = PerfilTransversal::novo(pts_t, rocha).unwrap();

        let z_c = rng.faixa(7.0, 14.0);
        let l_c = rng.faixa(3.0, 10.0);
        let af_c = rng.faixa(-2.0, 2.0);
        let m_m = rng.faixa(1.2, 2.5);
        let m_j = rng.faixa(1.2, 2.5);
        let e_limp = if caso % 3 == 0 {
            0.0
        } else {
            rng.faixa(0.1, 1.0)
        };

        let n_zonas = caso % 4;
        let mut zonas = Vec::new();
        for zi in 0..n_zonas {
            let vertical_m = (caso + zi) % 7 == 0;
            let vertical_j = (caso + zi) % 11 == 0;
            zonas.push(ZonaEnsecadeira {
                nome: format!("z{zi}"),
                material: format!("mat_{zi}"),
                afastamento: af_c + rng.faixa(-2.0, 2.0),
                largura_topo: rng.faixa(1.0, 4.0),
                rebaixo_topo: rng.faixa(0.0, 3.0),
                talude_montante: if vertical_m { 0.0 } else { rng.faixa(0.3, 1.0) },
                talude_jusante: if vertical_j { 0.0 } else { rng.faixa(0.3, 1.0) },
            });
        }

        let trincheira = if tem_rocha && caso % 2 == 0 {
            Some(TrincheiraEnsecadeira {
                largura_fundo: rng.faixa(2.0, 5.0),
                talude: rng.faixa(0.5, 1.5),
                afastamento: af_c + rng.faixa(-1.0, 1.0),
                material: if n_zonas > 0 {
                    "mat_0".to_string()
                } else {
                    "argila_trincheira".to_string()
                },
            })
        } else {
            None
        };

        let tipo = SecaoTipoEnsecadeira::nova(ParametrosEnsecadeira {
            nome: format!("Prop_{caso}"),
            crista: CristaEnsecadeira::CotaFixa(z_c),
            largura_crista: l_c,
            afastamento_crista: af_c,
            talude_montante: m_m,
            talude_jusante: m_j,
            material_casca: "enrocamento".to_string(),
            zonas,
            espessura_limpeza: e_limp,
            trincheira,
            faixa_busca: 140.0,
        })
        .unwrap();

        let sec = tipo.montar(&perf, z_c).unwrap();
        assert!(!sec.vazia(), "caso {caso} não deveria ser vazio");

        // 1. Soma das áreas dos materiais == área do contorno externo acima da base (topo - nb)
        let soma_materiais = sec.area_aterro_total();
        let area_externa = area_contorno_menos_base(&sec);
        perto(
            soma_materiais,
            area_externa,
            TOL_AREA,
            &format!("propriedade caso {caso}: soma materiais vs contorno-base"),
        );

        // 2. Área dos polígonos gerados bate com a área calculada de cada material
        conferir_poligonos(&sec);
        verificadas += 1;
    }

    assert_eq!(verificadas, 120);
}

#[test]
fn ombreira_parcial_busca_para_dentro_da_crista() {
    // Terreno inclinado z = 10 - 0.5*x: em x = -3 vale 11.5 (> 10), em x = 0 vale 10, em x = +3 vale 8.5 (< 10).
    // Pé montante entra na crista em x = 0; pé jusante resolve 10 - (x - 3)/1.5 = 10 - 0.5*x -> x = 12.
    // Área: crista [0, 3]: triângulo base 3, altura 1.5 -> 2.25;
    // talude jusante [3, 12]: triângulo base 9, altura 1.5 -> 6.75; total = 9.0.
    let tipo = SecaoTipoEnsecadeira::nova(params_base()).unwrap();
    let perf = PerfilTransversal::novo(vec![p(-50.0, 35.0), p(50.0, -15.0)], vec![]).unwrap();
    let sec = tipo.montar(&perf, 10.0).unwrap();

    assert!(!sec.vazia());
    perto(
        sec.pe_montante().unwrap().x,
        0.0,
        TOL_COMP,
        "ombreira parcial pé montante",
    );
    perto(
        sec.pe_jusante().unwrap().x,
        12.0,
        TOL_COMP,
        "ombreira parcial pé jusante",
    );
    perto(
        sec.area_material("enrocamento"),
        9.0,
        TOL_AREA,
        "ombreira parcial área",
    );
    conferir_poligonos(&sec);
}

#[test]
fn validacoes_adicionais_de_entrada() {
    // Nome vazio
    let mut prm = params_base();
    prm.nome = "   ".to_string();
    assert_eq!(
        SecaoTipoEnsecadeira::nova(prm).unwrap_err(),
        ErroCivil::EntradaInvalida(Invalida::TextoVazio)
    );

    // Material da casca vazio
    let mut prm = params_base();
    prm.material_casca = String::new();
    assert_eq!(
        SecaoTipoEnsecadeira::nova(prm).unwrap_err(),
        ErroCivil::EntradaInvalida(Invalida::TextoVazio)
    );

    // Perfil de crista vazio
    let mut prm = params_base();
    prm.crista = CristaEnsecadeira::Perfil(String::new());
    assert_eq!(
        SecaoTipoEnsecadeira::nova(prm).unwrap_err(),
        ErroCivil::EntradaInvalida(Invalida::TextoVazio)
    );

    // Mais de 8 zonas
    let mut prm = params_base();
    prm.zonas = (0..9).map(|_| zona_nucleo(0.0)).collect();
    assert_eq!(
        SecaoTipoEnsecadeira::nova(prm).unwrap_err(),
        ErroCivil::EntradaInvalida(Invalida::LimiteExcedido)
    );

    // Espessura de limpeza negativa
    let mut prm = params_base();
    prm.espessura_limpeza = -0.1;
    assert_eq!(
        SecaoTipoEnsecadeira::nova(prm).unwrap_err(),
        ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(Grandeza::Comprimento))
    );

    // Faixa de busca zero
    let mut prm = params_base();
    prm.faixa_busca = 0.0;
    assert_eq!(
        SecaoTipoEnsecadeira::nova(prm).unwrap_err(),
        ErroCivil::EntradaInvalida(Invalida::NaoPositivo(Grandeza::Comprimento))
    );
}

/// Perfil com terreno e rocha retas de inclinação `inc`, passando por `z_t0` e `z_r0` em x = 0.
fn perfil_inclinado(inc: f64, z_t0: f64, z_r0: f64) -> PerfilTransversal {
    PerfilTransversal::novo(
        vec![p(-250.0, z_t0 - 250.0 * inc), p(250.0, z_t0 + 250.0 * inc)],
        vec![vec![
            p(-250.0, z_r0 - 250.0 * inc),
            p(250.0, z_r0 + 250.0 * inc),
        ]],
    )
    .unwrap()
}

#[test]
fn trincheira_cruza_pe_jusante_recorta() {
    let mut prm = params_base();
    prm.trincheira = Some(TrincheiraEnsecadeira {
        largura_fundo: 2.0,
        talude: 2.0,
        afastamento: 3.0,
        material: "nucleo".to_string(),
    });
    let tipo = SecaoTipoEnsecadeira::nova(prm).unwrap();
    let sec = tipo.montar(&perfil_inclinado(0.4, 8.0, 3.0), 10.0).unwrap();

    perto(
        sec.pe_montante().unwrap().x,
        -35.0,
        TOL_COMP,
        "recorte jus. pé montante",
    );
    perto(
        sec.pe_jusante().unwrap().x,
        3.75,
        TOL_COMP,
        "recorte jus. pé jusante",
    );
    let trincheira = 203.75 / 9.0;
    perto(
        sec.area_trincheira(),
        trincheira,
        TOL_AREA,
        "recorte jus. trincheira",
    );
    perto(
        sec.area_material("nucleo"),
        trincheira,
        TOL_AREA,
        "recorte jus. núcleo",
    );
    perto(
        sec.area_material("enrocamento"),
        63.5,
        TOL_AREA,
        "recorte jus. casca",
    );
    perto(sec.area_limpeza(), 0.0, TOL_AREA, "recorte jus. limpeza");
    for poligono in sec.poligonos_material("nucleo") {
        for ponto in poligono {
            assert!(
                ponto.x >= -35.0 - 1e-9 && ponto.x <= 3.75 + 1e-9,
                "núcleo fora dos pés: x = {}",
                ponto.x
            );
        }
    }
    conferir_poligonos(&sec);
}

#[test]
fn trincheira_cruza_pe_montante_recorta() {
    let mut prm = params_base();
    prm.talude_montante = 1.5;
    prm.talude_jusante = 2.0;
    prm.trincheira = Some(TrincheiraEnsecadeira {
        largura_fundo: 2.0,
        talude: 2.0,
        afastamento: -3.0,
        material: "nucleo".to_string(),
    });
    let tipo = SecaoTipoEnsecadeira::nova(prm).unwrap();
    let sec = tipo
        .montar(&perfil_inclinado(-0.4, 8.0, 3.0), 10.0)
        .unwrap();

    perto(
        sec.pe_montante().unwrap().x,
        -3.75,
        TOL_COMP,
        "recorte mont. pé montante",
    );
    perto(
        sec.pe_jusante().unwrap().x,
        35.0,
        TOL_COMP,
        "recorte mont. pé jusante",
    );
    let trincheira = 203.75 / 9.0;
    perto(
        sec.area_trincheira(),
        trincheira,
        TOL_AREA,
        "recorte mont. trincheira",
    );
    perto(
        sec.area_material("nucleo"),
        trincheira,
        TOL_AREA,
        "recorte mont. núcleo",
    );
    perto(
        sec.area_material("enrocamento"),
        63.5,
        TOL_AREA,
        "recorte mont. casca",
    );
    perto(sec.area_limpeza(), 0.0, TOL_AREA, "recorte mont. limpeza");
    for poligono in sec.poligonos_material("nucleo") {
        for ponto in poligono {
            assert!(
                ponto.x >= -3.75 - 1e-9 && ponto.x <= 35.0 + 1e-9,
                "núcleo fora dos pés: x = {}",
                ponto.x
            );
        }
    }
    conferir_poligonos(&sec);
}

#[test]
fn crista_deslocada_pes() {
    let mut prm = params_base();
    prm.afastamento_crista = 2.0;
    let tipo = SecaoTipoEnsecadeira::nova(prm).unwrap();
    let sec = tipo.montar(&perfil_plano_sem_rocha(0.0), 10.0).unwrap();

    perto(
        sec.pe_montante().unwrap().x,
        -21.0,
        TOL_COMP,
        "crista deslocada pé montante",
    );
    perto(
        sec.pe_jusante().unwrap().x,
        20.0,
        TOL_COMP,
        "crista deslocada pé jusante",
    );
    perto(
        sec.area_material("enrocamento"),
        235.0,
        TOL_AREA,
        "crista deslocada casca",
    );
    conferir_poligonos(&sec);
}

#[test]
fn trincheira_fora_dos_pes_nao_escava() {
    // Terreno plano em 8; pé jusante em x = 6 (topo 10 - (x-3)/1,5 = 8). Trincheira em [11; 13]
    // com parede ainda abaixo de zl além do pé: pela regra de produto, não escava nada.
    let mut prm = params_base();
    prm.trincheira = Some(TrincheiraEnsecadeira {
        largura_fundo: 2.0,
        talude: 2.0,
        afastamento: 12.0,
        material: "nucleo".to_string(),
    });
    let tipo = SecaoTipoEnsecadeira::nova(prm).unwrap();
    let perfil = PerfilTransversal::novo(
        vec![p(-250.0, 8.0), p(250.0, 8.0)],
        vec![vec![p(-250.0, -97.0), p(250.0, 103.0)]],
    )
    .unwrap();
    let sec = tipo.montar(&perfil, 10.0).unwrap();

    perto(
        sec.pe_jusante().unwrap().x,
        6.0,
        TOL_COMP,
        "fora dos pés: pé jusante",
    );
    perto(
        sec.area_trincheira(),
        0.0,
        TOL_AREA,
        "fora dos pés: trincheira",
    );
    perto(
        sec.area_material("nucleo"),
        0.0,
        TOL_AREA,
        "fora dos pés: núcleo",
    );
    conferir_poligonos(&sec);
}

#[test]
fn trincheira_parede_cruza_pe_jusante() {
    // A parede direita (não o fundo) cruza o pé jusante: não encontra zl até o pé e termina
    // numa face vertical em x = 3,75 (recorte no pé). Conta: fundo [0; 2] × 5 = 10; parede
    // direita cortada em 3,75 = ½·1,75·(5 + 4,825) = 8,596875; parede esquerda 125/9.
    let mut prm = params_base();
    prm.trincheira = Some(TrincheiraEnsecadeira {
        largura_fundo: 2.0,
        talude: 2.0,
        afastamento: 1.0,
        material: "nucleo".to_string(),
    });
    let tipo = SecaoTipoEnsecadeira::nova(prm).unwrap();
    let sec = tipo.montar(&perfil_inclinado(0.4, 8.0, 3.0), 10.0).unwrap();

    perto(
        sec.pe_montante().unwrap().x,
        -35.0,
        TOL_COMP,
        "parede jus. pé montante",
    );
    perto(
        sec.pe_jusante().unwrap().x,
        3.75,
        TOL_COMP,
        "parede jus. pé jusante",
    );
    let trincheira = 10.0 + 8.596_875 + 125.0 / 9.0;
    perto(
        sec.area_trincheira(),
        trincheira,
        TOL_AREA,
        "parede jus. trincheira",
    );
    perto(
        sec.area_material("nucleo"),
        trincheira,
        TOL_AREA,
        "parede jus. núcleo",
    );
    perto(
        sec.area_material("enrocamento"),
        63.5,
        TOL_AREA,
        "parede jus. casca",
    );
    perto(sec.area_limpeza(), 0.0, TOL_AREA, "parede jus. limpeza");
    for poligono in sec.poligonos_material("nucleo") {
        for ponto in poligono {
            assert!(
                ponto.x >= -35.0 - 1e-9 && ponto.x <= 3.75 + 1e-9,
                "núcleo fora dos pés: x = {}",
                ponto.x
            );
        }
    }
    conferir_poligonos(&sec);
}

#[test]
fn trincheira_parede_cruza_pe_montante() {
    // Espelho de `trincheira_parede_cruza_pe_jusante`: a parede esquerda termina no pé
    // montante em x = -3,75 e a casca/núcleo têm as mesmas áreas.
    let mut prm = params_base();
    prm.talude_montante = 1.5;
    prm.talude_jusante = 2.0;
    prm.trincheira = Some(TrincheiraEnsecadeira {
        largura_fundo: 2.0,
        talude: 2.0,
        afastamento: -1.0,
        material: "nucleo".to_string(),
    });
    let tipo = SecaoTipoEnsecadeira::nova(prm).unwrap();
    let sec = tipo
        .montar(&perfil_inclinado(-0.4, 8.0, 3.0), 10.0)
        .unwrap();

    perto(
        sec.pe_montante().unwrap().x,
        -3.75,
        TOL_COMP,
        "parede mont. pé montante",
    );
    perto(
        sec.pe_jusante().unwrap().x,
        35.0,
        TOL_COMP,
        "parede mont. pé jusante",
    );
    let trincheira = 10.0 + 8.596_875 + 125.0 / 9.0;
    perto(
        sec.area_trincheira(),
        trincheira,
        TOL_AREA,
        "parede mont. trincheira",
    );
    perto(
        sec.area_material("nucleo"),
        trincheira,
        TOL_AREA,
        "parede mont. núcleo",
    );
    perto(
        sec.area_material("enrocamento"),
        63.5,
        TOL_AREA,
        "parede mont. casca",
    );
    perto(sec.area_limpeza(), 0.0, TOL_AREA, "parede mont. limpeza");
    for poligono in sec.poligonos_material("nucleo") {
        for ponto in poligono {
            assert!(
                ponto.x >= -3.75 - 1e-9 && ponto.x <= 35.0 + 1e-9,
                "núcleo fora dos pés: x = {}",
                ponto.x
            );
        }
    }
    conferir_poligonos(&sec);
}

#[test]
fn trincheira_fora_dos_pes_montante_nao_escava() {
    // Espelho de `trincheira_fora_dos_pes_nao_escava`: terreno plano em 8, rocha z = 3 − 0,4x.
    // Pés em −7 e 6; trincheira em [−13; −11] fica fora da pegada e não escava nada.
    let mut prm = params_base();
    prm.trincheira = Some(TrincheiraEnsecadeira {
        largura_fundo: 2.0,
        talude: 2.0,
        afastamento: -12.0,
        material: "nucleo".to_string(),
    });
    let tipo = SecaoTipoEnsecadeira::nova(prm).unwrap();
    let perfil = PerfilTransversal::novo(
        vec![p(-250.0, 8.0), p(250.0, 8.0)],
        vec![vec![p(-250.0, 103.0), p(250.0, -97.0)]],
    )
    .unwrap();
    let sec = tipo.montar(&perfil, 10.0).unwrap();

    perto(
        sec.pe_montante().unwrap().x,
        -7.0,
        TOL_COMP,
        "fora dos pés mont.: pé montante",
    );
    perto(
        sec.pe_jusante().unwrap().x,
        6.0,
        TOL_COMP,
        "fora dos pés mont.: pé jusante",
    );
    perto(
        sec.area_trincheira(),
        0.0,
        TOL_AREA,
        "fora dos pés mont.: trincheira",
    );
    perto(
        sec.area_material("nucleo"),
        0.0,
        TOL_AREA,
        "fora dos pés mont.: núcleo",
    );
    perto(
        sec.area_material("enrocamento"),
        19.0,
        TOL_AREA,
        "fora dos pés mont.: casca",
    );
    conferir_poligonos(&sec);
}

#[test]
fn trincheira_para_no_primeiro_encontro_da_parede() {
    // A trincheira é a região ligada ao fundo: a parede para no 1º encontro com zl; bolsões além
    // dele não contam.
    let mut prm = params_base();
    prm.trincheira = Some(TrincheiraEnsecadeira {
        largura_fundo: 2.0,
        talude: 1.0,
        afastamento: 0.0,
        material: "nucleo".to_string(),
    });
    let tipo = SecaoTipoEnsecadeira::nova(prm).unwrap();
    let perfil = PerfilTransversal::novo(
        vec![
            p(-250.0, 5.0),
            p(-8.0, 5.0),
            p(-6.0, 0.0),
            p(10.0, 0.0),
            p(250.0, 0.0),
        ],
        vec![vec![p(-250.0, -3.0), p(250.0, -3.0)]],
    )
    .unwrap();
    let sec = tipo.montar(&perfil, 10.0).unwrap();

    perto(
        sec.pe_montante().unwrap().x,
        -13.0,
        TOL_COMP,
        "1º encontro: pé montante",
    );
    perto(
        sec.pe_jusante().unwrap().x,
        18.0,
        TOL_COMP,
        "1º encontro: pé jusante",
    );
    perto(
        sec.area_trincheira(),
        15.0,
        TOL_AREA,
        "1º encontro: trincheira",
    );
    conferir_poligonos(&sec);
}

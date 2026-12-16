//! Testes das linhas de crista e de pé por lance da cava (`linhas_de_lance`), casos L1 a L8 do
//! briefing 2A e os testes do parecer do revisor (T1 a T5, T7, L4c). Números esperados: medidos na
//! rodada 3 (a 1e-6), com a conta à mão e o protótipo ao lado.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use civil_base::{Material, Origem, Ponto2, Ponto3, Talude, TipoTalude};
use civil_secao::{
    Bermas, CavaCalculada, LinhaDeLance, ParametrosCava, ParametrosLado, Patamar, TipoLinhaDeLance,
    calcular_cava,
};
use civil_superficie::{Superficie, Tin};

fn origem_zero() -> Origem {
    Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap()
}

fn terreno_plano(x0: f64, y0: f64, x1: f64, y1: f64, z: f64) -> Tin {
    let pts = [
        Ponto3::novo(x0, y0, z),
        Ponto3::novo(x1, y0, z),
        Ponto3::novo(x1, y1, z),
        Ponto3::novo(x0, y1, z),
    ];
    Tin::de_triangulos(origem_zero(), &pts, &[[0, 1, 2], [0, 2, 3]])
        .unwrap()
        .0
}

fn p(x: f64, y: f64) -> Ponto2 {
    Ponto2::novo(x, y)
}

/// Talude de rocha e de solo, transição e bermas de solo; aterro fixo.
fn lado(hv_rocha: f64, hv_solo: f64, transicao: f64, bermas_solo: Bermas) -> ParametrosLado {
    ParametrosLado {
        talude_rocha: Talude::novo(hv_rocha, TipoTalude::Corte, Material::Rocha).unwrap(),
        bermas_rocha: Bermas::NENHUMA,
        largura_transicao: transicao,
        talude_solo: Talude::novo(hv_solo, TipoTalude::Corte, Material::Solo).unwrap(),
        bermas_solo,
        talude_aterro: Talude::novo(1.5, TipoTalude::Aterro, Material::Solo).unwrap(),
    }
}

/// Parâmetros do L1: rocha 0,25, solo 1, transição 0,5, passo 2, flecha 0,05, faixa 200.
fn parametros_l1() -> ParametrosCava {
    ParametrosCava::com_talude(lado(0.25, 1.0, 0.5, Bermas::NENHUMA))
}

fn comprimento(pontos: &[Ponto3]) -> f64 {
    pontos
        .windows(2)
        .map(|w| (w[1].x - w[0].x).hypot(w[1].y - w[0].y))
        .sum()
}

/// Soma dos comprimentos de todos os pedaços de um rótulo.
fn comprimento_do_rotulo(
    linhas: &[LinhaDeLance],
    tipo: TipoLinhaDeLance,
    material: Material,
    ordinal: usize,
) -> f64 {
    linhas
        .iter()
        .filter(|l| l.tipo == tipo && l.material == material && l.ordinal == ordinal)
        .map(|l| comprimento(&l.pontos))
        .sum()
}

/// Nenhum par de pontos seguidos coincide em planta, incluindo o par que chega ao fecho do anel.
fn sem_repetidos_com_fecho(l: &LinhaDeLance) -> bool {
    l.pontos.windows(2).all(|w| match w {
        [a, b] => (b.x - a.x).hypot(b.y - a.y) > 1e-6,
        _ => true,
    })
}

/// Nenhum par de pontos seguidos coincide em planta (o fecho do anel, que repete o primeiro, fica de fora).
fn sem_pontos_repetidos(l: &LinhaDeLance) -> bool {
    let n = if l.fechada {
        l.pontos.len().saturating_sub(1)
    } else {
        l.pontos.len()
    };
    l.pontos
        .get(..n)
        .unwrap_or(&[])
        .windows(2)
        .all(|w| match w {
            [a, b] => (b.x - a.x).hypot(b.y - a.y) > 1e-6,
            _ => true,
        })
}

/// Em anel fechado, o último ponto é igual ao primeiro.
fn fecho_do_anel_ok(l: &LinhaDeLance) -> bool {
    if !l.fechada {
        return true;
    }
    match (l.pontos.first(), l.pontos.last()) {
        (Some(a), Some(b)) => {
            (a.x - b.x).abs() <= 1e-12 && (a.y - b.y).abs() <= 1e-12 && (a.z - b.z).abs() <= 1e-12
        }
        _ => false,
    }
}

fn do_rotulo(
    linhas: &[LinhaDeLance],
    tipo: TipoLinhaDeLance,
    material: Material,
    ordinal: usize,
) -> Vec<&LinhaDeLance> {
    linhas
        .iter()
        .filter(|l| l.tipo == tipo && l.material == material && l.ordinal == ordinal)
        .collect()
}

/// Ponto a até `tol` de (x, y) em planta.
fn perto_planta(q: Ponto3, x: f64, y: f64, tol: f64) -> bool {
    (q.x - x).hypot(q.y - y) <= tol
}

fn perto(obtido: f64, esperado: f64, tol: f64) -> bool {
    (obtido - esperado).abs() <= tol
}

/// Retângulo de L1 e L3 (0,0)-(12,0)-(12,10)-(0,10).
fn retangulo_12x10() -> Vec<Ponto2> {
    vec![p(0.0, 0.0), p(12.0, 0.0), p(12.0, 10.0), p(0.0, 10.0)]
}

/// L de L4: (0,0),(20,0),(20,10),(10,10),(10,20),(0,20).
fn l_forma() -> Vec<Ponto2> {
    vec![
        p(0.0, 0.0),
        p(20.0, 0.0),
        p(20.0, 10.0),
        p(10.0, 10.0),
        p(10.0, 20.0),
        p(0.0, 20.0),
    ]
}

fn calcula(
    patamares: &[Patamar],
    terreno_z: f64,
    rocha_z: Option<f64>,
    par: &ParametrosCava,
) -> CavaCalculada {
    let terreno = terreno_plano(-50.0, -50.0, 70.0, 60.0, terreno_z);
    let rocha = rocha_z.map(|z| terreno_plano(-50.0, -50.0, 70.0, 60.0, z));
    calcular_cava(patamares, &terreno, rocha.as_ref(), par).unwrap()
}

#[test]
fn l1_um_patamar_rocha_duas_linhas_fechadas() {
    let pat = Patamar::novo("r", retangulo_12x10(), 0.0);
    let cava = calcula(&[pat], 5.0, Some(1.5), &parametros_l1());
    let linhas = cava.linhas_de_lance();
    assert_eq!(linhas.len(), 2, "{linhas:?}");

    let crista = do_rotulo(linhas, TipoLinhaDeLance::Crista, Material::Rocha, 1);
    let pe = do_rotulo(linhas, TipoLinhaDeLance::Pe, Material::Solo, 1);
    assert_eq!(crista.len(), 1, "{linhas:?}");
    assert_eq!(pe.len(), 1, "{linhas:?}");
    let (crista, pe) = (crista[0], pe[0]);
    assert!(crista.fechada && pe.fechada, "{linhas:?}");

    // Comprimentos à mão (ângulo 3°, 30 cordas por canto): 44 + 4·30·2r·sen(1,5°), r = 0,375 e 0,875.
    // Dá 44 + 2,355925 e 44 + 5,497159 (batem a 1e-13 com os medidos). Antes, com flecha 0,05: 6 cordas de 15°.
    assert!(perto(comprimento(&crista.pontos), 46.35592534770859, 1e-6));
    assert!(perto(comprimento(&pe.pontos), 49.49715914465324, 1e-6));

    // Pontos dos vértices originais (não as amostras de 10 cm), sem repetição e com fecho certo.
    for l in [crista, pe] {
        // Ângulo 3°: 30 cordas por canto (29 regulares interiores × 4 cantos = 116) mais os raios de aresta e o
        // fecho dão 143. Antes, com 6 cordas por canto, o teste aceitava até 60 pontos.
        assert_eq!(l.pontos.len(), 143, "{} pontos", l.pontos.len());
        assert!(sem_pontos_repetidos(l) && fecho_do_anel_ok(l), "{l:?}");
    }

    // Todos os pontos estão em z = 1,5 e sobre a escavação.
    for l in [crista, pe] {
        for q in &l.pontos {
            assert!((q.z - 1.5).abs() <= 1e-9, "{q:?}");
            let cota = cava.escavacao().cota(q.xy()).unwrap();
            assert!((cota - q.z).abs() <= 1e-6, "cota {cota} em {q:?}");
        }
    }
}

#[test]
fn l2_dois_patamares_com_recorte_pela_envoltoria() {
    let p0 = Patamar::novo("baixo", retangulo_12x10(), 0.0);
    let p1 = Patamar::novo(
        "alto",
        vec![p(8.0, 4.0), p(20.0, 4.0), p(20.0, 14.0), p(8.0, 14.0)],
        1.0,
    );
    let cava = calcula(&[p0, p1], 5.0, Some(1.5), &parametros_l1());
    let linhas = cava.linhas_de_lance();

    let visivel = |pat: usize, tipo: TipoLinhaDeLance, mat: Material| -> f64 {
        linhas
            .iter()
            .filter(|l| l.patamar == pat && l.tipo == tipo && l.material == mat)
            .map(|l| comprimento(&l.pontos))
            .sum()
    };
    assert!(perto(
        visivel(0, TipoLinhaDeLance::Crista, Material::Rocha),
        35.51694401078144,
        1e-6
    ));
    assert!(perto(
        visivel(0, TipoLinhaDeLance::Pe, Material::Solo),
        36.85724435848999,
        1e-6
    ));
    assert!(perto(
        visivel(1, TipoLinhaDeLance::Crista, Material::Rocha),
        33.83898133692716,
        1e-6
    ));
    assert!(perto(
        visivel(1, TipoLinhaDeLance::Pe, Material::Solo),
        35.1792816846357,
        1e-6
    ));
    assert!(linhas.iter().all(|l| !l.fechada), "{linhas:?}");
    assert!(linhas.iter().all(sem_pontos_repetidos), "{linhas:?}");
}

#[test]
fn l3_bermas_em_solo_seis_aneis_fechados() {
    let pat = Patamar::novo(
        "bermas",
        vec![p(0.0, 0.0), p(20.0, 0.0), p(20.0, 10.0), p(0.0, 10.0)],
        0.0,
    );
    let bermas = Bermas {
        altura: 2.0,
        largura: 1.0,
    };
    let par = ParametrosCava::com_talude(lado(1.0, 1.0, 0.0, bermas));
    let cava = calcula(&[pat], 7.0, None, &par);
    let linhas = cava.linhas_de_lance();
    assert_eq!(linhas.len(), 6, "{linhas:?}");
    assert!(linhas.iter().all(|l| l.fechada), "{linhas:?}");
    assert!(
        linhas
            .iter()
            .all(|l| sem_pontos_repetidos(l) && fecho_do_anel_ok(l))
    );
    // Ordem de saída: crista antes de pé, ordinal crescente.
    let ordem: Vec<(TipoLinhaDeLance, usize)> =
        linhas.iter().map(|l| (l.tipo, l.ordinal)).collect();
    assert_eq!(
        ordem,
        vec![
            (TipoLinhaDeLance::Crista, 1),
            (TipoLinhaDeLance::Crista, 2),
            (TipoLinhaDeLance::Crista, 3),
            (TipoLinhaDeLance::Pe, 1),
            (TipoLinhaDeLance::Pe, 2),
            (TipoLinhaDeLance::Pe, 3),
        ]
    );

    let esperados = [
        (TipoLinhaDeLance::Crista, 1, 2.0, 72.56493518777918),
        (TipoLinhaDeLance::Crista, 2, 4.0, 91.41233796944806),
        (TipoLinhaDeLance::Crista, 3, 6.0, 110.25974075111667),
        (TipoLinhaDeLance::Pe, 1, 2.0, 78.8474027816687),
        (TipoLinhaDeLance::Pe, 2, 4.0, 97.69480556333744),
        (TipoLinhaDeLance::Pe, 3, 6.0, 116.54220834500615),
    ];
    for (tipo, ordinal, z, comp) in esperados {
        let do_r = do_rotulo(linhas, tipo, Material::Solo, ordinal);
        assert_eq!(do_r.len(), 1, "{tipo:?} {ordinal}: {linhas:?}");
        let l = do_r[0];
        assert!(
            perto(comprimento(&l.pontos), comp, 1e-6),
            "{tipo:?} {ordinal}: {}",
            comprimento(&l.pontos)
        );
        assert!(
            l.pontos.iter().all(|q| perto(q.z, z, 1e-9)),
            "{tipo:?} {ordinal}"
        );
    }
}

#[test]
fn l4_canto_concavo_uma_polilinha_fechada_por_rotulo() {
    let pat = Patamar::novo("l", l_forma(), 0.0);
    let cava = calcula(&[pat], 5.0, Some(1.5), &parametros_l1());
    let linhas = cava.linhas_de_lance();

    let crista = do_rotulo(linhas, TipoLinhaDeLance::Crista, Material::Rocha, 1);
    let pe = do_rotulo(linhas, TipoLinhaDeLance::Pe, Material::Solo, 1);
    assert_eq!(crista.len(), 1, "{linhas:?}");
    assert_eq!(pe.len(), 1, "{linhas:?}");
    assert!(crista[0].fechada && pe[0].fechada, "{linhas:?}");
    assert!(
        linhas
            .iter()
            .all(|l| sem_pontos_repetidos(l) && fecho_do_anel_ok(l))
    );
    // T1: medido a 1e-6 (ângulo 3°); a conta ideal é 82,1868393 e 85,1026251 (quina exata, junção 5b).
    assert!(
        perto(comprimento(&crista[0].pontos), 82.19490668463573, 1e-6),
        "crista {}",
        comprimento(&crista[0].pontos)
    );
    assert!(
        perto(comprimento(&pe[0].pontos), 85.12144893081653, 1e-6),
        "pé {}",
        comprimento(&pe[0].pontos)
    );
    // Convenção: o anel com quebra côncava começa no ponto de encontro do canto (r = 0,375; 0,875).
    assert!(perto_planta(crista[0].pontos[0], 10.375, 10.375, 1e-6));
    assert!(perto_planta(pe[0].pontos[0], 10.875, 10.875, 1e-6));
}

/// Mesmo L de L4 com o canto côncavo no vértice 0, ou seja, no fecho do anel (quebra no fim da sequência).
#[test]
fn l4b_canto_concavo_no_fecho_do_anel_fecha_o_pe() {
    let vertices = vec![
        p(10.0, 10.0),
        p(10.0, 20.0),
        p(0.0, 20.0),
        p(0.0, 0.0),
        p(20.0, 0.0),
        p(20.0, 10.0),
    ];
    let pat = Patamar::novo("l", vertices, 0.0);
    let cava = calcula(&[pat], 5.0, Some(1.5), &parametros_l1());
    let linhas = cava.linhas_de_lance();

    let crista = do_rotulo(linhas, TipoLinhaDeLance::Crista, Material::Rocha, 1);
    let pe = do_rotulo(linhas, TipoLinhaDeLance::Pe, Material::Solo, 1);
    assert_eq!(crista.len(), 1, "{linhas:?}");
    assert_eq!(pe.len(), 1, "{linhas:?}");
    assert!(crista[0].fechada && pe[0].fechada, "{linhas:?}");
    assert!(
        linhas
            .iter()
            .all(|l| sem_pontos_repetidos(l) && fecho_do_anel_ok(l))
    );
    assert!(
        perto(comprimento(&crista[0].pontos), 82.19490668463573, 1e-6),
        "crista {}",
        comprimento(&crista[0].pontos)
    );
    assert!(
        perto(comprimento(&pe[0].pontos), 85.12144893081653, 1e-6),
        "pé {}",
        comprimento(&pe[0].pontos)
    );
}

#[test]
fn l5_um_lance_so_nao_tem_linha() {
    let pat = Patamar::novo(
        "fundo",
        vec![p(0.0, 0.0), p(20.0, 0.0), p(20.0, 10.0), p(0.0, 10.0)],
        -5.0,
    );
    let par = ParametrosCava::com_talude(lado(1.0, 1.0, 0.0, Bermas::NENHUMA));
    let cava = calcula(&[pat], 0.0, None, &par);
    assert!(
        cava.linhas_de_lance().is_empty(),
        "{:?}",
        cava.linhas_de_lance()
    );
}

#[test]
fn l6_patamar_acima_do_terreno_nao_tem_linha_e_nao_entra_em_panico() {
    let pat = Patamar::novo("alto", retangulo_12x10(), 2.0);
    let par = ParametrosCava::com_talude(lado(0.5, 1.0, 0.0, Bermas::NENHUMA));
    let cava = calcula(&[pat], 0.0, None, &par);
    assert!(cava.linhas_de_lance().is_empty());
}

#[test]
fn l7_giro_e_deslocamento_mantem_comprimentos_e_contagens() {
    let ang = 33.3_f64.to_radians();
    let (s, c) = ang.sin_cos();
    let rot = |q: Ponto2| p(3.7 + q.x * c - q.y * s, -1.9 + q.x * s + q.y * c);

    let l1: Vec<Ponto2> = retangulo_12x10().into_iter().map(rot).collect();
    let cava1 = calcula(
        &[Patamar::novo("g1", l1, 0.0)],
        5.0,
        Some(1.5),
        &parametros_l1(),
    );
    let linhas1 = cava1.linhas_de_lance();
    assert_eq!(linhas1.len(), 2, "{linhas1:?}");
    assert!(perto(
        comprimento_do_rotulo(linhas1, TipoLinhaDeLance::Crista, Material::Rocha, 1),
        46.35592534770858,
        1e-6
    ));
    assert!(perto(
        comprimento_do_rotulo(linhas1, TipoLinhaDeLance::Pe, Material::Solo, 1),
        49.49715914465324,
        1e-6
    ));

    let lf: Vec<Ponto2> = l_forma().into_iter().map(rot).collect();
    let cavaf = calcula(
        &[Patamar::novo("g4", lf, 0.0)],
        5.0,
        Some(1.5),
        &parametros_l1(),
    );
    let linhasf = cavaf.linhas_de_lance();
    assert_eq!(linhasf.len(), 2, "{linhasf:?}");
    assert!(linhasf.iter().all(|l| l.fechada), "{linhasf:?}");
    assert!(perto(
        comprimento_do_rotulo(linhasf, TipoLinhaDeLance::Crista, Material::Rocha, 1),
        82.1949066846357,
        1e-6
    ));
    assert!(perto(
        comprimento_do_rotulo(linhasf, TipoLinhaDeLance::Pe, Material::Solo, 1),
        85.12144893081651,
        1e-6
    ));
}

/// Dois segmentos (não vizinhos) de uma polilinha se cruzam em planta (cruzamento próprio).
fn cruza_si(pontos: &[Ponto3], fechada: bool) -> bool {
    fn orientacao(a: Ponto3, b: Ponto3, c: Ponto3) -> f64 {
        (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
    }
    let segs: Vec<(Ponto3, Ponto3)> = pontos
        .windows(2)
        .filter_map(|w| match w {
            [a, b] => Some((*a, *b)),
            _ => None,
        })
        .collect();
    let m = segs.len();
    for i in 0..m {
        for j in (i + 2)..m {
            if fechada && i == 0 && j + 1 == m {
                continue;
            }
            let (Some(&(a, b)), Some(&(c, d))) = (segs.get(i), segs.get(j)) else {
                continue;
            };
            let (o1, o2) = (orientacao(a, b, c), orientacao(a, b, d));
            let (o3, o4) = (orientacao(c, d, a), orientacao(c, d, b));
            if o1 * o2 < 0.0 && o3 * o4 < 0.0 {
                return true;
            }
        }
    }
    false
}

/// T2: L1 sem ponto repetido em planta, incluindo o par que chega ao fecho do anel.
#[test]
fn t2_l1_sem_ponto_repetido_inclusive_o_par_do_fecho() {
    let pat = Patamar::novo("r", retangulo_12x10(), 0.0);
    let cava = calcula(&[pat], 5.0, Some(1.5), &parametros_l1());
    for l in cava.linhas_de_lance() {
        assert!(sem_repetidos_com_fecho(l), "{l:?}");
        assert!(fecho_do_anel_ok(l), "{l:?}");
    }
}

/// T3: rocha e solo com o mesmo talude 1:1, sem transição, rocha a 1,5 e terreno a 5: nenhuma linha
/// (o vértice colinear entre os dois trechos não é rótulo).
#[test]
fn t3_rocha_e_solo_com_o_mesmo_talude_nao_tem_linha() {
    let pat = Patamar::novo("r", retangulo_12x10(), 0.0);
    let par = ParametrosCava::com_talude(lado(1.0, 1.0, 0.0, Bermas::NENHUMA));
    let cava = calcula(&[pat], 5.0, Some(1.5), &par);
    assert!(
        cava.linhas_de_lance().is_empty(),
        "{:?}",
        cava.linhas_de_lance()
    );
}

/// T4: L1 com bermas de solo 2/1 e terreno a 7: lista exata de rótulos, o ordinal conta por
/// (tipo, material), e cada rótulo sai numa só polilinha.
#[test]
fn t4_bermas_de_solo_lista_exata_de_rotulos() {
    let pat = Patamar::novo("r", retangulo_12x10(), 0.0);
    let par = ParametrosCava::com_talude(lado(
        0.25,
        1.0,
        0.5,
        Bermas {
            altura: 2.0,
            largura: 1.0,
        },
    ));
    let cava = calcula(&[pat], 7.0, Some(1.5), &par);
    let linhas = cava.linhas_de_lance();
    let rotulos: Vec<(TipoLinhaDeLance, Material, usize)> = linhas
        .iter()
        .map(|l| (l.tipo, l.material, l.ordinal))
        .collect();
    assert_eq!(
        rotulos,
        vec![
            (TipoLinhaDeLance::Crista, Material::Rocha, 1),
            (TipoLinhaDeLance::Crista, Material::Solo, 1),
            (TipoLinhaDeLance::Crista, Material::Solo, 2),
            (TipoLinhaDeLance::Pe, Material::Solo, 1),
            (TipoLinhaDeLance::Pe, Material::Solo, 2),
            (TipoLinhaDeLance::Pe, Material::Solo, 3),
        ],
        "{linhas:?}"
    );
}

/// T5: cruz com 4 cantos côncavos: um anel fechado por rótulo (2 linhas), sem cruzamento próprio.
#[test]
fn t5_cruz_com_quatro_cantos_concavos_dois_aneis() {
    let cruz = vec![
        p(10.0, 0.0),
        p(20.0, 0.0),
        p(20.0, 10.0),
        p(30.0, 10.0),
        p(30.0, 20.0),
        p(20.0, 20.0),
        p(20.0, 30.0),
        p(10.0, 30.0),
        p(10.0, 20.0),
        p(0.0, 20.0),
        p(0.0, 10.0),
        p(10.0, 10.0),
    ];
    let pat = Patamar::novo("cruz", cruz, 0.0);
    let cava = calcula(&[pat], 5.0, Some(1.5), &parametros_l1());
    let linhas = cava.linhas_de_lance();
    assert_eq!(linhas.len(), 2, "{linhas:?}");
    assert!(
        linhas.iter().all(|l| l.fechada && fecho_do_anel_ok(l)),
        "{linhas:?}"
    );
    assert!(linhas.iter().all(sem_repetidos_com_fecho), "{linhas:?}");
    assert!(
        linhas.iter().all(|l| !cruza_si(&l.pontos, true)),
        "{linhas:?}"
    );
    // Quinas dos cantos côncavos: crista em (10 − 0,375), pé em (10 − 0,875).
    assert!(
        perto_planta(linhas[0].pontos[0], 9.625, 9.625, 1e-6),
        "{linhas:?}"
    );
    assert!(
        perto_planta(linhas[1].pontos[0], 9.125, 9.125, 1e-6),
        "{linhas:?}"
    );
    // Medidos (ângulo 3°, 16/12/2026): crista 121,71185069541710; pé 123,99431828930639. Antes (flecha 0,05):
    // crista 121,69894291992182; pé 123,96420014648425.
    assert!(perto(
        comprimento(&linhas[0].pontos),
        121.7118506954171,
        1e-6
    ));
    assert!(perto(
        comprimento(&linhas[1].pontos),
        123.99431828930639,
        1e-6
    ));
}

/// L4c: entalhe côncavo raso no meio da aresta de cima do retângulo 20×10 (vértice (10; 9,5), giro
/// de 5,72°), com os parâmetros do L1. Cada rótulo sai numa polilinha fechada, sem cruzamento.
#[test]
fn l4c_entalhe_raso_um_anel_por_rotulo() {
    let vertices = vec![
        p(0.0, 0.0),
        p(20.0, 0.0),
        p(20.0, 10.0),
        p(10.0, 9.5),
        p(0.0, 10.0),
    ];
    let pat = Patamar::novo("n", vertices, 0.0);
    let cava = calcula(&[pat], 5.0, Some(1.5), &parametros_l1());
    let linhas = cava.linhas_de_lance();
    assert_eq!(linhas.len(), 2, "{linhas:?}");
    assert!(
        linhas.iter().all(|l| l.fechada && fecho_do_anel_ok(l)),
        "{linhas:?}"
    );
    assert!(linhas.iter().all(sem_repetidos_com_fecho), "{linhas:?}");
    assert!(
        linhas.iter().all(|l| !cruza_si(&l.pontos, true)),
        "{linhas:?}"
    );
    // Medido na rodada 4, com o vértice (10; 9,5) que o teste monta (tolerância 1e-6); a conta à mão
    // dá 62,374093812811 e 65,506239703892. Quina do entalhe em y = 9,5 + 0,375 / cos 2,86° ≈ 9,8755;
    // o anel sai fechado, sem falha, um por rótulo.
    let crista = do_rotulo(linhas, TipoLinhaDeLance::Crista, Material::Rocha, 1);
    let pe = do_rotulo(linhas, TipoLinhaDeLance::Pe, Material::Solo, 1);
    assert_eq!(crista.len(), 1, "{linhas:?}");
    assert_eq!(pe.len(), 1, "{linhas:?}");
    assert!(
        perto(comprimento(&crista[0].pontos), 62.38087466957604, 1e-6),
        "{linhas:?}"
    );
    assert!(
        perto(comprimento(&pe[0].pontos), 65.52206170300965, 1e-6),
        "{linhas:?}"
    );
}

/// L4c com bermas do L3 e entalhe de 2° (vértice (10; 10 − 10·tan 1°)): seis anéis, um por rótulo.
#[test]
fn l4c_entalhe_raso_com_bermas_seis_aneis() {
    let d = 10.0 * 1.0_f64.to_radians().tan();
    let vertices = vec![
        p(0.0, 0.0),
        p(20.0, 0.0),
        p(20.0, 10.0),
        p(10.0, 10.0 - d),
        p(0.0, 10.0),
    ];
    let pat = Patamar::novo("n", vertices, 0.0);
    let par = ParametrosCava::com_talude(lado(
        1.0,
        1.0,
        0.0,
        Bermas {
            altura: 2.0,
            largura: 1.0,
        },
    ));
    let cava = calcula(&[pat], 7.0, None, &par);
    let linhas = cava.linhas_de_lance();
    assert_eq!(linhas.len(), 6, "{linhas:?}");
    assert!(
        linhas.iter().all(|l| l.fechada && fecho_do_anel_ok(l)),
        "{linhas:?}"
    );
    assert!(linhas.iter().all(sem_repetidos_com_fecho), "{linhas:?}");
    assert!(
        linhas.iter().all(|l| !cruza_si(&l.pontos, true)),
        "{linhas:?}"
    );
    let esperados = [
        (TipoLinhaDeLance::Crista, 1, 72.56799756018395),
        (TipoLinhaDeLance::Crista, 2, 91.41542405914247),
        (TipoLinhaDeLance::Crista, 3, 110.26285055810158),
        (TipoLinhaDeLance::Pe, 1, 78.85047305983676),
        (TipoLinhaDeLance::Pe, 2, 97.69789955879574),
        (TipoLinhaDeLance::Pe, 3, 116.54532605775432),
    ];
    for (tipo, ordinal, comp_esp) in esperados {
        let do_r = do_rotulo(linhas, tipo, Material::Solo, ordinal);
        assert_eq!(do_r.len(), 1, "{tipo:?} {ordinal}: {linhas:?}");
        assert!(
            perto(comprimento(&do_r[0].pontos), comp_esp, 1e-6),
            "{tipo:?} {ordinal}"
        );
    }
}

/// I-2 (r2 do revisor): o patamar 1 mais alto (cota 1) cobre a quina côncava do L4. Nenhum ponto da
/// crista ou do pé, nem o meio de cada trecho, pode ficar mais de 1 mm acima da escavação.
#[test]
fn l4_patamar_alto_cobrindo_a_quina_nao_deixa_linha_acima_da_escavacao() {
    let quadrado = vec![p(10.3, 10.3), p(10.9, 10.3), p(10.9, 10.9), p(10.3, 10.9)];
    let p0 = Patamar::novo("l", l_forma(), 0.0);
    let p1 = Patamar::novo("q", quadrado, 1.0);
    let cava = calcula(&[p0, p1], 5.0, Some(1.5), &parametros_l1());
    let linhas = cava.linhas_de_lance();
    assert!(!linhas.is_empty());
    for l in linhas {
        for w in l.pontos.windows(2) {
            let meio = Ponto3::novo(
                (w[0].x + w[1].x) / 2.0,
                (w[0].y + w[1].y) / 2.0,
                (w[0].z + w[1].z) / 2.0,
            );
            for q in [w[0], meio, w[1]] {
                let cota = cava.escavacao().cota(q.xy());
                assert!(
                    cota.is_some_and(|c| q.z - c <= 0.001),
                    "{l:?} em {q:?}: cota {cota:?}"
                );
            }
        }
    }
}

/// Cruz de T5 (quatro cantos côncavos) com as bermas do L3 (r = 2, 5, 8 para a crista; 3, 6, 9 para o pé).
/// Seis anéis fechados, sem cruzamento próprio; o pé 3 (r = 9) bate com a conta.
#[test]
fn t5b_cruz_com_bermas_seis_aneis_e_pe_3_pela_conta() {
    let cruz = vec![
        p(10.0, 0.0),
        p(20.0, 0.0),
        p(20.0, 10.0),
        p(30.0, 10.0),
        p(30.0, 20.0),
        p(20.0, 20.0),
        p(20.0, 30.0),
        p(10.0, 30.0),
        p(10.0, 20.0),
        p(0.0, 20.0),
        p(0.0, 10.0),
        p(10.0, 10.0),
    ];
    let par = ParametrosCava::com_talude(lado(
        1.0,
        1.0,
        0.0,
        Bermas {
            altura: 2.0,
            largura: 1.0,
        },
    ));
    let cava = calcula(&[Patamar::novo("cruz", cruz, 0.0)], 7.0, None, &par);
    let linhas = cava.linhas_de_lance();
    assert_eq!(linhas.len(), 6, "{linhas:?}");
    assert!(
        linhas
            .iter()
            .all(|l| l.fechada && fecho_do_anel_ok(l) && sem_repetidos_com_fecho(l)),
        "{linhas:?}"
    );
    assert!(
        linhas.iter().all(|l| !cruza_si(&l.pontos, true)),
        "{linhas:?}"
    );
    assert!(
        perto(
            comprimento_do_rotulo(linhas, TipoLinhaDeLance::Pe, Material::Solo, 3),
            161.0844166900123,
            1e-6
        ),
        "{linhas:?}"
    );
}

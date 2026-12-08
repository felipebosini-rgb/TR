//! Testes da semissoma por estaca. O resultado esperado de cada caso está escrito à mão no
//! comentário do teste.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use civil_base::{ErroCivil, Estaca, Grandeza, Invalida, tol};
use civil_secao::AreasSecao;
use civil_volume::{
    AvisoVolume, EntradaVolume, MetodoDeVolume, MetodoVolume, SemissomaPorEstaca, Volumes,
};

/// Áreas com corte total = solo + rocha.
fn areas(solo: f64, rocha: f64, aterro: f64, revestimento: f64) -> AreasSecao {
    AreasSecao {
        corte_total: solo + rocha,
        corte_solo: solo,
        corte_rocha: rocha,
        aterro,
        revestimento,
    }
}

fn entrada(v: &[(f64, AreasSecao)]) -> EntradaVolume {
    EntradaVolume::nova(v.iter().map(|&(e, a)| (Estaca(e), a)).collect()).unwrap()
}

fn confere(obtido: f64, esperado: f64, nome: &str) {
    assert!(
        tol::igual_relativa_teste(obtido, esperado),
        "{nome}: obtido {obtido}, esperado {esperado}"
    );
}

fn confere_volumes(v: &Volumes, esperado: [f64; 5], nome: &str) {
    let nomes = ["corte total", "solo", "rocha", "aterro", "revestimento"];
    for ((obtido, esperado), n) in v.como_lista().into_iter().zip(esperado).zip(nomes) {
        if tol::nulo_volume(esperado) {
            assert!(
                tol::nulo_volume(obtido),
                "{nome} {n}: obtido {obtido}, esperado 0"
            );
        } else {
            confere(obtido, esperado, &format!("{nome} {n}"));
        }
    }
}

fn erro_de(r: Result<EntradaVolume, ErroCivil>) -> ErroCivil {
    r.unwrap_err()
}

#[test]
fn prisma_de_secao_constante() {
    // Seção constante em seis estacas (0, 20, ..., 100): solo 30 m², rocha 16,5 m²,
    // aterro 2 m², revestimento 1,5 m². Eixo reto de 100 m.
    // Volume = área × comprimento: solo 3000, rocha 1650, corte total 4650, aterro 200,
    // revestimento 150. Cada parcial de 20 m: 600, 330, 930, 40, 30.
    let a = areas(30.0, 16.5, 2.0, 1.5);
    let v: Vec<(f64, AreasSecao)> = (0..=5).map(|i| (20.0 * f64::from(i), a)).collect();
    let r = SemissomaPorEstaca.calcular(&entrada(&v)).unwrap();
    assert_eq!(r.metodo, MetodoVolume::Semissoma);
    assert_eq!(r.linhas.len(), 6);
    confere_volumes(&r.totais, [4650.0, 3000.0, 1650.0, 200.0, 150.0], "totais");
    confere_volumes(&r.linhas[0].parcial, [0.0; 5], "parcial da primeira");
    confere_volumes(&r.linhas[0].acumulado, [0.0; 5], "acumulado da primeira");
    for (i, l) in r.linhas.iter().enumerate().skip(1) {
        confere_volumes(&l.parcial, [930.0, 600.0, 330.0, 40.0, 30.0], "parcial");
        let k = i as f64;
        confere_volumes(
            &l.acumulado,
            [930.0 * k, 600.0 * k, 330.0 * k, 40.0 * k, 30.0 * k],
            "acumulado",
        );
    }
    // Sem aviso nenhum: há revestimento, distâncias iguais, mais de uma estaca.
    assert!(r.avisos.is_empty(), "{:?}", r.avisos);
    // O acumulado da última linha é o total.
    confere_volumes(
        &r.linhas[5].acumulado,
        r.totais.como_lista(),
        "último = total",
    );
}

#[test]
fn areas_variando_linearmente_dao_a_integral_exata() {
    // Estacas irregulares 0, 10, 35, 40, 100 e área de solo A(s) = 10 + 0,2·s (10 m² em 0,
    // 30 m² em 100). A semissoma é exata para função linear:
    // ∫ A ds de 0 a 100 = 10·100 + 0,1·100² = 2000 m³.
    // Rocha B(s) = 4 + 0,05·s: 4·100 + 0,025·100² = 650 m³.
    // Aterro 100 − s: ∫ de 0 a 100 de (100 − s) ds = 100·100 − 0,5·100² = 10000 − 5000 = 5000 m³.
    // Revestimento constante 1 m²: 100 m³.
    let pontos = [0.0, 10.0, 35.0, 40.0, 100.0];
    let v: Vec<(f64, AreasSecao)> = pontos
        .iter()
        .map(|&s| (s, areas(10.0 + 0.2 * s, 4.0 + 0.05 * s, 100.0 - s, 1.0)))
        .collect();
    let r = SemissomaPorEstaca.calcular(&entrada(&v)).unwrap();
    confere_volumes(&r.totais, [2650.0, 2000.0, 650.0, 5000.0, 100.0], "totais");
    // Acumulado em 35 m: solo 10·35 + 0,1·35² = 472,5.
    confere(r.linhas[2].acumulado.corte_solo, 472.5, "solo até 35 m");
    // Parcial de 10 a 35: solo = ∫ de 10 a 35 de (10 + 0,2 s) ds = 250 + 0,1·(1225 − 100) = 362,5.
    confere(r.linhas[2].parcial.corte_solo, 362.5, "solo de 10 a 35 m");
}

#[test]
fn trecho_so_de_aterro() {
    // Corte nulo, aterro 5 m² em três estacas (0, 30, 60): aterro = 5 × 60 = 300 m³ e
    // nenhum volume de corte.
    let a = areas(0.0, 0.0, 5.0, 0.0);
    let r = SemissomaPorEstaca
        .calcular(&entrada(&[(0.0, a), (30.0, a), (60.0, a)]))
        .unwrap();
    confere_volumes(&r.totais, [0.0, 0.0, 0.0, 300.0, 0.0], "totais");
    // Sem revestimento: o único aviso.
    assert!(matches!(
        r.avisos.as_slice(),
        [AvisoVolume::SemRevestimento]
    ));
}

#[test]
fn rocha_so_na_metade_das_secoes() {
    // Rocha 8 m² nas estacas 0, 20, 40 e zero em 60, 80, 100 (solo 10 m² em todas).
    // Parciais de rocha (média × 20): (8+8)/2·20 = 160; 160; (8+0)/2·20 = 80; 0; 0.
    // Total de rocha = 400 m³; solo = 10 × 100 = 1000 m³; corte total = 1400 m³.
    let v: Vec<(f64, AreasSecao)> = (0..=5)
        .map(|i| {
            let rocha = if i <= 2 { 8.0 } else { 0.0 };
            (20.0 * f64::from(i), areas(10.0, rocha, 0.0, 1.0))
        })
        .collect();
    let r = SemissomaPorEstaca.calcular(&entrada(&v)).unwrap();
    let rocha: Vec<f64> = r.linhas.iter().map(|l| l.parcial.corte_rocha).collect();
    for (obtido, esperado) in rocha.iter().zip([0.0, 160.0, 160.0, 80.0, 0.0, 0.0]) {
        confere(*obtido + 1.0, esperado + 1.0, "parcial de rocha");
    }
    confere_volumes(&r.totais, [1400.0, 1000.0, 400.0, 0.0, 100.0], "totais");
}

#[test]
fn uma_estaca_so_da_relatorio_de_uma_linha_com_aviso() {
    let a = areas(12.0, 3.0, 1.0, 0.5);
    let r = SemissomaPorEstaca
        .calcular(&entrada(&[(123.4, a)]))
        .unwrap();
    assert_eq!(r.linhas.len(), 1);
    confere_volumes(&r.linhas[0].parcial, [0.0; 5], "parcial");
    confere_volumes(&r.linhas[0].acumulado, [0.0; 5], "acumulado");
    confere_volumes(&r.totais, [0.0; 5], "totais");
    confere(r.linhas[0].areas.corte_total, 15.0, "área preservada");
    assert!(matches!(r.avisos.as_slice(), [AvisoVolume::UmaEstacaSo]));
}

#[test]
fn lista_vazia_e_erro() {
    assert_eq!(
        erro_de(EntradaVolume::nova(Vec::new())),
        ErroCivil::EntradaInvalida(Invalida::ElementosInsuficientes)
    );
}

#[test]
fn estacas_repetidas_decrescentes_ou_nao_finitas() {
    let a = areas(1.0, 0.0, 0.0, 0.0);
    let nao_cresce = ErroCivil::EntradaInvalida(Invalida::EstacasNaoCrescentes);
    let tenta = |v: &[f64]| EntradaVolume::nova(v.iter().map(|&e| (Estaca(e), a)).collect());
    // Repetida.
    assert_eq!(erro_de(tenta(&[0.0, 20.0, 20.0])), nao_cresce);
    // Decrescente.
    assert_eq!(erro_de(tenta(&[0.0, 20.0, 10.0])), nao_cresce);
    // Avanço de exatamente tol::COMPRIMENTO não basta (precisa passar dela).
    assert_eq!(erro_de(tenta(&[0.0, tol::COMPRIMENTO])), nao_cresce);
    assert!(tenta(&[0.0, 2.0 * tol::COMPRIMENTO]).is_ok());
    // NaN e infinito, na primeira posição, no meio e no fim.
    for ruim in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(erro_de(tenta(&[ruim])), nao_cresce);
        assert_eq!(erro_de(tenta(&[ruim, 10.0])), nao_cresce);
        assert_eq!(erro_de(tenta(&[0.0, ruim, 10.0])), nao_cresce);
        assert_eq!(erro_de(tenta(&[0.0, 10.0, ruim])), nao_cresce);
    }
}

#[test]
fn area_nan_infinita_ou_negativa() {
    let ok = areas(1.0, 0.0, 0.0, 0.0);
    let nao_finito = ErroCivil::EntradaInvalida(Invalida::NaoFinito(Grandeza::Area));
    let fora = ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(Grandeza::Area));
    // Cada uma das cinco áreas, NaN e infinita.
    for campo in 0..5 {
        for ruim in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut a = ok;
            *campo_mut(&mut a, campo) = ruim;
            let r = EntradaVolume::nova(vec![(Estaca(0.0), ok), (Estaca(10.0), a)]);
            assert_eq!(erro_de(r), nao_finito, "campo {campo}, valor {ruim}");
        }
        // Negativa além da tolerância.
        let mut a = ok;
        *campo_mut(&mut a, campo) = -2.0 * tol::AREA;
        let r = EntradaVolume::nova(vec![(Estaca(0.0), a)]);
        assert_eq!(erro_de(r), fora, "campo {campo}");
    }
}

fn campo_mut(a: &mut AreasSecao, i: usize) -> &mut f64 {
    match i {
        0 => &mut a.corte_total,
        1 => &mut a.corte_solo,
        2 => &mut a.corte_rocha,
        3 => &mut a.aterro,
        _ => &mut a.revestimento,
    }
}

#[test]
fn area_negativa_dentro_da_tolerancia_vira_zero() {
    // Aterro −0,5·tol::AREA (ruído de arredondamento) é lido como 0.
    let a = AreasSecao {
        corte_total: 4.0,
        corte_solo: 4.0,
        corte_rocha: 0.0,
        aterro: -0.5 * tol::AREA,
        revestimento: 0.0,
    };
    let e = entrada(&[(0.0, a), (10.0, a)]);
    assert!(e.secoes().iter().all(|(_, a)| a.aterro >= 0.0));
    let r = SemissomaPorEstaca.calcular(&e).unwrap();
    assert!(tol::nulo_volume(r.totais.aterro));
    confere(r.totais.corte_total, 40.0, "corte total");
}

#[test]
fn corte_total_tem_de_bater_com_solo_mais_rocha() {
    let ruim = AreasSecao {
        corte_total: 10.0,
        corte_solo: 6.0,
        corte_rocha: 3.0,
        aterro: 0.0,
        revestimento: 0.0,
    };
    assert_eq!(
        erro_de(EntradaVolume::nova(vec![(Estaca(0.0), ruim)])),
        ErroCivil::AreaInconsistente
    );
    // Diferença dentro da tolerância passa.
    let quase = AreasSecao {
        corte_total: 9.0 + 0.5 * tol::AREA,
        corte_solo: 6.0,
        corte_rocha: 3.0,
        aterro: 0.0,
        revestimento: 0.0,
    };
    assert!(EntradaVolume::nova(vec![(Estaca(0.0), quase)]).is_ok());
    // E logo além da tolerância reprova.
    let alem = AreasSecao {
        corte_total: 9.0 + 3.0 * tol::AREA,
        ..quase
    };
    assert_eq!(
        erro_de(EntradaVolume::nova(vec![(Estaca(0.0), alem)])),
        ErroCivil::AreaInconsistente
    );
    // Inconsistência pequena em seção grande continua inconsistência (folga absoluta): 0,5 m²
    // de diferença em 1e6 m² reprova.
    let grande = AreasSecao {
        corte_total: 1.0e6 + 0.5,
        corte_solo: 1.0e6,
        corte_rocha: 0.0,
        aterro: 0.0,
        revestimento: 0.0,
    };
    assert_eq!(
        erro_de(EntradaVolume::nova(vec![(Estaca(0.0), grande)])),
        ErroCivil::AreaInconsistente
    );
}

#[test]
fn soma_compensada_no_acumulado() {
    // Uma parcela enorme seguida de 200 000 parcelas pequenas, todas com resultado exato à mão.
    //  - estacas 0 e 2^40, solo 65 535 m² nas duas: parcela = 65 535 · 2^40 m³ (≈ 7,2e16);
    //  - estaca 2^40 + 1 com solo 1 m²: parcela = (65 535 + 1)/2 · 1 = 32 768 m³;
    //  - 200 000 estacas seguintes, 1 m adiante, solo 1 m²: parcela = 1 m³ cada.
    // Total à mão = 65 535 · 2^40 + 32 768 + 200 000 = 65 535 · 2^40 + 232 768 m³. Acima de
    // 2^55 o espaçamento de f64 é 8 e 232 768 = 8 · 29 096, então o total é exato. A soma
    // ingênua perde cada parcela de 1 m³ (menos que meio espaçamento) e erra por 200 000.
    let grande = 65_535.0;
    let salto = 2.0_f64.powi(40);
    let mut v = vec![
        (0.0, areas(grande, 0.0, 0.0, 0.0)),
        (salto, areas(grande, 0.0, 0.0, 0.0)),
    ];
    for k in 1..=200_001_u32 {
        v.push((salto + f64::from(k), areas(1.0, 0.0, 0.0, 0.0)));
    }
    let esperado = grande * salto + 232_768.0;
    let r = SemissomaPorEstaca.calcular(&entrada(&v)).unwrap();
    assert_eq!(
        r.totais.corte_solo.to_bits(),
        esperado.to_bits(),
        "obtido {}, esperado {esperado}",
        r.totais.corte_solo
    );
    assert_eq!(r.totais.corte_total.to_bits(), esperado.to_bits());
    // A soma ingênua dos mesmos parciais erra: o caso discrimina a compensação.
    let ingenua = r
        .linhas
        .iter()
        .fold(0.0_f64, |s, l| s + l.parcial.corte_solo);
    assert!(
        (ingenua - esperado).abs() >= 100_000.0,
        "o caso não discrimina: ingênua {ingenua}, esperado {esperado}"
    );
}

#[test]
fn distancia_grande_sinaliza_estaca_faltando() {
    // Estacas 0, 20, 40, 60, 140, 160: distâncias 20, 20, 20, 80, 20; mediana 20; 80 > 4·20?
    // 80 = 4·20: não passa de 4×, sem aviso. Com 140 → 141 (81 m) passa e o aviso leva a
    // estaca que fecha o vão (141).
    let a = areas(1.0, 0.0, 0.0, 1.0);
    let sem = |v: &[f64]| {
        let e = entrada(&v.iter().map(|&s| (s, a)).collect::<Vec<_>>());
        SemissomaPorEstaca.calcular(&e).unwrap().avisos
    };
    assert!(sem(&[0.0, 20.0, 40.0, 60.0, 140.0, 160.0]).is_empty());
    let avisos = sem(&[0.0, 20.0, 40.0, 60.0, 141.0, 161.0]);
    assert_eq!(avisos.len(), 1, "{avisos:?}");
    match avisos[0] {
        AvisoVolume::DistanciaGrande { estaca } => {
            assert!(tol::igual_comprimento(estaca.metros(), 141.0));
        }
        outro => panic!("aviso inesperado {outro:?}"),
    }
    // Duas seções só: a mediana é a própria distância, nunca há aviso.
    assert!(sem(&[0.0, 5000.0]).is_empty());
    // Vão curto não avisa.
    assert!(sem(&[0.0, 20.0, 40.0, 41.0, 61.0]).is_empty());
}

#[test]
fn sem_revestimento_so_quando_todas_as_areas_sao_zero() {
    let com = areas(1.0, 0.0, 0.0, 0.3);
    let sem = areas(1.0, 0.0, 0.0, 0.0);
    let r = SemissomaPorEstaca
        .calcular(&entrada(&[(0.0, sem), (10.0, com), (20.0, sem)]))
        .unwrap();
    assert!(r.avisos.is_empty());
    let r = SemissomaPorEstaca
        .calcular(&entrada(&[(0.0, sem), (10.0, sem)]))
        .unwrap();
    assert!(matches!(
        r.avisos.as_slice(),
        [AvisoVolume::SemRevestimento]
    ));
    // Revestimento dentro da tolerância de zero conta como zero.
    let ruido = areas(1.0, 0.0, 0.0, 0.5 * tol::AREA);
    let r = SemissomaPorEstaca
        .calcular(&entrada(&[(0.0, ruido), (10.0, ruido)]))
        .unwrap();
    assert!(matches!(
        r.avisos.as_slice(),
        [AvisoVolume::SemRevestimento]
    ));
}

#[test]
fn volume_que_estoura_f64_e_erro_e_nao_infinito() {
    let enorme = areas(1.0e300, 0.0, 0.0, 0.0);
    let e = entrada(&[(0.0, enorme), (1.0e10, enorme)]);
    assert_eq!(
        SemissomaPorEstaca.calcular(&e).unwrap_err(),
        ErroCivil::EntradaInvalida(Invalida::ForaDaFaixa(Grandeza::Volume))
    );
}

#[test]
fn material_do_revestimento_vai_para_o_relatorio() {
    let a = areas(1.0, 0.0, 0.0, 0.2);
    let e = entrada(&[(0.0, a), (10.0, a)]);
    assert!(e.material_revestimento().is_none());
    let r = SemissomaPorEstaca.calcular(&e).unwrap();
    assert!(r.material_revestimento.is_none());
    let e = e.com_material_revestimento(Some("concreto projetado".to_owned()));
    assert_eq!(e.material_revestimento(), Some("concreto projetado"));
    let r = SemissomaPorEstaca.calcular(&e).unwrap();
    assert_eq!(
        r.material_revestimento.as_deref(),
        Some("concreto projetado")
    );
}

#[test]
fn corte_total_e_a_soma_dos_parciais_de_corte_total() {
    // O corte total do volume não é recalculado por diferença: usa a soma compensada dos
    // parciais de corte total. Aqui as áreas de solo e rocha variam em sentidos opostos e a
    // soma (corte total) é constante 10 m²: volume = 10 · 100 = 1000 m³.
    let v: Vec<(f64, AreasSecao)> = [0.0, 25.0, 50.0, 100.0]
        .iter()
        .map(|&s| (s, areas(2.0 + 0.06 * s, 8.0 - 0.06 * s, 0.0, 0.0)))
        .collect();
    let r = SemissomaPorEstaca.calcular(&entrada(&v)).unwrap();
    confere(r.totais.corte_total, 1000.0, "corte total");
    confere(
        r.totais.corte_solo + r.totais.corte_rocha,
        r.totais.corte_total,
        "solo + rocha = total",
    );
}

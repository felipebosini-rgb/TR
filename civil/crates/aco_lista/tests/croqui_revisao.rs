//! Testes da revisão da Parte 7A (Opus) que FALHAM na entrega 1 e passam com `correcao-croqui.patch`.
//!
//! Arquivo de teste de integração: `expect` e índice aqui são asserções.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::f64::consts::{FRAC_PI_2, PI};

use aco_lista::corte::PlanoDeCorte;
use aco_lista::croqui::{Croqui, SemCroqui, croqui_da_posicao, croqui_do_eixo, croqui_no_corte};
use aco_lista::formato::{
    AnguloGancho, Gancho, Receita, UsoDobra, eixo_plano, ponta_gancho_cm, raio_eixo_cm,
};
use aco_lista::{Aco, Bitola, PosicaoLista};

type Eixo = Vec<[f64; 3]>;
const AVISO: &str =
    "N1: há barras com forma ou cotas diferentes no mesmo N; o croqui é o do 1º conjunto";

fn eixo_com_raio(receita: &Receita, raio: f64, d: f64) -> Eixo {
    eixo_plano(receita, raio, d)
        .expect("eixo")
        .polilinha(PI / 18.0)
        .expect("polilinha")
        .iter()
        .map(|p| [p.x / 100.0, p.y / 100.0, 0.0])
        .collect()
}

fn eixo_da(receita: &Receita, bitola: Bitola) -> Eixo {
    let raio = raio_eixo_cm(bitola, Aco::CA50, UsoDobra::Barra).expect("raio");
    eixo_com_raio(receita, raio, bitola.diametro_cm())
}

fn posicao(bitola: Bitola, c_unt_cm: u32, eixos: Vec<Eixo>, conjuntos: Vec<u32>) -> PosicaoLista {
    PosicaoLista {
        pos: 1,
        aco: Aco::CA50,
        bitola,
        quantidade: u32::try_from(eixos.len()).expect("poucas"),
        c_unt_cm,
        formato: "Livre".to_owned(),
        parametros_cm: Vec::new(),
        avulsa: false,
        ajustada: false,
        quant_modelo: None,
        c_unt_modelo_cm: None,
        bitola_modelo: None,
        eixos,
        conjuntos,
    }
}

fn confere(c: &Croqui, esperado: &[(f64, bool)], caso: &str) {
    let obtido: Vec<(f64, bool)> = c.lados.iter().map(|l| (l.cota_cm, l.gancho)).collect();
    assert_eq!(obtido.len(), esperado.len(), "{caso}: {obtido:?}");
    for (o, e) in obtido.iter().zip(esperado) {
        assert!((o.0 - e.0).abs() <= 0.1 && o.1 == e.1, "{caso}: {obtido:?}");
    }
}

/// I1: barra reta de 300 cm com UM gancho (janela do `TRS_BARRA`): a reta é cota, só a ponta é gancho.
#[test]
fn reta_com_um_gancho_mantem_a_cota_da_reta() {
    for bitola in [Bitola::D10, Bitola::D12_5, Bitola::D25] {
        for angulo in [AnguloGancho::G135, AnguloGancho::G180] {
            let ponta = ponta_gancho_cm(bitola, UsoDobra::Barra, angulo);
            let mut r = Receita::reta(300.0);
            r.gancho_fim = Some(Gancho {
                desvio_rad: angulo.radianos(),
                ponta_cm: ponta,
            });
            let c = croqui_do_eixo(&eixo_da(&r, bitola), bitola.diametro_cm()).expect("croqui");
            confere(&c, &[(300.0, false), (ponta, true)], bitola.texto_mm());
        }
    }
}

/// I1: canto agudo entre dois lados compridos (L de 135°): nenhum dos dois é gancho.
#[test]
fn canto_agudo_entre_lados_compridos_nao_e_gancho() {
    let mut r = Receita::l(300.0, 100.0);
    r.desvios_rad = vec![135.0_f64.to_radians()];
    let c = croqui_do_eixo(&eixo_da(&r, Bitola::D12_5), 1.25).expect("croqui");
    confere(&c, &[(300.0, false), (100.0, false)], "L 135°");
}

/// I2: U estreito (grampo). A base não some nem a barra vira «curva».
#[test]
fn u_estreito_tem_as_tres_cotas() {
    for (bitola, base) in [
        (Bitola::D10, 7.0),
        (Bitola::D10, 8.0),
        (Bitola::D12_5, 9.0),
        (Bitola::D16, 12.0),
        (Bitola::D20, 20.0),
        (Bitola::D20, 21.0),
    ] {
        let eixo = eixo_da(&Receita::u(100.0, base, 100.0), bitola);
        let c = croqui_do_eixo(&eixo, bitola.diametro_cm())
            .unwrap_or_else(|e| panic!("Ø{} base {base}: {e}", bitola.texto_mm()));
        confere(
            &c,
            &[(100.0, false), (base, false), (100.0, false)],
            bitola.texto_mm(),
        );
        assert_eq!(c.giros_rad.len(), 2);
    }
}

/// I3: pino de 15 Ø (barra curvada, NBR 6118): a dobra é arco, não curva.
#[test]
fn pino_grande_tem_croqui() {
    for fator in [8.0, 10.5, 15.0, 18.0] {
        let d = 2.0;
        let eixo = eixo_com_raio(&Receita::l(200.0, 150.0), (fator + 1.0) * d / 2.0, d);
        let c = croqui_do_eixo(&eixo, d).unwrap_or_else(|e| panic!("pino {fator} Ø: {e}"));
        confere(&c, &[(200.0, false), (150.0, false)], "pino grande");
    }
}

/// I4: mesmo N com desenhos diferentes e as mesmas cotas (U e Z; U a 90° e a 45°).
#[test]
fn conjuntos_de_formas_diferentes_avisam() {
    let u = eixo_da(&Receita::u(56.0, 394.0, 56.0), Bitola::D12_5);
    for giros in [[FRAC_PI_2, -FRAC_PI_2], [PI / 4.0, PI / 4.0]] {
        let mut r = Receita::u(56.0, 394.0, 56.0);
        r.desvios_rad = giros.to_vec();
        let outra = eixo_da(&r, Bitola::D12_5);
        let p = posicao(Bitola::D12_5, 500, vec![u.clone(), outra], vec![1, 1]);
        assert_eq!(croqui_da_posicao(&p).avisos, [AVISO]);
    }
}

/// I4: barras diferentes dentro do mesmo conjunto (ou sem divisão em conjuntos, lista antiga).
#[test]
fn barras_diferentes_no_mesmo_conjunto_avisam() {
    let a = eixo_da(&Receita::u(56.0, 394.0, 56.0), Bitola::D12_5);
    let b = eixo_da(&Receita::u(56.0, 200.0, 56.0), Bitola::D12_5);
    for conjuntos in [vec![2], Vec::new()] {
        let p = posicao(Bitola::D12_5, 500, vec![a.clone(), b.clone()], conjuntos);
        assert_eq!(croqui_da_posicao(&p).avisos, [AVISO]);
    }
}

/// M1: diferença de exatamente 1 cm não depende do ruído (coordenada cheia ou com 4 casas).
#[test]
fn um_centimetro_exato_nao_depende_do_ruido() {
    let casas = |e: &Eixo| -> Eixo {
        e.iter()
            .map(|p| p.map(|x| (x * 1e4).round() / 1e4))
            .collect()
    };
    for (a, b) in [(40.0, 200.0), (30.0, 100.0), (25.0, 338.0)] {
        let e1 = eixo_da(&Receita::l(a, b), Bitola::D12_5);
        let e2 = eixo_da(&Receita::l(a + 1.0, b - 1.0), Bitola::D12_5);
        let c = (a + b - 2.86_f64).round() as u32;
        for eixos in [vec![e1.clone(), e2.clone()], vec![casas(&e1), casas(&e2)]] {
            let p = posicao(Bitola::D12_5, c, eixos, vec![1, 1]);
            assert!(croqui_da_posicao(&p).avisos.is_empty(), "L {a}/{b}");
        }
    }
}

/// M2: hélice e estribo circular com traspasse são curvas, não uma lista de 36 cotas de 4 cm.
#[test]
fn helice_e_curva() {
    for (voltas_em_36, passo) in [(72, 0.10), (39, 0.01)] {
        let eixo: Eixo = (0..=voltas_em_36)
            .map(|k| {
                let t = f64::from(k) * PI / 18.0;
                [0.2 * t.cos(), 0.2 * t.sin(), passo * t / (2.0 * PI)]
            })
            .collect();
        assert_eq!(croqui_do_eixo(&eixo, 1.0), Err(SemCroqui::Curva));
    }
}

/// M3: barra que volta sobre si mesma não sai como reta mais curta.
#[test]
fn barra_que_volta_sobre_si_nao_e_reta() {
    let eixo = [[0.0; 3], [3.0, 0.0, 0.0], [2.8, 0.0, 0.0]];
    assert_eq!(croqui_do_eixo(&eixo, 1.0), Err(SemCroqui::Curva));
    let plano = PlanoDeCorte::vertical([0.0, 0.0], [10.0, 0.0], 1.0, None).expect("plano");
    assert_eq!(croqui_no_corte(&eixo, 1.0, &plano), Err(SemCroqui::Curva));
}

//! Testes de integração da `civil_base`: os três grupos de `docs/civil_base.md`,
//! usando só a API pública.

use civil_base::{Estaca, INTERVALO_PADRAO, Origem, Ponto2, Ponto3, tol};

/// Grupo 1: ida e volta local/global em coordenada 7.500.000 m sem perder 1e-6 m.
#[test]
fn ida_e_volta_local_global_em_coordenada_grande() {
    let origem = Origem::nova(Ponto2::novo(7_500_000.0, 480_000.0)).unwrap();
    let passos = [0.0, 0.001, 0.123_456, 1.0, 37.25, 999.999, 12_345.678_9];
    for dx in passos {
        for dy in passos {
            let global = Ponto3::novo(7_500_000.0 + dx, 480_000.0 + dy, 312.345);
            let local = origem.para_local(global);
            let volta = origem.para_global(local);
            assert!(
                (volta.x - global.x).abs() < 1e-6,
                "x perdeu precisão em dx={dx}"
            );
            assert!(
                (volta.y - global.y).abs() < 1e-6,
                "y perdeu precisão em dy={dy}"
            );
            assert_eq!(volta.z.to_bits(), global.z.to_bits(), "z não pode mudar");
            assert!((local.x - dx).abs() < 1e-6 && (local.y - dy).abs() < 1e-6);
        }
    }
}

/// Grupo 2: estaca formata e lê de volta; negativa; intervalo diferente de 20 m.
#[test]
fn estaca_formata_e_le_de_volta() {
    let casos = [
        (247.35, INTERVALO_PADRAO, "E 12+7,350"),
        (0.0, INTERVALO_PADRAO, "E 0+0,000"),
        (259.9996, INTERVALO_PADRAO, "E 13+0,000"),
        (-7.35, INTERVALO_PADRAO, "E -0+7,350"),
        (-247.35, INTERVALO_PADRAO, "E -12+7,350"),
        (247.35, 10.0, "E 24+7,350"),
        (247.35, 50.0, "E 4+47,350"),
    ];
    for (metros, intervalo, texto) in casos {
        let escrito = Estaca(metros).formatar(intervalo).unwrap();
        assert_eq!(escrito, texto);
        let lida = Estaca::ler(&escrito, intervalo).unwrap();
        assert!(
            (lida.metros() - metros).abs() <= 0.0005,
            "{texto} voltou {}",
            lida.metros()
        );
    }
    assert!(Estaca(1.0).formatar(0.0).is_err());
    assert!(Estaca(f64::NAN).formatar(INTERVALO_PADRAO).is_err());
    assert!(Estaca::ler("E 12", INTERVALO_PADRAO).is_err());
}

/// Grupo 3: comparações no limite da tolerância (logo abaixo e logo acima).
#[test]
fn comparacoes_no_limite_da_tolerancia() {
    type Igual = fn(f64, f64) -> bool;
    type Nulo = fn(f64) -> bool;
    let grandezas: [(f64, Igual, Nulo); 6] = [
        (
            tol::COMPRIMENTO,
            tol::igual_comprimento,
            tol::nulo_comprimento,
        ),
        (tol::AREA, tol::igual_area, tol::nulo_area),
        (tol::VOLUME, tol::igual_volume, tol::nulo_volume),
        (tol::ANGULO, tol::igual_angulo, tol::nulo_angulo),
        (
            tol::DECLIVIDADE,
            tol::igual_declividade,
            tol::nulo_declividade,
        ),
        (tol::VAZAO, tol::igual_vazao, tol::nulo_vazao),
    ];
    for (t, igual, nulo) in grandezas {
        assert!(igual(0.0, 0.99 * t) && igual(0.0, -0.99 * t));
        assert!(!igual(0.0, 1.01 * t) && !igual(0.0, -1.01 * t));
        assert!(nulo(0.99 * t) && !nulo(1.01 * t));
        // O limite é inclusivo e exato: `0.0` e `t` são exatos, sem sorte de arredondamento.
        assert!(igual(0.0, t) && igual(t, 0.0) && nulo(t));
        assert!(!igual(f64::NAN, 0.0) && !nulo(f64::INFINITY));
    }
}

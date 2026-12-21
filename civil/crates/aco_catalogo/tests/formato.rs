//! Testes do motor de formatos (`aco_catalogo::formato`).
//!
//! Os casos D01 a D26 são o gabarito do protótipo do diretor (`dourado.txt`, 21/12/2026),
//! copiados aqui à mão: Ø, raio do eixo, cotas externas, desvios em graus, ganchos
//! `(graus, ponta)` e o resultado esperado.

#![allow(clippy::expect_used)]

use std::f64::consts::{FRAC_PI_2, PI};

use aco_catalogo::formato::{
    AnguloGancho, EixoPlano, ErroFormato, Gancho, Receita, Segmento, UsoDobra, ajuste_cota_cm,
    eixo_plano, pino_cm, ponta_gancho_cm, raio_eixo_cm,
};
use aco_catalogo::{Aco, Bitola, comprimento_eixo_l_cm, comprimento_eixo_u_cm};
use civil_base::{Ponto2, Ponto3, Vetor3, tol};

/// Passo de 10° da polilinha usada no gabarito.
fn passo_10() -> f64 {
    10.0_f64.to_radians()
}

/// Resultado esperado de um caso válido do dourado.
struct Dourado {
    retos: &'static [f64],
    l: f64,
    segs: &'static str,
    inicio: (f64, f64),
    fim: (f64, f64),
    caixa: [f64; 4],
    pts10: usize,
}

/// Resultado esperado de um caso: um eixo válido ou o índice do trecho curto.
enum Esperado {
    Erro(usize),
    Ok(Dourado),
}

/// Um caso do dourado, com a entrada e o resultado.
struct Caso {
    id: &'static str,
    uso: UsoDobra,
    aco: Aco,
    bitola: Bitola,
    /// Raio do eixo na dobra, como na linha do dourado.
    r_cm: f64,
    cotas: &'static [f64],
    desvios_graus: &'static [f64],
    gancho_ini: Option<(f64, f64)>,
    gancho_fim: Option<(f64, f64)>,
    esperado: Esperado,
}

static DOURADO: [Caso; 26] = [
    Caso {
        id: "D01",
        uso: UsoDobra::Barra,
        aco: Aco::CA50,
        bitola: Bitola::D16,
        r_cm: 4.8,
        cotas: &[400.0],
        desvios_graus: &[],
        gancho_ini: None,
        gancho_fim: None,
        esperado: Esperado::Ok(Dourado {
            retos: &[400.0],
            l: 400.0,
            segs: "L",
            inicio: (0.0, 0.0),
            fim: (400.0, 0.0),
            caixa: [0.0, 400.0, 0.0, 0.0],
            pts10: 2,
        }),
    },
    Caso {
        id: "D02",
        uso: UsoDobra::Barra,
        aco: Aco::CA50,
        bitola: Bitola::D10,
        r_cm: 3.0,
        cotas: &[337.998, 24.548],
        desvios_graus: &[90.0],
        gancho_ini: None,
        gancho_fim: None,
        esperado: Esperado::Ok(Dourado {
            retos: &[334.498, 21.048],
            l: 360.258388980,
            segs: "LAL",
            inicio: (0.0, 0.0),
            fim: (337.498, 24.048),
            caixa: [0.0, 337.498, 0.0, 24.048],
            pts10: 12,
        }),
    },
    Caso {
        id: "D03",
        uso: UsoDobra::Barra,
        aco: Aco::CA50,
        bitola: Bitola::D12_5,
        r_cm: 3.75,
        cotas: &[56.0, 394.0, 56.0],
        desvios_graus: &[90.0, 90.0],
        gancho_ini: None,
        gancho_fim: None,
        esperado: Esperado::Ok(Dourado {
            retos: &[51.625, 385.25, 51.625],
            l: 500.280972451,
            segs: "LALAL",
            inicio: (0.0, 0.0),
            fim: (0.0, 392.75),
            caixa: [0.0, 55.375, 0.0, 392.75],
            pts10: 22,
        }),
    },
    Caso {
        id: "D04",
        uso: UsoDobra::Barra,
        aco: Aco::CA50,
        bitola: Bitola::D20,
        r_cm: 9.0,
        cotas: &[41.25, 129.0, 41.25],
        desvios_graus: &[90.0, 90.0],
        gancho_ini: None,
        gancho_fim: None,
        esperado: Esperado::Ok(Dourado {
            retos: &[31.25, 109.0, 31.25],
            l: 199.774333882,
            segs: "LALAL",
            inicio: (0.0, 0.0),
            fim: (0.0, 127.0),
            caixa: [0.0, 40.25, 0.0, 127.0],
            pts10: 22,
        }),
    },
    Caso {
        id: "D05",
        uso: UsoDobra::Barra,
        aco: Aco::CA50,
        bitola: Bitola::D12_5,
        r_cm: 3.75,
        cotas: &[425.182, 47.162],
        desvios_graus: &[86.0],
        gancho_ini: None,
        gancho_fim: None,
        esperado: Esperado::Ok(Dourado {
            retos: &[421.102246498, 43.082246498],
            l: 469.813179834,
            segs: "LAL",
            inicio: (0.0, 0.0),
            fim: (427.848377283, 46.465713534),
            caixa: [0.0, 427.848377283, 0.0, 46.465713534],
            pts10: 12,
        }),
    },
    Caso {
        id: "D06",
        uso: UsoDobra::Barra,
        aco: Aco::CA50,
        bitola: Bitola::D12_5,
        r_cm: 3.75,
        cotas: &[402.734, 50.354],
        desvios_graus: &[94.0],
        gancho_ini: None,
        gancho_fim: None,
        esperado: Esperado::Ok(Dourado {
            retos: &[398.359, 45.979],
            l: 450.490285613,
            segs: "LAL",
            inicio: (0.0, 0.0),
            fim: (398.892532282, 49.878584243),
            caixa: [0.0, 402.109, 0.0, 49.878584243],
            pts10: 13,
        }),
    },
    Caso {
        id: "D07",
        uso: UsoDobra::Barra,
        aco: Aco::CA50,
        bitola: Bitola::D10,
        r_cm: 3.0,
        cotas: &[50.0, 30.0, 50.0],
        desvios_graus: &[90.0, -90.0],
        gancho_ini: None,
        gancho_fim: None,
        esperado: Esperado::Ok(Dourado {
            retos: &[46.5, 23.0, 46.5],
            l: 125.424777961,
            segs: "LALAL",
            inicio: (0.0, 0.0),
            fim: (99.0, 29.0),
            caixa: [0.0, 99.0, 0.0, 29.0],
            pts10: 22,
        }),
    },
    Caso {
        id: "D08",
        uso: UsoDobra::Barra,
        aco: Aco::CA50,
        bitola: Bitola::D10,
        r_cm: 3.0,
        cotas: &[60.0, 40.0],
        desvios_graus: &[-90.0],
        gancho_ini: None,
        gancho_fim: None,
        esperado: Esperado::Ok(Dourado {
            retos: &[56.5, 36.5],
            l: 97.712388980,
            segs: "LAL",
            inicio: (0.0, 0.0),
            fim: (59.5, -39.5),
            caixa: [0.0, 59.5, -39.5, 0.0],
            pts10: 12,
        }),
    },
    Caso {
        id: "D09",
        uso: UsoDobra::Barra,
        aco: Aco::CA50,
        bitola: Bitola::D16,
        r_cm: 4.8,
        cotas: &[100.0, 60.0, 100.0],
        desvios_graus: &[45.0, -45.0],
        gancho_ini: None,
        gancho_fim: None,
        esperado: Esperado::Ok(Dourado {
            retos: &[97.680404051, 55.360808101, 97.680404051],
            l: 258.261438571,
            segs: "LALAL",
            inicio: (0.0, 0.0),
            fim: (241.295036021, 41.957777721),
            caixa: [0.0, 241.295036021, 0.0, 41.957777721],
            pts10: 14,
        }),
    },
    Caso {
        id: "D10",
        uso: UsoDobra::Barra,
        aco: Aco::CA50,
        bitola: Bitola::D10,
        r_cm: 3.0,
        cotas: &[200.0],
        desvios_graus: &[],
        gancho_ini: None,
        gancho_fim: Some((90.0, 8.0)),
        esperado: Esperado::Ok(Dourado {
            retos: &[196.5, 8.0],
            l: 209.212388980,
            segs: "LAL",
            inicio: (0.0, 0.0),
            fim: (199.5, 11.0),
            caixa: [0.0, 199.5, 0.0, 11.0],
            pts10: 12,
        }),
    },
    Caso {
        id: "D11",
        uso: UsoDobra::Barra,
        aco: Aco::CA50,
        bitola: Bitola::D12_5,
        r_cm: 3.75,
        cotas: &[300.0],
        desvios_graus: &[],
        gancho_ini: Some((180.0, 2.5)),
        gancho_fim: Some((180.0, 2.5)),
        esperado: Esperado::Ok(Dourado {
            retos: &[2.5, 291.25, 2.5],
            l: 319.811944902,
            segs: "LALAL",
            inicio: (6.875, 7.5),
            fim: (293.125, 7.5),
            caixa: [0.625, 299.375, 0.0, 7.5],
            pts10: 40,
        }),
    },
    Caso {
        id: "D12",
        uso: UsoDobra::Barra,
        aco: Aco::CA50,
        bitola: Bitola::D16,
        r_cm: 4.8,
        cotas: &[250.0],
        desvios_graus: &[],
        gancho_ini: Some((135.0, 6.4)),
        gancho_fim: None,
        esperado: Esperado::Ok(Dourado {
            retos: &[6.4, 244.4],
            l: 262.109733553,
            segs: "LAL",
            inicio: (6.731370850, 12.719595949),
            fim: (250.0, 0.0),
            caixa: [0.8, 250.0, 0.0, 12.719595949],
            pts10: 17,
        }),
    },
    Caso {
        id: "D13",
        uso: UsoDobra::Estribo,
        aco: Aco::CA50,
        bitola: Bitola::D8,
        r_cm: 1.6,
        cotas: &[20.0, 50.0, 20.0, 50.0],
        desvios_graus: &[90.0, 90.0, 90.0],
        gancho_ini: Some((135.0, 5.0)),
        gancho_fim: Some((135.0, 5.0)),
        esperado: Esperado::Ok(Dourado {
            retos: &[5.0, 16.0, 46.0, 16.0, 46.0, 5.0],
            l: 149.079644737,
            segs: "LALALALALAL",
            inicio: (4.404163056, 6.266904756),
            fim: (6.666904756, 4.004163056),
            caixa: [0.4, 19.6, 0.0, 49.2],
            pts10: 62,
        }),
    },
    Caso {
        id: "D14",
        uso: UsoDobra::Estribo,
        aco: Aco::CA50,
        bitola: Bitola::D6_3,
        r_cm: 1.26,
        cotas: &[15.0, 40.0, 15.0, 40.0],
        desvios_graus: &[90.0, 90.0, 90.0],
        gancho_ini: Some((90.0, 7.0)),
        gancho_fim: Some((90.0, 7.0)),
        esperado: Esperado::Ok(Dourado {
            retos: &[7.0, 11.85, 36.85, 11.85, 36.85, 7.0],
            l: 121.296016859,
            segs: "LALALALALAL",
            inicio: (0.315, 8.26),
            fim: (8.575, 0.0),
            caixa: [0.315, 14.685, 0.0, 39.37],
            pts10: 52,
        }),
    },
    Caso {
        id: "D15",
        uso: UsoDobra::Barra,
        aco: Aco::CA50,
        bitola: Bitola::D20,
        r_cm: 9.0,
        cotas: &[11.0, 11.0],
        desvios_graus: &[90.0],
        gancho_ini: None,
        gancho_fim: None,
        esperado: Esperado::Ok(Dourado {
            retos: &[1.0, 1.0],
            l: 16.137166941,
            segs: "LAL",
            inicio: (0.0, 0.0),
            fim: (10.0, 10.0),
            caixa: [0.0, 10.0, 0.0, 10.0],
            pts10: 12,
        }),
    },
    Caso {
        id: "D16",
        uso: UsoDobra::Barra,
        aco: Aco::CA50,
        bitola: Bitola::D20,
        r_cm: 9.0,
        cotas: &[9.9, 50.0],
        desvios_graus: &[90.0],
        gancho_ini: None,
        gancho_fim: None,
        esperado: Esperado::Erro(0),
    },
    Caso {
        id: "D17",
        uso: UsoDobra::Barra,
        aco: Aco::CA50,
        bitola: Bitola::D12_5,
        r_cm: 3.75,
        cotas: &[50.0, 8.0, 50.0],
        desvios_graus: &[90.0, 90.0],
        gancho_ini: None,
        gancho_fim: None,
        esperado: Esperado::Erro(1),
    },
    Caso {
        id: "D18",
        uso: UsoDobra::Barra,
        aco: Aco::CA50,
        bitola: Bitola::D12_5,
        r_cm: 3.75,
        cotas: &[50.0, 8.75, 50.0],
        desvios_graus: &[90.0, 90.0],
        gancho_ini: None,
        gancho_fim: None,
        esperado: Esperado::Ok(Dourado {
            retos: &[45.625, 0.0, 45.625],
            l: 103.030972451,
            segs: "LAAL",
            inicio: (0.0, 0.0),
            fim: (0.0, 7.5),
            caixa: [0.0, 49.375, 0.0, 7.5],
            pts10: 21,
        }),
    },
    Caso {
        id: "D19",
        uso: UsoDobra::Barra,
        aco: Aco::CA50,
        bitola: Bitola::D10,
        r_cm: 3.0,
        cotas: &[120.0, 30.0],
        desvios_graus: &[90.0],
        gancho_ini: None,
        gancho_fim: Some((-135.0, 4.0)),
        esperado: Esperado::Ok(Dourado {
            retos: &[116.5, 23.0, 4.0],
            l: 155.280972451,
            segs: "LALAL",
            inicio: (0.0, 0.0),
            fim: (127.449747468, 25.292893219),
            caixa: [0.0, 127.449747468, 0.0, 29.0],
            pts10: 27,
        }),
    },
    Caso {
        id: "D20",
        uso: UsoDobra::Barra,
        aco: Aco::CA60,
        bitola: Bitola::D5,
        r_cm: 1.75,
        cotas: &[30.0, 12.0, 30.0],
        desvios_graus: &[90.0, 90.0],
        gancho_ini: None,
        gancho_fim: None,
        esperado: Esperado::Ok(Dourado {
            retos: &[28.0, 8.0, 28.0],
            l: 69.497787144,
            segs: "LALAL",
            inicio: (0.0, 0.0),
            fim: (0.0, 11.5),
            caixa: [0.0, 29.75, 0.0, 11.5],
            pts10: 22,
        }),
    },
    Caso {
        id: "D21",
        uso: UsoDobra::Barra,
        aco: Aco::CA50,
        bitola: Bitola::D10,
        r_cm: 3.0,
        cotas: &[80.0, 30.0],
        desvios_graus: &[90.0],
        gancho_ini: Some((-90.0, 8.0)),
        gancho_fim: None,
        esperado: Esperado::Ok(Dourado {
            retos: &[8.0, 73.0, 26.5],
            l: 116.924777961,
            segs: "LALAL",
            inicio: (0.5, -11.0),
            fim: (79.5, 29.5),
            caixa: [0.5, 79.5, -11.0, 29.5],
            pts10: 22,
        }),
    },
    Caso {
        id: "D22",
        uso: UsoDobra::Barra,
        aco: Aco::CA50,
        bitola: Bitola::D10,
        r_cm: 3.0,
        cotas: &[100.0],
        desvios_graus: &[],
        gancho_ini: None,
        gancho_fim: Some((90.0, 0.0)),
        esperado: Esperado::Ok(Dourado {
            retos: &[96.5, 0.0],
            l: 101.212388980,
            segs: "LA",
            inicio: (0.0, 0.0),
            fim: (99.5, 3.0),
            caixa: [0.0, 99.5, 0.0, 3.0],
            pts10: 11,
        }),
    },
    Caso {
        id: "D23",
        uso: UsoDobra::Barra,
        aco: Aco::CA50,
        bitola: Bitola::D12_5,
        r_cm: 3.75,
        cotas: &[300.0],
        desvios_graus: &[],
        gancho_ini: Some((-180.0, 2.5)),
        gancho_fim: Some((-180.0, 2.5)),
        esperado: Esperado::Ok(Dourado {
            retos: &[2.5, 291.25, 2.5],
            l: 319.811944902,
            segs: "LALAL",
            inicio: (6.875, -7.5),
            fim: (293.125, -7.5),
            caixa: [0.625, 299.375, -7.5, 0.0],
            pts10: 40,
        }),
    },
    Caso {
        id: "D24",
        uso: UsoDobra::Barra,
        aco: Aco::CA50,
        bitola: Bitola::D16,
        r_cm: 4.8,
        cotas: &[60.0, 90.0, 60.0],
        desvios_graus: &[90.0, 90.0],
        gancho_ini: Some((135.0, 6.4)),
        gancho_fim: Some((-135.0, 6.4)),
        esperado: Esperado::Ok(Dourado {
            retos: &[6.4, 48.8, 78.8, 48.8, 6.4],
            l: 226.899111843,
            segs: "LALALALAL",
            inicio: (6.731370850, 12.719595949),
            fim: (6.731370850, 101.119595949),
            caixa: [0.8, 59.2, 0.0, 101.119595949],
            pts10: 52,
        }),
    },
    Caso {
        id: "D25",
        uso: UsoDobra::Barra,
        aco: Aco::CA50,
        bitola: Bitola::D10,
        r_cm: 3.0,
        cotas: &[200.0],
        desvios_graus: &[],
        gancho_ini: Some((-90.0, 0.0)),
        gancho_fim: None,
        esperado: Esperado::Ok(Dourado {
            retos: &[0.0, 196.5],
            l: 201.212388980,
            segs: "AL",
            inicio: (0.5, -3.0),
            fim: (200.0, 0.0),
            caixa: [0.5, 200.0, -3.0, 0.0],
            pts10: 11,
        }),
    },
    Caso {
        id: "D26",
        uso: UsoDobra::Barra,
        aco: Aco::CA50,
        bitola: Bitola::D12_5,
        r_cm: 3.75,
        cotas: &[300.0],
        desvios_graus: &[],
        gancho_ini: Some((180.0, 0.0)),
        gancho_fim: Some((-180.0, 0.0)),
        esperado: Esperado::Ok(Dourado {
            retos: &[0.0, 291.25, 0.0],
            l: 314.811944902,
            segs: "ALA",
            inicio: (4.375, 7.5),
            fim: (295.625, -7.5),
            caixa: [0.625, 299.375, -7.5, 7.5],
            pts10: 38,
        }),
    },
];

fn caso(id: &str) -> &'static Caso {
    DOURADO
        .iter()
        .find(|c| c.id == id)
        .expect("caso do dourado")
}

fn gancho_de((graus, ponta): (f64, f64)) -> Gancho {
    Gancho {
        desvio_rad: graus.to_radians(),
        ponta_cm: ponta,
    }
}

fn receita_do_caso(c: &Caso) -> Receita {
    Receita {
        cotas_cm: c.cotas.to_vec(),
        desvios_rad: c.desvios_graus.iter().map(|g| g.to_radians()).collect(),
        gancho_inicio: c.gancho_ini.map(gancho_de),
        gancho_fim: c.gancho_fim.map(gancho_de),
    }
}

fn rodar(c: &Caso) -> Result<EixoPlano, ErroFormato> {
    eixo_plano(&receita_do_caso(c), c.r_cm, c.bitola.diametro_cm())
}

fn eixo_do(id: &str) -> EixoPlano {
    rodar(caso(id)).expect("caso válido")
}

/// Sequência de `L` (reta) e `A` (arco) do eixo.
fn sequencia(eixo: &EixoPlano) -> String {
    eixo.segmentos
        .iter()
        .map(|s| match s {
            Segmento::Reta { .. } => 'L',
            Segmento::Arco { .. } => 'A',
        })
        .collect()
}

fn perto(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

fn comprimento_do_segmento(s: &Segmento) -> f64 {
    match *s {
        Segmento::Reta { p0, p1 } => p0.distancia(p1),
        Segmento::Arco {
            raio, varredura, ..
        } => raio * varredura.abs(),
    }
}

#[test]
fn dourado_d01_a_d26_confere_retos_comprimento_segmentos_pontas_caixa_e_polilinha() {
    for c in DOURADO.iter() {
        let id = c.id;
        let raio = raio_eixo_cm(c.bitola, c.aco, c.uso).expect(id);
        assert!(
            perto(raio, c.r_cm, 1e-12),
            "{id}: raio do pino {raio} vs {}",
            c.r_cm
        );
        let d = match &c.esperado {
            Esperado::Erro(indice) => {
                assert_eq!(
                    rodar(c).err(),
                    Some(ErroFormato::TrechoCurto { indice: *indice }),
                    "{id}: trecho curto"
                );
                continue;
            }
            Esperado::Ok(d) => d,
        };
        let eixo = rodar(c).expect(id);
        assert_eq!(eixo.retos_cm.len(), d.retos.len(), "{id}: nº de retos");
        for (obtido, esperado) in eixo.retos_cm.iter().zip(d.retos.iter()) {
            assert!(
                perto(*obtido, *esperado, 1e-8),
                "{id}: reto {obtido} vs {esperado}"
            );
        }
        assert!(
            perto(eixo.comprimento_cm, d.l, 1e-8),
            "{id}: L {:.12} vs {:.12}",
            eixo.comprimento_cm,
            d.l
        );
        assert_eq!(sequencia(&eixo), d.segs, "{id}: sequência de segmentos");
        let pts = eixo.polilinha(passo_10()).expect(id);
        assert_eq!(pts.len(), d.pts10, "{id}: pontos de polilinha(10°)");
        let primeiro = pts.first().expect(id);
        let ultimo = pts.last().expect(id);
        assert!(
            perto(primeiro.x, d.inicio.0, 1e-8) && perto(primeiro.y, d.inicio.1, 1e-8),
            "{id}: inicio"
        );
        assert!(
            perto(ultimo.x, d.fim.0, 1e-8) && perto(ultimo.y, d.fim.1, 1e-8),
            "{id}: fim"
        );
        let caixa = eixo.caixa();
        for (k, (obtido, esperado)) in caixa.iter().zip(d.caixa.iter()).enumerate() {
            assert!(
                perto(*obtido, *esperado, 1e-8),
                "{id}: caixa[{k}] {obtido:.9} vs {esperado:.9}"
            );
        }
    }
}

#[test]
fn dourado_d16_e_d17_dao_trecho_curto_no_indice_certo() {
    assert_eq!(
        rodar(caso("D16")).err(),
        Some(ErroFormato::TrechoCurto { indice: 0 })
    );
    assert_eq!(
        rodar(caso("D17")).err(),
        Some(ErroFormato::TrechoCurto { indice: 1 })
    );
}

#[test]
fn dourado_d18_u_com_lado_do_meio_no_limite_nao_gera_reta_no_meio() {
    let eixo = eixo_do("D18");
    assert_eq!(sequencia(&eixo), "LAAL");
    assert_eq!(eixo.retos_cm.len(), 3);
    assert!(perto(eixo.retos_cm[0], 45.625, 1e-8));
    assert!(perto(eixo.retos_cm[1], 0.0, 1e-8));
    assert!(perto(eixo.retos_cm[2], 45.625, 1e-8));
}

#[test]
fn igual_ao_catalogo_para_l_e_u() {
    let d02 = eixo_do("D02");
    let l = comprimento_eixo_l_cm(337.998, 24.548, Bitola::D10, Aco::CA50).expect("L");
    assert!(
        perto(d02.comprimento_cm, l, 1e-9),
        "D02 {} vs {}",
        d02.comprimento_cm,
        l
    );

    let d03 = eixo_do("D03");
    let u = comprimento_eixo_u_cm(56.0, 394.0, 56.0, Bitola::D12_5, Aco::CA50).expect("U");
    assert!(
        perto(d03.comprimento_cm, u, 1e-9),
        "D03 {} vs {}",
        d03.comprimento_cm,
        u
    );

    let d04 = eixo_do("D04");
    let u = comprimento_eixo_u_cm(41.25, 129.0, 41.25, Bitola::D20, Aco::CA50).expect("U");
    assert!(
        perto(d04.comprimento_cm, u, 1e-9),
        "D04 {} vs {}",
        d04.comprimento_cm,
        u
    );

    let d20 = eixo_do("D20");
    let u = comprimento_eixo_u_cm(30.0, 12.0, 30.0, Bitola::D5, Aco::CA60).expect("U");
    assert!(
        perto(d20.comprimento_cm, u, 1e-9),
        "D20 {} vs {}",
        d20.comprimento_cm,
        u
    );
}

#[test]
fn n96_do_revit_da_500_280972451() {
    let d03 = eixo_do("D03");
    assert!(
        perto(d03.comprimento_cm, 500.280972451, 1e-8),
        "N96 {:.12}",
        d03.comprimento_cm
    );
}

#[test]
fn comprimento_e_a_soma_dos_retos_e_dos_arcos_e_dos_segmentos() {
    for c in DOURADO.iter() {
        if matches!(c.esperado, Esperado::Erro(_)) {
            continue;
        }
        let eixo = rodar(c).expect(c.id);
        let soma_retos: f64 = eixo.retos_cm.iter().sum();
        let soma_arcos: f64 = eixo
            .segmentos
            .iter()
            .filter_map(|s| match *s {
                Segmento::Arco {
                    raio, varredura, ..
                } => Some(raio * varredura.abs()),
                Segmento::Reta { .. } => None,
            })
            .sum();
        assert!(
            perto(eixo.comprimento_cm, soma_retos + soma_arcos, 1e-9),
            "{}: comprimento vs retos+arcos",
            c.id
        );
        let soma_segmentos: f64 = eixo.segmentos.iter().map(comprimento_do_segmento).sum();
        assert!(
            perto(eixo.comprimento_cm, soma_segmentos, 1e-9),
            "{}: comprimento vs segmentos",
            c.id
        );
    }
}

#[test]
fn continuidade_entre_segmentos_e_raio_constante_nos_arcos() {
    for c in DOURADO.iter() {
        if matches!(c.esperado, Esperado::Erro(_)) {
            continue;
        }
        let eixo = rodar(c).expect(c.id);
        for par in eixo.segmentos.windows(2) {
            let fim_anterior = match par[0] {
                Segmento::Reta { p1, .. } | Segmento::Arco { p1, .. } => p1,
            };
            let inicio_seguinte = match par[1] {
                Segmento::Reta { p0, .. } | Segmento::Arco { p0, .. } => p0,
            };
            assert!(
                perto(fim_anterior.x, inicio_seguinte.x, 1e-9)
                    && perto(fim_anterior.y, inicio_seguinte.y, 1e-9),
                "{}: junta descontínua",
                c.id
            );
        }
        for s in &eixo.segmentos {
            if let Segmento::Arco {
                p0,
                p1,
                centro,
                raio,
                ..
            } = *s
            {
                assert!(
                    perto(p0.distancia(centro), raio, 1e-9),
                    "{}: p0 fora do raio",
                    c.id
                );
                assert!(
                    perto(p1.distancia(centro), raio, 1e-9),
                    "{}: p1 fora do raio",
                    c.id
                );
            }
        }
    }
}

#[test]
fn pino_de_estribo_pela_tabela_9_2() {
    let tres = [
        (Bitola::D5, Aco::CA50, 1.5),
        (Bitola::D6_3, Aco::CA50, 1.89),
        (Bitola::D8, Aco::CA50, 2.4),
        (Bitola::D10, Aco::CA50, 3.0),
        (Bitola::D5, Aco::CA60, 1.5),
        (Bitola::D6_3, Aco::CA60, 1.89),
        (Bitola::D8, Aco::CA60, 2.4),
        (Bitola::D10, Aco::CA60, 3.0),
        (Bitola::D12_5, Aco::CA50, 6.25),
        (Bitola::D16, Aco::CA50, 8.0),
        (Bitola::D20, Aco::CA50, 16.0),
        (Bitola::D25, Aco::CA50, 20.0),
    ];
    for (b, a, esperado) in tres {
        let obtido = pino_cm(b, a, UsoDobra::Estribo).expect("pino de estribo");
        assert!(
            perto(obtido, esperado, 1e-12),
            "Ø{b} {a}: {obtido} vs {esperado}"
        );
    }
    assert_eq!(
        pino_cm(Bitola::D12_5, Aco::CA60, UsoDobra::Estribo).err(),
        Some(ErroFormato::SemPinoNaNorma)
    );
    assert_eq!(
        pino_cm(Bitola::D20, Aco::CA60, UsoDobra::Estribo).err(),
        Some(ErroFormato::SemPinoNaNorma)
    );
    assert_eq!(
        raio_eixo_cm(Bitola::D12_5, Aco::CA60, UsoDobra::Estribo).err(),
        Some(ErroFormato::SemPinoNaNorma)
    );
}

#[test]
fn pino_de_barra_igual_a_tabela_9_1_do_catalogo() {
    for b in Bitola::TODAS {
        for a in [Aco::CA50, Aco::CA60] {
            let obtido = pino_cm(b, a, UsoDobra::Barra).expect("pino de barra");
            assert!(perto(obtido, b.pino_dobra_cm(a), 1e-12), "Ø{b} {a}");
        }
    }
}

#[test]
fn raio_do_eixo_e_pino_mais_meio_diametro() {
    // Ø8 estribo: pino 3Ø = 2,4 cm, raio = 1,2 + 0,4 = 1,6 cm (linha D13 do dourado).
    let r = raio_eixo_cm(Bitola::D8, Aco::CA50, UsoDobra::Estribo).expect("raio");
    assert!(perto(r, 1.6, 1e-12));
    // Ø16 barra CA-50: pino 5Ø = 8 cm, raio = 4 + 0,8 = 4,8 cm (linha D01 do dourado).
    let r = raio_eixo_cm(Bitola::D16, Aco::CA50, UsoDobra::Barra).expect("raio");
    assert!(perto(r, 4.8, 1e-12));
}

#[test]
fn ponta_de_gancho_pela_norma_e_pelos_valores_a_conferir() {
    // Barra Ø10: 90° = 8Ø, 135° = 4Ø, 180° = 2Ø.
    assert!(perto(
        ponta_gancho_cm(Bitola::D10, UsoDobra::Barra, AnguloGancho::G90),
        8.0,
        1e-12
    ));
    assert!(perto(
        ponta_gancho_cm(Bitola::D10, UsoDobra::Barra, AnguloGancho::G135),
        4.0,
        1e-12
    ));
    assert!(perto(
        ponta_gancho_cm(Bitola::D10, UsoDobra::Barra, AnguloGancho::G180),
        2.0,
        1e-12
    ));
    // Barra Ø20: 16, 8, 4.
    assert!(perto(
        ponta_gancho_cm(Bitola::D20, UsoDobra::Barra, AnguloGancho::G90),
        16.0,
        1e-12
    ));
    assert!(perto(
        ponta_gancho_cm(Bitola::D20, UsoDobra::Barra, AnguloGancho::G135),
        8.0,
        1e-12
    ));
    assert!(perto(
        ponta_gancho_cm(Bitola::D20, UsoDobra::Barra, AnguloGancho::G180),
        4.0,
        1e-12
    ));
    // Estribo Ø5: 7 / 5 / 5 (mínimo de 7 cm a 90°, de 5 cm a 135° e 180°).
    assert!(perto(
        ponta_gancho_cm(Bitola::D5, UsoDobra::Estribo, AnguloGancho::G90),
        7.0,
        1e-12
    ));
    assert!(perto(
        ponta_gancho_cm(Bitola::D5, UsoDobra::Estribo, AnguloGancho::G135),
        5.0,
        1e-12
    ));
    assert!(perto(
        ponta_gancho_cm(Bitola::D5, UsoDobra::Estribo, AnguloGancho::G180),
        5.0,
        1e-12
    ));
    // Estribo Ø8: 8 / 5 / 5.
    assert!(perto(
        ponta_gancho_cm(Bitola::D8, UsoDobra::Estribo, AnguloGancho::G90),
        8.0,
        1e-12
    ));
    assert!(perto(
        ponta_gancho_cm(Bitola::D8, UsoDobra::Estribo, AnguloGancho::G135),
        5.0,
        1e-12
    ));
    assert!(perto(
        ponta_gancho_cm(Bitola::D8, UsoDobra::Estribo, AnguloGancho::G180),
        5.0,
        1e-12
    ));
    // Estribo Ø12,5: 12,5 / 6,25 / 6,25.
    assert!(perto(
        ponta_gancho_cm(Bitola::D12_5, UsoDobra::Estribo, AnguloGancho::G90),
        12.5,
        1e-12
    ));
    assert!(perto(
        ponta_gancho_cm(Bitola::D12_5, UsoDobra::Estribo, AnguloGancho::G135),
        6.25,
        1e-12
    ));
    assert!(perto(
        ponta_gancho_cm(Bitola::D12_5, UsoDobra::Estribo, AnguloGancho::G180),
        6.25,
        1e-12
    ));
}

#[test]
fn angulos_de_gancho_em_radianos() {
    assert!(perto(AnguloGancho::G90.radianos(), FRAC_PI_2, 1e-12));
    assert!(perto(AnguloGancho::G135.radianos(), 0.75 * PI, 1e-12));
    assert!(perto(AnguloGancho::G180.radianos(), PI, 1e-12));
}

#[test]
fn ajuste_da_cota_pela_regra_do_revit() {
    let r = 3.75;
    let d = 1.25;
    assert!(perto(ajuste_cota_cm(FRAC_PI_2, r, d), 4.375, 1e-8));
    assert!(perto(
        ajuste_cota_cm(86.0_f64.to_radians(), r, d),
        4.079753502,
        1e-8
    ));
    assert!(perto(
        ajuste_cota_cm(94.0_f64.to_radians(), r, d),
        4.375,
        1e-8
    ));
    assert!(perto(ajuste_cota_cm(PI, r, d), 4.375, 1e-8));
    assert!(perto(ajuste_cota_cm(-FRAC_PI_2, r, d), 4.375, 1e-8));
}

#[test]
fn construtores_da_receita() {
    let l = Receita::l(60.0, 40.0);
    assert_eq!(l.cotas_cm, vec![60.0, 40.0]);
    assert_eq!(l.desvios_rad, vec![FRAC_PI_2]);
    assert_eq!(l.gancho_inicio, None);
    assert_eq!(l.gancho_fim, None);

    let u = Receita::u(30.0, 100.0, 30.0);
    assert_eq!(u.cotas_cm, vec![30.0, 100.0, 30.0]);
    assert_eq!(u.desvios_rad, vec![FRAC_PI_2, FRAC_PI_2]);
    assert_eq!(u.gancho_inicio, None);
    assert_eq!(u.gancho_fim, None);

    let r = Receita::reta(250.0);
    assert_eq!(r.cotas_cm, vec![250.0]);
    assert!(r.desvios_rad.is_empty());
    assert_eq!(r.gancho_inicio, None);
    assert_eq!(r.gancho_fim, None);

    let g = Gancho {
        desvio_rad: FRAC_PI_2,
        ponta_cm: 7.0,
    };
    let e = Receita::estribo(20.0, 50.0, g);
    assert_eq!(e.cotas_cm, vec![20.0, 50.0, 20.0, 50.0]);
    assert_eq!(e.desvios_rad, vec![FRAC_PI_2, FRAC_PI_2, FRAC_PI_2]);
    assert_eq!(e.gancho_inicio, Some(g));
    assert_eq!(e.gancho_fim, Some(g));
}

#[test]
fn receita_invalida_da_erro_de_definicao() {
    let sem_cotas = Receita {
        cotas_cm: vec![],
        desvios_rad: vec![],
        gancho_inicio: None,
        gancho_fim: None,
    };
    assert_eq!(
        eixo_plano(&sem_cotas, 3.75, 1.25).err(),
        Some(ErroFormato::ReceitaInvalida)
    );

    let dois_lados_sem_canto = Receita {
        cotas_cm: vec![10.0, 20.0],
        desvios_rad: vec![],
        gancho_inicio: None,
        gancho_fim: None,
    };
    assert_eq!(
        eixo_plano(&dois_lados_sem_canto, 3.75, 1.25).err(),
        Some(ErroFormato::ReceitaInvalida)
    );

    let cota_zero = Receita::reta(0.0);
    assert_eq!(
        eixo_plano(&cota_zero, 3.75, 1.25).err(),
        Some(ErroFormato::ReceitaInvalida)
    );

    let cota_nan = Receita::reta(f64::NAN);
    assert_eq!(
        eixo_plano(&cota_nan, 3.75, 1.25).err(),
        Some(ErroFormato::ReceitaInvalida)
    );

    let mut desvio_zero = Receita::l(10.0, 20.0);
    desvio_zero.desvios_rad = vec![0.0];
    assert_eq!(
        eixo_plano(&desvio_zero, 3.75, 1.25).err(),
        Some(ErroFormato::ReceitaInvalida)
    );

    let mut desvio_181 = Receita::l(10.0, 20.0);
    desvio_181.desvios_rad = vec![181.0_f64.to_radians()];
    assert_eq!(
        eixo_plano(&desvio_181, 3.75, 1.25).err(),
        Some(ErroFormato::ReceitaInvalida)
    );

    let mut desvio_nan = Receita::l(10.0, 20.0);
    desvio_nan.desvios_rad = vec![f64::NAN];
    assert_eq!(
        eixo_plano(&desvio_nan, 3.75, 1.25).err(),
        Some(ErroFormato::ReceitaInvalida)
    );

    let gancho_ponta_menos_um = Receita {
        cotas_cm: vec![100.0],
        desvios_rad: vec![],
        gancho_inicio: None,
        gancho_fim: Some(Gancho {
            desvio_rad: FRAC_PI_2,
            ponta_cm: -1.0,
        }),
    };
    assert_eq!(
        eixo_plano(&gancho_ponta_menos_um, 3.75, 1.25).err(),
        Some(ErroFormato::ReceitaInvalida)
    );

    assert_eq!(
        eixo_plano(&Receita::reta(10.0), 0.0, 1.25).err(),
        Some(ErroFormato::ReceitaInvalida)
    );
    assert_eq!(
        eixo_plano(&Receita::reta(10.0), 3.75, 0.0).err(),
        Some(ErroFormato::ReceitaInvalida)
    );
}

#[test]
fn polilinha_conta_pontos_e_recusa_passo_invalido() {
    let d03 = eixo_do("D03");
    assert_eq!(d03.polilinha(10.0_f64.to_radians()).expect("10°").len(), 22);
    assert_eq!(d03.polilinha(90.0_f64.to_radians()).expect("90°").len(), 6);
    assert_eq!(d03.polilinha(0.0).err(), Some(ErroFormato::ReceitaInvalida));
    assert_eq!(
        d03.polilinha(-1.0).err(),
        Some(ErroFormato::ReceitaInvalida)
    );
}

#[test]
fn polilinha_comeca_no_inicio_e_termina_no_fim() {
    for c in DOURADO.iter() {
        if matches!(c.esperado, Esperado::Erro(_)) {
            continue;
        }
        let eixo = rodar(c).expect(c.id);
        let pts = eixo.polilinha(passo_10()).expect(c.id);
        let primeiro_segmento = eixo.segmentos.first().expect(c.id);
        let ultimo_segmento = eixo.segmentos.last().expect(c.id);
        let ini: Ponto2 = match *primeiro_segmento {
            Segmento::Reta { p0, .. } | Segmento::Arco { p0, .. } => p0,
        };
        let fim: Ponto2 = match *ultimo_segmento {
            Segmento::Reta { p1, .. } | Segmento::Arco { p1, .. } => p1,
        };
        let primeiro = pts.first().expect(c.id);
        let ultimo = pts.last().expect(c.id);
        assert!(
            perto(primeiro.x, ini.x, 1e-12) && perto(primeiro.y, ini.y, 1e-12),
            "{}",
            c.id
        );
        assert!(
            perto(ultimo.x, fim.x, 1e-9) && perto(ultimo.y, fim.y, 1e-9),
            "{}",
            c.id
        );
    }
}

#[test]
fn polilinha_3d_leva_o_plano_ao_espaco() {
    let d02 = eixo_do("D02");
    let pts = d02
        .polilinha_3d(
            passo_10(),
            Ponto3::novo(10.0, 20.0, 30.0),
            Vetor3::novo(0.0, 1.0, 0.0),
            Vetor3::novo(0.0, 0.0, 1.0),
            0.01,
        )
        .expect("3D");
    let ultimo = pts.last().expect("último ponto");
    assert!(perto(ultimo.x, 10.0, 1e-9), "x {}", ultimo.x);
    assert!(perto(ultimo.y, 20.0 + 3.37498, 1e-9), "y {}", ultimo.y);
    assert!(perto(ultimo.z, 30.0 + 0.24048, 1e-9), "z {}", ultimo.z);
    assert_eq!(pts.len(), 12);
}

#[test]
fn reto_dentro_da_tolerancia_vira_zero_e_abaixo_dela_e_trecho_curto() {
    // Com r = 3,75 e Ø = 1,25, a dobra come 4,375 cm de cada lado: s = 5e-5 cm vira trecho zero
    // (sem Reta, valendo 0 em retos_cm); s = -5e-5 também é zero; s = -2e-4 é trecho curto.
    let r = 3.75;
    let d = 1.25;
    let acima = eixo_plano(&Receita::l(4.375 + 5e-5, 14.375), r, d).expect("trecho zero");
    assert!(perto(acima.retos_cm[0], 0.0, 1e-12));
    assert_eq!(sequencia(&acima), "AL");
    let abaixo = eixo_plano(&Receita::l(4.375 - 5e-5, 14.375), r, d).expect("dentro da tolerância");
    assert!(perto(abaixo.retos_cm[0], 0.0, 1e-12));
    assert_eq!(
        eixo_plano(&Receita::l(4.375 - 2e-4, 14.375), r, d).err(),
        Some(ErroFormato::TrechoCurto { indice: 0 })
    );
}

#[test]
fn desvio_nas_bordas_da_faixa_de_tolerancia() {
    let r = 3.75;
    let d = 1.25;
    let mut no_limite_inferior = Receita::l(20.0, 20.0);
    no_limite_inferior.desvios_rad = vec![civil_base::tol::ANGULO];
    assert_eq!(
        eixo_plano(&no_limite_inferior, r, d).err(),
        Some(ErroFormato::ReceitaInvalida)
    );
    let mut acima_do_limite_inferior = Receita::l(20.0, 20.0);
    acima_do_limite_inferior.desvios_rad = vec![2.0 * civil_base::tol::ANGULO];
    assert!(eixo_plano(&acima_do_limite_inferior, r, d).is_ok());

    let mut dentro_do_limite_superior = Receita::l(20.0, 20.0);
    dentro_do_limite_superior.desvios_rad = vec![PI + 0.5 * civil_base::tol::ANGULO];
    assert!(eixo_plano(&dentro_do_limite_superior, r, d).is_ok());
    let mut fora_do_limite_superior = Receita::l(20.0, 20.0);
    fora_do_limite_superior.desvios_rad = vec![PI + 2.0 * civil_base::tol::ANGULO];
    assert_eq!(
        eixo_plano(&fora_do_limite_superior, r, d).err(),
        Some(ErroFormato::ReceitaInvalida)
    );
}

#[test]
fn mensagens_de_erro_dizem_o_que_faltou() {
    assert_eq!(
        ErroFormato::ReceitaInvalida.to_string(),
        "receita de formato inválida"
    );
    assert!(
        ErroFormato::TrechoCurto { indice: 3 }
            .to_string()
            .starts_with("trecho 3 do eixo negativo")
    );
    assert!(
        ErroFormato::SemPinoNaNorma
            .to_string()
            .contains("Tabela 9.2")
    );
}

#[test]
fn reta_pequena_gera_um_segmento() {
    let eixo = eixo_plano(&Receita::reta(0.5), 3.75, 1.25).expect("reta");
    assert_eq!(sequencia(&eixo), "L");
    assert!(perto(eixo.retos_cm[0], 0.5, 1e-12));
    assert!(perto(eixo.comprimento_cm, 0.5, 1e-12));
}

#[test]
fn arco_obedece_a_centro_inicio_e_varredura() {
    // Invariante do Arco: centro + raio·(cos a0, sin a0) = p0 e centro + raio·(cos(a0+v), sin(a0+v)) = p1.
    for c in DOURADO.iter() {
        if matches!(c.esperado, Esperado::Erro(_)) {
            continue;
        }
        let eixo = rodar(c).expect(c.id);
        for s in &eixo.segmentos {
            if let Segmento::Arco {
                p0,
                p1,
                centro,
                raio,
                angulo_inicial,
                varredura,
            } = *s
            {
                let a_fim = angulo_inicial + varredura;
                let inicio_esperado = Ponto2::novo(
                    centro.x + raio * angulo_inicial.cos(),
                    centro.y + raio * angulo_inicial.sin(),
                );
                let fim_esperado =
                    Ponto2::novo(centro.x + raio * a_fim.cos(), centro.y + raio * a_fim.sin());
                assert!(
                    perto(p0.x, inicio_esperado.x, 1e-9) && perto(p0.y, inicio_esperado.y, 1e-9),
                    "{}: p0 fora de a0",
                    c.id
                );
                assert!(
                    perto(p1.x, fim_esperado.x, 1e-9) && perto(p1.y, fim_esperado.y, 1e-9),
                    "{}: p1 fora de a0+v",
                    c.id
                );
            }
        }
    }
}

#[test]
fn polilinha_segue_os_arcos_com_cordas_iguais() {
    // Cada arco de varredura v em n partes: as cordas entre pontos consecutivos (contando o p0
    // do arco) valem 2·raio·sen(|v|/(2n)).
    let passo = passo_10();
    for c in DOURADO.iter() {
        if matches!(c.esperado, Esperado::Erro(_)) {
            continue;
        }
        let eixo = rodar(c).expect(c.id);
        let pts = eixo.polilinha(passo).expect(c.id);
        let mut i0 = 0usize;
        for s in &eixo.segmentos {
            match *s {
                Segmento::Reta { .. } => i0 += 1,
                Segmento::Arco {
                    raio, varredura, ..
                } => {
                    let n = ((varredura.abs() / passo - civil_base::tol::ANGULO).ceil()).max(1.0)
                        as usize;
                    let corda = 2.0 * raio * (varredura.abs() / (2.0 * n as f64)).sin();
                    for k in 0..n {
                        let a = pts[i0 + k];
                        let b = pts[i0 + k + 1];
                        assert!(
                            perto(a.distancia(b), corda, 1e-9),
                            "{}: corda {} vs {}",
                            c.id,
                            a.distancia(b),
                            corda
                        );
                    }
                    i0 += n;
                }
            }
        }
        assert_eq!(i0 + 1, pts.len(), "{}: contagem de pontos", c.id);
    }
}

#[test]
fn receita_invalida_r2_ganchos_cotas_e_parametros_fora_da_faixa() {
    let erro = Some(ErroFormato::ReceitaInvalida);
    let gancho = |desvio_rad: f64, ponta_cm: f64| Gancho {
        desvio_rad,
        ponta_cm,
    };

    // Gancho de início com desvio 0.
    let mut inicio_zero = Receita::reta(100.0);
    inicio_zero.gancho_inicio = Some(gancho(0.0, 2.0));
    assert_eq!(eixo_plano(&inicio_zero, 3.75, 1.25).err(), erro);

    // Gancho de fim com desvio NaN e com 190°.
    let mut fim_nan = Receita::reta(100.0);
    fim_nan.gancho_fim = Some(gancho(f64::NAN, 2.0));
    assert_eq!(eixo_plano(&fim_nan, 3.75, 1.25).err(), erro);
    let mut fim_190 = Receita::reta(100.0);
    fim_190.gancho_fim = Some(gancho(190.0_f64.to_radians(), 2.0));
    assert_eq!(eixo_plano(&fim_190, 3.75, 1.25).err(), erro);

    // Ponta NaN e ponta +inf no gancho de fim.
    let mut ponta_nan = Receita::reta(100.0);
    ponta_nan.gancho_fim = Some(gancho(FRAC_PI_2, f64::NAN));
    assert_eq!(eixo_plano(&ponta_nan, 3.75, 1.25).err(), erro);
    let mut ponta_inf = Receita::reta(100.0);
    ponta_inf.gancho_fim = Some(gancho(FRAC_PI_2, f64::INFINITY));
    assert_eq!(eixo_plano(&ponta_inf, 3.75, 1.25).err(), erro);

    // Raio +inf e diâmetro NaN.
    assert_eq!(
        eixo_plano(&Receita::reta(100.0), f64::INFINITY, 1.25).err(),
        erro
    );
    assert_eq!(
        eixo_plano(&Receita::reta(100.0), 3.75, f64::NAN).err(),
        erro
    );

    // Desvio de canto de −181°.
    let mut canto_menos_181 = Receita::l(10.0, 20.0);
    canto_menos_181.desvios_rad = vec![(-181.0_f64).to_radians()];
    assert_eq!(eixo_plano(&canto_menos_181, 3.75, 1.25).err(), erro);

    // Gancho de início com ponta −1 (só o de início).
    let mut inicio_ponta_menos_um = Receita::reta(100.0);
    inicio_ponta_menos_um.gancho_inicio = Some(gancho(FRAC_PI_2, -1.0));
    assert_eq!(eixo_plano(&inicio_ponta_menos_um, 3.75, 1.25).err(), erro);

    // Cota de 0,00005 cm: não passa da tolerância de comprimento (P1).
    assert_eq!(eixo_plano(&Receita::reta(5e-5), 3.75, 1.25).err(), erro);
}

#[test]
fn polilinha_3d_com_eixos_sem_zeros_confere_todos_os_pontos() {
    let d02 = eixo_do("D02");
    let passo = passo_10();
    let origem = Ponto3::novo(1.0, 2.0, 3.0);
    let eixo_x = Vetor3::novo(0.6, 0.0, 0.8);
    let eixo_y = Vetor3::novo(0.0, 1.0, 0.0);
    let plano = d02.polilinha(passo).expect("plano");
    let espaco = d02
        .polilinha_3d(passo, origem, eixo_x, eixo_y, 2.0)
        .expect("3D");
    assert_eq!(espaco.len(), plano.len());
    for (p3, p2) in espaco.iter().zip(plano.iter()) {
        assert!(perto(p3.x, 1.0 + 2.0 * 0.6 * p2.x, 1e-9), "x {}", p3.x);
        assert!(perto(p3.y, 2.0 + 2.0 * p2.y, 1e-9), "y {}", p3.y);
        assert!(perto(p3.z, 3.0 + 2.0 * 0.8 * p2.x, 1e-9), "z {}", p3.z);
    }
    let ultimo = espaco.last().expect("último ponto");
    assert!(perto(ultimo.x, 405.9976, 1e-9), "x {}", ultimo.x);
    assert!(perto(ultimo.y, 50.096, 1e-9), "y {}", ultimo.y);
    assert!(perto(ultimo.z, 542.9968, 1e-9), "z {}", ultimo.z);
}

#[test]
fn polilinha_passos_extremos_e_polilinha_3d_recusa_nao_finitos() {
    let d03 = eixo_do("D03");
    let recusa = Some(ErroFormato::ReceitaInvalida);
    assert_eq!(d03.polilinha(f64::NAN).err(), recusa);
    assert_eq!(d03.polilinha(f64::INFINITY).err(), recusa);
    // Passo de 1e-9 rad: cerca de 1,6e9 partes por arco, acima de MAX_PARTES_ARCO (3600).
    assert_eq!(d03.polilinha(1e-9).err(), recusa);
    // Passos grandes: cada arco fica em 1 parte.
    assert_eq!(d03.polilinha(1000.0).expect("1000 rad").len(), 6);
    assert_eq!(d03.polilinha(1e10).expect("1e10 rad").len(), 6);
    // Arco de π/2 com passo π/7200: exatamente 3600 partes, no limite. Pontos: 1 + 3 retas + 2·3600.
    assert_eq!(d03.polilinha(PI / 7200.0).expect("limite").len(), 7204);
    // Passo (π/2)/3601: 3601 partes, uma acima do limite.
    assert_eq!(d03.polilinha(FRAC_PI_2 / 3601.0).err(), recusa);

    let origem = Ponto3::novo(0.0, 0.0, 0.0);
    let x = Vetor3::novo(1.0, 0.0, 0.0);
    let y = Vetor3::novo(0.0, 1.0, 0.0);
    assert_eq!(
        d03.polilinha_3d(passo_10(), Ponto3::novo(f64::NAN, 0.0, 0.0), x, y, 1.0)
            .err(),
        recusa
    );
    assert_eq!(
        d03.polilinha_3d(
            passo_10(),
            origem,
            Vetor3::novo(f64::INFINITY, 0.0, 0.0),
            y,
            1.0
        )
        .err(),
        recusa
    );
    assert_eq!(
        d03.polilinha_3d(passo_10(), origem, x, Vetor3::novo(0.0, f64::NAN, 0.0), 1.0)
            .err(),
        recusa
    );
    assert_eq!(
        d03.polilinha_3d(passo_10(), origem, x, y, f64::NAN).err(),
        recusa
    );
}

#[test]
fn polilinha_3d_recusa_nao_finito_em_cada_um_dos_10_componentes() {
    let d02 = eixo_do("D02");
    let recusa = Some(ErroFormato::ReceitaInvalida);
    let base: [f64; 10] = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0];
    for valor in [f64::NAN, f64::INFINITY] {
        for k in 0..base.len() {
            let mut t = base;
            if let Some(c) = t.get_mut(k) {
                *c = valor;
            }
            let [ox, oy, oz, xx, xy, xz, yx, yy, yz, esc] = t;
            let r = d02.polilinha_3d(
                passo_10(),
                Ponto3::novo(ox, oy, oz),
                Vetor3::novo(xx, xy, xz),
                Vetor3::novo(yx, yy, yz),
                esc,
            );
            assert_eq!(r.err(), recusa, "componente {k} com {valor}");
        }
    }
}

#[test]
fn cota_na_borda_da_tolerancia_recusa_so_no_limite() {
    let recusa = Some(ErroFormato::ReceitaInvalida);
    assert_eq!(
        eixo_plano(&Receita::reta(tol::COMPRIMENTO), 3.0, 1.0).err(),
        recusa
    );
    let eixo = eixo_plano(&Receita::reta(2.0 * tol::COMPRIMENTO), 3.0, 1.0).expect("2 tol");
    assert_eq!(eixo.segmentos.len(), 1);
    assert!(matches!(
        eixo.segmentos.first(),
        Some(Segmento::Reta { .. })
    ));
}

#[test]
fn polilinha_de_reta_recusa_passo_zero_ou_negativo_e_aceita_passo_minusculo() {
    let d01 = eixo_do("D01");
    let recusa = Some(ErroFormato::ReceitaInvalida);
    assert_eq!(d01.polilinha(0.0).err(), recusa);
    assert_eq!(d01.polilinha(-0.0).err(), recusa);
    assert_eq!(d01.polilinha(-1.0).err(), recusa);
    // Reta não tem arco: o limite de partes não se aplica, e o passo pequeno dá só as 2 pontas.
    assert_eq!(d01.polilinha(1e-9).expect("reta").len(), 2);
}

#[test]
fn polilinha_3d_recusa_escala_nao_positiva_e_eixo_nulo_mas_aceita_paralelos() {
    let d02 = eixo_do("D02");
    let recusa = Some(ErroFormato::ReceitaInvalida);
    let origem = Ponto3::novo(0.0, 0.0, 0.0);
    let x = Vetor3::novo(1.0, 0.0, 0.0);
    let y = Vetor3::novo(0.0, 1.0, 0.0);
    let nulo = Vetor3::novo(0.0, 0.0, 0.0);
    assert_eq!(
        d02.polilinha_3d(passo_10(), origem, x, y, 0.0).err(),
        recusa
    );
    assert_eq!(
        d02.polilinha_3d(passo_10(), origem, x, y, -1.0).err(),
        recusa
    );
    assert_eq!(
        d02.polilinha_3d(passo_10(), origem, nulo, y, 1.0).err(),
        recusa
    );
    assert_eq!(
        d02.polilinha_3d(passo_10(), origem, x, nulo, 1.0).err(),
        recusa
    );
    // Eixos paralelos são aceitos: quem chama responde pela geometria.
    assert!(d02.polilinha_3d(passo_10(), origem, x, x, 1.0).is_ok());
}

#[test]
fn polilinha_3d_limite_do_comprimento_do_eixo_e_escala_minuscula() {
    let d02 = eixo_do("D02");
    let recusa = Some(ErroFormato::ReceitaInvalida);
    let origem = Ponto3::novo(0.0, 0.0, 0.0);
    let x = Vetor3::novo(1.0, 0.0, 0.0);
    let y = Vetor3::novo(0.0, 1.0, 0.0);
    // Eixo com comprimento exatamente igual a tol::COMPRIMENTO é recusado; o dobro passa.
    let x_limite = Vetor3::novo(tol::COMPRIMENTO, 0.0, 0.0);
    let x_dobro = Vetor3::novo(2.0 * tol::COMPRIMENTO, 0.0, 0.0);
    let y_limite = Vetor3::novo(0.0, tol::COMPRIMENTO, 0.0);
    let y_dobro = Vetor3::novo(0.0, 2.0 * tol::COMPRIMENTO, 0.0);
    assert_eq!(
        d02.polilinha_3d(passo_10(), origem, x_limite, y, 1.0).err(),
        recusa
    );
    assert!(
        d02.polilinha_3d(passo_10(), origem, x_dobro, y, 1.0)
            .is_ok()
    );
    assert_eq!(
        d02.polilinha_3d(passo_10(), origem, x, y_limite, 1.0).err(),
        recusa
    );
    assert!(
        d02.polilinha_3d(passo_10(), origem, x, y_dobro, 1.0)
            .is_ok()
    );
    // Escala minúscula, mas positiva, é aceita.
    assert!(d02.polilinha_3d(passo_10(), origem, x, y, 0.00001).is_ok());
}

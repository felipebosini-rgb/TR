//! Testes sugeridos pela revisao da Parte 6A: matam os mutantes que a entrega deixa vivos.
#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unwrap_used
)]
use aco_lista::formato::UsoDobra;
use aco_lista::peca::*;
use aco_lista::{Aco, Bitola};

fn pr(a: f64, b: f64, c: f64) -> Prisma {
    Prisma {
        largura_cm: a,
        altura_cm: b,
        comprimento_cm: c,
    }
}
fn id() -> PoseDoPrisma {
    PoseDoPrisma {
        origem_m: [0.0; 3],
        a: [1.0, 0.0, 0.0],
        b: [0.0, 1.0, 0.0],
    }
}
fn fil(b: Bitola, n: u32) -> Option<FileiraLongitudinal> {
    Some(FileiraLongitudinal {
        bitola: b,
        n,
        perna_cm: None,
    })
}
fn z(c: f64, s: f64) -> Option<ZonaDeEstribo> {
    Some(ZonaDeEstribo {
        comprimento_cm: c,
        espacamento_cm: s,
    })
}
fn pd(b: Bitola, s: f64) -> PedidoPrisma {
    PedidoPrisma {
        aco: Aco::CA50,
        cobrimento_cm: 3.0,
        estribos: PedidoEstribos {
            aco: Aco::CA50,
            bitola: b,
            espacamento_cm: s,
            zona_inicio: None,
            zona_fim: None,
        },
        inferior: None,
        superior: None,
        pele: None,
        espera_cm: 0.0,
    }
}
fn est(v: &[ConjuntoDaPeca]) -> Vec<f64> {
    let mut o = Vec::new();
    for c in v {
        if c.novo.uso == UsoDobra::Estribo {
            for k in 0..c.novo.distribuicao.n {
                o.push(c.novo.origem_m[2] * 100.0 + f64::from(k) * c.novo.distribuicao.passo_cm);
            }
        }
    }
    o
}

#[test]
fn aco_uso_e_cobrimento_de_cada_conjunto() {
    for (al, ae) in [(Aco::CA50, Aco::CA60), (Aco::CA60, Aco::CA50)] {
        let mut p = pd(Bitola::D5, 15.0);
        p.aco = al;
        p.estribos.aco = ae;
        p.cobrimento_cm = 2.5;
        p.inferior = fil(Bitola::D10, 2);
        p.superior = fil(Bitola::D10, 2);
        p.pele = Some(PedidoPele {
            bitola: Bitola::D8,
            n_por_lado: 1,
        });
        for c in armar_prisma(&pr(20.0, 50.0, 300.0), &p, &id()).expect("ok") {
            let e = c.papel == PapelNaPeca::EstriboMeio;
            assert_eq!(c.novo.aco, if e { ae } else { al }, "{:?}", c.papel);
            assert_eq!(
                c.novo.uso,
                if e {
                    UsoDobra::Estribo
                } else {
                    UsoDobra::Barra
                },
                "{:?}",
                c.papel
            );
            assert!((c.novo.cobrimento_cm - 2.5).abs() < 1e-12, "{:?}", c.papel);
        }
    }
}
#[test]
fn zona_do_fim_igual_a_d_sem_zona_do_inicio_tem_o_primeiro_estribo() {
    let mut p = pd(Bitola::D6_3, 15.0);
    p.estribos.zona_fim = z(100.0, 10.0);
    let v = est(&armar_prisma(&pr(20.0, 40.0, 106.63), &p, &id()).expect("ok"));
    assert_eq!(v.len(), 11);
    assert!((v[0] - 3.315).abs() < 1e-9 && (v[10] - 103.315).abs() < 1e-9);
}
#[test]
fn juncao_com_ruido_de_ponto_flutuante_nao_repete_estribo() {
    // D nao e soma exata em binario: varre comprimentos e zonas D/3 + 2D/3
    for k in 0..400 {
        let comp = 80.0 + 0.37 * f64::from(k);
        let d = comp - 6.0 - 0.63;
        let zi = d / 3.0;
        let mut p = pd(Bitola::D6_3, 15.0);
        p.estribos.zona_inicio = z(zi, 10.0);
        p.estribos.zona_fim = z(d - zi, 10.0);
        let v = est(&armar_prisma(&pr(20.0, 40.0, comp), &p, &id()).expect("ok"));
        for w in v.windows(2) {
            assert!(w[1] - w[0] > 1.0, "comp {comp}: {} e {}", w[0], w[1]);
        }
    }
}
#[test]
fn vao_exato_nao_ganha_estribo_por_arredondamento() {
    for k in 1..60 {
        let s = 12.3;
        let comp = 6.63 + s * f64::from(k);
        assert_eq!(
            est(&armar_prisma(&pr(20.0, 40.0, comp), &pd(Bitola::D6_3, s), &id()).expect("ok"))
                .len(),
            k as usize + 1
        );
    }
}
#[test]
fn toque_exato_das_fileiras_cabe_e_teto_exato_passa() {
    // b - 2(c + dt) = 8 = 4 + 4
    let mut p = pd(Bitola::D5, 15.0);
    p.inferior = fil(Bitola::D40, 1);
    p.superior = fil(Bitola::D40, 1);
    assert!(armar_prisma(&pr(30.0, 15.0, 300.0), &p, &id()).is_ok());
    assert_eq!(
        armar_prisma(&pr(30.0, 14.99, 300.0), &p, &id()),
        Err(ErroPeca::NaoCabe)
    );
    let s = 5000.0;
    let v = armar_prisma(
        &pr(20.0, 40.0, 6.63 + s * 9999.0),
        &pd(Bitola::D6_3, s),
        &id(),
    )
    .expect("10000 cabem");
    assert_eq!(v[0].novo.distribuicao.n, 10_000);
}
#[test]
fn pele_mais_grossa_que_as_fileiras_exige_um_diametro_entre_ela_mesma() {
    // vao entre fileiras: 30-7-0,8 = 22,2; pele O20 x 13 -> passo 1,586 > (2+0,8)/2 = 1,4 mas < 2
    let mut p = pd(Bitola::D5, 15.0);
    p.inferior = fil(Bitola::D8, 2);
    p.superior = fil(Bitola::D8, 2);
    p.pele = Some(PedidoPele {
        bitola: Bitola::D20,
        n_por_lado: 13,
    });
    assert_eq!(
        armar_prisma(&pr(30.0, 30.0, 300.0), &p, &id()),
        Err(ErroPeca::NaoCabe)
    );
}
#[test]
fn estribo_baixo_recusa_pelo_gancho_na_altura() {
    // eixo da ponta do gancho em y = r + r·cos45 + ponta·sen45 (r = 1, ponta = 5) = 5,2426 <= be - dt
    let com = |b: f64| armar_prisma(&pr(60.0, b, 300.0), &pd(Bitola::D5, 15.0), &id()).err();
    assert_eq!(com(11.74), Some(ErroPeca::EstriboPequeno));
    assert_eq!(com(11.75), None);
}
#[test]
fn numeros_invalidos_que_faltavam() {
    let p = pd(Bitola::D6_3, 15.0);
    for b in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(
            armar_prisma(&pr(20.0, b, 300.0), &p, &id()),
            Err(ErroPeca::ValorInvalido)
        );
    }
    for e in [f64::NAN, f64::INFINITY] {
        assert_eq!(
            armar_prisma(
                &pr(20.0, 40.0, 300.0),
                &PedidoPrisma { espera_cm: e, ..p },
                &id()
            ),
            Err(ErroPeca::ValorInvalido)
        );
    }
    assert_eq!(
        armar_prisma(
            &pr(20.0, 40.0, 300.0),
            &p,
            &PoseDoPrisma {
                b: [0.0, 2.0, 0.0],
                ..id()
            }
        ),
        Err(ErroPeca::ValorInvalido)
    );
}

/// Testes da 2ª revisão (rodada 3): matam os mutantes R01 a R26 que a rodada 2 deixou vivos.
/// Helpers próprios, com assinaturas diferentes das do topo deste arquivo.
mod rodada2 {
    use aco_lista::formato::UsoDobra;
    use aco_lista::peca::*;
    use aco_lista::{Aco, Bitola};

    fn pr(a: f64, b: f64, c: f64) -> Prisma {
        Prisma {
            largura_cm: a,
            altura_cm: b,
            comprimento_cm: c,
        }
    }
    fn id() -> PoseDoPrisma {
        PoseDoPrisma {
            origem_m: [0.0; 3],
            a: [1.0, 0.0, 0.0],
            b: [0.0, 1.0, 0.0],
        }
    }
    fn fil(b: Bitola, n: u32, perna: Option<f64>) -> Option<FileiraLongitudinal> {
        Some(FileiraLongitudinal {
            bitola: b,
            n,
            perna_cm: perna,
        })
    }
    fn z(c: f64, s: f64) -> Option<ZonaDeEstribo> {
        Some(ZonaDeEstribo {
            comprimento_cm: c,
            espacamento_cm: s,
        })
    }
    /// Cobrimento 3, estribo Ø6,3 a cada `s`, CA-50.
    fn pd(s: f64) -> PedidoPrisma {
        PedidoPrisma {
            aco: Aco::CA50,
            cobrimento_cm: 3.0,
            estribos: PedidoEstribos {
                aco: Aco::CA50,
                bitola: Bitola::D6_3,
                espacamento_cm: s,
                zona_inicio: None,
                zona_fim: None,
            },
            inferior: None,
            superior: None,
            pele: None,
            espera_cm: 0.0,
        }
    }
    fn est(v: &[ConjuntoDaPeca]) -> Vec<f64> {
        let mut o = Vec::new();
        for c in v.iter().filter(|c| c.novo.uso == UsoDobra::Estribo) {
            for k in 0..c.novo.distribuicao.n {
                o.push(c.novo.origem_m[2] * 100.0 + f64::from(k) * c.novo.distribuicao.passo_cm);
            }
        }
        o
    }
    fn inicio_l(v: &[ConjuntoDaPeca], papel: PapelNaPeca) -> f64 {
        v.iter()
            .find(|c| c.papel == papel)
            .expect("papel")
            .novo
            .origem_m[2]
            * 100.0
    }

    /// R01 e R02: o recuo usa o aço das BARRAS (CA-60: r = 3,5Ø; CA-50: 3Ø), não o CA-50 fixo nem o do estribo.
    #[test]
    fn recuo_usa_o_aco_das_barras() {
        for (barras, estribo, esperado) in
            [(Aco::CA60, Aco::CA50, 7.5), (Aco::CA50, Aco::CA60, 7.0)]
        {
            let mut p = pd(15.0);
            p.aco = barras;
            p.estribos.aco = estribo;
            p.inferior = fil(Bitola::D10, 2, Some(20.0));
            p.superior = fil(Bitola::D8, 2, None);
            p.pele = Some(PedidoPele {
                bitola: Bitola::D8,
                n_por_lado: 1,
            });
            let v = armar_prisma(&pr(20.0, 50.0, 300.0), &p, &id()).expect("cabe");
            assert!((inicio_l(&v, PapelNaPeca::Superior) - esperado).abs() < 1e-9);
            assert!((inicio_l(&v, PapelNaPeca::PeleAMenos) - esperado).abs() < 1e-9);
        }
    }

    /// R10 e R11: com a inferior RETA vale só b − 2c − 2Øt (42,74); com as duas em U o limite 41,14 é aceito no fio.
    #[test]
    fn limites_da_perna_da_superior_no_fio() {
        let mut p = pd(15.0);
        p.superior = fil(Bitola::D10, 2, Some(42.7));
        p.inferior = fil(Bitola::D16, 2, None);
        assert!(armar_prisma(&pr(20.0, 50.0, 300.0), &p, &id()).is_ok());
        p.inferior = fil(Bitola::D16, 2, Some(30.0));
        assert_eq!(
            armar_prisma(&pr(20.0, 50.0, 300.0), &p, &id()),
            Err(ErroPeca::PernaMaiorQueASecao)
        );
        p.superior = fil(Bitola::D10, 2, Some(41.14));
        assert!(armar_prisma(&pr(20.0, 50.0, 300.0), &p, &id()).is_ok());
    }

    /// M19: uma zona só, igual a `D` calculado pelo chamador (com ruído dentro da folga), não é recusada.
    #[test]
    fn zona_unica_igual_a_d_com_ruido_cabe() {
        for k in 0..400 {
            let comp = 80.0 + 0.37 * f64::from(k);
            let d = comp - 6.63 - 5e-10; // ruído dentro da folga de 1e-9
            for fim in [false, true] {
                let mut p = pd(15.0);
                if fim {
                    p.estribos.zona_fim = z(d, 10.0);
                } else {
                    p.estribos.zona_inicio = z(d, 10.0);
                }
                let v = est(&armar_prisma(&pr(20.0, 40.0, comp), &p, &id()).expect("cabe"));
                assert!(
                    (v[0] - 3.315).abs() < 1e-6 && (v[v.len() - 1] - (comp - 3.315)).abs() < 1e-6
                );
            }
        }
    }

    /// R15 e R19: uma zona só com sobra menor que Ø do estribo é `NaoCabe` (a junção é só das duas zonas).
    #[test]
    fn zona_unica_com_sobra_menor_que_o_diametro_nao_cabe() {
        for fim in [false, true] {
            let mut p = pd(15.0);
            if fim {
                p.estribos.zona_fim = z(100.0, 10.0);
            } else {
                p.estribos.zona_inicio = z(100.0, 10.0);
            }
            assert_eq!(
                armar_prisma(&pr(20.0, 40.0, 107.0), &p, &id()),
                Err(ErroPeca::NaoCabe)
            );
        }
    }

    /// R17: passo de exatamente um diâmetro é aceito.
    #[test]
    fn passo_de_exatamente_um_diametro_cabe() {
        for k in 2..60 {
            let comp = 6.63 + 0.63 * f64::from(k);
            assert_eq!(
                est(&armar_prisma(&pr(20.0, 40.0, comp), &pd(0.63), &id()).expect("cabe")).len(),
                k as usize + 1
            );
        }
    }

    /// R24: com as duas em U, a perna da superior é recusada antes de a fileira inferior ser conferida.
    #[test]
    fn perna_da_superior_vem_antes_da_fileira_inferior() {
        let mut p = pd(15.0);
        p.inferior = fil(Bitola::D20, 12, Some(30.0));
        p.superior = fil(Bitola::D10, 2, Some(42.0));
        assert_eq!(
            armar_prisma(&pr(20.0, 50.0, 300.0), &p, &id()),
            Err(ErroPeca::PernaMaiorQueASecao)
        );
    }

    /// R22 e R25: teto na fileira; corpo pouco negativo é `NaoCabe`, não erro do motor de formatos.
    #[test]
    fn teto_na_fileira_e_corpo_pouco_negativo() {
        let mut p = pd(15.0);
        p.inferior = fil(Bitola::D10, 10_001, None);
        assert_eq!(
            armar_prisma(&pr(20_000.0, 50.0, 300.0), &p, &id()),
            Err(ErroPeca::MuitasBarras)
        );
        let mut p = pd(15.0);
        p.inferior = fil(Bitola::D10, 2, None);
        p.superior = fil(Bitola::D10, 2, Some(20.0));
        // recuo 4 de cada lado: 13,95 − 6 − 8 = −0,05
        assert_eq!(
            armar_prisma(&pr(20.0, 50.0, 13.95), &p, &id()),
            Err(ErroPeca::NaoCabe)
        );
    }

    /// R26: `D = 6,5 − 6 − 0,63 < 0`: a peça não comporta nem um estribo com o cobrimento.
    #[test]
    fn peca_que_nao_comporta_um_estribo_nao_cabe() {
        assert_eq!(
            armar_prisma(&pr(20.0, 40.0, 6.5), &pd(15.0), &id()),
            Err(ErroPeca::NaoCabe)
        );
    }
}

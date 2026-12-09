//! Escrita de LandXML (`escrever`): ida e volta pelo leitor, solda de vértices, contas do eixo,
//! bordas (escape, ausências, -0.0) e carimbo de data e hora.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

mod comum;

use civil_alinhamento::{EixoPlanta, ElementoPlanta, PerfilProjeto};
use civil_base::{Estaca, Origem, Ponto2, Ponto3};
use civil_landxml::{
    AlinhamentoExportado, Carimbo, Exportacao, PerfilExportado, SuperficieExportada, escrever, ler,
};
use civil_superficie::{Superficie, Tin};
use comum::{NS_12, minimo};

fn origem(e: f64, n: f64) -> Origem {
    Origem::nova(Ponto2::novo(e, n)).unwrap()
}

fn carimbo_zero() -> Carimbo {
    Carimbo::de_segundos_unix(0)
}

/// Dois pontos de planta com a tolerância de 1e-8 m pedida para a ida e volta.
fn perto(p: Ponto2, q: Ponto2) -> bool {
    (p.x - q.x).abs() <= 1e-8 && (p.y - q.y).abs() <= 1e-8
}

fn mesmo_elemento(a: ElementoPlanta, b: ElementoPlanta) -> bool {
    match (a, b) {
        (ElementoPlanta::Reta { a: a1, b: b1 }, ElementoPlanta::Reta { a: a2, b: b2 }) => {
            perto(a1, a2) && perto(b1, b2)
        }
        (
            ElementoPlanta::Arco {
                inicio: i1,
                centro: c1,
                fim: f1,
                horario: h1,
            },
            ElementoPlanta::Arco {
                inicio: i2,
                centro: c2,
                fim: f2,
                horario: h2,
            },
        ) => perto(i1, i2) && perto(c1, c2) && perto(f1, f2) && h1 == h2,
        _ => false,
    }
}

fn pivs_iguais(a: &PerfilProjeto, b: &PerfilProjeto) -> bool {
    let (pa, pb) = (a.pivs(), b.pivs());
    pa.len() == pb.len()
        && pa.iter().zip(pb).all(|(x, y)| {
            x.estaca.0.to_bits() == y.estaca.0.to_bits()
                && x.cota.to_bits() == y.cota.to_bits()
                && x.curva.map(f64::to_bits) == y.curva.map(f64::to_bits)
        })
}

#[test]
fn e1_ida_e_volta_pelo_leitor() {
    let a = ler(&minimo(NS_12, 7_000_000.0, 500_000.0), None).unwrap();
    let perfil_cw = &a.alinhamentos[0].perfis[0];
    let exp = Exportacao {
        origem: a.origem,
        projeto: "TESTE",
        carimbo: carimbo_zero(),
        superficies: vec![SuperficieExportada {
            nome: "TOPO",
            tin: &a.superficies[0].tin,
        }],
        alinhamentos: vec![
            AlinhamentoExportado {
                nome: "Eixo CW",
                eixo: &a.alinhamentos[0].eixo,
                perfil: Some(PerfilExportado {
                    nome: &perfil_cw.nome,
                    perfil: &perfil_cw.perfil,
                }),
            },
            AlinhamentoExportado {
                nome: "Eixo CCW",
                eixo: &a.alinhamentos[1].eixo,
                perfil: None,
            },
        ],
    };
    let texto = escrever(&exp).unwrap();
    let b = ler(&texto, Some(a.origem)).unwrap();

    // Nomes e contagens
    assert_eq!(b.superficies.len(), 1);
    assert_eq!(b.superficies[0].nome, "TOPO");
    assert_eq!(b.alinhamentos.len(), 2);
    assert_eq!(b.alinhamentos[0].nome, "Eixo CW");
    assert_eq!(b.alinhamentos[1].nome, "Eixo CCW");

    // Triângulos: mesmo número, mesma ordem, vértices a até 1e-8 m; a face invisível não volta
    let ta: Vec<[Ponto3; 3]> = a.superficies[0].tin.triangulos().collect();
    let tb: Vec<[Ponto3; 3]> = b.superficies[0].tin.triangulos().collect();
    assert_eq!(ta.len(), 2);
    assert_eq!(tb.len(), 2);
    for (x, y) in ta.iter().zip(&tb) {
        for (p, q) in x.iter().zip(y) {
            assert!(perto(p.xy(), q.xy()), "vértice {p:?} difere de {q:?}");
            assert!((p.z - q.z).abs() <= 1e-8, "cota {p:?} difere de {q:?}");
        }
    }

    // Perfil: só o "Eixo CW" tem, e é o "Greide"
    assert_eq!(b.alinhamentos[0].perfis.len(), 1);
    assert_eq!(b.alinhamentos[0].perfis[0].nome, "Greide");
    assert!(b.alinhamentos[1].perfis.is_empty());

    // Eixo: mesmos elementos e mesmas estacas do eixo
    for (ea, eb) in [(0usize, 0usize), (1, 1)] {
        let (xa, xb) = (&a.alinhamentos[ea].eixo, &b.alinhamentos[eb].eixo);
        assert_eq!(xa.elementos().len(), xb.elementos().len());
        for (ela, elb) in xa.elementos().iter().zip(xb.elementos()) {
            assert!(
                mesmo_elemento(ela.elemento(), elb.elemento()),
                "elemento {ela:?} difere de {elb:?}"
            );
        }
        assert!((xa.estaca_inicial().0 - xb.estaca_inicial().0).abs() <= 1e-9);
        assert!((xa.estaca_final().0 - xb.estaca_final().0).abs() <= 1e-9);
    }

    // PIVs: iguais por bits (estaca, cota, curva)
    let pa = &a.alinhamentos[0].perfis[0].perfil;
    let pb = &b.alinhamentos[0].perfis[0].perfil;
    assert!(pivs_iguais(pa, pb));
}

#[test]
fn e2_solda_de_vertices_repetidos() {
    let pontos = [
        Ponto3::novo(0.0, 0.0, 1.0),
        Ponto3::novo(10.0, 0.0, 2.0),
        Ponto3::novo(10.0, 10.0, 3.0),
        Ponto3::novo(0.0, 0.0, 1.0),
        Ponto3::novo(10.0, 10.0, 3.0),
        Ponto3::novo(0.0, 10.0, 4.0),
    ];
    let (tin, _) = Tin::de_triangulos(origem(0.0, 0.0), &pontos, &[[0, 1, 2], [3, 4, 5]]).unwrap();
    let texto = escrever(&Exportacao {
        origem: origem(0.0, 0.0),
        projeto: "SOLDA",
        carimbo: carimbo_zero(),
        superficies: vec![SuperficieExportada {
            nome: "S",
            tin: &tin,
        }],
        alinhamentos: vec![],
    })
    .unwrap();
    assert_eq!(texto.matches("<P ").count(), 4, "{texto}");
    assert_eq!(texto.matches("<F>").count(), 2, "{texto}");
    for id in 1..=4 {
        assert_eq!(texto.matches(&format!("<P id=\"{id}\">")).count(), 1);
    }
    assert!(texto.contains("elevMin=\"1\"") && texto.contains("elevMax=\"4\""));
    assert!(texto.contains("<F>1 2 3</F>") && texto.contains("<F>1 3 4</F>"));
}

/// Eixo de um único elemento, a partir da estaca 0.
fn eixo_de(el: ElementoPlanta) -> EixoPlanta {
    EixoPlanta::novo(Estaca(0.0), vec![el]).unwrap().0
}

fn alinhamento_com_nome<'a, 'i>(
    doc: &'a roxmltree::Document<'i>,
    nome: &str,
) -> roxmltree::Node<'a, 'i> {
    doc.descendants()
        .find(|n| n.has_tag_name("Alignment") && n.attribute("name") == Some(nome))
        .unwrap()
}

fn texto_do_no<'a>(n: roxmltree::Node<'a, '_>) -> &'a str {
    n.text().unwrap_or("")
}

#[test]
fn e3_contas_de_dir_length_e_radius() {
    let reta_a = eixo_de(ElementoPlanta::Reta {
        a: Ponto2::novo(0.0, 0.0),
        b: Ponto2::novo(10.0, 10.0),
    });
    let reta_b = eixo_de(ElementoPlanta::Reta {
        a: Ponto2::novo(0.0, 0.0),
        b: Ponto2::novo(0.0, -5.0),
    });
    let arco_c = eixo_de(ElementoPlanta::Arco {
        inicio: Ponto2::novo(0.0, 0.0),
        centro: Ponto2::novo(0.0, -50.0),
        fim: Ponto2::novo(50.0, -50.0),
        horario: true,
    });
    let o = origem(0.0, 0.0);
    let texto = escrever(&Exportacao {
        origem: o,
        projeto: "CONTAS",
        carimbo: carimbo_zero(),
        superficies: vec![],
        alinhamentos: vec![
            AlinhamentoExportado {
                nome: "a",
                eixo: &reta_a,
                perfil: None,
            },
            AlinhamentoExportado {
                nome: "b",
                eixo: &reta_b,
                perfil: None,
            },
            AlinhamentoExportado {
                nome: "c",
                eixo: &arco_c,
                perfil: None,
            },
        ],
    })
    .unwrap();

    let doc = roxmltree::Document::parse(&texto).unwrap();

    // a: reta a 45 graus
    let a = alinhamento_com_nome(&doc, "a");
    let linha = a.descendants().find(|n| n.has_tag_name("Line")).unwrap();
    assert_eq!(linha.attribute("dir"), Some("45"), "{texto}");
    assert_eq!(linha.attribute("length"), Some("14.142135623730951"));
    assert_eq!(a.attribute("length"), Some("14.142135623730951"));
    assert_eq!(a.attribute("staStart"), Some("0"));

    // b: reta para o sul, dir 270 e fim em -5 0 (norte -5, leste 0)
    let b = alinhamento_com_nome(&doc, "b");
    let linha = b.descendants().find(|n| n.has_tag_name("Line")).unwrap();
    assert_eq!(linha.attribute("dir"), Some("270"), "{texto}");
    let fim = linha.children().find(|n| n.has_tag_name("End")).unwrap();
    assert_eq!(texto_do_no(fim), "-5 0");

    // c: arco horário, raio 50, comprimento de um quarto de círculo
    let c = alinhamento_com_nome(&doc, "c");
    let curva = c.descendants().find(|n| n.has_tag_name("Curve")).unwrap();
    assert_eq!(curva.attribute("rot"), Some("cw"));
    assert_eq!(curva.attribute("radius"), Some("50"), "{texto}");
    assert_eq!(
        curva.attribute("length"),
        Some("78.53981633974483"),
        "{texto}"
    );
    let centro = curva.children().find(|n| n.has_tag_name("Center")).unwrap();
    assert_eq!(texto_do_no(centro), "-50 0");
    let fim = curva.children().find(|n| n.has_tag_name("End")).unwrap();
    assert_eq!(texto_do_no(fim), "-50 50");

    // releitura: sem superfície, com origem informada
    let lido = ler(&texto, Some(o)).unwrap();
    assert_eq!(lido.alinhamentos.len(), 3);
    assert!(matches!(
        lido.alinhamentos[2].eixo.elementos()[0].elemento(),
        ElementoPlanta::Arco { horario: true, .. }
    ));
}

#[test]
fn e4_bordas_escape_ausencias_e_menos_zero() {
    let reta = eixo_de(ElementoPlanta::Reta {
        a: Ponto2::novo(0.0, 0.0),
        b: Ponto2::novo(10.0, 0.0),
    });
    let o = origem(0.0, 0.0);
    let nome = "a & <b> \"c\" 'd'";
    let texto = escrever(&Exportacao {
        origem: o,
        projeto: "BORDAS",
        carimbo: carimbo_zero(),
        superficies: vec![],
        alinhamentos: vec![AlinhamentoExportado {
            nome,
            eixo: &reta,
            perfil: None,
        }],
    })
    .unwrap();
    assert!(
        texto.contains("name=\"a &amp; &lt;b&gt; &quot;c&quot; &apos;d&apos;\""),
        "{texto}"
    );
    let lido = ler(&texto, Some(o)).unwrap();
    assert_eq!(lido.alinhamentos[0].nome, nome);

    // sem superfície: sem <Surfaces; sem perfil: sem <Profile
    assert!(!texto.contains("<Surfaces"));
    assert!(!texto.contains("<Profile"));
    assert!(texto.contains("<Alignments name=\"\">"));

    // -0.0 sai como 0: origem e ponto de -0.0 somam -0.0 e a linha de início é "0 0"
    let reta_menos_zero = eixo_de(ElementoPlanta::Reta {
        a: Ponto2::novo(-0.0, -0.0),
        b: Ponto2::novo(10.0, 0.0),
    });
    let o_menos_zero = Origem::nova(Ponto2::novo(-0.0, -0.0)).unwrap();
    let texto = escrever(&Exportacao {
        origem: o_menos_zero,
        projeto: "MENOS\tZERO",
        carimbo: carimbo_zero(),
        superficies: vec![],
        alinhamentos: vec![AlinhamentoExportado {
            nome: "z",
            eixo: &reta_menos_zero,
            perfil: None,
        }],
    })
    .unwrap();
    assert!(texto.contains("<Start>0 0</Start>"), "{texto}");
    // (a data 1970-01-01 tem «-0» no meio; o que não pode aparecer é zero negativo como número)
    assert!(!texto.contains(">-0") && !texto.contains(" -0"), "{texto}");
    // nome de projeto com controle vira espaço
    assert!(texto.contains("<Project name=\"MENOS ZERO\"/>"));
}

#[test]
fn e4_perfil_com_curva_sai_como_paracurve() {
    use civil_alinhamento::Piv;
    let reta = eixo_de(ElementoPlanta::Reta {
        a: Ponto2::novo(0.0, 0.0),
        b: Ponto2::novo(100.0, 0.0),
    });
    let perfil = PerfilProjeto::novo(vec![
        Piv {
            estaca: Estaca(0.0),
            cota: 100.0,
            curva: None,
        },
        Piv {
            estaca: Estaca(50.0),
            cota: 104.0,
            curva: Some(20.0),
        },
        Piv {
            estaca: Estaca(100.0),
            cota: 98.0,
            curva: None,
        },
    ])
    .unwrap();
    let o = origem(0.0, 0.0);
    let texto = escrever(&Exportacao {
        origem: o,
        projeto: "P",
        carimbo: carimbo_zero(),
        superficies: vec![],
        alinhamentos: vec![AlinhamentoExportado {
            nome: "E",
            eixo: &reta,
            perfil: Some(PerfilExportado {
                nome: "G",
                perfil: &perfil,
            }),
        }],
    })
    .unwrap();
    assert!(
        texto.contains("<ParaCurve length=\"20\">50 104</ParaCurve>"),
        "{texto}"
    );
    assert_eq!(texto.matches("<PVI>").count(), 2);
    let lido = ler(&texto, Some(o)).unwrap();
    assert!(pivs_iguais(&lido.alinhamentos[0].perfis[0].perfil, &perfil));
}

#[test]
fn carimbo_de_segundos_unix() {
    let casos = [
        (0_u64, "1970-01-01", "00:00:00"),
        (951_782_400, "2000-02-29", "00:00:00"),
        (1_781_023_013, "2026-06-09", "16:36:53"),
        (1_798_761_599, "2026-12-31", "23:59:59"),
    ];
    for (segundos, data, hora) in casos {
        let c = Carimbo::de_segundos_unix(segundos);
        assert_eq!(
            (c.data.as_str(), c.hora.as_str()),
            (data, hora),
            "{segundos}"
        );
    }
}
// Matam os mutantes vivos M08, M14, M17, M21, M24, M30, M31, M32 (ver revisao1.md).

#[test]
fn e2_solda_junta_zero_de_sinal_trocado() {
    // o 4º ponto é (-0, -0): o mesmo vértice do 1º, com zero negativo
    let pontos = [
        Ponto3::novo(0.0, 0.0, 1.0),
        Ponto3::novo(10.0, 0.0, 2.0),
        Ponto3::novo(10.0, 10.0, 3.0),
        Ponto3::novo(-0.0, -0.0, 1.0),
        Ponto3::novo(10.0, 10.0, 3.0),
        Ponto3::novo(0.0, 10.0, 4.0),
    ];
    let (tin, _) = Tin::de_triangulos(origem(0.0, 0.0), &pontos, &[[0, 1, 2], [3, 4, 5]]).unwrap();
    // a TIN guardou mesmo o zero negativo (senão o teste não prova nada)
    let t2: Vec<[Ponto3; 3]> = tin.triangulos().collect();
    assert!(t2[1][0].x.is_sign_negative() && t2[1][0].y.is_sign_negative());
    let texto = escrever(&Exportacao {
        origem: origem(0.0, 0.0),
        projeto: "SOLDA",
        carimbo: carimbo_zero(),
        superficies: vec![SuperficieExportada {
            nome: "S",
            tin: &tin,
        }],
        alinhamentos: vec![],
    })
    .unwrap();
    assert_eq!(texto.matches("<P ").count(), 4, "{texto}");
    assert!(texto.contains("<F>1 3 4</F>"), "{texto}");
}

#[test]
fn superficie_sai_na_origem_da_propria_tin() {
    // a TIN tem origem própria; a da exportação (só do eixo) é outra
    let pontos = [
        Ponto3::novo(500_010.0, 7_000_020.0, 5.0),
        Ponto3::novo(500_020.0, 7_000_020.0, 6.0),
        Ponto3::novo(500_020.0, 7_000_030.0, 7.0),
    ];
    let (tin, _) =
        Tin::de_triangulos(origem(500_000.0, 7_000_000.0), &pontos, &[[0, 1, 2]]).unwrap();
    let texto = escrever(&Exportacao {
        origem: origem(0.0, 0.0),
        projeto: "ORIGEM",
        carimbo: carimbo_zero(),
        superficies: vec![SuperficieExportada {
            nome: "S",
            tin: &tin,
        }],
        alinhamentos: vec![],
    })
    .unwrap();
    assert!(
        texto.contains("<P id=\"1\">7000020 500010 5</P>"),
        "{texto}"
    );
    assert!(
        texto.contains("<P id=\"3\">7000030 500020 7</P>"),
        "{texto}"
    );
}

#[test]
fn e3_dir_de_angulo_negativo_minusculo_sai_zero() {
    // atan2(-1e-14, 100) é -1e-16 rad; o rem_euclid dá 360.0, que tem de sair 0
    let reta = eixo_de(ElementoPlanta::Reta {
        a: Ponto2::novo(0.0, 0.0),
        b: Ponto2::novo(100.0, -1e-14),
    });
    let texto = escrever(&Exportacao {
        origem: origem(0.0, 0.0),
        projeto: "DIR",
        carimbo: carimbo_zero(),
        superficies: vec![],
        alinhamentos: vec![AlinhamentoExportado {
            nome: "r",
            eixo: &reta,
            perfil: None,
        }],
    })
    .unwrap();
    assert!(texto.contains("<Line dir=\"0\" length=\"100\">"), "{texto}");
}

#[test]
fn e1_length_do_alinhamento_e_o_comprimento_do_eixo() {
    use civil_alinhamento::Eixo;
    // "Eixo CW" começa na estaca 1000: a subtração das estacas perde casas
    let a = ler(&minimo(NS_12, 7_000_000.0, 500_000.0), None).unwrap();
    let eixo = &a.alinhamentos[0].eixo;
    let texto = escrever(&Exportacao {
        origem: a.origem,
        projeto: "L",
        carimbo: carimbo_zero(),
        superficies: vec![],
        alinhamentos: vec![AlinhamentoExportado {
            nome: "Eixo CW",
            eixo,
            perfil: None,
        }],
    })
    .unwrap();
    let esperado = format!("length=\"{}\" staStart=\"1000\"", Eixo::comprimento(eixo));
    assert!(texto.contains(&esperado), "{esperado}\n{texto}");
    let subtracao = format!("{}", eixo.estaca_final().0 - eixo.estaca_inicial().0);
    assert!(
        !esperado.contains(&subtracao),
        "o caso não distingue as duas contas"
    );
}

#[test]
fn e4_curva_menor_que_a_tolerancia_sai_como_pvi() {
    use civil_alinhamento::Piv;
    let reta = eixo_de(ElementoPlanta::Reta {
        a: Ponto2::novo(0.0, 0.0),
        b: Ponto2::novo(100.0, 0.0),
    });
    let perfil = PerfilProjeto::novo(vec![
        Piv {
            estaca: Estaca(0.0),
            cota: 100.0,
            curva: None,
        },
        Piv {
            estaca: Estaca(50.0),
            cota: 104.0,
            curva: Some(civil_base::tol::COMPRIMENTO * 0.5),
        },
        Piv {
            estaca: Estaca(100.0),
            cota: 98.0,
            curva: None,
        },
    ])
    .unwrap();
    let texto = escrever(&Exportacao {
        origem: origem(0.0, 0.0),
        projeto: "P",
        carimbo: carimbo_zero(),
        superficies: vec![],
        alinhamentos: vec![AlinhamentoExportado {
            nome: "E",
            eixo: &reta,
            perfil: Some(PerfilExportado {
                nome: "G",
                perfil: &perfil,
            }),
        }],
    })
    .unwrap();
    assert_eq!(texto.matches("<PVI>").count(), 3, "{texto}");
    assert!(!texto.contains("<ParaCurve"), "{texto}");
}

#[test]
fn e4_escape_em_todos_os_nomes() {
    use civil_alinhamento::Piv;
    let (tin, _) = Tin::de_triangulos(
        origem(0.0, 0.0),
        &[
            Ponto3::novo(0.0, 0.0, 1.0),
            Ponto3::novo(10.0, 0.0, 2.0),
            Ponto3::novo(10.0, 10.0, 3.0),
        ],
        &[[0, 1, 2]],
    )
    .unwrap();
    let reta = eixo_de(ElementoPlanta::Reta {
        a: Ponto2::novo(0.0, 0.0),
        b: Ponto2::novo(100.0, 0.0),
    });
    let perfil = PerfilProjeto::novo(vec![
        Piv {
            estaca: Estaca(0.0),
            cota: 100.0,
            curva: None,
        },
        Piv {
            estaca: Estaca(100.0),
            cota: 101.0,
            curva: None,
        },
    ])
    .unwrap();
    let nome = "x & <y> \"z\" 'w'";
    let esperado = "name=\"x &amp; &lt;y&gt; &quot;z&quot; &apos;w&apos;\"";
    let o = origem(0.0, 0.0);
    let texto = escrever(&Exportacao {
        origem: o,
        projeto: nome,
        carimbo: carimbo_zero(),
        superficies: vec![SuperficieExportada { nome, tin: &tin }],
        alinhamentos: vec![AlinhamentoExportado {
            nome,
            eixo: &reta,
            perfil: Some(PerfilExportado {
                nome,
                perfil: &perfil,
            }),
        }],
    })
    .unwrap();
    // Project, Surface, Alignment, Profile e ProfAlign
    assert_eq!(texto.matches(esperado).count(), 5, "{texto}");
    let lido = ler(&texto, Some(o)).unwrap();
    assert_eq!(lido.superficies[0].nome, nome);
    assert_eq!(lido.alinhamentos[0].nome, nome);
    assert_eq!(lido.alinhamentos[0].perfis[0].nome, nome);
}

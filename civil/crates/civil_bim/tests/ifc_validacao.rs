//! Grava arquivos IFC para a validação externa (`scripts/validar_ifc.py`, com IfcOpenShell) e
//! confere no texto a origem local, a georreferência, o escape e as barras com eixo.
//!
//! Caso `perto`: elementos e barras perto da origem local, EPSG 31982.
//! Caso `utm`: os mesmos elementos e barras deslocados de (500000.37, 7500000.9, 300.0), sem EPSG.

use std::path::PathBuf;

use civil_bim::{
    AcoTipoBim, BarraBim, ConjuntoIfc, ElementoBim, ErroBim, MalhaBim, MaterialConcreto, OpcoesIfc,
    ProjetoBim, VersaoIfc, exportar_ifc_com_opcoes, exportar_ifc_de_conjuntos,
};

const CARIMBO: i64 = 1_797_285_375;
const OFFSET_UTM: [f64; 3] = [500_000.37, 7_500_000.9, 300.0];
/// Origem UTM dos arquivos de conjuntos (650 000; 7 000 000), como no campo.
const OFFSET_UTM_CONJUNTOS: [f64; 3] = [650_000.0, 7_000_000.0, 300.0];
const LIMITE_COORDENADA: f64 = 100_000.0;

/// Ponto deslocado de `o`.
fn p([ox, oy, oz]: [f64; 3], x: f64, y: f64, z: f64) -> [f64; 3] {
    [ox + x, oy + y, oz + z]
}

fn elementos(o: [f64; 3]) -> Vec<ElementoBim> {
    vec![
        ElementoBim::PilarRetangular {
            id: "P1".to_owned(),
            pavimento: "Térreo".to_owned(),
            base: p(o, 0.0, 0.0, 0.0),
            largura: 0.4,
            profundidade: 0.6,
            altura: 3.0,
            rotacao_rad: 0.0,
            material: MaterialConcreto::padrao(),
        },
        ElementoBim::PilarCircular {
            id: "P2".to_owned(),
            pavimento: "Térreo".to_owned(),
            base: p(o, 2.0, 0.0, 0.0),
            diametro: 0.5,
            altura: 3.2,
            material: MaterialConcreto::padrao(),
        },
        ElementoBim::VigaRetangular {
            id: "V1".to_owned(),
            pavimento: "1º Pavimento".to_owned(),
            inicio: p(o, 0.0, 2.0, 3.0),
            fim: p(o, 6.0, 2.0, 3.0),
            largura: 0.25,
            altura: 0.6,
            material: MaterialConcreto::padrao(),
        },
        ElementoBim::VigaT {
            id: "VT1".to_owned(),
            pavimento: "1º Pavimento".to_owned(),
            inicio: p(o, 0.0, 5.0, 3.0),
            fim: p(o, 8.0, 5.0, 4.0),
            largura_mesa: 0.8,
            espessura_mesa: 0.15,
            largura_alma: 0.25,
            altura_total: 0.75,
            material: MaterialConcreto::padrao(),
        },
        ElementoBim::LajeMacica {
            id: "L1".to_owned(),
            pavimento: "1º Pavimento".to_owned(),
            contorno_xy: vec![
                [o[0], o[1] + 4.0],
                [o[0] + 6.0, o[1] + 4.0],
                [o[0] + 6.0, o[1] + 8.0],
                [o[0], o[1] + 8.0],
            ],
            cota_topo: o[2] + 3.15,
            espessura: 0.15,
            material: MaterialConcreto::padrao(),
        },
        ElementoBim::SapataIsolada {
            id: "S1".to_owned(),
            pavimento: "Fundação".to_owned(),
            centro_base: p(o, 4.0, 0.8, -1.5),
            largura_x: 2.0,
            largura_y: 1.6,
            altura_base: 0.4,
            altura_pescoco: 0.6,
            topo_x: 0.6,
            topo_y: 0.8,
            material: MaterialConcreto::padrao(),
        },
        ElementoBim::MuroArrimo {
            id: "M1".to_owned(),
            pavimento: "Fundação".to_owned(),
            inicio: p(o, 0.0, 10.0, -2.0),
            fim: p(o, 12.0, 10.0, -2.0),
            espessura_base: 0.5,
            espessura_topo: 0.25,
            altura: 3.0,
            largura_sapata: 1.8,
            espessura_sapata: 0.4,
            material: MaterialConcreto::padrao(),
        },
        ElementoBim::BueiroCelular {
            id: "BC1".to_owned(),
            pavimento: "Fundação".to_owned(),
            inicio: p(o, 20.0, 1.0, -3.0),
            fim: p(o, 20.0, 15.0, -3.0),
            celulas: 2,
            largura_interna: 2.0,
            altura_interna: 1.5,
            espessura_parede: 0.25,
            espessura_laje: 0.3,
            material: MaterialConcreto::padrao(),
        },
        solido_livre(o),
    ]
}

/// Sólido livre de 4 × 3 × 2 m, com a malha triangular fechada de uma caixa (12 faces, normais para fora):
/// a validação externa confere a geometria do IFCBUILDINGELEMENTPROXY e o volume contra o Pset.
fn solido_livre(o: [f64; 3]) -> ElementoBim {
    let vertices = vec![
        p(o, 0.0, 0.0, 0.0),
        p(o, 4.0, 0.0, 0.0),
        p(o, 4.0, 3.0, 0.0),
        p(o, 0.0, 3.0, 0.0),
        p(o, 0.0, 0.0, 2.0),
        p(o, 4.0, 0.0, 2.0),
        p(o, 4.0, 3.0, 2.0),
        p(o, 0.0, 3.0, 2.0),
    ];
    let faces_triangulares = vec![
        [0, 3, 2],
        [0, 2, 1],
        [4, 5, 6],
        [4, 6, 7],
        [0, 1, 5],
        [0, 5, 4],
        [2, 3, 7],
        [2, 7, 6],
        [0, 4, 7],
        [0, 7, 3],
        [1, 2, 6],
        [1, 6, 5],
    ];
    ElementoBim::SolidoLivre {
        id: "SL1".to_owned(),
        pavimento: "Térreo".to_owned(),
        malha: MalhaBim {
            vertices,
            faces_triangulares,
        },
        area_forma_m2: 28.0,
        material: MaterialConcreto::padrao(),
    }
}

/// Barra com peso teórico calculado e aço CA-50.
fn barra(
    id_elemento_bim: &str,
    posicao: &str,
    bitola_mm: f64,
    quantidade: u32,
    comprimento_cm: f64,
    eixos: Vec<Vec<[f64; 3]>>,
) -> BarraBim {
    BarraBim {
        id_elemento_bim: id_elemento_bim.to_owned(),
        posicao: posicao.to_owned(),
        aco_tipo: AcoTipoBim::Ca50,
        bitola_mm,
        quantidade,
        comprimento_cm,
        peso_kg: BarraBim::peso_teorico_kg(bitola_mm, quantidade, comprimento_cm),
        espacamento_cm: None,
        eixos,
    }
}

fn barras(o: [f64; 3]) -> Vec<BarraBim> {
    vec![
        // Reta, hospedada no P1
        barra(
            "P1",
            "N1",
            12.5,
            1,
            260.0,
            vec![vec![p(o, 0.2, 0.2, 0.2), p(o, 0.2, 0.2, 2.8)]],
        ),
        // Em L, hospedada no P1
        barra(
            "P1",
            "N2",
            10.0,
            1,
            50.0,
            vec![vec![
                p(o, 0.1, 0.1, 0.5),
                p(o, 0.3, 0.1, 0.5),
                p(o, 0.3, 0.4, 0.5),
            ]],
        ),
        // Em U, hospedada no P2
        barra(
            "P2",
            "N3",
            8.0,
            1,
            170.0,
            vec![vec![
                p(o, 2.1, 0.1, 0.3),
                p(o, 2.1, 0.1, 0.0),
                p(o, 2.8, 0.1, 0.0),
                p(o, 2.8, 0.1, 0.3),
            ]],
        ),
        // Duas barras com eixo, sem hospedeiro
        barra(
            "",
            "N4",
            16.0,
            2,
            200.0,
            vec![
                vec![p(o, 5.0, 5.0, 0.1), p(o, 7.0, 5.0, 0.1)],
                vec![p(o, 5.0, 5.2, 0.1), p(o, 7.0, 5.2, 0.1)],
            ],
        ),
        // Sem eixo: sai sem forma
        barra("", "N5", 6.3, 4, 200.0, Vec::new()),
    ]
}

fn gravar(caminho: &PathBuf, texto: &str) -> Result<(), ErroBim> {
    std::fs::write(caminho, texto).map_err(|erro| ErroBim::ParametroInvalido {
        mensagem: format!("gravar {}: {erro}", caminho.display()),
    })
}

/// Quantos `IFCCARTESIANPOINT` têm coordenada de módulo igual ou maior que o limite.
fn pontos_fora_da_faixa(ifc: &str) -> usize {
    let mut fora = 0;
    for linha in ifc.lines().filter(|l| l.contains("=IFCCARTESIANPOINT((")) {
        let Some((_, resto)) = linha.split_once("((") else {
            continue;
        };
        let Some((coords, _)) = resto.split_once("))") else {
            continue;
        };
        for valor in coords.split(',') {
            match valor.trim().parse::<f64>() {
                Ok(x) if x.abs() < LIMITE_COORDENADA => {}
                _ => {
                    fora += 1;
                    break;
                }
            }
        }
    }
    fora
}

#[test]
fn arquivos_para_validacao_externa() -> Result<(), ErroBim> {
    let pasta = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("ifc_validacao");
    std::fs::create_dir_all(&pasta).map_err(|erro| ErroBim::ParametroInvalido {
        mensagem: format!("criar {}: {erro}", pasta.display()),
    })?;
    if let Ok(existentes) = std::fs::read_dir(&pasta) {
        for entrada in existentes.flatten() {
            let caminho = entrada.path();
            if caminho.extension().is_some_and(|ext| ext == "ifc") {
                let _ = std::fs::remove_file(caminho);
            }
        }
    }

    let casos: [(&str, [f64; 3], &str); 2] =
        [("perto", [0.0, 0.0, 0.0], "31982"), ("utm", OFFSET_UTM, "")];
    let mut gerados: Vec<(&str, VersaoIfc, String)> = Vec::new();
    for (nome, o, epsg) in casos {
        for (versao, sufixo) in [(VersaoIfc::Ifc4, "ifc4"), (VersaoIfc::Ifc2x3, "ifc2x3")] {
            let projeto = ProjetoBim {
                nome: "Casa de Força UHE Teste".to_owned(),
                autor: "Engenharia TRSul".to_owned(),
                organizacao: "TRSul".to_owned(),
                elementos: elementos(o),
            };
            let opcoes = OpcoesIfc {
                versao,
                carimbo_unix: CARIMBO,
                codigo_epsg: epsg.to_owned(),
            };
            let ifc = exportar_ifc_com_opcoes(&projeto, &barras(o), &opcoes)?;
            gravar(&pasta.join(format!("{nome}_{sufixo}.ifc")), &ifc)?;
            gerados.push((nome, versao, ifc));
        }
    }

    for (nome, versao, ifc) in &gerados {
        assert!(ifc.is_ascii(), "{nome} {versao}: byte fora de ASCII");
        assert!(
            ifc.contains("'AdvancedSweptSolid'"),
            "{nome} {versao}: barras com eixo sem AdvancedSweptSolid"
        );
        assert!(
            ifc.contains("IFCSWEPTDISKSOLID("),
            "{nome} {versao}: barras com eixo sem IFCSWEPTDISKSOLID"
        );
        assert_eq!(
            pontos_fora_da_faixa(ifc),
            0,
            "{nome} {versao}: ponto com coordenada >= 1e5 (geometria longe da origem local)"
        );
    }

    let texto = |nome: &str, versao: VersaoIfc| -> &str {
        gerados
            .iter()
            .find(|(n, v, _)| *n == nome && *v == versao)
            .map_or("", |(_, _, ifc)| ifc.as_str())
    };
    let perto4 = texto("perto", VersaoIfc::Ifc4);
    let perto2 = texto("perto", VersaoIfc::Ifc2x3);
    let utm4 = texto("utm", VersaoIfc::Ifc4);
    let utm2 = texto("utm", VersaoIfc::Ifc2x3);

    assert!(perto4.contains("EPSG:31982"), "perto IFC4 sem EPSG:31982");
    assert!(perto2.contains("EPSG:31982"), "perto IFC2X3 sem EPSG:31982");
    assert!(
        utm4.contains("IFCMAPCONVERSION(") && utm4.contains("500000.,7500000.,0.,1.,0.,1.)"),
        "utm IFC4 sem IFCMAPCONVERSION em 500000/7500000"
    );
    assert!(
        utm2.contains("'Eastings'") && utm2.contains("500000."),
        "utm IFC2X3 sem Eastings 500000"
    );
    assert!(
        !utm4.contains("EPSG:"),
        "utm IFC4 com EPSG sem informar código"
    );
    // O sólido livre (SL1) sai como IFCBUILDINGELEMENTPROXY. No IFC4 é a única proxy; no IFC2X3 divide a conta
    // com o bueiro celular, que também é proxy nesse esquema.
    for (nome, ifc4, ifc2x3) in [("perto", perto4, perto2), ("utm", utm4, utm2)] {
        assert_eq!(
            ifc4.matches("=IFCBUILDINGELEMENTPROXY(").count(),
            1,
            "{nome} IFC4: uma proxy (o sólido)"
        );
        assert_eq!(
            ifc2x3.matches("=IFCBUILDINGELEMENTPROXY(").count(),
            2,
            "{nome} IFC2X3: proxy do sólido e do bueiro"
        );
        assert!(ifc4.contains("'SL1'"), "{nome} IFC4 sem o sólido SL1");
    }
    Ok(())
}

/// Conjunto de `quantidade` barras de Ø10 mm, com um eixo por barra, para o arquivo de conjuntos.
fn conjunto_de_validacao(
    id_elemento_bim: &str,
    posicao: &str,
    chave: &str,
    eixos: Vec<Vec<[f64; 3]>>,
) -> ConjuntoIfc {
    let quantidade = u32::try_from(eixos.len()).unwrap_or(1);
    let comprimento_cm = eixos.first().map_or(0.0, |eixo| eixo_comprimento_cm(eixo));
    ConjuntoIfc {
        barra: BarraBim {
            id_elemento_bim: id_elemento_bim.to_owned(),
            posicao: posicao.to_owned(),
            aco_tipo: AcoTipoBim::Ca50,
            bitola_mm: 10.0,
            quantidade,
            comprimento_cm,
            peso_kg: BarraBim::peso_teorico_kg(10.0, quantidade, comprimento_cm),
            espacamento_cm: None,
            eixos,
        },
        chave: chave.to_owned(),
        formato: String::new(),
        parametros_cm: Vec::new(),
    }
}

/// Comprimento de um eixo (soma dos trechos da polilinha), em cm (só para os exemplos do arquivo).
fn eixo_comprimento_cm(eixo: &[[f64; 3]]) -> f64 {
    eixo.windows(2)
        .filter_map(|par| match par {
            [a, b] => {
                let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                Some(100.0 * (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt())
            }
            _ => None,
        })
        .sum()
}

/// Eixo em L: dois trechos retos ligados por um arco em cordas (cinco cordas de 18°), deslocado
/// `dy` em y. Os pontos saem em metros, como os demais eixos do arquivo.
fn eixo_em_l(o: [f64; 3], dy: f64) -> Vec<[f64; 3]> {
    let mut pontos = vec![p(o, 1.0, 1.5 + dy, 0.15), p(o, 2.0, 1.5 + dy, 0.15)];
    for k in 1..=5 {
        let angulo = (-90.0 + 18.0 * f64::from(k)).to_radians();
        pontos.push(p(
            o,
            2.0 + 0.5 * angulo.cos(),
            2.0 + dy + 0.5 * angulo.sin(),
            0.15,
        ));
    }
    pontos.push(p(o, 2.5, 3.0 + dy, 0.15));
    pontos
}

#[test]
fn arquivos_de_conjuntos_para_validacao_externa() -> Result<(), ErroBim> {
    // Em subpasta própria: o teste acima apaga os .ifc da pasta raiz ao começar.
    let pasta = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("ifc_validacao")
        .join("conjuntos");
    std::fs::create_dir_all(&pasta).map_err(|erro| ErroBim::ParametroInvalido {
        mensagem: format!("criar {}: {erro}", pasta.display()),
    })?;
    if let Ok(existentes) = std::fs::read_dir(&pasta) {
        for entrada in existentes.flatten() {
            let caminho = entrada.path();
            if caminho.extension().is_some_and(|ext| ext == "ifc") {
                let _ = std::fs::remove_file(caminho);
            }
        }
    }

    let o = OFFSET_UTM_CONJUNTOS;
    let misto = vec![
        // Peça por nome (P1), sem formato.
        conjunto_de_validacao(
            "P1",
            "N1",
            "P1-1",
            vec![vec![p(o, 0.2, 0.2, 0.2), p(o, 0.2, 0.2, 2.8)]],
        ),
        // Peça pela posição: eixo dentro da laje L1, com espaçamento.
        conjunto_de_validacao(
            "",
            "N2",
            "L1-1",
            vec![vec![p(o, 1.0, 6.0, 3.075), p(o, 3.0, 6.0, 3.075)]],
        ),
        // Grupo por nome: «PL-3» e «pl-3» viram um só IfcElementAssembly.
        conjunto_de_validacao(
            "PL-3",
            "N4",
            "PL3-1",
            vec![vec![p(o, 1.0, 9.0, 0.15), p(o, 3.0, 9.0, 0.15)]],
        ),
        conjunto_de_validacao(
            "pl-3",
            "N4",
            "PL3-2",
            vec![vec![p(o, 1.0, 9.2, 0.15), p(o, 3.0, 9.2, 0.15)]],
        ),
        // Solta: longe de todo elemento, no 1º pavimento.
        conjunto_de_validacao(
            "",
            "N5",
            "S-1",
            vec![vec![p(o, 40.0, 0.0, 0.5), p(o, 41.0, 0.0, 0.5)]],
        ),
        // Grupo com acento («Pórtico-Ç»): um IfcElementAssembly com a barra.
        conjunto_de_validacao(
            "Pórtico-Ç",
            "N7",
            "G-1",
            vec![vec![p(o, 1.0, 12.0, 0.15), p(o, 3.0, 12.0, 0.15)]],
        ),
        // Conjunto de 3 barras em L (arco em cordas), com formato e cotas.
        {
            let mut em_l = conjunto_de_validacao(
                "",
                "N6",
                "L-1",
                vec![eixo_em_l(o, 0.0), eixo_em_l(o, 0.03), eixo_em_l(o, 0.06)],
            );
            em_l.formato = "Formato do vergalhão 8".to_owned();
            em_l.parametros_cm = vec![('a', 100), ('b', 50)];
            em_l
        },
    ];
    let solo = vec![
        conjunto_de_validacao(
            "",
            "N1",
            "A-1",
            vec![vec![p(o, 1.0, 1.0, 0.1), p(o, 2.0, 1.0, 0.1)]],
        ),
        conjunto_de_validacao(
            "",
            "N2",
            "A-2",
            vec![vec![p(o, 1.0, 1.2, 0.1), p(o, 2.0, 1.2, 0.1)]],
        ),
    ];

    for (versao, sufixo) in [(VersaoIfc::Ifc4, "ifc4"), (VersaoIfc::Ifc2x3, "ifc2x3")] {
        let opcoes = OpcoesIfc::nova(versao);
        let projeto = ProjetoBim {
            nome: "Casa de Força UHE Teste".to_owned(),
            autor: "Engenharia TRSul".to_owned(),
            organizacao: "TRSul".to_owned(),
            elementos: elementos(o),
        };
        let (texto, _) = exportar_ifc_de_conjuntos(&projeto, &misto, &opcoes)?;
        gravar(&pasta.join(format!("misto_{sufixo}.ifc")), &texto)?;
        assert!(texto.is_ascii(), "misto {versao}: byte fora de ASCII");
        assert_eq!(
            texto.matches("=IFCREINFORCINGBAR(").count(),
            7,
            "misto {versao}: uma barra por conjunto"
        );

        let projeto_so_armadura = ProjetoBim {
            elementos: Vec::new(),
            ..projeto
        };
        let (texto, _) = exportar_ifc_de_conjuntos(&projeto_so_armadura, &solo, &opcoes)?;
        gravar(&pasta.join(format!("so_armadura_{sufixo}.ifc")), &texto)?;
        assert!(texto.contains("'Armaduras'"), "só armadura {versao}");
    }
    Ok(())
}

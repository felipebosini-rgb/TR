//! Exportação por conjunto (`exportar_ifc_de_conjuntos`): identidade estável dos GUIDs, grupo por
//! nome sem diferença de maiúsculas e taxa de aço por peça. Confere no texto do IFC.

use civil_bim::{
    AcoTipoBim, BarraBim, ConjuntoIfc, ElementoBim, ErroBim, MaterialConcreto, OpcoesIfc,
    ProjetoBim, VersaoIfc, exportar_ifc_de_conjuntos,
};

/// Origem UTM usada nos testes (coordenadas grandes, como no campo).
const O: [f64; 3] = [650_000.0, 7_000_000.0, 100.0];

fn projeto() -> ProjetoBim {
    ProjetoBim {
        nome: "Conjuntos Teste".to_owned(),
        autor: "Engenharia TRSul".to_owned(),
        organizacao: "TRSul".to_owned(),
        elementos: vec![ElementoBim::LajeMacica {
            id: "L1".to_owned(),
            pavimento: "Laje".to_owned(),
            contorno_xy: vec![
                [O[0], O[1]],
                [O[0] + 6.0, O[1]],
                [O[0] + 6.0, O[1] + 4.0],
                [O[0], O[1] + 4.0],
            ],
            cota_topo: O[2] + 0.3,
            espessura: 0.3,
            material: MaterialConcreto::padrao(),
        }],
    }
}

/// Conjunto de `quantidade` barras horizontais na laje (y = `y`), com eixo de `comprimento_m`.
fn conjunto(
    id: &str,
    posicao: &str,
    chave: &str,
    quantidade: u32,
    y: f64,
    comprimento_m: f64,
) -> ConjuntoIfc {
    let bitola_mm = 10.0;
    let comprimento_cm = comprimento_m * 100.0;
    let eixos = (0..quantidade)
        .map(|k| {
            let dy = 0.02 * f64::from(k);
            vec![
                [O[0] + 1.0, O[1] + y + dy, O[2] + 0.15],
                [O[0] + 1.0 + comprimento_m, O[1] + y + dy, O[2] + 0.15],
            ]
        })
        .collect();
    ConjuntoIfc {
        barra: BarraBim {
            id_elemento_bim: id.to_owned(),
            posicao: posicao.to_owned(),
            aco_tipo: AcoTipoBim::Ca50,
            bitola_mm,
            quantidade,
            comprimento_cm,
            peso_kg: BarraBim::peso_teorico_kg(bitola_mm, quantidade, comprimento_cm),
            espacamento_cm: None,
            eixos,
        },
        chave: chave.to_owned(),
        formato: String::new(),
        parametros_cm: Vec::new(),
    }
}

/// GUID da `IFCREINFORCINGBAR` cuja tag é `chave` (a tag vem seguida do aço `CA-50`).
fn guid_da_barra(ifc: &str, chave: &str) -> Option<String> {
    let padrao = format!(",'{chave}','CA-50',");
    ifc.lines()
        .find(|l| l.contains("=IFCREINFORCINGBAR(") && l.contains(&padrao))
        .and_then(|l| l.split_once("IFCREINFORCINGBAR('"))
        .and_then(|(_, resto)| resto.split_once('\''))
        .map(|(guid, _)| guid.to_owned())
}

fn opcoes() -> OpcoesIfc {
    OpcoesIfc::nova(VersaoIfc::Ifc4)
}

#[test]
fn guid_dos_demais_conjuntos_nao_muda_ao_apagar_o_primeiro() {
    let tres = vec![
        conjunto("", "N1", "J1", 2, 0.5, 1.5),
        conjunto("", "N2", "J2", 3, 1.5, 2.0),
        conjunto("", "N3", "J3", 1, 2.5, 1.0),
    ];
    let (completo, _) = exportar_ifc_de_conjuntos(&projeto(), &tres, &opcoes()).expect("ifc");
    let (sem_primeiro, _) =
        exportar_ifc_de_conjuntos(&projeto(), &tres[1..], &opcoes()).expect("ifc");
    for chave in ["J2", "J3"] {
        let antes = guid_da_barra(&completo, chave).expect("guid antes");
        let depois = guid_da_barra(&sem_primeiro, chave).expect("guid depois");
        assert_eq!(antes, depois, "GUID de {chave} mudou");
    }
    assert!(guid_da_barra(&sem_primeiro, "J1").is_none());
}

#[test]
fn nomes_iguais_sem_diferenca_de_maiusculas_formam_um_grupo() {
    // Dois conjuntos com nomes que diferem só por maiúscula: um IFCELEMENTASSEMBLY com as duas barras.
    let conjuntos = vec![
        conjunto("PL-3", "N1", "G1", 1, 5.0, 1.0),
        conjunto("pl-3", "N2", "G2", 1, 5.2, 1.0),
    ];
    let (ifc, resumo) = exportar_ifc_de_conjuntos(&projeto(), &conjuntos, &opcoes()).expect("ifc");
    assert_eq!(ifc.matches("=IFCELEMENTASSEMBLY(").count(), 1, "{ifc}");
    let linha_grupo = ifc
        .lines()
        .find(|l| l.contains("=IFCELEMENTASSEMBLY("))
        .expect("grupo");
    assert!(
        linha_grupo.contains("'PL-3'"),
        "texto do primeiro: {linha_grupo}"
    );
    assert!(
        linha_grupo.ends_with("REINFORCEMENT_UNIT.);"),
        "{linha_grupo}"
    );
    let id_grupo = linha_grupo.split('=').next().unwrap_or("");
    let relacao = ifc
        .lines()
        .find(|l| l.contains("IFCRELAGGREGATES(") && l.contains(&format!(",{id_grupo},(")))
        .expect("relação do grupo");
    let lista = relacao
        .split_once(&format!(",{id_grupo},("))
        .and_then(|(_, r)| r.split_once(')'))
        .map(|(l, _)| l)
        .unwrap_or("");
    assert_eq!(lista.matches('#').count(), 2, "{relacao}");
    assert_eq!(resumo.em_grupo, 2);
}

#[test]
fn taxa_de_aco_da_peca_soma_so_os_conjuntos_ligados_a_ela() {
    let projeto = projeto();
    // Solta: eixo longe de qualquer peça, sem taxa.
    let mut solta = conjunto("", "N3", "T3", 1, 0.0, 1.0);
    solta.barra.eixos = vec![vec![[O[0] + 50.0, O[1], O[2]], [O[0] + 51.0, O[1], O[2]]]];
    let conjuntos = vec![
        // Por nome: a laje L1.
        conjunto("L1", "N1", "T1", 2, 0.5, 2.0),
        // Pela posição: sem nome, eixo dentro da laje.
        conjunto("", "N2", "T2", 1, 3.0, 3.0),
        solta,
    ];
    let (ifc, resumo) = exportar_ifc_de_conjuntos(&projeto, &conjuntos, &opcoes()).expect("ifc");
    assert_eq!(resumo.por_nome, 1);
    assert_eq!(resumo.pela_posicao, 1);
    assert_eq!(resumo.soltos, 1);

    let volume = projeto
        .elementos
        .first()
        .and_then(|el| el.quantitativo().ok())
        .map(|q| q.volume_m3)
        .expect("volume da laje");
    let peso_ligado = conjuntos[0].barra.peso_kg + conjuntos[1].barra.peso_kg;
    let esperado = peso_ligado / volume;

    let taxas: Vec<f64> = ifc
        .lines()
        .filter_map(|l| {
            l.split_once("'TaxaAco_kg_m3',$,IFCREAL(")
                .and_then(|(_, r)| r.split_once(')'))
                .and_then(|(v, _)| v.parse::<f64>().ok())
        })
        .collect();
    assert_eq!(
        taxas.len(),
        2,
        "só as barras ligadas à laje têm taxa: {ifc}"
    );
    for taxa in taxas {
        assert!(
            (taxa - esperado).abs() <= 1e-9 * esperado,
            "taxa {taxa} != {esperado}"
        );
    }
}

#[test]
fn chave_repetida_e_vazia_sao_recusadas_com_a_chave_na_mensagem() {
    let repetida = vec![
        conjunto("", "N1", "J7", 1, 0.5, 1.0),
        conjunto("", "N2", "J7", 1, 1.0, 1.0),
    ];
    match exportar_ifc_de_conjuntos(&projeto(), &repetida, &opcoes()) {
        Err(ErroBim::ParametroInvalido { mensagem }) => {
            assert!(mensagem.contains("J7"), "{mensagem}")
        }
        outro => panic!("esperava ParametroInvalido, veio {outro:?}"),
    }
    let vazia = vec![conjunto("", "N1", "  ", 1, 0.5, 1.0)];
    assert!(matches!(
        exportar_ifc_de_conjuntos(&projeto(), &vazia, &opcoes()),
        Err(ErroBim::ParametroInvalido { .. })
    ));
}

#[test]
fn sem_elemento_e_sem_conjunto_e_projeto_vazio() {
    let sem_nada = ProjetoBim {
        elementos: Vec::new(),
        ..projeto()
    };
    assert_eq!(
        exportar_ifc_de_conjuntos(&sem_nada, &[], &opcoes()).err(),
        Some(ErroBim::ProjetoVazio)
    );
    // Sem elemento, com conjunto: um pavimento só, «Armaduras».
    let conjuntos = vec![conjunto("", "N1", "A1", 1, 0.5, 1.0)];
    let (ifc, resumo) = exportar_ifc_de_conjuntos(&sem_nada, &conjuntos, &opcoes()).expect("ifc");
    assert!(ifc.contains("'Armaduras'"), "{ifc}");
    assert_eq!(resumo.soltos, 1);
}

#[test]
fn nome_digitado_casa_com_elemento_sem_diferenca_de_maiusculas() {
    let conjuntos = vec![conjunto("l1", "N1", "M1", 1, 0.5, 1.0)];
    let (_, resumo) = exportar_ifc_de_conjuntos(&projeto(), &conjuntos, &opcoes()).expect("ifc");
    assert_eq!(resumo.por_nome, 1);
    assert_eq!(resumo.em_grupo, 0);
}

#[test]
fn nome_ambiguo_sem_diferenca_de_maiusculas_vira_grupo() {
    // «Pilar» e «pilar» são dois elementos: «PILAR» não casa com um só, então vira grupo.
    let pilar = |id: &str| ElementoBim::PilarCircular {
        id: id.to_owned(),
        pavimento: "T".to_owned(),
        base: [O[0] + 10.0, O[1], O[2]],
        diametro: 0.4,
        altura: 2.0,
        material: MaterialConcreto::padrao(),
    };
    let projeto = ProjetoBim {
        elementos: vec![pilar("Pilar"), pilar("pilar")],
        ..projeto()
    };
    let conjuntos = vec![conjunto("PILAR", "N1", "M2", 1, 0.5, 1.0)];
    let (ifc, resumo) = exportar_ifc_de_conjuntos(&projeto, &conjuntos, &opcoes()).expect("ifc");
    assert_eq!(resumo.em_grupo, 1);
    assert_eq!(resumo.por_nome, 0);
    assert_eq!(ifc.matches("=IFCELEMENTASSEMBLY(").count(), 1);
}

#[test]
fn projeto_com_elemento_sem_conjunto_sai_sem_armadura() {
    let (ifc, resumo) = exportar_ifc_de_conjuntos(&projeto(), &[], &opcoes()).expect("ifc");
    assert!(!ifc.contains("IFCREINFORCINGBAR("), "{ifc}");
    assert_eq!(resumo, civil_bim::ResumoVinculo::default());
}

#[test]
fn formato_e_cotas_no_pset_iso_e_sem_formato_nao_sai() {
    let mut com_formato = conjunto("", "N1", "F1", 1, 0.5, 1.0);
    com_formato.formato = "U".to_owned();
    com_formato.parametros_cm = vec![('a', 30), ('B', 40)];
    let sem_formato = conjunto("", "N2", "F2", 1, 1.0, 1.0);
    let (ifc, _) =
        exportar_ifc_de_conjuntos(&projeto(), &[com_formato, sem_formato], &opcoes()).expect("ifc");
    assert!(
        ifc.contains("'Pset_ReinforcingBarBendingsISOCD3766Common'"),
        "{ifc}"
    );
    assert!(
        ifc.contains("'ISOCD3766ShapeCode',$,IFCLABEL('U')"),
        "{ifc}"
    );
    assert!(
        ifc.contains("'ISOCD3766ShapeParameter_a',$,IFCLENGTHMEASURE(0.3)"),
        "{ifc}"
    );
    // Cota com letra maiúscula sai em minúscula; 40 cm = 0,4 m.
    assert!(
        ifc.contains("'ISOCD3766ShapeParameter_b',$,IFCLENGTHMEASURE(0.4)"),
        "{ifc}"
    );
    // Só o conjunto com formato tem o Pset de formato.
    assert_eq!(
        ifc.matches("'Pset_ReinforcingBarBendingsISOCD3766Common'")
            .count(),
        1
    );
}

#[test]
fn cotas_sem_formato_saem_no_pset_sem_codigo_de_forma() {
    let mut so_cotas = conjunto("", "N1", "F4", 1, 0.5, 1.0);
    so_cotas.formato = "   ".to_owned();
    so_cotas.parametros_cm = vec![('c', 25)];
    let (ifc, _) = exportar_ifc_de_conjuntos(&projeto(), &[so_cotas], &opcoes()).expect("ifc");
    assert!(
        ifc.contains("'Pset_ReinforcingBarBendingsISOCD3766Common'"),
        "{ifc}"
    );
    assert!(
        ifc.contains("'ISOCD3766ShapeParameter_c',$,IFCLENGTHMEASURE(0.25)"),
        "{ifc}"
    );
    assert!(!ifc.contains("'ISOCD3766ShapeCode'"), "{ifc}");
}

#[test]
fn letra_de_cota_que_nao_e_letra_e_recusada() {
    let mut ruim = conjunto("", "N1", "F3", 1, 0.5, 1.0);
    ruim.parametros_cm = vec![('1', 30)];
    assert!(matches!(
        exportar_ifc_de_conjuntos(&projeto(), &[ruim], &opcoes()),
        Err(ErroBim::ParametroInvalido { .. })
    ));
}

#[test]
fn pset_tem_conjunto_espacamento_e_volume_da_barra() {
    let mut c = conjunto("", "N1", "K1", 1, 0.5, 1.0);
    c.barra.espacamento_cm = Some(15.0);
    let (ifc, _) = exportar_ifc_de_conjuntos(&projeto(), &[c], &opcoes()).expect("ifc");
    assert!(ifc.contains("'Conjunto',$,IFCLABEL('K1')"), "{ifc}");
    assert!(ifc.contains("'Espacamento_cm',$,IFCREAL(15.)"), "{ifc}");
    // Ø10 mm, 1 m: π r² L = π · 0,005² · 1 m³.
    let esperado = std::f64::consts::PI * 0.005 * 0.005;
    let medido = ifc
        .lines()
        .find_map(|l| {
            l.split_once("'VolumeAco_m3',$,IFCREAL(")
                .and_then(|(_, r)| r.split_once(')'))
                .and_then(|(v, _)| v.parse::<f64>().ok())
        })
        .expect("VolumeAco_m3");
    assert!(
        (medido - esperado).abs() <= civil_base::tol::VOLUME,
        "{medido} != {esperado}"
    );
}

#[test]
fn nome_do_projeto_em_branco_e_recusado() {
    let sem_nome = ProjetoBim {
        nome: "   ".to_owned(),
        ..projeto()
    };
    let conjuntos = vec![conjunto("", "N1", "B1", 1, 0.5, 1.0)];
    assert!(matches!(
        exportar_ifc_de_conjuntos(&sem_nome, &conjuntos, &opcoes()),
        Err(ErroBim::ParametroInvalido { .. })
    ));
}

// ---------------------------------------------------------------------------------------------
// Rodada 3 (I2, m2): relações, GUIDs, peso, nomes, grupo e origem, nos dois esquemas.
// ---------------------------------------------------------------------------------------------

const VERSOES: [VersaoIfc; 2] = [VersaoIfc::Ifc4, VersaoIfc::Ifc2x3];

fn opcoes_de(versao: VersaoIfc) -> OpcoesIfc {
    OpcoesIfc::nova(versao)
}

/// Conjunto com o eixo na altura `z` (para achar a peça pela posição num pavimento de cima).
fn conjunto_z(
    id: &str,
    posicao: &str,
    chave: &str,
    quantidade: u32,
    y: f64,
    comprimento_m: f64,
    z: f64,
) -> ConjuntoIfc {
    let mut c = conjunto(id, posicao, chave, quantidade, y, comprimento_m);
    for eixo in &mut c.barra.eixos {
        for p in eixo.iter_mut() {
            p[2] = z;
        }
    }
    c
}

/// Dois pavimentos: L1 no «Pavimento 1» (térreo) e L2 no «Pavimento 2» (topo a 3,3 m).
fn projeto_dois_pavimentos() -> ProjetoBim {
    let laje = |id: &str, pavimento: &str, topo: f64| ElementoBim::LajeMacica {
        id: id.to_owned(),
        pavimento: pavimento.to_owned(),
        contorno_xy: vec![
            [O[0], O[1]],
            [O[0] + 6.0, O[1]],
            [O[0] + 6.0, O[1] + 4.0],
            [O[0], O[1] + 4.0],
        ],
        cota_topo: topo,
        espessura: 0.3,
        material: MaterialConcreto::padrao(),
    };
    ProjetoBim {
        elementos: vec![
            laje("L1", "Pavimento 1", O[2] + 0.3),
            laje("L2", "Pavimento 2", O[2] + 3.3),
        ],
        ..projeto()
    }
}

/// Quatro conjuntos: por nome (L1), pela posição no 2º pavimento, grupo com acento e solto com
/// formato e cotas.
fn conjuntos_mistos() -> Vec<ConjuntoIfc> {
    let mut solto = conjunto("", "N4", "J4", 1, 0.0, 1.0);
    solto.barra.eixos = vec![vec![[O[0] + 50.0, O[1], O[2]], [O[0] + 51.0, O[1], O[2]]]];
    solto.formato = "U".to_owned();
    solto.parametros_cm = vec![('a', 30), ('B', 40)];
    vec![
        conjunto("L1", "N1", "J1", 2, 0.5, 1.5),
        conjunto_z("", "N2", "J2", 3, 1.5, 2.0, O[2] + 3.15),
        conjunto("Pórtico-Ç", "N3", "J3", 1, 2.5, 1.0),
        solto,
    ]
}

/// Linhas de entidades do tipo `tipo` (ex.: `IFCRELAGGREGATES`).
fn linhas<'a>(ifc: &'a str, tipo: &str) -> Vec<&'a str> {
    let marca = format!("={tipo}(");
    ifc.lines().filter(|l| l.contains(&marca)).collect()
}

/// Id STEP da linha (`#12`).
fn id_de(linha: &str) -> &str {
    linha.split('=').next().unwrap_or("").trim()
}

/// Atributos de uma linha, separados por parênteses e vírgulas (o primeiro é o tipo).
fn atributos(linha: &str) -> Vec<&str> {
    linha
        .split(['(', ')', ',', ';'])
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .collect()
}

/// Relações de agregação ou de contenção que listam `alvo`.
fn relacoes_que_listam<'a>(ifc: &'a str, alvo: &str) -> Vec<&'a str> {
    ifc.lines()
        .filter(|l| {
            (l.contains("=IFCRELAGGREGATES(") || l.contains("=IFCRELCONTAINEDINSPATIALSTRUCTURE("))
                && atributos(l).contains(&alvo)
        })
        .collect()
}

/// Id do pavimento de nome `nome`.
fn id_do_pavimento(ifc: &str, nome: &str) -> Option<String> {
    linhas(ifc, "IFCBUILDINGSTOREY")
        .into_iter()
        .find(|l| atributos(l).get(3) == Some(&format!("'{nome}'").as_str()))
        .map(|l| id_de(l).to_owned())
}

/// Nome (texto STEP, com aspas) do elemento que agrega a barra `alvo`.
fn nome_do_hospedeiro(ifc: &str, alvo: &str) -> Option<String> {
    let agregacao = relacoes_que_listam(ifc, alvo)
        .into_iter()
        .find(|l| l.contains("=IFCRELAGGREGATES("))?;
    let hospedeiro = atributos(agregacao).get(5).copied()?;
    let linha = ifc.lines().find(|l| id_de(l) == hospedeiro)?;
    atributos(linha).get(3).map(|n| (*n).to_owned())
}

/// GlobalId de cada entidade (primeiro atributo de 22 caracteres).
fn guids_do_arquivo(ifc: &str) -> Vec<String> {
    ifc.lines()
        .filter(|l| l.starts_with('#'))
        .filter_map(|l| {
            let (_, resto) = l.split_once("('")?;
            let (guid, _) = resto.split_once('\'')?;
            (guid.len() == 22).then(|| guid.to_owned())
        })
        .collect()
}

#[test]
fn cada_barra_em_uma_relacao_e_cada_conjunto_no_pavimento_certo() {
    for versao in VERSOES {
        let (ifc, _) = exportar_ifc_de_conjuntos(
            &projeto_dois_pavimentos(),
            &conjuntos_mistos(),
            &opcoes_de(versao),
        )
        .expect("ifc");
        let primeiro = id_do_pavimento(&ifc, "Pavimento 1").expect("pavimento 1");
        let barras = linhas(&ifc, "IFCREINFORCINGBAR");
        assert_eq!(barras.len(), 4, "{ifc}");
        for barra in &barras {
            let rel = relacoes_que_listam(&ifc, id_de(barra));
            assert_eq!(rel.len(), 1, "barra {barra} em {rel:?}");
            if let Some(r) = rel.first()
                && r.contains("=IFCRELCONTAINEDINSPATIALSTRUCTURE(")
            {
                assert_eq!(atributos(r).last().copied(), Some(primeiro.as_str()), "{r}");
            }
        }
        // Peça por nome, peça pela posição (2º pavimento), grupo com acento.
        // Atributos da barra: [0] id e tipo, [1] GUID, [2] dono, [3] posição, [8] tag (chave).
        let por_nome = barras
            .iter()
            .find(|b| atributos(b).get(3) == Some(&"'N1'"))
            .map(|b| id_de(b).to_owned())
            .expect("barra N1");
        assert_eq!(nome_do_hospedeiro(&ifc, &por_nome).as_deref(), Some("'L1'"));
        let grupos = linhas(&ifc, "IFCELEMENTASSEMBLY");
        assert_eq!(grupos.len(), 1, "{ifc}");
        for grupo in grupos {
            let contido: Vec<&str> = relacoes_que_listam(&ifc, id_de(grupo))
                .into_iter()
                .filter(|l| l.contains("=IFCRELCONTAINEDINSPATIALSTRUCTURE("))
                .collect();
            assert_eq!(contido.len(), 1, "grupo {grupo}");
            assert_eq!(
                contido.first().and_then(|l| atributos(l).last().copied()),
                Some(primeiro.as_str())
            );
        }
    }
}

#[test]
fn peca_pela_posicao_no_segundo_pavimento_e_grupo_com_acento() {
    for versao in VERSOES {
        let (ifc, resumo) = exportar_ifc_de_conjuntos(
            &projeto_dois_pavimentos(),
            &conjuntos_mistos(),
            &opcoes_de(versao),
        )
        .expect("ifc");
        assert_eq!(resumo.por_nome, 1);
        assert_eq!(resumo.pela_posicao, 1);
        assert_eq!(resumo.em_grupo, 1);
        assert_eq!(resumo.soltos, 1);
        let pela_posicao = linhas(&ifc, "IFCREINFORCINGBAR")
            .into_iter()
            .find(|b| atributos(b).get(3) == Some(&"'N2'"))
            .map(|b| id_de(b).to_owned())
            .expect("barra N2");
        assert_eq!(
            nome_do_hospedeiro(&ifc, &pela_posicao).as_deref(),
            Some("'L2'"),
            "{ifc}"
        );
    }
}

#[test]
fn guids_unicos_iguais_com_a_ordem_invertida_e_apagar_so_tira() {
    for versao in VERSOES {
        let op = opcoes_de(versao);
        let ida = conjuntos_mistos();
        let mut volta = ida.clone();
        volta.reverse();
        let (a, _) = exportar_ifc_de_conjuntos(&projeto_dois_pavimentos(), &ida, &op).expect("a");
        let (b, _) = exportar_ifc_de_conjuntos(&projeto_dois_pavimentos(), &volta, &op).expect("b");
        let mut guids_a = guids_do_arquivo(&a);
        assert!(guids_a.len() > 10, "{guids_a:?}");
        let total = guids_a.len();
        guids_a.sort();
        guids_a.dedup();
        assert_eq!(guids_a.len(), total, "GUID repetido no arquivo");
        let mut guids_b = guids_do_arquivo(&b);
        guids_b.sort();
        guids_b.dedup();
        assert_eq!(guids_a, guids_b, "GUIDs mudam com a ordem dos conjuntos");
        // Apagar o primeiro conjunto: só saem GUIDs, nenhum novo.
        let (sem_primeiro, _) =
            exportar_ifc_de_conjuntos(&projeto_dois_pavimentos(), &ida[1..], &op).expect("c");
        let mut guids_c = guids_do_arquivo(&sem_primeiro);
        guids_c.sort();
        guids_c.dedup();
        assert!(
            guids_c.iter().all(|g| guids_a.binary_search(g).is_ok()),
            "GUID novo"
        );
        assert!(guids_c.len() < guids_a.len());
    }
}

#[test]
fn peso_total_de_cada_barra_e_o_peso_do_conjunto() {
    for versao in VERSOES {
        let conjuntos = conjuntos_mistos();
        let (ifc, _) =
            exportar_ifc_de_conjuntos(&projeto_dois_pavimentos(), &conjuntos, &opcoes_de(versao))
                .expect("ifc");
        let mut medidos: Vec<f64> = ifc
            .lines()
            .filter_map(|l| {
                l.split_once("'PesoTotal_kg',$,IFCREAL(")
                    .and_then(|(_, r)| r.split_once(')'))
                    .and_then(|(v, _)| v.parse::<f64>().ok())
            })
            .collect();
        let mut esperados: Vec<f64> = conjuntos.iter().map(|c| c.barra.peso_kg).collect();
        medidos.sort_by(f64::total_cmp);
        esperados.sort_by(f64::total_cmp);
        assert_eq!(medidos.len(), esperados.len());
        for (m, e) in medidos.iter().zip(&esperados) {
            assert!((m - e).abs() <= 1e-6 * e.max(1.0), "{m} != {e}");
        }
    }
}

#[test]
fn nome_exato_tem_preferencia_sobre_o_sem_maiusculas() {
    // «L1» e «l1» existem: o digitado «l1» vai para a peça «l1» (exato), não para «L1».
    let duas = ProjetoBim {
        elementos: vec![
            ElementoBim::LajeMacica {
                id: "L1".to_owned(),
                pavimento: "Laje".to_owned(),
                contorno_xy: vec![
                    [O[0], O[1]],
                    [O[0] + 6.0, O[1]],
                    [O[0] + 6.0, O[1] + 4.0],
                    [O[0], O[1] + 4.0],
                ],
                cota_topo: O[2] + 0.3,
                espessura: 0.3,
                material: MaterialConcreto::padrao(),
            },
            ElementoBim::LajeMacica {
                id: "l1".to_owned(),
                pavimento: "Laje".to_owned(),
                contorno_xy: vec![
                    [O[0], O[1]],
                    [O[0] + 6.0, O[1]],
                    [O[0] + 6.0, O[1] + 4.0],
                    [O[0], O[1] + 4.0],
                ],
                cota_topo: O[2] + 0.3,
                espessura: 0.3,
                material: MaterialConcreto::padrao(),
            },
        ],
        ..projeto()
    };
    for versao in VERSOES {
        let conjuntos = vec![
            conjunto("l1", "N1", "M1", 1, 0.5, 1.0),
            conjunto("L1", "N2", "M2", 1, 1.0, 1.0),
        ];
        let (ifc, resumo) =
            exportar_ifc_de_conjuntos(&duas, &conjuntos, &opcoes_de(versao)).expect("ifc");
        assert_eq!(resumo.por_nome, 2);
        assert_eq!(resumo.em_grupo, 0);
        let id_m1 = linhas(&ifc, "IFCREINFORCINGBAR")
            .into_iter()
            .find(|b| b.contains(",'M1','CA-50',"))
            .map(|b| id_de(b).to_owned())
            .expect("barra M1");
        assert_eq!(
            nome_do_hospedeiro(&ifc, &id_m1).as_deref(),
            Some("'l1'"),
            "{ifc}"
        );
    }
}

#[test]
fn nome_com_acento_casa_sem_diferenca_de_maiusculas() {
    let com_acento = ProjetoBim {
        elementos: vec![ElementoBim::LajeMacica {
            id: "VIGA-Ç".to_owned(),
            pavimento: "Laje".to_owned(),
            contorno_xy: vec![
                [O[0], O[1]],
                [O[0] + 6.0, O[1]],
                [O[0] + 6.0, O[1] + 4.0],
                [O[0], O[1] + 4.0],
            ],
            cota_topo: O[2] + 0.3,
            espessura: 0.3,
            material: MaterialConcreto::padrao(),
        }],
        ..projeto()
    };
    for versao in VERSOES {
        let conjuntos = vec![conjunto("viga-ç", "N1", "A1", 1, 0.5, 1.0)];
        let (ifc, resumo) =
            exportar_ifc_de_conjuntos(&com_acento, &conjuntos, &opcoes_de(versao)).expect("ifc");
        assert_eq!(resumo.por_nome, 1, "{ifc}");
        assert_eq!(resumo.em_grupo, 0);
        let barra = linhas(&ifc, "IFCREINFORCINGBAR")
            .first()
            .map(|b| id_de(b).to_owned())
            .expect("barra");
        assert!(nome_do_hospedeiro(&ifc, &barra).is_some_and(|n| n.starts_with("'VIGA-")));
    }
}

#[test]
fn nome_e_chave_com_espacos_nas_pontas_sao_aparados() {
    for versao in VERSOES {
        let conjuntos = vec![conjunto(" L1 ", "N1", " K9 ", 1, 0.5, 1.0)];
        let (ifc, resumo) =
            exportar_ifc_de_conjuntos(&projeto(), &conjuntos, &opcoes_de(versao)).expect("ifc");
        assert_eq!(resumo.por_nome, 1, "{ifc}");
        assert!(guid_da_barra(&ifc, "K9").is_some(), "chave aparada: {ifc}");
    }
}

#[test]
fn grupo_com_maiusculas_tem_o_mesmo_guid_qualquer_que_venha_primeiro() {
    for versao in VERSOES {
        let guid_do_grupo = |ordem: [&str; 2]| {
            let conjuntos: Vec<ConjuntoIfc> = ordem
                .iter()
                .enumerate()
                .map(|(k, nome)| {
                    conjunto(
                        nome,
                        &format!("N{k}"),
                        &format!("G{k}"),
                        1,
                        5.0 + 0.2 * k as f64,
                        1.0,
                    )
                })
                .collect();
            let (ifc, _) =
                exportar_ifc_de_conjuntos(&projeto(), &conjuntos, &opcoes_de(versao)).expect("ifc");
            linhas(&ifc, "IFCELEMENTASSEMBLY")
                .first()
                .and_then(|l| l.split_once("('"))
                .and_then(|(_, r)| r.split_once('\''))
                .map(|(g, _)| g.to_owned())
                .expect("grupo")
        };
        assert_eq!(
            guid_do_grupo(["PL-3", "pl-3"]),
            guid_do_grupo(["pl-3", "PL-3"])
        );
    }
}

#[test]
fn origem_local_inclui_os_eixos_das_barras() {
    // Só armadura (sem peça): a origem sai dos eixos, arredondada para baixo (650 001; 7 000 000).
    let sem_peca = ProjetoBim {
        elementos: Vec::new(),
        ..projeto()
    };
    let conjuntos = vec![conjunto("", "N1", "E1", 1, 0.5, 1.0)];
    let (v4, _) = exportar_ifc_de_conjuntos(&sem_peca, &conjuntos, &opcoes_de(VersaoIfc::Ifc4))
        .expect("ifc4");
    assert!(
        linhas(&v4, "IFCMAPCONVERSION")
            .iter()
            .any(|l| l.contains(",650001.,7000000.,")),
        "{v4}"
    );
    let (v2, _) = exportar_ifc_de_conjuntos(&sem_peca, &conjuntos, &opcoes_de(VersaoIfc::Ifc2x3))
        .expect("ifc2x3");
    assert!(
        v2.contains("'Eastings',$,IFCLENGTHMEASURE(650001.)"),
        "{v2}"
    );
    assert!(
        v2.contains("'Northings',$,IFCLENGTHMEASURE(7000000.)"),
        "{v2}"
    );
}

#[test]
fn id_de_elemento_com_espaco_nas_pontas_liga_a_barra_e_a_taxa() {
    // Elemento «L1 » (com espaço): a barra «L1» e a barra «L1 » são da mesma peça e têm taxa.
    let com_espaco = ProjetoBim {
        elementos: vec![ElementoBim::LajeMacica {
            id: "L1 ".to_owned(),
            pavimento: "Laje".to_owned(),
            contorno_xy: vec![
                [O[0], O[1]],
                [O[0] + 6.0, O[1]],
                [O[0] + 6.0, O[1] + 4.0],
                [O[0], O[1] + 4.0],
            ],
            cota_topo: O[2] + 0.3,
            espessura: 0.3,
            material: MaterialConcreto::padrao(),
        }],
        ..projeto()
    };
    for versao in VERSOES {
        let conjuntos = vec![
            conjunto("L1", "N1", "T1", 1, 0.5, 1.0),
            conjunto("L1 ", "N2", "T2", 1, 1.0, 1.0),
            conjunto("l1", "N3", "T3", 1, 1.5, 1.0),
        ];
        let (ifc, resumo) =
            exportar_ifc_de_conjuntos(&com_espaco, &conjuntos, &opcoes_de(versao)).expect("ifc");
        assert_eq!(resumo.por_nome, 3, "{ifc}");
        assert_eq!(resumo.em_grupo, 0, "{ifc}");
        let taxas = ifc.matches("'TaxaAco_kg_m3',$,IFCREAL(").count();
        assert_eq!(taxas, 3, "{ifc}");
        assert!(!ifc.contains("'TaxaAco_kg_m3',$,IFCREAL(0.)"), "{ifc}");
    }
}

#[test]
fn id_com_espaco_exato_tem_preferencia_sobre_o_sem_maiusculas() {
    // «L1 » (com espaço) e «l1»: o digitado «L1» casa pelo nome exato aparado («L1 »), não fica em grupo.
    let duas = ProjetoBim {
        elementos: vec![
            ElementoBim::LajeMacica {
                id: "L1 ".to_owned(),
                pavimento: "Laje".to_owned(),
                contorno_xy: vec![
                    [O[0], O[1]],
                    [O[0] + 6.0, O[1]],
                    [O[0] + 6.0, O[1] + 4.0],
                    [O[0], O[1] + 4.0],
                ],
                cota_topo: O[2] + 0.3,
                espessura: 0.3,
                material: MaterialConcreto::padrao(),
            },
            ElementoBim::LajeMacica {
                id: "l1".to_owned(),
                pavimento: "Laje".to_owned(),
                contorno_xy: vec![
                    [O[0], O[1]],
                    [O[0] + 6.0, O[1]],
                    [O[0] + 6.0, O[1] + 4.0],
                    [O[0], O[1] + 4.0],
                ],
                cota_topo: O[2] + 0.3,
                espessura: 0.3,
                material: MaterialConcreto::padrao(),
            },
        ],
        ..projeto()
    };
    for versao in VERSOES {
        let conjuntos = vec![conjunto("L1", "N1", "M1", 1, 0.5, 1.0)];
        let (ifc, resumo) =
            exportar_ifc_de_conjuntos(&duas, &conjuntos, &opcoes_de(versao)).expect("ifc");
        assert_eq!(resumo.por_nome, 1, "{ifc}");
        assert_eq!(resumo.em_grupo, 0, "{ifc}");
        let id_m1 = linhas(&ifc, "IFCREINFORCINGBAR")
            .into_iter()
            .find(|b| b.contains(",'M1','CA-50',"))
            .map(|b| id_de(b).to_owned())
            .expect("barra M1");
        assert_eq!(
            nome_do_hospedeiro(&ifc, &id_m1).as_deref(),
            Some("'L1 '"),
            "{ifc}"
        );
    }
}

#[test]
fn chave_repetida_com_espacos_nas_pontas_e_recusada() {
    // «J7» e «J7 » são a mesma chave depois de aparada: a exportação recusa, com a chave na mensagem.
    let repetida = vec![
        conjunto("", "N1", "J7", 1, 0.5, 1.0),
        conjunto("", "N2", " J7 ", 1, 1.0, 1.0),
    ];
    match exportar_ifc_de_conjuntos(&projeto(), &repetida, &opcoes()) {
        Err(ErroBim::ParametroInvalido { mensagem }) => {
            assert!(mensagem.contains("J7"), "{mensagem}");
        }
        outro => panic!("esperava ParametroInvalido, veio {outro:?}"),
    }
}

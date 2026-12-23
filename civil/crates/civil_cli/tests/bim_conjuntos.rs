//! Ida e volta por conjunto (Parte 5A): a lista composta vai para o IFC por conjunto e volta pelo
//! leitor do `aco_lista` com o mesmo N, formato, cotas e eixos. Também: N em conflito (regra
//! antiga, um aviso) e arquivo só com armadura, sem elemento.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::f64::consts::FRAC_PI_2;

use aco_catalogo::formato::{Receita, UsoDobra};
use aco_lista::conjunto::{NovoConjunto, RegistroConjuntos};
use aco_lista::encosto::{Distribuicao, RegraDistribuicao};
use aco_lista::malha::{DirecaoMalha, FacesDaMalha, PedidoMalha, PlanoMalha, armar};
use aco_lista::{Aco, Bitola, ListaDeFerros, ler_ifc_armaduras};
use civil_base::Ponto2;
use civil_bim::{
    AcoTipoBim, BarraBim, ConjuntoIfc, ElementoBim, MaterialConcreto, OpcoesIfc, ProjetoBim,
    VersaoIfc, exportar_ifc_de_conjuntos,
};

/// Origem UTM da sonda (650 000; 7 000 000; cota 100).
const O: [f64; 3] = [650_000.0, 7_000_000.0, 100.0];

/// Lista composta da sonda: duas peças L (a 1ª lançada duas vezes), uma reta e a malha do trapézio.
fn lista_composta() -> ListaDeFerros {
    let mut reg = RegistroConjuntos::default();
    let vazia = ListaDeFerros {
        posicoes: vec![],
        avisos: vec![],
    };
    let mut por = |cotas: Vec<f64>, d: Vec<f64>, n: u32, dx: f64| {
        let nv = NovoConjunto {
            aco: Aco::CA50,
            bitola: Bitola::D10,
            uso: UsoDobra::Barra,
            receita: Receita {
                cotas_cm: cotas,
                desvios_rad: d,
                gancho_inicio: None,
                gancho_fim: None,
            },
            origem_m: [O[0] + 0.5 + dx, O[1] + 0.5, O[2] + 0.1],
            eixo_x: [1.0, 0.0, 0.0],
            eixo_y: [0.0, 0.0, 1.0],
            distribuicao: Distribuicao {
                inicio_cm: 0.0,
                passo_cm: 15.0,
                n,
            },
            cobrimento_cm: 5.0,
        };
        reg.inserir(&vazia, nv).expect("ins")
    };
    por(vec![100.0, 15.0], vec![FRAC_PI_2], 5, 0.0);
    por(vec![95.0, 20.0], vec![FRAC_PI_2], 7, 1.5);
    por(vec![100.0, 15.0], vec![FRAC_PI_2], 4, 2.0);
    por(vec![114.0], vec![], 3, 2.0);
    let dir = |b| DirecaoMalha {
        bitola: b,
        regra: RegraDistribuicao::Espacamento(15.0),
        traspasse_cm: None,
    };
    let ped = PedidoMalha {
        contorno: vec![
            Ponto2::novo(0.0, 0.0),
            Ponto2::novo(600.0, 0.0),
            Ponto2::novo(400.0, 300.0),
            Ponto2::novo(0.0, 300.0),
        ],
        aberturas: vec![],
        aco: Aco::CA50,
        cobrimento_cm: 5.0,
        espessura_cm: 30.0,
        faces: FacesDaMalha::Ambas,
        angulo_rad: None,
        direcao_1: dir(Bitola::D10),
        direcao_2: Some(dir(Bitola::D8)),
        externa_e_a_2: false,
        dobra_na_borda: true,
        dobra_na_abertura: false,
        perna_cm: Some(15.0),
        comprimento_minimo_cm: 30.0,
        emendas_alternadas: true,
    };
    let m = armar(
        &ped,
        &PlanoMalha {
            origem_m: O,
            u: [1.0, 0.0, 0.0],
            v: [0.0, 1.0, 0.0],
            fundo_segue_uxv: true,
        },
    )
    .expect("malha");
    for c in m.conjuntos {
        reg.inserir(&vazia, c.novo).expect("ins malha");
    }
    reg.compor(&vazia, 0.174_532_925_199_432_95)
        .expect("compor")
}

/// Um `ConjuntoIfc` por conjunto da lista composta: cada posição se parte pelos tamanhos
/// `p.conjuntos`, e cada parte leva a sua fatia de eixos. Chave `P<N>-<k>`.
fn conjuntos_da_lista(lista: &ListaDeFerros) -> Vec<ConjuntoIfc> {
    let mut saida = Vec::new();
    for p in &lista.posicoes {
        let tamanhos: Vec<usize> = if p.conjuntos.is_empty() {
            vec![p.eixos.len()]
        } else {
            p.conjuntos
                .iter()
                .map(|t| usize::try_from(*t).unwrap_or(0))
                .collect()
        };
        let mut inicio = 0usize;
        for (k, tamanho) in tamanhos.iter().enumerate() {
            let fim = inicio + tamanho;
            let eixos: Vec<Vec<[f64; 3]>> = p
                .eixos
                .get(inicio..fim)
                .map(<[Vec<[f64; 3]>]>::to_vec)
                .unwrap_or_default();
            inicio = fim;
            let quantidade = u32::try_from(eixos.len()).unwrap_or(0);
            let comprimento_cm = f64::from(p.c_unt_cm);
            saida.push(ConjuntoIfc {
                barra: BarraBim {
                    id_elemento_bim: String::new(),
                    posicao: format!("N{}", p.pos),
                    aco_tipo: if p.aco == Aco::CA50 {
                        AcoTipoBim::Ca50
                    } else {
                        AcoTipoBim::Ca60
                    },
                    bitola_mm: p.bitola.diametro_mm(),
                    quantidade,
                    comprimento_cm,
                    peso_kg: f64::from(quantidade) * comprimento_cm / 100.0
                        * p.bitola.massa_nominal_kg_m(),
                    espacamento_cm: None,
                    eixos,
                },
                chave: format!("P{}-{}", p.pos, k + 1),
                formato: p.formato.clone(),
                parametros_cm: p.parametros_cm.clone(),
            });
        }
    }
    saida
}

fn laje_da_sonda() -> ElementoBim {
    ElementoBim::LajeMacica {
        id: "L1".to_owned(),
        pavimento: "T".to_owned(),
        contorno_xy: vec![
            [O[0], O[1]],
            [O[0] + 6.0, O[1]],
            [O[0] + 4.0, O[1] + 3.0],
            [O[0], O[1] + 3.0],
        ],
        cota_topo: O[2] + 0.3,
        espessura: 0.3,
        material: MaterialConcreto::padrao(),
    }
}

fn projeto_da_sonda() -> ProjetoBim {
    ProjetoBim {
        nome: "sonda".to_owned(),
        autor: "a".to_owned(),
        organizacao: "o".to_owned(),
        elementos: vec![laje_da_sonda()],
    }
}

fn cotas_ordenadas(p: &[(char, i32)]) -> Vec<(char, i32)> {
    let mut v = p.to_vec();
    v.sort_unstable();
    v
}

#[test]
fn ida_e_volta_por_conjunto_devolve_a_lista_posicao_a_posicao() {
    let composta = lista_composta();
    let conjuntos = conjuntos_da_lista(&composta);
    assert_eq!(composta.posicoes.len(), 37, "posições da lista composta");
    assert_eq!(
        composta.posicoes.iter().map(|p| p.quantidade).sum::<u32>(),
        139,
        "barras da lista composta"
    );
    for versao in [VersaoIfc::Ifc4, VersaoIfc::Ifc2x3] {
        let (ifc, _) =
            exportar_ifc_de_conjuntos(&projeto_da_sonda(), &conjuntos, &OpcoesIfc::nova(versao))
                .expect("exportação por conjunto");
        let lida = ler_ifc_armaduras(&ifc).expect("leitura");
        assert_eq!(lida.posicoes.len(), 37, "{versao}: posições");
        assert_eq!(
            lida.posicoes.iter().map(|p| p.quantidade).sum::<u32>(),
            139,
            "{versao}: barras"
        );
        for (a, b) in lida.posicoes.iter().zip(&composta.posicoes) {
            assert_eq!(a.pos, b.pos, "{versao}: N");
            assert_eq!(a.aco, b.aco, "{versao}: aço N{}", b.pos);
            assert_eq!(a.bitola, b.bitola, "{versao}: bitola N{}", b.pos);
            assert_eq!(
                a.quantidade, b.quantidade,
                "{versao}: quantidade N{}",
                b.pos
            );
            assert_eq!(a.c_unt_cm, b.c_unt_cm, "{versao}: C N{}", b.pos);
            assert_eq!(a.formato, b.formato, "{versao}: formato N{}", b.pos);
            assert_eq!(
                cotas_ordenadas(&a.parametros_cm),
                cotas_ordenadas(&b.parametros_cm),
                "{versao}: cotas N{}",
                b.pos
            );
            assert_eq!(a.conjuntos, b.conjuntos, "{versao}: conjuntos N{}", b.pos);
            assert_eq!(a.eixos.len(), b.eixos.len(), "{versao}: eixos N{}", b.pos);
            for (ea, eb) in a.eixos.iter().zip(&b.eixos) {
                assert_eq!(ea.len(), eb.len(), "{versao}: pontos do eixo N{}", b.pos);
                for (pa, pb) in ea.iter().zip(eb) {
                    for k in 0..3 {
                        assert!(
                            (pa[k] - pb[k]).abs() <= 1e-6,
                            "{versao}: eixo N{} {pa:?} != {pb:?}",
                            b.pos
                        );
                    }
                }
            }
        }
    }
}

fn barra_de_teste(posicao: &str, comprimento_cm: f64, y: f64) -> BarraBim {
    BarraBim {
        id_elemento_bim: String::new(),
        posicao: posicao.to_owned(),
        aco_tipo: AcoTipoBim::Ca50,
        bitola_mm: 10.0,
        quantidade: 1,
        comprimento_cm,
        peso_kg: BarraBim::peso_teorico_kg(10.0, 1, comprimento_cm),
        espacamento_cm: None,
        eixos: vec![vec![
            [O[0] + 1.0, O[1] + y, O[2] + 0.15],
            [O[0] + 1.0 + comprimento_cm / 100.0, O[1] + y, O[2] + 0.15],
        ]],
    }
}

fn conjunto_com(posicao: &str, chave: &str, comprimento_cm: f64, y: f64) -> ConjuntoIfc {
    ConjuntoIfc {
        barra: barra_de_teste(posicao, comprimento_cm, y),
        chave: chave.to_owned(),
        formato: "U".to_owned(),
        parametros_cm: vec![('a', 30), ('b', 40)],
    }
}

#[test]
fn n_em_conflito_vira_regra_antiga_com_um_aviso() {
    // Dois conjuntos N1 com as mesmas cotas, mas comprimentos diferentes (C 420 e C 380).
    let conjuntos = vec![
        conjunto_com("N1", "C1", 420.0, 0.5),
        conjunto_com("N1", "C2", 380.0, 0.7),
    ];
    let (ifc, _) = exportar_ifc_de_conjuntos(
        &projeto_da_sonda(),
        &conjuntos,
        &OpcoesIfc::nova(VersaoIfc::Ifc4),
    )
    .expect("exportação");
    let lida = ler_ifc_armaduras(&ifc).expect("leitura");
    assert_eq!(lida.avisos.len(), 1, "{:?}", lida.avisos);
    assert!(lida.avisos.first().is_some_and(|a| a.starts_with("N1 ")));
    assert_eq!(
        lida.posicoes.len(),
        2,
        "regra antiga: uma posição por comprimento"
    );
}

#[test]
fn so_armadura_sem_elemento_relê_igual_e_fica_no_pavimento_armaduras() {
    let conjuntos = vec![
        conjunto_com("N1", "A-1", 420.0, 0.5),
        conjunto_com("N2", "A-2", 300.0, 0.8),
    ];
    let projeto = ProjetoBim {
        elementos: Vec::new(),
        ..projeto_da_sonda()
    };
    for versao in [VersaoIfc::Ifc4, VersaoIfc::Ifc2x3] {
        let (ifc, resumo) =
            exportar_ifc_de_conjuntos(&projeto, &conjuntos, &OpcoesIfc::nova(versao))
                .expect("exportação só armadura");
        assert!(ifc.contains("'Armaduras'"), "{versao}");
        assert_eq!(resumo.soltos, 2, "{versao}");
        let lida = ler_ifc_armaduras(&ifc).expect("leitura");
        assert!(lida.avisos.is_empty(), "{versao}: {:?}", lida.avisos);
        let posicoes: Vec<(u32, u32, u32)> = lida
            .posicoes
            .iter()
            .map(|p| (p.pos, p.quantidade, p.c_unt_cm))
            .collect();
        assert_eq!(posicoes, vec![(1, 1, 420), (2, 1, 300)], "{versao}");
    }
}

/// Textos de formato ruins (sonda `c`): acento, `\`, CJK, plano suplementar, escape literal, apóstrofo,
/// aspas, `(`, `;` e `#`, e o texto `''`. Cada um vai num conjunto com N próprio.
const TEXTOS_DE_FORMATO: [&str; 11] = [
    "Formato do vergalhão 8",
    "Bloco nº 3 — ação",
    "a\\b",
    "日本",
    "𝛀",
    "\\X2\\00E3\\X0\\",
    "L'1",
    "fim'",
    "\"q\"",
    "(x,y);#5",
    "''",
];

#[test]
fn formatos_com_texto_ruim_voltam_iguais_nos_dois_esquemas() {
    for versao in [VersaoIfc::Ifc4, VersaoIfc::Ifc2x3] {
        let conjuntos: Vec<ConjuntoIfc> = TEXTOS_DE_FORMATO
            .iter()
            .enumerate()
            .map(|(k, texto)| {
                let mut c = conjunto_com(
                    &format!("N{}", k + 1),
                    &format!("T{}", k + 1),
                    200.0 + k as f64,
                    0.5 + 0.05 * k as f64,
                );
                c.formato = (*texto).to_owned();
                c.parametros_cm = vec![('a', 200), ('b', 0)];
                c
            })
            .collect();
        let (ifc, _) =
            exportar_ifc_de_conjuntos(&projeto_da_sonda(), &conjuntos, &OpcoesIfc::nova(versao))
                .expect("ida");
        let primeira = ler_ifc_armaduras(&ifc).expect("leitura");
        let formatos_1: Vec<String> = primeira
            .posicoes
            .iter()
            .map(|p| p.formato.clone())
            .collect();
        assert_eq!(formatos_1, TEXTOS_DE_FORMATO, "{versao}");
        assert!(
            primeira.avisos.is_empty(),
            "{versao}: {:?}",
            primeira.avisos
        );

        // Segunda ida e volta: o formato lido vai de novo ao IFC e volta igual à primeira leitura.
        let mut de_novo = conjuntos.clone();
        for (c, f) in de_novo.iter_mut().zip(&formatos_1) {
            c.formato = f.clone();
        }
        let (ifc2, _) =
            exportar_ifc_de_conjuntos(&projeto_da_sonda(), &de_novo, &OpcoesIfc::nova(versao))
                .expect("volta");
        let segunda = ler_ifc_armaduras(&ifc2).expect("leitura 2");
        let formatos_2: Vec<String> = segunda.posicoes.iter().map(|p| p.formato.clone()).collect();
        assert_eq!(formatos_2, formatos_1, "{versao}");
        assert_eq!(segunda.posicoes.len(), primeira.posicoes.len(), "{versao}");
    }
}

#[test]
fn mesmo_n_e_cotas_diferentes_geram_um_aviso_com_a_contagem() {
    // Sonda `l`: dois conjuntos N1 com o mesmo formato e comprimento e cotas diferentes.
    let mut a = conjunto_com("N1", "L1", 200.0, 0.5);
    a.parametros_cm = vec![('a', 185), ('b', 15)];
    let mut b = conjunto_com("N1", "L2", 200.0, 0.7);
    b.parametros_cm = vec![('a', 180), ('b', 20)];
    let (ifc, _) = exportar_ifc_de_conjuntos(
        &projeto_da_sonda(),
        &[a, b],
        &OpcoesIfc::nova(VersaoIfc::Ifc4),
    )
    .expect("exportação");
    let lida = ler_ifc_armaduras(&ifc).expect("leitura");
    assert_eq!(lida.avisos.len(), 1, "{:?}", lida.avisos);
    assert!(
        lida.avisos
            .first()
            .is_some_and(|t| t.starts_with("1 conjunto(s) com cotas")),
        "{:?}",
        lida.avisos
    );
    assert_eq!(lida.posicoes.len(), 1);
    assert_eq!(
        lida.posicoes.first().map(|p| p.parametros_cm.clone()),
        Some(vec![('A', 185), ('B', 15)])
    );
}

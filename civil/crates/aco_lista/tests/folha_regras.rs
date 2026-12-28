//! Regras da folha (Parte 7B): casos da tabela de aceite e um sorteio próprio de 200 cenas.
//!
//! Casos: área útil, escala no papel, detalhe alinhado, `mm_para_corte_m`, escala maior que cabe, não
//! cabe, não junta além de 1:50, texto comprido, ver prancha, divide e entradas ruins. Os números
//! esperados vêm do enunciado (selo, protótipo e regras da 7A), não do código.
//!
//! Sorteio: gerador congruente simples (sem dependência nova), 200 cenas. Confere: nada fora da área
//! útil; blocos a pelo menos 8 mm entre si e 5 mm das tabelas; textos das tabelas sem se tocar (0,05
//! mm), texto fora da moldura (0,15 mm) e da barra (0,3 mm); barra fora da moldura (0,5 mm); toda
//! posição uma vez no quadro. Distância texto/barra é medida por amostragem a cada 0,05 mm: a
//! conferência tem folga de 0,03 mm.
//!
//! Arquivo de teste de integração: `expect`, índice e `panic` aqui são asserções.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::f64::consts::{PI, TAU};

use aco_lista::croqui::{Croqui, LadoCroqui};
use aco_lista::folha::{
    AreaOcupada, CorteNaFolha, CorteParaFolha, DetalheDoCorte, DetalhePosto, ErroFolha, Folha,
    FormatoFolha, ItemDobra, OpcaoEscala, PedidoFolha, Tabela, TextoFolha, arranjar_folhas,
    mm_para_corte_m, quadro_de_ferros, quadro_resumo, tabela_de_dobra, tabelas_da_prancha,
};

use aco_lista::prancha::{AcoDaPrancha, AcoDasPranchas, LinhaPrancha};
use aco_lista::{Aco, Bitola, ListaDeFerros, PosicaoLista};

const TOL_CAIXA: f64 = 0.002;
const TOL_DIST: f64 = 0.01;
const SORTEIO_CENAS: u64 = 200;

fn pedido(formato: FormatoFolha, cortes: Vec<CorteParaFolha>, tabelas: Vec<Tabela>) -> PedidoFolha {
    PedidoFolha {
        formato,
        cortes,
        tabelas,
        ocupado: Vec::new(),
    }
}

fn corte(
    titulo: &str,
    opcoes: &[(f64, [f64; 4])],
    detalhes: Vec<DetalheDoCorte>,
) -> CorteParaFolha {
    CorteParaFolha {
        titulo: titulo.to_string(),
        opcoes: opcoes
            .iter()
            .map(|(d, c)| OpcaoEscala {
                denominador: *d,
                caixa_m: *c,
            })
            .collect(),
        detalhes,
    }
}

/// Croqui de uma barra reta de `(x0, y0)` a `(x1, y1)` em cm, com cota inteira.
fn barra_reta(x0: f64, y0: f64, x1: f64, y1: f64) -> Croqui {
    let comp = (x1 - x0).hypot(y1 - y0);
    let (dx, dy) = ((x1 - x0) / comp, (y1 - y0) / comp);
    Croqui {
        pontos: vec![[x0, y0], [x1, y1]],
        lados: vec![LadoCroqui {
            inicio: [x0, y0],
            fim: [x1, y1],
            normal: [-dy, dx],
            cota_cm: comp,
            cota_inteira: comp.round() as u32,
            gancho: false,
            repetida: false,
        }],
        giros_rad: Vec::new(),
        raios_cm: Vec::new(),
        comprimento_cm: 0.0,
    }
}

fn textos_da_folha(folhas: &[Folha]) -> Vec<String> {
    folhas
        .iter()
        .flat_map(|f| f.tabelas.iter())
        .flat_map(|t| t.textos.iter())
        .map(|t| t.texto.clone())
        .collect()
}

#[test]
fn area_util_do_selo_em_a1_e_a3() {
    let a1 = FormatoFolha::A1.area_util_mm();
    let a3 = FormatoFolha::A3.area_util_mm();
    assert!(
        a1.iter()
            .zip([25.0, 45.0, 831.0, 584.0])
            .all(|(x, y)| exato(*x, y)),
        "A1: {a1:?}"
    );
    assert!(
        a3.iter()
            .zip([25.0, 45.0, 410.0, 287.0])
            .all(|(x, y)| exato(*x, y)),
        "A3: {a3:?}"
    );
}

#[test]
fn escala_no_papel_de_5_metros_a_1_50_tem_janela_de_104_mm() {
    let p = pedido(
        FormatoFolha::A1,
        vec![corte("", &[(50.0, [0.0, 0.0, 5.0, 3.0])], Vec::new())],
        Vec::new(),
    );
    let folhas = arranjar_folhas(&p).expect("arranjo");
    let c = &folhas[0].cortes[0];
    let largura = c.janela_mm[2] - c.janela_mm[0];
    assert!((largura - 104.0).abs() <= 1e-9, "janela de {largura} mm");
}

#[test]
fn detalhe_deitado_nao_e_deslocado_em_x_e_o_de_pe_nao_em_y() {
    // Corte de 10 × 6 m a 1:50. N96 deitada em u = 50 a 444 cm; de pé em u = 300 cm, v = 50 a 444 cm.
    let deitada = barra_reta(50.0, 300.0, 444.0, 300.0);
    let de_pe = barra_reta(300.0, 50.0, 300.0, 444.0);
    let detalhes = vec![
        DetalheDoCorte {
            croqui: deitada,
            diametro_cm: 1.25,
            etiqueta: "N96 Ø12.5 mm C/15 cm C=500 cm".to_string(),
        },
        DetalheDoCorte {
            croqui: de_pe,
            diametro_cm: 1.25,
            etiqueta: "N97 Ø12.5 mm C/15 cm C=500 cm".to_string(),
        },
    ];
    let p = pedido(
        FormatoFolha::A1,
        vec![corte("", &[(50.0, [0.0, 0.0, 10.0, 6.0])], detalhes)],
        Vec::new(),
    );
    let folhas = arranjar_folhas(&p).expect("arranjo");
    let dets = &folhas[0].cortes[0].detalhes;
    assert_eq!(dets.len(), 2, "os dois detalhes cabem");
    let deitada_pos = dets.iter().find(|d| d.indice == 0).expect("deitada");
    let de_pe_pos = dets.iter().find(|d| d.indice == 1).expect("de pé");
    assert!(
        exato(deitada_pos.deslocamento_mm[0], 0.0),
        "deitada: dx {}",
        deitada_pos.deslocamento_mm[0]
    );
    assert!(
        exato(de_pe_pos.deslocamento_mm[1], 0.0),
        "de pé: dy {}",
        de_pe_pos.deslocamento_mm[1]
    );
}

#[test]
fn mm_para_corte_m_converte_100_mm_a_1_50_em_5_metros() {
    let m = mm_para_corte_m([100.0, 0.0], 50.0);
    assert!((m[0] - 5.0).abs() <= 1e-12, "u = {}", m[0]);
    assert!(m[1].abs() <= 1e-12, "v = {}", m[1]);
}

#[test]
fn escala_maior_que_cabe_e_a_de_1_20() {
    let p = pedido(
        FormatoFolha::A1,
        vec![corte(
            "",
            &[
                (20.0, [0.0, 0.0, 5.0, 3.0]),
                (25.0, [0.0, 0.0, 5.0, 3.0]),
                (50.0, [0.0, 0.0, 5.0, 3.0]),
                (75.0, [0.0, 0.0, 5.0, 3.0]),
                (100.0, [0.0, 0.0, 5.0, 3.0]),
            ],
            Vec::new(),
        )],
        Vec::new(),
    );
    let folhas = arranjar_folhas(&p).expect("arranjo");
    assert!(
        exato(folhas[0].cortes[0].denominador, 20.0),
        "escala {}",
        folhas[0].cortes[0].denominador
    );
}

#[test]
fn corte_de_30_metros_nao_cabe_na_a3_a_1_50() {
    let p = pedido(
        FormatoFolha::A3,
        vec![corte("", &[(50.0, [0.0, 0.0, 30.0, 3.0])], Vec::new())],
        Vec::new(),
    );
    match arranjar_folhas(&p) {
        Err(ErroFolha::NaoCabe {
            corte,
            largura_mm,
            altura_mm,
        }) => {
            assert_eq!(corte, 0);
            assert!((largura_mm - 604.0).abs() <= 1e-6, "largura {largura_mm}");
            assert!((altura_mm - 69.5).abs() <= 1e-6, "altura {altura_mm}");
        }
        outro => panic!("esperava NaoCabe, veio {outro:?}"),
    }
}

#[test]
fn dois_cortes_que_so_ficam_juntos_em_1_75_vao_em_duas_folhas_a_1_50() {
    // Cada corte: 22 × 14 m. A 1:50 (440 × 280 mm) não cabem juntos na A1; a 1:75 caberiam, mas juntar
    // não passa de 1:50.
    let op = [
        (50.0, [0.0, 0.0, 22.0, 14.0]),
        (75.0, [0.0, 0.0, 22.0, 14.0]),
    ];
    let p = pedido(
        FormatoFolha::A1,
        vec![corte("A", &op, Vec::new()), corte("B", &op, Vec::new())],
        Vec::new(),
    );
    let folhas = arranjar_folhas(&p).expect("arranjo");
    assert_eq!(folhas.len(), 2, "duas folhas");
    for f in &folhas {
        assert_eq!(f.cortes.len(), 1, "um corte por folha");
        assert!(
            exato(f.cortes[0].denominador, 50.0),
            "cada um na sua maior escala"
        );
    }
}

#[test]
fn obs_com_20_pranchas_ocupa_ate_4_linhas_e_termina_em_reticencias() {
    let nomes: Vec<String> = (1..=20).map(|i| format!("Folha{i}")).collect();
    let obs = format!("ver pranchas {}", nomes.join(", "));
    let linha = [
        "N1".to_string(),
        "12,5".to_string(),
        "1".to_string(),
        "10".to_string(),
        "10".to_string(),
        obs,
    ];
    let p = pedido(
        FormatoFolha::A1,
        Vec::new(),
        vec![quadro_de_ferros(&[linha])],
    );
    let folhas = arranjar_folhas(&p).expect("arranjo");
    let textos = &folhas[0].tabelas[0].textos;
    let x_obs = folhas[0].tabelas[0].caixa_mm[0] + 82.0 + 1.0;
    let linhas_obs: Vec<&TextoFolha> = textos
        .iter()
        .filter(|t| (t.ponto[0] - x_obs).abs() <= 0.01 && t.texto != "OBS.")
        .collect();
    assert!(
        !linhas_obs.is_empty() && linhas_obs.len() <= 4,
        "linhas da OBS: {}",
        linhas_obs.len()
    );
    let ultima = linhas_obs.last().expect("ao menos uma linha");
    assert!(
        ultima.texto.ends_with('…'),
        "última linha: {}",
        ultima.texto
    );
}

/// Posição de aço com `quantidade` barras de `c_unt_cm`, sem eixo (pelo nº `pos`).
fn posicao(pos: u32, quantidade: u32, c_unt_cm: u32) -> PosicaoLista {
    PosicaoLista {
        pos,
        aco: Aco::CA50,
        bitola: Bitola::D12_5,
        quantidade,
        c_unt_cm,
        formato: "00".to_owned(),
        parametros_cm: vec![('A', c_unt_cm as i32)],
        avulsa: false,
        ajustada: false,
        quant_modelo: None,
        c_unt_modelo_cm: None,
        bitola_modelo: None,
        eixos: Vec::new(),
        conjuntos: Vec::new(),
    }
}

fn aco_de(pranchas: Vec<AcoDaPrancha>) -> AcoDasPranchas {
    AcoDasPranchas {
        pranchas,
        sobra: ListaDeFerros::default(),
        conjuntos_sem_prancha: 0,
        avisos: Vec::new(),
    }
}

fn prancha(nome: &str, posicoes: Vec<PosicaoLista>, linhas: Vec<LinhaPrancha>) -> AcoDaPrancha {
    AcoDaPrancha {
        nome: nome.to_string(),
        lista: ListaDeFerros {
            posicoes,
            avisos: Vec::new(),
        },
        linhas,
    }
}

#[test]
fn conjunto_de_21_barras_mostrado_em_duas_pranchas_so_conta_na_primeira() {
    let completa = ListaDeFerros {
        posicoes: vec![posicao(96, 21, 500)],
        avisos: Vec::new(),
    };
    let aco = aco_de(vec![
        prancha(
            "ARM-01",
            vec![posicao(96, 21, 500)],
            vec![LinhaPrancha {
                pos: 96,
                quantidade: 21,
                ver: Vec::new(),
                barras_sem_prancha: 0,
            }],
        ),
        prancha(
            "ARM-02",
            Vec::new(),
            vec![LinhaPrancha {
                pos: 96,
                quantidade: 0,
                ver: vec![0],
                barras_sem_prancha: 0,
            }],
        ),
    ]);
    let t1 = tabelas_da_prancha(&completa, &aco, 0, 0.10).expect("prancha 1");
    let t2 = tabelas_da_prancha(&completa, &aco, 1, 0.10).expect("prancha 2");
    let f1 = arranjar_folhas(&pedido(FormatoFolha::A1, Vec::new(), t1.tabelas)).expect("folha 1");
    let f2 = arranjar_folhas(&pedido(FormatoFolha::A1, Vec::new(), t2.tabelas)).expect("folha 2");
    let x1 = textos_da_folha(&f1);
    let x2 = textos_da_folha(&f2);
    // 1ª prancha: quantidade 21, OBS vazia, dobra e resumo.
    assert!(x1.iter().any(|t| t == "21"), "quantidade 21 na 1ª");
    assert!(!x1.iter().any(|t| t.starts_with("ver")), "OBS vazia na 1ª");
    assert!(x1.iter().any(|t| t == "TABELA DE DOBRA"), "dobra na 1ª");
    assert!(x1.iter().any(|t| t == "RESUMO +10%"), "resumo na 1ª");
    // 2ª prancha: sem quantidade, sem resumo e sem dobra.
    assert_eq!(
        x2.iter().filter(|t| t.as_str() == "-").count(),
        2,
        "dois traços na 2ª"
    );
    assert!(
        x2.join(" ").contains("ver prancha ARM-01"),
        "referência à 1ª prancha na 2ª: {x2:?}"
    );
    assert!(
        !x2.iter().any(|t| t == "TABELA DE DOBRA"),
        "sem dobra na 2ª"
    );
    assert!(
        !x2.iter().any(|t| t.starts_with("RESUMO")),
        "sem resumo na 2ª"
    );
}

#[test]
fn barra_dividida_entre_duas_pranchas_aparece_com_ver_tambem_nas_duas() {
    let completa = ListaDeFerros {
        posicoes: vec![posicao(7, 18, 300)],
        avisos: Vec::new(),
    };
    let aco = aco_de(vec![
        prancha(
            "ARM-01",
            vec![posicao(7, 12, 300)],
            vec![LinhaPrancha {
                pos: 7,
                quantidade: 12,
                ver: vec![1],
                barras_sem_prancha: 0,
            }],
        ),
        prancha(
            "ARM-02",
            vec![posicao(7, 6, 300)],
            vec![LinhaPrancha {
                pos: 7,
                quantidade: 6,
                ver: vec![0],
                barras_sem_prancha: 0,
            }],
        ),
    ]);
    let t1 = tabelas_da_prancha(&completa, &aco, 0, 0.10).expect("prancha 1");
    let t2 = tabelas_da_prancha(&completa, &aco, 1, 0.10).expect("prancha 2");
    let x1 = textos_da_folha(
        &arranjar_folhas(&pedido(FormatoFolha::A1, Vec::new(), t1.tabelas)).expect("f1"),
    );
    let x2 = textos_da_folha(
        &arranjar_folhas(&pedido(FormatoFolha::A1, Vec::new(), t2.tabelas)).expect("f2"),
    );
    // A OBS quebra em linhas: confere o texto corrido, com as linhas juntas por espaço.
    assert!(
        x1.join(" ").contains("ver também prancha ARM-02"),
        "ARM-01 aponta a ARM-02: {x1:?}"
    );
    assert!(
        x2.join(" ").contains("ver também prancha ARM-01"),
        "ARM-02 aponta a ARM-01: {x2:?}"
    );
    assert!(
        x1.iter().any(|t| t == "12") && x2.iter().any(|t| t == "6"),
        "quantidades de cada prancha"
    );
}

#[test]
fn entradas_ruins_devolvem_erro_proprio_sem_panico() {
    let ok_detalhe = || DetalheDoCorte {
        croqui: barra_reta(0.0, 0.0, 100.0, 0.0),
        diametro_cm: 1.0,
        etiqueta: "N1".to_string(),
    };
    let caso = |p: PedidoFolha| arranjar_folhas(&p);

    let nan = pedido(
        FormatoFolha::A1,
        vec![corte("", &[(50.0, [f64::NAN, 0.0, 5.0, 3.0])], Vec::new())],
        Vec::new(),
    );
    assert_eq!(caso(nan).err(), Some(ErroFolha::CorteInvalido(0)));

    let inf = pedido(
        FormatoFolha::A1,
        vec![corte(
            "",
            &[(50.0, [0.0, 0.0, f64::INFINITY, 3.0])],
            Vec::new(),
        )],
        Vec::new(),
    );
    assert_eq!(caso(inf).err(), Some(ErroFolha::CorteInvalido(0)));

    let escala_zero = pedido(
        FormatoFolha::A1,
        vec![corte("", &[(0.0, [0.0, 0.0, 5.0, 3.0])], Vec::new())],
        Vec::new(),
    );
    assert_eq!(caso(escala_zero).err(), Some(ErroFolha::CorteInvalido(0)));

    let croqui_vazio = pedido(
        FormatoFolha::A1,
        vec![corte(
            "",
            &[(50.0, [0.0, 0.0, 5.0, 3.0])],
            vec![DetalheDoCorte {
                croqui: Croqui {
                    pontos: Vec::new(),
                    lados: Vec::new(),
                    giros_rad: Vec::new(),
                    raios_cm: Vec::new(),
                    comprimento_cm: 0.0,
                },
                diametro_cm: 1.0,
                etiqueta: "N1".to_string(),
            }],
        )],
        Vec::new(),
    );
    assert_eq!(
        caso(croqui_vazio).err(),
        Some(ErroFolha::DetalheInvalido {
            corte: 0,
            detalhe: 0
        })
    );

    let ocupado_invertido = PedidoFolha {
        formato: FormatoFolha::A1,
        cortes: vec![corte(
            "",
            &[(50.0, [0.0, 0.0, 5.0, 3.0])],
            vec![ok_detalhe()],
        )],
        tabelas: Vec::new(),
        ocupado: vec![AreaOcupada {
            folha: 0,
            caixa_mm: [700.0, 500.0, 600.0, 400.0],
        }],
    };
    assert_eq!(
        caso(ocupado_invertido).err(),
        Some(ErroFolha::OcupadoInvalido(0))
    );

    let folha_200 = PedidoFolha {
        formato: FormatoFolha::A1,
        cortes: Vec::new(),
        tabelas: Vec::new(),
        ocupado: vec![AreaOcupada {
            folha: 200,
            caixa_mm: [0.0, 0.0, 10.0, 10.0],
        }],
    };
    assert_eq!(caso(folha_200).err(), Some(ErroFolha::OcupadoInvalido(0)));
}

#[test]
fn tabela_de_dobra_sem_itens_nao_tem_corpo() {
    let t = tabela_de_dobra(&[]);
    let p = pedido(FormatoFolha::A1, Vec::new(), vec![t]);
    // Como no protótipo: sem corte e sem tabela desenhada não há folha.
    let folhas = arranjar_folhas(&p).expect("arranjo");
    assert!(
        folhas.iter().all(|f| f.tabelas.is_empty()),
        "tabela sem corpo não é desenhada"
    );
}

#[test]
fn dobra_com_barra_sem_desenho_escreve_o_motivo() {
    let itens = vec![ItemDobra {
        etiqueta: "N1 Ø8 mm C=100 cm".to_string(),
        croqui: Err("barra não plana: sem desenho, cotas 12, 30 cm".to_string()),
    }];
    let p = pedido(FormatoFolha::A1, Vec::new(), vec![tabela_de_dobra(&itens)]);
    let folhas = arranjar_folhas(&p).expect("arranjo");
    let x = textos_da_folha(&folhas);
    assert!(
        x.iter().any(|t| t.starts_with("barra não plana")),
        "motivo na célula: {x:?}"
    );
}

/// Igualdade exata de floats (sem `==`): só admite a mesma medida.
fn exato(a: f64, b: f64) -> bool {
    (a - b).abs() < f64::MIN_POSITIVE
}

/// Igualdade de medidas de papel com 1 µm de folga (sem `==`).
fn mm_iguais(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// Um corte 1:50 de caixa 5 × 3 m, com os detalhes dados, posto na folha A1 (o primeiro corte da primeira folha).
fn corte_1_50(detalhes: Vec<DetalheDoCorte>) -> CorteNaFolha {
    let p = pedido(
        FormatoFolha::A1,
        vec![corte("", &[(50.0, [0.0, 0.0, 5.0, 3.0])], detalhes)],
        Vec::new(),
    );
    let mut folhas = arranjar_folhas(&p).expect("arranjo");
    folhas.remove(0).cortes.remove(0)
}

/// Barra de 1,25 cm de diâmetro com uma etiqueta curta, em 1:50.
fn barra_com_etiqueta(c: Croqui, etiqueta: &str) -> DetalheDoCorte {
    DetalheDoCorte {
        croqui: c,
        diametro_cm: 1.25,
        etiqueta: etiqueta.to_string(),
    }
}

/// Caixa (mm, do corte) do detalhe sem a etiqueta: os pontos com meio diâmetro e os textos que não são a etiqueta.
fn caixa_sem_etiqueta(d: &DetalhePosto, etiqueta: &str) -> [f64; 4] {
    let meia = 1.25 * 10.0 / 50.0 / 2.0;
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    let mut junta = |x: f64, y: f64| {
        b[0] = b[0].min(x);
        b[1] = b[1].min(y);
        b[2] = b[2].max(x);
        b[3] = b[3].max(y);
    };
    for p in &d.pontos {
        junta(p[0] - meia, p[1] - meia);
        junta(p[0] + meia, p[1] + meia);
    }
    for t in d.textos.iter().filter(|t| t.texto != etiqueta) {
        for c in t.cantos(0.0) {
            junta(c[0], c[1]);
        }
    }
    b
}

#[test]
fn legenda_perto_do_corte_com_detalhes_embaixo() {
    // Duas barras deitadas embaixo; a de x negativo faz o desenho sair da caixa à esquerda.
    let detalhes = vec![
        barra_com_etiqueta(barra_reta(-100.0, 50.0, 300.0, 50.0), "N1"),
        barra_com_etiqueta(barra_reta(200.0, 150.0, 400.0, 150.0), "N2"),
    ];
    let c = corte_1_50(detalhes);
    let d0 = c.detalhes.iter().map(|d| d.caixa_mm[0]).fold(0.0, f64::min);
    let d1 = c
        .detalhes
        .iter()
        .map(|d| d.caixa_mm[1])
        .fold(-5.5, f64::min);
    let j = c.janela_mm;
    // Centro da legenda: 2 mm (margem) + 1 mm (folga) + 3,5/2 mm abaixo da base da caixa, e a borda
    // esquerda da caixa (2 mm de margem da janela).
    assert!(
        mm_iguais(c.legenda.ponto[1], j[1] + 2.0 + (-4.75 - d1)),
        "y {} d1 {d1}",
        c.legenda.ponto[1]
    );
    assert!(
        mm_iguais(c.legenda.ponto[0], j[0] + 2.0 - d0),
        "x {} d0 {d0}",
        c.legenda.ponto[0]
    );
}

#[test]
fn primeiro_detalhe_embaixo_desvia_da_legenda() {
    // Barra deitada com x sobre a legenda (0 a 25,2 mm): a faixa da legenda a desvia, 4 mm abaixo dela.
    let c = corte_1_50(vec![barra_com_etiqueta(
        barra_reta(20.0, 50.0, 200.0, 50.0),
        "N1",
    )]);
    let d = &c.detalhes[0];
    assert!(
        mm_iguais(d.caixa_mm[3], -9.5),
        "topo {} (esperado -9,5)",
        d.caixa_mm[3]
    );
}

#[test]
fn detalhe_embaixo_fora_do_x_da_legenda_fica_4_mm_abaixo_da_base() {
    // Barra a mais de 4 mm à direita do fim da legenda: só a caixa desenhada desvia.
    let c = corte_1_50(vec![barra_com_etiqueta(
        barra_reta(200.0, 50.0, 300.0, 50.0),
        "N1",
    )]);
    let d = &c.detalhes[0];
    assert!(
        mm_iguais(d.caixa_mm[3], -4.0),
        "topo {} (esperado -4)",
        d.caixa_mm[3]
    );
}

#[test]
fn altura_do_bloco_sem_detalhe_e_69_5_mm() {
    // Caixa 5 × 3 m a 1:50: 60 mm de desenho, 4 mm de janela e 5,5 mm da faixa da legenda.
    let c = corte_1_50(Vec::new());
    let b = c.bloco_mm;
    assert!(mm_iguais(b[3] - b[1], 69.5), "altura {}", b[3] - b[1]);
    assert_eq!(c.janela_mm, b, "a janela é o bloco");
}

#[test]
fn a_faixa_da_legenda_conta_para_caber_na_escala() {
    // A3 (242 mm de altura útil). Em 1:50 a caixa tem 235 mm: com a janela dá 239 mm e caberia, mas a faixa da
    // legenda (5,5 mm) leva a 244,5 mm. Vale 1:100 (117,5 + 9,5 = 127 mm).
    let p = pedido(
        FormatoFolha::A3,
        vec![corte(
            "",
            &[
                (50.0, [0.0, 0.0, 5.0, 11.75]),
                (100.0, [0.0, 0.0, 5.0, 11.75]),
            ],
            Vec::new(),
        )],
        Vec::new(),
    );
    let folhas = arranjar_folhas(&p).expect("arranjo");
    let c = &folhas[0].cortes[0];
    assert!(exato(c.denominador, 100.0), "1:{}", c.denominador);
    let b = c.bloco_mm;
    assert!(mm_iguais(b[3] - b[1], 127.0), "altura {}", b[3] - b[1]);
}

#[test]
fn etiqueta_de_barra_de_pe_fica_2_mm_da_caixa() {
    // Barra de pé (mais alta que larga): a etiqueta sai à direita, 2 mm depois da caixa do que vem antes.
    let c = corte_1_50(vec![barra_com_etiqueta(
        barra_reta(300.0, 50.0, 300.0, 250.0),
        "N1",
    )]);
    let d = &c.detalhes[0];
    let et = d.textos.iter().find(|t| t.texto == "N1").expect("etiqueta");
    let esq = et.cantos(0.0).iter().map(|p| p[0]).fold(f64::MAX, f64::min);
    let antes = caixa_sem_etiqueta(d, "N1");
    assert!(mm_iguais(esq - antes[2], 2.0), "folga {}", esq - antes[2]);
}

#[test]
fn etiqueta_de_barra_deitada_fica_2_mm_da_caixa() {
    // Barra deitada: a etiqueta sai embaixo, 2 mm abaixo da caixa do que vem antes.
    let c = corte_1_50(vec![barra_com_etiqueta(
        barra_reta(200.0, 50.0, 300.0, 50.0),
        "N1",
    )]);
    let d = &c.detalhes[0];
    let et = d.textos.iter().find(|t| t.texto == "N1").expect("etiqueta");
    let topo = et.cantos(0.0).iter().map(|p| p[1]).fold(f64::MIN, f64::max);
    let antes = caixa_sem_etiqueta(d, "N1");
    assert!(mm_iguais(antes[1] - topo, 2.0), "folga {}", antes[1] - topo);
}

// ----------------------------------------------------------------------------------------------
// Sorteio próprio: 200 cenas, gerador congruente simples.
// ----------------------------------------------------------------------------------------------

/// Gerador congruente simples (Knuth MMIX), sem dependência nova.
struct Rng(u64);

impl Rng {
    fn novo(semente: u64) -> Self {
        Self(
            semente
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407),
        )
    }
    fn prox(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 11
    }
    /// Número em [0, 1).
    fn f(&mut self) -> f64 {
        (self.prox() as f64) / ((1u64 << 53) as f64)
    }
    fn entre(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.f()
    }
    /// Inteiro em [0, n), com n > 0.
    fn ate(&mut self, n: usize) -> usize {
        (self.prox() % (n as u64)) as usize
    }
}

/// Croqui aleatório de 1 a 3 lados retos, com giros entre eles, deslocado para `origem` (cm).
fn croqui_aleatorio(rng: &mut Rng, origem: [f64; 2]) -> Croqui {
    let n = 1 + rng.ate(3);
    let mut ang = rng.entre(0.0, TAU);
    let (mut x, mut y) = (origem[0], origem[1]);
    let mut pontos = vec![[x, y]];
    let mut lados = Vec::new();
    let mut giros = Vec::new();
    let mut ang_ant: Option<f64> = None;
    for _ in 0..n {
        if let Some(a0) = ang_ant {
            let mut t = ang - a0;
            if t > PI {
                t -= TAU;
            }
            if t < -PI {
                t += TAU;
            }
            giros.push(t);
        }
        let comp = rng.entre(20.0, 400.0);
        let (dx, dy) = (ang.cos(), ang.sin());
        let (x1, y1) = (x + dx * comp, y + dy * comp);
        lados.push(LadoCroqui {
            inicio: [x, y],
            fim: [x1, y1],
            normal: [-dy, dx],
            cota_cm: comp,
            cota_inteira: comp.round().max(1.0) as u32,
            gancho: false,
            repetida: false,
        });
        pontos.push([x1, y1]);
        x = x1;
        y = y1;
        ang_ant = Some(ang);
        ang += rng.entre(-PI, PI) * 0.6;
    }
    let raios = vec![0.0; giros.len()];
    Croqui {
        pontos,
        lados,
        giros_rad: giros,
        raios_cm: raios,
        comprimento_cm: 0.0,
    }
}

/// Distância entre duas caixas alinhadas aos eixos (0 se encostam ou se cruzam).
fn dist_caixas(a: &[f64; 4], b: &[f64; 4]) -> f64 {
    let dx = (b[0] - a[2]).max(a[0] - b[2]).max(0.0);
    let dy = (b[1] - a[3]).max(a[1] - b[3]).max(0.0);
    dx.hypot(dy)
}

/// Distância de um ponto a um segmento.
fn dist_ponto_segmento(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (vx, vy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = vx * vx + vy * vy;
    let t = if len2 > 0.0 {
        (((p[0] - a[0]) * vx + (p[1] - a[1]) * vy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - (a[0] + vx * t)).hypot(p[1] - (a[1] + vy * t))
}

/// Distância de um ponto a um quadrilátero convexo (0 se está dentro).
fn dist_ponto_quad(p: [f64; 2], q: &[[f64; 2]; 4]) -> f64 {
    let mut tem_pos = false;
    let mut tem_neg = false;
    for i in 0..4 {
        let a = q[i];
        let b = q[(i + 1) % 4];
        let cruz = (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
        tem_pos |= cruz > 0.0;
        tem_neg |= cruz < 0.0;
    }
    if !(tem_pos && tem_neg) {
        return 0.0;
    }
    (0..4)
        .map(|i| dist_ponto_segmento(p, q[i], q[(i + 1) % 4]))
        .fold(f64::INFINITY, f64::min)
}

/// Distância entre dois segmentos (0 se se cruzam).
fn dist_seg_seg(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> f64 {
    let orient = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
        (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
    };
    let (o1, o2) = (orient(a, b, c), orient(a, b, d));
    let (o3, o4) = (orient(c, d, a), orient(c, d, b));
    if o1 * o2 < 0.0 && o3 * o4 < 0.0 {
        return 0.0;
    }
    [
        dist_ponto_segmento(a, c, d),
        dist_ponto_segmento(b, c, d),
        dist_ponto_segmento(c, a, b),
        dist_ponto_segmento(d, a, b),
    ]
    .into_iter()
    .fold(f64::INFINITY, f64::min)
}

/// Distância exata entre dois quadriláteros convexos (0 se se tocam ou se sobrepõem).
fn dist_quad_quad(a: &[[f64; 2]; 4], b: &[[f64; 2]; 4]) -> f64 {
    let mut m = f64::INFINITY;
    for i in 0..4 {
        for j in 0..4 {
            m = m.min(dist_seg_seg(a[i], a[(i + 1) % 4], b[j], b[(j + 1) % 4]));
        }
    }
    for p in a {
        m = m.min(dist_ponto_quad(*p, b));
    }
    for p in b {
        m = m.min(dist_ponto_quad(*p, a));
    }
    m
}

/// Distância exata de um segmento a um quadrilátero convexo (0 se toca ou entra).
fn dist_seg_quad(a: [f64; 2], b: [f64; 2], q: &[[f64; 2]; 4]) -> f64 {
    let mut m = dist_ponto_quad(a, q).min(dist_ponto_quad(b, q));
    for i in 0..4 {
        m = m.min(dist_seg_seg(a, b, q[i], q[(i + 1) % 4]));
    }
    m
}

/// Distância exata de uma polilinha a um quadrilátero (texto), em mm.
fn dist_polilinha_quad(pts: &[[f64; 2]], q: &[[f64; 2]; 4]) -> f64 {
    match pts {
        [] => f64::INFINITY,
        [p] => dist_ponto_quad(*p, q),
        _ => pts
            .windows(2)
            .filter_map(|w| match w {
                [a, b] => Some(dist_seg_quad(*a, *b, q)),
                _ => None,
            })
            .fold(f64::INFINITY, f64::min),
    }
}

/// Distância exata de uma polilinha a um segmento da moldura, em mm.
fn dist_polilinha_seg(pts: &[[f64; 2]], seg: &[[f64; 2]; 2]) -> f64 {
    match pts {
        [] => f64::INFINITY,
        [p] => dist_ponto_segmento(*p, seg[0], seg[1]),
        _ => pts
            .windows(2)
            .filter_map(|w| match w {
                [a, b] => Some(dist_seg_seg(*a, *b, seg[0], seg[1])),
                _ => None,
            })
            .fold(f64::INFINITY, f64::min),
    }
}

/// Confere, numa folha, as regras do sorteio que valem por folha: área útil, distância entre blocos e
/// tabelas, textos da tabela entre si, texto fora da moldura e da barra, barra fora da moldura.
fn confere_folha(reg: [f64; 4], f: &Folha) -> Result<Vec<usize>, String> {
    let dentro = |c: &[f64; 4]| {
        c[0] >= reg[0] - TOL_CAIXA
            && c[1] >= reg[1] - TOL_CAIXA
            && c[2] <= reg[2] + TOL_CAIXA
            && c[3] <= reg[3] + TOL_CAIXA
    };
    let mut caixas: Vec<([f64; 4], bool, String)> = Vec::new();
    let mut cortes = Vec::new();
    for c in &f.cortes {
        if !dentro(&c.bloco_mm) {
            return Err(format!("bloco do corte {} fora da área útil", c.corte));
        }
        cortes.push(c.corte);
        caixas.push((c.bloco_mm, true, format!("corte {}", c.corte)));
    }
    for (k, t) in f.tabelas.iter().enumerate() {
        if !dentro(&t.caixa_mm) {
            return Err(format!("tabela {k} fora da área útil"));
        }
        caixas.push((t.caixa_mm, false, format!("tabela {k}")));
    }
    // Blocos a 8 mm entre si; blocos e tabelas, e tabelas entre si, a 5 mm.
    for (i, (a, ca, na)) in caixas.iter().enumerate() {
        for (b, cb, nb) in caixas.iter().take(i) {
            let minimo = if *ca && *cb { 8.0 } else { 5.0 };
            let d = dist_caixas(a, b);
            if d < minimo - TOL_DIST {
                return Err(format!("{na} e {nb} a {d:.3} mm (mínimo {minimo})"));
            }
        }
    }
    // Textos de cada tabela: sem se tocar, fora da moldura e fora da barra.
    for t in &f.tabelas {
        let quads: Vec<[[f64; 2]; 4]> = t.textos.iter().map(|x| x.cantos(0.0)).collect();
        for (i, a) in quads.iter().enumerate() {
            for (j, b) in quads.iter().enumerate().take(i) {
                let d = dist_quad_quad(a, b);
                if d < 0.05 {
                    return Err(format!(
                        "textos «{}» e «{}» a {d:.3} mm",
                        t.textos[i].texto, t.textos[j].texto
                    ));
                }
            }
        }
        for tx in &t.textos {
            let q = tx.cantos(0.0);
            for seg in &t.linhas {
                let d = dist_seg_quad(seg[0], seg[1], &q);
                if d < 0.15 {
                    return Err(format!("texto «{}» na moldura ({d:.3} mm)", tx.texto));
                }
            }
            for barra in &t.barras {
                let d = dist_polilinha_quad(barra, &q);
                if d < 0.3 {
                    return Err(format!("texto «{}» sobre a barra ({d:.3} mm)", tx.texto));
                }
            }
        }
        // Barra fora da moldura (0,5 mm).
        for barra in &t.barras {
            for seg in &t.linhas {
                let d = dist_polilinha_seg(barra, seg);
                if d < 0.5 {
                    return Err(format!("barra a {d:.3} mm da moldura"));
                }
            }
        }
    }
    // Texto do detalhe fora da própria barra (0,3 mm).
    for c in &f.cortes {
        for d in &c.detalhes {
            for t in &d.textos {
                let dist = dist_polilinha_quad(&d.pontos, &t.cantos(0.0));
                if dist < 0.3 {
                    return Err(format!(
                        "texto do detalhe {} sobre a barra ({dist:.3} mm)",
                        d.indice
                    ));
                }
            }
        }
    }
    Ok(cortes)
}

#[test]
fn sorteio_de_200_cenas_respeita_as_regras_da_folha() {
    let mut cenas_ok = 0usize;
    let mut nao_cabe = 0usize;
    let mut folhas_total = 0usize;
    for semente in 1..=SORTEIO_CENAS {
        let mut rng = Rng::novo(semente);
        let formato = if rng.ate(2) == 0 {
            FormatoFolha::A1
        } else {
            FormatoFolha::A3
        };
        let g = if formato == FormatoFolha::A1 {
            1.0
        } else {
            0.4
        };
        let n_cortes = rng.ate(6);
        let mut cortes = Vec::new();
        for _ in 0..n_cortes {
            let x = rng.entre(-20.0, 20.0);
            let y = rng.entre(-5.0, 300.0);
            let w = if rng.ate(2) == 0 {
                rng.entre(0.3, 3.0)
            } else {
                rng.entre(1.0, 14.0)
            } * g;
            let h = if rng.ate(2) == 0 {
                rng.entre(0.3, 3.0)
            } else {
                rng.entre(1.0, 14.0)
            } * g;
            let escalas: &[f64] = match rng.ate(4) {
                0 => &[50.0],
                1 => &[25.0],
                2 => &[20.0, 25.0, 50.0, 75.0, 100.0],
                _ => &[75.0],
            };
            let opcoes: Vec<OpcaoEscala> = escalas
                .iter()
                .map(|e| {
                    let m = e * 0.0025 * (1 + rng.ate(8)) as f64;
                    OpcaoEscala {
                        denominador: *e,
                        caixa_m: [x - m, y - m, x + w + m, y + h + m],
                    }
                })
                .collect();
            let n_det = [0usize, 1, 3, 8][rng.ate(4)];
            let mut detalhes = Vec::new();
            for k in 0..n_det {
                // Croqui no corte: origem sorteada dentro da caixa (cm).
                let ox = rng.entre(0.0, w * 100.0);
                let oy = rng.entre(0.0, h * 100.0);
                let croqui = croqui_aleatorio(&mut rng, [ox, oy]);
                detalhes.push(DetalheDoCorte {
                    croqui,
                    diametro_cm: [0.63, 0.8, 1.0, 1.25, 1.6, 2.0, 3.2][rng.ate(7)],
                    etiqueta: format!("N{} Ø{} mm C/15 cm C={} cm", k + 1, 10, 200 + k),
                });
            }
            cortes.push(CorteParaFolha {
                titulo: ["", "CORTE A", "SEÇÃO NO MEIO DO VÃO"][rng.ate(3)].to_string(),
                opcoes,
                detalhes,
            });
        }
        let n_itens = [0usize, 1, 2, 5, 12, 40][rng.ate(6)];
        let mut itens = Vec::new();
        let mut quadro = Vec::new();
        let mut resumo = Vec::new();
        let mut posicoes = Vec::new();
        for k in 0..n_itens {
            let pos = (k + 1) as u32;
            posicoes.push(pos);
            let croqui = if rng.f() < 0.08 {
                Err(format!(
                    "barra não plana: sem desenho, cotas {} cm",
                    100 + k
                ))
            } else {
                Ok(croqui_aleatorio(&mut rng, [0.0, 0.0]))
            };
            itens.push(ItemDobra {
                etiqueta: format!("N{pos} Ø8 mm C=100 cm"),
                croqui,
            });
            let obs = ["", "VAR.", "ver prancha ARM-03"][rng.ate(3)].to_string();
            quadro.push([
                format!("N{pos}"),
                "12,5".to_string(),
                format!("{}", 1 + rng.ate(10)),
                format!("{}", 10 + rng.ate(1100)),
                format!("{}", 10 + rng.ate(9000)),
                obs,
            ]);
        }
        if n_itens > 0 {
            resumo.push([
                "CA-50".to_string(),
                "12,5".to_string(),
                "1234,56".to_string(),
                "1218,10".to_string(),
            ]);
        }
        let mut tabelas = vec![tabela_de_dobra(&itens), quadro_de_ferros(&quadro)];
        if !resumo.is_empty() {
            tabelas.push(quadro_resumo(10, &resumo, "99,99"));
        }
        let pedido = PedidoFolha {
            formato,
            cortes: cortes.clone(),
            tabelas,
            ocupado: Vec::new(),
        };
        let folhas = match arranjar_folhas(&pedido) {
            Ok(f) => f,
            Err(ErroFolha::NaoCabe { .. }) => {
                nao_cabe += 1;
                continue;
            }
            Err(outro) => panic!("cena {semente}: erro inesperado {outro:?}"),
        };
        let reg = formato.area_util_mm();
        let mut vistos: Vec<usize> = Vec::new();
        let mut textos_do_quadro: Vec<String> = Vec::new();
        for f in &folhas {
            folhas_total += 1;
            match confere_folha(reg, f) {
                Ok(c) => vistos.extend(c),
                Err(msg) => panic!("cena {semente}: {msg}"),
            }
            for t in &f.tabelas {
                textos_do_quadro.extend(t.textos.iter().map(|tx| tx.texto.clone()));
            }
        }
        // Toda posição uma vez no quadro (o quadro pode ter colunas em folhas diferentes).
        for p in &posicoes {
            let rotulo = format!("N{p}");
            let n = textos_do_quadro.iter().filter(|t| **t == rotulo).count();
            assert_eq!(n, 1, "cena {semente}: posição {rotulo} no quadro");
        }
        // Todo corte aparece uma vez, e nenhum corte fica sem folha.
        vistos.sort_unstable();
        let esperado: Vec<usize> = (0..cortes.len()).collect();
        assert_eq!(vistos, esperado, "cena {semente}: cortes arranjados");
        cenas_ok += 1;
    }
    assert!(
        cenas_ok >= 150,
        "cenas arranjadas: {cenas_ok} (não cabe: {nao_cabe})"
    );
    assert!(folhas_total >= cenas_ok, "folhas: {folhas_total}");
}

#[test]
fn ocupado_na_folha_199_e_aceito_e_na_200_nao() {
    let com_folha = |folha: usize| PedidoFolha {
        formato: FormatoFolha::A1,
        cortes: Vec::new(),
        tabelas: Vec::new(),
        ocupado: vec![AreaOcupada {
            folha,
            caixa_mm: [0.0, 0.0, 10.0, 10.0],
        }],
    };
    assert!(arranjar_folhas(&com_folha(199)).is_ok());
    assert_eq!(
        arranjar_folhas(&com_folha(200)).err(),
        Some(ErroFolha::OcupadoInvalido(0))
    );
}

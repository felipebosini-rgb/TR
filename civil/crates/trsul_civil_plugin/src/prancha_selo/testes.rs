use super::*;
use crate::prancha_registro::Revisao;

fn obra_longa() -> SeloObra {
    SeloObra {
        cliente: "Cliente de teste com um nome bem comprido para estourar a caixa do campo".into(),
        obra: "Obra de teste com um nome longo que não cabe na caixa da obra".into(),
        projeto: "Projeto de teste".into(),
        responsavel: "Responsável de teste".into(),
        registro: "REG-TESTE".into(),
        projetista: "Projetista de teste".into(),
        visto: "Visto".into(),
        desenhista: "Desenhista".into(),
    }
}

fn prancha(formato: FormatoFolha) -> PranchaGravada {
    PranchaGravada {
        nome: "ARM-01".into(),
        formato,
        cortes: Vec::new(),
        avulsas: false,
        titulo: "Pilar P1 viga contínua de cobertura com nome grande".into(),
        desenho: "AAA.PB.DG-000_R00".into(),
        data: "24/12/2026".into(),
        observacoes: "Observação de teste".into(),
        revisoes: Vec::new(),
        peca: None,
    }
}

fn selo_de(
    obra: &SeloObra,
    p: &PranchaGravada,
    folha: usize,
    total: usize,
) -> (Vec<PecaPapel>, Vec<String>) {
    desenhar_selo(&DadosSelo {
        obra,
        prancha: p.into(),
        escala: "1 : 50",
        folha,
        total,
    })
}

fn textos(pecas: &[PecaPapel]) -> Vec<(String, [f64; 2])> {
    pecas
        .iter()
        .filter_map(|p| match &p.forma {
            FormaPapel::Texto { ponto, valor, .. } => Some((valor.clone(), *ponto)),
            _ => None,
        })
        .collect()
}

fn desloca(p: &PecaPapel, dx: f64) -> PecaPapel {
    let f = |q: [f64; 2]| [q[0] + dx, q[1]];
    let forma = match &p.forma {
        FormaPapel::Linha(a, b) => FormaPapel::Linha(f(*a), f(*b)),
        FormaPapel::Polilinha { pontos, fechada } => FormaPapel::Polilinha {
            pontos: pontos.iter().map(|q| f(*q)).collect(),
            fechada: *fechada,
        },
        FormaPapel::Texto {
            ponto,
            altura,
            angulo,
            valor,
            estilo,
            ancora,
        } => FormaPapel::Texto {
            ponto: f(*ponto),
            altura: *altura,
            angulo: *angulo,
            valor: valor.clone(),
            estilo: *estilo,
            ancora: *ancora,
        },
    };
    PecaPapel {
        camada: p.camada,
        forma,
    }
}

#[test]
fn camadas_e_estilos_como_no_dwg() {
    assert_eq!(CAMADAS.len(), 10);
    let janela = CAMADAS.iter().find(|c| c.nome == C_JANELA).expect("janela");
    assert!(!janela.plota);
    assert_eq!(Estilo::SeloRotulo.nome(), "SELO-01");
    assert_eq!(Estilo::SeloValor.nome(), "SELO-02");
    assert_eq!(Estilo::Prancha.nome(), "ARM-PRANCHA");
}

#[test]
fn selo_a1_e_o_a3_deslocado_421_em_x() {
    let obra = obra_longa();
    let a3 = selo_de(&obra, &prancha(FormatoFolha::A3), 0, 1).0;
    let a1 = selo_de(&obra, &prancha(FormatoFolha::A1), 0, 1).0;
    // Margens são da folha inteira (cada uma com a sua medida); o FORMATO muda de texto.
    let do_selo = |v: &[PecaPapel]| -> Vec<PecaPapel> {
        v.iter()
            .filter(|p| p.camada != C_CYAN && p.camada != C_VERDE)
            .filter(
                |p| !matches!(&p.forma, FormaPapel::Texto { valor, .. } if valor.ends_with(" mm")),
            )
            .cloned()
            .collect()
    };
    let deslocados: Vec<PecaPapel> = do_selo(&a3).iter().map(|p| desloca(p, 421.0)).collect();
    assert_eq!(do_selo(&a1), deslocados);
}

#[test]
fn selo_a2_e_o_a3_deslocado_174_em_x() {
    let obra = obra_longa();
    let a3 = selo_de(&obra, &prancha(FormatoFolha::A3), 0, 1).0;
    let a2 = selo_de(&obra, &prancha(FormatoFolha::A2), 0, 1).0;
    let do_selo = |v: &[PecaPapel]| -> Vec<PecaPapel> {
        v.iter()
            .filter(|p| p.camada != C_CYAN && p.camada != C_VERDE)
            .filter(
                |p| !matches!(&p.forma, FormaPapel::Texto { valor, .. } if valor.ends_with(" mm")),
            )
            .cloned()
            .collect()
    };
    let deslocados: Vec<PecaPapel> = do_selo(&a3).iter().map(|p| desloca(p, 174.0)).collect();
    assert_eq!(do_selo(&a2), deslocados);
}

#[test]
fn a2_tem_a_linha_verde_do_vinco_em_199_e_nada_de_ciano() {
    let obra = obra_longa();
    let a2 = selo_de(&obra, &prancha(FormatoFolha::A2), 0, 1).0;
    let verdes: Vec<&PecaPapel> = a2
        .iter()
        .filter(|p| p.camada == C_VERDE && matches!(p.forma, FormaPapel::Linha(..)))
        .collect();
    // Régua de 45 mm (sempre) e o vinco vertical em 25 + 174 = 199 (só sem marcas de dobra).
    assert_eq!(verdes.len(), 2, "régua e vinco");
    let vertical = verdes.iter().any(|p| match p.forma {
        FormaPapel::Linha(a, b) => {
            (a[0] - 199.0).abs() < 1e-9 && (b[0] - 199.0).abs() < 1e-9 && (a[1] - b[1]).abs() > 1.0
        }
        _ => false,
    });
    assert!(vertical, "vinco em x = 199");
    let ciano = a2
        .iter()
        .filter(|p| p.camada == C_CYAN && matches!(p.forma, FormaPapel::Linha(..)))
        .count();
    assert_eq!(ciano, 0, "A2 não tem marcas de dobra");
}

#[test]
fn a1_sem_marcas_de_dobra_e_a3_com_quatro() {
    let obra = obra_longa();
    let conta = |v: &[PecaPapel]| {
        v.iter()
            .filter(|p| p.camada == C_CYAN && matches!(p.forma, FormaPapel::Linha(..)))
            .count()
    };
    assert_eq!(
        conta(&selo_de(&obra, &prancha(FormatoFolha::A3), 0, 1).0),
        4
    );
    assert_eq!(
        conta(&selo_de(&obra, &prancha(FormatoFolha::A1), 0, 1).0),
        0
    );
}

#[test]
fn nenhuma_peca_fora_da_folha() {
    let obra = obra_longa();
    for formato in [FormatoFolha::A3, FormatoFolha::A2, FormatoFolha::A1] {
        let [l, a] = formato.papel_mm();
        let (pecas, _) = selo_de(&obra, &prancha(formato), 0, 3);
        for p in &pecas {
            let pontos: Vec<[f64; 2]> = match &p.forma {
                FormaPapel::Linha(x, y) => vec![*x, *y],
                FormaPapel::Polilinha { pontos, .. } => pontos.clone(),
                FormaPapel::Texto { ponto, .. } => vec![*ponto],
            };
            for q in pontos {
                assert!(
                    q[0] >= -1e-9 && q[0] <= l + 1e-9,
                    "x fora: {q:?} {:?}",
                    p.camada
                );
                assert!(
                    q[1] >= -1e-9 && q[1] <= a + 1e-9,
                    "y fora: {q:?} {:?}",
                    p.camada
                );
            }
        }
    }
}

#[test]
fn campo_longo_cabe_na_caixa_ou_sai_com_aviso() {
    let obra = obra_longa();
    let (pecas, avisos) = selo_de(&obra, &prancha(FormatoFolha::A3), 0, 1);
    assert!(avisos.iter().any(|a| a.contains("CLIENTE")), "{avisos:?}");
    // O cliente, centrado em 336,50 e com a caixa de 90,74 (menos 2 mm), não sai da caixa.
    let cliente = pecas
        .iter()
        .find_map(|p| match &p.forma {
            FormaPapel::Texto {
                ponto,
                altura,
                valor,
                ..
            } if valor.ends_with('…')
                && (ponto[0] - 336.50).abs() < 1e-9
                && (ponto[1] - 38.38).abs() < 1e-9 =>
            {
                Some((*altura, valor.clone()))
            }
            _ => None,
        })
        .expect("cliente cortado");
    let (altura, valor) = cliente;
    let meia = 0.9 * altura * valor.chars().count() as f64 / 2.0;
    assert!(336.50 + meia <= 381.87 - 1.0 + 1e-9);
    assert!(336.50 - meia >= 291.13 + 1.0 - 1e-9);
}

#[test]
fn ajustar_reduz_ate_o_piso_e_depois_corta() {
    let mut avisos = Vec::new();
    let (texto, altura) = ajustar("X", "ABCDEFGHIJ", 2.0, 28.0, &mut avisos);
    assert_eq!(texto, "ABCDEFGHIJ");
    assert!((altura - 2.0).abs() < 1e-9);
    assert!(avisos.is_empty());

    let (texto, altura) = ajustar("X", "ABCDEFGHIJKLMNOPQRST", 2.0, 28.0, &mut avisos);
    assert!((1.2 - 1e-9..2.0).contains(&altura), "{altura}");
    assert!(0.9 * altura * texto.chars().count() as f64 <= 26.0 + 1e-9);
    assert!(avisos.is_empty());

    let longo = "W".repeat(200);
    let (texto, altura) = ajustar("PRANCHA", &longo, 6.0, 28.0, &mut avisos);
    assert!((altura - 3.6).abs() < 1e-9, "{altura}");
    assert!(texto.ends_with('…'));
    assert!(0.9 * altura * texto.chars().count() as f64 <= 26.0 + 1e-9);
    assert_eq!(avisos.len(), 1);
    assert!(avisos[0].contains("PRANCHA") && avisos[0].contains(&longo));
}

#[test]
fn quebra_por_palavra_e_corta_no_maximo() {
    // Título: 84 mm a 2,0 mm dá 46 letras por linha.
    let (linhas, cortado) = quebrar(&"A".repeat(50), 2.0, 84.0, 3);
    assert_eq!(linhas, vec!["A".repeat(46), "AAAA".to_owned()]);
    assert!(!cortado);

    let cinco = vec!["X".repeat(46); 5].join(" ");
    let (linhas, cortado) = quebrar(&cinco, 2.0, 84.0, 3);
    assert!(cortado);
    assert_eq!(linhas.len(), 3);
    assert!(linhas[2].ends_with('…'));
    assert!(linhas[2].chars().count() <= 46);
}

#[test]
fn revisoes_mais_de_oito_saem_as_ultimas_com_aviso() {
    let obra = obra_longa();
    let mut p = prancha(FormatoFolha::A3);
    p.revisoes = (0..9)
        .map(|k| Revisao {
            numero: format!("R{k}"),
            data: "01/12/2026".into(),
            descricao: "Emissão".into(),
            autor: "Autor".into(),
        })
        .collect();
    let (pecas, avisos) = selo_de(&obra, &p, 0, 1);
    let t = textos(&pecas);
    assert!(!t.iter().any(|(v, _)| v == "R0"));
    assert!(t.iter().any(|(v, _)| v == "R1"));
    assert!(t.iter().any(|(v, _)| v == "R8"));
    assert!(avisos.iter().any(|a| a.contains("8 últimas")), "{avisos:?}");
}

#[test]
fn folha_k_de_n_so_com_mais_de_uma_e_campo_vazio_nao_gera_texto() {
    let obra = obra_longa();
    let p = prancha(FormatoFolha::A3);
    assert!(
        !textos(&selo_de(&obra, &p, 0, 1).0)
            .iter()
            .any(|(v, _)| v.starts_with("FOLHA"))
    );
    let (pecas, _) = selo_de(&obra, &p, 1, 2);
    assert!(textos(&pecas).iter().any(|(v, _)| v == "FOLHA 2/2"));

    let mut vazio = obra_longa();
    vazio.projeto = "   ".into();
    let (pecas, _) = selo_de(&vazio, &p, 0, 1);
    assert!(textos(&pecas).iter().all(|(v, _)| !v.trim().is_empty()));
    assert!(textos(&pecas).iter().any(|(v, _)| v == "1 : 50"));
    assert!(textos(&pecas).iter().any(|(v, _)| v == "420 x 297 mm"));
}

#[test]
fn espessuras_das_camadas_estao_na_lista_que_o_dwg_guarda() {
    // O DWG só guarda estas espessuras (centésimos de mm, tabela do acadrust); outra volta como «padrão» ao reabrir.
    const LISTA_DWG: [i16; 24] = [
        0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106, 120, 140, 158,
        200, 211,
    ];
    for camada in CAMADAS {
        assert!(
            LISTA_DWG.contains(&camada.espessura),
            "{} tem {} fora da lista do DWG",
            camada.nome,
            camada.espessura
        );
    }
}

#[test]
fn margem_ciana_tem_nove_centesimos_que_o_dwg_guarda() {
    let margem = CAMADAS.iter().find(|c| c.nome == C_CYAN).expect("margem");
    assert_eq!(margem.espessura, 9);
}

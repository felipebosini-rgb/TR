//! Testes da 4ª rodada da revisão Opus da 7D2 (entrega G). Usa os apoios de `revisao_7d2`.

use super::*;

/// Pilar do Revit de `lado` de profundidade, com o nome do tipo e o número do elemento 555.
fn pilar_revit(id: &str, tipo: &str, lado: f64) -> PecaConcreto {
    peca_ifc(
        id,
        &format!("Pilar:{tipo}:555"),
        vec![prisma([0.0, 0.0, 0.0], [0.2, lado, 3.0])],
    )
}

/// Trocar o tipo no Revit (20x40 para 20x50) muda o nome e a medida, e o número do elemento fica. O `TRS_ARMAR` por
/// cima guarda o número da armação: a prancha segue a peça, com o aviso de que ela mudou.
#[test]
fn tipo_trocado_no_revit_com_a_mesma_armacao_segue_a_peca() {
    let _t = trava();
    let mut h = FakeHost::default();
    grava_ifc(&mut h, &[pilar_revit("#1", "20x40", 0.4)]);
    let a = aresta(&h, "#1", 0);
    arma(&mut h, a, &[]);
    prancha_de(&mut h, a, &[]);
    grava_ifc(&mut h, &[pilar_revit("#1", "20x50", 0.5)]);
    let a = aresta(&h, "#1", 0);
    arma(&mut h, a, &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let numeros: Vec<u32> = crate::armar_dwg::ler(&h)
        .unwrap()
        .legiveis
        .iter()
        .map(|p| p.id)
        .collect();
    assert_eq!(numeros, [1], "o TRS_ARMAR por cima guarda o número");
    limpa(&mut h);
    clica(&mut h, a);
    assert!(
        h.erros.iter().any(|m| m.contains("já está na prancha P1")),
        "a peça abre uma segunda prancha: {:?}",
        h.erros
    );
    h.janela_aberta = None;
    limpa(&mut h);
    refaz_todas(&mut h, true);
    let texto = visto(&h);
    assert!(!texto.contains("não está mais armada"), "{texto}");
    assert!(texto.contains("passou a seguir a peça"), "{texto}");
    assert_eq!(aco_do_papel(&h, "P1"), aco_da_origem(&h, "#1.0"));
}

/// A peça da prancha sai do IFC e a vizinha, de outro nome, fica com o `#id` dela: o `TRS_ARMAR` na vizinha troca a
/// armação da que saiu e guarda o número. É o nome no passo (a) que impede a prancha de seguir a vizinha.
#[test]
fn vizinha_de_outro_nome_que_tomou_a_armacao_nao_entra_na_prancha() {
    let _t = trava();
    let solidos = || {
        (
            prisma([0.0, 0.0, 0.0], [1.5, 0.2, 3.0]),
            prisma([0.0, 0.0, 0.0], [0.2, 1.2, 3.4]),
        )
    };
    for (de_a, de_b) in [("Parede A", "Parede B"), ("Parede:1", "Parede:2")] {
        let mut h = FakeHost::default();
        let (a, b) = solidos();
        grava_ifc(
            &mut h,
            &[
                peca_ifc("#1", de_a, vec![a]),
                peca_ifc("#2", de_b, vec![b.clone()]),
            ],
        );
        let a = aresta(&h, "#1", 0);
        arma(&mut h, a, &[]);
        prancha_de(&mut h, a, &[]);
        grava_ifc(&mut h, &[peca_ifc("#1", de_b, vec![b])]);
        let b = aresta(&h, "#1", 0);
        arma(&mut h, b, &[]);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        let vivas = crate::armar_dwg::ler(&h).unwrap().legiveis;
        assert_eq!(vivas.len(), 1, "a armação da que saiu foi trocada");
        assert_eq!(vivas[0].id, 1, "e o número ficou");
        limpa(&mut h);
        refaz_todas(&mut h, true);
        assert_ne!(
            aco_do_papel(&h, "P1"),
            aco_da_origem(&h, "#1.0"),
            "«{de_a}»: a prancha mostra o aço da vizinha: {}",
            visto(&h)
        );
    }
}

/// Peça sem número de elemento, renomeada e armada por cima com a mesma forma: mesmo número e mesma forma, é ela.
#[test]
fn nome_sem_numero_trocado_com_a_mesma_armacao_e_forma_segue_a_peca() {
    let _t = trava();
    let mut h = FakeHost::default();
    let com = |nome: &str| {
        [peca_ifc(
            "#1",
            nome,
            vec![prisma([0.0, 0.0, 0.0], [0.3, 0.3, 3.0])],
        )]
    };
    grava_ifc(&mut h, &com("Pilar X"));
    let a = aresta(&h, "#1", 0);
    arma(&mut h, a, &[]);
    prancha_de(&mut h, a, &[]);
    grava_ifc(&mut h, &com("Pilar Y"));
    let a = aresta(&h, "#1", 0);
    arma(&mut h, a, &[]);
    limpa(&mut h);
    refaz_todas(&mut h, true);
    let texto = visto(&h);
    assert!(!texto.contains("não está mais armada"), "{texto}");
    assert!(!texto.contains("passou a seguir"), "{texto}");
    assert_eq!(aco_do_papel(&h, "P1"), aco_da_origem(&h, "#1.0"));
}

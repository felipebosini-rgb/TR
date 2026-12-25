//! Testes vermelhos da 3ª rodada da revisão Opus da 7D2 (entregas E e F). Usa os apoios de `revisao_7d2`.

use super::*;

/// Parede de 1,5 m e parede de 1,2 m em L, no mesmo canto: as caixas têm mais de 10% em comum.
fn em_l() -> [SolidoConcreto; 2] {
    [
        prisma([0.0, 0.0, 0.0], [1.5, 0.2, 3.0]),
        prisma([0.0, 0.0, 0.0], [0.2, 1.2, 3.4]),
    ]
}

/// As duas paredes em L: um elemento do Revit com dois sólidos, ou duas peças com o mesmo nome (também vazio).
fn paredes(nome: &str) -> (Vec<PecaConcreto>, (&'static str, usize)) {
    let [a, b] = em_l();
    if nome.contains(':') {
        (vec![peca_ifc("#1", nome, vec![a, b])], ("#1", 1))
    } else {
        (
            vec![peca_ifc("#1", nome, vec![a]), peca_ifc("#2", nome, vec![b])],
            ("#2", 0),
        )
    }
}

/// Arma as duas paredes e faz a prancha P1 da primeira. Devolve as arestas das duas.
fn em_prancha(h: &mut FakeHost, nome: &str) -> (Handle, Handle) {
    let (pecas, (id, k)) = paredes(nome);
    grava_ifc(h, &pecas);
    let (a, b) = (aresta(h, "#1", 0), aresta(h, id, k));
    arma(h, a, &[]);
    arma(h, b, &[]);
    prancha_de(h, a, &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    (a, b)
}

const NOMES: [&str; 3] = ["Parede em L:555", "Parede", ""];

/// B1: a peça da prancha é desarmada (e continua no modelo). O refazer não pode passar para a vizinha; e, armada de
/// novo, a peça volta para a prancha dela.
#[test]
fn b1_desarmar_e_armar_de_novo_nao_deixa_a_prancha_na_vizinha() {
    let _t = trava();
    for nome in NOMES {
        let mut h = FakeHost::default();
        let (a, _) = em_prancha(&mut h, nome);
        let dela = aco_do_papel(&h, "P1");
        apaga_armacao(&mut h, a);
        limpa(&mut h);
        refaz_todas(&mut h, true);
        let sem = aco_do_papel(&h, "P1");
        arma(&mut h, a, &[]);
        limpa(&mut h);
        refaz_todas(&mut h, true);
        let com = aco_do_papel(&h, "P1");
        assert!(
            sem.is_empty(),
            "«{nome}»: desarmada, a prancha mostra o aço da vizinha: {sem:?}"
        );
        assert_eq!(
            com.values().collect::<Vec<_>>(),
            dela.values().collect::<Vec<_>>(),
            "«{nome}»: armada de novo, a prancha segue na vizinha: {:?}",
            h.infos
        );
    }
}

/// B1: a mesma peça desarmada; o clique na vizinha (sem prancha) abre a janela.
#[test]
fn b1_clique_na_vizinha_da_peca_desarmada_abre_a_janela() {
    let _t = trava();
    for nome in NOMES {
        let mut h = FakeHost::default();
        let (a, b) = em_prancha(&mut h, nome);
        apaga_armacao(&mut h, a);
        limpa(&mut h);
        clica(&mut h, b);
        assert!(h.janela_aberta.is_some(), "«{nome}»: {:?}", h.erros);
        h.janela_aberta = None;
    }
}

/// B1: as duas têm prancha; a primeira é desarmada e sai do modelo. A P2, que não mudou, não pode ficar sem aço.
#[test]
fn b1_a_prancha_da_vizinha_nao_perde_o_aco() {
    let _t = trava();
    for nome in NOMES {
        let mut h = FakeHost::default();
        let (a, b) = em_prancha(&mut h, nome);
        prancha_de(&mut h, b, &[]);
        let antes = aco_do_papel(&h, "P2");
        assert!(!antes.is_empty());
        apaga_armacao(&mut h, a);
        let [_, so_b] = em_l();
        grava_ifc(&mut h, &[peca_ifc("#2", nome, vec![so_b])]);
        limpa(&mut h);
        refaz_todas(&mut h, true);
        assert_eq!(aco_do_papel(&h, "P2"), antes, "«{nome}»: {:?}", h.infos);
    }
}

/// B1: duas peças longe uma da outra, com o mesmo nome sem número de elemento; a da prancha é desarmada e sai do
/// modelo. O nome da outra ficou único, mas ela não é a mesma peça.
#[test]
fn b1_nome_que_ficou_unico_nao_e_a_mesma_peca() {
    let _t = trava();
    let mut h = FakeHost::default();
    let pilar_em = |id: &str, x: f64, z: f64| {
        peca_ifc(id, "Pilar", vec![prisma([x, 0.0, 0.0], [0.3, 0.3, z])])
    };
    let (peca_a, peca_b) = (pilar_em("#1", 0.0, 3.0), pilar_em("#2", 20.0, 4.0));
    grava_ifc(&mut h, &[peca_a, peca_b.clone()]);
    let (a, b) = (aresta(&h, "#1", 0), aresta(&h, "#2", 0));
    arma(&mut h, a, &[]);
    arma(&mut h, b, &[]);
    prancha_de(&mut h, a, &[]);
    apaga_armacao(&mut h, a);
    grava_ifc(&mut h, &[peca_b]);
    limpa(&mut h);
    refaz_todas(&mut h, true);
    assert_ne!(
        aco_do_papel(&h, "P1"),
        aco_da_origem(&h, "#2.0"),
        "a prancha mostra o aço da outra peça: {:?}",
        h.infos
    );
}

/// m1: o aviso do passo f de peça sem nome diz qual é a peça.
#[test]
fn m1_aviso_de_seguir_de_peca_sem_nome_diz_a_origem() {
    let _t = trava();
    let mut h = FakeHost::default();
    let com_altura = |z: f64| {
        [peca_ifc(
            "#1",
            "",
            vec![prisma([0.0, 0.0, 0.0], [0.3, 0.3, z])],
        )]
    };
    grava_ifc(&mut h, &com_altura(3.0));
    let a = aresta(&h, "#1", 0);
    arma(&mut h, a, &[]);
    prancha_de(&mut h, a, &[]);
    grava_ifc(&mut h, &com_altura(3.5));
    let a = aresta(&h, "#1", 0);
    arma(&mut h, a, &[]);
    limpa(&mut h);
    refaz_todas(&mut h, true);
    let texto = visto(&h);
    assert!(texto.contains("passou a seguir a peça"), "{texto}");
    assert!(texto.contains("a seguir a peça #1.0 de hoje"), "{texto}");
}

/// m2: 1:100 é a menor escala da janela: a frase não manda escolher uma escala menor.
#[test]
fn m2_em_1_100_a_frase_nao_pede_escala_menor() {
    let _t = trava();
    let mut h = FakeHost::default();
    let viga = ElementoBim::VigaRetangular {
        id: "V1".to_owned(),
        pavimento: "Térreo".to_owned(),
        inicio: [0.0, 0.0, 3.0],
        fim: [60.0, 0.0, 3.0],
        largura: 0.20,
        altura: 0.50,
        material: MaterialConcreto::padrao(),
    };
    let v = cria_armada(&mut h, viga, &[]);
    limpa(&mut h);
    prancha_de(&mut h, v, &[(ID_FORMATO, opc(3)), (ID_ESCALA, opc(5))]);
    let texto = h.erros.join(" ");
    assert!(texto.contains("não cabe na folha A3"), "{texto}");
    assert!(!texto.contains("escala menor"), "{texto}");
}

/// m3: «Todas» sem nenhuma prancha que se possa refazer é o erro com a frase de cada uma, sem mudar nada.
#[test]
fn m3_todas_sem_nenhuma_prancha_viva_nao_muda_nada() {
    let _t = trava();
    let mut h = FakeHost::default();
    let ps: Vec<Handle> = [("P1", 10.0), ("P2", 30.0)]
        .iter()
        .map(|(id, x)| cria_armada(&mut h, pilar(id, [*x, 20.0, 0.0]), &[]))
        .collect();
    for p in &ps {
        prancha_de(&mut h, *p, &[]);
    }
    for p in ps {
        apaga_armacao(&mut h, p);
        h.doc.remove_entity(p);
    }
    limpa(&mut h);
    refaz_todas(&mut h, true);
    assert!(!h.sujo, "nada mudou, mas o desenho ficou como alterado");
    let erros = h.erros.join(" ");
    assert!(
        erros.contains("prancha P1") && erros.contains("prancha P2"),
        "{erros}"
    );
}

/// m4: a peça do Revit andou e, com a forma nova, não pede mais um dos cortes. O corte que sobra fica sem desenho, e
/// `TRS_ARMADURACORTEREFAZER` não o traz de volta: a frase tem de dizer o que resolve.
#[test]
fn m4_corte_que_sobra_vazio_diz_o_que_fazer() {
    let _t = trava();
    let mut h = FakeHost::default();
    let em = |o: [f64; 3], m: [f64; 3]| [peca_ifc("#1", "Parede:555", vec![prisma(o, m)])];
    grava_ifc(&mut h, &em([0.0, 0.0, 0.0], [1.5, 0.2, 3.0]));
    let a = aresta(&h, "#1", 0);
    arma(&mut h, a, &[]);
    prancha_de(&mut h, a, &[]);
    apaga_armacao(&mut h, a);
    grava_ifc(&mut h, &em([20.0, 0.0, 0.0], [0.2, 1.2, 3.0]));
    let a = aresta(&h, "#1", 0);
    arma(&mut h, a, &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    limpa(&mut h);
    refaz_todas(&mut h, true);
    let erros = h.erros.join(" ");
    assert!(!erros.contains("TRS_ARMADURACORTEREFAZER"), "{erros}");
}

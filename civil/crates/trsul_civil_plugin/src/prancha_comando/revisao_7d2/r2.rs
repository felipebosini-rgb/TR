//! Testes vermelhos da 2ª rodada da revisão Opus da 7D2 (entregas C e D). Usa os apoios de `revisao_7d2`.

use super::*;
use crate::prancha_peca::{Modelo, canto_livre};

/// Pilar do Revit `i`: 5 m entre eles, alturas diferentes (o aço de cada um tem N próprio).
fn sol(i: u8) -> SolidoConcreto {
    let k = f64::from(i);
    prisma([5.0 * k, 0.0, 0.0], [0.3, 0.3, 3.0 + 0.25 * k])
}

/// Armações de `(id, k)` pela janela, com o padrão.
fn arma_todas(h: &mut FakeHost, quais: &[(&str, usize)]) {
    for (id, k) in quais {
        let a = aresta(h, id, *k);
        arma(h, a, &[]);
    }
    assert!(h.erros.is_empty(), "{:?}", h.erros);
}

/// Prancha da 1ª peça de `antes`; o IFC vira `depois`; rearma `quais` e refaz «Todas».
fn cenario(
    antes: &[PecaConcreto],
    armar: &[(&str, usize)],
    depois: &[PecaConcreto],
    rearmar: &[(&str, usize)],
) -> FakeHost {
    let mut h = FakeHost::default();
    grava_ifc(&mut h, antes);
    arma_todas(&mut h, armar);
    let (id, k) = armar[0];
    let a = aresta(&h, id, k);
    prancha_de(&mut h, a, &[]);
    grava_ifc(&mut h, depois);
    arma_todas(&mut h, rearmar);
    limpa(&mut h);
    refaz_todas(&mut h, true);
    h
}

/// B1: dois pedaços do mesmo elemento (pilar dividido por pavimento: mesmo nome e número). O IFC novo dá ao segundo o
/// número que era do primeiro; os dois são rearmados. A prancha é do primeiro, que continua armado.
#[test]
fn b1_renumerado_com_numero_repetido_nao_troca_de_peca() {
    let _t = trava();
    let h = cenario(
        &[
            peca_ifc("#100", "Pilar:555", vec![sol(0)]),
            peca_ifc("#200", "Pilar:555", vec![sol(1)]),
        ],
        &[("#100", 0), ("#200", 0)],
        &[
            peca_ifc("#50", "Pilar:555", vec![sol(0)]),
            peca_ifc("#100", "Pilar:555", vec![sol(1)]),
        ],
        &[("#50", 0), ("#100", 0)],
    );
    assert_ne!(
        aco_do_papel(&h, "P1"),
        aco_da_origem(&h, "#100.0"),
        "a prancha mostra o aço da outra peça, sem aviso: {:?}",
        h.infos
    );
    assert_eq!(aco_do_papel(&h, "P1"), aco_da_origem(&h, "#50.0"));
}

/// B1: elemento de dois sólidos que saem em outra ordem no IFC novo; os dois rearmados.
#[test]
fn b1_solidos_em_outra_ordem_nao_trocam_de_peca() {
    let _t = trava();
    let mut h = cenario(
        &[peca_ifc("#1", "Pilar:555", vec![sol(0), sol(1)])],
        &[("#1", 0), ("#1", 1)],
        &[peca_ifc("#1", "Pilar:555", vec![sol(1), sol(0)])],
        &[("#1", 1), ("#1", 0)],
    );
    assert_eq!(
        aco_do_papel(&h, "P1"),
        aco_da_origem(&h, "#1.1"),
        "a prancha mostra o aço do outro sólido, sem aviso: {:?}",
        h.infos
    );
    // A outra peça, sem prancha, abre a janela dela.
    let outra = aresta(&h, "#1", 0);
    limpa(&mut h);
    clica(&mut h, outra);
    assert!(h.janela_aberta.is_some(), "{:?}", h.erros);
}

/// B1: nomes diferentes que acabam em `:20` (sem número de elemento). A primeira sai do IFC e é desarmada.
#[test]
fn b1_nome_diferente_com_o_mesmo_fim_nao_e_a_mesma_peca() {
    let _t = trava();
    let mut h = FakeHost::default();
    let b = peca_ifc("#2", "Viga B:20", vec![sol(1)]);
    grava_ifc(
        &mut h,
        &[peca_ifc("#1", "Pilar A:20", vec![sol(0)]), b.clone()],
    );
    arma_todas(&mut h, &[("#1", 0), ("#2", 0)]);
    let a = aresta(&h, "#1", 0);
    prancha_de(&mut h, a, &[]);
    apaga_armacao(&mut h, a);
    grava_ifc(&mut h, &[b]);
    limpa(&mut h);
    refaz_todas(&mut h, true);
    assert_ne!(
        aco_do_papel(&h, "P1"),
        aco_da_origem(&h, "#2.0"),
        "a prancha do pilar mostra o aço da viga: {:?}",
        h.infos
    );
}

/// I1: refeita com a peça achada, a prancha guarda a armação, a origem e o nome de hoje.
#[test]
fn i1_refazer_guarda_a_peca_de_hoje() {
    let _t = trava();
    let mut h = cenario(
        &[peca_ifc("#1", "Tipo A:555", vec![sol(0)])],
        &[("#1", 0)],
        &[peca_ifc("#7", "Tipo B:555", vec![sol(0)])],
        &[("#7", 0)],
    );
    assert_eq!(aco_do_papel(&h, "P1"), aco_da_origem(&h, "#7.0"));
    let gravada = ler_registro(&h).unwrap().pranchas[0].peca.clone().unwrap();
    assert_eq!(gravada.origem.texto(), "#7.0");
    assert!(gravada.nome.starts_with("Tipo B:555"), "{gravada:?}");
    // Consequência: sem isso, a armação ilegível volta a virar «não está mais armada» com o aço zerado (I9).
    for e in h
        .xrecords
        .get_mut(crate::armar_dwg::NOME_PECAS)
        .expect("peças")
        .iter_mut()
    {
        if let ocs_plugin_api::host::XRecordValue::String(s) = &mut e.value {
            *s = s.replace("|pilar|", "|torre|");
        }
    }
    limpa(&mut h);
    refaz_todas(&mut h, true);
    assert!(!visto(&h).contains("não está mais armada"), "{:?}", h.infos);
    assert!(!h.sujo);
}

/// I2: o aviso de peça que mudou diz qual é, uma vez por peça, e não aparece ao criar a prancha de outra.
#[test]
fn i2_aviso_de_peca_que_mudou_diz_qual() {
    let _t = trava();
    let maior = |i: u8| prisma([5.0 * f64::from(i), 0.0, 0.0], [0.5, 0.3, 3.0]);
    let mut h = FakeHost::default();
    grava_ifc(
        &mut h,
        &[
            peca_ifc("#1", "Pilar A:1", vec![sol(0)]),
            peca_ifc("#2", "Pilar B:2", vec![sol(1)]),
            peca_ifc("#3", "Pilar C:3", vec![sol(2)]),
        ],
    );
    arma_todas(&mut h, &[("#1", 0), ("#2", 0), ("#3", 0)]);
    for id in ["#1", "#2"] {
        let a = aresta(&h, id, 0);
        prancha_de(&mut h, a, &[]);
    }
    grava_ifc(
        &mut h,
        &[
            peca_ifc("#1", "Pilar A:1", vec![maior(0)]),
            peca_ifc("#2", "Pilar B:2", vec![maior(1)]),
            peca_ifc("#3", "Pilar C:3", vec![sol(2)]),
        ],
    );
    limpa(&mut h);
    let mut lida = Vec::new();
    refaz_todas(&mut h, true);
    lida.extend(h.infos.iter().filter(|m| m.contains("mudou")).cloned());
    assert!(
        ["Pilar A:1", "Pilar B:2"]
            .iter()
            .all(|n| lida.iter().any(|m| m.contains(n))),
        "duas peças mudaram e o aviso não diz quais: {lida:?}"
    );
    limpa(&mut h);
    let c = aresta(&h, "#3", 0);
    prancha_de(&mut h, c, &[]);
    assert!(
        !h.infos.iter().any(|m| m.contains("a peça mudou")),
        "a peça C não mudou: {:?}",
        h.infos
    );
}

/// I3: a peça saiu do projeto com a armação. «Todas» refaz as outras, e a mensagem diz o que fazer com a dela.
#[test]
fn i3_peca_que_saiu_do_projeto_nao_trava_as_outras_pranchas() {
    let _t = trava();
    let mut h = FakeHost::default();
    let p1 = cria_armada(&mut h, pilar("P1", [10.0, 20.0, 0.0]), &[]);
    let p2 = cria_armada(&mut h, pilar("P2", [30.0, 20.0, 0.0]), &[]);
    prancha_de(&mut h, p1, &[]);
    prancha_de(&mut h, p2, &[]);
    apaga_armacao(&mut h, p1);
    h.doc.remove_entity(p1);
    arma(&mut h, p2, &[("long_n", txt("4"))]);
    limpa(&mut h);
    refaz_todas(&mut h, true);
    assert_eq!(
        aco_do_papel(&h, "P2"),
        aco_da_origem(&h, "P2"),
        "a prancha P2 não foi refeita: {:?}",
        h.erros
    );
    assert!(visto(&h).contains(COMANDO_APAGAR), "{}", visto(&h));
}

/// I4: Automático sem refazer os cortes mede o corte como ele está no desenho (título movido inclusive).
#[test]
fn i4_automatico_sem_refazer_mede_o_que_esta_desenhado() {
    let _t = trava();
    for dx in [4.0, 9.0] {
        let mut h = FakeHost::default();
        let p1 = cria_armada(&mut h, pilar("P1", [10.0, 20.0, 0.0]), &[]);
        prancha_de(&mut h, p1, &[]);
        let titulo = h
            .doc
            .entities()
            .find(|e| matches!(e, EntityType::Text(t) if t.value == "CORTE P1 seção"))
            .expect("título")
            .common()
            .handle;
        move_ent(&mut h, titulo, [dx, 0.0]);
        limpa(&mut h);
        edita(
            &mut h,
            "P1",
            &[
                (ID_FORMATO, opc(0)),
                (ID_REFAZER_CORTES, DialogValue::Bool(false)),
            ],
        );
        assert!(
            h.infos.iter().any(|m| m.contains(": 1 folha(s)")),
            "título a {dx} m: {:?} {:?}",
            h.erros,
            h.infos
        );
    }
}

/// Bloco «X» com a linha de (0, 0) a `fim`.
fn com_bloco(fim: [f64; 2]) -> FakeHost {
    let mut h = FakeHost::default();
    let b = cria_bloco(&mut h, "X");
    linha(&mut h, [0.0, 0.0], fim, b);
    h
}

/// m1: bloco com coordenada que não se lê, ou passa de 1e9, não entra no canto livre.
#[test]
fn m1_bloco_com_coordenada_ruim_nao_conta() {
    for x in [1e12, f64::NAN] {
        let mut h = com_bloco([5.0, 4.0]);
        linha(&mut h, [0.0, 0.0], [10.0, 0.0], Handle::NULL);
        h.add_entity(EntityType::Insert(Insert::new(
            "X",
            Vector3::new(x, 0.0, 0.0),
        )));
        let [cx, cy] = canto_livre(&h);
        assert!(
            (cx - 12.0).abs() < 1e-9 && cy.abs() < 1e-9,
            "bloco em {x}: [{cx}; {cy}]"
        );
    }
}

/// m2: a caixa do bloco é a do que ele desenha, também rebatido (normal −Z) e girado.
#[test]
fn m2_caixa_do_bloco_rebatido_e_girado() {
    let perto = |c: [f64; 4], e: [f64; 4]| c.iter().zip(e).all(|(a, b)| (a - b).abs() < 1e-6);
    let mut h = com_bloco([5.0, 4.0]);
    let r = h.add_entity(EntityType::Insert(
        Insert::new("X", Vector3::new(-100.0, 20.0, 0.0)).with_normal(Vector3::new(0.0, 0.0, -1.0)),
    ));
    let c = Modelo::new(&h.doc).caixa(h.doc.get_entity(r).unwrap());
    assert!(
        c.is_some_and(|c| perto(c, [95.0, 20.0, 100.0, 24.0])),
        "rebatido: {c:?}"
    );
    // Linha a 45° no bloco, girada −45°: no desenho é horizontal.
    let mut h = com_bloco([10.0, 10.0]);
    let r = h.add_entity(EntityType::Insert(
        Insert::new("X", Vector3::new(0.0, 0.0, 0.0)).with_rotation(-std::f64::consts::FRAC_PI_4),
    ));
    let c = Modelo::new(&h.doc).caixa(h.doc.get_entity(r).unwrap());
    assert!(
        c.is_some_and(|c| perto(c, [0.0, 0.0, 200.0_f64.sqrt(), 0.0])),
        "girado: {c:?}"
    );
}

/// m3: o nome proposto para a peça BIM também pula o nome cujos cortes já estão em outra prancha.
#[test]
fn m3_nome_da_peca_bim_que_a_execucao_recusaria_nao_e_proposto() {
    let _t = trava();
    let mut h = FakeHost::default();
    let p1 = cria_armada(&mut h, pilar("P1", [10.0, 20.0, 0.0]), &[]);
    prancha_de(&mut h, p1, &[]);
    apagar_prancha(&mut h, COMANDO_APAGAR, "P1");
    despachar_cortes(&mut h);
    confirma(&mut h, &[(ID_NOME, txt("GERAL"))]);
    limpa(&mut h);
    prancha_de(&mut h, p1, &[]);
    assert!(
        h.erros.is_empty(),
        "o nome proposto foi recusado: {:?}",
        h.erros
    );
}

/// m4: corte que não cabe diz uma saída que existe na janela.
#[test]
fn m4_saida_de_corte_que_nao_cabe_existe() {
    let _t = trava();
    let viga = |comp: f64| ElementoBim::VigaRetangular {
        id: "V1".to_owned(),
        pavimento: "Térreo".to_owned(),
        inicio: [0.0, 0.0, 3.0],
        fim: [comp, 0.0, 3.0],
        largura: 0.20,
        altura: 0.50,
        material: MaterialConcreto::padrao(),
    };
    // Automático, 1:100 fixa e 90 m: não há escala menor, e a Automática para em 1:100.
    let mut h = FakeHost::default();
    let v = cria_armada(&mut h, viga(90.0), &[]);
    prancha_de(&mut h, v, &[(ID_ESCALA, opc(5))]);
    assert!(!visto(&h).contains("escala menor"), "{:?}", h.erros);
    // Pelos cortes: a janela não tem escala; a escala é do corte.
    let mut h = FakeHost::default();
    let v = cria_armada(&mut h, viga(30.0), &[]);
    prancha_de(&mut h, v, &[]);
    apagar_prancha(&mut h, COMANDO_APAGAR, "V1");
    let mut cortes = ler_cortes(&h).unwrap();
    for c in &mut cortes {
        c.escala = 20.0;
    }
    crate::armadura_corte_comando::gravar_cortes(&mut h, &cortes).unwrap();
    limpa(&mut h);
    despachar_cortes(&mut h);
    confirma(&mut h, &[(ID_REFAZER_CORTES, DialogValue::Bool(true))]);
    assert!(!h.erros.is_empty());
    assert!(!visto(&h).contains("Automática"), "{:?}", h.erros);
}

/// m5: corte que a pessoa pôs na prancha não é corte que a peça deixou de pedir.
#[test]
fn m5_corte_do_usuario_nao_e_corte_que_a_peca_deixou_de_pedir() {
    let _t = trava();
    let mut h = FakeHost::default();
    let p1 = cria_armada(&mut h, pilar("P1", [10.0, 20.0, 0.0]), &[]);
    prancha_de(&mut h, p1, &[]);
    let mut cortes = ler_cortes(&h).unwrap();
    let mut meu = cortes.last().unwrap().clone();
    meu.nome = "P1 detalhe".to_owned();
    meu.insercao[1] -= 10.0;
    cortes.push(meu.clone());
    crate::armadura_corte_comando::gravar_cortes(&mut h, &cortes).unwrap();
    let lista = ler_lista_completa(&h, "").unwrap();
    let (pecas, _) = crate::armadura_concreto::pecas_do_desenho(&h).unwrap();
    crate::armadura_corte_comando::refazer_um_com_concreto(&mut h, &meu, &lista, &pecas).unwrap();
    limpa(&mut h);
    let todos = DialogValue::MultiChoice {
        indices: (0..cortes.len()).collect(),
        texts: cortes.iter().map(|c| c.nome.clone()).collect(),
    };
    edita(
        &mut h,
        "P1",
        &[
            (ID_CORTES, todos),
            (ID_REFAZER_CORTES, DialogValue::Bool(true)),
        ],
    );
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(!visto(&h).contains("não pede mais"), "{:?}", h.infos);
}

/// m6: sem nenhuma armação no desenho, apagar a prancha não dá um nome de comando como motivo.
#[test]
fn m6_apagar_a_prancha_da_ultima_peca_desarmada() {
    let _t = trava();
    let mut h = FakeHost::default();
    let p1 = cria_armada(&mut h, pilar("P1", [10.0, 20.0, 0.0]), &[]);
    prancha_de(&mut h, p1, &[]);
    apaga_armacao(&mut h, p1);
    limpa(&mut h);
    apagar_prancha(&mut h, COMANDO_APAGAR, "P1");
    assert!(
        !visto(&h).contains("não deu para conferir"),
        "{:?}",
        h.infos
    );
}

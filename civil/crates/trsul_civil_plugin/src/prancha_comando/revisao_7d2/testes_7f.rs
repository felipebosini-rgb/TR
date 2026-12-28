//! Testes da 7D2f da peça do Revit: o aviso «passou a seguir a peça» (passo f) e a armação ilegível (I9). Usa os
//! apoios de `revisao_7d2`.

use super::*;

/// Peça do Revit «Pilar:555», um sólido de 0,3 × 0,3 m e altura `altura`.
fn pilar_revit(id: &str, altura: f64) -> PecaConcreto {
    peca_ifc(
        id,
        "Pilar:555",
        vec![prisma([0.0, 0.0, 0.0], [0.3, 0.3, altura])],
    )
}

/// Prancha da peça `#100` do Revit, armada com a altura de 3 m.
fn prancha_do_revit(h: &mut FakeHost) {
    grava_ifc(h, &[pilar_revit("#100", 3.0)]);
    let a = aresta(h, "#100", 0);
    arma(h, a, &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let a = aresta(h, "#100", 0);
    prancha_de(h, a, &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
}

#[test]
fn passo_f_prancha_passa_a_seguir_a_peca_que_mudou_e_foi_rearmada() {
    // A peça ganha outra altura no IFC novo e é rearmada: a forma gravada não bate com a de hoje, a caixa bate
    // (passo c). A prancha segue a peça de hoje e avisa; sem essa frase, a pessoa não sabe que o aço mudou de peça.
    let _t = trava();
    let mut h = FakeHost::default();
    prancha_do_revit(&mut h);
    grava_ifc(&mut h, &[pilar_revit("#100", 3.5)]);
    let a = aresta(&h, "#100", 0);
    arma(&mut h, a, &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    limpa(&mut h);
    refaz_todas(&mut h, true);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        visto(&h).contains("passou a seguir a peça Pilar:555 de hoje (a peça mudou no modelo)"),
        "{:?}",
        h.infos
    );
}

#[test]
fn i9_armacao_ilegivel_do_revit_para_sem_mudar_nada() {
    // A armação da peça do Revit não se lê: o refazer recusa com a frase de ilegível, e o aço da prancha fica.
    let _t = trava();
    let mut h = FakeHost::default();
    prancha_do_revit(&mut h);
    let aco = aco_do_papel(&h, "P1");
    assert!(!aco.is_empty(), "a prancha tem aço");
    let xr = h
        .xrecords
        .get_mut(crate::armar_dwg::NOME_PECAS)
        .expect("peças");
    for e in xr.iter_mut() {
        if let ocs_plugin_api::host::XRecordValue::String(s) = &mut e.value
            && s.contains("#100")
        {
            *s = s.replace("|pilar|", "|torre|");
        }
    }
    limpa(&mut h);
    refaz_todas(&mut h, true);
    assert!(
        h.erros.iter().any(|m| m.contains("não se lê")),
        "{:?} {:?}",
        h.erros,
        h.infos
    );
    assert_eq!(aco_do_papel(&h, "P1"), aco, "nada mudou no aço");
}

#[test]
fn i3_sozinha_a_prancha_da_peca_que_saiu_e_erro_sem_mudar_nada() {
    // I3: a prancha de peça que saiu do projeto, pedida sozinha, é o erro com a frase de apagar, e nada muda.
    let _t = trava();
    let mut h = FakeHost::default();
    let p1 = cria_armada(&mut h, pilar("P1", [10.0, 20.0, 0.0]), &[]);
    prancha_de(&mut h, p1, &[]);
    apaga_armacao(&mut h, p1);
    h.doc.remove_entity(p1);
    limpa(&mut h);
    edita(&mut h, "P1", &[]);
    assert!(
        h.erros.iter().any(|m| m.contains(
            "a peça P1 não está mais no desenho; apague a prancha P1 com TRS_ARMADURAPRANCHAAPAGAR"
        )),
        "{:?} {:?}",
        h.erros,
        h.infos
    );
    assert!(!visto(&h).contains("desenhada"), "{:?}", h.infos);
}

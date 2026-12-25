//! Testes da 7G: o número de armação citado por uma prancha nunca volta, e a peça do Revit da prancha se acha pelo
//! número (com o mesmo nome), pela forma ou não se acha. Pela porta da frente (comandos e janelas), com peças em L.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use super::*;

/// Perna de 1,5 m de uma peça em L (dois sólidos do mesmo canto, caixas que se cruzam).
fn perna_a() -> SolidoConcreto {
    prisma([0.0, 0.0, 0.0], [1.5, 0.2, 3.0])
}

/// Perna de 1,2 m, a outra da L.
fn perna_b() -> SolidoConcreto {
    prisma([0.0, 0.0, 0.0], [0.2, 1.2, 3.4])
}

/// Número da armação da origem `texto` que está no desenho (o maior, se houver mais de uma).
fn armacao_de(h: &FakeHost, texto: &str) -> u32 {
    crate::armar_dwg::ler(h)
        .unwrap()
        .legiveis
        .iter()
        .filter(|p| p.origem.texto() == texto)
        .map(|p| p.id)
        .max()
        .unwrap_or(0)
}

/// Pilar «X» longe, e as duas pernas da L com nome vazio (`#1` e `#2`).
fn com_l_e_pilar(h: &mut FakeHost) {
    let x = peca_ifc(
        "#3",
        "Pilar X",
        vec![prisma([50.0, 0.0, 0.0], [0.3, 0.3, 3.0])],
    );
    let a = peca_ifc("#1", "", vec![perna_a()]);
    let b = peca_ifc("#2", "", vec![perna_b()]);
    grava_ifc(h, &[x, a, b]);
}

/// G1: a prancha da peça de maior número (a perna `#1`) é desarmada; a perna vizinha (`#2`, nome vazio, em L) é
/// armada depois. A armação nova leva número novo, e a prancha da `#1` fica vazia com o aviso, sem o aço da vizinha.
#[test]
fn g1_armacao_nova_de_vizinha_em_l_nao_pega_o_numero_citado() {
    let _t = trava();
    let mut h = FakeHost::default();
    com_l_e_pilar(&mut h);
    let (hx, ha, hb) = (
        aresta(&h, "#3", 0),
        aresta(&h, "#1", 0),
        aresta(&h, "#2", 0),
    );
    arma(&mut h, hx, &[]);
    arma(&mut h, ha, &[]);
    prancha_de(&mut h, ha, &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let de_a = armacao_de(&h, "#1.0");
    assert!(
        de_a > armacao_de(&h, "#3.0"),
        "a prancha é da de maior número"
    );
    apaga_armacao(&mut h, ha);
    limpa(&mut h);
    arma(&mut h, hb, &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let de_b = armacao_de(&h, "#2.0");
    assert!(
        de_b > de_a,
        "a armação nova da vizinha reaproveitou o número {de_a}: {de_b}"
    );
    limpa(&mut h);
    refaz_todas(&mut h, true);
    assert!(
        aco_do_papel(&h, "P1").is_empty(),
        "a prancha da perna desarmada mostra o aço da vizinha: {:?}",
        h.infos
    );
    assert!(visto(&h).contains("não está mais armada"), "{:?}", h.infos);
}

/// G2: a mesma sequência, com duas peças armadas depois da que saiu (várias peças, uma a uma): os números novos passam
/// do citado e nenhuma delas toma o da perna desarmada.
#[test]
fn g2_varias_pecas_armadas_de_uma_vez_passam_do_numero_citado() {
    let _t = trava();
    let mut h = FakeHost::default();
    let x = peca_ifc(
        "#3",
        "Pilar X",
        vec![prisma([50.0, 0.0, 0.0], [0.3, 0.3, 3.0])],
    );
    let a = peca_ifc("#1", "", vec![perna_a()]);
    let b = peca_ifc("#2", "", vec![perna_b()]);
    let z = peca_ifc(
        "#4",
        "Pilar Z",
        vec![prisma([80.0, 0.0, 0.0], [0.3, 0.3, 3.0])],
    );
    grava_ifc(&mut h, &[x, a, b, z]);
    let (hx, ha, hb, hz) = (
        aresta(&h, "#3", 0),
        aresta(&h, "#1", 0),
        aresta(&h, "#2", 0),
        aresta(&h, "#4", 0),
    );
    arma(&mut h, hx, &[]);
    arma(&mut h, ha, &[]);
    prancha_de(&mut h, ha, &[]);
    let de_a = armacao_de(&h, "#1.0");
    apaga_armacao(&mut h, ha);
    limpa(&mut h);
    // Peça do Revit é armada uma por vez (TRS_ARMAR): duas armações seguidas, depois da que saiu.
    arma(&mut h, hb, &[]);
    arma(&mut h, hz, &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let (de_b, de_z) = (armacao_de(&h, "#2.0"), armacao_de(&h, "#4.0"));
    assert!(
        de_b > de_a && de_z > de_a,
        "números novos esperados acima de {de_a}: #2 {de_b}, #4 {de_z}"
    );
    limpa(&mut h);
    refaz_todas(&mut h, true);
    assert!(
        aco_do_papel(&h, "P1").is_empty(),
        "a prancha mostra o aço de outra peça: {:?}",
        h.infos
    );
    assert!(visto(&h).contains("não está mais armada"), "{:?}", h.infos);
}

/// G3: IFC renumerado (o `#id` do IFC muda), com o mesmo nome e a mesma forma: a armação guarda o número, e a prancha
/// segue a peça sem aviso de que ela sumiu.
#[test]
fn g3_ifc_renumerado_com_o_mesmo_nome_e_forma_segue_a_peca() {
    let _t = trava();
    let mut h = FakeHost::default();
    grava_ifc(
        &mut h,
        &[
            peca_ifc("#1", "", vec![perna_a()]),
            peca_ifc("#2", "", vec![perna_b()]),
        ],
    );
    let ha = aresta(&h, "#1", 0);
    arma(&mut h, ha, &[]);
    prancha_de(&mut h, ha, &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let antes = aco_do_papel(&h, "P1");
    assert!(!antes.is_empty());
    grava_ifc(
        &mut h,
        &[
            peca_ifc("#7", "", vec![perna_a()]),
            peca_ifc("#2", "", vec![perna_b()]),
        ],
    );
    limpa(&mut h);
    refaz_todas(&mut h, true);
    assert_eq!(aco_do_papel(&h, "P1"), antes, "{:?}", h.infos);
    assert!(!visto(&h).contains("não está mais armada"), "{:?}", h.infos);
}

/// G4: a prancha de um pilar BIM é apagada com a armação dele (o último número). Os dois pilares armados depois, de
/// uma vez pela seleção (`TRS_ARMAR` com várias), passam do número que a prancha ainda cita.
#[test]
fn g4_varias_pecas_armadas_de_uma_vez_nao_reaproveitam_o_numero_citado() {
    let _t = trava();
    let mut h = FakeHost::default();
    let p1 = cria_armada(&mut h, pilar("P1", [10.0, 20.0, 0.0]), &[]);
    let p2 = criar_elemento(&mut h, pilar("P2", [30.0, 20.0, 0.0])).expect("peça");
    let p3 = criar_elemento(&mut h, pilar("P3", [50.0, 20.0, 0.0])).expect("peça");
    prancha_de(&mut h, p1, &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let de_p1 = armacao_de(&h, "P1");
    apaga_armacao(&mut h, p1);
    limpa(&mut h);
    h.set_selection(&[p2, p3]).expect("seleção");
    assert!(crate::comandos::despachar(&mut h, "TRS_ARMAR"));
    confirma(&mut h, &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let (de_p2, de_p3) = (armacao_de(&h, "P2"), armacao_de(&h, "P3"));
    assert!(
        de_p2 > de_p1 && de_p3 > de_p1 && de_p2 != de_p3,
        "números novos esperados acima de {de_p1}: P2 {de_p2}, P3 {de_p3}"
    );
}

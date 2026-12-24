//! Casos da revisão da 6D2b: armação que não pode sumir nem dobrar quando o Revit renumera e muda peças juntas, o que
//! muda entre a janela e a gravação, linha ilegível, peça pequena, e o nome na exportação.
use super::*;

const PAREDE: V3 = [4.0, 0.2, 3.0];

fn parede(id: &str, nome: &str, x: f64, m: V3) -> PecaConcreto {
    peca(id, nome, vec![caixa([x, 0.0, 0.0], m, 0.0)], Vec::new())
}

fn pilar(id: &str, nome: &str, x: f64, lado: f64) -> PecaConcreto {
    peca(
        id,
        nome,
        vec![caixa([x, 20.0, 0.0], [lado, 0.4, 3.0], 0.0)],
        Vec::new(),
    )
}

/// Importa de novo: troca o concreto guardado e refaz o 3D.
fn reimportar(h: &mut FakeHost, pecas: &[PecaConcreto]) {
    gravar_concreto_dwg(h, pecas).expect("concreto");
    concreto_3d::despachar(h);
}

fn barra_de(h: &FakeHost, linha: &DadosPeca) -> Handle {
    h.doc
        .entities()
        .find(|e| conjunto_dwg::id_do_carimbo(e).is_some_and(|c| linha.contem(c)))
        .map(|e| e.common().handle)
        .expect("barra da linha")
}

fn avisou(h: &FakeHost, trecho: &str) -> bool {
    h.infos.iter().any(|m| m.contains(trecho))
}

/// A linha de armação de origem dada (uma só).
fn linha(h: &FakeHost, origem: &str) -> DadosPeca {
    let achadas: Vec<DadosPeca> = linhas_ifc(h)
        .into_iter()
        .filter(|l| l.origem.texto() == origem)
        .collect();
    assert_eq!(achadas.len(), 1, "{origem}");
    achadas[0].clone()
}

/// O caso comum no Revit: a parede engrossou, e os números de TODAS as peças andaram. A armação antiga é achada pelo
/// nome e pelo lugar, a janela avisa, e confirmar troca (o aço não dobra).
#[test]
fn peca_que_mudou_e_foi_renumerada_acha_a_propria_armacao() {
    let _t = trava();
    let mut h = host_com(&[
        parede("#101", "Parede:25:900", 0.0, PAREDE),
        parede("#103", "Parede:25:901", 4.0, PAREDE),
    ]);
    armar_aresta(
        &mut h,
        "#101",
        Parte::Solido(0),
        &[("cobrimento", txt("4"))],
    );
    // #101 agora é a vizinha encostada, que nunca foi armada; a parede armada é #103 e tem 30 cm
    reimportar(
        &mut h,
        &[
            parede("#103", "Parede:25:900", 0.0, [4.0, 0.3, 3.0]),
            parede("#101", "Parede:25:901", 4.0, PAREDE),
        ],
    );
    // a vizinha é peça nova: nem o clique nem o apagar mexem no aço da outra
    let mut janela = clicar_aresta(&mut h, "#101", Parte::Solido(0)).expect("janela");
    assert_eq!(
        h.titulos.last().map(String::as_str),
        Some("TRSul: armar parede «Parede:25:901»")
    );
    assert!(!avisou(&h, "a peça mudou"));
    drop(janela);
    h.selecao = arestas_da_parte(&h, "#101", Parte::Solido(0));
    crate::armar::despachar_apagar(&mut h);
    h.selecao.clear();
    assert_eq!(linhas_ifc(&h).len(), 1, "{:?}", h.infos);
    h.erros.clear();
    // a parede certa abre como «rearmar», com os campos dela e o número antigo no aviso
    janela = clicar_aresta(&mut h, "#103", Parte::Solido(0)).expect("janela");
    assert_eq!(
        h.titulos.last().map(String::as_str),
        Some("TRSul: rearmar parede «Parede:25:900»")
    );
    assert!(avisou(
        &h,
        "a peça mudou desde a armação (medidas ou posição diferentes) e tem outro número no IFC (antes #101.0)"
    ));
    assert!(matches!(
        mapa_padrao(janela.as_ref()).get("cobrimento"),
        Some(DialogValue::Text(t)) if t == "4"
    ));
    confirmar(&mut h, &mut janela, &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let linhas = linhas_ifc(&h);
    assert_eq!(linhas.len(), 1);
    assert_eq!(linhas[0].origem.texto(), "#103.0");
    for p in pontos_do_registro(&h) {
        assert!(dentro_da_caixa(
            p,
            [0.0; 3],
            [4.0, 0.3, 3.0],
            0.0,
            0.04 - 0.0002
        ));
    }
}

/// Sem nome que ajude (todas iguais), vale o lugar: a barra e a aresta acham a mesma peça.
#[test]
fn nomes_iguais_vale_a_caixa_mais_parecida() {
    let _t = trava();
    let mut h = host_com(&[
        parede("#1", "Parede", 0.0, PAREDE),
        parede("#2", "Parede", 4.0, PAREDE),
    ]);
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    let barra = barra_de(&h, &linha(&h, "#1.0"));
    reimportar(
        &mut h,
        &[
            // a vizinha cresceu 50 cm para cima do lugar da armada, e ficou com o número dela
            parede("#1", "Parede", 3.5, [4.5, 0.2, 3.0]),
            parede("#2", "Parede", 0.0, [3.5, 0.2, 3.0]),
        ],
    );
    let pecas = ler_concreto_dwg(&h).expect("concreto");
    let armada = linha(&h, "#1.0");
    assert_eq!(solido_da_armacao(&armada, &pecas), Ok((1, 0)));
    assert!(clicar(&mut h, barra).is_some(), "{:?}", h.erros);
    let (lido, registro) = (
        armar_dwg::ler(&h).expect("armações"),
        conjunto_dwg::ler_registro(&h).expect("registro"),
    );
    assert!(armacao_do_solido(&lido, &registro, &pecas, 0, 0).is_none());
    assert_eq!(
        armacao_do_solido(&lido, &registro, &pecas, 1, 0).map(|a| a.1),
        Some(Ligacao::Mudou)
    );
}

/// Duas linhas com a mesma origem (A foi rearmada com o número que era de B, e B ainda não): se A muda depois, a linha
/// dela não se perde atrás da de B, que tem o `ultimo` maior.
#[test]
fn duas_linhas_da_mesma_origem_cada_peca_fica_com_a_sua() {
    let _t = trava();
    let mut h = host_com(&[pilar("#1", "A", 0.0, 0.4), pilar("#2", "B", 9.0, 0.4)]);
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    reimportar(
        &mut h,
        &[pilar("#2", "A", 0.0, 0.4), pilar("#1", "B", 9.0, 0.4)],
    );
    armar_aresta(&mut h, "#2", Parte::Solido(0), &[]); // A: linha #2.0
    reimportar(
        &mut h,
        &[pilar("#1", "A", 0.0, 0.4), pilar("#2", "B", 9.0, 0.4)],
    );
    armar_aresta(&mut h, "#2", Parte::Solido(0), &[]); // B: outra linha #2.0, de `ultimo` maior
    assert_eq!(
        linhas_ifc(&h)
            .iter()
            .filter(|l| l.origem.texto() == "#2.0")
            .count(),
        2
    );
    // A volta a ser #2 e alarga
    reimportar(
        &mut h,
        &[pilar("#2", "A", 0.0, 0.5), pilar("#1", "B", 9.0, 0.4)],
    );
    let de_b: Vec<String> = linhas_brutas(&h, "_nome=t:B");
    armar_aresta(&mut h, "#2", Parte::Solido(0), &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(avisou(&h, "a peça mudou"));
    assert_eq!(linhas_ifc(&h).len(), 2, "a de A foi trocada, não somada");
    assert_eq!(linhas_brutas(&h, "_nome=t:B"), de_b, "a de B não muda");
}

/// A peça andou para longe: é peça nova, mas a janela conta que a armação antiga ficou no desenho.
#[test]
fn peca_que_andou_avisa_da_armacao_que_ficou_para_tras() {
    let _t = trava();
    let mut h = host_com(&[pilar("#1", "P:7", 0.0, 0.4), pilar("#2", "P:8", 30.0, 0.4)]);
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    reimportar(
        &mut h,
        &[pilar("#5", "P:7", 2.0, 0.4), pilar("#6", "P:8", 30.0, 0.4)],
    );
    let janela = clicar_aresta(&mut h, "#5", Parte::Solido(0)).expect("janela");
    assert!(
        textos_da_janela(janela.as_ref())
            .iter()
            .any(|t| t.contains("armação sem peça no IFC (de «P:7», #1.0)")
                && t.contains("senão o aço dobra"))
    );
    // a outra peça, longe e de outro nome, não tem nada com isso
    h.infos.clear();
    assert!(clicar_aresta(&mut h, "#6", Parte::Solido(0)).is_some());
    assert!(!avisou(&h, "armação sem peça"));
}

/// Barra de uma armação antiga cuja peça já tem outra: rearmar trocaria a outra e deixaria esta. Recusa, com o caminho.
#[test]
fn barra_antiga_de_peca_com_outra_armacao_manda_apagar() {
    let _t = trava();
    let p = pilar("#1", "P", 0.0, 0.4);
    let mut h = host_com(std::slice::from_ref(&p));
    gravar_linha_manual(&mut h, &p, 0, true);
    gravar_linha_manual(&mut h, &p, 0, true);
    let linhas = linhas_ifc(&h);
    let (velha, nova) = (barra_de(&h, &linhas[0]), barra_de(&h, &linhas[1]));
    assert!(clicar(&mut h, velha).is_none());
    let recusa = "TRS_ARMAR: a peça desta barra já tem outra armação; apague a desta barra com TRS_ARMARAPAGAR";
    assert_eq!(h.erros, vec![recusa.to_owned()]);
    // pela seleção, a mesma recusa, com um prefixo só
    h.erros.clear();
    let _ = crate::armar_varias::abrir(&mut h, &[velha], crate::armar_varias::Vinda::Selecionar);
    assert_eq!(h.erros, vec![recusa.to_owned()]);
    assert!(clicar(&mut h, nova).is_some());
}

/// Entre a janela e a gravação o IFC foi reimportado, e o número da peça passou a ser de outra: nada muda.
#[test]
fn ifc_reimportado_com_a_janela_aberta_nao_arma_a_peca_errada() {
    let _t = trava();
    let ab = [pilar("#1", "A", 0.0, 0.4), pilar("#2", "B", 9.0, 0.5)];
    let trocadas = [pilar("#2", "A", 0.0, 0.4), pilar("#1", "B", 9.0, 0.5)];
    let mut h = host_com(&ab);
    armar_aresta(&mut h, "#2", Parte::Solido(0), &[]);
    let antes = linhas_brutas(&h, "|I:");
    let recusa = "TRS_ARMAR: a peça ou a armação dela mudou desde que a janela abriu; nada mudou agora; rode TRS_ARMAR e clique nela de novo";
    for pares in [vec![], vec![("receita", opcao(1))]] {
        reimportar(&mut h, &ab);
        h.erros.clear();
        let mut janela = clicar_aresta(&mut h, "#1", Parte::Solido(0)).expect("janela de A");
        reimportar(&mut h, &trocadas);
        confirmar(&mut h, &mut janela, &pares);
        assert_eq!(h.erros, vec![recusa.to_owned()]);
        assert!(h.janela_aberta.is_none());
        assert_eq!(linhas_brutas(&h, "|I:"), antes, "a armação de B não muda");
    }
}

/// Entre a janela e a gravação a armação da peça foi apagada (undo, por exemplo) ou trocada: a janela não vale mais.
#[test]
fn armacao_que_mudou_com_a_janela_aberta_recusa() {
    let _t = trava();
    let mut h = host_com(&[pilar("#1", "A", 0.0, 0.4)]);
    let mut primeira = clicar_aresta(&mut h, "#1", Parte::Solido(0)).expect("janela");
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    let armada = linhas_brutas(&h, "|I:");
    confirmar(&mut h, &mut primeira, &[]);
    assert!(h.erros.last().is_some_and(|e| e.contains("mudou desde")));
    assert_eq!(linhas_brutas(&h, "|I:"), armada);
    let mut segunda = clicar_aresta(&mut h, "#1", Parte::Solido(0)).expect("janela");
    h.selecao = arestas_da_parte(&h, "#1", Parte::Solido(0));
    crate::armar::despachar_apagar(&mut h);
    h.selecao.clear();
    confirmar(&mut h, &mut segunda, &[]);
    assert!(linhas_ifc(&h).is_empty());
}

/// Estraga o tipo da única linha `I:` do desenho (como a de uma versão futura): ela deixa de se ler.
fn estraga_linha(h: &mut FakeHost) {
    let mut entradas = h.xrecords.get(NOME_PECAS).expect("armações").clone();
    for e in &mut entradas {
        if let ocs_plugin_api::host::XRecordValue::String(t) = &mut e.value {
            *t = t.replace("|pilar|", "|tubulão|");
        }
    }
    h.xrecords.insert(NOME_PECAS.to_owned(), entradas);
}

/// Linha ilegível de peça renumerada: a peça dela é recusada (senão o aço dobra), e a que ficou com o número, não.
#[test]
fn linha_ilegivel_segue_a_peca_e_nao_o_numero() {
    let _t = trava();
    let mut h = host_com(&[pilar("#1", "A", 0.0, 0.4), pilar("#2", "B", 9.0, 0.5)]);
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    estraga_linha(&mut h);
    assert!(linhas_ifc(&h).is_empty());
    reimportar(
        &mut h,
        &[pilar("#2", "A", 0.0, 0.4), pilar("#1", "B", 9.0, 0.5)],
    );
    assert!(clicar_aresta(&mut h, "#2", Parte::Solido(0)).is_none());
    assert!(
        h.erros.last().is_some_and(|e| e.contains("não se lê")),
        "{:?}",
        h.erros
    );
    h.erros.clear();
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(linhas_ifc(&h).len(), 1);
    // sem conjunto no registro, a linha ilegível não trava a peça
    let ids: Vec<u32> = conjunto_dwg::ler_registro(&h)
        .expect("registro")
        .conjuntos
        .iter()
        .map(|c| c.id)
        .filter(|id| !linhas_ifc(&h)[0].contem(*id))
        .collect();
    let mut registro = conjunto_dwg::ler_registro(&h).expect("registro");
    for id in ids {
        registro.remover(id);
    }
    conjunto_dwg::gravar_registro(&mut h, &registro).expect("registro");
    assert!(clicar_aresta(&mut h, "#2", Parte::Solido(0)).is_some());
}

/// Duas peças iguais no mesmo lugar (erro de modelo): o lugar tem uma armação só, e ela não dobra.
#[test]
fn pecas_iguais_no_mesmo_lugar_tem_uma_armacao_so() {
    let _t = trava();
    let mut h = host_com(&[pilar("#1", "A", 0.0, 0.4), pilar("#2", "B", 0.0, 0.4)]);
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    let n = pontos_do_registro(&h).len();
    armar_aresta(&mut h, "#2", Parte::Solido(0), &[]);
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(linhas_ifc(&h).len(), 1);
    assert_eq!(pontos_do_registro(&h).len(), n);
}

/// Bloco pequeno: a recusa diz por quê. Peça estreita: arma, e a mensagem conta o que ficou sem barra.
#[test]
fn peca_pequena_diz_por_que_nao_arma_e_a_estreita_conta_os_trechos() {
    let _t = trava();
    let bloco = |m: V3| {
        [peca(
            "#1",
            "Bloco",
            vec![caixa([0.0; 3], m, 0.0)],
            Vec::new(),
        )]
    };
    let mut h = host_com(&bloco([0.2, 0.2, 0.2]));
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[("receita", opcao(3))]);
    if let Some(mut janela) = h.janela_aberta.take() {
        confirmar(&mut h, &mut janela, &[]);
    }
    assert_eq!(
        h.erros,
        vec!["TRS_ARMAR: peça pequena demais para esta receita: toda barra sairia com menos de 30 cm; troque a receita ou lance as barras com TRS_BARRA".to_owned()]
    );
    assert!(linhas_ifc(&h).is_empty());
    let mut h = host_com(&bloco([4.0, 0.33, 0.2]));
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[("receita", opcao(3))]);
    if let Some(mut janela) = h.janela_aberta.take() {
        confirmar(&mut h, &mut janela, &[]);
    }
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        h.infos
            .last()
            .is_some_and(|m| m.contains("trecho(s) menor(es) que 30 cm não armado(s)")),
        "{:?}",
        h.infos
    );
    // a laje larga não tem trecho curto, e não tem a linha
    let mut h = host_com(&bloco([4.0, 3.0, 0.2]));
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    assert!(!avisou(&h, "trecho(s)"), "{:?}", h.infos);
}

/// O nome longo perde o meio: o número do elemento, no fim, separa duas peças do mesmo tipo.
#[test]
fn nome_longo_guarda_o_numero_do_elemento() {
    let tipo = "Parede básica:Parede de concreto armado moldada no local, 25 cm, fck 30";
    let (a, b) = (
        nome_do_revit(&format!("{tipo}:345678")),
        nome_do_revit(&format!("{tipo}:345679")),
    );
    assert_ne!(a, b);
    assert!(a.starts_with("Parede básica:Parede") && a.ends_with(":345678"));
    assert!(a.contains('…') && a.chars().count() == 60 && b.chars().count() == 60);
    let justo = "x".repeat(60);
    assert_eq!(nome_do_revit(&justo), justo);
}

/// Exportação: duas peças do Revit de mesmo nome, ou uma com o id de uma peça BIM, não se misturam; os dois sólidos de
/// uma peça ficam no mesmo nome.
#[test]
fn nome_repetido_na_exportacao_leva_a_origem() {
    let _t = trava();
    let mut h = host_com(&[
        pilar("#1", "Pilar", 0.0, 0.4),
        pilar("#2", "Pilar", 9.0, 0.4),
        pilar("#3", " p1", 18.0, 0.4),
        peca(
            "#4",
            "Dois",
            vec![
                caixa([30.0, 0.0, 0.0], [0.4, 0.4, 3.0], 0.0),
                caixa([33.0, 0.0, 0.0], [0.4, 0.4, 3.0], 0.0),
            ],
            Vec::new(),
        ),
    ]);
    criar_elemento(&mut h, pilar_bim("P1", 50.0)).expect("pilar BIM");
    for (id, k) in [("#1", 0), ("#2", 0), ("#3", 0), ("#4", 0), ("#4", 1)] {
        armar_aresta(&mut h, id, Parte::Solido(k), &[]);
    }
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let nomes: std::collections::BTreeSet<String> = crate::conjuntos_ifc::nomes_de_peca(&h)
        .expect("nomes")
        .into_values()
        .collect();
    let esperados = ["Dois", "Pilar (#1.0)", "Pilar (#2.0)", "p1 (#3.0)"];
    assert_eq!(nomes.into_iter().collect::<Vec<_>>(), esperados);
}

/// Dados que não se leem: um prefixo só em cada caminho (clique, seleção e apagar).
#[test]
fn erro_de_leitura_sai_com_um_prefixo_so() {
    let _t = trava();
    let mut h = host_com(&[pilar("#1", "A", 0.0, 0.4)]);
    let arestas = arestas_da_parte(&h, "#1", Parte::Solido(0));
    h.xrecords.insert(
        crate::armadura_concreto::NOME_CONCRETO.to_owned(),
        vec![ocs_plugin_api::host::XRecordEntry::int16(70, 99)],
    );
    let _ = clicar(&mut h, arestas[0]);
    let _ = crate::armar_varias::abrir(&mut h, &arestas, crate::armar_varias::Vinda::Selecionar);
    h.selecao = arestas;
    crate::armar::despachar_apagar(&mut h);
    assert_eq!(h.erros.len(), 3, "{:?}", h.erros);
    for (erro, comando) in h
        .erros
        .iter()
        .zip(["TRS_ARMAR", "TRS_ARMAR", "TRS_ARMARAPAGAR"])
    {
        assert!(erro.starts_with(&format!("{comando}: ")), "{erro}");
        assert_eq!(erro.matches("TRS_ARMAR").count(), 1, "{erro}");
    }
}

/// O mesmo com as duas peças sem armação: só a forma diz que o número #1 passou para outra peça.
#[test]
fn ifc_reimportado_sem_armacao_nenhuma_tambem_recusa() {
    let _t = trava();
    let mut h = host_com(&[pilar("#1", "A", 0.0, 0.4), pilar("#2", "B", 9.0, 0.5)]);
    let mut janela = clicar_aresta(&mut h, "#1", Parte::Solido(0)).expect("janela de A");
    reimportar(
        &mut h,
        &[pilar("#2", "A", 0.0, 0.4), pilar("#1", "B", 9.0, 0.5)],
    );
    confirmar(&mut h, &mut janela, &[]);
    assert!(h.erros.last().is_some_and(|e| e.contains("mudou desde")));
    assert!(linhas_ifc(&h).is_empty());
}

/// Depois de rearmar a peça que mudou, a linha guarda a forma NOVA: o clique seguinte não avisa mais.
#[test]
fn rearmar_a_peca_que_mudou_grava_a_forma_nova() {
    let _t = trava();
    let mut h = host_com(&[pilar("#1", "A", 0.0, 0.4)]);
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    reimportar(&mut h, &[pilar("#7", "A", 0.0, 0.5)]);
    armar_aresta(&mut h, "#7", Parte::Solido(0), &[]);
    assert!(avisou(&h, "a peça mudou desde a armação"));
    h.infos.clear();
    assert!(clicar_aresta(&mut h, "#7", Parte::Solido(0)).is_some());
    assert!(!avisou(&h, "a peça mudou"), "{:?}", h.infos);
    assert!(!avisou(&h, "outro número"), "{:?}", h.infos);
}

/// O clique numa barra acha a peça que só mudou de número.
#[test]
fn barra_de_peca_renumerada_abre_o_rearmar() {
    let _t = trava();
    let mut h = host_com(&[pilar("#1", "A", 0.0, 0.4)]);
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    reimportar(
        &mut h,
        &[pilar("#1", "B", 9.0, 0.5), pilar("#2", "A", 0.0, 0.4)],
    );
    let barra = barra_de(&h, &linha(&h, "#1.0"));
    assert!(clicar(&mut h, barra).is_some(), "{:?}", h.erros);
    assert_eq!(
        h.titulos.last().map(String::as_str),
        Some("TRSul: rearmar pilar «A»")
    );
}

/// A troca de receita vence como a gravação: depois do prazo não abre janela nenhuma.
#[test]
fn troca_de_receita_vencida_nao_abre_a_janela() {
    let _t = trava();
    let p = pilar("#1", "A", 0.0, 0.4);
    let mut h = host_com(std::slice::from_ref(&p));
    let velho = Instant::now()
        .checked_sub(Duration::from_secs(60))
        .expect("instante");
    *TROCA.lock().expect("trava da troca") = Some((
        velho,
        Troca {
            origem: "#1.0".into(),
            tipo: TipoArmacao::Viga,
            forma: armar_ifc::assinatura(&p, 0).expect("assinatura"),
        },
    ));
    abrir_receita(&mut h);
    assert!(h.janela_aberta.is_none());
    assert_eq!(h.erros, vec![crate::armar::TEXTO_VENCIDO.to_owned()]);
}

/// Várias BIM depois de uma laje do Revit com ângulo: a janela de várias abre com o ângulo da tabela.
#[test]
fn varias_bim_depois_de_peca_do_revit_nao_herdam_o_angulo() {
    let _t = trava();
    let mut h = host_com(&[peca(
        "#1",
        "R",
        vec![caixa([0.0; 3], [6.0, 4.0, 0.3], 0.0)],
        Vec::new(),
    )]);
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[("angulo", txt("30"))]);
    let lajes = ["LB1", "LB2"].map(|id| {
        let x = if id == "LB1" { 20.0 } else { 40.0 };
        criar_elemento(&mut h, laje_bim(id, x)).expect("laje BIM")
    });
    h.set_selection(&lajes).expect("seleção");
    assert!(crate::comandos::despachar(&mut h, "TRS_ARMAR"));
    let janela = h.janela_aberta.take();
    assert!(janela.is_some(), "{:?}", h.erros);
    assert_eq!(
        angulo_da(janela.as_deref()),
        Some(DialogValue::Text("0".to_owned()))
    );
}

/// O pilar armado continua no IFC com a mesma forma, mas o nome dele passou para outra peça que o cruza: a armação é da
/// geometria que casa, e a outra é peça nova.
#[test]
fn armacao_de_peca_que_continua_no_ifc_nao_vai_para_a_do_mesmo_nome() {
    let _t = trava();
    let mut h = host_com(&[pilar("#1", "A", 0.0, 0.4)]);
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    let antes = linhas_brutas(&h, "|I:");
    reimportar(
        &mut h,
        &[pilar("#1", "B", 0.0, 0.4), pilar("#2", "A", 0.2, 0.5)],
    );
    armar_aresta(&mut h, "#2", Parte::Solido(0), &[]);
    assert_eq!(linhas_ifc(&h).len(), 2, "{:?}", h.infos);
    assert!(linhas_brutas(&h, "|I:").contains(&antes[0]));
}

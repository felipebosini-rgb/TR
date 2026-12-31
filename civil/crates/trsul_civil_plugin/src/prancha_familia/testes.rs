//! Testes de `prancha_familia`: a família da armação e a da fôrma com o MESMO nome de prancha não se veem nem se
//! apagam; e a conta do nome da folha (prefixo, volta e limite) vale para as duas.

use ocs_plugin_api::host::HostApi;
use ocs_plugin_api::host::document::entities::{Line, Viewport};
use ocs_plugin_api::host::document::types::Vector3;
use ocs_plugin_api::host::{EntityType, Handle, TableOperation};

use super::*;
use crate::teste_host::FakeHost;

/// Linha de teste no layout `layout`, com o XDATA `familia` da prancha `nome`. Devolve o handle.
fn linha_com_xdata(h: &mut FakeHost, layout: &str, familia: &Familia, nome: &str) -> Handle {
    let bloco = bloco_do_layout(h, layout).expect("bloco do layout de teste");
    let mut linha = Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(1.0, 0.0, 0.0));
    linha.common.owner_handle = bloco;
    linha
        .common
        .extended_data
        .add_record(carimbo(familia, false, nome, &[]));
    h.add_entity(EntityType::Line(linha))
}

/// Layouts `TRS-ARM-P1-01` (armação) e `TRS-FOR-P1-01` (fôrma), cada um com uma linha da sua família.
fn host_com_duas_familias() -> (FakeHost, Handle, Handle) {
    let mut h = FakeHost::default();
    for layout in ["TRS-ARM-P1-01", "TRS-FOR-P1-01"] {
        h.table_operation(TableOperation::LayoutCreate {
            name: layout.into(),
        })
        .expect("layout de teste");
    }
    let arm = linha_com_xdata(&mut h, "TRS-ARM-P1-01", &ARMADURA, "P1");
    let forma = linha_com_xdata(&mut h, "TRS-FOR-P1-01", &FORMA, "P1");
    (h, arm, forma)
}

#[test]
fn folhas_de_cada_familia_nao_se_veem_com_o_mesmo_nome() {
    let (h, _, _) = host_com_duas_familias();
    let arm: Vec<String> = layouts_da_familia(&ARMADURA, &h, "P1")
        .into_iter()
        .map(|(n, _, _)| n)
        .collect();
    let forma: Vec<String> = layouts_da_familia(&FORMA, &h, "P1")
        .into_iter()
        .map(|(n, _, _)| n)
        .collect();
    assert_eq!(arm, vec!["TRS-ARM-P1-01".to_owned()]);
    assert_eq!(forma, vec!["TRS-FOR-P1-01".to_owned()]);
    assert_eq!(indice_da_folha(&FORMA, "P1", "TRS-ARM-P1-01"), None);
    assert_eq!(indice_da_folha(&ARMADURA, "P1", "TRS-FOR-P1-01"), None);
}

#[test]
fn entidades_de_cada_familia_nao_se_veem_nem_se_apagam_com_o_mesmo_nome() {
    let (mut h, arm, forma) = host_com_duas_familias();
    assert_eq!(entidades_nossas(&ARMADURA, &h, "P1"), vec![arm]);
    assert_eq!(entidades_nossas(&FORMA, &h, "P1"), vec![forma]);
    assert!(!e_nossa(&FORMA, &h, arm, "P1"));
    assert!(!e_nossa(&ARMADURA, &h, forma, "P1"));

    // Apagar a armação não toca na fôrma, e o contrário.
    assert_eq!(apagar_nossas_entidades(&ARMADURA, &mut h, "P1"), Ok(1));
    assert_eq!(entidades_nossas(&FORMA, &h, "P1"), vec![forma]);
    assert!(h.doc.entities().any(|e| e.common().handle == forma));
    assert_eq!(apagar_nossas_entidades(&FORMA, &mut h, "P1"), Ok(1));
    assert!(!h.doc.entities().any(|e| e.common().handle == forma));
}

#[test]
fn entidade_de_uma_familia_num_layout_da_outra_e_alheia_e_nao_e_apagada() {
    let (mut h, _, forma) = host_com_duas_familias();
    // Uma linha da fôrma caiu no layout da armação: para a armação ela é alheia, e não sai com o apagar dela.
    let estranha = linha_com_xdata(&mut h, "TRS-ARM-P1-01", &FORMA, "P1");
    let bloco_arm = bloco_do_layout(&h, "TRS-ARM-P1-01").expect("bloco da armação");
    assert!(tem_entidade_alheia(&ARMADURA, &h, bloco_arm, "P1"));
    assert!(!entidades_nossas(&ARMADURA, &h, "P1").contains(&estranha));
    assert_eq!(apagar_nossas_entidades(&ARMADURA, &mut h, "P1"), Ok(1));
    assert!(h.doc.entities().any(|e| e.common().handle == estranha));
    assert!(h.doc.entities().any(|e| e.common().handle == forma));
}

#[test]
fn nome_da_folha_da_fomra_tem_o_prefixo_e_a_volta() {
    assert_eq!(FORMA.prefixo, "TRS-FOR-");
    assert_eq!(FORMA.prefixo.len(), ARMADURA.prefixo.len());
    assert_eq!(nome_da_folha(&FORMA, "P1", 0), "TRS-FOR-P1-01");
    assert_eq!(indice_da_folha(&FORMA, "P1", "TRS-FOR-P1-01"), Some(0));
    assert_eq!(indice_da_folha(&FORMA, "P1", "trs-for-p1-01"), Some(0));
    assert_eq!(indice_da_folha(&FORMA, "P1", "TRS-FOR-P1-1"), None);
}

#[test]
fn nome_da_folha_com_o_slug_maximo_cabe_no_limite_do_layout() {
    // Limite do slug é 60 letras (`prancha_registro::nome_valido`); o layout aceita até 255. Vale para as duas famílias.
    let nome = "A".repeat(60);
    for f in [&ARMADURA, &FORMA] {
        let layout = nome_da_folha(f, &nome, 98);
        assert_eq!(layout.len(), f.prefixo.len() + 60 + 1 + 2);
        assert!(layout.len() <= 255);
        assert_eq!(indice_da_folha(f, &nome, &layout), Some(98));
    }
}

#[test]
fn camadas_para_preto_so_as_pedidas_e_as_de_corte_nao_pretas() {
    // Pedidas por nome (ARM-X, cor 3) entram; de corte (prefixo CORTE, cor 2) entram; CORTE B é preta (7) e fica
    // de fora; PAREDE não é pedida nem de corte e fica de fora.
    let mut h = FakeHost::default();
    for (nome, cor) in [("ARM-X", 3), ("CORTE A", 2), ("CORTE B", 7), ("PAREDE", 1)] {
        let mut camada = ocs_plugin_api::host::document::Layer::new(nome);
        camada.color = Color::Index(cor);
        h.doc.layers.add(camada).expect("camada de teste");
    }
    let saida = camadas_para_preto(&h, &["ARM-X"], &["CORTE"]);
    let nomes: Vec<&str> = saida.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(nomes, vec!["ARM-X", "CORTE A"]);
}

/// Viewport de corte `corte` no layout `layout` (XDATA da janela: classe, versão, nome, corte, folha, x, y), com o
/// centro em `centro`. Devolve o handle.
fn janela_no_layout(
    h: &mut FakeHost,
    layout: &str,
    corte: &str,
    gravado: [f64; 2],
    centro: [f64; 2],
) -> Handle {
    let bloco = bloco_do_layout(h, layout).expect("bloco do layout de teste");
    let mut vp = Viewport::new();
    vp.center = Vector3::new(centro[0], centro[1], 0.0);
    vp.common.owner_handle = bloco;
    let extra = [
        corte.to_owned(),
        "0".to_owned(),
        format!("{:.6}", gravado[0]),
        format!("{:.6}", gravado[1]),
    ];
    vp.common
        .extended_data
        .add_record(carimbo(&ARMADURA, true, "P1", &extra));
    h.add_entity(EntityType::Viewport(Box::new(vp)))
}

#[test]
fn duas_janelas_da_mesma_folha_fica_a_de_menos_de_um_centesimo_em_qualquer_ordem() {
    // Duas janelas do corte A na mesma folha (0), com o XDATA gravado em (100, 50): uma 0,005 mm dele (não conta como
    // movida) e uma 0,02 mm dele (conta). A folha é a mesma, então quem decide é o desvio: fica a de 0,005 mm, nas
    // duas ordens de inclusão. Sem janela movida no mapa, e o aviso diz que havia duas.
    for dentro_primeiro in [true, false] {
        let mut h = FakeHost::default();
        h.table_operation(TableOperation::LayoutCreate {
            name: "TRS-ARM-P1-01".into(),
        })
        .expect("layout de teste");
        let (dentro, fora) = ([100.005, 50.0], [100.02, 50.0]);
        if dentro_primeiro {
            janela_no_layout(&mut h, "TRS-ARM-P1-01", "A", [100.0, 50.0], dentro);
            janela_no_layout(&mut h, "TRS-ARM-P1-01", "A", [100.0, 50.0], fora);
        } else {
            janela_no_layout(&mut h, "TRS-ARM-P1-01", "A", [100.0, 50.0], fora);
            janela_no_layout(&mut h, "TRS-ARM-P1-01", "A", [100.0, 50.0], dentro);
        }
        let (movidas, avisos) = janelas_movidas(&ARMADURA, &h, "P1");
        assert!(movidas.is_empty(), "ordem {dentro_primeiro}: {movidas:?}");
        assert_eq!(
            avisos,
            vec!["o corte A tinha 2 janelas na prancha P1; ficou uma".to_owned()],
            "ordem {dentro_primeiro}"
        );
    }
}

#[test]
fn duas_janelas_movidas_da_mesma_folha_fica_a_de_menor_desvio_em_qualquer_ordem() {
    // Duas janelas do corte A na folha 0, as duas movidas (0,02 mm e 0,5 mm do gravado (100, 50)). Mesma folha e as duas
    // contam como movidas: quem decide é o menor desvio. Vale nas duas ordens de inclusão (valor pela regra do desvio).
    for perto_primeiro in [true, false] {
        let mut h = FakeHost::default();
        h.table_operation(TableOperation::LayoutCreate {
            name: "TRS-ARM-P1-01".into(),
        })
        .expect("layout de teste");
        let (perto, longe) = ([100.02, 50.0], [100.5, 50.0]);
        if perto_primeiro {
            janela_no_layout(&mut h, "TRS-ARM-P1-01", "A", [100.0, 50.0], perto);
            janela_no_layout(&mut h, "TRS-ARM-P1-01", "A", [100.0, 50.0], longe);
        } else {
            janela_no_layout(&mut h, "TRS-ARM-P1-01", "A", [100.0, 50.0], longe);
            janela_no_layout(&mut h, "TRS-ARM-P1-01", "A", [100.0, 50.0], perto);
        }
        let (movidas, avisos) = janelas_movidas(&ARMADURA, &h, "P1");
        let escolhida = movidas.get("A").expect("o corte A conta como movido");
        assert_eq!(escolhida.folha, 0, "ordem {perto_primeiro}");
        assert!(
            (escolhida.centro_mm[0] - 100.02).abs() < 1e-9,
            "ordem {perto_primeiro}: centro {:?}",
            escolhida.centro_mm
        );
        assert_eq!(avisos.len(), 1, "ordem {perto_primeiro}");
    }
}

#[test]
fn janela_a_exatamente_um_centesimo_de_mm_nao_conta_como_movida() {
    // «Mais de 0,01 mm»: o desvio igual a 0,01 exato (gravado (0, 0), centro (0,01; 0), `hypot` exato) não é movida.
    let mut h = FakeHost::default();
    h.table_operation(TableOperation::LayoutCreate {
        name: "TRS-ARM-P1-01".into(),
    })
    .expect("layout de teste");
    janela_no_layout(&mut h, "TRS-ARM-P1-01", "A", [0.0, 0.0], [0.01, 0.0]);
    let (movidas, _) = janelas_movidas(&ARMADURA, &h, "P1");
    assert!(movidas.is_empty(), "{movidas:?}");
}

#[test]
fn pdf_de_cada_familia_tem_nome_proprio_com_o_mesmo_nome_de_prancha() {
    let dwg = Path::new("/obra/casa.dwg");
    let pdf = |f| caminho_pdf_prancha(f, dwg, "P1");
    assert_eq!(pdf(&ARMADURA), Some(PathBuf::from("/obra/casa-P1.pdf")));
    assert_eq!(pdf(&FORMA), Some(PathBuf::from("/obra/casa-P1.forma.pdf")));
}

//! Testes da D3 (r3) de volumes e terreno final que saíram de `cava_testes_d` (800 linhas): o renomear
//! e a regravação com o terreno final de duas cavas (`i1`, `i1b`), a cava regravada sem terreno final
//! (`i1c`) e o painel de outro desenho (`p2`). Acrescentam-se: a conferência de nome e de registro dos
//! botões (I-1) e os textos exatos do pendente de `TRS_CAVASECAO` e `TRS_CAVAVOLUMES` (M-3).

use ocs_plugin_api::host::HostApi;

use crate::cava_desenho::superficies_com_nome;
use crate::cava_secao;
use crate::cava_testes::*;
use crate::cava_testes_d::{
    aviso_do_terreno_apagado, cava_2_pela_pre_selecao, escolher_na_janela, grupo_em,
};
use crate::cava_volumes::{
    CavaDoPainel, despachar_terreno, despachar_volumes, executar_terreno_escolhida,
    executar_volumes_escolhida, exportar_csv_cava, limpar_painel_atual, painel_atual,
    recalcular_volumes, terreno_do_painel,
};
use crate::projeto::{gravar_registro, texto_do_registro};
use crate::projeto_dwg::DICIONARIO;
use crate::teste_host::FakeHost;

/// Terreno final das duas cavas (1ª e 2ª), cada um pela janela de escolha de `TRS_CAVATERRENOFINAL`.
fn terrenos_finais_das_duas(h: &mut FakeHost) {
    for indice in [0, 1] {
        despachar_terreno(h);
        escolher_na_janela(h, indice);
        executar_terreno_escolhida(h);
    }
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(
        superficies_com_nome(&h.doc, "Cava 1 - terreno final").len(),
        1
    );
    assert_eq!(
        superficies_com_nome(&h.doc, "Cava 2 - terreno final").len(),
        1
    );
}

/// Os três botões do painel recusam com o texto exato e nada muda: desenho, janelas, painel e mensagens.
fn recusa_os_tres_botoes(h: &mut FakeHost) {
    let antes: Option<CavaDoPainel> = painel_atual();
    let eventos = h.eventos.len();
    let janelas = h.janelas;
    let paineis = h.paineis.len();
    let infos = h.infos.len();
    let erros = h.erros.len();
    let entidades = h.doc.entities().count();
    let sujo = h.sujo;

    recalcular_volumes(h);
    terreno_do_painel(h);
    exportar_csv_cava(h);
    let msg = "o painel é de outro desenho ou a cava mudou; rode TRS_CAVAVOLUMES de novo";
    let esperado = [
        format!("TRS_CAVAVOLUMES_RECALCULAR: {msg}"),
        format!("TRS_CAVATERRENOFINAL_PAINEL: {msg}"),
        format!("TRS_CAVAVOLUMES_CSV: {msg}"),
    ];
    assert_eq!(h.erros.len(), erros + 3, "{:?}", h.erros);
    for (i, texto) in esperado.iter().enumerate() {
        assert_eq!(h.erros[erros + i], *texto);
    }
    assert_eq!(h.eventos.len(), eventos, "algum botão mexeu no desenho");
    assert_eq!(h.janelas, janelas);
    assert_eq!(h.paineis.len(), paineis);
    assert_eq!(h.infos.len(), infos);
    assert_eq!(
        h.doc.entities().count(),
        entidades,
        "entidade criada ou apagada"
    );
    assert_eq!(h.sujo, sujo);
    assert_eq!(painel_atual(), antes, "o painel mudou");
}

#[test]
pub(crate) fn i1_renomear_pelo_trs_cava_nao_deixa_terreno_final_antigo() {
    let _t = trava();
    limpar_painel_atual();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    cava_2_pela_pre_selecao(&mut h);
    terrenos_finais_das_duas(&mut h);
    let segundo = superficies_com_nome(&h.doc, "Cava 2 - terreno final");
    h.infos.clear();
    grava_pela_janela(&mut h, Some("CAVA_01"), "Cava X", linha_gravada(), &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        superficies_com_nome(&h.doc, "Cava 1 - terreno final").is_empty(),
        "sobrou o terreno final com o nome antigo"
    );
    assert!(superficies_com_nome(&h.doc, "Cava 1 - escavação").is_empty());
    assert_eq!(superficies_com_nome(&h.doc, "Cava X - escavação").len(), 1);
    // O terreno final da 2ª cava não é tocado pelo renomear da 1ª (mesmo handle).
    assert_eq!(
        superficies_com_nome(&h.doc, "Cava 2 - terreno final"),
        segundo,
        "o renomear da 1ª cava mexeu no terreno final da 2ª"
    );
    // O renomear avisa, com o nome atual da cava, como a regravação.
    assert!(
        h.infos
            .iter()
            .any(|i| *i == aviso_do_terreno_apagado("Cava X")),
        "{:?}",
        h.infos
    );
}

#[test]
pub(crate) fn i1b_regravar_com_terreno_final_apaga_no_grupo_e_avisa() {
    let _t = trava();
    limpar_painel_atual();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    cava_2_pela_pre_selecao(&mut h);
    terrenos_finais_das_duas(&mut h);
    let velho = superficies_com_nome(&h.doc, "Cava 1 - terreno final");
    assert_eq!(velho.len(), 1);
    let segundo = superficies_com_nome(&h.doc, "Cava 2 - terreno final");
    h.sequencia.clear();
    h.eventos.clear();
    h.infos.clear();
    grava_pela_janela(&mut h, Some("CAVA_01"), "Cava 1", linha_gravada(), &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(superficies_com_nome(&h.doc, "Cava 1 - terreno final").is_empty());
    assert!(!existe(&h, velho[0]));
    // A regravação da 1ª cava não toca no terreno final da 2ª (mesmo handle).
    assert_eq!(
        superficies_com_nome(&h.doc, "Cava 2 - terreno final"),
        segundo,
        "a regravação da 1ª cava mexeu no terreno final da 2ª"
    );
    assert!(
        h.infos
            .iter()
            .any(|i| *i == aviso_do_terreno_apagado("Cava 1")),
        "{:?}",
        h.infos
    );
    // A remoção e a gravação do XRecord ficam dentro do grupo de desfazer.
    let (ini, fim) = grupo_em(&h.eventos, "TRSul: cava");
    assert!(
        h.eventos[ini..fim].iter().any(|e| e == "remove_entity"),
        "{:?}",
        h.eventos
    );
    assert!(
        h.eventos[ini..fim]
            .iter()
            .any(|e| e.starts_with("update_xrecord") || e.starts_with("create_xrecord")),
        "{:?}",
        h.eventos
    );
}

#[test]
pub(crate) fn i1c_regravar_sem_terreno_final_nao_avisa() {
    let _t = trava();
    limpar_painel_atual();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    h.infos.clear();
    grava_pela_janela(&mut h, Some("CAVA_01"), "Cava 1", linha_gravada(), &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(superficies_com_nome(&h.doc, "Cava 1 - escavação").len(), 1);
    assert!(
        !h.infos.iter().any(|i| i.contains("terreno final")),
        "{:?}",
        h.infos
    );
}

#[test]
pub(crate) fn p2_painel_de_outro_desenho_recusa_os_tres_botoes_e_nada_muda() {
    let _t = trava();
    limpar_painel_atual();
    let pasta = std::env::temp_dir().join(format!("trsul-cava-d3-p2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&pasta);
    std::fs::create_dir_all(&pasta).unwrap();
    let mut h = FakeHost {
        caminho: Some(pasta.join("a.dwg")),
        ..Default::default()
    };
    cava_a_pela_pre_selecao(&mut h);
    despachar_volumes(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);

    // O painel ficou com o desenho A; o usuário passa a ter o desenho B aberto.
    h.caminho = Some(pasta.join("b.dwg"));
    let eventos = h.eventos.len();
    let janelas = h.janelas;
    let paineis = h.paineis.len();
    let infos = h.infos.len();
    let erros = h.erros.len();
    let entidades = h.doc.entities().count();
    let sujo = h.sujo;

    recalcular_volumes(&mut h);
    terreno_do_painel(&mut h);
    exportar_csv_cava(&mut h);
    let esperado = [
        "TRS_CAVAVOLUMES_RECALCULAR: o painel é de outro desenho ou a cava mudou; rode TRS_CAVAVOLUMES de novo",
        "TRS_CAVATERRENOFINAL_PAINEL: o painel é de outro desenho ou a cava mudou; rode TRS_CAVAVOLUMES de novo",
        "TRS_CAVAVOLUMES_CSV: o painel é de outro desenho ou a cava mudou; rode TRS_CAVAVOLUMES de novo",
    ];
    assert_eq!(h.erros.len(), erros + 3, "{:?}", h.erros);
    for (i, msg) in esperado.iter().enumerate() {
        assert_eq!(h.erros[erros + i], *msg);
    }
    assert_eq!(h.eventos.len(), eventos, "algum botão mexeu no desenho");
    assert_eq!(h.janelas, janelas);
    assert_eq!(h.paineis.len(), paineis);
    assert_eq!(h.infos.len(), infos);
    assert_eq!(h.doc.entities().count(), entidades);
    assert_eq!(h.sujo, sujo);
    assert!(!pasta.join("b-cava-1-volumes.csv").exists());
    assert!(superficies_com_nome(&h.doc, "Cava 1 - terreno final").is_empty());

    // Com o desenho A de volta, o mesmo botão volta a funcionar.
    h.caminho = Some(pasta.join("a.dwg"));
    recalcular_volumes(&mut h);
    assert_eq!(h.erros.len(), erros + 3, "{:?}", h.erros);
    let _ = std::fs::remove_dir_all(&pasta);
}

#[test]
pub(crate) fn i1f_renomear_sem_terreno_final_nao_avisa() {
    let _t = trava();
    limpar_painel_atual();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    h.infos.clear();
    // Renomear a «Cava 1» sem terreno final nenhum (nem antigo nem novo): nada de aviso de terreno final.
    grava_pela_janela(&mut h, Some("CAVA_01"), "Cava X", linha_gravada(), &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(superficies_com_nome(&h.doc, "Cava X - escavação").len(), 1);
    assert!(
        !h.infos.iter().any(|i| i.contains("terreno final")),
        "{:?}",
        h.infos
    );
}

#[test]
pub(crate) fn i1g_cava_sem_nome_no_registro_nao_recusa_os_botoes() {
    let _t = trava();
    limpar_painel_atual();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    // Registro sem a chave `nome` (como uma cava da CLI ou um registro antigo gravado por texto).
    let texto = texto_do_registro(&h, "CAVA_01").unwrap().unwrap();
    let sem_nome: String = texto
        .lines()
        .filter(|l| !l.starts_with("nome ="))
        .map(|l| format!("{l}\n"))
        .collect();
    assert_ne!(sem_nome, texto);
    gravar_registro(&mut h, "CAVA_01", &sem_nome).unwrap();
    // Com uma cava só, `TRS_CAVAVOLUMES` calcula direto; o painel guarda o registro como nome.
    despachar_volumes(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(painel_atual().map(|p| p.nome), Some("CAVA_01".to_owned()));
    // O «Recalcular» do painel não recusa: a conferência usa o mesmo nome do registro.
    recalcular_volumes(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(painel_atual().map(|p| p.nome), Some("CAVA_01".to_owned()));
}

#[test]
pub(crate) fn i1d_painel_sem_caminho_recusa_outra_cava_no_mesmo_registro() {
    let _t = trava();
    limpar_painel_atual();
    // Dois desenhos não salvos têm caminho `None`: só o nome da cava separa o painel de um e do outro.
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    despachar_volumes(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    // O outro desenho (não salvo) tem a cava «Cava B» em CAVA_01.
    grava_pela_janela(&mut h, Some("CAVA_01"), "Cava B", linha_gravada(), &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    recusa_os_tres_botoes(&mut h);
}

#[test]
pub(crate) fn i1e_painel_com_registro_apagado_recusa_os_tres_botoes() {
    let _t = trava();
    limpar_painel_atual();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    despachar_volumes(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    // A cava do painel sumiu do desenho: `ler_cava` falha e os botões recusam.
    assert!(h.delete_xrecord(DICIONARIO, "CAVA_01").is_ok());
    recusa_os_tres_botoes(&mut h);
}

#[test]
pub(crate) fn m3_secao_sem_selecao_pendente_diz_o_texto_exato() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_secao::executar(&mut h);
    assert_eq!(
        h.erros,
        vec!["TRS_CAVASECAO: nenhuma seleção pendente; rode TRS_CAVASECAO de novo".to_owned()]
    );
}

#[test]
pub(crate) fn m3_volumes_sem_escolha_pendente_diz_o_texto_exato() {
    let _t = trava();
    let mut h = FakeHost::default();
    executar_volumes_escolhida(&mut h);
    assert_eq!(
        h.erros,
        vec![
            "TRS_CAVAVOLUMES: nenhuma escolha de cava pendente; rode TRS_CAVAVOLUMES de novo"
                .to_owned()
        ]
    );
}

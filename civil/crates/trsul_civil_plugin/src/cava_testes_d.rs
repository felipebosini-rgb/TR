//! Testes de `TRS_CAVAVOLUMES` (escolha, painel, CSV, Recalcular, vínculo, registro antigo, painel de
//! outro desenho) e de `TRS_CAVATERRENOFINAL` (superfície, conteúdo, recusa da base, botão do painel,
//! grupo de desfazer, o terreno final fora da lista de terrenos), com `FakeHost` (D3, V1–V7, F1–F4 e
//! os testes de regressão da revisão: I-1 a I-4, T3, T7, T11, E04, E06 e V01/V11).

use std::collections::HashMap;
use std::path::Path;

use civil_cli::formato::{CASAS_METRICAS, fixo};
use civil_cli::{PASSO_CONFERENCIA_PADRAO, calcular_cava_com_superficies, terreno_final_da_cava};
use civil_superficie::Superficie as _;
use ocs_plugin_api::dialog::{DialogControl, DialogResponse, DialogValue};
use ocs_plugin_api::host::{CommandOutcome, CommandStep, EntityType, HostApi, InteractiveCommand};

use crate::cava_desenho::{executar_pedido, superficies_com_nome};
use crate::cava_escolha::tins_da_cava;
use crate::cava_janela::contexto_da_janela;
use crate::cava_registro::ler_cava;
use crate::cava_secao::{self, COMANDO_SECAO_EXECUTAR, PegaLinhas};
use crate::cava_testes::*;
use crate::cava_testes_c::{Cfg, calculo_direto, pedido_com, tin_quadrado};
use crate::cava_validacao::montar_pedido;
use crate::cava_volumes::{
    COMANDO_VOLUMES_EXECUTAR, despachar_terreno, despachar_volumes, executar_volumes_escolhida,
    exportar_csv_cava, limpar_painel_atual, recalcular_volumes, terreno_do_painel,
};
use crate::ensecadeira::slug_do_nome;
use crate::painel::PAINEL_CAVA;
use crate::teste_host::FakeHost;

/// Responde a janela de escolha de cava com o índice dado e devolve o passo (o comando de
/// continuação, em `Dispatch`).
pub(crate) fn escolher_na_janela(h: &mut FakeHost, indice: usize) -> CommandStep {
    let valores = HashMap::from([(
        "cava".to_owned(),
        DialogValue::Choice {
            index: indice,
            text: String::new(),
        },
    )]);
    h.janela_aberta
        .as_mut()
        .unwrap()
        .on_dialog_response(DialogResponse::Submitted(valores))
}

/// Opções da lista «Cava» da janela de escolha que está aberta.
pub(crate) fn opcoes_da_janela(h: &FakeHost) -> Vec<String> {
    let def = h.janela_aberta.as_ref().unwrap().modal_dialog().unwrap();
    def.rows
        .iter()
        .flat_map(|r| r.controls.iter())
        .find_map(|c| match c {
            DialogControl::Choice { id, options, .. } if id == "cava" => Some(options.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// Texto da situação do painel de volumes (o `Label` «situacao»).
pub(crate) fn situacao_do_painel(h: &FakeHost) -> String {
    h.paineis
        .last()
        .into_iter()
        .flat_map(|p| p.controls.iter())
        .find_map(|c| match c {
            DialogControl::Label { id, text, .. } if id == "situacao" => Some(text.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// Segunda cava (C2) pela pré-seleção de P2 (retângulo de elevação −2), com a superfície aceita.
pub(crate) fn cava_2_pela_pre_selecao(h: &mut FakeHost) {
    let p = p2(h);
    grava_pela_janela(
        h,
        None,
        "Cava 2",
        vec![linha("S1", "patamar 1", "-2", "0")],
        &[p],
    );
}

/// Confere o CSV de volumes: BOM na frente e a linha de corte total com a vírgula decimal.
fn conferir_csv(arquivo: &Path) {
    let texto = std::fs::read_to_string(arquivo).unwrap();
    assert!(texto.starts_with('\u{feff}'), "sem BOM: {texto:?}");
    // medido com o leque de 3° (16/12/2026); antes, leque pela flecha 0,05: 1879,410
    assert!(
        texto.lines().any(|l| l == "corte_total;1880,840"),
        "{texto}"
    );
}

/// Valor de uma grandeza do CSV de volumes (o texto depois de `grandeza;`).
fn valor_do_csv(csv: &str, grandeza: &str) -> String {
    let prefixo = format!("{grandeza};");
    csv.lines()
        .find_map(|l| l.strip_prefix(&prefixo))
        .unwrap_or("")
        .to_owned()
}

/// Triângulos do terreno final da cava `registro`, pela mesma conta do comando (sem o comando).
fn triangulos_do_terreno_final(h: &FakeHost, registro: &str) -> usize {
    let def = ler_cava(h, registro).unwrap();
    let (terreno, rocha) = tins_da_cava(h.document(), &def).unwrap();
    let res = calcular_cava_com_superficies(&def, terreno, rocha, PASSO_CONFERENCIA_PADRAO)
        .map_err(|e| e.mensagem)
        .unwrap();
    let (tin, _) = terreno_final_da_cava(&res.terreno, &res.cava)
        .map_err(|e| e.mensagem)
        .unwrap();
    tin.triangulos().count()
}

/// Triângulos do terreno natural (o que a cava usa como terreno).
fn triangulos_do_terreno_natural(h: &FakeHost, registro: &str) -> usize {
    let def = ler_cava(h, registro).unwrap();
    let (terreno, _) = tins_da_cava(h.document(), &def).unwrap();
    terreno.triangulos().count()
}

/// Aviso exato de regravação com o terreno final apagado (como o usuário vê).
pub(crate) fn aviso_do_terreno_apagado(nome: &str) -> String {
    format!(
        "aviso: o terreno final da cava «{nome}» foi apagado porque a cava foi regravada; rode TRS_CAVATERRENOFINAL de novo"
    )
}

/// `true` se o desenho gravou o XRecord `nome` (criação ou regravação).
fn gravou_xrecord(h: &FakeHost, nome: &str) -> bool {
    h.eventos
        .iter()
        .any(|e| *e == format!("update_xrecord:{nome}") || *e == format!("create_xrecord:{nome}"))
}

/// Posições (início, fim) do grupo de desfazer `rotulo` numa lista de chamadas.
pub(crate) fn grupo_em(lista: &[String], rotulo: &str) -> (usize, usize) {
    let ini = lista
        .iter()
        .position(|s| s == &format!("begin:{rotulo}"))
        .unwrap_or_else(|| panic!("sem o grupo «{rotulo}»: {lista:?}"));
    let fim = lista[ini..]
        .iter()
        .position(|s| s == "end")
        .map(|p| p + ini)
        .unwrap_or_else(|| panic!("grupo «{rotulo}» sem end: {lista:?}"));
    (ini, fim)
}

#[test]
pub(crate) fn v1_volumes_de_uma_cava_abre_o_painel_com_o_gabarito() {
    let _t = trava();
    limpar_painel_atual();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    h.infos.clear();
    despachar_volumes(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(h.paineis.len(), 1);
    assert_eq!(h.paineis[0].id, PAINEL_CAVA);
    assert_eq!(
        h.mostrados.last(),
        Some(&(PAINEL_CAVA.to_owned(), Some(true)))
    );
    assert!(
        h.infos
            .iter()
            .any(|i| i.starts_with("TRS_CAVAVOLUMES: cava «Cava 1»: corte total 1880,840 m³")),
        "{:?}",
        h.infos
    );
    assert!(
        situacao_do_painel(&h).contains("· cava «Cava 1» · 1 patamar(es) · "),
        "{}",
        situacao_do_painel(&h)
    );
}

#[test]
pub(crate) fn v2_duas_cavas_abrem_a_escolha_e_a_segunda_calcula_a_segunda() {
    let _t = trava();
    limpar_painel_atual();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    cava_2_pela_pre_selecao(&mut h);
    h.infos.clear();
    despachar_volumes(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(
        h.titulos.last().map(String::as_str),
        Some("TRSul: cavas do desenho")
    );
    assert_eq!(
        opcoes_da_janela(&h),
        vec!["Cava 1".to_owned(), "Cava 2".to_owned()]
    );
    assert!(!opcoes_da_janela(&h).iter().any(|o| o.contains("nova cava")));
    let passo = escolher_na_janela(&mut h, 1);
    assert!(
        matches!(&passo, CommandStep::Dispatch(c) if c == COMANDO_VOLUMES_EXECUTAR),
        "{passo:?}"
    );
    executar_volumes_escolhida(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        h.infos.iter().any(|i| i.contains("cava «Cava 2»")),
        "{:?}",
        h.infos
    );
    let corte = corte_total(&h);
    assert!(
        (corte - 1879.41).abs() > 1.0,
        "a 2ª cava deu o volume da 1ª: {corte}"
    );
}

#[test]
pub(crate) fn v3_sem_cava_marca_falha_e_erro_exato() {
    let _t = trava();
    limpar_painel_atual();
    let mut h = FakeHost::default();
    despachar_volumes(&mut h);
    assert_eq!(
        h.erros.first().map(String::as_str),
        Some("TRS_CAVAVOLUMES: o desenho não tem cava; rode TRS_CAVA")
    );
    assert!(h.paineis.is_empty());
    assert_eq!(
        h.atualizacoes.first().map(|a| a.0.as_str()),
        Some(PAINEL_CAVA)
    );
}

#[test]
pub(crate) fn v4_csv_ao_lado_do_desenho_e_botao_regrava() {
    let _t = trava();
    limpar_painel_atual();
    let pasta = std::env::temp_dir().join(format!("trsul-cava-d3-v4-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&pasta);
    std::fs::create_dir_all(&pasta).unwrap();
    let mut h = FakeHost {
        caminho: Some(pasta.join("mina.dwg")),
        ..Default::default()
    };
    cava_a_pela_pre_selecao(&mut h);
    let arquivo = pasta.join(format!("mina-{}-volumes.csv", slug_do_nome("Cava 1")));
    despachar_volumes(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(arquivo.exists(), "{}", arquivo.display());
    conferir_csv(&arquivo);
    std::fs::remove_file(&arquivo).unwrap();

    exportar_csv_cava(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(arquivo.exists(), "o botão não regravou o CSV");
    conferir_csv(&arquivo);

    let mut vazio = FakeHost::default();
    limpar_painel_atual();
    exportar_csv_cava(&mut vazio);
    assert_eq!(
        vazio.erros.first().map(String::as_str),
        Some(
            "TRS_CAVAVOLUMES_CSV: nenhum cálculo de cava disponível; rode TRS_CAVAVOLUMES primeiro"
        )
    );
    let _ = std::fs::remove_dir_all(&pasta);
}

#[test]
pub(crate) fn v5_recalcular_refaz_a_cava_do_painel_sem_janela() {
    let _t = trava();
    limpar_painel_atual();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    cava_2_pela_pre_selecao(&mut h);
    despachar_volumes(&mut h);
    escolher_na_janela(&mut h, 1);
    executar_volumes_escolhida(&mut h);
    let corte_da_segunda = corte_total(&h);
    // Sem as mensagens de antes: o «Cava 2» tem de vir do recalcular, não do cálculo anterior.
    h.infos.clear();
    let janelas = h.janelas;
    let mostrados = h.mostrados.len();
    recalcular_volumes(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(h.janelas, janelas, "o recalcular não pode abrir janela");
    assert!(
        h.mostrados.len() > mostrados,
        "o painel não foi mostrado de novo"
    );
    assert!(
        h.infos.iter().any(|i| i.contains("cava «Cava 2»")),
        "{:?}",
        h.infos
    );
    assert!(
        (corte_total(&h) - corte_da_segunda).abs() < 1e-9,
        "o recalcular não deu o volume da 2ª cava"
    );
}

#[test]
pub(crate) fn v6_vinculo_mudou_regrava_o_registro_no_grupo_proprio() {
    let _t = trava();
    limpar_painel_atual();
    let mut h = FakeHost::default();
    let p = cava_a_pela_pre_selecao(&mut h);
    // Move o vértice (20, 10) para (25, 10) na polilinha viva da cava.
    if let Some(EntityType::LwPolyline(pl)) = h.doc.get_entity_mut(p)
        && let Some(v) = pl.vertices.get_mut(2)
    {
        v.location.x = 25.0;
    }
    h.sequencia.clear();
    despachar_volumes(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        h.sequencia
            .iter()
            .any(|s| s == "begin:TRSul: vínculos da cava"),
        "{:?}",
        h.sequencia
    );
    assert!(texto_do_registro(&h, "CAVA_01").contains("patamar.1.vertice = 10; 25"));
    assert!(
        (corte_total(&h) - 1879.41).abs() > 1.0,
        "o volume não mudou com o vínculo"
    );
}

#[test]
pub(crate) fn v01_sem_mudanca_no_vinculo_nao_regrava_nem_abre_grupo() {
    let _t = trava();
    limpar_painel_atual();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    h.eventos.clear();
    despachar_volumes(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        !h.eventos.iter().any(|e| e.starts_with("update_xrecord")),
        "regravou sem mudança no vínculo: {:?}",
        h.eventos
    );
    assert!(
        !h.eventos.iter().any(|e| e.starts_with("begin:")),
        "abriu grupo de desfazer sem mudança: {:?}",
        h.eventos
    );
}

#[test]
pub(crate) fn v11_terreno_final_regrava_o_vinculo_que_mudou() {
    let _t = trava();
    limpar_painel_atual();
    let mut h = FakeHost::default();
    let p = cava_a_pela_pre_selecao(&mut h);
    // Move o vértice (20, 10) para (25, 10): o vínculo muda antes do terreno final.
    if let Some(EntityType::LwPolyline(pl)) = h.doc.get_entity_mut(p)
        && let Some(v) = pl.vertices.get_mut(2)
    {
        v.location.x = 25.0;
    }
    h.eventos.clear();
    despachar_terreno(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(gravou_xrecord(&h, "CAVA_01"), "{:?}", h.eventos);
    assert!(texto_do_registro(&h, "CAVA_01").contains("patamar.1.vertice = 10; 25"));
}

#[test]
pub(crate) fn e04_vinculo_com_arco_usa_a_flecha_gravada_da_cava() {
    let _t = trava();
    limpar_painel_atual();
    let mut h = FakeHost::default();
    terreno(&mut h);
    // Polilinha fechada com um arco (bulge 0,1 no trecho (0,0)–(20,0), flecha de cerca de 1 m).
    let p = poli_com(
        &mut h,
        &[(0.0, 0.0), (20.0, 0.0), (20.0, 10.0), (0.0, 10.0)],
        -5.0,
        &[(0, 0.1)],
    );
    h.selecao = vec![p];
    h.importa_superficie = true;
    grava_pela_janela(
        &mut h,
        None,
        "Cava 1",
        vec![linha("S1", "patamar 1", "-5", "0")],
        &[p],
    );
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        ler_cava(&h, "CAVA_01").unwrap().patamares[0].contorno.len() > 4,
        "o arco não virou vértices"
    );
    let antes = texto_do_registro(&h, "CAVA_01");
    h.eventos.clear();
    // Sem mudar nada: o vínculo com a flecha gravada (0,05) tem de dar o mesmo contorno.
    despachar_volumes(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        !h.eventos.iter().any(|e| e.starts_with("update_xrecord")),
        "o vínculo com arco usou outra flecha: {:?}",
        h.eventos
    );
    assert_eq!(texto_do_registro(&h, "CAVA_01"), antes);
}

#[test]
pub(crate) fn e06_aviso_do_vinculo_chega_ao_usuario() {
    let _t = trava();
    limpar_painel_atual();
    let mut h = FakeHost::default();
    let p = cava_a_pela_pre_selecao(&mut h);
    assert!(h.doc.remove_entity(p).is_some());
    h.infos.clear();
    despachar_volumes(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        h.infos.iter().any(|i| i
            == "aviso: polilinha do patamar «patamar 1» não existe mais; usando o último contorno gravado"),
        "{:?}",
        h.infos
    );
}

#[test]
pub(crate) fn v7_registro_antigo_volumes_funcionam_e_terreno_e_secao_dao_a_versao_antiga() {
    let _t = trava();
    limpar_painel_atual();
    let mut h = FakeHost::default();
    terreno(&mut h);
    h.xrecords.insert(
        "CAVA".to_owned(),
        crate::projeto_dwg::texto_para_entradas(C1_ANTIGO).unwrap(),
    );
    despachar_volumes(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        h.infos
            .iter()
            .any(|i| i.contains("corte total 1880,840 m³")),
        "{:?}",
        h.infos
    );

    let antes = texto_do_registro(&h, "CAVA");
    let eventos = h.eventos.len();
    let janelas = h.janelas;
    let erro_antigo = "a cava «CAVA» é de versão antiga; abra e grave por TRS_CAVA antes";
    despachar_terreno(&mut h);
    assert_eq!(
        h.erros.last().map(String::as_str),
        Some(format!("TRS_CAVATERRENOFINAL: {erro_antigo}").as_str())
    );
    assert_eq!(texto_do_registro(&h, "CAVA"), antes);
    assert!(superficies_com_nome(&h.doc, "CAVA - terreno final").is_empty());
    assert!(!h.eventos[eventos..].iter().any(|e| e.starts_with("begin:")));

    // TRS_CAVASECAO: a seleção não abre janela, e a execução com o registro antigo dá o mesmo erro.
    cava_secao::despachar(&mut h);
    assert_eq!(
        h.erros.last().map(String::as_str),
        Some(format!("TRS_CAVASECAO: {erro_antigo}").as_str())
    );
    assert_eq!(
        h.janelas, janelas,
        "a seleção abriu janela para a cava antiga"
    );
    let mut pedido = PegaLinhas::new("CAVA", "CAVA");
    let passo = pedido.on_enter();
    assert!(
        matches!(&passo, CommandStep::Dispatch(c) if c == COMANDO_SECAO_EXECUTAR),
        "{passo:?}"
    );
    cava_secao::executar(&mut h);
    assert_eq!(
        h.erros.last().map(String::as_str),
        Some(format!("TRS_CAVASECAO: {erro_antigo}").as_str())
    );
    assert_eq!(texto_do_registro(&h, "CAVA"), antes);
    assert!(!h.eventos[eventos..].iter().any(|e| e.starts_with("begin:")));
}

#[test]
pub(crate) fn f1_terreno_final_cria_e_regera_trocando_o_handle() {
    let _t = trava();
    limpar_painel_atual();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    despachar_terreno(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let primeira = superficies_com_nome(&h.doc, "Cava 1 - terreno final");
    assert_eq!(primeira.len(), 1);
    // Mensagem inteira: o número de triângulos é o da conta, e é diferente do terreno natural.
    let n = triangulos_do_terreno_final(&h, "CAVA_01");
    assert_ne!(
        n,
        triangulos_do_terreno_natural(&h, "CAVA_01"),
        "o terreno final tem a contagem do terreno natural"
    );
    let msg = format!(
        "TRS_CAVATERRENOFINAL: superfície «Cava 1 - terreno final» criada ({n} triângulos)"
    );
    assert!(h.infos.contains(&msg), "{msg}\n{:?}", h.infos);
    // O LandXML levou a cota do fundo da cava (−5), não a do terreno natural (0).
    let zmin = h
        .zmin_xml
        .get("Cava 1 - terreno final")
        .copied()
        .unwrap_or(f64::NAN);
    assert!(
        (zmin + 5.0).abs() <= 1e-6,
        "cota mínima do terreno final: {zmin}"
    );

    let velho = primeira[0];
    h.sequencia.clear();
    despachar_terreno(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let segunda = superficies_com_nome(&h.doc, "Cava 1 - terreno final");
    assert_eq!(segunda.len(), 1);
    assert_ne!(segunda[0], velho);
    assert!(!existe(&h, velho));
    // Importação e remoção dentro do mesmo grupo de desfazer.
    let (ini, fim) = grupo_em(&h.sequencia, "TRSul: terreno final da cava");
    assert!(
        h.sequencia[ini..fim].iter().any(|s| s == "run_command"),
        "{:?}",
        h.sequencia
    );
    assert!(
        h.sequencia[ini..fim].iter().any(|s| s == "remove"),
        "{:?}",
        h.sequencia
    );
}

#[test]
pub(crate) fn f2_terreno_final_recusado_pela_base_nao_deixa_superficie() {
    let _t = trava();
    limpar_painel_atual();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    h.importa_superficie = false;
    h.duplica_superficie = true;
    h.resposta_comando = Some(Ok(CommandOutcome {
        status: "completed".to_owned(),
        error: Some("erro simulado".to_owned()),
        ..CommandOutcome::default()
    }));
    h.infos.clear();
    despachar_terreno(&mut h);
    assert!(
        h.erros.iter().any(|e| e
            == "TRS_CAVATERRENOFINAL: a base recusou a superfície do terreno final: erro simulado"),
        "{:?}",
        h.erros
    );
    assert!(superficies_com_nome(&h.doc, "Cava 1 - terreno final").is_empty());
    assert!(
        !h.infos.iter().any(|i| i.contains("criada")),
        "{:?}",
        h.infos
    );
}

#[test]
pub(crate) fn f3_botao_terreno_final_do_painel_cria_a_superficie_da_cava_do_painel() {
    let _t = trava();
    limpar_painel_atual();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    cava_2_pela_pre_selecao(&mut h);
    despachar_volumes(&mut h);
    escolher_na_janela(&mut h, 1);
    executar_volumes_escolhida(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    // O painel é da 2ª cava: o botão não pode abrir a escolha nem tocar na 1ª.
    let janelas = h.janelas;
    terreno_do_painel(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(h.janelas, janelas, "o botão abriu a escolha de cava");
    assert_eq!(
        superficies_com_nome(&h.doc, "Cava 2 - terreno final").len(),
        1
    );
    assert!(
        superficies_com_nome(&h.doc, "Cava 1 - terreno final").is_empty(),
        "o botão mexeu na cava 1"
    );
}

#[test]
pub(crate) fn f4_terreno_final_nao_entra_como_terreno_e_gera_nome_recusado() {
    let _t = trava();
    limpar_painel_atual();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    despachar_terreno(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let ctx = contexto_da_janela(&h, None, &[]).unwrap();
    assert!(
        !ctx.superficies
            .iter()
            .any(|s| s == "Cava 1 - terreno final"),
        "{:?}",
        ctx.superficies
    );
    // Superfície alheia com o nome que a cava «Z» geraria: a cava nova é recusada.
    tin(&mut h, "Z - terreno final");
    let ctx = contexto_da_janela(&h, None, &[]).unwrap();
    assert!(ctx.superficies.iter().any(|s| s == "Z - terreno final"));
    let pos = |n: &str| ctx.superficies.iter().position(|s| s == n).unwrap();
    let v = valores("Z", pos("TN"), 0, vec![linha("", "p", "-5", "0")], false);
    assert_eq!(
        erro_de(montar_pedido(&v, &ctx, None, Vec::new())),
        "o nome da cava gera uma superfície com o mesmo nome de outra superfície do desenho; mude o nome da cava"
    );
}

#[test]
pub(crate) fn i3_volumes_com_rocha_batem_com_o_calculo_direto() {
    let _t = trava();
    limpar_painel_atual();
    let pasta = std::env::temp_dir().join(format!("trsul-cava-d3-i3-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&pasta);
    std::fs::create_dir_all(&pasta).unwrap();
    let quadrado = (-50.0, -50.0, 150.0, 150.0);
    let mut h = FakeHost {
        caminho: Some(pasta.join("rocha.dwg")),
        ..Default::default()
    };
    terreno(&mut h);
    tin_quadrado(&mut h, "RX", quadrado, -2.0);
    let p = p1(&mut h);
    h.importa_superficie = true;
    let sel = [p];
    let c = Cfg {
        rocha: Some("RX"),
        talude_rocha: "0,25",
        selecao: &sel,
        ..Cfg::nova("Cava 1", &sel)
    };
    // O TRS_CAVA (com a rocha) confere os três volumes com o cálculo direto (1e-6).
    let pedido = pedido_com(&h, &c);
    let vol = executar_pedido(&mut h, pedido).unwrap();
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let (total, rocha, solo) = calculo_direto(&h, quadrado, quadrado, -2.0);
    assert!(
        (vol.corte_total - total).abs() < 1e-6,
        "{} x {total}",
        vol.corte_total
    );
    assert!(
        (vol.corte_rocha - rocha).abs() < 1e-6,
        "{} x {rocha}",
        vol.corte_rocha
    );
    assert!(
        (vol.corte_solo - solo).abs() < 1e-6,
        "{} x {solo}",
        vol.corte_solo
    );
    assert!(rocha > 0.0, "a rocha não entrou no corte");

    // O TRS_CAVAVOLUMES recalcula com a rocha do desenho: o CSV traz o corte em rocha e em solo.
    despachar_volumes(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let arquivo = pasta.join(format!("rocha-{}-volumes.csv", slug_do_nome("Cava 1")));
    let csv = std::fs::read_to_string(&arquivo).unwrap();
    assert_eq!(
        valor_do_csv(&csv, "corte_total"),
        fixo(total, CASAS_METRICAS)
    );
    assert_eq!(
        valor_do_csv(&csv, "corte_rocha"),
        fixo(rocha, CASAS_METRICAS)
    );
    assert_eq!(valor_do_csv(&csv, "corte_solo"), fixo(solo, CASAS_METRICAS));
    let _ = std::fs::remove_dir_all(&pasta);
}

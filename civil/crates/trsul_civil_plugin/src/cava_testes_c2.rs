//! Testes de `TRS_CAVA` (D2, rodada 2), continuação de `cava_testes_c` (M-n9: divisão do arquivo, corpos
//! iguais): nomes (M-1, M-2, M-8), LandXML temporário (M-4) e os testes de janela e cliques (R). Os helpers
//! ficam em `cava_testes_c` (`pub(crate)`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use ocs_plugin_api::dialog::{DialogResponse, DialogValue};
use ocs_plugin_api::host::document::types::{Vector2, Vector3};
use ocs_plugin_api::host::{
    CommandOutcome, CommandRequest, CommandStep, EntityType, HostApi, InteractiveCommand,
};

use crate::cava_contorno::PegaContornos;
use crate::cava_desenho::{
    PASTA_TEMPORARIA_DE_TESTE, caminho_temporario, executar_pedido, superficies_com_nome,
};
use crate::cava_janela::{
    JanelaEscolherCava, PENDENTE_EXECUTAR, abrir, contexto_da_janela, despachar, executar, padroes,
};
use crate::cava_registro::{atualizar_vinculos, ler_cava, listar_cavas};
use crate::cava_testes::*;
use crate::cava_testes_c::*;
use crate::cava_validacao::montar_pedido;
use crate::teste_host::FakeHost;

/// M-1: o nome único compara com Unicode: «área 1» não cabe depois de «ÁREA 1».
#[test]
fn m1_nome_unico_com_acento_e_caixa() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    let p = p1(&mut h);
    h.importa_superficie = true;
    grava_com(&mut h, Cfg::nova("ÁREA 1", &[p]));
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let q = p2(&mut h);
    h.eventos.clear();
    grava_com(
        &mut h,
        Cfg {
            linhas: vec![linha("S1", "patamar 1", "-2", "0")],
            ..Cfg::nova("área 1", &[q])
        },
    );
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("já existe uma cava chamada «ÁREA 1» (CAVA_01)")),
        "{:?}",
        h.erros
    );
    assert!(!h.xrecords.contains_key("CAVA_02"));
    assert!(!h.eventos.iter().any(|e| e.starts_with("begin:")));

    // M-n3: o caso inverso («área 1» gravada, «ÁREA 1» nova) também é recusado, com o nome gravado.
    let mut inverso = FakeHost::default();
    terreno(&mut inverso);
    let p3 = p1(&mut inverso);
    inverso.importa_superficie = true;
    grava_com(&mut inverso, Cfg::nova("área 1", &[p3]));
    assert!(inverso.erros.is_empty(), "{:?}", inverso.erros);
    let q3 = p2(&mut inverso);
    inverso.eventos.clear();
    grava_com(
        &mut inverso,
        Cfg {
            linhas: vec![linha("S1", "patamar 1", "-2", "0")],
            ..Cfg::nova("ÁREA 1", &[q3])
        },
    );
    assert!(
        inverso
            .erros
            .iter()
            .any(|e| e.contains("já existe uma cava chamada «área 1» (CAVA_01)")),
        "{:?}",
        inverso.erros
    );
    assert!(!inverso.xrecords.contains_key("CAVA_02"));
    assert!(!inverso.eventos.iter().any(|e| e.starts_with("begin:")));
}

/// M-2: o nome da cava que gera o nome do terreno escolhido é recusado antes de gravar.
#[test]
fn m2_nome_que_gera_o_nome_do_terreno_e_recusado() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    tin(&mut h, "X - escavação");
    let p = p1(&mut h);
    h.importa_superficie = true;
    h.selecao = vec![p];
    let ctx = contexto_da_janela(&h, None, &[p]).unwrap();
    let pos = |n: &str| ctx.superficies.iter().position(|s| s == n).unwrap();
    // Terreno «X - escavação» escolhido, cava «X».
    let v = valores(
        "X",
        pos("X - escavação"),
        0,
        vec![linha("S1", "p", "-5", "0")],
        false,
    );
    assert_eq!(
        erro_de(montar_pedido(&v, &ctx, None, Vec::new())),
        "o nome da cava gera uma superfície com o mesmo nome do terreno escolhido; mude o nome da cava"
    );
    // Rocha «X - escavação» escolhida, terreno «TN».
    let v = valores(
        "X",
        pos("TN"),
        pos("X - escavação") + 1,
        vec![linha("S1", "p", "-5", "0")],
        false,
    );
    assert_eq!(
        erro_de(montar_pedido(&v, &ctx, None, Vec::new())),
        "o nome da cava gera uma superfície com o mesmo nome da rocha escolhida; mude o nome da cava"
    );
    // M-n1: outra superfície do desenho com o nome gerado «X - escavação» (terreno «TN», sem rocha).
    let v = valores("X", pos("TN"), 0, vec![linha("S1", "p", "-5", "0")], false);
    assert_eq!(
        erro_de(montar_pedido(&v, &ctx, None, Vec::new())),
        "o nome da cava gera uma superfície com o mesmo nome de outra superfície do desenho; mude o nome da cava"
    );
    // Item 3.5: «X - terreno final» no desenho (sem cava que o gere), cava «X», terreno «TN».
    let mut final_ = FakeHost::default();
    terreno(&mut final_);
    tin(&mut final_, "X - terreno final");
    let ctx_final = contexto_da_janela(&final_, None, &[]).unwrap();
    let pos_final = |n: &str| ctx_final.superficies.iter().position(|s| s == n).unwrap();
    let v = valores(
        "X",
        pos_final("TN"),
        0,
        vec![linha("", "p", "-5", "0")],
        false,
    );
    assert_eq!(
        erro_de(montar_pedido(&v, &ctx_final, None, Vec::new())),
        "o nome da cava gera uma superfície com o mesmo nome de outra superfície do desenho; mude o nome da cava"
    );
    // Gravação completa: nada gravado, nenhum begin, o desenho não muda.
    let total = h.doc.entities().count();
    grava_com(
        &mut h,
        Cfg {
            terreno: "X - escavação",
            selecao: &[p],
            ..Cfg::nova("X", &[p])
        },
    );
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("mesmo nome do terreno escolhido")),
        "{:?}",
        h.erros
    );
    assert!(h.xrecords.is_empty());
    assert!(!h.eventos.iter().any(|e| e.starts_with("begin:")));
    assert_eq!(h.doc.entities().count(), total);
    assert!(superficies_com_nome(&h.doc, "X - escavação").len() == 1);
}

/// M-8: nome com `& " < >` no LandXML: a superfície sai com o nome exato, sem recusa falsa.
#[test]
fn m8_nome_com_entidades_xml_cria_a_superficie_com_o_nome_exato() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    let p = p1(&mut h);
    h.importa_superficie = true;
    let nome = "A & B \"c\" <d>";
    grava_com(
        &mut h,
        Cfg {
            selecao: &[p],
            ..Cfg::nova(nome, &[p])
        },
    );
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        !h.infos.iter().any(|i| i.contains(AVISO_RECUSA)),
        "recusa falsa: {:?}",
        h.infos
    );
    assert_eq!(
        superficies_com_nome(&h.doc, &format!("{nome} - escavação")).len(),
        1
    );
}

// ───────────────────────────── M-4: LandXML temporário ─────────────────────────────

/// Troca a pasta dos LandXML temporários do teste e a devolve ao padrão (`None`) ao sair, mesmo se o
/// teste falhar.
struct PastaDeTesteGuarda;

impl PastaDeTesteGuarda {
    fn trocar_por(pasta: PathBuf) -> Self {
        PASTA_TEMPORARIA_DE_TESTE.with(|atual| *atual.borrow_mut() = Some(pasta));
        Self
    }
}

impl Drop for PastaDeTesteGuarda {
    fn drop(&mut self) {
        PASTA_TEMPORARIA_DE_TESTE.with(|atual| *atual.borrow_mut() = None);
    }
}

/// M-4: se o arquivo temporário do LandXML não pode ser gravado, a superfície é recusada (aviso e
/// faces 3D), e o registro fica gravado. Provoca a falha do `std::fs::write` (o ramo de gravação do
/// arquivo temporário) pondo a pasta dos temporários num caminho que não existe. O ramo do `escrever`
/// do LandXML (que também vira `Recusada` depois do M-4) não dá para provocar com o `FakeHost`: só
/// falha com número não finito, e isso exige mudar o cálculo. Fica sem teste, como diz o relatório r2.
#[test]
fn m4_falha_no_landxml_temporario_recusa_a_superficie() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    let p = p1(&mut h);
    let mut pedido = pedido_com(&h, &Cfg::nova("Cava 77", &[p]));
    pedido.registro = Some("CAVA_77".to_owned());
    let inexistente =
        std::env::temp_dir().join(format!("trsul-m4-inexistente-{}", std::process::id()));
    let _guarda = PastaDeTesteGuarda::trocar_por(inexistente);
    let resultado = executar_pedido(&mut h, pedido);
    assert!(resultado.is_some());
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        h.infos.iter().any(|i| i.contains(AVISO_RECUSA)
            && i.contains("erro da base: não foi possível gravar o LandXML temporário")),
        "{:?}",
        h.infos
    );
    assert!(h.xrecords.contains_key("CAVA_77"));
    assert!(contar(&h, "CAVA_MALHA") > 0);
    assert!(superficies_com_nome(&h.doc, "Cava 77 - escavação").is_empty());
}

/// O LandXML temporário tem nome único: o registro, o sufixo, o pid e um número, e termina em `.xml`.
/// Duas chamadas com o mesmo registro não dão o mesmo caminho.
#[test]
fn temporario_tem_nome_unico() {
    let pid = std::process::id();
    let primeiro = caminho_temporario("CAVA_01", "");
    let segundo = caminho_temporario("CAVA_01", "");
    assert_ne!(primeiro, segundo);
    let nome = primeiro
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    let prefixo = format!("trsul-cava-CAVA_01-{pid}-");
    assert!(nome.starts_with(&prefixo), "{nome}");
    assert!(nome.ends_with(".xml"), "{nome}");
    let final_ = caminho_temporario("CAVA_01", "-final");
    let nome_final = final_
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    let prefixo_final = format!("trsul-cava-CAVA_01-final-{pid}-");
    assert!(nome_final.starts_with(&prefixo_final), "{nome_final}");
}

/// Dois desenhos abertos (dois `FakeHost`), cada um com a sua `CAVA_01`: cada gravação usa o seu
/// LandXML temporário, com caminhos diferentes, e nenhum deles existe depois do import.
#[test]
fn duas_cavas_01_nao_dividem_o_temporario() {
    let _t = trava();
    let mut caminhos: Vec<PathBuf> = Vec::new();
    for _ in 0..2 {
        let mut h = FakeHost::default();
        terreno(&mut h);
        let p = p1(&mut h);
        h.importa_superficie = true;
        let mut pedido = pedido_com(&h, &Cfg::nova("Cava A", &[p]));
        pedido.registro = Some("CAVA_01".to_owned());
        let resultado = executar_pedido(&mut h, pedido);
        assert!(resultado.is_some());
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert_eq!(superficies_com_nome(&h.doc, "Cava A - escavação").len(), 1);
        let lidos: Vec<PathBuf> = h
            .comandos
            .iter()
            .filter_map(|c| match c {
                CommandRequest::Run { line } => line
                    .strip_prefix("LANDXMLIMPORT \"")
                    .and_then(|r| r.strip_suffix('"'))
                    .map(PathBuf::from),
                _ => None,
            })
            .collect();
        assert_eq!(lidos.len(), 1, "{:?}", h.comandos);
        caminhos.extend(lidos);
    }
    assert_eq!(caminhos.len(), 2, "{caminhos:?}");
    assert_ne!(caminhos.first(), caminhos.get(1));
    for caminho in &caminhos {
        let nome = caminho
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        assert!(nome.starts_with("trsul-cava-CAVA_01-"), "{nome}");
        assert!(!caminho.exists(), "{}", caminho.display());
    }
}

// ───────────────────────────── M-5: mutantes que faltavam ─────────────────────────────

/// R01: com cavas no desenho, `TRS_CAVA` abre a escolha; sem cavas, abre a janela nova.
#[test]
fn r01_com_cavas_abre_a_escolha_sem_cavas_abre_a_nova() {
    let _t = trava();
    let mut sem = FakeHost::default();
    terreno(&mut sem);
    despachar(&mut sem);
    assert_eq!(
        sem.titulos,
        vec!["TRSul: nova cava".to_owned()],
        "{:?}",
        sem.titulos
    );

    let mut com = FakeHost::default();
    let p = cava_a_pela_pre_selecao(&mut com);
    com.titulos.clear();
    com.selecao = vec![p];
    despachar(&mut com);
    assert!(com.erros.is_empty(), "{:?}", com.erros);
    assert_eq!(
        com.titulos,
        vec!["TRSul: cavas do desenho".to_owned()],
        "{:?}",
        com.titulos
    );
}

/// R10: os padrões da cava nova batem com o leitor, campo a campo.
#[test]
fn r10_padroes_da_cava_nova_campo_a_campo() {
    let mut h = FakeHost::default();
    terreno(&mut h);
    let ctx = contexto_da_janela(&h, None, &[]).unwrap();
    let pad = padroes(&ctx);
    assert_eq!(pad.nome, "Cava 1");
    assert_eq!((pad.terreno, pad.rocha), (0, 0));
    let esperado: Vec<(&str, &str)> = vec![
        ("talude.solo", "1"),
        ("talude.rocha", ""),
        ("talude.aterro", "1,5"),
        ("berma.solo.altura", "0"),
        ("berma.solo.largura", "0"),
        ("berma.rocha.altura", "0"),
        ("berma.rocha.largura", "0"),
        ("largura_transicao", "0"),
        ("passo", "2"),
        ("flecha", "0,05"),
        ("angulo_leque", "3"),
        ("faixa_busca", "200"),
    ];
    let obtido: Vec<(&str, &str)> = pad.campos.iter().map(|(c, v)| (*c, v.as_str())).collect();
    assert_eq!(obtido, esperado);
}

/// R13: escolher a 2ª de três cavas abre a 2ª (e não a 1ª nem a 3ª).
#[test]
fn r13_escolher_a_segunda_de_tres_abre_a_segunda() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    for (n, nome) in [(1, "Um"), (2, "Dois"), (3, "Tres")] {
        cava_minima(&mut h, &format!("CAVA_0{n}"), nome);
    }
    let mut janela = JanelaEscolherCava {
        cavas: listar_cavas(&h),
        selecao: Vec::new(),
    };
    let escolha = HashMap::from([(
        "cava".to_owned(),
        DialogValue::Choice {
            index: 1,
            text: String::new(),
        },
    )]);
    assert!(matches!(
        janela.on_dialog_response(DialogResponse::Submitted(escolha)),
        CommandStep::Dispatch(ref c) if c == "TRS_CAVA_ABRIR"
    ));
    abrir(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(
        h.titulos.last().map(String::as_str),
        Some("TRSul: cava (CAVA_02)")
    );
}

/// R05: pedido guardado há mais de 10 s não grava nada e manda a mensagem de prazo.
#[test]
fn r05_pedido_vencido_nao_grava() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    let p = p1(&mut h);
    let pedido = pedido_com(&h, &Cfg::nova("Cava 1", &[p]));
    let antigo = Instant::now().checked_sub(Duration::from_secs(11)).unwrap();
    *PENDENTE_EXECUTAR.lock().unwrap() = Some((antigo, Ok(pedido)));
    h.eventos.clear();
    executar(&mut h);
    assert!(
        h.erros.iter().any(|e| e.contains("a escolha venceu")),
        "{:?}",
        h.erros
    );
    assert!(h.xrecords.is_empty());
    assert!(!h.eventos.iter().any(|e| e.starts_with("begin:")));
}

/// R06: a referência «1» (patamar gravado) e «S1» (pré-seleção) não colidem.
#[test]
fn r06_referencias_1_e_s1_nao_colidem() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let q = p2(&mut h);
    let ctx = contexto_da_janela(&h, Some("CAVA_01".to_owned()), &[q]).unwrap();
    let vals = valores(
        "Cava 1",
        0,
        0,
        vec![
            linha("1", "patamar 1", "-5", "0"),
            linha("S1", "patamar 2", "-2", "0"),
        ],
        false,
    );
    let ok = montar_pedido(&vals, &ctx, None, Vec::new());
    assert!(ok.is_ok(), "{:?}", ok.err());
}

/// R07: a pré-seleção não traz as polilinhas já vinculadas a um patamar da cava.
#[test]
fn r07_pre_selecao_tira_as_ja_vinculadas() {
    let _t = trava();
    let mut h = FakeHost::default();
    let p = cava_a_pela_pre_selecao(&mut h);
    let ctx = contexto_da_janela(&h, Some("CAVA_01".to_owned()), &[p]).unwrap();
    assert!(ctx.pre.is_empty(), "{:?}", ctx.pre.len());
    assert_eq!(ctx.linhas.len(), 1);
}

/// R08: polilinha vinculada que ficou aberta não conta como «definido».
#[test]
fn r08_polilinha_aberta_nao_conta_como_definida() {
    let _t = trava();
    let mut h = FakeHost::default();
    let p = cava_a_pela_pre_selecao(&mut h);
    if let Some(EntityType::LwPolyline(pl)) = h.doc.get_entity_mut(p) {
        pl.is_closed = false;
    }
    let ctx = contexto_da_janela(&h, Some("CAVA_01".to_owned()), &[]).unwrap();
    assert_eq!(ctx.linhas[0][4], "polilinha aberta (usando cópia)");
}

/// R09: a linha de uma pré-seleção ganha o nome «patamar N» pela posição na tabela.
#[test]
fn r09_nome_da_pre_selecao_pela_posicao_na_tabela() {
    let _t = trava();
    let mut h = FakeHost::default();
    let p = cava_a_pela_pre_selecao(&mut h);
    let q = p2(&mut h);
    let ctx = contexto_da_janela(&h, Some("CAVA_01".to_owned()), &[p, q]).unwrap();
    assert_eq!(ctx.linhas.len(), 2, "{:?}", ctx.linhas);
    assert_eq!(ctx.linhas[1][0], "S1");
    assert_eq!(ctx.linhas[1][1], "patamar 2");
}

/// R14: regravar uma cava sem refazer não abre janela de clique para as linhas já gravadas.
#[test]
fn r14_linha_gravada_nao_pede_clique() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    h.janelas = 0;
    grava_com(
        &mut h,
        Cfg {
            registro: Some("CAVA_01"),
            linhas: linha_gravada(),
            ..Cfg::nova("Cava 1", &[])
        },
    );
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(h.janelas, 0, "a linha gravada pediu clique");
}

/// R15: «<nome> - terreno final» não entra na lista de terrenos da janela.
#[test]
fn r15_terreno_final_fica_fora_da_lista() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    tin(&mut h, "Cava 1 - terreno final");
    let ctx = contexto_da_janela(&h, None, &[]).unwrap();
    assert_eq!(ctx.superficies, vec!["TN".to_owned()]);
}

/// R22 e R23: a gravação marca o desenho como alterado; uma recusa antes de gravar não marca.
#[test]
fn r22_r23_sujo_depois_de_gravar_e_nao_sujo_antes() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    assert!(h.sujo, "gravar não marcou o desenho como alterado");

    let mut antes = FakeHost::default();
    terreno(&mut antes);
    let reta = antes.add_entity(EntityType::Line(
        ocs_plugin_api::host::document::entities::Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(10.0, 0.0, 0.0),
        ),
    ));
    let ctx = contexto_da_janela(&antes, None, &[]).unwrap();
    let pedido = montar_pedido(
        &valores("Cava 1", 0, 0, vec![linha("", "fundo", "-5", "0")], false),
        &ctx,
        None,
        Vec::new(),
    )
    .unwrap();
    let mut pega = PegaContornos::new(pedido, vec![0]);
    let _ = pega.on_object_pick(reta, [0.0, 0.0, 0.0]);
    executar(&mut antes);
    assert!(!antes.erros.is_empty());
    assert!(!antes.sujo, "recusa antes de gravar marcou o desenho");
}

/// R22/R23 (depois de gravar): o desenho falha depois do registro; o registro ficou e o desenho
/// tem de ser marcado como alterado.
#[test]
fn r23_falha_no_desenho_depois_de_gravar_marca_sujo() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    let p = p1(&mut h);
    h.importa_superficie = true;
    h.recusa_entidades = true;
    grava_com(
        &mut h,
        Cfg {
            selecao: &[p],
            ..Cfg::nova("Cava 1", &[p])
        },
    );
    assert!(h.xrecords.contains_key("CAVA_01"));
    assert!(!h.erros.is_empty());
    assert!(h.sujo, "o registro foi gravado e o desenho não foi marcado");
}

/// R28: a base que deixa o comando esperando entrada conta como recusada e manda cancelar.
#[test]
fn r28_comando_que_espera_entrada_e_recusado_e_cancelado() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    let p = p1(&mut h);
    h.importa_superficie = true;
    h.resposta_comando = Some(Ok(CommandOutcome {
        status: "waiting_input".to_owned(),
        ..CommandOutcome::default()
    }));
    grava_com(
        &mut h,
        Cfg {
            selecao: &[p],
            ..Cfg::nova("Cava 1", &[p])
        },
    );
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        h.infos
            .iter()
            .any(|i| i.contains("o comando ficou esperando entrada e foi cancelado")),
        "{:?}",
        h.infos
    );
    assert!(
        h.comandos
            .iter()
            .any(|c| matches!(c, CommandRequest::Cancel))
    );
    assert!(superficies_com_nome(&h.doc, "Cava 1 - escavação").is_empty());
    assert!(contar(&h, "CAVA_MALHA") > 0);
}

/// R29: a linha de encontro sai fechada (o último ponto repete o primeiro).
#[test]
fn r29_linha_de_encontro_fecha_o_laco() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let encontro = handles_da_classe(&h, "CAVA_ENCONTRO");
    assert_eq!(encontro.len(), 1);
    let Some(EntityType::Polyline3D(pl)) = h.doc.get_entity(encontro[0]) else {
        panic!("a linha de encontro não é Polyline3D");
    };
    let (Some(primeiro), Some(ultimo)) = (pl.vertices.first(), pl.vertices.last()) else {
        panic!("linha de encontro sem vértices");
    };
    assert!(
        (primeiro.position.x - ultimo.position.x).abs() < 1e-9
            && (primeiro.position.y - ultimo.position.y).abs() < 1e-9
            && (primeiro.position.z - ultimo.position.z).abs() < 1e-9,
        "a linha de encontro não fecha"
    );
}

/// R36: o terreno escolhido é o que a janela mostrou: «TN2» (cota −1) dá outro volume que «TN» (cota 0).
#[test]
fn r36_terreno_escolhido_muda_o_volume() {
    let _t = trava();
    let quadrado = (-50.0, -50.0, 150.0, 150.0);
    let mut volumes = Vec::new();
    for terreno_escolhido in ["TN", "TN2"] {
        let mut h = FakeHost::default();
        terreno(&mut h);
        tin_quadrado(&mut h, "TN2", quadrado, -1.0);
        let p = p1(&mut h);
        h.importa_superficie = true;
        grava_com(
            &mut h,
            Cfg {
                terreno: terreno_escolhido,
                selecao: &[p],
                ..Cfg::nova("Cava 1", &[p])
            },
        );
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert!(
            texto_do_registro(&h, "CAVA_01")
                .contains(&format!("superficie.terreno = {terreno_escolhido}")),
            "{}",
            texto_do_registro(&h, "CAVA_01")
        );
        volumes.push(corte_total(&h));
    }
    assert!(
        (volumes[0] - volumes[1]).abs() > 1e-3,
        "o terreno escolhido não mudou o volume: {volumes:?}"
    );
}

/// R37: uma mudança de 0,1 m na polilinha vinculada é mudança (a tolerância é a do projeto).
#[test]
fn r37_mudanca_pequena_na_polilinha_conta() {
    let _t = trava();
    let mut h = FakeHost::default();
    let p = cava_a_pela_pre_selecao(&mut h);
    if let Some(EntityType::LwPolyline(pl)) = h.doc.get_entity_mut(p)
        && let Some(v) = pl.vertices.get_mut(1)
    {
        v.location = Vector2::new(20.1, 0.0);
    }
    let mut def = ler_cava(&h, "CAVA_01").unwrap();
    let (mudou, _) = atualizar_vinculos(&h.doc, &mut def, 0.05).unwrap();
    assert!(mudou, "uma mudança de 0,1 m não foi notada");
}

/// R38: o pedido só vai para a guarda no último clique (o relógio de 10 s começa ali).
#[test]
fn r38_pedido_guardado_so_no_ultimo_clique() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    let a = p1(&mut h);
    let b = p2(&mut h);
    let ctx = contexto_da_janela(&h, None, &[]).unwrap();
    let pedido = montar_pedido(
        &valores(
            "Cava 1",
            0,
            0,
            vec![linha("", "fundo", "-5", "0"), linha("", "topo", "-2", "0")],
            false,
        ),
        &ctx,
        None,
        Vec::new(),
    )
    .unwrap();
    *PENDENTE_EXECUTAR.lock().unwrap() = None;
    let mut pega = PegaContornos::new(pedido, vec![0, 1]);
    assert!(matches!(
        pega.on_object_pick(a, [0.0, 0.0, 0.0]),
        CommandStep::NeedPoint
    ));
    assert!(
        PENDENTE_EXECUTAR.lock().unwrap().is_none(),
        "o pedido foi guardado antes do último clique"
    );
    assert!(matches!(
        pega.on_object_pick(b, [0.0, 0.0, 0.0]),
        CommandStep::Dispatch(_)
    ));
    assert!(PENDENTE_EXECUTAR.lock().unwrap().is_some());
    *PENDENTE_EXECUTAR.lock().unwrap() = None;
}

//! Testes de prancha_comando: as regras da resposta das janelas (funções puras), os erros de cada comando e a
//! ponte com o desenho (`executar` com pedido guardado). O desenho em si está em `prancha_desenho/testes.rs`.

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use super::*;
use crate::armadura_corte_comando::e_do_corte;
use crate::armadura_corte_comando::ler_cortes;
use crate::prancha_desenho::testes::com_dois_cortes;
use crate::projeto::VALIDADE_PEDIDO;
use crate::teste_host::FakeHost;
use ocs_plugin_api::host::{EntityType, Handle};

/// Os estados `PENDENTE_*` são globais: os testes que os usam rodam um de cada vez.
static TRAVA: Mutex<()> = Mutex::new(());

fn prancha(nome: &str, cortes: &[&str]) -> PranchaGravada {
    PranchaGravada {
        nome: nome.into(),
        formato: FormatoFolha::A1,
        cortes: cortes.iter().map(|c| (*c).to_owned()).collect(),
        avulsas: false,
        titulo: String::new(),
        desenho: String::new(),
        data: String::new(),
        observacoes: String::new(),
        revisoes: Vec::new(),
    }
}

fn registro(pranchas: Vec<PranchaGravada>) -> RegistroPranchas {
    RegistroPranchas {
        pranchas,
        ..RegistroPranchas::default()
    }
}

fn textos(lista: &[&str]) -> Vec<String> {
    lista.iter().map(|t| (*t).to_owned()).collect()
}

fn campos(nome: &str, cortes: &[&str]) -> CamposPrancha {
    CamposPrancha {
        nome: nome.into(),
        formato: FormatoFolha::A1,
        cortes: textos(cortes),
        avulsas: false,
        titulo: String::new(),
        desenho: String::new(),
        data: String::new(),
        observacoes: String::new(),
        rev_numero: String::new(),
        rev_data: String::new(),
        rev_descricao: String::new(),
        rev_autor: String::new(),
        obra: SeloObra::default(),
        refazer_cortes: true,
        pdf: false,
    }
}

fn revisao(numero: &str, descricao: &str) -> Revisao {
    Revisao {
        numero: numero.into(),
        data: "01/01/2026".into(),
        descricao: descricao.into(),
        autor: "Autor de teste".into(),
    }
}

#[test]
fn nome_padrao_e_o_primeiro_livre_sem_diferenca_de_maiuscula() {
    assert_eq!(nome_padrao(&[]), "P1");
    assert_eq!(nome_padrao(&[prancha("P2", &[])]), "P1");
    assert_eq!(nome_padrao(&[prancha("P1", &[]), prancha("p2", &[])]), "P3");
}

#[test]
fn cortes_e_avulsas_padrao_so_marcam_o_que_nenhuma_prancha_leva() {
    let h = com_dois_cortes();
    let cortes = ler_cortes(&h).expect("cortes");
    let sem_prancha = cortes_marcados_padrao(&[], &cortes);
    assert_eq!(sem_prancha, textos(&["A", "B"]));
    let com_a = cortes_marcados_padrao(&[prancha("P1", &["A"])], &cortes);
    assert_eq!(com_a, textos(&["B"]));

    assert!(avulsas_padrao(true, &[]));
    assert!(!avulsas_padrao(false, &[]));
    let levada = PranchaGravada {
        avulsas: true,
        ..prancha("P1", &[])
    };
    assert!(!avulsas_padrao(true, &[levada]));
}

#[test]
fn criar_padroes_usam_o_nome_seguinte_e_os_cortes_livres() {
    let h = com_dois_cortes();
    let cortes = ler_cortes(&h).expect("cortes");
    let reg = registro(vec![prancha("P1", &["A"])]);
    let c = campos_de_criacao(&reg, &cortes, true, true);
    assert_eq!(c.nome, "P2");
    assert_eq!(c.cortes, textos(&["B"]));
    assert!(c.avulsas);
    assert!(c.pdf);
    assert!(c.refazer_cortes);

    let com_avulsa = registro(vec![PranchaGravada {
        avulsas: true,
        ..prancha("P1", &[])
    }]);
    assert!(!campos_de_criacao(&com_avulsa, &cortes, true, false).avulsas);
}

#[test]
fn criar_prancha_nova_grava_cortes_textos_e_obra_com_os_espacos_tirados() {
    let mut c = campos("P1", &["A"]);
    c.titulo = "  Vigas  ".into();
    c.obra.cliente = "Cliente de teste".into();
    let (novo, nome) = aplicar_campos(&RegistroPranchas::default(), &c, None).expect("criar");
    assert_eq!(nome, "P1");
    assert_eq!(novo.pranchas.len(), 1);
    assert_eq!(novo.pranchas[0].cortes, textos(&["A"]));
    assert_eq!(novo.pranchas[0].titulo, "Vigas");
    assert_eq!(novo.obra.cliente, "Cliente de teste");
}

#[test]
fn nome_invalido_ou_vazio_nao_grava() {
    assert!(aplicar_campos(&RegistroPranchas::default(), &campos("  ", &["A"]), None).is_err());
    assert!(aplicar_campos(&RegistroPranchas::default(), &campos("Todas", &["A"]), None).is_err());
}

#[test]
fn nome_repetido_sem_diferenca_de_maiuscula_ou_de_slug_e_erro() {
    let atual = registro(vec![prancha("Planta A", &["A"])]);
    let e = aplicar_campos(&atual, &campos("planta a", &["A"]), None).expect_err("repetido");
    assert_eq!(e, "já existe a prancha planta a");
    // «Planta-A» tem o mesmo slug que «Planta A».
    let e = aplicar_campos(&atual, &campos("Planta-A", &["A"]), None).expect_err("slug");
    assert_eq!(e, "já existe a prancha Planta-A");
}

#[test]
fn editar_a_propria_prancha_nao_e_repetida_e_troca_no_lugar() {
    let atual = registro(vec![prancha("P1", &["A"]), prancha("P2", &["B"])]);
    let (novo, nome) =
        aplicar_campos(&atual, &campos("P1", &["A", "B"]), Some("P1")).expect("editar");
    assert_eq!(nome, "P1");
    assert_eq!(novo.pranchas.len(), 2);
    assert_eq!(novo.pranchas[0].cortes, textos(&["A", "B"]));
    assert_eq!(novo.pranchas[1].nome, "P2");

    let e = aplicar_campos(&atual, &campos("p2", &["A"]), Some("P1")).expect_err("renomear");
    assert_eq!(e, "já existe a prancha p2");
}

#[test]
fn sem_corte_e_sem_avulsas_nao_grava_mas_avulsas_sozinhas_servem() {
    let e = aplicar_campos(&RegistroPranchas::default(), &campos("P1", &[]), None)
        .expect_err("sem corte");
    assert_eq!(e, "marque pelo menos um corte");

    let mut c = campos("P1", &[]);
    c.avulsas = true;
    assert!(aplicar_campos(&RegistroPranchas::default(), &c, None).is_ok());
}

#[test]
fn revisao_vazia_nao_muda_numero_igual_substitui_e_numero_novo_acrescenta() {
    let mut p = prancha("P1", &["A"]);
    p.revisoes = vec![revisao("0", "Emissão")];
    let atual = registro(vec![p]);

    let (sem_mudanca, _) =
        aplicar_campos(&atual, &campos("P1", &["A"]), Some("P1")).expect("igual");
    assert_eq!(sem_mudanca.pranchas[0].revisoes, atual.pranchas[0].revisoes);

    let mut igual = campos("P1", &["A"]);
    igual.rev_numero = "0".into();
    igual.rev_descricao = "Revisado".into();
    let (substituida, _) = aplicar_campos(&atual, &igual, Some("P1")).expect("substitui");
    assert_eq!(substituida.pranchas[0].revisoes.len(), 1);
    assert_eq!(substituida.pranchas[0].revisoes[0].descricao, "Revisado");

    let mut nova = campos("P1", &["A"]);
    nova.rev_numero = "1".into();
    let (acrescentada, _) = aplicar_campos(&atual, &nova, Some("P1")).expect("acrescenta");
    assert_eq!(acrescentada.pranchas[0].revisoes.len(), 2);
    assert_eq!(acrescentada.pranchas[0].revisoes[1].numero, "1");

    let mut sem_numero = campos("P1", &["A"]);
    sem_numero.rev_descricao = "Algo".into();
    let e = aplicar_campos(&atual, &sem_numero, Some("P1")).expect_err("sem número");
    assert_eq!(e, "informe o número da revisão");
}

#[test]
fn resposta_da_janela_le_cortes_marcados_formato_e_textos() {
    let opcoes = textos(&["A", "B", "C"]);
    let mut mapa: HashMap<String, DialogValue> = HashMap::new();
    mapa.insert(
        ID_CORTES.into(),
        DialogValue::MultiChoice {
            indices: vec![0, 2],
            texts: textos(&["A", "C"]),
        },
    );
    mapa.insert(
        ID_FORMATO.into(),
        DialogValue::Choice {
            index: 1,
            text: "A3".into(),
        },
    );
    mapa.insert(ID_AVULSAS.into(), DialogValue::Bool(true));
    mapa.insert(ID_TITULO.into(), DialogValue::Text("  Vigas ".into()));
    mapa.insert(ID_REFAZER_CORTES.into(), DialogValue::Bool(false));

    let c = campos_da_resposta(&mapa, &opcoes, "P1".into());
    assert_eq!(c.cortes, textos(&["A", "C"]));
    assert_eq!(c.formato, FormatoFolha::A3);
    assert!(c.avulsas);
    assert_eq!(c.titulo, "Vigas");
    assert!(!c.refazer_cortes);

    let vazia = campos_da_resposta(&HashMap::new(), &opcoes, "P2".into());
    assert!(vazia.cortes.is_empty());
    assert_eq!(vazia.formato, FormatoFolha::A1);
    assert!(!vazia.avulsas);
}

#[test]
fn despachar_sem_corte_gravado_so_da_a_mensagem() {
    let mut h = FakeHost::default();
    despachar(&mut h);
    assert_eq!(
        h.erros,
        textos(&["TRS_ARMADURAPRANCHA: nenhum corte gravado; use TRS_ARMADURACORTE"])
    );
    assert_eq!(h.janelas, 0);
}

#[test]
fn despachar_com_cortes_abre_a_janela_de_criar() {
    let mut h = com_dois_cortes();
    despachar(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(h.janelas, 1);
    assert_eq!(h.titulos, textos(&[TITULO_CRIAR]));
}

#[test]
fn refazer_e_apagar_sem_prancha_so_dao_a_mensagem() {
    let mut h = FakeHost::default();
    despachar_refazer(&mut h);
    despachar_apagar(&mut h);
    assert_eq!(
        h.erros,
        textos(&[
            "TRS_ARMADURAPRANCHAREFAZER: nenhuma prancha gravada; use TRS_ARMADURAPRANCHA",
            "TRS_ARMADURAPRANCHAAPAGAR: nenhuma prancha gravada; use TRS_ARMADURAPRANCHA",
        ])
    );
    assert_eq!(h.janelas, 0);
}

#[test]
fn apagar_com_prancha_abre_a_janela_de_apagar() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    gravar_registro_de_teste(&mut h, &reg);
    despachar_apagar(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(h.titulos, textos(&[TITULO_APAGAR]));
}

fn gravar_registro_de_teste(h: &mut FakeHost, reg: &RegistroPranchas) {
    crate::prancha_registro::gravar_registro(h, reg).expect("registro de teste");
}

fn guardar(instante: Instant, resultado: Result<Pedido, String>) {
    if let Ok(mut guarda) = PENDENTE_EXECUTAR.lock() {
        *guarda = Some((instante, COMANDO, resultado));
    }
}

fn pedido_de(registro: RegistroPranchas, alvos: &[&str]) -> Pedido {
    Pedido {
        comando: COMANDO,
        registro,
        alvos: textos(alvos),
        refazer_cortes: false,
        pdf: false,
    }
}

#[test]
fn executar_sem_pedido_e_interno() {
    let _trava = TRAVA.lock().unwrap_or_else(PoisonError::into_inner);
    if let Ok(mut guarda) = PENDENTE_EXECUTAR.lock() {
        guarda.take();
    }
    let mut h = FakeHost::default();
    executar(&mut h);
    assert_eq!(
        h.erros,
        textos(&["TRS_ARMADURAPRANCHA_EXECUTAR é interno; use TRS_ARMADURAPRANCHA"])
    );
}

#[test]
fn executar_com_pedido_vencido_nao_desenha() {
    let _trava = TRAVA.lock().unwrap_or_else(PoisonError::into_inner);
    let velho = Instant::now()
        .checked_sub(VALIDADE_PEDIDO + Duration::from_secs(1))
        .expect("instante antigo");
    guardar(velho, Ok(pedido_de(RegistroPranchas::default(), &[])));
    let mut h = FakeHost::default();
    executar(&mut h);
    assert_eq!(h.erros.len(), 1, "{:?}", h.erros);
    assert!(h.erros[0].contains("o pedido venceu"), "{:?}", h.erros);
    assert!(h.sequencia.is_empty());
}

#[test]
fn executar_com_erro_guardado_mostra_o_motivo_e_nao_desenha() {
    let _trava = TRAVA.lock().unwrap_or_else(PoisonError::into_inner);
    guardar(Instant::now(), Err("o corte A: caixa inválida".to_owned()));
    let mut h = FakeHost::default();
    executar(&mut h);
    assert_eq!(
        h.erros,
        textos(&["TRS_ARMADURAPRANCHA: o corte A: caixa inválida"])
    );
    assert!(h.sequencia.is_empty());
}

#[test]
fn executar_com_pedido_valido_desenha_a_prancha() {
    let _trava = TRAVA.lock().unwrap_or_else(PoisonError::into_inner);
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    guardar(Instant::now(), Ok(pedido_de(reg, &["P1"])));
    executar(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        h.infos.iter().any(|m| m.contains("prancha P1 desenhada")),
        "{:?}",
        h.infos
    );
    assert!(h.sujo);
}

fn opcoes_da_lista(h: &FakeHost) -> Vec<String> {
    let Some(dialogo) = h.janela_aberta.as_ref().and_then(|j| j.modal_dialog()) else {
        return Vec::new();
    };
    dialogo
        .rows
        .iter()
        .flat_map(|r| r.controls.iter())
        .find_map(|c| match c {
            DialogControl::ListBox { id, options, .. } if id == ID_CORTES => Some(options.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

fn escolha_de(prancha: &str, refazer_cortes: bool) -> Escolha {
    Escolha {
        prancha: prancha.to_owned(),
        refazer_cortes,
        pdf: false,
    }
}

#[test]
fn campos_da_prancha_mostram_a_ultima_revisao() {
    let mut p = prancha("P1", &["A"]);
    p.revisoes = vec![revisao("0", "Emissão"), revisao("1", "Revisado")];
    let c = campos_da_prancha(&p, &SeloObra::default(), false, false);
    assert_eq!(c.rev_numero, "1");
    assert_eq!(c.rev_descricao, "Revisado");
}

#[test]
fn apagar_guardado_vale_uma_vez() {
    let _trava = TRAVA.lock().unwrap_or_else(PoisonError::into_inner);
    let mut h = com_dois_cortes();
    gravar_registro_de_teste(&mut h, &registro(vec![prancha("P1", &["A"])]));
    if let Ok(mut guarda) = PENDENTE_APAGAR.lock() {
        *guarda = Some((Instant::now(), "P1".to_owned()));
    }
    executar_apagar(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    executar_apagar(&mut h);
    assert_eq!(
        h.erros,
        textos(&[&format!(
            "{COMANDO_APAGAR_EXECUTAR} é interno; use {COMANDO_APAGAR}"
        )])
    );
}

#[test]
fn escolha_todas_refaz_direto_e_uma_prancha_abre_a_janela() {
    let _trava = TRAVA.lock().unwrap_or_else(PoisonError::into_inner);
    let mapa = |indice: usize, texto: &str| {
        HashMap::from([(
            ID_PRANCHA.to_owned(),
            DialogValue::Choice {
                index: indice,
                text: texto.to_owned(),
            },
        )])
    };
    let mut janela = JanelaRefazer {
        opcoes: textos(&["P1", TODAS]),
        refazer_cortes: true,
        pdf: false,
    };
    let todas = janela.on_dialog_response(DialogResponse::Submitted(mapa(1, TODAS)));
    assert!(
        matches!(&todas, CommandStep::Dispatch(c) if c == COMANDO_REFAZER_EXECUTAR),
        "Todas deve ir ao EXECUTAR"
    );
    let uma = janela.on_dialog_response(DialogResponse::Submitted(mapa(0, "P1")));
    assert!(
        matches!(&uma, CommandStep::Dispatch(c) if c == COMANDO_REFAZER_JANELA),
        "uma prancha deve abrir a janela"
    );
    if let Ok(mut guarda) = PENDENTE_REFAZER.lock() {
        guarda.take();
    }
}

#[test]
fn refazer_sem_a_opcao_de_refazer_cortes_nao_refaz_os_cortes() {
    let _trava = TRAVA.lock().unwrap_or_else(PoisonError::into_inner);
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    gravar_registro_de_teste(&mut h, &reg);
    crate::prancha_desenho::executar_pranchas(
        &mut h,
        COMANDO,
        &reg,
        &textos(&["P1"]),
        false,
        false,
    );
    // O corte A fica desatualizado: uma barra a mais, que a conta de agora não tem.
    let mut barra = h
        .doc
        .entities()
        .find(|e| matches!(e, EntityType::Hatch(_)) && e_do_corte(&h, e.common().handle, "A"))
        .cloned()
        .expect("barra do corte A");
    barra.common_mut().handle = Handle::NULL;
    h.add_entity(barra);
    if let Ok(mut guarda) = PENDENTE_REFAZER.lock() {
        *guarda = Some((Instant::now(), escolha_de(TODAS, false)));
    }
    h.infos.clear();
    executar_refazer(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        h.infos
            .iter()
            .any(|i| i.contains("o corte A está desatualizado")),
        "{:?}",
        h.infos
    );
}

#[test]
fn janela_de_refazer_lista_tambem_os_cortes_que_a_prancha_leva_e_sumiram() {
    let _trava = TRAVA.lock().unwrap_or_else(PoisonError::into_inner);
    let mut h = com_dois_cortes();
    gravar_registro_de_teste(&mut h, &registro(vec![prancha("P1", &["A", "Sumido"])]));
    if let Ok(mut guarda) = PENDENTE_REFAZER.lock() {
        *guarda = Some((Instant::now(), escolha_de("P1", true)));
    }
    despachar_refazer_janela(&mut h);
    let opcoes = opcoes_da_lista(&h);
    assert!(opcoes.contains(&"Sumido".to_owned()), "{opcoes:?}");
}

#[test]
fn texto_do_campo_sai_sem_barra_nem_quebra_de_linha() {
    assert_eq!(texto_limpo("  Obra | nova\r\nrua  "), "Obra / nova  rua");
}

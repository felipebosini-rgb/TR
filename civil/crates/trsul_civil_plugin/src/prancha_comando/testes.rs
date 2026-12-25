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
use civil_bim::ElementoBim;
use ocs_plugin_api::host::{CommandStep, EntityType, Handle, InteractiveCommand, XDataValue};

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
        peca: None,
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
        automatico: false,
        peca: None,
        escala: None,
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
            index: 3,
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
    assert!(
        vazia.automatico,
        "sem escolha, o formato é o padrão (Automático)"
    );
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

fn guardar(instante: Instant, resultado: Result<PedidoDesenho, String>) {
    if let Ok(mut guarda) = PENDENTE_EXECUTAR.lock() {
        *guarda = Some((instante, COMANDO, resultado));
    }
}

fn pedido_de(registro: RegistroPranchas, alvos: &[&str]) -> PedidoDesenho {
    PedidoDesenho {
        registro,
        alvos: textos(alvos),
        refazer_cortes: false,
        pdf: false,
        automatico: Vec::new(),
        nova: None,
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

/// Respostas padrão de uma janela de `dialogo` (o que o usuário veria sem mexer).
fn respostas_padrao(janela: &dyn InteractiveCommand) -> HashMap<String, DialogValue> {
    use ocs_plugin_api::dialog::DialogControl;
    let mut mapa = HashMap::new();
    let Some(def) = janela.modal_dialog() else {
        return mapa;
    };
    for linha in &def.rows {
        for controle in &linha.controls {
            match controle {
                DialogControl::Choice {
                    id,
                    options,
                    default_index,
                    ..
                } => {
                    let texto = options.get(*default_index).cloned().unwrap_or_default();
                    mapa.insert(
                        id.clone(),
                        DialogValue::Choice {
                            index: *default_index,
                            text: texto,
                        },
                    );
                }
                DialogControl::Text { id, default, .. } => {
                    mapa.insert(id.clone(), DialogValue::Text(default.clone()));
                }
                DialogControl::Checkbox { id, default, .. } => {
                    mapa.insert(id.clone(), DialogValue::Bool(*default));
                }
                _ => {}
            }
        }
    }
    mapa
}

/// Pilar BIM `P1` armado pelo `TRS_ARMAR` (padrões) num host de teste.
fn pilar_armado(host: &mut FakeHost, id: &str, x: f64) -> Handle {
    let pilar = civil_bim::ElementoBim::PilarRetangular {
        id: id.to_owned(),
        pavimento: "Térreo".to_owned(),
        base: [x, 20.0, 100.0],
        largura: 0.30,
        profundidade: 0.40,
        altura: 3.00,
        rotacao_rad: 0.0,
        material: civil_bim::MaterialConcreto::padrao(),
    };
    let handle = crate::bim::criar_elemento(host, pilar).expect("pilar");
    crate::armar::guardar_alvo(Instant::now(), handle);
    crate::armar::despachar_janela(host);
    let mut janela = host.janela_aberta.take().expect("janela de TRS_ARMAR");
    let mapa = respostas_padrao(janela.as_ref());
    let _ = janela.on_dialog_response(DialogResponse::Submitted(mapa));
    crate::armar::executar(host);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    handle
}

#[test]
fn pilar_bim_pelo_clique_abre_a_peca_e_desenha_a_prancha_automatica() {
    let _t = crate::armar::testes::trava();
    let mut host = FakeHost::default();
    let p1 = pilar_armado(&mut host, "P1", 10.0);
    despachar(&mut host);
    let mut pegar = host.janela_aberta.take().expect("pede o clique na peça");
    assert_eq!(pegar.prompt(), PROMPT_PECA);
    let passo = match pegar.on_object_pick(p1, [0.0; 3]) {
        CommandStep::Dispatch(passo) => passo,
        outro => panic!("clique não despachou: {outro:?}"),
    };
    assert_eq!(passo, COMANDO_PECA);
    assert!(crate::comandos::despachar(&mut host, &passo), "{passo}");
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let mut janela = host.janela_aberta.take().expect("janela da peça");
    assert_eq!(
        host.titulos.last().map(String::as_str),
        Some("TRSul: prancha da peça P1")
    );
    let mapa = respostas_padrao(janela.as_ref());
    let passo = match janela.on_dialog_response(DialogResponse::Submitted(mapa)) {
        CommandStep::Dispatch(passo) => passo,
        outro => panic!("janela não despachou: {outro:?}"),
    };
    assert!(crate::comandos::despachar(&mut host, &passo), "{passo}");
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let registro = ler_registro(&host).expect("registro");
    assert_eq!(registro.pranchas.len(), 1);
    let prancha = &registro.pranchas[0];
    assert_eq!(prancha.nome, "P1");
    assert!(
        prancha.cortes.iter().all(|c| c.starts_with("P1 ")),
        "{:?}",
        prancha.cortes
    );
    assert!(
        prancha.cortes.contains(&"P1 elevação".to_owned()),
        "{:?}",
        prancha.cortes
    );
    assert!(prancha.peca.is_some(), "a prancha é da peça");
    assert!(
        host.infos
            .iter()
            .any(|i| i.contains("prancha P1 desenhada: 1 folha(s) A")
                && i.ends_with(&format!(", {} corte(s)", prancha.cortes.len()))),
        "{:?}",
        host.infos
    );
}

#[test]
fn clique_em_peca_que_ja_tem_prancha_recusa_com_a_prancha() {
    let _t = crate::armar::testes::trava();
    let mut host = FakeHost::default();
    let p1 = pilar_armado(&mut host, "P1", 10.0);
    let escolha = |host: &mut FakeHost| {
        despachar(host);
        let mut pegar = host.janela_aberta.take().expect("clique");
        let passo = match pegar.on_object_pick(p1, [0.0; 3]) {
            CommandStep::Dispatch(passo) => passo,
            outro => panic!("{outro:?}"),
        };
        assert!(crate::comandos::despachar(host, &passo), "{passo}");
    };
    escolha(&mut host);
    let mut janela = host.janela_aberta.take().expect("janela");
    let mapa = respostas_padrao(janela.as_ref());
    let passo = match janela.on_dialog_response(DialogResponse::Submitted(mapa)) {
        CommandStep::Dispatch(passo) => passo,
        outro => panic!("{outro:?}"),
    };
    assert!(crate::comandos::despachar(&mut host, &passo));
    host.erros.clear();
    escolha(&mut host);
    assert!(host.janela_aberta.is_none(), "a peça já tem prancha");
    assert!(
        host.erros
            .iter()
            .any(|e| e.contains("a peça P1 já está na prancha P1")),
        "{:?}",
        host.erros
    );
}

#[test]
fn enter_no_clique_da_peca_vai_para_os_cortes_gravados() {
    let _t = crate::armar::testes::trava();
    let mut host = FakeHost::default();
    let _p1 = pilar_armado(&mut host, "P1", 10.0);
    despachar(&mut host);
    let mut pegar = host.janela_aberta.take().expect("clique");
    let passo = match pegar.on_enter() {
        CommandStep::Dispatch(passo) => passo,
        outro => panic!("{outro:?}"),
    };
    assert_eq!(passo, COMANDO_CORTES);
}

#[test]
fn pedido_de_peca_vencido_nao_abre_a_janela() {
    let _t = crate::armar::testes::trava();
    let mut host = FakeHost::default();
    let p1 = pilar_armado(&mut host, "P1", 10.0);
    if let Ok(mut guarda) = PENDENTE_PECA.lock() {
        *guarda = Some((
            Instant::now() - VALIDADE_PEDIDO - Duration::from_secs(1),
            p1,
        ));
    }
    despachar_peca(&mut host);
    assert!(host.janela_aberta.is_none());
    assert!(
        host.erros.iter().any(|e| e.contains("venceu")),
        "{:?}",
        host.erros
    );
}

#[test]
fn prancha_de_peca_que_repete_o_nome_pede_outro_nome_padrao() {
    let _t = crate::armar::testes::trava();
    let mut host = FakeHost::default();
    let p1 = pilar_armado(&mut host, "P1", 10.0);
    let registro = RegistroPranchas {
        pranchas: vec![PranchaGravada {
            nome: "P1".into(),
            formato: FormatoFolha::A1,
            cortes: Vec::new(),
            avulsas: false,
            titulo: String::new(),
            desenho: String::new(),
            data: String::new(),
            observacoes: String::new(),
            revisoes: Vec::new(),
            peca: None,
        }],
        ..RegistroPranchas::default()
    };
    gravar_registro_de_teste(&mut host, &registro);
    let peca = prancha_peca::peca_do_clique(&host, p1).expect("peça");
    assert_eq!(nome_padrao_da_peca(&peca, &registro.pranchas), "P2");
}

#[test]
fn escala_de_indice_dois_e_a_segunda_escala_fixa() {
    let mut mapa = HashMap::new();
    mapa.insert(
        ID_ESCALA.into(),
        DialogValue::Choice {
            index: 2,
            text: "1:25".into(),
        },
    );
    assert_eq!(escala_de(&mapa), ESCALAS.get(1).copied());
    mapa.insert(
        ID_ESCALA.into(),
        DialogValue::Choice {
            index: 0,
            text: "Automática".into(),
        },
    );
    assert_eq!(escala_de(&mapa), None);
}

#[test]
fn pilar_bim_sem_prancha_leva_o_proprio_nome_da_peca() {
    let _t = crate::armar::testes::trava();
    let mut host = FakeHost::default();
    let p7 = pilar_armado(&mut host, "P7", 10.0);
    let peca = prancha_peca::peca_do_clique(&host, p7).expect("peça");
    assert_eq!(nome_padrao_da_peca(&peca, &[]), "P7");
}

#[test]
fn prancha_automatica_escolhe_a_menor_folha_que_serve() {
    let _trava = TRAVA.lock().unwrap_or_else(PoisonError::into_inner);
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    let mut pedido = pedido_de(reg, &["P1"]);
    pedido.automatico = textos(&["P1"]);
    guardar(Instant::now(), Ok(pedido));
    executar(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        h.infos
            .iter()
            .any(|m| m.contains("prancha P1 desenhada: 1 folha(s) A3")),
        "{:?}",
        h.infos
    );
}

#[test]
fn peca_que_nao_esta_mais_armada_sai_como_aviso_na_prancha() {
    let _trava = TRAVA.lock().unwrap_or_else(PoisonError::into_inner);
    let mut h = com_dois_cortes();
    let mut p = prancha("P1", &["A"]);
    p.peca = Some(crate::prancha_registro::PecaDaPrancha {
        armacao: 1,
        origem: OrigemPeca::Bim("P9".into()),
        nome: "P9".into(),
        forma: String::new(),
    });
    guardar(Instant::now(), Ok(pedido_de(registro(vec![p]), &["P1"])));
    executar(&mut h);
    assert!(
        h.infos
            .iter()
            .any(|m| m.contains("a peça P9 não está mais armada")),
        "{:?}",
        h.infos
    );
}

// ---- Fluxo pela porta da frente (7D2c): cada tipo, escala, refazer, apagar e as recusas do clique ----

/// Armada pelos padrões de `TRS_ARMAR`: cria a peça `elemento` no desenho e devolve o handle.
fn armar_elemento(host: &mut FakeHost, elemento: ElementoBim) -> Handle {
    let handle = crate::bim::criar_elemento(host, elemento).expect("peça de teste");
    crate::armar::guardar_alvo(Instant::now(), handle);
    crate::armar::despachar_janela(host);
    let mut janela = host.janela_aberta.take().expect("janela de TRS_ARMAR");
    let mapa = respostas_padrao(janela.as_ref());
    let _ = janela.on_dialog_response(DialogResponse::Submitted(mapa));
    crate::armar::executar(host);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    handle
}

/// Pilar BIM `id` de altura `altura` na base `x`.
fn pilar_com_altura(id: &str, x: f64, altura: f64) -> ElementoBim {
    ElementoBim::PilarRetangular {
        id: id.to_owned(),
        pavimento: "Térreo".to_owned(),
        base: [x, 20.0, 100.0],
        largura: 0.30,
        profundidade: 0.40,
        altura,
        rotacao_rad: 0.0,
        material: civil_bim::MaterialConcreto::padrao(),
    }
}

fn viga_de_teste(id: &str, comprimento: f64) -> ElementoBim {
    ElementoBim::VigaRetangular {
        id: id.to_owned(),
        pavimento: "Térreo".to_owned(),
        inicio: [0.0, 0.0, 3.0],
        fim: [comprimento, 0.0, 3.0],
        largura: 0.20,
        altura: 0.50,
        material: civil_bim::MaterialConcreto::padrao(),
    }
}

fn laje_de_teste(id: &str) -> ElementoBim {
    ElementoBim::LajeMacica {
        id: id.to_owned(),
        pavimento: "Térreo".to_owned(),
        contorno_xy: vec![[0.0, 0.0], [5.0, 0.0], [5.0, 4.0], [0.0, 4.0]],
        cota_topo: 10.0,
        espessura: 0.20,
        material: civil_bim::MaterialConcreto::padrao(),
    }
}

fn sapata_de_teste(id: &str) -> ElementoBim {
    ElementoBim::SapataIsolada {
        id: id.to_owned(),
        pavimento: "Térreo".to_owned(),
        centro_base: [0.0, 0.0, 0.0],
        largura_x: 2.0,
        largura_y: 2.0,
        altura_base: 0.5,
        altura_pescoco: 0.3,
        topo_x: 0.6,
        topo_y: 0.6,
        material: civil_bim::MaterialConcreto::padrao(),
    }
}

fn muro_de_teste(id: &str) -> ElementoBim {
    ElementoBim::MuroArrimo {
        id: id.to_owned(),
        pavimento: "Térreo".to_owned(),
        inicio: [0.0, 0.0, 0.0],
        fim: [6.0, 0.0, 0.0],
        espessura_base: 0.40,
        espessura_topo: 0.25,
        altura: 3.0,
        largura_sapata: 2.00,
        espessura_sapata: 0.40,
        material: civil_bim::MaterialConcreto::padrao(),
    }
}

/// Clique na peça armada e janela da peça com `pares` por cima dos padrões. Devolve o passo de gravar (`_EXECUTAR`),
/// sem rodá-lo.
fn pedido_pela_porta(host: &mut FakeHost, peca: Handle, pares: &[(&str, DialogValue)]) -> String {
    despachar(host);
    let mut pegar = host.janela_aberta.take().expect("pede o clique na peça");
    let passo = match pegar.on_object_pick(peca, [0.0; 3]) {
        CommandStep::Dispatch(passo) => passo,
        outro => panic!("clique não despachou: {outro:?}"),
    };
    assert!(crate::comandos::despachar(host, &passo), "{passo}");
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let mut janela = host.janela_aberta.take().expect("janela da peça");
    let mut mapa = respostas_padrao(janela.as_ref());
    for (id, valor) in pares {
        mapa.insert((*id).to_owned(), valor.clone());
    }
    match janela.on_dialog_response(DialogResponse::Submitted(mapa)) {
        CommandStep::Dispatch(passo) => passo,
        outro => panic!("janela não despachou: {outro:?}"),
    }
}

/// Cria a prancha da peça pela porta da frente (clique, janela, gravação).
fn criar_prancha_pelo_clique(host: &mut FakeHost, peca: Handle, pares: &[(&str, DialogValue)]) {
    let passo = pedido_pela_porta(host, peca, pares);
    assert_eq!(passo, COMANDO_EXECUTAR);
    assert!(crate::comandos::despachar(host, &passo), "{passo}");
}

/// Cortes que têm janela (viewport com o XDATA da prancha `nome`).
fn cortes_com_janela(host: &FakeHost, nome: &str) -> Vec<String> {
    host.doc
        .entities()
        .filter_map(|e| match e {
            EntityType::Viewport(_) => {
                let r = host.read_record(e.common().handle, crate::canal_escrita::APP_XDATA)?;
                match (r.values.first(), r.values.get(2), r.values.get(3)) {
                    (
                        Some(XDataValue::String(c)),
                        Some(XDataValue::String(n)),
                        Some(XDataValue::String(corte)),
                    ) if c == crate::prancha_desenho::CLASSE_JANELA && n == nome => {
                        Some(corte.clone())
                    }
                    _ => None,
                }
            }
            _ => None,
        })
        .collect()
}

/// Índices (na lista) dos conjuntos que algum corte gravado mostra, pelo corte de cada um.
fn conjuntos_nos_cortes(host: &FakeHost) -> Vec<usize> {
    let lista = ler_lista_completa(host, "").expect("lista");
    let (pecas, _) = crate::armadura_concreto::pecas_do_desenho(host).expect("peças");
    let mut vistos: Vec<usize> = Vec::new();
    for corte in ler_cortes(host).expect("cortes") {
        let cortado = crate::armadura_corte::cortar_para(&corte, &lista, &pecas).expect("corta");
        for elemento in &cortado.elementos {
            if !vistos.contains(&elemento.indice) {
                vistos.push(elemento.indice);
            }
        }
    }
    vistos
}

/// Posição do corte `nome` (inserção gravada).
fn insercao_do_corte(host: &FakeHost, nome: &str) -> [f64; 2] {
    ler_cortes(host)
        .expect("cortes")
        .iter()
        .find(|c| c.nome == nome)
        .map(|c| c.insercao)
        .expect("corte gravado")
}

#[test]
fn fluxo_inteiro_pela_porta_da_frente_para_cada_tipo_de_peca() {
    let _t = crate::armar::testes::trava();
    let _trava = TRAVA.lock().unwrap_or_else(PoisonError::into_inner);
    let tipos: Vec<(&str, ElementoBim)> = vec![
        ("pilar", pilar_com_altura("P1", 10.0, 3.0)),
        ("viga", viga_de_teste("V1", 4.0)),
        ("laje", laje_de_teste("L1")),
        ("sapata", sapata_de_teste("S1")),
        ("muro", muro_de_teste("M1")),
    ];
    for (tipo, elemento) in tipos {
        let mut host = FakeHost::default();
        let peca = armar_elemento(&mut host, elemento);
        host.sequencia.clear();
        criar_prancha_pelo_clique(&mut host, peca, &[]);
        assert!(host.erros.is_empty(), "{tipo}: {:?}", host.erros);
        let registro = ler_registro(&host).expect("registro");
        assert_eq!(registro.pranchas.len(), 1, "{tipo}");
        let prancha = registro.pranchas[0].clone();
        assert!(prancha.peca.is_some(), "{tipo}: a prancha é da peça");
        assert!(!prancha.cortes.is_empty(), "{tipo}: cortes automáticos");
        // Um viewport por corte da prancha, e nenhum a mais.
        let mut janelas = cortes_com_janela(&host, &prancha.nome);
        janelas.sort();
        let mut cortes = prancha.cortes.clone();
        cortes.sort();
        assert_eq!(janelas, cortes, "{tipo}: uma janela por corte");
        // Um grupo de desfazer só (o armar já fechou o dele antes de limpar a sequência).
        let grupos = host
            .sequencia
            .iter()
            .filter(|s| s.starts_with("begin:"))
            .count();
        assert_eq!(grupos, 1, "{tipo}: um grupo só");
        // Cada conjunto da peça aparece em algum corte da prancha.
        let lista = ler_lista_completa(&host, "").expect("lista");
        let reg_conj = crate::conjunto_dwg::ler_registro(&host).expect("conjuntos");
        let da_peca = crate::prancha_peca::conjuntos_da_peca(
            &reg_conj,
            &lista,
            &crate::prancha_peca::peca_do_clique(&host, peca)
                .expect("peça")
                .dados,
        );
        assert!(!da_peca.is_empty(), "{tipo}: a peça tem barras");
        let nos_cortes = conjuntos_nos_cortes(&host);
        for indice in &da_peca {
            assert!(
                nos_cortes.contains(indice),
                "{tipo}: conjunto {indice} sem corte"
            );
        }
        // O aço da prancha conta só o da peça.
        let mut mapa =
            crate::prancha_desenho::mapa_das_pecas(&host, &registro, &lista, &mut Vec::new());
        let contam = mapa.remove(&prancha.nome).unwrap_or_default();
        let mut contam_ord = contam.clone();
        contam_ord.sort_unstable();
        let mut da_peca_ord = da_peca.clone();
        da_peca_ord.sort_unstable();
        assert_eq!(contam_ord, da_peca_ord, "{tipo}: quadro = só a peça");
        assert!(
            !host
                .infos
                .iter()
                .any(|m| m.contains("há outro desenho na área")),
            "{tipo}: os cortes da fila não avisam entre si: {:?}",
            host.infos
        );
    }
}

#[test]
fn escala_fixa_que_nao_cabe_nao_muda_nada_e_nao_abre_grupo() {
    let _t = crate::armar::testes::trava();
    let _trava = TRAVA.lock().unwrap_or_else(PoisonError::into_inner);
    let mut host = FakeHost::default();
    // Viga de 30 m a 1:20 numa folha A3 não cabe.
    let viga = armar_elemento(&mut host, viga_de_teste("V1", 30.0));
    let passo = pedido_pela_porta(
        &mut host,
        viga,
        &[
            (
                ID_ESCALA,
                DialogValue::Choice {
                    index: 1,
                    text: "1:20".into(),
                },
            ),
            (
                ID_FORMATO,
                DialogValue::Choice {
                    index: 3,
                    text: "A3".into(),
                },
            ),
        ],
    );
    host.sequencia.clear();
    host.eventos.clear();
    host.sujo = false;
    host.erros.clear();
    assert!(crate::comandos::despachar(&mut host, &passo), "{passo}");
    assert!(
        host.erros.iter().any(|e| e.contains("não cabe")),
        "{:?}",
        host.erros
    );
    assert!(host.sequencia.is_empty(), "{:?}", host.sequencia);
    assert!(host.eventos.is_empty(), "{:?}", host.eventos);
    assert!(!host.sujo);
    assert!(ler_registro(&host).expect("registro").pranchas.is_empty());
}

#[test]
fn escala_fixa_que_cabe_grava_a_escala_nos_cortes_da_peca() {
    let _t = crate::armar::testes::trava();
    let _trava = TRAVA.lock().unwrap_or_else(PoisonError::into_inner);
    let mut host = FakeHost::default();
    let pilar = armar_elemento(&mut host, pilar_com_altura("P1", 10.0, 3.0));
    let passo = pedido_pela_porta(
        &mut host,
        pilar,
        &[(
            ID_ESCALA,
            DialogValue::Choice {
                index: 3,
                text: "1:50".into(),
            },
        )],
    );
    assert!(crate::comandos::despachar(&mut host, &passo), "{passo}");
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(
        host.infos
            .iter()
            .any(|m| m.contains("prancha P1 desenhada")),
        "{:?}",
        host.infos
    );
    let prancha = ler_registro(&host).expect("registro").pranchas[0].clone();
    let cortes = ler_cortes(&host).expect("cortes");
    assert!(!prancha.cortes.is_empty());
    for nome in &prancha.cortes {
        let corte = cortes.iter().find(|c| c.nome == *nome).expect("corte");
        assert!(
            (corte.escala - 50.0).abs() < 1e-9,
            "{nome}: {}",
            corte.escala
        );
    }
}

#[test]
fn refazer_depois_de_rearmar_mantem_corte_texto_e_viewport_movidos() {
    let _t = crate::armar::testes::trava();
    let _trava = TRAVA.lock().unwrap_or_else(PoisonError::into_inner);
    let mut host = FakeHost::default();
    let pilar = armar_elemento(&mut host, pilar_com_altura("P1", 10.0, 3.0));
    criar_prancha_pelo_clique(&mut host, pilar, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let corte = "P1 elevação";
    let antes = insercao_do_corte(&host, corte);
    // O corte anda 2 m, um texto dele 0,5 m e o viewport 0,3 m.
    crate::prancha_desenho::testes::mover_corte(&mut host, corte, 2.0, 0.0);
    let texto = host
        .doc
        .entities()
        .find(|e| {
            matches!(e, EntityType::Text(_))
                && crate::armadura_corte_comando::e_do_corte(&host, e.common().handle, corte)
        })
        .map(|e| e.common().handle)
        .expect("texto do corte");
    crate::prancha_desenho::testes::mover_entidade(&mut host, texto, 0.5, 0.0);
    let vp = crate::prancha_desenho::testes::viewports_de(&host, "P1")
        .into_iter()
        .find(|(c, _)| c == corte)
        .map(|(_, v)| v.center.x)
        .expect("viewport");
    let vp_handle = host
        .doc
        .entities()
        .find(|e| {
            matches!(e, EntityType::Viewport(v) if (v.center.x - vp).abs() < 1e-12)
                && host
                    .read_record(e.common().handle, crate::canal_escrita::APP_XDATA)
                    .is_some_and(
                        |r| matches!(r.values.get(3), Some(XDataValue::String(c)) if c == corte),
                    )
        })
        .map(|e| e.common().handle)
        .expect("handle do viewport");
    crate::prancha_desenho::testes::mover_entidade(&mut host, vp_handle, 0.3, 0.0);
    let centro_movido = crate::prancha_desenho::testes::viewports_de(&host, "P1")
        .into_iter()
        .find(|(c, _)| c == corte)
        .map(|(_, v)| (v.center.x, v.center.y))
        .expect("viewport movido");
    // Rearma o pilar com outra altura (a seção muda) e refaz tudo.
    armar_elemento(&mut host, pilar_com_altura("P1", 10.0, 3.5));
    host.infos.clear();
    if let Ok(mut guarda) = PENDENTE_REFAZER.lock() {
        *guarda = Some((Instant::now(), escolha_de(TODAS, true)));
    }
    executar_refazer(&mut host);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let depois = insercao_do_corte(&host, corte);
    assert!(
        (depois[0] - (antes[0] + 2.0)).abs() < 1e-6 && (depois[1] - antes[1]).abs() < 1e-6,
        "inserção nova mantida: {antes:?} -> {depois:?}"
    );
    let centro_depois = crate::prancha_desenho::testes::viewports_de(&host, "P1")
        .into_iter()
        .find(|(c, _)| c == corte)
        .map(|(_, v)| (v.center.x, v.center.y))
        .expect("viewport");
    assert!(
        (centro_depois.0 - centro_movido.0).abs() < 1e-6
            && (centro_depois.1 - centro_movido.1).abs() < 1e-6,
        "viewport movido fica: {centro_movido:?} -> {centro_depois:?}"
    );
    assert!(
        host.infos.iter().any(|m| m.contains("mantido na posição")),
        "o texto movido fica: {:?}",
        host.infos
    );
}

#[test]
fn peca_apagada_e_refazer_avisa_que_a_prancha_ficou_sem_aco() {
    let _t = crate::armar::testes::trava();
    let _trava = TRAVA.lock().unwrap_or_else(PoisonError::into_inner);
    let mut host = FakeHost::default();
    let pilar = armar_elemento(&mut host, pilar_com_altura("P1", 10.0, 3.0));
    criar_prancha_pelo_clique(&mut host, pilar, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    host.set_selection(&[pilar]).expect("seleção");
    crate::armar::despachar_apagar(&mut host);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    host.infos.clear();
    if let Ok(mut guarda) = PENDENTE_REFAZER.lock() {
        *guarda = Some((Instant::now(), escolha_de(TODAS, true)));
    }
    executar_refazer(&mut host);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(
        host.infos
            .iter()
            .any(|m| m.contains("a peça P1 não está mais armada; a prancha P1 ficou sem aço")),
        "{:?}",
        host.infos
    );
}

#[test]
fn pre_selecao_de_peca_armada_abre_a_janela_sem_pedir_o_clique() {
    let _t = crate::armar::testes::trava();
    let _trava = TRAVA.lock().unwrap_or_else(PoisonError::into_inner);
    let mut host = FakeHost::default();
    let pilar = armar_elemento(&mut host, pilar_com_altura("P1", 10.0, 3.0));
    host.set_selection(&[pilar]).expect("seleção");
    despachar(&mut host);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(
        host.titulos.last().map(String::as_str),
        Some("TRSul: prancha da peça P1")
    );
}

#[test]
fn corte_orfao_de_prancha_apagada_e_refeito_na_prancha_nova() {
    let _t = crate::armar::testes::trava();
    let _trava = TRAVA.lock().unwrap_or_else(PoisonError::into_inner);
    let mut host = FakeHost::default();
    let pilar = armar_elemento(&mut host, pilar_com_altura("P1", 10.0, 3.0));
    criar_prancha_pelo_clique(&mut host, pilar, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    crate::prancha_desenho::apagar_prancha(&mut host, COMANDO_APAGAR, "P1");
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    host.infos.clear();
    criar_prancha_pelo_clique(&mut host, pilar, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(
        host.infos
            .iter()
            .any(|m| m
                == "aviso: o corte P1 elevação já existia: foi refeito na posição em que estava"),
        "{:?}",
        host.infos
    );
    let vezes = ler_cortes(&host)
        .expect("cortes")
        .iter()
        .filter(|c| c.nome == "P1 elevação")
        .count();
    assert_eq!(vezes, 1, "o corte órfão é reusado, não duplicado");
}

#[test]
fn corte_homonimo_em_outra_prancha_recusa_a_criacao() {
    let _t = crate::armar::testes::trava();
    let _trava = TRAVA.lock().unwrap_or_else(PoisonError::into_inner);
    let mut host = FakeHost::default();
    let pilar = armar_elemento(&mut host, pilar_com_altura("P2", 10.0, 3.0));
    gravar_registro_de_teste(&mut host, &registro(vec![prancha("P9", &["P2 elevação"])]));
    // O nome proposto já pula o nome com corte em outra prancha (m3); o teste pede o nome na mão, como a pessoa faria.
    let nome = [(ID_NOME, DialogValue::Text("P2".to_owned()))];
    let passo = pedido_pela_porta(&mut host, pilar, &nome);
    assert!(crate::comandos::despachar(&mut host, &passo), "{passo}");
    assert!(
        host.erros
            .iter()
            .any(|e| e.contains("o corte P2 elevação já está na prancha P9")),
        "{:?}",
        host.erros
    );
    assert_eq!(ler_registro(&host).expect("registro").pranchas.len(), 1);
}

#[test]
fn editar_prancha_de_peca_desmarcando_o_aco_da_peca_solta_a_peca() {
    let _t = crate::armar::testes::trava();
    let _trava = TRAVA.lock().unwrap_or_else(PoisonError::into_inner);
    let mut host = FakeHost::default();
    let pilar = armar_elemento(&mut host, pilar_com_altura("P1", 10.0, 3.0));
    criar_prancha_pelo_clique(&mut host, pilar, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    if let Ok(mut guarda) = PENDENTE_REFAZER.lock() {
        *guarda = Some((Instant::now(), escolha_de("P1", false)));
    }
    despachar_refazer_janela(&mut host);
    let mut janela = host.janela_aberta.take().expect("janela de editar");
    let mut mapa = respostas_padrao(janela.as_ref());
    // A lista de cortes começa sem marca: o usuário marca os da prancha (o corte automático).
    let opcoes: Vec<String> = janela
        .modal_dialog()
        .into_iter()
        .flat_map(|d| d.rows)
        .flat_map(|r| r.controls)
        .find_map(|c| match c {
            DialogControl::ListBox { id, options, .. } if id == ID_CORTES => Some(options),
            _ => None,
        })
        .unwrap_or_default();
    mapa.insert(
        ID_CORTES.to_owned(),
        DialogValue::MultiChoice {
            indices: (0..opcoes.len()).collect(),
            texts: opcoes,
        },
    );
    mapa.insert(ID_SO_DA_PECA.to_owned(), DialogValue::Bool(false));
    let passo = match janela.on_dialog_response(DialogResponse::Submitted(mapa)) {
        CommandStep::Dispatch(passo) => passo,
        outro => panic!("janela não despachou: {outro:?}"),
    };
    assert!(crate::comandos::despachar(&mut host, &passo), "{passo}");
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let registro = ler_registro(&host).expect("registro");
    assert_eq!(registro.pranchas.len(), 1);
    assert!(registro.pranchas[0].peca.is_none(), "a prancha virou comum");
}

#[test]
fn cortes_da_peca_nova_ficam_em_fila_a_direita_do_canto_livre_sem_se_tocar() {
    let _t = crate::armar::testes::trava();
    let _trava = TRAVA.lock().unwrap_or_else(PoisonError::into_inner);
    let mut host = FakeHost::default();
    let pilar = armar_elemento(&mut host, pilar_com_altura("P1", 10.0, 3.0));
    let canto = crate::prancha_peca::canto_livre(&host);
    criar_prancha_pelo_clique(&mut host, pilar, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let prancha = ler_registro(&host).expect("registro").pranchas[0].clone();
    let mut caixas: Vec<[f64; 4]> = prancha
        .cortes
        .iter()
        .map(|n| {
            crate::prancha_desenho::medidas_do_corte(&host, n)
                .0
                .expect("caixa do corte")
        })
        .collect();
    caixas.sort_by(|a, b| a[0].total_cmp(&b[0]));
    assert!(caixas.len() >= 2, "{caixas:?}");
    assert!(
        caixas[0][0] >= canto[0] - 1e-6,
        "o primeiro corte fica à direita do canto {canto:?}: {caixas:?}"
    );
    for par in caixas.windows(2) {
        assert!(
            par[1][0] >= par[0][2] + 1.0 - 1e-6,
            "cortes com folga de 1 m: {par:?}"
        );
    }
}

#[test]
fn formato_automatico_grava_o_formato_escolhido_e_a_escala_do_corte_longo() {
    let _t = crate::armar::testes::trava();
    let _trava = TRAVA.lock().unwrap_or_else(PoisonError::into_inner);
    let mut host = FakeHost::default();
    // Viga de 12 m: a elevação não cabe em 1:20 numa A3; o automático escolhe a menor folha que serve.
    let viga = armar_elemento(&mut host, viga_de_teste("V1", 12.0));
    criar_prancha_pelo_clique(&mut host, viga, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let prancha = ler_registro(&host).expect("registro").pranchas[0].clone();
    assert_eq!(prancha.formato, FormatoFolha::A3, "{:?}", host.infos);
    // Medido: o longitudinal (12 m) sai em 1:50 na A3 e a seção, pequena, fica em 1:20.
    let escala_do = |nome: &str| {
        ler_cortes(&host)
            .expect("cortes")
            .into_iter()
            .find(|c| c.nome == nome)
            .map(|c| c.escala)
            .expect("corte da viga")
    };
    assert!(
        (escala_do("V1 longitudinal") - 50.0).abs() < 1e-9,
        "o longitudinal de 12 m sai em 1:50 na A3: {}",
        escala_do("V1 longitudinal")
    );
    assert!((escala_do("V1 seção") - 20.0).abs() < 1e-9);
}

/// m8: o nome padrão pula o nome que já é o corte de outra prancha (`<nome> <papel>`).
#[test]
fn nome_padrao_pula_nome_que_colide_com_corte_de_outra_prancha() {
    assert_eq!(nome_padrao(&[prancha("P1", &["P2 elevação"])]), "P3");
    assert_eq!(
        nome_padrao(&[prancha("P1", &["P2 elevação"]), prancha("P3", &[])]),
        "P4"
    );
}

#[test]
fn titulo_da_peca_nova_sem_nome_usa_a_origem() {
    // Peça do Revit sem nome: o título diz a origem (m9), e não fica «prancha da peça » em branco.
    use crate::armar_dwg::{DadosPeca, OrigemPeca, TipoArmacao};
    use crate::prancha_peca::PecaArmada;
    let peca = |nome: &str| PecaArmada {
        dados: DadosPeca {
            id: 1,
            origem: OrigemPeca::Ifc("P-07 | Pilar".into()),
            tipo: TipoArmacao::Pilar,
            campos: Vec::new(),
            primeiro: 1,
            ultimo: 1,
        },
        nome: nome.into(),
        vertices: Vec::new(),
        aviso: None,
        seguiu_mudanca: false,
    };
    assert_eq!(
        titulo_da_peca_nova(&peca("")),
        "TRSul: prancha da peça P-07 | Pilar"
    );
    assert_eq!(
        titulo_da_peca_nova(&peca("P1")),
        "TRSul: prancha da peça P1"
    );
}

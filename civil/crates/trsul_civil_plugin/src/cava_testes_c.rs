//! Testes de `TRS_CAVA` (D2, rodada 2): correções da revisão. Migração e desenho do plugin (I-1,
//! I-2), flecha da janela (I-3), rocha de ponta a ponta (I-6), nomes (M-1, M-2, M-8), LandXML
//! temporário (M-4) e os mutantes que faltavam (M-5). Os helpers estão em `cava_testes`.

use std::collections::HashMap;

use civil_base::{Origem, Ponto3, Retangulo};
use civil_cli::{PASSO_CONFERENCIA_PADRAO, calcular_cava_com_superficies};
use civil_superficie::Tin;
use ocs_plugin_api::dialog::DialogValue;
use ocs_plugin_api::host::document::classes::civil::create::add_tin_surface_from_triangles;
use ocs_plugin_api::host::document::types::Vector3;
use ocs_plugin_api::host::{
    CommandStep, ExtendedDataRecord, Handle, HostApi, InteractiveCommand, XDataValue,
};

use crate::cava_contorno::{PedidoCava, PegaContornos, contorno_da_polilinha};
use crate::cava_desenho::{executar_pedido, tins_do_pedido};
use crate::cava_janela::{
    PENDENTE_CONTORNOS, contexto_da_janela, contornos, executar, padroes, pre_selecao,
};
use crate::cava_registro::ler_cava;
use crate::cava_testes::*;
use crate::cava_validacao::montar_pedido;
use crate::importar_landxml::guardar;
use crate::projeto_dwg::texto_para_entradas;
use crate::teste_host::{FakeHost, marcar};

/// Carimba uma entidade (LwPolyline ou outra) com `TRSUL_CIVIL`, como o plugin faz no desenho.
pub(crate) fn carimbar(h: &mut FakeHost, handle: Handle, classe: &str, registro: &str) {
    let mut carimbo = ExtendedDataRecord::new("TRSUL_CIVIL");
    carimbo.add_value(XDataValue::String(classe.into()));
    carimbo.add_value(XDataValue::Integer16(1));
    carimbo.add_value(XDataValue::String(registro.into()));
    assert!(h.write_record(handle, carimbo));
}

/// Classe (primeiro valor do carimbo `TRSUL_CIVIL`) da entidade, se houver.
pub(crate) fn classe_de(h: &FakeHost, handle: Handle) -> Option<String> {
    h.read_record(handle, "TRSUL_CIVIL")
        .and_then(|r| r.values.first())
        .and_then(|v| match v {
            XDataValue::String(s) => Some(s.clone()),
            _ => None,
        })
}

/// Cava de texto mínimo (sem patamares) gravada como `registro`, para as janelas de escolha.
pub(crate) fn cava_minima(h: &mut FakeHost, registro: &str, nome: &str) {
    let texto = format!(
        "esquema = 2\nnome = {nome}\nfonte = desenho\nsuperficie.terreno = TN\ntalude.solo = 1\n\
         patamar.1.nome = a\npatamar.1.cota = -5\npatamar.1.vertice = 0; 0\n\
         patamar.1.vertice = 0; 6\npatamar.1.vertice = 4; 6\npatamar.1.vertice = 4; 0\n"
    );
    h.xrecords
        .insert(registro.to_owned(), texto_para_entradas(&texto).unwrap());
}

/// Superfície TIN plana de um quadrado `(x0, y0)-(x1, y1)` na cota `z`.
pub(crate) fn tin_quadrado(h: &mut FakeHost, nome: &str, quadrado: (f64, f64, f64, f64), z: f64) {
    let (x0, y0, x1, y1) = quadrado;
    let vertices = [
        Vector3::new(x0, y0, z),
        Vector3::new(x1, y0, z),
        Vector3::new(x1, y1, z),
        Vector3::new(x0, y1, z),
    ];
    add_tin_surface_from_triangles(
        &mut h.doc,
        nome,
        &vertices,
        &[[0, 1, 2], [0, 2, 3]],
        &[false, false],
        None,
    )
    .unwrap();
}

/// Pontos e faces de um quadrado plano, como `Tin::de_triangulos` espera.
pub(crate) fn pontos_quadrado(
    quadrado: (f64, f64, f64, f64),
    z: f64,
) -> (Vec<Ponto3>, Vec<[u32; 3]>) {
    let (x0, y0, x1, y1) = quadrado;
    let pontos = vec![
        Ponto3::novo(x0, y0, z),
        Ponto3::novo(x1, y0, z),
        Ponto3::novo(x1, y1, z),
        Ponto3::novo(x0, y1, z),
    ];
    (pontos, vec![[0, 1, 2], [0, 2, 3]])
}

/// Como `valores`, mas com o talude de rocha e a flecha digitados.
pub(crate) fn com_taludes(
    mut v: HashMap<String, DialogValue>,
    talude_rocha: &str,
    flecha: &str,
) -> HashMap<String, DialogValue> {
    if let Some(DialogValue::Fields(m)) = v.get_mut("taludes") {
        m.insert(
            "talude.rocha".to_owned(),
            DialogValue::Text(talude_rocha.to_owned()),
        );
    }
    if let Some(DialogValue::Fields(m)) = v.get_mut("malha") {
        m.insert("flecha".to_owned(), DialogValue::Text(flecha.to_owned()));
    }
    v
}

/// O que a janela digitou para uma gravação de teste.
pub(crate) struct Cfg<'a> {
    pub(crate) registro: Option<&'a str>,
    pub(crate) nome: &'a str,
    pub(crate) terreno: &'a str,
    pub(crate) rocha: Option<&'a str>,
    pub(crate) talude_rocha: &'a str,
    pub(crate) flecha: &'a str,
    pub(crate) linhas: Vec<Vec<String>>,
    pub(crate) selecao: &'a [Handle],
}

impl<'a> Cfg<'a> {
    /// Configuração padrão de cava nova pela pré-seleção: terreno «TN», sem rocha, flecha 0,05.
    pub(crate) fn nova(nome: &'a str, selecao: &'a [Handle]) -> Self {
        Self {
            registro: None,
            nome,
            terreno: "TN",
            rocha: None,
            talude_rocha: "",
            flecha: "0,05",
            linhas: vec![linha("S1", "patamar 1", "-5", "0")],
            selecao,
        }
    }
}

/// Pedido montado como a janela montaria (cava nova), pronto para `executar_pedido`.
pub(crate) fn pedido_com(h: &FakeHost, c: &Cfg<'_>) -> PedidoCava {
    let ctx = contexto_da_janela(h, c.registro.map(str::to_owned), c.selecao).unwrap();
    let pos = |n: &str| ctx.superficies.iter().position(|s| s == n).unwrap();
    let t = pos(c.terreno);
    let r = c.rocha.map_or(0, |n| pos(n) + 1);
    let vals = com_taludes(
        valores(c.nome, t, r, c.linhas.clone(), false),
        c.talude_rocha,
        c.flecha,
    );
    montar_pedido(&vals, &ctx, None, Vec::new()).unwrap()
}

/// Grava pela janela (com `TRS_CAVA_CONTORNOS`), como o usuário faria depois do OK.
pub(crate) fn grava_com(h: &mut FakeHost, c: Cfg<'_>) {
    let ctx = contexto_da_janela(&*h, c.registro.map(str::to_owned), c.selecao).unwrap();
    let pos = |n: &str| ctx.superficies.iter().position(|s| s == n).unwrap();
    let t = pos(c.terreno);
    let r = c.rocha.map_or(0, |n| pos(n) + 1);
    let vals = com_taludes(
        valores(c.nome, t, r, c.linhas, false),
        c.talude_rocha,
        c.flecha,
    );
    guardar(&PENDENTE_CONTORNOS, Ok((vals, ctx)));
    contornos(h);
}

/// Polilinha de um retângulo com um arco de semicírculo para fora no lado de 10 (T24).
pub(crate) fn retangulo_com_arco(h: &mut FakeHost) -> Handle {
    poli_com(
        h,
        &[(0.0, 0.0), (20.0, 0.0), (20.0, 10.0), (0.0, 10.0)],
        -5.0,
        &[(1, 1.0)],
    )
}

/// Handles ordenados, para comparar conjuntos sem depender da ordem de iteração do desenho.
pub(crate) fn ordenados(mut v: Vec<Handle>) -> Vec<Handle> {
    v.sort_by_key(|h| h.value());
    v
}

/// Handles das entidades de uma classe `CAVA_*` no desenho.
pub(crate) fn handles_da_classe(h: &FakeHost, classe: &str) -> Vec<Handle> {
    h.doc
        .entities()
        .map(|e| e.common().handle)
        .filter(|&hd| classe_de(h, hd).as_deref() == Some(classe))
        .collect()
}

// ───────────────────────────── I-1: migração do CAVA ─────────────────────────────

/// I-1a: com o `CAVA` antigo no desenho, criar uma cava NOVA não migra nada.
#[test]
fn i1a_cava_nova_nao_apaga_o_cava_antigo() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    let p = p2(&mut h);
    h.xrecords
        .insert("CAVA".to_owned(), texto_para_entradas(C1_ANTIGO).unwrap());
    let velha = marcar(&mut h, "CAVA_CONTORNO");
    h.importa_superficie = true;
    h.selecao = vec![p];
    grava_com(
        &mut h,
        Cfg {
            nome: "Nova",
            selecao: &[p],
            linhas: vec![linha("S1", "patamar 1", "-2", "0")],
            ..Cfg::nova("Nova", &[p])
        },
    );
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        !h.eventos.iter().any(|e| e == "delete_xrecord:CAVA"),
        "{:?}",
        h.eventos
    );
    assert!(h.xrecords.contains_key("CAVA"), "o CAVA antigo sumiu");
    assert!(existe(&h, velha), "a entidade da cava antiga sumiu");
    assert!(h.xrecords.contains_key("CAVA_01"));
}

/// I-1b: migrar o `CAVA` não apaga as entidades de uma cava `CAVA_01` já desenhada.
#[test]
fn i1b_migrar_o_cava_nao_apaga_cava_nova_existente() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let de_a = do_registro(&h, "CAVA_01");
    assert!(!de_a.is_empty());
    h.xrecords
        .insert("CAVA".to_owned(), texto_para_entradas(C1_ANTIGO).unwrap());
    let velha = marcar(&mut h, "CAVA_CONTORNO");
    h.eventos.clear();
    grava_pela_janela(
        &mut h,
        Some("CAVA"),
        "Migrada",
        vec![linha("1", "cava", "-5", "0")],
        &[],
    );
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        h.eventos.iter().any(|e| e == "delete_xrecord:CAVA"),
        "{:?}",
        h.eventos
    );
    assert!(!existe(&h, velha), "a entidade velha da migração ficou");
    assert!(!h.xrecords.contains_key("CAVA"));
    assert!(h.xrecords.contains_key("CAVA_02"));
    assert!(
        de_a.iter().all(|&hd| existe(&h, hd)),
        "a migração apagou entidades de CAVA_01"
    );
    assert_eq!(ordenados(do_registro(&h, "CAVA_01")), ordenados(de_a));
}

// ───────────────────────────── I-2: desenho do próprio plugin ─────────────────────────────

/// I-2a: entidade com carimbo `TRSUL_CIVIL` não entra na pré-seleção (em silêncio).
#[test]
fn i2a_pre_selecao_ignora_desenho_do_plugin() {
    let _t = trava();
    let mut h = FakeHost::default();
    let p = p1(&mut h);
    let carimbada = p2(&mut h);
    carimbar(&mut h, carimbada, "CAVA_CONTORNO", "CAVA_01");
    let pre = pre_selecao(&h, &[p, carimbada], None);
    assert_eq!(
        pre.len(),
        1,
        "{:?}",
        pre.iter().map(|x| x.handle).collect::<Vec<_>>()
    );
    assert_eq!(pre[0].handle, p);
    let ctx = contexto_da_janela(&h, None, &[p, carimbada]).unwrap();
    assert_eq!(ctx.linhas.len(), 1);
    assert_eq!(ctx.linhas[0][0], "S1");
    assert!(h.erros.is_empty());
}

/// I-2b: clicar um desenho do plugin recusa na execução, com a mensagem própria, e nada é gravado.
#[test]
fn i2b_clique_no_desenho_do_plugin_recusa_e_nada_grava() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    let carimbada = p1(&mut h);
    carimbar(&mut h, carimbada, "CAVA_CONTORNO", "CAVA_01");
    let ctx = contexto_da_janela(&h, None, &[]).unwrap();
    let pedido = montar_pedido(
        &valores("Cava 1", 0, 0, vec![linha("", "fundo", "-5", "0")], false),
        &ctx,
        None,
        Vec::new(),
    )
    .unwrap();
    let mut pega = PegaContornos::new(pedido, vec![0]);
    assert!(matches!(
        pega.on_object_pick(carimbada, [0.0, 0.0, 0.0]),
        CommandStep::Dispatch(_)
    ));
    h.eventos.clear();
    executar(&mut h);
    assert!(
        h.erros.iter().any(|e| e.contains(
            "o contorno do patamar «fundo» é um desenho gerado pelo TRSul; clique a polilinha original"
        )),
        "{:?}",
        h.erros
    );
    assert!(
        !h.eventos.iter().any(|e| e.starts_with("begin:")),
        "{:?}",
        h.eventos
    );
    assert!(h.xrecords.is_empty());
    assert!(!h.sujo);
}

/// I-2c (F8 do roteiro): P1 e o contorno desenhado pela cava selecionados juntos; a janela nasce só
/// com a linha de P1 e a gravação diz «1 patamar(es)».
#[test]
fn i2c_selecao_com_contorno_da_cava_nao_cria_linha_extra() {
    let _t = trava();
    let mut h = FakeHost::default();
    let p = cava_a_pela_pre_selecao(&mut h);
    let contorno = handles_da_classe(&h, "CAVA_CONTORNO");
    assert_eq!(contorno.len(), 1);
    let selecao = vec![p, contorno[0]];
    let ctx = contexto_da_janela(&h, Some("CAVA_01".to_owned()), &selecao).unwrap();
    assert_eq!(ctx.linhas.len(), 1, "{:?}", ctx.linhas);
    assert!(ctx.pre.is_empty());
    h.infos.clear();
    grava_com(
        &mut h,
        Cfg {
            registro: Some("CAVA_01"),
            selecao: &selecao,
            linhas: linha_gravada(),
            ..Cfg::nova("Cava 1", &[])
        },
    );
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        h.infos.iter().any(|i| i.contains("1 patamar(es)")),
        "{:?}",
        h.infos
    );
}

// ───────────────────────────── I-3: flecha da janela ─────────────────────────────

/// I-3: gravar duas vezes com a mesma janela (flecha diferente da gravada) dá o mesmo contorno e o
/// mesmo volume nas duas rodadas, e a flecha é a da janela.
#[test]
fn i3_duas_rodadas_com_a_mesma_janela_sao_iguais() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    let p = retangulo_com_arco(&mut h);
    h.importa_superficie = true;
    grava_com(&mut h, Cfg::nova("Cava 1", &[p]));
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let n1 = ler_cava(&h, "CAVA_01").unwrap().patamares[0].contorno.len();
    assert_eq!(n1, 15, "com a flecha 0,05 o arco tem 12 cordas");
    // 2ª e 3ª rodadas: a mesma janela, com flecha 0,2 (diferente da gravada, 0,05).
    let janela = |h: &mut FakeHost| {
        grava_com(
            h,
            Cfg {
                registro: Some("CAVA_01"),
                flecha: "0,2",
                linhas: linha_gravada(),
                ..Cfg::nova("Cava 1", &[])
            },
        );
        assert!(h.erros.is_empty(), "{:?}", h.erros);
    };
    janela(&mut h);
    let v2 = corte_total(&h);
    let n2 = ler_cava(&h, "CAVA_01").unwrap().patamares[0].contorno.len();
    janela(&mut h);
    let v3 = corte_total(&h);
    let n3 = ler_cava(&h, "CAVA_01").unwrap().patamares[0].contorno.len();
    assert_eq!(n2, n3, "a 3ª rodada mudou o contorno");
    assert!((v2 - v3).abs() < 1e-9, "volumes {v2} e {v3}");
    // A 2ª rodada usou a flecha da janela (0,2), não a gravada.
    let esperado = contorno_da_polilinha(&h.doc, p, 0.2, "patamar 1")
        .unwrap()
        .0
        .len();
    assert_eq!(n2, esperado, "a rodada não usou a flecha da janela");
}

// ───────────────────────────── Ângulo do leque pela janela ─────────────────────────────

/// Como `grava_com`, mas com o ângulo do leque digitado no grupo «Malha».
fn grava_com_angulo(h: &mut FakeHost, c: Cfg<'_>, angulo: &str) {
    let ctx = contexto_da_janela(&*h, c.registro.map(str::to_owned), c.selecao).unwrap();
    let pos = |n: &str| ctx.superficies.iter().position(|s| s == n).unwrap();
    let t = pos(c.terreno);
    let r = c.rocha.map_or(0, |n| pos(n) + 1);
    let mut vals = com_taludes(
        valores(c.nome, t, r, c.linhas, false),
        c.talude_rocha,
        c.flecha,
    );
    if let Some(DialogValue::Fields(m)) = vals.get_mut("malha") {
        m.insert(
            "angulo_leque".to_owned(),
            DialogValue::Text(angulo.to_owned()),
        );
    }
    guardar(&PENDENTE_CONTORNOS, Ok((vals, ctx)));
    contornos(h);
}

/// O ângulo digitado na janela vai ao texto e volta na leitura da cava gravada.
#[test]
fn angulo_do_leque_digitado_na_janela_vai_ao_registro() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    let p = retangulo_com_arco(&mut h);
    h.importa_superficie = true;
    grava_com_angulo(&mut h, Cfg::nova("Cava 1", &[p]), "1,5");
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let def = ler_cava(&h, "CAVA_01").unwrap();
    assert_eq!(def.parametros.angulo_leque.to_bits(), 1.5_f64.to_bits());
    // Reabrir a cava gravada mostra 1,5 no campo (e não o padrão 3).
    let ctx = contexto_da_janela(&h, Some("CAVA_01".to_owned()), &[]).unwrap();
    let pad = padroes(&ctx);
    let angulo = pad
        .campos
        .iter()
        .find(|(c, _)| *c == "angulo_leque")
        .map(|(_, v)| v.clone());
    assert_eq!(angulo.as_deref(), Some("1,5"));
}

/// A flecha digitada na janela (0,2, não o padrão 0,05) volta ao campo ao reabrir a cava gravada.
#[test]
fn flecha_digitada_na_janela_volta_na_reabertura() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    let p = retangulo_com_arco(&mut h);
    h.importa_superficie = true;
    grava_com(
        &mut h,
        Cfg {
            flecha: "0,2",
            ..Cfg::nova("Cava 1", &[p])
        },
    );
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let ctx = contexto_da_janela(&h, Some("CAVA_01".to_owned()), &[]).unwrap();
    let pad = padroes(&ctx);
    let flecha = pad
        .campos
        .iter()
        .find(|(c, _)| *c == "flecha")
        .map(|(_, v)| v.clone());
    assert_eq!(flecha.as_deref(), Some("0,2"));
}

/// Ângulo fora de (0, 45] graus é recusado pela janela, com o rótulo do campo na mensagem.
#[test]
fn angulo_do_leque_zero_na_janela_e_recusado_com_o_rotulo() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    let p = retangulo_com_arco(&mut h);
    h.importa_superficie = true;
    grava_com_angulo(&mut h, Cfg::nova("Cava 1", &[p]), "0");
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("Ângulo do leque nos cantos (°) fora de (0, 45]")),
        "{:?}",
        h.erros
    );
    assert!(h.xrecords.is_empty(), "a cava não devia ser gravada");
}

/// Definição gravada sem a chave (antes da B2) abre com 3 graus, e a janela mostra 3.
#[test]
fn definicao_sem_a_chave_do_angulo_abre_com_3_graus() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    let texto = "esquema = 2\nnome = Antiga\nfonte = desenho\nsuperficie.terreno = TN\n\
        talude.solo = 1\npatamar.1.nome = a\npatamar.1.cota = -5\n\
        patamar.1.vertice = 0; 0\npatamar.1.vertice = 0; 6\n\
        patamar.1.vertice = 4; 6\npatamar.1.vertice = 4; 0\n";
    h.xrecords
        .insert("CAVA_01".to_owned(), texto_para_entradas(texto).unwrap());
    let def = ler_cava(&h, "CAVA_01").unwrap();
    assert_eq!(def.parametros.angulo_leque.to_bits(), 3.0_f64.to_bits());
    let ctx = contexto_da_janela(&h, Some("CAVA_01".to_owned()), &[]).unwrap();
    let pad = padroes(&ctx);
    let angulo = pad
        .campos
        .iter()
        .find(|(c, _)| *c == "angulo_leque")
        .map(|(_, v)| v.clone());
    assert_eq!(angulo.as_deref(), Some("3"));
}

// ───────────────────────────── I-6: rocha de ponta a ponta ─────────────────────────────

/// Volume (corte total, em rocha e em solo) de uma cava com a rocha dada, calculado direto com as
/// mesmas TINs (origem do terreno para as duas), para comparar com o que o plugin grava.
pub(crate) fn calculo_direto(
    h: &FakeHost,
    quad_terreno: (f64, f64, f64, f64),
    quad_rocha: (f64, f64, f64, f64),
    z_rocha: f64,
) -> (f64, f64, f64) {
    let (pts_t, faces_t) = pontos_quadrado(quad_terreno, 0.0);
    let origem = Origem::do_retangulo(&Retangulo::de_pontos(pts_t.iter().map(|p| p.xy())).unwrap());
    let (terreno, _) = Tin::de_triangulos(origem, &pts_t, &faces_t).unwrap();
    let (pts_r, faces_r) = pontos_quadrado(quad_rocha, z_rocha);
    let (rocha, _) = Tin::de_triangulos(origem, &pts_r, &faces_r).unwrap();
    let def = ler_cava(h, "CAVA_01").unwrap();
    let res = calcular_cava_com_superficies(&def, terreno, Some(rocha), PASSO_CONFERENCIA_PADRAO)
        .map_err(|e| e.mensagem)
        .unwrap();
    let v = res.relatorio.volumes;
    (v.corte_total, v.corte_rocha, v.corte_solo)
}

/// I-6: terreno «TN» na cota 0 e rocha «RX» na cota −2 (mesmo quadrado), C1 com talude de rocha 0,25.
/// O texto leva `superficie.rocha`, o volume difere do caso sem rocha e bate com o cálculo direto.
#[test]
fn i6_rocha_de_ponta_a_ponta() {
    let _t = trava();
    let quadrado = (-50.0, -50.0, 150.0, 150.0);
    let mut com = FakeHost::default();
    terreno(&mut com);
    tin_quadrado(&mut com, "RX", quadrado, -2.0);
    let p = p1(&mut com);
    com.importa_superficie = true;
    let sel = [p];
    let c = Cfg {
        rocha: Some("RX"),
        talude_rocha: "0,25",
        selecao: &sel,
        ..Cfg::nova("Cava 1", &sel)
    };
    let pedido = pedido_com(&com, &c);
    let vol = executar_pedido(&mut com, pedido).unwrap();
    assert!(com.erros.is_empty(), "{:?}", com.erros);
    assert!(
        texto_do_registro(&com, "CAVA_01").contains("superficie.rocha = RX"),
        "{}",
        texto_do_registro(&com, "CAVA_01")
    );
    let (total, rocha, solo) = calculo_direto(&com, quadrado, quadrado, -2.0);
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
    // Sem rocha, a mesma cava dá outro volume total.
    let mut sem = FakeHost::default();
    terreno(&mut sem);
    let p_sem = p1(&mut sem);
    sem.importa_superficie = true;
    let pedido_sem = pedido_com(&sem, &Cfg::nova("Cava 1", &[p_sem]));
    let vol_sem = executar_pedido(&mut sem, pedido_sem).unwrap();
    assert!(
        (vol.corte_total - vol_sem.corte_total).abs() > 1e-3,
        "a rocha não mudou o volume: {} e {}",
        vol.corte_total,
        vol_sem.corte_total
    );
}

/// I-6 (mata R35): a rocha usa a MESMA origem do terreno, mesmo quando o quadrado da rocha daria outra.
#[test]
fn i6c_rocha_usa_a_origem_do_terreno() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    tin_quadrado(&mut h, "RX", (-40.0, -40.0, 160.0, 160.0), -2.0);
    let p = p1(&mut h);
    let pedido = pedido_com(
        &h,
        &Cfg {
            rocha: Some("RX"),
            talude_rocha: "0,25",
            selecao: &[p],
            ..Cfg::nova("Cava 1", &[p])
        },
    );
    let (terreno_tin, rocha_tin) = tins_do_pedido(&h.doc, &pedido).unwrap();
    let rocha_tin = rocha_tin.unwrap();
    let origem_t = terreno_tin
        .origem()
        .para_global(Ponto3::novo(0.0, 0.0, 0.0));
    let origem_r = rocha_tin.origem().para_global(Ponto3::novo(0.0, 0.0, 0.0));
    assert!(
        (origem_t.x - origem_r.x).abs() < 1e-9 && (origem_t.y - origem_r.y).abs() < 1e-9,
        "a rocha tem outra origem: {origem_r:?} e terreno {origem_t:?}"
    );
}

/// I-6 (só regressão numérica): a rocha tem pontos de OUTRO quadrado e o volume tem de bater com o
/// cálculo direto. Este teste NÃO mata o mutante da origem própria da rocha (o R35 passa aqui); esse
/// mutante morre no `i6c`, que confere a origem das TINs.
#[test]
fn i6b_rocha_com_outra_origem_usa_a_do_terreno() {
    let _t = trava();
    let quadrado = (-50.0, -50.0, 150.0, 150.0);
    let deslocado = (-40.0, -40.0, 160.0, 160.0);
    let mut h = FakeHost::default();
    terreno(&mut h);
    tin_quadrado(&mut h, "RX", deslocado, -2.0);
    let p = p1(&mut h);
    h.importa_superficie = true;
    let pedido = pedido_com(
        &h,
        &Cfg {
            rocha: Some("RX"),
            talude_rocha: "0,25",
            selecao: &[p],
            ..Cfg::nova("Cava 1", &[p])
        },
    );
    let vol = executar_pedido(&mut h, pedido).unwrap();
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let (total, rocha, _) = calculo_direto(&h, quadrado, deslocado, -2.0);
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
}

// ───────────────────────────── M-1, M-2, M-8: nomes ─────────────────────────────

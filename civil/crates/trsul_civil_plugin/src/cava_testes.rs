//! Testes de `TRS_CAVA` (D2) com `FakeHost`: janela, cliques, gravação no grupo de desfazer,
//! vínculos com as polilinhas, migração do `CAVA` antigo e validação. Os `static` de pendência são
//! compartilhados entre os testes do plugin, então cada teste trava `TRAVA_PENDENTES`.

use std::collections::HashMap;
use std::sync::MutexGuard;

use ocs_plugin_api::dialog::{DialogControl, DialogValue};
use ocs_plugin_api::host::document::classes::civil::create::add_tin_surface_from_triangles;
use ocs_plugin_api::host::document::entities::{Line, LwPolyline, Polyline3D};
use ocs_plugin_api::host::document::types::{Vector2, Vector3};
use ocs_plugin_api::host::{
    CommandOutcome, CommandStep, EntityType, Handle, HostApi, InteractiveCommand, XDataValue,
};

use crate::cava_contorno::{
    FonteLinha, LinhaCava, PedidoCava, PegaContornos, contorno_da_polilinha,
};
use crate::cava_desenho::{executar_pedido, superficies_com_nome};
use crate::cava_janela::{
    PENDENTE_CONTORNOS, TRAVA_PENDENTES, contexto_da_janela, contornos, definicao_da_janela,
    despachar, executar, linhas_iniciais, pre_selecao,
};
use crate::cava_validacao::montar_pedido;
use crate::importar_landxml::guardar;
use crate::projeto_dwg::{entradas_para_texto, texto_para_entradas};
use crate::teste_host::FakeHost;

/// Mensagem do erro de um resultado (sem exigir `Debug` do `Ok`).
pub(crate) fn erro_de<T>(r: Result<T, String>) -> String {
    match r {
        Err(e) => e,
        Ok(_) => panic!("devia falhar"),
    }
}

/// Aviso da base quando a superfície não é aceita.
pub(crate) const AVISO_RECUSA: &str = "a base recusou a superfície da cava; desenhadas as faces 3D";

/// Texto de C1 no esquema 1 (o XRecord `CAVA` antigo), o mesmo do teste que saiu.
pub(crate) const C1_ANTIGO: &str = "\
terreno.cota = 0,0
talude.solo = 1,0
passo = 2,0
flecha = 0,05

patamar.1.nome = cava
patamar.1.cota = -5,0
patamar.1.vertice = 0,0; 0,0
patamar.1.vertice = 0,0; 20,0
patamar.1.vertice = 10,0; 20,0
patamar.1.vertice = 10,0; 0,0
";

/// Trava dos `static` de pendência (um teste por vez).
pub(crate) fn trava() -> MutexGuard<'static, ()> {
    TRAVA_PENDENTES.lock().unwrap_or_else(|e| e.into_inner())
}

/// Terreno nativo «TN»: quadrado (−50,−50)-(150,150), plano em z = 0.
pub(crate) fn terreno(h: &mut FakeHost) {
    tin(h, "TN");
}

/// Superfície TIN plana com o nome dado, no mesmo quadrado do terreno.
pub(crate) fn tin(h: &mut FakeHost, nome: &str) {
    let vertices = [
        Vector3::new(-50.0, -50.0, 0.0),
        Vector3::new(150.0, -50.0, 0.0),
        Vector3::new(150.0, 150.0, 0.0),
        Vector3::new(-50.0, 150.0, 0.0),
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

/// Polilinha fechada com os pontos, elevação e bulges (índice, valor) dados.
pub(crate) fn poli_com(
    h: &mut FakeHost,
    pontos: &[(f64, f64)],
    elevacao: f64,
    bulges: &[(usize, f64)],
) -> Handle {
    let mut p = LwPolyline::from_points(pontos.iter().map(|&(x, y)| Vector2::new(x, y)).collect());
    p.is_closed = true;
    p.elevation = elevacao;
    for &(i, b) in bulges {
        if let Some(v) = p.vertices.get_mut(i) {
            v.bulge = b;
        }
    }
    h.add_entity(EntityType::LwPolyline(p))
}

/// P1 da D2: retângulo (0,0)-(20,10) com elevação −5.
pub(crate) fn p1(h: &mut FakeHost) -> Handle {
    poli_com(
        h,
        &[(0.0, 0.0), (20.0, 0.0), (20.0, 10.0), (0.0, 10.0)],
        -5.0,
        &[],
    )
}

/// P2: retângulo (40,40)-(46,44) com elevação −2.
pub(crate) fn p2(h: &mut FakeHost) -> Handle {
    poli_com(
        h,
        &[(40.0, 40.0), (46.0, 40.0), (46.0, 44.0), (40.0, 44.0)],
        -2.0,
        &[],
    )
}

/// Uma linha da tabela da janela, com as 5 colunas.
pub(crate) fn linha(refe: &str, nome: &str, cota: &str, regularizacao: &str) -> Vec<String> {
    vec![
        refe.to_owned(),
        nome.to_owned(),
        cota.to_owned(),
        regularizacao.to_owned(),
        "x".to_owned(),
    ]
}

/// Resposta da janela: grupos aninhados, a tabela no nível de cima e a caixa de refazer.
pub(crate) fn valores(
    nome: &str,
    terreno: usize,
    rocha: usize,
    linhas: Vec<Vec<String>>,
    refazer: bool,
) -> HashMap<String, DialogValue> {
    let ident = HashMap::from([
        ("nome".to_owned(), DialogValue::Text(nome.to_owned())),
        (
            "terreno".to_owned(),
            DialogValue::Choice {
                index: terreno,
                text: String::new(),
            },
        ),
        (
            "rocha".to_owned(),
            DialogValue::Choice {
                index: rocha,
                text: String::new(),
            },
        ),
    ]);
    let taludes: HashMap<String, DialogValue> = [
        ("talude.solo", "1"),
        ("talude.rocha", ""),
        ("talude.aterro", "1,5"),
        ("berma.solo.altura", "0"),
        ("berma.solo.largura", "0"),
        ("berma.rocha.altura", "0"),
        ("berma.rocha.largura", "0"),
        ("largura_transicao", "0"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), DialogValue::Text(v.to_owned())))
    .collect();
    let malha: HashMap<String, DialogValue> =
        [("passo", "2"), ("flecha", "0,05"), ("faixa_busca", "200")]
            .into_iter()
            .map(|(k, v)| (k.to_owned(), DialogValue::Text(v.to_owned())))
            .collect();
    HashMap::from([
        ("ident".to_owned(), DialogValue::Fields(ident)),
        ("taludes".to_owned(), DialogValue::Fields(taludes)),
        ("malha".to_owned(), DialogValue::Fields(malha)),
        ("patamares".to_owned(), DialogValue::Table(linhas)),
        ("refazer".to_owned(), DialogValue::Bool(refazer)),
    ])
}

/// Um passo completo da janela: monta o contexto, guarda a resposta e manda `TRS_CAVA_CONTORNOS`.
pub(crate) fn grava_pela_janela(
    h: &mut FakeHost,
    registro: Option<&str>,
    nome: &str,
    linhas: Vec<Vec<String>>,
    selecao: &[Handle],
) {
    let ctx = contexto_da_janela(&*h, registro.map(str::to_owned), selecao).unwrap();
    guardar(
        &PENDENTE_CONTORNOS,
        Ok((valores(nome, 0, 0, linhas, false), ctx)),
    );
    contornos(h);
}

/// Número de entidades cujo carimbo `TRSUL_CIVIL` começa com a classe dada.
pub(crate) fn contar(h: &FakeHost, classe: &str) -> usize {
    h.doc
        .entities()
        .filter(|e| {
            h.read_record(e.common().handle, "TRSUL_CIVIL")
                .and_then(|r| r.values.first())
                .is_some_and(|v| matches!(v, XDataValue::String(s) if s == classe))
        })
        .count()
}

/// Registro (terceiro valor do carimbo) da entidade, se houver.
pub(crate) fn registro_da(h: &FakeHost, handle: Handle) -> Option<String> {
    h.read_record(handle, "TRSUL_CIVIL")
        .and_then(|r| r.values.get(2))
        .and_then(|v| match v {
            XDataValue::String(s) => Some(s.clone()),
            _ => None,
        })
}

/// Handles das entidades de classe `CAVA_*` marcadas com o registro dado.
pub(crate) fn do_registro(h: &FakeHost, registro: &str) -> Vec<Handle> {
    h.doc
        .entities()
        .map(|e| e.common().handle)
        .filter(|&hd| registro_da(h, hd).as_deref() == Some(registro))
        .collect()
}

pub(crate) fn existe(h: &FakeHost, handle: Handle) -> bool {
    h.doc.entities().any(|e| e.common().handle == handle)
}

/// Texto do XRecord `nome` do desenho.
pub(crate) fn texto_do_registro(h: &FakeHost, nome: &str) -> String {
    entradas_para_texto(h.xrecords.get(nome).unwrap()).unwrap()
}

/// Valor de «corte total» na mensagem final, em metros cúbicos.
pub(crate) fn corte_total(h: &FakeHost) -> f64 {
    let info = h
        .infos
        .iter()
        .rev()
        .find(|i| i.contains("corte total "))
        .unwrap_or_else(|| panic!("sem mensagem de corte: {:?}", h.infos));
    let trecho = info
        .split("corte total ")
        .nth(1)
        .unwrap()
        .split(" m³")
        .next()
        .unwrap();
    trecho
        .replace('.', "")
        .replace(',', ".")
        .parse::<f64>()
        .unwrap()
}

/// Linhas da janela para um registro gravado: patamar 1 pelo contorno gravado.
pub(crate) fn linha_gravada() -> Vec<Vec<String>> {
    vec![linha("1", "patamar 1", "-5", "0")]
}

/// Primeira cava pela pré-seleção de P1, com a escavação aceita pelo `LANDXMLIMPORT` do fake.
pub(crate) fn cava_a_pela_pre_selecao(h: &mut FakeHost) -> Handle {
    terreno(h);
    let p = p1(h);
    h.selecao = vec![p];
    h.importa_superficie = true;
    grava_pela_janela(
        h,
        None,
        "Cava 1",
        vec![linha("S1", "patamar 1", "-5", "0")],
        &[p],
    );
    p
}

#[test]
pub(crate) fn t01_janela_nova() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    despachar(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(h.janelas, 1);
    let ctx = contexto_da_janela(&h, None, &[]).unwrap();
    assert_eq!(ctx.nome_sugerido, "Cava 1");
    let def = definicao_da_janela(&ctx);
    assert_eq!(def.width, Some(1280.0));
    assert!(def.rows.iter().any(|r| {
        r.controls
            .iter()
            .any(|c| matches!(c, DialogControl::Table { id, .. } if id == "patamares"))
    }));
    let linhas = linhas_iniciais(&h.doc, None, &[]);
    assert_eq!(
        linhas,
        vec![vec![
            String::new(),
            "fundo".to_owned(),
            String::new(),
            "0".to_owned(),
            "a escolher".to_owned()
        ]]
    );
}

#[test]
pub(crate) fn t02_janela_de_cava_existente() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    let p = p1(&mut h);
    let texto = format!(
        "esquema = 2\nnome = CAVA A\nfonte = desenho\nsuperficie.terreno = TN\ntalude.solo = 1\n\
         passo = 2\nflecha = 0,05\n\
         patamar.1.nome = patamar 1\npatamar.1.cota = -5\npatamar.1.polilinha = {:X}\n\
         patamar.1.vertice = 0; 0\npatamar.1.vertice = 0; 20\npatamar.1.vertice = 10; 20\n\
         patamar.1.vertice = 10; 0\n\
         patamar.2.nome = patamar 2\npatamar.2.cota = -2\npatamar.2.polilinha = FFFF\n\
         patamar.2.vertice = 0; 0\npatamar.2.vertice = 0; 6\npatamar.2.vertice = 4; 6\n\
         patamar.2.vertice = 4; 0\n",
        p.value()
    );
    h.xrecords
        .insert("CAVA_01".to_owned(), texto_para_entradas(&texto).unwrap());
    let ctx = contexto_da_janela(&h, Some("CAVA_01".to_owned()), &[]).unwrap();
    assert_eq!(ctx.linhas.len(), 2, "{:?}", ctx.linhas);
    assert_eq!(ctx.linhas[0][0], "1");
    assert_eq!(ctx.linhas[0][4], "definido (4 vértices)");
    assert_eq!(ctx.linhas[1][0], "2");
    assert_eq!(ctx.linhas[1][4], "polilinha apagada (usando cópia)");
    assert!(h.xrecords.contains_key("CAVA_01"));
}

#[test]
pub(crate) fn t03_pre_selecao() {
    let mut h = FakeHost::default();
    let a = p1(&mut h);
    let reta = h.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(0.0, 60.0, 0.0),
        Vector3::new(10.0, 60.0, 0.0),
    )));
    let b = p2(&mut h);
    let pre = pre_selecao(&h, &[a, reta, b], None);
    assert_eq!(pre.len(), 2);
    assert!((pre[0].cota + 5.0).abs() < 1e-9);
    assert!((pre[1].cota + 2.0).abs() < 1e-9);
    let linhas = linhas_iniciais(&h.doc, None, &pre);
    assert_eq!(linhas[0][0], "S1");
    assert_eq!(linhas[0][1], "patamar 1");
    assert_eq!(linhas[0][2], "-5");
    assert_eq!(linhas[1][0], "S2");
    assert_eq!(linhas[1][1], "patamar 2");
    assert_eq!(linhas[1][2], "-2");
    assert_eq!(linhas[0][4], "definido (4 vértices)");
}

#[test]
pub(crate) fn t04_c1_pela_pre_selecao() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let corte = corte_total(&h);
    // medido com o leque de 3° (16/12/2026); antes, leque pela flecha 0,05: 1879,41 (faixa 1879,405..1879,415)
    assert!(
        (1880.835..=1880.845).contains(&corte),
        "volume medido fora da faixa: {corte}"
    );
    assert!(
        !h.infos.iter().any(|i| i.starts_with("aviso:")),
        "{:?}",
        h.infos
    );
    assert!(h.xrecords.contains_key("CAVA_01"));
    assert_eq!(contar(&h, "CAVA_CONTORNO"), 1);
    assert!(contar(&h, "CAVA_RAIO") > 0);
    assert_eq!(contar(&h, "CAVA_ENCONTRO"), 1);
    assert_eq!(contar(&h, "CAVA_MALHA"), 0);
    assert_eq!(superficies_com_nome(&h.doc, "Cava 1 - escavação").len(), 1);
    assert!(
        h.infos
            .iter()
            .any(|i| i.contains("superfície «Cava 1 - escavação» criada")),
        "{:?}",
        h.infos
    );
}

#[test]
pub(crate) fn t05_superficie_recusada() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    let p = p1(&mut h);
    h.selecao = vec![p];
    grava_pela_janela(
        &mut h,
        None,
        "Cava 1",
        vec![linha("S1", "patamar 1", "-5", "0")],
        &[p],
    );
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        h.infos.iter().any(|i| i.contains(AVISO_RECUSA)),
        "{:?}",
        h.infos
    );
    assert!(contar(&h, "CAVA_MALHA") > 0);
    assert_eq!(superficies_com_nome(&h.doc, "Cava 1 - escavação").len(), 0);
    assert!(h.xrecords.contains_key("CAVA_01"));
}

#[test]
pub(crate) fn t06_recusada_por_erro_da_base() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    let p = p1(&mut h);
    h.selecao = vec![p];
    h.importa_superficie = true;
    h.resposta_comando = Some(Ok(CommandOutcome {
        status: "completed".to_owned(),
        error: Some("erro simulado da base".to_owned()),
        ..CommandOutcome::default()
    }));
    grava_pela_janela(
        &mut h,
        None,
        "Cava 1",
        vec![linha("S1", "patamar 1", "-5", "0")],
        &[p],
    );
    assert!(
        h.infos.iter().any(|i| i.contains(&format!(
            "{AVISO_RECUSA} (erro da base: erro simulado da base)"
        ))),
        "{:?}",
        h.infos
    );
    assert_eq!(superficies_com_nome(&h.doc, "Cava 1 - escavação").len(), 0);
    assert!(contar(&h, "CAVA_MALHA") > 0);
}

#[test]
pub(crate) fn t07_fluxo_de_cliques() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    let a = p1(&mut h);
    let b = p2(&mut h);
    h.importa_superficie = true;
    let linhas = vec![linha("", "fundo", "-5", "0"), linha("", "topo", "-2", "0")];
    let ctx = contexto_da_janela(&h, None, &[]).unwrap();
    let pedido = montar_pedido(
        &valores("Cava 1", 0, 0, linhas, false),
        &ctx,
        None,
        Vec::new(),
    )
    .unwrap();
    let mut pega = PegaContornos::new(pedido, vec![0, 1]);
    assert!(pega.prompt().contains("[1 de 2]"), "{}", pega.prompt());
    assert!(pega.prompt().contains("(cota -5,000)"), "{}", pega.prompt());
    assert!(pega.needs_object_pick());
    assert!(matches!(
        pega.on_point([0.0, 0.0, 0.0]),
        CommandStep::NeedPoint
    ));
    assert!(matches!(pega.on_enter(), CommandStep::NeedPoint));
    assert!(matches!(
        pega.on_object_pick(a, [0.0, 0.0, 0.0]),
        CommandStep::NeedPoint
    ));
    assert!(pega.prompt().contains("[2 de 2]"), "{}", pega.prompt());
    assert!(matches!(
        pega.on_object_pick(b, [0.0, 0.0, 0.0]),
        CommandStep::Dispatch(ref c) if c == "TRS_CAVA_EXECUTAR"
    ));
    h.eventos.clear();
    executar(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let texto = texto_do_registro(&h, "CAVA_01");
    assert!(
        texto.contains(&format!("patamar.1.polilinha = {:X}", a.value())),
        "{texto}"
    );
    assert!(
        texto.contains(&format!("patamar.2.polilinha = {:X}", b.value())),
        "{texto}"
    );
    assert_eq!(contar(&h, "CAVA_CONTORNO"), 2);
}

#[test]
pub(crate) fn t08_caixa_refazer_pede_todos_os_cliques() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    h.janelas = 0;
    h.eventos.clear();
    let ctx = contexto_da_janela(&h, Some("CAVA_01".to_owned()), &[]).unwrap();
    let vals = valores("Cava 1", 0, 0, linha_gravada(), true);
    guardar(&PENDENTE_CONTORNOS, Ok((vals, ctx)));
    contornos(&mut h);
    assert_eq!(
        h.janelas, 1,
        "a caixa refazer devia abrir a coleta de cliques"
    );
    assert!(
        !h.eventos.iter().any(|e| e.starts_with("begin:")),
        "{:?}",
        h.eventos
    );
}

#[test]
pub(crate) fn t09_erros_da_polilinha() {
    let mut h = FakeHost::default();
    let reta = h.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(10.0, 0.0, 0.0),
    )));
    let aberta = {
        let mut p = LwPolyline::from_points(vec![
            Vector2::new(0.0, 0.0),
            Vector2::new(10.0, 0.0),
            Vector2::new(10.0, 10.0),
        ]);
        p.is_closed = false;
        h.add_entity(EntityType::LwPolyline(p))
    };
    let mut tres_d = Polyline3D::from_points(vec![
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(10.0, 0.0, 0.0),
        Vector3::new(10.0, 10.0, 5.0),
    ]);
    tres_d.flags.closed = true;
    let poli3d = h.add_entity(EntityType::Polyline3D(tres_d));
    let ausente = Handle::new(0xDEAD);
    let flecha = 0.05;
    let erro_reta = erro_de(contorno_da_polilinha(&h.doc, reta, flecha, "patamar 1"));
    assert!(
        erro_reta.contains("«patamar 1»") && erro_reta.contains("é uma Line"),
        "{erro_reta}"
    );
    let erro_aberta = erro_de(contorno_da_polilinha(&h.doc, aberta, flecha, "patamar 1"));
    assert!(
        erro_aberta.contains("é uma polilinha aberta; feche a polilinha"),
        "{erro_aberta}"
    );
    let erro_3d = erro_de(contorno_da_polilinha(&h.doc, poli3d, flecha, "patamar 1"));
    assert!(
        erro_3d.contains("é uma Polyline3D; use polilinha fechada"),
        "{erro_3d}"
    );
    let erro_sumiu = erro_de(contorno_da_polilinha(&h.doc, ausente, flecha, "patamar 1"));
    assert!(
        erro_sumiu.contains("não existe mais no desenho"),
        "{erro_sumiu}"
    );
}

#[test]
pub(crate) fn t10_mesma_polilinha_em_dois_patamares() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    let p = p1(&mut h);
    let pedido = PedidoCava {
        registro: None,
        nome_antigo: None,
        antigo: None,
        avisos: Vec::new(),
        nome: "Dupla".to_owned(),
        terreno: "TN".to_owned(),
        rocha: None,
        chaves: Vec::new(),
        flecha: 0.05,
        linhas: vec![
            LinhaCava {
                nome: "a".to_owned(),
                cota: -5.0,
                regularizacao: 0.0,
                fonte: FonteLinha::Pre(p),
                clicado: None,
            },
            LinhaCava {
                nome: "b".to_owned(),
                cota: -5.0,
                regularizacao: 0.0,
                fonte: FonteLinha::Pre(p),
                clicado: None,
            },
        ],
    };
    executar_pedido(&mut h, pedido);
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("a mesma polilinha foi usada nos patamares «a» e «b»")),
        "{:?}",
        h.erros
    );
    assert!(!h.eventos.iter().any(|e| e.starts_with("begin:")));
    assert!(h.xrecords.is_empty());
}

#[test]
pub(crate) fn t11_vinculo_relido() {
    let _t = trava();
    let mut h = FakeHost::default();
    let p = cava_a_pela_pre_selecao(&mut h);
    if let Some(EntityType::LwPolyline(pl)) = h.doc.get_entity_mut(p) {
        if let Some(v) = pl.vertices.get_mut(2) {
            v.location = Vector2::new(20.0, 12.0);
        }
        if let Some(v) = pl.vertices.get_mut(3) {
            v.location = Vector2::new(0.0, 12.0);
        }
    }
    grava_pela_janela(&mut h, Some("CAVA_01"), "Cava 1", linha_gravada(), &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let corte = corte_total(&h);
    assert!(
        (2129.0..=2130.9).contains(&corte),
        "volume medido fora da faixa: {corte}"
    );
    assert!(
        texto_do_registro(&h, "CAVA_01").contains("patamar.1.vertice = 12; 20"),
        "{}",
        texto_do_registro(&h, "CAVA_01")
    );
}

#[test]
pub(crate) fn t12_polilinha_apagada() {
    let _t = trava();
    let mut h = FakeHost::default();
    let p = cava_a_pela_pre_selecao(&mut h);
    h.doc.remove_entity(p);
    grava_pela_janela(&mut h, Some("CAVA_01"), "Cava 1", linha_gravada(), &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        h.infos.iter().any(|i| i.contains(
            "polilinha do patamar «patamar 1» não existe mais; usando o último contorno gravado"
        )),
        "{:?}",
        h.infos
    );
    let corte = corte_total(&h);
    // medido com o leque de 3° (16/12/2026); antes, leque pela flecha 0,05: 1879,41 (faixa 1879,405..1879,415)
    assert!(
        (1880.835..=1880.845).contains(&corte),
        "volume medido fora da faixa: {corte}"
    );
}

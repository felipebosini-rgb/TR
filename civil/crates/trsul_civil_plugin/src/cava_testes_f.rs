//! Testes de `TRS_CAVASECAO` da revisão D3 (r2) que não couberam em `cava_testes_e` (800 linhas):
//! o Enter despacha a execução (S3), o vínculo que muda regrava a seção (S6), o Enter sem mudança não
//! regrava (S7), só as seções antigas somem (S9), o erro de corte cita o corte (S30), a geometria com
//! corte assimétrico (M-5), a cava de 1 m com célula de altura mínima (M-5) e a seção com rocha (I-3).

use ocs_plugin_api::host::{CommandStep, EntityType, Handle};

use crate::cava::{CAMADA_CAVA, CAMADA_CAVA_SECOES};
use crate::cava_desenho::executar_pedido;
use crate::cava_secao::{self, COMANDO_SECAO_EXECUTAR};
use crate::cava_testes::*;
use crate::cava_testes_c::{Cfg, pedido_com, tin_quadrado};
use crate::cava_testes_e::{
    enter_sem_selecao, pontos_da_classe, reta, selecionar_e_executar, textos,
};
use crate::teste_host::{FakeHost, marcar};

/// Altura do texto (campo `height`) de uma entidade; NaN se não for texto.
fn altura_do_texto(h: &FakeHost, handle: Handle) -> f64 {
    match h.doc.get_entity(handle) {
        Some(EntityType::Text(t)) => t.height,
        _ => f64::NAN,
    }
}

#[test]
fn s03_enter_despacha_a_execucao_e_guarda_o_pendente() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let l = reta(&mut h, (-10.0, 5.0), (30.0, 5.0));
    cava_secao::despachar(&mut h);
    match h.janela_aberta.as_mut() {
        Some(janela) => {
            let _ = janela.on_selection_complete(vec![l]);
            let passo = janela.on_enter();
            assert!(
                matches!(&passo, CommandStep::Dispatch(c) if c == COMANDO_SECAO_EXECUTAR),
                "{passo:?}"
            );
        }
        None => panic!("sem janela de seleção"),
    }
    // O pendente guardado no Enter é o que a execução usa.
    cava_secao::executar(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        h.infos.iter().any(|i| i
            == "TRS_CAVASECAO: cava «Cava 1»: 1 corte(s) desenhado(s) na camada TRS-CAVA-SECOES"),
        "{:?}",
        h.infos
    );
}

#[test]
fn s06b_vinculo_mudou_regrava_o_xrecord_da_secao() {
    let _t = trava();
    let mut h = FakeHost::default();
    let p = cava_a_pela_pre_selecao(&mut h);
    let l = reta(&mut h, (-10.0, 5.0), (30.0, 5.0));
    selecionar_e_executar(&mut h, &[l]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    // Move o vértice (20, 10) da polilinha viva: o vínculo muda, os cortes não.
    if let Some(EntityType::LwPolyline(pl)) = h.doc.get_entity_mut(p)
        && let Some(v) = pl.vertices.get_mut(2)
    {
        v.location.x = 25.0;
    }
    h.eventos.clear();
    enter_sem_selecao(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        h.eventos
            .iter()
            .any(|e| e.starts_with("update_xrecord:CAVA_01")),
        "o vínculo mudou e o XRecord da seção não foi regravado: {:?}",
        h.eventos
    );
    assert!(texto_do_registro(&h, "CAVA_01").contains("patamar.1.vertice = 10; 25"));
}

#[test]
fn s07_enter_sem_mudanca_nao_regrava_o_xrecord() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let l = reta(&mut h, (-10.0, 5.0), (30.0, 5.0));
    selecionar_e_executar(&mut h, &[l]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    h.eventos.clear();
    enter_sem_selecao(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        !h.eventos.iter().any(|e| e.starts_with("update_xrecord")),
        "regravou sem mudança nos cortes nem no vínculo: {:?}",
        h.eventos
    );
}

#[test]
fn s09_apagar_as_antigas_so_mexe_nas_classes_de_secao() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let secao_antiga = marcar(&mut h, "CAVA_SECAO_TERRENO");
    let contorno_antigo = marcar(&mut h, "CAVA_CONTORNO");
    let raio_antigo = marcar(&mut h, "CAVA_RAIO");
    let l = reta(&mut h, (-10.0, 5.0), (30.0, 5.0));
    selecionar_e_executar(&mut h, &[l]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        !existe(&h, secao_antiga),
        "a seção de carimbo antigo sobreviveu"
    );
    assert!(
        existe(&h, contorno_antigo),
        "apagou CAVA_CONTORNO de 2 valores: essa classe é da migração do TRS_CAVA"
    );
    assert!(existe(&h, raio_antigo), "apagou CAVA_RAIO de 2 valores");
}

#[test]
fn s30_erro_de_corte_cita_o_corte_e_nada_muda() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    let a = reta(&mut h, (-10.0, 5.0), (30.0, 5.0));
    // Corte B com coordenada não finita: a seleção o aceita (a comparação de comprimento é falsa) e
    // o cálculo do corte recusa com o nome dele.
    let b = reta(&mut h, (f64::NAN, 5.0), (30.0, 5.0));
    let xr_antes = texto_do_registro(&h, "CAVA_01");
    let entidades = h.doc.entities().count();
    selecionar_e_executar(&mut h, &[a, b]);
    assert!(
        h.erros
            .last()
            .is_some_and(|e| e.starts_with("TRS_CAVASECAO: corte «B»: ")),
        "{:?}",
        h.erros
    );
    assert_eq!(texto_do_registro(&h, "CAVA_01"), xr_antes);
    assert_eq!(h.doc.entities().count(), entidades);
}

#[test]
fn s3b_corte_assimetrico_perfil_titulo_e_marca_nas_posicoes_certas() {
    let _t = trava();
    let mut h = FakeHost::default();
    cava_a_pela_pre_selecao(&mut h);
    // Linha de (−10, 5) a (60, 5): corte assimétrico. A caixa da escavação é E −5…25, N −5…15, então
    // a 1ª célula começa em (45, −5) e a altura é 13 (z de −5 a 0).
    let l = reta(&mut h, (-10.0, 5.0), (60.0, 5.0));
    selecionar_e_executar(&mut h, &[l]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let (ox, oy) = (45.0, -5.0);
    let escav = pontos_da_classe(&h, "CAVA_SECAO_ESCAVACAO");
    assert_eq!(escav.len(), 1, "{escav:?}");
    // O perfil vai de x = ox+5+5 a x = ox+5+35 (não espelhado) e o fundo fica em y = oy+4.
    let xs: Vec<f64> = escav[0].iter().map(|p| p.0).collect();
    let minx = xs.iter().copied().fold(f64::INFINITY, f64::min);
    let maxx = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    assert!(
        (minx - (ox + 5.0 + 5.0)).abs() <= 1e-6,
        "x mínimo do perfil: {minx}"
    );
    assert!(
        (maxx - (ox + 5.0 + 35.0)).abs() <= 1e-6,
        "x máximo do perfil: {maxx}"
    );
    // Fundo (z −5) em y = oy+4 e topo dos taludes (z 0) em y = oy+9: os dois extremos de y.
    let ys: Vec<f64> = escav[0].iter().map(|p| p.1).collect();
    let miny = ys.iter().copied().fold(f64::INFINITY, f64::min);
    let maxy = ys.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    assert!((miny - (oy + 4.0)).abs() <= 1e-6, "fundo em y = {miny}");
    assert!((maxy - (oy + 9.0)).abs() <= 1e-6, "topo em y = {maxy}");
    // Título em (ox+2, oy+altura+1,5) = (47; 9,5), altura 1,0.
    let titulo = textos(
        &h,
        "Corte A – cava «Cava 1» – área de corte 125,00 m²",
        CAMADA_CAVA_SECOES,
    );
    assert_eq!(titulo.len(), 1, "{titulo:?}");
    let (th, tp) = titulo[0];
    assert!(
        (tp[0] - (ox + 2.0)).abs() <= 1e-6 && (tp[1] - 9.5).abs() <= 1e-6,
        "título em {tp:?}"
    );
    assert!((altura_do_texto(&h, th) - 1.0).abs() <= 1e-9);
    // Marcas em planta: altura 2,0.
    let marcas = textos(&h, "A", CAMADA_CAVA);
    assert_eq!(marcas.len(), 2, "{marcas:?}");
    for (mh, _) in marcas {
        assert!((altura_do_texto(&h, mh) - 2.0).abs() <= 1e-9);
    }
}

#[test]
fn s3c_cava_de_um_metro_tem_celula_de_altura_10() {
    let _t = trava();
    let mut h = FakeHost::default();
    terreno(&mut h);
    let p = p1(&mut h);
    h.importa_superficie = true;
    // Cava de 1 m: patamar na cota −1 (z de −1 a 0), que daria 9 m de célula e sobe para 10.
    grava_pela_janela(
        &mut h,
        None,
        "Cava 1",
        vec![linha("S1", "patamar 1", "-1", "0")],
        &[p],
    );
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let l = reta(&mut h, (-10.0, 5.0), (30.0, 5.0));
    selecionar_e_executar(&mut h, &[l]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let quadros = pontos_da_classe(&h, "CAVA_SECAO_QUADRO");
    assert_eq!(quadros.len(), 1);
    let q = &quadros[0];
    assert!(
        (q[3].1 - q[0].1 - 10.0).abs() <= 1e-9,
        "altura da célula: {}",
        q[3].1 - q[0].1
    );
}

#[test]
fn s19_secao_com_rocha_desenha_a_rocha_e_sem_rocha_nao() {
    let _t = trava();
    let quadrado = (-50.0, -50.0, 150.0, 150.0);
    let mut h = FakeHost::default();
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
    let pedido = pedido_com(&h, &c);
    assert!(executar_pedido(&mut h, pedido).is_some());
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let l = reta(&mut h, (-10.0, 5.0), (30.0, 5.0));
    selecionar_e_executar(&mut h, &[l]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        contar(&h, "CAVA_SECAO_ROCHA") > 0,
        "a seção com rocha não desenhou a rocha"
    );
    // Sem rocha, nenhuma seção de rocha.
    let mut sem = FakeHost::default();
    cava_a_pela_pre_selecao(&mut sem);
    let l2 = reta(&mut sem, (-10.0, 5.0), (30.0, 5.0));
    selecionar_e_executar(&mut sem, &[l2]);
    assert!(sem.erros.is_empty(), "{:?}", sem.erros);
    assert_eq!(contar(&sem, "CAVA_SECAO_ROCHA"), 0);
}

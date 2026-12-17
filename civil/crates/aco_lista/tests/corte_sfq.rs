//! Corte e chamadas no IFC real do SFQ (Parte 2A, gabarito do protótipo do diretor).
//!
//! O arquivo do cliente só entra pela variável `TR_GABARITO_SFQ_IFC`; nunca é copiado para o
//! repositório. Sem a variável, o teste é pulado.
//!
//! Arquivo de teste de integração: `expect` e índice aqui são asserções (as opções
//! `allow-*-in-tests` do clippy só cobrem `#[cfg(test)]`, não a pasta `tests/`).
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::print_stderr)]

use std::path::Path;
use std::time::Instant;

use aco_lista::ListaDeFerros;
use aco_lista::corte::{
    ChamadaCorte, ConjuntoNoCorte, EstiloChamada, PlanoDeCorte, TipoChamada, conjuntos_da_lista,
    cortar, gerar_chamadas, posicionar_chamadas,
};

/// Altura de texto usada no protótipo (`rodar_sfq.py`: 0,0025 × 50 m).
const ALTURA_TEXTO: f64 = 0.125;

/// Confere `medido` com `esperado` na faixa de ±1% (mínimo ±1).
fn dentro_da_faixa(medido: usize, esperado: usize) -> bool {
    let folga = (esperado as f64 * 0.01).max(1.0);
    (medido as f64 - esperado as f64).abs() <= folga
}

struct Medidas {
    conjuntos_visiveis: usize,
    barras_visiveis: usize,
    cortados: usize,
    linhas: usize,
    linhas_cortadas: usize,
    em_vista: usize,
    topos: usize,
    chamadas: usize,
    soma_quantidades: usize,
}

fn medir(el: &[ConjuntoNoCorte], ch: &[ChamadaCorte]) -> Medidas {
    Medidas {
        conjuntos_visiveis: el.len(),
        barras_visiveis: el.iter().map(|e| e.visiveis as usize).sum(),
        cortados: el.iter().map(|e| e.cortados.len()).sum(),
        linhas: el.iter().map(|e| e.linhas.len()).sum(),
        linhas_cortadas: el.iter().map(|e| e.linhas_cortadas.len()).sum(),
        em_vista: el.iter().map(|e| e.em_vista as usize).sum(),
        topos: el.iter().map(|e| e.topos.len()).sum(),
        chamadas: ch.len(),
        soma_quantidades: ch.iter().map(|c| c.quantidade as usize).sum(),
    }
}

/// Confere os números de um corte contra o protótipo e o invariante de quantidades.
fn conferir(nome: &str, medido: &Medidas, esperado: [usize; 8]) {
    let nomes = [
        "conjuntos visíveis",
        "barras visíveis",
        "cortados",
        "linhas",
        "em vista",
        "topos",
        "chamadas",
        "soma das quantidades",
    ];
    let obtidos = [
        medido.conjuntos_visiveis,
        medido.barras_visiveis,
        medido.cortados,
        medido.linhas,
        medido.em_vista,
        medido.topos,
        medido.chamadas,
        medido.soma_quantidades,
    ];
    for ((rotulo, obtido), esp) in nomes.iter().zip(obtidos).zip(esperado) {
        assert!(
            dentro_da_faixa(obtido, esp),
            "{nome}: {rotulo} = {obtido}, esperado {esp} (±1%)"
        );
    }
}

fn carregar_sfq() -> Option<ListaDeFerros> {
    let Ok(caminho_str) = std::env::var("TR_GABARITO_SFQ_IFC") else {
        eprintln!("SFQ: pulado (TR_GABARITO_SFQ_IFC não definida)");
        return None;
    };
    let caminho = Path::new(&caminho_str);
    if !caminho.exists() {
        eprintln!("SFQ: pulado (arquivo não existe)");
        return None;
    }
    Some(ListaDeFerros::ler_arquivo(caminho).expect("leitura do SFQ"))
}

#[test]
fn sfq_corte_e_chamadas_com_os_numeros_do_prototipo() {
    let Some(lista) = carregar_sfq() else {
        return;
    };
    let conjuntos = conjuntos_da_lista(&lista);
    assert_eq!(conjuntos.len(), 511, "conjuntos");
    let barras: usize = conjuntos.iter().map(|c| c.barras.len()).sum();
    assert_eq!(barras, 7694, "barras");
    assert!(
        conjuntos
            .iter()
            .all(|c| { c.espacamento_cm.is_some_and(|e| (e - 15.0).abs() <= 1e-9) }),
        "espaçamento nominal 15,0 cm nos 511 conjuntos"
    );

    // Vertical (5,-8)-(5,7), profundidade 0,3, sem cotas.
    let plano = PlanoDeCorte::vertical([5.0, -8.0], [5.0, 7.0], 0.3, None).expect("plano");
    let el = cortar(&conjuntos, &plano);
    let mut ch = gerar_chamadas(&el, EstiloChamada::Curta);
    posicionar_chamadas(&mut ch, &el, ALTURA_TEXTO).expect("altura");
    let m = medir(&el, &ch);
    eprintln!(
        "SFQ vertical (5,-8)-(5,7) prof 0,3: conj {} barras {} cortados {} linhas {} em_vista {} topos {} chamadas {} soma {}",
        m.conjuntos_visiveis,
        m.barras_visiveis,
        m.cortados,
        m.linhas,
        m.em_vista,
        m.topos,
        m.chamadas,
        m.soma_quantidades
    );
    conferir(
        "vertical (5,-8)-(5,7) prof 0,3",
        &m,
        [43, 423, 378, 15, 45, 15, 43, 423],
    );
    invariante(&el, &ch);

    // Planta z = 3, profundidade 0,3, sem janela.
    let plano = PlanoDeCorte::horizontal(3.0, 0.3, None).expect("plano");
    let el = cortar(&conjuntos, &plano);
    let mut ch = gerar_chamadas(&el, EstiloChamada::Curta);
    posicionar_chamadas(&mut ch, &el, ALTURA_TEXTO).expect("altura");
    let m = medir(&el, &ch);
    eprintln!(
        "SFQ planta z=3 prof 0,3: conj {} barras {} cortados {} linhas {} em_vista {} topos {} chamadas {} soma {}",
        m.conjuntos_visiveis,
        m.barras_visiveis,
        m.cortados,
        m.linhas,
        m.em_vista,
        m.topos,
        m.chamadas,
        m.soma_quantidades
    );
    conferir(
        "planta z = 3",
        &m,
        [203, 2166, 1140, 56, 1026, 914, 203, 2166],
    );
    invariante(&el, &ch);

    // Vertical (-9,5)-(21,5), profundidade 0,5: além das linhas, as linhas de barras cortadas.
    let plano = PlanoDeCorte::vertical([-9.0, 5.0], [21.0, 5.0], 0.5, None).expect("plano");
    let el = cortar(&conjuntos, &plano);
    let mut ch = gerar_chamadas(&el, EstiloChamada::Curta);
    posicionar_chamadas(&mut ch, &el, ALTURA_TEXTO).expect("altura");
    let m = medir(&el, &ch);
    eprintln!(
        "SFQ vertical (-9,5)-(21,5) prof 0,5: conj {} barras {} cortados {} linhas {} linhas_cortadas {} em_vista {} topos {} chamadas {} soma {}",
        m.conjuntos_visiveis,
        m.barras_visiveis,
        m.cortados,
        m.linhas,
        m.linhas_cortadas,
        m.em_vista,
        m.topos,
        m.chamadas,
        m.soma_quantidades
    );
    conferir(
        "vertical (-9,5)-(21,5) prof 0,5",
        &m,
        [163, 1462, 1175, 392, 424, 0, 180, 1599],
    );
    assert!(
        dentro_da_faixa(m.linhas_cortadas, 797),
        "linhas_cortadas = {}, esperado 797 (±1%)",
        m.linhas_cortadas
    );
    invariante(&el, &ch);

    // Planta z = 0,5, profundidade 0,3, sem janela (caso novo): barras com pontos cortados em mais
    // de uma fileira.
    let plano = PlanoDeCorte::horizontal(0.5, 0.3, None).expect("plano");
    let el = cortar(&conjuntos, &plano);
    let mut ch = gerar_chamadas(&el, EstiloChamada::Curta);
    posicionar_chamadas(&mut ch, &el, ALTURA_TEXTO).expect("altura");
    let m = medir(&el, &ch);
    eprintln!(
        "SFQ planta z=0,5 prof 0,3: conj {} barras {} cortados {} linhas {} em_vista {} topos {} chamadas {} soma {}",
        m.conjuntos_visiveis,
        m.barras_visiveis,
        m.cortados,
        m.linhas,
        m.em_vista,
        m.topos,
        m.chamadas,
        m.soma_quantidades
    );
    conferir(
        "planta z = 0,5 prof 0,3",
        &m,
        [193, 2130, 2791, 30, 56, 0, 252, 2847],
    );
    invariante(&el, &ch);
}

/// Soma das quantidades `Vista` = soma de `em_vista`; soma das `Corte` = nº de cortados (exatos):
/// cada ponto cortado está em uma só sequência, e cada sequência de uma fileira tem uma barra por
/// ponto.
fn invariante(el: &[ConjuntoNoCorte], ch: &[ChamadaCorte]) {
    let vista: usize = ch
        .iter()
        .filter(|c| c.tipo == TipoChamada::Vista)
        .map(|c| c.quantidade as usize)
        .sum();
    let corte: usize = ch
        .iter()
        .filter(|c| c.tipo == TipoChamada::Corte)
        .map(|c| c.quantidade as usize)
        .sum();
    let em_vista: usize = el.iter().map(|e| e.em_vista as usize).sum();
    let cortados: usize = el.iter().map(|e| e.cortados.len()).sum();
    assert_eq!(vista, em_vista, "soma das vistas = em_vista");
    assert_eq!(corte, cortados, "soma dos cortes = nº de cortados");
}

#[test]
fn sfq_tempo_do_corte_vertical_com_prof_20() {
    let Some(lista) = carregar_sfq() else {
        return;
    };
    let conjuntos = conjuntos_da_lista(&lista);
    let plano = PlanoDeCorte::vertical([5.0, -8.0], [5.0, 7.0], 20.0, None).expect("plano");
    let inicio = Instant::now();
    let el = cortar(&conjuntos, &plano);
    let mut ch = gerar_chamadas(&el, EstiloChamada::Curta);
    posicionar_chamadas(&mut ch, &el, ALTURA_TEXTO).expect("altura");
    let decorrido = inicio.elapsed().as_secs_f64();
    eprintln!(
        "SFQ tempo cortar+gerar+posicionar (prof 20, {}): {decorrido:.3} s",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
    );
    assert!(decorrido < 5.0, "tempo {decorrido:.3} s >= 5 s");
}

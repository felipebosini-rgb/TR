//! Testes do `TRS_ARMAR` e do `TRS_ARMARAPAGAR` (Parte 6C1): T1 a T16 do briefing. O oráculo da folga é a distância dos
//! eixos das barras (do registro, lido de volta) aos planos das faces de `civil_bim::gerar_malha` do elemento; não usa
//! a pose do código novo.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use aco_lista::Bitola;
use aco_lista::conjunto::{ConjuntoModelado, RegistroConjuntos};
use aco_lista::formato::UsoDobra;
use civil_bim::{ElementoBim, MalhaBim, MaterialConcreto, gerar_malha};
use ocs_plugin_api::dialog::{DialogControl, DialogResponse, DialogValue};
use ocs_plugin_api::host::document::entities::LwPolyline;
use ocs_plugin_api::host::document::types::Vector2;
use ocs_plugin_api::host::{CommandStep, EntityType, Handle, HostApi, XRecordEntry};

use super::*;
use crate::armar_dwg::NOME_PECAS;
use crate::bim::criar_elemento;
use crate::conjunto_dwg::{self, ler_registro};
use crate::conjuntos_ifc::nomes_de_peca;
use crate::teste_host::FakeHost;

/// `PENDENTE`, `RESPOSTA` e `APAGAR` são estado global: os testes que os usam rodam um de cada vez.
static TRAVA: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn trava() -> std::sync::MutexGuard<'static, ()> {
    TRAVA
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Passo de discretização dos arcos (o do desenho).
fn passo() -> f64 {
    conjunto_dwg::PASSO_GRAUS.to_radians()
}

/// Pilar do T1: base (10; 20; 100), 0,30 × 0,40 × 3,00, rotação 0.
fn pilar(id: &str) -> ElementoBim {
    ElementoBim::PilarRetangular {
        id: id.to_owned(),
        pavimento: "Térreo".to_owned(),
        base: [10.0, 20.0, 100.0],
        largura: 0.30,
        profundidade: 0.40,
        altura: 3.00,
        rotacao_rad: 0.0,
        material: MaterialConcreto::padrao(),
    }
}

/// Viga de 0,20 × 0,50 ao longo de `inicio → fim`.
fn viga(id: &str, inicio: [f64; 3], fim: [f64; 3]) -> ElementoBim {
    ElementoBim::VigaRetangular {
        id: id.to_owned(),
        pavimento: "Térreo".to_owned(),
        inicio,
        fim,
        largura: 0.20,
        altura: 0.50,
        material: MaterialConcreto::padrao(),
    }
}

/// Valores padrão da janela aberta, como a resposta traria (escolhas pelo índice padrão, textos pelo padrão).
fn mapa_padrao(janela: &dyn InteractiveCommand) -> HashMap<String, DialogValue> {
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
                _ => {}
            }
        }
    }
    mapa
}

/// Um caso de recusa: o objeto, a mensagem esperada e os pares da janela.
type Caso = (Handle, &'static str, Vec<(&'static str, DialogValue)>);

/// Pedido completo: clique na peça, janela com os padrões e as `pares` por cima, e o passo de desenho.
fn armar(host: &mut FakeHost, handle: Handle, pares: &[(&str, DialogValue)]) {
    assert!(
        pedir(host, handle, pares),
        "a janela não abriu: {:?}",
        host.erros
    );
}

/// Como [`armar`], mas uma recusa antes da janela (carimbo, tipo, id, peça curta) não é erro do teste: devolve `false`
/// e a mensagem fica em `host.erros`.
fn pedir(host: &mut FakeHost, handle: Handle, pares: &[(&str, DialogValue)]) -> bool {
    guardar_alvo(Instant::now(), handle);
    despachar_janela(host);
    let Some(mut janela) = host.janela_aberta.take() else {
        return false;
    };
    let mut mapa = mapa_padrao(janela.as_ref());
    for (chave, valor) in pares {
        mapa.insert((*chave).to_owned(), valor.clone());
    }
    let passo = janela.on_dialog_response(DialogResponse::Submitted(mapa));
    assert!(
        matches!(&passo, CommandStep::Dispatch(c) if c == COMANDO_EXECUTAR),
        "{passo:?}"
    );
    executar(host);
    true
}

/// Índice de escolha (Choice) para um par da janela.
fn opcao(indice: usize) -> DialogValue {
    DialogValue::Choice {
        index: indice,
        text: String::new(),
    }
}

/// Texto para um par da janela.
fn txt(t: &str) -> DialogValue {
    DialogValue::Text(t.to_owned())
}

/// Vértices de todos os eixos de todas as barras do registro (m).
fn pontos_do_registro(registro: &RegistroConjuntos) -> Vec<[f64; 3]> {
    registro
        .conjuntos
        .iter()
        .flat_map(|c| c.eixos_m(passo()).unwrap_or_default())
        .flatten()
        .collect()
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cruz(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Oráculo: a menor distância, com sinal para DENTRO, de cada ponto a cada plano de face da malha do elemento. A normal
/// de cada triângulo é orientada para fora (o centro da malha fica do lado de dentro).
fn folga_minima(malha: &MalhaBim, pontos: &[[f64; 3]]) -> f64 {
    let n = malha.vertices.len() as f64;
    let mut centro = [0.0; 3];
    for v in &malha.vertices {
        for k in 0..3 {
            centro[k] += v[k] / n;
        }
    }
    let mut planos: Vec<([f64; 3], [f64; 3])> = Vec::new();
    for [i, j, k] in &malha.faces_triangulares {
        let a = malha.vertices[*i];
        let b = malha.vertices[*j];
        let c = malha.vertices[*k];
        let bruta = cruz(sub(b, a), sub(c, a));
        let m = dot(bruta, bruta).sqrt();
        if m < 1e-12 {
            continue;
        }
        let mut normal = [bruta[0] / m, bruta[1] / m, bruta[2] / m];
        if dot(normal, sub(centro, a)) > 0.0 {
            normal = [-normal[0], -normal[1], -normal[2]];
        }
        planos.push((normal, a));
    }
    let mut menor = f64::INFINITY;
    for p in pontos {
        for (normal, a) in &planos {
            let d = dot(*normal, sub(*a, *p));
            if d < menor {
                menor = d;
            }
        }
    }
    menor
}

/// Folga do elemento que está no desenho, pela malha de `gerar_malha` e pelos eixos do registro.
fn folga_do_desenho(host: &FakeHost, elemento: &ElementoBim) -> f64 {
    let malha = gerar_malha(elemento).expect("malha do elemento");
    let registro = ler_registro(host).expect("registro");
    folga_minima(&malha, &pontos_do_registro(&registro))
}

/// Conjuntos do registro com a bitola e o uso dados.
fn conjuntos_de(
    registro: &RegistroConjuntos,
    bitola: Bitola,
    uso: UsoDobra,
) -> Vec<&ConjuntoModelado> {
    registro
        .conjuntos
        .iter()
        .filter(|c| c.bitola == bitola && c.uso == uso)
        .collect()
}

/// Cria o pilar `id` no desenho e devolve o handle.
fn criar_pilar(host: &mut FakeHost, id: &str) -> Handle {
    criar_elemento(host, pilar(id)).expect("pilar")
}

/// Cria a viga `id` no desenho e devolve o handle.
fn criar_viga(host: &mut FakeHost, id: &str, inicio: [f64; 3], fim: [f64; 3]) -> Handle {
    criar_elemento(host, viga(id, inicio, fim)).expect("viga")
}

/// Os handles de barra (com carimbo `CONJUNTO`) de um conjunto.
fn barras_do_conjunto(host: &FakeHost, id: u32) -> Vec<Handle> {
    conjunto_dwg::handles_dos_conjuntos(host, &[id])
}

/// Todas as barras de conjunto no desenho.
fn total_de_barras_no_desenho(host: &FakeHost) -> usize {
    host.doc
        .entities()
        .filter(|e| conjunto_dwg::id_do_carimbo(e).is_some())
        .count()
}

/// Soma de barras do registro.
fn barras_do_registro(host: &FakeHost) -> u32 {
    ler_registro(host)
        .map(|r| r.conjuntos.iter().map(|c| c.distribuicao.n).sum())
        .unwrap_or(0)
}

/// Linhas `A|…` do XRecord de armações.
fn linhas_de_armacao(host: &FakeHost) -> Vec<String> {
    host.xrecords
        .get(NOME_PECAS)
        .map(|entradas| {
            entradas
                .iter()
                .filter_map(|e| match &e.value {
                    ocs_plugin_api::host::XRecordValue::String(t) => Some(t.clone()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

fn perto(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

#[test]
fn t1_pilar_padrao_dentro_do_solido_com_tres_conjuntos() {
    let _t = trava();
    let mut host = FakeHost::default();
    let h = criar_pilar(&mut host, "P1");
    armar(&mut host, h, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let registro = ler_registro(&host).expect("registro");
    assert_eq!(
        registro.conjuntos.len(),
        3,
        "estribo do meio, inferior, superior"
    );
    let folga = folga_do_desenho(&host, &pilar("P1"));
    eprintln!("T1 folga = {folga:.12} m");
    assert!((0.03 - 1e-6..=0.05).contains(&folga), "{folga}");
    let inferiores = conjuntos_de(&registro, Bitola::D12_5, UsoDobra::Barra);
    assert_eq!(inferiores.len(), 2, "inferior e superior");
    for c in &inferiores {
        assert_eq!(c.aco, aco_lista::Aco::CA50);
        assert_eq!(c.distribuicao.n, 2);
        assert!(perto(c.cobrimento_cm, 3.0, 1e-9), "{}", c.cobrimento_cm);
    }
    let estribos = conjuntos_de(&registro, Bitola::D6_3, UsoDobra::Estribo);
    assert_eq!(estribos.len(), 1);
    assert!(estribos.iter().all(|c| c.aco == aco_lista::Aco::CA50));
}

#[test]
fn t2_posicao_das_fileiras_e_dos_cantos_do_pilar() {
    let _t = trava();
    let mut host = FakeHost::default();
    let h = criar_pilar(&mut host, "P1");
    armar(&mut host, h, &[]);
    let registro = ler_registro(&host).expect("registro");
    let mut ys_inferior = Vec::new();
    let mut xs_inferior = Vec::new();
    for c in conjuntos_de(&registro, Bitola::D12_5, UsoDobra::Barra) {
        for eixo in c.eixos_m(passo()).expect("eixo") {
            let p = eixo[0];
            assert!(perto(p[2], 100.03, 1e-6), "z do início {}", p[2]);
            if perto(p[1], 19.84255, 1e-6) {
                ys_inferior.push(p[1]);
                xs_inferior.push(p[0]);
            } else {
                assert!(perto(p[1], 20.15745, 1e-6), "y superior {}", p[1]);
            }
        }
    }
    assert_eq!(ys_inferior.len(), 2, "duas barras na inferior");
    xs_inferior.sort_by(f64::total_cmp);
    eprintln!("T2 y inferior {ys_inferior:?} x inferior {xs_inferior:?}");
    assert!(
        perto(xs_inferior[0], 10.0 - 0.10745, 1e-6),
        "{xs_inferior:?}"
    );
    assert!(
        perto(xs_inferior[1], 10.0 + 0.10745, 1e-6),
        "{xs_inferior:?}"
    );
}

#[test]
fn t3_pilar_girado_90_graus() {
    let _t = trava();
    let mut host = FakeHost::default();
    let mut girado = pilar("P1");
    if let ElementoBim::PilarRetangular { rotacao_rad, .. } = &mut girado {
        *rotacao_rad = std::f64::consts::FRAC_PI_2;
    }
    let h = criar_elemento(&mut host, girado.clone()).expect("pilar girado");
    armar(&mut host, h, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let registro = ler_registro(&host).expect("registro");
    let mut xs_inf = Vec::new();
    let mut xs_sup = Vec::new();
    for c in conjuntos_de(&registro, Bitola::D12_5, UsoDobra::Barra) {
        for eixo in c.eixos_m(passo()).expect("eixo") {
            let x = eixo[0][0];
            if x > 10.0 {
                xs_inf.push(x);
            } else {
                xs_sup.push(x);
            }
        }
    }
    assert!(
        xs_inf.iter().all(|x| perto(*x, 10.15745, 1e-6)),
        "{xs_inf:?}"
    );
    assert!(
        xs_sup.iter().all(|x| perto(*x, 9.84255, 1e-6)),
        "{xs_sup:?}"
    );
    eprintln!("T3 x inferior {xs_inf:?} x superior {xs_sup:?}");
    let folga = folga_do_desenho(&host, &girado);
    eprintln!("T3 folga = {folga:.12} m");
    assert!((0.03 - 1e-6..=0.05).contains(&folga), "{folga}");
}

#[test]
fn t4_pilar_girado_30_em_utm_com_pele_e_zonas() {
    let _t = trava();
    let mut host = FakeHost::default();
    let elemento = ElementoBim::PilarRetangular {
        id: "P4".to_owned(),
        pavimento: "Térreo".to_owned(),
        base: [650_000.0, 7_000_000.0, 250.0],
        largura: 0.40,
        profundidade: 0.60,
        altura: 4.00,
        rotacao_rad: 30f64.to_radians(),
        material: MaterialConcreto::padrao(),
    };
    let h = criar_elemento(&mut host, elemento.clone()).expect("pilar UTM");
    armar(
        &mut host,
        h,
        &[
            ("inter_n", txt("2")),
            ("zona_ini_comp", txt("60")),
            ("zona_ini_esp", txt("10")),
            ("zona_fim_comp", txt("90")),
            ("zona_fim_esp", txt("15")),
        ],
    );
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let registro = ler_registro(&host).expect("registro");
    eprintln!("T4 conjuntos = {}", registro.conjuntos.len());
    assert!(
        (6..=7).contains(&registro.conjuntos.len()),
        "{}",
        registro.conjuntos.len()
    );
    let folga = folga_do_desenho(&host, &elemento);
    eprintln!("T4 folga = {folga:.12} m");
    assert!((0.03 - 1e-6..=0.05).contains(&folga), "{folga}");
}

#[test]
fn t5_viga_em_mais_x_fileiras_nas_cotas_certas() {
    let _t = trava();
    let mut host = FakeHost::default();
    let h = criar_viga(&mut host, "V1", [0.0, 0.0, 3.0], [5.0, 0.0, 3.0]);
    armar(&mut host, h, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let registro = ler_registro(&host).expect("registro");
    let inferiores = conjuntos_de(&registro, Bitola::D12_5, UsoDobra::Barra);
    let superiores = conjuntos_de(&registro, Bitola::D10, UsoDobra::Barra);
    assert_eq!(inferiores.len(), 1);
    assert_eq!(superiores.len(), 1);
    let inf = inferiores.first().expect("inferior");
    assert_eq!(inf.distribuicao.n, 3);
    for eixo in inf.eixos_m(passo()).expect("eixo") {
        assert!(perto(eixo[0][2], 2.79255, 1e-6), "{}", eixo[0][2]);
    }
    let sup = superiores.first().expect("superior");
    assert_eq!(sup.distribuicao.n, 2);
    for eixo in sup.eixos_m(passo()).expect("eixo") {
        assert!(perto(eixo[0][2], 3.2087, 1e-6), "{}", eixo[0][2]);
    }
    let folga = folga_do_desenho(&host, &viga("V1", [0.0, 0.0, 3.0], [5.0, 0.0, 3.0]));
    let z_inf = inf.eixos_m(passo()).expect("eixo")[0][0][2];
    let z_sup = sup.eixos_m(passo()).expect("eixo")[0][0][2];
    eprintln!("T5 z inferior {z_inf:?} z superior {z_sup:?}");
    eprintln!("T5 folga = {folga:.12} m");
    assert!((0.03 - 1e-6..=0.05).contains(&folga), "{folga}");
}

#[test]
fn t6_viga_em_menos_x_e_mais_y_com_b_para_cima() {
    let _t = trava();
    for fim in [[-5.0, 0.0, 3.0], [0.0, 5.0, 3.0]] {
        let mut host = FakeHost::default();
        let elemento = viga("V1", [0.0, 0.0, 3.0], fim);
        let h = criar_elemento(&mut host, elemento.clone()).expect("viga");
        armar(&mut host, h, &[]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let registro = ler_registro(&host).expect("registro");
        // Só as fileiras longitudinais: os estribos (Ø 6,3) têm cantos em outras cotas e são vistos pela folga.
        let inferiores = conjuntos_de(&registro, Bitola::D12_5, UsoDobra::Barra);
        let superiores = conjuntos_de(&registro, Bitola::D10, UsoDobra::Barra);
        assert_eq!(inferiores.len(), 1, "fim {fim:?}");
        assert_eq!(superiores.len(), 1, "fim {fim:?}");
        for c in inferiores {
            for eixo in c.eixos_m(passo()).expect("eixo") {
                let z = eixo[0][2];
                assert!(perto(z, 2.79255, 1e-6), "fim {fim:?}: inferior z {z}");
            }
        }
        for c in superiores {
            for eixo in c.eixos_m(passo()).expect("eixo") {
                let z = eixo[0][2];
                assert!(perto(z, 3.2087, 1e-6), "fim {fim:?}: superior z {z}");
            }
        }
        eprintln!("T6 fim {fim:?} z inferior e superior conferidos");
        let folga = folga_do_desenho(&host, &elemento);
        eprintln!("T6 fim {fim:?} folga = {folga:.12} m");
        assert!((0.03 - 1e-6..=0.05).contains(&folga), "{folga}");
    }
}

#[test]
fn t7_viga_inclinada_e_vertical_com_folga() {
    let _t = trava();
    for (inicio, fim) in [
        ([0.0, 0.0, 0.0], [4.0, 3.0, 2.0]),
        ([1.0, 1.0, 0.0], [1.0, 1.0, 4.0]),
    ] {
        let mut host = FakeHost::default();
        let elemento = viga("V7", inicio, fim);
        let h = criar_elemento(&mut host, elemento.clone()).expect("viga");
        armar(&mut host, h, &[]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let folga = folga_do_desenho(&host, &elemento);
        eprintln!("T7 {inicio:?} → {fim:?} folga = {folga:.12} m");
        assert!((0.03 - 1e-6..=0.05).contains(&folga), "{folga}");
    }
}

#[test]
fn t8_viga_em_u_com_pele_tem_cinco_conjuntos_e_folga() {
    let _t = trava();
    let mut host = FakeHost::default();
    let elemento = viga("V8", [0.0, 0.0, 3.0], [5.0, 0.0, 3.0]);
    let h = criar_elemento(&mut host, elemento.clone()).expect("viga");
    armar(
        &mut host,
        h,
        &[
            ("inf_ponta", opcao(1)),
            ("inf_perna", txt("30")),
            ("pele_n", txt("2")),
        ],
    );
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let registro = ler_registro(&host).expect("registro");
    assert_eq!(
        registro.conjuntos.len(),
        5,
        "estribo, inferior, superior e 2 de pele"
    );
    let folga = folga_do_desenho(&host, &elemento);
    eprintln!("T8 folga = {folga:.12} m");
    assert!((0.03 - 1e-6..=0.05).contains(&folga), "{folga}");
}

#[test]
fn t9_rearmar_troca_a_linha_e_os_conjuntos_sem_deixar_barra_antiga() {
    let _t = trava();
    let mut host = FakeHost::default();
    let h = criar_pilar(&mut host, "P1");
    armar(&mut host, h, &[]);
    let antigos: Vec<u32> = ler_registro(&host)
        .expect("registro")
        .conjuntos
        .iter()
        .map(|c| c.id)
        .collect();
    let linha_antiga = armar_dwg::ler(&host).expect("lê").legiveis;
    let id_linha = linha_antiga.first().map(|p| p.id).expect("uma armação");
    armar(&mut host, h, &[("long_n", txt("3"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let lido = armar_dwg::ler(&host).expect("lê");
    let [linha] = lido.legiveis.as_slice() else {
        panic!("uma linha só: {:?}", lido.legiveis);
    };
    assert_eq!(linha.id, id_linha, "mesmo id");
    let registro = ler_registro(&host).expect("registro");
    assert!(
        registro.conjuntos.iter().all(|c| !antigos.contains(&c.id)),
        "ids novos"
    );
    for velho in &antigos {
        assert!(
            barras_do_conjunto(&host, *velho).is_empty(),
            "barra antiga {velho}"
        );
    }
    assert_eq!(
        total_de_barras_no_desenho(&host) as u32,
        barras_do_registro(&host)
    );
    let folga = folga_do_desenho(&host, &pilar("P1"));
    assert!(folga >= 0.03 - 1e-6, "{folga}");
}

#[test]
fn t10_janela_lembra_o_ultimo_para_peca_nao_armada() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar_pilar(&mut host, "P1");
    let p2 = criar_elemento(&mut host, pilar_em("P2", 30.0)).expect("P2");
    let p3 = criar_elemento(&mut host, pilar_em("P3", 50.0)).expect("P3");
    // Duas armações do mesmo tipo com campos diferentes: P3 primeiro (cobrimento 5), P1 por último (cobrimento 4).
    armar(
        &mut host,
        p3,
        &[("cobrimento", txt("5")), ("long_n", txt("2"))],
    );
    armar(
        &mut host,
        p1,
        &[("cobrimento", txt("4")), ("long_n", txt("3"))],
    );
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    // P2 (não armada) mostra os campos da última do mesmo tipo: a de P1.
    guardar_alvo(Instant::now(), p2);
    despachar_janela(&mut host);
    let janela = host.janela_aberta.take().expect("janela de P2");
    let def = janela.modal_dialog().expect("janela");
    assert!(
        def.title.starts_with("TRSul: armar pilar P2"),
        "{}",
        def.title
    );
    let cobrimento = def
        .rows
        .iter()
        .flat_map(|r| r.controls.iter())
        .find_map(|c| match c {
            DialogControl::Text { id, default, .. } if id == "cobrimento" => Some(default.clone()),
            _ => None,
        });
    assert_eq!(cobrimento.as_deref(), Some("4"));
    // P1 de novo (armada): a janela é de «rearmar» e mostra os campos dela.
    guardar_alvo(Instant::now(), p1);
    despachar_janela(&mut host);
    let janela = host.janela_aberta.take().expect("janela de P1");
    let def = janela.modal_dialog().expect("janela");
    assert!(
        def.title.starts_with("TRSul: rearmar pilar P1"),
        "{}",
        def.title
    );
    let long_n = def
        .rows
        .iter()
        .flat_map(|r| r.controls.iter())
        .find_map(|c| match c {
            DialogControl::Text { id, default, .. } if id == "long_n" => Some(default.clone()),
            _ => None,
        });
    assert_eq!(long_n.as_deref(), Some("3"));
    // P3 (armada, a mais antiga): mostra os campos dela (cobrimento 5), e não os da última (P1).
    guardar_alvo(Instant::now(), p3);
    despachar_janela(&mut host);
    let janela = host.janela_aberta.take().expect("janela de P3");
    let def = janela.modal_dialog().expect("janela");
    let cobrimento = def
        .rows
        .iter()
        .flat_map(|r| r.controls.iter())
        .find_map(|c| match c {
            DialogControl::Text { id, default, .. } if id == "cobrimento" => Some(default.clone()),
            _ => None,
        });
    assert_eq!(cobrimento.as_deref(), Some("5"));
}

#[test]
fn t11_tudo_da_armacao_acontece_num_unico_grupo_de_desfazer() {
    let _t = trava();
    let mut host = FakeHost::default();
    let h = criar_pilar(&mut host, "P1");
    host.sequencia.clear();
    armar(&mut host, h, &[]);
    let inicios: Vec<usize> = host
        .sequencia
        .iter()
        .enumerate()
        .filter(|(_, s)| s.starts_with("begin:"))
        .map(|(i, _)| i)
        .collect();
    let fins: Vec<usize> = host
        .sequencia
        .iter()
        .enumerate()
        .filter(|(_, s)| s.as_str() == "end")
        .map(|(i, _)| i)
        .collect();
    assert_eq!(inicios.len(), 1, "{:?}", host.sequencia);
    assert_eq!(fins.len(), 1, "{:?}", host.sequencia);
    assert_eq!(
        host.sequencia.first().map(String::as_str),
        Some("begin:TRSul: armar peça")
    );
    assert_eq!(host.sequencia.last().map(String::as_str), Some("end"));
    assert!(host.sequencia.iter().any(|s| s == "add"));
    assert!(!host.sequencia.iter().any(|s| s == "run_command"));
}

#[test]
fn t12_recusas_nao_mudam_nada() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar_pilar(&mut host, "P1");
    let sem_carimbo = host.add_entity(EntityType::LwPolyline(LwPolyline::from_points(vec![
        Vector2::new(0.0, 0.0),
        Vector2::new(1.0, 0.0),
        Vector2::new(1.0, 1.0),
    ])));
    let circular = ElementoBim::PilarCircular {
        id: "C1".to_owned(),
        pavimento: "Térreo".to_owned(),
        base: [50.0, 20.0, 100.0],
        diametro: 0.4,
        altura: 3.0,
        material: MaterialConcreto::padrao(),
    };
    let c1 = criar_elemento(&mut host, circular).expect("circular");
    let laje = ElementoBim::LajeMacica {
        id: "L1".to_owned(),
        pavimento: "Térreo".to_owned(),
        contorno_xy: vec![[60.0, 0.0], [62.0, 0.0], [62.0, 2.0], [60.0, 2.0]],
        cota_topo: 0.2,
        espessura: 0.1,
        material: MaterialConcreto::padrao(),
    };
    let l1 = criar_elemento(&mut host, laje).expect("laje");
    let baixo = criar_elemento(
        &mut host,
        ElementoBim::PilarRetangular {
            id: "B40".to_owned(),
            pavimento: "Térreo".to_owned(),
            base: [70.0, 20.0, 100.0],
            largura: 0.30,
            profundidade: 0.40,
            altura: 0.40,
            rotacao_rad: 0.0,
            material: MaterialConcreto::padrao(),
        },
    )
    .expect("baixo");
    let com_barra = criar_elemento(
        &mut host,
        ElementoBim::PilarRetangular {
            id: "P|1".to_owned(),
            pavimento: "Térreo".to_owned(),
            base: [80.0, 20.0, 100.0],
            largura: 0.30,
            profundidade: 0.40,
            altura: 3.0,
            rotacao_rad: 0.0,
            material: MaterialConcreto::padrao(),
        },
    )
    .expect("id com barra");
    let viga_v = criar_viga(&mut host, "V1", [0.0, 0.0, 3.0], [5.0, 0.0, 3.0]);

    let casos: Vec<Caso> = vec![
        (
            sem_carimbo,
            "TRS_ARMAR: o objeto clicado não é uma peça BIM do TRSul",
            vec![],
        ),
        (
            c1,
            "TRS_ARMAR: Pilar Circular ainda não tem armação padrão",
            vec![],
        ),
        (
            l1,
            "TRS_ARMAR: Laje Maciça ainda não tem armação padrão",
            vec![],
        ),
        (
            com_barra,
            "TRS_ARMAR: o id da peça «P|1» não pode ter |, ; ou = nem passar de 60 caracteres; recrie a peça com outro id",
            vec![],
        ),
        (
            baixo,
            "TRS_ARMAR: peça curta demais para a armação padrão (menos de 50 cm livres); lance as barras com TRS_BARRA",
            vec![],
        ),
        (
            p1,
            "TRS_ARMAR: Barras em cada face perpendicular à profundidade (inclui os cantos): use um número inteiro de 2 a 10000",
            vec![("long_n", txt("1"))],
        ),
        (
            p1,
            "TRS_ARMAR: Estribos: espaçamento máximo (cm): o valor tem de ser maior que zero",
            vec![("estribo_esp", txt("0"))],
        ),
        (
            p1,
            "TRS_ARMAR: Cobrimento (cm): número inválido",
            vec![("cobrimento", txt("abc"))],
        ),
        (
            viga_v,
            "TRS_ARMAR: a pele pede as fileiras inferior e superior",
            vec![("inf_n", txt("0")), ("pele_n", txt("2"))],
        ),
        (
            viga_v,
            "TRS_ARMAR: a perna da dobra não cabe na altura da seção",
            vec![("inf_ponta", opcao(1)), ("inf_perna", txt("100"))],
        ),
    ];
    for (handle, esperado, pares) in casos {
        let xrecords = host.xrecords.clone();
        let entidades = host.doc.entities().count();
        let erros_antes = host.erros.len();
        pedir(&mut host, handle, &pares);
        assert_eq!(
            host.erros.len(),
            erros_antes + 1,
            "{esperado}: {:?}",
            host.erros
        );
        assert_eq!(host.erros.last().map(String::as_str), Some(esperado));
        assert_eq!(host.xrecords, xrecords, "XRecords mudaram: {esperado}");
        assert_eq!(
            host.doc.entities().count(),
            entidades,
            "desenho mudou: {esperado}"
        );
    }
}

#[test]
fn t13_linha_ilegivel_sobrevive_ao_rearmar() {
    let _t = trava();
    let mut host = FakeHost::default();
    let h = criar_pilar(&mut host, "P1");
    armar(&mut host, h, &[]);
    let lixo = "A|99|zz".to_owned();
    host.xrecords
        .get_mut(NOME_PECAS)
        .expect("armações")
        .push(XRecordEntry::string(1, lixo.clone()));
    assert_eq!(armar_dwg::ilegiveis(&host), 1);
    let antes = linhas_de_armacao(&host);
    armar(&mut host, h, &[("long_n", txt("3"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(
        linhas_de_armacao(&host).contains(&lixo),
        "{:?} → {:?}",
        antes,
        linhas_de_armacao(&host)
    );
    assert_eq!(armar_dwg::ilegiveis(&host), 1);
}

#[test]
fn t14_apagar_tira_so_a_armacao_escolhida() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar_pilar(&mut host, "P1");
    let v1 = criar_viga(&mut host, "V1", [0.0, 0.0, 3.0], [5.0, 0.0, 3.0]);
    armar(&mut host, p1, &[]);
    armar(&mut host, v1, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let total_antes = barras_do_registro(&host);
    let conjuntos_p1: Vec<u32> = ler_registro(&host)
        .expect("registro")
        .conjuntos
        .iter()
        .filter(|c| c.bitola == Bitola::D6_3)
        .map(|c| c.id)
        .collect();
    assert!(!conjuntos_p1.is_empty());
    host.set_selection(&[p1]).expect("seleção");
    despachar_apagar(&mut host);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let msg = host.infos.last().cloned().unwrap_or_default();
    assert!(
        msg.starts_with("TRS_ARMARAPAGAR: 1 armação(ões) apagada(s)"),
        "{msg}"
    );
    assert_eq!(linhas_de_armacao(&host).len(), 1, "sobrou a da viga");
    assert!(
        host.doc.entities().any(|e| e.common().handle == p1),
        "sólido da peça fica"
    );
    assert!(barras_do_conjunto(&host, conjuntos_p1[0]).is_empty());
    assert!(barras_do_registro(&host) < total_antes);
    // Uma barra da viga: sai só a armação da viga.
    let registro = ler_registro(&host).expect("registro");
    let id_viga = registro.conjuntos.iter().map(|c| c.id).max().expect("viga");
    let barra = *barras_do_conjunto(&host, id_viga)
        .first()
        .expect("barra da viga");
    host.set_selection(&[barra]).expect("seleção");
    despachar_apagar(&mut host);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(
        linhas_de_armacao(&host).is_empty(),
        "{:?}",
        linhas_de_armacao(&host)
    );
    assert_eq!(barras_do_registro(&host), 0);
    assert!(
        host.doc.entities().any(|e| e.common().handle == v1),
        "sólido da viga fica"
    );
}

#[test]
fn t14_selecao_sem_armacao_da_erro_e_nada_muda() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar_pilar(&mut host, "P1");
    let antes = host.xrecords.clone();
    let entidades = host.doc.entities().count();
    host.set_selection(&[p1]).expect("seleção");
    despachar_apagar(&mut host);
    assert_eq!(
        host.erros.last().map(String::as_str),
        Some("TRS_ARMARAPAGAR: a seleção não tem peça armada nem barra de armação; nada mudou")
    );
    assert_eq!(host.xrecords, antes);
    assert_eq!(host.doc.entities().count(), entidades);
}

#[test]
fn t15_ligacoes_editar_nomes_e_ilegiveis() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar_pilar(&mut host, "P1");
    armar(&mut host, p1, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let registro = ler_registro(&host).expect("registro");
    let primeiro = registro.conjuntos.first().expect("conjunto").clone();
    let barra = *barras_do_conjunto(&host, primeiro.id)
        .first()
        .expect("barra");
    let erro = crate::conjunto_editar::dados_da_barra(&host, barra).expect_err("armação");
    assert_eq!(
        erro,
        format!(
            "TRS_CONJUNTOEDITAR: o conjunto N{} é da armação de uma peça; use TRS_ARMAR na peça",
            primeiro.pos
        )
    );
    let nomes = nomes_de_peca(&host).expect("nomes");
    for c in &registro.conjuntos {
        assert_eq!(
            nomes.get(&c.id).map(String::as_str),
            Some("P1"),
            "conjunto {}",
            c.id
        );
    }
    let ilegiveis_antes = crate::conjuntos_ifc::linhas_ilegiveis(&host);
    host.xrecords
        .get_mut(NOME_PECAS)
        .expect("armações")
        .push(XRecordEntry::string(1, "A|1|X:x|pilar||1-2".to_owned()));
    assert_eq!(
        crate::conjuntos_ifc::linhas_ilegiveis(&host),
        ilegiveis_antes + 1
    );
}

#[test]
fn t16_pedidos_internos_sem_pedido_e_vencidos() {
    let _t = trava();
    let mut host = FakeHost::default();
    despachar_janela(&mut host);
    assert_eq!(
        host.erros.last().map(String::as_str),
        Some("TRS_ARMAR_JANELA é interno; use TRS_ARMAR")
    );
    executar(&mut host);
    assert_eq!(
        host.erros.last().map(String::as_str),
        Some("TRS_ARMAR_EXECUTAR é interno; use TRS_ARMAR")
    );
    let velho = Instant::now()
        .checked_sub(Duration::from_secs(11))
        .expect("instante antigo");
    if let Ok(mut guarda) = PENDENTE.lock() {
        *guarda = Some((velho, Handle::new(1)));
    }
    despachar_janela(&mut host);
    assert_eq!(
        host.erros.last().map(String::as_str),
        Some("o pedido de TRS_ARMAR venceu; rode TRS_ARMAR de novo")
    );
    let resposta = Resposta {
        id: "P1".to_owned(),
        campos: Vec::new(),
    };
    guardar_resposta(velho, resposta);
    executar(&mut host);
    assert_eq!(
        host.erros.last().map(String::as_str),
        Some("o pedido de TRS_ARMAR venceu; rode TRS_ARMAR de novo")
    );
    assert!(linhas_de_armacao(&host).is_empty());
}

#[test]
fn janela_cancelada_nao_faz_nada() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar_pilar(&mut host, "P1");
    guardar_alvo(Instant::now(), p1);
    despachar_janela(&mut host);
    let mut janela = host.janela_aberta.take().expect("janela");
    let passo = janela.on_dialog_response(DialogResponse::Cancelled);
    assert!(matches!(passo, CommandStep::Cancel), "{passo:?}");
    assert!(ler_registro(&host).expect("registro").conjuntos.is_empty());
    assert!(linhas_de_armacao(&host).is_empty());
}

// ---------------------------------------------------------------------------------------------------------------------
// Rodada 2 (revisão Opus): testes de fluxo, de erro e de conta que as rodadas anteriores não cobriam.
// ---------------------------------------------------------------------------------------------------------------------

/// `true` se algum evento do `FakeHost` tem esse texto.
fn teve(host: &FakeHost, texto: &str) -> bool {
    host.eventos.iter().any(|e| e == texto)
}

/// Clique e janela pela porta da frente (comando interativo e `comandos::despachar`), com as `pares` por cima.
fn pela_porta(host: &mut FakeHost, handle: Handle, pares: &[(&str, DialogValue)]) {
    assert!(crate::comandos::despachar(host, "TRS_ARMAR"));
    let mut clique = host.janela_aberta.take().expect("comando de clique");
    assert!(clique.needs_object_pick());
    assert!(
        matches!(clique.on_point([0.0; 3]), CommandStep::NeedPoint),
        "vazio pede de novo"
    );
    let CommandStep::Dispatch(passo) = clique.on_object_pick(handle, [0.0; 3]) else {
        panic!("o clique despacha a janela");
    };
    assert_eq!(passo, "TRS_ARMAR_JANELA");
    assert!(crate::comandos::despachar(host, &passo));
    let mut janela = host.janela_aberta.take().expect("janela");
    let mut mapa = mapa_padrao(janela.as_ref());
    for (chave, valor) in pares {
        mapa.insert((*chave).to_owned(), valor.clone());
    }
    let CommandStep::Dispatch(passo) = janela.on_dialog_response(DialogResponse::Submitted(mapa))
    else {
        panic!("a janela despacha o desenho");
    };
    assert_eq!(passo, "TRS_ARMAR_EXECUTAR");
    assert!(crate::comandos::despachar(host, &passo));
}

/// Texto padrão de um campo `Text` da janela aberta para `handle`.
fn padrao_na_janela(host: &mut FakeHost, handle: Handle, campo: &str) -> Option<String> {
    guardar_alvo(Instant::now(), handle);
    despachar_janela(host);
    let janela = host.janela_aberta.take().expect("janela");
    match mapa_padrao(janela.as_ref()).get(campo) {
        Some(DialogValue::Text(t)) => Some(t.clone()),
        _ => None,
    }
}

/// Pilar em outra posição.
fn pilar_em(id: &str, x: f64) -> ElementoBim {
    let mut e = pilar(id);
    if let ElementoBim::PilarRetangular { base, .. } = &mut e {
        base[0] = x;
    }
    e
}

/// Desenho com o pilar P1 armado, eventos limpos.
fn com_p1_armado() -> (FakeHost, Handle) {
    let mut host = FakeHost::default();
    let p1 = criar_pilar(&mut host, "P1");
    armar(&mut host, p1, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    host.eventos.clear();
    host.sujo = false;
    (host, p1)
}

/// Comando de clique, janela e desenho: comandos ligados, clique, e a mensagem final inteira.
#[test]
fn r1_da_faixa_ao_desenho_com_a_mensagem_inteira() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar_pilar(&mut host, "P1");
    let v1 = criar_viga(&mut host, "V1", [0.0, 0.0, 3.0], [5.0, 0.0, 3.0]);
    pela_porta(&mut host, p1, &[]);
    assert_eq!(
        host.infos.last().map(String::as_str),
        Some("TRS_ARMAR: pilar P1 armado: 3 conjunto(s), 25 barra(s), N1 a N2")
    );
    pela_porta(&mut host, v1, &[]);
    assert!(
        host.infos
            .last()
            .is_some_and(|m| m.ends_with(": 3 conjunto(s), 39 barra(s), N3 a N5")),
        "{:?}",
        host.infos.last()
    );
    pela_porta(&mut host, p1, &[]);
    assert_eq!(
        host.infos.last().map(String::as_str),
        Some("TRS_ARMAR: pilar P1 rearmado: 3 conjunto(s), 25 barra(s), N1 a N2")
    );
    host.set_selection(&[v1]).expect("seleção");
    assert!(crate::comandos::despachar(&mut host, "TRS_ARMARAPAGAR"));
    assert_eq!(
        host.infos.last().map(String::as_str),
        Some("TRS_ARMARAPAGAR: 1 armação(ões) apagada(s), 3 conjunto(s), 39 barra(s)")
    );
}

/// De onde vêm os padrões da janela, com mais de uma armação no desenho: a própria peça, a última do mesmo tipo.
#[test]
fn r2_a_janela_lembra_a_propria_peca_o_tipo_e_o_ultimo() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar_pilar(&mut host, "P1");
    let p2 = criar_elemento(&mut host, pilar_em("P2", 30.0)).expect("P2");
    let p3 = criar_elemento(&mut host, pilar_em("P3", 50.0)).expect("P3");
    let v1 = criar_viga(&mut host, "V1", [0.0, 0.0, 3.0], [5.0, 0.0, 3.0]);
    armar(&mut host, p1, &[("cobrimento", txt("4"))]);
    armar(&mut host, p2, &[("cobrimento", txt("5"))]);
    armar(&mut host, v1, &[("cobrimento", txt("2,5"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(
        padrao_na_janela(&mut host, p1, "cobrimento").as_deref(),
        Some("4"),
        "a própria peça"
    );
    assert_eq!(
        padrao_na_janela(&mut host, p3, "cobrimento").as_deref(),
        Some("5"),
        "a última do MESMO tipo"
    );
    // P2 perde os conjuntos: a linha dela não vale mais, e a última passa a ser a de P1.
    let mut registro = ler_registro(&host).expect("registro");
    let de_p2 = armar_dwg::ler(&host).expect("lê").legiveis[1].clone();
    assert_eq!(de_p2.origem.texto(), "P2");
    registro.conjuntos.retain(|c| !de_p2.contem(c.id));
    conjunto_dwg::gravar_registro(&mut host, &registro).expect("grava");
    assert_eq!(
        padrao_na_janela(&mut host, p3, "cobrimento").as_deref(),
        Some("4")
    );
}

/// Camada travada ao rearmar. Nada muda e o desenho não fica sujo.
#[test]
fn r3_rearmar_com_a_base_recusando_apagar_nao_muda_nada() {
    let _t = trava();
    let (mut host, p1) = com_p1_armado();
    let antes = host.xrecords.clone();
    host.falha_remocao = true;
    armar(&mut host, p1, &[("long_n", txt("3"))]);
    assert!(
        host.erros
            .last()
            .is_some_and(|m| m.contains("recusou apagar 25 barra(s)")),
        "{:?}",
        host.erros
    );
    assert_eq!(host.xrecords, antes);
    assert_eq!(total_de_barras_no_desenho(&host), 25);
    assert!(!host.sujo);
}

/// A base recusa parte das barras. As criadas saem, nada é gravado, e o desenho fica sujo.
#[test]
fn r4_base_que_recusa_barras_nao_grava_e_tira_as_criadas() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar_pilar(&mut host, "P1");
    host.pedidas = 0;
    host.sujo = false;
    host.recusa_a_partir_de = Some(6);
    armar(&mut host, p1, &[]);
    assert!(
        host.erros
            .last()
            .is_some_and(|m| m.contains("recusou 20 de 25 barras")),
        "{:?}",
        host.erros
    );
    assert_eq!(total_de_barras_no_desenho(&host), 0);
    assert!(ler_registro(&host).expect("registro").conjuntos.is_empty());
    assert!(linhas_de_armacao(&host).is_empty());
    assert!(host.sujo);
}

/// XRecord que falha no meio. As barras novas saem e o registro volta.
#[test]
fn r5_xrecord_que_falha_volta_o_registro_e_tira_as_barras_novas() {
    let _t = trava();
    for nome in [NOME_PECAS, conjunto_dwg::NOME_CONJUNTOS] {
        let (mut host, p1) = com_p1_armado();
        let antes = host.xrecords.clone();
        host.falha_update = Some(nome.to_owned());
        armar(&mut host, p1, &[("long_n", txt("3"))]);
        let erro = host.erros.last().cloned().unwrap_or_default();
        assert!(
            erro.contains("falha simulada") && erro.ends_with(malha::HINT_UNDO),
            "{nome}: {erro}"
        );
        assert_eq!(host.xrecords, antes, "{nome}: registro e linhas como antes");
        assert_eq!(total_de_barras_no_desenho(&host), 0, "{nome}");
        assert!(host.sujo, "as barras antigas saíram: o undo as traz");
        assert_eq!(host.eventos.last().map(String::as_str), Some("end"));
    }
}

/// `set_dirty` e um só grupo de desfazer nos dois comandos.
#[test]
fn r6_sujo_e_grupo_de_desfazer_nos_dois_comandos() {
    let _t = trava();
    let (mut host, p1) = com_p1_armado();
    armar(&mut host, p1, &[]);
    assert!(host.sujo);
    host.sujo = false;
    host.eventos.clear();
    host.set_selection(&[p1]).expect("seleção");
    despachar_apagar(&mut host);
    assert!(host.sujo);
    assert!(teve(&host, "begin:TRSul: apagar armação"));
    assert_eq!(
        host.eventos
            .iter()
            .filter(|e| e.starts_with("begin:"))
            .count(),
        1
    );
    assert_eq!(host.eventos.last().map(String::as_str), Some("end"));
}

/// Camada travada no apagar. Registro e linha ficam.
#[test]
fn r7_apagar_com_a_base_recusando_nao_muda_o_registro() {
    let _t = trava();
    let (mut host, p1) = com_p1_armado();
    let antes = host.xrecords.clone();
    host.falha_remocao = true;
    host.set_selection(&[p1]).expect("seleção");
    despachar_apagar(&mut host);
    assert!(
        host.erros
            .last()
            .is_some_and(|m| m.contains("recusou apagar 25 barra(s)"))
    );
    assert_eq!(host.xrecords, antes);
}

/// Seleção feita no comando (duas levas e Enter), peça e barra da mesma armação contam uma vez, e o pedido vencido
/// ou interno.
#[test]
fn r8_apagar_pela_selecao_do_comando() {
    let _t = trava();
    let (mut host, p1) = com_p1_armado();
    let v1 = criar_viga(&mut host, "V1", [0.0, 0.0, 3.0], [5.0, 0.0, 3.0]);
    armar(&mut host, v1, &[]);
    let id = ler_registro(&host).expect("registro").conjuntos[0].id;
    let barra = barras_do_conjunto(&host, id)[0];
    despachar_apagar(&mut host);
    let mut selecao = host.janela_aberta.take().expect("comando de seleção");
    assert!(selecao.is_selection_gathering() && selecao.accepts_drag_selection());
    assert!(matches!(
        selecao.on_selection_complete(vec![p1, barra]),
        CommandStep::NeedPoint
    ));
    selecao.on_selection_complete(vec![v1]);
    let CommandStep::Dispatch(passo) = selecao.on_enter() else {
        panic!("Enter despacha");
    };
    assert!(crate::comandos::despachar(&mut host, &passo));
    assert_eq!(
        host.infos.last().map(String::as_str),
        Some("TRS_ARMARAPAGAR: 2 armação(ões) apagada(s), 6 conjunto(s), 64 barra(s)")
    );
    executar_apagar(&mut host);
    assert_eq!(
        host.erros.last().map(String::as_str),
        Some("TRS_ARMARAPAGAR_EXECUTAR é interno; use TRS_ARMARAPAGAR")
    );
    let velho = Instant::now().checked_sub(Duration::from_secs(60));
    if let (Ok(mut guarda), Some(velho)) = (APAGAR.lock(), velho) {
        *guarda = Some((velho, vec![p1]));
    }
    executar_apagar(&mut host);
    assert_eq!(
        host.erros.last().map(String::as_str),
        Some("o pedido de TRS_ARMARAPAGAR venceu; rode TRS_ARMARAPAGAR de novo")
    );
}

/// Barras de uma cópia (COPY leva o carimbo) saem junto no rearmar, com aviso próprio da armação.
#[test]
fn r9_rearmar_avisa_das_barras_copiadas() {
    let _t = trava();
    let (mut host, p1) = com_p1_armado();
    let id = ler_registro(&host).expect("registro").conjuntos[0].id;
    let mut copia = host
        .doc
        .get_entity(barras_do_conjunto(&host, id)[0])
        .expect("barra")
        .clone();
    copia.common_mut().handle = Handle::NULL;
    host.add_entity(copia);
    armar(&mut host, p1, &[]);
    assert!(
        host.infos.last().is_some_and(
            |m| m.contains("1 barra(s) a mais saíram junto (cópia das barras da armação?)")
        ),
        "{:?}",
        host.infos
    );
    assert!(
        !host.infos.iter().any(|m| m.contains("malha")),
        "o aviso não cita malha: {:?}",
        host.infos
    );
    assert_eq!(total_de_barras_no_desenho(&host), 25);
}

/// Cabeçalho ilegível de `ARMADURA_PECAS` não para a exportação e conta 1; o TRS_ARMAR recusa sem mudar nada.
#[test]
fn r10_cabecalho_ilegivel() {
    let _t = trava();
    let (mut host, p1) = com_p1_armado();
    host.xrecords
        .insert(NOME_PECAS.to_owned(), vec![XRecordEntry::int16(70, 9)]);
    let antes = host.xrecords.clone();
    assert!(nomes_de_peca(&host).expect("não para").is_empty());
    assert_eq!(crate::conjuntos_ifc::linhas_ilegiveis(&host), 1);
    assert!(!pedir(&mut host, p1, &[]));
    assert_eq!(
        host.erros.last().map(String::as_str),
        Some("TRS_ARMAR: esquema das peças armadas 9 desconhecido (esperado 1)")
    );
    assert_eq!(host.xrecords, antes);
}

/// Cada campo da janela chega ao lugar certo do pedido (valores todos diferentes).
#[test]
fn r11_cada_campo_vai_para_o_seu_lugar() {
    use aco_lista::Aco;
    let indice = |b: Bitola| {
        opcao(
            Bitola::TODAS
                .iter()
                .position(|x| *x == b)
                .expect("bitola da lista"),
        )
    };
    let mapa = |pares: Vec<(&str, DialogValue)>| {
        pares
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect::<HashMap<_, _>>()
    };
    let comuns = || {
        vec![
            ("cobrimento", txt("3,5")),
            ("estribo_aco", opcao(1)),
            ("estribo_bitola", indice(Bitola::D8)),
            ("estribo_esp", txt("17")),
            ("zona_ini_comp", txt("61")),
            ("zona_ini_esp", txt("7")),
            ("zona_fim_comp", txt("52")),
            ("zona_fim_esp", txt("9")),
        ]
    };
    let confere_estribos = |e: &aco_lista::peca::PedidoEstribos| {
        assert_eq!((e.aco, e.bitola), (Aco::CA60, Bitola::D8));
        assert!(perto(e.espacamento_cm, 17.0, 1e-9));
        let zona = |z: Option<aco_lista::peca::ZonaDeEstribo>| {
            z.map(|z| {
                (
                    z.comprimento_cm.round() as i64,
                    z.espacamento_cm.round() as i64,
                )
            })
        };
        assert_eq!(zona(e.zona_inicio), Some((61, 7)));
        assert_eq!(zona(e.zona_fim), Some((52, 9)));
    };
    let mut pares = comuns();
    pares.extend([
        ("aco", opcao(0)),
        ("inf_bitola", indice(Bitola::D16)),
        ("inf_n", txt("4")),
        ("inf_ponta", opcao(1)),
        ("inf_perna", txt("21")),
        ("sup_bitola", indice(Bitola::D12_5)),
        ("sup_n", txt("3")),
        ("sup_ponta", opcao(1)),
        ("sup_perna", txt("18")),
        ("pele_bitola", indice(Bitola::D6_3)),
        ("pele_n", txt("2")),
    ]);
    let viga = armar_peca::pedido_viga(&mapa(pares)).expect("viga");
    assert_eq!(viga.aco, Aco::CA50);
    assert!(perto(viga.cobrimento_cm, 3.5, 1e-9));
    confere_estribos(&viga.estribos);
    let fila = |f: Option<aco_lista::peca::FileiraLongitudinal>| {
        f.map(|f| (f.bitola, f.n, f.perna_cm.map(|p| p.round() as i64)))
    };
    assert_eq!(fila(viga.inferior), Some((Bitola::D16, 4, Some(21))));
    assert_eq!(fila(viga.superior), Some((Bitola::D12_5, 3, Some(18))));
    assert_eq!(
        viga.pele.map(|p| (p.bitola, p.n_por_lado)),
        Some((Bitola::D6_3, 2))
    );
    let mut pares = comuns();
    pares.extend([
        ("aco", opcao(0)),
        ("long_bitola", indice(Bitola::D16)),
        ("long_n", txt("4")),
        ("inter_n", txt("1")),
        ("espera", txt("40")),
    ]);
    let pilar = armar_peca::pedido_pilar(&mapa(pares)).expect("pilar");
    confere_estribos(&pilar.estribos);
    assert_eq!(fila(pilar.inferior), Some((Bitola::D16, 4, None)));
    assert_eq!(fila(pilar.superior), Some((Bitola::D16, 4, None)));
    assert_eq!(
        pilar.pele.map(|p| (p.bitola, p.n_por_lado)),
        Some((Bitola::D16, 1))
    );
    assert!(pilar.espera_cm > 0.0, "a espera chega à biblioteca");
}

/// Limite da peça curta (dois cobrimentos), textos da janela e tradução dos erros pela janela.
#[test]
fn r12_limite_textos_e_traducao() {
    let _t = trava();
    let mut host = FakeHost::default();
    let mut curto = pilar("P1");
    if let ElementoBim::PilarRetangular { altura, .. } = &mut curto {
        *altura = 0.55; // 55 < 2 × 3 + 50; com um cobrimento só (53) passaria
    }
    let h = criar_elemento(&mut host, curto).expect("curto");
    armar(&mut host, h, &[]);
    assert!(
        host.erros
            .last()
            .is_some_and(|m| m.contains("peça curta demais"))
    );
    let v1 = criar_viga(&mut host, "V1", [0.0, 0.0, 3.0], [5.0, 0.0, 3.0]);
    armar(&mut host, v1, &[("cobrimento", txt("8,5"))]);
    assert_eq!(
        host.erros.last().map(String::as_str),
        Some(
            "TRS_ARMAR: a seção é pequena demais para o estribo com esse cobrimento e essa bitola"
        )
    );
    armar(
        &mut host,
        v1,
        &[("zona_ini_comp", txt("300")), ("zona_fim_comp", txt("300"))],
    );
    assert_eq!(
        host.erros.last().map(String::as_str),
        Some("TRS_ARMAR: as zonas adensadas somam mais que o comprimento da peça")
    );
    let rotulos =
        |campos: Vec<armar_peca::Campo>| campos.into_iter().map(|c| c.rotulo).collect::<Vec<_>>();
    let do_pilar = rotulos(armar_peca::campos_do_pilar());
    for esperado in [
        "Cobrimento (cm)",
        "Zona adensada no pé: comprimento (cm; 0 = sem)",
        "Zona adensada no topo: espaçamento (cm)",
        "Espera acima do topo (cm; 0 = sem)",
    ] {
        assert!(do_pilar.iter().any(|r| r == esperado), "{esperado}");
    }
    let da_viga = rotulos(armar_peca::campos_da_viga());
    for esperado in [
        "Zona adensada no início: comprimento (cm; 0 = sem)",
        "Zona adensada no fim: espaçamento (cm)",
        "Superior: perna da dobra (cm)",
    ] {
        assert!(da_viga.iter().any(|r| r == esperado), "{esperado}");
    }
}

/// B1: a espera digitada é a que sai acima do topo do pilar. Com espera 0 a barra fica o cobrimento abaixo do topo.
#[test]
fn f1_espera_sai_acima_do_topo_o_que_foi_digitado() {
    let _t = trava();
    for (espera, sobra) in [("40", 0.40), ("2", 0.02), ("0", -0.03)] {
        let mut host = FakeHost::default();
        let p1 = criar_pilar(&mut host, "P1");
        armar(&mut host, p1, &[("espera", txt(espera))]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let topo = pontos_do_registro(&ler_registro(&host).expect("registro"))
            .iter()
            .map(|p| p[2])
            .fold(f64::MIN, f64::max);
        eprintln!(
            "f1 espera {espera} cm: topo da barra - 103 = {:.12} m",
            topo - 103.0
        );
        assert!(
            perto(topo - 103.0, sobra, 1e-6),
            "espera {espera}: {}",
            topo - 103.0
        );
    }
}

/// I1: linha `I:` que se lê não pode travar o TRS_ARMAR de outra peça, nem ser alterada ao ser regravada.
#[test]
fn f2_linha_de_ifc_legivel_e_regravada_igual() {
    let _t = trava();
    for nome in [
        "M_Concrete-Rectangular-Column:Pilar de concreto 300 x 450 mm:1234567",
        "Pilar tipo=A",
    ] {
        let mut host = FakeHost::default();
        let p1 = criar_pilar(&mut host, "P1");
        let p2 = criar_elemento(&mut host, pilar_em("P2", 30.0)).expect("P2");
        armar(&mut host, p1, &[]);
        let linha = format!("A|7|I:{nome}|pilar||1-3");
        host.xrecords
            .get_mut(NOME_PECAS)
            .expect("linhas")
            .push(XRecordEntry::string(1, linha.clone()));
        armar(&mut host, p2, &[]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(linhas_de_armacao(&host).contains(&linha));
    }
}

/// I2: a linha da própria peça existe mas não se lê: não se arma por cima, e a mensagem diz o que fazer.
#[test]
fn f3_linha_ilegivel_da_propria_peca_nao_dobra_a_armacao() {
    let _t = trava();
    let (mut host, p1) = com_p1_armado();
    let linhas = host.xrecords.get_mut(NOME_PECAS).expect("linhas");
    let danificada = match &linhas[1].value {
        ocs_plugin_api::host::XRecordValue::String(t) => format!("{t}|campo de versão futura"),
        _ => panic!("texto"),
    };
    linhas[1] = XRecordEntry::string(1, danificada);
    pedir(&mut host, p1, &[]);
    assert_eq!(barras_do_registro(&host), 25, "a armação não pode dobrar");
    assert!(!host.erros.is_empty(), "e o usuário tem de saber por quê");
    assert_eq!(
        host.erros.last().map(String::as_str),
        Some(
            "TRS_ARMAR: a armação guardada da peça P1 não se lê; apague as barras dela com TRS_CONJUNTOAPAGAR e arme de novo"
        )
    );
}

/// I2, na gravação: a linha que estraga entre a janela e o desenho não deixa armar por cima.
#[test]
fn i2_linha_que_estraga_entre_a_janela_e_a_gravacao_nao_grava() {
    let _t = trava();
    let (mut host, p1) = com_p1_armado();
    guardar_alvo(Instant::now(), p1);
    despachar_janela(&mut host);
    let mut janela = host.janela_aberta.take().expect("janela");
    let mapa = mapa_padrao(janela.as_ref());
    host.xrecords.get_mut(NOME_PECAS).expect("linhas")[1] =
        XRecordEntry::string(1, "A|1|B:P1|pilar||1-3|campo de versão futura".to_owned());
    let antes = host.xrecords.clone();
    let passo = janela.on_dialog_response(DialogResponse::Submitted(mapa));
    assert!(matches!(&passo, CommandStep::Dispatch(c) if c == COMANDO_EXECUTAR));
    executar(&mut host);
    assert_eq!(
        host.erros.last().map(String::as_str),
        Some(
            "TRS_ARMAR: a armação guardada da peça P1 não se lê; apague as barras dela com TRS_CONJUNTOAPAGAR e arme de novo"
        )
    );
    assert_eq!(host.xrecords, antes);
    assert_eq!(barras_do_registro(&host), 25);
}

/// I2, saída: apagadas as barras com TRS_CONJUNTOAPAGAR, a peça volta a ser armada (a linha ilegível fica).
#[test]
fn f3b_linha_ilegivel_sem_conjunto_nao_trava_a_peca_para_sempre() {
    let _t = trava();
    let (mut host, p1) = com_p1_armado();
    host.xrecords.get_mut(NOME_PECAS).expect("linhas")[1] =
        XRecordEntry::string(1, "A|1|B:P1|pilar||1-3|campo de versão futura".to_owned());
    let barras: Vec<Handle> = [1, 2, 3]
        .iter()
        .flat_map(|id| barras_do_conjunto(&host, *id))
        .collect();
    host.set_selection(&barras).expect("seleção");
    crate::conjunto_apagar::despachar(&mut host);
    armar(&mut host, p1, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(barras_do_registro(&host), 25);
}

/// I3: nada mudou no desenho, então a mensagem não manda desfazer (o undo tiraria a ação anterior do usuário).
#[test]
fn f4_sem_mudanca_a_mensagem_nao_manda_desfazer() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar_pilar(&mut host, "P1");
    host.sujo = false;
    host.recusa_entidades = true;
    armar(&mut host, p1, &[]);
    assert!(!host.sujo);
    let erro = host.erros.last().cloned().unwrap_or_default();
    assert!(!erro.contains("undo"), "{erro}");
    assert!(erro.ends_with("nada mudou"), "{erro}");
}

/// m1: 57 cm com cobrimento 3,5 dá 50 cm livres exatos (0,57 × 100 = 56,99999999999999), e passam.
#[test]
fn f5_peca_curta_no_limite_exato_com_ruido_de_f64() {
    let _t = trava();
    for (alt, cob) in [(0.57, "3,5"), (0.58, "4")] {
        let mut host = FakeHost::default();
        let mut e = pilar("P1");
        if let ElementoBim::PilarRetangular { altura, .. } = &mut e {
            *altura = alt;
        }
        let h = criar_elemento(&mut host, e).expect("pilar");
        armar(&mut host, h, &[("cobrimento", txt(cob))]);
        assert!(host.erros.is_empty(), "{alt}: {:?}", host.erros);
    }
}

/// m2: a linha não passa de 60 000 unidades UTF-16, nem com lixo num campo que não é lido; nada é gravado.
#[test]
fn f6_linha_nao_passa_do_limite_do_dwg() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar_pilar(&mut host, "P1");
    armar(&mut host, p1, &[("zona_ini_esp", txt(&"9".repeat(70_000)))]);
    assert_eq!(
        host.erros.last().map(String::as_str),
        Some("TRS_ARMAR: os campos da janela são longos demais para guardar no desenho")
    );
    assert!(linhas_de_armacao(&host).is_empty());
    assert_eq!(total_de_barras_no_desenho(&host), 0);
    assert!(
        linhas_de_armacao(&host)
            .iter()
            .all(|l| l.encode_utf16().count() <= 60_000)
    );
}

/// m3: camada travada no apagar com a base recusando tudo: nada sai, e o desenho não fica sujo.
#[test]
fn m3_apagar_recusado_por_inteiro_nao_suja_o_desenho() {
    let _t = trava();
    let (mut host, p1) = com_p1_armado();
    host.falha_remocao = true;
    host.set_selection(&[p1]).expect("seleção");
    despachar_apagar(&mut host);
    assert!(
        host.erros
            .last()
            .is_some_and(|m| m.contains("recusou apagar 25 barra(s)"))
    );
    assert!(!host.sujo);
}

/// m7: clicar numa barra de uma armação vale como clicar na peça dela: abre «rearmar» com os campos dela.
#[test]
fn m7_clique_numa_barra_da_armacao_abre_a_janela_da_peca() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar_pilar(&mut host, "P1");
    armar(&mut host, p1, &[("long_n", txt("3"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let id = ler_registro(&host).expect("registro").conjuntos[0].id;
    let barra = barras_do_conjunto(&host, id)[0];
    guardar_alvo(Instant::now(), barra);
    despachar_janela(&mut host);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let janela = host.janela_aberta.take().expect("janela de P1");
    let def = janela.modal_dialog().expect("janela");
    assert_eq!(def.title.as_str(), "TRSul: rearmar pilar P1");
    let long_n = def
        .rows
        .iter()
        .flat_map(|r| r.controls.iter())
        .find_map(|c| match c {
            DialogControl::Text { id, default, .. } if id == "long_n" => Some(default.clone()),
            _ => None,
        });
    assert_eq!(long_n.as_deref(), Some("3"));
}

/// m7: barra de armação de peça do IFC não abre janela; a mensagem diz que ainda não dá para rearmá-la.
#[test]
fn m7_barra_de_armacao_do_ifc_nao_abre_a_janela() {
    let _t = trava();
    let (mut host, _p1) = com_p1_armado();
    host.xrecords.get_mut(NOME_PECAS).expect("linhas")[1] =
        XRecordEntry::string(1, "A|1|I:Pilar X|pilar||1-3".to_owned());
    let barra = barras_do_conjunto(&host, 1)[0];
    guardar_alvo(Instant::now(), barra);
    despachar_janela(&mut host);
    assert!(host.janela_aberta.is_none());
    assert_eq!(
        host.erros.last().map(String::as_str),
        Some("TRS_ARMAR: esta armação é de uma peça do IFC; ainda não dá para rearmá-la aqui")
    );
}

/// m4: concordância da mensagem («armada» para viga, «armado» para pilar).
#[test]
fn m4_concordancia_da_mensagem_de_viga_e_pilar() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar_pilar(&mut host, "P1");
    let v1 = criar_viga(&mut host, "V1", [0.0, 0.0, 3.0], [5.0, 0.0, 3.0]);
    armar(&mut host, p1, &[]);
    assert!(
        host.infos
            .last()
            .is_some_and(|m| m.starts_with("TRS_ARMAR: pilar P1 armado: "))
    );
    armar(&mut host, v1, &[]);
    assert!(
        host.infos
            .last()
            .is_some_and(|m| m.starts_with("TRS_ARMAR: viga V1 armada: "))
    );
    armar(&mut host, v1, &[]);
    assert!(
        host.infos
            .last()
            .is_some_and(|m| m.starts_with("TRS_ARMAR: viga V1 rearmada: "))
    );
}

/// m8: cada tipo tem a sua ajuda; a do pilar não fala em «pele».
#[test]
fn m8_ajuda_da_janela_e_propria_de_cada_tipo() {
    let campos: Vec<(String, CampoJanela)> = Vec::new();
    let ajuda = |tipo: TipoArmacao| {
        let def = janela_armacao("TRSul: teste", tipo, &campos);
        def.rows
            .last()
            .and_then(|l| l.controls.first())
            .and_then(|c| match c {
                DialogControl::InfoText { text, .. } => Some(text.clone()),
                _ => None,
            })
            .unwrap_or_default()
    };
    let do_pilar = ajuda(TipoArmacao::Pilar);
    let da_viga = ajuda(TipoArmacao::Viga);
    assert_ne!(do_pilar, da_viga);
    assert!(!do_pilar.contains("pele"), "{do_pilar}");
    assert!(da_viga.contains("pele"), "{da_viga}");
}

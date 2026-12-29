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
pub(crate) static TRAVA: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub(crate) fn trava() -> std::sync::MutexGuard<'static, ()> {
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
            "TRS_ARMAR: ligue ao menos uma face da laje",
            vec![("inf", opcao(1)), ("sup", opcao(1))],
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

/// m7: barra de armação de peça do Revit sem o concreto no desenho não abre janela; a mensagem é o erro (d).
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
        Some(
            "TRS_ARMAR: a peça desta armação não está no concreto do desenho (IFC reimportado?); apague a armação com TRS_ARMARAPAGAR e arme a peça de novo"
        )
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

// ---------------------------------------------------------------------------------------------------------------------
// Parte 6C2: laje, sapata com arranque e muro. Oráculo novo: a folga de cada ponto de eixo ao SÓLIDO de `gerar_malha`
// (distância ao triângulo mais próximo, com sinal: positiva por dentro, pela paridade de cortes de um raio torto). Vale
// para sólido não convexo (laje em L, muro); não usa a pose do código.
// ---------------------------------------------------------------------------------------------------------------------

/// Direção torta do raio de paridade: não bate em aresta nem em vértice dos triângulos do sólido.
const RAIO_TORTO: [f64; 3] = [0.3713, 0.5291, 0.7633];

fn norma(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

fn soma(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn escala(k: f64, a: [f64; 3]) -> [f64; 3] {
    [k * a[0], k * a[1], k * a[2]]
}

/// Distância de `p` ao triângulo `(a, b, c)`: o ponto mais próximo do triângulo (Ericson, «Real-Time Collision Detection»).
fn dist_ao_triangulo(p: [f64; 3], a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> f64 {
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(p, a);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return norma(sub(p, a));
    }
    let bp = sub(p, b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return norma(sub(p, b));
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return norma(sub(p, soma(a, escala(d1 / (d1 - d3), ab))));
    }
    let cp = sub(p, c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return norma(sub(p, c));
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return norma(sub(p, soma(a, escala(d2 / (d2 - d6), ac))));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return norma(sub(p, soma(b, escala(w, sub(c, b)))));
    }
    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    norma(sub(p, soma(a, soma(escala(v, ab), escala(w, ac)))))
}

/// `true` se o raio de `p` na direção `d` corta o triângulo (Möller–Trumbore) com `t > 0`.
fn raio_corta(p: [f64; 3], d: [f64; 3], a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> bool {
    let e1 = sub(b, a);
    let e2 = sub(c, a);
    let h = cruz(d, e2);
    let det = dot(e1, h);
    if det.abs() < 1e-14 {
        return false;
    }
    let f = 1.0 / det;
    let s = sub(p, a);
    let u = f * dot(s, h);
    if !(0.0..=1.0).contains(&u) {
        return false;
    }
    let q = cruz(s, e1);
    let v = f * dot(d, q);
    if v < 0.0 || u + v > 1.0 {
        return false;
    }
    f * dot(e2, q) > 0.0
}

/// Folga de `p` ao sólido de `malha`: a distância ao triângulo mais próximo, positiva por dentro.
fn folga_no_solido(malha: &MalhaBim, p: [f64; 3]) -> f64 {
    let mut menor = f64::INFINITY;
    let mut cortes = 0_usize;
    for [i, j, k] in &malha.faces_triangulares {
        let (a, b, c) = (malha.vertices[*i], malha.vertices[*j], malha.vertices[*k]);
        menor = menor.min(dist_ao_triangulo(p, a, b, c));
        if raio_corta(p, RAIO_TORTO, a, b, c) {
            cortes += 1;
        }
    }
    if cortes % 2 == 1 { menor } else { -menor }
}

/// Menor folga (com sinal) de todos os pontos de eixo do desenho ao sólido de `elemento`.
fn folga_no_solido_minima(host: &FakeHost, elemento: &ElementoBim) -> f64 {
    let malha = gerar_malha(elemento).expect("malha do elemento");
    let registro = ler_registro(host).expect("registro");
    pontos_do_registro(&registro)
        .iter()
        .map(|p| folga_no_solido(&malha, *p))
        .fold(f64::INFINITY, f64::min)
}

/// Menor e maior `z` dos pontos (m).
fn faixa_z(pontos: &[[f64; 3]]) -> (f64, f64) {
    pontos
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
            (lo.min(p[2]), hi.max(p[2]))
        })
}

/// Comprimento (m) de uma barra: a soma dos trechos do eixo.
fn comprimento_da_barra(eixo: &[[f64; 3]]) -> f64 {
    eixo.windows(2).map(|w| norma(sub(w[1], w[0]))).sum()
}

/// Direção unitária de uma barra (do primeiro ao último ponto do eixo).
fn direcao_da_barra(eixo: &[[f64; 3]]) -> [f64; 3] {
    let d = sub(eixo[eixo.len() - 1], eixo[0]);
    escala(1.0 / norma(d), d)
}

/// Direção da primeira barra de um conjunto.
fn direcao_do_conjunto(c: &ConjuntoModelado) -> [f64; 3] {
    let eixos = c.eixos_m(passo()).expect("eixo");
    direcao_da_barra(eixos.first().expect("barra"))
}

/// Índice de uma bitola em `Bitola::TODAS` (o da janela).
fn indice_da_bitola(bitola: Bitola) -> usize {
    Bitola::TODAS
        .iter()
        .position(|b| *b == bitola)
        .expect("bitola da lista")
}

/// `true` se as duas direções são iguais a menos de 1e-9 (vetores unitários).
fn mesma_direcao(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() < 1e-9)
}

/// Laje L1: retangular, 5 × 4 m, topo em z = 10, espessura 0,20.
fn laje_l1(id: &str) -> ElementoBim {
    ElementoBim::LajeMacica {
        id: id.to_owned(),
        pavimento: "Térreo".to_owned(),
        contorno_xy: vec![[0.0, 0.0], [5.0, 0.0], [5.0, 4.0], [0.0, 4.0]],
        cota_topo: 10.0,
        espessura: 0.20,
        material: MaterialConcreto::padrao(),
    }
}

/// Sapata S1: bloco 2,00 × 2,00 × 0,50, pescoço 0,30, topo 0,60 × 0,60, na origem.
fn sapata_s1(id: &str) -> ElementoBim {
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
        material: MaterialConcreto::padrao(),
    }
}

/// Pilar retangular sobre a sapata: base `(x, y, z)`, seção `largura × profundidade` (m), rotação `rot_rad`.
fn pilar_sobre_sapata(id: &str, base: [f64; 3], seccao: (f64, f64), rot_rad: f64) -> ElementoBim {
    ElementoBim::PilarRetangular {
        id: id.to_owned(),
        pavimento: "Térreo".to_owned(),
        base,
        largura: seccao.0,
        profundidade: seccao.1,
        altura: 3.0,
        rotacao_rad: rot_rad,
        material: MaterialConcreto::padrao(),
    }
}

/// Muro M1: de `inicio` a `fim`, base 0,40, topo 0,25, altura 3, sapata 2,00 × 0,40.
fn muro_m1(id: &str, inicio: [f64; 3], fim: [f64; 3]) -> ElementoBim {
    ElementoBim::MuroArrimo {
        id: id.to_owned(),
        pavimento: "Térreo".to_owned(),
        inicio,
        fim,
        espessura_base: 0.40,
        espessura_topo: 0.25,
        altura: 3.0,
        largura_sapata: 2.00,
        espessura_sapata: 0.40,
        material: MaterialConcreto::padrao(),
    }
}

/// Armação com o pilar P1 armado (Ø16, 3 por face, 1 de pele, cobrimento 2,5) e a sapata S1 sobre ele: a S2 do briefing.
fn sapata_com_pilar_armado() -> (FakeHost, Handle, Handle) {
    let mut host = FakeHost::default();
    let s1 = criar_elemento(&mut host, sapata_s1("S1")).expect("sapata");
    let p1 = criar_elemento(
        &mut host,
        pilar_sobre_sapata("P1", [0.0, 0.0, 0.80], (0.40, 0.40), 0.0),
    )
    .expect("pilar");
    armar(
        &mut host,
        p1,
        &[
            ("long_bitola", opcao(indice_da_bitola(Bitola::D16))),
            ("long_n", txt("3")),
            ("inter_n", txt("1")),
            ("cobrimento", txt("2,5")),
        ],
    );
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    host.infos.clear();
    host.eventos.clear();
    host.sujo = false;
    (host, s1, p1)
}

/// `true` se o campo da janela está na opção `indice` (a comparação é pelo índice; o texto da opção não importa aqui).
fn escolhido(campos: &HashMap<String, DialogValue>, campo: &str, indice: usize) -> bool {
    matches!(campos.get(campo), Some(DialogValue::Choice { index, .. }) if *index == indice)
}

/// Janela aberta pela peça `handle`, com os padrões (sem resposta).
fn janela_de(host: &mut FakeHost, handle: Handle) -> HashMap<String, DialogValue> {
    guardar_alvo(Instant::now(), handle);
    despachar_janela(host);
    let janela = host.janela_aberta.take().expect("janela");
    mapa_padrao(janela.as_ref())
}

/// Pontos de eixo de uma faixa de conjuntos (m).
fn pontos_dos(
    registro: &RegistroConjuntos,
    quais: impl Fn(&ConjuntoModelado) -> bool,
) -> Vec<[f64; 3]> {
    registro
        .conjuntos
        .iter()
        .filter(|c| quais(c))
        .flat_map(|c| c.eixos_m(passo()).unwrap_or_default())
        .flatten()
        .collect()
}

#[test]
fn l1_laje_retangular_padrao_no_solido_com_as_faces_e_os_conjuntos() {
    let _t = trava();
    let mut host = FakeHost::default();
    let elemento = laje_l1("L1");
    let h = criar_elemento(&mut host, elemento.clone()).expect("laje");
    armar(&mut host, h, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let registro = ler_registro(&host).expect("registro");
    let folga = folga_no_solido_minima(&host, &elemento);
    eprintln!("L1 folga = {folga:.12} m");
    assert!(folga >= 0.03 - 1e-6, "{folga}");
    let (zmin, zmax) = faixa_z(&pontos_do_registro(&registro));
    eprintln!(
        "L1 z mínimo {zmin:.12} m, máximo {zmax:.12} m, conjuntos {}",
        registro.conjuntos.len()
    );
    assert!(perto(zmin, 9.835, 1e-6), "{zmin}");
    assert!(perto(zmax, 9.965, 1e-6), "{zmax}");
    assert_eq!(registro.conjuntos.len(), 4, "2 faces × 2 direções");
    for c in &registro.conjuntos {
        assert_eq!((c.aco, c.bitola), (aco_lista::Aco::CA50, Bitola::D10));
        eprintln!(
            "L1 conjunto n = {}, direção {:?}",
            c.distribuicao.n,
            direcao_do_conjunto(c)
        );
    }
    // Medido: a direção 1 da laje (ângulo 0) corre ao longo de X nas duas faces; a 2 ao longo de Y.
    let de_x = registro
        .conjuntos
        .iter()
        .filter(|c| mesma_direcao(direcao_do_conjunto(c), [1.0, 0.0, 0.0]))
        .count();
    assert_eq!(de_x, 2, "direção 1 nas duas faces");
}

/// Rótulos da sapata com a direção medida em S1 (direção 1 ao longo de X, 2 ao longo de Y) e a ajuda da laje.
#[test]
fn s1c_rotulos_da_sapata_e_ajuda_da_laje_dizem_a_direcao_medida() {
    let rotulo = |id: &str| {
        armar_peca::campos_do(crate::armar_dwg::TipoArmacao::Sapata)
            .into_iter()
            .find(|c| c.id == id)
            .map(|c| c.rotulo)
    };
    assert_eq!(
        rotulo("m_bitola1").as_deref(),
        Some("Malha inferior, direção 1 (barras ao longo de X): bitola")
    );
    assert_eq!(
        rotulo("m_esp1").as_deref(),
        Some("Malha inferior, direção 1 (barras ao longo de X): espaçamento máximo (cm)")
    );
    assert_eq!(
        rotulo("m_bitola2").as_deref(),
        Some("Malha inferior, direção 2 (barras ao longo de Y): bitola")
    );
    assert_eq!(
        rotulo("m_esp2").as_deref(),
        Some("Malha inferior, direção 2 (barras ao longo de Y): espaçamento máximo (cm)")
    );
    let ajuda_laje = ajuda_de(crate::armar_dwg::TipoArmacao::Laje);
    assert!(
        ajuda_laje.contains("a direção 1 corre ao longo de X com ângulo 0"),
        "{ajuda_laje}"
    );
}

#[test]
fn l2_laje_em_l_em_utm_com_angulo_e_dobras_fica_no_solido() {
    let _t = trava();
    let mut host = FakeHost::default();
    let (x0, y0) = (650_000.0, 7_000_000.0);
    let borda = [
        (0.0, 0.0),
        (6.0, 0.0),
        (6.0, 2.0),
        (2.0, 2.0),
        (2.0, 5.0),
        (0.0, 5.0),
    ];
    let elemento = ElementoBim::LajeMacica {
        id: "L2".to_owned(),
        pavimento: "Térreo".to_owned(),
        contorno_xy: borda.iter().map(|(x, y)| [x0 + x, y0 + y]).collect(),
        cota_topo: 100.0,
        espessura: 0.20,
        material: MaterialConcreto::padrao(),
    };
    let h = criar_elemento(&mut host, elemento.clone()).expect("laje em L");
    armar(&mut host, h, &[("angulo", txt("30")), ("dobra", opcao(1))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let folga = folga_no_solido_minima(&host, &elemento);
    eprintln!("L2 folga = {folga:.12} m");
    assert!(folga >= 0.03 - 1e-6, "{folga}");
    let registro = ler_registro(&host).expect("registro");
    assert!(
        registro
            .conjuntos
            .iter()
            .all(|c| c.aco == aco_lista::Aco::CA50 && c.bitola == Bitola::D10)
    );
}

#[test]
fn l3_laje_de_15_m_traspasse_60_divide_a_barra_e_0_nao() {
    let _t = trava();
    let comprida = || ElementoBim::LajeMacica {
        id: "L3".to_owned(),
        pavimento: "Térreo".to_owned(),
        contorno_xy: vec![[0.0, 0.0], [15.0, 0.0], [15.0, 4.0], [0.0, 4.0]],
        cota_topo: 10.0,
        espessura: 0.20,
        material: MaterialConcreto::padrao(),
    };
    for (traspasse, cabe) in [("60", true), ("0", false)] {
        let mut host = FakeHost::default();
        let h = criar_elemento(&mut host, comprida()).expect("laje");
        armar(&mut host, h, &[("traspasse", txt(traspasse))]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let registro = ler_registro(&host).expect("registro");
        let maior = registro
            .conjuntos
            .iter()
            .flat_map(|c| c.eixos_m(passo()).unwrap_or_default())
            .map(|eixo| comprimento_da_barra(&eixo) * 100.0)
            .fold(0.0_f64, f64::max);
        eprintln!("L3 traspasse {traspasse}: maior barra {maior:.6} cm");
        assert_eq!(
            maior <= 1200.0 + 1e-6,
            cabe,
            "traspasse {traspasse}: {maior}"
        );
    }
}

#[test]
fn l4_laje_com_uma_face_so_tem_conjuntos_abaixo_do_meio() {
    let _t = trava();
    let mut host = FakeHost::default();
    let h = criar_elemento(&mut host, laje_l1("L4")).expect("laje");
    armar(&mut host, h, &[("sup", opcao(1))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let registro = ler_registro(&host).expect("registro");
    assert_eq!(
        registro.conjuntos.len(),
        2,
        "só a face de baixo, duas direções"
    );
    let (_, zmax) = faixa_z(&pontos_do_registro(&registro));
    assert!(zmax < 9.90, "meio da laje é 9,90: {zmax}");
}

/// L5 (dobra, M19): «dobradas» sobe as pontas das barras de borda para dentro da laje (há pontos entre as faces);
/// «retas» deixa todas as barras nas faces (nenhum ponto entre elas).
#[test]
fn l5_dobra_dobradas_sobe_as_pontas_e_retas_nao() {
    let _t = trava();
    for (indice, dobrada) in [(0, false), (1, true)] {
        let mut host = FakeHost::default();
        let h = criar_elemento(&mut host, laje_l1("L5")).expect("laje");
        armar(&mut host, h, &[("dobra", opcao(indice))]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let registro = ler_registro(&host).expect("registro");
        let entre_as_faces = pontos_do_registro(&registro)
            .iter()
            .filter(|p| p[2] > 9.85 && p[2] < 9.95)
            .count();
        eprintln!("L5 dobrada = {dobrada}: pontos entre as faces = {entre_as_faces}");
        assert_eq!(
            entre_as_faces > 0,
            dobrada,
            "dobra {indice}: {entre_as_faces}"
        );
    }
}

/// L6 (emendas alternadas, M20): com «emendas alternadas», as linhas ímpares emendam do outro lado (ida e volta). Laje de
/// 15 m com traspasse 60 e direção X: as emendas caem na metade direita (11,43 m e 12,03 m) e na esquerda (2,97 m e 3,57 m).
/// Sem alternar, todas cairiam do mesmo lado.
#[test]
fn l6_emendas_de_barras_vizinhas_alternam_pelo_traspasse() {
    let _t = trava();
    let mut host = FakeHost::default();
    let h = criar_elemento(
        &mut host,
        ElementoBim::LajeMacica {
            id: "L6".to_owned(),
            pavimento: "Térreo".to_owned(),
            contorno_xy: vec![[0.0, 0.0], [15.0, 0.0], [15.0, 4.0], [0.0, 4.0]],
            cota_topo: 10.0,
            espessura: 0.20,
            material: MaterialConcreto::padrao(),
        },
    )
    .expect("laje");
    armar(&mut host, h, &[("traspasse", txt("60"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let registro = ler_registro(&host).expect("registro");
    let mut emendas: Vec<f64> = Vec::new();
    for c in registro.conjuntos.iter().filter(|c| {
        let d = direcao_do_conjunto(c);
        mesma_direcao([d[0].abs(), d[1].abs(), d[2].abs()], [1.0, 0.0, 0.0])
    }) {
        for eixo in c.eixos_m(passo()).unwrap_or_default() {
            for p in [eixo.first(), eixo.last()].into_iter().flatten() {
                if p[0] > 0.1 && p[0] < 14.9 {
                    emendas.push(p[0]);
                }
            }
        }
    }
    eprintln!("L6 emendas em x (m): {emendas:?}");
    let a_esquerda = emendas.iter().any(|x| *x < 7.5);
    let a_direita = emendas.iter().any(|x| *x > 7.5);
    assert!(a_esquerda && a_direita, "{emendas:?}");
}

#[test]
fn s1_sapata_sem_arranque_folga_cota_do_fundo_e_dois_conjuntos() {
    let _t = trava();
    let mut host = FakeHost::default();
    let elemento = sapata_s1("S1");
    let h = criar_elemento(&mut host, elemento.clone()).expect("sapata");
    armar(&mut host, h, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let registro = ler_registro(&host).expect("registro");
    let folga = folga_no_solido_minima(&host, &elemento);
    eprintln!("S1 folga = {folga:.12} m");
    assert!(folga >= 0.05 - 1e-6, "{folga}");
    let (zmin, _) = faixa_z(&pontos_do_registro(&registro));
    eprintln!("S1 z mínimo {zmin:.12} m");
    assert!(perto(zmin, 0.05625, 1e-6), "{zmin}");
    assert_eq!(registro.conjuntos.len(), 2);
    for c in &registro.conjuntos {
        assert_eq!((c.aco, c.bitola), (aco_lista::Aco::CA50, Bitola::D12_5));
        eprintln!(
            "S1 conjunto n = {}, direção {:?}",
            c.distribuicao.n,
            direcao_do_conjunto(c)
        );
    }
    // Medido: a direção 1 corre ao longo de X, a 2 ao longo de Y.
    let primeiro = registro.conjuntos.first().expect("direção 1");
    assert!(mesma_direcao(
        direcao_do_conjunto(primeiro),
        [1.0, 0.0, 0.0]
    ));
}

#[test]
fn s1b_direcao_1_da_sapata_e_a_de_x_com_bitola_propria() {
    let _t = trava();
    let mut host = FakeHost::default();
    let h = criar_elemento(&mut host, sapata_s1("S1")).expect("sapata");
    armar(
        &mut host,
        h,
        &[("m_bitola1", opcao(indice_da_bitola(Bitola::D10)))],
    );
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let registro = ler_registro(&host).expect("registro");
    let de_x: Vec<&ConjuntoModelado> = registro
        .conjuntos
        .iter()
        .filter(|c| mesma_direcao(direcao_do_conjunto(c), [1.0, 0.0, 0.0]))
        .collect();
    assert_eq!(de_x.len(), 1);
    assert_eq!(
        de_x.first().map(|c| c.bitola),
        Some(Bitola::D10),
        "direção 1 = Ø10"
    );
}

#[test]
fn s2_sapata_com_pilar_armado_puxa_as_barras_e_arma_os_arranques() {
    let _t = trava();
    let (mut host, s1, _p1) = sapata_com_pilar_armado();
    let campos = janela_de(&mut host, s1);
    assert_eq!(
        host.infos.last().map(String::as_str),
        Some("TRS_ARMAR: arranque preenchido com as barras do pilar P1")
    );
    assert!(escolhido(&campos, "arranque", 1), "arranque Sim");
    assert!(escolhido(
        &campos,
        "p_bitola",
        indice_da_bitola(Bitola::D16)
    ));
    assert_eq!(campos.get("p_n"), Some(&txt("3")));
    assert_eq!(campos.get("p_inter"), Some(&txt("1")));
    assert_eq!(campos.get("p_cobrimento"), Some(&txt("2,5")));
    assert_eq!(campos.get("p_largura"), Some(&txt("40")));
    armar(&mut host, s1, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let registro = ler_registro(&host).expect("registro");
    // Só os arranques da sapata (topo até 1,40 m); o Ø16 do próprio P1 sobe até 3,775 m e fica de fora.
    let arranque = |c: &ConjuntoModelado| {
        c.bitola == Bitola::D16 && faixa_z(&pontos_dos(&registro, |d| d.id == c.id)).1 < 1.5
    };
    let hastes: Vec<&ConjuntoModelado> =
        registro.conjuntos.iter().filter(|c| arranque(c)).collect();
    let n_hastes: u32 = hastes.iter().map(|c| c.distribuicao.n).sum();
    for c in &hastes {
        let eixos = c.eixos_m(passo()).expect("eixo");
        let (zlo, zhi) = faixa_z(&eixos.iter().flatten().copied().collect::<Vec<_>>());
        eprintln!(
            "S2 haste id {} pos {} n {} direção {:?} z {zlo:.6}..{zhi:.6} barras {}",
            c.id,
            c.pos,
            c.distribuicao.n,
            direcao_da_barra(eixos.first().expect("barra")),
            eixos.len()
        );
    }
    assert_eq!(n_hastes, 8, "2·3 + 2·1 arranques");
    assert!(
        registro
            .conjuntos
            .iter()
            .all(|c| c.aco == aco_lista::Aco::CA50)
    );
    let (zmin_haste, zmax_haste) = faixa_z(&pontos_dos(&registro, arranque));
    eprintln!("S2 hastes z mínimo {zmin_haste:.12} m, topo {zmax_haste:.12} m");
    assert!(perto(zmax_haste, 1.40, 1e-6), "{zmax_haste}");
    assert!(perto(zmin_haste, 0.083, 1e-6), "{zmin_haste}");
    let malha = gerar_malha(&sapata_s1("S1")).expect("malha");
    let abaixo = pontos_do_registro(&registro)
        .into_iter()
        .filter(|p| p[2] <= 0.80 + 1e-9);
    let pior = abaixo
        .map(|p| folga_no_solido(&malha, p))
        .fold(f64::INFINITY, f64::min);
    eprintln!("S2 folga mínima abaixo do topo = {pior:.12} m");
    assert!(pior >= 0.025 - 1e-6, "{pior}");
    for p in pontos_do_registro(&registro)
        .into_iter()
        .filter(|p| p[2] > 0.80 + 1e-9)
    {
        assert!(
            p[0].abs() <= 0.20 + 1e-6 && p[1].abs() <= 0.20 + 1e-6,
            "{p:?}"
        );
    }
}

#[test]
fn s3_pilar_deslocado_e_girado_o_centro_das_hastes_e_o_do_pilar() {
    let _t = trava();
    let mut host = FakeHost::default();
    let sapata = ElementoBim::SapataIsolada {
        id: "S3".to_owned(),
        pavimento: "Térreo".to_owned(),
        centro_base: [0.0, 0.0, 0.0],
        largura_x: 3.0,
        largura_y: 3.0,
        altura_base: 0.5,
        altura_pescoco: 0.3,
        topo_x: 1.2,
        topo_y: 1.2,
        material: MaterialConcreto::padrao(),
    };
    let pilar = pilar_sobre_sapata("P3", [0.20, -0.10, 0.80], (0.30, 0.50), 30f64.to_radians());
    let s3 = criar_elemento(&mut host, sapata).expect("sapata");
    criar_elemento(&mut host, pilar.clone()).expect("pilar");
    armar(&mut host, s3, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let registro = ler_registro(&host).expect("registro");
    assert!(registro.conjuntos.iter().all(|c| c.distribuicao.n >= 1));
    let acima = pontos_dos(&registro, |_| true)
        .into_iter()
        .filter(|p| p[2] > 0.81)
        .collect::<Vec<_>>();
    let total = acima.len() as f64;
    let cx = acima.iter().map(|p| p[0]).sum::<f64>() / total;
    let cy = acima.iter().map(|p| p[1]).sum::<f64>() / total;
    eprintln!("S3 centro das hastes = ({cx:.9}, {cy:.9})");
    assert!(
        (cx - 0.20).abs() <= 0.03 && (cy + 0.10).abs() <= 0.03,
        "{cx} {cy}"
    );
    let (s, c) = (30f64.to_radians().sin(), 30f64.to_radians().cos());
    for p in &acima {
        let (dx, dy) = (p[0] - 0.20, p[1] + 0.10);
        let a = dx * c + dy * s;
        let b = -dx * s + dy * c;
        assert!(
            a.abs() <= 0.15 + 1e-6 && b.abs() <= 0.25 + 1e-6,
            "{p:?}: a {a} b {b}"
        );
    }
}

#[test]
fn s4_pilar_sem_armacao_vários_e_nenhum() {
    let _t = trava();
    // Um pilar sem armação: a janela põe o arranque e avisa para conferir as barras.
    let (mut host, s1) = {
        let mut host = FakeHost::default();
        let s1 = criar_elemento(&mut host, sapata_s1("S1")).expect("sapata");
        criar_elemento(
            &mut host,
            pilar_sobre_sapata("P1", [0.0, 0.0, 0.80], (0.40, 0.40), 0.0),
        )
        .expect("pilar");
        (host, s1)
    };
    let campos = janela_de(&mut host, s1);
    assert!(escolhido(&campos, "arranque", 1));
    assert_eq!(
        host.infos.last().map(String::as_str),
        Some(
            "TRS_ARMAR: arranque com as medidas do pilar P1, que ainda não tem armação; confira as barras"
        )
    );
    // Dois pilares: a janela põe arranque «Não» e avisa; com arranque «Sim» forçado, a conta recusa e nada grava.
    criar_elemento(
        &mut host,
        pilar_sobre_sapata("P2", [0.20, 0.0, 0.80], (0.40, 0.40), 0.0),
    )
    .expect("P2");
    host.infos.clear();
    let campos = janela_de(&mut host, s1);
    assert!(escolhido(&campos, "arranque", 0));
    assert_eq!(
        host.infos.last().map(String::as_str),
        Some(
            "TRS_ARMAR: há mais de um pilar sobre a sapata S1; o arranque padrão serve a um pilar só"
        )
    );
    let antes = host.xrecords.clone();
    let entidades = host.doc.entities().count();
    pedir(&mut host, s1, &[("arranque", opcao(1))]);
    assert_eq!(
        host.erros.last().map(String::as_str),
        Some(
            "TRS_ARMAR: há mais de um pilar sobre a sapata; arme com arranque = Não ou deixe um pilar só"
        )
    );
    assert_eq!(host.xrecords, antes);
    assert_eq!(host.doc.entities().count(), entidades);
    // Nenhum pilar: arranque «Não», sem aviso, e a sapata arma com as duas malhas.
    let mut solta = FakeHost::default();
    let s9 = criar_elemento(&mut solta, sapata_s1("S9")).expect("sapata");
    solta.infos.clear();
    let campos = janela_de(&mut solta, s9);
    assert!(escolhido(&campos, "arranque", 0));
    assert!(solta.infos.is_empty(), "{:?}", solta.infos);
    armar(&mut solta, s9, &[]);
    assert!(solta.erros.is_empty(), "{:?}", solta.erros);
    assert_eq!(ler_registro(&solta).expect("registro").conjuntos.len(), 2);
}

#[test]
fn s5_sapata_ja_armada_mostra_os_campos_guardados_e_nao_puxa_de_novo() {
    let _t = trava();
    let (mut host, s1, p1) = sapata_com_pilar_armado();
    armar(&mut host, s1, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    // Muda a armação de P1 (agora 2 por face): a sapata armada não puxa de novo.
    armar(&mut host, p1, &[("long_n", txt("2"))]);
    host.infos.clear();
    guardar_alvo(Instant::now(), s1);
    despachar_janela(&mut host);
    assert!(host.infos.is_empty(), "{:?}", host.infos);
    let janela = host.janela_aberta.take().expect("janela");
    assert_eq!(
        janela.modal_dialog().map(|d| d.title),
        Some("TRSul: rearmar sapata S1".to_owned())
    );
    let campos = mapa_padrao(janela.as_ref());
    assert_eq!(
        campos.get("p_n"),
        Some(&txt("3")),
        "os campos guardados de S1"
    );
    assert!(escolhido(&campos, "arranque", 1));
}

/// Rótulo de `Sobre` para comparar nos testes de `pilar_sobre`.
fn rotulo_sobre(sobre: Sobre<'_>) -> String {
    match sobre {
        Sobre::Nenhum => "nenhum".to_owned(),
        Sobre::Um(pilar) => format!("um {}", pilar.id()),
        Sobre::Varios => "varios".to_owned(),
    }
}

/// S6: `pilar_sobre` sem armação e sem janela. Sapata S1: cota do topo 0,80, topo 0,60 × 0,60 (bordas em ±0,30).
#[test]
fn s6_pilar_sobre_nenhum_um_varios_cota_e_borda_exata() {
    let sapata = sapata_s1("S1");
    let p = |id: &str, base: [f64; 3]| pilar_sobre_sapata(id, base, (0.40, 0.40), 0.0);
    let casos: Vec<(&str, Vec<ElementoBim>, &str)> = vec![
        ("sem pilares", vec![], "nenhum"),
        (
            "um pilar no centro do topo",
            vec![p("P1", [0.0, 0.0, 0.80])],
            "um P1",
        ),
        (
            "dois pilares sobre o topo",
            vec![p("P1", [0.0, 0.0, 0.80]), p("P2", [0.20, 0.0, 0.80])],
            "varios",
        ),
        (
            "um sobre o topo e outro fora do retângulo",
            vec![p("P1", [0.0, 0.0, 0.80]), p("P3", [0.50, 0.0, 0.80])],
            "um P1",
        ),
        (
            "base em z diferente da cota do topo",
            vec![p("P1", [0.0, 0.0, 0.81])],
            "nenhum",
        ),
        (
            "centro na borda exata do topo em x",
            vec![p("P1", [0.30, 0.0, 0.80])],
            "um P1",
        ),
        (
            "centro na borda exata do topo em y",
            vec![p("P1", [0.0, -0.30, 0.80])],
            "um P1",
        ),
        (
            "logo fora da borda do topo em x",
            vec![p("P1", [0.3002, 0.0, 0.80])],
            "nenhum",
        ),
        (
            "logo fora da borda do topo em y",
            vec![p("P1", [0.0, 0.3002, 0.80])],
            "nenhum",
        ),
    ];
    for (nome, pilares, esperado) in casos {
        let obtido = rotulo_sobre(armar_peca::pilar_sobre(&pilares, &sapata));
        assert_eq!(obtido, esperado, "{nome}");
    }
    // Quem não é sapata isolada não tem pilar sobre si.
    let pilar = p("P1", [0.0, 0.0, 0.80]);
    assert_eq!(
        rotulo_sobre(armar_peca::pilar_sobre(
            std::slice::from_ref(&pilar),
            &pilar
        )),
        "nenhum"
    );
}

#[test]
fn m1_muro_padrao_folga_verticais_malha_inferior() {
    let _t = trava();
    let mut host = FakeHost::default();
    let elemento = muro_m1("M1", [0.0, 0.0, 0.0], [6.0, 0.0, 0.0]);
    let h = criar_elemento(&mut host, elemento.clone()).expect("muro");
    armar(&mut host, h, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let folga = folga_no_solido_minima(&host, &elemento);
    eprintln!("M1 folga = {folga:.12} m");
    assert!(folga >= 0.04 - 1e-6, "{folga}");
    let registro = ler_registro(&host).expect("registro");
    // Verticais: Ø12,5 que sobe além de 1 m (a malha da sapata fica abaixo de 0,4 m).
    let verticais: Vec<&ConjuntoModelado> = registro
        .conjuntos
        .iter()
        .filter(|c| c.bitola == Bitola::D12_5)
        .filter(|c| faixa_z(&pontos_dos(&registro, |d| d.id == c.id)).1 > 1.0)
        .collect();
    assert_eq!(verticais.len(), 2, "uma vertical por face");
    let pontos_verticais = pontos_dos(&registro, |c| verticais.iter().any(|v| v.id == c.id));
    let (zmin_v, zmax_v) = faixa_z(&pontos_verticais);
    eprintln!("M1 verticais z mínimo {zmin_v:.12} m, topo {zmax_v:.12} m");
    assert!(perto(zmin_v, 0.06875, 1e-6), "{zmin_v}");
    // Topo do EIXO das verticais: a vertical acompanha a face inclinada (espessura 0,40 → 0,25 em 3,00 m, tan α = 0,025),
    // e o canto da ponta fica a c = 0,04 do coroamento em 3,40. Conta: 3,36 − (Ø12,5 / 2)·tan α = 3,36 − 0,00625 × 0,025
    // = 3,36 − 0,00015625 = 3,35984375 m. Medido em 23/12: 3,359843798805 m (diferença de 5e-8 m, dentro da faixa).
    // Faixa pedida pelo diretor: entre 3,3595 e 3,3600 m.
    eprintln!("M1 topo do eixo das verticais medido = {zmax_v:.12} m");
    assert!((3.3595..=3.3600).contains(&zmax_v), "{zmax_v}");
    let inferior: Vec<[f64; 3]> = pontos_dos(&registro, |c| {
        faixa_z(&pontos_dos(&registro, |d| d.id == c.id)).1 < 0.2
    });
    let (zmin_inf, _) = faixa_z(&inferior);
    eprintln!("M1 malha inferior z mínimo {zmin_inf:.12} m");
    assert!((0.045..=0.0463).contains(&zmin_inf), "{zmin_inf}");
    for c in &registro.conjuntos {
        eprintln!(
            "M1 conjunto bitola {:?}, n = {}, direção {:?}",
            c.bitola,
            c.distribuicao.n,
            direcao_do_conjunto(c)
        );
    }
    // Sapata (malhas da face superior e inferior, tudo abaixo de 0,40 m): transversais Ø12,5 correm ao longo de Y
    // (perpendiculares à parede, que corre em X); longitudinais Ø10, ao longo de X.
    let da_sapata: Vec<&ConjuntoModelado> = registro
        .conjuntos
        .iter()
        .filter(|c| faixa_z(&pontos_dos(&registro, |d| d.id == c.id)).1 < 0.40)
        .collect();
    assert_eq!(
        da_sapata.len(),
        4,
        "malha superior e inferior, duas direções cada"
    );
    for c in da_sapata {
        let esperado = if c.bitola == Bitola::D12_5 {
            [0.0, 1.0, 0.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        // Sentido da barra não importa aqui (o eixo sai de um ponto qualquer do conjunto): compara o valor absoluto.
        let d = direcao_do_conjunto(c);
        let sem_sentido = [d[0].abs(), d[1].abs(), d[2].abs()];
        assert!(
            mesma_direcao(sem_sentido, esperado),
            "{:?}: {d:?}",
            c.bitola
        );
    }
}

/// M8: o pé das verticais sai da face da parede pela medida `pe`. Medido: com pe = 30 cm, o ponto do pé mais afastado
/// do eixo do muro (|y|, abaixo de 0,20 m) fica em 0,455921096313 m; com pe = 20 cm, 10 cm mais perto, em
/// 0,355921096313 m. A diferença tem de ser exatamente 0,10 m (pe é a medida da face, sem ser recalculada).
#[test]
fn m8_pe_das_verticais_sai_pela_medida_do_pe() {
    let _t = trava();
    let mut afastados = Vec::new();
    for pe in ["20", "30"] {
        let mut host = FakeHost::default();
        let h = criar_elemento(&mut host, muro_m1("M8", [0.0, 0.0, 0.0], [6.0, 0.0, 0.0]))
            .expect("muro");
        armar(&mut host, h, &[("pe", txt(pe))]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let registro = ler_registro(&host).expect("registro");
        // Só as verticais (Ø12,5 que sobem além de 1 m): as transversais da sapata correm em Y e teriam |y| de 1 m.
        let verticais: Vec<&ConjuntoModelado> = registro
            .conjuntos
            .iter()
            .filter(|c| c.bitola == Bitola::D12_5)
            .filter(|c| faixa_z(&pontos_dos(&registro, |d| d.id == c.id)).1 > 1.0)
            .collect();
        let pe_pontos = pontos_dos(&registro, |c| verticais.iter().any(|v| v.id == c.id))
            .into_iter()
            .filter(|p| p[2] < 0.2);
        let afastado = pe_pontos.map(|p| p[1].abs()).fold(0.0_f64, f64::max);
        eprintln!("M8 pe {pe} cm: pé mais afastado |y| = {afastado:.12} m");
        afastados.push(afastado);
    }
    let [vinte, trinta] = afastados.as_slice() else {
        panic!("duas medidas: {afastados:?}");
    };
    assert!(perto(*trinta, 0.455921096313, 1e-6), "{trinta}");
    assert!(perto(trinta - vinte, 0.10, 1e-6), "{}", trinta - vinte);
}

#[test]
fn m2_lado_esquerdo_e_o_de_quem_olha_do_inicio_para_o_fim() {
    let _t = trava();
    for (fim, lado) in [([6.0, 0.0, 0.0], 1.0), ([-6.0, 0.0, 0.0], -1.0)] {
        let mut host = FakeHost::default();
        let h = criar_elemento(&mut host, muro_m1("M2", [0.0, 0.0, 0.0], fim)).expect("muro");
        // Só a face esquerda (T+), sem as malhas da sapata: «dir» fica desligada.
        armar(
            &mut host,
            h,
            &[("dir", opcao(1)), ("ss", opcao(1)), ("si", opcao(1))],
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let registro = ler_registro(&host).expect("registro");
        let acima = pontos_do_registro(&registro)
            .into_iter()
            .filter(|p| p[2] > 0.40);
        for p in acima {
            assert!(p[1] * lado > 0.0, "fim {fim:?}: {p:?}");
        }
    }
}

#[test]
fn m3_muro_inclinado_e_girado_em_utm_com_folga() {
    let _t = trava();
    let mut host = FakeHost::default();
    let elemento = muro_m1(
        "M3",
        [650_000.0, 7_000_000.0, 100.0],
        [650_004.0, 7_000_003.0, 100.5],
    );
    let h = criar_elemento(&mut host, elemento.clone()).expect("muro");
    armar(&mut host, h, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let folga = folga_no_solido_minima(&host, &elemento);
    eprintln!("M3 folga = {folga:.12} m");
    assert!(folga >= 0.04 - 1e-6, "{folga}");
}

#[test]
fn m4_recusas_do_muro_nao_gravam_nada() {
    let _t = trava();
    let mut host = FakeHost::default();
    let topo_grosso = criar_elemento(&mut host, {
        let mut e = muro_m1("M4", [0.0, 0.0, 0.0], [6.0, 0.0, 0.0]);
        if let ElementoBim::MuroArrimo { espessura_topo, .. } = &mut e {
            *espessura_topo = 0.50;
        }
        e
    })
    .expect("muro");
    let sem_faces =
        criar_elemento(&mut host, muro_m1("M5", [0.0, 5.0, 0.0], [6.0, 5.0, 0.0])).expect("muro");
    // Sapata de 0,12 m: o pé da vertical (7,5 cm) não cabe abaixo da malha superior (12 − 4 − 2,25 = 5,75 cm).
    let fina = criar_elemento(&mut host, {
        let mut e = muro_m1("M6", [0.0, 10.0, 0.0], [6.0, 10.0, 0.0]);
        if let ElementoBim::MuroArrimo {
            espessura_sapata, ..
        } = &mut e
        {
            *espessura_sapata = 0.12;
        }
        e
    })
    .expect("muro");
    // Positivo: sapata de 0,15 m cabe (o pé a 7,5 cm fica abaixo da malha superior a 8,75 cm).
    let sapata_15 = criar_elemento(&mut host, {
        let mut e = muro_m1("M7", [0.0, 15.0, 0.0], [6.0, 15.0, 0.0]);
        if let ElementoBim::MuroArrimo {
            espessura_sapata, ..
        } = &mut e
        {
            *espessura_sapata = 0.15;
        }
        e
    })
    .expect("muro");
    let antes = host.xrecords.clone();
    let entidades = host.doc.entities().count();
    let casos: Vec<Caso> = vec![
        (
            topo_grosso,
            "TRS_ARMAR: muro com o topo mais grosso que a base não tem armação padrão",
            vec![],
        ),
        (
            sem_faces,
            "TRS_ARMAR: ligue ao menos uma face da parede",
            vec![("esq", opcao(1)), ("dir", opcao(1))],
        ),
        (
            fina,
            "TRS_ARMAR: as barras não cabem na peça: confira cobrimento, bitolas, pé, espera e a altura da sapata",
            vec![],
        ),
    ];
    for (handle, esperado, pares) in casos {
        host.erros.clear();
        let aceito = pedir(&mut host, handle, &pares);
        let erro = host.erros.last().cloned().unwrap_or_default();
        eprintln!("M4 caso {handle:?}: aceito = {aceito}, erro = «{erro}»");
        assert_eq!(erro, esperado);
    }
    assert_eq!(host.xrecords, antes);
    assert_eq!(host.doc.entities().count(), entidades);
    // Positivo: a sapata de 0,15 m é aceita e grava conjuntos (8 na rodada 1: as verticais e a malha da sapata).
    host.erros.clear();
    assert!(pedir(&mut host, sapata_15, &[]));
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(!ler_registro(&host).expect("registro").conjuntos.is_empty());
}

#[test]
fn g1_rearmar_laje_troca_a_linha_sem_duplicar() {
    let _t = trava();
    let mut host = FakeHost::default();
    let h = criar_elemento(&mut host, laje_l1("L1")).expect("laje");
    armar(&mut host, h, &[]);
    let linha = armar_dwg::ler(&host).expect("lê").legiveis;
    let id_linha = linha.first().map(|p| p.id).expect("uma armação");
    armar(&mut host, h, &[("inf_esp1", txt("12"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(
        host.infos.last().map(|m| m.contains("laje L1 rearmada: ")),
        Some(true),
        "{:?}",
        host.infos
    );
    let lido = armar_dwg::ler(&host).expect("lê");
    let [unica] = lido.legiveis.as_slice() else {
        panic!("uma linha só: {:?}", lido.legiveis);
    };
    assert_eq!(unica.id, id_linha, "mesmo id");
    assert_eq!(
        total_de_barras_no_desenho(&host) as u32,
        barras_do_registro(&host)
    );
}

#[test]
fn g1_janela_lembra_por_tipo_e_sapata_nao_herda_da_laje() {
    let _t = trava();
    let mut host = FakeHost::default();
    let l1 = criar_elemento(&mut host, laje_l1("L1")).expect("laje");
    armar(&mut host, l1, &[("cobrimento", txt("2,5"))]);
    let s1 = criar_elemento(&mut host, sapata_s1("S1")).expect("sapata");
    assert_eq!(
        padrao_na_janela(&mut host, s1, "cobrimento").as_deref(),
        Some("5"),
        "tabela, não a laje"
    );
    armar(&mut host, s1, &[("cobrimento", txt("7"))]);
    let l2 = criar_elemento(&mut host, {
        let mut e = laje_l1("L2");
        if let ElementoBim::LajeMacica { contorno_xy, .. } = &mut e {
            for p in contorno_xy.iter_mut() {
                p[0] += 20.0;
            }
        }
        e
    })
    .expect("laje 2");
    assert_eq!(
        padrao_na_janela(&mut host, l2, "cobrimento").as_deref(),
        Some("2,5"),
        "a última laje"
    );
    let s2 = criar_elemento(&mut host, {
        let mut e = sapata_s1("S2");
        if let ElementoBim::SapataIsolada { centro_base, .. } = &mut e {
            centro_base[0] = 10.0;
        }
        e
    })
    .expect("sapata 2");
    assert_eq!(
        padrao_na_janela(&mut host, s2, "cobrimento").as_deref(),
        Some("7"),
        "a última sapata"
    );
}

#[test]
fn g1_apagar_por_solido_e_por_barra_nos_tres_tipos() {
    let _t = trava();
    let mut host = FakeHost::default();
    let l1 = criar_elemento(&mut host, laje_l1("L1")).expect("laje");
    let s1 = criar_elemento(&mut host, sapata_s1("S1")).expect("sapata");
    let m1 =
        criar_elemento(&mut host, muro_m1("M1", [0.0, 0.0, 0.0], [6.0, 0.0, 0.0])).expect("muro");
    armar(&mut host, l1, &[]);
    armar(&mut host, s1, &[]);
    armar(&mut host, m1, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let lido = armar_dwg::ler(&host).expect("lê");
    let barra_de = |texto: &str| {
        let peca = lido
            .legiveis
            .iter()
            .find(|p| p.origem.texto() == texto)
            .expect("armação");
        barras_do_conjunto(&host, peca.primeiro)[0]
    };
    let (b_sapata, b_muro) = (barra_de("S1"), barra_de("M1"));
    host.set_selection(&[l1]).expect("seleção");
    despachar_apagar(&mut host);
    assert!(
        host.infos
            .last()
            .is_some_and(|m| m.starts_with("TRS_ARMARAPAGAR: 1 armação(ões) apagada(s)"))
    );
    host.set_selection(&[b_sapata]).expect("seleção");
    despachar_apagar(&mut host);
    assert!(
        host.infos
            .last()
            .is_some_and(|m| m.starts_with("TRS_ARMARAPAGAR: 1 armação(ões) apagada(s)"))
    );
    host.set_selection(&[b_muro]).expect("seleção");
    despachar_apagar(&mut host);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(linhas_de_armacao(&host).is_empty());
    assert_eq!(barras_do_registro(&host), 0);
    for h in [l1, s1, m1] {
        assert!(
            host.doc.entities().any(|e| e.common().handle == h),
            "o sólido fica"
        );
    }
}

#[test]
fn g1_nomes_de_peca_com_os_tres_tipos_e_clique_em_barra_de_laje() {
    let _t = trava();
    let mut host = FakeHost::default();
    let l1 = criar_elemento(&mut host, laje_l1("L1")).expect("laje");
    let s1 = criar_elemento(&mut host, sapata_s1("S1")).expect("sapata");
    let m1 =
        criar_elemento(&mut host, muro_m1("M1", [0.0, 0.0, 0.0], [6.0, 0.0, 0.0])).expect("muro");
    armar(&mut host, l1, &[]);
    armar(&mut host, s1, &[]);
    armar(&mut host, m1, &[]);
    let registro = ler_registro(&host).expect("registro");
    let nomes = nomes_de_peca(&host).expect("nomes");
    let lido = armar_dwg::ler(&host).expect("lê");
    for peca in &lido.legiveis {
        for c in &registro.conjuntos {
            if peca.contem(c.id) {
                assert_eq!(
                    nomes.get(&c.id).map(String::as_str),
                    Some(peca.origem.texto()),
                    "conjunto {}",
                    c.id
                );
            }
        }
    }
    let barra = barras_do_conjunto(&host, lido.legiveis.first().expect("laje").primeiro)[0];
    guardar_alvo(Instant::now(), barra);
    despachar_janela(&mut host);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let janela = host.janela_aberta.take().expect("janela da laje");
    assert_eq!(
        janela.modal_dialog().map(|d| d.title),
        Some("TRSul: rearmar laje L1".to_owned())
    );
}

#[test]
fn g2_face_desligada_nao_valida_os_campos_dela() {
    let _t = trava();
    let mut host = FakeHost::default();
    let h = criar_elemento(&mut host, laje_l1("L1")).expect("laje");
    armar(&mut host, h, &[("sup", opcao(1)), ("sup_esp1", txt("abc"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(ler_registro(&host).expect("registro").conjuntos.len(), 2);
}

#[test]
fn p1_viga_com_50_cm_livres_em_utm_e_aceita_em_qualquer_direcao() {
    let _t = trava();
    for k in 0..20 {
        let mut host = FakeHost::default();
        let angulo = f64::from(k) * 0.31;
        let inicio = [650_000.0, 7_000_000.0, 3.0];
        let fim = [
            inicio[0] + 0.56 * angulo.cos(),
            inicio[1] + 0.56 * angulo.sin(),
            3.0,
        ];
        let h = criar_viga(&mut host, "V1", inicio, fim);
        armar(&mut host, h, &[]);
        assert!(host.erros.is_empty(), "direção {k}: {:?}", host.erros);
    }
}

/// Testes sugeridos pela 2ª revisão (m2): ramos do código da rodada 2 que ficaram sem teste.
/// I2: a linha ilegível de P10 não trava P1; e basta UM conjunto da faixa ainda no registro para recusar.
#[test]
fn s1_linha_ilegivel_de_outra_peca_e_faixa_parcial() {
    let _t = trava();
    let (mut host, p1) = com_p1_armado();
    host.xrecords.get_mut(NOME_PECAS).expect("linhas")[1] =
        XRecordEntry::string(1, "A|1|B:P10|pilar||1-3|versão futura".to_owned());
    assert!(pedir(&mut host, p1, &[]), "{:?}", host.erros);

    let (mut host, p1) = com_p1_armado();
    host.xrecords.get_mut(NOME_PECAS).expect("linhas")[1] =
        XRecordEntry::string(1, "A|1|B:P1|pilar||1-3|versão futura".to_owned());
    let barra = barras_do_conjunto(&host, 1)[0];
    host.set_selection(&[barra]).expect("seleção");
    crate::conjunto_apagar::despachar(&mut host);
    assert_eq!(ler_registro(&host).expect("registro").conjuntos.len(), 2);
    assert!(!pedir(&mut host, p1, &[]), "restam os conjuntos 2 e 3");
    assert!(host.erros.last().is_some_and(|m| m.contains("não se lê")));
}

/// I3 na gravação: o retrocesso que não tira as barras novas mudou o desenho, e a mensagem manda desfazer.
#[test]
fn s2_barras_novas_que_ficaram_pedem_desfazer() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar_pilar(&mut host, "P1");
    host.falha_create = true;
    host.falha_remocao = true;
    armar(&mut host, p1, &[]);
    assert_eq!(total_de_barras_no_desenho(&host), 25);
    let erro = host.erros.last().cloned().unwrap_or_default();
    assert!(erro.contains("25 barra(s) ficaram"), "{erro}");
    assert!(erro.ends_with(malha::HINT_UNDO), "{erro}");
}

/// I3 e m3 no apagar, com as barras já fora do desenho: só o registro pode mudar. Se ele falha, nada mudou; se é a linha
/// que falha, o registro já mudou.
#[test]
fn s3_apagar_sem_barra_no_desenho_e_xrecord_que_falha() {
    let _t = trava();
    for (nome, mudou) in [(conjunto_dwg::NOME_CONJUNTOS, false), (NOME_PECAS, true)] {
        let (mut host, p1) = com_p1_armado();
        for id in [1, 2, 3] {
            for barra in barras_do_conjunto(&host, id) {
                host.doc.remove_entity(barra);
            }
        }
        host.falha_update = Some(nome.to_owned());
        host.set_selection(&[p1]).expect("seleção");
        despachar_apagar(&mut host);
        let erro = host.erros.last().cloned().unwrap_or_default();
        let fim = if mudou {
            malha::HINT_UNDO
        } else {
            "; nada mudou"
        };
        assert!(erro.ends_with(fim), "{nome}: {erro}");
        assert_eq!(host.sujo, mudou, "{nome}");
    }
}

/// m2: o limite é em unidades UTF-16 (nem caracteres, nem bytes).
#[test]
fn s4_limite_da_linha_e_em_utf16() {
    let _t = trava();
    // 35 000 «é»: 35 000 unidades e 70 000 bytes: cabe. 31 000 «𝟗» (fora do plano básico): 62 000 unidades: não cabe.
    for (texto, cabe) in [("é".repeat(35_000), true), ("𝟗".repeat(31_000), false)] {
        let mut host = FakeHost::default();
        let p1 = criar_pilar(&mut host, "P1");
        armar(&mut host, p1, &[("zona_ini_esp", txt(&texto))]);
        assert_eq!(host.erros.is_empty(), cabe, "{:?}", host.erros.last());
        assert_eq!(linhas_de_armacao(&host).len(), usize::from(cabe));
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Revisão da Parte 6C2 (Opus), rodada 3: testes sem ramo descoberto. v1 a v10 passam desde a entrega; w1 a w5 e os m4
// falhavam antes da correção, e passam agora.
// ---------------------------------------------------------------------------------------------------------------------

/// Mapa da janela a partir de pares (sem os padrões: campo esquecido vira erro ou padrão errado, e aparece).
fn mapa_de_pares(pares: &[(&str, DialogValue)]) -> HashMap<String, DialogValue> {
    pares
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect()
}

/// Escolha de bitola pelo índice da lista.
fn bit(bitola: Bitola) -> DialogValue {
    opcao(indice_da_bitola(bitola))
}

/// Direção de malha esperada.
fn direcao(bitola: Bitola, esp: f64, traspasse_cm: Option<f64>) -> aco_lista::malha::DirecaoMalha {
    aco_lista::malha::DirecaoMalha {
        bitola,
        regra: aco_lista::encosto::RegraDistribuicao::Espacamento(esp),
        traspasse_cm,
    }
}

/// Face de malha esperada: a direção 1 por fora, sem dobra em abertura e com a perna até a outra face.
fn face(
    d1: aco_lista::malha::DirecaoMalha,
    d2: aco_lista::malha::DirecaoMalha,
    dobra: bool,
) -> aco_lista::peca_malha::MalhaDeFace {
    aco_lista::peca_malha::MalhaDeFace {
        direcao_1: d1,
        direcao_2: Some(d2),
        externa_e_a_2: false,
        dobra_na_borda: dobra,
        dobra_na_abertura: false,
        perna_cm: None,
    }
}

/// Laje: cada campo no seu lugar do pedido, com valores todos diferentes; e as duas pontas do traspasse.
#[test]
fn v1_laje_cada_campo_vai_para_o_seu_lugar() {
    let pares = |traspasse: &str| {
        vec![
            ("aco", opcao(1)),
            ("cobrimento", txt("2,5")),
            ("angulo", txt("30")),
            ("inf", opcao(0)),
            ("inf_bitola1", bit(Bitola::D6_3)),
            ("inf_esp1", txt("11")),
            ("inf_bitola2", bit(Bitola::D8)),
            ("inf_esp2", txt("12")),
            ("sup", opcao(0)),
            ("sup_bitola1", bit(Bitola::D10)),
            ("sup_esp1", txt("13")),
            ("sup_bitola2", bit(Bitola::D12_5)),
            ("sup_esp2", txt("14")),
            ("dobra", opcao(1)),
            ("traspasse", txt(traspasse)),
        ]
    };
    let pedido = armar_peca::pedido_laje(&mapa_de_pares(&pares("55"))).expect("laje");
    let t = Some(55.0);
    assert_eq!(
        pedido,
        aco_lista::peca_malha::PedidoLaje {
            aco: aco_lista::Aco::CA60,
            cobrimento_cm: 2.5,
            angulo_rad: Some(30f64.to_radians()),
            comprimento_minimo_cm: 30.0,
            emendas_alternadas: true,
            face_do_contorno: Some(face(
                direcao(Bitola::D6_3, 11.0, t),
                direcao(Bitola::D8, 12.0, t),
                true
            )),
            face_oposta: Some(face(
                direcao(Bitola::D10, 13.0, t),
                direcao(Bitola::D12_5, 14.0, t),
                true
            )),
        }
    );
    let sem = armar_peca::pedido_laje(&mapa_de_pares(&pares("0"))).expect("sem emenda");
    assert_eq!(
        sem.face_do_contorno.map(|f| f.direcao_1.traspasse_cm),
        Some(None)
    );
    assert_eq!(
        armar_peca::pedido_laje(&mapa_de_pares(&pares("-5"))).expect_err("negativo"),
        "TRS_ARMAR: Traspasse das emendas (cm; vazio = calcular pela bitola e pelo fck; 0 = não emendar): o valor não pode ser negativo"
    );
}

/// O ângulo gira a direção 1 no sentido anti-horário a partir de X, no desenho (laje mais comprida em Y).
#[test]
fn v2_laje_com_angulo_corre_na_direcao_digitada() {
    let _t = trava();
    for graus in [0.0, 30.0] {
        let mut host = FakeHost::default();
        let mut e = laje_l1("L1");
        if let ElementoBim::LajeMacica { contorno_xy, .. } = &mut e {
            *contorno_xy = vec![[0.0, 0.0], [4.0, 0.0], [4.0, 7.0], [0.0, 7.0]];
        }
        let h = criar_elemento(&mut host, e).expect("laje");
        armar(
            &mut host,
            h,
            &[
                ("angulo", txt(&graus.to_string())),
                ("inf_bitola1", bit(Bitola::D8)),
                ("sup", opcao(1)),
            ],
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let registro = ler_registro(&host).expect("registro");
        let (s, c) = f64::to_radians(graus).sin_cos();
        for conjunto in &registro.conjuntos {
            let alvo = if conjunto.bitola == Bitola::D8 {
                [c, s, 0.0]
            } else {
                [-s, c, 0.0]
            };
            let d = dot(direcao_do_conjunto(conjunto), alvo).abs();
            assert!(perto(d, 1.0, 1e-9), "{graus}: {:?}", conjunto.bitola);
        }
    }
}

/// Sapata: as seis medidas em cm, cada uma no seu lugar.
#[test]
fn v3_sapata_e_muro_medidas_no_lugar() {
    let sapata = ElementoBim::SapataIsolada {
        id: "S1".to_owned(),
        pavimento: "Térreo".to_owned(),
        centro_base: [1.0, 2.0, 3.0],
        largura_x: 2.5,
        largura_y: 1.5,
        altura_base: 0.5,
        altura_pescoco: 0.25,
        topo_x: 1.0,
        topo_y: 0.75,
        material: MaterialConcreto::padrao(),
    };
    let (medidas, pose) = armar_peca::sapata_da_peca(&sapata).expect("sapata");
    assert_eq!(
        medidas,
        aco_lista::peca_malha::Sapata {
            largura_x_cm: 250.0,
            largura_y_cm: 150.0,
            altura_bloco_cm: 50.0,
            altura_pescoco_cm: 25.0,
            topo_x_cm: 100.0,
            topo_y_cm: 75.0,
        }
    );
    let origem = pose.origem_m.iter().zip([1.0, 2.0, 3.0]);
    assert!(origem.into_iter().all(|(a, b)| perto(*a, b, 1e-12)));
    // Muro inclinado: o comprimento é o do eixo (5 m), não o da planta (4 m).
    let (muro, _) = armar_peca::muro_da_peca(&muro_m1("M1", [0.0; 3], [4.0, 0.0, 3.0]))
        .expect("muro")
        .expect("eixo");
    assert!(perto(muro.parede.comprimento_cm, 500.0, 1e-9));
    // Topo igual à base tem armação padrão; só o topo mais grosso é recusado.
    let mut reto = muro_m1("M2", [0.0; 3], [6.0, 0.0, 0.0]);
    if let ElementoBim::MuroArrimo { espessura_topo, .. } = &mut reto {
        *espessura_topo = 0.40;
    }
    assert!(armar_peca::muro_da_peca(&reto).expect("muro").is_ok());
}

/// Sapata com arranque sem pilar no projeto: cada campo aparece no desenho (valores todos diferentes dos padrões).
#[test]
fn v4_sapata_cada_campo_aparece_na_armacao() {
    use aco_lista::Aco;
    let _t = trava();
    let mut host = FakeHost::default();
    let mut e = sapata_s1("S1");
    if let ElementoBim::SapataIsolada { topo_x, topo_y, .. } = &mut e {
        (*topo_x, *topo_y) = (0.9, 0.5);
    }
    let h = criar_elemento(&mut host, e).expect("sapata");
    armar(
        &mut host,
        h,
        &[
            ("cobrimento", txt("4")),
            ("m_bitola1", bit(Bitola::D8)),
            ("m_esp1", txt("11")),
            ("m_bitola2", bit(Bitola::D10)),
            ("m_esp2", txt("19")),
            ("m_dobra", opcao(1)),
            ("arranque", opcao(1)),
            ("p_largura", txt("80")),
            ("p_profundidade", txt("30")),
            ("p_cobrimento", txt("2,5")),
            ("p_bitola", bit(Bitola::D16)),
            ("p_n", txt("4")),
            ("p_inter", txt("0")),
            ("p_estribo_aco", opcao(1)),
            ("p_estribo_bitola", bit(Bitola::D5)),
            ("p_estribos", txt("3")),
            ("pe", txt("25")),
            ("espera", txt("45")),
        ],
    );
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let registro = ler_registro(&host).expect("registro");
    // Malha: direção 1 em X com Ø8 a cada 11 cm, direção 2 em Y com Ø10 a cada 19 cm, e as pernas a 4 cm do topo do bloco.
    for (bitola, eixo, esp) in [
        (Bitola::D8, [1.0, 0.0, 0.0], 11.0),
        (Bitola::D10, [0.0, 1.0, 0.0], 19.0),
    ] {
        let malha = conjuntos_de(&registro, bitola, UsoDobra::Barra);
        let [conjunto] = malha.as_slice() else {
            panic!("um conjunto {bitola:?}: {}", malha.len());
        };
        assert!(perto(
            dot(direcao_do_conjunto(conjunto), eixo).abs(),
            1.0,
            1e-9
        ));
        let livre: f64 = 200.0 - 2.0 * 4.0 - bitola.diametro_cm();
        let passo_cm = livre / (livre / esp).ceil();
        assert!(
            perto(conjunto.distribuicao.passo_cm, passo_cm, 1e-6),
            "{bitola:?}: {}",
            conjunto.distribuicao.passo_cm
        );
        let (_, topo) = faixa_z(&pontos_dos(&registro, |c| c.id == conjunto.id));
        assert!(perto(topo, 0.46, 1e-6), "{bitola:?}: perna até {topo}");
    }
    // Arranques: 2 × 4 Ø16 em CA-50, espera de 45 cm, pé de 25 cm.
    let hastes = conjuntos_de(&registro, Bitola::D16, UsoDobra::Barra);
    assert_eq!(hastes.iter().map(|c| c.distribuicao.n).sum::<u32>(), 8);
    assert!(hastes.iter().all(|c| c.aco == Aco::CA50));
    let pontos = pontos_dos(&registro, |c| c.bitola == Bitola::D16);
    assert!(perto(faixa_z(&pontos).1, 0.80 + 0.45, 1e-6));
    // Face da barra do pilar: 15 − 2,5 − 0,5 = 12 cm; eixo da haste, um Ø para dentro: 12 − 0,8 − 1,6 = 9,6 cm. O pé vai
    // para fora 25 − 0,8 cm.
    let ponta = pontos.iter().map(|p| p[1].abs()).fold(0.0_f64, f64::max);
    assert!(
        perto(ponta, 0.096 + 0.25 - 0.008, 1e-6),
        "ponta do pé {ponta}"
    );
    // Estribos: três Ø5 em CA-60, com 80 − 2 × 2,5 cm por fora.
    let estribos = conjuntos_de(&registro, Bitola::D5, UsoDobra::Estribo);
    let [estribo] = estribos.as_slice() else {
        panic!("um conjunto de estribos: {}", estribos.len());
    };
    assert_eq!((estribo.aco, estribo.distribuicao.n), (Aco::CA60, 3));
    let meia = pontos_dos(&registro, |c| c.id == estribo.id)
        .iter()
        .map(|p| p[0].abs())
        .fold(0.0_f64, f64::max);
    assert!(perto(meia, 0.40 - 0.025 - 0.0025, 1e-6), "{meia}");
}

/// Com arranque «Não» os campos do pilar não são lidos; com «Sim», são (e o mínimo é 2 barras por face).
#[test]
fn v5_campos_do_pilar_so_valem_com_arranque() {
    let _t = trava();
    let mut host = FakeHost::default();
    let h = criar_elemento(&mut host, sapata_s1("S1")).expect("sapata");
    armar(&mut host, h, &[("p_n", txt("1")), ("espera", txt("abc"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    armar(&mut host, h, &[("arranque", opcao(1)), ("p_n", txt("1"))]);
    assert_eq!(
        host.erros.last().map(String::as_str),
        Some(
            "TRS_ARMAR: Pilar: barras em cada face perpendicular à profundidade (inclui os cantos): use um número inteiro de 2 a 10000"
        )
    );
}

/// Padrões da sapata nova: o topo da sapata sem pilar; as medidas e os estribos do pilar armado (seção não quadrada).
#[test]
fn v6_padroes_da_sapata_com_e_sem_pilar() {
    let _t = trava();
    let mut host = FakeHost::default();
    let mut e = sapata_s1("S1");
    if let ElementoBim::SapataIsolada { topo_x, topo_y, .. } = &mut e {
        (*topo_x, *topo_y) = (0.9, 0.7);
    }
    let s1 = criar_elemento(&mut host, e).expect("sapata");
    let campos = janela_de(&mut host, s1);
    assert_eq!(campos.get("p_largura"), Some(&txt("90")));
    assert_eq!(campos.get("p_profundidade"), Some(&txt("70")));
    let p1 = criar_elemento(
        &mut host,
        pilar_sobre_sapata("P1", [0.0, 0.0, 0.80], (0.30, 0.50), 0.0),
    )
    .expect("pilar");
    armar(
        &mut host,
        p1,
        &[
            ("estribo_aco", opcao(1)),
            ("estribo_bitola", bit(Bitola::D8)),
        ],
    );
    let campos = janela_de(&mut host, s1);
    assert_eq!(campos.get("p_largura"), Some(&txt("30")));
    assert_eq!(campos.get("p_profundidade"), Some(&txt("50")));
    assert!(escolhido(&campos, "p_estribo_aco", 1));
    assert!(escolhido(
        &campos,
        "p_estribo_bitola",
        indice_da_bitola(Bitola::D8)
    ));
    // Um 2º pilar desliga o arranque, mesmo quando a última sapata do desenho tinha arranque.
    armar(&mut host, s1, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let mut outra = sapata_s1("S2");
    if let ElementoBim::SapataIsolada { centro_base, .. } = &mut outra {
        centro_base[0] = 10.0;
    }
    let s2 = criar_elemento(&mut host, outra).expect("S2");
    for (id, x) in [("P2", 9.85), ("P3", 10.15)] {
        criar_elemento(
            &mut host,
            pilar_sobre_sapata(id, [x, 0.0, 0.80], (0.20, 0.20), 0.0),
        )
        .expect("pilar");
    }
    assert!(escolhido(&janela_de(&mut host, s2), "arranque", 0));
}

/// A armação de quando P1 era viga não conta como armação do pilar P1.
#[test]
fn v7_armacao_de_outro_tipo_nao_enche_o_arranque() {
    let _t = trava();
    let mut host = FakeHost::default();
    let s1 = criar_elemento(&mut host, sapata_s1("S1")).expect("sapata");
    let v = criar_viga(&mut host, "P1", [0.0, 9.0, 3.0], [5.0, 9.0, 3.0]);
    armar(&mut host, v, &[("cobrimento", txt("2"))]);
    criar_elemento(
        &mut host,
        pilar_sobre_sapata("P1", [0.0, 0.0, 0.80], (0.40, 0.40), 0.0),
    )
    .expect("pilar com o id da viga");
    let campos = janela_de(&mut host, s1);
    assert_eq!(campos.get("p_cobrimento"), Some(&txt("4,5")));
    assert!(
        host.infos
            .last()
            .is_some_and(|m| m.ends_with("ainda não tem armação; confira as barras")),
        "{:?}",
        host.infos.last()
    );
}

/// Muro: cada campo no seu lugar do pedido, com valores todos diferentes; e a malha desligada fora do pedido.
#[test]
fn v8_muro_cada_campo_vai_para_o_seu_lugar() {
    let mut pares = vec![
        ("aco", opcao(1)),
        ("cobrimento", txt("3,5")),
        ("esq", opcao(0)),
        ("esq_v_bitola", bit(Bitola::D6_3)),
        ("esq_v_esp", txt("11")),
        ("esq_h_bitola", bit(Bitola::D8)),
        ("esq_h_esp", txt("12")),
        ("dir", opcao(0)),
        ("dir_v_bitola", bit(Bitola::D10)),
        ("dir_v_esp", txt("13")),
        ("dir_h_bitola", bit(Bitola::D12_5)),
        ("dir_h_esp", txt("14")),
        ("pe", txt("27")),
        ("ss", opcao(0)),
        ("ss_t_bitola", bit(Bitola::D16)),
        ("ss_t_esp", txt("16")),
        ("ss_l_bitola", bit(Bitola::D8)),
        ("ss_l_esp", txt("17")),
        ("si", opcao(0)),
        ("si_t_bitola", bit(Bitola::D20)),
        ("si_t_esp", txt("18")),
        ("si_l_bitola", bit(Bitola::D10)),
        ("si_l_esp", txt("19")),
        ("traspasse", txt("55")),
    ];
    let t = Some(55.0);
    let parede = |v: Bitola, ev: f64, h: Bitola, eh: f64| aco_lista::peca_malha::FaceDaParede {
        vertical: v,
        espacamento_vertical_cm: ev,
        horizontal: h,
        regra_horizontal: aco_lista::encosto::RegraDistribuicao::Espacamento(eh),
        traspasse_horizontal_cm: t,
        pe_cm: Some(27.0),
    };
    let mut esperado = aco_lista::peca_malha::PedidoMuro {
        aco: aco_lista::Aco::CA60,
        cobrimento_cm: 3.5,
        comprimento_minimo_cm: 30.0,
        emendas_alternadas: true,
        face_mais: Some(parede(Bitola::D6_3, 11.0, Bitola::D8, 12.0)),
        face_menos: Some(parede(Bitola::D10, 13.0, Bitola::D12_5, 14.0)),
        sapata_superior: Some(face(
            direcao(Bitola::D16, 16.0, t),
            direcao(Bitola::D8, 17.0, t),
            false,
        )),
        sapata_inferior: Some(face(
            direcao(Bitola::D20, 18.0, t),
            direcao(Bitola::D10, 19.0, t),
            false,
        )),
    };
    assert_eq!(
        armar_peca::pedido_muro(&mapa_de_pares(&pares)),
        Ok(esperado)
    );
    // Malha superior desligada: some do pedido, e os campos dela não são lidos.
    pares.retain(|(k, _)| !k.starts_with("ss"));
    pares.extend([("ss", opcao(1)), ("ss_t_esp", txt("abc"))]);
    esperado.sapata_superior = None;
    assert_eq!(
        armar_peca::pedido_muro(&mapa_de_pares(&pares)),
        Ok(esperado)
    );
}

/// Padrões das três tabelas (id = padrão; escolha pelo índice, bitola pelo índice da lista) e o texto das opções.
#[test]
fn v9_tabelas_e_opcoes_das_tres_janelas() {
    use crate::armar_peca::Controle;
    let tabela = |tipo: TipoArmacao| {
        armar_peca::campos_do(tipo)
            .into_iter()
            .map(|c| match c.controle {
                Controle::Texto { padrao } => format!("{}={padrao}", c.id),
                Controle::Escolha { opcoes, padrao } => {
                    let textos = opcoes_texto(opcoes);
                    format!(
                        "{}={}",
                        c.id,
                        textos.get(padrao).cloned().unwrap_or_default()
                    )
                }
            })
            .collect::<Vec<_>>()
            .join("; ")
    };
    assert_eq!(
        tabela(TipoArmacao::Laje),
        "aco=CA-50; cobrimento=3; angulo=0; inf=Sim; inf_bitola1=Ø10 mm; inf_esp1=15; inf_bitola2=Ø10 mm; inf_esp2=15; sup=Sim; sup_bitola1=Ø10 mm; sup_esp1=15; sup_bitola2=Ø10 mm; sup_esp2=15; dobra=Retas; fck=25; traspasse="
    );
    assert_eq!(
        tabela(TipoArmacao::Sapata),
        "aco=CA-50; cobrimento=5; m_bitola1=Ø12,5 mm; m_esp1=15; m_bitola2=Ø12,5 mm; m_esp2=15; m_dobra=Dobradas a 90° para cima; arranque=Não; p_largura=30; p_profundidade=30; p_cobrimento=4,5; p_bitola=Ø12,5 mm; p_n=2; p_inter=0; p_estribo_aco=CA-50; p_estribo_bitola=Ø6,3 mm; p_estribos=2; pe=30; espera=60"
    );
    assert_eq!(
        tabela(TipoArmacao::Muro),
        "aco=CA-50; cobrimento=4; esq=Sim; esq_v_bitola=Ø12,5 mm; esq_v_esp=15; esq_h_bitola=Ø10 mm; esq_h_esp=20; dir=Sim; dir_v_bitola=Ø12,5 mm; dir_v_esp=15; dir_h_bitola=Ø10 mm; dir_h_esp=20; pe=30; ss=Sim; ss_t_bitola=Ø12,5 mm; ss_t_esp=15; ss_l_bitola=Ø10 mm; ss_l_esp=20; si=Sim; si_t_bitola=Ø12,5 mm; si_t_esp=15; si_l_bitola=Ø10 mm; si_l_esp=20; fck=25; traspasse="
    );
}

/// Textos dos erros da biblioteca que se alcançam pela janela, nada gravado, e a concordância do muro.
#[test]
fn v10_textos_dos_erros_e_concordancia_do_muro() {
    let _t = trava();
    let mut host = FakeHost::default();
    let mut fina = laje_l1("L1");
    if let ElementoBim::LajeMacica { espessura, .. } = &mut fina {
        *espessura = 0.08;
    }
    let l1 = criar_elemento(&mut host, fina).expect("laje");
    let s1 = criar_elemento(&mut host, sapata_s1("S1")).expect("sapata");
    let m1 =
        criar_elemento(&mut host, muro_m1("M1", [0.0, 9.0, 0.0], [6.0, 9.0, 0.0])).expect("muro");
    let sim = ("arranque", opcao(1));
    let casos: Vec<Caso> = vec![
        (
            l1,
            "TRS_ARMAR: a espessura da peça não comporta as camadas de barras com esse cobrimento: diminua bitolas ou cobrimento, ou arme uma face só",
            vec![],
        ),
        (
            s1,
            "TRS_ARMAR: o pilar não cabe no topo da sapata",
            vec![sim.clone(), ("p_largura", txt("100"))],
        ),
        (
            s1,
            "TRS_ARMAR: o pé do arranque ou da vertical sai da sapata: diminua o pé (pilar na borda da sapata não tem arranque padrão)",
            vec![sim, ("pe", txt("90"))],
        ),
        (
            s1,
            "TRS_ARMAR: armadura de área: a espessura não comporta as duas camadas de barras",
            vec![("cobrimento", txt("30"))],
        ),
    ];
    for (handle, esperado, pares) in casos {
        armar(&mut host, handle, &pares);
        assert_eq!(host.erros.last().map(String::as_str), Some(esperado));
        assert!(linhas_de_armacao(&host).is_empty());
    }
    armar(&mut host, m1, &[]);
    armar(&mut host, m1, &[]);
    let muros: Vec<&String> = host
        .infos
        .iter()
        .filter(|m| m.starts_with("TRS_ARMAR: "))
        .collect();
    assert!(
        muros[0].starts_with("TRS_ARMAR: muro M1 armado: 8 conjunto(s), 218 barra(s), "),
        "{muros:?}"
    );
    assert!(muros[1].starts_with("TRS_ARMAR: muro M1 rearmado: "));
}

// ---------------------------------------------------------------------------------------------------------------------
// Revisão da Parte 6C2 (Opus), rodada 3: os achados I1, I2, m2 e m3. FALHAM antes da correção; passam com ela.
// ---------------------------------------------------------------------------------------------------------------------

/// I1: a sapata nova sem pilar não herda o arranque nem a seção do pilar da última sapata; os outros campos lembrados, sim.
#[test]
fn w1_sapata_nova_sem_pilar_nao_herda_o_arranque_da_ultima() {
    let _t = trava();
    let mut host = FakeHost::default();
    let s1 = criar_elemento(&mut host, sapata_s1("S1")).expect("S1");
    criar_elemento(
        &mut host,
        pilar_sobre_sapata("P1", [0.0, 0.0, 0.80], (0.20, 0.30), 0.0),
    )
    .expect("P1");
    armar(&mut host, s1, &[("cobrimento", txt("7"))]);
    let mut outra = sapata_s1("S2");
    if let ElementoBim::SapataIsolada { centro_base, .. } = &mut outra {
        centro_base[0] = 10.0;
    }
    let s2 = criar_elemento(&mut host, outra).expect("S2");
    let campos = janela_de(&mut host, s2);
    assert!(escolhido(&campos, "arranque", 0), "arranque sem pilar");
    // O topo de S2 (0,60 × 0,60 m), não o pilar de S1 (20 × 30).
    assert_eq!(campos.get("p_largura"), Some(&txt("60")));
    assert_eq!(campos.get("p_profundidade"), Some(&txt("60")));
    // Os outros campos lembrados de S1 continuam valendo.
    assert_eq!(campos.get("cobrimento"), Some(&txt("7")));
}

/// I2: rearmar a sapata com arranque depois que o pilar saiu avisa (o arranque vai para o centro, sem giro), depois da
/// mensagem final.
#[test]
fn w2_rearmar_sem_o_pilar_avisa() {
    let _t = trava();
    let mut host = FakeHost::default();
    let s1 = criar_elemento(&mut host, sapata_s1("S1")).expect("S1");
    let p1 = criar_elemento(
        &mut host,
        pilar_sobre_sapata("P1", [0.10, 0.05, 0.80], (0.20, 0.30), 0.5),
    )
    .expect("P1");
    armar(&mut host, s1, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    host.remove_entity(p1);
    host.infos.clear();
    armar(&mut host, s1, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let linhas: Vec<&str> = host.infos.iter().map(String::as_str).collect();
    assert_eq!(linhas.len(), 2, "{linhas:?}");
    assert!(
        linhas[0].starts_with("TRS_ARMAR: sapata S1 rearmada: "),
        "{linhas:?}"
    );
    assert_eq!(
        linhas[1],
        "TRS_ARMAR: não há pilar retangular com a base no topo da sapata S1; o arranque ficou no centro dela, sem giro"
    );
}

/// I2: rearmar com outra seção de pilar em cima avisa (a janela mostra a seção gravada, e o aviso diz as duas).
#[test]
fn w3_rearmar_com_o_pilar_de_outra_secao_avisa() {
    let _t = trava();
    let mut host = FakeHost::default();
    let s1 = criar_elemento(&mut host, sapata_s1("S1")).expect("S1");
    let p1 = criar_elemento(
        &mut host,
        pilar_sobre_sapata("P1", [0.0, 0.0, 0.80], (0.30, 0.40), 0.0),
    )
    .expect("P1");
    armar(&mut host, s1, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    host.remove_entity(p1);
    criar_elemento(
        &mut host,
        pilar_sobre_sapata("P1", [0.0, 0.0, 0.80], (0.50, 0.50), 0.0),
    )
    .expect("P1 maior");
    host.infos.clear();
    armar(&mut host, s1, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(
        host.infos.last().map(String::as_str),
        Some(
            "TRS_ARMAR: a seção do arranque (30 × 40 cm) não é a do pilar P1 (50 × 50 cm); confira"
        )
    );
}

/// m2: pilar do tamanho do topo, com o centro a 1 ulp em x e a 0,05 mm em y, em UTM: cabe (sem recusa de «não cabe no
/// topo») e o arranque sai centrado, sem aviso de seção.
#[test]
fn w4_pilar_do_tamanho_do_topo_em_utm_cabe() {
    let _t = trava();
    let mut host = FakeHost::default();
    let (x, y) = (456_789.123, 7_654_321.987);
    let mut e = sapata_s1("S1");
    let mut topo = (0.0, 0.0);
    if let ElementoBim::SapataIsolada {
        centro_base,
        topo_x,
        topo_y,
        ..
    } = &mut e
    {
        (centro_base[0], centro_base[1]) = (x, y);
        topo = (*topo_x, *topo_y);
    }
    let s1 = criar_elemento(&mut host, e).expect("S1");
    criar_elemento(
        &mut host,
        pilar_sobre_sapata(
            "P1",
            [f64::from_bits(x.to_bits() + 1), y + 0.00005, 0.80],
            topo,
            0.0,
        ),
    )
    .expect("P1");
    armar(&mut host, s1, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(
        host.infos
            .last()
            .is_some_and(|m| m.starts_with("TRS_ARMAR: sapata S1 armada: ")),
        "{:?}",
        host.infos
    );
}

/// m2: a medida do pilar que passa do topo por menos de 0,01 cm vale a do topo (60,005 cm para um topo de 60 cm cabe);
/// passando por mais, recusa (60,02 cm).
#[test]
fn w4b_medida_do_pilar_que_passa_do_topo_por_pouco() {
    let _t = trava();
    for (digitada, aceita) in [("60,005", true), ("60,02", false)] {
        let mut host = FakeHost::default();
        let s1 = criar_elemento(&mut host, sapata_s1("S1")).expect("S1");
        criar_elemento(
            &mut host,
            pilar_sobre_sapata("P1", [0.0, 0.0, 0.80], (0.60, 0.60), 0.0),
        )
        .expect("P1");
        armar(
            &mut host,
            s1,
            &[("arranque", opcao(1)), ("p_largura", txt(digitada))],
        );
        assert_eq!(
            host.erros.is_empty(),
            aceita,
            "{digitada}: {:?}",
            host.erros
        );
    }
}

/// m3: a peça recriada com o mesmo id e outro tipo não herda os campos da armação antiga, e a janela abre como nova.
#[test]
fn w5_peca_recriada_com_outro_tipo_nao_herda_campos() {
    let _t = trava();
    let mut host = FakeHost::default();
    let v = criar_viga(&mut host, "X1", [0.0, 9.0, 3.0], [5.0, 9.0, 3.0]);
    armar(&mut host, v, &[("cobrimento", txt("2"))]);
    host.remove_entity(v);
    let s = criar_elemento(&mut host, sapata_s1("X1")).expect("sapata com o id da viga");
    let campos = janela_de(&mut host, s);
    assert_eq!(campos.get("cobrimento"), Some(&txt("5")));
    // Ao gravar, a linha antiga (de viga) sai e fica uma só, da sapata.
    armar(&mut host, s, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let lido = armar_dwg::ler(&host).expect("lido");
    assert_eq!(lido.legiveis.len(), 1, "{:?}", linhas_de_armacao(&host));
    assert_eq!(lido.legiveis[0].tipo, TipoArmacao::Sapata);
    assert!(lido.ilegiveis.is_empty());
}

/// m4: muro com a base mais larga que a sapata recusa com a mensagem própria, antes da biblioteca; nada gravado.
#[test]
fn m4_muro_com_base_mais_larga_que_a_sapata_recusa() {
    let _t = trava();
    let mut host = FakeHost::default();
    let mut e = muro_m1("M1", [0.0, 9.0, 0.0], [6.0, 9.0, 0.0]);
    if let ElementoBim::MuroArrimo {
        espessura_base,
        largura_sapata,
        ..
    } = &mut e
    {
        *espessura_base = 0.50;
        *largura_sapata = 0.40;
    }
    let m1 = criar_elemento(&mut host, e).expect("muro");
    armar(&mut host, m1, &[]);
    assert_eq!(
        host.erros.last().map(String::as_str),
        Some("TRS_ARMAR: a base da parede é mais larga que a sapata do muro")
    );
    assert!(linhas_de_armacao(&host).is_empty());
    assert_eq!(total_de_barras_no_desenho(&host), 0);
}

/// m4: laje de 10 cm com a dobra ligada: a falha da dobra ganha a dica das pontas retas ou bitola menor; com as pontas
/// retas, a mesma laje não ganha a dica, e nada é gravado.
#[test]
fn m4_laje_fina_com_dobra_ganha_a_dica() {
    let _t = trava();
    let mut host = FakeHost::default();
    let mut fina = laje_l1("L1");
    if let ElementoBim::LajeMacica { espessura, .. } = &mut fina {
        *espessura = 0.10;
    }
    let l1 = criar_elemento(&mut host, fina).expect("laje");
    armar(&mut host, l1, &[("dobra", opcao(1))]);
    assert_eq!(
        host.erros.last().map(String::as_str),
        Some(
            "TRS_ARMAR: armadura de área: formato: trecho 0 do eixo negativo: a cota não comporta as dobras; com a laje fina, use pontas retas ou bitola menor"
        )
    );
    assert!(linhas_de_armacao(&host).is_empty());
}

/// m4: sapata com arranque cujas barras não cabem: a mensagem manda conferir a seção do pilar e o resto.
#[test]
fn m4_sapata_com_arranque_que_nao_cabe_diz_o_que_conferir() {
    let _t = trava();
    let mut host = FakeHost::default();
    let s1 = criar_elemento(&mut host, sapata_s1("S1")).expect("sapata");
    criar_elemento(
        &mut host,
        pilar_sobre_sapata("P1", [0.0, 0.0, 0.80], (0.12, 0.12), 0.0),
    )
    .expect("pilar");
    armar(&mut host, s1, &[("arranque", opcao(1))]);
    assert_eq!(
        host.erros.last().map(String::as_str),
        Some(
            "TRS_ARMAR: as barras não cabem: confira a seção do pilar, o cobrimento, as bitolas, o pé, a espera e a altura da sapata"
        )
    );
    assert!(linhas_de_armacao(&host).is_empty());
}

// ---------------------------------------------------------------------------------------------------------------------
// Parte 6E1 (revisão Opus 6C2 r2): anexos x1 a x5 e y1 a y3, colados sem alterar.
// ---------------------------------------------------------------------------------------------------------------------
fn s1_com_pilar(topo: (f64, f64), secao: (f64, f64), desvio: [f64; 2]) -> (FakeHost, Handle) {
    let mut host = FakeHost::default();
    let mut s = sapata_s1("S1");
    if let ElementoBim::SapataIsolada { topo_x, topo_y, .. } = &mut s {
        (*topo_x, *topo_y) = topo;
    }
    let s1 = criar_elemento(&mut host, s).expect("S1");
    let base = [desvio[0], desvio[1], 0.80];
    criar_elemento(&mut host, pilar_sobre_sapata("P1", base, secao, 0.0)).expect("P1");
    (host, s1)
}

/// Mesmo id e outro tipo: o título é o de peça nova («armar»), e não «rearmar».
#[test]
fn x1_titulo_de_peca_recriada_com_outro_tipo() {
    let _t = trava();
    let mut host = FakeHost::default();
    let v = criar_viga(&mut host, "X1", [0.0, 9.0, 3.0], [5.0, 9.0, 3.0]);
    armar(&mut host, v, &[]);
    host.remove_entity(v);
    for (elemento, titulo) in [
        (sapata_s1("X1"), "TRSul: armar sapata X1"),
        (laje_l1("X1"), "TRSul: armar laje X1"),
    ] {
        let peca = criar_elemento(&mut host, elemento).expect("peça");
        guardar_alvo(Instant::now(), peca);
        despachar_janela(&mut host);
        let janela = host.janela_aberta.take().expect("janela");
        assert_eq!(
            janela.modal_dialog().map(|d| d.title),
            Some(titulo.to_owned())
        );
        host.remove_entity(peca);
    }
}

/// O aviso do arranque: cada medida conta, 0,1 cm já avisa, 0,01 cm não, e com o arranque «Não» não há aviso.
#[test]
fn x2_aviso_do_arranque_por_medida_e_so_com_arranque() {
    let _t = trava();
    for (pares, avisos) in [
        (vec![], 0),
        (vec![("p_largura", txt("30,1"))], 1),
        (vec![("p_profundidade", txt("39,9"))], 1),
        (vec![("p_profundidade", txt("40,005"))], 0),
        (vec![("arranque", opcao(0)), ("p_largura", txt("20"))], 0),
    ] {
        let (mut host, s1) = s1_com_pilar((0.60, 0.60), (0.30, 0.40), [0.0; 2]);
        armar(&mut host, s1, &pares);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let quantos = host
            .infos
            .iter()
            .filter(|m| m.contains("a seção do arranque"))
            .count();
        assert_eq!(quantos, avisos, "{pares:?}: {:?}", host.infos);
    }
    // Sem pilar e sem arranque (o padrão): nenhum aviso.
    let mut host = FakeHost::default();
    let s1 = criar_elemento(&mut host, sapata_s1("S1")).expect("S1");
    armar(&mut host, s1, &[]);
    assert!(!host.infos.iter().any(|m| m.contains("não há pilar")));
}

/// A folga de 0,01 cm vale nas duas medidas, cada uma com o topo do seu lado (topo de 60 × 50 cm).
#[test]
fn x3_folga_do_topo_em_cada_medida() {
    let _t = trava();
    for (campo, digitada, aceita) in [
        ("p_largura", "60,005", true),
        ("p_largura", "60,02", false),
        ("p_profundidade", "50,005", true),
        ("p_profundidade", "50,02", false),
    ] {
        let (mut host, s1) = s1_com_pilar((0.60, 0.50), (0.60, 0.50), [0.0; 2]);
        armar(&mut host, s1, &[(campo, txt(digitada))]);
        assert_eq!(
            host.erros.is_empty(),
            aceita,
            "{campo} {digitada}: {:?}",
            host.erros
        );
    }
}

/// Só o ruído de menos de 0,1 mm vira centro: o pilar deslocado 2 mm leva as hastes junto.
#[test]
fn x4_pilar_deslocado_2_mm_leva_o_arranque() {
    let _t = trava();
    let (mut host, s1) = s1_com_pilar((0.60, 0.60), (0.30, 0.30), [0.002, -0.002]);
    armar(&mut host, s1, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let acima: Vec<[f64; 3]> = pontos_dos(&ler_registro(&host).expect("registro"), |_| true)
        .into_iter()
        .filter(|p| p[2] > 0.81)
        .collect();
    for (eixo, desvio) in [(0, 0.002), (1, -0.002)] {
        let menor = acima.iter().map(|p| p[eixo]).fold(f64::INFINITY, f64::min);
        let maior = acima.iter().map(|p| p[eixo]).fold(f64::MIN, f64::max);
        assert!(
            ((menor + maior) / 2.0 - desvio).abs() < 1e-9,
            "{menor} {maior}"
        );
    }
}

/// A dica da laje só sai com a dobra ligada, e a parede da largura exata da sapata do muro não é «mais larga».
#[test]
fn x5_dica_so_com_dobra_e_base_igual_a_sapata() {
    let _t = trava();
    let mut host = FakeHost::default();
    let mut comprida = laje_l1("L1");
    if let ElementoBim::LajeMacica { contorno_xy, .. } = &mut comprida {
        *contorno_xy = vec![[0.0, 0.0], [15.0, 0.0], [15.0, 4.0], [0.0, 4.0]];
    }
    let l1 = criar_elemento(&mut host, comprida).expect("laje");
    armar(&mut host, l1, &[("traspasse", txt("1300"))]);
    assert_eq!(
        host.erros.last().map(String::as_str),
        Some("TRS_ARMAR: armadura de área: traspasse grande demais para barras de 12 m")
    );
    let mut e = muro_m1("M1", [0.0, 9.0, 0.0], [6.0, 9.0, 0.0]);
    if let ElementoBim::MuroArrimo { largura_sapata, .. } = &mut e {
        *largura_sapata = 0.40;
    }
    let m1 = criar_elemento(&mut host, e).expect("muro");
    armar(&mut host, m1, &[]);
    assert!(
        host.erros
            .last()
            .is_some_and(|m| m.contains("sai da sapata") && !m.contains("mais larga")),
        "{:?}",
        host.erros
    );
}

#[test]
fn y1_pilar_rente_a_borda_em_utm_e_girado_cabem() {
    let _t = trava();
    let reto = std::f64::consts::FRAC_PI_2;
    for (topo, secao, desvio, giro, largura) in [
        ((0.70, 0.70), (0.40, 0.40), [0.15, 0.0], 0.0, "40"),
        ((0.70, 0.70), (0.40, 0.40), [0.0, -0.15], 0.0, "40"),
        ((0.40, 0.60), (0.60, 0.40), [0.0, 0.0], reto, "60,005"),
    ] {
        let mut host = FakeHost::default();
        let (x, y) = (456_789.123, 7_654_321.987);
        let mut s = sapata_s1("S1");
        if let ElementoBim::SapataIsolada {
            centro_base,
            topo_x,
            topo_y,
            ..
        } = &mut s
        {
            (centro_base[0], centro_base[1]) = (x, y);
            (*topo_x, *topo_y) = topo;
        }
        let s1 = criar_elemento(&mut host, s).expect("S1");
        let base = [x + desvio[0], y + desvio[1], 0.80];
        criar_elemento(&mut host, pilar_sobre_sapata("P1", base, secao, giro)).expect("P1");
        armar(&mut host, s1, &[("p_largura", txt(largura))]);
        assert!(host.erros.is_empty(), "{desvio:?}: {:?}", host.erros);
    }
}

/// m2: a armação antiga era de outro tipo: a mensagem diz «armada», como o título, e conta o que saiu.
#[test]
fn y2_troca_de_tipo_diz_armada_e_o_que_saiu() {
    let _t = trava();
    let mut host = FakeHost::default();
    let v = criar_viga(&mut host, "X1", [0.0, 9.0, 3.0], [5.0, 9.0, 3.0]);
    armar(&mut host, v, &[]);
    let da_viga = total_de_barras_no_desenho(&host);
    host.remove_entity(v);
    let s = criar_elemento(&mut host, sapata_s1("X1")).expect("sapata");
    host.infos.clear();
    armar(&mut host, s, &[]);
    assert!(
        host.infos[0].starts_with("TRS_ARMAR: sapata X1 armada: "),
        "{:?}",
        host.infos
    );
    assert_eq!(
        host.infos.get(1),
        Some(&format!(
            "TRS_ARMAR: saiu a armação antiga de viga X1: {da_viga} barra(s)"
        ))
    );
    armar(&mut host, s, &[]);
    assert!(
        host.infos
            .last()
            .is_some_and(|m| m.starts_with("TRS_ARMAR: sapata X1 rearmada: "))
    );
}

/// m3: a dica da laje fina não sai num erro que não é da dobra (traspasse grande demais).
#[test]
fn y3_dica_da_laje_so_no_erro_da_dobra() {
    let _t = trava();
    let mut host = FakeHost::default();
    let mut comprida = laje_l1("L1");
    if let ElementoBim::LajeMacica { contorno_xy, .. } = &mut comprida {
        *contorno_xy = vec![[0.0, 0.0], [15.0, 0.0], [15.0, 4.0], [0.0, 4.0]];
    }
    let l1 = criar_elemento(&mut host, comprida).expect("laje");
    armar(
        &mut host,
        l1,
        &[("dobra", opcao(1)), ("traspasse", txt("1300"))],
    );
    assert_eq!(
        host.erros.last().map(String::as_str),
        Some("TRS_ARMAR: armadura de área: traspasse grande demais para barras de 12 m")
    );
}

/// Mensagens da gravação, sem os avisos da janela (que saem ao abri-la, antes da resposta).
fn da_gravacao(host: &FakeHost) -> Vec<String> {
    host.infos
        .iter()
        .filter(|m| !m.contains("arranque preenchido") && !m.contains("arranque com as medidas"))
        .cloned()
        .collect()
}

/// Pilar P1 40 × 40 armado com `do_pilar`, e a sapata S1 armada depois com `da_sapata` por cima dos padrões (que copiam
/// as barras do pilar). Devolve as mensagens da gravação da S1.
fn sapata_sobre_pilar_armado(
    do_pilar: &[(&str, DialogValue)],
    da_sapata: &[(&str, DialogValue)],
) -> Vec<String> {
    let mut host = FakeHost::default();
    let p1 = criar_elemento(
        &mut host,
        pilar_sobre_sapata("P1", [0.0, 0.0, 0.80], (0.40, 0.40), 0.0),
    )
    .expect("P1");
    armar(&mut host, p1, do_pilar);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let s1 = criar_elemento(&mut host, sapata_s1("S1")).expect("S1");
    host.infos.clear();
    armar(&mut host, s1, da_sapata);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    da_gravacao(&host)
}

/// z1: o pilar foi rearmado com outras barras depois da sapata. Rearmar a sapata avisa, depois da mensagem, e ela fica
/// com as barras de antes (o mesmo número de barras).
#[test]
fn z1_pilar_rearmado_com_outras_barras_avisa_a_sapata_rearmada() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar_elemento(
        &mut host,
        pilar_sobre_sapata("P1", [0.0, 0.0, 0.80], (0.40, 0.40), 0.0),
    )
    .expect("P1");
    armar(&mut host, p1, &[("long_n", txt("2"))]);
    let s1 = criar_elemento(&mut host, sapata_s1("S1")).expect("S1");
    host.infos.clear();
    armar(&mut host, s1, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let barras_da_primeira = da_gravacao(&host).iter().find_map(|m| {
        m.split(", ")
            .find(|p| p.ends_with("barra(s)"))
            .map(str::to_owned)
    });
    assert!(barras_da_primeira.is_some(), "{:?}", host.infos);
    armar(&mut host, p1, &[("long_n", txt("4"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let total = total_de_barras_no_desenho(&host);
    host.infos.clear();
    armar(&mut host, s1, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let saida = da_gravacao(&host);
    assert_eq!(saida.len(), 4, "{saida:?}");
    assert!(
        saida[0].starts_with("TRS_ARMAR: sapata S1 rearmada: "),
        "{saida:?}"
    );
    assert_eq!(
        saida[1],
        "TRS_ARMAR: as barras do arranque não são as do pilar P1; confira"
    );
    assert_eq!(
        saida[2],
        "TRS_ARMAR: aviso na sapata S1: cobrimento de 3 cm no pilar junto da fundação; o mínimo é 4,5 cm (NBR 6118, Tabela 7.2, nota d)"
    );
    assert_eq!(
        saida[3],
        "TRS_ARMAR: os avisos não substituem o dimensionamento"
    );
    let barras_da_rearmada = saida[0]
        .split(", ")
        .find(|p| p.ends_with("barra(s)"))
        .map(str::to_owned);
    assert_eq!(barras_da_rearmada, barras_da_primeira);
    // A sapata rearmada tem as barras que tinha: o total do desenho não muda.
    assert_eq!(total_de_barras_no_desenho(&host), total);
}

/// z2: para cada um dos seis campos, um só diferente avisa das barras. Todos iguais, ou «3» × «3,0», não avisam.
#[test]
fn z2_cada_campo_do_arranque_que_difere_avisa_e_os_iguais_nao() {
    let _t = trava();
    let casos: [(&str, &str, DialogValue, DialogValue); 6] = [
        ("cobrimento", "p_cobrimento", txt("3"), txt("4")),
        ("long_bitola", "p_bitola", opcao(0), opcao(1)),
        ("long_n", "p_n", txt("2"), txt("3")),
        ("inter_n", "p_inter", txt("0"), txt("1")),
        ("estribo_aco", "p_estribo_aco", opcao(0), opcao(1)),
        ("estribo_bitola", "p_estribo_bitola", opcao(0), opcao(1)),
    ];
    for (campo_pilar, campo_sapata, do_pilar, da_sapata) in casos {
        let saida =
            sapata_sobre_pilar_armado(&[(campo_pilar, do_pilar)], &[(campo_sapata, da_sapata)]);
        let barras = saida
            .iter()
            .filter(|m| m.contains("as barras do arranque"))
            .count();
        assert_eq!(barras, 1, "{campo_sapata}: {saida:?}");
    }
    let iguais = sapata_sobre_pilar_armado(&[], &[]);
    assert!(
        !iguais.iter().any(|m| m.contains("as barras do arranque")),
        "{iguais:?}"
    );
    let virgula =
        sapata_sobre_pilar_armado(&[("cobrimento", txt("3,0"))], &[("p_cobrimento", txt("3"))]);
    assert!(
        !virgula.iter().any(|m| m.contains("as barras do arranque")),
        "{virgula:?}"
    );
}

/// z3: seção e barras diferentes dão dois avisos, a seção primeiro.
#[test]
fn z3_secao_e_barras_diferentes_dao_dois_avisos_com_a_secao_primeiro() {
    let _t = trava();
    let saida =
        sapata_sobre_pilar_armado(&[], &[("p_largura", txt("30")), ("p_cobrimento", txt("4"))]);
    assert_eq!(saida.len(), 5, "{saida:?}");
    assert!(
        saida[1].starts_with("TRS_ARMAR: a seção do arranque (30 × 40 cm)"),
        "{saida:?}"
    );
    assert_eq!(
        saida[2],
        "TRS_ARMAR: as barras do arranque não são as do pilar P1; confira"
    );
    assert_eq!(
        saida[3],
        "TRS_ARMAR: aviso na sapata S1: cobrimento de 4 cm no pilar junto da fundação; o mínimo é 4,5 cm (NBR 6118, Tabela 7.2, nota d)"
    );
    assert_eq!(
        saida[4],
        "TRS_ARMAR: os avisos não substituem o dimensionamento"
    );
}

/// z4: a sapata armada sem pilar (com «Não») ganha o pilar; rearmá-la com «Não» avisa. Na 1ª armação, com pilar e
/// «Não» forçado, com dois pilares, e na laje, nada.
#[test]
fn z4_sem_arranque_com_pilar_em_cima_avisa_so_na_rearmada() {
    let _t = trava();
    let mut host = FakeHost::default();
    let s1 = criar_elemento(&mut host, sapata_s1("S1")).expect("S1");
    armar(&mut host, s1, &[]);
    criar_elemento(
        &mut host,
        pilar_sobre_sapata("P1", [0.0, 0.0, 0.80], (0.40, 0.40), 0.0),
    )
    .expect("P1");
    host.infos.clear();
    armar(&mut host, s1, &[("arranque", opcao(0))]);
    assert_eq!(
        host.infos.last().map(String::as_str),
        Some("TRS_ARMAR: há o pilar P1 sobre a sapata S1, e ela está sem arranque")
    );
    // Nenhuma mensagem além da de armação e dos avisos da janela (que saem ao abri-la).
    let sem_aviso = |host: &FakeHost| {
        host.infos.iter().all(|m| {
            m.starts_with("TRS_ARMAR: sapata S1 ")
                || m.contains("arranque preenchido")
                || m.contains("arranque com as medidas")
                || m.contains("há mais de um pilar")
        })
    };
    let mut primeira = FakeHost::default();
    criar_elemento(
        &mut primeira,
        pilar_sobre_sapata("P1", [0.0, 0.0, 0.80], (0.40, 0.40), 0.0),
    )
    .expect("P1");
    let s1 = criar_elemento(&mut primeira, sapata_s1("S1")).expect("S1");
    primeira.infos.clear();
    armar(&mut primeira, s1, &[("arranque", opcao(0))]);
    assert!(sem_aviso(&primeira), "{:?}", primeira.infos);
    let mut dois = FakeHost::default();
    let s1 = criar_elemento(&mut dois, sapata_s1("S1")).expect("S1");
    armar(&mut dois, s1, &[]);
    for id in ["P1", "P2"] {
        criar_elemento(
            &mut dois,
            pilar_sobre_sapata(id, [0.0, 0.0, 0.80], (0.40, 0.40), 0.0),
        )
        .expect("pilar");
    }
    dois.infos.clear();
    armar(&mut dois, s1, &[("arranque", opcao(0))]);
    assert!(sem_aviso(&dois), "{:?}", dois.infos);
    let mut laje = FakeHost::default();
    let l1 = criar_elemento(&mut laje, laje_l1("L1")).expect("laje");
    armar(&mut laje, l1, &[]);
    laje.infos.clear();
    armar(&mut laje, l1, &[]);
    assert!(
        !laje.infos.iter().any(|m| m.contains("sem arranque")),
        "{:?}",
        laje.infos
    );
}

/// z5: pilar que não está armado, ou cuja armação é de outro tipo, não gera aviso de barras.
#[test]
fn z5_pilar_nao_armado_ou_armado_de_outro_tipo_nao_avisa_barras() {
    let _t = trava();
    let mut host = FakeHost::default();
    criar_elemento(
        &mut host,
        pilar_sobre_sapata("P1", [0.0, 0.0, 0.80], (0.40, 0.40), 0.0),
    )
    .expect("P1");
    let s1 = criar_elemento(&mut host, sapata_s1("S1")).expect("S1");
    armar(&mut host, s1, &[("p_cobrimento", txt("4"))]);
    let saida = da_gravacao(&host);
    assert!(
        !saida.iter().any(|m| m.contains("as barras do arranque")),
        "{saida:?}"
    );
    let mut host = FakeHost::default();
    let v = criar_viga(&mut host, "P1", [0.0, 9.0, 3.0], [5.0, 9.0, 3.0]);
    armar(&mut host, v, &[]);
    host.remove_entity(v);
    criar_elemento(
        &mut host,
        pilar_sobre_sapata("P1", [0.0, 0.0, 0.80], (0.40, 0.40), 0.0),
    )
    .expect("P1");
    let s1 = criar_elemento(&mut host, sapata_s1("S1")).expect("S1");
    armar(&mut host, s1, &[("p_cobrimento", txt("4"))]);
    let saida = da_gravacao(&host);
    assert!(
        !saida.iter().any(|m| m.contains("as barras do arranque")),
        "{saida:?}"
    );
}

/// Campos de uma janela, como vão para a resposta (chave e valor).
type Campos = Vec<(String, CampoJanela)>;

/// Campos do arranque e do pilar iguais (os seis pares), para testar `avisos_do_arranque` direto.
fn campos_iguais_ao_pilar() -> (Campos, Campos) {
    let texto = |t: &str| CampoJanela::Texto(t.to_owned());
    let do_pilar = vec![
        ("cobrimento".to_owned(), texto("3")),
        ("long_bitola".to_owned(), CampoJanela::Indice(2)),
        ("long_n".to_owned(), texto("2")),
        ("inter_n".to_owned(), texto("0")),
        ("estribo_aco".to_owned(), CampoJanela::Indice(0)),
        ("estribo_bitola".to_owned(), CampoJanela::Indice(1)),
    ];
    let arranque = vec![
        ("arranque".to_owned(), CampoJanela::Indice(1)),
        ("p_largura".to_owned(), texto("40")),
        ("p_profundidade".to_owned(), texto("40")),
        ("p_cobrimento".to_owned(), texto("3")),
        ("p_bitola".to_owned(), CampoJanela::Indice(2)),
        ("p_n".to_owned(), texto("2")),
        ("p_inter".to_owned(), texto("0")),
        ("p_estribo_aco".to_owned(), CampoJanela::Indice(0)),
        ("p_estribo_bitola".to_owned(), CampoJanela::Indice(1)),
    ];
    (do_pilar, arranque)
}

/// Troca o valor de uma chave dos campos.
fn com_campo(
    campos: &[(String, CampoJanela)],
    chave: &str,
    valor: Option<CampoJanela>,
) -> Vec<(String, CampoJanela)> {
    campos
        .iter()
        .filter_map(|(k, v)| match valor.as_ref() {
            Some(novo) if k == chave => Some((k.clone(), novo.clone())),
            None if k == chave => None,
            _ => Some((k.clone(), v.clone())),
        })
        .collect()
}

/// Avisos de `avisos_do_arranque` para a S1 (topo 60 × 60) com o pilar P1 40 × 40 em cima, rearmada ou não.
fn avisos_direto(
    do_pilar: &[(String, CampoJanela)],
    arranque: &[(String, CampoJanela)],
    rearmou: bool,
) -> Vec<String> {
    let elementos = vec![
        sapata_s1("S1"),
        pilar_sobre_sapata("P1", [0.0, 0.0, 0.80], (0.40, 0.40), 0.0),
    ];
    armar_peca::avisos_do_arranque(&elementos, &elementos[0], arranque, rearmou, Some(do_pilar))
}

/// z8: o aviso de barras compara texto que não é número pelo texto aparado, número com folga `tol::HV` (1e-6), e campo
/// ausente num dos lados difere.
#[test]
fn z8_comparacao_do_arranque_texto_folga_e_campo_ausente() {
    let texto = |t: &str| CampoJanela::Texto(t.to_owned());
    let (pilar, arranque) = campos_iguais_ao_pilar();
    assert!(avisos_direto(&pilar, &arranque, false).is_empty());
    let casos = [
        (texto("abc"), texto("abc "), false),
        (texto("abc"), texto("abd"), true),
        (texto("3"), texto("3,0000001"), false),
        (texto("3"), texto("3,00001"), true),
        (texto("3"), CampoJanela::Indice(3), true),
        (texto("inf"), texto("inf"), false),
    ];
    for (do_pilar_valor, arranque_valor, aviso) in casos {
        let do_pilar_caso = com_campo(&pilar, "cobrimento", Some(do_pilar_valor.clone()));
        let arranque_caso = com_campo(&arranque, "p_cobrimento", Some(arranque_valor.clone()));
        let avisos = avisos_direto(&do_pilar_caso, &arranque_caso, false);
        assert_eq!(
            avisos.iter().any(|m| m.contains("as barras do arranque")),
            aviso,
            "{do_pilar_valor:?} × {arranque_valor:?}: {avisos:?}"
        );
    }
    let sem_campo = com_campo(&arranque, "p_cobrimento", None);
    assert!(
        avisos_direto(&pilar, &sem_campo, false)
            .iter()
            .any(|m| m.contains("as barras do arranque")),
        "campo ausente no arranque"
    );
    let pilar_sem = com_campo(&pilar, "cobrimento", None);
    assert!(
        avisos_direto(&pilar_sem, &arranque, false)
            .iter()
            .any(|m| m.contains("as barras do arranque")),
        "campo ausente no pilar"
    );
}

/// z10: o pilar que passa da borda do topo por menos de 0,01 cm é encostado para dentro, nos dois eixos e nos dois
/// sentidos, com o topo girado e com o pilar não quadrado (a meia medida em X sai da largura e da profundidade). Passando
/// 0,02 cm, recusa.
#[test]
fn z10_pilar_que_passa_da_borda_por_menos_de_0_01_cm_e_encostado() {
    let _t = trava();
    for (topo, secao, desvio, esperado) in [
        ((0.70, 0.40), (0.40, 0.40), [0.15005, 0.0], [0.15, 0.0]),
        ((0.70, 0.40), (0.40, 0.40), [-0.15005, 0.0], [-0.15, 0.0]),
        ((0.40, 0.70), (0.40, 0.40), [0.0, 0.15005], [0.0, 0.15]),
        ((0.40, 0.70), (0.40, 0.40), [0.0, -0.15005], [0.0, -0.15]),
        ((0.70, 0.70), (0.30, 0.50), [0.20005, 0.0], [0.20, 0.0]),
    ] {
        let (mut host, s1) = s1_com_pilar(topo, secao, desvio);
        armar(&mut host, s1, &[]);
        assert!(
            host.erros.is_empty(),
            "{topo:?} {desvio:?}: {:?}",
            host.erros
        );
        let acima: Vec<[f64; 3]> = pontos_dos(&ler_registro(&host).expect("registro"), |_| true)
            .into_iter()
            .filter(|p| p[2] > 0.81)
            .collect();
        for eixo in 0..2 {
            let menor = acima.iter().map(|p| p[eixo]).fold(f64::INFINITY, f64::min);
            let maior = acima.iter().map(|p| p[eixo]).fold(f64::MIN, f64::max);
            assert!(
                ((menor + maior) / 2.0 - esperado[eixo]).abs() < 1e-6,
                "{topo:?} {desvio:?} eixo {eixo}: {menor} {maior}"
            );
        }
    }
    let (mut host, s1) = s1_com_pilar((0.70, 0.40), (0.40, 0.40), [0.1502, 0.0]);
    armar(&mut host, s1, &[]);
    assert!(
        host.erros
            .last()
            .is_some_and(|m| m.contains("não cabe no topo")),
        "{:?}",
        host.erros
    );
}

/// z13: a linha da armação que falha depois de as barras antigas terem saído do desenho, e de as novas terem sido
/// apagadas, sem barra que fique e com o registro voltando: a mensagem termina em «nada mudou», sem pedir desfazer.
#[test]
fn z13_linha_que_falha_sem_barra_que_fique_diz_nada_mudou() {
    let _t = trava();
    let (mut host, p1) = com_p1_armado();
    for id in [1, 2, 3] {
        for barra in barras_do_conjunto(&host, id) {
            host.doc.remove_entity(barra);
        }
    }
    host.falha_update = Some(NOME_PECAS.to_owned());
    armar(&mut host, p1, &[]);
    let erro = host.erros.last().cloned().unwrap_or_default();
    assert!(
        erro.contains("falha simulada")
            && erro.ends_with("nada mudou")
            && !erro.contains("desfaça"),
        "{erro}"
    );
}

/// z14: com mais de um pilar e arranque «Sim», `avisos_do_arranque` não avisa. A conta já recusa essa armação antes
/// (esta é a regra do contrato, para o caso de a recusa mudar).
#[test]
fn z14_mais_de_um_pilar_com_sim_nao_avisa() {
    let (pilar, arranque) = campos_iguais_ao_pilar();
    let elementos = vec![
        sapata_s1("S1"),
        pilar_sobre_sapata("P1", [0.0, 0.0, 0.80], (0.40, 0.40), 0.0),
        pilar_sobre_sapata("P2", [0.0, 0.0, 0.80], (0.40, 0.40), 0.0),
    ];
    let avisos =
        armar_peca::avisos_do_arranque(&elementos, &elementos[0], &arranque, false, Some(&pilar));
    assert!(avisos.is_empty(), "{avisos:?}");
}

// Revisão da Parte 6E (Opus): ramos da dica de desfazer, da troca de tipo e do pilar girado (u4 a u11).
// ---------------------------------------------------------------------------------------------------------------------

/// Rearmar com as barras novas todas recusadas: as antigas saíram, pede desfazer e suja.
#[test]
fn u4_rearmar_com_as_barras_novas_recusadas_pede_desfazer() {
    let _t = trava();
    let (mut host, p1) = com_p1_armado();
    host.recusa_entidades = true;
    armar(&mut host, p1, &[]);
    let erro = host.erros.last().cloned().unwrap_or_default();
    assert!(
        erro.contains("recusou") && erro.ends_with(malha::HINT_UNDO),
        "{erro}"
    );
    assert_eq!(total_de_barras_no_desenho(&host), 0);
    assert!(host.sujo);
}

/// 1ª armação recusada no meio, com as criadas que não saem: ficaram barras, pede desfazer.
#[test]
fn u5_armacao_recusada_no_meio_com_barras_que_ficam_pede_desfazer() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar_pilar(&mut host, "P1");
    host.recusa_a_partir_de = Some(host.pedidas + 6);
    host.falha_remocao = true;
    armar(&mut host, p1, &[]);
    let erro = host.erros.last().cloned().unwrap_or_default();
    assert!(
        erro.contains("5 barra(s) ficaram") && erro.ends_with(malha::HINT_UNDO),
        "{erro}"
    );
}

/// 2ª peça do desenho, com a linha da armação falhando: pede desfazer se as barras novas ficam, ou se o registro não volta.
#[test]
fn u6_linha_que_falha_com_barra_que_fica_ou_registro_que_nao_volta() {
    let _t = trava();
    for registro_nao_volta in [false, true] {
        let (mut host, _) = com_p1_armado();
        let v1 = criar_viga(&mut host, "V1", [0.0, 9.0, 3.0], [5.0, 9.0, 3.0]);
        host.eventos.clear();
        host.falha_update = Some(NOME_PECAS.to_owned());
        host.falha_remocao = !registro_nao_volta;
        if registro_nao_volta {
            host.falha_update_a_partir_de = Some((conjunto_dwg::NOME_CONJUNTOS.to_owned(), 1));
        }
        armar(&mut host, v1, &[]);
        let erro = host.erros.last().cloned().unwrap_or_default();
        let trecho = if registro_nao_volta {
            "o registro não voltou"
        } else {
            "ficaram no desenho"
        };
        assert!(
            erro.contains(trecho) && erro.ends_with(malha::HINT_UNDO),
            "{erro}"
        );
    }
}

/// Troca de tipo com uma barra copiada: a linha da armação antiga, e depois a das cópias.
#[test]
fn u7_troca_de_tipo_com_barra_copiada_avisa_das_duas_coisas() {
    let _t = trava();
    let mut host = FakeHost::default();
    let v = criar_viga(&mut host, "X1", [0.0, 9.0, 3.0], [5.0, 9.0, 3.0]);
    armar(&mut host, v, &[]);
    let barra = barras_do_conjunto(&host, 1)[0];
    let mut copia = host.document().get_entity(barra).cloned().expect("barra");
    copia.common_mut().handle = Handle::NULL;
    host.add_entity(copia);
    host.remove_entity(v);
    let s = criar_elemento(&mut host, sapata_s1("X1")).expect("sapata");
    host.infos.clear();
    armar(&mut host, s, &[]);
    assert_eq!(
        host.infos.get(1..).map(<[String]>::to_vec),
        Some(vec![
            "TRS_ARMAR: saiu a armação antiga de viga X1: 39 barra(s)".to_owned(),
            aviso_de_copias(1),
        ])
    );
}

/// O pilar de cima cuja armação não se lê não dá aviso de barras (nem falso, nem erro).
#[test]
fn u8_armacao_do_pilar_ilegivel_nao_da_aviso_de_barras() {
    let _t = trava();
    let mut host = FakeHost::default();
    let elementos = vec![
        sapata_s1("S1"),
        pilar_sobre_sapata("P1", [0.0, 0.0, 0.80], (0.40, 0.40), 0.0),
    ];
    host.xrecords.insert(
        NOME_PECAS.to_owned(),
        vec![XRecordEntry::string(1, "sem cabeçalho".to_owned())],
    );
    assert!(
        armar_dwg::ler(&host).is_err()
            || armar_dwg::ler(&host).is_ok_and(|l| l.legiveis.is_empty())
    );
    assert!(campos_do_pilar_de_cima(&host, &elementos, &elementos[0]).is_none());
}

/// Pilar girado rente à borda, 0,005 cm para fora, em UTM: a meia extensão é a da caixa girada, com o seno e o cosseno em
/// módulo. O arranque fica encostado para dentro.
#[test]
fn u9_pilar_girado_rente_a_borda_em_utm_cabe() {
    let _t = trava();
    let (x, y) = (650_123.456, 7_000_987.654);
    let (a, b) = (0.30, 0.50);
    for graus in [30.0_f64, -30.0, 90.0, -90.0, 120.0, 150.0, 180.0, -150.0] {
        for (sx, sy) in [
            (1.0, 0.0),
            (-1.0, 0.0),
            (0.0, 1.0),
            (0.0, -1.0),
            (1.0, -1.0),
        ] {
            let giro = graus.to_radians();
            let (sen, cos) = (giro.sin().abs(), giro.cos().abs());
            let (mx, my) = ((a * cos + b * sen) / 2.0, (a * sen + b * cos) / 2.0);
            let mut host = FakeHost::default();
            let mut s = sapata_s1("S1");
            if let ElementoBim::SapataIsolada {
                centro_base,
                topo_x,
                topo_y,
                largura_x,
                largura_y,
                ..
            } = &mut s
            {
                (centro_base[0], centro_base[1]) = (x, y);
                (*topo_x, *topo_y) = (0.80, 0.70);
                (*largura_x, *largura_y) = (3.0, 3.0);
            }
            let s1 = criar_elemento(&mut host, s).expect("S1");
            let fora = 0.00005;
            let base = [
                x + sx * (0.40 - mx + fora),
                y + sy * (0.35 - my + fora),
                0.80,
            ];
            criar_elemento(&mut host, pilar_sobre_sapata("P1", base, (a, b), giro)).expect("P1");
            armar(&mut host, s1, &[]);
            assert!(
                host.erros.is_empty(),
                "{graus}° ({sx}; {sy}): {:?}",
                host.erros
            );
            assert!(
                !host
                    .infos
                    .iter()
                    .any(|m| m.contains("confira") && !m.contains("ainda não tem")),
                "{:?}",
                host.infos
            );
        }
    }
}

/// Sem o campo «arranque» nos campos dados, não há aviso nenhum.
#[test]
fn u10_sem_o_campo_arranque_nao_ha_aviso() {
    let (pilar, arranque) = campos_iguais_ao_pilar();
    let sem = com_campo(&com_campo(&arranque, "p_n", None), "arranque", None);
    assert!(avisos_direto(&pilar, &sem, true).is_empty());
}

/// A linha da troca de tipo conta o que saiu do desenho, e não o que o registro previa (as barras da viga tinham sido
/// apagadas à mão).
#[test]
fn u11_troca_de_tipo_conta_so_as_barras_que_sairam() {
    let _t = trava();
    let mut host = FakeHost::default();
    let v = criar_viga(&mut host, "X1", [0.0, 9.0, 3.0], [5.0, 9.0, 3.0]);
    armar(&mut host, v, &[]);
    for barra in barras_do_conjunto(&host, 1) {
        host.doc.remove_entity(barra);
    }
    let restam = total_de_barras_no_desenho(&host);
    host.remove_entity(v);
    let s = criar_elemento(&mut host, sapata_s1("X1")).expect("sapata");
    host.infos.clear();
    armar(&mut host, s, &[]);
    assert!(restam < 39);
    assert_eq!(
        host.infos.get(1),
        Some(&format!(
            "TRS_ARMAR: saiu a armação antiga de viga X1: {restam} barra(s)"
        ))
    );
}

// ---- Avisos de detalhamento (Parte 1B): casos pelo caminho real, com os números do contrato ----

/// Laje de contorno retangular `l × c` (m), na cota 10, com a espessura dada (m).
fn laje_retangular(id: &str, l: f64, c: f64, espessura: f64) -> ElementoBim {
    ElementoBim::LajeMacica {
        id: id.to_owned(),
        pavimento: "Térreo".to_owned(),
        contorno_xy: vec![[0.0, 0.0], [l, 0.0], [l, c], [0.0, c]],
        cota_topo: 10.0,
        espessura,
        material: MaterialConcreto::padrao(),
    }
}

/// Pilar 0,30 × 0,40 em (687123.456, 8154321.987, 812.345), girado 0,5 rad, com a altura dada (m).
fn pilar_utm(altura: f64) -> ElementoBim {
    ElementoBim::PilarRetangular {
        id: "P1".to_owned(),
        pavimento: "Térreo".to_owned(),
        base: [687123.456, 8154321.987, 812.345],
        largura: 0.30,
        profundidade: 0.40,
        altura,
        rotacao_rad: 0.5,
        material: MaterialConcreto::padrao(),
    }
}

/// Número de barras do registro gravado.
fn conjuntos_e_barras(host: &FakeHost) -> (usize, u32) {
    let registro = ler_registro(host).expect("registro");
    (
        registro.conjuntos.len(),
        registro.conjuntos.iter().map(|c| c.distribuicao.n).sum(),
    )
}

/// Os textos dos avisos novos da gravação, na ordem, sem o prefixo `TRS_ARMAR: aviso {alvo}: `. Exige que eles sejam as
/// últimas linhas (só com a frase final depois), que nenhum outro aviso novo saia, e que sem aviso não haja frase final.
fn textos_dos_avisos(host: &FakeHost, alvo: &str) -> Vec<String> {
    let mut saida = da_gravacao(host);
    if !saida.iter().any(|m| m.contains(": aviso ")) {
        assert!(!saida.iter().any(|m| m == FRASE), "{saida:?}");
        return Vec::new();
    }
    assert_eq!(saida.pop().as_deref(), Some(FRASE), "{saida:?}");
    let primeiro = saida
        .iter()
        .position(|m| m.contains(": aviso "))
        .expect("aviso");
    let prefixo = format!("TRS_ARMAR: aviso {alvo}: ");
    saida
        .split_off(primeiro)
        .iter()
        .map(|m| {
            m.strip_prefix(&prefixo)
                .unwrap_or_else(|| panic!("{m} sem o prefixo «{prefixo}»"))
                .to_owned()
        })
        .collect()
}

#[test]
fn n01_muro_de_15_m_padrao_sem_aviso() {
    let _t = trava();
    let mut host = FakeHost::default();
    let m =
        criar_elemento(&mut host, muro_m1("M1", [0.0, 0.0, 0.0], [15.0, 0.0, 0.0])).expect("muro");
    host.infos.clear();
    armar(&mut host, m, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(conjuntos_e_barras(&host), (20, 512));
    assert_eq!(total_de_barras_no_desenho(&host), 512);
    let saida = da_gravacao(&host);
    assert_eq!(saida.len(), 2, "{saida:?}");
    assert_eq!(
        saida[1],
        "TRS_ARMAR: traspasse calculado com fck 30 MPa: Ø10 61 a 86 cm"
    );
    assert!(!saida.iter().any(|l| l.contains("aviso")), "{saida:?}");
}

#[test]
fn n02_laje_de_15_m_padrao_sem_aviso() {
    let _t = trava();
    let mut host = FakeHost::default();
    let l = criar_elemento(&mut host, laje_retangular("L1", 15.0, 15.0, 0.15)).expect("laje");
    armar(&mut host, l, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(conjuntos_e_barras(&host), (16, 808));
    let saida = da_gravacao(&host);
    assert!(!saida.iter().any(|m| m.contains("aviso")), "{saida:?}");
}

#[test]
fn n03_laje_25_30_aviso_das_principais_e_final() {
    let _t = trava();
    let mut host = FakeHost::default();
    let l = criar_elemento(&mut host, laje_retangular("L1", 5.0, 4.0, 0.15)).expect("laje");
    armar(
        &mut host,
        l,
        &[("inf_esp1", txt("25")), ("inf_esp2", txt("30"))],
    );
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(total_de_barras_no_desenho(&host), 97);
    assert_eq!(
        textos_dos_avisos(&host, "na laje L1"),
        ["barras principais a cada 24,6 cm; o máximo é 20 cm (NBR 6118, 20.1)"]
    );
}

#[test]
fn n04_zonas_135_e_120_avisos_de_estribo() {
    let _t = trava();
    for (zona, barras, conjuntos, espaco, maximo) in [
        ("135", 34_usize, 4_usize, "23,4", "15"),
        ("120", 31, 5, "26,7", "15"),
    ] {
        let mut host = FakeHost::default();
        let p = criar_elemento(
            &mut host,
            pilar_sobre_sapata("P1", [0.0, 0.0, 0.0], (0.30, 0.40), 0.0),
        )
        .expect("pilar");
        armar(
            &mut host,
            p,
            &[
                ("estribo_esp", txt("30")),
                ("zona_ini_comp", txt(zona)),
                ("zona_fim_comp", txt(zona)),
            ],
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(total_de_barras_no_desenho(&host), barras, "zona {zona}");
        assert_eq!(conjuntos_e_barras(&host).0, conjuntos, "zona {zona}");
        assert_eq!(
            textos_dos_avisos(&host, "no pilar P1"),
            [format!(
                "estribos a cada {espaco} cm; o máximo é {maximo} cm (NBR 6118, 18.4.3)"
            )],
            "zona {zona}"
        );
    }
}

#[test]
fn n05_padroes_de_pilar_e_viga_sem_aviso() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p = criar_elemento(
        &mut host,
        pilar_sobre_sapata("P1", [0.0, 0.0, 0.0], (0.30, 0.40), 0.0),
    )
    .expect("pilar");
    armar(&mut host, p, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(total_de_barras_no_desenho(&host), 25);
    assert!(!da_gravacao(&host).iter().any(|m| m.contains("aviso")));
    host.infos.clear();
    let v = criar_viga(&mut host, "V1", [0.0, 0.0, 0.0], [5.0, 0.0, 0.0]);
    let antes = total_de_barras_no_desenho(&host);
    armar(&mut host, v, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(total_de_barras_no_desenho(&host) - antes, 39);
    assert!(!da_gravacao(&host).iter().any(|m| m.contains("aviso")));
}

#[test]
fn n06_brita_38_aviso_e_erros_sem_mexer_no_desenho() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p = criar_elemento(
        &mut host,
        pilar_sobre_sapata("P1", [0.0, 0.0, 0.0], (0.30, 0.40), 0.0),
    )
    .expect("pilar");
    armar(&mut host, p, &[("brita", txt("38"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let saida = da_gravacao(&host);
    assert!(
        saida.iter().any(|m| m.as_str()
            == "TRS_ARMAR: aviso no pilar P1: brita de 38 mm; o máximo é 36 mm, 1,2 vez o cobrimento (NBR 6118, 7.4.7.6)"),
        "{saida:?}"
    );
    assert_eq!(
        saida.last().map(String::as_str),
        Some("TRS_ARMAR: os avisos não substituem o dimensionamento")
    );
    let barras = total_de_barras_no_desenho(&host);
    let registro = conjuntos_e_barras(&host);
    for (ruim, erro) in [
        (
            "0",
            "TRS_ARMAR: Brita: dimensão máxima (mm): o valor tem de ser maior que zero",
        ),
        (
            "-1",
            "TRS_ARMAR: Brita: dimensão máxima (mm): o valor tem de ser maior que zero",
        ),
        (
            "x",
            "TRS_ARMAR: Brita: dimensão máxima (mm): número inválido",
        ),
        (
            "",
            "TRS_ARMAR: Brita: dimensão máxima (mm): número inválido",
        ),
    ] {
        host.erros.clear();
        host.infos.clear();
        let q = criar_elemento(
            &mut host,
            pilar_sobre_sapata("P2", [3.0, 0.0, 0.0], (0.30, 0.40), 0.0),
        )
        .expect("pilar");
        let antes = total_de_barras_no_desenho(&host);
        armar(&mut host, q, &[("brita", txt(ruim))]);
        assert_eq!(host.erros, vec![erro.to_owned()], "{ruim:?}");
        assert_eq!(total_de_barras_no_desenho(&host), antes, "{ruim:?}");
        assert_eq!(conjuntos_e_barras(&host), registro, "{ruim:?}");
        let _ = barras;
    }
}

#[test]
fn n07_viga_com_dois_avisos() {
    let _t = trava();
    let mut host = FakeHost::default();
    let v = criar_viga(&mut host, "V1", [0.0, 0.0, 0.0], [5.0, 0.0, 0.0]);
    armar(&mut host, v, &[("estribo_esp", txt("30"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(
        textos_dos_avisos(&host, "na viga V1"),
        ["estribos a cada 29 cm; o máximo é 27,4 cm (NBR 6118, 18.3.3.2)"]
    );
    let mut host = FakeHost::default();
    let v = criar_viga(&mut host, "V1", [0.0, 0.0, 0.0], [5.0, 0.0, 0.0]);
    armar(
        &mut host,
        v,
        &[
            ("aco", opcao(1)),
            ("inf_bitola", opcao(indice_da_bitola(Bitola::D16))),
            ("brita", txt("25")),
            ("estribo_esp", txt("30")),
        ],
    );
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(
        textos_dos_avisos(&host, "na viga V1"),
        [
            "estribos a cada 29 cm; o máximo é 27,3 cm (NBR 6118, 18.3.3.2)",
            "CA-60 com Ø16 mm; o fio CA-60 vai até Ø10 mm (NBR 7480, 4.1)",
        ]
    );
}

#[test]
fn n08_limite_exato_em_utm() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p = criar_elemento(&mut host, pilar_utm(3.0663)).expect("pilar");
    armar(&mut host, p, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(
        !da_gravacao(&host).iter().any(|m| m.contains("aviso")),
        "{:?}",
        host.infos
    );

    let mut host = FakeHost::default();
    let p = criar_elemento(&mut host, pilar_utm(3.0683)).expect("pilar");
    armar(&mut host, p, &[("estribo_esp", txt("15,2"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(
        !da_gravacao(&host).iter().any(|m| m.contains("aviso")),
        "{:?}",
        host.infos
    );

    let mut host = FakeHost::default();
    let p = criar_elemento(&mut host, pilar_utm(3.0863)).expect("pilar");
    armar(&mut host, p, &[("estribo_esp", txt("15,2"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(
        da_gravacao(&host)
            .iter()
            .any(|m| m.contains("estribos a cada 15,1 cm; o máximo é 15 cm")),
        "{:?}",
        host.infos
    );
}

/// Sapata quadrada de `largura` m, bloco `base`, pescoço `pescoco` e topo `topo` (m), na origem.
fn sapata_de(id: &str, largura: f64, base: f64, pescoco: f64, topo: f64) -> ElementoBim {
    ElementoBim::SapataIsolada {
        id: id.to_owned(),
        pavimento: "Térreo".to_owned(),
        centro_base: [0.0, 0.0, 0.0],
        largura_x: largura,
        largura_y: largura,
        altura_base: base,
        altura_pescoco: pescoco,
        topo_x: topo,
        topo_y: topo,
        material: MaterialConcreto::padrao(),
    }
}

/// Texto de um campo da janela (`None` se não é texto).
fn texto_do_campo(campos: &HashMap<String, DialogValue>, id: &str) -> Option<String> {
    match campos.get(id) {
        Some(DialogValue::Text(t)) => Some(t.clone()),
        _ => None,
    }
}

/// Posição de um texto na saída (panica se não está).
fn posicao(saida: &[String], texto: &str) -> usize {
    saida
        .iter()
        .position(|m| m.contains(texto))
        .unwrap_or_else(|| panic!("falta «{texto}» em {saida:?}"))
}

const FRASE: &str = "TRS_ARMAR: os avisos não substituem o dimensionamento";
const RECUSA_PONTAS: &str = "; com as pontas da malha retas a sapata aceita estas barras: use pontas retas, ou diminua o pé ou a bitola da malha";

#[test]
fn n09_sapata_090_recusa_e_com_malha_retas() {
    let _t = trava();
    let mut host = FakeHost::default();
    let s1 = criar_elemento(&mut host, sapata_de("S1", 0.90, 0.50, 0.30, 0.30)).expect("sapata");
    criar_elemento(
        &mut host,
        pilar_sobre_sapata("P1", [0.0, 0.0, 0.80], (0.30, 0.30), 0.0),
    )
    .expect("pilar");
    let antes = total_de_barras_no_desenho(&host);
    armar(&mut host, s1, &[("arranque", opcao(1))]);
    assert_eq!(
        host.erros,
        vec![format!(
            "TRS_ARMAR: o pé do arranque ou da vertical sai da sapata: diminua o pé (pilar na borda da sapata não tem arranque padrão){RECUSA_PONTAS}"
        )]
    );
    assert_eq!(total_de_barras_no_desenho(&host), antes);
    host.erros.clear();
    armar(
        &mut host,
        s1,
        &[("arranque", opcao(1)), ("m_dobra", opcao(0))],
    );
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(total_de_barras_no_desenho(&host) - antes, 20);
    assert_eq!(conjuntos_e_barras(&host).0, 5);
    let saida = da_gravacao(&host);
    assert!(
        saida.iter().any(|m| m.as_str()
            == "TRS_ARMAR: aviso na sapata S1: malha com pontas retas; use as pontas dobradas para cima (NBR 6118, 22.6.4.1.1)"),
        "{saida:?}"
    );
    assert_eq!(saida.last().map(String::as_str), Some(FRASE), "{saida:?}");
}

#[test]
fn n10_sapata_095_sem_aviso() {
    let _t = trava();
    let mut host = FakeHost::default();
    let s1 = criar_elemento(&mut host, sapata_de("S1", 0.95, 0.50, 0.30, 0.30)).expect("sapata");
    criar_elemento(
        &mut host,
        pilar_sobre_sapata("P1", [0.0, 0.0, 0.80], (0.30, 0.30), 0.0),
    )
    .expect("pilar");
    let antes = total_de_barras_no_desenho(&host);
    // "idem" com as pontas padrão (dobradas): o 0,90 recusa com elas, o 0,95 aceita sem aviso.
    armar(&mut host, s1, &[("arranque", opcao(1))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(total_de_barras_no_desenho(&host) - antes, 20);
    assert_eq!(conjuntos_e_barras(&host).0, 5);
    assert!(
        !da_gravacao(&host).iter().any(|m| m.contains("aviso")),
        "{:?}",
        host.infos
    );
}

#[test]
fn n11_bloco_baixo_da_sapata_sem_pilar() {
    let _t = trava();
    // 0,10: a espessura não comporta as duas camadas; sem dica.
    let mut host = FakeHost::default();
    let s1 = criar_elemento(&mut host, sapata_de("S1", 2.0, 0.10, 0.30, 0.60)).expect("sapata");
    armar(&mut host, s1, &[]);
    assert_eq!(
        host.erros,
        vec![
            "TRS_ARMAR: armadura de área: a espessura não comporta as duas camadas de barras"
                .to_owned()
        ]
    );
    // 0,15: recusa com a dica das pontas retas.
    let mut host = FakeHost::default();
    let s1 = criar_elemento(&mut host, sapata_de("S1", 2.0, 0.15, 0.30, 0.60)).expect("sapata");
    armar(&mut host, s1, &[]);
    assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
    assert!(host.erros[0].starts_with("TRS_ARMAR: "), "{:?}", host.erros);
    assert!(host.erros[0].ends_with(RECUSA_PONTAS), "{:?}", host.erros);
    // 0,17 e 0,25: avisos da ponta dobrada, com a altura medida e o mínimo.
    for (bloco, texto) in [
        (
            0.17,
            "ponta dobrada da malha com 5,8 cm de altura; o mínimo é 14,4 cm",
        ),
        (0.25, "13,8 cm"),
    ] {
        let mut host = FakeHost::default();
        let s1 =
            criar_elemento(&mut host, sapata_de("S1", 2.0, bloco, 0.30, 0.60)).expect("sapata");
        armar(&mut host, s1, &[]);
        assert!(host.erros.is_empty(), "bloco {bloco}: {:?}", host.erros);
        let saida = da_gravacao(&host);
        assert!(
            saida.iter().any(|m| m.contains(texto)),
            "bloco {bloco}: {saida:?}"
        );
    }
}

#[test]
fn n12_pilar_de_15_estreito_sobre_a_sapata() {
    let _t = trava();
    let mut host = FakeHost::default();
    let s1 = criar_elemento(&mut host, sapata_s1("S1")).expect("sapata");
    let p1 = criar_elemento(
        &mut host,
        pilar_sobre_sapata("P1", [0.0, 0.0, 0.80], (0.15, 0.40), 0.0),
    )
    .expect("pilar");
    let _ = s1;
    armar(&mut host, p1, &[]);
    assert_eq!(
        host.erros,
        vec!["TRS_ARMAR: a seção é pequena demais para o estribo com esse cobrimento e essa bitola; se o pilar é estreito, diminua o cobrimento".to_owned()]
    );
    host.erros.clear();
    host.infos.clear();
    let antes = total_de_barras_no_desenho(&host);
    armar(&mut host, p1, &[("cobrimento", txt("3"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(total_de_barras_no_desenho(&host) - antes, 25);
    let saida = da_gravacao(&host);
    let a = posicao(
        &saida,
        "barras longitudinais a cada 31,5 cm, de eixo a eixo; o máximo é 30 cm",
    );
    let b = posicao(
        &saida,
        "cobrimento de 3 cm no pilar junto da fundação; o mínimo é 4,5 cm",
    );
    assert!(a < b, "{saida:?}");
    assert_eq!(saida.last().map(String::as_str), Some(FRASE), "{saida:?}");
}

#[test]
fn n13_arranque_de_pilar_fino_com_cobrimento_da_sapata() {
    let _t = trava();
    let mut host = FakeHost::default();
    let s1 = criar_elemento(&mut host, sapata_s1("S1")).expect("sapata");
    let p1 = criar_elemento(
        &mut host,
        pilar_sobre_sapata("P1", [0.0, 0.0, 0.80], (0.15, 0.40), 0.0),
    )
    .expect("pilar");
    armar(&mut host, p1, &[("cobrimento", txt("3"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    host.erros.clear();
    armar(
        &mut host,
        s1,
        &[("arranque", opcao(1)), ("p_cobrimento", txt("4,5"))],
    );
    assert_eq!(
        host.erros,
        vec!["TRS_ARMAR: a seção do pilar é pequena demais para o estribo; diminua o cobrimento do pilar ou a bitola do estribo".to_owned()]
    );
    host.erros.clear();
    host.infos.clear();
    let antes = total_de_barras_no_desenho(&host);
    armar(&mut host, s1, &[("arranque", opcao(1))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(total_de_barras_no_desenho(&host) - antes, 34);
    assert!(
        da_gravacao(&host).iter().any(
            |m| m.contains("aviso na sapata S1: cobrimento de 3 cm no pilar junto da fundação")
        ),
        "{:?}",
        host.infos
    );
}

#[test]
fn n14_taxa_em_dobro_pelo_arranque_do_pilar() {
    let _t = trava();
    let mut host = FakeHost::default();
    let s1 = criar_elemento(&mut host, sapata_s1("S1")).expect("sapata");
    let p1 = criar_elemento(
        &mut host,
        pilar_sobre_sapata("P1", [0.0, 0.0, 0.80], (0.30, 0.40), 0.0),
    )
    .expect("pilar");
    armar(
        &mut host,
        p1,
        &[
            ("long_bitola", opcao(indice_da_bitola(Bitola::D25))),
            ("long_n", txt("4")),
            ("inter_n", txt("3")),
        ],
    );
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    // Antes do arranque a sapata está sob o pilar, mas não há emenda no pé: 5,7 %, sem aviso de aço demais.
    let flambagem = "2 barras longitudinais longe do canto do estribo, que segura até 2 barras a até 12,6 cm dele: ponha grampo suplementar (NBR 6118, 18.2.4)";
    assert_eq!(textos_dos_avisos(&host, "no pilar P1"), [flambagem]);
    armar(
        &mut host,
        s1,
        &[
            ("arranque", opcao(1)),
            ("p_n", txt("2")),
            ("p_inter", txt("0")),
            ("p_bitola", opcao(indice_da_bitola(Bitola::D12_5))),
        ],
    );
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    host.infos.clear();
    armar(
        &mut host,
        p1,
        &[
            ("long_bitola", opcao(indice_da_bitola(Bitola::D25))),
            ("long_n", txt("4")),
            ("inter_n", txt("3")),
        ],
    );
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(
        textos_dos_avisos(&host, "no pilar P1"),
        [
            flambagem,
            "aço longitudinal de 11,5 % da seção, em dobro onde há emenda; o máximo é 8 % (NBR 6118, 17.3.5.3)",
        ]
    );
}

#[test]
fn n15_muro_com_passos_grandes() {
    let _t = trava();
    let mut host = FakeHost::default();
    let m =
        criar_elemento(&mut host, muro_m1("M1", [0.0, 0.0, 0.0], [15.0, 0.0, 0.0])).expect("muro");
    host.infos.clear();
    armar(
        &mut host,
        m,
        &[
            ("esq_v_esp", txt("25")),
            ("dir_h_esp", txt("40")),
            ("si_t_esp", txt("30")),
        ],
    );
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(total_de_barras_no_desenho(&host), 408);
    assert_eq!(
        textos_dos_avisos(&host, "no muro M1"),
        [
            "barras principais a cada 29,8 cm; o máximo é 20 cm (NBR 6118, 20.1)",
            "barras secundárias a cada 35,9 cm; o máximo é 33 cm (NBR 6118, 20.1)",
        ]
    );
}

#[test]
fn n16_sapata_em_ca_60_com_malha_retas() {
    let _t = trava();
    let mut host = FakeHost::default();
    let s1 = criar_elemento(&mut host, sapata_s1("S1")).expect("sapata");
    armar(&mut host, s1, &[("aco", opcao(1)), ("m_dobra", opcao(0))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(
        textos_dos_avisos(&host, "na sapata S1"),
        [
            "malha com pontas retas; use as pontas dobradas para cima (NBR 6118, 22.6.4.1.1)",
            "CA-60 com Ø12,5 mm; o fio CA-60 vai até Ø10 mm (NBR 7480, 4.1)",
        ]
    );
}

#[test]
fn n17_janela_do_pilar_novo_segue_a_sapata() {
    let _t = trava();
    // Pilar novo sobre sapata sem armação: 4,5.
    let mut host = FakeHost::default();
    criar_elemento(&mut host, sapata_s1("S1")).expect("sapata");
    let p1 = criar_elemento(
        &mut host,
        pilar_sobre_sapata("P1", [0.0, 0.0, 0.80], (0.40, 0.40), 0.0),
    )
    .expect("pilar");
    let campos = janela_de(&mut host, p1);
    assert_eq!(
        texto_do_campo(&campos, "cobrimento").as_deref(),
        Some("4,5")
    );
    // Pilar solto armado antes com 6: o pilar NOVO sobre a sapata mostra 6 (o maior lembrado vence os 4,5). Antes com 2,5:
    // mostra 4,5.
    for (antes, esperado) in [("6", "6"), ("2,5", "4,5")] {
        let mut host = FakeHost::default();
        criar_elemento(&mut host, sapata_s1("S1")).expect("sapata");
        let p2 = criar_elemento(
            &mut host,
            pilar_sobre_sapata("P2", [5.0, 0.0, 0.0], (0.40, 0.40), 0.0),
        )
        .expect("pilar");
        armar(&mut host, p2, &[("cobrimento", txt(antes))]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let p1 = criar_elemento(
            &mut host,
            pilar_sobre_sapata("P1", [0.0, 0.0, 0.80], (0.40, 0.40), 0.0),
        )
        .expect("pilar");
        let campos = janela_de(&mut host, p1);
        assert_eq!(
            texto_do_campo(&campos, "cobrimento").as_deref(),
            Some(esperado),
            "antes com {antes}"
        );
    }
    // Pilar solto armado com 6: a janela dele mostra 6.
    let mut host = FakeHost::default();
    let p2 = criar_elemento(
        &mut host,
        pilar_sobre_sapata("P2", [5.0, 0.0, 0.0], (0.40, 0.40), 0.0),
    )
    .expect("pilar");
    armar(&mut host, p2, &[("cobrimento", txt("6"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let campos = janela_de(&mut host, p2);
    assert_eq!(texto_do_campo(&campos, "cobrimento").as_deref(), Some("6"));
    // Sapata armada com arranque e p_cobrimento 3,5: o pilar novo sobre ela mostra 3,5.
    let mut host = FakeHost::default();
    let s1 = criar_elemento(&mut host, sapata_s1("S1")).expect("sapata");
    let p1 = criar_elemento(
        &mut host,
        pilar_sobre_sapata("P1", [0.0, 0.0, 0.80], (0.40, 0.40), 0.0),
    )
    .expect("pilar");
    armar(
        &mut host,
        s1,
        &[("arranque", opcao(1)), ("p_cobrimento", txt("3,5"))],
    );
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let campos = janela_de(&mut host, p1);
    assert_eq!(
        texto_do_campo(&campos, "cobrimento").as_deref(),
        Some("3,5")
    );
    // Pilar sem sapata embaixo: 3.
    let mut host = FakeHost::default();
    let p3 = criar_pilar(&mut host, "P3");
    let campos = janela_de(&mut host, p3);
    assert_eq!(texto_do_campo(&campos, "cobrimento").as_deref(), Some("3"));
}

#[test]
fn n18_janela_da_sapata_nova_segue_o_ultimo_cobrimento() {
    let _t = trava();
    // Sem pilar: 4,5 (sem lembrança).
    let mut host = FakeHost::default();
    let s1 = criar_elemento(&mut host, sapata_s1("S1")).expect("sapata");
    let campos = janela_de(&mut host, s1);
    assert_eq!(
        texto_do_campo(&campos, "p_cobrimento").as_deref(),
        Some("4,5")
    );
    // Sapata armada com p_cobrimento 3; a sapata nova mostra 4,5, a armada mostra 3.
    let mut host = FakeHost::default();
    let s1 = criar_elemento(&mut host, sapata_s1("S1")).expect("sapata");
    armar(&mut host, s1, &[("p_cobrimento", txt("3"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let s2 = criar_elemento(&mut host, sapata_de("S2", 2.0, 0.5, 0.3, 0.6)).expect("sapata");
    let campos = janela_de(&mut host, s2);
    assert_eq!(
        texto_do_campo(&campos, "p_cobrimento").as_deref(),
        Some("4,5")
    );
    let campos = janela_de(&mut host, s1);
    assert_eq!(
        texto_do_campo(&campos, "p_cobrimento").as_deref(),
        Some("3")
    );
    // Sapata armada com p_cobrimento 6: a sapata nova mostra 6 (o maior lembrado vence os 4,5).
    let mut host = FakeHost::default();
    let s1 = criar_elemento(&mut host, sapata_s1("S1")).expect("sapata");
    armar(&mut host, s1, &[("p_cobrimento", txt("6"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let s2 = criar_elemento(&mut host, sapata_de("S2", 2.0, 0.5, 0.3, 0.6)).expect("sapata");
    let campos = janela_de(&mut host, s2);
    assert_eq!(
        texto_do_campo(&campos, "p_cobrimento").as_deref(),
        Some("6")
    );
    // Sapata nova com pilar armado em cima, com 3 e com 6: vale o do pilar, mesmo abaixo de 4,5.
    for do_pilar in ["3", "6"] {
        let mut host = FakeHost::default();
        let (s1, p1) = (
            criar_elemento(&mut host, sapata_s1("S1")).expect("sapata"),
            criar_elemento(
                &mut host,
                pilar_sobre_sapata("P1", [0.0, 0.0, 0.80], (0.40, 0.40), 0.0),
            )
            .expect("pilar"),
        );
        armar(&mut host, p1, &[("cobrimento", txt(do_pilar))]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let campos = janela_de(&mut host, s1);
        assert_eq!(
            texto_do_campo(&campos, "p_cobrimento").as_deref(),
            Some(do_pilar)
        );
    }
}

#[test]
fn n19_rearmar_a_sapata_guarda_retas_e_o_cobrimento() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar_elemento(
        &mut host,
        pilar_sobre_sapata("P1", [0.0, 0.0, 0.80], (0.40, 0.40), 0.0),
    )
    .expect("P1");
    armar(&mut host, p1, &[("cobrimento", txt("3"))]);
    let s1 = criar_elemento(&mut host, sapata_s1("S1")).expect("S1");
    armar(&mut host, s1, &[("m_dobra", opcao(0))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let campos = janela_de(&mut host, s1);
    assert_eq!(
        texto_do_campo(&campos, "p_cobrimento").as_deref(),
        Some("3")
    );
    assert!(escolhido(&campos, "m_dobra", 0), "{campos:?}");
    // O pilar já armado sobre a sapata abre com o cobrimento dele, e não com o sugerido.
    let campos = janela_de(&mut host, p1);
    assert_eq!(texto_do_campo(&campos, "cobrimento").as_deref(), Some("3"));
}

#[test]
fn n20_armacao_antiga_sem_brita_rearma_sem_aviso() {
    let _t = trava();
    let mut host = FakeHost::default();
    let p1 = criar_pilar(&mut host, "P1");
    armar(&mut host, p1, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let antes = linhas_de_armacao(&host);
    assert_eq!(antes.len(), 1, "{antes:?}");
    assert!(antes[0].contains("brita=t:19;"), "{antes:?}");
    // A armação antiga não tem o par `brita`: tira-se o par inteiro, com o separador, da linha guardada.
    for e in host.xrecords.get_mut(NOME_PECAS).expect("armações") {
        if let ocs_plugin_api::host::XRecordValue::String(t) = &mut e.value
            && t.contains("|B:P1|")
        {
            *t = t.replacen("brita=t:19;", "", 1);
        }
    }
    host.infos.clear();
    armar(&mut host, p1, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert!(
        !da_gravacao(&host).iter().any(|m| m.contains("aviso")),
        "{:?}",
        host.infos
    );
    let depois = linhas_de_armacao(&host);
    assert_eq!(depois.len(), 1, "{depois:?}");
    // Os outros campos da linha iguais (o intervalo de conjuntos muda ao rearmar).
    let campos = |l: &str| {
        l.split('|')
            .nth(4)
            .unwrap_or_default()
            .replacen("brita=t:19;", "", 1)
    };
    assert_eq!(campos(&depois[0]), campos(&antes[0]));
}

#[test]
fn n21_muro_com_topo_fino_limita_o_passo_pela_menor_espessura() {
    // Espessura do muro = a menor entre base (40 cm) e topo (8 cm): o limite do passo principal é 2 × 8 = 16 cm, não 20.
    let _t = trava();
    let mut host = FakeHost::default();
    let muro = ElementoBim::MuroArrimo {
        id: "M1".to_owned(),
        pavimento: "Térreo".to_owned(),
        inicio: [0.0, 0.0, 0.0],
        fim: [15.0, 0.0, 0.0],
        espessura_base: 0.40,
        espessura_topo: 0.08,
        altura: 3.0,
        largura_sapata: 2.00,
        espessura_sapata: 0.40,
        material: MaterialConcreto::padrao(),
    };
    let m = criar_elemento(&mut host, muro).expect("muro");
    host.infos.clear();
    armar(
        &mut host,
        m,
        &[
            ("cobrimento", txt("2")),
            ("esq_v_bitola", opcao(indice_da_bitola(Bitola::D6_3))),
            ("esq_h_bitola", opcao(indice_da_bitola(Bitola::D5))),
            ("esq_v_esp", txt("18")),
        ],
    );
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let saida = da_gravacao(&host);
    // Medido: passo de 17,8 cm (espaçamento pedido 18 cm, distribuído ao longo do muro); 17,8 > 16 = 2 × 8 cm.
    assert!(
        saida
            .iter()
            .any(|m| m.contains("barras principais a cada 17,8 cm; o máximo é 16 cm")),
        "{saida:?}"
    );
    // 1/8 da espessura menor (8 cm) = 1 cm = Ø10 mm; com a maior (40 cm) seria Ø50 mm.
    assert!(
        saida
            .iter()
            .any(|m| m.contains("o máximo é Ø10 mm, 1/8 da espessura")),
        "{saida:?}"
    );
}

#[test]
fn n22_sapata_armada_sem_arranque_nao_da_o_cobrimento_ao_pilar_novo() {
    // Arranque «Não» (índice 0) não é arranque: o pilar novo sobre a sapata sugere o do solo, 4,5, não o 3,5 guardado.
    let _t = trava();
    let mut host = FakeHost::default();
    let s1 = criar_elemento(&mut host, sapata_s1("S1")).expect("sapata");
    armar(&mut host, s1, &[("p_cobrimento", txt("3,5"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let p1 = criar_elemento(
        &mut host,
        pilar_sobre_sapata("P1", [0.0, 0.0, 0.80], (0.40, 0.40), 0.0),
    )
    .expect("pilar");
    let campos = janela_de(&mut host, p1);
    assert_eq!(
        texto_do_campo(&campos, "cobrimento").as_deref(),
        Some("4,5")
    );
}

#[test]
fn n23_sem_dica_de_pontas_retas_quando_elas_tambem_nao_cabem() {
    // Pé de 60 cm na sapata 0,90: as pontas retas também não cabem, então a mensagem não traz a dica.
    let _t = trava();
    let mut host = FakeHost::default();
    let s1 = criar_elemento(&mut host, sapata_de("S1", 0.90, 0.50, 0.30, 0.30)).expect("sapata");
    criar_elemento(
        &mut host,
        pilar_sobre_sapata("P1", [0.0, 0.0, 0.80], (0.30, 0.30), 0.0),
    )
    .expect("pilar");
    armar(&mut host, s1, &[("arranque", opcao(1)), ("pe", txt("60"))]);
    assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
    assert!(host.erros[0].starts_with("TRS_ARMAR: "), "{:?}", host.erros);
    assert!(
        !host.erros[0].contains("com as pontas da malha retas"),
        "{:?}",
        host.erros
    );
}

#[test]
fn n24_viga_sem_dica_de_pilar_estreito() {
    // A dica «se o pilar é estreito» é só do pilar: a viga com cobrimento que não cabe recebe a mensagem sem ela.
    let _t = trava();
    let mut host = FakeHost::default();
    let v = criar_viga(&mut host, "V1", [0.0, 0.0, 0.0], [5.0, 0.0, 0.0]);
    armar(&mut host, v, &[("cobrimento", txt("9"))]);
    assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
    assert!(!host.erros[0].contains("estreito"), "{:?}", host.erros);
}

#[test]
fn n25_viga_com_brita_grande_avisa_a_brita() {
    let _t = trava();
    let mut host = FakeHost::default();
    let v = criar_viga(&mut host, "V1", [0.0, 0.0, 0.0], [5.0, 0.0, 0.0]);
    host.infos.clear();
    armar(&mut host, v, &[("brita", txt("38"))]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    let saida = da_gravacao(&host);
    assert!(
        saida
            .iter()
            .any(|m| m.contains("aviso na viga V1: brita de 38 mm; o máximo é 36 mm")),
        "{saida:?}"
    );
}

/// Arma a peça num desenho novo com os pares dados e devolve os textos dos avisos dela.
fn avisos_ao_armar(
    elemento: ElementoBim,
    pares: &[(&str, DialogValue)],
    alvo: &str,
) -> Vec<String> {
    let mut host = FakeHost::default();
    let h = criar_elemento(&mut host, elemento).expect("peça");
    host.infos.clear();
    armar(&mut host, h, pares);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    textos_dos_avisos(&host, alvo)
}

#[test]
fn n26_viga_confere_a_fileira_superior_e_a_pele() {
    let _t = trava();
    let v = |altura: f64| ElementoBim::VigaRetangular {
        id: "V1".to_owned(),
        pavimento: "Térreo".to_owned(),
        inicio: [0.0; 3],
        fim: [5.0, 0.0, 0.0],
        largura: 0.20,
        altura,
        material: MaterialConcreto::padrao(),
    };
    // Só a fileira de cima é apertada: 5 Ø16 em 20 cm.
    assert_eq!(
        avisos_ao_armar(
            v(0.50),
            &[
                ("sup_bitola", opcao(indice_da_bitola(Bitola::D16))),
                ("sup_n", txt("5")),
            ],
            "na viga V1"
        ),
        [
            "vão livre de 1,2 cm entre barras; o mínimo é 2,3 cm (NBR 6118, 18.3.2.2 na viga e 18.4.2.2 no pilar)"
        ]
    );
    // 70 cm: 3 Ø10 por lado passam dos 1,4 cm² da pele; 1 Ø10 não.
    let pele = |n: &str| {
        avisos_ao_armar(
            v(0.70),
            &[
                ("pele_bitola", opcao(indice_da_bitola(Bitola::D10))),
                ("pele_n", txt(n)),
            ],
            "na viga V1",
        )
    };
    assert_eq!(pele("3"), Vec::<String>::new());
    assert_eq!(
        pele("1"),
        [
            "armadura de pele de 0,8 cm² por face; o mínimo é 1,4 cm² em viga com mais de 60 cm de altura (NBR 6118, 17.3.5.2.3)",
            "barras de pele a cada 30,8 cm; o máximo é 20 cm (NBR 6118, 17.3.5.2.3 e 18.3.5)",
        ]
    );
}

#[test]
fn n27_sapata_confere_a_direcao_2_e_o_aco_do_estribo_do_arranque() {
    let _t = trava();
    // Direção 1 Ø12,5 com a ponta certa; a direção 2, Ø20, com a ponta curta.
    assert_eq!(
        avisos_ao_armar(
            sapata_de("S1", 2.0, 0.30, 0.30, 0.60),
            &[("m_bitola2", opcao(indice_da_bitola(Bitola::D20)))],
            "na sapata S1"
        ),
        [
            "ponta dobrada da malha com 18,8 cm de altura; o mínimo é 26 cm (NBR 6118, 9.4.2.3 e 22.6.4.1.1)"
        ]
    );
    // Estribo do pilar em CA-60 Ø5: o aço conferido com ele é o do estribo, e não o da malha (CA-50 Ø5 não existe).
    assert_eq!(
        avisos_ao_armar(
            sapata_s1("S1"),
            &[
                ("arranque", opcao(1)),
                ("p_estribo_aco", opcao(1)),
                ("p_estribo_bitola", opcao(indice_da_bitola(Bitola::D5))),
            ],
            "na sapata S1"
        ),
        Vec::<String>::new()
    );
}

#[test]
fn n28_muro_confere_a_malha_superior_e_usa_a_espessura_da_sapata() {
    let _t = trava();
    assert_eq!(
        avisos_ao_armar(
            muro_m1("M1", [0.0; 3], [15.0, 0.0, 0.0]),
            &[("ss_t_esp", txt("30"))],
            "no muro M1"
        ),
        ["barras principais a cada 29,8 cm; o máximo é 20 cm (NBR 6118, 20.1)"]
    );
    // Parede fina no topo (8 cm), com barras que cabem nela, e a sapata de 40 cm com a malha padrão (Ø12,5): sem aviso.
    let muro = ElementoBim::MuroArrimo {
        id: "M1".to_owned(),
        pavimento: "Térreo".to_owned(),
        inicio: [0.0; 3],
        fim: [15.0, 0.0, 0.0],
        espessura_base: 0.40,
        espessura_topo: 0.08,
        altura: 3.0,
        largura_sapata: 2.00,
        espessura_sapata: 0.40,
        material: MaterialConcreto::padrao(),
    };
    let d = |b: Bitola| opcao(indice_da_bitola(b));
    assert_eq!(
        avisos_ao_armar(
            muro,
            &[
                ("cobrimento", txt("2")),
                ("esq_v_bitola", d(Bitola::D6_3)),
                ("esq_h_bitola", d(Bitola::D6_3)),
                ("dir_v_bitola", d(Bitola::D6_3)),
                ("dir_h_bitola", d(Bitola::D6_3)),
                ("esq_h_esp", txt("15")),
                ("dir_h_esp", txt("15")),
            ],
            "no muro M1"
        ),
        Vec::<String>::new()
    );
}

#[test]
fn n29_laje_confere_as_duas_faces_sem_supor_qual_direcao_e_a_principal() {
    let _t = trava();
    let laje = || laje_retangular("L1", 5.0, 4.0, 0.15);
    // Só a face de cima passa do limite.
    assert_eq!(
        avisos_ao_armar(
            laje(),
            &[("sup_esp1", txt("25")), ("sup_esp2", txt("25"))],
            "na laje L1"
        ),
        ["barras principais a cada 24,6 cm; o máximo é 20 cm (NBR 6118, 20.1)"]
    );
    // Uma direção cumpre os 20 cm: ela é a principal, e a outra pode ir até 33 cm, seja qual for a de fora.
    for pares in [
        [("inf_esp1", txt("25")), ("inf_esp2", txt("15"))],
        [("inf_esp1", txt("15")), ("inf_esp2", txt("25"))],
    ] {
        assert_eq!(
            avisos_ao_armar(laje(), &pares, "na laje L1"),
            Vec::<String>::new(),
            "{pares:?}"
        );
    }
}

#[test]
fn n30_pilar_espera_aco_do_estribo_e_dica_quando_as_barras_nao_cabem() {
    let _t = trava();
    let pilar = || pilar_sobre_sapata("P1", [0.0; 3], (0.30, 0.40), 0.0);
    // Com espera há emenda no topo: a taxa conta em dobro, sem sapata nenhuma no desenho.
    let cheio = |espera: &str| {
        avisos_ao_armar(
            pilar(),
            &[
                ("long_bitola", opcao(indice_da_bitola(Bitola::D25))),
                ("long_n", txt("4")),
                ("inter_n", txt("3")),
                ("espera", txt(espera)),
            ],
            "no pilar P1",
        )
    };
    assert!(!cheio("0").iter().any(|t| t.contains("em dobro")));
    assert!(cheio("100").iter().any(|t| t.starts_with(
        "aço longitudinal de 11,5 % da seção, em dobro onde há emenda; o máximo é 8 %"
    )));
    // Estribo em CA-60 Ø5 com barras em CA-50 Ø12,5: cada aço com a sua bitola, sem aviso.
    assert_eq!(
        avisos_ao_armar(
            pilar(),
            &[
                ("estribo_aco", opcao(1)),
                ("estribo_bitola", opcao(indice_da_bitola(Bitola::D5))),
            ],
            "no pilar P1"
        ),
        Vec::<String>::new()
    );
    // Barras que não cabem na seção: a recusa também traz a dica do pilar estreito.
    let mut host = FakeHost::default();
    let p = criar_elemento(&mut host, pilar()).expect("pilar");
    armar(
        &mut host,
        p,
        &[
            ("long_bitola", opcao(indice_da_bitola(Bitola::D25))),
            ("long_n", txt("12")),
        ],
    );
    assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
    assert!(
        !host.erros[0].contains("a seção é pequena demais para o estribo")
            && host.erros[0].ends_with("; se o pilar é estreito, diminua o cobrimento"),
        "{:?}",
        host.erros
    );
}

#[test]
fn n31_laje_com_uma_linha_sem_barra_nao_avisa_o_passo() {
    // Laje triangular de 1,80 × 0,45 m: na direção 1 há duas linhas, a 38 cm, e a da ponta não tem barra. Com uma linha só
    // não há passo entre barras, e 38 cm (mais que os 33) não é aviso.
    let _t = trava();
    let laje = ElementoBim::LajeMacica {
        id: "L1".to_owned(),
        pavimento: "Térreo".to_owned(),
        contorno_xy: vec![[0.0, 0.0], [1.80, 0.0], [0.0, 0.45]],
        cota_topo: 10.0,
        espessura: 0.40,
        material: MaterialConcreto::padrao(),
    };
    assert_eq!(
        avisos_ao_armar(
            laje,
            &[("inf_esp1", txt("45")), ("sup", opcao(1))],
            "na laje L1"
        ),
        Vec::<String>::new()
    );
}

/// Peça com o fck do material trocado (o padrão é C30).
fn com_fck(mut elemento: ElementoBim, fck: f64) -> ElementoBim {
    if let ElementoBim::LajeMacica { material, .. } | ElementoBim::MuroArrimo { material, .. } =
        &mut elemento
    {
        material.fck_mpa = fck;
    }
    elemento
}

/// Laje retangular com o fck dado.
fn laje_com_fck(id: &str, l: f64, c: f64, espessura: f64, fck: f64) -> ElementoBim {
    com_fck(laje_retangular(id, l, c, espessura), fck)
}

/// Texto do traspasse calculado na mensagem de uma laje com fck `fck`.
fn linha_calculada(fck: &str, texto: &str) -> String {
    format!("TRS_ARMAR: traspasse calculado com fck {fck} MPa: {texto}")
}

/// Mensagens da gravação que são o traspasse calculado (a linha do calculado).
fn linhas_calculadas(host: &FakeHost) -> Vec<String> {
    da_gravacao(host)
        .into_iter()
        .filter(|m| m.starts_with("TRS_ARMAR: traspasse calculado"))
        .collect()
}

#[test]
fn laje_traspasse_calculado() {
    let _t = trava();
    // 15 × 15 × 0,15 fck 25: Ø10 c/15 nas duas faces, traspasse calculado 68 cm.
    let mut host = FakeHost::default();
    let l = criar_elemento(&mut host, laje_com_fck("L1", 15.0, 15.0, 0.15, 25.0)).expect("laje");
    armar(&mut host, l, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(conjuntos_e_barras(&host), (16, 808));
    assert_eq!(
        linhas_calculadas(&host),
        [linha_calculada("25", "Ø10 68 cm")]
    );

    // 15 × 4 × 0,20: Ø10 68 cm (10 conjuntos, 314 barras).
    let mut host = FakeHost::default();
    let l = criar_elemento(&mut host, laje_com_fck("L1", 15.0, 4.0, 0.20, 25.0)).expect("laje");
    armar(&mut host, l, &[]);
    assert_eq!(conjuntos_e_barras(&host), (10, 314));
    assert_eq!(
        linhas_calculadas(&host),
        [linha_calculada("25", "Ø10 68 cm")]
    );

    // 15 × 1 × 0,20: Ø10 68 cm (10 conjuntos, 234 barras).
    let mut host = FakeHost::default();
    let l = criar_elemento(&mut host, laje_com_fck("L1", 15.0, 1.0, 0.20, 25.0)).expect("laje");
    armar(&mut host, l, &[]);
    assert_eq!(conjuntos_e_barras(&host), (10, 234));
    assert_eq!(
        linhas_calculadas(&host),
        [linha_calculada("25", "Ø10 68 cm")]
    );

    // 15 × 4 × 0,40: Ø10 de 68 (Boa, face de baixo) a 97 cm (Má, face de cima).
    let mut host = FakeHost::default();
    let l = criar_elemento(&mut host, laje_com_fck("L1", 15.0, 4.0, 0.40, 25.0)).expect("laje");
    armar(&mut host, l, &[]);
    assert_eq!(
        linhas_calculadas(&host),
        [linha_calculada("25", "Ø10 68 a 97 cm")]
    );

    // 15 × 4 × 0,40 com Ø12,5 na direção 1 e Ø8 na 2: só o Ø12,5 tem emenda (85 a 122 cm); o Ø8 não aparece.
    let mut host = FakeHost::default();
    let l = criar_elemento(&mut host, laje_com_fck("L1", 15.0, 4.0, 0.40, 25.0)).expect("laje");
    armar(
        &mut host,
        l,
        &[
            ("inf_bitola1", opcao(4)),
            ("inf_bitola2", opcao(2)),
            ("sup_bitola1", opcao(4)),
            ("sup_bitola2", opcao(2)),
        ],
    );
    assert_eq!(
        linhas_calculadas(&host),
        [linha_calculada("25", "Ø12,5 85 a 122 cm")]
    );

    // 6 × 4 × 0,15: barras de 6 m não emendam, e não há linha do calculado.
    let mut host = FakeHost::default();
    let l = criar_elemento(&mut host, laje_com_fck("L1", 6.0, 4.0, 0.15, 25.0)).expect("laje");
    armar(&mut host, l, &[]);
    assert_eq!(conjuntos_e_barras(&host), (4, 138));
    assert!(linhas_calculadas(&host).is_empty());

    // 15 × 4 × 0,15 com fck 20 digitado (a peça tem 25): calcula com 20, sem aviso de fck.
    let mut host = FakeHost::default();
    let l = criar_elemento(&mut host, laje_com_fck("L1", 15.0, 4.0, 0.15, 25.0)).expect("laje");
    armar(&mut host, l, &[("fck", txt("20"))]);
    assert_eq!(
        linhas_calculadas(&host),
        [linha_calculada("20", "Ø10 79 cm")]
    );
    assert!(!da_gravacao(&host).iter().any(|m| m.contains("aviso")));
}

#[test]
fn laje_traspasse_digitado() {
    let _t = trava();
    // 15 × 4 × 0,40 fck 25: calculado 97 cm. Digitado abaixo dele dá aviso; igual ou zero, não.
    let curto = |cm: &str| {
        format!(
            "traspasse de {cm} cm; o calculado para a barra na tensão máxima é 97 cm (NBR 6118, 9.5.2.2)"
        )
    };
    let rodar = |valor: &str| {
        let mut host = FakeHost::default();
        let l = criar_elemento(&mut host, laje_com_fck("L1", 15.0, 4.0, 0.40, 25.0)).expect("laje");
        armar(&mut host, l, &[("traspasse", txt(valor))]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        host
    };
    let host = rodar("60");
    assert_eq!(textos_dos_avisos(&host, "na laje L1"), [curto("60")]);
    assert!(linhas_calculadas(&host).is_empty());
    let host = rodar("80");
    assert_eq!(textos_dos_avisos(&host, "na laje L1"), [curto("80")]);
    let host = rodar("97");
    assert!(textos_dos_avisos(&host, "na laje L1").is_empty());
    let host = rodar("0");
    assert_eq!(conjuntos_e_barras(&host), (4, 258));
    assert!(textos_dos_avisos(&host, "na laje L1").is_empty());
    assert!(linhas_calculadas(&host).is_empty());
}

#[test]
fn laje_de_40_mm_nao_emenda() {
    let _t = trava();
    // 15 × 4 × 0,50, cobrimento 5, Ø40 na direção 1 das duas faces: barra de 15 m ficou inteira, com ou sem digitado.
    let aviso = "barra de Ø40 mm com mais de 12 m ficou inteira";
    for valor in ["", "60", "0"] {
        let mut host = FakeHost::default();
        let l = criar_elemento(&mut host, laje_com_fck("L1", 15.0, 4.0, 0.50, 25.0)).expect("laje");
        armar(
            &mut host,
            l,
            &[
                ("cobrimento", txt("5")),
                ("inf_bitola1", opcao(10)),
                ("sup_bitola1", opcao(10)),
                ("traspasse", txt(valor)),
            ],
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(conjuntos_e_barras(&host), (4, 256), "valor {valor:?}");
        let avisos = textos_dos_avisos(&host, "na laje L1");
        assert_eq!(avisos.len(), 1, "valor {valor:?}: {avisos:?}");
        assert!(avisos[0].starts_with(aviso), "{avisos:?}");
    }
    // 6 × 4 × 0,50 com Ø40: barras de 6 m não passam de 12 m, então sem aviso.
    let mut host = FakeHost::default();
    let l = criar_elemento(&mut host, laje_com_fck("L1", 6.0, 4.0, 0.50, 25.0)).expect("laje");
    armar(
        &mut host,
        l,
        &[
            ("cobrimento", txt("5")),
            ("inf_bitola1", opcao(10)),
            ("sup_bitola1", opcao(10)),
        ],
    );
    assert!(textos_dos_avisos(&host, "na laje L1").is_empty());
}

/// Recusa da laje: a mensagem de erro (a última) e nada gravado.
fn recusa_da_laje(host: &FakeHost) -> String {
    assert!(
        ler_registro(host).map_or(true, |r| r.conjuntos.is_empty()),
        "nada gravado"
    );
    host.erros.last().cloned().unwrap_or_default()
}

#[test]
fn laje_calculado_que_nao_cabe() {
    let _t = trava();
    // Cobrimento 4 e espessura 0,50: a face de cima com Ø32 em 15 m não cabe com o traspasse calculado (310 cm, fck 25).
    let com_ponta = |pares: &[(&str, DialogValue)], largura: f64, prof: f64, fck: f64| {
        let mut host = FakeHost::default();
        let l =
            criar_elemento(&mut host, laje_com_fck("L1", largura, prof, 0.50, fck)).expect("laje");
        let mut todos = vec![("cobrimento", txt("4"))];
        todos.extend_from_slice(pares);
        armar(&mut host, l, &todos);
        host
    };
    for dobra in [0, 1] {
        let host = com_ponta(
            &[("sup_bitola1", opcao(9)), ("dobra", opcao(dobra))],
            15.0,
            4.0,
            25.0,
        );
        assert!(
            recusa_da_laje(&host).contains("Ø32 mm é 310 cm e não cabe"),
            "{:?}",
            host.erros
        );
    }
    let host = com_ponta(&[("sup_bitola1", opcao(9))], 15.0, 1.0, 30.0);
    assert!(
        recusa_da_laje(&host).contains("Ø32 mm é 305 cm e não cabe"),
        "{:?}",
        host.erros
    );
    let host = com_ponta(&[("sup_bitola1", opcao(8))], 15.0, 1.0, 20.0);
    assert!(
        recusa_da_laje(&host).contains("Ø25 mm é 313 cm e não cabe"),
        "{:?}",
        host.erros
    );
    let host = com_ponta(
        &[("aco", opcao(1)), ("sup_bitola1", opcao(3))],
        15.0,
        4.0,
        20.0,
    );
    assert!(
        recusa_da_laje(&host).contains("Ø10 mm é 304 cm e não cabe"),
        "{:?}",
        host.erros
    );
    // Traspasse digitado 1300: a recusa é do digitado, não do calculado.
    let host = com_ponta(
        &[("sup_bitola1", opcao(9)), ("traspasse", txt("1300"))],
        15.0,
        4.0,
        25.0,
    );
    assert_eq!(
        recusa_da_laje(&host),
        "TRS_ARMAR: armadura de área: traspasse grande demais para barras de 12 m"
    );
    // Ø32 com fck 30 cabe: o Ø32 sai com 275 cm e o Ø10 com 61 cm (10 conjuntos, 310 barras).
    let host = com_ponta(&[("sup_bitola1", opcao(9))], 15.0, 4.0, 30.0);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(conjuntos_e_barras(&host), (10, 310));
    assert_eq!(
        linhas_calculadas(&host),
        [linha_calculada("30", "Ø10 61 cm; Ø32 275 cm")]
    );
    // Barras de 6 m não emendam: Ø32 cabe e a laje é armada.
    let host = com_ponta(&[("sup_bitola1", opcao(9))], 6.0, 4.0, 25.0);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(conjuntos_e_barras(&host), (4, 137));
}

#[test]
fn laje_fck_da_peca() {
    let _t = trava();
    let aviso_do_fck = |digitado: &str, peca: &str| {
        format!(
            "TRS_ARMAR: aviso: o fck digitado ({digitado} MPa) é maior que o da peça L1 ({peca} MPa); confira"
        )
    };
    let rodar = |largura: f64,
                 comprimento: f64,
                 espessura: f64,
                 fck_peca: f64,
                 pares: &[(&str, DialogValue)]| {
        let mut host = FakeHost::default();
        let l = criar_elemento(
            &mut host,
            laje_com_fck("L1", largura, comprimento, espessura, fck_peca),
        )
        .expect("laje");
        armar(&mut host, l, pares);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        host
    };
    // 6 × 4 com o fck digitado 30 e a peça com 25: aviso do fck, sem a frase final (não há traspasse).
    let host = rodar(6.0, 4.0, 0.15, 25.0, &[("fck", txt("30"))]);
    assert_eq!(
        da_gravacao(&host)
            .iter()
            .filter(|m| m.starts_with("TRS_ARMAR: aviso"))
            .cloned()
            .collect::<Vec<_>>(),
        [aviso_do_fck("30", "25")]
    );
    assert!(!da_gravacao(&host).iter().any(|m| m == FRASE));
    // Peça com 27,126 e os padrões: a janela mostra 27,13, que não passa da peça.
    let host = rodar(6.0, 4.0, 0.15, 27.126, &[]);
    assert!(!da_gravacao(&host).iter().any(|m| m.contains("aviso")));
    // Peça com 12: a janela mostra 15 (o mínimo), e 15 passa de 12.
    let host = rodar(6.0, 4.0, 0.15, 12.0, &[]);
    assert_eq!(
        da_gravacao(&host)
            .iter()
            .filter(|m| m.starts_with("TRS_ARMAR: aviso"))
            .cloned()
            .collect::<Vec<_>>(),
        [aviso_do_fck("15", "12")]
    );
    // Peça com 95: a janela mostra 90, que não passa de 95.
    let host = rodar(6.0, 4.0, 0.15, 95.0, &[]);
    assert!(!da_gravacao(&host).iter().any(|m| m.contains("aviso")));
    // 15 × 4 × 0,15, peça 25, fck 30 e traspasse 60: aviso do fck, depois o traspasse, depois a frase.
    let host = rodar(
        15.0,
        4.0,
        0.15,
        25.0,
        &[("fck", txt("30")), ("traspasse", txt("60"))],
    );
    let saida = da_gravacao(&host);
    assert_eq!(saida.last().map(String::as_str), Some(FRASE), "{saida:?}");
    assert_eq!(
        saida[saida.len() - 3..],
        [
            aviso_do_fck("30", "25"),
            "TRS_ARMAR: aviso na laje L1: traspasse de 60 cm; o calculado para a barra na tensão máxima é 61 cm (NBR 6118, 9.5.2.2)".to_owned(),
            FRASE.to_owned(),
        ]
    );
}

#[test]
fn janela_da_laje_fck_e_traspasse() {
    let _t = trava();
    let mut host = FakeHost::default();
    let l1 = criar_elemento(&mut host, laje_com_fck("L1", 15.0, 4.0, 0.20, 20.0)).expect("L1");
    let l2 = criar_elemento(&mut host, laje_com_fck("L2", 15.0, 4.0, 0.20, 35.0)).expect("L2");
    // Janela nova: o fck é o da peça, e o traspasse vazio.
    let campos = |host: &mut FakeHost, h: Handle| {
        (
            padrao_na_janela(host, h, "fck"),
            padrao_na_janela(host, h, "traspasse"),
        )
    };
    assert_eq!(
        campos(&mut host, l1),
        (Some("20".to_owned()), Some(String::new()))
    );
    assert_eq!(
        campos(&mut host, l2),
        (Some("35".to_owned()), Some(String::new()))
    );
    // Armar L1 com 60 e fck 28: a janela seguinte mostra o fck da peça (20), e o traspasse guardado (60).
    armar(
        &mut host,
        l1,
        &[("fck", txt("28")), ("traspasse", txt("60"))],
    );
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(
        campos(&mut host, l1),
        (Some("20".to_owned()), Some("60".to_owned()))
    );
    // Tirar o fck da linha guardada: a janela segue com o fck da peça.
    for entradas in host
        .xrecords
        .get_mut(NOME_PECAS)
        .expect("linhas")
        .iter_mut()
    {
        if let ocs_plugin_api::host::XRecordValue::String(linha) = &mut entradas.value {
            *linha = linha.replace("fck=t:28;", "");
        }
    }
    assert_eq!(
        campos(&mut host, l1),
        (Some("20".to_owned()), Some("60".to_owned()))
    );
    // Armar com 0 e L2 também: as duas janelas mostram 0; depois com vazio, as duas mostram vazio.
    armar(&mut host, l1, &[("traspasse", txt("0"))]);
    armar(&mut host, l2, &[("traspasse", txt("0"))]);
    assert_eq!(campos(&mut host, l1).1, Some("0".to_owned()));
    assert_eq!(campos(&mut host, l2).1, Some("0".to_owned()));
    armar(&mut host, l1, &[("traspasse", txt(""))]);
    armar(&mut host, l2, &[("traspasse", txt(""))]);
    assert_eq!(campos(&mut host, l1).1, Some(String::new()));
    assert_eq!(campos(&mut host, l2).1, Some(String::new()));
    // Sem a chave fck na linha guardada, rearmar L1 com 60 dá o aviso com 79 (o fck da peça, 20).
    armar(&mut host, l1, &[("traspasse", txt("60"))]);
    host.infos.clear();
    for entradas in host
        .xrecords
        .get_mut(NOME_PECAS)
        .expect("linhas")
        .iter_mut()
    {
        if let ocs_plugin_api::host::XRecordValue::String(linha) = &mut entradas.value {
            *linha = linha.replace("fck=t:20;", "");
        }
    }
    armar(&mut host, l1, &[("traspasse", txt("60"))]);
    assert_eq!(
        textos_dos_avisos(&host, "na laje L1"),
        [
            "traspasse de 60 cm; o calculado para a barra na tensão máxima é 79 cm (NBR 6118, 9.5.2.2)"
        ]
    );
}

#[test]
fn muro_traspasse_calculado() {
    let _t = trava();
    // M1 de 15 m com fck 25: Ø10 68 a 97 cm nos 20 conjuntos.
    let mut host = FakeHost::default();
    let m = criar_elemento(
        &mut host,
        com_fck(muro_m1("M1", [0.0, 0.0, 0.0], [15.0, 0.0, 0.0]), 25.0),
    )
    .expect("muro");
    armar(&mut host, m, &[]);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(conjuntos_e_barras(&host), (20, 512));
    assert_eq!(
        linhas_calculadas(&host),
        [linha_calculada("25", "Ø10 68 a 97 cm")]
    );
    // Com a altura do muro de 0,33 e 0,35 m: menos barras horizontais, e a linha muda (68 a 97 e 68 a 108).
    for (altura, linha, barras) in [
        (0.33, "Ø10 68 a 97 cm", 460),
        (0.35, "Ø10 68 a 108 cm", 460),
    ] {
        let mut host = FakeHost::default();
        let mut elemento = com_fck(muro_m1("M1", [0.0, 0.0, 0.0], [15.0, 0.0, 0.0]), 25.0);
        if let ElementoBim::MuroArrimo { altura: a, .. } = &mut elemento {
            *a = altura;
        }
        let m = criar_elemento(&mut host, elemento).expect("muro");
        armar(&mut host, m, &[]);
        assert_eq!(conjuntos_e_barras(&host).1, barras, "altura {altura}");
        assert_eq!(
            linhas_calculadas(&host),
            [linha_calculada("25", linha)],
            "altura {altura}"
        );
    }
    // Digitado 60 no mesmo muro: aviso, sem a linha do calculado.
    let mut host = FakeHost::default();
    let m = criar_elemento(
        &mut host,
        com_fck(muro_m1("M1", [0.0, 0.0, 0.0], [15.0, 0.0, 0.0]), 25.0),
    )
    .expect("muro");
    armar(&mut host, m, &[("traspasse", txt("60"))]);
    assert_eq!(
        textos_dos_avisos(&host, "no muro M1"),
        [
            "traspasse de 60 cm; o calculado para a barra na tensão máxima é 97 cm (NBR 6118, 9.5.2.2)"
        ]
    );
    // M1 de 10 m: não emenda, então só a linha final.
    let mut host = FakeHost::default();
    let m = criar_elemento(
        &mut host,
        com_fck(muro_m1("M1", [0.0, 0.0, 0.0], [10.0, 0.0, 0.0]), 25.0),
    )
    .expect("muro");
    armar(&mut host, m, &[]);
    assert!(linhas_calculadas(&host).is_empty());
}

#[test]
fn fck_fora_da_faixa_vence_o_traspasse_negativo_no_muro() {
    // Antes de tudo: o fck (91) é conferido; o traspasse negativo só depois. Com o fck fora, a mensagem é a do fck.
    let _t = trava();
    let mut host = FakeHost::default();
    let m = criar_elemento(
        &mut host,
        com_fck(muro_m1("M1", [0.0, 0.0, 0.0], [15.0, 0.0, 0.0]), 25.0),
    )
    .expect("muro");
    armar(
        &mut host,
        m,
        &[("fck", txt("91")), ("traspasse", txt("-1"))],
    );
    assert!(
        host.erros
            .iter()
            .any(|e| e.contains("o valor tem de estar entre 15 e 90")),
        "{:?}",
        host.erros
    );
    assert!(
        !host.erros.iter().any(|e| e.contains("negativo")),
        "{:?}",
        host.erros
    );
}

#[test]
fn nova_peca_nao_herda_o_traspasse_da_laje_armada() {
    // L1 armada com 60: a janela de L2 (peça nova) mostra o fck dela e o traspasse vazio.
    let _t = trava();
    let mut host = FakeHost::default();
    let l1 = criar_elemento(&mut host, laje_com_fck("L1", 15.0, 4.0, 0.20, 20.0)).expect("L1");
    let l2 = criar_elemento(&mut host, laje_com_fck("L2", 15.0, 4.0, 0.20, 35.0)).expect("L2");
    armar(
        &mut host,
        l1,
        &[("fck", txt("28")), ("traspasse", txt("60"))],
    );
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    assert_eq!(
        padrao_na_janela(&mut host, l2, "fck").as_deref(),
        Some("35")
    );
    assert_eq!(
        padrao_na_janela(&mut host, l2, "traspasse").as_deref(),
        Some("")
    );
}

#[test]
fn so_laje_muro_e_parede_tem_traspasse_na_janela() {
    use crate::armar_dwg::TipoArmacao;
    assert!(armar_peca::tem_traspasse(TipoArmacao::Laje));
    assert!(armar_peca::tem_traspasse(TipoArmacao::Muro));
    assert!(armar_peca::tem_traspasse(TipoArmacao::Parede));
    assert!(!armar_peca::tem_traspasse(TipoArmacao::Pilar));
    assert!(!armar_peca::tem_traspasse(TipoArmacao::Viga));
    assert!(!armar_peca::tem_traspasse(TipoArmacao::Sapata));
}

#[test]
fn medida_no_limite_dos_30_cm_nas_pecas() {
    let _t = trava();
    // Laje, cobrimento 3: com 33 cm o topo das barras fica a 30 cm do fundo (boa); com 34, a 31 (má).
    for (e, texto) in [(0.33, "Ø10 68 cm"), (0.34, "Ø10 68 a 97 cm")] {
        let mut host = FakeHost::default();
        let l = criar_elemento(&mut host, laje_com_fck("L1", 15.0, 4.0, e, 25.0)).expect("laje");
        armar(&mut host, l, &[]);
        assert_eq!(
            linhas_calculadas(&host),
            [linha_calculada("25", texto)],
            "laje {e}"
        );
    }
    // Sapata do muro, cobrimento 4, com a parede de 33 cm (boa): 34 cm é boa, 35 é má.
    for (e, texto) in [(0.34, "Ø10 68 a 76 cm"), (0.35, "Ø10 68 a 97 cm")] {
        let mut host = FakeHost::default();
        let mut m = com_fck(muro_m1("M1", [0.0; 3], [15.0, 0.0, 0.0]), 25.0);
        if let ElementoBim::MuroArrimo {
            altura,
            espessura_sapata,
            ..
        } = &mut m
        {
            (*altura, *espessura_sapata) = (0.33, e);
        }
        let m = criar_elemento(&mut host, m).expect("muro");
        armar(&mut host, m, &[]);
        assert_eq!(
            linhas_calculadas(&host),
            [linha_calculada("25", texto)],
            "sapata {e}"
        );
    }
}

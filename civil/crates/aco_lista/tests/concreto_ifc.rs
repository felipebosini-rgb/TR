//! Leitor do concreto do IFC (Parte C1b): dourado do sintético, cortes do sintético e o IFC real
//! (SFQ) só pela variável `TR_GABARITO_SFQ_IFC`.
//!
//! `tests/dados/concreto_sintetico.ifc` e `tests/dados/concreto_ifc_dourado.txt` são cópias sem edição
//! de `armadura-corte/concreto/prototipo/`. O SFQ é o IFC do cliente: nunca é copiado para o repositório.
//!
//! Arquivo de teste de integração: `expect` e índice aqui são asserções (ver `eixos_ifc.rs`).
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::path::Path;
use std::time::Instant;

use aco_lista::concreto::{ContornoConcreto, SolidoConcreto, cortar_concreto};
use aco_lista::corte::PlanoDeCorte;
use aco_lista::{LeituraConcreto, ler_ifc_concreto};
use civil_base::tol;

/// Tolerância das coordenadas do dourado, em metros (1 nm), como nos testes de eixo do IFC.
const TOL_COORDENADA: f64 = tol::ANGULO;
/// Tolerância dos números de corte, em metros (1e-5 m, do briefing).
const TOL_CORTE: f64 = 1e-5;
/// Profundidade do corte horizontal do sintético (briefing: `horizontal(4.5, 0.5, None)`).
const PROFUNDIDADE_PLANTA: f64 = 0.5;
/// Profundidade dos cortes verticais e do SFQ. O briefing não informa; ver o relatório.
const PROFUNDIDADE_VERTICAL: f64 = 0.5;

const SINTETICO: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/dados/concreto_sintetico.ifc"
);
const DOURADO: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/dados/concreto_ifc_dourado.txt"
);

/// Peça do dourado: id, tipo, nome e os sólidos e aberturas (faces, laços e pontos, em metros).
#[derive(Debug, Default)]
struct PecaEsperada {
    id: String,
    tipo: String,
    nome: String,
    solidos: Vec<SolidoConcreto>,
    aberturas: Vec<SolidoConcreto>,
}

/// Lê o dourado: `PECA #id TIPO nome…`, `SOLIDO` ou `ABERTURA`, `FACE laço|laço…` (laço =
/// `x,y,z;…`), e no fim `AVISO texto`. Linhas que começam com `#` são comentário.
fn ler_dourado(texto: &str) -> (Vec<PecaEsperada>, Vec<String>) {
    let mut pecas: Vec<PecaEsperada> = Vec::new();
    let mut avisos: Vec<String> = Vec::new();
    let mut em_abertura = false;
    for linha in texto.lines() {
        if linha.starts_with('#') || linha.is_empty() {
            continue;
        }
        if let Some(resto) = linha.strip_prefix("PECA ") {
            let mut partes = resto.splitn(3, ' ');
            pecas.push(PecaEsperada {
                id: partes.next().unwrap_or("").to_owned(),
                tipo: partes.next().unwrap_or("").to_owned(),
                nome: partes.next().unwrap_or("").to_owned(),
                ..PecaEsperada::default()
            });
            em_abertura = false;
        } else if linha == "SOLIDO" {
            let peca = pecas.last_mut().expect("SOLIDO sem peça");
            peca.solidos.push(Vec::new());
            em_abertura = false;
        } else if linha == "ABERTURA" {
            let peca = pecas.last_mut().expect("ABERTURA sem peça");
            peca.aberturas.push(Vec::new());
            em_abertura = true;
        } else if let Some(resto) = linha.strip_prefix("FACE ") {
            let face: Vec<Vec<[f64; 3]>> = resto.split('|').map(laco_do_texto).collect();
            let peca = pecas.last_mut().expect("FACE sem peça");
            let bloco = if em_abertura {
                peca.aberturas.last_mut()
            } else {
                peca.solidos.last_mut()
            };
            bloco.expect("FACE sem sólido").push(face);
        } else if let Some(resto) = linha.strip_prefix("AVISO ") {
            avisos.push(resto.to_owned());
        } else {
            panic!("linha do dourado não reconhecida: {linha}");
        }
    }
    (pecas, avisos)
}

/// Um laço `x,y,z;x,y,z;…` em metros.
fn laco_do_texto(texto: &str) -> Vec<[f64; 3]> {
    texto
        .split(';')
        .map(|ponto| {
            let c: Vec<f64> = ponto
                .split(',')
                .map(|n| n.trim().parse::<f64>().expect("coordenada do dourado"))
                .collect();
            [c[0], c[1], c[2]]
        })
        .collect()
}

fn texto_sintetico() -> String {
    std::fs::read_to_string(SINTETICO).expect("IFC sintético")
}

fn leitura_sintetica() -> LeituraConcreto {
    ler_ifc_concreto(&texto_sintetico()).expect("leitura do sintético")
}

/// Forma do sólido: laços por face e pontos por laço (sem as coordenadas).
fn forma(solidos: &[SolidoConcreto]) -> Vec<Vec<Vec<usize>>> {
    solidos
        .iter()
        .map(|s| s.iter().map(|f| f.iter().map(Vec::len).collect()).collect())
        .collect()
}

fn total_faces(solidos: &[SolidoConcreto]) -> usize {
    solidos.iter().map(Vec::len).sum()
}

fn total_lacos(solidos: &[SolidoConcreto]) -> usize {
    solidos.iter().flatten().map(Vec::len).sum()
}

fn total_pontos(solidos: &[SolidoConcreto]) -> usize {
    solidos.iter().flatten().flatten().map(Vec::len).sum()
}

fn perto3(a: [f64; 3], b: [f64; 3], tol: f64) -> bool {
    a.iter().zip(b.iter()).all(|(x, y)| (x - y).abs() <= tol)
}

#[test]
fn sintetico_totais_do_dourado() {
    let lida = leitura_sintetica();
    let (pecas_esperadas, _) = ler_dourado(&std::fs::read_to_string(DOURADO).expect("dourado"));
    assert_eq!(lida.pecas.len(), 6, "peças");
    let solidos: usize = lida.pecas.iter().map(|p| p.solidos.len()).sum();
    let aberturas: usize = lida.pecas.iter().map(|p| p.aberturas.len()).sum();
    let faces: usize = lida
        .pecas
        .iter()
        .map(|p| total_faces(&p.solidos) + total_faces(&p.aberturas))
        .sum();
    assert_eq!(solidos, 7, "sólidos");
    assert_eq!(aberturas, 1, "aberturas");
    assert_eq!(faces, 118, "linhas FACE");
    assert_eq!(lida.avisos.len(), 3, "avisos");
    assert_eq!(pecas_esperadas.len(), 6);
}

#[test]
fn sintetico_cada_peca_na_ordem_do_dourado() {
    let lida = leitura_sintetica();
    let (esperadas, _) = ler_dourado(&std::fs::read_to_string(DOURADO).expect("dourado"));
    assert_eq!(lida.pecas.len(), esperadas.len());
    for (p, e) in lida.pecas.iter().zip(esperadas.iter()) {
        assert_eq!(p.id, e.id);
        assert_eq!(p.tipo, e.tipo);
        assert_eq!(p.nome, e.nome);
        assert_eq!(p.solidos.len(), e.solidos.len(), "{} sólidos", e.id);
        assert_eq!(p.aberturas.len(), e.aberturas.len(), "{} aberturas", e.id);
        assert_eq!(forma(&p.solidos), forma(&e.solidos), "{} sólidos", e.id);
        assert_eq!(
            forma(&p.aberturas),
            forma(&e.aberturas),
            "{} aberturas",
            e.id
        );
        assert_eq!(total_faces(&p.solidos), total_faces(&e.solidos));
        assert_eq!(total_lacos(&p.solidos), total_lacos(&e.solidos));
        assert_eq!(total_pontos(&p.solidos), total_pontos(&e.solidos));
    }
}

#[test]
fn sintetico_coordenadas_do_dourado() {
    let lida = leitura_sintetica();
    let (esperadas, _) = ler_dourado(&std::fs::read_to_string(DOURADO).expect("dourado"));
    for (p, e) in lida.pecas.iter().zip(esperadas.iter()) {
        for (ls, es) in p.solidos.iter().zip(e.solidos.iter()) {
            conferir_solido(ls, es, &e.id);
        }
        for (ls, es) in p.aberturas.iter().zip(e.aberturas.iter()) {
            conferir_solido(ls, es, &e.id);
        }
    }
}

fn conferir_solido(lido: &SolidoConcreto, esperado: &SolidoConcreto, id: &str) {
    for (fl, fe) in lido.iter().zip(esperado.iter()) {
        for (ll, le) in fl.iter().zip(fe.iter()) {
            for (pl, pe) in ll.iter().zip(le.iter()) {
                assert!(perto3(*pl, *pe, TOL_COORDENADA), "{id}: {pl:?} != {pe:?}");
            }
        }
    }
}

#[test]
fn sintetico_avisos_do_dourado_na_ordem() {
    let lida = leitura_sintetica();
    let (_, avisos) = ler_dourado(&std::fs::read_to_string(DOURADO).expect("dourado"));
    assert_eq!(lida.avisos, avisos);
}

/// Medidas de um corte: contagens e somas, como o briefing define.
#[derive(Debug, PartialEq)]
struct Medidas {
    pecas: usize,
    polilinhas: usize,
    fechadas: usize,
    vertices: usize,
    comprimento: f64,
    area: f64,
    pontas_soltas: usize,
}

fn medir(contornos: &[ContornoConcreto]) -> Medidas {
    let mut m = Medidas {
        pecas: contornos.len(),
        polilinhas: 0,
        fechadas: 0,
        vertices: 0,
        comprimento: 0.0,
        area: 0.0,
        pontas_soltas: contornos.iter().map(|c| c.pontas_soltas).sum(),
    };
    for c in contornos {
        for pl in &c.polilinhas {
            m.polilinhas += 1;
            m.vertices += pl.pontos.len();
            let n = pl.pontos.len();
            let lados = if pl.fechada { n } else { n.saturating_sub(1) };
            for i in 0..lados {
                let a = pl.pontos[i];
                let b = pl.pontos[(i + 1) % n];
                m.comprimento += ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
            }
            if pl.fechada {
                m.fechadas += 1;
                let mut dupla = 0.0;
                for i in 0..n {
                    let a = pl.pontos[i];
                    let b = pl.pontos[(i + 1) % n];
                    dupla += a[0] * b[1] - b[0] * a[1];
                }
                m.area += dupla.abs() / 2.0;
            }
        }
    }
    m
}

fn conferir(
    m: &Medidas,
    pecas: usize,
    pl: usize,
    fech: usize,
    vert: usize,
    comp: f64,
    area: Option<f64>,
) {
    assert_eq!(m.pecas, pecas, "peças");
    assert_eq!(m.polilinhas, pl, "polilinhas");
    assert_eq!(m.fechadas, fech, "fechadas");
    assert_eq!(m.vertices, vert, "vértices");
    assert!(
        (m.comprimento - comp).abs() <= TOL_CORTE,
        "comprimento {} != {comp}",
        m.comprimento
    );
    if let Some(area) = area {
        assert!(
            (m.area - area).abs() <= TOL_CORTE,
            "área {} != {area}",
            m.area
        );
    }
}

#[test]
fn sintetico_cortado_em_planta_z_4_5() {
    let lida = leitura_sintetica();
    let plano = PlanoDeCorte::horizontal(4.5, PROFUNDIDADE_PLANTA, None).expect("plano");
    let contornos = cortar_concreto(&lida.pecas, &plano);
    let m = medir(&contornos);
    conferir(&m, 4, 5, 5, 80, 16.770164, None);
}

#[test]
fn sintetico_cortado_na_vertical_sem_cotas() {
    let lida = leitura_sintetica();
    let plano = PlanoDeCorte::vertical([9.0, 20.0], [14.0, 23.0], PROFUNDIDADE_VERTICAL, None)
        .expect("plano");
    let contornos = cortar_concreto(&lida.pecas, &plano);
    let m = medir(&contornos);
    conferir(&m, 1, 1, 0, 4, 10.129608, None);
    assert_eq!(contornos[0].polilinhas[0].pontos.len(), 4);
    assert!(!contornos[0].polilinhas[0].fechada);
}

/// IFC real do SFQ: só se a variável apontar para ele. Lê uma vez e mede o tempo.
fn sfq() -> Option<(LeituraConcreto, String)> {
    let caminho = std::env::var("TR_GABARITO_SFQ_IFC").ok()?;
    if !Path::new(&caminho).exists() {
        return None;
    }
    let texto = std::fs::read_to_string(&caminho).expect("SFQ legível");
    let inicio = Instant::now();
    let lida = ler_ifc_concreto(&texto).expect("leitura do SFQ");
    let tempo = format!("{:.3} s", inicio.elapsed().as_secs_f64());
    Some((lida, tempo))
}

#[test]
fn sfq_leitura_totais_e_tempo() {
    let Some((lida, tempo)) = sfq() else {
        println!("SFQ: TR_GABARITO_SFQ_IFC não definida; teste pulado.");
        return;
    };
    println!("SFQ: leitura de concreto em {tempo}");
    assert_eq!(lida.pecas.len(), 57, "peças");
    let solidos: usize = lida.pecas.iter().map(|p| p.solidos.len()).sum();
    let aberturas: usize = lida.pecas.iter().map(|p| p.aberturas.len()).sum();
    let faces: usize = lida.pecas.iter().map(|p| total_faces(&p.solidos)).sum();
    assert_eq!(solidos, 130, "sólidos");
    assert_eq!(aberturas, 2, "aberturas");
    assert_eq!(faces, 981, "faces de sólido");
    assert!(lida.avisos.is_empty(), "avisos: {:?}", lida.avisos);
    let plano = PlanoDeCorte::horizontal(3.0, PROFUNDIDADE_PLANTA, None).expect("plano");
    let soltas: usize = medir(&cortar_concreto(&lida.pecas, &plano)).pontas_soltas;
    assert_eq!(soltas, 0, "pontas soltas no corte em z = 3");
}

#[test]
fn sfq_planta_z_3() {
    let Some((lida, _)) = sfq() else {
        println!("SFQ: TR_GABARITO_SFQ_IFC não definida; teste pulado.");
        return;
    };
    let plano = PlanoDeCorte::horizontal(3.0, PROFUNDIDADE_PLANTA, None).expect("plano");
    let m = medir(&cortar_concreto(&lida.pecas, &plano));
    println!("SFQ planta z = 3: {m:?}");
    conferir(&m, 15, 15, 15, 68, 175.6, Some(62.88));
}

#[test]
fn sfq_planta_z_0_5() {
    let Some((lida, _)) = sfq() else {
        println!("SFQ: TR_GABARITO_SFQ_IFC não definida; teste pulado.");
        return;
    };
    let plano = PlanoDeCorte::horizontal(0.5, PROFUNDIDADE_PLANTA, None).expect("plano");
    let m = medir(&cortar_concreto(&lida.pecas, &plano));
    println!("SFQ planta z = 0,5: {m:?}");
    conferir(&m, 3, 7, 7, 30, 188.8, Some(128.7));
}

#[test]
fn sfq_vertical_menos_9_a_21_em_y_5() {
    let Some((lida, _)) = sfq() else {
        println!("SFQ: TR_GABARITO_SFQ_IFC não definida; teste pulado.");
        return;
    };
    let plano = PlanoDeCorte::vertical([-9.0, 5.0], [21.0, 5.0], PROFUNDIDADE_VERTICAL, None)
        .expect("plano");
    let m = medir(&cortar_concreto(&lida.pecas, &plano));
    println!("SFQ vertical (-9;5)-(21;5): {m:?}");
    conferir(&m, 19, 19, 17, 78, 341.432096, Some(240.65068));
}

#[test]
fn sfq_vertical_5_menos_8_a_5_7() {
    let Some((lida, _)) = sfq() else {
        println!("SFQ: TR_GABARITO_SFQ_IFC não definida; teste pulado.");
        return;
    };
    let plano = PlanoDeCorte::vertical([5.0, -8.0], [5.0, 7.0], PROFUNDIDADE_VERTICAL, None)
        .expect("plano");
    let m = medir(&cortar_concreto(&lida.pecas, &plano));
    println!("SFQ vertical (5;-8)-(5;7): {m:?}");
    conferir(&m, 13, 18, 18, 75, 111.884097, Some(21.536835));
}

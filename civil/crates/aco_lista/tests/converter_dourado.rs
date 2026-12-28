//! Arquivo dourado da conversão de posições do Revit (Parte C1): a saída do protótipo do diretor.
//!
//! `tests/dados/casos_converter.txt` é cópia sem edição de `prototipo/casos_converter.txt`, gerado por
//! `prototipo/dourado.py`. Cada `CASO nome|bitola_mm|aço … FIM` traz as barras de cada conjunto (`C` e
//! `B`), e o esperado: uma linha `E` por trecho, na ordem do protótipo, ou `NAO motivo`.
//!
//! Faixas do briefing: grupo, uso e nº de barras exatos; cotas a 0,011 cm; desvios a 0,011°; passo a
//! 0,002 cm; cada barra refeita pelo modelo a até 0,1 cm do Revit, um para um, na ordem ou invertida.
//! A origem e os eixos de cada trecho são conferidos a 1 mm (tolerância deste teste).
//!
//! Arquivo de teste de integração: `expect` e índice aqui são asserções.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::f64::consts::PI;
use std::str::FromStr;

use aco_catalogo::formato::UsoDobra;
use aco_catalogo::{Aco, Bitola};
use aco_lista::PosicaoLista;
use aco_lista::conjunto::{ConjuntoModelado, NovoConjunto};
use aco_lista::converter::{ConjuntoConvertido, NaoConverte, converter_posicao};

const DOURADO: &str = include_str!("dados/casos_converter.txt");
/// Nº de casos do arquivo dourado (afirmado: um analisador que lê zero casos não passa).
const CASOS_ESPERADOS: usize = 156;
/// Casos que o protótipo recusa (linha `NAO`).
const CASOS_NAO_ESPERADOS: usize = 6;
/// Passo do arco do modelo, 10°, como `PASSO_ARCO_RAD` (o do protótipo).
const PASSO_ARCO: f64 = PI / 18.0;
const TOL_COTA_CM: f64 = 0.011;
const TOL_DESVIO_GRAU: f64 = 0.011;
const TOL_PASSO_CM: f64 = 0.002;
const TOL_BARRA_M: f64 = 0.001;
const TOL_ORIGEM_M: f64 = 0.001;

/// Trecho esperado: uma linha `E` do arquivo.
#[derive(Debug)]
struct Trecho {
    grupo: usize,
    uso: UsoDobra,
    cotas: Vec<f64>,
    desvios_graus: Vec<f64>,
    n: u32,
    passo: f64,
    origem_m: [f64; 3],
    eixo_x: [f64; 3],
    eixo_y: [f64; 3],
}

/// Caso do arquivo: conjuntos (cada um com suas barras em m) e o esperado.
#[derive(Debug)]
struct Caso {
    nome: String,
    bitola_mm: f64,
    conjuntos: Vec<Vec<Vec<[f64; 3]>>>,
    esperado: Result<Vec<Trecho>, String>,
}

fn numero<T: FromStr>(texto: &str) -> T
where
    T::Err: std::fmt::Debug,
{
    texto
        .trim()
        .parse::<T>()
        .expect("número do arquivo dourado")
}

fn lista<T: FromStr>(texto: &str) -> Vec<T>
where
    T::Err: std::fmt::Debug,
{
    if texto.trim().is_empty() {
        return Vec::new();
    }
    texto.split(',').map(numero::<T>).collect()
}

fn vetor3(texto: &str) -> [f64; 3] {
    let v: Vec<f64> = lista(texto);
    [v[0], v[1], v[2]]
}

fn ler_casos() -> Vec<Caso> {
    let mut casos = Vec::new();
    let mut atual: Option<Caso> = None;
    for linha in DOURADO.lines() {
        if let Some(resto) = linha.strip_prefix("CASO ") {
            let partes: Vec<&str> = resto.split('|').collect();
            atual = Some(Caso {
                nome: partes[0].to_owned(),
                bitola_mm: numero(partes[1]),
                conjuntos: Vec::new(),
                esperado: Ok(Vec::new()),
            });
        } else if linha == "C" {
            if let Some(c) = atual.as_mut() {
                c.conjuntos.push(Vec::new());
            }
        } else if let Some(resto) = linha.strip_prefix("B ") {
            let barra: Vec<[f64; 3]> = resto
                .split(';')
                .map(|p| {
                    let v: Vec<f64> = lista(p);
                    [v[0], v[1], v[2]]
                })
                .collect();
            if let Some(c) = atual.as_mut().and_then(|c| c.conjuntos.last_mut()) {
                c.push(barra);
            }
        } else if let Some(resto) = linha.strip_prefix("E ") {
            let c = atual.as_mut().expect("E antes de CASO");
            let campos: Vec<&str> = resto.split('|').collect();
            assert_eq!(campos.len(), 10, "linha E com 10 campos: {linha}");
            let uso = match campos[1] {
                "B" => UsoDobra::Barra,
                "E" => UsoDobra::Estribo,
                outro => panic!("uso desconhecido {outro}"),
            };
            let trecho = Trecho {
                grupo: numero(campos[0]),
                uso,
                cotas: lista(campos[2]),
                desvios_graus: lista(campos[3]),
                n: numero(campos[4]),
                passo: numero(campos[5]),
                origem_m: vetor3(campos[6]),
                eixo_x: vetor3(campos[7]),
                eixo_y: vetor3(campos[8]),
            };
            if let Ok(trechos) = c.esperado.as_mut() {
                trechos.push(trecho);
            }
        } else if let Some(motivo) = linha.strip_prefix("NAO ") {
            if let Some(c) = atual.as_mut() {
                c.esperado = Err(motivo.to_owned());
            }
        } else if linha == "FIM" && atual.is_some() {
            casos.extend(atual.take());
        }
    }
    casos
}

fn posicao_do_caso(caso: &Caso) -> PosicaoLista {
    let eixos: Vec<Vec<[f64; 3]>> = caso.conjuntos.iter().flatten().cloned().collect();
    let conjuntos: Vec<u32> = caso
        .conjuntos
        .iter()
        .map(|c| u32::try_from(c.len()).expect("nº de barras"))
        .collect();
    PosicaoLista {
        pos: 1,
        aco: Aco::CA50,
        bitola: Bitola::de_mm(caso.bitola_mm).expect("bitola do caso"),
        quantidade: u32::try_from(eixos.len()).expect("quantidade"),
        c_unt_cm: 1,
        formato: String::new(),
        parametros_cm: Vec::new(),
        avulsa: false,
        ajustada: false,
        quant_modelo: None,
        c_unt_modelo_cm: None,
        bitola_modelo: None,
        eixos,
        conjuntos,
    }
}

/// Motivo do arquivo ligado à variante de `NaoConverte` que o protótipo deveria dar.
fn confere_motivo(motivo: &str, obtido: &NaoConverte) {
    let ok = match motivo {
        "barra fora de um plano" => matches!(obtido, NaoConverte::NaoPlana),
        "barras diferentes no conjunto" => matches!(obtido, NaoConverte::BarrasDiferentes),
        "barras no mesmo lugar" => matches!(obtido, NaoConverte::MesmoLugar),
        "desenho do arco diferente" => matches!(obtido, NaoConverte::ArcoDiferente),
        "curva" => matches!(obtido, NaoConverte::Curva),
        outro if outro.starts_with("desvio de ") => matches!(obtido, NaoConverte::Desvio(_)),
        outro => panic!("motivo do arquivo sem equivalente: {outro}"),
    };
    assert!(ok, "motivo {motivo:?} e obtido {obtido:?} não batem");
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// Maior distância ponto a ponto entre duas barras, ou infinito se não têm o mesmo nº de pontos.
fn dist_barras(a: &[[f64; 3]], b: &[[f64; 3]]) -> f64 {
    if a.len() != b.len() {
        return f64::INFINITY;
    }
    a.iter()
        .zip(b)
        .map(|(p, q)| dist(*p, *q))
        .fold(0.0, f64::max)
}

/// Barras refeitas de um conjunto do Revit (todos os trechos com a mesma origem), na ordem.
fn barras_refeitas(saida: &[ConjuntoConvertido], origem: usize) -> Vec<Vec<[f64; 3]>> {
    let mut barras = Vec::new();
    for s in saida.iter().filter(|s| s.origem == origem) {
        let eixos = modelado(&s.novo)
            .eixos_m(PASSO_ARCO)
            .expect("eixos_m do trecho");
        barras.extend(eixos);
    }
    barras
}

/// Conjunto modelado com os dados do trecho (id e N são só para montar o eixo).
fn modelado(novo: &NovoConjunto) -> ConjuntoModelado {
    ConjuntoModelado {
        id: 1,
        pos: 1,
        aco: novo.aco,
        bitola: novo.bitola,
        uso: novo.uso,
        receita: novo.receita.clone(),
        origem_m: novo.origem_m,
        eixo_x: novo.eixo_x,
        eixo_y: novo.eixo_y,
        distribuicao: novo.distribuicao,
        cobrimento_cm: novo.cobrimento_cm,
    }
}

/// Maior erro de uma barra real contra a refeita mais perto, um para um (ordem ou invertida).
fn erro_de_barras(reais: &[Vec<[f64; 3]>], refeitas: &[Vec<[f64; 3]>]) -> f64 {
    assert_eq!(reais.len(), refeitas.len(), "nº de barras refeitas");
    let mut livres: Vec<bool> = vec![true; refeitas.len()];
    let mut pior: f64 = 0.0;
    for real in reais {
        let mut melhor = (f64::INFINITY, 0_usize);
        for (k, refeita) in refeitas.iter().enumerate() {
            if !livres[k] {
                continue;
            }
            let invertida: Vec<[f64; 3]> = refeita.iter().rev().copied().collect();
            let d = dist_barras(real, refeita).min(dist_barras(real, &invertida));
            if d < melhor.0 {
                melhor = (d, k);
            }
        }
        livres[melhor.1] = false;
        pior = pior.max(melhor.0);
    }
    pior
}

#[test]
fn dourado_tem_os_casos_esperados() {
    let casos = ler_casos();
    assert_eq!(casos.len(), CASOS_ESPERADOS, "nº de casos do arquivo");
    let nao = casos.iter().filter(|c| c.esperado.is_err()).count();
    assert_eq!(nao, CASOS_NAO_ESPERADOS, "nº de casos NAO");
}

#[test]
fn dourado_trechos_batem_com_o_prototipo() {
    let casos = ler_casos();
    let mut pior_cota = 0.0_f64;
    let mut pior_desvio = 0.0_f64;
    let mut pior_passo = 0.0_f64;
    let mut pior_origem = 0.0_f64;
    let mut pior_eixo = 0.0_f64;
    let mut pior_barra = 0.0_f64;
    for caso in &casos {
        let posicao = posicao_do_caso(caso);
        let obtido = converter_posicao(&posicao);
        match &caso.esperado {
            Err(motivo) => {
                let erro = obtido.expect_err(&caso.nome);
                confere_motivo(motivo, &erro);
            }
            Ok(trechos) => {
                let saida = obtido.unwrap_or_else(|e| panic!("{}: {e:?}", caso.nome));
                assert_eq!(saida.len(), trechos.len(), "{}: nº de trechos", caso.nome);
                for (s, e) in saida.iter().zip(trechos) {
                    let nome = &caso.nome;
                    assert_eq!(s.grupo, e.grupo, "{nome}: grupo");
                    assert_eq!(
                        s.novo.receita.desvios_rad.len(),
                        e.desvios_graus.len(),
                        "{nome}: nº de desvios"
                    );
                    assert_eq!(
                        s.novo.receita.cotas_cm.len(),
                        e.cotas.len(),
                        "{nome}: nº de cotas"
                    );
                    assert_eq!(s.novo.uso, e.uso, "{nome}: uso");
                    assert_eq!(s.novo.distribuicao.n, e.n, "{nome}: n");
                    for (a, b) in s.novo.receita.cotas_cm.iter().zip(&e.cotas) {
                        pior_cota = pior_cota.max((a - b).abs());
                    }
                    for (a, b) in s.novo.receita.desvios_rad.iter().zip(&e.desvios_graus) {
                        pior_desvio = pior_desvio.max((a.to_degrees() - b).abs());
                    }
                    pior_passo = pior_passo.max((s.novo.distribuicao.passo_cm - e.passo).abs());
                    pior_origem = pior_origem.max(dist(s.novo.origem_m, e.origem_m));
                    for (a, b) in s.novo.eixo_x.iter().zip(&e.eixo_x) {
                        pior_eixo = pior_eixo.max((a - b).abs());
                    }
                    for (a, b) in s.novo.eixo_y.iter().zip(&e.eixo_y) {
                        pior_eixo = pior_eixo.max((a - b).abs());
                    }
                }
                let reais: Vec<Vec<[f64; 3]>> = caso.conjuntos.iter().flatten().cloned().collect();
                let mut inicio = 0;
                for (k, conjunto) in caso.conjuntos.iter().enumerate() {
                    let fim = inicio + conjunto.len();
                    let refeitas = barras_refeitas(&saida, k);
                    let erro = erro_de_barras(&reais[inicio..fim], &refeitas);
                    pior_barra = pior_barra.max(erro);
                    inicio = fim;
                }
                assert!(
                    pior_barra <= TOL_BARRA_M,
                    "{nome}: barra refeita a {pior_barra} m",
                    nome = caso.nome
                );
            }
        }
    }
    assert!(pior_cota <= TOL_COTA_CM, "pior cota {pior_cota} cm");
    assert!(
        pior_desvio <= TOL_DESVIO_GRAU,
        "pior desvio {pior_desvio} grau"
    );
    assert!(pior_passo <= TOL_PASSO_CM, "pior passo {pior_passo} cm");
    assert!(pior_origem <= TOL_ORIGEM_M, "pior origem {pior_origem} m");
    assert!(pior_eixo <= TOL_ORIGEM_M, "pior eixo {pior_eixo}");
}

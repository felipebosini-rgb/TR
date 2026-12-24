//! Arquivo dourado da forma do concreto (Parte 6D1): 288 casos do protótipo v3 do diretor (`forma.py`,
//! `varrer.py dourado`), em `tests/dados/forma_dourado.txt`, cópia sem edição (SHA-256
//! `8a33ebb2e6990b81eadb720122042187f5d6c780c2c8e81badcbc26da33aad72`).
//!
//! Formato (uma linha por registro, campos separados por `|`): `CASO|nome`; as faces do sólido (`F|laço|…`,
//! laço = pontos `x,y,z` separados por `;`); aberturas (`AB` abre uma, seguida das faces `G|…`); e o
//! esperado: `NAO|motivo`, ou `CAIXA`, `PILAR`, `VIGA`, `PAREDE`, `PLACA0..2`, `PRISMA`, `PROPOSTA`,
//! `COM_ABERTURAS` e `ABERTURA_NAO|indice|motivo` (índice a partir de 0). Valores em metros; as estruturas
//! das receitas estão em cm (compara-se `cm / 100`).
//!
//! Tolerância 1e-7 m (coordenadas, medidas e componentes de eixo). Número de vértices e de furos, ordem dos
//! vértices e textos de erro são exatos. Os totais são afirmados: 288 casos; 32 `NAO`; 24 `ABERTURA_NAO`;
//! 62 `COM_ABERTURAS`; propostas 115 laje, 54 nenhuma, 59 parede, 8 pilar, 20 viga; recusas 24 face
//! inclinada, 6 vértice fora das duas tampas, 1 sólido vazio, 1 sólido sem espessura.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::collections::BTreeMap;

use aco_lista::concreto::SolidoConcreto;
use aco_lista::forma::{Forma, PrismaReto, ReceitaProposta, propor, reconhecer};

const DOURADO: &str = include_str!("dados/forma_dourado.txt");
const CASOS_ESPERADOS: usize = 288;
const TOL: f64 = 1e-7;

/// Um caso do dourado: sólido, aberturas e as linhas do esperado, como estão no arquivo.
struct Caso {
    nome: String,
    solido: SolidoConcreto,
    aberturas: Vec<SolidoConcreto>,
    esperado: Vec<String>,
}

fn num(texto: &str) -> f64 {
    texto
        .parse::<f64>()
        .unwrap_or_else(|_| panic!("número inválido no dourado: {texto:?}"))
}

fn v3(texto: &str) -> [f64; 3] {
    let v: Vec<f64> = texto.split(',').map(num).collect();
    [v[0], v[1], v[2]]
}

fn pts2(texto: &str) -> Vec<[f64; 2]> {
    texto
        .split(';')
        .map(|p| {
            let v: Vec<f64> = p.split(',').map(num).collect();
            [v[0], v[1]]
        })
        .collect()
}

fn laco(texto: &str) -> Vec<[f64; 3]> {
    texto.split(';').map(v3).collect()
}

fn face(laços: &[&str]) -> Vec<Vec<[f64; 3]>> {
    laços.iter().map(|l| laco(l)).collect()
}

fn perto(a: f64, b: f64) -> bool {
    (a - b).abs() <= TOL
}

fn perto3(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|k| perto(a[k], b[k]))
}

fn perto2(a: [f64; 2], b: [f64; 2]) -> bool {
    perto(a[0], b[0]) && perto(a[1], b[1])
}

/// Lê o arquivo e conta cada tipo de registro (primeiro campo da linha).
fn ler(texto: &str) -> (Vec<Caso>, BTreeMap<String, usize>) {
    let mut casos: Vec<Caso> = Vec::new();
    let mut tipos: BTreeMap<String, usize> = BTreeMap::new();
    for linha in texto.lines() {
        if linha.is_empty() || linha.starts_with('#') {
            continue;
        }
        let partes: Vec<&str> = linha.split('|').collect();
        *tipos.entry(partes[0].to_string()).or_insert(0) += 1;
        match partes[0] {
            "CASO" => casos.push(Caso {
                nome: partes[1].to_string(),
                solido: Vec::new(),
                aberturas: Vec::new(),
                esperado: Vec::new(),
            }),
            "F" => {
                if let Some(c) = casos.last_mut() {
                    c.solido.push(face(&partes[1..]));
                }
            }
            "AB" => {
                if let Some(c) = casos.last_mut() {
                    c.aberturas.push(Vec::new());
                }
            }
            "G" => {
                if let Some(ab) = casos.last_mut().and_then(|c| c.aberturas.last_mut()) {
                    ab.push(face(&partes[1..]));
                }
            }
            _ => {
                if let Some(c) = casos.last_mut() {
                    c.esperado.push(linha.to_string());
                }
            }
        }
    }
    (casos, tipos)
}

/// Confere um prisma com a linha do dourado (campos depois do rótulo: origem, u, v, w, comprimento,
/// contorno e furos).
fn confere_prisma(p: &PrismaReto, partes: &[&str], nome: &str) {
    assert!(partes.len() >= 6, "{nome}: linha de prisma curta");
    assert!(
        perto3(p.origem_m, v3(partes[0])),
        "{nome}: origem {:?}",
        p.origem_m
    );
    assert!(perto3(p.u, v3(partes[1])), "{nome}: u {:?}", p.u);
    assert!(perto3(p.v, v3(partes[2])), "{nome}: v {:?}", p.v);
    assert!(perto3(p.w, v3(partes[3])), "{nome}: w {:?}", p.w);
    assert!(
        perto(p.comprimento_m, num(partes[4])),
        "{nome}: comprimento {}",
        p.comprimento_m
    );
    let contorno = pts2(partes[5]);
    assert_eq!(
        p.contorno_m.len(),
        contorno.len(),
        "{nome}: vértices do contorno"
    );
    for (a, b) in p.contorno_m.iter().zip(&contorno) {
        assert!(perto2(*a, *b), "{nome}: contorno {a:?} != {b:?}");
    }
    let furos = &partes[6..];
    assert_eq!(p.furos_m.len(), furos.len(), "{nome}: número de furos");
    for (f, texto) in p.furos_m.iter().zip(furos) {
        let esperado = pts2(texto);
        assert_eq!(f.len(), esperado.len(), "{nome}: vértices de um furo");
        for (a, b) in f.iter().zip(&esperado) {
            assert!(perto2(*a, *b), "{nome}: furo {a:?} != {b:?}");
        }
    }
}

/// Resultados do próprio programa, por caso, para conferir as contagens.
#[derive(Default)]
struct Saida {
    propostas: BTreeMap<String, usize>,
    recusas: BTreeMap<String, usize>,
    com_aberturas: usize,
    abertura_nao: usize,
}

fn confere_caso(caso: &Caso, saida: &mut Saida) {
    if let Some(linha) = caso.esperado.iter().find(|l| l.starts_with("NAO|")) {
        let motivo = &linha["NAO|".len()..];
        *saida.recusas.entry(motivo.to_string()).or_insert(0) += 1;
        match reconhecer(&caso.solido) {
            Err(e) => assert_eq!(e.to_string(), motivo, "{}", caso.nome),
            Ok(f) => panic!("{}: devia recusar com «{motivo}», saiu {f:?}", caso.nome),
        }
        return;
    }
    let forma = match reconhecer(&caso.solido) {
        Ok(f) => f,
        Err(e) => panic!("{}: recusou com «{e}», o dourado aceita", caso.nome),
    };
    let caixa = if let Forma::Caixa(c) = &forma {
        Some(c)
    } else {
        None
    };
    for linha in &caso.esperado {
        let partes: Vec<&str> = linha.split('|').collect();
        let nome = caso.nome.as_str();
        match partes[0] {
            "CAIXA" => {
                let Some(c) = caixa else {
                    panic!("{nome}: o dourado diz caixa, saiu prisma");
                };
                assert!(
                    perto3(c.centro_m, v3(partes[1])),
                    "{nome}: centro {:?}",
                    c.centro_m
                );
                for k in 0..3 {
                    assert!(
                        perto3(c.eixos[k], v3(partes[2 + k])),
                        "{nome}: eixo {k} {:?}",
                        c.eixos[k]
                    );
                }
                assert!(
                    perto3(c.medidas_m, v3(partes[5])),
                    "{nome}: medidas {:?}",
                    c.medidas_m
                );
            }
            "PILAR" | "VIGA" => {
                let Some(c) = caixa else {
                    panic!("{nome}: {} sem caixa", partes[0]);
                };
                let (p, pose) = if partes[0] == "PILAR" {
                    c.como_pilar()
                } else {
                    c.como_viga()
                };
                let dims = [
                    p.largura_cm / 100.0,
                    p.altura_cm / 100.0,
                    p.comprimento_cm / 100.0,
                ];
                assert!(
                    perto3(dims, v3(partes[1])),
                    "{nome}: {} dims {dims:?}",
                    partes[0]
                );
                assert!(
                    perto3(pose.origem_m, v3(partes[2])),
                    "{nome}: {} origem",
                    partes[0]
                );
                assert!(perto3(pose.a, v3(partes[3])), "{nome}: {} a", partes[0]);
                assert!(perto3(pose.b, v3(partes[4])), "{nome}: {} b", partes[0]);
            }
            "PAREDE" => {
                let Some(c) = caixa else {
                    panic!("{nome}: PAREDE sem caixa");
                };
                let (p, pose) = c.como_parede();
                let dims = [
                    p.comprimento_cm / 100.0,
                    p.altura_cm / 100.0,
                    p.espessura_base_cm / 100.0,
                ];
                assert!(perto3(dims, v3(partes[1])), "{nome}: parede dims {dims:?}");
                assert!(
                    perto3(pose.origem_m, v3(partes[2])),
                    "{nome}: parede origem"
                );
                assert!(perto3(pose.e1, v3(partes[3])), "{nome}: parede e1");
                assert!(perto3(pose.e2, v3(partes[4])), "{nome}: parede e2");
            }
            "PLACA0" | "PLACA1" | "PLACA2" => {
                let Some(c) = caixa else {
                    panic!("{nome}: {} sem caixa", partes[0]);
                };
                let k = num(&partes[0][5..]) as usize;
                confere_prisma(&c.como_placa(Some(k)), &partes[1..], nome);
            }
            "PRISMA" => {
                let Forma::Prisma(p) = &forma else {
                    panic!("{nome}: o dourado diz prisma, saiu caixa");
                };
                confere_prisma(p, &partes[1..], nome);
            }
            "PROPOSTA" => {
                let obtido = match propor(&forma) {
                    Some(ReceitaProposta::Pilar) => "pilar",
                    Some(ReceitaProposta::Viga) => "viga",
                    Some(ReceitaProposta::Parede) => "parede",
                    Some(ReceitaProposta::Laje) => "laje",
                    None => "nenhuma",
                };
                assert_eq!(obtido, partes[1], "{nome}: proposta");
                *saida.propostas.entry(obtido.to_string()).or_insert(0) += 1;
            }
            "COM_ABERTURAS" => {
                match forma.como_placa().com_aberturas(&caso.aberturas) {
                    Ok(p) => confere_prisma(&p, &partes[1..], nome),
                    Err(e) => panic!("{nome}: abertura recusada «{e}», o dourado aceita"),
                }
                saida.com_aberturas += 1;
            }
            "ABERTURA_NAO" => {
                let indice: usize = partes[1]
                    .parse()
                    .unwrap_or_else(|_| panic!("{nome}: índice de abertura inválido"));
                match forma.como_placa().com_aberturas(&caso.aberturas) {
                    Err(e) => {
                        assert_eq!(e.indice, indice, "{nome}: índice da abertura recusada");
                        assert_eq!(
                            e.motivo.to_string(),
                            partes[2],
                            "{nome}: motivo da abertura"
                        );
                    }
                    Ok(_) => panic!("{nome}: devia recusar a abertura"),
                }
                saida.abertura_nao += 1;
            }
            outro => panic!("{nome}: registro desconhecido «{outro}»"),
        }
    }
}

#[test]
fn forma_dourado_contagens_e_registros() {
    let (casos, tipos) = ler(DOURADO);
    assert_eq!(casos.len(), CASOS_ESPERADOS, "número de casos lidos");
    for tipo in [
        "CASO",
        "F",
        "AB",
        "G",
        "NAO",
        "CAIXA",
        "PILAR",
        "VIGA",
        "PAREDE",
        "PLACA0",
        "PLACA1",
        "PLACA2",
        "PRISMA",
        "PROPOSTA",
        "COM_ABERTURAS",
        "ABERTURA_NAO",
    ] {
        assert!(
            tipos.get(tipo).copied().unwrap_or(0) > 0,
            "registro {tipo} não aparece no dourado"
        );
    }
    let mut propostas: BTreeMap<String, usize> = BTreeMap::new();
    let mut recusas: BTreeMap<String, usize> = BTreeMap::new();
    for c in &casos {
        for linha in &c.esperado {
            if let Some(r) = linha.strip_prefix("PROPOSTA|") {
                *propostas.entry(r.to_string()).or_insert(0) += 1;
            }
            if let Some(m) = linha.strip_prefix("NAO|") {
                *recusas.entry(m.to_string()).or_insert(0) += 1;
            }
        }
    }
    assert_eq!(tipos.get("NAO").copied(), Some(32));
    assert_eq!(tipos.get("ABERTURA_NAO").copied(), Some(24));
    assert_eq!(tipos.get("COM_ABERTURAS").copied(), Some(62));
    assert_eq!(propostas.get("laje").copied(), Some(115));
    assert_eq!(propostas.get("nenhuma").copied(), Some(54));
    assert_eq!(propostas.get("parede").copied(), Some(59));
    assert_eq!(propostas.get("pilar").copied(), Some(8));
    assert_eq!(propostas.get("viga").copied(), Some(20));
    assert_eq!(recusas.get("face inclinada").copied(), Some(24));
    assert_eq!(
        recusas.get("vértice fora das duas tampas").copied(),
        Some(6)
    );
    assert_eq!(recusas.get("sólido vazio").copied(), Some(1));
    assert_eq!(recusas.get("sólido sem espessura").copied(), Some(1));
}

#[test]
fn forma_dourado_confere_os_288_casos() {
    let (casos, _) = ler(DOURADO);
    assert_eq!(casos.len(), CASOS_ESPERADOS, "número de casos lidos");
    let mut saida = Saida::default();
    for caso in &casos {
        confere_caso(caso, &mut saida);
    }
    assert_eq!(saida.com_aberturas, 62, "aberturas aceitas");
    assert_eq!(saida.abertura_nao, 24, "aberturas recusadas");
    assert_eq!(saida.recusas.values().sum::<usize>(), 32, "recusas");
    assert_eq!(saida.propostas.values().sum::<usize>(), 256, "propostas");
}

#[test]
fn forma_dourado_cubo_0_2_e_laje() {
    let (casos, _) = ler(DOURADO);
    let cubo = casos
        .iter()
        .find(|c| c.nome == "cubo 0,2")
        .expect("caso «cubo 0,2» no dourado");
    let forma = reconhecer(&cubo.solido).expect("cubo reconhecido");
    assert_eq!(propor(&forma), Some(ReceitaProposta::Laje));
}

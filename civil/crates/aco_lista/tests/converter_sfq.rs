//! Prova da conversão no IFC do Revit do SFQ (Parte C1): 66 posições convertem, uma não é plana, e a
//! troca na lista (adotar, tirar, compor) bate com a lista original.
//!
//! O arquivo do cliente só entra pela variável `TR_GABARITO_SFQ_IFC`; nunca é copiado para o
//! repositório. Sem a variável, o teste é pulado. Os eixos são arredondados a 4 casas (em metros)
//! antes de converter, como o eixo gravado.
#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr
)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use aco_lista::conjunto::RegistroConjuntos;
use aco_lista::converter::{
    ConjuntoConvertido, MarcaConvertida, NaoConverte, converter_posicao, marcas_da_posicao,
    tirar_convertidos,
};
use aco_lista::corte::{
    EstiloChamada, PlanoDeCorte, TipoChamada, conjuntos_da_lista, cortar, gerar_chamadas,
};
use aco_lista::{ListaDeFerros, PERDA_PADRAO, PosicaoLista};

/// Passo do arco do modelo, 10° (o mesmo do eixo do Revit).
const PASSO_ARCO: f64 = std::f64::consts::PI / 18.0;
const POSICOES_CONVERTIDAS: usize = 66;
const BARRAS_CONVERTIDAS: u64 = 7_438;
const TRECHOS_CONVERTIDOS: usize = 546;
const BARRAS_NAO_PLANA: u32 = 256;
const BARRAS_NOVO_N: u32 = 28;
const PIOR_DESVIO_MIN_CM: f64 = 0.010;
const PIOR_DESVIO_MAX_CM: f64 = 0.030;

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
    let mut lista = ListaDeFerros::ler_arquivo(caminho).expect("leitura do SFQ");
    for posicao in &mut lista.posicoes {
        arredonda_eixos(posicao);
    }
    Some(lista)
}

/// Arredonda cada coordenada do eixo a 4 casas (em metros), como o XRecord grava.
fn arredonda_eixos(posicao: &mut PosicaoLista) {
    for barra in &mut posicao.eixos {
        for ponto in barra.iter_mut() {
            for c in ponto.iter_mut() {
                *c = (*c * 1e4).round() / 1e4;
            }
        }
    }
}

/// Resultado da conversão de cada posição: `(N do Revit, convertidos)` para as que convertem.
struct Conversao {
    convertidas: Vec<(u32, Vec<ConjuntoConvertido>)>,
    nao_planas: Vec<(u32, u32)>,
    outras: Vec<(u32, NaoConverte)>,
}

fn converter_tudo(lista: &ListaDeFerros) -> Conversao {
    let mut convertidas = Vec::new();
    let mut nao_planas = Vec::new();
    let mut outras = Vec::new();
    for p in &lista.posicoes {
        match converter_posicao(p) {
            Ok(saida) => convertidas.push((p.pos, saida)),
            Err(NaoConverte::NaoPlana) => nao_planas.push((p.pos, p.quantidade)),
            Err(e) => outras.push((p.pos, e)),
        }
    }
    Conversao {
        convertidas,
        nao_planas,
        outras,
    }
}

#[test]
fn sfq_converte_66_posicoes_e_recusa_a_nao_plana() {
    let Some(lista) = carregar_sfq() else {
        return;
    };
    let c = converter_tudo(&lista);
    let barras: u64 = c
        .convertidas
        .iter()
        .map(|(pos, _)| {
            lista
                .posicoes
                .iter()
                .find(|p| p.pos == *pos)
                .map_or(0, |p| u64::from(p.quantidade))
        })
        .sum();
    let trechos: usize = c.convertidas.iter().map(|(_, s)| s.len()).sum();
    let pior = c
        .convertidas
        .iter()
        .flat_map(|(_, s)| s.iter().map(|x| x.desvio_cm))
        .fold(0.0_f64, f64::max);
    assert_eq!(c.convertidas.len(), POSICOES_CONVERTIDAS);
    assert_eq!(barras, BARRAS_CONVERTIDAS);
    assert_eq!(trechos, TRECHOS_CONVERTIDOS);
    assert_eq!(c.nao_planas.len(), 1);
    assert_eq!(
        c.nao_planas.first().map(|(_, q)| *q),
        Some(BARRAS_NAO_PLANA)
    );
    assert!(c.outras.is_empty(), "outras recusas: {:?}", c.outras);
    assert!(
        (PIOR_DESVIO_MIN_CM..=PIOR_DESVIO_MAX_CM).contains(&pior),
        "pior desvio {pior} cm"
    );
}

/// Ids dos conjuntos adotados de cada posição, por origem do Revit.
fn ids_por_origem(convertidos: &[ConjuntoConvertido], ids_n: &[(u32, u32)]) -> Vec<Vec<u32>> {
    let mut saida: Vec<Vec<u32>> = Vec::new();
    for (conv, (id, _)) in convertidos.iter().zip(ids_n) {
        if saida.len() <= conv.origem {
            saida.resize(conv.origem + 1, Vec::new());
        }
        if let Some(lista_ids) = saida.get_mut(conv.origem) {
            lista_ids.push(*id);
        }
    }
    saida
}

#[test]
fn sfq_adotar_e_tirar_fecham_com_a_lista() {
    let Some(lista) = carregar_sfq() else {
        return;
    };
    let c = converter_tudo(&lista);
    let entrada: Vec<(u32, Vec<ConjuntoConvertido>)> = c.convertidas.clone();

    let mut registro = RegistroConjuntos::default();
    let ids_n = registro
        .adotar(&lista, &entrada)
        .expect("adotar das posições convertidas");

    // 67 N: os 66 N do Revit ficam, e só um é novo.
    let n_revit: BTreeSet<u32> = entrada.iter().map(|(pos, _)| *pos).collect();
    let n_registro: BTreeSet<u32> = registro.conjuntos.iter().map(|c| c.pos).collect();
    assert_eq!(
        n_registro.len(),
        POSICOES_CONVERTIDAS + 1,
        "nº de N no registro"
    );
    assert!(n_revit.is_subset(&n_registro), "os N do Revit ficam");
    let novos: Vec<u32> = n_registro.difference(&n_revit).copied().collect();
    assert_eq!(novos.len(), 1, "um único N novo");
    let barras_novo: u32 = registro
        .conjuntos
        .iter()
        .filter(|c| novos.contains(&c.pos))
        .map(|c| c.distribuicao.n)
        .sum();
    assert_eq!(barras_novo, BARRAS_NOVO_N);

    // Ids em sequência, na ordem da entrada.
    let ids: Vec<u32> = ids_n.iter().flatten().map(|(id, _)| *id).collect();
    assert!(ids.windows(2).all(|w| w[1] == w[0] + 1), "ids em sequência");

    // Leitura do registro: para_linhas → de_linhas devolve o mesmo.
    let linhas = registro.para_linhas();
    let relido = RegistroConjuntos::de_linhas(&linhas).expect("de_linhas do registro adotado");
    assert_eq!(relido, registro, "registro depois de adotar, ida e volta");

    // Marcas das 66 e tirada sobre a mesma lista: sobra a posição não plana e todas casam.
    let mut marcas = Vec::new();
    for (k, (pos, convertidos)) in entrada.iter().enumerate() {
        let p = lista
            .posicoes
            .iter()
            .find(|p| p.pos == *pos)
            .expect("posição");
        let por_origem = ids_por_origem(convertidos, &ids_n[k]);
        marcas.extend(marcas_da_posicao(p, &por_origem));
    }
    let (restante, casou) = tirar_convertidos(lista.clone(), &marcas);
    assert!(casou.iter().all(|c| *c), "todas as marcas casam");
    assert_eq!(restante.posicoes.len(), 1, "sobra uma posição");
    assert_eq!(
        restante.posicoes.first().map(|p| p.quantidade),
        Some(BARRAS_NAO_PLANA)
    );

    // Metros e kg da lista composta são os da lista original.
    let composta = registro
        .compor(&restante, PASSO_ARCO)
        .expect("compor do registro sobre o que sobrou");
    let antes = lista.resumo(PERDA_PADRAO).expect("resumo da lista");
    let depois = composta.resumo(PERDA_PADRAO).expect("resumo da composta");
    assert_eq!(antes.total_sem_perda_m, depois.total_sem_perda_m, "metros");
    assert_eq!(antes.total_sem_perda_kg, depois.total_sem_perda_kg, "kg");
}

/// Pior ponto, em metros, entre duas barras (na ordem ou invertida).
fn distancia(a: &[[f64; 3]], b: &[[f64; 3]]) -> f64 {
    if a.len() != b.len() {
        return f64::INFINITY;
    }
    let pior = |pares: &mut dyn Iterator<Item = (&[f64; 3], &[f64; 3])>| {
        pares
            .map(|(p, q)| (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f64>().sqrt())
            .fold(0.0_f64, f64::max)
    };
    pior(&mut a.iter().zip(b)).min(pior(&mut a.iter().zip(b.iter().rev())))
}

/// Confere barra a barra (uma para uma, a até 1 mm), N sem repetir, metros e kg.
fn mesma_armadura(antes: &ListaDeFerros, depois: &ListaDeFerros, caso: &str) {
    let ns: BTreeSet<u32> = depois.posicoes.iter().map(|p| p.pos).collect();
    assert_eq!(ns.len(), depois.posicoes.len(), "{caso}: N repetido");
    // Barras de `depois` pela média de x: a busca só olha as que estão a até 1 mm.
    let media_x = |b: &[[f64; 3]]| b.iter().map(|p| p[0]).sum::<f64>() / b.len() as f64;
    let mut livres: Vec<(f64, &[[f64; 3]], bool)> = depois
        .posicoes
        .iter()
        .flat_map(|p| &p.eixos)
        .map(|b| (media_x(b), b.as_slice(), true))
        .collect();
    livres.sort_by(|a, b| a.0.total_cmp(&b.0));
    let quantas = antes.posicoes.iter().map(|p| p.eixos.len()).sum::<usize>();
    assert_eq!(livres.len(), quantas, "{caso}: nº de barras");
    for barra in antes.posicoes.iter().flat_map(|p| &p.eixos) {
        let x = media_x(barra);
        let inicio = livres.partition_point(|l| l.0 < x - 1e-3);
        let achada = livres[inicio..]
            .iter_mut()
            .take_while(|l| l.0 <= x + 1e-3)
            .find(|l| l.2 && distancia(barra, l.1) <= 1e-3);
        achada.unwrap_or_else(|| panic!("{caso}: barra sumiu")).2 = false;
    }
    let (a, d) = (
        antes.resumo(PERDA_PADRAO).expect("resumo de antes"),
        depois.resumo(PERDA_PADRAO).expect("resumo de depois"),
    );
    assert_eq!(a.total_sem_perda_m, d.total_sem_perda_m, "{caso}: metros");
    assert_eq!(a.total_sem_perda_kg, d.total_sem_perda_kg, "{caso}: kg");
}

/// O IFC de novo, com as posições na ordem inversa e renumeradas, e as barras de cada conjunto na ordem
/// inversa e invertidas.
fn reexportado(lista: &ListaDeFerros) -> ListaDeFerros {
    let mut novo = lista.clone();
    novo.posicoes.reverse();
    for (n, p) in (1..).zip(&mut novo.posicoes) {
        p.pos = n;
        p.eixos.reverse();
        p.conjuntos.reverse();
        for barra in &mut p.eixos {
            barra.reverse();
        }
    }
    novo
}

#[test]
fn sfq_reimportar_o_ifc_nao_muda_a_armadura() {
    let Some(lista) = carregar_sfq() else {
        return;
    };
    // Tudo convertido, e só as posições de N ímpar.
    for (caso, passo) in [("tudo", 1), ("N ímpar", 2)] {
        let entrada: Vec<(u32, Vec<ConjuntoConvertido>)> = converter_tudo(&lista)
            .convertidas
            .into_iter()
            .filter(|(n, _)| passo == 1 || n % passo == 1)
            .collect();
        let mut registro = RegistroConjuntos::default();
        let ids_n = registro.adotar(&lista, &entrada).expect("adotar");
        let mut marcas = Vec::new();
        for ((pos, convertidos), ids) in entrada.iter().zip(&ids_n) {
            let p = lista
                .posicoes
                .iter()
                .find(|p| p.pos == *pos)
                .expect("posição");
            for m in marcas_da_posicao(p, &ids_por_origem(convertidos, ids)) {
                marcas.push(MarcaConvertida::de_linha(&m.para_linha()).expect("linha da marca"));
            }
        }
        let mut gravada = lista.clone();
        gravada
            .posicoes
            .retain(|p| !entrada.iter().any(|(n, _)| *n == p.pos));
        let composta = registro.compor(&gravada, PASSO_ARCO).expect("compor");
        mesma_armadura(&lista, &composta, caso);

        for (qual, ifc) in [
            ("mesmo IFC", lista.clone()),
            ("outra ordem", reexportado(&lista)),
        ] {
            let caso = format!("{caso}, {qual}");
            let (resto, casou) = tirar_convertidos(ifc, &marcas);
            assert!(casou.iter().all(|c| *c), "{caso}: marca sem par");
            let (mesclada, _) =
                gravada.mesclar_reimportacao_com_n(resto, registro.maior_pos, false);
            let n_de = |l: &ListaDeFerros| l.posicoes.iter().map(|p| p.pos).collect::<Vec<_>>();
            assert_eq!(n_de(&mesclada), n_de(&gravada), "{caso}: N da lista");
            let composta = registro
                .compor(&mesclada, PASSO_ARCO)
                .expect("compor depois da mescla");
            mesma_armadura(&lista, &composta, &caso);
        }
    }
}

/// Chamadas do corte horizontal em z = 3 (profundidade 0,3, texto curto): quantas são, a soma de cada
/// tipo e a soma por N, lida do texto (`12N56` vale 12; `N56` vale 1).
struct CorteZ3 {
    chamadas: usize,
    corte: u32,
    vista: u32,
    por_n: BTreeMap<u32, u32>,
}

/// Quantidade e N de um texto de chamada curta.
fn quantidade_e_n(texto: &str) -> Option<(u32, u32)> {
    let (antes, depois) = texto.split_once('N')?;
    let quantidade = if antes.is_empty() {
        1
    } else {
        antes.parse::<u32>().ok()?
    };
    Some((quantidade, depois.parse::<u32>().ok()?))
}

fn corte_z3(lista: &ListaDeFerros) -> CorteZ3 {
    let plano = PlanoDeCorte::horizontal(3.0, 0.3, None).expect("plano");
    let el = cortar(&conjuntos_da_lista(lista), &plano);
    let ch = gerar_chamadas(&el, EstiloChamada::Curta);
    let mut saida = CorteZ3 {
        chamadas: ch.len(),
        corte: 0,
        vista: 0,
        por_n: BTreeMap::new(),
    };
    for c in &ch {
        let (quantidade, n) = quantidade_e_n(&c.texto).expect("texto da chamada");
        assert_eq!(
            quantidade, c.quantidade,
            "texto e quantidade de {}",
            c.texto
        );
        assert_eq!(n, c.pos, "N do texto {}", c.texto);
        match c.tipo {
            TipoChamada::Corte => saida.corte += c.quantidade,
            TipoChamada::Vista => saida.vista += c.quantidade,
        }
        *saida.por_n.entry(n).or_insert(0) += quantidade;
    }
    saida
}

/// Corte z = 3 antes e depois da conversão, com os eixos das duas listas arredondados a 4 casas (sem
/// o arredondamento, a lista original dá 203 chamadas e vista 1026). Por que 219 e não 205: o corte
/// faz uma chamada por conjunto, e no Revit há conjuntos de passo irregular, que a conversão divide em
/// 2 ou 3 de passo regular. No plano z = 3, 10 conjuntos do Revit viram mais de um (N41 +2, N52 +4,
/// N56 +8: +14). As barras são as mesmas: corte 1140 e vista 1040 nas duas listas. Pelo N, a soma das
/// quantidades é igual nas duas, exceto na posição que muda de N (28 barras: some o N antigo com o novo).
#[test]
fn sfq_corte_z3_antes_e_depois_da_conversao() {
    let Some(lista) = carregar_sfq() else {
        return;
    };
    let antes = corte_z3(&lista);

    let entrada = converter_tudo(&lista).convertidas;
    let mut registro = RegistroConjuntos::default();
    let ids_n = registro.adotar(&lista, &entrada).expect("adotar");
    let mut marcas = Vec::new();
    for ((pos, convertidos), ids) in entrada.iter().zip(&ids_n) {
        let p = lista
            .posicoes
            .iter()
            .find(|p| p.pos == *pos)
            .expect("posição");
        marcas.extend(marcas_da_posicao(p, &ids_por_origem(convertidos, ids)));
    }
    let (restante, casou) = tirar_convertidos(lista.clone(), &marcas);
    assert!(casou.iter().all(|c| *c), "todas as marcas casam");
    let mut composta = registro.compor(&restante, PASSO_ARCO).expect("compor");
    for posicao in &mut composta.posicoes {
        arredonda_eixos(posicao);
    }
    let depois = corte_z3(&composta);

    eprintln!(
        "SFQ z=3 prof 0,3: antes chamadas {} corte {} vista {}; depois chamadas {} corte {} vista {}",
        antes.chamadas, antes.corte, antes.vista, depois.chamadas, depois.corte, depois.vista
    );
    assert_eq!(antes.chamadas, 205, "chamadas antes");
    assert_eq!(depois.chamadas, antes.chamadas + 14, "chamadas depois");
    assert_eq!(antes.corte, 1140, "corte antes");
    assert_eq!(depois.corte, 1140, "corte depois");
    assert_eq!(antes.vista, 1040, "vista antes");
    assert_eq!(depois.vista, 1040, "vista depois");

    // Soma por N: igual N a N, salvo o N antigo e o novo da posição de 28 barras.
    let trocas: Vec<(u32, i64, i64)> = antes
        .por_n
        .keys()
        .chain(depois.por_n.keys())
        .copied()
        .collect::<BTreeSet<u32>>()
        .into_iter()
        .map(|n| {
            let a = antes.por_n.get(&n).copied().unwrap_or(0);
            let d = depois.por_n.get(&n).copied().unwrap_or(0);
            (n, i64::from(a), i64::from(d))
        })
        .filter(|(_, a, d)| a != d)
        .collect();
    eprintln!("SFQ z=3: N com soma diferente (N, antes, depois): {trocas:?}");
    let soma_antes: i64 = antes.por_n.values().map(|q| i64::from(*q)).sum();
    let soma_depois: i64 = depois.por_n.values().map(|q| i64::from(*q)).sum();
    assert_eq!(soma_antes, soma_depois, "soma total das quantidades");
    assert!(
        trocas.len() == 2 && trocas.iter().all(|(_, a, d)| (a - d).abs() == 28),
        "só o N antigo e o novo da posição de 28 barras mudam: {trocas:?}"
    );
}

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

use std::path::Path;

use aco_lista::conjunto::RegistroConjuntos;
use aco_lista::converter::{
    ConjuntoConvertido, NaoConverte, converter_posicao, marcas_da_posicao, tirar_convertidos,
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
    let n_revit: std::collections::BTreeSet<u32> = entrada.iter().map(|(pos, _)| *pos).collect();
    let n_registro: std::collections::BTreeSet<u32> =
        registro.conjuntos.iter().map(|c| c.pos).collect();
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

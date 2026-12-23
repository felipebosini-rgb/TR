//! Arquivo dourado da armação padrão de peça prismática (Parte 6A): 360 casos sorteados e a saída
//! do protótipo `prisma.py`.
//!
//! `tests/dados/prisma_dourado.txt` é cópia sem edição de `prototipo/prisma_dourado.txt`, gerada
//! por `prototipo/dourado_prisma.py` (formato no topo dele). Cada `K` traz a peça e o pedido (dt e
//! as bitolas em mm; o resto em cm; aço CA-50 em tudo). A linha `E|` diz que a peça é recusada;
//! cada `C|` é um conjunto, na ordem de saída: papel, bitola, `n`, passo, comprimento do eixo,
//! origem (já na 1ª barra), eixos e cotas.
//!
//! Tolerâncias: passo, comprimento, origem e cotas ± 1e-6 cm; eixos ± 1e-9. Os totais são
//! afirmados: 360 casos, 300 aceitos, 60 recusados e 1 381 conjuntos. A linha `E|tipo|texto` traz o
//! tipo do erro (`zonas`, `gancho`, `perna`, `cabe` ou `valor`), e o teste confere o variante. Em cada
//! `C|`, além dos campos da linha, confere-se aço CA-50, uso (estribo em `ei`, `em`, `ef`; barra nos
//! outros), `inicio_cm = 0` e o cobrimento do pedido.
//!
//! Arquivo de teste de integração: `expect` e índice aqui são asserções.
#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use aco_lista::conjunto::NovoConjunto;
use aco_lista::formato::{self, UsoDobra};
use aco_lista::peca::{
    ErroPeca, FileiraLongitudinal, PapelNaPeca, PedidoEstribos, PedidoPele, PedidoPrisma,
    PoseDoPrisma, Prisma, ZonaDeEstribo, armar_prisma,
};
use aco_lista::{Aco, Bitola};

const DOURADO: &str = include_str!("dados/prisma_dourado.txt");
const CASOS_ESPERADOS: usize = 360;
const ACEITOS_ESPERADOS: usize = 300;
const RECUSADOS_ESPERADOS: usize = 60;
const CONJUNTOS_ESPERADOS: usize = 1381;
const TOL_CM: f64 = 1e-6;
const TOL_EIXO: f64 = 1e-9;

fn numero(texto: &str) -> f64 {
    texto.parse::<f64>().expect("número")
}

fn vetor3(texto: &str) -> [f64; 3] {
    let v: Vec<f64> = texto.split(',').map(numero).collect();
    [v[0], v[1], v[2]]
}

fn bitola_mm(texto: &str) -> Bitola {
    Bitola::de_mm(numero(texto)).expect("bitola do dourado")
}

fn papel(texto: &str) -> PapelNaPeca {
    match texto {
        "ei" => PapelNaPeca::EstriboInicio,
        "em" => PapelNaPeca::EstriboMeio,
        "ef" => PapelNaPeca::EstriboFim,
        "inf" => PapelNaPeca::Inferior,
        "sup" => PapelNaPeca::Superior,
        "pa" => PapelNaPeca::PeleAMenos,
        "pb" => PapelNaPeca::PeleAMais,
        outro => panic!("papel desconhecido: {outro}"),
    }
}

/// `n,d_mm,perna` ou `-`. Perna zero é ponta reta.
fn fileira(texto: &str) -> Option<FileiraLongitudinal> {
    if texto == "-" {
        return None;
    }
    let p: Vec<&str> = texto.split(',').collect();
    let perna = numero(p[2]);
    Some(FileiraLongitudinal {
        bitola: bitola_mm(p[1]),
        n: p[0].parse::<u32>().expect("n da fileira"),
        perna_cm: (perna > 0.0).then_some(perna),
    })
}

/// `n,d_mm` ou `-`.
fn pele(texto: &str) -> Option<PedidoPele> {
    if texto == "-" {
        return None;
    }
    let p: Vec<&str> = texto.split(',').collect();
    Some(PedidoPele {
        bitola: bitola_mm(p[1]),
        n_por_lado: p[0].parse::<u32>().expect("n da pele"),
    })
}

fn zona(comprimento: &str, espacamento: &str) -> Option<ZonaDeEstribo> {
    let z = numero(comprimento);
    (z > 0.0).then(|| ZonaDeEstribo {
        comprimento_cm: z,
        espacamento_cm: numero(espacamento),
    })
}

/// `K|nome|a|b|comp|cobr|dt_mm|s|z_ini|s_ini|z_fim|s_fim|inf|sup|pele|espera`.
fn caso(linha: &str) -> (Prisma, PedidoPrisma) {
    let c: Vec<&str> = linha.split('|').collect();
    assert_eq!(c.len(), 16, "K com campos demais ou de menos: {linha}");
    let prisma = Prisma {
        largura_cm: numero(c[2]),
        altura_cm: numero(c[3]),
        comprimento_cm: numero(c[4]),
    };
    let estribos = PedidoEstribos {
        aco: Aco::CA50,
        bitola: bitola_mm(c[6]),
        espacamento_cm: numero(c[7]),
        zona_inicio: zona(c[8], c[9]),
        zona_fim: zona(c[10], c[11]),
    };
    let pedido = PedidoPrisma {
        aco: Aco::CA50,
        cobrimento_cm: numero(c[5]),
        estribos,
        inferior: fileira(c[12]),
        superior: fileira(c[13]),
        pele: pele(c[14]),
        espera_cm: numero(c[15]),
    };
    (prisma, pedido)
}

/// Pose identidade: a origem local em cm é `origem_m × 100`.
fn identidade() -> PoseDoPrisma {
    PoseDoPrisma {
        origem_m: [0.0, 0.0, 0.0],
        a: [1.0, 0.0, 0.0],
        b: [0.0, 1.0, 0.0],
    }
}

fn comprimento_do_eixo(novo: &NovoConjunto) -> f64 {
    let raio = formato::raio_eixo_cm(novo.bitola, novo.aco, novo.uso).expect("raio");
    formato::eixo_plano(&novo.receita, raio, novo.bitola.diametro_cm())
        .expect("eixo")
        .comprimento_cm
}

/// Tipo do erro da linha `E|tipo|texto`, como variante de `ErroPeca`.
fn erro_do_tipo(tipo: &str) -> ErroPeca {
    match tipo {
        "zonas" => ErroPeca::ZonasMaioresQueAPeca,
        "gancho" => ErroPeca::EstriboPequeno,
        "perna" => ErroPeca::PernaMaiorQueASecao,
        "cabe" => ErroPeca::NaoCabe,
        "valor" => ErroPeca::ValorInvalido,
        outro => panic!("tipo de erro desconhecido: {outro}"),
    }
}

/// Confere um `C|` contra o conjunto de saída. Aço, uso, `inicio_cm` e cobrimento vêm do pedido, não
/// da linha: aço CA-50; uso estribo nos papéis de estribo e barra nos outros.
fn confere_conjunto(
    linha: &str,
    papel_saida: PapelNaPeca,
    novo: &NovoConjunto,
    cobrimento_pedido: f64,
) {
    let c: Vec<&str> = linha.split('|').collect();
    assert_eq!(c.len(), 12, "C com campos de menos: {linha}");
    assert_eq!(papel_saida, papel(c[1]), "papel: {linha}");
    assert_eq!(novo.aco, Aco::CA50, "aço: {linha}");
    let de_estribo = matches!(
        papel_saida,
        PapelNaPeca::EstriboInicio | PapelNaPeca::EstriboMeio | PapelNaPeca::EstriboFim
    );
    assert_eq!(
        novo.uso,
        if de_estribo {
            UsoDobra::Estribo
        } else {
            UsoDobra::Barra
        },
        "uso: {linha}"
    );
    assert!(novo.distribuicao.inicio_cm == 0.0, "inicio_cm: {linha}");
    assert!(
        (novo.cobrimento_cm - cobrimento_pedido).abs() <= TOL_EIXO,
        "cobrimento: {linha}"
    );
    assert_eq!(novo.bitola, bitola_mm(c[2]), "bitola: {linha}");
    assert_eq!(
        novo.distribuicao.n,
        c[3].parse::<u32>().expect("n"),
        "n: {linha}"
    );
    let passo = numero(c[4]);
    assert!(
        (novo.distribuicao.passo_cm - passo).abs() <= TOL_CM,
        "passo {} != {passo}: {linha}",
        novo.distribuicao.passo_cm
    );
    let comprimento = numero(c[5]);
    let obtido = comprimento_do_eixo(novo);
    assert!(
        (obtido - comprimento).abs() <= TOL_CM,
        "comprimento {obtido} != {comprimento}: {linha}"
    );
    let origem = [numero(c[6]), numero(c[7]), numero(c[8])];
    for (k, esperado) in origem.iter().enumerate() {
        let obtido = novo.origem_m[k] * 100.0;
        assert!(
            (obtido - esperado).abs() <= TOL_CM,
            "origem[{k}] {obtido} != {esperado}: {linha}"
        );
    }
    let ex = vetor3(c[9]);
    let ey = vetor3(c[10]);
    for k in 0..3 {
        assert!(
            (novo.eixo_x[k] - ex[k]).abs() <= TOL_EIXO,
            "eixo_x: {linha}"
        );
        assert!(
            (novo.eixo_y[k] - ey[k]).abs() <= TOL_EIXO,
            "eixo_y: {linha}"
        );
    }
    let cotas: Vec<f64> = c[11].split(';').map(numero).collect();
    assert_eq!(
        novo.receita.cotas_cm.len(),
        cotas.len(),
        "nº de cotas: {linha}"
    );
    for (obtida, esperada) in novo.receita.cotas_cm.iter().zip(&cotas) {
        assert!(
            (obtida - esperada).abs() <= TOL_CM,
            "cota {obtida} != {esperada}: {linha}"
        );
    }
}

#[test]
fn dourado_prisma_360_casos_com_totais() {
    let linhas: Vec<&str> = DOURADO.lines().collect();
    let mut casos = 0;
    let mut aceitos = 0;
    let mut recusados = 0;
    let mut conjuntos = 0;
    let mut i = 0;
    while i < linhas.len() {
        let k = linhas[i];
        assert!(k.starts_with("K|"), "linha {i} deveria ser K: {k}");
        let mut j = i + 1;
        while j < linhas.len() && !linhas[j].starts_with("K|") {
            j += 1;
        }
        let bloco = &linhas[i + 1..j];
        let (prisma, pedido) = caso(k);
        casos += 1;
        let resultado = armar_prisma(&prisma, &pedido, &identidade());
        let primeira = bloco.first().copied().unwrap_or("");
        if let Some(erro) = primeira.strip_prefix("E|") {
            let tipo = erro.split('|').next().unwrap_or("");
            assert_eq!(
                resultado.as_ref().err().copied(),
                Some(erro_do_tipo(tipo)),
                "caso {casos} deveria ser recusado com `{tipo}`: {k}"
            );
            recusados += 1;
        } else {
            let conjs = resultado.unwrap_or_else(|e| panic!("caso {casos} recusado ({e}): {k}"));
            assert_eq!(conjs.len(), bloco.len(), "nº de conjuntos: {k}");
            for (conj, linha) in conjs.iter().zip(bloco) {
                assert!(linha.starts_with("C|"), "linha esperada C: {linha}");
                confere_conjunto(linha, conj.papel, &conj.novo, pedido.cobrimento_cm);
            }
            aceitos += 1;
            conjuntos += conjs.len();
        }
        i = j;
    }
    assert_eq!(casos, CASOS_ESPERADOS, "casos");
    assert_eq!(aceitos, ACEITOS_ESPERADOS, "aceitos");
    assert_eq!(recusados, RECUSADOS_ESPERADOS, "recusados");
    assert_eq!(conjuntos, CONJUNTOS_ESPERADOS, "conjuntos");
}

//! Leitura de `tests/dados/teste_superficies.xml` (LandXML de teste da Etapa 1).
// As funções auxiliares ficam fora de `#[test]`, onde o `clippy.toml` não isenta estes lints.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

mod comum;

use civil_alinhamento::{Eixo, Perfil};
use civil_base::{Estaca, Ponto2};
use civil_landxml::{ler, sumario};
use civil_superficie::Superficie;
use comum::{confere, confere_ponto};

const TEXTO: &str = include_str!("dados/teste_superficies.xml");

/// Menor e maior cota dos pontos de cada superfície, conferidas por fora (awk) no arquivo.
const COTAS: [(&str, f64, f64); 2] = [
    ("TOPOGRAFIA", 407.901_303, 415.859_885),
    ("Rocha", 401.901_303, 409.859_885),
];

#[test]
fn sumario_do_arquivo_de_teste() {
    let s = sumario(TEXTO).unwrap();
    assert_eq!(s.superficies.len(), 2);
    for (sup, nome) in s.superficies.iter().zip(["TOPOGRAFIA", "Rocha"]) {
        assert_eq!(sup.nome, nome);
        assert_eq!(sup.pontos, 336);
        assert_eq!(sup.faces, 600);
        assert_eq!(sup.faces_invisiveis, 0);
    }
    assert_eq!(s.alinhamentos.len(), 1);
    let a = &s.alinhamentos[0];
    assert_eq!(a.nome, "Eixo Desvio");
    assert_eq!(a.elementos, 1);
    assert_eq!(a.perfis_projeto, ["Greide"]);
    assert!(a.perfis_superficie.is_empty());
    assert!(a.elementos_nao_suportados.is_empty());
}

#[test]
fn leitura_do_arquivo_de_teste() {
    let a = ler(TEXTO, None).unwrap();
    // Origem automática: canto (leste mínimo, norte mínimo) dos pontos da 1ª superfície.
    confere_ponto(a.origem.ponto(), 512_300.0, 7_023_400.0, "origem");
    assert_eq!(a.superficies.len(), 2);
    for (s, (nome, zmin, zmax)) in a.superficies.iter().zip(COTAS) {
        assert_eq!(s.nome, nome);
        assert_eq!(s.tin.numero_de_triangulos(), 600, "{nome}");
        assert_eq!(s.avisos.faces_com_indice_inexistente, 0);
        assert_eq!(s.avisos.triangulos_degenerados, 0);
        let (mut menor, mut maior) = (f64::MAX, f64::MIN);
        for t in s.tin.triangulos() {
            for p in t {
                menor = menor.min(p.z);
                maior = maior.max(p.z);
            }
        }
        confere(menor, zmin, "cota mínima");
        confere(maior, zmax, "cota máxima");
        let limite = s.tin.limite().unwrap();
        confere_ponto(limite.min(), 0.0, 0.0, "limite mínimo");
        confere_ponto(limite.max(), 200.0, 150.0, "limite máximo");
    }
    // Cotas em vértices e no meio de uma aresta (P1, P2: leste 512300 e 512310, norte
    // 7023400, cotas 410 e 411,181584).
    let topo = &a.superficies[0].tin;
    confere(topo.cota(Ponto2::novo(0.0, 0.0)).unwrap(), 410.0, "P1");
    confere(
        topo.cota(Ponto2::novo(10.0, 0.0)).unwrap(),
        411.181_584,
        "P2",
    );
    confere(
        topo.cota(Ponto2::novo(5.0, 0.0)).unwrap(),
        410.590_792,
        "meio de P1-P2",
    );
    confere(
        topo.cota(Ponto2::novo(200.0, 150.0)).unwrap(),
        413.078_960,
        "P336",
    );
    let rocha = &a.superficies[1].tin;
    confere(
        rocha.cota(Ponto2::novo(0.0, 0.0)).unwrap(),
        404.0,
        "P1 da Rocha",
    );
    // Eixo: reta de 100 m para leste (norte 7023400, leste 512300 a 512400).
    let eixo = &a.alinhamentos[0].eixo;
    confere(eixo.comprimento(), 100.0, "comprimento");
    confere_ponto(
        eixo.ponto(Estaca(50.0)).unwrap().ponto,
        50.0,
        0.0,
        "meio do eixo",
    );
    // Perfil Greide: PVI 0/408 e 100/407,5.
    let perfil = &a.alinhamentos[0].perfis[0].perfil;
    assert_eq!(a.alinhamentos[0].perfis[0].nome, "Greide");
    confere(perfil.cota(Estaca(50.0)).unwrap(), 407.75, "cota do greide");
}

//! Comando `sumario`: superfícies e alinhamentos do LandXML, em CSV.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

mod comum;

use civil_cli::executar;
use comum::*;

#[test]
fn sumario_do_prisma() {
    let s = executar(&["sumario".to_owned(), caminho_dados("prisma.xml")]);
    assert_eq!(s.codigo, 0, "{}", s.stderr);
    assert_eq!(
        s.stdout,
        "superficie;pontos;faces;faces_invisiveis\n\
         TOPOGRAFIA;4;2;0\n\
         Rocha;4;2;0\n\
         \n\
         alinhamento;elementos;perfis_projeto;perfis_superficie;nao_suportados\n\
         Eixo;1;Greide;;\n"
    );
    assert!(s.stderr.is_empty());
}

#[test]
fn sumario_do_sintetico_traz_contagens_e_nomes() {
    let s = executar(&["sumario".to_owned(), caminho_dados("sintetico.xml")]);
    assert_eq!(s.codigo, 0, "{}", s.stderr);
    let linhas: Vec<&str> = s.stdout.lines().collect();
    // grade de 24 × 27 pontos; 23 × 26 células com 2 triângulos
    assert_eq!(linhas[1], "TOPOGRAFIA;648;1196;0");
    assert_eq!(linhas[2], "Rocha;648;1196;0");
    assert_eq!(linhas[3], "");
    assert_eq!(linhas[5], "Eixo Desvio;3;Greide;;");
}

#[test]
fn sumario_lista_varios_perfis_e_elementos_nao_suportados() {
    let xml = "<?xml version=\"1.0\"?><LandXML><Units><Metric linearUnit=\"meter\"/></Units>\
        <Alignments><Alignment name=\"A;B\"><CoordGeom>\
        <Line><Start>0 0</Start><End>0 10</End></Line>\
        <Spiral><Start>0 10</Start><End>0 20</End></Spiral></CoordGeom>\
        <Profile><ProfAlign name=\"P1\"><PVI>0 1</PVI><PVI>10 2</PVI></ProfAlign>\
        <ProfAlign name=\"P2\"><PVI>0 1</PVI><PVI>10 2</PVI></ProfAlign>\
        <ProfSurf name=\"Terreno\"/></Profile></Alignment></Alignments></LandXML>";
    let arquivo = projeto_temporario("sumario-varios", xml);
    let s = executar(&["sumario".to_owned(), arquivo.caminho.clone()]);
    assert_eq!(s.codigo, 0, "{}", s.stderr);
    // O `;` do nome vira vírgula (não quebra o CSV); listas separadas por ` | `.
    assert!(
        s.stdout.ends_with("A,B;1;P1 | P2;Terreno;Spiral\n"),
        "{}",
        s.stdout
    );
}

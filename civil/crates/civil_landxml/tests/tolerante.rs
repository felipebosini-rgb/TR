//! Leitura tolerante (`ler_tolerante`), leitura estrita (`ler`) e a regra nova do perfil
//! fora do eixo (só sem sobreposição).
// Helpers e asserts ficam fora de `#[test]`, onde o `clippy.toml` não isenta estes lints.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use civil_base::{Origem, Ponto2};
use civil_landxml::{MotivoErro, ler, ler_tolerante};

/// Eixo reta de (0,0) a (0,10): estações 0 a 10.
const RETA_10: &str = "<Line><Start>0 0</Start><End>0 10</End></Line>";
/// Eixo reta de (0,0) a (0,100): estações 0 a 100.
const RETA_100: &str = "<Line><Start>0 0</Start><End>0 100</End></Line>";

fn origem0() -> Option<Origem> {
    Some(Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap())
}

/// Arquivo sem superfície (a origem é informada) com os `Alignment` dados.
fn arquivo(alinhamentos: &str) -> String {
    format!(
        "<LandXML>\n<Units><Metric linearUnit=\"meter\"/></Units>\n\
         <Alignments>\n{alinhamentos}\n</Alignments>\n</LandXML>\n"
    )
}

/// `Alignment` com o `CoordGeom` e o `Profile` (com os `ProfAlign` já montados) dados.
fn alinhamento(nome: &str, eixo: &str, perfis: &str) -> String {
    format!(
        "<Alignment name=\"{nome}\"><CoordGeom>{eixo}</CoordGeom>\
         <Profile>{perfis}</Profile></Alignment>"
    )
}

/// `ProfAlign` com os `PVI` dados (`estação cota` cada um).
fn perfil(nome: &str, pvis: &[(&str, &str)]) -> String {
    let corpo: String = pvis
        .iter()
        .map(|(e, c)| format!("<PVI>{e} {c}</PVI>"))
        .collect();
    format!("<ProfAlign name=\"{nome}\">{corpo}</ProfAlign>")
}

/// Perfil bom e sobreposto ao eixo de 0 a 10.
fn perfil_bom(nome: &str) -> String {
    perfil(nome, &[("0", "1"), ("10", "2")])
}

fn perto(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-12
}

#[test]
fn perfil_vazio_em_outro_alinhamento_e_ignorado() {
    let texto = arquivo(&format!(
        "{}\n{}",
        alinhamento("Eixo", RETA_10, &perfil_bom("Greide")),
        alinhamento("Outro", RETA_10, &perfil("Vazio", &[])),
    ));
    let arq = ler_tolerante(&texto, origem0()).unwrap();
    assert_eq!(arq.alinhamentos.len(), 2);
    assert_eq!(arq.alinhamentos[0].perfis.len(), 1);
    assert_eq!(arq.alinhamentos[1].nome, "Outro");
    assert!(arq.alinhamentos[1].perfis.is_empty());
    assert_eq!(arq.ignorados.len(), 1);
    let ig = &arq.ignorados[0];
    assert_eq!(ig.alinhamento, "Outro");
    assert_eq!(ig.perfil.as_deref(), Some("Vazio"));
    assert!(matches!(ig.erro.motivo, MotivoErro::Geometria(_)));
    // A leitura estrita dá o mesmo erro do ignorado.
    let e = ler(&texto, origem0()).unwrap_err();
    assert_eq!(e, ig.erro);
}

#[test]
fn perfil_sem_sobreposicao_em_outro_alinhamento_e_ignorado() {
    // "Longe" fica em 5000..6000, depois do fim do eixo de 0 a 10; "Perto" sobrepõe.
    let texto = arquivo(&alinhamento(
        "Outro",
        RETA_10,
        &format!(
            "{}{}",
            perfil("Longe", &[("5000", "10"), ("6000", "12")]),
            perfil_bom("Perto"),
        ),
    ));
    let arq = ler_tolerante(&texto, origem0()).unwrap();
    assert_eq!(arq.alinhamentos[0].perfis.len(), 1);
    assert_eq!(arq.alinhamentos[0].perfis[0].nome, "Perto");
    assert_eq!(arq.ignorados.len(), 1);
    let ig = &arq.ignorados[0];
    assert_eq!(ig.alinhamento, "Outro");
    assert_eq!(ig.perfil.as_deref(), Some("Longe"));
    assert!(matches!(
        ig.erro.motivo,
        MotivoErro::PerfilForaDoEixo { .. }
    ));
    assert_eq!(ler(&texto, origem0()).unwrap_err(), ig.erro);
}

#[test]
fn perfil_que_comeca_antes_do_eixo_e_aceito() {
    // Eixo 0..100; perfil com PVI em -13,5, 50 e 100: começa antes e termina no fim do eixo.
    let texto = arquivo(&alinhamento(
        "Eixo",
        RETA_100,
        &perfil("Greide", &[("-13.5", "10"), ("50", "12"), ("100", "9")]),
    ));
    let estrita = ler(&texto, origem0()).unwrap();
    let tolerante = ler_tolerante(&texto, origem0()).unwrap();
    assert!(estrita.ignorados.is_empty());
    assert!(tolerante.ignorados.is_empty());
    let estaca = tolerante.alinhamentos[0].perfis[0]
        .perfil
        .estaca_inicial()
        .0;
    assert!(perto(estaca, -13.5), "{estaca}");
}

#[test]
fn alinhamento_com_defeito_e_ignorado_inteiro() {
    // "Ruim" tem `Spiral`, que a leitura não converte: o alinhamento inteiro é ignorado.
    let texto = arquivo(&format!(
        "{}\n{}\n{}",
        alinhamento("Eixo", RETA_10, &perfil_bom("Greide")),
        alinhamento("Ruim", "<Spiral/>", ""),
        alinhamento("Outro", RETA_10, &perfil_bom("Greide2")),
    ));
    let arq = ler_tolerante(&texto, origem0()).unwrap();
    let nomes: Vec<&str> = arq.alinhamentos.iter().map(|a| a.nome.as_str()).collect();
    assert_eq!(nomes, ["Eixo", "Outro"]);
    assert_eq!(arq.ignorados.len(), 1);
    let ig = &arq.ignorados[0];
    assert_eq!(ig.alinhamento, "Ruim");
    assert_eq!(ig.perfil, None);
    assert!(matches!(
        ig.erro.motivo,
        MotivoErro::ElementoNaoSuportado { .. }
    ));
    assert_eq!(ler(&texto, origem0()).unwrap_err(), ig.erro);
}

#[test]
fn dois_perfis_com_defeito_no_mesmo_alinhamento_ficam_na_ordem_do_arquivo() {
    // Dois perfis vazios no "Eixo" e um bom no meio: o tolerante lista os dois na ordem do
    // arquivo; o estrito devolve o primeiro.
    let texto = arquivo(&alinhamento(
        "Eixo",
        RETA_10,
        &format!(
            "{}{}{}",
            perfil("Vazio1", &[]),
            perfil_bom("Greide"),
            perfil("Vazio2", &[]),
        ),
    ));
    let arq = ler_tolerante(&texto, origem0()).unwrap();
    assert_eq!(arq.alinhamentos[0].perfis.len(), 1);
    assert_eq!(arq.alinhamentos[0].perfis[0].nome, "Greide");
    let nomes: Vec<(&str, Option<&str>)> = arq
        .ignorados
        .iter()
        .map(|ig| (ig.alinhamento.as_str(), ig.perfil.as_deref()))
        .collect();
    assert_eq!(nomes, [("Eixo", Some("Vazio1")), ("Eixo", Some("Vazio2"))]);
    let e = ler(&texto, origem0()).unwrap_err();
    assert_eq!(e, arq.ignorados[0].erro);
}

#[test]
fn superficie_com_defeito_continua_fatal_no_tolerante() {
    // Três pontos colineares: a TIN fica vazia e o arquivo inteiro é recusado.
    let texto = "<LandXML>\n<Units><Metric linearUnit=\"meter\"/></Units>\n\
        <Surfaces><Surface name=\"S\"><Definition><Pnts>\n\
        <P id=\"1\">0 0 1</P><P id=\"2\">0 1 1</P><P id=\"3\">0 2 1</P>\n\
        </Pnts><Faces><F>1 2 3</F></Faces></Definition></Surface></Surfaces>\n\
        </LandXML>\n";
    let e_tol = ler_tolerante(texto, origem0()).unwrap_err();
    let e_est = ler(texto, origem0()).unwrap_err();
    assert!(matches!(e_tol.motivo, MotivoErro::Geometria(_)));
    assert_eq!(e_tol, e_est);
}

#[test]
fn ler_estrito_da_o_primeiro_erro_na_ordem_do_arquivo() {
    // "Primeiro" tem perfil vazio (erro de perfil); "Segundo" tem `Spiral` (erro do eixo).
    // O estrito devolve o do "Primeiro", que vem antes no arquivo.
    let texto = arquivo(&format!(
        "{}\n{}",
        alinhamento("Primeiro", RETA_10, &perfil("Vazio", &[])),
        alinhamento("Segundo", "<Spiral/>", ""),
    ));
    let e = ler(&texto, origem0()).unwrap_err();
    let arq = ler_tolerante(&texto, origem0()).unwrap();
    assert_eq!(arq.ignorados.len(), 2);
    assert_eq!(arq.ignorados[0].alinhamento, "Primeiro");
    assert_eq!(arq.ignorados[0].perfil.as_deref(), Some("Vazio"));
    assert_eq!(arq.ignorados[1].alinhamento, "Segundo");
    assert_eq!(arq.ignorados[1].perfil, None);
    assert_eq!(e, arq.ignorados[0].erro);
}

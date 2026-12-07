//! Leitura do arquivo mínimo: coordenadas, TIN, eixo, perfil, origem e sumário.
// As funções auxiliares ficam fora de `#[test]`, onde o `clippy.toml` não isenta estes lints.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

mod comum;

use civil_alinhamento::{Eixo, Perfil};
use civil_base::{Estaca, Ponto2, tol};
use civil_landxml::{AlinhamentoSumario, ArquivoLandXml, ler, sumario};
use civil_superficie::Superficie;
use comum::{NS_11, NS_12, RAIO, SEM_NS, comprimento_eixo, confere, confere_ponto, minimo};

const E0: f64 = 2000.0;
const N0: f64 = 1000.0;

fn ler_minimo(ns: &str, n0: f64, e0: f64) -> ArquivoLandXml {
    ler(&minimo(ns, n0, e0), None).unwrap()
}

/// Cota da TIN no ponto local (x, y).
fn cota_local(a: &ArquivoLandXml, x: f64, y: f64) -> f64 {
    a.superficies[0].tin.cota(Ponto2::novo(x, y)).unwrap()
}

#[test]
fn origem_e_cotas_da_tin_com_leste_em_x() {
    let a = ler_minimo(NS_12, N0, E0);
    // Origem automática: canto inferior esquerdo dos pontos, x = leste, y = norte.
    confere_ponto(a.origem.ponto(), E0, N0, "origem");
    assert_eq!(a.superficies.len(), 1);
    let s = &a.superficies[0];
    assert_eq!(s.nome, "TOPO");
    // A face invisível foi pulada: só os 2 triângulos visíveis, sem avisos.
    assert_eq!(s.tin.numero_de_triangulos(), 2);
    assert_eq!(s.avisos.faces_com_indice_inexistente, 0);
    assert_eq!(s.avisos.triangulos_degenerados, 0);
    assert_eq!(s.avisos.faces_reorientadas, 0);
    // Triângulo 2 (y > x): z = 100 - x + 3 y. Se leste e norte estivessem trocados, o
    // ponto (2, 8) cairia no triângulo 1 e daria 110.
    confere(cota_local(&a, 2.0, 8.0), 122.0, "cota (2, 8)");
    // Triângulo 1 (y < x): z = 100 + x + y.
    confere(cota_local(&a, 8.0, 2.0), 110.0, "cota (8, 2)");
    confere(cota_local(&a, 10.0, 0.0), 110.0, "vértice leste");
    confere(cota_local(&a, 0.0, 10.0), 130.0, "vértice norte");
    // Consulta com ponto global, pela origem da TIN.
    let g = Ponto2::novo(E0 + 2.0, N0 + 8.0);
    let local = s.tin.origem().para_local2(g);
    confere(s.tin.cota(local).unwrap(), 122.0, "cota global");
}

#[test]
fn eixo_horario_em_coordenadas_locais() {
    let a = ler_minimo(NS_12, N0, E0);
    let cw = &a.alinhamentos[0];
    assert_eq!(cw.nome, "Eixo CW");
    assert!(cw.avisos.is_empty());
    let eixo = &cw.eixo;
    confere(eixo.comprimento(), comprimento_eixo(), "comprimento");
    confere(eixo.estaca_inicial().0, 1000.0, "estaca inicial");
    // Reta para leste: x cresce com a estaca, y fica em 0.
    let p = eixo.ponto(Estaca(1030.0)).unwrap();
    confere_ponto(p.ponto, 30.0, 0.0, "ponto na reta");
    assert!(tol::igual_angulo(p.azimute, std::f64::consts::FRAC_PI_2));
    // Meio do arco horário: 45 graus a partir do topo do círculo (centro em (50, -20)).
    let meio = 1050.0 + std::f64::consts::FRAC_PI_2 * RAIO / 2.0;
    let d = RAIO * std::f64::consts::FRAC_1_SQRT_2;
    let p = eixo.ponto(Estaca(meio)).unwrap();
    confere_ponto(p.ponto, 50.0 + d, -20.0 + d, "meio do arco cw");
    // Fim do arco: (70, -20), seguindo para o sul (azimute π).
    let p = eixo.ponto(eixo.estaca_final()).unwrap();
    confere_ponto(p.ponto, 70.0, -20.0, "fim do arco cw");
    assert!(tol::igual_angulo(p.azimute, std::f64::consts::PI));
}

#[test]
fn eixo_anti_horario_em_coordenadas_locais() {
    let a = ler_minimo(NS_12, N0, E0);
    let ccw = &a.alinhamentos[1];
    assert_eq!(ccw.nome, "Eixo CCW");
    let eixo = &ccw.eixo;
    // Sem staStart: estaca inicial 0.
    confere(eixo.estaca_inicial().0, 0.0, "estaca inicial");
    confere(eixo.comprimento(), comprimento_eixo(), "comprimento");
    let meio = 50.0 + std::f64::consts::FRAC_PI_2 * RAIO / 2.0;
    let d = RAIO * std::f64::consts::FRAC_1_SQRT_2;
    let p = eixo.ponto(Estaca(meio)).unwrap();
    // Centro em (50, 20): 45 graus a partir da base do círculo.
    confere_ponto(p.ponto, 50.0 + d, 20.0 - d, "meio do arco ccw");
    let p = eixo.ponto(eixo.estaca_final()).unwrap();
    confere_ponto(p.ponto, 70.0, 20.0, "fim do arco ccw");
    // Segue para o norte (azimute 0).
    assert!(
        tol::igual_angulo(p.azimute, 0.0) || tol::igual_angulo(p.azimute, std::f64::consts::TAU)
    );
}

#[test]
fn perfil_de_projeto_com_parabola() {
    let a = ler_minimo(NS_12, N0, E0);
    assert!(a.alinhamentos[1].perfis.is_empty());
    let perfis = &a.alinhamentos[0].perfis;
    assert_eq!(perfis.len(), 1, "o ProfSurf não é lido");
    assert_eq!(perfis[0].nome, "Greide");
    let pf = &perfis[0].perfil;
    // Estações absolutas: o primeiro PVI está na estaca inicial do eixo, 1000.
    confere(pf.cota(Estaca(1000.0)).unwrap(), 100.0, "cota em 1000");
    confere(pf.cota(Estaca(1020.0)).unwrap(), 102.0, "cota em 1020");
    // No PIV da parábola de 20 m: 104 + (g2 - g1) * L / 8 = 104 - 0,25 * 20 / 8.
    confere(pf.cota(Estaca(1040.0)).unwrap(), 103.375, "cota no PIV");
    confere(pf.cota(Estaca(1060.0)).unwrap(), 101.0, "cota em 1060");
    confere(pf.cota(Estaca(1080.0)).unwrap(), 98.0, "cota em 1080");
    assert!(pf.cota(Estaca(1081.0)).is_none());
    assert_eq!(pf.curvas().len(), 1);
}

#[test]
fn origem_informada_e_usada() {
    let o = civil_base::Origem::nova(Ponto2::novo(E0 - 5.0, N0 - 5.0)).unwrap();
    let a = ler(&minimo(NS_12, N0, E0), Some(o)).unwrap();
    confere_ponto(a.origem.ponto(), E0 - 5.0, N0 - 5.0, "origem informada");
    // Tudo deslocado de (5, 5) em relação à origem automática.
    confere(cota_local(&a, 7.0, 13.0), 122.0, "cota");
    let p = a.alinhamentos[0].eixo.ponto(Estaca(1030.0)).unwrap();
    confere_ponto(p.ponto, 35.0, 5.0, "ponto do eixo");
}

#[test]
fn origem_informada_sem_superficie_e_aceita() {
    let texto = "<LandXML><Units><Metric linearUnit=\"meter\"/></Units>\
        <Alignments><Alignment name=\"A\"><CoordGeom><Line>\
        <Start>10 20</Start><End>10 30</End></Line></CoordGeom></Alignment></Alignments></LandXML>";
    let o = civil_base::Origem::nova(Ponto2::novo(20.0, 10.0)).unwrap();
    let a = ler(texto, Some(o)).unwrap();
    assert!(a.superficies.is_empty());
    confere_ponto(a.origem.ponto(), 20.0, 10.0, "origem");
    let eixo = &a.alinhamentos[0].eixo;
    confere(eixo.comprimento(), 10.0, "comprimento");
    // "norte leste" = "10 20" -> (x 20, y 10) -> local (0, 0).
    confere_ponto(eixo.ponto(Estaca(0.0)).unwrap().ponto, 0.0, 0.0, "início");
    confere_ponto(eixo.ponto(Estaca(10.0)).unwrap().ponto, 10.0, 0.0, "fim");
}

#[test]
fn ponto_de_planta_aceita_dois_ou_tres_numeros() {
    let texto = "<LandXML><Units><Metric linearUnit=\"meter\"/></Units>\
        <Alignments><Alignment name=\"A\"><CoordGeom><Line>\
        <Start>0 0 55.5</Start><End>0 10</End></Line></CoordGeom></Alignment></Alignments></LandXML>";
    let o = civil_base::Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap();
    let a = ler(texto, Some(o)).unwrap();
    confere(a.alinhamentos[0].eixo.comprimento(), 10.0, "comprimento");
}

#[test]
fn namespaces_diferentes_leem_igual() {
    let base = ler_minimo(NS_12, N0, E0);
    for ns in [NS_11, SEM_NS] {
        let a = ler_minimo(ns, N0, E0);
        assert_eq!(a.superficies.len(), 1);
        assert_eq!(a.alinhamentos.len(), 2);
        confere(
            cota_local(&a, 2.0, 8.0),
            cota_local(&base, 2.0, 8.0),
            "cota",
        );
        confere(
            a.alinhamentos[0].eixo.comprimento(),
            base.alinhamentos[0].eixo.comprimento(),
            "comprimento",
        );
        assert_eq!(a.alinhamentos[0].perfis.len(), 1);
    }
}

#[test]
fn prefixo_de_namespace_tambem_serve() {
    let texto = "<lx:LandXML xmlns:lx=\"http://www.landxml.org/schema/LandXML-1.2\">\
        <lx:Units><lx:Metric linearUnit=\"meter\"/></lx:Units>\
        <lx:Surfaces><lx:Surface name=\"S\"><lx:Definition><lx:Pnts>\
        <lx:P id=\"1\">0 0 1</lx:P><lx:P id=\"2\">0 10 1</lx:P><lx:P id=\"3\">10 0 1</lx:P>\
        </lx:Pnts><lx:Faces><lx:F>1 2 3</lx:F></lx:Faces></lx:Definition></lx:Surface></lx:Surfaces>\
        </lx:LandXML>";
    let a = ler(texto, None).unwrap();
    assert_eq!(a.superficies[0].tin.numero_de_triangulos(), 1);
}

#[test]
fn invariante_ao_deslocamento_de_coordenadas() {
    let perto = ler_minimo(NS_12, N0, E0);
    let longe = ler_minimo(NS_12, N0 + 7_000_000.0, E0 + 500_000.0);
    confere_ponto(
        longe.origem.ponto(),
        E0 + 500_000.0,
        N0 + 7_000_000.0,
        "origem deslocada",
    );
    for (x, y) in [(2.0, 8.0), (8.0, 2.0), (5.0, 5.0), (0.0, 10.0), (9.5, 0.5)] {
        confere(
            cota_local(&longe, x, y),
            cota_local(&perto, x, y),
            "cota da TIN",
        );
    }
    for k in 0..2 {
        let (ep, el) = (&perto.alinhamentos[k].eixo, &longe.alinhamentos[k].eixo);
        confere(el.comprimento(), ep.comprimento(), "comprimento do eixo");
        let (e0, e1) = (ep.estaca_inicial().0, ep.estaca_final().0);
        for f in [0.0, 0.1, 0.35, 0.5, 0.8, 1.0] {
            let est = Estaca(e0 + f * (e1 - e0));
            let (pp, pl) = (ep.ponto(est).unwrap(), el.ponto(est).unwrap());
            confere_ponto(pl.ponto, pp.ponto.x, pp.ponto.y, "ponto local do eixo");
            assert!(tol::igual_angulo(pl.azimute, pp.azimute));
        }
    }
    let (pp, pl) = (
        &perto.alinhamentos[0].perfis[0].perfil,
        &longe.alinhamentos[0].perfis[0].perfil,
    );
    for est in [1000.0, 1025.0, 1040.0, 1070.0] {
        confere(
            pl.cota(Estaca(est)).unwrap(),
            pp.cota(Estaca(est)).unwrap(),
            "cota do perfil",
        );
    }
}

#[test]
fn face_com_id_inexistente_e_aviso_da_tin() {
    let texto = minimo(NS_12, N0, E0).replace("<F>1 3 4</F>", "<F>1 3 99</F>");
    let a = ler(&texto, None).unwrap();
    let s = &a.superficies[0];
    assert_eq!(s.avisos.faces_com_indice_inexistente, 1);
    assert_eq!(s.tin.numero_de_triangulos(), 1);
}

#[test]
fn ids_de_ponto_valem_por_superficie() {
    let texto = "<LandXML><Units><Metric linearUnit=\"meter\"/></Units><Surfaces>\
        <Surface name=\"A\"><Definition><Pnts><P id=\"1\">0 0 1</P><P id=\"2\">0 10 1</P>\
        <P id=\"3\">10 0 1</P></Pnts><Faces><F>1 2 3</F></Faces></Definition></Surface>\
        <Surface name=\"B\"><Definition><Pnts><P id=\"3\">100 100 5</P><P id=\"2\">100 110 5</P>\
        <P id=\"1\">110 100 5</P></Pnts><Faces><F>1 2 3</F></Faces></Definition></Surface>\
        </Surfaces></LandXML>";
    let a = ler(texto, None).unwrap();
    assert_eq!(a.superficies.len(), 2);
    // A origem é da primeira superfície; a segunda fica a 100 m dela.
    confere_ponto(a.origem.ponto(), 0.0, 0.0, "origem");
    let b = &a.superficies[1].tin;
    confere(
        b.cota(Ponto2::novo(101.0, 101.0)).unwrap(),
        5.0,
        "cota de B",
    );
    assert!(
        a.superficies[0]
            .tin
            .cota(Ponto2::novo(101.0, 101.0))
            .is_none()
    );
}

#[test]
fn face_invisivel_nao_e_lida() {
    let texto = minimo(NS_12, N0, E0).replace("<F i=\"1\">1 2 4</F>", "<F i=\"1\">lixo</F>");
    let a = ler(&texto, None).unwrap();
    assert_eq!(a.superficies[0].tin.numero_de_triangulos(), 2);
}

#[test]
fn sumario_do_arquivo_minimo() {
    let s = sumario(&minimo(NS_12, N0, E0)).unwrap();
    assert_eq!(s.superficies.len(), 1);
    assert_eq!(s.superficies[0].nome, "TOPO");
    assert_eq!(s.superficies[0].pontos, 4);
    assert_eq!(s.superficies[0].faces, 2);
    assert_eq!(s.superficies[0].faces_invisiveis, 1);
    assert_eq!(
        s.alinhamentos,
        vec![
            AlinhamentoSumario {
                nome: "Eixo CW".to_owned(),
                elementos: 2,
                perfis_projeto: vec!["Greide".to_owned()],
                perfis_superficie: vec!["Terreno".to_owned()],
                elementos_nao_suportados: vec![],
            },
            AlinhamentoSumario {
                nome: "Eixo CCW".to_owned(),
                elementos: 2,
                perfis_projeto: vec![],
                perfis_superficie: vec![],
                elementos_nao_suportados: vec![],
            },
        ]
    );
}

#[test]
fn sumario_aponta_elemento_nao_suportado_sem_falhar() {
    let texto = minimo(NS_12, N0, E0).replace(
        "</CoordGeom><Profile",
        "<Spiral/><StaEquation/></CoordGeom><Profile",
    );
    let s = sumario(&texto).unwrap();
    assert_eq!(s.alinhamentos[0].elementos, 2);
    assert_eq!(
        s.alinhamentos[0].elementos_nao_suportados,
        ["Spiral", "StaEquation"]
    );
    assert!(ler(&texto, None).is_err());
}

#[test]
fn entradas_truncadas_ou_estranhas_nao_dao_panico() {
    let texto = minimo(NS_12, N0, E0);
    for i in 0..=texto.len() {
        if let Some(prefixo) = texto.get(..i) {
            let _ = ler(prefixo, None);
            let _ = sumario(prefixo);
        }
    }
    for lixo in [
        "",
        " ",
        "<",
        "<a",
        "<a/>",
        "\u{0}",
        "<?xml?>",
        "<a>&x;</a>",
        "é\u{301}",
    ] {
        assert!(ler(lixo, None).is_err());
        assert!(sumario(lixo).is_err());
    }
}

/// Arquivo com uma superfície de 4 pontos (um por `P`), em metros.
fn superficie_em(pnts_e_faces: &str) -> String {
    format!(
        "<LandXML><Units><Metric linearUnit=\"meter\"/></Units><Surfaces>\
         <Surface name=\"S\"><Definition>{pnts_e_faces}</Definition></Surface></Surfaces></LandXML>"
    )
}

#[test]
fn varios_pnts_e_faces_na_mesma_definicao_sao_todos_lidos() {
    let texto = superficie_em(
        "<Pnts><P id=\"1\">0 0 1</P><P id=\"2\">0 10 2</P></Pnts>\
         <Pnts><P id=\"3\">10 10 3</P><P id=\"4\">10 0 4</P></Pnts>\
         <Faces><F>1 2 3</F></Faces><Faces><F>1 3 4</F><F i=\"1\">1 2 4</F></Faces>",
    );
    // O segundo `Faces` cita ponto do segundo `Pnts`: ids valem por superfície.
    let a = ler(&texto, None).unwrap();
    assert_eq!(a.superficies[0].tin.numero_de_triangulos(), 2);
    assert_eq!(a.superficies[0].avisos.faces_com_indice_inexistente, 0);
    let s = sumario(&texto).unwrap();
    assert_eq!(s.superficies[0].pontos, 4);
    assert_eq!(s.superficies[0].faces, 2);
    assert_eq!(s.superficies[0].faces_invisiveis, 1);
}

#[test]
fn id_repetido_entre_dois_pnts_da_mesma_superficie_e_erro() {
    let texto = superficie_em(
        "<Pnts><P id=\"1\">0 0 1</P></Pnts><Pnts><P id=\"1\">0 10 1</P></Pnts>\
         <Faces><F>1 1 1</F></Faces>",
    );
    let e = ler(&texto, None).unwrap_err();
    assert_eq!(
        e.motivo,
        civil_landxml::MotivoErro::IdDuplicado("1".to_owned())
    );
}

#[test]
fn origem_automatica_e_o_canto_minimo_e_nao_o_primeiro_ponto() {
    // O primeiro P (norte 1005, leste 2005) não é o mínimo em x nem em y: o mínimo em
    // leste (2000) está no P3 e o mínimo em norte (1000) está no P2.
    let texto = superficie_em(
        "<Pnts><P id=\"1\">1005 2005 1</P><P id=\"2\">1000 2010 2</P>\
         <P id=\"3\">1010 2000 3</P><P id=\"4\">1010 2010 4</P></Pnts>\
         <Faces><F>1 2 4</F><F>1 4 3</F></Faces>",
    );
    let a = ler(&texto, None).unwrap();
    confere_ponto(a.origem.ponto(), 2000.0, 1000.0, "canto mínimo");
}

#[test]
fn face_com_i_true_ou_com_espacos_e_invisivel() {
    for valor in ["true", " 1 ", " true "] {
        let texto = superficie_em(&format!(
            "<Pnts><P id=\"1\">0 0 1</P><P id=\"2\">0 10 2</P><P id=\"3\">10 10 3</P>\
             <P id=\"4\">10 0 4</P></Pnts><Faces><F>1 2 3</F><F i=\"{valor}\">lixo</F></Faces>"
        ));
        let a = ler(&texto, None).unwrap();
        assert_eq!(a.superficies[0].tin.numero_de_triangulos(), 1, "{valor:?}");
        let s = sumario(&texto).unwrap();
        assert_eq!(s.superficies[0].faces, 1, "{valor:?}");
        assert_eq!(s.superficies[0].faces_invisiveis, 1, "{valor:?}");
    }
    // `i="0"` e `i="false"` são faces visíveis.
    let texto = superficie_em(
        "<Pnts><P id=\"1\">0 0 1</P><P id=\"2\">0 10 2</P><P id=\"3\">10 10 3</P></Pnts>\
         <Faces><F i=\"0\">1 2 3</F></Faces>",
    );
    assert_eq!(sumario(&texto).unwrap().superficies[0].faces, 1);
}

/// Alinhamento "A" (reta de 10 m, estaca inicial 0) com `perfil` dentro de `Profile`.
fn alinhamento_com_profile(perfil: &str) -> String {
    format!(
        "<LandXML><Units><Metric linearUnit=\"meter\"/></Units><Alignments>\
         <Alignment name=\"A\"><CoordGeom><Line><Start>0 0</Start><End>0 10</End></Line></CoordGeom>\
         <Profile>{perfil}</Profile></Alignment></Alignments></LandXML>"
    )
}

#[test]
fn sumario_acusa_curva_vertical_so_em_profalign() {
    let com_curva = |nome: &str| {
        format!(
            "<ProfAlign name=\"G\"><PVI>0 1</PVI><{nome} length=\"2\">5 2</{nome}>\
             <PVI>10 1</PVI></ProfAlign>"
        )
    };
    for nome in ["CircCurve", "UnsymParaCurve"] {
        let texto = alinhamento_com_profile(&com_curva(nome));
        let s = sumario(&texto).unwrap();
        assert_eq!(s.alinhamentos[0].elementos_nao_suportados, [nome]);
        assert!(ler(&texto, origem_zero()).is_err(), "{nome}");
        // Em `ProfSurf` a leitura ignora, e o sumário também.
        let texto = alinhamento_com_profile(&format!(
            "<ProfSurf name=\"T\"><PntList2D>0 1 10 1</PntList2D><{nome}>5 2</{nome}></ProfSurf>"
        ));
        let s = sumario(&texto).unwrap();
        assert!(
            s.alinhamentos[0].elementos_nao_suportados.is_empty(),
            "{nome}"
        );
        assert!(ler(&texto, origem_zero()).is_ok(), "{nome}");
    }
}

fn origem_zero() -> Option<civil_base::Origem> {
    Some(civil_base::Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap())
}

#[test]
fn sumario_acusa_equacao_de_estaca_em_qualquer_lugar() {
    let texto =
        alinhamento_com_profile("<ProfSurf name=\"T\"><StaEquation staAhead=\"1\"/></ProfSurf>");
    let s = sumario(&texto).unwrap();
    assert_eq!(s.alinhamentos[0].elementos_nao_suportados, ["StaEquation"]);
    assert!(ler(&texto, origem_zero()).is_err());
}

#[test]
fn sumario_acusa_coordgeom_ausente_ou_repetido() {
    let sem = "<LandXML><Units><Metric linearUnit=\"meter\"/></Units><Alignments>\
               <Alignment name=\"A\"/></Alignments></LandXML>";
    let s = sumario(sem).unwrap();
    assert_eq!(s.alinhamentos[0].elementos_nao_suportados, ["CoordGeom"]);
    assert!(ler(sem, origem_zero()).is_err());
    let dois = "<LandXML><Units><Metric linearUnit=\"meter\"/></Units><Alignments>\
                <Alignment name=\"A\"><CoordGeom><Line><Start>0 0</Start><End>0 10</End></Line>\
                </CoordGeom><CoordGeom/></Alignment></Alignments></LandXML>";
    let s = sumario(dois).unwrap();
    assert_eq!(s.alinhamentos[0].elementos, 1);
    assert_eq!(s.alinhamentos[0].elementos_nao_suportados, ["CoordGeom"]);
    assert!(ler(dois, origem_zero()).is_err());
    // Arquivo completo e válido não acusa nada.
    let ok = sumario(&minimo(NS_12, N0, E0)).unwrap();
    assert!(
        ok.alinhamentos
            .iter()
            .all(|a| a.elementos_nao_suportados.is_empty())
    );
}

/// Gerador congruencial para os arquivos de retas colineares.
struct Lcg(u64);

impl Lcg {
    fn proximo(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        // 53 bits altos: exato em f64.
        (self.0 >> 11) as f64 / (1_u64 << 53) as f64
    }
}

/// Arquivo com 15 retas colineares (coordenadas com `casas` decimais) e perfil de 0 até a
/// estaca nominal do fim (soma dos comprimentos reais, antes do arredondamento).
fn quinze_retas(casas: usize, semente: u64) -> String {
    let mut g = Lcg(semente);
    let (mut norte, mut leste) = (7_023_400.123_456_789_f64, 512_300.987_654_321_f64);
    let mut azimute = 0.7_f64;
    let mut linhas = String::new();
    let mut total = 0.0;
    for _ in 0..15 {
        azimute += (g.proximo() - 0.5) * 1e-12;
        let l = 30.0 + g.proximo() * 70.0;
        let (n2, e2) = (norte + l * azimute.cos(), leste + l * azimute.sin());
        linhas.push_str(&format!(
            "<Line><Start>{norte:.casas$} {leste:.casas$}</Start>\
             <End>{n2:.casas$} {e2:.casas$}</End></Line>"
        ));
        total += l;
        (norte, leste) = (n2, e2);
    }
    format!(
        "<LandXML><Units><Metric linearUnit=\"meter\"/></Units><Alignments>\
         <Alignment name=\"A\" staStart=\"0\"><CoordGeom>{linhas}</CoordGeom><Profile>\
         <ProfAlign name=\"G\"><PVI>0 100</PVI><PVI>{total:.casas$} 101</PVI></ProfAlign>\
         </Profile></Alignment></Alignments><Surfaces><Surface name=\"S\"><Definition><Pnts>\
         <P id=\"1\">7023400 512300 1</P><P id=\"2\">7023400 512310 1</P>\
         <P id=\"3\">7023410 512300 1</P></Pnts><Faces><F>1 2 3</F></Faces></Definition>\
         </Surface></Surfaces></LandXML>"
    )
}

#[test]
fn perfil_ate_a_estaca_nominal_do_fim_le_com_coordenadas_arredondadas() {
    // Antes: o erro de arredondamento soma ao longo das retas e o fim era recusado
    // (9/50 com 4 casas, 15/50 com 3 casas).
    for casas in [6_usize, 4, 3] {
        for semente in 0..50_u64 {
            let r = ler(&quinze_retas(casas, semente), None);
            assert!(r.is_ok(), "casas={casas} semente={semente}: {:?}", r.err());
        }
    }
}

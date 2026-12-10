//! Gabarito do Civil 3D (E5): o eixo `EIXO_DESVIO_1º_FASE` e o perfil `DESVIO FASE 1` do
//! LandXML real são lidos, escritos de volta e comparados com os atributos que o próprio
//! Civil 3D gravou. O arquivo fica fora do git: o caminho vem da variável
//! `TRSUL_GABARITO_C2`; sem ela, o teste é pulado.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use civil_landxml::{
    AlinhamentoExportado, Carimbo, Exportacao, PerfilExportado, escrever, ler_tolerante,
};

const EIXO: &str = "EIXO_DESVIO_1º_FASE";
const PERFIL: &str = "DESVIO FASE 1";

fn atributo_f64(n: roxmltree::Node<'_, '_>, nome: &str) -> f64 {
    n.attribute(nome).unwrap().trim().parse().unwrap()
}

/// Números de um texto de `Start`, `End` ou `Center` ("norte leste").
fn numeros(n: roxmltree::Node<'_, '_>) -> Vec<f64> {
    n.text()
        .unwrap_or("")
        .split_whitespace()
        .map(|t| t.parse::<f64>().unwrap())
        .collect()
}

fn filhos_de<'a, 'i>(n: roxmltree::Node<'a, 'i>) -> Vec<roxmltree::Node<'a, 'i>> {
    n.children().filter(roxmltree::Node::is_element).collect()
}

fn alinhamento<'a, 'i>(doc: &'a roxmltree::Document<'i>, nome: &str) -> roxmltree::Node<'a, 'i> {
    doc.descendants()
        .find(|n| n.has_tag_name("Alignment") && n.attribute("name") == Some(nome))
        .unwrap()
}

#[test]
fn eixo_e_perfil_do_desvio_batem_com_o_civil_3d() {
    let Some(caminho) = std::env::var_os("TRSUL_GABARITO_C2") else {
        eprintln!("pulado: TRSUL_GABARITO_C2 ausente");
        return;
    };
    let original = std::fs::read_to_string(&caminho).unwrap();
    let lido = ler_tolerante(&original, None).unwrap();
    let al = lido
        .alinhamentos
        .iter()
        .find(|a| a.nome == EIXO)
        .expect("alinhamento do desvio");
    let pf = al
        .perfis
        .iter()
        .find(|p| p.nome == PERFIL)
        .expect("perfil do desvio");
    let escrito = escrever(&Exportacao {
        origem: lido.origem,
        projeto: "gabarito",
        carimbo: Carimbo::de_segundos_unix(0),
        superficies: vec![],
        alinhamentos: vec![AlinhamentoExportado {
            nome: EIXO,
            eixo: &al.eixo,
            perfil: Some(PerfilExportado {
                nome: PERFIL,
                perfil: &pf.perfil,
            }),
        }],
    })
    .unwrap();

    let doc_o = roxmltree::Document::parse(&original).unwrap();
    let doc_e = roxmltree::Document::parse(&escrito).unwrap();
    let al_o = alinhamento(&doc_o, EIXO);
    let al_e = alinhamento(&doc_e, EIXO);

    // Alinhamento: comprimento e estaca inicial
    let (len_o, len_e) = (atributo_f64(al_o, "length"), atributo_f64(al_e, "length"));
    let (sta_o, sta_e) = (
        atributo_f64(al_o, "staStart"),
        atributo_f64(al_e, "staStart"),
    );
    let max_alinhamento = (len_o - len_e).abs().max((sta_o - sta_e).abs());
    assert!(
        max_alinhamento <= 1e-6,
        "alinhamento: {len_o} x {len_e}; {sta_o} x {sta_e}"
    );

    // CoordGeom: mesma sequência de elementos
    let cg_o = filhos_de(
        al_o.descendants()
            .find(|n| n.has_tag_name("CoordGeom"))
            .unwrap(),
    );
    let cg_e = filhos_de(
        al_e.descendants()
            .find(|n| n.has_tag_name("CoordGeom"))
            .unwrap(),
    );
    assert_eq!(cg_o.len(), cg_e.len(), "número de elementos");
    let (mut n_linhas, mut n_curvas) = (0, 0);
    let (mut max_len, mut max_dir, mut max_raio, mut max_ponto) =
        (0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64);
    for (o, e) in cg_o.iter().zip(&cg_e) {
        let tag = o.tag_name().name();
        assert_eq!(tag, e.tag_name().name());
        let d_len = (atributo_f64(*o, "length") - atributo_f64(*e, "length")).abs();
        max_len = max_len.max(d_len);
        assert!(d_len <= 1e-6, "{tag}: length difere em {d_len}");
        if tag == "Line" {
            n_linhas += 1;
            let d_dir = (atributo_f64(*o, "dir") - atributo_f64(*e, "dir")).abs();
            max_dir = max_dir.max(d_dir);
            assert!(d_dir <= 1e-6, "Line: dir difere em {d_dir} grau");
        } else {
            n_curvas += 1;
            assert_eq!(o.attribute("rot"), e.attribute("rot"), "Curve: rot");
            let d_raio = (atributo_f64(*o, "radius") - atributo_f64(*e, "radius")).abs();
            max_raio = max_raio.max(d_raio);
            assert!(d_raio <= 1e-6, "Curve: radius difere em {d_raio}");
        }
        let pontos = if tag == "Line" {
            vec!["Start", "End"]
        } else {
            vec!["Start", "Center", "End"]
        };
        for nome in pontos {
            let po = numeros(o.children().find(|n| n.has_tag_name(nome)).unwrap());
            let pe = numeros(e.children().find(|n| n.has_tag_name(nome)).unwrap());
            assert_eq!(po.len(), pe.len(), "{tag}/{nome}: quantidade de números");
            for (a, b) in po.iter().zip(&pe) {
                let d = (a - b).abs();
                max_ponto = max_ponto.max(d);
                assert!(d <= 1e-6, "{tag}/{nome}: {a} difere de {b} em {d} m");
            }
        }
    }
    eprintln!(
        "gabarito C2: {n_linhas} Line, {n_curvas} Curve; máximos: length {max_len:e} m, \
         dir {max_dir:e} grau, radius {max_raio:e} m, pontos {max_ponto:e} m, \
         alinhamento {max_alinhamento:e}"
    );

    // Perfil: PVI e ParaCurve na ordem, números a até 1e-9
    let prof_o = al_o
        .descendants()
        .find(|n| n.has_tag_name("ProfAlign") && n.attribute("name") == Some(PERFIL))
        .unwrap();
    let prof_e = al_e
        .descendants()
        .find(|n| n.has_tag_name("ProfAlign") && n.attribute("name") == Some(PERFIL))
        .unwrap();
    let (pv_o, pv_e) = (filhos_de(prof_o), filhos_de(prof_e));
    assert_eq!(pv_o.len(), pv_e.len(), "PIVs");
    let mut max_pvi = 0.0_f64;
    for (o, e) in pv_o.iter().zip(&pv_e) {
        assert_eq!(o.tag_name().name(), e.tag_name().name(), "tipo do PIV");
        let (no, ne) = (numeros(*o), numeros(*e));
        assert_eq!(no.len(), ne.len());
        for (a, b) in no.iter().zip(&ne) {
            let d = (a - b).abs();
            max_pvi = max_pvi.max(d);
            assert!(d <= 1e-9, "{}: {a} difere de {b}", o.tag_name().name());
        }
    }
    eprintln!(
        "gabarito C2: perfil com {} PIV(s); máximo {max_pvi:e} (estação e cota)",
        pv_o.len()
    );
}

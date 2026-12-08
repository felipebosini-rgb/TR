//! Erros de leitura, com linha e coluna conferidas.
// As funções auxiliares ficam fora de `#[test]`, onde o `clippy.toml` não isenta estes lints.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

mod comum;

use civil_base::{Degeneracao, ErroCivil, Invalida, Origem, Ponto2};
use civil_landxml::{ErroLandXml, LIMITE_BYTES, MotivoErro, ler, sumario};
use comum::{NS_12, minimo};

/// Documento com unidade em metros: `<LandXML>` na linha 1, `Units` na 2, corpo na 3.
fn doc(corpo: &str) -> String {
    format!("<LandXML>\n<Units><Metric linearUnit=\"meter\"/></Units>\n{corpo}\n</LandXML>\n")
}

fn origem0() -> Option<Origem> {
    Some(Origem::nova(Ponto2::novo(0.0, 0.0)).unwrap())
}

/// Lê e exige erro.
fn falha(texto: &str) -> ErroLandXml {
    ler(texto, origem0()).unwrap_err()
}

fn pos(e: &ErroLandXml) -> (u32, u32) {
    (e.linha, e.coluna)
}

/// Superfície com um ponto por linha (a partir da linha 5) e uma face.
fn com_pontos(linhas: &str) -> String {
    doc(&format!(
        "<Surfaces>\n<Surface name=\"S\"><Definition><Pnts>\n{linhas}\n</Pnts><Faces><F>1 2 3</F></Faces></Definition></Surface>\n</Surfaces>"
    ))
}

/// Alinhamento "A" com o `CoordGeom` dado (um elemento por linha, a partir da linha 5).
fn com_geometria(geometria: &str) -> String {
    doc(&format!(
        "<Alignments>\n<Alignment name=\"A\"><CoordGeom>\n{geometria}\n</CoordGeom></Alignment>\n</Alignments>"
    ))
}

const RETA: &str = "<Line><Start>0 0</Start><End>0 10</End></Line>";

#[test]
fn xml_truncado() {
    let completo = minimo(NS_12, 1000.0, 2000.0);
    let corte = completo.find("</Surfaces>").unwrap();
    let e = ler(&completo[..corte], None).unwrap_err();
    assert!(matches!(e.motivo, MotivoErro::XmlMalformado(_)), "{e}");
    assert!(e.linha >= 1 && e.coluna >= 1);
}

#[test]
fn xml_com_tag_trocada_da_a_posicao_do_roxmltree() {
    let e = ler("<LandXML>\n<A>\n  </B>\n</LandXML>", None).unwrap_err();
    assert!(matches!(e.motivo, MotivoErro::XmlMalformado(_)), "{e}");
    assert_eq!(pos(&e), (3, 3));
}

#[test]
fn dtd_nao_e_aceito() {
    let texto = "<!DOCTYPE LandXML [<!ENTITY a \"b\">]>\n<LandXML/>";
    let e = ler(texto, None).unwrap_err();
    assert!(matches!(e.motivo, MotivoErro::XmlMalformado(_)), "{e}");
    assert!(matches!(
        sumario(texto).unwrap_err().motivo,
        MotivoErro::XmlMalformado(_)
    ));
}

#[test]
fn numero_invalido_em_p() {
    let e = falha(&com_pontos(
        "<P id=\"1\">1 2 3</P>\n  <P id=\"2\">1 abc 3</P>",
    ));
    assert_eq!(pos(&e), (6, 3));
    assert_eq!(e.motivo, MotivoErro::NumeroInvalido("abc".to_owned()));
}

#[test]
fn p_com_nan_infinito_ou_quantidade_errada() {
    for ruim in [
        "1 NaN 3",
        "1 2 inf",
        "1 -infinity 3",
        "1 2",
        "1 2 3 4",
        "",
        "1,5 2 3",
    ] {
        let e = falha(&com_pontos(&format!("<P id=\"1\">{ruim}</P>")));
        assert_eq!(pos(&e), (5, 1), "{ruim}");
        assert!(matches!(e.motivo, MotivoErro::NumeroInvalido(_)), "{ruim}");
    }
}

#[test]
fn face_com_quantidade_errada_de_numeros() {
    for ruim in ["1 2", "1 2 3 4", ""] {
        let texto = doc(&format!(
            "<Surfaces>\n<Surface name=\"S\"><Definition><Pnts>\n\
             <P id=\"1\">0 0 1</P></Pnts><Faces>\n<F>{ruim}</F></Faces></Definition></Surface></Surfaces>"
        ));
        let e = falha(&texto);
        assert_eq!(pos(&e), (6, 1), "{ruim}");
        assert!(matches!(e.motivo, MotivoErro::NumeroInvalido(_)), "{ruim}");
    }
}

#[test]
fn id_de_ponto_duplicado() {
    let e = falha(&com_pontos(
        "<P id=\"1\">0 0 1</P>\n<P id=\"2\">0 1 1</P>\n  <P id=\"1\">1 0 1</P>",
    ));
    assert_eq!(pos(&e), (7, 3));
    assert_eq!(e.motivo, MotivoErro::IdDuplicado("1".to_owned()));
}

#[test]
fn p_sem_id() {
    let e = falha(&com_pontos("<P>0 0 1</P>"));
    assert_eq!(pos(&e), (5, 1));
    assert_eq!(
        e.motivo,
        MotivoErro::ReferenciaFaltando {
            elemento: "P".to_owned(),
            faltando: "id".to_owned()
        }
    );
}

#[test]
fn spiral_e_erro() {
    let e = falha(&com_geometria(&format!("{RETA}\n  <Spiral length=\"5\"/>")));
    assert_eq!(pos(&e), (6, 3));
    assert_eq!(
        e.motivo,
        MotivoErro::ElementoNaoSuportado {
            elemento: "Spiral".to_owned(),
            alinhamento: "A".to_owned()
        }
    );
}

#[test]
fn filho_desconhecido_de_coordgeom_e_erro() {
    let e = falha(&com_geometria(&format!("{RETA}\n<IrregularLine/>")));
    assert_eq!(pos(&e), (6, 1));
    assert_eq!(
        e.motivo,
        MotivoErro::ElementoNaoSuportado {
            elemento: "IrregularLine".to_owned(),
            alinhamento: "A".to_owned()
        }
    );
}

#[test]
fn equacao_de_estaca_em_qualquer_lugar_do_alinhamento() {
    // Depois do CoordGeom, como filho do Alignment.
    let texto = doc(&format!(
        "<Alignments>\n<Alignment name=\"A\"><CoordGeom>\n{RETA}\n</CoordGeom>\n  <StaEquation staAhead=\"10\"/>\n</Alignment></Alignments>"
    ));
    let e = falha(&texto);
    assert_eq!(pos(&e), (7, 3));
    assert_eq!(
        e.motivo,
        MotivoErro::ElementoNaoSuportado {
            elemento: "StaEquation".to_owned(),
            alinhamento: "A".to_owned()
        }
    );
}

fn com_perfil(filho: &str) -> String {
    doc(&format!(
        "<Alignments>\n<Alignment name=\"A\"><CoordGeom>\n{RETA}\n</CoordGeom><Profile name=\"P\">\n\
         <ProfAlign name=\"G\">\n<PVI>0 10</PVI>\n  {filho}\n<PVI>10 10</PVI></ProfAlign></Profile></Alignment></Alignments>"
    ))
}

#[test]
fn curva_vertical_nao_parabolica_simetrica_e_erro() {
    for nome in ["UnsymParaCurve", "CircCurve"] {
        let e = falha(&com_perfil(&format!("<{nome} length=\"4\">5 10</{nome}>")));
        assert_eq!(pos(&e), (9, 3), "{nome}");
        assert_eq!(
            e.motivo,
            MotivoErro::ElementoNaoSuportado {
                elemento: nome.to_owned(),
                alinhamento: "A".to_owned()
            }
        );
    }
}

#[test]
fn para_curve_sem_length_ou_com_numero_ruim() {
    let e = falha(&com_perfil("<ParaCurve>5 10</ParaCurve>"));
    assert_eq!(pos(&e), (9, 3));
    assert!(matches!(e.motivo, MotivoErro::ReferenciaFaltando { .. }));
    let e = falha(&com_perfil("<ParaCurve length=\"x\">5 10</ParaCurve>"));
    assert!(matches!(e.motivo, MotivoErro::NumeroInvalido(_)));
    let e = falha(&com_perfil("<PVI>5</PVI>"));
    assert_eq!(pos(&e), (9, 3));
    assert!(matches!(e.motivo, MotivoErro::NumeroInvalido(_)));
}

#[test]
fn perfil_com_curva_que_passa_do_vizinho_e_erro_de_geometria() {
    let e = falha(&com_perfil("<ParaCurve length=\"100\">5 12</ParaCurve>"));
    assert_eq!(pos(&e), (7, 1)); // linha do ProfAlign
    assert_eq!(
        e.motivo,
        MotivoErro::Geometria(ErroCivil::EntradaInvalida(
            Invalida::CurvaVerticalSobreposta
        ))
    );
}

#[test]
fn imperial_e_pes_sao_recusados() {
    let imperial = "<LandXML>\n<Units><Imperial linearUnit=\"foot\"/></Units>\n</LandXML>";
    let e = ler(imperial, None).unwrap_err();
    assert_eq!(pos(&e), (2, 8));
    assert!(matches!(e.motivo, MotivoErro::UnidadeNaoSuportada(ref u) if u.contains("foot")));
    let pes = "<LandXML>\n<Units><Metric linearUnit=\"foot\"/></Units>\n</LandXML>";
    let e = ler(pes, None).unwrap_err();
    assert_eq!(pos(&e), (2, 8));
    assert_eq!(e.motivo, MotivoErro::UnidadeNaoSuportada("foot".to_owned()));
    assert!(sumario(pes).is_err());
}

#[test]
fn sem_units_ou_sem_unidade_linear() {
    let e = ler("<LandXML>\n<Surfaces/>\n</LandXML>", None).unwrap_err();
    assert_eq!(pos(&e), (1, 1));
    assert_eq!(e.motivo, MotivoErro::UnidadeAusente);
    let e = ler("<LandXML>\n<Units><Metric/></Units>\n</LandXML>", None).unwrap_err();
    assert_eq!(pos(&e), (2, 8));
    assert_eq!(e.motivo, MotivoErro::UnidadeAusente);
    let e = ler("<LandXML>\n<Units/>\n</LandXML>", None).unwrap_err();
    assert_eq!(pos(&e), (2, 1));
    assert_eq!(e.motivo, MotivoErro::UnidadeAusente);
    assert_eq!(
        sumario("<LandXML/>").unwrap_err().motivo,
        MotivoErro::UnidadeAusente
    );
}

#[test]
fn sem_superficie_e_sem_origem() {
    let texto = doc("<Alignments/>");
    let e = ler(&texto, None).unwrap_err();
    assert_eq!(pos(&e), (1, 1));
    assert_eq!(e.motivo, MotivoErro::SemSuperficie);
    // Com origem informada, passa.
    assert!(ler(&texto, origem0()).is_ok());
}

#[test]
fn referencia_obrigatoria_faltando() {
    let e = falha(&com_geometria("<Line>\n<Start>0 0</Start></Line>"));
    assert_eq!(pos(&e), (5, 1));
    assert_eq!(
        e.motivo,
        MotivoErro::ReferenciaFaltando {
            elemento: "Line".to_owned(),
            faltando: "End".to_owned()
        }
    );
    let e = falha(&com_geometria(
        "<Curve rot=\"cw\"><Start>0 0</Start><End>0 1</End></Curve>",
    ));
    assert_eq!(pos(&e), (5, 1));
    assert!(matches!(
        e.motivo,
        MotivoErro::ReferenciaFaltando { ref faltando, .. } if faltando == "Center"
    ));
    let e = falha(&com_geometria(
        "<Curve><Start>0 0</Start><Center>0 1</Center><End>0 1</End></Curve>",
    ));
    assert!(matches!(
        e.motivo,
        MotivoErro::ReferenciaFaltando { ref faltando, .. } if faltando == "rot"
    ));
    let e = falha(&com_geometria(
        "<Curve rot=\"horario\"><Start>0 0</Start><Center>0 1</Center><End>0 1</End></Curve>",
    ));
    assert_eq!(
        e.motivo,
        MotivoErro::AtributoInvalido {
            atributo: "rot".to_owned(),
            valor: "horario".to_owned()
        }
    );
    // Alinhamento sem CoordGeom; superfície sem Definition.
    let e = falha(&doc("<Alignments>\n<Alignment name=\"A\"/></Alignments>"));
    assert_eq!(pos(&e), (4, 1));
    assert!(matches!(e.motivo, MotivoErro::ReferenciaFaltando { .. }));
    let e = falha(&doc("<Surfaces>\n<Surface name=\"S\"/></Surfaces>"));
    assert_eq!(pos(&e), (4, 1));
    assert!(matches!(e.motivo, MotivoErro::ReferenciaFaltando { .. }));
}

#[test]
fn numero_invalido_em_ponto_de_planta_e_em_sta_start() {
    let e = falha(&com_geometria(
        "<Line><Start>0 0</Start>\n  <End>0 x</End></Line>",
    ));
    // A coluna é a do elemento End, na linha seguinte ao Line.
    assert_eq!(pos(&e), (6, 3));
    assert_eq!(e.motivo, MotivoErro::NumeroInvalido("x".to_owned()));
    let texto = doc(&format!(
        "<Alignments>\n<Alignment name=\"A\" staStart=\"abc\"><CoordGeom>\n{RETA}</CoordGeom></Alignment></Alignments>"
    ));
    let e = falha(&texto);
    assert_eq!(pos(&e), (4, 1));
    assert!(matches!(e.motivo, MotivoErro::NumeroInvalido(_)));
}

#[test]
fn falha_da_tin_do_eixo_e_do_perfil_vira_geometria_com_a_linha() {
    // TIN: três pontos colineares -> superfície vazia, na linha da Surface.
    let e = falha(&com_pontos(
        "<P id=\"1\">0 0 1</P><P id=\"2\">0 1 1</P><P id=\"3\">0 2 1</P>",
    ));
    assert_eq!(pos(&e), (4, 1));
    assert_eq!(
        e.motivo,
        MotivoErro::Geometria(ErroCivil::Degenerada(Degeneracao::SuperficieVazia))
    );
    // Eixo: reta de comprimento nulo, na linha do CoordGeom.
    let e = falha(&com_geometria(
        "<Line><Start>0 0</Start><End>0 0</End></Line>",
    ));
    assert_eq!(pos(&e), (4, 21));
    assert_eq!(
        e.motivo,
        MotivoErro::Geometria(ErroCivil::Degenerada(Degeneracao::SegmentoNulo))
    );
    // CoordGeom vazio.
    let e = falha(&com_geometria(""));
    assert_eq!(
        e.motivo,
        MotivoErro::Geometria(ErroCivil::EntradaInvalida(Invalida::ElementosInsuficientes))
    );
    // Perfil com um PVI só.
    let texto = doc(&format!(
        "<Alignments>\n<Alignment name=\"A\"><CoordGeom>{RETA}</CoordGeom>\n<Profile><ProfAlign name=\"G\"><PVI>0 1</PVI></ProfAlign></Profile></Alignment></Alignments>"
    ));
    let e = falha(&texto);
    assert_eq!(pos(&e), (5, 10));
    assert_eq!(
        e.motivo,
        MotivoErro::Geometria(ErroCivil::EntradaInvalida(Invalida::ElementosInsuficientes))
    );
}

#[test]
fn arquivo_grande_demais_tem_limite_de_300_mb() {
    // O teste do corte em si está no módulo de testes de `src/lib.rs` (com tamanho
    // simulado); gerar 300 MB aqui custaria memória à toa.
    assert_eq!(LIMITE_BYTES, 300 * 1024 * 1024);
}

#[test]
fn mensagens_em_portugues_e_trait_error() {
    let e = falha(&com_pontos("<P id=\"1\">1 abc 3</P>"));
    let texto = e.to_string();
    assert!(texto.starts_with("linha 5, coluna 1:"), "{texto}");
    assert!(texto.contains("número inválido"), "{texto}");
    let caixa: Box<dyn std::error::Error> = Box::new(e);
    assert!(caixa.source().is_none());
    let g = falha(&com_geometria(""));
    assert!(g.to_string().contains("geometria inválida"));
    let caixa: Box<dyn std::error::Error> = Box::new(g);
    assert!(caixa.source().is_some());
}

#[test]
fn segundo_coordgeom_e_elemento_nao_suportado() {
    for segundo in ["<CoordGeom/>", "<CoordGeom><Spiral/></CoordGeom>"] {
        let texto = doc(&format!(
            "<Alignments>\n<Alignment name=\"A\"><CoordGeom>{RETA}</CoordGeom>\n  {segundo}\n</Alignment></Alignments>"
        ));
        let e = falha(&texto);
        assert_eq!(pos(&e), (5, 3), "{segundo}");
        assert_eq!(
            e.motivo,
            MotivoErro::ElementoNaoSuportado {
                elemento: "CoordGeom".to_owned(),
                alinhamento: "A".to_owned()
            }
        );
    }
}

/// Alinhamento com `staStart="1000"` (reta de 10 m: eixo de 1000 a 1010) e o `ProfAlign`.
fn com_sta_start(pvis: &str) -> String {
    doc(&format!(
        "<Alignments>\n<Alignment name=\"A\" staStart=\"1000\"><CoordGeom>{RETA}</CoordGeom>\n\
         <Profile><ProfAlign name=\"G\">{pvis}</ProfAlign></Profile></Alignment></Alignments>"
    ))
}

#[test]
fn perfil_com_estacoes_relativas_ao_inicio_e_erro() {
    let e = falha(&com_sta_start("<PVI>0 10</PVI><PVI>10 12</PVI>"));
    assert_eq!(pos(&e), (5, 10));
    assert_eq!(
        e.motivo,
        MotivoErro::PerfilForaDoEixo {
            perfil: "G".to_owned(),
            alinhamento: "A".to_owned()
        }
    );
    let texto = e.to_string();
    assert!(texto.contains("relativas"), "{texto}");
    assert!(texto.contains("termina antes do início dele"), "{texto}");
    // Estações absolutas, dentro do eixo (e na borda), são aceitas.
    assert!(
        ler(
            &com_sta_start("<PVI>1000 10</PVI><PVI>1010 12</PVI>"),
            origem0()
        )
        .is_ok()
    );
    // Passa do fim do eixo: não é conferido (o eixo vem de coordenadas arredondadas).
    assert!(
        ler(
            &com_sta_start("<PVI>1000 10</PVI><PVI>1011 12</PVI>"),
            origem0()
        )
        .is_ok()
    );
    // Começa antes do eixo e termina dentro dele (999..1010, eixo 1000..1010): tem
    // sobreposição, então é aceito e o perfil fica com a estação inicial do arquivo.
    assert!(
        ler(
            &com_sta_start("<PVI>999 10</PVI><PVI>1010 12</PVI>"),
            origem0()
        )
        .is_ok()
    );
}

/// Eixo reta (0,0)-(0,10) e perfil de `inicio` a 10, para o limite de tolerância.
fn perfil_comecando_em(inicio: f64) -> String {
    doc(&format!(
        "<Alignments>\n<Alignment name=\"A\"><CoordGeom>{RETA}</CoordGeom>\n\
         <Profile><ProfAlign name=\"G\"><PVI>{inicio} 10</PVI><PVI>10 12</PVI></ProfAlign>\
         </Profile></Alignment></Alignments>"
    ))
}

/// Eixo reta (0,0)-(0,10) e perfil de `inicio` a `fim` (estações de PVI, sem curva).
fn perfil_entre(inicio: f64, fim: f64) -> String {
    doc(&format!(
        "<Alignments>\n<Alignment name=\"A\"><CoordGeom>{RETA}</CoordGeom>\n\
         <Profile><ProfAlign name=\"G\"><PVI>{inicio} 10</PVI><PVI>{fim} 12</PVI></ProfAlign>\
         </Profile></Alignment></Alignments>"
    ))
}

#[test]
fn perfil_que_comeca_antes_do_eixo_le_e_termina_antes_dele_e_erro() {
    use civil_base::tol;
    // Começa antes do eixo e termina dentro dele: lê, e o perfil fica com a estação
    // inicial do arquivo (sem alterar o perfil).
    let inicio = -2.0 * tol::COMPRIMENTO;
    let arquivo = ler(&perfil_comecando_em(inicio), origem0()).unwrap();
    let estaca = arquivo.alinhamentos[0].perfis[0].perfil.estaca_inicial().0;
    assert!((estaca - inicio).abs() < 1e-12, "{estaca}");
    assert!(ler(&perfil_comecando_em(-0.5 * tol::COMPRIMENTO), origem0()).is_ok());
    // Termina antes do início do eixo, além da tolerância: erro.
    let e = ler(&perfil_entre(-20.0, -15.0), origem0()).unwrap_err();
    assert!(
        matches!(e.motivo, MotivoErro::PerfilForaDoEixo { .. }),
        "{e}"
    );
    assert!(
        e.to_string().contains("termina antes do início dele"),
        "{e}"
    );
    // Termina exatamente no início do eixo (0): ainda tem a borda, aceito.
    assert!(ler(&perfil_entre(-10.0, 0.0), origem0()).is_ok());
    // Termina dentro da tolerância antes do início do eixo: aceito.
    assert!(ler(&perfil_entre(-10.0, -0.5 * tol::COMPRIMENTO), origem0()).is_ok());
    // Termina mais de uma tolerância antes do início do eixo: erro.
    let e = ler(&perfil_entre(-10.0, -2.0 * tol::COMPRIMENTO), origem0()).unwrap_err();
    assert!(
        matches!(e.motivo, MotivoErro::PerfilForaDoEixo { .. }),
        "{e}"
    );
}

#[test]
fn perfil_sem_sobreposicao_com_o_eixo_e_erro() {
    // eixo 0..10, perfil 5000..6000
    let texto = doc(&format!(
        "<Alignments>\n<Alignment name=\"A\"><CoordGeom>{RETA}</CoordGeom>\n\
         <Profile><ProfAlign name=\"G\"><PVI>5000 10</PVI><PVI>6000 12</PVI></ProfAlign>\
         </Profile></Alignment></Alignments>"
    ));
    let e = falha(&texto);
    assert_eq!(
        e.motivo,
        MotivoErro::PerfilForaDoEixo {
            perfil: "G".to_owned(),
            alinhamento: "A".to_owned()
        }
    );
    assert!(e.to_string().contains("depois do fim"), "{e}");
    // começar exatamente no fim do eixo (1010) ainda é aceito
    assert!(
        ler(
            &com_sta_start("<PVI>1010 10</PVI><PVI>1020 12</PVI>"),
            origem0()
        )
        .is_ok()
    );
    // e uma estação além da tolerância do fim, não
    let e = falha(&com_sta_start("<PVI>1011 10</PVI><PVI>1020 12</PVI>"));
    assert!(matches!(e.motivo, MotivoErro::PerfilForaDoEixo { .. }));
}

#[test]
fn ponto_de_planta_com_pnt_ref_e_sem_texto_cita_o_atributo() {
    let e = falha(&com_geometria(
        "<Line><Start pntRef=\"1\"/><End>0 10</End></Line>",
    ));
    assert_eq!(pos(&e), (5, 7));
    assert_eq!(
        e.motivo,
        MotivoErro::PontoPorReferencia {
            elemento: "Start".to_owned(),
            referencia: "1".to_owned()
        }
    );
    let texto = e.to_string();
    assert!(texto.contains("pntRef=\"1\""), "{texto}");
    assert!(texto.contains("não são suportados"), "{texto}");
    assert!(!texto.contains("obrigatório faltando"), "{texto}");
    // Texto vazio sem `pntRef` continua sendo número inválido.
    let e = falha(&com_geometria("<Line><Start/><End>0 10</End></Line>"));
    assert!(matches!(e.motivo, MotivoErro::NumeroInvalido(_)));
}

#[test]
fn comentario_no_meio_do_texto_separa_numeros_e_nao_some_com_o_resto() {
    // Antes: só o primeiro nó de texto era lido e o "4" era perdido em silêncio.
    let e = falha(&com_pontos("<P id=\"1\">1 2 3<!--c--> 4</P>"));
    assert_eq!(pos(&e), (5, 1));
    assert!(matches!(e.motivo, MotivoErro::NumeroInvalido(_)), "{e}");
    // O comentário separa: "1 2<!--c--> 3" são três números.
    let texto = com_pontos(
        "<P id=\"1\">0 0<!--c--> 1</P>\n<P id=\"2\">0 10 1</P>\n<P id=\"3\">10 0<?pi x?>1</P>",
    );
    assert!(ler(&texto, origem0()).is_ok());
    // Também vale para ponto de planta e face.
    let ok = com_geometria("<Line><Start>0<!--c--> 0</Start><End>0 10</End></Line>");
    assert!(ler(&ok, origem0()).is_ok());
    let texto = doc(
        "<Surfaces>\n<Surface name=\"S\"><Definition><Pnts>\n<P id=\"1\">0 0 1</P><P id=\"2\">0 10 1</P>\
         <P id=\"3\">10 0 1</P></Pnts><Faces>\n<F>1 2 3<!--x--> 4</F></Faces></Definition></Surface></Surfaces>",
    );
    let e = falha(&texto);
    assert_eq!(pos(&e), (6, 1));
    assert!(matches!(e.motivo, MotivoErro::NumeroInvalido(_)));
}

#[test]
fn coluna_da_primeira_linha_desconta_o_bom() {
    let sem_bom = ler("<LandXML/>", None).unwrap_err();
    let com_bom = ler("\u{feff}<LandXML/>", None).unwrap_err();
    assert_eq!(pos(&sem_bom), (1, 1));
    assert_eq!(pos(&com_bom), (1, 1));
    // Erro de XML malformado na linha 1 e erro de elemento na linha 1.
    let a = ler("<LandXML><Units><Metric/></Units></LandXML>", None).unwrap_err();
    let b = ler("\u{feff}<LandXML><Units><Metric/></Units></LandXML>", None).unwrap_err();
    assert_eq!(pos(&a), pos(&b));
    let a = ler("<a><b></a>", None).unwrap_err();
    let b = ler("\u{feff}<a><b></a>", None).unwrap_err();
    assert!(matches!(b.motivo, MotivoErro::XmlMalformado(_)));
    assert_eq!(pos(&a), pos(&b));
    // Outras linhas não mudam.
    let a = ler("<LandXML>\n<Units/></LandXML>", None).unwrap_err();
    let b = ler("\u{feff}<LandXML>\n<Units/></LandXML>", None).unwrap_err();
    assert_eq!(pos(&a), pos(&b));
}

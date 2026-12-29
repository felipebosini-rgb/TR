//! Testes da peça da prancha (Parte 7D2a): clique, pré-seleção, prancha gravada, cortes da peça, canto livre, fila e
//! as opções de escala de um corte (conferidas com `montar_com_concreto`).

use std::time::Instant;

use civil_bim::{ElementoBim, MaterialConcreto};
use ocs_plugin_api::dialog::{DialogResponse, DialogValue};
use ocs_plugin_api::host::document::entities::Line;
use ocs_plugin_api::host::document::types::Vector3;
use ocs_plugin_api::host::{EntityType, Handle, HostApi, InteractiveCommand};

use super::*;
use aco_lista::conjunto::NovoConjunto;
use aco_lista::encosto::Distribuicao;
use aco_lista::formato::{Receita, UsoDobra};
use aco_lista::{Aco, Bitola};

use crate::armadura_corte::{montar_com_concreto, plano_de_corte};
use crate::armar::{despachar_janela, executar as executar_armar, guardar_alvo};
use crate::bim::criar_elemento;
use crate::conjunto_dwg::handles_dos_conjuntos;
use crate::teste_host::FakeHost;
use ocs_plugin_api::host::CommandStep;

/// Pilar de 0,30 × 0,40 × 3,00 com a base em (`x`; 20; 100).
fn pilar(id: &str, x: f64) -> ElementoBim {
    ElementoBim::PilarRetangular {
        id: id.to_owned(),
        pavimento: "Térreo".to_owned(),
        base: [x, 20.0, 100.0],
        largura: 0.30,
        profundidade: 0.40,
        altura: 3.00,
        rotacao_rad: 0.0,
        material: MaterialConcreto::padrao(),
    }
}

/// Valores padrão da janela de `TRS_ARMAR`, como a resposta traria.
fn mapa_padrao(janela: &dyn InteractiveCommand) -> std::collections::HashMap<String, DialogValue> {
    use ocs_plugin_api::dialog::DialogControl;
    let mut mapa = std::collections::HashMap::new();
    let Some(def) = janela.modal_dialog() else {
        return mapa;
    };
    for linha in &def.rows {
        for controle in &linha.controls {
            match controle {
                DialogControl::Choice {
                    id,
                    options,
                    default_index,
                    ..
                } => {
                    let texto = options.get(*default_index).cloned().unwrap_or_default();
                    mapa.insert(
                        id.clone(),
                        DialogValue::Choice {
                            index: *default_index,
                            text: texto,
                        },
                    );
                }
                DialogControl::Text { id, default, .. } => {
                    mapa.insert(id.clone(), DialogValue::Text(default.clone()));
                }
                _ => {}
            }
        }
    }
    mapa
}

/// Cria o pilar `id` na base `x` e arma com os padrões de `TRS_ARMAR`; devolve o handle do pilar.
fn armar_pilar(host: &mut FakeHost, id: &str, x: f64) -> Handle {
    let pilar_h = criar_elemento(host, pilar(id, x)).expect("pilar");
    guardar_alvo(Instant::now(), pilar_h);
    despachar_janela(host);
    let mut janela = host.janela_aberta.take().expect("janela de TRS_ARMAR");
    let mapa = mapa_padrao(janela.as_ref());
    let _ = janela.on_dialog_response(DialogResponse::Submitted(mapa));
    executar_armar(host);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    pilar_h
}

/// Linha solta (sem carimbo) de `a` até `b`, no plano Z = 0.
fn linha(host: &mut FakeHost, a: [f64; 2], b: [f64; 2]) -> Handle {
    host.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(a[0], a[1], 0.0),
        Vector3::new(b[0], b[1], 0.0),
    )))
}

/// Peça de concreto em caixa, como a do desenho (id e nome iguais).
fn caixa(id: &str, lo: [f64; 3], hi: [f64; 3]) -> PecaConcreto {
    let [x0, y0, z0] = lo;
    let [x1, y1, z1] = hi;
    let faces: [[[f64; 3]; 4]; 6] = [
        [[x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0]],
        [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
        [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
        [[x0, y1, z0], [x1, y1, z0], [x1, y1, z1], [x0, y1, z1]],
        [[x0, y0, z0], [x0, y1, z0], [x0, y1, z1], [x0, y0, z1]],
        [[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]],
    ];
    PecaConcreto {
        id: id.into(),
        tipo: "Pilar".into(),
        nome: id.into(),
        solidos: vec![faces.iter().map(|q| vec![q.to_vec()]).collect()],
        aberturas: Vec::new(),
    }
}

/// Sintético de eixo (o do módulo de cortes), lido como a lista do desenho.
fn lista_sintetica() -> ListaDeFerros {
    let caminho = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../aco_lista/tests/dados/eixos_sintetico.ifc"
    );
    let texto = std::fs::read_to_string(caminho).expect("IFC sintético");
    aco_lista::ler_ifc_armaduras(&texto).expect("lista do sintético")
}

/// Corte de planta z = 1,5 na janela A (9; 19), B (11; 21), com a inserção e a escala dadas.
fn corte_planta(insercao: [f64; 2], escala: f64) -> CorteGravado {
    CorteGravado {
        nome: "P1 planta".into(),
        tipo: TipoCorte::Planta,
        a: [9.0, 19.0, 1.5],
        b: [11.0, 21.0, 1.5],
        profundidade: 2.0,
        z_planta: Some(1.5),
        cota_min: None,
        cota_max: None,
        escala,
        estilo: EstiloChamada::Curta,
        insercao,
    }
}

/// A peça de concreto que o corte de planta atravessa.
fn pecas_do_corte() -> Vec<PecaConcreto> {
    vec![caixa("P2", [10.0, 20.0, 0.0], [10.4, 20.6, 3.0])]
}

fn perto(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn perto2(a: [f64; 2], b: [f64; 2]) -> bool {
    perto(a[0], b[0]) && perto(a[1], b[1])
}

fn perto4(a: [f64; 4], b: [f64; 4]) -> bool {
    perto(a[0], b[0]) && perto(a[1], b[1]) && perto(a[2], b[2]) && perto(a[3], b[3])
}

#[test]
fn escalas_oferecidas_sao_de_1_20_a_1_100() {
    let esperadas = [20.0, 25.0, 50.0, 75.0, 100.0];
    assert!(ESCALAS.iter().zip(esperadas).all(|(a, b)| perto(*a, b)));
}

#[test]
fn clique_em_pilar_armado_devolve_a_peca_bim_com_os_vertices_dela() {
    let _t = crate::armar::testes::trava();
    let mut host = FakeHost::default();
    let p1 = armar_pilar(&mut host, "P1", 10.0);
    let peca = peca_do_clique(&host, p1).expect("peça");
    assert_eq!(peca.nome, "P1");
    assert!(matches!(&peca.dados.origem, OrigemPeca::Bim(id) if id == "P1"));
    assert!(peca.aviso.is_none());
    assert!(
        !peca.vertices.is_empty(),
        "o concreto do pilar tem vértices"
    );
}

#[test]
fn vertices_da_peca_sao_so_os_do_pilar_clicado() {
    let _t = crate::armar::testes::trava();
    let mut host = FakeHost::default();
    let p1 = armar_pilar(&mut host, "P1", 10.0);
    armar_pilar(&mut host, "P2", 50.0);
    let peca = peca_do_clique(&host, p1).expect("peça");
    assert_eq!(peca.nome, "P1");
    assert!(
        peca.vertices.iter().all(|v| v[0] < 11.0),
        "só os vértices do P1 (x perto de 10): {:?}",
        peca.vertices
    );
}

#[test]
fn clique_em_barra_do_pilar_devolve_a_mesma_peca() {
    let _t = crate::armar::testes::trava();
    let mut host = FakeHost::default();
    armar_pilar(&mut host, "P1", 10.0);
    let cid = ler_registro(&host).expect("registro").conjuntos[0].id;
    let barra = handles_dos_conjuntos(&host, &[cid])
        .first()
        .copied()
        .expect("barra");
    let peca = peca_do_clique(&host, barra).expect("peça pela barra");
    assert_eq!(peca.nome, "P1");
    assert!(matches!(&peca.dados.origem, OrigemPeca::Bim(id) if id == "P1"));
}

#[test]
fn clique_em_pilar_sem_armacao_pede_o_trs_armar() {
    let mut host = FakeHost::default();
    let p9 = criar_elemento(&mut host, pilar("P9", 50.0)).expect("pilar");
    assert_eq!(
        peca_do_clique(&host, p9).err().as_deref(),
        Some("a peça P9 não está armada; use TRS_ARMAR")
    );
}

#[test]
fn clique_em_linha_solta_diz_que_o_objeto_nao_e_peca() {
    let mut host = FakeHost::default();
    let l = linha(&mut host, [0.0, 0.0], [1.0, 0.0]);
    assert_eq!(
        peca_do_clique(&host, l).err().as_deref(),
        Some(OBJETO_NAO_ARMADO)
    );
}

#[test]
fn selecao_com_uma_peca_e_a_peca_mesmo_com_um_objeto_estranho() {
    let _t = crate::armar::testes::trava();
    let mut host = FakeHost::default();
    let p1 = armar_pilar(&mut host, "P1", 10.0);
    let l = linha(&mut host, [0.0, 0.0], [1.0, 0.0]);
    let cid = ler_registro(&host).expect("registro").conjuntos[0].id;
    let barra = handles_dos_conjuntos(&host, &[cid])
        .first()
        .copied()
        .expect("barra");
    host.set_selection(&[p1, l]).expect("seleção");
    assert_eq!(
        peca_da_selecao(&host).map(|p| p.nome),
        Some("P1".to_owned())
    );
    // Pilar e barra dele são a mesma peça: a pré-seleção continua tendo uma só.
    host.set_selection(&[p1, barra, l]).expect("seleção");
    assert_eq!(
        peca_da_selecao(&host).map(|p| p.nome),
        Some("P1".to_owned())
    );
}

#[test]
fn selecao_com_duas_pecas_ou_vazia_nao_tem_peca() {
    let _t = crate::armar::testes::trava();
    let mut host = FakeHost::default();
    let p1 = armar_pilar(&mut host, "P1", 10.0);
    let p2 = armar_pilar(&mut host, "P2", 50.0);
    host.set_selection(&[p1, p2]).expect("seleção");
    assert!(peca_da_selecao(&host).is_none(), "duas peças não servem");
    host.set_selection(&[]).expect("seleção vazia");
    assert!(peca_da_selecao(&host).is_none(), "seleção vazia");
}

#[test]
fn tem_peca_armada_so_depois_de_armar() {
    let _t = crate::armar::testes::trava();
    let mut host = FakeHost::default();
    assert!(!tem_peca_armada(&host), "desenho vazio");
    armar_pilar(&mut host, "P1", 10.0);
    assert!(tem_peca_armada(&host), "P1 armado");
}

#[test]
fn peca_gravada_bim_acha_a_armacao_pela_origem() {
    let _t = crate::armar::testes::trava();
    let mut host = FakeHost::default();
    let p1 = armar_pilar(&mut host, "P1", 10.0);
    let peca = peca_do_clique(&host, p1).expect("peça");
    let gravada = PecaDaPrancha {
        armacao: peca.dados.id,
        origem: OrigemPeca::Bim("P1".into()),
        nome: String::new(),
        forma: String::new(),
    };
    let achada = peca_gravada(&host, &gravada)
        .expect("leitura")
        .expect("peça ainda armada");
    assert_eq!(achada.nome, "P1");
    let sem = PecaDaPrancha {
        armacao: peca.dados.id,
        origem: OrigemPeca::Bim("P9".into()),
        nome: String::new(),
        forma: String::new(),
    };
    assert!(peca_gravada(&host, &sem).expect("leitura").is_none());
}

#[test]
fn peca_gravada_ifc_com_numero_de_peca_bim_da_none_sem_erro() {
    let _t = crate::armar::testes::trava();
    let mut host = FakeHost::default();
    let p1 = armar_pilar(&mut host, "P1", 10.0);
    let numero = peca_do_clique(&host, p1).expect("peça").dados.id;
    let gravada = PecaDaPrancha {
        armacao: numero,
        origem: OrigemPeca::Ifc("Pilar P1".into()),
        nome: "Pilar P1".into(),
        forma: String::new(),
    };
    assert!(
        peca_gravada(&host, &gravada).expect("leitura").is_none(),
        "número de armação de BIM não é peça do Revit"
    );
}

/// Conjunto de uma reta de 100 cm, Ø10, CA-50, uma barra, na origem.
fn novo_conjunto() -> NovoConjunto {
    NovoConjunto {
        aco: Aco::CA50,
        bitola: Bitola::D10,
        uso: UsoDobra::Barra,
        receita: Receita::reta(100.0),
        origem_m: [0.0, 0.0, 0.0],
        eixo_x: [1.0, 0.0, 0.0],
        eixo_y: [0.0, 1.0, 0.0],
        distribuicao: Distribuicao::unica(),
        cobrimento_cm: 0.0,
    }
}

/// Armação de peça do Revit sintética: origem `I:`, `_nome` (se houver) e a faixa de conjuntos `primeiro..=ultimo`.
fn armacao_ifc(id: u32, origem: &str, nome: Option<&str>, faixa: (u32, u32)) -> DadosPeca {
    let campos = nome
        .map(|n| {
            vec![(
                crate::armar_revit::CHAVE_NOME.to_owned(),
                crate::conjunto_janela::CampoJanela::Texto(n.to_owned()),
            )]
        })
        .unwrap_or_default();
    DadosPeca {
        id,
        origem: OrigemPeca::Ifc(origem.into()),
        tipo: TipoArmacao::Pilar,
        campos,
        primeiro: faixa.0,
        ultimo: faixa.1,
    }
}

/// Registro com `n` conjuntos (ids 1 a n) e um `Lido` com as armações dadas.
fn registro_e_lido(n: usize, armacoes: Vec<DadosPeca>) -> (RegistroConjuntos, Lido) {
    let mut registro = RegistroConjuntos::default();
    for _ in 0..n {
        registro
            .inserir(&ListaDeFerros::default(), novo_conjunto())
            .expect("conjunto");
    }
    let lido = Lido {
        legiveis: armacoes,
        ..Lido::default()
    };
    (registro, lido)
}

fn gravada_ifc(armacao: u32, origem: &str, nome: &str) -> PecaDaPrancha {
    PecaDaPrancha {
        armacao,
        origem: OrigemPeca::Ifc(origem.into()),
        nome: nome.into(),
        forma: String::new(),
    }
}

/// B1 (decisão 1 da 7D2d): sem concreto no desenho, só a mesma origem e o mesmo nome casam. A «única candidata»
/// com outro número ou outra origem não vale mais.
#[test]
fn peca_ifc_com_nome_igual_mas_outra_origem_nao_casa_sem_concreto() {
    let (registro, lido) =
        registro_e_lido(1, vec![armacao_ifc(7, "#30.0", Some("Pilar P1:9"), (1, 1))]);
    let achada = armacao_do_revit_gravada(&lido, &registro, &gravada_ifc(4, "#9.0", "Pilar P1:9"));
    assert!(
        achada.is_none(),
        "sem concreto, a origem tem de ser a mesma"
    );
}

#[test]
fn peca_ifc_com_numero_igual_e_nome_diferente_da_none() {
    let (registro, lido) =
        registro_e_lido(1, vec![armacao_ifc(4, "#9.0", Some("Pilar P1:10"), (1, 1))]);
    let achada = armacao_do_revit_gravada(&lido, &registro, &gravada_ifc(4, "#9.0", "Pilar P1:9"));
    assert!(achada.is_none(), "o número virou outra peça");
}

#[test]
fn peca_ifc_sem_candidata_ou_com_duas_da_none() {
    let (registro, lido) = registro_e_lido(
        2,
        vec![
            armacao_ifc(7, "#9.0", Some("Pilar P1:9"), (1, 1)),
            armacao_ifc(8, "#9.0", Some("Pilar P1:9"), (2, 2)),
        ],
    );
    let duas = armacao_do_revit_gravada(&lido, &registro, &gravada_ifc(4, "#9.0", "Pilar P1:9"));
    assert!(duas.is_none(), "duas candidatas e nenhuma de número igual");
    let nenhuma = armacao_do_revit_gravada(&lido, &registro, &gravada_ifc(4, "#5.0", "Outra:5"));
    assert!(nenhuma.is_none());
}

#[test]
fn peca_gravada_ifc_sem_armacao_e_none() {
    let host = FakeHost::default();
    let gravada = PecaDaPrancha {
        armacao: 999_999,
        origem: OrigemPeca::Ifc("Pilar X".into()),
        nome: "Pilar X".into(),
        forma: String::new(),
    };
    assert!(peca_gravada(&host, &gravada).expect("leitura").is_none());
}

#[test]
fn cortes_propostos_sem_barra_no_modelo_diz_o_nome() {
    let _t = crate::armar::testes::trava();
    let mut host = FakeHost::default();
    let p1 = armar_pilar(&mut host, "P1", 10.0);
    let peca = peca_do_clique(&host, p1).expect("peça");
    assert_eq!(
        cortes_propostos(&ListaDeFerros::default(), &[], &peca).err(),
        Some("a peça P1 não tem barra no modelo".to_owned())
    );
}

#[test]
fn nome_do_corte_e_a_prancha_e_o_papel() {
    assert_eq!(nome_do_corte("P1", "elevação"), "P1 elevação");
}

#[test]
fn corte_gravado_vertical_guarda_as_seis_casas_e_as_cotas() {
    let plano = PlanoProposto::Vertical {
        a: [9.000_000_4, 20.3],
        b: [11.0, 20.3],
        profundidade: 1.0,
        cotas: [0.5, 3.0],
    };
    let corte = corte_gravado("K2".into(), &plano, 50.000_000_4, [1.000_000_4, -2.0]);
    assert!(matches!(corte.tipo, TipoCorte::Vertical));
    assert_eq!(corte.a[0].to_bits(), 9.0_f64.to_bits(), "seis casas em A");
    assert!(perto2([corte.a[0], corte.a[1]], [9.0, 20.3]));
    assert!(perto2([corte.b[0], corte.b[1]], [11.0, 20.3]));
    assert_eq!(corte.cota_min, Some(0.5));
    assert_eq!(corte.cota_max, Some(3.0));
    assert_eq!(corte.z_planta, None);
    assert_eq!(corte.escala.to_bits(), 50.0_f64.to_bits(), "seis casas");
    assert_eq!(
        corte.insercao.map(f64::to_bits),
        [1.0_f64.to_bits(), (-2.0_f64).to_bits()]
    );
    assert!(matches!(corte.estilo, EstiloChamada::Curta));
    assert!(plano_de_corte(&corte).is_ok());
}

#[test]
fn corte_gravado_planta_monta_a_e_b_pela_janela() {
    let plano = PlanoProposto::Planta {
        z: 1.5,
        profundidade: 2.0,
        janela: [9.0, 11.0, 19.0, 21.0],
    };
    let corte = corte_gravado("P1 planta".into(), &plano, 50.0, [0.0, 0.0]);
    assert!(matches!(corte.tipo, TipoCorte::Planta));
    assert!(
        perto2([corte.a[0], corte.a[1]], [9.0, 19.0]),
        "A = (x0; y0)"
    );
    assert!(
        perto2([corte.b[0], corte.b[1]], [11.0, 21.0]),
        "B = (x1; y1)"
    );
    assert!(perto(corte.a[2], 1.5) && perto(corte.b[2], 1.5));
    assert_eq!(corte.z_planta, Some(1.5));
    assert_eq!(corte.cota_min, None);
}

#[test]
fn por_em_fila_deixa_um_metro_entre_as_caixas() {
    let mut cortes = vec![
        corte_planta([0.0, 0.0], 50.0),
        corte_planta([0.0, 0.0], 50.0),
    ];
    let caixas = [[0.0, 0.0, 4.0, 3.0], [1.0, 2.0, 3.0, 6.0]];
    por_em_fila(&mut cortes, &caixas, [10.0, 5.0]);
    assert!(perto2(cortes[0].insercao, [10.0, 5.0]));
    // Cursor em 10 + 4 + 1 = 15; a segunda caixa começa com x0 = 1 e y0 = 2.
    assert!(perto2(cortes[1].insercao, [14.0, 3.0]));
}

#[test]
fn canto_livre_sem_nada_e_a_origem() {
    let host = FakeHost::default();
    assert!(perto2(canto_livre(&host), [0.0, 0.0]));
}

#[test]
fn canto_livre_fica_a_dois_metros_a_direita_da_linha() {
    let mut host = FakeHost::default();
    linha(&mut host, [0.0, 0.0], [10.0, 4.0]);
    assert!(perto2(canto_livre(&host), [12.0, 0.0]));
}

#[test]
fn canto_livre_ignora_coordenada_de_1e9_ou_mais() {
    let mut host = FakeHost::default();
    linha(&mut host, [0.0, 0.0], [2e9, 0.0]);
    assert!(
        perto2(canto_livre(&host), [0.0, 0.0]),
        "linha de 2e9 não conta"
    );
    linha(&mut host, [0.0, 0.0], [10.0, 4.0]);
    assert!(
        perto2(canto_livre(&host), [12.0, 0.0]),
        "a linha de 2e9 não estraga a linha boa"
    );
}

#[test]
fn opcoes_do_corte_tem_uma_caixa_por_escala_e_a_escala_certa() {
    let lista = lista_sintetica();
    let pecas = pecas_do_corte();
    let corte = corte_planta([100.0, 200.0], 50.0);
    let com = opcoes_do_corte(&corte, &[25.0, 50.0], &lista, &pecas).expect("opções");
    assert_eq!(com.opcoes.len(), 2);
    assert!(perto(com.opcoes[0].escala, 25.0));
    assert!(perto(com.opcoes[1].escala, 50.0));
}

#[test]
fn opcoes_do_corte_batem_com_montar_com_concreto() {
    let lista = lista_sintetica();
    let pecas = pecas_do_corte();
    let corte = corte_planta([100.0, 200.0], 50.0);
    let com = opcoes_do_corte(&corte, &[25.0, 50.0], &lista, &pecas).expect("opções");
    for op in &com.opcoes {
        let mut igual = corte.clone();
        igual.escala = op.escala;
        let montagem = montar_com_concreto(&igual, &lista, &pecas).expect("montagem");
        let entidades = entidades_do_corte(
            &corte.nome,
            &montagem.desenho,
            &BTreeMap::new(),
            &montagem.larguras,
        );
        let (caixa, _, _) = medir(entidades.iter().map(|e| (e, false)));
        // A montagem já leva a inserção do corte: a caixa medida nela é a caixa da opção.
        let esperada = caixa.expect("caixa do desenho");
        assert!(perto4(op.caixa_desenho, esperada), "escala {}", op.escala);
        assert!(perto2(op.origem_caixa, montagem.desenho.origem_caixa));
    }
}

#[test]
fn opcoes_do_corte_desloca_a_caixa_com_a_insercao() {
    let lista = lista_sintetica();
    let pecas = pecas_do_corte();
    let antes = opcoes_do_corte(&corte_planta([100.0, 200.0], 50.0), &[50.0], &lista, &pecas)
        .expect("antes");
    let depois = opcoes_do_corte(&corte_planta([130.0, 170.0], 50.0), &[50.0], &lista, &pecas)
        .expect("depois");
    let a = antes.opcoes[0].caixa_desenho;
    let b = depois.opcoes[0].caixa_desenho;
    assert!(perto(b[0] - a[0], 30.0) && perto(b[2] - a[2], 30.0));
    assert!(perto(b[1] - a[1], -30.0) && perto(b[3] - a[3], -30.0));
    assert!(perto2(
        antes.opcoes[0].origem_caixa,
        depois.opcoes[0].origem_caixa
    ));
}

#[test]
fn montar_cortado_e_igual_a_montar_com_concreto_em_duas_escalas() {
    let lista = lista_sintetica();
    let pecas = pecas_do_corte();
    let base = corte_planta([0.0, 0.0], 50.0);
    let cortado = cortar_para(&base, &lista, &pecas).expect("corte");
    for escala in [25.0, 50.0] {
        let c = CorteGravado {
            escala,
            ..base.clone()
        };
        let a = montar_cortado(&cortado, &c, &pecas).expect("montado");
        let b = montar_com_concreto(&c, &lista, &pecas).expect("com concreto");
        assert_eq!(a.desenho.pontos, b.desenho.pontos, "escala {escala}");
        assert_eq!(a.desenho.linhas, b.desenho.linhas, "escala {escala}");
        assert_eq!(a.desenho.topos, b.desenho.topos, "escala {escala}");
        assert_eq!(a.desenho.concreto, b.desenho.concreto, "escala {escala}");
        assert_eq!(a.desenho.titulo, b.desenho.titulo, "escala {escala}");
        assert!(perto2(a.desenho.origem_caixa, b.desenho.origem_caixa));
    }
}

#[test]
fn canto_livre_passa_do_pilar_bim_armado_sem_mais_nada_no_desenho() {
    let _t = crate::armar::testes::trava();
    let mut host = FakeHost::default();
    armar_pilar(&mut host, "P1", 100.0);
    let canto = canto_livre(&host);
    // Pilar de 0,30 m centrado em x = 100 (`base` é o centro em planta): o concreto vai até 100,15; canto = 100,15 + 2.
    assert!(perto(canto[0], 102.15), "canto x = {}", canto[0]);
}

#[test]
fn canto_livre_passa_de_linha_desenhada_a_direita_do_pilar() {
    let _t = crate::armar::testes::trava();
    let mut host = FakeHost::default();
    armar_pilar(&mut host, "P1", 100.0);
    linha(&mut host, [300.0, 0.0], [310.0, 5.0]);
    assert!(perto(canto_livre(&host)[0], 312.0));
}

#[test]
fn canto_livre_ignora_solido_3d_sem_arame() {
    let mut host = FakeHost::default();
    host.add_entity(EntityType::Solid3D(
        ocs_plugin_api::host::document::entities::Solid3D::new(),
    ));
    assert!(perto2(canto_livre(&host), [0.0, 0.0]));
}

#[test]
fn canto_livre_conta_solido_3d_com_arame() {
    let mut host = FakeHost::default();
    let mut solido = ocs_plugin_api::host::document::entities::Solid3D::new();
    let arame = ocs_plugin_api::host::document::entities::Wire {
        points: vec![Vector3::new(50.0, 1.0, 0.0), Vector3::new(52.0, 4.0, 3.0)],
        ..Default::default()
    };
    solido.wires.push(arame);
    host.add_entity(EntityType::Solid3D(solido));
    assert!(perto2(canto_livre(&host), [54.0, 1.0]));
}

#[test]
fn canto_livre_ignora_folha_de_papel() {
    let mut host = FakeHost::default();
    host.doc
        .add_layout("TRS-ARM-P1-01")
        .expect("folha de papel");
    host.aba_ativa = Some("TRS-ARM-P1-01".to_owned());
    linha(&mut host, [500.0, 0.0], [510.0, 5.0]);
    host.aba_ativa = None;
    assert!(
        perto2(canto_livre(&host), [0.0, 0.0]),
        "a entidade da folha de papel não conta"
    );
}

#[test]
fn canto_livre_ignora_xline_que_e_infinita() {
    let mut host = FakeHost::default();
    host.add_entity(EntityType::XLine(
        ocs_plugin_api::host::document::entities::XLine::default(),
    ));
    assert!(perto2(canto_livre(&host), [0.0, 0.0]));
}

/// Clique e confirmação de `TRS_ARMAR` numa aresta do Revit (a janela com os padrões, e o passo que ela pede).
fn armar_aresta_do_revit(host: &mut FakeHost, handle: Handle) {
    crate::armar::guardar_alvo(Instant::now(), handle);
    despachar_janela(host);
    let mut janela = host.janela_aberta.take().expect("janela de TRS_ARMAR");
    let mapa = mapa_padrao(janela.as_ref());
    let passo = match janela.on_dialog_response(DialogResponse::Submitted(mapa)) {
        CommandStep::Dispatch(passo) => passo,
        outro => panic!("a janela não despachou: {outro:?}"),
    };
    assert!(crate::comandos::despachar(host, &passo), "{passo}");
    assert!(host.erros.is_empty(), "{:?}", host.erros);
}

/// Host com o concreto do Revit (`peças`) gravado e desenhado pelo `TRS_CONCRETO3D`.
fn host_com_revit(pecas: &[PecaConcreto]) -> FakeHost {
    let mut host = FakeHost::default();
    crate::armadura_concreto::gravar_concreto_dwg(&mut host, pecas).expect("concreto de teste");
    crate::concreto_3d::despachar(&mut host);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    host
}

/// Handle da aresta do 3D do sólido `k` da peça `peca`.
fn aresta_do_revit(host: &FakeHost, peca: &str) -> Handle {
    host.doc
        .entities()
        .map(|e| e.common().handle)
        .find(|h| {
            crate::concreto_3d::carimbo_do_concreto(host, *h)
                .is_some_and(|c| c.peca == peca && c.parte == crate::concreto_3d::Parte::Solido(0))
        })
        .expect("aresta do 3D")
}

/// Peça do Revit de uma caixa 0,30 × 0,30 × `altura`, com a origem `#<id>` e o nome do Revit `nome`.
fn pilar_do_revit(id: &str, nome: &str, altura: f64) -> PecaConcreto {
    let mut peca = caixa(id, [0.0, 0.0, 0.0], [0.30, 0.30, altura]);
    peca.nome = nome.into();
    peca
}

#[test]
fn clique_em_aresta_do_revit_armada_devolve_a_peca_com_nome_e_vertices() {
    let _t = crate::armar_revit::testes::trava();
    let mut host = host_com_revit(&[pilar_do_revit("#1", "Pilar P1:12", 3.0)]);
    let aresta = aresta_do_revit(&host, "#1");
    armar_aresta_do_revit(&mut host, aresta);
    let peca = peca_do_clique(&host, aresta).expect("peça armada");
    assert!(matches!(&peca.dados.origem, OrigemPeca::Ifc(o) if o == "#1.0"));
    assert_eq!(peca.nome, "Pilar P1:12");
    assert!(!peca.vertices.is_empty(), "o sólido do Revit tem vértices");
    assert!(peca.aviso.is_none());
}

#[test]
fn clique_em_aresta_do_revit_sem_armacao_pede_o_trs_armar() {
    let _t = crate::armar::testes::trava();
    let host = host_com_revit(&[pilar_do_revit("#1", "Pilar P1:12", 3.0)]);
    let aresta = aresta_do_revit(&host, "#1");
    assert_eq!(
        peca_do_clique(&host, aresta).err(),
        Some("a peça Pilar P1:12 não está armada; use TRS_ARMAR".to_owned())
    );
}

#[test]
fn clique_em_aresta_do_revit_que_mudou_devolve_o_aviso() {
    let _t = crate::armar_revit::testes::trava();
    let mut host = host_com_revit(&[pilar_do_revit("#1", "Pilar P1:12", 3.0)]);
    let aresta = aresta_do_revit(&host, "#1");
    armar_aresta_do_revit(&mut host, aresta);
    // A peça muda de altura (o número e o nome são os mesmos): a forma guardada não casa com ela.
    crate::armadura_concreto::gravar_concreto_dwg(
        &mut host,
        &[pilar_do_revit("#1", "Pilar P1:12", 3.2)],
    )
    .expect("concreto novo");
    crate::concreto_3d::despachar(&mut host);
    let nova = aresta_do_revit(&host, "#1");
    let peca = peca_do_clique(&host, nova).expect("peça armada, mas mudou");
    assert_eq!(peca.aviso.as_deref(), Some(AVISO_MUDOU));
}

#[test]
fn clique_no_solido_bim_com_linha_ilegivel_recusa_com_o_texto_de_ilegivel() {
    let _t = crate::armar::testes::trava();
    let mut host = FakeHost::default();
    let p1 = armar_pilar(&mut host, "P1", 10.0);
    // Troca as armações por uma linha que não se lê (tipo desconhecido), com a faixa de conjuntos de hoje.
    let entradas = vec![
        ocs_plugin_api::host::XRecordEntry::int16(70, 1),
        ocs_plugin_api::host::XRecordEntry::string(1, "A|99|B:P1|xx||1-1".to_owned()),
    ];
    host.update_xrecord(
        crate::projeto_dwg::DICIONARIO,
        crate::armar_dwg::NOME_PECAS,
        entradas,
    )
    .expect("linha ilegível de teste");
    assert_eq!(
        peca_do_clique(&host, p1).err(),
        Some(crate::armar::texto_ilegivel("P1"))
    );
}

#[test]
fn conjuntos_da_peca_separa_duas_pecas_iguais() {
    let _t = crate::armar::testes::trava();
    let mut host = FakeHost::default();
    let a = armar_pilar(&mut host, "P1", 10.0);
    let b = armar_pilar(&mut host, "P2", 10.0);
    let peca_a = peca_do_clique(&host, a).expect("P1");
    let peca_b = peca_do_clique(&host, b).expect("P2");
    let lista = crate::conjunto_dwg::ler_lista_completa(&host, "sem barras").expect("lista");
    let registro = ler_registro(&host).expect("registro");
    let da_a = conjuntos_da_peca(&registro, &lista, &peca_a.dados);
    let da_b = conjuntos_da_peca(&registro, &lista, &peca_b.dados);
    assert!(!da_a.is_empty() && !da_b.is_empty());
    assert!(
        da_a.iter().all(|i| !da_b.contains(i)),
        "conjuntos disjuntos"
    );
    let total = conjuntos_da_lista(&lista).len();
    assert_eq!(
        da_a.len() + da_b.len(),
        total,
        "cada conjunto é de uma peça"
    );
}

#[test]
fn canto_livre_com_pilar_revit_armado_passa_do_concreto() {
    let _t = crate::armar_revit::testes::trava();
    let mut host = host_com_revit(&[pilar_do_revit("#1", "Pilar P1:12", 3.0)]);
    let aresta = aresta_do_revit(&host, "#1");
    armar_aresta_do_revit(&mut host, aresta);
    assert!(
        perto(canto_livre(&host)[0], 2.30),
        "{}",
        canto_livre(&host)[0]
    );
}

#[test]
fn canto_livre_conta_as_barras_da_lista_sem_nenhuma_entidade() {
    // Só a lista de armaduras no desenho (nem entidade, nem concreto): o canto passa da barra mais à direita.
    let lista = lista_sintetica();
    let mut host = FakeHost::default();
    host.xrecords.insert(
        crate::armaduras::NOME_XRECORD.to_owned(),
        crate::armaduras::lista_para_entradas(&lista),
    );
    let conjuntos = aco_lista::corte::conjuntos_da_lista(&lista);
    let xmax = conjuntos
        .iter()
        .flat_map(|c| c.barras.iter().flatten())
        .map(|p| p[0])
        .fold(f64::MIN, f64::max);
    let canto = canto_livre(&host);
    assert!(
        perto(canto[0], xmax + FOLGA_CANTO_M),
        "canto {canto:?}, barra mais à direita {xmax}"
    );
}

/// Peça do Revit de caixa 0,30 × 0,30 × 3 m, com o id `id` (origem do concreto) e o nome `nome` do IFC.
fn peca_com_nome(id: &str, nome: &str) -> PecaConcreto {
    let mut peca = caixa(id, [0.0, 0.0, 0.0], [0.30, 0.30, 3.0]);
    peca.nome = nome.into();
    peca
}

/// Gravada de uma peça do Revit com a forma (`_forma`) do sólido `k` da peça `antes` (ou sem forma, se `None`).
fn gravada_com_forma(
    armacao: u32,
    origem: &str,
    nome: &str,
    antes: Option<&PecaConcreto>,
) -> PecaDaPrancha {
    PecaDaPrancha {
        armacao,
        origem: OrigemPeca::Ifc(origem.into()),
        nome: nome.into(),
        forma: antes
            .and_then(|p| crate::armar_ifc::assinatura(p, 0))
            .map(|s| s.para_texto())
            .unwrap_or_default(),
    }
}

/// Casa a gravada (armação, origem, nome e a peça de que a forma sai, ou sem forma) com as armações `cands` (id,
/// origem, nome e a peça de que a forma sai, ou sem forma). Devolve o id que casou.
fn casa_pela_forma(
    armacao: u32,
    gravada: (&str, &str, Option<&PecaConcreto>),
    cands: &[(u32, &str, Option<&str>, Option<&PecaConcreto>)],
) -> Option<u32> {
    let armacoes: Vec<DadosPeca> = cands
        .iter()
        .enumerate()
        .map(|(i, (id, origem, nome, forma))| {
            let n = u32::try_from(i + 1).unwrap_or(u32::MAX);
            let mut dados = armacao_ifc(*id, origem, *nome, (n, n));
            if let Some(s) = forma.and_then(|p| crate::armar_ifc::assinatura(p, 0)) {
                dados.campos.push((
                    crate::armar_revit::CHAVE_FORMA.to_owned(),
                    crate::conjunto_janela::CampoJanela::Texto(s.para_texto()),
                ));
            }
            dados
        })
        .collect();
    let (registro, lido) = registro_e_lido(cands.len(), armacoes);
    let (origem, nome, antes) = gravada;
    let g = gravada_com_forma(armacao, origem, nome, antes);
    armacao_da_gravada(&lido, &registro, &g).map(|a| a.dados.id)
}

#[test]
fn peca_ifc_acha_pela_forma_quando_o_nome_bate() {
    let peca = peca_com_nome("#9", "Pilar P1:9");
    let mut dados = armacao_ifc(4, "#9.0", Some("Pilar P1:9"), (1, 1));
    if let Some(s) = crate::armar_ifc::assinatura(&peca, 0) {
        dados.campos.push((
            crate::armar_revit::CHAVE_FORMA.to_owned(),
            crate::conjunto_janela::CampoJanela::Texto(s.para_texto()),
        ));
    }
    let (registro, lido) = registro_e_lido(1, vec![dados]);
    let achada = armacao_do_revit_gravada(
        &lido,
        &registro,
        &gravada_com_forma(4, "#9.0", "Pilar P1:9", Some(&peca)),
    );
    assert_eq!(achada.map(|d| d.id), Some(4));
    // Sem forma guardada, só o id e o nome casam (7G, passo a): a forma acha a peça depois da renumeração (passo b).
    let sem = armacao_do_revit_gravada(
        &lido,
        &registro,
        &gravada_com_forma(4, "#9.0", "Pilar P1:9", None),
    );
    assert_eq!(
        sem.map(|d| d.id),
        Some(4),
        "gravada sem forma casa pelo id e pelo nome (7G, passo a)"
    );
}

#[test]
fn peca_ifc_sem_nome_acha_pela_forma_com_numero_novo() {
    let peca = caixa("#9", [0.0, 0.0, 0.0], [0.30, 0.30, 3.0]);
    let mut dados = armacao_ifc(7, "#9.0", None, (1, 1));
    if let Some(s) = crate::armar_ifc::assinatura(&peca, 0) {
        dados.campos.push((
            crate::armar_revit::CHAVE_FORMA.to_owned(),
            crate::conjunto_janela::CampoJanela::Texto(s.para_texto()),
        ));
    }
    let (registro, lido) = registro_e_lido(1, vec![dados]);
    let achada = armacao_do_revit_gravada(
        &lido,
        &registro,
        &gravada_com_forma(4, "#9.0", "", Some(&peca)),
    );
    assert_eq!(achada.map(|d| d.id), Some(7), "rearmada com outro número");
    let outra = caixa("#8", [10.0, 10.0, 0.0], [10.30, 10.30, 3.0]);
    let de_outra = armacao_do_revit_gravada(
        &lido,
        &registro,
        &gravada_com_forma(4, "#8.0", "", Some(&outra)),
    );
    assert!(
        de_outra.is_none(),
        "forma de outra peça, sem nome, não casa"
    );
}

/// B1 e D1 (regra da 7G): tabela de casamento da peça do Revit gravada. Os casos dizem o passo que vale: número igual
/// com a mesma forma ou o nome compatível (a), forma igual de uma só (b), ou nada.
#[test]
fn b1_tabela_de_casamento_da_peca_do_revit() {
    let g9 = caixa("#9", [0.0, 0.0, 0.0], [0.30, 0.30, 3.0]);
    let h9 = caixa("#9", [0.0, 0.0, 0.0], [0.50, 0.50, 3.0]);
    let longe = caixa("#9", [10.0, 10.0, 0.0], [10.30, 10.30, 3.0]);
    let outra = caixa("#30", [0.0, 0.0, 0.0], [0.30, 0.30, 3.0]);
    let pouca = caixa("#9", [0.28, 0.0, 0.0], [1.0, 0.30, 3.0]);
    let grande = caixa("#9", [0.0, 0.0, 0.0], [3.0, 3.0, 3.0]);
    let com_nome = |id: &str, nome: &str, p: &PecaConcreto| {
        let mut q = p.clone();
        q.id = id.into();
        q.nome = nome.into();
        q
    };
    type Cand<'a> = (u32, &'a str, Option<&'a str>, Option<&'a PecaConcreto>);
    type Caso<'a> = (
        &'a str,
        Vec<PecaConcreto>,
        u32,
        (&'a str, &'a str, Option<&'a PecaConcreto>),
        Vec<Cand<'a>>,
        Option<u32>,
    );
    let casos: Vec<Caso> = vec![
        (
            "forma igual, nome igual",
            vec![com_nome("#9", "Pilar P1:9", &g9)],
            4,
            ("#9.0", "Pilar P1:9", Some(&g9)),
            vec![(7, "#9.0", Some("Pilar P1:9"), Some(&g9))],
            Some(7),
        ),
        (
            "renumerado, mesma forma e mesmo número",
            vec![com_nome("#50", "Pilar P1:9", &g9)],
            4,
            ("#9.0", "Pilar P1:9", Some(&g9)),
            vec![(7, "#50.0", Some("Pilar P1:9"), Some(&g9))],
            Some(7),
        ),
        (
            "tipo trocado com o mesmo número e a mesma forma",
            vec![com_nome("#123", "Viga B:123", &g9)],
            4,
            ("#123.0", "Pilar A:123", Some(&g9)),
            vec![(7, "#123.0", Some("Viga B:123"), Some(&g9))],
            Some(7),
        ),
        (
            "número diferente nunca casa, mesmo com a forma",
            vec![com_nome("#123", "Pilar A:456", &g9)],
            4,
            ("#123.0", "Pilar A:123", Some(&g9)),
            vec![(7, "#123.0", Some("Pilar A:456"), Some(&g9))],
            None,
        ),
        (
            "forma mudou, caixa com 10% em comum: a caixa não vale mais; não está mais armada (7G)",
            vec![com_nome("#9", "Pilar P1:9", &h9)],
            4,
            ("#9.0", "Pilar P1:9", Some(&g9)),
            vec![(7, "#9.0", Some("Pilar P1:9"), Some(&h9))],
            None,
        ),
        (
            "forma mudou, sem caixa em comum, nome de uma peça só: o nome não vale mais; não está mais armada (7G)",
            vec![com_nome("#9", "Pilar P1:9", &longe)],
            4,
            ("#9.0", "Pilar P1:9", Some(&g9)),
            vec![(7, "#9.0", Some("Pilar P1:9"), Some(&longe))],
            None,
        ),
        (
            "forma mudou, pouca caixa em comum, nome repetido no concreto",
            vec![
                com_nome("#9", "Pilar P1:9", &g9),
                com_nome("#30", "Pilar P1:9", &outra),
            ],
            4,
            ("#9.0", "Pilar P1:9", Some(&g9)),
            vec![(7, "#9.0", Some("Pilar P1:9"), Some(&pouca))],
            None,
        ),
        (
            "gravada sem forma",
            vec![com_nome("#9", "Pilar P1:9", &g9)],
            4,
            ("#9.0", "Pilar P1:9", None),
            vec![(7, "#9.0", Some("Pilar P1:9"), Some(&g9))],
            None,
        ),
        (
            "duas candidatas de forma igual, uma de id igual",
            vec![com_nome("#9", "Pilar P1:9", &g9)],
            8,
            ("#9.0", "Pilar P1:9", Some(&g9)),
            vec![
                (7, "#9.0", Some("Pilar P1:9"), Some(&g9)),
                (8, "#9.0", Some("Pilar P1:9"), Some(&g9)),
            ],
            Some(8),
        ),
        (
            "tipo trocado e forma mudada, com o id e o número do elemento iguais (armada por cima)",
            vec![com_nome("#9", "Pilar P1 50:9", &h9)],
            4,
            ("#9.0", "Pilar P1 30:9", Some(&g9)),
            vec![(4, "#9.0", Some("Pilar P1 50:9"), Some(&h9))],
            Some(4),
        ),
        (
            "id e forma iguais, nome sem número trocado",
            vec![com_nome("#9", "Pilar Y", &g9)],
            4,
            ("#9.0", "Pilar X", Some(&g9)),
            vec![(4, "#9.0", Some("Pilar Y"), Some(&g9))],
            Some(4),
        ),
        (
            "id igual, nome e forma de outra peça (a armação da que saiu do IFC ficou com a vizinha)",
            vec![com_nome("#9", "Pilar Y", &h9)],
            4,
            ("#9.0", "Pilar X", Some(&g9)),
            vec![(4, "#9.0", Some("Pilar Y"), Some(&h9))],
            None,
        ),
        (
            "duas candidatas de forma igual, sem id igual",
            vec![com_nome("#9", "Pilar P1:9", &g9)],
            4,
            ("#9.0", "Pilar P1:9", Some(&g9)),
            vec![
                (7, "#9.0", Some("Pilar P1:9"), Some(&g9)),
                (8, "#9.0", Some("Pilar P1:9"), Some(&g9)),
            ],
            None,
        ),
        (
            "caixa pequena dentro de uma grande: a caixa não vale mais; não está mais armada (7G)",
            vec![com_nome("#9", "Pilar P1:9", &grande)],
            4,
            ("#9.0", "Pilar P1:9", Some(&g9)),
            vec![(7, "#9.0", Some("Viga Q:9"), Some(&grande))],
            None,
        ),
        (
            "nome de outra peça com o mesmo número, sem forma nem caixa em comum: não casa (d)",
            vec![com_nome("#9", "Pilar P1:9", &g9)],
            4,
            ("#9.0", "Pilar P1:9", Some(&g9)),
            vec![(7, "#9.0", Some("Viga Q:9"), Some(&longe))],
            None,
        ),
    ];
    for (rotulo, _pecas, armacao, gravada, cands, esperado) in casos {
        assert_eq!(
            casa_pela_forma(armacao, gravada, &cands),
            esperado,
            "caso «{rotulo}»"
        );
    }
}

/// Bloco de registro com o nome dado; devolve o handle dele.
fn bloco_com_linha(h: &mut FakeHost, nome: &str, a: [f64; 2], b: [f64; 2]) -> Handle {
    let mut br = ocs_plugin_api::host::document::tables::BlockRecord::new(nome);
    let hd = h.doc.allocate_handle();
    br.handle = hd;
    h.doc.block_records.add(br).expect("bloco");
    let mut l = Line::from_points(Vector3::new(a[0], a[1], 0.0), Vector3::new(b[0], b[1], 0.0));
    l.common.owner_handle = hd;
    h.add_entity(EntityType::Line(l));
    hd
}

/// Caixa em planta de `canto_livre`, com um bloco inserido em (11; 20) pelo `ins` dado.
fn canto_com_insercao(ins: ocs_plugin_api::host::document::entities::Insert) -> [f64; 2] {
    let mut h = FakeHost::default();
    bloco_com_linha(&mut h, "PLANTA", [0.0, 0.0], [5.0, 4.0]);
    h.add_entity(EntityType::Insert(ins));
    canto_livre(&h)
}

#[test]
fn canto_livre_mede_o_bloco_inserido_com_escala_rotacao_e_matriz() {
    use ocs_plugin_api::host::document::entities::Insert;
    use std::f64::consts::FRAC_PI_2;
    let ponto = || Vector3::new(11.0, 20.0, 0.0);
    // Escala 2: a caixa vai de (11; 20) a (21; 28): canto em x = 23.
    let c = canto_com_insercao(Insert::new("PLANTA", ponto()).with_scale(2.0, 2.0, 1.0));
    assert!(perto2(c, [23.0, 20.0]), "escala 2: {c:?}");
    // Giro de 90°: (0..5; 0..4) vira (−4..0; 0..5): a caixa vai de (7; 20) a (11; 25): canto em x = 13.
    let c = canto_com_insercao(Insert::new("PLANTA", ponto()).with_rotation(FRAC_PI_2));
    assert!(perto2(c, [13.0, 20.0]), "giro: {c:?}");
    // Matriz de 3 colunas a 10 m: a caixa vai até x = 36: canto em x = 38.
    let mut matriz = Insert::new("PLANTA", ponto());
    matriz.column_count = 3;
    matriz.column_spacing = 10.0;
    let c = canto_com_insercao(matriz);
    assert!(perto2(c, [38.0, 20.0]), "matriz: {c:?}");
}

#[test]
fn canto_livre_mede_bloco_dentro_de_bloco_e_definicao_vazia_como_ponto() {
    use ocs_plugin_api::host::document::entities::Insert;
    // Bloco «EXTERNO» com um «PLANTA» dentro, em (1; 1): a caixa do externo vai de (12; 21) a (17; 25).
    let mut h = FakeHost::default();
    bloco_com_linha(&mut h, "PLANTA", [0.0, 0.0], [5.0, 4.0]);
    let externo = bloco_com_linha(&mut h, "EXTERNO", [0.0, 0.0], [0.0, 0.0]);
    let mut dentro = Insert::new("PLANTA", Vector3::new(1.0, 1.0, 0.0));
    dentro.common.owner_handle = externo;
    h.add_entity(EntityType::Insert(dentro));
    h.add_entity(EntityType::Insert(Insert::new(
        "EXTERNO",
        Vector3::new(11.0, 20.0, 0.0),
    )));
    let c = canto_livre(&h);
    assert!(perto2(c, [19.0, 21.0]), "bloco dentro de bloco: {c:?}");
    // Definição vazia: o bloco vale pelo ponto de inserção (11; 20).
    let mut vazio = FakeHost::default();
    bloco_com_linha(&mut vazio, "PLANTA", [0.0, 0.0], [5.0, 4.0]);
    let _ = vazio
        .doc
        .block_records
        .add(ocs_plugin_api::host::document::tables::BlockRecord::new(
            "VAZIO",
        ));
    vazio.add_entity(EntityType::Insert(Insert::new(
        "VAZIO",
        Vector3::new(11.0, 20.0, 0.0),
    )));
    let c = canto_livre(&vazio);
    assert!(perto2(c, [13.0, 20.0]), "definição vazia: {c:?}");
}

/// Bloco com `n` inserções do bloco `filho`, em x = 0, 10, 20… (cada uma com o ponto de inserção no próprio x).
fn bloco_com_filhos(h: &mut FakeHost, nome: &str, filho: &str, n: usize) -> Handle {
    let mut br = ocs_plugin_api::host::document::tables::BlockRecord::new(nome);
    let hd = h.doc.allocate_handle();
    br.handle = hd;
    h.doc.block_records.add(br).expect("bloco");
    for i in 0..n {
        let mut ins = ocs_plugin_api::host::document::entities::Insert::new(
            filho,
            Vector3::new(10.0 * i as f64, 0.0, 0.0),
        );
        ins.common.owner_handle = hd;
        h.add_entity(EntityType::Insert(ins));
    }
    hd
}

/// Cadeia B0 → B1 → B2 → B3 (oito inserções de cada no seguinte); B3 tem uma linha de (0;0) a (1;0).
fn cadeia_de_blocos(h: &mut FakeHost, n: usize) {
    bloco_com_linha(h, "B3", [0.0, 0.0], [1.0, 0.0]);
    bloco_com_filhos(h, "B2", "B3", n);
    bloco_com_filhos(h, "B1", "B2", n);
    bloco_com_filhos(h, "B0", "B1", n);
}

#[test]
fn cache_de_definicao_mede_cada_bloco_uma_vez_por_nivel() {
    // Oito inserções por bloco: a caixa de B0 vai de 0 a 7·10·3 + 1 = 211 em x; inserido em (5; 5), sai de 5 a 216.
    use ocs_plugin_api::host::document::entities::Insert;
    let mut h = FakeHost::default();
    cadeia_de_blocos(&mut h, 8);
    let modelo = Modelo::new(&h.doc);
    let ins = Insert::new("B0", Vector3::new(5.0, 5.0, 0.0));
    assert_eq!(modelo.caixa_de_desenho(&ins), Some([5.0, 5.0, 216.0, 5.0]));
    // Quatro níveis (B0 a B3), cada um medido uma vez; a segunda medida só lê o que já está pronto.
    assert_eq!(modelo.definicoes.borrow().len(), 4);
    assert_eq!(modelo.caixa_de_desenho(&ins), Some([5.0, 5.0, 216.0, 5.0]));
    assert_eq!(modelo.definicoes.borrow().len(), 4);
}

#[test]
#[ignore = "medição de tempo (m8): cadeia de 10 inserções por bloco, 4 níveis; rodar com --ignored"]
fn cache_de_definicao_mede_bloco_aninhado_em_menos_de_1_segundo() {
    use ocs_plugin_api::host::document::entities::Insert;
    use std::time::Instant;
    let mut h = FakeHost::default();
    cadeia_de_blocos(&mut h, 10);
    let modelo = Modelo::new(&h.doc);
    let ins = Insert::new("B0", Vector3::new(5.0, 5.0, 0.0));
    let inicio = Instant::now();
    let caixa = modelo.caixa_de_desenho(&ins);
    let decorrido = inicio.elapsed();
    // B2 vai de 0 a 91, B1 de 0 a 181, B0 de 0 a 271 (cada nível soma 90 + a caixa do de dentro); inserido em 5, sai em 276.
    assert_eq!(caixa, Some([5.0, 5.0, 276.0, 5.0]));
    assert!(decorrido.as_secs_f64() < 1.0, "{decorrido:?}");
}

#[test]
fn modelo_so_devolve_o_que_esta_no_model() {
    let mut h = FakeHost::default();
    let bloco = bloco_com_linha(&mut h, "DEF", [0.0, 0.0], [1.0, 0.0]);
    let no_model = h.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(0.0, 5.0, 0.0),
        Vector3::new(1.0, 5.0, 0.0),
    )));
    let modelo = Modelo::new(h.document());
    let handles: Vec<Handle> = modelo
        .entidades()
        .iter()
        .map(|e| e.common().handle)
        .collect();
    assert!(handles.contains(&no_model), "{handles:?}");
    assert!(
        !handles.iter().any(|hd| h
            .doc
            .entities()
            .any(|e| e.common().owner_handle == bloco && e.common().handle == *hd)),
        "a linha da definição não é do Model"
    );
}

#[test]
fn canto_da_peca_usa_a_base_da_peca_e_nao_a_do_desenho() {
    // O desenho tem uma linha na origem (y = 0); a peça está em UTM (y = 7 000 000): o corte vai à base da peça.
    let mut h = FakeHost::default();
    linha(&mut h, [0.0, 0.0], [1.0, 0.0]);
    let peca = PecaArmada {
        dados: DadosPeca {
            id: 1,
            origem: OrigemPeca::Bim("P1".into()),
            tipo: TipoArmacao::Pilar,
            campos: Vec::new(),
            primeiro: 1,
            ultimo: 1,
        },
        nome: "P1".into(),
        vertices: vec![[650_000.0, 7_000_000.0, 0.0], [650_000.3, 7_000_000.4, 3.0]],
        aviso: None,
        seguiu_mudanca: false,
    };
    let c = canto_da_peca(&h, &peca, &ListaDeFerros::default(), &[]);
    assert!(perto(c[1], 7_000_000.0), "y do canto: {c:?}");
    assert!(perto(c[0], canto_livre(&h)[0]), "x do canto: {c:?}");
}

/// Laje de 5 × 4 m com o topo em `topo`, armada pelo padrão de `TRS_ARMAR` com a malha da face superior desligada.
fn laje_so_com_malha_inferior(host: &mut FakeHost, topo: f64) -> Handle {
    let laje = ElementoBim::LajeMacica {
        id: "L1".to_owned(),
        pavimento: "Térreo".to_owned(),
        contorno_xy: vec![[0.0, 0.0], [5.0, 0.0], [5.0, 4.0], [0.0, 4.0]],
        cota_topo: topo,
        espessura: 0.20,
        material: MaterialConcreto::padrao(),
    };
    let handle = criar_elemento(host, laje).expect("laje");
    guardar_alvo(Instant::now(), handle);
    despachar_janela(host);
    let mut janela = host.janela_aberta.take().expect("janela de TRS_ARMAR");
    let mut mapa = mapa_padrao(janela.as_ref());
    mapa.insert(
        "sup".to_owned(),
        DialogValue::Choice {
            index: 1,
            text: String::new(),
        },
    );
    let _ = janela.on_dialog_response(DialogResponse::Submitted(mapa));
    executar_armar(host);
    assert!(host.erros.is_empty(), "{:?}", host.erros);
    handle
}

/// R-O (7D2e): os cortes da laje com só a malha inferior ficam na janela do concreto (cota de cima até o topo + 0,10 m).
#[test]
fn r_o_laje_so_com_malha_inferior_nao_passa_do_topo_do_concreto() {
    let _t = crate::armar::testes::trava();
    let mut host = FakeHost::default();
    let handle = laje_so_com_malha_inferior(&mut host, 10.0);
    let lista = ler_lista_completa(&host, "").expect("lista");
    let registro = ler_registro(&host).expect("registro");
    let peca = peca_do_clique(&host, handle).expect("peça da laje");
    let indices = conjuntos_da_peca(&registro, &lista, &peca.dados);
    let cortes = cortes_propostos(&lista, &indices, &peca).expect("cortes");
    let mut vistos = 0;
    for corte in &cortes {
        if let PlanoProposto::Vertical { cotas, .. } = &corte.plano {
            vistos += 1;
            // Topo do concreto 10,00 m: o corte mostra o topo inteiro, com a folga da janela (0,15 m).
            let folga = civil_base::tol::JANELA_CORTE_PECA;
            assert!(
                cotas[1] >= 10.0 && cotas[1] <= 10.0 + folga + 1e-9,
                "corte {} com cota de cima {:.6}: fora de [topo, topo + {folga}]",
                corte.papel,
                cotas[1]
            );
        }
    }
    assert!(vistos > 0, "a laje tem cortes verticais");
}

/// R-A (7D2e): barra cujo conjunto o registro não tem não é peça armada, mesmo que a armação de faixa o cubra.
#[test]
fn r_a_barra_de_conjunto_que_o_registro_nao_tem_nao_e_peca() {
    let _t = crate::armar::testes::trava();
    let mut host = FakeHost::default();
    let _pilar = armar_pilar(&mut host, "P1", 10.0);
    let mut registro = ler_registro(&host).expect("registro");
    let ultimo = registro.conjuntos.last().map(|c| c.id).expect("conjunto");
    let barra = host
        .doc
        .entities()
        .find(|e| id_do_carimbo(e) == Some(ultimo))
        .map(|e| e.common().handle)
        .expect("barra do último conjunto");
    // A barra fica no desenho; o registro perde só o conjunto dela.
    registro.conjuntos.retain(|c| c.id != ultimo);
    crate::conjunto_dwg::gravar_registro(&mut host, &registro).expect("grava registro");
    let resultado = peca_do_clique(&host, barra);
    assert!(
        resultado.is_err(),
        "barra sem conjunto no registro não é peça: {resultado:?}"
    );
}

#[test]
fn caixa_do_ponto_so_le_coordenada_finita_e_menor_que_1e9() {
    assert!(caixa_do_ponto([1.0, 2.0, 9.0]).is_some());
    assert!(caixa_do_ponto([1.0e9, 0.0, 0.0]).is_none());
    assert!(caixa_do_ponto([0.0, -2.0e9, 0.0]).is_none());
    assert!(caixa_do_ponto([f64::NAN, 0.0, 0.0]).is_none());
    assert!(caixa_do_ponto([0.0, f64::INFINITY, 0.0]).is_none());
}

#[test]
fn caixa_do_bloco_com_normal_no_plano_leva_a_escala_z_ao_mundo() {
    // Normal (1; 0; 0): o z do bloco vai para o x do mundo. Linha de (0; 0; 0) a (0; 0; 1) com escala z 3 = de 0 a 3 em x.
    use ocs_plugin_api::host::document::entities::Insert;
    let mut h = FakeHost::default();
    let mut br = ocs_plugin_api::host::document::tables::BlockRecord::new("VERT");
    let hd = h.doc.allocate_handle();
    br.handle = hd;
    h.doc.block_records.add(br).expect("bloco");
    let mut l = Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(0.0, 0.0, 1.0));
    l.common.owner_handle = hd;
    h.add_entity(EntityType::Line(l));
    let mut ins = Insert::new("VERT", Vector3::new(0.0, 0.0, 0.0)).with_scale(1.0, 1.0, 3.0);
    ins.normal = Vector3::new(1.0, 0.0, 0.0);
    let modelo = Modelo::new(&h.doc);
    let caixa = modelo.caixa_de_desenho(&ins).expect("caixa");
    assert!((caixa[2] - 3.0).abs() < 1e-9, "{caixa:?}");
    assert!(caixa[0].abs() < 1e-9 && caixa[1].abs() < 1e-9, "{caixa:?}");
}

#[test]
fn peca_ifc_armada_de_novo_com_a_mesma_forma_nao_conta_como_mudanca() {
    // (b): a peça foi desarmada e armada de novo (outro número, mesma forma e mesmo nome): é ela, sem «mudou».
    let peca = peca_com_nome("#9", "Pilar P1:9");
    let mut dados = armacao_ifc(7, "#9.0", Some("Pilar P1:9"), (1, 1));
    if let Some(s) = crate::armar_ifc::assinatura(&peca, 0) {
        dados.campos.push((
            crate::armar_revit::CHAVE_FORMA.to_owned(),
            crate::conjunto_janela::CampoJanela::Texto(s.para_texto()),
        ));
    }
    let (registro, lido) = registro_e_lido(1, vec![dados]);
    let achada = armacao_da_gravada(
        &lido,
        &registro,
        &gravada_com_forma(4, "#9.0", "Pilar P1:9", Some(&peca)),
    );
    let achada = achada.expect("(b) acha a armação de forma igual");
    assert_eq!(achada.dados.id, 7);
    assert!(!achada.mudou, "forma igual: a peça não mudou");
}

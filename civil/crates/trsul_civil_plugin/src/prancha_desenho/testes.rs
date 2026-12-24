//! Testes de `prancha_desenho` sobre o `FakeHost`: criar, refazer, mover, apagar, PDF e as recusas.

use std::path::PathBuf;

use ocs_plugin_api::host::document::Layer;
use ocs_plugin_api::host::document::entities::BoundaryEdge;
use ocs_plugin_api::host::{CommandRequest, Handle};

use super::*;
use crate::armadura_concreto::gravar_concreto_dwg;
use crate::armadura_corte::CamposCorte;
use crate::armadura_corte_comando::{Pedido as PedidoCorte, executar_corte_com};
use crate::armaduras::{NOME_XRECORD, lista_para_entradas};
use crate::prancha_comando::COMANDO_APAGAR;
use crate::prancha_registro::{PranchaGravada, RegistroPranchas, SeloObra, ler_registro};
use crate::teste_host::FakeHost;
use aco_lista::concreto::PecaConcreto;

const COMANDO_TESTE: &str = "TRS_ARMADURAPRANCHA";

fn lista_sintetica() -> aco_lista::ListaDeFerros {
    let caminho = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../aco_lista/tests/dados/eixos_sintetico.ifc"
    );
    let texto = std::fs::read_to_string(caminho).expect("IFC sintético");
    aco_lista::ler_ifc_armaduras(&texto).expect("lista do sintético")
}

/// Host com a lista do sintético e dois cortes verticais gravados (`A` e `B`), desenhados como o comando faz.
pub(crate) fn com_dois_cortes() -> FakeHost {
    let lista = lista_sintetica();
    let mut h = FakeHost::default();
    h.xrecords
        .insert(NOME_XRECORD.to_owned(), lista_para_entradas(&lista));
    for (nome, x) in [("A", 10.5), ("B", 10.5)] {
        let pedido = PedidoCorte {
            a: [x, 15.0, 0.0],
            b: [x, 25.0, 0.0],
            campos: Some(CamposCorte {
                nome: nome.into(),
                vertical: true,
                profundidade: "0,5".into(),
                cota_planta: "0".into(),
                cota_min: String::new(),
                cota_max: String::new(),
                escala: "50".into(),
                completa: false,
            }),
            insercao: Some([if nome == "A" { 0.0 } else { 40.0 }, 0.0]),
        };
        executar_corte_com(&mut h, &pedido);
    }
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    h.sequencia.clear();
    h.eventos.clear();
    h.infos.clear();
    h.sujo = false;
    h
}

fn prancha(nome: &str, cortes: &[&str]) -> PranchaGravada {
    PranchaGravada {
        nome: nome.into(),
        formato: FormatoFolha::A1,
        cortes: cortes.iter().map(|c| (*c).to_owned()).collect(),
        avulsas: false,
        titulo: String::new(),
        desenho: String::new(),
        data: String::new(),
        observacoes: String::new(),
        revisoes: Vec::new(),
    }
}

fn registro(pranchas: Vec<PranchaGravada>) -> RegistroPranchas {
    RegistroPranchas {
        obra: SeloObra {
            cliente: "Cliente de teste".into(),
            obra: "Obra de teste".into(),
            projeto: "Projeto de teste".into(),
            responsavel: "Responsável de teste".into(),
            registro: "000".into(),
            projetista: "Projetista de teste".into(),
            visto: "Visto de teste".into(),
            desenhista: "Desenhista de teste".into(),
        },
        pranchas,
    }
}

fn nomes(lista: &[&str]) -> Vec<String> {
    lista.iter().map(|s| (*s).to_owned()).collect()
}

/// Nomes dos layouts `TRS-ARM-…` no desenho.
fn layouts(h: &FakeHost) -> Vec<String> {
    h.doc
        .objects
        .values()
        .filter_map(|o| match o {
            ObjectType::Layout(l) => Some(l.name.clone()),
            _ => None,
        })
        .collect()
}

/// Viewports de prancha `nome` (XDATA `ARMADURA_PRANCHA_JANELA`).
fn viewports_de(h: &FakeHost, nome: &str) -> Vec<(String, Viewport)> {
    h.doc
        .entities()
        .filter_map(|e| match e {
            EntityType::Viewport(vp) => {
                let r = h.read_record(e.common().handle, APP_XDATA)?;
                match (r.values.first(), r.values.get(2), r.values.get(3)) {
                    (
                        Some(XDataValue::String(c)),
                        Some(XDataValue::String(n)),
                        Some(XDataValue::String(corte)),
                    ) if c == CLASSE_JANELA && n == nome => {
                        Some((corte.clone(), vp.as_ref().clone()))
                    }
                    _ => None,
                }
            }
            _ => None,
        })
        .collect()
}

fn vp_do_corte(h: &FakeHost, nome: &str, corte: &str) -> Viewport {
    viewports_de(h, nome)
        .into_iter()
        .find(|(c, _)| c == corte)
        .map(|(_, v)| v)
        .expect("viewport do corte")
}

/// Entidades de prancha `nome` que não têm o XDATA da prancha (nem ele nem o de viewport).
fn sem_xdata_da_prancha(h: &FakeHost, nome: &str) -> usize {
    h.doc
        .entities()
        .filter(|e| {
            h.read_record(e.common().handle, APP_XDATA).is_some_and(
                |r| matches!(r.values.get(2), Some(XDataValue::String(n)) if n == nome),
            )
        })
        .count()
}

fn eventos_de_mudanca(h: &FakeHost) -> usize {
    h.sequencia
        .iter()
        .filter(|s| s.as_str() == "add" || s.as_str() == "remove" || s.starts_with("begin:"))
        .count()
}

/// Move a entidade `h` por `(dx, dy)` (metros ou mm, conforme o desenho).
fn mover_entidade(h: &mut FakeHost, handle: Handle, dx: f64, dy: f64) {
    for ent in h.doc.entities_mut() {
        if ent.common().handle != handle {
            continue;
        }
        match ent {
            EntityType::Viewport(vp) => {
                vp.center.x += dx;
                vp.center.y += dy;
            }
            EntityType::Line(l) => {
                l.start.x += dx;
                l.start.y += dy;
                l.end.x += dx;
                l.end.y += dy;
            }
            EntityType::Text(t) => {
                t.insertion_point.x += dx;
                t.insertion_point.y += dy;
            }
            EntityType::LwPolyline(p) => {
                for v in p.vertices.iter_mut() {
                    v.location.x += dx;
                    v.location.y += dy;
                }
            }
            EntityType::Circle(c) => {
                c.center.x += dx;
                c.center.y += dy;
            }
            EntityType::Hatch(hachura) => {
                for borda in hachura.paths.iter_mut().flat_map(|c| c.edges.iter_mut()) {
                    if let BoundaryEdge::CircularArc(arco) = borda {
                        arco.center.x += dx;
                        arco.center.y += dy;
                    }
                }
            }
            outra => panic!("mover_entidade não move {:?}", outra.common().handle),
        }
    }
}

/// Move todas as entidades do corte `nome` (XDATA `ARMADURA_CORTE` ou `ARMADURA_CORTE_TEXTO`) por `(dx, dy)`.
fn mover_corte(h: &mut FakeHost, nome: &str, dx: f64, dy: f64) {
    let alvos: Vec<Handle> = h
        .doc
        .entities()
        .map(|e| e.common().handle)
        .filter(|hd| e_do_corte(h, *hd, nome))
        .collect();
    for hd in alvos {
        mover_entidade(h, hd, dx, dy);
    }
}

/// Entidade de usuário (sem XDATA) no layout `layout`: uma linha.
fn linha_do_usuario(h: &mut FakeHost, layout: &str) {
    let bloco = h
        .doc
        .objects
        .values()
        .find_map(|o| match o {
            ObjectType::Layout(l) if l.name == layout => Some(l.block_record),
            _ => None,
        })
        .expect("layout");
    let mut linha = Line::from_points(
        ocs_plugin_api::host::document::types::Vector3::new(0.0, 0.0, 0.0),
        ocs_plugin_api::host::document::types::Vector3::new(5.0, 5.0, 0.0),
    );
    linha.common.owner_handle = bloco;
    linha.common.layer = "0".into();
    h.add_entity(EntityType::Line(linha));
}

fn tmp_dir(nome: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("trsul-7c2-{}-{nome}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("pasta temporária");
    dir
}

#[test]
fn criar_com_dois_cortes_faz_uma_folha_dois_viewports_e_um_grupo() {
    let mut h = com_dois_cortes();
    executar_pranchas(
        &mut h,
        COMANDO_TESTE,
        &registro(vec![prancha("P1", &["A", "B"])]),
        &nomes(&["P1"]),
        false,
        false,
    );
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(ler_registro(&h).expect("registro").pranchas.len(), 1);
    assert!(
        layouts(&h).contains(&"TRS-ARM-P1-01".to_owned()),
        "{:?}",
        layouts(&h)
    );
    assert_eq!(viewports_de(&h, "P1").len(), 2);
    let begins = h
        .sequencia
        .iter()
        .filter(|s| s.starts_with("begin:"))
        .count();
    let ends = h.sequencia.iter().filter(|s| *s == "end").count();
    assert_eq!((begins, ends), (1, 1));
    // Toda entidade da prancha tem o XDATA e está no layout (dono = bloco do layout).
    let bloco = h
        .doc
        .objects
        .values()
        .find_map(|o| match o {
            ObjectType::Layout(l) if l.name == "TRS-ARM-P1-01" => Some(l.block_record),
            _ => None,
        })
        .expect("bloco");
    let da_prancha: Vec<&EntityType> = h
        .doc
        .entities()
        .filter(|e| {
            h.read_record(e.common().handle, APP_XDATA).is_some_and(
                |r| matches!(r.values.get(2), Some(XDataValue::String(n)) if n == "P1"),
            )
        })
        .collect();
    assert!(!da_prancha.is_empty());
    assert!(da_prancha.iter().all(|e| e.common().owner_handle == bloco));
    assert!(h.sujo);
}

#[test]
fn viewport_tem_alvo_no_modelo_travado_e_altura_da_vista_sem_minimo() {
    let j = JanelaDaFolha {
        corte: "A".into(),
        centro_mm: [100.0, 80.0],
        tamanho_mm: [44.0, 20.0],
        alvo_modelo: [10.0, 21.5],
        altura_vista_m: 0.38,
    };
    let e = janela_em_entidade(&j, Handle::NULL, "P1", 0, false);
    let EntityType::Viewport(vp) = e else {
        panic!("viewport esperado");
    };
    assert!((vp.view_height - 0.38).abs() < 1e-9, "{}", vp.view_height);
    assert!(vp.status.locked);
    assert!((vp.view_target.x - 10.0).abs() < 1e-9 && (vp.view_target.y - 21.5).abs() < 1e-9);
    assert!(vp.view_center.x.abs() < 1e-12 && vp.view_center.y.abs() < 1e-12);
    assert!((vp.center.x - 100.0).abs() < 1e-9 && (vp.center.y - 80.0).abs() < 1e-9);
}

#[test]
fn viewport_criado_tem_altura_da_vista_pela_escala() {
    let mut h = com_dois_cortes();
    executar_pranchas(
        &mut h,
        COMANDO_TESTE,
        &registro(vec![prancha("P1", &["A"])]),
        &nomes(&["P1"]),
        false,
        false,
    );
    let vp = vp_do_corte(&h, "P1", "A");
    assert!(
        (vp.view_height - vp.height * 50.0 / 1000.0).abs() < 1e-9,
        "{} {}",
        vp.view_height,
        vp.height
    );
    assert!(vp.status.locked);
}

#[test]
fn corte_movido_sem_refazer_anda_o_alvo_e_nao_muda_o_registro() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    let antes = vp_do_corte(&h, "P1", "A").view_target.x;
    let xrecord_antes = h.xrecords.get("ARMADURA_CORTES").cloned();
    mover_corte(&mut h, "A", 0.5, 0.0);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let depois = vp_do_corte(&h, "P1", "A").view_target.x;
    assert!((depois - antes - 0.5).abs() < 1e-6, "{antes} {depois}");
    assert_eq!(h.xrecords.get("ARMADURA_CORTES").cloned(), xrecord_antes);
}

#[test]
fn refazer_sem_mudanca_mantem_as_pecas_e_a_linha_do_usuario() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    linha_do_usuario(&mut h, "TRS-ARM-P1-01");
    let pecas_antes = sem_xdata_da_prancha(&h, "P1");
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), true, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(sem_xdata_da_prancha(&h, "P1"), pecas_antes);
    let bloco = h.doc.objects.values().find_map(|o| match o {
        ObjectType::Layout(l) if l.name == "TRS-ARM-P1-01" => Some(l.block_record),
        _ => None,
    });
    let do_usuario = h
        .doc
        .entities()
        .filter(|e| {
            matches!(e, EntityType::Line(_))
                && Some(e.common().owner_handle) == bloco
                && h.read_record(e.common().handle, APP_XDATA).is_none()
        })
        .count();
    assert_eq!(do_usuario, 1);
}

#[test]
fn viewport_movido_fica_no_lugar_novo_em_dois_refazeres() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    let hd = h
        .doc
        .entities()
        .find_map(|e| match e {
            EntityType::Viewport(_)
                if h.read_record(e.common().handle, APP_XDATA).is_some_and(
                    |r| matches!(r.values.get(3), Some(XDataValue::String(c)) if c == "A"),
                ) =>
            {
                Some(e.common().handle)
            }
            _ => None,
        })
        .expect("viewport A");
    let centro0 = vp_do_corte(&h, "P1", "A").center;
    mover_entidade(&mut h, hd, 12.0, -7.0);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), true, false);
    let c1 = vp_do_corte(&h, "P1", "A").center;
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), true, false);
    let c2 = vp_do_corte(&h, "P1", "A").center;
    assert!(
        (c1.x - (centro0.x + 12.0)).abs() < 1e-6,
        "{} {}",
        c1.x,
        centro0.x
    );
    assert!(
        (c1.y - (centro0.y - 7.0)).abs() < 1e-6,
        "{} {}",
        c1.y,
        centro0.y
    );
    assert!((c2.x - c1.x).abs() < 1e-6 && (c2.y - c1.y).abs() < 1e-6);
}

#[test]
fn folha_que_sobra_sai_sem_desenho_do_usuario_e_fica_com_aviso_com_ele() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    // Uma folha 02 da prancha, com uma peça dela (XDATA), que a prancha de 1 folha não usa mais.
    let peca_da_prancha = |h: &mut FakeHost, x: f64| {
        let bloco = h
            .doc
            .objects
            .values()
            .find_map(|o| match o {
                ObjectType::Layout(l) if l.name == "TRS-ARM-P1-02" => Some(l.block_record),
                _ => None,
            })
            .expect("bloco 02");
        let mut linha =
            Line::from_points(Vector3::new(x, 0.0, 0.0), Vector3::new(x + 1.0, 0.0, 0.0));
        linha.common.owner_handle = bloco;
        linha
            .common
            .extended_data
            .add_record(carimbo(CLASSE_PRANCHA, "P1", &[]));
        h.add_entity(EntityType::Line(linha));
    };
    h.table_operation(TableOperation::LayoutCreate {
        name: "TRS-ARM-P1-02".into(),
    })
    .expect("layout 02");
    peca_da_prancha(&mut h, 0.0);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        !layouts(&h).contains(&"TRS-ARM-P1-02".to_owned()),
        "{:?}",
        layouts(&h)
    );

    // Agora a folha 02 tem também um desenho do usuário: fica e avisa.
    h.table_operation(TableOperation::LayoutCreate {
        name: "TRS-ARM-P1-02".into(),
    })
    .expect("layout 02 de novo");
    peca_da_prancha(&mut h, 0.0);
    let bloco = h
        .doc
        .objects
        .values()
        .find_map(|o| match o {
            ObjectType::Layout(l) if l.name == "TRS-ARM-P1-02" => Some(l.block_record),
            _ => None,
        })
        .expect("bloco 02");
    let mut do_usuario =
        Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(1.0, 1.0, 0.0));
    do_usuario.common.owner_handle = bloco;
    h.add_entity(EntityType::Line(do_usuario));
    h.infos.clear();
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(layouts(&h).contains(&"TRS-ARM-P1-02".to_owned()));
    assert!(
        h.infos
            .iter()
            .any(|i| i.contains("TRS-ARM-P1-02") && i.contains("apague à mão")),
        "{:?}",
        h.infos
    );
}

#[test]
fn mesmo_corte_em_duas_pranchas_apagar_a_primeira_avisa_a_segunda() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"]), prancha("P2", &["A"])]);
    executar_pranchas(
        &mut h,
        COMANDO_TESTE,
        &reg,
        &nomes(&["P1", "P2"]),
        false,
        false,
    );
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    h.infos.clear();
    apagar_prancha(&mut h, COMANDO_APAGAR, "P1");
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        h.infos
            .iter()
            .any(|i| i.contains("P2") && i.contains("TRS_ARMADURAPRANCHAREFAZER")),
        "{:?}",
        h.infos
    );
    assert_eq!(ler_registro(&h).expect("registro").pranchas.len(), 1);
    assert!(viewports_de(&h, "P1").is_empty());
    // Os cortes ficam.
    assert_eq!(ler_cortes(&h).expect("cortes").len(), 2);
}

#[test]
fn erro_de_conferencia_nao_muda_o_desenho() {
    // Corte sumido do modelo.
    let mut h = com_dois_cortes();
    mover_corte_para_fora(&mut h, "A");
    let r = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &r, &nomes(&["P1"]), false, false);
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("o corte A não está no desenho")),
        "{:?}",
        h.erros
    );
    assert_eq!(eventos_de_mudanca(&h), 0, "{:?}", h.sequencia);
    assert!(!h.sujo);

    // Layout alheio com o nome de uma folha.
    let mut h = com_dois_cortes();
    h.table_operation(TableOperation::LayoutCreate {
        name: "TRS-ARM-P1-01".into(),
    })
    .expect("layout alheio");
    let bloco = h
        .doc
        .objects
        .values()
        .find_map(|o| match o {
            ObjectType::Layout(l) if l.name == "TRS-ARM-P1-01" => Some(l.block_record),
            _ => None,
        })
        .expect("bloco");
    let mut alheia = Line::from_points(
        ocs_plugin_api::host::document::types::Vector3::new(0.0, 0.0, 0.0),
        ocs_plugin_api::host::document::types::Vector3::new(1.0, 0.0, 0.0),
    );
    alheia.common.owner_handle = bloco;
    h.add_entity(EntityType::Line(alheia));
    h.sequencia.clear();
    let r = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &r, &nomes(&["P1"]), false, false);
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("já existe um layout TRS-ARM-P1-01 que não é da prancha")),
        "{:?}",
        h.erros
    );
    assert_eq!(eventos_de_mudanca(&h), 0);

    // Camada das barras travada.
    let mut h = com_dois_cortes();
    let mut travada = Layer::new("ARM_CORTE_BARRAS");
    travada.flags.locked = true;
    h.doc.layers.add_or_replace(travada);
    executar_pranchas(&mut h, COMANDO_TESTE, &r, &nomes(&["P1"]), false, false);
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("camada ARM_CORTE_BARRAS travada")),
        "{:?}",
        h.erros
    );
    assert_eq!(eventos_de_mudanca(&h), 0);
}

/// Tira do desenho as entidades do corte `nome` que estão no modelo, deixando o XRecord (corte sumido).
fn mover_corte_para_fora(h: &mut FakeHost, nome: &str) {
    let alvos: Vec<Handle> = h
        .doc
        .entities()
        .map(|e| e.common().handle)
        .filter(|hd| e_do_corte(h, *hd, nome))
        .collect();
    for hd in alvos {
        h.doc.remove_entity(hd);
    }
}

#[test]
fn pdf_com_comando_que_falha_da_erro_e_volta_as_cores() {
    let dir = tmp_dir("pdf-falha");
    let mut h = com_dois_cortes();
    h.caminho = Some(dir.join("obra.dwg"));
    h.resposta_comando = Some(Err("PUBLISH recusado".to_owned()));
    h.doc.layers.add_or_replace(Layer::new("SELO AMARELO"));
    if let Some(l) = h.doc.layers.get_mut("SELO AMARELO") {
        l.color = Color::Index(2);
    }
    let mut barras = Layer::new("ARM_CORTE_BARRAS");
    barras.color = Color::Index(1);
    h.doc.layers.add_or_replace(barras);
    let r = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &r, &nomes(&["P1"]), false, true);
    assert!(
        h.erros.iter().any(|e| e.contains("falha ao gerar PDF")),
        "{:?}",
        h.erros
    );
    assert_eq!(
        h.doc.layers.get("SELO AMARELO").map(|l| l.color.index()),
        Some(Some(2))
    );
    assert_eq!(
        h.doc
            .layers
            .get("ARM_CORTE_BARRAS")
            .map(|l| l.color.index()),
        Some(Some(1))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pdf_gera_um_por_prancha_com_as_camadas_em_preto_e_volta_as_cores() {
    let dir = tmp_dir("pdf-ok");
    let mut h = com_dois_cortes();
    h.caminho = Some(dir.join("obra.dwg"));
    h.arquivo_do_comando = Some(dir.join("obra-P1.pdf"));
    h.doc.layers.add_or_replace(Layer::new("SELO AMARELO"));
    if let Some(l) = h.doc.layers.get_mut("SELO AMARELO") {
        l.color = Color::Index(2);
    }
    let r = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &r, &nomes(&["P1"]), false, true);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(dir.join("obra-P1.pdf").is_file());
    let publish = h.comandos.iter().find_map(|c| match c {
        CommandRequest::Run { line } if line.starts_with("-PUBLISH") => Some(line.clone()),
        _ => None,
    });
    assert!(
        publish
            .as_deref()
            .is_some_and(|l| l.contains("TRS-ARM-P1-01")),
        "{publish:?}"
    );
    assert!(h.eventos.iter().any(|e| e == "layer_modify:SELO AMARELO"));
    assert_eq!(
        h.doc.layers.get("SELO AMARELO").map(|l| l.color.index()),
        Some(Some(2))
    );
    // Durante o -PUBLISH a camada já estava em preto (índice 7), não na cor de antes.
    let na_publicacao = h
        .cores_na_publicacao
        .iter()
        .find(|(n, _)| n == "SELO AMARELO")
        .map(|(_, c)| *c);
    assert_eq!(na_publicacao, Some(Color::Index(7)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pdf_sem_desenho_salvo_so_avisa() {
    let mut h = com_dois_cortes();
    let r = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &r, &nomes(&["P1"]), false, true);
    assert!(
        h.infos
            .iter()
            .any(|i| i.contains("o desenho ainda não foi salvo")),
        "{:?}",
        h.infos
    );
    assert!(h.comandos.is_empty());
}

#[test]
fn xdata_da_prancha_e_do_viewport_tem_os_campos_e_a_marca() {
    let j = JanelaDaFolha {
        corte: "A".into(),
        centro_mm: [10.0, 20.0],
        tamanho_mm: [44.0, 64.0],
        alvo_modelo: [0.0, 0.0],
        altura_vista_m: 3.2,
    };
    let e = janela_em_entidade(&j, Handle::NULL, "P1", 1, true);
    let r = e
        .common()
        .extended_data
        .records()
        .first()
        .cloned()
        .expect("XDATA");
    let textos: Vec<String> = r
        .values
        .iter()
        .filter_map(|v| match v {
            XDataValue::String(s) => Some(s.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        textos,
        vec![
            "ARMADURA_PRANCHA_JANELA",
            "P1",
            "A",
            "1",
            "10.000000",
            "20.000000",
            "movida"
        ]
    );
}

#[test]
fn caminho_do_pdf_fica_ao_lado_do_dwg_com_o_slug() {
    let p = caminho_pdf_prancha(&PathBuf::from("/x/obra.dwg"), "Pilar 1").expect("caminho");
    assert_eq!(p, PathBuf::from("/x/obra-PILAR-1.pdf"));
}

#[test]
fn peca_de_texto_centrada_tem_alinhamento_e_ponto_de_alinhamento() {
    use crate::prancha_selo::{Ancora, Estilo, FormaPapel, PecaPapel};
    let peca = PecaPapel {
        camada: "ARM_PRANCHA_TEXTO",
        forma: FormaPapel::Texto {
            ponto: [100.0, 50.0],
            altura: 2.0,
            angulo: 0.0,
            valor: "TESTE".into(),
            estilo: Estilo::Prancha,
            ancora: Ancora::MeioCentro,
        },
    };
    let e = peca_em_entidade(&peca, Handle::NULL, "P1");
    let EntityType::Text(t) = e else {
        panic!("texto esperado");
    };
    assert!(matches!(
        t.horizontal_alignment,
        TextHorizontalAlignment::Center
    ));
    assert!(matches!(
        t.vertical_alignment,
        TextVerticalAlignment::Middle
    ));
    assert_eq!(t.alignment_point.map(|p| (p.x, p.y)), Some((100.0, 50.0)));
    assert_eq!(t.style, "ARM-PRANCHA");
}

#[test]
fn estilos_e_camadas_que_faltam_sao_criados_e_os_que_existem_nao_mudam() {
    let mut h = FakeHost {
        cria_camadas: true,
        ..FakeHost::default()
    };
    let mut existente = Layer::new("SELO AMARELO");
    existente.color = Color::Index(5);
    h.doc.layers.add_or_replace(existente);
    garantir_camadas(&mut h);
    garantir_estilos(&mut h).expect("estilos");
    assert_eq!(h.estilos_criados, vec!["SELO-01", "SELO-02", "ARM-PRANCHA"]);
    assert!(h.camadas.iter().all(|(n, _)| n != "SELO AMARELO"));
    assert!(h.camadas.iter().any(|(n, _)| n == "ARM_PRANCHA_JANELA"));
}

#[test]
fn pagina_de_folha_tem_o_papel_do_formato() {
    let mut h = com_dois_cortes();
    let r = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &r, &nomes(&["P1"]), false, false);
    assert!(
        h.paginas.iter().any(|(n, p)| n == "TRS-ARM-P1-01"
            && p.iter()
                .zip([841.0, 594.0])
                .all(|(a, b)| (a - b).abs() < 1e-9)),
        "{:?}",
        h.paginas
    );
}

#[test]
fn canto_da_caixa_do_corte_cai_no_papel_pela_escala_do_viewport() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let vp = vp_do_corte(&h, "P1", "A");
    // Caixa do corte A conferida à mão: a união das caixas de todas as entidades dele.
    let mut caixa = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for ent in h.doc.entities() {
        if !e_do_corte(&h, ent.common().handle, "A") {
            continue;
        }
        if let Some([a, b, c, d]) = caixa_da_entidade(ent) {
            caixa = [
                caixa[0].min(a),
                caixa[1].min(b),
                caixa[2].max(c),
                caixa[3].max(d),
            ];
        }
    }
    let [x0, y0, x1, y1] = caixa;
    // Centro da caixa no centro do viewport (alvo) e escala 1:50: 1 m do modelo são 20 mm no papel.
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    assert!(
        (vp.view_target.x - cx).abs() < 1e-6 && (vp.view_target.y - cy).abs() < 1e-6,
        "alvo {:?} centro da caixa {cx} {cy}",
        vp.view_target
    );
    let no_papel = |x: f64, y: f64| {
        (
            vp.center.x + (x - vp.view_target.x) * 1000.0 / 50.0,
            vp.center.y + (y - vp.view_target.y) * 1000.0 / 50.0,
        )
    };
    let (ex, ey) = no_papel(x0, y0);
    assert!(
        (vp.center.x - ex - (x1 - x0) * 10.0).abs() < 0.01
            && (vp.center.y - ey - (y1 - y0) * 10.0).abs() < 0.01,
        "canto {ex} {ey}"
    );
    assert!(
        ex >= vp.center.x - vp.width / 2.0 - 0.01 && ey >= vp.center.y - vp.height / 2.0 - 0.01,
        "canto fora da moldura: {ex} {ey}"
    );
}

#[test]
fn barras_que_saem_de_modos_diferentes_recusam_o_desenho_sem_evento() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let barras: Vec<Handle> = h
        .doc
        .entities()
        .filter(|e| matches!(e, EntityType::Hatch(_)))
        .map(|e| e.common().handle)
        .filter(|hd| e_do_corte(&h, *hd, "A"))
        .collect();
    assert!(barras.len() >= 2, "{}", barras.len());
    // Uma barra anda na horizontal e outra na vertical: o corte não tem um único deslocamento.
    mover_entidade(&mut h, barras[0], 0.5, 0.0);
    mover_entidade(&mut h, barras[1], 0.0, 0.5);
    h.sequencia.clear();
    h.sujo = false;
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), true, false);
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("as barras do corte A saíram do lugar de modos diferentes")),
        "{:?}",
        h.erros
    );
    assert_eq!(eventos_de_mudanca(&h), 0, "{:?}", h.sequencia);
    assert!(!h.sujo);
}

#[test]
fn base_do_corte_usa_a_insercao_gravada_mais_o_deslocamento() {
    let mut h = com_dois_cortes();
    let corte = crate::armadura_corte_comando::ler_cortes(&h)
        .expect("cortes")
        .into_iter()
        .find(|c| c.nome == "A")
        .expect("corte A");
    let lista = lista_sintetica();
    let mut avisos = Vec::new();
    let sem_mover = base_do_corte(&h, &corte, &lista, &[], true, &mut avisos).expect("base");
    assert!((sem_mover.corte.insercao[0] - corte.insercao[0]).abs() < 1e-9);
    assert!((sem_mover.corte.insercao[1] - corte.insercao[1]).abs() < 1e-9);
    mover_corte(&mut h, "A", 0.5, 0.25);
    let movido = base_do_corte(&h, &corte, &lista, &[], true, &mut avisos).expect("base movida");
    assert!(
        (movido.corte.insercao[0] - corte.insercao[0] - 0.5).abs() < 1e-6,
        "{:?}",
        movido.corte.insercao
    );
    assert!(
        (movido.corte.insercao[1] - corte.insercao[1] - 0.25).abs() < 1e-6,
        "{:?}",
        movido.corte.insercao
    );
}

// ---- 7C3: correções da 1ª revisão (B1, B2, I1 a I6, m2 a m7) e mutantes vivos ----

use crate::armadura_corte::CamposCorte as CamposCorte7c3;
use crate::armadura_corte_comando::Pedido as PedidoCorte7c3;
use crate::armadura_corte_comando::executar_corte_com as executar_corte_7c3;
use crate::prancha_comando::COMANDO_REFAZER as COMANDO_REFAZER_TESTE;

/// Host com a lista do sintético e um corte vertical por `(nome, x, inserção, escala)`.
fn host_com_cortes_em(cortes: &[(&str, f64, [f64; 2], &str)]) -> FakeHost {
    let lista = lista_sintetica();
    let mut h = FakeHost::default();
    h.xrecords
        .insert(NOME_XRECORD.to_owned(), lista_para_entradas(&lista));
    for (nome, x, insercao, escala) in cortes {
        let pedido = PedidoCorte7c3 {
            a: [*x, 15.0, 0.0],
            b: [*x, 25.0, 0.0],
            campos: Some(CamposCorte7c3 {
                nome: (*nome).into(),
                vertical: true,
                profundidade: "0,5".into(),
                cota_planta: "0".into(),
                cota_min: String::new(),
                cota_max: String::new(),
                escala: (*escala).into(),
                completa: false,
            }),
            insercao: Some(*insercao),
        };
        executar_corte_7c3(&mut h, &pedido);
    }
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    h.sequencia.clear();
    h.eventos.clear();
    h.infos.clear();
    h.sujo = false;
    h
}

/// Handles das entidades do corte `nome` no desenho.
fn handles_do_corte_7c3(h: &FakeHost, nome: &str) -> Vec<Handle> {
    h.doc
        .entities()
        .map(|e| e.common().handle)
        .filter(|hd| e_do_corte(h, *hd, nome))
        .collect()
}

/// Handle do viewport do corte `corte` da prancha `nome`.
fn handle_do_viewport(h: &FakeHost, nome: &str, corte: &str) -> Handle {
    h.doc
        .entities()
        .find_map(|e| match e {
            EntityType::Viewport(_)
                if h.read_record(e.common().handle, APP_XDATA)
                    .is_some_and(|r| {
                        matches!(r.values.get(2), Some(XDataValue::String(n)) if n == nome)
                            && matches!(r.values.get(3), Some(XDataValue::String(c)) if c == corte)
                    }) =>
            {
                Some(e.common().handle)
            }
            _ => None,
        })
        .expect("viewport do corte")
}

/// Entidades do layout `layout` (dono = bloco dele).
fn contar_no_layout(h: &FakeHost, layout: &str) -> usize {
    let bloco = bloco_do_layout(h, layout);
    h.doc
        .entities()
        .filter(|e| Some(e.common().owner_handle) == bloco)
        .count()
}

/// Cria o layout `para` com cópias das entidades de `de`, como o `-LAYOUT COPY` do usuário.
fn copiar_layout(h: &mut FakeHost, de: &str, para: &str) {
    h.table_operation(TableOperation::LayoutCreate { name: para.into() })
        .expect("layout cópia");
    let origem = bloco_do_layout(h, de).expect("bloco de origem");
    let destino = bloco_do_layout(h, para).expect("bloco da cópia");
    let copias: Vec<EntityType> = h
        .doc
        .entities()
        .filter(|e| e.common().owner_handle == origem)
        .cloned()
        .map(|mut e| {
            e.common_mut().owner_handle = destino;
            e.common_mut().handle = Handle::NULL;
            e
        })
        .collect();
    for e in copias {
        h.add_entity(e);
    }
}

/// Folha `layout` que a prancha não usa mais: uma peça dela (XDATA) e uma linha do usuário.
fn folha_sobrando(h: &mut FakeHost, layout: &str, com_linha_do_usuario: bool) {
    if bloco_do_layout(h, layout).is_none() {
        h.table_operation(TableOperation::LayoutCreate {
            name: layout.into(),
        })
        .expect("layout sobrando");
    }
    let bloco = bloco_do_layout(h, layout).expect("bloco");
    let mut linha = Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(1.0, 0.0, 0.0));
    linha.common.owner_handle = bloco;
    linha
        .common
        .extended_data
        .add_record(carimbo(CLASSE_PRANCHA, "P1", &[]));
    h.add_entity(EntityType::Line(linha));
    if com_linha_do_usuario {
        linha_do_usuario(h, layout);
    }
}

#[test]
fn corte_movido_50_m_anda_o_alvo_sem_refazer_e_nao_muda_o_registro() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    let antes = vp_do_corte(&h, "P1", "A").view_target.x;
    let xrecord_antes = h.xrecords.get("ARMADURA_CORTES").cloned();
    mover_corte(&mut h, "A", 50.0, 0.0);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let depois = vp_do_corte(&h, "P1", "A").view_target.x;
    assert!((depois - antes - 50.0).abs() < 1e-6, "{antes} {depois}");
    assert_eq!(h.xrecords.get("ARMADURA_CORTES").cloned(), xrecord_antes);
}

#[test]
fn corte_em_650000_7000000_movido_50_m_anda_o_alvo_e_o_refazer_grava_a_insercao() {
    let mut h = host_com_cortes_em(&[("A", 10.5, [650000.0, 7000000.0], "50")]);
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), true, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let antes = vp_do_corte(&h, "P1", "A").view_target.x;
    mover_corte(&mut h, "A", 50.0, 0.0);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let depois = vp_do_corte(&h, "P1", "A").view_target.x;
    assert!((depois - antes - 50.0).abs() < 1e-6, "{antes} {depois}");
    // Com refazer, o corte inteiro vira a inserção nova (+50 m) no registro dos cortes.
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), true, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let a = ler_cortes(&h)
        .expect("cortes")
        .into_iter()
        .find(|c| c.nome == "A")
        .expect("corte A");
    assert!(
        (a.insercao[0] - 650050.0).abs() < 1e-6 && (a.insercao[1] - 7000000.0).abs() < 1e-6,
        "{:?}",
        a.insercao
    );
}

#[test]
fn erro_no_meio_do_desenho_fecha_o_grupo_e_manda_desfazer() {
    let mut h = com_dois_cortes();
    h.falha_layout = Some("TRS-ARM-P1-01".into());
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("layout TRS-ARM-P1-01 recusado")
                && e.ends_with("; desfaça com U para voltar")),
        "{:?}",
        h.erros
    );
    let abre = h
        .sequencia
        .iter()
        .position(|s| s.starts_with("begin:"))
        .expect("grupo aberto");
    assert!(
        h.sequencia[abre..].iter().any(|s| s == "end"),
        "{:?}",
        h.sequencia
    );
    assert!(h.sujo, "o registro foi gravado antes do erro");
}

#[test]
fn corte_que_nao_cabe_no_a3_recusa_antes_do_grupo_e_nao_troca_os_handles() {
    // Em 1:5 o corte cabe na A1 e não cabe na A3 (I2 e I5).
    let mut h = host_com_cortes_em(&[("A", 10.5, [0.0, 0.0], "5")]);
    let a1 = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &a1, &nomes(&["P1"]), true, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let antes = handles_do_corte_7c3(&h, "A");
    h.sequencia.clear();
    h.sujo = false;
    let mut a3 = prancha("P1", &["A"]);
    a3.formato = FormatoFolha::A3;
    executar_pranchas(
        &mut h,
        COMANDO_TESTE,
        &registro(vec![a3]),
        &nomes(&["P1"]),
        true,
        false,
    );
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("o corte A não cabe na folha A3 em 1:5")),
        "{:?}",
        h.erros
    );
    assert_eq!(eventos_de_mudanca(&h), 0, "{:?}", h.sequencia);
    assert!(!h.sujo);
    assert_eq!(handles_do_corte_7c3(&h, "A"), antes);
}

#[test]
fn apagar_com_erro_no_meio_fecha_o_grupo_e_manda_desfazer() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    h.sequencia.clear();
    h.sujo = false;
    h.falha_remocao = true;
    apagar_prancha(&mut h, COMANDO_APAGAR, "P1");
    assert!(
        h.erros.iter().any(
            |e| e.contains("não foi possível apagar as entidades da prancha P1")
                && e.ends_with("; desfaça com U para voltar")
        ),
        "{:?}",
        h.erros
    );
    let abre = h
        .sequencia
        .iter()
        .position(|s| s.starts_with("begin:"))
        .expect("grupo aberto");
    assert!(
        h.sequencia[abre..].iter().any(|s| s == "end"),
        "{:?}",
        h.sequencia
    );
    assert!(h.sujo);
}

#[test]
fn remocao_recusada_vira_erro_e_nao_passa_calado() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    h.falha_remocao = true;
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("não foi possível apagar as entidades da prancha P1")),
        "{:?}",
        h.erros
    );
}

#[test]
fn criacao_recusada_vira_erro() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    h.recusa_entidades = true;
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    assert!(
        h.erros.iter().any(|e| e.contains("o desenho recusou")),
        "{:?}",
        h.erros
    );
}

#[test]
fn camada_da_prancha_travada_recusa_criar_e_apagar_antes_do_grupo() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    let mut travada = Layer::new("ARM_PRANCHA_TEXTO");
    travada.flags.locked = true;
    h.doc.layers.add_or_replace(travada);
    let entidades_antes = sem_xdata_da_prancha(&h, "P1");
    h.sequencia.clear();
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("camada ARM_PRANCHA_TEXTO travada")),
        "{:?}",
        h.erros
    );
    assert_eq!(eventos_de_mudanca(&h), 0, "{:?}", h.sequencia);
    h.erros.clear();
    apagar_prancha(&mut h, COMANDO_APAGAR, "P1");
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("camada ARM_PRANCHA_TEXTO travada")),
        "{:?}",
        h.erros
    );
    assert_eq!(eventos_de_mudanca(&h), 0, "{:?}", h.sequencia);
    assert_eq!(sem_xdata_da_prancha(&h, "P1"), entidades_antes);
    assert_eq!(ler_registro(&h).expect("registro").pranchas.len(), 1);
}

#[test]
fn pdf_com_cor_que_falha_no_meio_volta_as_cores_e_nao_gera_o_pdf() {
    let dir = tmp_dir("pdf-meio-7c3");
    let mut h = com_dois_cortes();
    h.caminho = Some(dir.join("obra.dwg"));
    h.doc.layers.add_or_replace(Layer::new("SELO AMARELO"));
    if let Some(l) = h.doc.layers.get_mut("SELO AMARELO") {
        l.color = Color::Index(2);
    }
    let mut barras = Layer::new("ARM_CORTE_BARRAS");
    barras.color = Color::Index(1);
    h.doc.layers.add_or_replace(barras);
    h.falha_cor_camada = Some("ARM_CORTE_BARRAS".into());
    let r = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &r, &nomes(&["P1"]), false, true);
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("não mudou a cor da camada ARM_CORTE_BARRAS")),
        "{:?}",
        h.erros
    );
    assert_eq!(
        h.doc.layers.get("SELO AMARELO").map(|l| l.color.index()),
        Some(Some(2))
    );
    assert_eq!(
        h.doc
            .layers
            .get("ARM_CORTE_BARRAS")
            .map(|l| l.color.index()),
        Some(Some(1))
    );
    assert!(h.comandos.is_empty(), "{:?}", h.comandos);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pdf_que_nao_volta_a_cor_junta_todas_as_camadas_na_mensagem() {
    let dir = tmp_dir("pdf-volta-7c3");
    let mut h = com_dois_cortes();
    h.caminho = Some(dir.join("obra.dwg"));
    h.arquivo_do_comando = Some(dir.join("obra-P1.pdf"));
    h.doc.layers.add_or_replace(Layer::new("SELO AMARELO"));
    if let Some(l) = h.doc.layers.get_mut("SELO AMARELO") {
        l.color = Color::Index(2);
    }
    let mut barras = Layer::new("ARM_CORTE_BARRAS");
    barras.color = Color::Index(1);
    h.doc.layers.add_or_replace(barras);
    h.falha_cor_volta = vec!["SELO AMARELO".into(), "ARM_CORTE_BARRAS".into()];
    let r = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &r, &nomes(&["P1"]), false, true);
    let erro = h
        .erros
        .iter()
        .find(|e| e.contains("não voltou"))
        .cloned()
        .unwrap_or_default();
    assert!(
        erro.contains("a cor da camada SELO AMARELO não voltou")
            && erro.contains("a cor da camada ARM_CORTE_BARRAS não voltou"),
        "{erro}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pdf_pinta_de_preto_as_camadas_de_corte_e_volta_depois() {
    let dir = tmp_dir("pdf-corte-7c3");
    let mut h = com_dois_cortes();
    h.caminho = Some(dir.join("obra.dwg"));
    h.arquivo_do_comando = Some(dir.join("obra-P1.pdf"));
    let mut barras = Layer::new("ARM_CORTE_BARRAS");
    barras.color = Color::Index(1);
    h.doc.layers.add_or_replace(barras);
    let r = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &r, &nomes(&["P1"]), false, true);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let na_publicacao = h
        .cores_na_publicacao
        .iter()
        .find(|(n, _)| n == "ARM_CORTE_BARRAS")
        .map(|(_, c)| *c);
    assert_eq!(na_publicacao, Some(Color::Index(7)));
    assert_eq!(
        h.doc
            .layers
            .get("ARM_CORTE_BARRAS")
            .map(|l| l.color.index()),
        Some(Some(1))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pdf_com_falha_so_de_cor_mantem_as_folhas_e_a_linha_desenhada() {
    let dir = tmp_dir("pdf-so-cor-7c3");
    let mut h = com_dois_cortes();
    h.caminho = Some(dir.join("obra.dwg"));
    let mut barras = Layer::new("ARM_CORTE_BARRAS");
    barras.color = Color::Index(1);
    h.doc.layers.add_or_replace(barras);
    h.falha_cor_camada = Some("ARM_CORTE_BARRAS".into());
    let r = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &r, &nomes(&["P1"]), false, true);
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("não mudou a cor da camada ARM_CORTE_BARRAS")),
        "{:?}",
        h.erros
    );
    assert!(
        h.infos
            .iter()
            .any(|i| i.contains("prancha P1 desenhada: 1 folha(s), 1 corte(s)")),
        "{:?}",
        h.infos
    );
    assert!(layouts(&h).contains(&"TRS-ARM-P1-01".to_owned()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn aviso_de_corte_desatualizado_sem_refazer_e_so_quando_muda() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    h.infos.clear();
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    assert!(
        !h.infos.iter().any(|i| i.contains("desatualizado")),
        "{:?}",
        h.infos
    );
    // Uma barra a mais no corte A: o corte não bate com a conta de agora.
    let barra: EntityType = h
        .doc
        .entities()
        .find(|e| matches!(e, EntityType::Hatch(_)) && e_do_corte(&h, e.common().handle, "A"))
        .cloned()
        .expect("barra do corte A");
    h.add_entity(barra);
    h.infos.clear();
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    assert!(
        h.infos
            .iter()
            .any(|i| i.contains("o corte A está desatualizado; rode TRS_ARMADURACORTEREFAZER")),
        "{:?}",
        h.infos
    );
}

#[test]
fn aviso_de_sobra_de_aco_quando_nenhuma_prancha_leva_o_conjunto() {
    let mut h = com_dois_cortes();
    executar_pranchas(
        &mut h,
        COMANDO_TESTE,
        &registro(vec![prancha("P1", &[])]),
        &nomes(&["P1"]),
        false,
        false,
    );
    assert!(
        h.infos
            .iter()
            .any(|i| i.contains("fora de todas as pranchas: N1")),
        "{:?}",
        h.infos
    );
}

#[test]
fn aviso_de_outras_pranchas_que_mudam_usa_o_singular_quando_e_uma() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"]), prancha("P2", &["B"])]);
    executar_pranchas(
        &mut h,
        COMANDO_TESTE,
        &reg,
        &nomes(&["P1", "P2"]),
        false,
        false,
    );
    h.infos.clear();
    executar_pranchas(
        &mut h,
        COMANDO_TESTE,
        &registro(vec![prancha("P1", &[]), prancha("P2", &["B"])]),
        &nomes(&["P1"]),
        false,
        false,
    );
    assert!(
        h.infos
            .iter()
            .any(|i| i.contains("a prancha P2 mudou") && i.contains("TRS_ARMADURAPRANCHAREFAZER")),
        "{:?}",
        h.infos
    );
}

#[test]
fn prancha_com_folha_do_usuario_nao_trava_os_refazeres_seguintes() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    // A folha 02 não é mais usada e tem uma linha do usuário: sai o nosso e fica o dele, com aviso na 1ª vez.
    folha_sobrando(&mut h, "TRS-ARM-P1-02", true);
    h.infos.clear();
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), true, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        h.infos
            .iter()
            .any(|i| i.contains("TRS-ARM-P1-02") && i.contains("apague à mão")),
        "{:?}",
        h.infos
    );
    // A 2ª vez o refazer passa (antes, dava «já existe um layout … que não é da prancha» e travava).
    h.erros.clear();
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), true, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(layouts(&h).contains(&"TRS-ARM-P1-02".to_owned()));
    // Sobra: o viewport 1 da base (que todo layout tem) e a linha do usuário; a peça nossa saiu.
    assert_eq!(contar_no_layout(&h, "TRS-ARM-P1-02"), 2);
}

#[test]
fn prancha_recriada_com_folha_do_usuario_recusa_com_o_que_fazer() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    linha_do_usuario(&mut h, "TRS-ARM-P1-01");
    apagar_prancha(&mut h, COMANDO_APAGAR, "P1");
    assert!(layouts(&h).contains(&"TRS-ARM-P1-01".to_owned()));
    h.erros.clear();
    h.sequencia.clear();
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    assert!(
        h.erros.iter().any(|e| e.contains(
            "já existe um layout TRS-ARM-P1-01 que não é da prancha; apague ou renomeie o layout e rode de novo"
        )),
        "{:?}",
        h.erros
    );
    assert_eq!(eventos_de_mudanca(&h), 0, "{:?}", h.sequencia);
}

#[test]
fn apagar_com_desenho_do_usuario_mantem_a_folha() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    linha_do_usuario(&mut h, "TRS-ARM-P1-01");
    h.infos.clear();
    apagar_prancha(&mut h, COMANDO_APAGAR, "P1");
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(layouts(&h).contains(&"TRS-ARM-P1-01".to_owned()));
    assert!(
        h.infos
            .iter()
            .any(|i| i.contains("TRS-ARM-P1-01") && i.contains("apague à mão")),
        "{:?}",
        h.infos
    );
}

#[test]
fn apagar_nao_toca_nas_entidades_de_outra_prancha() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"]), prancha("P2", &["B"])]);
    executar_pranchas(
        &mut h,
        COMANDO_TESTE,
        &reg,
        &nomes(&["P1", "P2"]),
        false,
        false,
    );
    let vps_p2 = viewports_de(&h, "P2").len();
    let pecas_p2 = sem_xdata_da_prancha(&h, "P2");
    assert!(vps_p2 > 0 && pecas_p2 > 0);
    apagar_prancha(&mut h, COMANDO_APAGAR, "P1");
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(viewports_de(&h, "P2").len(), vps_p2);
    assert_eq!(sem_xdata_da_prancha(&h, "P2"), pecas_p2);
    assert!(layouts(&h).contains(&"TRS-ARM-P2-01".to_owned()));
}

#[test]
fn peca_de_outra_prancha_na_folha_conta_como_alheia() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"]), prancha("P2", &["B"])]);
    executar_pranchas(
        &mut h,
        COMANDO_TESTE,
        &reg,
        &nomes(&["P1", "P2"]),
        false,
        false,
    );
    let bloco_p1 = bloco_do_layout(&h, "TRS-ARM-P1-01").expect("bloco P1");
    let mut linha = Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(1.0, 0.0, 0.0));
    linha.common.owner_handle = bloco_p1;
    linha
        .common
        .extended_data
        .add_record(carimbo(CLASSE_PRANCHA, "P2", &[]));
    h.add_entity(EntityType::Line(linha));
    h.infos.clear();
    apagar_prancha(&mut h, COMANDO_APAGAR, "P1");
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(layouts(&h).contains(&"TRS-ARM-P1-01".to_owned()));
    assert!(
        h.infos
            .iter()
            .any(|i| i.contains("TRS-ARM-P1-01") && i.contains("apague à mão")),
        "{:?}",
        h.infos
    );
    assert!(!viewports_de(&h, "P2").is_empty());
}

#[test]
fn copia_da_folha_do_usuario_fica_intacta_no_refazer_e_no_apagar() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    copiar_layout(&mut h, "TRS-ARM-P1-01", "TRS-ARM-P1-01 COPIA");
    let copia = contar_no_layout(&h, "TRS-ARM-P1-01 COPIA");
    assert!(copia >= 4, "{copia}");
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), true, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(contar_no_layout(&h, "TRS-ARM-P1-01 COPIA"), copia);
    apagar_prancha(&mut h, COMANDO_APAGAR, "P1");
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(contar_no_layout(&h, "TRS-ARM-P1-01 COPIA"), copia);
    assert!(layouts(&h).contains(&"TRS-ARM-P1-01 COPIA".to_owned()));
}

#[test]
fn viewport_movido_meio_mm_conta_como_movido() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    let hd = handle_do_viewport(&h, "P1", "A");
    let centro0 = vp_do_corte(&h, "P1", "A").center;
    mover_entidade(&mut h, hd, 0.5, 0.0);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), true, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let c1 = vp_do_corte(&h, "P1", "A").center;
    assert!(
        (c1.x - (centro0.x + 0.5)).abs() < 1e-6,
        "{} {}",
        c1.x,
        centro0.x
    );
}

#[test]
fn viewport_copiado_fica_com_o_que_esta_no_centro_gravado() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    let hd = handle_do_viewport(&h, "P1", "A");
    let centro0 = vp_do_corte(&h, "P1", "A").center;
    // Cópia do viewport 300 mm para o lado (com o mesmo XDATA, como o -COPY faz).
    let mut copia: EntityType = h
        .doc
        .entities()
        .find(|e| e.common().handle == hd)
        .cloned()
        .expect("viewport");
    copia.common_mut().handle = Handle::NULL;
    if let EntityType::Viewport(vp) = &mut copia {
        vp.center.x += 300.0;
    }
    h.add_entity(copia);
    h.infos.clear();
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), true, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let vps = viewports_de(&h, "P1");
    assert_eq!(
        vps.iter().filter(|(c, _)| c == "A").count(),
        1,
        "{}",
        vps.len()
    );
    let c1 = vp_do_corte(&h, "P1", "A").center;
    assert!(
        (c1.x - centro0.x).abs() < 1e-6 && (c1.y - centro0.y).abs() < 1e-6,
        "{c1:?} {centro0:?}"
    );
    assert!(
        h.infos
            .iter()
            .any(|i| i.contains("o corte A tinha 2 janelas na prancha P1; ficou uma")),
        "{:?}",
        h.infos
    );
}

#[test]
fn formato_trocado_descarta_as_posicoes_movidas_com_aviso() {
    let mut h = host_com_cortes_em(&[("A", 10.5, [0.0, 0.0], "100")]);
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    let hd = handle_do_viewport(&h, "P1", "A");
    let centro0 = vp_do_corte(&h, "P1", "A").center;
    mover_entidade(&mut h, hd, 12.0, 0.0);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), true, false);
    let movido = vp_do_corte(&h, "P1", "A").center;
    assert!((movido.x - (centro0.x + 12.0)).abs() < 1e-6, "{movido:?}");
    h.infos.clear();
    let mut a3 = prancha("P1", &["A"]);
    a3.formato = FormatoFolha::A3;
    executar_pranchas(
        &mut h,
        COMANDO_TESTE,
        &registro(vec![a3]),
        &nomes(&["P1"]),
        true,
        false,
    );
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        h.infos.iter().any(|i| i.contains("o formato mudou")),
        "{:?}",
        h.infos
    );
    let depois = vp_do_corte(&h, "P1", "A").center;
    assert!((depois.x - movido.x).abs() > 1e-3, "{depois:?} {movido:?}");
}

#[test]
fn pagina_de_folha_a3_usa_o_papel_a3() {
    let mut h = host_com_cortes_em(&[("A", 10.5, [0.0, 0.0], "100")]);
    let mut p = prancha("P1", &["A"]);
    p.formato = FormatoFolha::A3;
    executar_pranchas(
        &mut h,
        COMANDO_TESTE,
        &registro(vec![p]),
        &nomes(&["P1"]),
        false,
        false,
    );
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        h.paginas.iter().any(|(n, p)| n == "TRS-ARM-P1-01"
            && p.iter()
                .zip([420.0, 297.0])
                .all(|(a, b)| (a - b).abs() < 1e-9)),
        "{:?}",
        h.paginas
    );
}

#[test]
fn criar_diz_desenhada_e_refazer_diz_refeita() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    assert!(
        h.infos
            .iter()
            .any(|i| i.contains("TRS_ARMADURAPRANCHA: prancha P1 desenhada")),
        "{:?}",
        h.infos
    );
    h.infos.clear();
    executar_pranchas(
        &mut h,
        COMANDO_REFAZER_TESTE,
        &reg,
        &nomes(&["P1"]),
        true,
        false,
    );
    assert!(
        h.infos
            .iter()
            .any(|i| i.contains("TRS_ARMADURAPRANCHAREFAZER: prancha P1 refeita")),
        "{:?}",
        h.infos
    );
}

#[test]
fn viewport_movido_para_a_folha_do_layout_dela_fica_nesse_layout() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    h.table_operation(TableOperation::LayoutCreate {
        name: "TRS-ARM-P1-02".into(),
    })
    .expect("layout 02");
    let bloco2 = bloco_do_layout(&h, "TRS-ARM-P1-02").expect("bloco 02");
    let hd = handle_do_viewport(&h, "P1", "A");
    // O usuário levou o viewport para a folha 02 e o afastou 12 mm; o XDATA ainda diz folha 0.
    for ent in h.doc.entities_mut() {
        if ent.common().handle == hd {
            ent.common_mut().owner_handle = bloco2;
            if let EntityType::Viewport(vp) = ent {
                vp.center.x += 12.0;
            }
        }
    }
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let dono = h
        .doc
        .entities()
        .find(|e| {
            matches!(e, EntityType::Viewport(_))
                && h.read_record(e.common().handle, APP_XDATA).is_some_and(
                    |r| matches!(r.values.get(3), Some(XDataValue::String(c)) if c == "A"),
                )
        })
        .map(|e| e.common().owner_handle)
        .expect("viewport A");
    assert_eq!(dono, bloco2);
}

#[test]
fn viewport_de_versao_futura_nao_conta_como_nosso() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    let hd = handle_do_viewport(&h, "P1", "A");
    let mut r = h.read_record(hd, APP_XDATA).cloned().expect("XDATA");
    if let Some(v) = r.values.get_mut(1) {
        *v = XDataValue::Integer16(2);
    }
    h.write_record(hd, r);
    mover_entidade(&mut h, hd, 12.0, 0.0);
    assert!(janelas_movidas(&h, "P1").0.is_empty());
}

#[test]
fn garantir_camadas_e_estilos_leem_o_desenho_uma_vez() {
    let mut h = FakeHost {
        cria_camadas: true,
        ..FakeHost::default()
    };
    let antes = h.leituras_documento.get();
    garantir_camadas(&mut h);
    garantir_estilos(&mut h).expect("estilos");
    let lidas = h.leituras_documento.get() - antes;
    assert!(lidas <= 2, "o desenho foi lido {lidas} vezes");
    assert_eq!(h.camadas.len(), CAMADAS.len());
}

#[test]
fn apagar_com_lista_ilegivel_avisa_que_nao_deu_para_conferir() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    h.xrecords.remove(NOME_XRECORD);
    h.infos.clear();
    apagar_prancha(&mut h, COMANDO_APAGAR, "P1");
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        h.infos
            .iter()
            .any(|i| i.contains("não deu para conferir as outras pranchas")),
        "{:?}",
        h.infos
    );
    assert!(ler_registro(&h).expect("registro").pranchas.is_empty());
}

// ---- Rodada 7C4 (correções da 2ª revisão): aba ativa (B3), I7, I8, m11, m12, m13, m14, N02, N04-N06, N09, N12 ----

/// Aba ativa do desenho falso, como o `CTAB` a mostra (`Model` se não há folha ativa).
fn aba_de(h: &FakeHost) -> String {
    h.aba_ativa.clone().unwrap_or_else(|| "Model".to_owned())
}

/// Deixa a folha `layout` ativa (cria antes, se falta) e esquece as trocas de aba feitas até aqui.
fn ativar_folha(h: &mut FakeHost, layout: &str) {
    if bloco_do_layout(h, layout).is_none() {
        h.table_operation(TableOperation::LayoutCreate {
            name: layout.into(),
        })
        .expect("folha");
    }
    h.table_operation(TableOperation::LayoutSetCurrent {
        name: layout.into(),
    })
    .expect("aba");
    h.trocas_de_aba.clear();
}

/// Entidades do corte `nome` que estão no bloco de uma folha (papel), e não no modelo.
fn corte_no_papel(h: &FakeHost, nome: &str) -> usize {
    let papel: Vec<Handle> = h
        .doc
        .objects
        .values()
        .filter_map(|o| match o {
            ObjectType::Layout(l) if !l.name.eq_ignore_ascii_case("Model") => Some(l.block_record),
            _ => None,
        })
        .collect();
    h.doc
        .entities()
        .filter(|e| {
            papel.contains(&e.common().owner_handle) && e_do_corte(h, e.common().handle, nome)
        })
        .count()
}

/// Entidades do corte `nome` no desenho, em qualquer aba.
fn total_do_corte(h: &FakeHost, nome: &str) -> usize {
    h.doc
        .entities()
        .filter(|e| e_do_corte(h, e.common().handle, nome))
        .count()
}

#[test]
fn refazer_com_folha_ativa_deixa_o_corte_no_modelo_e_volta_a_aba() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    ativar_folha(&mut h, "TRS-ARM-P1-01");
    let antes = total_do_corte(&h, "A");
    assert!(antes > 0);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), true, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(total_do_corte(&h, "A"), antes);
    assert_eq!(corte_no_papel(&h, "A"), 0, "o corte saiu para o papel");
    assert_eq!(aba_de(&h), "TRS-ARM-P1-01");
    assert_eq!(h.trocas_de_aba, nomes(&["Model", "TRS-ARM-P1-01"]));
}

#[test]
fn criar_prancha_com_folha_ativa_deixa_os_cortes_no_modelo_e_volta_a_aba() {
    let mut h = com_dois_cortes();
    let antes = total_do_corte(&h, "A") + total_do_corte(&h, "B");
    ativar_folha(&mut h, "Layout1");
    let reg = registro(vec![prancha("P1", &["A", "B"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), true, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(total_do_corte(&h, "A") + total_do_corte(&h, "B"), antes);
    assert_eq!(corte_no_papel(&h, "A") + corte_no_papel(&h, "B"), 0);
    assert_eq!(aba_de(&h), "Layout1");
    assert!(layouts(&h).contains(&"TRS-ARM-P1-01".to_owned()));
}

#[test]
fn recusa_no_meio_do_refazer_com_folha_ativa_volta_a_aba() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A", "B"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    ativar_folha(&mut h, "TRS-ARM-P1-01");
    h.recusa_a_partir_de = Some(h.pedidas + 1);
    h.sujo = false;
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), true, false);
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("recusou") && e.ends_with("; desfaça com U para voltar")),
        "{:?}",
        h.erros
    );
    assert!(h.sujo, "o corte já mudou: o desenho fica alterado");
    assert_eq!(aba_de(&h), "TRS-ARM-P1-01");
    assert_eq!(h.trocas_de_aba, nomes(&["Model", "TRS-ARM-P1-01"]));
}

#[test]
fn falha_ao_ir_para_o_model_nao_cria_nada_e_nao_troca_a_aba() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    ativar_folha(&mut h, "TRS-ARM-P1-01");
    h.recusa_troca_para = Some("Model".into());
    let pedidas = h.pedidas;
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), true, false);
    assert!(
        h.erros.iter().any(|e| e.contains("não foi para o Model")),
        "{:?}",
        h.erros
    );
    assert_eq!(h.pedidas, pedidas, "nenhuma entidade foi pedida ao desenho");
    assert_eq!(aba_de(&h), "TRS-ARM-P1-01");
}

#[test]
fn falha_ao_voltar_para_a_folha_so_avisa() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    ativar_folha(&mut h, "TRS-ARM-P1-01");
    h.recusa_troca_para = Some("TRS-ARM-P1-01".into());
    let antes = total_do_corte(&h, "A");
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), true, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(total_do_corte(&h, "A"), antes);
    assert_eq!(corte_no_papel(&h, "A"), 0);
    assert!(
        h.infos.iter().any(|i| i.contains("não voltou")),
        "{:?}",
        h.infos
    );
}

#[test]
fn sem_folha_ativa_o_refazer_nao_troca_de_aba() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A", "B"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), true, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(h.trocas_de_aba.is_empty(), "{:?}", h.trocas_de_aba);
    assert_eq!(aba_de(&h), "Model");
}

#[test]
fn corte_que_ficou_no_papel_da_erro_de_nao_esta_no_desenho() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    ativar_folha(&mut h, "TRS-ARM-P1-01");
    let bloco = bloco_do_layout(&h, "TRS-ARM-P1-01").expect("bloco");
    let alvos: Vec<Handle> = h
        .doc
        .entities()
        .map(|e| e.common().handle)
        .filter(|hd| e_do_corte(&h, *hd, "A"))
        .collect();
    for e in h.doc.entities_mut() {
        if alvos.contains(&e.common().handle) {
            e.common_mut().owner_handle = bloco;
        }
    }
    h.erros.clear();
    h.sequencia.clear();
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("o corte A não está no desenho")),
        "{:?}",
        h.erros
    );
    assert!(
        !h.sequencia.iter().any(|s| s == "add" || s == "remove"),
        "{:?}",
        h.sequencia
    );
}

/// Host com um corte «Z» sem barra nenhuma (só o título): a linha fica longe de todo o eixo.
fn host_com_corte_sem_barras() -> FakeHost {
    let lista = lista_sintetica();
    let mut h = FakeHost::default();
    h.xrecords
        .insert(NOME_XRECORD.to_owned(), lista_para_entradas(&lista));
    let pedido = PedidoCorte7c3 {
        a: [5000.0, -1000.0, 0.0],
        b: [5000.0, 1000.0, 0.0],
        campos: Some(CamposCorte7c3 {
            nome: "Z".into(),
            vertical: true,
            profundidade: "0,5".into(),
            cota_planta: "0".into(),
            cota_min: String::new(),
            cota_max: String::new(),
            escala: "50".into(),
            completa: false,
        }),
        insercao: Some([10.0, 20.0]),
    };
    executar_corte_7c3(&mut h, &pedido);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    h.sequencia.clear();
    h.infos.clear();
    h
}

#[test]
fn corte_so_com_titulo_nao_passa_na_previsao_do_refazer() {
    let mut h = host_com_corte_sem_barras();
    let reg = registro(vec![prancha("P1", &["Z"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), true, false);
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("o corte Z não está no desenho")),
        "{:?}",
        h.erros
    );
    assert!(h.sequencia.is_empty(), "{:?}", h.sequencia);
}

/// Caixa de concreto de teste (a mesma da revisão 2, N12).
fn caixa_de_concreto(id: &str, lo: [f64; 3], hi: [f64; 3]) -> PecaConcreto {
    let [x0, y0, z0] = lo;
    let [x1, y1, z1] = hi;
    let q: [[[f64; 3]; 4]; 6] = [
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
        solidos: vec![q.iter().map(|q| vec![q.to_vec()]).collect()],
        aberturas: Vec::new(),
    }
}

#[test]
fn previsao_do_refazer_e_a_caixa_que_ele_deixa_no_desenho_sao_iguais() {
    // Corte A movido (50 m, -7,3 m) com um texto de chamada movido; corte B desatualizado (um texto a menos);
    // concreto no desenho. A previsão do refazer tem de ser a caixa que sai depois do refazer.
    let mut h = host_com_cortes_em(&[
        ("A", 10.5, [0.0, 0.0], "50"),
        ("B", 10.5, [200.0, 0.0], "100"),
    ]);
    let reg = registro(vec![prancha("P1", &["A", "B"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    gravar_concreto_dwg(
        &mut h,
        &[caixa_de_concreto(
            "P1",
            [10.0, 20.0, 0.0],
            [11.0, 20.6, 3.0],
        )],
    )
    .expect("concreto");
    let texto_a = h
        .doc
        .entities()
        .find(|e| {
            matches!(e, EntityType::Text(_))
                && e_do_corte(&h, e.common().handle, "A")
                && !titulo_do_host(&h, e)
        })
        .map(|e| e.common().handle)
        .expect("texto de A");
    mover_entidade(&mut h, texto_a, 3.0, 4.0);
    mover_corte(&mut h, "A", 50.0, -7.3);
    let texto_b = h
        .doc
        .entities()
        .find(|e| {
            matches!(e, EntityType::Text(_))
                && e_do_corte(&h, e.common().handle, "B")
                && !titulo_do_host(&h, e)
        })
        .map(|e| e.common().handle)
        .expect("texto de B");
    h.doc.remove_entity(texto_b);
    let lista = lista_sintetica();
    let (pecas, _) = pecas_do_desenho(&h).expect("concreto");
    let mut previstas = Vec::new();
    for nome in ["A", "B"] {
        let g = ler_cortes(&h)
            .expect("cortes")
            .into_iter()
            .find(|c| c.nome == nome)
            .expect("corte");
        let mut avisos = Vec::new();
        previstas.push(base_do_corte(&h, &g, &lista, &pecas, true, &mut avisos).expect("previsão"));
    }
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), true, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    for (nome, prevista) in ["A", "B"].iter().zip(previstas) {
        let g = ler_cortes(&h)
            .expect("cortes")
            .into_iter()
            .find(|c| c.nome == *nome)
            .expect("corte");
        let mut avisos = Vec::new();
        let desenhada =
            base_do_corte(&h, &g, &lista, &pecas, false, &mut avisos).expect("desenhado");
        assert!(avisos.is_empty(), "{nome}: {avisos:?}");
        for i in 0..2 {
            assert!(
                (prevista.corte.insercao[i] - desenhada.corte.insercao[i]).abs() < 1e-6,
                "{nome} inserção {i}"
            );
            assert!(
                (prevista.origem[i] - desenhada.origem[i]).abs() < 1e-6,
                "{nome} origem {i}"
            );
        }
        for i in 0..4 {
            assert!(
                (prevista.caixa[i] - desenhada.caixa[i]).abs() < 1e-6,
                "{nome} caixa {i}: {:?} e {:?}",
                prevista.caixa,
                desenhada.caixa
            );
        }
    }
}

#[test]
fn texto_de_pranchas_que_mudam_sai_no_plural_e_no_singular() {
    assert_eq!(
        texto_mudaram(&nomes(&["P2", "P3"])),
        "as pranchas P2, P3 mudaram"
    );
    assert_eq!(texto_mudaram(&nomes(&["P2"])), "a prancha P2 mudou");
}

#[test]
fn com_duas_janelas_do_corte_fica_a_de_menor_desvio() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    let hd = handle_do_viewport(&h, "P1", "A");
    let centro0 = vp_do_corte(&h, "P1", "A").center;
    // Uma cópia do viewport (mesmo XDATA, mesma folha). A original anda 12 mm e a cópia 30 mm: as duas
    // saem do centro gravado, e vale a de menor desvio.
    let mut copia: EntityType = h
        .doc
        .entities()
        .find(|e| e.common().handle == hd)
        .cloned()
        .expect("viewport");
    copia.common_mut().handle = Handle::NULL;
    h.add_entity(copia);
    let janelas_de_a: Vec<Handle> = h
        .doc
        .entities()
        .filter(|e| matches!(e, EntityType::Viewport(_)))
        .filter(|e| {
            h.read_record(e.common().handle, APP_XDATA)
                .is_some_and(|r| matches!(r.values.get(3), Some(XDataValue::String(c)) if c == "A"))
        })
        .map(|e| e.common().handle)
        .collect();
    assert_eq!(janelas_de_a.len(), 2, "{janelas_de_a:?}");
    let outra = janelas_de_a.into_iter().find(|x| *x != hd).expect("cópia");
    mover_entidade(&mut h, hd, 12.0, 0.0);
    mover_entidade(&mut h, outra, 30.0, 0.0);
    h.infos.clear();
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), true, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let c1 = vp_do_corte(&h, "P1", "A").center;
    assert!(
        (c1.x - (centro0.x + 12.0)).abs() < 1e-6 && (c1.y - centro0.y).abs() < 1e-6,
        "{c1:?} {centro0:?}"
    );
}

#[test]
fn folha_que_sai_sem_desenho_do_usuario_avisa_que_saiu() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    folha_sobrando(&mut h, "TRS-ARM-P1-02", false);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), true, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(!layouts(&h).contains(&"TRS-ARM-P1-02".to_owned()));
    assert!(
        h.infos
            .iter()
            .any(|i| i.contains("a folha TRS-ARM-P1-02 saiu: não é mais usada")),
        "{:?}",
        h.infos
    );
}

#[test]
fn copia_com_nome_da_familia_sai_com_aviso() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    copiar_layout(&mut h, "TRS-ARM-P1-01", "TRS-ARM-P1-02");
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), true, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(!layouts(&h).contains(&"TRS-ARM-P1-02".to_owned()));
    assert!(
        h.infos
            .iter()
            .any(|i| i.contains("a folha TRS-ARM-P1-02 saiu: não é mais usada")),
        "{:?}",
        h.infos
    );
}

#[test]
fn folha_vazia_do_usuario_que_sobra_fica_e_nao_avisa() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    h.table_operation(TableOperation::LayoutCreate {
        name: "TRS-ARM-P1-02".into(),
    })
    .expect("layout do usuário");
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), true, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(layouts(&h).contains(&"TRS-ARM-P1-02".to_owned()));
    assert!(!h.infos.iter().any(|i| i.contains("saiu")), "{:?}", h.infos);
}

#[test]
fn viewport_levado_a_outra_folha_sem_sair_do_lugar_fica_nela() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    h.table_operation(TableOperation::LayoutCreate {
        name: "TRS-ARM-P1-02".into(),
    })
    .expect("layout 02");
    let bloco2 = bloco_do_layout(&h, "TRS-ARM-P1-02").expect("bloco 02");
    let hd = handle_do_viewport(&h, "P1", "A");
    // Só muda o dono: o centro fica no gravado (desvio zero).
    for ent in h.doc.entities_mut() {
        if ent.common().handle == hd {
            ent.common_mut().owner_handle = bloco2;
        }
    }
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let dono = h
        .doc
        .entities()
        .find(|e| {
            matches!(e, EntityType::Viewport(_))
                && h.read_record(e.common().handle, APP_XDATA).is_some_and(
                    |r| matches!(r.values.get(3), Some(XDataValue::String(c)) if c == "A"),
                )
        })
        .map(|e| e.common().owner_handle)
        .expect("viewport A");
    assert_eq!(dono, bloco2);
}

#[test]
fn primeira_gravacao_que_falha_nao_manda_desfazer() {
    let mut h = com_dois_cortes();
    h.falha_create = true;
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    assert!(
        h.erros.iter().any(|e| e.contains("falha simulada")),
        "{:?}",
        h.erros
    );
    assert!(
        !h.erros.iter().any(|e| e.contains("desfaça com U")),
        "nada mudou, então não há o que desfazer: {:?}",
        h.erros
    );
    assert!(!h.sujo);
}

#[test]
fn pdf_que_nao_pinta_a_cor_diz_que_o_pdf_nao_saiu() {
    let dir = tmp_dir("pdf-cor-7c4");
    let mut h = com_dois_cortes();
    h.caminho = Some(dir.join("obra.dwg"));
    let mut barras = Layer::new("ARM_CORTE_BARRAS");
    barras.color = Color::Index(1);
    h.doc.layers.add_or_replace(barras);
    h.falha_cor_camada = Some("ARM_CORTE_BARRAS".into());
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, true);
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("recusou a mudança; o PDF não foi gerado")),
        "{:?}",
        h.erros
    );
}

#[test]
fn layout_com_numero_sem_zero_a_esquerda_nao_e_folha_da_prancha() {
    let mut h = com_dois_cortes();
    h.table_operation(TableOperation::LayoutCreate {
        name: "TRS-ARM-P1-1".into(),
    })
    .expect("layout do usuário");
    linha_do_usuario(&mut h, "TRS-ARM-P1-1");
    let antes = contar_no_layout(&h, "TRS-ARM-P1-1");
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let bloco = bloco_do_layout(&h, "TRS-ARM-P1-1").expect("bloco do usuário");
    let nossas = h
        .doc
        .entities()
        .filter(|e| e.common().owner_handle == bloco && e_nossa(&h, e.common().handle, "P1"))
        .count();
    assert_eq!(nossas, 0, "nada nosso no layout do usuário");
    assert_eq!(contar_no_layout(&h, "TRS-ARM-P1-1"), antes);
    assert!(layouts(&h).contains(&"TRS-ARM-P1-01".to_owned()));
}

/// Host com a lista do sintético mais uma posição «N90» sem barra e avulsa (fora do corte).
fn host_com_posicao_sem_barra() -> FakeHost {
    let mut h = com_dois_cortes();
    let mut lista = lista_sintetica();
    let mut p = lista.posicoes[0].clone();
    p.pos = 90;
    p.eixos.clear();
    p.conjuntos.clear();
    p.avulsa = true;
    lista.posicoes.push(p);
    h.xrecords
        .insert(NOME_XRECORD.to_owned(), lista_para_entradas(&lista));
    h
}

#[test]
fn aviso_de_sobra_so_com_posicao_sem_barra_fora_das_pranchas() {
    // Só o (c): os conjuntos de A e B estão na prancha; a N2 (sem barra do sintético) e a N90 ficam de fora.
    let mut h = host_com_posicao_sem_barra();
    let reg = registro(vec![prancha("P1", &["A", "B"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    assert!(
        h.infos
            .iter()
            .any(|i| i.contains("aviso: posições sem barra no modelo fora das pranchas: N2, N90")),
        "{:?}",
        h.infos
    );
    assert!(
        !h.infos
            .iter()
            .any(|i| i.contains("fora de todas as pranchas")),
        "{:?}",
        h.infos
    );
}

#[test]
fn aviso_de_sobra_so_com_conjunto_fora_das_pranchas() {
    // Só o (b): a prancha leva as posições sem barra (avulsas), e os conjuntos ficam de fora.
    let mut h = com_dois_cortes();
    let mut pr = prancha("P1", &[]);
    pr.avulsas = true;
    let reg = registro(vec![pr]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    assert!(
        h.infos
            .iter()
            .any(|i| i.contains("aviso: ") && i.contains("fora de todas as pranchas: N1")),
        "{:?}",
        h.infos
    );
    assert!(
        !h.infos
            .iter()
            .any(|i| i.contains("posições sem barra no modelo fora das pranchas")),
        "{:?}",
        h.infos
    );
}

#[test]
fn aviso_de_sobra_com_os_dois_casos() {
    // Os dois: conjuntos fora (b) e a N2 e a N90 sem barra fora (c).
    let mut h = host_com_posicao_sem_barra();
    let reg = registro(vec![prancha("P1", &[])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    assert!(
        h.infos
            .iter()
            .any(|i| i.contains("fora de todas as pranchas: N1")),
        "{:?}",
        h.infos
    );
    assert!(
        h.infos
            .iter()
            .any(|i| i.contains("posições sem barra no modelo fora das pranchas: N2, N90")),
        "{:?}",
        h.infos
    );
}

#[test]
fn sem_aviso_de_sobra_quando_nada_fica_de_fora() {
    let mut h = com_dois_cortes();
    let mut pr = prancha("P1", &["A", "B"]);
    pr.avulsas = true;
    let reg = registro(vec![pr]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    assert!(
        !h.infos
            .iter()
            .any(|i| i.contains("fora de todas as pranchas") || i.contains("fora das pranchas")),
        "{:?}",
        h.infos
    );
}

#[test]
fn conferencia_de_folhas_novas_olha_todas_e_nao_so_a_primeira() {
    // Duas folhas em A3 (1:10); a folha 02 é de um layout do usuário que não é da prancha.
    let mut h = host_com_cortes_em(&[
        ("A", 10.5, [0.0, 0.0], "10"),
        ("B", 10.5, [40.0, 0.0], "10"),
    ]);
    h.table_operation(TableOperation::LayoutCreate {
        name: "TRS-ARM-P1-02".into(),
    })
    .expect("layout do usuário");
    linha_do_usuario(&mut h, "TRS-ARM-P1-02");
    h.sequencia.clear();
    let mut pr = prancha("P1", &["A", "B"]);
    pr.formato = FormatoFolha::A3;
    let reg = registro(vec![pr]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("já existe um layout TRS-ARM-P1-02 que não é da prancha")),
        "{:?}",
        h.erros
    );
    assert!(h.sequencia.is_empty(), "{:?}", h.sequencia);
    assert!(!h.sujo);
}

#[test]
fn original_movido_ganha_da_copia_que_ficou_no_centro_em_outra_folha() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    let hd = handle_do_viewport(&h, "P1", "A");
    let centro0 = vp_do_corte(&h, "P1", "A").center;
    // A cópia fica na folha 02, no centro gravado; o original anda 12 mm na folha 01 (a do XDATA).
    copiar_layout(&mut h, "TRS-ARM-P1-01", "TRS-ARM-P1-02");
    mover_entidade(&mut h, hd, 12.0, 0.0);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), true, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let c1 = vp_do_corte(&h, "P1", "A").center;
    assert!(
        (c1.x - (centro0.x + 12.0)).abs() < 1e-6 && (c1.y - centro0.y).abs() < 1e-6,
        "{c1:?} {centro0:?}"
    );
}

/// Previsão e desenho batem (N12): o corte B com entidades apagadas, criado com refazer, não sai «desatualizado»
/// e os viewports ficam iguais aos de um refazer logo depois, sem cortes.
#[test]
fn previsao_do_refazer_e_o_desenho_que_ele_deixa_batem() {
    let mut h = host_com_cortes_em(&[
        ("A", 10.5, [0.0, 0.0], "50"),
        ("B", 10.5, [200.0, 0.0], "100"),
    ]);
    let reg = registro(vec![prancha("P1", &["A", "B"])]);
    let velhos = handles_do_corte_7c3(&h, "B");
    for hd in velhos.iter().skip(2) {
        h.doc.remove_entity(*hd);
    }
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), true, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        !h.infos.iter().any(|i| i.contains("desatualizado")),
        "{:?}",
        h.infos
    );
    let medidas = |h: &FakeHost, c: &str| {
        let v = vp_do_corte(h, "P1", c);
        [
            v.center.x,
            v.center.y,
            v.width,
            v.height,
            v.view_target.x,
            v.view_target.y,
            v.view_height,
        ]
    };
    let (a, b) = (medidas(&h, "A"), medidas(&h, "B"));
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    for (x, y) in a
        .iter()
        .chain(&b)
        .zip(medidas(&h, "A").iter().chain(&medidas(&h, "B")))
    {
        assert!((x - y).abs() < 1e-6, "{a:?} {b:?}");
    }
}

/// I10: a quantidade ajustada de uma posição dividida entre a prancha e a sobra dá o seu aviso uma vez só.
#[test]
fn quantidade_ajustada_dividida_com_sobra_avisa_uma_vez_so() {
    let mut h = com_dois_cortes();
    let mut lista = lista_sintetica();
    let reg = registro(vec![prancha("P1", &["A"])]);
    // O sintético não divide posição nenhuma entre a prancha e a sobra. A posição com duas barras ganha uma cópia
    // deslocada delas, num segundo conjunto: essa parte vai para a sobra e a posição fica dividida.
    let i = lista
        .posicoes
        .iter()
        .position(|p| p.eixos.len() > 1)
        .expect("posição com duas barras");
    let pos = lista.posicoes[i].pos;
    let n = u32::try_from(lista.posicoes[i].eixos.len()).unwrap_or(0);
    let fora: Vec<Vec<[f64; 3]>> = lista.posicoes[i]
        .eixos
        .iter()
        .map(|b| b.iter().map(|q| [q[0] + 500.0, q[1], q[2]]).collect())
        .collect();
    lista.posicoes[i].eixos.extend(fora);
    lista.posicoes[i].conjuntos.push(n);
    // 999 nunca é o total de barras: o aviso da quantidade ajustada sai.
    lista.posicoes[i].quantidade = 999;
    h.xrecords
        .insert(NOME_XRECORD.to_owned(), lista_para_entradas(&lista));
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let aviso = "a quantidade ajustada (999) só vale".to_owned();
    let quantos = h.infos.iter().filter(|i| i.contains(&aviso)).count();
    assert_eq!(quantos, 1, "N{pos}: {:?}", h.infos);
}

/// m18: ida ao Model recusada no refazer de um corte deixa o corte e o registro como estavam, e a aba volta.
#[test]
fn ida_ao_model_recusada_no_refazer_deixa_o_corte_e_o_registro() {
    let mut h = com_dois_cortes();
    let reg = registro(vec![prancha("P1", &["A"])]);
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), false, false);
    ativar_folha(&mut h, "TRS-ARM-P1-01");
    h.recusa_troca_para = Some("Model".into());
    let cortes_antes = handles_do_corte_7c3(&h, "A");
    let registro_antes = ler_registro(&h).expect("registro");
    executar_pranchas(&mut h, COMANDO_TESTE, &reg, &nomes(&["P1"]), true, false);
    assert!(
        h.erros.iter().any(|e| e.contains("não foi para o Model")),
        "{:?}",
        h.erros
    );
    assert_eq!(handles_do_corte_7c3(&h, "A"), cortes_antes);
    assert_eq!(ler_registro(&h).expect("registro"), registro_antes);
    assert_eq!(aba_de(&h), "TRS-ARM-P1-01");
}

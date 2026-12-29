//! Testes de `armar_revit` (Parte 6D2b): clique na aresta do `TRS_CONCRETO3D`, janela, receita, gravação, rearmar,
//! renumeração do IFC, vão, apagar pela aresta e pela barra, e as recusas. O oráculo das barras é a caixa de ENTRADA
//! (os parâmetros da peça), e não a forma reconhecida.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::float_cmp,
    clippy::panic
)]

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use aco_lista::concreto::{PecaConcreto, SolidoConcreto};
use ocs_plugin_api::dialog::{DialogControl, DialogResponse, DialogValue};
use ocs_plugin_api::host::document::entities::Line;
use ocs_plugin_api::host::document::types::Vector3;
use ocs_plugin_api::host::{
    CommandStep, EntityType, ExtendedDataRecord, Handle, HostApi, InteractiveCommand, XDataValue,
};

use super::*;
use crate::armadura_concreto::gravar_concreto_dwg;
use crate::armar::testes::trava as trava_armar;
use crate::armar_dwg::NOME_PECAS;
use crate::bim::criar_elemento;
use crate::canal_escrita::APP_XDATA;
use crate::concreto_3d::{self, Parte};
use crate::conjunto_dwg;
use crate::teste_host::FakeHost;
use civil_bim::{ElementoBim, MaterialConcreto};

type V3 = [f64; 3];

/// Trava dos testes deste módulo (o estado `TROCA` e `RESPOSTA` é global).
static TRAVA: Mutex<()> = Mutex::new(());

/// Trava dos testes deste módulo e do `TRS_ARMAR` (o clique guardado também é global).
/// Ordem fixa: R (esta), depois A (`armar::testes::trava`). Quem usa o caminho do Revit fora daqui segura esta função.
pub(crate) fn trava() -> (
    std::sync::MutexGuard<'static, ()>,
    std::sync::MutexGuard<'static, ()>,
) {
    let b = TRAVA
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let a = trava_armar();
    (a, b)
}

/// Prisma de contorno `pol` (com furos), girado de `giro` em torno de z, com a base em `o` e altura `h`.
fn prisma(o: V3, pol: &[[f64; 2]], furos: &[Vec<[f64; 2]>], h: f64, giro: f64) -> SolidoConcreto {
    let (s, c) = giro.sin_cos();
    let p3 = |q: [f64; 2], z: f64| {
        [
            o[0] + c * q[0] - s * q[1],
            o[1] + s * q[0] + c * q[1],
            o[2] + z,
        ]
    };
    let mut todos: Vec<Vec<[f64; 2]>> = vec![pol.to_vec()];
    todos.extend(furos.iter().cloned());
    let fundo: Vec<Vec<V3>> = todos
        .iter()
        .map(|laco| laco.iter().map(|q| p3(*q, 0.0)).collect())
        .collect();
    let topo: Vec<Vec<V3>> = todos
        .iter()
        .map(|laco| laco.iter().map(|q| p3(*q, h)).collect())
        .collect();
    let mut faces: Vec<Vec<Vec<V3>>> = vec![fundo, topo];
    for laco in &todos {
        let n = laco.len();
        for i in 0..n {
            let (a, b) = (laco[i], laco[(i + 1) % n]);
            faces.push(vec![vec![p3(a, 0.0), p3(b, 0.0), p3(b, h), p3(a, h)]]);
        }
    }
    faces
}

/// Caixa de canto `o`, medidas `m` (em x, y, z antes do giro), girada de `giro`.
fn caixa(o: V3, m: V3, giro: f64) -> SolidoConcreto {
    let quad = [[0.0, 0.0], [m[0], 0.0], [m[0], m[1]], [0.0, m[1]]];
    prisma(o, &quad, &[], m[2], giro)
}

/// Peça do concreto com os sólidos e os vãos dados.
fn peca(
    id: &str,
    nome: &str,
    solidos: Vec<SolidoConcreto>,
    aberturas: Vec<SolidoConcreto>,
) -> PecaConcreto {
    PecaConcreto {
        id: id.to_owned(),
        tipo: "pilar".to_owned(),
        nome: nome.to_owned(),
        solidos,
        aberturas,
    }
}

/// Host com o concreto gravado e o 3D desenhado (como `TRS_CONCRETO3D` deixa).
fn host_com(pecas: &[PecaConcreto]) -> FakeHost {
    let mut h = FakeHost::default();
    gravar_concreto_dwg(&mut h, pecas).expect("concreto de teste");
    concreto_3d::despachar(&mut h);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    h
}

/// Handle de uma aresta do 3D com a peça e a parte dadas.
fn aresta(h: &FakeHost, peca_id: &str, parte: Parte) -> Handle {
    h.doc
        .entities()
        .map(|e| e.common().handle)
        .find(|hd| {
            concreto_3d::carimbo_do_concreto(h, *hd)
                .is_some_and(|c| c.peca == peca_id && c.parte == parte)
        })
        .expect("aresta de teste")
}

/// Uma linha com o carimbo do 3D, mas com geometria que não confere com o concreto (aresta desatualizada).
fn aresta_falsa(h: &mut FakeHost, peca_id: &str) -> Handle {
    let linha = Line::from_points(Vector3::new(7.0, 7.0, 7.0), Vector3::new(8.0, 7.0, 7.0));
    let handle = h.add_entity(EntityType::Line(linha));
    let mut registro = ExtendedDataRecord::new(APP_XDATA);
    registro.add_value(XDataValue::String("CONCRETO_3D".into()));
    registro.add_value(XDataValue::Integer16(1));
    registro.add_value(XDataValue::String(peca_id.into()));
    registro.add_value(XDataValue::String("S0".into()));
    assert!(h.write_record(handle, registro));
    handle
}

/// Clique numa entidade: guarda o alvo e segue para a janela (ou o erro). Devolve a janela, se abriu.
fn clicar(h: &mut FakeHost, handle: Handle) -> Option<Box<dyn InteractiveCommand>> {
    crate::armar::guardar_alvo(Instant::now(), handle);
    crate::armar::despachar_janela(h);
    h.janela_aberta.take()
}

/// Valores padrão da janela, como a resposta traria.
fn mapa_padrao(janela: &dyn InteractiveCommand) -> HashMap<String, DialogValue> {
    let mut mapa = HashMap::new();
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

/// Índice de escolha para um par da janela.
fn opcao(indice: usize) -> DialogValue {
    DialogValue::Choice {
        index: indice,
        text: String::new(),
    }
}

/// Texto para um par da janela.
fn txt(t: &str) -> DialogValue {
    DialogValue::Text(t.to_owned())
}

/// Responde à janela com os padrões e os pares dados; devolve o passo que ela despachou.
fn responder(janela: &mut dyn InteractiveCommand, pares: &[(&str, DialogValue)]) -> String {
    let mut mapa = mapa_padrao(janela);
    for (chave, valor) in pares {
        mapa.insert((*chave).to_owned(), valor.clone());
    }
    match janela.on_dialog_response(DialogResponse::Submitted(mapa)) {
        CommandStep::Dispatch(passo) => passo,
        outro => panic!("a janela não despachou: {outro:?}"),
    }
}

/// Confirma a janela e roda o passo que ela pediu (a gravação, ou a janela da receita nova).
fn confirmar(
    h: &mut FakeHost,
    janela: &mut Box<dyn InteractiveCommand>,
    pares: &[(&str, DialogValue)],
) {
    let passo = responder(janela.as_mut(), pares);
    assert!(crate::comandos::despachar(h, &passo), "{passo}");
}

/// Clica e confirma: arma o sólido com os pares (ou os padrões).
fn armar(h: &mut FakeHost, handle: Handle, pares: &[(&str, DialogValue)]) {
    let Some(mut janela) = clicar(h, handle) else {
        panic!("janela aberta? erros={:?} infos={:?}", h.erros, h.infos);
    };
    confirmar(h, &mut janela, pares);
}

/// Como [`armar`], pela aresta de uma peça e uma parte.
fn armar_aresta(h: &mut FakeHost, peca_id: &str, parte: Parte, pares: &[(&str, DialogValue)]) {
    let handle = aresta(h, peca_id, parte);
    armar(h, handle, pares);
}

/// Como [`clicar`], pela aresta de uma peça e uma parte.
fn clicar_aresta(
    h: &mut FakeHost,
    peca_id: &str,
    parte: Parte,
) -> Option<Box<dyn InteractiveCommand>> {
    let handle = aresta(h, peca_id, parte);
    clicar(h, handle)
}

/// Linhas `I:` do desenho, com a origem e os campos.
fn linhas_ifc(h: &FakeHost) -> Vec<DadosPeca> {
    armar_dwg::ler(h)
        .expect("armações")
        .legiveis
        .into_iter()
        .filter(|p| matches!(p.origem, OrigemPeca::Ifc(_)))
        .collect()
}

/// Campo texto de uma linha, pela chave.
fn campo_de(linha: &DadosPeca, chave: &str) -> Option<String> {
    linha.campos.iter().find_map(|(c, v)| match v {
        CampoJanela::Texto(t) if c == chave => Some(t.clone()),
        _ => None,
    })
}

/// Pontos de todos os eixos de todas as barras do registro (m).
fn pontos_do_registro(h: &FakeHost) -> Vec<V3> {
    let passo = conjunto_dwg::PASSO_GRAUS.to_radians();
    let registro = conjunto_dwg::ler_registro(h).expect("registro");
    registro
        .conjuntos
        .iter()
        .flat_map(|c| c.eixos_m(passo).unwrap_or_default())
        .flatten()
        .collect()
}

/// Ponto dentro da caixa de canto `o`, medidas `m`, girada de `giro`, com a margem dada em cada face.
fn dentro_da_caixa(p: V3, o: V3, m: V3, giro: f64, margem: f64) -> bool {
    let (s, c) = giro.sin_cos();
    let (dx, dy, dz) = (p[0] - o[0], p[1] - o[1], p[2] - o[2]);
    let x = c * dx + s * dy;
    let y = -s * dx + c * dy;
    let z = dz;
    x >= margem - 1e-9
        && x <= m[0] - margem + 1e-9
        && y >= margem - 1e-9
        && y <= m[1] - margem + 1e-9
        && z >= margem - 1e-9
        && z <= m[2] - margem + 1e-9
}

/// Margem das barras: o cobrimento padrão (3 cm) menos a tolerância de 0,2 mm do briefing.
const MARGEM: f64 = 0.03 - 0.0002;

#[test]
fn caixas_de_cada_tipo_armam_com_chaves_internas_e_barras_dentro() {
    let _t = trava();
    let casos: [(V3, V3, f64, &str, &str); 4] = [
        // (canto, medidas, giro, receita esperada na janela, título)
        ([0.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.4, "pilar", "pilar"),
        (
            [650000.0, 7000000.0, 100.0],
            [6.0, 0.3, 0.6],
            0.4,
            "viga",
            "viga",
        ),
        ([10.0, 20.0, 0.0], [10.0, 0.3, 3.0], 0.0, "parede", "parede"),
        ([0.0, 0.0, 0.0], [6.0, 4.0, 0.3], 0.4, "laje", "laje"),
    ];
    for (o, m, giro, nome_receita, _) in casos {
        let p = peca("#1", "Peça de teste", vec![caixa(o, m, giro)], Vec::new());
        let mut h = host_com(std::slice::from_ref(&p));
        let handle = aresta(&h, "#1", Parte::Solido(0));
        let janela = clicar(&mut h, handle).expect("janela aberta");
        assert_eq!(
            h.titulos.last().map(String::as_str),
            Some(format!("TRSul: armar {nome_receita} «Peça de teste»").as_str()),
            "{nome_receita}"
        );
        drop(janela);
        armar(&mut h, handle, &[]);
        assert!(h.erros.is_empty(), "{nome_receita}: {:?}", h.erros);
        let linhas = linhas_ifc(&h);
        assert_eq!(linhas.len(), 1, "{nome_receita}");
        assert_eq!(linhas[0].origem.texto(), "#1.0");
        assert_eq!(
            linhas[0].tipo.texto(),
            if nome_receita == "laje" {
                "laje"
            } else {
                nome_receita
            }
        );
        assert_eq!(
            campo_de(&linhas[0], CHAVE_NOME).as_deref(),
            Some("Peça de teste")
        );
        assert!(
            campo_de(&linhas[0], CHAVE_FORMA).is_some(),
            "{nome_receita}"
        );
        assert!(
            linhas[0].campos.iter().all(|(c, _)| c != ID_RECEITA),
            "a receita não vai para a linha"
        );
        assert!(
            h.infos.iter().any(|m| m.starts_with(&format!("TRS_ARMAR: {nome_receita} «Peça de teste» armad"))),
            "{:?}",
            h.infos
        );
        let barras = pontos_do_registro(&h);
        assert!(!barras.is_empty(), "{nome_receita}");
        for ponto in &barras {
            assert!(
                dentro_da_caixa(*ponto, o, m, giro, MARGEM),
                "{nome_receita}: {ponto:?} fora"
            );
        }
    }
}

#[test]
fn placa_em_pe_com_janela_so_tem_placa_e_chaves() {
    let _t = trava();
    let o = [0.0, 0.0, 0.0];
    let m = [6.0, 0.3, 3.0];
    // O vão atravessa a espessura (y de -1 a 1): x de 1 a 2 e z de 1 a 2.
    let janela_vao = caixa([1.0, -1.0, 1.0], [1.0, 2.0, 1.0], 0.0);
    let p = peca(
        "#1",
        "Parede com janela",
        vec![caixa(o, m, 0.0)],
        vec![janela_vao],
    );
    let mut h = host_com(std::slice::from_ref(&p));
    let handle = aresta(&h, "#1", Parte::Solido(0));
    let janela = clicar(&mut h, handle).expect("janela aberta");
    assert_eq!(
        h.titulos.last().map(String::as_str),
        Some("TRSul: armar placa «Parede com janela»")
    );
    let ajuda_da_janela = janela.modal_dialog().map(|d| {
        d.rows
            .iter()
            .flat_map(|l| l.controls.iter())
            .any(|c| matches!(c, DialogControl::InfoText { text, .. } if text.starts_with("Placa em pé")))
    });
    assert_eq!(ajuda_da_janela, Some(true));
    drop(janela);
    armar(&mut h, handle, &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let linhas = linhas_ifc(&h);
    assert_eq!(linhas.len(), 1);
    assert_eq!(linhas[0].tipo, TipoArmacao::Laje);
    let barras = pontos_do_registro(&h);
    assert!(!barras.is_empty());
    assert!(
        h.infos
            .iter()
            .any(|m| m.starts_with("TRS_ARMAR: placa «Parede com janela» armada")),
        "{:?}",
        h.infos
    );
    // Nenhuma barra cai dentro da janela (o vão de 1 m × 1 m entre x = 1 e 2, z = 1 e 2).
    for ponto in &barras {
        let no_vao = ponto[0] > 1.0 + 0.0 && ponto[0] < 2.0 && ponto[2] > 1.0 && ponto[2] < 2.0;
        assert!(!no_vao, "barra no vão: {ponto:?}");
    }
}

#[test]
fn trocar_receita_nao_grava_e_abre_a_da_nova() {
    let _t = trava();
    let p = peca(
        "#1",
        "Parede",
        vec![caixa([10.0, 20.0, 0.0], [10.0, 0.3, 3.0], 0.0)],
        Vec::new(),
    );
    let mut h = host_com(std::slice::from_ref(&p));
    let handle = aresta(&h, "#1", Parte::Solido(0));
    let mut janela = clicar(&mut h, handle).expect("janela");
    // Receitas: pilar, viga, parede, laje. A parede é a 3ª (índice 2); a laje (placa em pé) é a 4ª (índice 3).
    confirmar(&mut h, &mut janela, &[("receita", opcao(3))]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        linhas_ifc(&h).is_empty(),
        "nada gravado ao trocar a receita"
    );
    let mut nova = h.janela_aberta.take().expect("janela da placa");
    assert_eq!(
        h.titulos.last().map(String::as_str),
        Some("TRSul: armar placa «Parede»")
    );
    confirmar(&mut h, &mut nova, &[]);
    let linhas = linhas_ifc(&h);
    assert_eq!(linhas.len(), 1);
    assert_eq!(linhas[0].tipo, TipoArmacao::Laje);
}

#[test]
fn rearmar_por_aresta_troca_barras_e_mantem_o_id_de_linha() {
    let _t = trava();
    let p = peca(
        "#1",
        "Pilar P",
        vec![caixa([0.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.0)],
        Vec::new(),
    );
    let mut h = host_com(std::slice::from_ref(&p));
    let handle = aresta(&h, "#1", Parte::Solido(0));
    armar(&mut h, handle, &[("cobrimento", txt("3"))]);
    let antes = linhas_ifc(&h);
    assert_eq!(antes.len(), 1);
    let id_antes = antes[0].id;
    let barras_antes = pontos_do_registro(&h).len();
    // Rearmar: a janela já traz os campos guardados.
    let mut janela = clicar(&mut h, handle).expect("janela de rearmar");
    assert_eq!(
        h.titulos.last().map(String::as_str),
        Some("TRSul: rearmar pilar «Pilar P»")
    );
    let mapa = mapa_padrao(janela.as_ref());
    assert_eq!(mapa.get("cobrimento"), Some(&DialogValue::Text("3".into())));
    confirmar(&mut h, &mut janela, &[("cobrimento", txt("5"))]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let depois = linhas_ifc(&h);
    assert_eq!(depois.len(), 1, "uma linha só");
    assert_eq!(depois[0].id, id_antes, "mesmo id de linha");
    assert_eq!(
        campo_de(&depois[0], CHAVE_FORMA),
        campo_de(&antes[0], CHAVE_FORMA)
    );
    assert_eq!(
        pontos_do_registro(&h).len(),
        barras_antes,
        "barras trocadas, sem sobra"
    );
    // Com cobrimento de 5 cm, nenhum eixo chega a menos de 5 cm da face (tolerância de 0,2 mm).
    let (o, m) = ([0.0, 0.0, 0.0], [0.3, 0.3, 3.0]);
    for ponto in pontos_do_registro(&h) {
        assert!(
            dentro_da_caixa(ponto, o, m, 0.0, 0.05 - 0.0002),
            "{ponto:?}"
        );
    }
}

#[test]
fn rearmar_trocando_a_receita_avisa_e_tira_a_armacao_antiga() {
    let _t = trava();
    let p = peca(
        "#1",
        "Parede",
        vec![caixa([10.0, 20.0, 0.0], [10.0, 0.3, 3.0], 0.0)],
        Vec::new(),
    );
    let mut h = host_com(std::slice::from_ref(&p));
    let handle = aresta(&h, "#1", Parte::Solido(0));
    armar(&mut h, handle, &[]);
    let antigos: Vec<u32> = conjunto_dwg::ler_registro(&h)
        .expect("registro")
        .conjuntos
        .iter()
        .map(|c| c.id)
        .collect();
    assert!(!antigos.is_empty());
    let mut janela = clicar(&mut h, handle).expect("janela");
    confirmar(&mut h, &mut janela, &[("receita", opcao(3))]);
    let mut nova = h.janela_aberta.take().expect("janela da placa");
    confirmar(&mut h, &mut nova, &[]);
    // Clicar de novo: a armação achada é placa, e o título diz «rearmar».
    let _ = clicar(&mut h, handle).expect("janela de rearmar");
    assert_eq!(
        h.titulos.last().map(String::as_str),
        Some("TRSul: rearmar placa «Parede»")
    );
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(
        h.infos.iter().any(|m| m.contains("saiu a armação antiga")),
        "{:?}",
        h.infos
    );
    let atuais: Vec<u32> = conjunto_dwg::ler_registro(&h)
        .expect("registro")
        .conjuntos
        .iter()
        .map(|c| c.id)
        .collect();
    assert!(
        antigos.iter().all(|id| !atuais.contains(id)),
        "nenhuma barra antiga"
    );
}

#[test]
fn id_renumerado_acha_a_armacao_da_peca_e_avisa() {
    let _t = trava();
    let a = caixa([0.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.0);
    let b = caixa([10.0, 0.0, 0.0], [0.4, 0.4, 3.0], 0.0);
    let mut h = host_com(&[
        peca("#1", "A", vec![a.clone()], Vec::new()),
        peca("#2", "B", vec![b.clone()], Vec::new()),
    ]);
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    armar_aresta(&mut h, "#2", Parte::Solido(0), &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    // O Revit reexporta: os ids trocam (a geometria de A agora tem o id #2, a de B o #1).
    let trocadas = vec![
        peca("#2", "A", vec![a], Vec::new()),
        peca("#1", "B", vec![b], Vec::new()),
    ];
    gravar_concreto_dwg(&mut h, &trocadas).expect("concreto renumerado");
    concreto_3d::despachar(&mut h);
    let lido = armar_dwg::ler(&h).expect("armações");
    let registro = conjunto_dwg::ler_registro(&h).expect("registro");
    let achada = armacao_do_solido(&lido, &registro, &trocadas, 0, 0).expect("armação de A");
    assert_eq!(achada.0.origem.texto(), "#1.0", "A acha a própria linha");
    assert_eq!(
        achada.1,
        Ligacao::Renumerada {
            antiga: "#1.0".to_owned(),
            vaos: false
        }
    );
    let achada_b = armacao_do_solido(&lido, &registro, &trocadas, 1, 0).expect("armação de B");
    assert_eq!(
        achada_b.1,
        Ligacao::Renumerada {
            antiga: "#2.0".to_owned(),
            vaos: false
        }
    );
    // Clicar em A pela aresta nova: a janela sai e o aviso de renumeração vai junto.
    let handle = aresta(&h, "#2", Parte::Solido(0));
    let mut janela = clicar(&mut h, handle).expect("janela de A");
    assert!(
        h.infos
            .iter()
            .any(|m| m.contains("outro número do IFC (#1.0)")),
        "{:?}",
        h.infos
    );
    // Confirmar: a linha de A passa a levar o id novo (#2.0), não o antigo: a próxima leitura acha a peça por ele.
    confirmar(&mut h, &mut janela, &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let lido = armar_dwg::ler(&h).expect("armações");
    let registro = conjunto_dwg::ler_registro(&h).expect("registro");
    let depois =
        armacao_do_solido(&lido, &registro, &trocadas, 0, 0).expect("linha de A depois de armar");
    assert_eq!(
        depois.0.origem.texto(),
        "#2.0",
        "a linha gravada leva o id novo"
    );
}

#[test]
fn id_reusado_por_peca_distante_e_nova_e_alargada_e_mudou() {
    let _t = trava();
    let original = caixa([0.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.0);
    let mut h = host_com(&[peca("#1", "P", vec![original.clone()], Vec::new())]);
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    let lido = armar_dwg::ler(&h).expect("armações");
    let registro = conjunto_dwg::ler_registro(&h).expect("registro");
    // (1) id reusado por peça distante: é peça nova.
    let distante = [peca(
        "#1",
        "Outra",
        vec![caixa([50.0, 50.0, 0.0], [0.3, 0.3, 3.0], 0.0)],
        Vec::new(),
    )];
    assert!(armacao_do_solido(&lido, &registro, &distante, 0, 0).is_none());
    // (2) id igual, peça alargada 10 cm: Mudou.
    let alargada = [peca(
        "#1",
        "P",
        vec![caixa([0.0, 0.0, 0.0], [0.4, 0.3, 3.0], 0.0)],
        Vec::new(),
    )];
    let (dados, ligacao) =
        armacao_do_solido(&lido, &registro, &alargada, 0, 0).expect("armação de origem igual");
    assert_eq!(dados.origem.texto(), "#1.0");
    assert_eq!(ligacao, Ligacao::Mudou);
    // (3) id igual, com uma janela a mais: a mesma peça, com aviso dos vãos.
    let com_janela = [peca(
        "#1",
        "P",
        vec![original],
        vec![caixa([0.1, 0.1, 1.0], [0.1, 0.1, 0.5], 0.0)],
    )];
    let (_, ligacao) = armacao_do_solido(&lido, &registro, &com_janela, 0, 0).expect("armação");
    assert_eq!(ligacao, Ligacao::Mesma { vaos: true });
}

#[test]
fn barra_sem_peça_no_concreto_da_erro_d_e_apaga_pela_barra() {
    let _t = trava();
    let mut h = host_com(&[peca(
        "#1",
        "P",
        vec![caixa([0.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.0)],
        Vec::new(),
    )]);
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    let barra = h
        .doc
        .entities()
        .map(|e| e.common().handle)
        .find(|hd| {
            h.doc
                .get_entity(*hd)
                .and_then(conjunto_dwg::id_do_carimbo)
                .is_some()
        })
        .expect("barra");
    // O IFC foi reimportado sem a peça #1: a barra não acha o sólido.
    gravar_concreto_dwg(
        &mut h,
        &[peca(
            "#9",
            "Outra",
            vec![caixa([9.0, 9.0, 0.0], [0.3, 0.3, 3.0], 0.0)],
            Vec::new(),
        )],
    )
    .expect("concreto");
    assert!(clicar(&mut h, barra).is_none());
    assert!(
        h.erros
            .last()
            .is_some_and(|m| m
                .starts_with("TRS_ARMAR: a peça desta armação não está no concreto do desenho")),
        "{:?}",
        h.erros
    );
    // Apagar pela barra funciona.
    h.set_selection(&[barra]).expect("seleção");
    assert!(crate::comandos::despachar(
        &mut h,
        crate::armar::COMANDO_APAGAR
    ));
    assert!(
        h.infos
            .last()
            .is_some_and(|m| m.contains("armação(ões) apagada(s)")),
        "{:?}",
        h.infos
    );
    assert!(linhas_ifc(&h).is_empty());
}

#[test]
fn peca_de_tres_solidos_gera_duas_linhas_e_apagar_um_nao_mexe_no_outro() {
    let _t = trava();
    let s0 = caixa([0.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.0);
    let s1 = caixa([2.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.0);
    let s2 = caixa([4.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.0);
    let mut h = host_com(&[peca("#1", "Três", vec![s0, s1, s2], Vec::new())]);
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    armar_aresta(&mut h, "#1", Parte::Solido(2), &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let origens: Vec<String> = linhas_ifc(&h)
        .iter()
        .map(|l| l.origem.texto().to_owned())
        .collect();
    assert_eq!(origens.len(), 2, "{origens:?}");
    assert!(
        h.infos.iter().any(|m| m.contains("«Três» (sólido 1 de 3)")),
        "{:?}",
        h.infos
    );
    assert!(
        h.infos.iter().any(|m| m.contains("«Três» (sólido 3 de 3)")),
        "{:?}",
        h.infos
    );
    assert!(origens.contains(&"#1.0".to_owned()) && origens.contains(&"#1.2".to_owned()));
    // Apagar o sólido 0 pela aresta: o sólido 2 fica.
    h.set_selection(&[aresta(&h, "#1", Parte::Solido(0))])
        .expect("seleção");
    assert!(crate::comandos::despachar(
        &mut h,
        crate::armar::COMANDO_APAGAR
    ));
    let restam: Vec<String> = linhas_ifc(&h)
        .iter()
        .map(|l| l.origem.texto().to_owned())
        .collect();
    assert_eq!(restam, vec!["#1.2".to_owned()]);
    assert!(!pontos_do_registro(&h).is_empty());
}

#[test]
fn aresta_desatualizada_e_ignorada_com_contagem_e_erro_quando_sozinha() {
    let _t = trava();
    let mut h = host_com(&[
        peca(
            "#1",
            "A",
            vec![caixa([0.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.0)],
            Vec::new(),
        ),
        peca(
            "#2",
            "B",
            vec![caixa([5.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.0)],
            Vec::new(),
        ),
    ]);
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    armar_aresta(&mut h, "#2", Parte::Solido(0), &[]);
    let falsa = aresta_falsa(&mut h, "#1");
    let boa = aresta(&h, "#2", Parte::Solido(0));
    h.set_selection(&[falsa, boa]).expect("seleção");
    assert!(crate::comandos::despachar(
        &mut h,
        crate::armar::COMANDO_APAGAR
    ));
    assert!(
        h.infos
            .last()
            .is_some_and(|m| m.contains("1 aresta(s) do concreto 3D desatualizada(s) ignorada(s)")),
        "{:?}",
        h.infos
    );
    // A armação de #1 continua; a de #2 saiu.
    let origens: Vec<String> = linhas_ifc(&h)
        .iter()
        .map(|l| l.origem.texto().to_owned())
        .collect();
    assert_eq!(origens, vec!["#1.0".to_owned()]);
    // Só a desatualizada: erro com o texto de conferência, nada muda.
    h.set_selection(&[falsa]).expect("seleção");
    assert!(crate::comandos::despachar(
        &mut h,
        crate::armar::COMANDO_APAGAR
    ));
    assert!(
        h.erros.last().is_some_and(|m| m.starts_with("TRS_ARMARAPAGAR: o desenho 3D do concreto não confere")),
        "{:?}",
        h.erros
    );
    assert_eq!(linhas_ifc(&h).len(), 1);
}

#[test]
fn recusas_saem_com_um_prefixo_e_nada_muda() {
    let _t = trava();
    // Pilar de 30 cm de altura: menos de 50 cm livres, a conta recusa na confirmação, com um só prefixo.
    let curto = peca(
        "#1",
        "Curto",
        vec![caixa([0.0, 0.0, 0.0], [0.3, 0.3, 0.3], 0.0)],
        Vec::new(),
    );
    let mut h = host_com(&[curto]);
    let mut janela = clicar_aresta(&mut h, "#1", Parte::Solido(0)).expect("janela");
    confirmar(&mut h, &mut janela, &[("receita", opcao(0))]);
    if let Some(mut nova) = h.janela_aberta.take() {
        confirmar(&mut h, &mut nova, &[]);
    }
    let erro = h.erros.last().cloned().unwrap_or_default();
    assert!(erro.starts_with("TRS_ARMAR: "), "{erro}");
    assert!(!erro.starts_with("TRS_ARMAR: TRS_ARMAR"), "{erro}");
    assert!(linhas_ifc(&h).is_empty());
    assert!(pontos_do_registro(&h).is_empty());
}

#[test]
fn solido_que_nao_e_prisma_recusa_com_um_prefixo() {
    let _t = trava();
    // Um tetraedro: nenhuma face de quadrilátero de prisma reto.
    let tetra: SolidoConcreto = vec![
        vec![vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]],
        vec![vec![[0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]]],
        vec![vec![[0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]],
        vec![vec![[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]]],
    ];
    let mut h = FakeHost::default();
    gravar_concreto_dwg(&mut h, &[peca("#1", "Tetra", vec![tetra], Vec::new())]).expect("concreto");
    concreto_3d::despachar(&mut h);
    // A aresta do tetraedro confere com o sólido, mas o sólido não é prisma: a janela não abre.
    let handle = aresta(&h, "#1", Parte::Solido(0));
    assert!(clicar(&mut h, handle).is_none());
    let erro = h.erros.last().cloned().unwrap_or_default();
    assert!(
        erro.starts_with("TRS_ARMAR: o sólido 1 da peça «Tetra» não é prisma reto"),
        "{erro}"
    );
    assert!(linhas_ifc(&h).is_empty());
}

#[test]
fn nome_do_revit_com_caracteres_especiais_grava_e_relê_igual() {
    let _t = trava();
    let nome = "Pilar: A|B;C=D Ação 1 ação 2 com mais de sessenta caracteres no nome 123456789";
    let p = peca(
        "#1",
        nome,
        vec![caixa([0.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.0)],
        Vec::new(),
    );
    let mut h = host_com(std::slice::from_ref(&p));
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    // O concreto já guarda o nome com `|` trocado por `/` (`limpar_campo`, 6D1): o esperado é o que o concreto devolve.
    let lido = ler_concreto_dwg(&h).expect("concreto");
    let nome_lido = lido[0].nome.clone();
    assert!(nome_lido.contains("A/B;C=D"), "{nome_lido}");
    let esperado = nome_do_revit(&nome_lido);
    assert_eq!(esperado.chars().count(), 60);
    let linhas = linhas_ifc(&h);
    assert_eq!(campo_de(&linhas[0], CHAVE_NOME), Some(esperado.clone()));
    // Relê: a exportação dá o nome do Revit.
    let nomes = crate::conjuntos_ifc::nomes_de_peca(&h).expect("nomes");
    assert_eq!(nomes.get(&1).map(String::as_str), Some(esperado.as_str()));
    // Reabrir pela aresta: rearma sem erro.
    let janela = clicar_aresta(&mut h, "#1", Parte::Solido(0));
    assert!(janela.is_some());
    assert!(h.erros.is_empty());
}

#[test]
fn nome_revit_nao_guarda_controle_e_aparado() {
    assert_eq!(nome_do_revit("  A\nB  "), "AB");
    assert_eq!(nome_do_revit(""), "");
}

#[test]
fn chaves_internas_saem_dos_padroes_e_da_janela() {
    let campos = vec![
        ("cobrimento".to_owned(), CampoJanela::Texto("3".into())),
        ("_forma".to_owned(), CampoJanela::Texto("x".into())),
        ("_nome".to_owned(), CampoJanela::Texto("n".into())),
    ];
    let limpos = sem_chaves_do_revit(&campos);
    assert_eq!(limpos.len(), 1);
    assert_eq!(limpos[0].0, "cobrimento");
}

#[test]
fn clique_em_objeto_comum_com_concreto_mostra_a_dica() {
    let _t = trava();
    let mut h = host_com(&[peca(
        "#1",
        "P",
        vec![caixa([0.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.0)],
        Vec::new(),
    )]);
    let linha = h.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(40.0, 40.0, 0.0),
        Vector3::new(41.0, 40.0, 0.0),
    )));
    assert!(clicar(&mut h, linha).is_none());
    assert!(
        h.erros
            .last()
            .is_some_and(|m| m
                .ends_with("; para peça do Revit, rode TRS_CONCRETO3D e clique numa aresta dela")),
        "{:?}",
        h.erros
    );
}

#[test]
fn passos_internos_sao_interno_sem_pedido_e_indice_fora_da_lista_erro() {
    let _t = trava();
    let mut h = FakeHost::default();
    executar(&mut h);
    assert!(
        h.erros.last().is_some_and(|m| m.contains("é interno")),
        "{:?}",
        h.erros
    );
    let mut h2 = host_com(&[peca(
        "#1",
        "P",
        vec![caixa([10.0, 20.0, 0.0], [10.0, 0.3, 3.0], 0.0)],
        Vec::new(),
    )]);
    let mut janela = clicar_aresta(&mut h2, "#1", Parte::Solido(0)).expect("janela");
    let passo = responder(janela.as_mut(), &[("receita", opcao(9))]);
    assert_eq!(passo, COMANDO_EXECUTAR);
    assert!(crate::comandos::despachar(&mut h2, &passo));
    assert!(
        h2.erros
            .last()
            .is_some_and(|m| m == "TRS_ARMAR: índice de receita fora da lista"),
        "{:?}",
        h2.erros
    );
    assert!(linhas_ifc(&h2).is_empty());
}

#[test]
fn vencido_recusa_o_pedido() {
    let _t = trava();
    let velho = Instant::now()
        .checked_sub(Duration::from_secs(60))
        .expect("instante");
    let resposta = Resposta {
        origem: "#1.0".into(),
        tipo: Ok(TipoArmacao::Laje),
        campos: Vec::new(),
        vista: Vista {
            forma: armar_ifc::assinatura(
                &peca("#1", "P", vec![caixa([0.0; 3], [1.0; 3], 0.0)], Vec::new()),
                0,
            )
            .expect("assinatura"),
            armacao: None,
        },
    };
    assert!(resposta_vigente(Some((velho, resposta)), Instant::now()).is_err());
}

#[test]
fn barra_de_armacao_do_revit_abre_a_janela_de_rearmar() {
    let _t = trava();
    let mut h = host_com(&[peca(
        "#1",
        "P",
        vec![caixa([0.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.0)],
        Vec::new(),
    )]);
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    let barra = h
        .doc
        .entities()
        .map(|e| e.common().handle)
        .find(|hd| {
            h.doc
                .get_entity(*hd)
                .and_then(conjunto_dwg::id_do_carimbo)
                .is_some()
        })
        .expect("barra");
    let janela = clicar(&mut h, barra);
    assert!(janela.is_some(), "{:?}", h.erros);
    assert_eq!(
        h.titulos.last().map(String::as_str),
        Some("TRSul: rearmar pilar «P»")
    );
}

/// Handles de todas as arestas do 3D de uma parte de uma peça.
fn arestas_da_parte(h: &FakeHost, peca_id: &str, parte: Parte) -> Vec<Handle> {
    h.doc
        .entities()
        .map(|e| e.common().handle)
        .filter(|hd| {
            concreto_3d::carimbo_do_concreto(h, *hd)
                .is_some_and(|c| c.peca == peca_id && c.parte == parte)
        })
        .collect()
}

#[test]
fn pre_selecao_de_todas_as_arestas_de_um_solido_abre_a_janela() {
    let _t = trava();
    let mut h = host_com(&[peca(
        "#1",
        "P",
        vec![caixa([0.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.0)],
        Vec::new(),
    )]);
    let todas = arestas_da_parte(&h, "#1", Parte::Solido(0));
    assert_eq!(todas.len(), 12);
    h.set_selection(&todas).expect("seleção");
    assert!(crate::comandos::despachar(&mut h, crate::armar::COMANDO));
    assert_eq!(
        h.titulos.last().map(String::as_str),
        Some("TRSul: armar pilar «P»"),
        "{:?}",
        h.erros
    );
    assert!(h.selection().is_empty(), "a pré-seleção sai");
}

#[test]
fn arestas_de_dois_solidos_do_revit_sao_recusadas_com_uma_por_vez() {
    let _t = trava();
    let mut h = host_com(&[
        peca(
            "#1",
            "A",
            vec![caixa([0.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.0)],
            Vec::new(),
        ),
        peca(
            "#2",
            "B",
            vec![caixa([5.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.0)],
            Vec::new(),
        ),
    ]);
    let mut selecao = arestas_da_parte(&h, "#1", Parte::Solido(0));
    selecao.extend(arestas_da_parte(&h, "#2", Parte::Solido(0)));
    h.set_selection(&selecao).expect("seleção");
    assert!(crate::comandos::despachar(&mut h, crate::armar::COMANDO));
    assert!(h.janela_aberta.is_none());
    assert_eq!(
        h.erros.last().map(String::as_str),
        Some("TRS_ARMAR: peça do Revit é armada uma por vez; selecione ou clique uma só")
    );
}

#[test]
fn solido_da_armacao_acha_a_peca_alargada_pela_origem() {
    let _t = trava();
    let original = caixa([0.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.0);
    let mut h = host_com(&[peca("#1", "P", vec![original], Vec::new())]);
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    let lido = armar_dwg::ler(&h).expect("armações");
    let registro = conjunto_dwg::ler_registro(&h).expect("registro");
    let dados = lido
        .legiveis
        .iter()
        .find(|p| p.contem(registro.conjuntos[0].id))
        .cloned()
        .expect("armação");
    // A peça ficou 10 cm mais larga: a assinatura não casa, mas a origem existe e a caixa cruza.
    let alargada = [peca(
        "#1",
        "P",
        vec![caixa([0.0, 0.0, 0.0], [0.4, 0.3, 3.0], 0.0)],
        Vec::new(),
    )];
    assert_eq!(solido_da_armacao(&dados, &alargada), Ok((0, 0)));
    // Sem peça com essa origem nem caixa que cruze: erro (d).
    let longe = [peca(
        "#7",
        "Q",
        vec![caixa([50.0, 50.0, 0.0], [0.3, 0.3, 3.0], 0.0)],
        Vec::new(),
    )];
    assert!(solido_da_armacao(&dados, &longe).is_err());
}

#[test]
fn aresta_de_vao_em_peca_de_dois_solidos_e_ignorada_no_apagar() {
    let _t = trava();
    // Vão que atravessa a peça no eixo Y (o sólido 0 vai de y=0 a y=1).
    let vao = caixa([0.5, -0.5, 1.0], [0.5, 2.0, 1.0], 0.0);
    let mut h = host_com(&[peca(
        "#1",
        "Dois",
        vec![
            caixa([0.0, 0.0, 0.0], [2.0, 1.0, 3.0], 0.0),
            caixa([5.0, 0.0, 0.0], [1.0, 1.0, 3.0], 0.0),
        ],
        vec![vao],
    )]);
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    assert!(
        h.infos.iter().any(|m| m.contains("(sólido 1 de 2)")),
        "{:?}",
        h.infos
    );
    let vao_handles = arestas_da_parte(&h, "#1", Parte::Abertura(0));
    assert!(!vao_handles.is_empty());
    h.set_selection(&vao_handles[..1]).expect("seleção");
    assert!(crate::comandos::despachar(
        &mut h,
        crate::armar::COMANDO_APAGAR
    ));
    // A aresta de vão não apaga nada, e não conta como desatualizada.
    assert_eq!(linhas_ifc(&h).len(), 1);
    assert!(
        h.infos.last().is_none_or(|m| !m.contains("desatualizada")),
        "{:?}",
        h.infos
    );
}

#[test]
fn padroes_da_janela_nao_levam_chaves_internas() {
    let _t = trava();
    let p = peca(
        "#1",
        "Parede",
        vec![caixa([10.0, 20.0, 0.0], [10.0, 0.3, 3.0], 0.0)],
        Vec::new(),
    );
    let mut h = host_com(std::slice::from_ref(&p));
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    let pecas = ler_concreto_dwg(&h).expect("concreto");
    let janela = preparar(&h, &pecas, 0, 0, None).expect("janela");
    assert!(
        janela.padroes.iter().all(|(c, _)| !c.starts_with('_')),
        "{:?}",
        janela.padroes
    );
    assert!(janela.padroes.iter().any(|(c, _)| c == "cobrimento"));
}

/// Textos (InfoText) da janela, como o usuário os vê.
fn textos_da_janela(janela: &dyn InteractiveCommand) -> Vec<String> {
    let Some(def) = janela.modal_dialog() else {
        return Vec::new();
    };
    def.rows
        .iter()
        .flat_map(|l| l.controls.iter())
        .filter_map(|c| match c {
            DialogControl::InfoText { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn sobreposicao_mede_o_volume_em_comum() {
    let a = [0.0, 0.0, 0.0, 4.0, 0.2, 3.0];
    let perto = |x: f64, y: f64| (x - y).abs() < 1e-9;
    let (menor, uniao) = sobreposicao(a, a);
    assert!(perto(menor, 1.0) && perto(uniao, 1.0));
    // engrossou de 20 para 30 cm: a menor cabe inteira na maior
    let (menor, uniao) = sobreposicao(a, [0.0, 0.0, 0.0, 4.0, 0.3, 3.0]);
    assert!(
        perto(menor, 1.0) && perto(uniao, 2.0 / 3.0),
        "{menor} {uniao}"
    );
    // topo com topo, e afastadas em um eixo só: nada em comum
    for outra in [
        [4.0, 0.0, 0.0, 8.0, 0.2, 3.0],
        [0.0, 5.0, 0.0, 4.0, 5.2, 3.0],
        [0.0, 0.0, 3.5, 4.0, 0.2, 6.0],
    ] {
        assert_eq!(sobreposicao(a, outra), (0.0, 0.0));
    }
    // caixa sem volume não é peça
    assert_eq!(sobreposicao(a, [0.0, 0.0, 0.0, 4.0, 0.2, 0.0]), (0.0, 0.0));
}

#[test]
fn solido_da_armacao_longe_da_origem_erro_mesmo_com_origem_existente() {
    let _t = trava();
    let mut h = host_com(&[peca(
        "#1",
        "P",
        vec![caixa([0.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.0)],
        Vec::new(),
    )]);
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    let lido = armar_dwg::ler(&h).expect("armações");
    let registro = conjunto_dwg::ler_registro(&h).expect("registro");
    let dados = lido
        .legiveis
        .iter()
        .find(|p| p.contem(registro.conjuntos[0].id))
        .cloned()
        .expect("armação");
    // A origem #1 continua no concreto, mas o sólido mudou de lugar: nem a assinatura nem a caixa casam.
    let longe = [peca(
        "#1",
        "P",
        vec![caixa([50.0, 50.0, 0.0], [0.3, 0.3, 3.0], 0.0)],
        Vec::new(),
    )];
    assert!(solido_da_armacao(&dados, &longe).is_err());
}

#[test]
fn aviso_dos_vaos_so_aparece_quando_os_vaos_mudaram() {
    let _t = trava();
    // Parede fina (0,2 m de espessura): o vão só conta se atravessar a espessura.
    let parede = || caixa([0.0, 0.0, 0.0], [3.0, 0.2, 3.0], 0.0);
    let mut h = host_com(&[peca("#1", "P", vec![parede()], Vec::new())]);
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    let janela = clicar_aresta(&mut h, "#1", Parte::Solido(0)).expect("janela de rearmar");
    assert!(
        !textos_da_janela(janela.as_ref())
            .iter()
            .any(|t| t.contains("vãos da peça mudaram")),
        "sem mudança de vãos não há aviso"
    );
    // A peça ganha um vão que atravessa a espessura (eixo Y).
    let com_vao = [peca(
        "#1",
        "P",
        vec![parede()],
        vec![caixa([1.0, -0.5, 1.0], [0.5, 1.2, 0.5], 0.0)],
    )];
    gravar_concreto_dwg(&mut h, &com_vao).expect("concreto de teste");
    let Some(janela) = clicar_aresta(&mut h, "#1", Parte::Solido(0)) else {
        panic!("sem janela: erros={:?} infos={:?}", h.erros, h.infos);
    };
    assert!(
        textos_da_janela(janela.as_ref())
            .iter()
            .any(|t| t.contains("vãos da peça mudaram")),
        "com vão novo, o aviso aparece"
    );
}

#[test]
fn concreto_que_perdeu_o_solido_depois_da_janela_da_erro() {
    let _t = trava();
    let mut h = host_com(&[peca(
        "#1",
        "Dois",
        vec![
            caixa([0.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.0),
            caixa([2.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.0),
        ],
        Vec::new(),
    )]);
    let mut janela = clicar_aresta(&mut h, "#1", Parte::Solido(1)).expect("janela do sólido 2");
    // O concreto muda antes da confirmação: sobra só o sólido 1.
    gravar_concreto_dwg(
        &mut h,
        &[peca(
            "#1",
            "Dois",
            vec![caixa([0.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.0)],
            Vec::new(),
        )],
    )
    .expect("concreto de teste");
    confirmar(&mut h, &mut janela, &[]);
    assert!(
        h.erros
            .iter()
            .any(|e| e.contains("não está mais no concreto")),
        "{:?}",
        h.erros
    );
}

#[test]
fn padroes_da_ultima_armacao_do_tipo_nao_levam_chaves() {
    let _t = trava();
    let p1 = peca(
        "#1",
        "P1",
        vec![caixa([0.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.0)],
        Vec::new(),
    );
    let p2 = peca(
        "#2",
        "P2",
        vec![caixa([5.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.0)],
        Vec::new(),
    );
    let mut h = host_com(&[p1, p2]);
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    let pecas = ler_concreto_dwg(&h).expect("concreto");
    // A peça #2 não tem armação: os padrões vêm da última armação do mesmo tipo (#1).
    let janela = preparar(&h, &pecas, 1, 0, None).expect("janela");
    assert!(!janela.padroes.is_empty());
    assert!(
        janela.padroes.iter().all(|(c, _)| !c.starts_with('_')),
        "{:?}",
        janela.padroes
    );
}

#[test]
fn nomes_de_peca_exporta_o_nome_do_revit_e_nao_a_origem() {
    let _t = trava();
    let mut h = host_com(&[peca(
        "#1",
        "Pilar do Revit: P1",
        vec![caixa([0.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.0)],
        Vec::new(),
    )]);
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    let nomes = crate::conjuntos_ifc::nomes_de_peca(&h).expect("nomes");
    let valores: Vec<&String> = nomes.values().collect();
    assert!(
        valores.iter().any(|n| n.as_str() == "Pilar do Revit: P1"),
        "{valores:?}"
    );
    assert!(valores.iter().all(|n| !n.starts_with("I:")), "{valores:?}");
}

// ---------------------------------------------------------------------------------------------------------------------
// Parte 2 da 6D2b, rodada 2: testes que faltavam (desfazer, rearmar pela barra, apagar em massa, recusas, BIM junto,
// assinatura, oráculo do fluxo).
// ---------------------------------------------------------------------------------------------------------------------

/// Pilar BIM retangular de teste, com a base em `x`.
fn pilar_bim(id: &str, x: f64) -> ElementoBim {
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

/// Textos das linhas do XRecord de armações que contêm `marca` (`|I:` para o Revit, `|B:` para o BIM), na ordem.
fn linhas_brutas(h: &FakeHost, marca: &str) -> Vec<String> {
    h.xrecords
        .get(NOME_PECAS)
        .map(|entradas| {
            entradas
                .iter()
                .filter_map(|e| match &e.value {
                    ocs_plugin_api::host::XRecordValue::String(t) if t.contains(marca) => {
                        Some(t.clone())
                    }
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Quantas vezes a sequência do host tem `texto` (um passo de desenho ou de desfazer).
fn conta_passos(h: &FakeHost, texto: &str) -> usize {
    h.sequencia.iter().filter(|s| s.as_str() == texto).count()
}

/// Grava a linha `I:` de um sólido como o `TRS_ARMAR` gravaria, sem clique: para montar um estado do desenho que a
/// janela não deixa montar (duas linhas com a mesma forma, ou linha sem `_forma`).
fn gravar_linha_manual(h: &mut FakeHost, peca: &PecaConcreto, k: usize, com_forma: bool) {
    let s = armar_ifc::solido_ifc(peca, k).expect("sólido");
    let tipo = armar_ifc::proposta(&s);
    let mut campos = armar_peca::padroes_da_tabela(&armar_ifc::campos_da_receita(&s, tipo));
    let conjuntos = armar_ifc::conta_ifc(&s, tipo, &campos).expect("contas");
    if com_forma {
        let sinal = armar_ifc::assinatura(peca, k).expect("assinatura");
        campos.push((
            CHAVE_FORMA.to_owned(),
            CampoJanela::Texto(sinal.para_texto()),
        ));
    }
    campos.push((
        CHAVE_NOME.to_owned(),
        CampoJanela::Texto(nome_do_revit(&s.nome)),
    ));
    let origem = OrigemPeca::Ifc(s.origem_texto());
    armar::gravar_sobre(
        h,
        armar::Anterior::Linha(None),
        &origem,
        tipo,
        &campos,
        &conjuntos,
    )
    .expect("gravação manual");
}

/// Pontos de todas as barras do registro, a cada 5 cm ao longo de cada eixo (o registro guarda só os vértices).
fn pontos_a_cada_5_cm(h: &FakeHost) -> Vec<V3> {
    let passo = conjunto_dwg::PASSO_GRAUS.to_radians();
    let registro = conjunto_dwg::ler_registro(h).expect("registro");
    let mut pontos = Vec::new();
    for conjunto in &registro.conjuntos {
        for eixo in conjunto.eixos_m(passo).unwrap_or_default() {
            if eixo.len() == 1 {
                pontos.extend(eixo.iter().copied());
            }
            for par in eixo.windows(2) {
                let (a, b) = (par[0], par[1]);
                let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let comprimento = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                let passos = (comprimento / 0.05).ceil().max(1.0) as usize;
                for j in 0..=passos {
                    let t = j as f64 / passos as f64;
                    pontos.push([a[0] + d[0] * t, a[1] + d[1] * t, a[2] + d[2] * t]);
                }
            }
        }
    }
    pontos
}

/// Gerador congruencial de 64 bits do oráculo: a mesma sequência a cada rodada.
struct Sorteio(u64);

impl Sorteio {
    fn prox(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    fn entre(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.prox()
    }
}

/// Uma peça sorteada do oráculo: o sólido de entrada (canto, medidas, giro) e os vãos (mesmo formato).
struct Amostra {
    peca: PecaConcreto,
    o: V3,
    m: V3,
    giro: f64,
    vaos: Vec<(V3, V3, f64)>,
}

/// Amostra `i` do oráculo: pilar, viga, parede, laje e placa com vão, em ciclo; metade em UTM; girada ao acaso.
fn amostra(sorteio: &mut Sorteio, i: usize) -> Amostra {
    let m = match i % 5 {
        0 => [
            sorteio.entre(0.3, 0.5),
            sorteio.entre(0.3, 0.5),
            sorteio.entre(2.5, 3.5),
        ],
        1 => [
            sorteio.entre(0.2, 0.3),
            sorteio.entre(0.4, 0.6),
            sorteio.entre(3.0, 6.0),
        ],
        2 => [
            sorteio.entre(4.0, 6.0),
            sorteio.entre(0.2, 0.25),
            sorteio.entre(2.5, 3.0),
        ],
        3 => [
            sorteio.entre(4.0, 6.0),
            sorteio.entre(3.0, 4.0),
            sorteio.entre(0.2, 0.3),
        ],
        _ => [5.0, 4.0, sorteio.entre(0.25, 0.3)],
    };
    let o = if i.is_multiple_of(2) {
        [
            650_000.0 + sorteio.entre(0.0, 50.0),
            7_000_000.0 + sorteio.entre(0.0, 50.0),
            100.0,
        ]
    } else {
        [sorteio.entre(-20.0, 20.0), sorteio.entre(-20.0, 20.0), 0.0]
    };
    let giro = sorteio.entre(0.0, std::f64::consts::TAU);
    let mut vaos = Vec::new();
    if i % 5 == 4 {
        // Vão de 1 × 1 m no meio da placa, atravessando a espessura (canto no giro da peça).
        let (s, c) = giro.sin_cos();
        let (lx, ly) = (m[0] * 0.5 - 0.5, m[1] * 0.5 - 0.5);
        let canto = [o[0] + c * lx - s * ly, o[1] + s * lx + c * ly, o[2] - 0.1];
        vaos.push((canto, [1.0, 1.0, m[2] + 0.2], giro));
    }
    let aberturas = vaos
        .iter()
        .map(|(vo, vm, vg)| caixa(*vo, *vm, *vg))
        .collect();
    let peca = peca(
        &format!("#{}", 500 + i),
        &format!("Amostra {i}"),
        vec![caixa(o, m, giro)],
        aberturas,
    );
    Amostra {
        peca,
        o,
        m,
        giro,
        vaos,
    }
}

/// r1: cada gravação do Revit (armar, rearmar, apagar) é um grupo de desfazer, com uma abertura e um fechamento.
#[test]
fn r1_cada_gravacao_do_revit_e_um_grupo_de_desfazer() {
    let _t = trava();
    let p = peca(
        "#1",
        "P",
        vec![caixa([0.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.4)],
        Vec::new(),
    );
    let mut h = host_com(std::slice::from_ref(&p));
    let handle = aresta(&h, "#1", Parte::Solido(0));
    h.sequencia.clear();
    armar(&mut h, handle, &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(
        conta_passos(&h, "begin:TRSul: armar peça"),
        1,
        "{:?}",
        h.sequencia
    );
    assert_eq!(conta_passos(&h, "end"), 1, "{:?}", h.sequencia);
    h.sequencia.clear();
    armar(&mut h, handle, &[("cobrimento", txt("4"))]);
    assert_eq!(
        conta_passos(&h, "begin:TRSul: armar peça"),
        1,
        "{:?}",
        h.sequencia
    );
    assert_eq!(conta_passos(&h, "end"), 1, "{:?}", h.sequencia);
    h.sequencia.clear();
    h.set_selection(&[handle]).expect("seleção");
    assert!(crate::comandos::despachar(
        &mut h,
        crate::armar::COMANDO_APAGAR
    ));
    assert_eq!(
        conta_passos(&h, "begin:TRSul: apagar armação"),
        1,
        "{:?}",
        h.sequencia
    );
    assert_eq!(conta_passos(&h, "end"), 1, "{:?}", h.sequencia);
    assert!(linhas_ifc(&h).is_empty());
}

/// r3: rearmar pela barra (não pela aresta) troca um campo: mesmo id de linha, barras trocadas, dentro da margem nova.
#[test]
fn r3_rearmar_pela_barra_troca_campo_e_mantem_a_linha() {
    let _t = trava();
    let p = peca(
        "#1",
        "Pilar B",
        vec![caixa([0.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.0)],
        Vec::new(),
    );
    let mut h = host_com(std::slice::from_ref(&p));
    let handle = aresta(&h, "#1", Parte::Solido(0));
    armar(&mut h, handle, &[("cobrimento", txt("3"))]);
    let antes = linhas_ifc(&h);
    let pontos_antes = pontos_do_registro(&h);
    let barra = h
        .doc
        .entities()
        .map(|e| e.common().handle)
        .find(|hd| {
            h.doc
                .get_entity(*hd)
                .and_then(conjunto_dwg::id_do_carimbo)
                .is_some()
        })
        .expect("barra");
    let mut janela = clicar(&mut h, barra).expect("janela de rearmar pela barra");
    assert_eq!(
        h.titulos.last().map(String::as_str),
        Some("TRSul: rearmar pilar «Pilar B»")
    );
    confirmar(&mut h, &mut janela, &[("cobrimento", txt("5"))]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let depois = linhas_ifc(&h);
    assert_eq!(depois.len(), 1, "uma linha só");
    assert_eq!(depois[0].id, antes[0].id, "mesmo id de linha");
    assert_eq!(campo_de(&depois[0], "cobrimento").as_deref(), Some("5"));
    assert_ne!(pontos_do_registro(&h), pontos_antes, "barras trocadas");
    let margem = 0.05 - 0.0002;
    for q in pontos_do_registro(&h) {
        assert!(
            dentro_da_caixa(q, [0.0; 3], [0.3, 0.3, 3.0], 0.0, margem),
            "{q:?}"
        );
    }
}

/// r8: apagar com a seleção de 5 040 arestas de 40 peças (3 armadas) sai em menos de 2 s e só tira as 3 armações.
#[test]
fn r8_apagar_com_5000_arestas_de_40_pecas_em_menos_de_2_s() {
    let _t = trava();
    let n = 42usize;
    let pol: Vec<[f64; 2]> = (0..n)
        .map(|j| {
            let a = std::f64::consts::TAU * j as f64 / n as f64;
            [0.5 * a.cos(), 0.5 * a.sin()]
        })
        .collect();
    let pecas: Vec<PecaConcreto> = (0..40)
        .map(|i| {
            peca(
                &format!("#{}", 1000 + i),
                &format!("Coluna {i}"),
                vec![prisma([3.0 * i as f64, 0.0, 0.0], &pol, &[], 3.0, 0.0)],
                Vec::new(),
            )
        })
        .collect();
    let mut h = host_com(&pecas);
    for i in 0..3 {
        armar_aresta(&mut h, &format!("#{}", 1000 + i), Parte::Solido(0), &[]);
    }
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(linhas_ifc(&h).len(), 3);
    let arestas: Vec<Handle> = h
        .doc
        .entities()
        .map(|e| e.common().handle)
        .filter(|hd| concreto_3d::carimbo_do_concreto(&h, *hd).is_some())
        .collect();
    assert!(arestas.len() >= 5000, "{} arestas", arestas.len());
    h.set_selection(&arestas).expect("seleção");
    let inicio = Instant::now();
    assert!(crate::comandos::despachar(
        &mut h,
        crate::armar::COMANDO_APAGAR
    ));
    let tempo = inicio.elapsed();
    eprintln!(
        "r8: apagar {} arestas de {} peças (3 armadas): {:?}",
        arestas.len(),
        pecas.len(),
        tempo
    );
    assert!(tempo < Duration::from_secs(2), "{tempo:?}");
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(linhas_ifc(&h).is_empty());
    let ainda = h
        .doc
        .entities()
        .map(|e| e.common().handle)
        .filter(|hd| concreto_3d::carimbo_do_concreto(&h, *hd).is_some())
        .count();
    assert_eq!(ainda, arestas.len(), "as arestas ficam");
}

/// r10: peça curta é recusada antes da biblioteca; bitola que não cabe, com a mensagem da biblioteca; camada travada
/// na troca de barras deixa tudo como estava.
#[test]
fn r10_peca_curta_bitola_que_nao_cabe_e_camada_travada() {
    let _t = trava();
    let curta = peca(
        "#1",
        "Curta",
        vec![caixa([0.0, 0.0, 0.0], [0.3, 0.3, 0.3], 0.0)],
        Vec::new(),
    );
    let s = armar_ifc::solido_ifc(&curta, 0).expect("sólido");
    let campos =
        armar_peca::padroes_da_tabela(&armar_ifc::campos_da_receita(&s, TipoArmacao::Pilar));
    let erro = armar_ifc::conta_ifc(&s, TipoArmacao::Pilar, &campos).expect_err("peça curta");
    assert!(erro.contains("peça curta demais"), "{erro}");

    let fina = peca(
        "#2",
        "Fina",
        vec![caixa([0.0, 0.0, 0.0], [0.10, 0.10, 3.0], 0.0)],
        Vec::new(),
    );
    let s2 = armar_ifc::solido_ifc(&fina, 0).expect("sólido");
    let mut campos2 =
        armar_peca::padroes_da_tabela(&armar_ifc::campos_da_receita(&s2, TipoArmacao::Pilar));
    define_campo(&mut campos2, "cobrimento", txt("4"));
    let erro2 = armar_ifc::conta_ifc(&s2, TipoArmacao::Pilar, &campos2).expect_err("não cabe");
    assert!(erro2.contains("não cabem na peça"), "{erro2}");

    let mut h = host_com(&[peca(
        "#3",
        "Travada",
        vec![caixa([0.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.0)],
        Vec::new(),
    )]);
    let handle = aresta(&h, "#3", Parte::Solido(0));
    armar(&mut h, handle, &[("cobrimento", txt("3"))]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let linhas_antes = linhas_brutas(&h, "|I:");
    let pontos_antes = pontos_do_registro(&h);
    h.falha_remocao = true;
    let mut janela = clicar(&mut h, handle).expect("janela de rearmar");
    let passo = responder(janela.as_mut(), &[("cobrimento", txt("5"))]);
    assert!(crate::comandos::despachar(&mut h, &passo));
    assert!(
        h.erros
            .last()
            .is_some_and(|m| m.contains("(camada travada?)")),
        "{:?}",
        h.erros
    );
    assert_eq!(linhas_brutas(&h, "|I:"), linhas_antes, "linha intacta");
    assert_eq!(pontos_do_registro(&h), pontos_antes, "barras intactas");
}

/// Troca o valor de um campo numa lista de padrões (`define` da janela, sem o módulo `armar`).
fn define_campo(campos: &mut [(String, CampoJanela)], id: &str, valor: DialogValue) {
    let texto = match valor {
        DialogValue::Text(t) => t,
        _ => String::new(),
    };
    if let Some((_, c)) = campos.iter_mut().find(|(chave, _)| chave == id) {
        *c = CampoJanela::Texto(texto);
    }
}

/// r11: BIM junto de arestas do concreto: a peça BIM arma, as arestas são ignoradas sem erro.
#[test]
fn r11_bim_junto_de_arestas_do_revit() {
    let _t = trava();
    let p = peca(
        "#1",
        "Pilar R",
        vec![caixa([0.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.4)],
        Vec::new(),
    );
    let mut h = host_com(std::slice::from_ref(&p));
    let bim = criar_elemento(&mut h, pilar_bim("PB", 10.0)).expect("pilar BIM");
    let aresta_revit = aresta(&h, "#1", Parte::Solido(0));
    h.set_selection(&[bim, aresta_revit]).expect("seleção");
    assert!(crate::comandos::despachar(&mut h, "TRS_ARMAR"));
    let mut janela = h.janela_aberta.take().expect("janela da peça BIM");
    confirmar(&mut h, &mut janela, &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert!(linhas_ifc(&h).is_empty(), "a aresta do Revit não arma");
    assert_eq!(linhas_brutas(&h, "|B:").len(), 1, "a peça BIM armou");
}

/// r11: BIM junto de barra `I:` de peça do Revit: a peça BIM arma e a linha do Revit fica igual.
#[test]
fn r11_bim_junto_de_barra_do_revit_nao_mexe_na_linha_do_revit() {
    let _t = trava();
    let p = peca(
        "#1",
        "Pilar R",
        vec![caixa([0.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.4)],
        Vec::new(),
    );
    let mut h = host_com(std::slice::from_ref(&p));
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    let linha_revit = linhas_brutas(&h, "|I:");
    assert_eq!(linha_revit.len(), 1);
    let barra = h
        .doc
        .entities()
        .map(|e| e.common().handle)
        .find(|hd| {
            h.doc
                .get_entity(*hd)
                .and_then(conjunto_dwg::id_do_carimbo)
                .is_some()
        })
        .expect("barra do Revit");
    let bim = criar_elemento(&mut h, pilar_bim("PB", 10.0)).expect("pilar BIM");
    h.set_selection(&[bim, barra]).expect("seleção");
    assert!(crate::comandos::despachar(&mut h, "TRS_ARMAR"));
    let mut janela = h.janela_aberta.take().expect("janela da peça BIM");
    confirmar(&mut h, &mut janela, &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(
        linhas_brutas(&h, "|I:"),
        linha_revit,
        "a linha do Revit fica igual"
    );
    assert_eq!(linhas_brutas(&h, "|B:").len(), 1, "a peça BIM armou");
}

/// r14: a linha BIM fica byte a byte igual ao armar, rearmar e apagar a peça do Revit.
#[test]
fn r14_linha_bim_fica_igual_ao_armar_rearmar_e_apagar_a_do_revit() {
    let _t = trava();
    let p = peca(
        "#1",
        "Pilar R",
        vec![caixa([0.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.4)],
        Vec::new(),
    );
    let mut h = host_com(std::slice::from_ref(&p));
    let bim = criar_elemento(&mut h, pilar_bim("PB", 10.0)).expect("pilar BIM");
    let mut janela_bim = clicar(&mut h, bim).expect("janela BIM");
    confirmar(&mut h, &mut janela_bim, &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let bim_antes = linhas_brutas(&h, "|B:");
    assert_eq!(bim_antes.len(), 1);
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    assert_eq!(linhas_brutas(&h, "|B:"), bim_antes, "depois de armar");
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[("cobrimento", txt("4"))]);
    assert_eq!(linhas_brutas(&h, "|B:"), bim_antes, "depois de rearmar");
    let handle = aresta(&h, "#1", Parte::Solido(0));
    h.set_selection(&[handle]).expect("seleção");
    assert!(crate::comandos::despachar(
        &mut h,
        crate::armar::COMANDO_APAGAR
    ));
    assert_eq!(linhas_brutas(&h, "|B:"), bim_antes, "depois de apagar");
    assert!(linhas_ifc(&h).is_empty());
}

/// M04: duas armações com a mesma forma, uma com a origem do sólido e `ultimo` menor: vence a da origem.
#[test]
fn m04_origem_igual_vence_a_mesma_forma_mesmo_com_ultimo_menor() {
    let _t = trava();
    let c = caixa([0.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.4);
    let p1 = peca("#1", "A", vec![c.clone()], Vec::new());
    let p9 = peca("#9", "B", vec![c], Vec::new());
    let mut h = host_com(&[p1.clone(), p9.clone()]);
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    gravar_linha_manual(&mut h, &p9, 0, true);
    let pecas = vec![p1, p9];
    let lido = armar_dwg::ler(&h).expect("armações");
    let registro = conjunto_dwg::ler_registro(&h).expect("registro");
    let (dados, ligacao) =
        armacao_do_solido(&lido, &registro, &pecas, 0, 0).expect("armação de #1");
    assert_eq!(dados.origem.texto(), "#1.0");
    assert_eq!(ligacao, Ligacao::Mesma { vaos: false });
}

/// M07: linha `I:` sem `_forma`: aresta vira `Mudou` (com o aviso), barra dá o erro (d).
#[test]
fn m07_linha_sem_forma_aresta_vira_mudou_e_barra_da_erro_d() {
    let _t = trava();
    let p1 = peca(
        "#1",
        "P",
        vec![caixa([0.0, 0.0, 0.0], [0.3, 0.3, 3.0], 0.4)],
        Vec::new(),
    );
    let mut h = host_com(std::slice::from_ref(&p1));
    gravar_linha_manual(&mut h, &p1, 0, false);
    let pecas = vec![p1];
    let lido = armar_dwg::ler(&h).expect("armações");
    let registro = conjunto_dwg::ler_registro(&h).expect("registro");
    let (dados, ligacao) =
        armacao_do_solido(&lido, &registro, &pecas, 0, 0).expect("armação achada");
    assert_eq!(ligacao, Ligacao::Mudou);
    assert_eq!(dados.origem.texto(), "#1.0");
    let erro = solido_da_armacao(&dados, &pecas).expect_err("barra sem forma");
    assert!(
        erro.starts_with("a peça desta armação não está no concreto do desenho"),
        "{erro}"
    );
    let handle = aresta(&h, "#1", Parte::Solido(0));
    assert!(clicar(&mut h, handle).is_some(), "{:?}", h.erros);
    assert!(
        h.infos
            .iter()
            .any(|m| m.contains("a peça mudou desde a armação")),
        "{:?}",
        h.infos
    );
}

/// Peça em L e a espelhada na mesma caixa, com os ids trocados pelo Revit: cada armação acha só a própria peça.
#[test]
fn peca_em_l_e_a_espelhada_nao_se_acham_trocadas_pelo_revit() {
    let _t = trava();
    let l: [[f64; 2]; 6] = [
        [0.0, 0.0],
        [0.6, 0.0],
        [0.6, 0.2],
        [0.2, 0.2],
        [0.2, 0.6],
        [0.0, 0.6],
    ];
    let espelho: Vec<[f64; 2]> = l.iter().map(|q| [0.6 - q[0], q[1]]).collect();
    let sl = prisma([0.0; 3], &l, &[], 3.0, 0.0);
    let se = prisma([0.0; 3], &espelho, &[], 3.0, 0.0);
    let a = peca("#1", "L", vec![sl.clone()], Vec::new());
    let b = peca("#2", "Espelho", vec![se.clone()], Vec::new());
    let mut h = host_com(&[a, b]);
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    armar_aresta(&mut h, "#2", Parte::Solido(0), &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    // O Revit reexporta: a L agora tem o id #2, a espelhada o #1.
    let trocadas = vec![
        peca("#2", "L", vec![sl], Vec::new()),
        peca("#1", "Espelho", vec![se], Vec::new()),
    ];
    gravar_concreto_dwg(&mut h, &trocadas).expect("concreto trocado");
    concreto_3d::despachar(&mut h);
    let lido = armar_dwg::ler(&h).expect("armações");
    let registro = conjunto_dwg::ler_registro(&h).expect("registro");
    let (da_l, lig_l) = armacao_do_solido(&lido, &registro, &trocadas, 0, 0).expect("armação da L");
    assert_eq!(da_l.origem.texto(), "#1.0");
    assert_eq!(
        lig_l,
        Ligacao::Renumerada {
            antiga: "#1.0".to_owned(),
            vaos: false
        }
    );
    let (da_e, lig_e) =
        armacao_do_solido(&lido, &registro, &trocadas, 1, 0).expect("armação da espelhada");
    assert_eq!(da_e.origem.texto(), "#2.0");
    assert_eq!(
        lig_e,
        Ligacao::Renumerada {
            antiga: "#2.0".to_owned(),
            vaos: false
        }
    );
    assert_ne!(
        campo_de(&da_l, CHAVE_FORMA),
        campo_de(&da_e, CHAVE_FORMA),
        "cada armação guarda a própria geometria"
    );
}

/// Oráculo do fluxo: 60 sólidos sorteados (pilar, viga, parede, laje, placa com vão; girados; metade em UTM), cada um
/// pelo caminho todo (concreto gravado, `TRS_CONCRETO3D`, clique na aresta, confirmar). As barras do registro lido de
/// volta, a cada 5 cm, ficam dentro do sólido de entrada (folga c − 0,2 mm) e fora dos vãos.
#[test]
fn oraculo_do_fluxo_60_solidos_sorteados() {
    let _t = trava();
    let mut sorteio = Sorteio(0x6D2B_0001);
    let mut recusas = 0usize;
    let mut contas = 0usize;
    for i in 0..60 {
        let a = amostra(&mut sorteio, i);
        let id = a.peca.id.clone();
        let mut h = host_com(std::slice::from_ref(&a.peca));
        let handle = aresta(&h, &id, Parte::Solido(0));
        let Some(mut janela) = clicar(&mut h, handle) else {
            recusas += 1;
            continue;
        };
        let passo = responder(janela.as_mut(), &[]);
        assert!(crate::comandos::despachar(&mut h, &passo), "{passo}");
        if !h.erros.is_empty() {
            recusas += 1;
            continue;
        }
        contas += 1;
        let pontos = pontos_a_cada_5_cm(&h);
        assert!(!pontos.is_empty(), "amostra {i}: sem barra");
        for q in &pontos {
            assert!(
                dentro_da_caixa(*q, a.o, a.m, a.giro, MARGEM),
                "amostra {i}: barra em {q:?} fora da caixa de entrada"
            );
            for (vo, vm, vg) in &a.vaos {
                assert!(
                    !dentro_da_caixa(*q, *vo, *vm, *vg, 0.0),
                    "amostra {i}: barra em {q:?} dentro do vão"
                );
            }
        }
    }
    eprintln!("oráculo do fluxo: {contas} contas, {recusas} recusas de 60");
    assert!(recusas * 10 <= 60, "{recusas} recusas de 60 (limite 10%)");
}

/// Laje BIM maciça de teste (5 × 4 m, 20 cm), com o contorno a partir de `x0`.
fn laje_bim(id: &str, x0: f64) -> ElementoBim {
    ElementoBim::LajeMacica {
        id: id.to_owned(),
        pavimento: "Térreo".to_owned(),
        contorno_xy: vec![[x0, 0.0], [x0 + 5.0, 0.0], [x0 + 5.0, 4.0], [x0, 4.0]],
        cota_topo: 10.0,
        espessura: 0.20,
        material: MaterialConcreto::padrao(),
    }
}

/// Valor do campo de ângulo que a janela mostra por padrão (a janela devolvida por `clicar`).
fn angulo_da(janela: Option<&dyn InteractiveCommand>) -> Option<DialogValue> {
    mapa_padrao(janela?).get("angulo").cloned()
}

/// Item 4: o ângulo não passa de uma peça para outra quando há peça do Revit no meio; BIM → BIM passa como antes; a
/// própria peça (rearmar) mantém o que ela tinha.
#[test]
fn angulo_nao_passa_entre_pecas_quando_ha_peca_do_revit() {
    let _t = trava();
    let texto_zero = Some(DialogValue::Text("0".to_owned()));
    let texto_trinta = Some(DialogValue::Text("30".to_owned()));
    // (a) laje BIM com 30° e depois uma peça do Revit: a janela do Revit abre com 0°.
    {
        let p = peca(
            "#1",
            "R",
            vec![caixa([0.0; 3], [6.0, 4.0, 0.3], 0.0)],
            Vec::new(),
        );
        let mut h = host_com(std::slice::from_ref(&p));
        let bim = criar_elemento(&mut h, laje_bim("LB1", 0.0)).expect("laje BIM");
        armar(&mut h, bim, &[("angulo", txt("30"))]);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        let handle = aresta(&h, "#1", Parte::Solido(0));
        let janela = clicar(&mut h, handle);
        assert!(janela.is_some(), "{:?}", h.erros);
        assert_eq!(
            angulo_da(janela.as_deref()),
            texto_zero,
            "BIM → Revit: volta à tabela"
        );
    }
    // (b) peça do Revit com 30° e depois laje BIM nova: a janela da BIM abre com 0°.
    {
        let p = peca(
            "#1",
            "R",
            vec![caixa([0.0; 3], [6.0, 4.0, 0.3], 0.0)],
            Vec::new(),
        );
        let mut h = host_com(std::slice::from_ref(&p));
        armar_aresta(&mut h, "#1", Parte::Solido(0), &[("angulo", txt("30"))]);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        let bim = criar_elemento(&mut h, laje_bim("LB2", 20.0)).expect("laje BIM");
        let janela = clicar(&mut h, bim);
        assert!(janela.is_some(), "{:?}", h.erros);
        assert_eq!(
            angulo_da(janela.as_deref()),
            texto_zero,
            "Revit → BIM: volta à tabela"
        );
    }
    // (c) BIM → BIM: o ângulo passa como antes.
    {
        let mut h = FakeHost::default();
        let bim1 = criar_elemento(&mut h, laje_bim("LB1", 0.0)).expect("laje BIM 1");
        armar(&mut h, bim1, &[("angulo", txt("30"))]);
        let bim2 = criar_elemento(&mut h, laje_bim("LB2", 20.0)).expect("laje BIM 2");
        let janela = clicar(&mut h, bim2);
        assert!(janela.is_some(), "{:?}", h.erros);
        assert_eq!(
            angulo_da(janela.as_deref()),
            texto_trinta,
            "BIM → BIM: como hoje"
        );
    }
    // (d) rearmar a própria peça do Revit mantém o ângulo guardado.
    {
        let p = peca(
            "#1",
            "R",
            vec![caixa([0.0; 3], [6.0, 4.0, 0.3], 0.0)],
            Vec::new(),
        );
        let mut h = host_com(std::slice::from_ref(&p));
        armar_aresta(&mut h, "#1", Parte::Solido(0), &[("angulo", txt("30"))]);
        let handle = aresta(&h, "#1", Parte::Solido(0));
        let janela = clicar(&mut h, handle);
        assert!(janela.is_some(), "{:?}", h.erros);
        assert_eq!(angulo_da(janela.as_deref()), texto_trinta, "rearmar mantém");
    }
}

/// Helper direto: `padroes_para_outra_peca` tira as chaves `_…` e troca só o ângulo, e só quando a regra manda.
#[test]
fn padroes_para_outra_peca_troca_so_o_angulo_e_tira_as_chaves() {
    let _t = trava();
    let campos = vec![
        ("angulo".to_owned(), CampoJanela::Texto("30".to_owned())),
        ("cobrimento".to_owned(), CampoJanela::Texto("4".to_owned())),
        (CHAVE_FORMA.to_owned(), CampoJanela::Texto("x".to_owned())),
    ];
    let bim = DadosPeca {
        id: 1,
        origem: OrigemPeca::Bim("PB".to_owned()),
        tipo: TipoArmacao::Laje,
        campos: campos.clone(),
        primeiro: 1,
        ultimo: 1,
    };
    let revit = DadosPeca {
        origem: OrigemPeca::Ifc("#1.0".to_owned()),
        ..bim.clone()
    };
    let angulo = |c: &[(String, CampoJanela)]| {
        c.iter()
            .find(|(k, _)| k == "angulo")
            .map(|(_, v)| v.clone())
    };
    let zero = Some(CampoJanela::Texto("0".to_owned()));
    let trinta = Some(CampoJanela::Texto("30".to_owned()));
    let para_revit = padroes_para_outra_peca(&bim, true);
    assert_eq!(angulo(&para_revit), zero);
    assert!(para_revit.iter().all(|(k, _)| !k.starts_with('_')));
    assert_eq!(para_revit.len(), 2, "sem a chave _forma");
    assert_eq!(angulo(&padroes_para_outra_peca(&bim, false)), trinta);
    assert_eq!(angulo(&padroes_para_outra_peca(&revit, false)), zero);
    let cobrimento = padroes_para_outra_peca(&bim, true)
        .iter()
        .find(|(k, _)| k == "cobrimento")
        .map(|(_, v)| v.clone());
    assert_eq!(cobrimento, Some(CampoJanela::Texto("4".to_owned())));
}

/// Aviso de peça comprida que não é caixa: diz o comprimento em cm e manda usar TRS_BARRA ou TRS_MALHA.
#[test]
fn aviso_de_peca_comprida_que_nao_e_caixa_diz_o_comprimento() {
    let _t = trava();
    let l: [[f64; 2]; 6] = [
        [0.0, 0.0],
        [0.6, 0.0],
        [0.6, 0.2],
        [0.2, 0.2],
        [0.2, 0.6],
        [0.0, 0.6],
    ];
    let p = peca(
        "#1",
        "Viga em L",
        vec![prisma([0.0; 3], &l, &[], 3.0, 0.0)],
        Vec::new(),
    );
    let mut h = host_com(std::slice::from_ref(&p));
    let handle = aresta(&h, "#1", Parte::Solido(0));
    assert!(clicar(&mut h, handle).is_some(), "{:?}", h.erros);
    assert!(
        h.infos.iter().any(|m| m.contains(
            "peça que não é caixa, com 300 cm de comprimento: a malha fica só nas duas pontas, e o comprimento fica sem barra; para armá-lo, use TRS_BARRA ou TRS_MALHA"
        )),
        "{:?}",
        h.infos
    );
}

/// Aviso de vão: uma porta (recorte do contorno, não furo) conta como 1 vão.
#[test]
fn aviso_de_porta_conta_um_vao() {
    let _t = trava();
    let placa = caixa([0.0; 3], [4.0, 3.0, 0.2], 0.0);
    let porta = caixa([1.5, -0.1, -0.1], [1.0, 1.1, 0.5], 0.0);
    let p = peca("#1", "Laje com porta", vec![placa], vec![porta]);
    let mut h = host_com(std::slice::from_ref(&p));
    let handle = aresta(&h, "#1", Parte::Solido(0));
    assert!(clicar(&mut h, handle).is_some(), "{:?}", h.erros);
    assert!(
        h.infos
            .iter()
            .any(|m| m.contains("1 vão(s): as barras param em volta deles")),
        "{:?}",
        h.infos
    );
}

/// Item 4, várias peças: BIM → BIM (duas lajes selecionadas) mantém o ângulo guardado, como antes.
#[test]
fn varias_bim_depois_de_bim_mantem_o_angulo() {
    let _t = trava();
    let mut h = FakeHost::default();
    let l1 = criar_elemento(&mut h, laje_bim("LB1", 0.0)).expect("laje BIM 1");
    armar(&mut h, l1, &[("angulo", txt("30"))]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let l2 = criar_elemento(&mut h, laje_bim("LB2", 20.0)).expect("laje BIM 2");
    let l3 = criar_elemento(&mut h, laje_bim("LB3", 40.0)).expect("laje BIM 3");
    h.set_selection(&[l2, l3]).expect("seleção");
    assert!(crate::comandos::despachar(&mut h, "TRS_ARMAR"));
    let janela = h.janela_aberta.take().expect("janela de várias");
    assert_eq!(
        angulo_da(Some(janela.as_ref())),
        Some(DialogValue::Text("30".to_owned())),
        "BIM → BIM em várias: como hoje"
    );
}

mod estado;
mod revisao;

/// Parte 1B: as quatro receitas da peça do Revit, cada uma com os seus avisos, a brita gravada onde ela vale e sem o texto do solo.
#[test]
fn n01_peca_do_revit_quatro_receitas_com_avisos() {
    let _t = trava_armar();
    let o: V3 = [687123.0, 8154321.0, 800.0];
    type Caso = (
        &'static str,
        V3,
        Vec<(&'static str, DialogValue)>,
        &'static [&'static str],
    );
    let casos: [Caso; 4] = [
        (
            "pilar",
            [0.3, 0.4, 3.0],
            vec![("cobrimento", txt("2")), ("estribo_esp", txt("20"))],
            &["estribos a cada 19,7 cm; o máximo é 15 cm"],
        ),
        (
            "viga",
            [5.0, 0.2, 0.7],
            vec![],
            &["armadura de pele de 0 cm² por face; o mínimo é 1,4 cm²"],
        ),
        (
            "laje",
            [5.0, 4.0, 0.10],
            vec![
                ("cobrimento", txt("2")),
                ("inf_esp1", txt("25")),
                ("inf_esp2", txt("25")),
            ],
            &["principais a cada 24,7 cm; o máximo é 20 cm"],
        ),
        (
            "parede",
            [5.0, 0.12, 3.0],
            vec![
                ("cobrimento", txt("2")),
                ("mais_v_esp", txt("30")),
                ("menos_h_esp", txt("40")),
            ],
            &[
                "principais a cada 29,1 cm; o máximo é 20 cm",
                "secundárias a cada 36,6 cm; o máximo é 33 cm",
            ],
        ),
    ];
    for (receita, m, pares, avisos) in casos {
        let p = peca("#1", "Peça de teste", vec![caixa(o, m, 0.0)], Vec::new());
        let mut h = host_com(std::slice::from_ref(&p));
        let handle = aresta(&h, "#1", Parte::Solido(0));
        armar(&mut h, handle, &pares);
        assert!(h.erros.is_empty(), "{receita}: {:?}", h.erros);
        let saida: Vec<String> = h
            .infos
            .iter()
            .filter(|t| t.starts_with("TRS_ARMAR"))
            .cloned()
            .collect();
        // Artigo, nome da receita e nome da peça; os avisos na ordem, logo antes da frase final.
        let artigo = if receita == "pilar" { "no" } else { "na" };
        let prefixo = format!("TRS_ARMAR: aviso {artigo} {receita} «Peça de teste»: ");
        let dos_avisos: Vec<&String> = saida.iter().filter(|t| t.contains(": aviso ")).collect();
        assert_eq!(dos_avisos.len(), avisos.len(), "{receita}: {saida:?}");
        for (linha, aviso) in dos_avisos.iter().zip(avisos) {
            assert!(
                linha.starts_with(&prefixo) && linha.contains(aviso),
                "{receita}: {saida:?}"
            );
        }
        assert_eq!(
            saida.last().map(String::as_str),
            Some("TRS_ARMAR: os avisos não substituem o dimensionamento"),
            "{receita}: {saida:?}"
        );
        assert!(
            !saida.iter().any(|t| t.contains("junto da fundação")),
            "{receita}: {saida:?}"
        );
        let linhas = linhas_ifc(&h);
        assert_eq!(linhas.len(), 1, "{receita}");
        let brita = campo_de(&linhas[0], "brita");
        match receita {
            "pilar" | "viga" => assert_eq!(brita.as_deref(), Some("19"), "{receita}"),
            _ => assert_eq!(brita, None, "{receita}"),
        }
    }
}

/// Parte 1B: na placa em pé, a face conferida é a da janela, também quando as faces da peça saem trocadas.
#[test]
fn n02_placa_em_pe_confere_a_face_ligada_nos_dois_sentidos() {
    let _t = trava_armar();
    let d16 = aco_lista::Bitola::TODAS
        .iter()
        .position(|b| *b == aco_lista::Bitola::D16)
        .expect("Ø16");
    for giro in [0.0, 0.4, std::f64::consts::PI, std::f64::consts::PI + 0.4] {
        for (ligada, desligada, bitola) in
            [("inf", "sup", "inf_bitola1"), ("sup", "inf", "sup_bitola1")]
        {
            let caso = format!("giro {giro}, face {ligada}");
            let p = peca(
                "#1",
                "Peça de teste",
                vec![caixa([687123.0, 8154321.0, 800.0], [5.0, 0.2, 3.0], giro)],
                Vec::new(),
            );
            let mut h = host_com(std::slice::from_ref(&p));
            let handle = aresta(&h, "#1", Parte::Solido(0));
            armar(&mut h, handle, &[("receita", opcao(3))]);
            let mut janela = h.janela_aberta.take().expect("janela da placa");
            h.infos.clear();
            confirmar(
                &mut h,
                &mut janela,
                &[
                    ("cobrimento", txt("1")),
                    (ligada, opcao(0)),
                    (desligada, opcao(1)),
                    (bitola, opcao(d16)),
                ],
            );
            assert!(h.erros.is_empty(), "{caso}: {:?}", h.erros);
            let avisos: Vec<&String> = h.infos.iter().filter(|t| t.contains(": aviso ")).collect();
            assert_eq!(
                avisos,
                [
                    "TRS_ARMAR: aviso na placa «Peça de teste»: cobrimento de 1 cm até a face da barra; o mínimo é 1,6 cm, o diâmetro dela (NBR 6118, 7.4.7.5)"
                ],
                "{caso}: {:?}",
                h.infos
            );
        }
    }
}

/// Arma uma caixa do Revit (um sólido). Com `receita`, a janela troca para essa receita primeiro (sem gravar) e só
/// então grava com os `pares`. Devolve o host.
fn armar_caixa_revit(
    o: V3,
    m: V3,
    giro: f64,
    nome: &str,
    receita: Option<usize>,
    pares: &[(&str, DialogValue)],
) -> FakeHost {
    let p = peca("#1", nome, vec![caixa(o, m, giro)], Vec::new());
    let mut h = host_com(std::slice::from_ref(&p));
    let handle = aresta(&h, "#1", Parte::Solido(0));
    let mut janela = clicar(&mut h, handle).expect("janela aberta");
    if let Some(indice) = receita {
        confirmar(&mut h, &mut janela, &[("receita", opcao(indice))]);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        janela = h.janela_aberta.take().expect("janela da receita");
    }
    confirmar(&mut h, &mut janela, pares);
    h
}

/// Linhas do calculado (`traspasse calculado com fck …`) das mensagens do host.
fn calculados_revit(h: &FakeHost) -> Vec<String> {
    h.infos
        .iter()
        .filter(|m| m.contains("traspasse calculado com fck"))
        .map(|m| m[m.find("traspasse calculado").unwrap_or(0)..].to_owned())
        .collect()
}

/// Soma das barras do registro gravado.
fn barras_gravadas(h: &FakeHost) -> u32 {
    conjunto_dwg::ler_registro(h)
        .expect("registro")
        .conjuntos
        .iter()
        .map(|c| c.distribuicao.n)
        .sum()
}

#[test]
fn revit_traspasse_calculado() {
    let _t = trava();
    let origem: V3 = [687123.0, 8154321.0, 800.0];
    // Laje 15 × 4 × 0,4 com as duas faces: Ø10 de 68 a 97 cm, 10 conjuntos e 314 barras.
    let h = armar_caixa_revit(origem, [15.0, 4.0, 0.4], 0.0, "Peça", None, &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(
        conjunto_dwg::ler_registro(&h)
            .expect("registro")
            .conjuntos
            .len(),
        10
    );
    assert_eq!(barras_gravadas(&h), 314);
    assert_eq!(
        calculados_revit(&h),
        ["traspasse calculado com fck 25 MPa: Ø10 68 a 97 cm"]
    );
    // Só a face de baixo (68 cm) e só a de cima (97 cm).
    let h = armar_caixa_revit(
        origem,
        [15.0, 4.0, 0.4],
        0.0,
        "Peça",
        None,
        &[("sup", opcao(1))],
    );
    assert_eq!(
        calculados_revit(&h),
        ["traspasse calculado com fck 25 MPa: Ø10 68 cm"]
    );
    let h = armar_caixa_revit(
        origem,
        [15.0, 4.0, 0.4],
        0.0,
        "Peça",
        None,
        &[("inf", opcao(1))],
    );
    assert_eq!(
        calculados_revit(&h),
        ["traspasse calculado com fck 25 MPa: Ø10 97 cm"]
    );
    // Parede 15 × 0,2 × 3 (receita padrão): Má, 97 cm, 266 barras.
    let h = armar_caixa_revit(origem, [15.0, 0.2, 3.0], 0.0, "Peça", None, &[]);
    assert_eq!(barras_gravadas(&h), 266);
    assert_eq!(
        calculados_revit(&h),
        ["traspasse calculado com fck 25 MPa: Ø10 97 cm"]
    );
    // Parede 15 × 0,2 × 0,31 (receita 2, parede): Boa, 76 cm.
    let h = armar_caixa_revit(origem, [15.0, 0.2, 0.31], 0.0, "Peça", Some(2), &[]);
    assert_eq!(
        calculados_revit(&h),
        ["traspasse calculado com fck 25 MPa: Ø10 76 cm"]
    );
    // Placa em pé 15 × 0,2 × 3 (receita 3, placa): 97 cm, 286 barras.
    let h = armar_caixa_revit(origem, [15.0, 0.2, 3.0], 0.0, "Peça", Some(3), &[]);
    assert_eq!(barras_gravadas(&h), 286);
    assert_eq!(
        calculados_revit(&h),
        ["traspasse calculado com fck 25 MPa: Ø10 97 cm"]
    );
    // Placa em pé 15 × 0,2 × 14 girada 0,4: 16 conjuntos, 780 barras, 68 a 97 cm.
    let h = armar_caixa_revit(origem, [15.0, 0.2, 14.0], 0.4, "Peça", Some(3), &[]);
    assert_eq!(
        conjunto_dwg::ler_registro(&h)
            .expect("registro")
            .conjuntos
            .len(),
        16
    );
    assert_eq!(barras_gravadas(&h), 780);
    assert_eq!(
        calculados_revit(&h),
        ["traspasse calculado com fck 25 MPa: Ø10 68 a 97 cm"]
    );
    // Parede com traspasse 60 e fck 20: aviso na parede, com o calculado de 113 cm.
    let h = armar_caixa_revit(
        origem,
        [15.0, 0.2, 3.0],
        0.0,
        "Peça",
        None,
        &[("traspasse", txt("60")), ("fck", txt("20"))],
    );
    assert!(
        h.infos.iter().any(|m| m.starts_with("TRS_ARMAR: aviso na parede «Peça»: traspasse de 60 cm; o calculado para a barra na tensão máxima é 113 cm")),
        "{:?}",
        h.infos
    );
    // Os campos gravados: o fck 25 e o traspasse vazio.
    let h = armar_caixa_revit(origem, [15.0, 4.0, 0.4], 0.0, "Peça", None, &[]);
    let linhas = linhas_ifc(&h);
    assert_eq!(campo_de(&linhas[0], "fck").as_deref(), Some("25"));
    assert_eq!(campo_de(&linhas[0], "traspasse").as_deref(), Some(""));
}

#[test]
fn revit_desenho_antigo_sem_a_chave_do_fck() {
    let _t = trava();
    // #1 armada com 60; a linha guardada perde o fck (desenho antigo).
    let a = peca(
        "#1",
        "A",
        vec![caixa([0.0; 3], [15.0, 4.0, 0.4], 0.0)],
        Vec::new(),
    );
    let b = peca(
        "#2",
        "B",
        vec![caixa([30.0, 0.0, 0.0], [15.0, 4.0, 0.4], 0.0)],
        Vec::new(),
    );
    let mut h = host_com(&[a, b]);
    armar_aresta(
        &mut h,
        "#1",
        Parte::Solido(0),
        &[("traspasse", txt("60")), ("fck", txt("30"))],
    );
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    let mostra = |h: &mut FakeHost, id: &str| {
        let janela = clicar_aresta(h, id, Parte::Solido(0)).expect("janela");
        let mapa = mapa_padrao(janela.as_ref());
        ["fck", "traspasse"].map(|c| match mapa.get(c) {
            Some(DialogValue::Text(t)) => t.clone(),
            outro => panic!("{c}: {outro:?}"),
        })
    };
    // A mesma peça mostra o que guardou; a outra lembra o fck, e o traspasse vem vazio.
    assert_eq!(mostra(&mut h, "#1"), ["30", "60"]);
    assert_eq!(mostra(&mut h, "#2"), ["30", ""]);
    for e in h
        .xrecords
        .get_mut(armar_dwg::NOME_PECAS)
        .expect("linhas")
        .iter_mut()
    {
        if let ocs_plugin_api::host::XRecordValue::String(linha) = &mut e.value {
            assert!(linha.contains("fck=t:30;"), "{linha}");
            *linha = linha.replace("fck=t:30;", "");
        }
    }
    assert_eq!(mostra(&mut h, "#1"), ["25", "60"]);
    assert_eq!(mostra(&mut h, "#2"), ["25", ""]);
    // Rearmar sem mexer: 60 segue 60, e o aviso é o do fck 25.
    h.infos.clear();
    armar_aresta(&mut h, "#1", Parte::Solido(0), &[]);
    assert!(h.erros.is_empty(), "{:?}", h.erros);
    assert_eq!(
        h.infos[1..],
        [
            "TRS_ARMAR: aviso na laje «A»: traspasse de 60 cm; o calculado para a barra na tensão máxima é 97 cm (NBR 6118, 9.5.2.2)",
            "TRS_ARMAR: os avisos não substituem o dimensionamento",
        ]
    );
}

#[test]
fn medida_no_limite_dos_30_cm_na_placa() {
    let _t = trava();
    let o: V3 = [687_123.0, 8_154_321.0, 800.0];
    // Cobrimento 3: 33 cm é boa, 34 é má, na laje deitada e na placa em pé (receita 3).
    for (m, receita, texto) in [
        ([15.0, 4.0, 0.33], None, "Ø10 68 cm"),
        ([15.0, 4.0, 0.34], None, "Ø10 68 a 97 cm"),
        ([15.0, 0.2, 0.33], Some(3), "Ø10 76 cm"),
        ([15.0, 0.2, 0.34], Some(3), "Ø10 108 cm"),
    ] {
        let h = armar_caixa_revit(o, m, 0.0, "Peça", receita, &[]);
        assert_eq!(
            calculados_revit(&h),
            [format!("traspasse calculado com fck 25 MPa: {texto}")],
            "{m:?} {:?}",
            h.erros
        );
    }
}

//! Comandos descartáveis do passo 4.0. Respondem às três sondagens do plano da Etapa 4.
//!
//! Só existem com a feature `sondas`, que fica fora do produto. Toda mensagem
//! começa por `TRS_SONDA ` para o roteiro achar no `history`.
//!
//! O processo do plugin continua vivo entre as chamadas, mas `on_dialog_response`
//! não recebe `HostApi`. Por isso o texto que o próximo comando vai mostrar fica
//! em `ULTIMO`.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use ocs_plugin_api::dialog::{
    ButtonStyle, DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue, TextStyle,
};
use ocs_plugin_api::host::document::entities::{
    BoundaryEdge, BoundaryPath, Face3D, Hatch, Line, LwPolyline, Polyline3D, PolylineEdge, Text,
};
use ocs_plugin_api::host::document::types::{Vector2, Vector3};
use ocs_plugin_api::host::{
    CommandRequest, CommandStep, EntityType, ExtendedDataRecord, Handle, HostApi,
    InteractiveCommand, LayerConfig, XDataValue,
};

/// Texto que o próximo `TRS_SONDA_ECO` ou comando de sonda vai mostrar.
static ULTIMO: Mutex<String> = Mutex::new(String::new());

/// Guarda `texto` em `ULTIMO`. Com o lock envenenado, a leitura mostra o erro.
fn guardar(texto: String) {
    if let Ok(mut guarda) = ULTIMO.lock() {
        *guarda = texto;
    }
}

/// Lê `ULTIMO`, ou devolve a mensagem de lock envenenado.
fn ler_ultimo() -> String {
    match ULTIMO.lock() {
        Ok(guarda) => guarda.as_str().to_owned(),
        Err(_) => "TRS_SONDA lock envenenado".to_owned(),
    }
}

/// Caminho do arquivo escolhido no diálogo de `FilePicker` de id `arquivo`.
fn caminho_do_mapa(mapa: &std::collections::HashMap<String, DialogValue>) -> String {
    match mapa.get("arquivo") {
        Some(DialogValue::FilePath(p)) => p.clone(),
        Some(DialogValue::Text(t)) => t.clone(),
        outro => format!("TRS_SONDA sem caminho: {outro:?}"),
    }
}

/// Diálogo de um controle de cada tipo que tem campos simples (texto, número,
/// lista ou booleano). Ficam de fora `Row` e `Column`, que são só contêineres.
fn janela_def() -> DialogDef {
    let controles = vec![
        DialogControl::InfoText {
            text: "Sonda 4.0: um controle de cada tipo.".into(),
            align_h: None,
        },
        DialogControl::Text {
            id: "s_text".into(),
            label: "Texto".into(),
            default: "a".into(),
        },
        DialogControl::Number {
            id: "s_number".into(),
            label: "Número".into(),
            default: 1.5,
            min: Some(0.0),
            max: Some(10.0),
            step: Some(0.5),
        },
        DialogControl::Checkbox {
            id: "s_checkbox".into(),
            label: "Caixa".into(),
            default: false,
        },
        DialogControl::Choice {
            id: "s_choice".into(),
            label: "Escolha".into(),
            options: vec!["um".into(), "dois".into()],
            default_index: 0,
        },
        DialogControl::Color {
            id: "s_color".into(),
            label: "Cor".into(),
            default: [0, 0, 0],
        },
        DialogControl::FilePicker {
            id: "s_file".into(),
            label: "Arquivo".into(),
            default_path: String::new(),
            filter_name: "XML".into(),
            extensions: vec!["xml".into()],
            save: false,
        },
        DialogControl::Fields {
            id: "s_fields".into(),
            title: Some("Lado esquerdo".into()),
            controls: vec![
                DialogControl::Number {
                    id: "s_f_largura".into(),
                    label: "Largura".into(),
                    default: 2.0,
                    min: None,
                    max: None,
                    step: None,
                },
                DialogControl::Number {
                    id: "s_f_talude".into(),
                    label: "Talude".into(),
                    default: 1.0,
                    min: None,
                    max: None,
                    step: None,
                },
            ],
            collapsed: false,
        },
        DialogControl::Table {
            id: "s_table".into(),
            label: Some("Tabela".into()),
            headers: vec!["estaca".into(), "largura".into()],
            rows: vec![vec!["0".into(), "5".into()]],
            allow_add: true,
            allow_delete: true,
        },
        DialogControl::Button {
            id: "s_button".into(),
            label: "Botão".into(),
            action: Some("clique".into()),
            align_h: None,
            width: None,
        },
        DialogControl::Label {
            id: "s_label".into(),
            text: "Rótulo".into(),
            align_h: None,
        },
        DialogControl::StyledText {
            text: "Texto com estilo".into(),
            style: TextStyle::Normal,
            align_h: None,
        },
        DialogControl::Svg {
            id: "s_svg".into(),
            svg: "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"/>".into(),
            height: Some(20.0),
        },
        DialogControl::FolderPicker {
            id: "s_pasta".into(),
            label: "Pasta".into(),
            default_path: String::new(),
        },
        DialogControl::Date {
            id: "s_date".into(),
            label: "Data".into(),
            default: String::new(),
            format: "DD/MM/YYYY".into(),
        },
        DialogControl::StyledButton {
            id: "s_styled".into(),
            label: "Destaque".into(),
            style: ButtonStyle::Primary,
            action: None,
            align_h: None,
            width: None,
        },
        DialogControl::Slider {
            id: "s_slider".into(),
            label: "Controle".into(),
            default: 2.0,
            min: 0.0,
            max: 5.0,
            step: Some(0.5),
        },
        DialogControl::RadioGroup {
            id: "s_radio".into(),
            label: "Opção".into(),
            options: vec!["a".into(), "b".into()],
            default_index: 0,
            horizontal: false,
        },
        DialogControl::ListBox {
            id: "s_list".into(),
            label: "Lista".into(),
            options: vec!["x".into(), "y".into()],
            default_selected: vec![0],
            multi_select: false,
            height: None,
        },
        DialogControl::Password {
            id: "s_password".into(),
            label: "Senha".into(),
            default: String::new(),
        },
        DialogControl::ImageButton {
            id: "s_imgbtn".into(),
            label: Some("Imagem".into()),
            svg: "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"/>".into(),
            height: None,
            action: None,
        },
    ];
    let mut def = DialogDef::new("Sonda 4.0");
    for controle in controles {
        def = def.with_row(DialogRow::single(controle));
    }
    def
}

/// Comando com o diálogo de sonda; ao enviar, grava os valores em `ULTIMO`.
#[derive(Debug)]
struct Janela;

impl InteractiveCommand for Janela {
    fn prompt(&self) -> String {
        "TRS_SONDA_JANELA".into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(janela_def())
    }

    fn on_dialog_response(&mut self, response: DialogResponse) -> CommandStep {
        let texto = match response {
            DialogResponse::Submitted(mapa) => {
                let mut pares: Vec<(&String, &DialogValue)> = mapa.iter().collect();
                pares.sort_by(|a, b| a.0.cmp(b.0));
                let corpo: Vec<String> = pares
                    .iter()
                    .map(|(id, valor)| format!("{id}={valor:?}"))
                    .collect();
                format!("TRS_SONDA janela valores: {}", corpo.join(" "))
            }
            DialogResponse::Cancelled => "TRS_SONDA janela cancelada".to_owned(),
        };
        guardar(texto);
        CommandStep::Dispatch("TRS_SONDA_ECO".into())
    }
}

/// Comando com um `FilePicker` de id `arquivo`; guarda o caminho e chama a etapa 2.
#[derive(Debug)]
struct ImportarJanela;

/// Diálogo de um único `FilePicker` de id `arquivo`, usado pelos dois comandos de importação.
fn arquivo_def() -> DialogDef {
    DialogDef::new("Sonda 4.0 importar").with_row(DialogRow::single(DialogControl::FilePicker {
        id: "arquivo".into(),
        label: "Arquivo LandXML".into(),
        default_path: String::new(),
        filter_name: "XML".into(),
        extensions: vec!["xml".into()],
        save: false,
    }))
}

impl InteractiveCommand for ImportarJanela {
    fn prompt(&self) -> String {
        "TRS_SONDA_IMPORTAR_JANELA".into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(arquivo_def())
    }

    fn on_dialog_response(&mut self, response: DialogResponse) -> CommandStep {
        match response {
            DialogResponse::Submitted(mapa) => {
                guardar(caminho_do_mapa(&mapa));
                CommandStep::Dispatch("TRS_SONDA_IMPORTAR_ETAPA2".into())
            }
            DialogResponse::Cancelled => {
                guardar("TRS_SONDA importar janela cancelada".to_owned());
                CommandStep::Dispatch("TRS_SONDA_ECO".into())
            }
        }
    }
}

/// Como `ImportarJanela`, mas o envio manda a linha direto para a base.
#[derive(Debug)]
struct ImportarDiretoJanela;

impl InteractiveCommand for ImportarDiretoJanela {
    fn prompt(&self) -> String {
        "TRS_SONDA_IMPORTAR_DIRETO_JANELA".into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(arquivo_def())
    }

    fn on_dialog_response(&mut self, response: DialogResponse) -> CommandStep {
        match response {
            DialogResponse::Submitted(mapa) => {
                CommandStep::Dispatch(format!("LANDXMLIMPORT \"{}\"", caminho_do_mapa(&mapa)))
            }
            DialogResponse::Cancelled => {
                guardar("TRS_SONDA importar direto janela cancelada".to_owned());
                CommandStep::Dispatch("TRS_SONDA_ECO".into())
            }
        }
    }
}

/// Slot da barra de status do pulso (começa pelo id do plugin).
const SLOT_PROGRESSO: &str = "br.trsul.civil.progresso";

/// Simula um cálculo de 45 s num fio separado e pulsa o progresso a cada 3 s.
/// O fio do comando continua no laço, que faz os pedidos à base e renova o prazo.
fn demora_pulso(host: &mut dyn HostApi) {
    let inicio = std::time::Instant::now();
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(45));
        let _ = tx.send(());
    });
    loop {
        match rx.recv_timeout(Duration::from_secs(3)) {
            Ok(()) => break,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                let segundos = inicio.elapsed().as_secs();
                host.set_status_text(
                    SLOT_PROGRESSO,
                    Some(&format!("TRSul: calculando... {segundos} s")),
                );
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    host.set_status_text(SLOT_PROGRESSO, None);
    let decorrido = inicio.elapsed().as_secs_f64();
    host.push_info(&format!("TRS_SONDA pulso fim {decorrido:.1} s"));
}

/// Aplicação do XDATA das sondas S1 e S3 (a mesma do carimbo do TRSul).
const APP_SONDA: &str = "TRSUL_CIVIL";
/// Camada das faces das sondas S3.
const CAMADA_SONDA: &str = "TRS-SONDA";
/// Tamanho do lote de `add_entities` nas sondas S3 (o pedido do passo 4C).
const LOTE_SONDA: usize = 1000;

/// Registro `TRSUL_CIVIL` de teste: [String classe, Integer16(1)].
fn registro_sonda(classe: &str) -> ExtendedDataRecord {
    let mut registro = ExtendedDataRecord::new(APP_SONDA);
    registro.add_value(XDataValue::String(classe.into()));
    registro.add_value(XDataValue::Integer16(1));
    registro
}

/// Põe o registro em `common.extended_data` da entidade, qualquer que seja o tipo.
fn com_xdata(mut entidade: EntityType, registro: ExtendedDataRecord) -> EntityType {
    entidade.common_mut().extended_data.add_record(registro);
    entidade
}

/// Vértice 3D a partir de coordenadas.
fn v3(x: f64, y: f64, z: f64) -> Vector3 {
    Vector3::new(x, y, z)
}

/// Hachura sólida de um único contorno fechado (polilinha com `PolylineEdge::new`).
fn hachura_solida(contorno: &[(f64, f64)]) -> Hatch {
    let vertices: Vec<Vector2> = contorno.iter().map(|(x, y)| Vector2::new(*x, *y)).collect();
    let mut caminho = BoundaryPath::external();
    caminho.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(vertices, true)));
    let mut hachura = Hatch::solid();
    hachura.add_path(caminho);
    hachura
}

/// S1: uma entidade de cada tipo, com o XDATA já no `common`, num só `add_entities`.
/// Diz se o handle veio e se `read_record` devolve o registro igual.
fn sonda_xdata_lote(host: &mut dyn HostApi) {
    let esperado = registro_sonda("SONDA");
    let tipos: Vec<(&str, EntityType)> = vec![
        (
            "Line",
            EntityType::Line(Line::from_points(v3(0.0, 0.0, 0.0), v3(1.0, 1.0, 0.0))),
        ),
        (
            "Polyline3D",
            EntityType::Polyline3D(Polyline3D::from_points(vec![
                v3(0.0, 0.0, 0.0),
                v3(1.0, 0.0, 0.0),
                v3(1.0, 1.0, 1.0),
            ])),
        ),
        (
            "LwPolyline",
            EntityType::LwPolyline(LwPolyline::from_points(vec![
                Vector2::new(0.0, 0.0),
                Vector2::new(1.0, 0.0),
                Vector2::new(1.0, 1.0),
            ])),
        ),
        (
            "Face3D",
            EntityType::Face3D(Face3D::triangle(
                v3(0.0, 0.0, 0.0),
                v3(1.0, 0.0, 0.0),
                v3(0.0, 1.0, 0.0),
            )),
        ),
        (
            "Text",
            EntityType::Text(Text::with_value("SONDA", v3(0.0, 0.0, 0.0))),
        ),
        (
            "Hatch-limpa",
            EntityType::Hatch(Box::new(hachura_solida(&[
                (0.0, 0.0),
                (1.0, 0.0),
                (1.0, 1.0),
                (0.0, 1.0),
            ]))),
        ),
        (
            "Hatch-espigao",
            EntityType::Hatch(Box::new(hachura_solida(&[
                (0.0, 0.0),
                (2.0, 0.0),
                (2.0, 1.0),
                (1.0, 1.0),
                (1.0, 2.0),
                (1.0, 1.0),
                (0.0, 1.0),
            ]))),
        ),
    ];
    let (nomes, entidades): (Vec<&str>, Vec<EntityType>) = tipos
        .into_iter()
        .map(|(nome, entidade)| (nome, com_xdata(entidade, esperado.clone())))
        .unzip();
    let total = nomes.len();
    let handles = host.add_entities(entidades);
    host.push_info(&format!(
        "TRS_SONDA S1 handles={} de {total}",
        handles.len()
    ));
    for (indice, nome) in nomes.iter().enumerate() {
        let handle = handles.get(indice).copied().unwrap_or(Handle::NULL);
        let xdata_ok = host
            .read_record(handle, APP_SONDA)
            .is_some_and(|registro| *registro == esperado);
        host.push_info(&format!(
            "TRS_SONDA S1 {nome} handle_ok={} xdata_ok={xdata_ok}",
            !handle.is_null()
        ));
    }
}

/// S2: caminho do documento da aba atual, ou `nenhum`.
fn sonda_caminho(host: &mut dyn HostApi) {
    let id = host.tab_id();
    let caminho = host
        .document_path(id)
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "nenhum".to_owned());
    host.push_info(&format!("TRS_SONDA S2 caminho={caminho}"));
}

/// Face pequena `indice`, ao lado da anterior, na camada `TRS-SONDA`.
fn face_pequena(indice: usize, com_carimbo: bool) -> EntityType {
    let x = (indice as f64) * 2.0;
    let mut face = Face3D::new(
        v3(x, 0.0, 0.0),
        v3(x + 1.0, 0.0, 0.0),
        v3(x + 1.0, 1.0, 0.0),
        v3(x, 1.0, 0.0),
    );
    face.common.layer = CAMADA_SONDA.into();
    let entidade = EntityType::Face3D(face);
    if com_carimbo {
        com_xdata(entidade, registro_sonda("SONDA"))
    } else {
        entidade
    }
}

/// Adiciona `n` faces em lotes de `LOTE_SONDA`. Devolve os handles e o tempo só das chamadas de
/// `add_entities` (a montagem dos lotes fica fora da conta).
fn adiciona_lotes(host: &mut dyn HostApi, n: usize, com_carimbo: bool) -> (Vec<Handle>, Duration) {
    let mut handles = Vec::with_capacity(n);
    let mut gasto = Duration::ZERO;
    for inicio in (0..n).step_by(LOTE_SONDA) {
        let fim = (inicio + LOTE_SONDA).min(n);
        let lote: Vec<EntityType> = (inicio..fim)
            .map(|i| face_pequena(i, com_carimbo))
            .collect();
        let relogio = Instant::now();
        handles.extend(host.add_entities(lote));
        gasto += relogio.elapsed();
    }
    (handles, gasto)
}

/// Linha de tempo da S3 no formato `TRS_SONDA S3 N=<n> <etapa>=<ms>`.
fn tempo_s3(host: &mut dyn HostApi, n: usize, etapa: &str, gasto: Duration) {
    host.push_info(&format!(
        "TRS_SONDA S3 N={n} {etapa}={:.3}",
        gasto.as_secs_f64() * 1000.0
    ));
}

/// S3: `n` faces em cinco etapas (a a e), tudo dentro de um grupo de desfazer.
fn sonda_faces(host: &mut dyn HostApi, n: usize) {
    host.begin_undo_group(&format!("TRSul: sonda faces {n}"));
    host.add_layer(LayerConfig {
        name: CAMADA_SONDA.into(),
        ..Default::default()
    });
    // (a) add_entities em lotes, com o XDATA já no entity.
    let (handles_a, gasto) = adiciona_lotes(host, n, true);
    tempo_s3(host, n, "a_add_com_xdata", gasto);
    // (b) apagar todas.
    let relogio = Instant::now();
    let apagadas = host
        .remove_entities(handles_a)
        .iter()
        .filter(|ok| **ok)
        .count();
    tempo_s3(host, n, "b_remove", relogio.elapsed());
    host.push_info(&format!("TRS_SONDA S3 N={n} b_removidas={apagadas}"));
    // (c) add_entities em lotes sem XDATA, depois write_record em cada handle.
    let (handles_c, gasto) = adiciona_lotes(host, n, false);
    tempo_s3(host, n, "c_add_sem_xdata", gasto);
    let relogio = Instant::now();
    let gravados = handles_c
        .iter()
        .filter(|h| host.write_record(**h, registro_sonda("SONDA")))
        .count();
    tempo_s3(host, n, "c_write_record", relogio.elapsed());
    host.push_info(&format!("TRS_SONDA S3 N={n} c_gravados={gravados}"));
    // (d) varredura de carimbo: read_record em todas as entidades do documento.
    let relogio = Instant::now();
    let alvos: Vec<Handle> = host
        .document()
        .entities()
        .map(|e| e.common().handle)
        .collect();
    let total = alvos.len();
    let com_carimbo = alvos
        .iter()
        .filter(|h| host.read_record(**h, APP_SONDA).is_some())
        .count();
    tempo_s3(host, n, "d_varredura_carimbo", relogio.elapsed());
    host.push_info(&format!(
        "TRS_SONDA S3 N={n} d_com_carimbo={com_carimbo} de {total}"
    ));
    // (e) apagar todas de novo.
    let relogio = Instant::now();
    let apagadas = host
        .remove_entities(handles_c)
        .iter()
        .filter(|ok| **ok)
        .count();
    tempo_s3(host, n, "e_remove", relogio.elapsed());
    host.push_info(&format!("TRS_SONDA S3 N={n} e_removidas={apagadas}"));
    host.end_undo_group();
}

/// Despacha um comando de sonda. Devolve `false` se o nome não for de sonda.
pub(crate) fn despachar(host: &mut dyn HostApi, cmd: &str) -> bool {
    match cmd.to_ascii_uppercase().as_str() {
        "TRS_SONDA_XDATA_LOTE" => {
            sonda_xdata_lote(host);
            true
        }
        "TRS_SONDA_CAMINHO" => {
            sonda_caminho(host);
            true
        }
        "TRS_SONDA_FACES_2000" => {
            sonda_faces(host, 2000);
            true
        }
        "TRS_SONDA_FACES_20000" => {
            sonda_faces(host, 20000);
            true
        }
        "TRS_SONDA_JANELA" => {
            host.start_interactive(Box::new(Janela));
            true
        }
        "TRS_SONDA_ECO" => {
            host.push_info(&ler_ultimo());
            true
        }
        "TRS_SONDA_DIALOGO_DIRETO" => {
            let def = DialogDef::new("Sonda 4.0 diálogo direto").with_row(DialogRow::single(
                DialogControl::Text {
                    id: "s_direto".into(),
                    label: "Texto".into(),
                    default: "x".into(),
                },
            ));
            let resposta = host.show_dialog(def);
            host.push_info(&format!("TRS_SONDA dialogo direto devolveu: {resposta:?}"));
            true
        }
        "TRS_SONDA_IMPORTAR" => {
            let caminho = std::env::var("TRS_SONDA_LANDXML").unwrap_or_default();
            let resultado = host.run_command(CommandRequest::Run {
                line: format!("LANDXMLIMPORT \"{caminho}\""),
            });
            host.push_info(&format!("TRS_SONDA importar run_command: {resultado:?}"));
            true
        }
        "TRS_SONDA_IMPORTAR_JANELA" => {
            host.start_interactive(Box::new(ImportarJanela));
            true
        }
        "TRS_SONDA_IMPORTAR_ETAPA2" => {
            let caminho = ler_ultimo();
            let resultado = host.run_command(CommandRequest::Run {
                line: format!("LANDXMLIMPORT \"{caminho}\""),
            });
            host.push_info(&format!(
                "TRS_SONDA importar etapa2 run_command: {resultado:?}"
            ));
            true
        }
        "TRS_SONDA_IMPORTAR_DIRETO_JANELA" => {
            host.start_interactive(Box::new(ImportarDiretoJanela));
            true
        }
        "TRS_SONDA_DEMORA_PULSO" => {
            demora_pulso(host);
            true
        }
        "TRS_SONDA_DEMORA" => {
            std::thread::sleep(Duration::from_secs(35));
            host.push_info("TRS_SONDA demora fim");
            true
        }
        _ => crate::sondas_corpo::despachar(host, cmd) || crate::sondas_cava::despachar(host, cmd),
    }
}

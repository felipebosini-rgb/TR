//! Comandos descartáveis do passo 4.0. Respondem às três sondagens do plano da Etapa 4.
//!
//! Só existem com a feature `sondas`, que fica fora do produto. Toda mensagem
//! começa por `TRS_SONDA ` para o roteiro achar no `history`.
//!
//! O processo do plugin continua vivo entre as chamadas, mas `on_dialog_response`
//! não recebe `HostApi`. Por isso o texto que o próximo comando vai mostrar fica
//! em `ULTIMO`.

use std::sync::Mutex;
use std::time::Duration;

use ocs_plugin_api::dialog::{
    ButtonStyle, DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue, TextStyle,
};
use ocs_plugin_api::host::{CommandRequest, CommandStep, HostApi, InteractiveCommand};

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

/// Despacha um comando de sonda. Devolve `false` se o nome não for de sonda.
pub(crate) fn despachar(host: &mut dyn HostApi, cmd: &str) -> bool {
    match cmd.to_ascii_uppercase().as_str() {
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
        _ => false,
    }
}

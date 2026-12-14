//! Sondas do passo D0 da Parte D (cava). Descartáveis: só existem com a feature `sondas`.
//!
//! Respondem S1a (janela, `Dispatch`, escolha de objeto), S1b (janela e escolha num comando só),
//! S2 (leitura de polilinha), S3 (superfície no desenho) e S4 (seleção de linhas). Não decidem
//! passa/falha: só registram. Toda mensagem começa por `TRS_SONDA `.
//!
//! Callbacks de `InteractiveCommand` não recebem `HostApi`. Por isso o que eles observam vai para
//! `EVENTOS` e sai no `TRS_SONDA_CAVA_FIM`, que roda como `Dispatch` do próprio comando.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use civil_cli::{
    CavaDefinicao, PASSO_CONFERENCIA_PADRAO, ResultadoCava, calcular_cava_definicao,
    landxml_da_cava, terreno_final_da_cava,
};
use civil_landxml::{Carimbo, Exportacao, SuperficieExportada, escrever};
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue};
use ocs_plugin_api::host::document::classes::civil::CivilKind;
use ocs_plugin_api::host::document::entities::{
    ExtendedEntityData, Line, LwPolyline, Polyline2D, Polyline3D, Vertex2D,
};
use ocs_plugin_api::host::document::types::{Vector2, Vector3};
use ocs_plugin_api::host::{
    CommandRequest, CommandStep, EntityType, Handle, HostApi, InteractiveCommand,
};

use crate::importar_landxml::linha_do_import;
use crate::leitura_nativa::listar_objetos_nativos;

/// Texto digitado na janela da S1a/S1b.
static ULTIMO: Mutex<String> = Mutex::new(String::new());
/// Handles escolhidos por `on_object_pick` na S1a/S1b (zerada em cada início).
static ESCOLHIDOS: Mutex<Vec<Handle>> = Mutex::new(Vec::new());
/// O que os callbacks observaram, na ordem, até o próximo `TRS_SONDA_CAVA_FIM`.
static EVENTOS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Nome da superfície da escavação e do terreno final no LandXML da S3.
const NOME_ESC: &str = "SONDA - escavação";
const NOME_TF: &str = "SONDA - terreno final";

/// Caso C1 de `cava.rs` (texto dos testes do plugin), copiado porque o módulo de testes é privado.
const C1_TEXTO: &str = "\
terreno.cota = 0,0
talude.solo = 1,0
passo = 2,0
flecha = 0,05

patamar.1.nome = cava
patamar.1.cota = -5,0
patamar.1.vertice = 0,0; 0,0
patamar.1.vertice = 0,0; 20,0
patamar.1.vertice = 10,0; 20,0
patamar.1.vertice = 10,0; 0,0
";

/// Caso P6 de `/mnt/project-files/cava-revisao/casos_bordas.json`: dois patamares sobrepostos
/// (cotas 0 e 1), terreno 5, rocha 1,5, flecha 0,0005. Vértices em «N; E».
const P6_TEXTO: &str = "\
terreno.cota = 5
rocha.cota = 1,5
talude.solo = 1
talude.rocha = 0,25
largura_transicao = 0,5
passo = 2
flecha = 0,0005

patamar.1.nome = p1
patamar.1.cota = 0
patamar.1.vertice = 0; 0
patamar.1.vertice = 0; 12
patamar.1.vertice = 10; 12
patamar.1.vertice = 10; 0
patamar.2.nome = p2
patamar.2.cota = 1
patamar.2.vertice = 4; 8
patamar.2.vertice = 4; 20
patamar.2.vertice = 14; 20
patamar.2.vertice = 14; 8
";

fn guardar_ultimo(texto: String) {
    if let Ok(mut guarda) = ULTIMO.lock() {
        *guarda = texto;
    }
}

fn ler_ultimo() -> String {
    match ULTIMO.lock() {
        Ok(guarda) => guarda.as_str().to_owned(),
        Err(_) => "TRS_SONDA lock envenenado".to_owned(),
    }
}

fn evento(texto: String) {
    if let Ok(mut guarda) = EVENTOS.lock() {
        guarda.push(texto);
    }
}

fn tirar_eventos() -> Vec<String> {
    match EVENTOS.lock() {
        Ok(mut guarda) => std::mem::take(&mut *guarda),
        Err(_) => vec!["TRS_SONDA lock envenenado".to_owned()],
    }
}

fn escolhidos() -> Vec<Handle> {
    match ESCOLHIDOS.lock() {
        Ok(guarda) => guarda.clone(),
        Err(_) => Vec::new(),
    }
}

fn limpa_escolhidos() {
    if let Ok(mut guarda) = ESCOLHIDOS.lock() {
        guarda.clear();
    }
}

fn acrescenta_escolhido(handle: Handle) {
    if let Ok(mut guarda) = ESCOLHIDOS.lock() {
        guarda.push(handle);
    }
}

/// Handles em hexadecimal, separados por vírgula (o formato que a automação aceita).
fn valores(handles: &[Handle]) -> String {
    handles
        .iter()
        .map(|h| format!("{:X}", h.value()))
        .collect::<Vec<_>>()
        .join(",")
}

/// Texto do campo `texto` da janela, ou o valor bruto se vier de outro tipo.
fn texto_do_mapa(mapa: &HashMap<String, DialogValue>) -> String {
    match mapa.get("texto") {
        Some(DialogValue::Text(t)) => t.clone(),
        outro => format!("TRS_SONDA cava sem texto: {outro:?}"),
    }
}

/// Janela com um único campo de texto, `texto`.
fn janela_texto() -> DialogDef {
    DialogDef::new("Sonda cava").with_row(DialogRow::single(DialogControl::Text {
        id: "texto".into(),
        label: "Texto".into(),
        default: "x".into(),
    }))
}

/// Nome curto do tipo da entidade, para as linhas `TRS_SONDA`.
fn nome_tipo(entidade: &EntityType) -> &'static str {
    match entidade {
        EntityType::Line(_) => "Line",
        EntityType::LwPolyline(_) => "LwPolyline",
        EntityType::Polyline2D(_) => "Polyline2D",
        EntityType::Polyline3D(_) => "Polyline3D",
        EntityType::Polyline(_) => "Polyline",
        EntityType::Face3D(_) => "Face3D",
        EntityType::Text(_) => "Text",
        EntityType::Hatch(_) => "Hatch",
        EntityType::Extended(_) => "Extended",
        _ => "outro",
    }
}

// ---------------------------------------------------------------------------------------------
// S1a: janela -> Dispatch -> escolha de objeto -> Dispatch.
// ---------------------------------------------------------------------------------------------

/// Passo 1 da S1a: janela modal. Ao enviar, passa para `TRS_SONDA_CAVA_PICK`.
#[derive(Debug)]
struct CavaJanela;

impl InteractiveCommand for CavaJanela {
    fn prompt(&self) -> String {
        "TRS_SONDA_CAVA_JANELA".into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(janela_texto())
    }

    fn on_dialog_response(&mut self, response: DialogResponse) -> CommandStep {
        match response {
            DialogResponse::Submitted(mapa) => {
                guardar_ultimo(texto_do_mapa(&mapa));
                CommandStep::Dispatch("TRS_SONDA_CAVA_PICK".into())
            }
            DialogResponse::Cancelled => {
                guardar_ultimo("TRS_SONDA cava janela cancelada".to_owned());
                CommandStep::Dispatch("TRS_SONDA_CAVA_ECO".into())
            }
        }
    }
}

/// Escolhe dois objetos. Cada clique vai para `ESCOLHIDOS`; o segundo encerra por `Dispatch`.
#[derive(Debug)]
struct PegaDois;

impl InteractiveCommand for PegaDois {
    fn prompt(&self) -> String {
        format!("clique o contorno {} de 2", escolhidos().len() + 1)
    }

    fn on_point(&mut self, pt: [f64; 3]) -> CommandStep {
        evento(format!("PegaDois.on_point pt={pt:?} -> NeedPoint"));
        CommandStep::NeedPoint
    }

    fn on_enter(&mut self) -> CommandStep {
        evento("PegaDois.on_enter -> NeedPoint".to_owned());
        CommandStep::NeedPoint
    }

    fn needs_object_pick(&self) -> bool {
        true
    }

    fn on_object_pick(&mut self, handle: Handle, pt: [f64; 3]) -> CommandStep {
        acrescenta_escolhido(handle);
        let quantos = escolhidos().len();
        evento(format!(
            "PegaDois.on_object_pick handle={:X} pt={pt:?} total={quantos}",
            handle.value()
        ));
        if quantos < 2 {
            CommandStep::NeedPoint
        } else {
            CommandStep::Dispatch("TRS_SONDA_CAVA_FIM".into())
        }
    }
}

// ---------------------------------------------------------------------------------------------
// S1b: janela e escolha num comando só.
// ---------------------------------------------------------------------------------------------

/// Um comando só: a janela na primeira vez; depois do envio, escolha de objetos.
#[derive(Debug)]
struct Tudo {
    dialogo_aberto: bool,
}

impl InteractiveCommand for Tudo {
    fn prompt(&self) -> String {
        if self.dialogo_aberto {
            "janela aberta".into()
        } else {
            format!("clique o contorno {} de 2", escolhidos().len() + 1)
        }
    }

    fn on_point(&mut self, pt: [f64; 3]) -> CommandStep {
        evento(format!("Tudo.on_point pt={pt:?} -> NeedPoint"));
        CommandStep::NeedPoint
    }

    fn needs_object_pick(&self) -> bool {
        !self.dialogo_aberto
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        if self.dialogo_aberto {
            Some(janela_texto())
        } else {
            None
        }
    }

    fn on_dialog_response(&mut self, response: DialogResponse) -> CommandStep {
        self.dialogo_aberto = false;
        match response {
            DialogResponse::Submitted(mapa) => {
                evento(format!(
                    "Tudo.on_dialog_response Submitted {} -> NeedPoint",
                    texto_do_mapa(&mapa)
                ));
                CommandStep::NeedPoint
            }
            DialogResponse::Cancelled => {
                evento("Tudo.on_dialog_response Cancelled -> Cancel".to_owned());
                CommandStep::Cancel
            }
        }
    }

    fn on_object_pick(&mut self, handle: Handle, pt: [f64; 3]) -> CommandStep {
        acrescenta_escolhido(handle);
        let quantos = escolhidos().len();
        evento(format!(
            "Tudo.on_object_pick handle={:X} pt={pt:?} total={quantos}",
            handle.value()
        ));
        if quantos < 2 {
            CommandStep::NeedPoint
        } else {
            CommandStep::Dispatch("TRS_SONDA_CAVA_FIM".into())
        }
    }
}

// ---------------------------------------------------------------------------------------------
// S4: seleção de linhas.
// ---------------------------------------------------------------------------------------------

/// Coleta por seleção. Cada `on_selection_complete` é registrado com o que recebeu; o `enter`
/// encerra com `Dispatch` para o `TRS_SONDA_CAVA_FIM`.
#[derive(Debug)]
struct Linhas;

impl InteractiveCommand for Linhas {
    fn prompt(&self) -> String {
        "selecione as linhas".into()
    }

    fn on_point(&mut self, pt: [f64; 3]) -> CommandStep {
        evento(format!("Linhas.on_point pt={pt:?} -> NeedPoint"));
        CommandStep::NeedPoint
    }

    fn is_selection_gathering(&self) -> bool {
        true
    }

    fn accepts_drag_selection(&self) -> bool {
        true
    }

    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CommandStep {
        evento(format!(
            "Linhas.on_selection_complete n={} handles=[{}] -> NeedPoint",
            handles.len(),
            valores(&handles)
        ));
        CommandStep::NeedPoint
    }

    fn on_enter(&mut self) -> CommandStep {
        CommandStep::Dispatch("TRS_SONDA_CAVA_FIM".into())
    }
}

// ---------------------------------------------------------------------------------------------
// Comandos de apoio.
// ---------------------------------------------------------------------------------------------

/// Imprime o que os callbacks registraram e o tipo de cada handle escolhido.
fn sonda_fim(host: &mut dyn HostApi) {
    for linha in tirar_eventos() {
        host.push_info(&format!("TRS_SONDA cava evento: {linha}"));
    }
    let lidos = escolhidos();
    for handle in &lidos {
        let tipo = match host
            .document()
            .entities()
            .find(|e| e.common().handle == *handle)
        {
            Some(entidade) => nome_tipo(entidade).to_owned(),
            None => "nao_encontrada".to_owned(),
        };
        host.push_info(&format!(
            "TRS_SONDA cava FIM handle={:X} tipo={tipo}",
            handle.value()
        ));
    }
    host.push_info(&format!("TRS_SONDA cava FIM escolhidos={}", lidos.len()));
    limpa_escolhidos();
}

/// Cria as entidades de teste da S2 e da S4: (a) LwPolyline fechada, (b) aberta, (c) Polyline3D
/// fechada, (d1..d3) três linhas, (e) Polyline2D. Imprime cada handle em hexadecimal.
fn sonda_cria(host: &mut dyn HostApi) {
    let mut a = LwPolyline::from_points(vec![
        Vector2::new(0.0, 0.0),
        Vector2::new(10.0, 0.0),
        Vector2::new(10.0, 10.0),
        Vector2::new(0.0, 10.0),
    ]);
    a.is_closed = true;
    a.elevation = 95.0;
    if let Some(vertice) = a.vertices.get_mut(0) {
        vertice.bulge = 1.0;
    }
    if let Some(vertice) = a.vertices.get_mut(2) {
        vertice.bulge = -0.5;
    }
    let mut b = LwPolyline::from_points(vec![
        Vector2::new(0.0, 20.0),
        Vector2::new(10.0, 20.0),
        Vector2::new(20.0, 25.0),
    ]);
    b.elevation = 95.0;
    let mut c = Polyline3D::from_points(vec![
        v3(0.0, 0.0, 0.0),
        v3(10.0, 0.0, 0.0),
        v3(10.0, 10.0, 5.0),
    ]);
    c.flags.closed = true;
    let mut e = Polyline2D::new();
    e.elevation = 95.0;
    for (x, y, bulge) in [(0.0, 30.0, 0.0), (10.0, 30.0, 0.5), (10.0, 40.0, 0.0)] {
        let mut vertice = Vertex2D::new(v3(x, y, 95.0));
        vertice.bulge = bulge;
        e.add_vertex(vertice);
    }
    let itens: Vec<(&str, EntityType)> = vec![
        ("(a) LwPolyline fechada", EntityType::LwPolyline(a)),
        ("(b) LwPolyline aberta", EntityType::LwPolyline(b)),
        ("(c) Polyline3D fechada", EntityType::Polyline3D(c)),
        (
            "(d1) Line",
            EntityType::Line(Line::from_points(v3(0.0, 50.0, 0.0), v3(10.0, 50.0, 0.0))),
        ),
        (
            "(d2) Line",
            EntityType::Line(Line::from_points(v3(0.0, 55.0, 0.0), v3(10.0, 55.0, 0.0))),
        ),
        (
            "(d3) Line",
            EntityType::Line(Line::from_points(v3(0.0, 60.0, 0.0), v3(10.0, 60.0, 0.0))),
        ),
        ("(e) Polyline2D", EntityType::Polyline2D(e)),
    ];
    let (nomes, entidades): (Vec<&str>, Vec<EntityType>) = itens.into_iter().unzip();
    let handles = host.add_entities(entidades);
    for (indice, nome) in nomes.iter().enumerate() {
        let texto = match handles.get(indice) {
            Some(h) => format!("{:X}", h.value()),
            None => "NULL".to_owned(),
        };
        host.push_info(&format!("TRS_SONDA cava CRIA {nome} handle={texto}"));
    }
    host.push_info(&format!(
        "TRS_SONDA cava CRIA criadas={} de {}",
        handles.len(),
        nomes.len()
    ));
}

/// Vértice 3D a partir de coordenadas.
/// Cria as entidades do roteiro F1 a F7 da D2 (`TRS_SONDA_CAVA_D2CRIA`): duas LwPolyline fechadas
/// (20x10 com elevação -5 e 6x4 em (40,40) com elevação -2) e uma Line. Imprime os handles.
fn sonda_d2_cria(host: &mut dyn HostApi) {
    let mut p1 = LwPolyline::from_points(vec![
        Vector2::new(0.0, 0.0),
        Vector2::new(20.0, 0.0),
        Vector2::new(20.0, 10.0),
        Vector2::new(0.0, 10.0),
    ]);
    p1.is_closed = true;
    p1.elevation = -5.0;
    let mut p2 = LwPolyline::from_points(vec![
        Vector2::new(40.0, 40.0),
        Vector2::new(46.0, 40.0),
        Vector2::new(46.0, 44.0),
        Vector2::new(40.0, 44.0),
    ]);
    p2.is_closed = true;
    p2.elevation = -2.0;
    let reta = Line::from_points(v3(0.0, 50.0, 0.0), v3(10.0, 50.0, 0.0));
    let itens: Vec<(&str, EntityType)> = vec![
        ("P1 LwPolyline 20x10", EntityType::LwPolyline(p1)),
        ("P2 LwPolyline 6x4", EntityType::LwPolyline(p2)),
        ("L1 Line", EntityType::Line(reta)),
    ];
    let (nomes, entidades): (Vec<&str>, Vec<EntityType>) = itens.into_iter().unzip();
    let handles = host.add_entities(entidades);
    for (indice, nome) in nomes.iter().enumerate() {
        let texto = match handles.get(indice) {
            Some(h) => format!("{:X}", h.value()),
            None => "NULL".to_owned(),
        };
        host.push_info(&format!("TRS_SONDA cava D2CRIA {nome} handle={texto}"));
    }
    host.push_info(&format!(
        "TRS_SONDA cava D2CRIA criadas={} de {}",
        handles.len(),
        nomes.len()
    ));
}

fn v3(x: f64, y: f64, z: f64) -> Vector3 {
    Vector3::new(x, y, z)
}

/// Linhas `TRS_SONDA` sobre a polilinha (ou outra entidade) de um handle da seleção.
fn descreve(entidade: &EntityType) -> Vec<String> {
    match entidade {
        EntityType::LwPolyline(p) => {
            let mut linhas = vec![format!(
                "tipo=LwPolyline fechada={} (campo is_closed) elevacao={:.6} vertices={}",
                p.is_closed,
                p.elevation,
                p.vertices.len()
            )];
            for (i, v) in p.vertices.iter().enumerate() {
                linhas.push(format!(
                    "v{i} x={:.6} y={:.6} bulge={:.6}",
                    v.location.x, v.location.y, v.bulge
                ));
            }
            linhas
        }
        EntityType::Polyline2D(p) => {
            let mut linhas = vec![format!(
                "tipo=Polyline2D fechada={} (metodo is_closed) elevacao={:.6} vertices={}",
                p.is_closed(),
                p.elevation,
                p.vertices.len()
            )];
            for (i, v) in p.vertices.iter().enumerate() {
                linhas.push(format!(
                    "v{i} x={:.6} y={:.6} z={:.6} bulge={:.6}",
                    v.location.x, v.location.y, v.location.z, v.bulge
                ));
            }
            linhas
        }
        EntityType::Polyline3D(p) => {
            let mut linhas = vec![format!(
                "tipo=Polyline3D fechada={} (metodo is_closed) sem_elevacao vertices={}",
                p.is_closed(),
                p.vertices.len()
            )];
            for (i, v) in p.vertices.iter().enumerate() {
                linhas.push(format!(
                    "v{i} x={:.6} y={:.6} z={:.6} bulge=sem_campo",
                    v.position.x, v.position.y, v.position.z
                ));
            }
            linhas
        }
        outro => vec![format!("tipo={}", nome_tipo(outro))],
    }
}

/// S2: lê a seleção (`host.selection()`) e descreve cada entidade.
fn sonda_poli(host: &mut dyn HostApi) {
    let selecao = host.selection();
    host.push_info(&format!(
        "TRS_SONDA cava POLI selecao=[{}] n={}",
        valores(&selecao),
        selecao.len()
    ));
    for handle in selecao {
        let linhas: Vec<String> = match host
            .document()
            .entities()
            .find(|e| e.common().handle == handle)
        {
            Some(entidade) => descreve(entidade),
            None => vec!["nao_encontrada".to_owned()],
        };
        for linha in linhas {
            host.push_info(&format!(
                "TRS_SONDA cava POLI handle={:X} {linha}",
                handle.value()
            ));
        }
    }
}

// ---------------------------------------------------------------------------------------------
// S3: superfície no desenho.
// ---------------------------------------------------------------------------------------------

/// Carimbo com a hora atual, como no comando `cava`.
fn carimbo_agora() -> Carimbo {
    let segundos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Carimbo::de_segundos_unix(segundos)
}

/// Texto da definição de cada caso da S3, pelo nome.
fn texto_do_caso(nome: &str) -> Option<&'static str> {
    match nome {
        "C1" => Some(C1_TEXTO),
        "P6" => Some(P6_TEXTO),
        _ => None,
    }
}

/// Quantas superfícies com esse nome `listar_objetos_nativos` vê no desenho.
fn conta_superficies(host: &dyn HostApi, nome: &str) -> usize {
    listar_objetos_nativos(host.document())
        .superficies
        .iter()
        .filter(|s| s.as_str() == nome)
        .count()
}

/// Handle AECC da superfície de nome `nome`, se existir no desenho.
fn handle_superficie(host: &dyn HostApi, nome: &str) -> Option<Handle> {
    for entidade in host.document().entities() {
        let EntityType::Extended(ext) = entidade else {
            continue;
        };
        let ExtendedEntityData::Arch(arch) = &ext.data else {
            continue;
        };
        if matches!(arch.civil_kind(), Some(CivilKind::TinSurface))
            && arch.surface_name().is_some_and(|n| n.trim() == nome)
        {
            return Some(ext.common.handle);
        }
    }
    None
}

/// Grava `conteudo` numa pasta temporária e devolve o caminho.
fn grava_temporario(host: &mut dyn HostApi, nome: &str, conteudo: &str) -> Option<PathBuf> {
    let caminho = std::env::temp_dir().join(nome);
    match std::fs::write(&caminho, conteudo) {
        Ok(()) => Some(caminho),
        Err(erro) => {
            host.push_error(&format!(
                "TRS_SONDA cava gravar {}: {erro}",
                caminho.display()
            ));
            None
        }
    }
}

/// Roda `LANDXMLIMPORT` por `run_command` e conta as superfícies `nome` antes e depois.
fn importa(host: &mut dyn HostApi, rotulo: &str, caminho: &Path, nome: &str) {
    let antes = conta_superficies(host, nome);
    let linha = match linha_do_import(caminho) {
        Ok(linha) => linha,
        Err(motivo) => {
            host.push_error(&format!("TRS_SONDA cava {rotulo} linha: {motivo}"));
            return;
        }
    };
    let inicio = Instant::now();
    let resultado = host.run_command(CommandRequest::Run { line: linha });
    let gasto = inicio.elapsed().as_secs_f64();
    match resultado {
        Ok(saida) => {
            let esperando = saida.status == "waiting_input";
            host.push_info(&format!(
                "TRS_SONDA cava {rotulo} run status={} esperando={esperando} erro={:?} tempo={gasto:.3} s",
                saida.status, saida.error
            ));
            if esperando {
                let cancelado = host.run_command(CommandRequest::Cancel);
                host.push_info(&format!(
                    "TRS_SONDA cava {rotulo} cancel_ok={}",
                    cancelado.is_ok()
                ));
            }
        }
        Err(motivo) => host.push_info(&format!(
            "TRS_SONDA cava {rotulo} run Err={motivo} tempo={gasto:.3} s"
        )),
    }
    let depois = conta_superficies(host, nome);
    host.push_info(&format!(
        "TRS_SONDA cava {rotulo} superficies «{nome}» antes={antes} depois={depois}"
    ));
}

/// S3 em etapas: `TRS_SONDA_CAVA_SUP_<C1|P6>_<1|2|3|4>`. Cada etapa calcula o caso de novo e
/// faz uma coisa só, para o roteiro poder desfazer entre elas.
///   1 = importa a escavação; 2 = importa de novo com o mesmo nome; 3 = remove a superfície AECC
///   pelo handle; 4 = importa o terreno final.
fn sonda_sup(host: &mut dyn HostApi, resto: &str) {
    let Some((nome_caso, etapa)) = resto.split_once('_') else {
        host.push_error("TRS_SONDA cava SUP: use TRS_SONDA_CAVA_SUP_<C1|P6>_<1|2|3|4>");
        return;
    };
    let Some(texto) = texto_do_caso(nome_caso) else {
        host.push_error(&format!(
            "TRS_SONDA cava SUP: caso desconhecido «{nome_caso}»"
        ));
        return;
    };
    let def = match CavaDefinicao::ler(texto, Path::new(".")) {
        Ok(def) => def,
        Err(erro) => {
            host.push_error(&format!(
                "TRS_SONDA cava SUP {nome_caso}: leitura: {}",
                erro.mensagem
            ));
            return;
        }
    };
    let inicio = Instant::now();
    let res: ResultadoCava = match calcular_cava_definicao(&def, PASSO_CONFERENCIA_PADRAO) {
        Ok(res) => res,
        Err(erro) => {
            host.push_error(&format!(
                "TRS_SONDA cava SUP {nome_caso}: calculo: {}",
                erro.mensagem
            ));
            return;
        }
    };
    let juncoes = res.avisos.iter().filter(|a| a.contains("junç")).count();
    host.push_info(&format!(
        "TRS_SONDA cava SUP {nome_caso} calculo tempo={:.3} s avisos={} avisos_juncao={juncoes}",
        inicio.elapsed().as_secs_f64(),
        res.avisos.len()
    ));
    for aviso in &res.avisos {
        host.push_info(&format!("TRS_SONDA cava SUP {nome_caso} aviso: {aviso}"));
    }
    let rotulo = format!("{nome_caso}-{etapa}");
    match etapa {
        "1" | "2" => {
            let xml = match landxml_da_cava(
                res.terreno.origem(),
                "SONDA",
                carimbo_agora(),
                res.cava.escavacao(),
                None,
            ) {
                Ok(xml) => xml.replace("cava - TRSul escavação", NOME_ESC),
                Err(erro) => {
                    host.push_error(&format!(
                        "TRS_SONDA cava {rotulo} landxml: {}",
                        erro.mensagem
                    ));
                    return;
                }
            };
            host.push_info(&format!(
                "TRS_SONDA cava {rotulo} xml_com_nome={}",
                xml.contains(NOME_ESC)
            ));
            if let Some(caminho) =
                grava_temporario(host, &format!("trs_sonda_cava_{rotulo}.xml"), &xml)
            {
                importa(host, &rotulo, &caminho, NOME_ESC);
            }
        }
        "3" => {
            let antes = conta_superficies(host, NOME_ESC);
            match handle_superficie(&*host, NOME_ESC) {
                Some(handle) => {
                    let removida = host.remove_entity(handle);
                    host.push_info(&format!(
                        "TRS_SONDA cava {rotulo} remove handle={:X} ok={removida}",
                        handle.value()
                    ));
                }
                None => host.push_info(&format!(
                    "TRS_SONDA cava {rotulo} superficie AECC «{NOME_ESC}» nao_encontrada"
                )),
            }
            let depois = conta_superficies(host, NOME_ESC);
            host.push_info(&format!(
                "TRS_SONDA cava {rotulo} superficies «{NOME_ESC}» antes={antes} depois={depois}"
            ));
        }
        "4" => {
            let inicio = Instant::now();
            let (terreno_final, _avisos) = match terreno_final_da_cava(&res.terreno, &res.cava) {
                Ok(par) => par,
                Err(erro) => {
                    host.push_error(&format!(
                        "TRS_SONDA cava {rotulo} colagem: {}",
                        erro.mensagem
                    ));
                    return;
                }
            };
            host.push_info(&format!(
                "TRS_SONDA cava {rotulo} colagem tempo={:.3} s triangulos={}",
                inicio.elapsed().as_secs_f64(),
                terreno_final.numero_de_triangulos()
            ));
            let exportacao = Exportacao {
                origem: res.terreno.origem(),
                projeto: "SONDA",
                carimbo: carimbo_agora(),
                superficies: vec![SuperficieExportada {
                    nome: NOME_TF,
                    tin: &terreno_final,
                }],
                alinhamentos: Vec::new(),
            };
            match escrever(&exportacao) {
                Ok(xml) => {
                    if let Some(caminho) =
                        grava_temporario(host, &format!("trs_sonda_cava_{rotulo}.xml"), &xml)
                    {
                        importa(host, &rotulo, &caminho, NOME_TF);
                    }
                }
                Err(erro) => {
                    host.push_error(&format!("TRS_SONDA cava {rotulo} escrever: {erro}"));
                }
            }
        }
        _ => host.push_error(&format!("TRS_SONDA cava SUP: etapa desconhecida «{etapa}»")),
    }
}

// ---------------------------------------------------------------------------------------------
// D0b: quais malhas normais a base aceita.
// ---------------------------------------------------------------------------------------------

/// Pasta das superfícies recusadas: um LandXML por caso e malha.
const PASTA_RECUSADAS: &str = "/mnt/project-files/cava-parte-d/recusadas";

/// M2: patamar alto (cota -3) com o fundo (cota -8) dentro dele.
const M2_TEXTO: &str = "\
terreno.cota = 0,0
talude.solo = 1,0
passo = 2,0
flecha = 0,05

patamar.1.nome = alto
patamar.1.cota = -3,0
patamar.1.vertice = 0; 0
patamar.1.vertice = 0; 40
patamar.1.vertice = 30; 40
patamar.1.vertice = 30; 0
patamar.2.nome = fundo
patamar.2.cota = -8,0
patamar.2.vertice = 10; 10
patamar.2.vertice = 10; 30
patamar.2.vertice = 20; 30
patamar.2.vertice = 20; 10
";

/// M3: dois patamares vizinhos, com aresta comum (E = 20).
const M3_TEXTO: &str = "\
terreno.cota = 0,0
talude.solo = 1,0
passo = 2,0
flecha = 0,05

patamar.1.nome = a
patamar.1.cota = -5,0
patamar.1.vertice = 0; 0
patamar.1.vertice = 0; 20
patamar.1.vertice = 10; 20
patamar.1.vertice = 10; 0
patamar.2.nome = b
patamar.2.cota = -8,0
patamar.2.vertice = 0; 20
patamar.2.vertice = 0; 40
patamar.2.vertice = 10; 40
patamar.2.vertice = 10; 20
";

/// M4: dois patamares sobrepostos (N 5..15, E 10..30 contra N 0..10, E 0..20).
const M4_TEXTO: &str = "\
terreno.cota = 0,0
talude.solo = 1,0
passo = 2,0
flecha = 0,05

patamar.1.nome = a
patamar.1.cota = -5,0
patamar.1.vertice = 0; 0
patamar.1.vertice = 0; 20
patamar.1.vertice = 10; 20
patamar.1.vertice = 10; 0
patamar.2.nome = b
patamar.2.cota = -7,0
patamar.2.vertice = 5; 10
patamar.2.vertice = 5; 30
patamar.2.vertice = 15; 30
patamar.2.vertice = 15; 10
";

/// M5: um patamar em L (reentrante).
const M5_TEXTO: &str = "\
terreno.cota = 0,0
talude.solo = 1,0
passo = 2,0
flecha = 0,05

patamar.1.nome = L
patamar.1.cota = -5,0
patamar.1.vertice = 0; 0
patamar.1.vertice = 0; 20
patamar.1.vertice = 10; 20
patamar.1.vertice = 10; 10
patamar.1.vertice = 20; 10
patamar.1.vertice = 20; 0
";

/// M6: M1 com cota -12, rocha em -6, taludes e bermas em solo e em rocha.
const M6_TEXTO: &str = "\
terreno.cota = 0,0
rocha.cota = -6,0
talude.solo = 1,0
talude.rocha = 0,25
berma.solo.altura = 4,0
berma.solo.largura = 2,0
berma.rocha.altura = 4,0
berma.rocha.largura = 1,0
passo = 2,0
flecha = 0,05

patamar.1.nome = cava
patamar.1.cota = -12,0
patamar.1.vertice = 0; 0
patamar.1.vertice = 0; 20
patamar.1.vertice = 10; 20
patamar.1.vertice = 10; 0
";

/// M7: M2 com flecha 0,0005 e passo 0,5.
const M7_TEXTO: &str = "\
terreno.cota = 0,0
talude.solo = 1,0
passo = 0,5
flecha = 0,0005

patamar.1.nome = alto
patamar.1.cota = -3,0
patamar.1.vertice = 0; 0
patamar.1.vertice = 0; 40
patamar.1.vertice = 30; 40
patamar.1.vertice = 30; 0
patamar.2.nome = fundo
patamar.2.cota = -8,0
patamar.2.vertice = 10; 10
patamar.2.vertice = 10; 30
patamar.2.vertice = 20; 30
patamar.2.vertice = 20; 10
";

/// M8: M4 com regularização 0,10 nos dois patamares.
const M8_TEXTO: &str = "\
terreno.cota = 0,0
talude.solo = 1,0
passo = 2,0
flecha = 0,05

patamar.1.nome = a
patamar.1.cota = -5,0
patamar.1.regularizacao = 0,10
patamar.1.vertice = 0; 0
patamar.1.vertice = 0; 20
patamar.1.vertice = 10; 20
patamar.1.vertice = 10; 0
patamar.2.nome = b
patamar.2.cota = -7,0
patamar.2.regularizacao = 0,10
patamar.2.vertice = 5; 10
patamar.2.vertice = 5; 30
patamar.2.vertice = 15; 30
patamar.2.vertice = 15; 10
";

/// M9: P6 da D0 com flecha 0,05 (a D0 usou 0,0005).
const M9_TEXTO: &str = "\
terreno.cota = 5
rocha.cota = 1,5
talude.solo = 1
talude.rocha = 0,25
largura_transicao = 0,5
passo = 2
flecha = 0,05

patamar.1.nome = p1
patamar.1.cota = 0
patamar.1.vertice = 0; 0
patamar.1.vertice = 0; 12
patamar.1.vertice = 10; 12
patamar.1.vertice = 10; 0
patamar.2.nome = p2
patamar.2.cota = 1
patamar.2.vertice = 4; 8
patamar.2.vertice = 4; 20
patamar.2.vertice = 14; 20
patamar.2.vertice = 14; 8
";

/// Texto da cava de cada caso da D0b, pelo nome.
fn texto_do_caso_malha(nome: &str) -> Option<&'static str> {
    match nome {
        "M1" => Some(C1_TEXTO),
        "M2" => Some(M2_TEXTO),
        "M3" => Some(M3_TEXTO),
        "M4" => Some(M4_TEXTO),
        "M5" => Some(M5_TEXTO),
        "M6" => Some(M6_TEXTO),
        "M7" => Some(M7_TEXTO),
        "M8" => Some(M8_TEXTO),
        "M9" => Some(M9_TEXTO),
        "P6" => Some(P6_TEXTO),
        _ => None,
    }
}

/// Calcula a cava do caso e imprime o nº de triângulos da escavação, todos os avisos e a contagem
/// de avisos de junção.
fn calcula_caso(host: &mut dyn HostApi, caso: &str) -> Option<ResultadoCava> {
    let Some(texto) = texto_do_caso_malha(caso) else {
        host.push_error(&format!("TRS_SONDA cava MALHA: caso desconhecido «{caso}»"));
        return None;
    };
    let def = match CavaDefinicao::ler(texto, Path::new(".")) {
        Ok(def) => def,
        Err(erro) => {
            host.push_error(&format!("TRS_SONDA cava {caso} leitura: {}", erro.mensagem));
            return None;
        }
    };
    let inicio = Instant::now();
    let res = match calcular_cava_definicao(&def, PASSO_CONFERENCIA_PADRAO) {
        Ok(res) => res,
        Err(erro) => {
            host.push_error(&format!("TRS_SONDA cava {caso} calculo: {}", erro.mensagem));
            return None;
        }
    };
    let juncoes = res.avisos.iter().filter(|a| a.contains("junç")).count();
    host.push_info(&format!(
        "TRS_SONDA cava {caso} calculo tempo={:.3} s triangulos_escavacao={} avisos={} avisos_juncao={juncoes}",
        inicio.elapsed().as_secs_f64(),
        res.cava.escavacao().numero_de_triangulos(),
        res.avisos.len()
    ));
    for aviso in &res.avisos {
        host.push_info(&format!("TRS_SONDA cava {caso} aviso: {aviso}"));
    }
    Some(res)
}

/// LandXML de uma malha da cava: a escavação (`tf` falso) ou o terreno final. Devolve o XML e o
/// número de triângulos da malha.
fn xml_da_malha(res: &ResultadoCava, tf: bool) -> Result<(String, usize), String> {
    if tf {
        let (terreno_final, _avisos) =
            terreno_final_da_cava(&res.terreno, &res.cava).map_err(|erro| erro.mensagem)?;
        let exportacao = Exportacao {
            origem: res.terreno.origem(),
            projeto: "SONDA",
            carimbo: carimbo_agora(),
            superficies: vec![SuperficieExportada {
                nome: NOME_TF,
                tin: &terreno_final,
            }],
            alinhamentos: Vec::new(),
        };
        let xml = escrever(&exportacao).map_err(|erro| erro.to_string())?;
        Ok((xml, terreno_final.numero_de_triangulos()))
    } else {
        let xml = landxml_da_cava(
            res.terreno.origem(),
            "SONDA",
            carimbo_agora(),
            res.cava.escavacao(),
            None,
        )
        .map_err(|erro| erro.mensagem)?
        .replace("cava - TRSul escavação", NOME_ESC);
        Ok((xml, res.cava.escavacao().numero_de_triangulos()))
    }
}

/// Roda `LANDXMLIMPORT` com o LandXML e diz se a base aceitou a superfície, com a mensagem de erro
/// inteira. Se recusou, grava o LandXML em `PASTA_RECUSADAS/<arquivo>.xml`.
fn importa_malha(host: &mut dyn HostApi, rotulo: &str, xml: &str, nome: &str, arquivo: &str) {
    let Some(caminho) = grava_temporario(host, &format!("trs_sonda_malha_{rotulo}.xml"), xml)
    else {
        return;
    };
    let linha = match linha_do_import(&caminho) {
        Ok(linha) => linha,
        Err(motivo) => {
            host.push_error(&format!("TRS_SONDA cava {rotulo} linha: {motivo}"));
            return;
        }
    };
    let antes = conta_superficies(host, nome);
    let inicio = Instant::now();
    let (status, erro) = match host.run_command(CommandRequest::Run { line: linha }) {
        Ok(saida) => {
            if saida.status == "waiting_input" {
                let cancelado = host.run_command(CommandRequest::Cancel);
                host.push_info(&format!(
                    "TRS_SONDA cava {rotulo} cancel_ok={}",
                    cancelado.is_ok()
                ));
            }
            (
                saida.status.to_string(),
                saida.error.as_ref().map(|e| e.to_string()),
            )
        }
        Err(motivo) => ("erro_do_host".to_owned(), Some(motivo.to_string())),
    };
    let gasto = inicio.elapsed().as_secs_f64();
    let depois = conta_superficies(host, nome);
    let aceita = status == "completed" && erro.is_none() && depois == antes + 1;
    host.push_info(&format!(
        "TRS_SONDA cava {rotulo} run status={status} tempo={gasto:.3} s"
    ));
    host.push_info(&format!(
        "TRS_SONDA cava {rotulo} erro={}",
        erro.as_deref().unwrap_or("nenhum")
    ));
    host.push_info(&format!(
        "TRS_SONDA cava {rotulo} superficies «{nome}» antes={antes} depois={depois}"
    ));
    if aceita {
        host.push_info(&format!("TRS_SONDA cava {rotulo} RESULTADO: ACEITA"));
        return;
    }
    host.push_info(&format!("TRS_SONDA cava {rotulo} RESULTADO: RECUSADA"));
    let destino = PathBuf::from(PASTA_RECUSADAS).join(format!("{arquivo}.xml"));
    let gravado =
        std::fs::create_dir_all(PASTA_RECUSADAS).and_then(|()| std::fs::write(&destino, xml));
    match gravado {
        Ok(()) => host.push_info(&format!(
            "TRS_SONDA cava {rotulo} recusada gravada em {}",
            destino.display()
        )),
        Err(erro) => host.push_error(&format!(
            "TRS_SONDA cava {rotulo} gravar {}: {erro}",
            destino.display()
        )),
    }
}

/// `TRS_SONDA_CAVA_MALHA_<caso>`: calcula a cava e importa a escavação. Com `_TF` no fim, importa
/// o terreno final, em comando separado.
fn sonda_malha(host: &mut dyn HostApi, resto: &str) {
    let (caso, tf) = match resto.strip_suffix("_TF") {
        Some(caso) => (caso, true),
        None => (resto, false),
    };
    let Some(res) = calcula_caso(host, caso) else {
        return;
    };
    let rotulo = format!("{caso}-{}", if tf { "tf" } else { "esc" });
    let (xml, triangulos) = match xml_da_malha(&res, tf) {
        Ok(par) => par,
        Err(erro) => {
            host.push_error(&format!("TRS_SONDA cava {rotulo} landxml: {erro}"));
            return;
        }
    };
    host.push_info(&format!(
        "TRS_SONDA cava {rotulo} malha triangulos={triangulos}"
    ));
    let (nome, arquivo) = if tf {
        (NOME_TF, format!("{caso}-terreno-final"))
    } else {
        (NOME_ESC, format!("{caso}-escavacao"))
    };
    importa_malha(host, &rotulo, &xml, nome, &arquivo);
}

/// Pontos (N, E, cota) e faces de uma superfície TIN, lidos do próprio LandXML. Faces em base 1,
/// como no XML.
/// Pontos (N, E, cota) e faces (índices base 1) de uma superfície.
type Superficie = (Vec<[f64; 3]>, Vec<[usize; 3]>);

/// Aresta não dirigida: dois índices de ponto (base 1) e as plantas (N, E) das pontas.
type Segmento = (usize, usize, (f64, f64), (f64, f64));

fn le_superficie(xml: &str) -> Result<Superficie, String> {
    let mut pontos = Vec::new();
    let mut faces = Vec::new();
    for linha in xml.lines().map(str::trim) {
        if let Some(resto) = linha.strip_prefix("<P id=") {
            let Some(texto) = resto
                .split_once('>')
                .and_then(|(_, r)| r.split_once("</P>"))
                .map(|(t, _)| t)
            else {
                return Err(format!("ponto sem texto: {linha}"));
            };
            let numeros: Vec<f64> = texto
                .split_whitespace()
                .filter_map(|t| t.parse().ok())
                .collect();
            match numeros.as_slice() {
                [n, e, z] => pontos.push([*n, *e, *z]),
                _ => return Err(format!("ponto com {} números: {linha}", numeros.len())),
            }
        } else if let Some(texto) = linha
            .strip_prefix("<F>")
            .and_then(|r| r.strip_suffix("</F>"))
        {
            let ids: Vec<usize> = texto
                .split_whitespace()
                .filter_map(|t| t.parse().ok())
                .collect();
            match ids.as_slice() {
                [a, b, c] => faces.push([*a, *b, *c]),
                _ => return Err(format!("face com {} índices: {linha}", ids.len())),
            }
        }
    }
    Ok((pontos, faces))
}

/// Diagnóstico da malha. (a) Pontos com a mesma planta e cotas diferentes. (b) Triângulos com área
/// em planta até 1e-9. (c) Arestas dirigidas sem inversa e, entre elas, as que têm um vértice no
/// interior (junção em T). A borda externa é estimada como as arestas sem inversa sem vértice no
/// interior.
fn diagnostico(host: &mut dyn HostApi, rotulo: &str, pontos: &[[f64; 3]], faces: &[[usize; 3]]) {
    host.push_info(&format!(
        "TRS_SONDA cava DIAG {rotulo} pontos={} faces={}",
        pontos.len(),
        faces.len()
    ));

    // (a) pontos com a mesma planta (bits de N e E) e cotas diferentes.
    let mut grupos: BTreeMap<(u64, u64), Vec<(usize, f64)>> = BTreeMap::new();
    for (i, &[n, e, z]) in pontos.iter().enumerate() {
        grupos
            .entry((n.to_bits(), e.to_bits()))
            .or_default()
            .push((i + 1, z));
    }
    let mut pares_a = 0usize;
    let mut exemplos_a = Vec::new();
    for (&(nb, eb), grupo) in &grupos {
        for (k, &(ia, za)) in grupo.iter().enumerate() {
            for &(ib, zb) in grupo.iter().skip(k + 1) {
                if za.to_bits() != zb.to_bits() {
                    pares_a += 1;
                    if exemplos_a.len() < 3 {
                        exemplos_a.push(format!(
                            "P{ia} e P{ib} em ({};{}) com cotas {za} e {zb}",
                            f64::from_bits(nb),
                            f64::from_bits(eb)
                        ));
                    }
                }
            }
        }
    }
    host.push_info(&format!(
        "TRS_SONDA cava DIAG {rotulo} (a) pares com mesma planta e cotas diferentes={pares_a}"
    ));
    for exemplo in &exemplos_a {
        host.push_info(&format!("TRS_SONDA cava DIAG {rotulo} (a) ex: {exemplo}"));
    }

    // (b) triângulos com área em planta até 1e-9.
    let mut finos = 0usize;
    let mut exemplos_b = Vec::new();
    for (k, &[a, b, c]) in faces.iter().enumerate() {
        let (Some(&[ax, ay, _]), Some(&[bx, by, _]), Some(&[cx, cy, _])) = (
            pontos.get(a.wrapping_sub(1)),
            pontos.get(b.wrapping_sub(1)),
            pontos.get(c.wrapping_sub(1)),
        ) else {
            continue;
        };
        let dobro = (bx - ax) * (cy - ay) - (by - ay) * (cx - ax);
        if dobro.abs() / 2.0 <= 1e-9 {
            finos += 1;
            if exemplos_b.len() < 3 {
                exemplos_b.push(format!("F{} ({ax};{ay}) ({bx};{by}) ({cx};{cy})", k + 1));
            }
        }
    }
    host.push_info(&format!(
        "TRS_SONDA cava DIAG {rotulo} (b) triangulos com area em planta <= 1e-9={finos}"
    ));
    for exemplo in &exemplos_b {
        host.push_info(&format!("TRS_SONDA cava DIAG {rotulo} (b) ex: {exemplo}"));
    }

    // (c) arestas dirigidas sem inversa; as que têm um vértice no interior são junção em T.
    let dirigidas: HashSet<(usize, usize)> = faces
        .iter()
        .flat_map(|&[a, b, c]| [(a, b), (b, c), (c, a)])
        .collect();
    let mut sem_inversa: Vec<(usize, usize)> = dirigidas
        .iter()
        .filter(|&&(u, v)| !dirigidas.contains(&(v, u)))
        .copied()
        .collect();
    sem_inversa.sort_unstable();
    let mut arestas_juncao = 0usize;
    let mut juncoes: Vec<String> = Vec::new();
    for &(u, v) in &sem_inversa {
        let (Some(&[un, ue, _]), Some(&[vn, ve, _])) =
            (pontos.get(u.wrapping_sub(1)), pontos.get(v.wrapping_sub(1)))
        else {
            continue;
        };
        let (dx, dy) = (vn - un, ve - ue);
        let len2 = dx * dx + dy * dy;
        if len2 <= 0.0 {
            continue;
        }
        for (w, &[wn, we, wz]) in pontos.iter().enumerate() {
            if w + 1 == u || w + 1 == v {
                continue;
            }
            let (rx, ry) = (wn - un, we - ue);
            let cruz = rx * dy - ry * dx;
            let t = (rx * dx + ry * dy) / len2;
            let distancia = cruz.abs() / len2.sqrt();
            if distancia <= 1e-6 && t > 1e-6 && t < 1.0 - 1e-6 {
                arestas_juncao += 1;
                if juncoes.len() < 10 {
                    juncoes.push(format!(
                        "P{u} ({un};{ue}) -> P{v} ({vn};{ve}) com vertice P{} ({wn};{we};{wz}) no interior",
                        w + 1
                    ));
                }
                break;
            }
        }
    }
    host.push_info(&format!(
        "TRS_SONDA cava DIAG {rotulo} (c) arestas sem inversa={} com vertice no interior (junção em T)={arestas_juncao} borda externa estimada={}",
        sem_inversa.len(),
        sem_inversa.len().saturating_sub(arestas_juncao)
    ));
    for linha in &juncoes {
        host.push_info(&format!("TRS_SONDA cava DIAG {rotulo} (c) T: {linha}"));
    }

    // (d) extra: pares de arestas não dirigidas que se cruzam em planta (interior a interior), sem
    // vértice comum. É o caso que o texto «the triangles overlap» do importador sugere.
    let mut nao_dirigidas: Vec<(usize, usize)> = dirigidas
        .iter()
        .map(|&(u, v)| (u.min(v), u.max(v)))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    nao_dirigidas.sort_unstable();
    let mut segmentos: Vec<Segmento> = Vec::new();
    for (u, v) in nao_dirigidas {
        if let (Some(&[un, ue, _]), Some(&[vn, ve, _])) =
            (pontos.get(u.wrapping_sub(1)), pontos.get(v.wrapping_sub(1)))
        {
            segmentos.push((u, v, (un, ue), (vn, ve)));
        }
    }
    let orientacao = |p: (f64, f64), q: (f64, f64), r: (f64, f64)| {
        (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0)
    };
    let mut cruzamentos = 0usize;
    let mut exemplos_d: Vec<String> = Vec::new();
    for (i, &(a, b, pa, pb)) in segmentos.iter().enumerate() {
        for &(c, d, pc, pd) in segmentos.iter().skip(i + 1) {
            if a == c || a == d || b == c || b == d {
                continue;
            }
            let o1 = orientacao(pa, pb, pc);
            let o2 = orientacao(pa, pb, pd);
            let o3 = orientacao(pc, pd, pa);
            let o4 = orientacao(pc, pd, pb);
            if ((o1 > 0.0 && o2 < 0.0) || (o1 < 0.0 && o2 > 0.0))
                && ((o3 > 0.0 && o4 < 0.0) || (o3 < 0.0 && o4 > 0.0))
            {
                cruzamentos += 1;
                if exemplos_d.len() < 5 {
                    exemplos_d.push(format!(
                        "P{a}-P{b} ({};{})-({};{}) cruza P{c}-P{d} ({};{})-({};{})",
                        pa.0, pa.1, pb.0, pb.1, pc.0, pc.1, pd.0, pd.1
                    ));
                }
            }
        }
    }
    host.push_info(&format!(
        "TRS_SONDA cava DIAG {rotulo} (d) pares de arestas que se cruzam em planta (sem vertice comum)={cruzamentos}"
    ));
    for exemplo in &exemplos_d {
        host.push_info(&format!("TRS_SONDA cava DIAG {rotulo} (d) ex: {exemplo}"));
    }
}

/// `TRS_SONDA_CAVA_DIAG_<caso>_<ESC|TF>`: diagnóstico da malha, sem importar nada.
fn sonda_diag(host: &mut dyn HostApi, resto: &str) {
    let Some((caso, tipo)) = resto.rsplit_once('_') else {
        host.push_error("TRS_SONDA cava DIAG: use TRS_SONDA_CAVA_DIAG_<caso>_<ESC|TF>");
        return;
    };
    if tipo != "ESC" && tipo != "TF" {
        host.push_error(&format!("TRS_SONDA cava DIAG: tipo desconhecido «{tipo}»"));
        return;
    }
    let tf = tipo == "TF";
    let rotulo = format!("{caso}-{}", if tf { "tf" } else { "esc" });
    let Some(res) = calcula_caso(host, caso) else {
        return;
    };
    let xml = match xml_da_malha(&res, tf) {
        Ok((xml, _)) => xml,
        Err(erro) => {
            host.push_error(&format!("TRS_SONDA cava DIAG {rotulo} landxml: {erro}"));
            return;
        }
    };
    match le_superficie(&xml) {
        Ok((pontos, faces)) => diagnostico(host, &rotulo, &pontos, &faces),
        Err(motivo) => host.push_error(&format!("TRS_SONDA cava DIAG {rotulo} leitura: {motivo}")),
    }
}

/// Despacha um comando `TRS_SONDA_CAVA_*`. Devolve `false` se o nome não for dessas sondas.
pub(crate) fn despachar(host: &mut dyn HostApi, cmd: &str) -> bool {
    let maiusculo = cmd.to_ascii_uppercase();
    if let Some(resto) = maiusculo.strip_prefix("TRS_SONDA_CAVA_SUP_") {
        sonda_sup(host, resto);
        return true;
    }
    if let Some(resto) = maiusculo.strip_prefix("TRS_SONDA_CAVA_MALHA_") {
        sonda_malha(host, resto);
        return true;
    }
    if let Some(resto) = maiusculo.strip_prefix("TRS_SONDA_CAVA_DIAG_") {
        sonda_diag(host, resto);
        return true;
    }
    match maiusculo.as_str() {
        "TRS_SONDA_CAVA_D2CRIA" => {
            sonda_d2_cria(host);
            true
        }
        "TRS_SONDA_CAVA_JANELA" => {
            host.start_interactive(Box::new(CavaJanela));
            true
        }
        "TRS_SONDA_CAVA_ECO" => {
            host.push_info(&format!("TRS_SONDA cava eco: {}", ler_ultimo()));
            true
        }
        "TRS_SONDA_CAVA_PICK" => {
            limpa_escolhidos();
            host.start_interactive(Box::new(PegaDois));
            true
        }
        "TRS_SONDA_CAVA_TUDO" => {
            limpa_escolhidos();
            host.start_interactive(Box::new(Tudo {
                dialogo_aberto: true,
            }));
            true
        }
        "TRS_SONDA_CAVA_LINHAS" => {
            host.start_interactive(Box::new(Linhas));
            true
        }
        "TRS_SONDA_CAVA_FIM" => {
            sonda_fim(host);
            true
        }
        "TRS_SONDA_CAVA_CRIA" => {
            sonda_cria(host);
            true
        }
        "TRS_SONDA_CAVA_POLI" => {
            sonda_poli(host);
            true
        }
        _ => false,
    }
}

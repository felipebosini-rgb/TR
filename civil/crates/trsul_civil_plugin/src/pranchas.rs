//! Comando `TRS_PRANCHAS` (Parte 3): gera pranchas de planta+perfil (`TRS-PP-*`) e de seções
//! transversais (`TRS-SE-*`), com carimbo isolado e exportação PDF via `-PUBLISH`.
//! `TRS_PRANCHAS_EXECUTAR` é o comando interno disparado pela janela.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

use civil_alinhamento::{Eixo, PontoNoEixo};
use civil_base::{Estaca, tol};
use civil_cli::formato::fixo;
use civil_cli::{CorredorDoProjeto, ErroCli, corredor_do_projeto_com, estaca_texto};
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue};
use ocs_plugin_api::host::document::entities::{Line, LwPolyline, Text, Viewport};
use ocs_plugin_api::host::document::objects::ObjectType;
use ocs_plugin_api::host::document::types::{Vector2, Vector3};
use ocs_plugin_api::host::{
    CommandRequest, CommandStep, EntityType, ExtendedDataRecord, Handle, HostApi,
    InteractiveCommand, LayerConfig, TableOperation, XDataValue,
};

use crate::canal::avisos;
use crate::canal_escrita::APP_XDATA;
use crate::csv_saida::caminho_do_desenho;
use crate::desenho_canal::{Forma, Peca, medida_celula_secao, pecas_das_secoes};
use crate::desenho_eixo::pontos_do_perfil;
use crate::folhas::{
    CARIMBO_ALTURA_MM, CARIMBO_LARGURA_MM, FAIXA_CARIMBO_MM, FOLGA_PERFIL_M, FormatoFolha,
    GradeSecoes, INTERVALO_PLANTA_PERFIL_MM, MARGEM_ESQUERDA_MM, MARGEM_PADRAO_MM, MAX_FOLHAS,
    RECUO_VIEWPORT_MM, SOBREPOSICAO_PADRAO_M, TrechoFolha, exagero_que_cabe, folhas_de_planta,
    formato, grade_de_secoes,
};
use crate::importar_landxml::{
    CAMADA_PERFIL as CAMADA_PERFIL_IMPORTADO, Guarda, avisar_aecc, guardar, tirar,
};
use crate::projeto::vencido;
use crate::projeto_calculo::{entrada_da_fonte, projeto_para_calcular};
use crate::projeto_dwg::{DICIONARIO, entradas_para_texto, texto_para_entradas};
use crate::projeto_texto::{definir, valor};
use crate::pulso::com_pulso;

/// Comando do usuário.
pub(crate) const COMANDO: &str = "TRS_PRANCHAS";
/// Comando interno disparado após confirmar a janela.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_PRANCHAS_EXECUTAR";
/// Rótulo do grupo de desfazer.
const ROTULO_DESFAZER: &str = "TRSul: pranchas";
/// Nome do XRecord que guarda os parâmetros das pranchas em `TRSUL_CIVIL`.
pub(crate) const XRECORD_PRANCHAS: &str = "PRANCHAS";

/// Camada dos perfis longitudinais das pranchas no espaço do modelo.
pub(crate) const CAMADA_PERFIL: &str = "TRS-PRANCHA-PERFIL";
/// Camada das seções transversais das pranchas no espaço do modelo.
pub(crate) const CAMADA_SECOES: &str = "TRS-PRANCHA-SECOES";
/// Camada da moldura, carimbo e viewports no espaço do papel.
pub(crate) const CAMADA_CARIMBO: &str = "TRS-PRANCHA-CARIMBO";

/// Classes XDATA gerenciadas por `TRS_PRANCHAS` (apagadas ao rodar de novo).
const CLASSES: [&str; 4] = [
    "PRANCHA_PERFIL",
    "PRANCHA_SECOES",
    "PRANCHA_CARIMBO",
    "PRANCHA_VIEWPORT",
];

/// Exagero vertical preferido do perfil (o primeiro de `EXAGEROS_PERFIL`).
const EXAGERO_PERFIL_PADRAO: f64 = 10.0;
/// Folga, em metros de desenho, entre as janelas (áreas que os viewports mostram) de dois perfis
/// seguidos e entre a janela do último perfil e a da 1ª folha de seções. Janela = `view_height`.
const FOLGA_ENTRE_JANELAS_M: f64 = 20.0;
/// Lote de remoção/adição de entidades.
const LOTE: usize = 5000;

/// O que gerar nesta rodada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GerarPranchas {
    Ambas,
    PlantaPerfil,
    Secoes,
}

impl GerarPranchas {
    fn inclui_pp(self) -> bool {
        matches!(self, Self::Ambas | Self::PlantaPerfil)
    }

    fn inclui_secoes(self) -> bool {
        matches!(self, Self::Ambas | Self::Secoes)
    }

    fn indice(self) -> usize {
        match self {
            Self::Ambas => 0,
            Self::PlantaPerfil => 1,
            Self::Secoes => 2,
        }
    }

    fn de_indice(i: usize) -> Self {
        match i {
            1 => Self::PlantaPerfil,
            2 => Self::Secoes,
            _ => Self::Ambas,
        }
    }

    fn texto(self) -> &'static str {
        match self {
            Self::Ambas => "ambas",
            Self::PlantaPerfil => "planta_perfil",
            Self::Secoes => "secoes",
        }
    }

    fn de_texto(s: &str) -> Self {
        let t = s.trim();
        if t.eq_ignore_ascii_case("planta_perfil") {
            Self::PlantaPerfil
        } else if t.eq_ignore_ascii_case("secoes") {
            Self::Secoes
        } else {
            Self::Ambas
        }
    }
}

/// Parâmetros preenchidos na janela de pranchas e persistidos no DWG.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DadosPranchas {
    pub formato: String,
    pub escala_planta: String,
    pub escala_secoes: String,
    pub gerar: GerarPranchas,
    pub obra: String,
    pub titulo: String,
    pub numero: String,
    pub revisao: String,
    pub data: String,
    pub projetista: String,
    pub verificador: String,
    pub gerar_pdf: bool,
}

impl Default for DadosPranchas {
    fn default() -> Self {
        Self {
            formato: "A1".to_owned(),
            escala_planta: "500".to_owned(),
            escala_secoes: "200".to_owned(),
            gerar: GerarPranchas::Ambas,
            obra: String::new(),
            titulo: "Canal de desvio".to_owned(),
            numero: "DES-01".to_owned(),
            revisao: "00".to_owned(),
            data: String::new(),
            projetista: String::new(),
            verificador: String::new(),
            gerar_pdf: true,
        }
    }
}

static PENDENTE_PRANCHAS: Guarda<DadosPranchas> = Mutex::new(None);

/// Lê os padrões gravados no texto do XRecord `PRANCHAS`.
pub(crate) fn padroes(texto: &str) -> DadosPranchas {
    let mut d = DadosPranchas::default();
    if let Some(v) = valor(texto, "formato")
        && v.eq_ignore_ascii_case("A3")
    {
        d.formato = "A3".to_owned();
        d.escala_planta = "1000".to_owned();
    }
    if let Some(v) = valor(texto, "escala_planta")
        && !v.is_empty()
    {
        d.escala_planta = v;
    }
    if let Some(v) = valor(texto, "escala_secoes")
        && !v.is_empty()
    {
        d.escala_secoes = v;
    }
    if let Some(v) = valor(texto, "gerar") {
        d.gerar = GerarPranchas::de_texto(&v);
    }
    if let Some(v) = valor(texto, "carimbo.obra") {
        d.obra = v;
    }
    if let Some(v) = valor(texto, "carimbo.titulo") {
        d.titulo = v;
    }
    if let Some(v) = valor(texto, "carimbo.numero") {
        d.numero = v;
    }
    if let Some(v) = valor(texto, "carimbo.revisao") {
        d.revisao = v;
    }
    if let Some(v) = valor(texto, "carimbo.data") {
        d.data = v;
    }
    if let Some(v) = valor(texto, "carimbo.projetista") {
        d.projetista = v;
    }
    if let Some(v) = valor(texto, "carimbo.verificador") {
        d.verificador = v;
    }
    if let Some(v) = valor(texto, "gerar_pdf") {
        d.gerar_pdf = !v.eq_ignore_ascii_case("nao");
    }
    d
}

/// Serializa `DadosPranchas` para o formato `chave = valor` (esquema 1).
pub(crate) fn para_texto(d: &DadosPranchas, base: &str) -> String {
    let pdf = if d.gerar_pdf { "sim" } else { "nao" };
    let mudancas: [(&str, Option<&str>); 12] = [
        ("formato", Some(d.formato.as_str())),
        ("escala_planta", Some(d.escala_planta.as_str())),
        ("escala_secoes", Some(d.escala_secoes.as_str())),
        ("gerar", Some(d.gerar.texto())),
        ("carimbo.obra", Some(d.obra.as_str())),
        ("carimbo.titulo", Some(d.titulo.as_str())),
        ("carimbo.numero", Some(d.numero.as_str())),
        ("carimbo.revisao", Some(d.revisao.as_str())),
        ("carimbo.data", Some(d.data.as_str())),
        ("carimbo.projetista", Some(d.projetista.as_str())),
        ("carimbo.verificador", Some(d.verificador.as_str())),
        ("gerar_pdf", Some(pdf)),
    ];
    definir(base, &mudancas)
}

fn valor_da_resposta<'a>(
    mapa: &'a HashMap<String, DialogValue>,
    id: &str,
) -> Option<&'a DialogValue> {
    if let Some(v) = mapa.get(id) {
        return Some(v);
    }
    mapa.values().find_map(|v| match v {
        DialogValue::Fields(interno) => interno.get(id),
        _ => None,
    })
}

fn texto_campo(mapa: &HashMap<String, DialogValue>, id: &str) -> String {
    match valor_da_resposta(mapa, id) {
        Some(DialogValue::Text(s)) => s.trim().to_owned(),
        _ => String::new(),
    }
}

pub(crate) fn dados_da_resposta(
    mapa: &HashMap<String, DialogValue>,
) -> Result<DadosPranchas, String> {
    let formato_idx = match valor_da_resposta(mapa, "formato") {
        Some(DialogValue::Choice { index, .. }) => *index,
        _ => 0,
    };
    let gerar_idx = match valor_da_resposta(mapa, "gerar") {
        Some(DialogValue::Choice { index, .. }) => *index,
        _ => 0,
    };
    let gerar_pdf = match valor_da_resposta(mapa, "gerar_pdf") {
        Some(DialogValue::Bool(b)) => *b,
        _ => true,
    };
    let d = DadosPranchas {
        formato: if formato_idx == 1 { "A3" } else { "A1" }.to_owned(),
        escala_planta: texto_campo(mapa, "escala_planta"),
        escala_secoes: texto_campo(mapa, "escala_secoes"),
        gerar: GerarPranchas::de_indice(gerar_idx),
        obra: texto_campo(mapa, "carimbo.obra"),
        titulo: texto_campo(mapa, "carimbo.titulo"),
        numero: texto_campo(mapa, "carimbo.numero"),
        revisao: texto_campo(mapa, "carimbo.revisao"),
        data: texto_campo(mapa, "carimbo.data"),
        projetista: texto_campo(mapa, "carimbo.projetista"),
        verificador: texto_campo(mapa, "carimbo.verificador"),
        gerar_pdf,
    };
    for campo in [
        &d.escala_planta,
        &d.escala_secoes,
        &d.obra,
        &d.titulo,
        &d.numero,
        &d.revisao,
        &d.data,
        &d.projetista,
        &d.verificador,
    ] {
        if campo.chars().any(char::is_control) {
            return Err("os campos não podem conter caracteres de controle".to_owned());
        }
    }
    Ok(d)
}

/// Janela `TRS_PRANCHAS`.
#[derive(Debug)]
pub(crate) struct JanelaPranchas {
    pub(crate) dados: DadosPranchas,
}

impl JanelaPranchas {
    fn dialogo(&self) -> DialogDef {
        let d = &self.dados;
        let formato_idx = usize::from(d.formato.eq_ignore_ascii_case("A3"));
        let carimbo = vec![
            DialogControl::Text {
                id: "carimbo.obra".to_owned(),
                label: "Obra".to_owned(),
                default: d.obra.clone(),
            },
            DialogControl::Text {
                id: "carimbo.titulo".to_owned(),
                label: "Título".to_owned(),
                default: d.titulo.clone(),
            },
            DialogControl::Text {
                id: "carimbo.numero".to_owned(),
                label: "Número do desenho".to_owned(),
                default: d.numero.clone(),
            },
            DialogControl::Text {
                id: "carimbo.revisao".to_owned(),
                label: "Revisão".to_owned(),
                default: d.revisao.clone(),
            },
            DialogControl::Text {
                id: "carimbo.data".to_owned(),
                label: "Data".to_owned(),
                default: d.data.clone(),
            },
            DialogControl::Text {
                id: "carimbo.projetista".to_owned(),
                label: "Projetista".to_owned(),
                default: d.projetista.clone(),
            },
            DialogControl::Text {
                id: "carimbo.verificador".to_owned(),
                label: "Verificador".to_owned(),
                default: d.verificador.clone(),
            },
        ];
        DialogDef::new("TRSul: pranchas")
            .width(640.0)
            .with_row(DialogRow::single(DialogControl::Choice {
                id: "formato".to_owned(),
                label: "Formato".to_owned(),
                options: vec![
                    "A1 (841 × 594 mm)".to_owned(),
                    "A3 (420 × 297 mm)".to_owned(),
                ],
                default_index: formato_idx,
            }))
            .with_row(DialogRow::single(DialogControl::Text {
                id: "escala_planta".to_owned(),
                label: "Escala da planta (1:N)".to_owned(),
                default: d.escala_planta.clone(),
            }))
            .with_row(DialogRow::single(DialogControl::Text {
                id: "escala_secoes".to_owned(),
                label: "Escala das seções (1:N)".to_owned(),
                default: d.escala_secoes.clone(),
            }))
            .with_row(DialogRow::single(DialogControl::Choice {
                id: "gerar".to_owned(),
                label: "O que gerar".to_owned(),
                options: vec![
                    "Planta e perfil + seções".to_owned(),
                    "Só planta e perfil".to_owned(),
                    "Só seções".to_owned(),
                ],
                default_index: d.gerar.indice(),
            }))
            .with_row(DialogRow::single(DialogControl::Fields {
                id: "carimbo".to_owned(),
                title: Some("Dados do carimbo".to_owned()),
                controls: carimbo,
                collapsed: false,
            }))
            .with_row(DialogRow::single(DialogControl::Checkbox {
                id: "gerar_pdf".to_owned(),
                label: "Gerar PDF ao lado do desenho".to_owned(),
                default: d.gerar_pdf,
            }))
    }
}

impl InteractiveCommand for JanelaPranchas {
    fn prompt(&self) -> String {
        COMANDO.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(self.dialogo())
    }

    fn on_dialog_response(&mut self, resposta: DialogResponse) -> CommandStep {
        match resposta {
            DialogResponse::Submitted(mapa) => {
                guardar(&PENDENTE_PRANCHAS, dados_da_resposta(&mapa));
                CommandStep::Dispatch(COMANDO_EXECUTAR.into())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

fn ler_xrecord_pranchas(host: &dyn HostApi) -> String {
    let Ok(entradas) = host.read_xrecord(DICIONARIO, XRECORD_PRANCHAS) else {
        return String::new();
    };
    entradas_para_texto(&entradas).unwrap_or_default()
}

fn gravar_xrecord_pranchas(host: &mut dyn HostApi, texto: &str) -> Result<(), String> {
    let entradas = texto_para_entradas(texto).map_err(|e| e.to_string())?;
    let existe = host
        .list_xrecords(DICIONARIO)
        .map(|nomes| nomes.iter().any(|n| n == XRECORD_PRANCHAS))
        .unwrap_or(false);
    if existe {
        host.update_xrecord(DICIONARIO, XRECORD_PRANCHAS, entradas)?;
    } else {
        host.create_xrecord(DICIONARIO, XRECORD_PRANCHAS, entradas)?;
    }
    Ok(())
}

/// Comando `TRS_PRANCHAS`: lê padrões do XRecord `PRANCHAS` e abre a janela.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    avisar_aecc(host, COMANDO);
    let texto = ler_xrecord_pranchas(host);
    host.start_interactive(Box::new(JanelaPranchas {
        dados: padroes(&texto),
    }));
}

/// Comando interno `TRS_PRANCHAS_EXECUTAR`.
pub(crate) fn executar(host: &mut dyn HostApi) {
    let pendente = match tirar(&PENDENTE_PRANCHAS) {
        Ok(p) => p,
        Err(()) => {
            host.push_error(&format!(
                "{COMANDO}: estado interno envenenado; repita o comando"
            ));
            return;
        }
    };
    let dados = match pendente {
        None => {
            host.push_error(&format!("{COMANDO_EXECUTAR} é interno; use {COMANDO}"));
            return;
        }
        Some((inicio, _)) if vencido(inicio, Instant::now()) => {
            host.push_error(&format!(
                "o pedido de {COMANDO} venceu; rode {COMANDO} de novo"
            ));
            return;
        }
        Some((_, Err(motivo))) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
        Some((_, Ok(dados))) => dados,
    };
    executar_com(host, dados);
}

fn parsear_escala(texto: &str, nome: &str) -> Result<f64, String> {
    let limpo = texto.trim().replace(',', ".");
    let numero = limpo
        .strip_prefix("1:")
        .map_or(limpo.as_str(), str::trim)
        .parse::<f64>()
        .map_err(|_| {
            format!("escala {nome} inválida «{texto}»; informe um número positivo (ex.: 500)")
        })?;
    if !numero.is_finite() || numero <= 0.0 {
        return Err(format!("escala {nome} deve ser maior que zero"));
    }
    Ok(numero)
}

/// Caminho `<pasta>/<stem>-pranchas.pdf` ao lado do DWG.
pub(crate) fn caminho_pdf(dwg: &Path) -> Option<PathBuf> {
    let pasta = dwg.parent().filter(|p| !p.as_os_str().is_empty())?;
    let stem = dwg.file_stem()?;
    let mut nome = OsString::new();
    nome.push(stem);
    nome.push("-pranchas.pdf");
    Some(pasta.join(nome))
}

fn carimbo_xdata(classe: &str) -> ExtendedDataRecord {
    let mut reg = ExtendedDataRecord::new(APP_XDATA);
    reg.add_value(XDataValue::String(classe.into()));
    reg.add_value(XDataValue::Integer16(1));
    reg
}

fn v3(p: [f64; 3]) -> Vector3 {
    Vector3::new(p[0], p[1], p[2])
}

fn entidade_com_dono(
    mut entidade: EntityType,
    camada: &str,
    classe: &str,
    dono: Option<Handle>,
) -> EntityType {
    entidade.common_mut().layer = camada.into();
    if let Some(h) = dono {
        entidade.common_mut().owner_handle = h;
    }
    entidade
        .common_mut()
        .extended_data
        .add_record(carimbo_xdata(classe));
    entidade
}

fn linha_ent(
    a: [f64; 2],
    b: [f64; 2],
    camada: &str,
    classe: &str,
    dono: Option<Handle>,
) -> EntityType {
    let e = EntityType::Line(Line::from_points(
        v3([a[0], a[1], 0.0]),
        v3([b[0], b[1], 0.0]),
    ));
    entidade_com_dono(e, camada, classe, dono)
}

fn retangulo_ent(
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    camada: &str,
    classe: &str,
    dono: Option<Handle>,
) -> EntityType {
    let mut poly = LwPolyline::new();
    poly.add_point(Vector2::new(x0, y0));
    poly.add_point(Vector2::new(x1, y0));
    poly.add_point(Vector2::new(x1, y1));
    poly.add_point(Vector2::new(x0, y1));
    poly.is_closed = true;
    entidade_com_dono(EntityType::LwPolyline(poly), camada, classe, dono)
}

fn texto_ent(
    pos: [f64; 2],
    altura: f64,
    valor_txt: &str,
    camada: &str,
    classe: &str,
    dono: Option<Handle>,
) -> EntityType {
    let mut txt = Text::with_value(valor_txt, v3([pos[0], pos[1], 0.0]));
    txt.height = altura;
    entidade_com_dono(EntityType::Text(txt), camada, classe, dono)
}

fn peca_para_entidade(peca: &Peca) -> EntityType {
    let e = match &peca.forma {
        Forma::Poli3d(pts) => {
            let v: Vec<Vector3> = pts.iter().map(|p| v3(*p)).collect();
            EntityType::Polyline3D(
                ocs_plugin_api::host::document::entities::Polyline3D::from_points(v),
            )
        }
        Forma::Poli2d { pontos, fechada } => {
            let mut poly = LwPolyline::new();
            for p in pontos {
                poly.add_point(Vector2::new(p[0], p[1]));
            }
            poly.is_closed = *fechada;
            EntityType::LwPolyline(poly)
        }
        Forma::Linha(a, b) => EntityType::Line(Line::from_points(v3(*a), v3(*b))),
        Forma::Texto {
            ponto,
            altura,
            rotacao,
            valor: val,
        } => {
            let mut txt = Text::with_value(val.as_str(), v3(*ponto));
            txt.height = *altura;
            txt.rotation = *rotacao;
            EntityType::Text(txt)
        }
        Forma::Face([a, b, c]) => EntityType::Face3D(
            ocs_plugin_api::host::document::entities::Face3D::new(v3(*a), v3(*b), v3(*c), v3(*c)),
        ),
        Forma::Hachura(pts) => {
            use ocs_plugin_api::host::document::entities::{
                BoundaryEdge, BoundaryPath, Hatch, PolylineEdge,
            };
            let vertices: Vec<Vector2> = pts.iter().map(|p| Vector2::new(p[0], p[1])).collect();
            let mut caminho = BoundaryPath::external();
            caminho.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(vertices, true)));
            let mut hachura = Hatch::solid();
            hachura.add_path(caminho);
            EntityType::Hatch(Box::new(hachura))
        }
    };
    entidade_com_dono(e, peca.camada, peca.classe, None)
}

fn deslocar_peca(mut peca: Peca, dx: f64, dy: f64) -> Peca {
    peca.camada = CAMADA_SECOES;
    peca.classe = "PRANCHA_SECOES";
    match &mut peca.forma {
        Forma::Poli3d(pts) => {
            for p in pts {
                p[0] += dx;
                p[1] += dy;
            }
        }
        Forma::Poli2d { pontos, .. } | Forma::Hachura(pontos) => {
            for p in pontos {
                p[0] += dx;
                p[1] += dy;
            }
        }
        Forma::Linha(a, b) => {
            a[0] += dx;
            a[1] += dy;
            b[0] += dx;
            b[1] += dy;
        }
        Forma::Texto { ponto, .. } => {
            ponto[0] += dx;
            ponto[1] += dy;
        }
        Forma::Face([a, b, c]) => {
            for p in [a, b, c] {
                p[0] += dx;
                p[1] += dy;
            }
        }
    }
    peca
}

/// Desenha o carimbo isolado (moldura útil + quadro `180 x 60 mm` no canto inferior direito)
/// no espaço do papel do layout `dono`.
///
/// Mantida isolada para futura substituição por bloco DWG padrão do escritório.
pub(crate) fn desenhar_carimbo(
    fmt: &FormatoFolha,
    d: &DadosPranchas,
    folha_idx: usize,
    total_folhas: usize,
    escala_texto: &str,
    dono: Option<Handle>,
) -> Vec<EntityType> {
    let mut ents = Vec::new();
    let x_ini = MARGEM_ESQUERDA_MM;
    let y_ini = MARGEM_PADRAO_MM;
    let x_fim = x_ini + fmt.util_mm.0;
    let y_fim = y_ini + fmt.util_mm.1;

    // Moldura útil da folha
    ents.push(retangulo_ent(
        x_ini,
        y_ini,
        x_fim,
        y_fim,
        CAMADA_CARIMBO,
        "PRANCHA_CARIMBO",
        dono,
    ));

    // Quadro do carimbo: 180 x 60 mm no canto inferior direito
    let cx0 = x_fim - CARIMBO_LARGURA_MM;
    let cy0 = y_ini;
    let cx1 = x_fim;
    let cy1 = cy0 + CARIMBO_ALTURA_MM;
    ents.push(retangulo_ent(
        cx0,
        cy0,
        cx1,
        cy1,
        CAMADA_CARIMBO,
        "PRANCHA_CARIMBO",
        dono,
    ));

    // Linhas internas do carimbo (4 faixas horizontais de 15 mm)
    for k in 1..4 {
        let y = cy0 + (k as f64) * 15.0;
        ents.push(linha_ent(
            [cx0, y],
            [cx1, y],
            CAMADA_CARIMBO,
            "PRANCHA_CARIMBO",
            dono,
        ));
    }
    // Divisória vertical na faixa inferior
    let x_div = cx0 + 110.0;
    ents.push(linha_ent(
        [x_div, cy0],
        [x_div, cy0 + 30.0],
        CAMADA_CARIMBO,
        "PRANCHA_CARIMBO",
        dono,
    ));

    let pad = 3.0;
    let folha_txt = format!("folha {folha_idx} de {total_folhas}");
    let campos: [([f64; 2], f64, String); 8] = [
        ([cx0 + pad, cy1 - 10.0], 4.0, format!("Obra: {}", d.obra)),
        (
            [cx0 + pad, cy1 - 25.0],
            4.0,
            format!("Título: {}", d.titulo),
        ),
        (
            [cx0 + pad, cy0 + 19.0],
            3.0,
            format!("Projetista: {}  Verif.: {}", d.projetista, d.verificador),
        ),
        (
            [x_div + pad, cy0 + 19.0],
            3.0,
            format!("Rev.: {}  Data: {}", d.revisao, d.data),
        ),
        (
            [cx0 + pad, cy0 + 4.0],
            3.0,
            format!("Desenho: {}  Escala: {escala_texto}", d.numero),
        ),
        ([x_div + pad, cy0 + 4.0], 3.5, folha_txt),
        (
            [x_ini + pad, y_ini + FAIXA_CARIMBO_MM - 10.0],
            3.0,
            format!(
                "Formato {} ({}x{} mm)",
                fmt.nome, fmt.papel_mm.0, fmt.papel_mm.1
            ),
        ),
        ([x_ini + pad, y_ini + 4.0], 2.5, "TRSul Civil".to_owned()),
    ];
    for (pos, alt, txt) in campos {
        ents.push(texto_ent(
            pos,
            alt,
            &txt,
            CAMADA_CARIMBO,
            "PRANCHA_CARIMBO",
            dono,
        ));
    }
    ents
}

struct PerfilModelo {
    centro: [f64; 2],
    entidades: Vec<EntityType>,
    /// Exagero vertical usado (10, 5, 2 ou 1).
    exagero: f64,
    /// `true` quando nem com exagero 1 o quadro cabe na vista.
    cortado: bool,
}

/// Medida de um perfil, antes de desenhar: faixa de cotas, exagero vertical, corte e altura do quadro
/// no modelo, mais os dados do trecho que a montagem usa. `medir_perfil` a calcula uma vez por trecho:
/// a 1ª passagem (faixas dos perfis) e a montagem usam a mesma medida, então não podem divergir.
struct MedidaPerfil {
    est_ini: Estaca,
    est_fim: Estaca,
    cota0: f64,
    cota1: f64,
    greide: Vec<(f64, f64)>,
    terreno: Vec<(f64, f64)>,
    /// Exagero vertical usado (10, 5, 2 ou 1).
    exagero: f64,
    /// `true` quando nem com exagero 1 o quadro cabe na vista.
    cortado: bool,
    /// Altura do quadro no modelo, em metros de desenho: `(cota1 - cota0) · exagero`.
    altura: f64,
}

/// Mede o perfil de um trecho `[estaca_ini, estaca_fim]`: a faixa de cotas, o exagero vertical (o maior
/// que faz o quadro caber em `altura_vista_m`, ver `exagero_que_cabe`) e a altura do quadro. Não depende
/// do centro do quadro e não desenha nada.
fn medir_perfil(
    corredor: &CorredorDoProjeto,
    trecho: &TrechoFolha,
    altura_vista_m: f64,
) -> MedidaPerfil {
    let est_ini = Estaca(corredor.eixo.estaca_inicial().0 + trecho.inicio_m);
    let est_fim = Estaca(corredor.eixo.estaca_inicial().0 + trecho.fim_m);
    let greide = pontos_do_perfil(&corredor.perfil, est_ini, est_fim);

    let mut terreno: Vec<(f64, f64)> = corredor
        .corredor
        .secoes()
        .iter()
        .filter(|s| {
            s.estaca.0 >= est_ini.0 - tol::COMPRIMENTO && s.estaca.0 <= est_fim.0 + tol::COMPRIMENTO
        })
        .filter_map(|s| {
            s.secao
                .terreno()
                .iter()
                .min_by(|a, b| a.x.abs().total_cmp(&b.x.abs()))
                .map(|p| (s.estaca.0, p.y))
        })
        .collect();
    if terreno.is_empty() {
        terreno = greide.clone();
    }

    let cota_min = greide
        .iter()
        .chain(terreno.iter())
        .map(|(_, c)| *c)
        .fold(f64::INFINITY, f64::min);
    let cota_max = greide
        .iter()
        .chain(terreno.iter())
        .map(|(_, c)| *c)
        .fold(f64::NEG_INFINITY, f64::max);

    let cota0 = if cota_min.is_finite() {
        cota_min.floor() - 2.0
    } else {
        0.0
    };
    let cota1 = if cota_max.is_finite() {
        cota_max.ceil() + 2.0
    } else {
        10.0
    };
    let faixa = cota1 - cota0;
    let (exagero, cortado) = match exagero_que_cabe(faixa, altura_vista_m, FOLGA_PERFIL_M) {
        Some(e) => (e, false),
        None => (1.0, true),
    };
    MedidaPerfil {
        est_ini,
        est_fim,
        cota0,
        cota1,
        greide,
        terreno,
        exagero,
        cortado,
        altura: faixa * exagero,
    }
}

/// Desenha o perfil longitudinal de uma medida (`medir_perfil`) no espaço do modelo, na camada
/// `TRS-PRANCHA-PERFIL`, com o centro do quadro em `centro_y`. Não mede nada: exagero e altura vêm da
/// medida, e o desenho é o mesmo que a 1ª passagem usou para as faixas.
fn montar_perfil_folha(
    medida: &MedidaPerfil,
    folha_idx: usize,
    centro_y: f64,
    x_base: f64,
    comprimento_estaca: f64,
) -> PerfilModelo {
    let (est_ini, est_fim) = (medida.est_ini, medida.est_fim);
    let (cota0, cota1) = (medida.cota0, medida.cota1);
    let (exagero, altura) = (medida.exagero, medida.altura);
    let (greide, terreno) = (&medida.greide, &medida.terreno);
    let largura = (est_fim.0 - est_ini.0).max(1.0);
    let y0 = centro_y - altura * 0.5;
    let x0 = x_base;

    let mut entidades = Vec::new();
    // Moldura do perfil
    entidades.push(retangulo_ent(
        x0,
        y0,
        x0 + largura,
        y0 + altura,
        CAMADA_PERFIL,
        "PRANCHA_PERFIL",
        None,
    ));

    // Grade horizontal de cotas (a cada 2 m de cota = 20 m no desenho)
    let mut c = cota0.ceil();
    while c <= cota1 {
        let y = y0 + (c - cota0) * exagero;
        entidades.push(linha_ent(
            [x0, y],
            [x0 + largura, y],
            CAMADA_PERFIL,
            "PRANCHA_PERFIL",
            None,
        ));
        entidades.push(texto_ent(
            [x0 + 1.0, y],
            1.5,
            &fixo(c, 0),
            CAMADA_PERFIL,
            "PRANCHA_PERFIL",
            None,
        ));
        c += 2.0;
    }

    // Grade vertical de estacas (a cada `comprimento_estaca` ou 20 m)
    let passo_est = if comprimento_estaca > 0.0 {
        comprimento_estaca
    } else {
        20.0
    };
    let mut e = (est_ini.0 / passo_est).ceil() * passo_est;
    while e <= est_fim.0 + tol::COMPRIMENTO {
        let x = x0 + (e - est_ini.0);
        entidades.push(linha_ent(
            [x, y0],
            [x, y0 + altura],
            CAMADA_PERFIL,
            "PRANCHA_PERFIL",
            None,
        ));
        entidades.push(texto_ent(
            [x, y0 - 3.0],
            1.5,
            &estaca_texto(Estaca(e), passo_est),
            CAMADA_PERFIL,
            "PRANCHA_PERFIL",
            None,
        ));
        e += passo_est;
    }

    // Terreno no eixo
    if terreno.len() >= 2 {
        let mut poly = LwPolyline::new();
        for (est, cot) in terreno {
            poly.add_point(Vector2::new(
                x0 + (est - est_ini.0),
                y0 + (cot - cota0) * exagero,
            ));
        }
        entidades.push(entidade_com_dono(
            EntityType::LwPolyline(poly),
            CAMADA_PERFIL,
            "PRANCHA_PERFIL",
            None,
        ));
    }

    // Greide do canal
    if greide.len() >= 2 {
        let mut poly = LwPolyline::new();
        for (est, cot) in greide {
            poly.add_point(Vector2::new(
                x0 + (est - est_ini.0),
                y0 + (cot - cota0) * exagero,
            ));
        }
        entidades.push(entidade_com_dono(
            EntityType::LwPolyline(poly),
            CAMADA_PERFIL,
            "PRANCHA_PERFIL",
            None,
        ));
    }

    entidades.push(texto_ent(
        [x0, y0 + altura + 2.0],
        2.5,
        &format!("Perfil Longitudinal - Folha {folha_idx} (exagero vertical {exagero}x)"),
        CAMADA_PERFIL,
        "PRANCHA_PERFIL",
        None,
    ));

    PerfilModelo {
        centro: [x0 + largura * 0.5, y0 + altura * 0.5],
        entidades,
        exagero,
        cortado: medida.cortado,
    }
}

/// Centro de um trecho de eixo (ponto médio de `a` e `b`) e o giro da vista, `-atan2(b - a)`.
/// Com esse giro, o trecho sai horizontal na planta; o modelo gira `+twist`, anti-horário.
fn centro_e_giro(a: [f64; 2], b: [f64; 2]) -> ([f64; 2], f64) {
    let cx = (a[0] + b[0]) * 0.5;
    let cy = (a[1] + b[1]) * 0.5;
    let ang = (b[1] - a[1]).atan2(b[0] - a[0]);
    ([cx, cy], -ang)
}

fn ponto_eixo_e_angulo(corredor: &CorredorDoProjeto, trecho: &TrechoFolha) -> ([f64; 2], f64) {
    let est_ini = corredor.eixo.estaca_inicial().0 + trecho.inicio_m;
    let est_fim = corredor.eixo.estaca_inicial().0 + trecho.fim_m;
    let p_ini = corredor.eixo.ponto(Estaca(est_ini)).ok();
    let p_fim = corredor.eixo.ponto(Estaca(est_fim)).ok();
    match (p_ini, p_fim) {
        (Some(a), Some(b)) => {
            let ga = corredor.origem.para_global2(a.ponto);
            let gb = corredor.origem.para_global2(b.ponto);
            centro_e_giro([ga.x, ga.y], [gb.x, gb.y])
        }
        _ => {
            let p_med: Option<PontoNoEixo> =
                corredor.eixo.ponto(Estaca((est_ini + est_fim) * 0.5)).ok();
            match p_med {
                Some(m) => {
                    let gm = corredor.origem.para_global2(m.ponto);
                    ([gm.x, gm.y], 0.0)
                }
                None => ([0.0, 0.0], 0.0),
            }
        }
    }
}

fn block_record_do_layout(host: &dyn HostApi, nome: &str) -> Option<Handle> {
    host.document().objects.values().find_map(|obj| match obj {
        ObjectType::Layout(l) if l.name.eq_ignore_ascii_case(nome) => Some(l.block_record),
        _ => None,
    })
}

/// Handle da camada do perfil que o `TRS_IMPORTARLANDXML` desenha (`TRS-DESVIO-PERFIL`). O nome é
/// comparado sem diferenciar maiúsculas, como a base. Sem a camada no desenho, devolve `None`.
fn camada_do_perfil_importado(host: &dyn HostApi) -> Option<Handle> {
    host.document()
        .layers
        .iter()
        .find(|camada| camada.name.eq_ignore_ascii_case(CAMADA_PERFIL_IMPORTADO))
        .map(|camada| camada.handle)
}

/// Viewport no papel. `alvo_modelo` é o ponto do modelo (WCS/UTM) no centro da vista: vai em
/// `view_target`, como faz o ALIGNSPACE da base (`view_center` fica zerado, é deslocamento no DCS).
/// `camadas_congeladas` vai em `frozen_layers` (a base esconde essas camadas só neste viewport).
#[allow(clippy::too_many_arguments)]
fn criar_viewport(
    center: [f64; 2],
    width: f64,
    height: f64,
    alvo_modelo: [f64; 2],
    view_height: f64,
    twist_angle: f64,
    dono: Option<Handle>,
    camadas_congeladas: &[Handle],
) -> EntityType {
    let mut vp = Viewport::new();
    vp.center = Vector3::new(center[0], center[1], 0.0);
    vp.width = width;
    vp.height = height;
    vp.view_center = Vector3::ZERO;
    vp.view_target = Vector3::new(alvo_modelo[0], alvo_modelo[1], 0.0);
    vp.view_direction = Vector3::new(0.0, 0.0, 1.0);
    vp.view_height = view_height.max(1.0);
    vp.twist_angle = twist_angle;
    vp.frozen_layers = camadas_congeladas.to_vec();
    entidade_com_dono(
        EntityType::Viewport(Box::new(vp)),
        CAMADA_CARIMBO,
        "PRANCHA_VIEWPORT",
        dono,
    )
}

fn tem_classe_prancha(host: &dyn HostApi, handle: Handle) -> bool {
    match host
        .read_record(handle, APP_XDATA)
        .and_then(|r| r.values.first())
    {
        Some(XDataValue::String(c)) => CLASSES.contains(&c.as_str()),
        _ => false,
    }
}

fn apagar_entidades_anteriores(host: &mut dyn HostApi) -> Result<(), String> {
    let velhos: Vec<Handle> = host
        .document()
        .entities()
        .map(|e| e.common().handle)
        .filter(|h| tem_classe_prancha(host, *h))
        .collect();
    for lote in velhos.chunks(LOTE) {
        let total = lote.len();
        let apagadas = host.remove_entities(lote.to_vec());
        if apagadas.len() != total || apagadas.iter().any(|ok| !*ok) {
            return Err("não foi possível apagar as entidades de pranchas anteriores".to_owned());
        }
    }
    Ok(())
}

fn apagar_layouts_anteriores(host: &mut dyn HostApi) -> Result<(), String> {
    let nomes: Vec<String> = host
        .document()
        .objects
        .values()
        .filter_map(|obj| match obj {
            ObjectType::Layout(l)
                if l.name.starts_with("TRS-PP-") || l.name.starts_with("TRS-SE-") =>
            {
                Some(l.name.clone())
            }
            _ => None,
        })
        .collect();
    for nome in nomes {
        host.table_operation(TableOperation::LayoutDelete { name: nome })?;
    }
    Ok(())
}

/// Executa o fluxo completo de `TRS_PRANCHAS` com os parâmetros já validados.
pub(crate) fn executar_com(host: &mut dyn HostApi, dados: DadosPranchas) {
    avisar_aecc(host, COMANDO);
    let fmt = match formato(&dados.formato) {
        Ok(f) => f,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let escala_planta = match parsear_escala(&dados.escala_planta, "da planta") {
        Ok(s) => s,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let escala_secoes = match parsear_escala(&dados.escala_secoes, "das seções") {
        Ok(s) => s,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };

    let (projeto, fonte, avisos_do_projeto) = match projeto_para_calcular(host) {
        Ok(lido) => lido,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };

    let para_o_fio = projeto.clone();
    let inclui_secoes = dados.gerar.inclui_secoes();
    let calculado = com_pulso(host, "calculando o corredor", move || {
        let entrada = entrada_da_fonte(&para_o_fio, &fonte)?;
        let corredor = corredor_do_projeto_com(&para_o_fio, &entrada)?;
        let pecas = if inclui_secoes {
            Some(pecas_das_secoes(&corredor, &para_o_fio))
        } else {
            None
        };
        Ok::<_, ErroCli>((corredor, pecas))
    });

    let (corredor, pecas_secoes) = match calculado {
        None => {
            avisos(host, &avisos_do_projeto);
            host.push_error(&format!("{COMANDO}: o cálculo falhou sem resposta"));
            return;
        }
        Some(Err(erro)) => {
            avisos(host, &avisos_do_projeto);
            avisos(host, &erro.avisos);
            host.push_error(&format!("{COMANDO}: {}", erro.mensagem));
            return;
        }
        Some(Ok((corredor, Some(Err(motivo))))) => {
            avisos(host, &avisos_do_projeto);
            avisos(host, &corredor.avisos);
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
        Some(Ok((corredor, Some(Ok(pecas))))) => (corredor, pecas),
        Some(Ok((corredor, None))) => (corredor, Vec::new()),
    };

    let mut todos_avisos = avisos_do_projeto;
    todos_avisos.extend(corredor.avisos.iter().cloned());

    let trechos = if dados.gerar.inclui_pp() {
        let comprimento = corredor.eixo.estaca_final().0 - corredor.eixo.estaca_inicial().0;
        match folhas_de_planta(
            comprimento,
            escala_planta,
            fmt.planta_mm.0,
            SOBREPOSICAO_PADRAO_M,
        ) {
            Ok(t) => t,
            Err(motivo) => {
                avisos(host, &todos_avisos);
                host.push_error(&format!("{COMANDO}: {motivo}"));
                return;
            }
        }
    } else {
        Vec::new()
    };

    let (grade, cel_w, cel_h, nc_orig, x0_orig, y0_orig): (
        Option<GradeSecoes>,
        f64,
        f64,
        usize,
        f64,
        f64,
    ) = if dados.gerar.inclui_secoes() {
        let n_secoes = corredor.corredor.secoes().len();
        let (cw, ch, nc, x0, y0) = medida_celula_secao(&corredor);
        match grade_de_secoes(n_secoes, cw, ch, escala_secoes, fmt.viewport_secoes_mm) {
            Ok(g) => (Some(g), cw, ch, nc, x0, y0),
            Err(motivo) => {
                avisos(host, &todos_avisos);
                host.push_error(&format!("{COMANDO}: {motivo}"));
                return;
            }
        }
    } else {
        (None, 0.0, 0.0, 1, 0.0, 0.0)
    };

    let n_pp = trechos.len();
    let n_se = grade.map_or(0, |g| g.folhas);
    let total_folhas = n_pp + n_se;
    if total_folhas == 0 {
        avisos(host, &todos_avisos);
        host.push_error(&format!("{COMANDO}: nenhuma folha para gerar"));
        return;
    }
    if total_folhas > MAX_FOLHAS {
        avisos(host, &todos_avisos);
        host.push_error(&format!(
            "{COMANDO}: foram necessárias {total_folhas} folhas (limite de {MAX_FOLHAS}); use uma escala menor ou recorte as estacas"
        ));
        return;
    }

    // Altura das janelas (viewports) no modelo, uma conta só: o exagero do perfil e o viewport do
    // perfil usam `vh_perfil`, e as seções usam `vh_secoes`.
    let vh_perfil = fmt.perfil_mm.1 * escala_planta / 1000.0;
    let vh_secoes = fmt.viewport_secoes_mm.1 * escala_secoes / 1000.0;

    // Monta entidades de modelo para perfis e seções antes de abrir transação no host
    let mut entidades_modelo: Vec<EntityType> = Vec::new();
    let mut perfis_modelo: Vec<PerfilModelo> = Vec::with_capacity(n_pp);
    let mut avisos_perfil: Vec<String> = Vec::new();
    let y_topo_perfis = y0_orig - 200.0;

    // Os perfis se espaçam pela janela do viewport (altura `vh_perfil`), não pelo quadro: cada faixa
    // tem altura `max(vh_perfil, altura do quadro)` e o quadro fica centrado nela. Cada trecho é medido
    // uma vez; a faixa e a montagem usam essa mesma medida.
    let medidas: Vec<MedidaPerfil> = trechos
        .iter()
        .map(|trecho| medir_perfil(&corredor, trecho, vh_perfil))
        .collect();
    let faixas: Vec<f64> = medidas.iter().map(|m| m.altura.max(vh_perfil)).collect();

    // Centros das faixas, de cima para baixo.
    let mut centro_anterior: Option<(f64, f64)> = None;
    let mut fundo_ultima_faixa: Option<f64> = None;
    for (i, (medida, faixa)) in medidas.iter().zip(faixas.iter()).enumerate() {
        let centro = match centro_anterior {
            None => y_topo_perfis - *faixa * 0.5,
            Some((c_ant, faixa_ant)) => {
                c_ant - faixa_ant * 0.5 - FOLGA_ENTRE_JANELAS_M - *faixa * 0.5
            }
        };
        let mut pm =
            montar_perfil_folha(medida, i + 1, centro, x0_orig, projeto.comprimento_estaca);
        if pm.exagero < EXAGERO_PERFIL_PADRAO {
            avisos_perfil.push(format!(
                "TRS_PRANCHAS: folha {}: o perfil não cabe com exagero {EXAGERO_PERFIL_PADRAO}; usado {}x",
                i + 1,
                pm.exagero
            ));
        }
        if pm.cortado {
            avisos_perfil.push(format!(
                "TRS_PRANCHAS: folha {}: o perfil não cabe nem sem exagero e sai cortado; use uma escala menor",
                i + 1
            ));
        }
        // A 1ª folha de seções conta a partir do fundo da FAIXA do último perfil, não da janela: num
        // perfil cortado, o quadro passa da janela e o pé dele não pode cair na janela das seções.
        fundo_ultima_faixa = Some(centro - *faixa * 0.5);
        centro_anterior = Some((centro, *faixa));
        entidades_modelo.append(&mut pm.entidades);
        perfis_modelo.push(pm);
    }

    // Centro da janela da folha de seções `f`: a 1ª fica FOLGA abaixo da faixa do último perfil
    // (sem perfis, abaixo de `y_topo_perfis`), e cada folha seguinte, uma janela e uma folga abaixo.
    let topo_referencia = fundo_ultima_faixa.unwrap_or(y_topo_perfis);
    let centro_y_folha_secoes = |f: usize| {
        topo_referencia
            - FOLGA_ENTRE_JANELAS_M
            - vh_secoes * 0.5
            - (f as f64) * (vh_secoes + FOLGA_ENTRE_JANELAS_M)
    };

    let mut centros_secoes: Vec<[f64; 2]> = Vec::with_capacity(n_se);
    if let Some(g) = grade {
        let por_folha = g.colunas * g.linhas;
        let x_base_secoes = x0_orig;
        let largura_folha_m = (g.colunas as f64) * cel_w;
        let altura_folha_m = (g.linhas as f64) * cel_h;

        for f in 0..n_se {
            centros_secoes.push([
                x_base_secoes + largura_folha_m * 0.5,
                centro_y_folha_secoes(f),
            ]);
        }

        // Mapa estaca -> índice de seção
        let estacas_idx: Vec<(f64, usize)> = corredor
            .corredor
            .secoes()
            .iter()
            .enumerate()
            .map(|(idx, s)| (s.estaca.metros(), idx))
            .collect();

        for peca in pecas_secoes {
            let sec_idx = peca
                .estaca
                .and_then(|est| {
                    estacas_idx
                        .iter()
                        .find(|(e, _)| (*e - est).abs() <= tol::COMPRIMENTO)
                        .map(|(_, idx)| *idx)
                })
                .unwrap_or(0);
            let orig_col = sec_idx % nc_orig;
            let orig_lin = sec_idx / nc_orig;
            let orig_cx = x0_orig + (orig_col as f64) * cel_w;
            let orig_cy = y0_orig - (orig_lin as f64) * cel_h;

            let folha = sec_idx / por_folha;
            let na_folha = sec_idx % por_folha;
            let col = na_folha % g.colunas;
            let lin = na_folha / g.colunas;
            let fy0 = centro_y_folha_secoes(folha) + altura_folha_m * 0.5;
            let novo_cx = x_base_secoes + (col as f64) * cel_w;
            let novo_cy = fy0 - (lin as f64) * cel_h;

            let deslocada = deslocar_peca(peca, novo_cx - orig_cx, novo_cy - orig_cy);
            entidades_modelo.push(peca_para_entidade(&deslocada));
        }
    }

    host.begin_undo_group(ROTULO_DESFAZER);
    let texto_atual = ler_xrecord_pranchas(host);
    let novo_texto = para_texto(&dados, &texto_atual);
    if let Err(motivo) = gravar_xrecord_pranchas(host, &novo_texto) {
        host.end_undo_group();
        avisos(host, &todos_avisos);
        host.push_error(&format!(
            "{COMANDO}: não foi possível gravar parâmetros: {motivo}"
        ));
        return;
    }

    if let Err(motivo) =
        apagar_layouts_anteriores(host).and_then(|()| apagar_entidades_anteriores(host))
    {
        host.end_undo_group();
        avisos(host, &todos_avisos);
        host.push_error(&format!("{COMANDO}: {motivo}"));
        return;
    }

    for camada in [CAMADA_PERFIL, CAMADA_SECOES, CAMADA_CARIMBO] {
        host.add_layer(LayerConfig {
            name: camada.into(),
            ..Default::default()
        });
    }

    for lote in entidades_modelo.chunks(LOTE) {
        let handles = host.add_entities(lote.to_vec());
        if handles.len() != lote.len() || handles.iter().any(Handle::is_null) {
            host.end_undo_group();
            avisos(host, &todos_avisos);
            host.push_error(&format!(
                "{COMANDO}: o desenho não aceitou as entidades das pranchas"
            ));
            return;
        }
    }

    let mut nomes_layouts: Vec<String> = Vec::with_capacity(total_folhas);
    let mut entidades_papel: Vec<EntityType> = Vec::new();
    let x_vp = MARGEM_ESQUERDA_MM + RECUO_VIEWPORT_MM;
    let y_vp_perfil = MARGEM_PADRAO_MM + FAIXA_CARIMBO_MM + RECUO_VIEWPORT_MM;
    let y_vp_planta = y_vp_perfil + fmt.perfil_mm.1 + INTERVALO_PLANTA_PERFIL_MM;
    // Só a planta esconde o quadro do perfil importado (ele fica no MODELO abaixo da planta e cai
    // na faixa do viewport da planta). Sem a camada no desenho, a lista fica vazia.
    let congelar_planta: Vec<Handle> = camada_do_perfil_importado(host).into_iter().collect();

    for (i, (trecho, pm)) in trechos.iter().zip(perfis_modelo.iter()).enumerate() {
        let nome = format!("TRS-PP-{:02}", i + 1);
        if let Err(motivo) = host
            .table_operation(TableOperation::LayoutCreate { name: nome.clone() })
            .and_then(|_| {
                host.table_operation(TableOperation::LayoutSetPage {
                    name: nome.clone(),
                    paper_size: Some([fmt.papel_mm.0, fmt.papel_mm.1]),
                    rotation: Some(0),
                    scale: Some([1.0, 1.0]),
                })
            })
        {
            host.end_undo_group();
            avisos(host, &todos_avisos);
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
        let dono = block_record_do_layout(host, &nome);
        let (centro_planta, giro) = ponto_eixo_e_angulo(&corredor, trecho);
        let vh_planta = fmt.planta_mm.1 * escala_planta / 1000.0;

        entidades_papel.push(criar_viewport(
            [
                x_vp + fmt.planta_mm.0 * 0.5,
                y_vp_planta + fmt.planta_mm.1 * 0.5,
            ],
            fmt.planta_mm.0,
            fmt.planta_mm.1,
            centro_planta,
            vh_planta,
            giro,
            dono,
            &congelar_planta,
        ));
        entidades_papel.push(criar_viewport(
            [
                x_vp + fmt.perfil_mm.0 * 0.5,
                y_vp_perfil + fmt.perfil_mm.1 * 0.5,
            ],
            fmt.perfil_mm.0,
            fmt.perfil_mm.1,
            pm.centro,
            vh_perfil,
            0.0,
            dono,
            &[],
        ));
        let esc_txt = format!("1:{}", fixo(escala_planta, 0));
        entidades_papel.extend(desenhar_carimbo(
            &fmt,
            &dados,
            i + 1,
            total_folhas,
            &esc_txt,
            dono,
        ));
        nomes_layouts.push(nome);
    }

    for (j, centro_sec) in centros_secoes.iter().enumerate() {
        let nome = format!("TRS-SE-{:02}", j + 1);
        if let Err(motivo) = host
            .table_operation(TableOperation::LayoutCreate { name: nome.clone() })
            .and_then(|_| {
                host.table_operation(TableOperation::LayoutSetPage {
                    name: nome.clone(),
                    paper_size: Some([fmt.papel_mm.0, fmt.papel_mm.1]),
                    rotation: Some(0),
                    scale: Some([1.0, 1.0]),
                })
            })
        {
            host.end_undo_group();
            avisos(host, &todos_avisos);
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
        let dono = block_record_do_layout(host, &nome);
        entidades_papel.push(criar_viewport(
            [
                x_vp + fmt.viewport_secoes_mm.0 * 0.5,
                y_vp_perfil + fmt.viewport_secoes_mm.1 * 0.5,
            ],
            fmt.viewport_secoes_mm.0,
            fmt.viewport_secoes_mm.1,
            *centro_sec,
            vh_secoes,
            0.0,
            dono,
            &[],
        ));
        let esc_txt = format!("1:{}", fixo(escala_secoes, 0));
        entidades_papel.extend(desenhar_carimbo(
            &fmt,
            &dados,
            n_pp + j + 1,
            total_folhas,
            &esc_txt,
            dono,
        ));
        nomes_layouts.push(nome);
    }

    for lote in entidades_papel.chunks(LOTE) {
        let handles = host.add_entities(lote.to_vec());
        if handles.len() != lote.len() || handles.iter().any(Handle::is_null) {
            host.end_undo_group();
            avisos(host, &todos_avisos);
            host.push_error(&format!(
                "{COMANDO}: o desenho não aceitou o carimbo ou os viewports"
            ));
            return;
        }
    }

    // Preserva layouts existentes (não TRS-PP/TRS-SE) na frente, seguido dos novos
    let mut todos_layouts: Vec<String> = host
        .document()
        .objects
        .values()
        .filter_map(|obj| match obj {
            ObjectType::Layout(l)
                if !l.name.eq_ignore_ascii_case("Model")
                    && !nomes_layouts
                        .iter()
                        .any(|n| n.eq_ignore_ascii_case(&l.name)) =>
            {
                Some(l.name.clone())
            }
            _ => None,
        })
        .collect();
    todos_layouts.extend(nomes_layouts.iter().cloned());
    let _ = host.table_operation(TableOperation::LayoutSetTabOrder {
        names: todos_layouts,
    });

    host.end_undo_group();
    host.set_dirty();

    avisos(host, &todos_avisos);
    for aviso in &avisos_perfil {
        host.push_info(aviso);
    }

    if dados.gerar_pdf {
        match caminho_do_desenho(host).and_then(|dwg| caminho_pdf(&dwg)) {
            None => {
                host.push_info(&format!(
                    "{COMANDO}: aviso: o desenho ainda não foi salvo; as folhas foram criadas, mas o PDF não foi gerado (salve o desenho e rode de novo)"
                ));
            }
            Some(pdf) => gerar_pdf(host, COMANDO, &pdf, &nomes_layouts),
        }
    }

    host.push_info(&format!(
        "{COMANDO}: {total_folhas} pranchas criadas ({n_pp} planta/perfil, {n_se} seções)"
    ));
}

/// Gera o PDF das folhas com `-PUBLISH`. Apaga o PDF antigo antes e só anuncia sucesso quando o
/// arquivo existe depois do comando (o `-PUBLISH` pode devolver erro ou terminar sem gravar).
/// `comando` é o nome que vai nas mensagens (`TRS_PRANCHAS`, `TRS_ARMADURAPRANCHA`…).
pub(crate) fn gerar_pdf(host: &mut dyn HostApi, comando: &str, pdf: &Path, nomes: &[String]) {
    match std::fs::remove_file(pdf) {
        Ok(()) => {}
        Err(erro) if erro.kind() == std::io::ErrorKind::NotFound => {}
        Err(erro) => {
            host.push_error(&format!(
                "{comando}: não foi possível substituir {} ({erro}); feche o PDF se estiver aberto",
                pdf.display()
            ));
            return;
        }
    }
    let cmd = format!("-PUBLISH \"{}\" {}", pdf.display(), nomes.join(" "));
    match host.run_command(CommandRequest::Run { line: cmd }) {
        Err(motivo) => {
            host.push_error(&format!("{comando}: falha ao gerar PDF: {motivo}"));
        }
        Ok(saida) => {
            if let Some(motivo) = saida.error {
                host.push_error(&format!("{comando}: falha ao gerar PDF: {motivo}"));
            } else if pdf.is_file() {
                host.push_info(&format!("{comando}: PDF gravado em {}", pdf.display()));
            } else {
                host.push_error(&format!(
                    "{comando}: o -PUBLISH terminou sem gravar {}",
                    pdf.display()
                ));
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use crate::teste_host::{FakeHost, host_com_projeto, host_com_texto};
    use ocs_plugin_api::host::CommandOutcome;
    use ocs_plugin_api::host::document::Layer;

    fn contar_layouts(h: &FakeHost, prefixo: &str) -> usize {
        h.doc
            .objects
            .values()
            .filter(|o| matches!(o, ObjectType::Layout(l) if l.name.starts_with(prefixo)))
            .count()
    }

    /// Pasta temporária de um teste: apagada no fim do teste (o `Drop` ignora erro).
    struct PastaTeste(PathBuf);

    impl std::ops::Deref for PastaTeste {
        type Target = PathBuf;
        fn deref(&self) -> &PathBuf {
            &self.0
        }
    }

    impl Drop for PastaTeste {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Diretório temporário próprio de um teste, vazio a cada chamada e apagado ao fim.
    fn dir_teste(nome: &str) -> PastaTeste {
        let dir = std::env::temp_dir().join(format!("trs-pranchas-{}-{nome}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        PastaTeste(dir)
    }

    const TOL: f64 = 1e-9;

    /// Viewports de pranchas (na camada do carimbo): o `Layout1` padrão da base tem os seus.
    fn viewports(h: &FakeHost) -> Vec<&Viewport> {
        h.doc
            .entities()
            .filter(|e| e.common().layer == CAMADA_CARIMBO)
            .filter_map(|e| match e {
                EntityType::Viewport(vp) => Some(vp.as_ref()),
                _ => None,
            })
            .collect()
    }

    fn vp_com_altura<'a>(vps: &[&'a Viewport], altura: f64) -> &'a Viewport {
        vps.iter()
            .copied()
            .find(|v| (v.height - altura).abs() < TOL)
            .unwrap()
    }

    /// Quadros de perfil (polilinhas fechadas de 4 vértices na camada do perfil), de cima para baixo.
    fn molduras_de_perfil(h: &FakeHost) -> Vec<(f64, f64, f64)> {
        let mut saida: Vec<(f64, f64, f64)> = h
            .doc
            .entities()
            .filter_map(|e| match e {
                EntityType::LwPolyline(p)
                    if p.is_closed && p.vertices.len() == 4 && p.common.layer == CAMADA_PERFIL =>
                {
                    let xs: Vec<f64> = p.vertices.iter().map(|v| v.location.x).collect();
                    let ys: Vec<f64> = p.vertices.iter().map(|v| v.location.y).collect();
                    let (x0, x1) = (
                        xs.iter().copied().fold(f64::INFINITY, f64::min),
                        xs.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                    );
                    let (y0, y1) = (
                        ys.iter().copied().fold(f64::INFINITY, f64::min),
                        ys.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                    );
                    Some(((x0 + x1) * 0.5, y0, y1))
                }
                _ => None,
            })
            .collect();
        saida.sort_by(|a, b| b.2.total_cmp(&a.2));
        saida
    }

    /// Janela de modelo de cada viewport de perfil, de cima para baixo: `(x0, x1, y0, y1)`, com
    /// `view_target` no centro e `largura` e `view_height` nos lados (o que o viewport mostra).
    fn janelas_de_perfil(h: &FakeHost, largura: f64) -> Vec<(f64, f64, f64, f64)> {
        let mut vps: Vec<&Viewport> = viewports(h)
            .into_iter()
            .filter(|v| (v.height - 200.0).abs() < TOL)
            .collect();
        vps.sort_by(|a, b| b.view_target.y.total_cmp(&a.view_target.y));
        vps.iter()
            .map(|v| {
                let (cx, cy) = (v.view_target.x, v.view_target.y);
                (
                    cx - largura * 0.5,
                    cx + largura * 0.5,
                    cy - v.view_height * 0.5,
                    cy + v.view_height * 0.5,
                )
            })
            .collect()
    }

    /// Vértices (x, y) das entidades de uma camada: extremos de linhas, vértices de polilinhas e
    /// pontos de inserção de textos.
    fn vertices_da_camada(h: &FakeHost, camada: &str) -> Vec<(f64, f64)> {
        let mut saida = Vec::new();
        for e in h.doc.entities().filter(|e| e.common().layer == camada) {
            match e {
                EntityType::Line(l) => {
                    saida.push((l.start.x, l.start.y));
                    saida.push((l.end.x, l.end.y));
                }
                EntityType::LwPolyline(p) => {
                    saida.extend(p.vertices.iter().map(|v| (v.location.x, v.location.y)));
                }
                EntityType::Text(t) => saida.push((t.insertion_point.x, t.insertion_point.y)),
                _ => {}
            }
        }
        saida
    }

    #[test]
    fn p1_cria_layouts_carimbo_e_xrecord() {
        let dir = dir_teste("p1");
        let dwg = dir.join("teste-pranchas.dwg");
        let pdf = caminho_pdf(&dwg).unwrap();
        let mut h = host_com_projeto("50", "");
        h.caminho = Some(dwg);
        h.arquivo_do_comando = Some(pdf.clone());
        let dados = DadosPranchas::default();
        executar_com(&mut h, dados);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert_eq!(contar_layouts(&h, "TRS-PP-"), 1);
        assert_eq!(contar_layouts(&h, "TRS-SE-"), 1);
        assert!(h.xrecords.contains_key(XRECORD_PRANCHAS));
        assert_eq!(h.comandos.len(), 1);
        match &h.comandos[0] {
            CommandRequest::Run { line: cmd } => {
                assert!(cmd.starts_with(&format!("-PUBLISH \"{}\"", pdf.display())));
                assert!(cmd.contains("TRS-PP-01"));
                assert!(cmd.contains("TRS-SE-01"));
            }
            other => panic!("esperado Run, veio {other:?}"),
        }
    }

    #[test]
    fn v1_criar_viewport_poe_o_alvo_em_view_target() {
        let e = criar_viewport(
            [0.0, 0.0],
            801.0,
            289.0,
            [712345.6, 7456789.1],
            144.5,
            0.0,
            None,
            &[],
        );
        match e {
            EntityType::Viewport(vp) => {
                assert!((vp.view_target.x - 712345.6).abs() < TOL);
                assert!((vp.view_target.y - 7456789.1).abs() < TOL);
                assert!(vp.view_center.x.abs() < TOL && vp.view_center.y.abs() < TOL);
                assert!((vp.view_direction.z - 1.0).abs() < TOL);
            }
            other => panic!("esperado Viewport, veio {other:?}"),
        }
    }

    #[test]
    fn v2_centro_e_giro_do_trecho_de_30_graus() {
        let a = [712000.0, 7456000.0];
        let b = [a[0] + 100.0 * 30f64.to_radians().cos(), a[1] + 50.0];
        let (centro, giro) = centro_e_giro(a, b);
        assert!((centro[0] - (712000.0 + 50.0 * 3f64.sqrt() / 2.0)).abs() < TOL);
        assert!((centro[1] - 7456025.0).abs() < TOL);
        assert!((giro + std::f64::consts::FRAC_PI_6).abs() < TOL);
    }

    #[test]
    fn v3_girar_o_trecho_pelo_giro_deixa_horizontal() {
        let a = [712000.0, 7456000.0];
        let b = [a[0] + 100.0 * 30f64.to_radians().cos(), a[1] + 50.0];
        let (_, giro) = centro_e_giro(a, b);
        let (vx, vy) = (b[0] - a[0], b[1] - a[1]);
        let (s, c) = giro.sin_cos();
        let (rx, ry) = (vx * c - vy * s, vx * s + vy * c);
        assert!(ry.atan2(rx).abs() < 1e-12);
    }

    #[test]
    fn v4_viewports_com_alvo_e_alturas_do_formato() {
        let mut h = host_com_projeto("50", "");
        executar_com(&mut h, DadosPranchas::default());
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        let vps = viewports(&h);
        assert_eq!(vps.len(), 3);
        let planta = vp_com_altura(&vps, 289.0);
        let perfil = vp_com_altura(&vps, 200.0);
        let secoes = vp_com_altura(&vps, 499.0);
        assert!((planta.view_height - 144.5).abs() < TOL);
        assert!((perfil.view_height - 100.0).abs() < TOL);
        assert!((secoes.view_height - 99.8).abs() < TOL);
        for vp in [planta, perfil, secoes] {
            assert!((vp.width - 801.0).abs() < TOL);
            assert!(vp.view_center.x.abs() < TOL && vp.view_center.y.abs() < TOL);
            assert!(vp.view_target.x.abs() + vp.view_target.y.abs() > 1.0);
        }
        // Perfil e seções não giram: o eixo inclinado só gira a planta (o giro de plano.xml é −π/2).
        assert!(perfil.twist_angle.abs() < TOL, "{}", perfil.twist_angle);
        assert!(secoes.twist_angle.abs() < TOL, "{}", secoes.twist_angle);
    }

    #[test]
    fn v5_centros_no_papel_com_recuo_de_5_mm() {
        let mut h = host_com_projeto("50", "");
        executar_com(&mut h, DadosPranchas::default());
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        let vps = viewports(&h);
        let planta = vp_com_altura(&vps, 289.0);
        let perfil = vp_com_altura(&vps, 200.0);
        assert!((perfil.center.y - 180.0).abs() < TOL);
        assert!((planta.center.y - 434.5).abs() < TOL);
    }

    #[test]
    fn v6_view_target_do_perfil_e_o_centro_do_quadro() {
        let mut h = host_com_projeto("50", "");
        executar_com(&mut h, DadosPranchas::default());
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        let vps = viewports(&h);
        let perfil = vp_com_altura(&vps, 200.0);
        let molduras = molduras_de_perfil(&h);
        assert_eq!(molduras.len(), 1);
        let (cx, y0, y1) = molduras[0];
        let cy = (y0 + y1) * 0.5;
        assert!((perfil.view_target.x - cx).abs() < TOL);
        assert!((perfil.view_target.y - cy).abs() < TOL);
    }

    #[test]
    fn x1_plano_cabe_com_exagero_10_sem_aviso() {
        let mut h = host_com_projeto("50", "");
        executar_com(&mut h, DadosPranchas::default());
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert!(
            !h.infos.iter().any(|i| i.contains("o perfil não cabe")),
            "{:?}",
            h.infos
        );
        let molduras = molduras_de_perfil(&h);
        let (_, y0, y1) = molduras[0];
        // A altura do quadro é faixa · exagero: com exagero 10, a faixa é a altura / 10.
        assert!((y1 - y0) / 10.0 <= 9.0);
        let titulo = h.doc.entities().any(|e| match e {
            EntityType::Text(t) => t
                .value
                .contains("Perfil Longitudinal - Folha 1 (exagero vertical 10x)"),
            _ => false,
        });
        assert!(titulo);
    }

    #[test]
    fn x3_janelas_de_perfis_vizinhos_nao_se_tocam() {
        // Planta 1:100 no eixo de 100 m: W = 80,1 m, duas folhas. A janela tem 20 m (vh = 200 · 100 / 1000)
        // e o quadro de 9 m; a folga entre janelas é 20 m.
        let mut h = host_com_projeto("50", "");
        let dados = DadosPranchas {
            escala_planta: "100".to_owned(),
            ..DadosPranchas::default()
        };
        executar_com(&mut h, dados);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert_eq!(contar_layouts(&h, "TRS-PP-"), 2);
        let janelas = janelas_de_perfil(&h, 80.1);
        assert_eq!(janelas.len(), 2);
        let folga = janelas[0].2 - janelas[1].3;
        assert!(folga >= 20.0 - TOL, "folga entre janelas: {folga}");
    }

    #[test]
    fn x2_perfil_que_nao_cabe_com_10_usa_exagero_menor() {
        // Greide a 5 m e terreno a 20 m: faixa de cotas 22 − 3 = 19 m. 19·10 + 10 > 100; 19·5 + 10 > 100;
        // 19·2 + 10 = 48 <= 100: exagero 2.
        let caminho = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/dados/plano_desnivel.xml"
        );
        let texto = format!(
            "landxml = {caminho}\nsuperficie.terreno = TERRENO\neixo = Eixo\nperfil = Perfil\n\
             estacas.intervalo = 50\nsecao.largura_fundo = 4\nsecao.talude_solo = 1\n\
             secao.talude_aterro = 2\nsecao.talude_rocha = 0,25\n"
        );
        let mut h = host_com_texto(&texto);
        executar_com(&mut h, DadosPranchas::default());
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert!(
            h.infos
                .iter()
                .any(|i| i == "TRS_PRANCHAS: folha 1: o perfil não cabe com exagero 10; usado 2x"),
            "{:?}",
            h.infos
        );
        assert!(
            !h.infos.iter().any(|i| i.contains("sai cortado")),
            "{:?}",
            h.infos
        );
        let titulo = h.doc.entities().any(|e| match e {
            EntityType::Text(t) => t
                .value
                .contains("Perfil Longitudinal - Folha 1 (exagero vertical 2x)"),
            _ => false,
        });
        assert!(titulo);
    }

    /// Host com um LandXML de `tests/dados/<nome>` e a seção-tipo usada em X2.
    fn host_do_xml(nome: &str) -> FakeHost {
        let caminho = format!("{}/tests/dados/{nome}", env!("CARGO_MANIFEST_DIR"));
        let texto = format!(
            "landxml = {caminho}\nsuperficie.terreno = TERRENO\neixo = Eixo\nperfil = Perfil\n\
             estacas.intervalo = 50\nsecao.largura_fundo = 4\nsecao.talude_solo = 1\n\
             secao.talude_aterro = 2\nsecao.talude_rocha = 0,25\n"
        );
        host_com_texto(&texto)
    }

    #[test]
    fn x2b_quadro_e_grade_usam_o_exagero_escolhido() {
        // Como X2: faixa 19 m com exagero 2. O quadro mede 38 m e nenhuma linha de cota sai dele.
        let mut h = host_do_xml("plano_desnivel.xml");
        executar_com(&mut h, DadosPranchas::default());
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        let molduras = molduras_de_perfil(&h);
        assert_eq!(molduras.len(), 1);
        let (_, y0, y1) = molduras[0];
        assert!((y1 - y0 - 38.0).abs() < TOL, "{}", y1 - y0);
        let fora: Vec<f64> = h
            .doc
            .entities()
            .filter_map(|e| match e {
                EntityType::Line(l)
                    if l.common.layer == CAMADA_PERFIL && (l.start.y - l.end.y).abs() < TOL =>
                {
                    Some(l.start.y)
                }
                _ => None,
            })
            .filter(|y| *y < y0 - TOL || *y > y1 + TOL)
            .collect();
        assert!(fora.is_empty(), "linhas de cota fora do quadro: {fora:?}");
        // Greide (cota 5) e terreno (cota 20) com cota0 = 3 e exagero 2: y0 + 4 e y0 + 34.
        let polilinhas: Vec<Vec<f64>> = h
            .doc
            .entities()
            .filter_map(|e| match e {
                EntityType::LwPolyline(p) if !p.is_closed && p.common.layer == CAMADA_PERFIL => {
                    Some(p.vertices.iter().map(|v| v.location.y).collect())
                }
                _ => None,
            })
            .collect();
        assert_eq!(polilinhas.len(), 2, "{polilinhas:?}");
        for alvo in [4.0, 34.0] {
            let achou = polilinhas
                .iter()
                .any(|ys| !ys.is_empty() && ys.iter().all(|y| (y - (y0 + alvo)).abs() < TOL));
            assert!(achou, "nenhuma polilinha em y0 + {alvo}: {polilinhas:?}");
        }
    }

    #[test]
    fn b1_textos_do_perfil_ficam_dentro_do_quadro() {
        // Rótulos de cota e de estaca do perfil ficam dentro do quadro: x >= x0 (regra B).
        let mut h = host_do_xml("plano_desnivel.xml");
        executar_com(&mut h, DadosPranchas::default());
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        let x0 = h
            .doc
            .entities()
            .filter_map(|e| match e {
                EntityType::LwPolyline(p)
                    if p.is_closed && p.vertices.len() == 4 && p.common.layer == CAMADA_PERFIL =>
                {
                    p.vertices.iter().map(|v| v.location.x).reduce(f64::min)
                }
                _ => None,
            })
            .fold(f64::INFINITY, f64::min);
        let textos: Vec<f64> = h
            .doc
            .entities()
            .filter_map(|e| match e {
                EntityType::Text(t) if t.common.layer == CAMADA_PERFIL => Some(t.insertion_point.x),
                _ => None,
            })
            .collect();
        assert!(textos.len() > 10, "{}", textos.len());
        let fora: Vec<f64> = textos.into_iter().filter(|x| *x < x0 - TOL).collect();
        assert!(
            fora.is_empty(),
            "textos do perfil à esquerda do quadro: {fora:?}"
        );
    }

    #[test]
    fn x4_perfil_que_nao_cabe_nem_sem_exagero_sai_cortado() {
        // Terreno a 100 m e greide a 5 m: faixa 102 − 3 = 99 m. Com exagero 1: 99 + 10 > 100.
        // Seções a 1:500: o talude de 95 m não cabe na folha a 1:200 (a seção sai maior que a grade).
        let mut h = host_do_xml("plano_cortado.xml");
        let dados = DadosPranchas {
            escala_secoes: "500".to_owned(),
            ..DadosPranchas::default()
        };
        executar_com(&mut h, dados);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert!(
            h.infos
                .iter()
                .any(|i| i == "TRS_PRANCHAS: folha 1: o perfil não cabe com exagero 10; usado 1x"),
            "{:?}",
            h.infos
        );
        assert!(
            h.infos.iter().any(|i| i
                == "TRS_PRANCHAS: folha 1: o perfil não cabe nem sem exagero e sai cortado; use uma escala menor"),
            "{:?}",
            h.infos
        );
        let titulo = h.doc.entities().any(|e| match e {
            EntityType::Text(t) => t
                .value
                .contains("Perfil Longitudinal - Folha 1 (exagero vertical 1x)"),
            _ => false,
        });
        assert!(titulo);
    }

    #[test]
    fn v7_planta_gira_com_o_eixo_inclinado() {
        // Eixo de 60 m a 30° (plano_girado.xml): a planta gira −30° para o trecho ficar horizontal.
        let mut h = host_do_xml("plano_girado.xml");
        executar_com(&mut h, DadosPranchas::default());
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        let vps = viewports(&h);
        let planta = vp_com_altura(&vps, 289.0);
        assert!(
            (planta.twist_angle + std::f64::consts::FRAC_PI_6).abs() < TOL,
            "{}",
            planta.twist_angle
        );
    }

    #[test]
    fn v8_planta_da_segunda_folha_anda_pelo_trecho() {
        // Planta 1:100 no eixo de 100 m (plano.xml, norte = y no LandXML): trecho 1 = [0; 80,1] e o
        // último alinhado à direita, [19,9; 100]. Meio do trecho 2 − meio do trecho 1 = 59,95 − 40,05 = 19,9 m.
        let mut h = host_com_projeto("50", "");
        let dados = DadosPranchas {
            escala_planta: "100".to_owned(),
            ..DadosPranchas::default()
        };
        executar_com(&mut h, dados);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        let vps = viewports(&h);
        let mut plantas: Vec<&Viewport> = vps
            .iter()
            .copied()
            .filter(|v| (v.height - 289.0).abs() < TOL)
            .collect();
        assert_eq!(plantas.len(), 2);
        plantas.sort_by(|a, b| a.view_target.y.total_cmp(&b.view_target.y));
        let trechos = folhas_de_planta(100.0, 100.0, 801.0, 20.0).unwrap();
        let meio = |t: &TrechoFolha| (t.inicio_m + t.fim_m) * 0.5;
        let esperado = meio(&trechos[1]) - meio(&trechos[0]);
        let obtido = plantas[1].view_target.y - plantas[0].view_target.y;
        assert!((obtido - esperado).abs() < TOL, "{obtido} vs {esperado}");
        assert!((plantas[1].view_target.x - plantas[0].view_target.x).abs() < TOL);
    }

    /// Viewports de seções (altura de papel 499 mm), de cima para baixo.
    fn janelas_de_secoes(h: &FakeHost) -> Vec<&Viewport> {
        let mut secoes: Vec<&Viewport> = viewports(h)
            .into_iter()
            .filter(|v| (v.height - 499.0).abs() < TOL)
            .collect();
        secoes.sort_by(|a, b| b.view_target.y.total_cmp(&a.view_target.y));
        secoes
    }

    #[test]
    fn x5_janelas_de_secoes_descem_uma_janela_mais_a_folga() {
        // Intervalo 0,1 m com seções 1:200: várias folhas de seções. O centro de cada janela desce
        // vh_secoes + 20 m (vh_secoes = 499 · 200 / 1000 = 99,8 m) em relação à anterior.
        let mut h = host_com_projeto("0,1", "");
        let dados = DadosPranchas {
            escala_secoes: "200".to_owned(),
            ..DadosPranchas::default()
        };
        executar_com(&mut h, dados);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        let secoes = janelas_de_secoes(&h);
        assert!(secoes.len() >= 3, "{}", secoes.len());
        for par in secoes.windows(2) {
            let passo = par[0].view_target.y - par[1].view_target.y;
            assert!((passo - 119.8).abs() < TOL, "passo {passo}");
        }
    }

    #[test]
    fn x5b_primeira_janela_de_secoes_fica_abaixo_do_ultimo_perfil() {
        // Mesma conta que J4 num caso com uma folha de perfil: a janela das seções fica 20 m abaixo
        // da janela do perfil (a janela toda, não só o centro).
        let mut h = host_com_projeto("0,1", "");
        let dados = DadosPranchas {
            escala_secoes: "200".to_owned(),
            ..DadosPranchas::default()
        };
        executar_com(&mut h, dados);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        let perfil = janelas_de_perfil(&h, 400.5);
        let fundo = perfil.last().map_or(f64::NAN, |j| j.2);
        let secoes = janelas_de_secoes(&h);
        let topo = secoes[0].view_target.y + secoes[0].view_height * 0.5;
        assert!(topo <= fundo - 20.0 + TOL, "topo {topo} vs fundo {fundo}");
    }

    #[test]
    fn r1_erro_do_publish_aparece_e_nao_anuncia_sucesso() {
        let dir = dir_teste("r1");
        let mut h = host_com_projeto("50", "");
        h.caminho = Some(dir.join("teste-pranchas.dwg"));
        h.resposta_comando = Some(Ok(CommandOutcome {
            error: Some("x".to_owned()),
            ..CommandOutcome::default()
        }));
        executar_com(&mut h, DadosPranchas::default());
        assert!(
            h.erros
                .iter()
                .any(|e| e == "TRS_PRANCHAS: falha ao gerar PDF: x"),
            "{:?}",
            h.erros
        );
        assert!(
            !h.infos.iter().any(|i| i.contains("PDF gravado")),
            "{:?}",
            h.infos
        );
    }

    #[test]
    fn r2_publish_sem_erro_e_sem_arquivo_falha() {
        let dir = dir_teste("r2");
        let dwg = dir.join("teste-pranchas.dwg");
        let pdf = caminho_pdf(&dwg).unwrap();
        let mut h = host_com_projeto("50", "");
        h.caminho = Some(dwg);
        executar_com(&mut h, DadosPranchas::default());
        let esperado = format!(
            "TRS_PRANCHAS: o -PUBLISH terminou sem gravar {}",
            pdf.display()
        );
        assert!(h.erros.contains(&esperado), "{:?}", h.erros);
        assert!(
            !h.infos.iter().any(|i| i.contains("PDF gravado")),
            "{:?}",
            h.infos
        );
    }

    #[test]
    fn r3_publish_que_grava_anuncia_pdf() {
        let dir = dir_teste("r3");
        let dwg = dir.join("teste-pranchas.dwg");
        let pdf = caminho_pdf(&dwg).unwrap();
        let mut h = host_com_projeto("50", "");
        h.caminho = Some(dwg);
        h.arquivo_do_comando = Some(pdf.clone());
        executar_com(&mut h, DadosPranchas::default());
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert!(
            h.infos.iter().any(|i| i.contains("PDF gravado em")),
            "{:?}",
            h.infos
        );
        let bytes = std::fs::read(&pdf).unwrap();
        assert!(bytes.starts_with(b"%PDF"));
    }

    #[test]
    fn r4_pdf_antigo_e_apagado_antes_do_publish() {
        let dir = dir_teste("r4");
        let dwg = dir.join("teste-pranchas.dwg");
        let pdf = caminho_pdf(&dwg).unwrap();
        std::fs::write(&pdf, b"%PDF-1.4 antigo\n").unwrap();
        let mut h = host_com_projeto("50", "");
        h.caminho = Some(dwg);
        executar_com(&mut h, DadosPranchas::default());
        let esperado = format!(
            "TRS_PRANCHAS: o -PUBLISH terminou sem gravar {}",
            pdf.display()
        );
        assert!(h.erros.contains(&esperado), "{:?}", h.erros);
        assert!(!pdf.exists());
    }

    #[test]
    fn r5_aviso_de_desenho_nao_salvo_comeca_pelo_prefixo() {
        let mut h = host_com_projeto("50", "");
        h.caminho = None;
        executar_com(&mut h, DadosPranchas::default());
        assert!(
            h.infos
                .iter()
                .any(|i| i.starts_with("TRS_PRANCHAS: aviso: o desenho ainda não foi salvo")),
            "{:?}",
            h.infos
        );
    }

    #[test]
    fn p2_rodar_de_novo_nao_duplica() {
        let dir = dir_teste("p2");
        let dwg = dir.join("teste-pranchas.dwg");
        let pdf = caminho_pdf(&dwg).unwrap();
        let mut h = host_com_projeto("50", "");
        h.caminho = Some(dwg);
        h.arquivo_do_comando = Some(pdf);
        executar_com(&mut h, DadosPranchas::default());
        let total_ent = h.doc.entities().count();
        executar_com(&mut h, DadosPranchas::default());
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert_eq!(contar_layouts(&h, "TRS-PP-"), 1);
        assert_eq!(contar_layouts(&h, "TRS-SE-"), 1);
        assert_eq!(h.doc.entities().count(), total_ent);
    }

    #[test]
    fn p4_desenho_nao_salvo_cria_folhas_e_avisa_sem_pdf() {
        let mut h = host_com_projeto("50", "");
        h.caminho = None;
        executar_com(&mut h, DadosPranchas::default());
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert_eq!(contar_layouts(&h, "TRS-PP-"), 1);
        assert_eq!(contar_layouts(&h, "TRS-SE-"), 1);
        assert!(h.comandos.is_empty());
        assert!(
            h.infos
                .iter()
                .any(|i| i.contains("ainda não foi salvo") && i.contains("PDF não foi gerado")),
            "{:?}",
            h.infos
        );
    }

    #[test]
    fn p5_sem_projeto_recusa_com_mensagem_padrao() {
        let mut h = FakeHost::default();
        executar_com(&mut h, DadosPranchas::default());
        assert_eq!(h.erros.len(), 1);
        assert!(
            h.erros[0].starts_with("TRS_PRANCHAS: o desenho não tem projeto TRSul"),
            "{:?}",
            h.erros
        );
        assert_eq!(contar_layouts(&h, "TRS-"), 0);
        assert_eq!(h.doc.entities().count(), 0);
    }

    #[test]
    fn j1_plano_500_janelas_dos_perfis_nao_se_tocam() {
        // Eixo de 500 m, A1, planta 1:500: W = 400,5 m e n_pp = ceil(480 / 380,5) = 2.
        let mut h = host_do_xml("plano_500.xml");
        executar_com(&mut h, DadosPranchas::default());
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert_eq!(contar_layouts(&h, "TRS-PP-"), 2);
        let janelas = janelas_de_perfil(&h, 400.5);
        assert_eq!(janelas.len(), 2);
        let folga = janelas[0].2 - janelas[1].3;
        assert!(folga >= 20.0 - TOL, "folga entre janelas: {folga}");
    }

    #[test]
    fn j2_nenhum_ponto_de_perfil_cai_na_faixa_de_outro_quadro() {
        // Terreno a 6 m: quadro de 50 m (faixa de 5 m com exagero 10) numa janela de 100 m. Intruso:
        // ponto de perfil dentro da janela i e a ±5 m (em y) do quadro de outro perfil j.
        const BANDA_M: f64 = 5.0;
        let mut h = host_do_xml("plano_500_baixo.xml");
        executar_com(&mut h, DadosPranchas::default());
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        let janelas = janelas_de_perfil(&h, 400.5);
        let molduras = molduras_de_perfil(&h);
        assert_eq!(molduras.len(), 2, "{molduras:?}");
        assert_eq!(janelas.len(), molduras.len());
        let vertices = vertices_da_camada(&h, CAMADA_PERFIL);
        for (i, &(x0, x1, y0, y1)) in janelas.iter().enumerate() {
            let intrusos = vertices
                .iter()
                .filter(|&&(x, y)| {
                    x >= x0 - TOL
                        && x <= x1 + TOL
                        && y >= y0 - TOL
                        && y <= y1 + TOL
                        && molduras.iter().enumerate().any(|(j, &(_, qy0, qy1))| {
                            j != i && y >= qy0 - BANDA_M - TOL && y <= qy1 + BANDA_M + TOL
                        })
                })
                .count();
            assert_eq!(
                intrusos, 0,
                "janela {i}: {intrusos} pontos na faixa de outro quadro"
            );
        }
    }

    #[test]
    fn j3_secoes_fora_das_janelas_de_perfil_a_1_1000() {
        // Planta 1:1000 (vh = 200 m): uma folha de planta; as seções não podem entrar na janela do perfil.
        let mut h = host_do_xml("plano_500.xml");
        let dados = DadosPranchas {
            escala_planta: "1000".to_owned(),
            ..DadosPranchas::default()
        };
        executar_com(&mut h, dados);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        let janelas = janelas_de_perfil(&h, 801.0);
        assert_eq!(janelas.len(), 1);
        let vertices = vertices_da_camada(&h, CAMADA_SECOES);
        assert!(vertices.len() > 50, "{}", vertices.len());
        let intrusos = vertices
            .iter()
            .filter(|&&(x, y)| {
                janelas
                    .iter()
                    .any(|&(x0, x1, y0, y1)| x >= x0 && x <= x1 && y >= y0 && y <= y1)
            })
            .count();
        assert_eq!(intrusos, 0);
    }

    #[test]
    fn j4_primeira_janela_de_secoes_abaixo_do_ultimo_perfil() {
        let mut h = host_do_xml("plano_500.xml");
        executar_com(&mut h, DadosPranchas::default());
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        let janelas = janelas_de_perfil(&h, 400.5);
        let fundo = janelas.last().map_or(f64::NAN, |j| j.2);
        let secoes = janelas_de_secoes(&h);
        assert!(!secoes.is_empty());
        let topo = secoes[0].view_target.y + secoes[0].view_height * 0.5;
        assert!(topo <= fundo - 20.0 + TOL, "topo {topo} vs fundo {fundo}");
    }

    #[test]
    fn j5_perfil_cortado_e_janela_seguinte_sem_tocar_o_quadro() {
        // Terreno a 100 m e greide a 5 m: faixa 99 m. Planta 1:250 (vh = 50 m): o quadro sai cortado
        // com altura 99 m, maior que a janela. Eixo de 500 m: n_pp = ceil(480 / 180,25) = 3.
        let mut h = host_do_xml("plano_cortado_500.xml");
        let dados = DadosPranchas {
            escala_planta: "250".to_owned(),
            gerar: GerarPranchas::PlantaPerfil,
            ..DadosPranchas::default()
        };
        executar_com(&mut h, dados);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert!(
            h.infos.iter().any(|i| i.contains("sai cortado")),
            "{:?}",
            h.infos
        );
        let molduras = molduras_de_perfil(&h);
        assert_eq!(molduras.len(), 3, "{molduras:?}");
        for &(_, y0, y1) in &molduras {
            assert!((y1 - y0 - 99.0).abs() < TOL, "altura {}", y1 - y0);
        }
        let janelas = janelas_de_perfil(&h, 200.25);
        assert_eq!(janelas.len(), 3);
        for i in 0..molduras.len() - 1 {
            let (_, base_a, _) = molduras[i];
            let (_, _, topo_b) = molduras[i + 1];
            assert!(
                base_a - topo_b >= 20.0 - TOL,
                "quadros {i}: {}",
                base_a - topo_b
            );
            let folga = janelas[i].2 - janelas[i + 1].3;
            assert!(folga >= 20.0 - TOL, "janelas {i}: {folga}");
            let topo_janela_b = janelas[i + 1].3;
            assert!(
                topo_janela_b <= base_a - 20.0 + TOL,
                "janela {} toca o quadro {i}",
                i + 1
            );
        }
    }

    #[test]
    fn m1_cada_perfil_mostra_as_estacas_do_seu_trecho() {
        // Cada perfil é montado com a medida do seu trecho (M-a): as estacas abaixo do quadro são as do
        // trecho da sua folha. Com a medida do 1º trecho em todas as folhas, os rótulos sairiam iguais.
        let mut h = host_do_xml("plano_500.xml");
        executar_com(&mut h, DadosPranchas::default());
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        let molduras = molduras_de_perfil(&h);
        assert!(molduras.len() >= 2, "{molduras:?}");
        let rotulos_do_quadro = |y0: f64| -> Vec<String> {
            h.doc
                .entities()
                .filter_map(|e| match e {
                    EntityType::Text(t)
                        if e.common().layer == CAMADA_PERFIL
                            && t.value.starts_with("E ")
                            && t.insertion_point.y >= y0 - 4.0
                            && t.insertion_point.y < y0 =>
                    {
                        Some(t.value.clone())
                    }
                    _ => None,
                })
                .collect()
        };
        let primeiro = rotulos_do_quadro(molduras[0].1);
        let segundo = rotulos_do_quadro(molduras[1].1);
        assert!(!segundo.is_empty(), "{molduras:?}");
        assert_ne!(primeiro, segundo);
    }

    #[test]
    fn j5b_perfil_cortado_nao_entra_na_1a_janela_de_secoes() {
        // Mesmo caso do j5, com seções em 1:1000 e as duas pranchas (gerar = tudo). O quadro cortado
        // passa da janela do perfil; o pé dele e os rótulos não podem cair na 1ª janela de seções.
        let mut h = host_do_xml("plano_cortado_500.xml");
        let dados = DadosPranchas {
            escala_planta: "250".to_owned(),
            escala_secoes: "1000".to_owned(),
            gerar: GerarPranchas::Ambas,
            ..DadosPranchas::default()
        };
        executar_com(&mut h, dados);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        let secoes = janelas_de_secoes(&h);
        assert!(!secoes.is_empty());
        let v = secoes[0];
        let meia_largura = v.view_height * v.width / v.height * 0.5;
        let meia_altura = v.view_height * 0.5;
        let (cx, cy) = (v.view_target.x, v.view_target.y);
        let intrusos = vertices_da_camada(&h, CAMADA_PERFIL)
            .iter()
            .filter(|&&(x, y)| {
                (x - cx).abs() <= meia_largura + TOL && (y - cy).abs() <= meia_altura + TOL
            })
            .count();
        assert_eq!(
            intrusos, 0,
            "{intrusos} pontos de perfil na 1ª janela de seções"
        );
    }

    /// Pontos (x, y) de uma entidade para o teste de janelas: extremos, vértices e ponto de inserção.
    fn pontos_da_entidade(e: &EntityType) -> Option<Vec<(f64, f64)>> {
        match e {
            EntityType::Line(l) => Some(vec![(l.start.x, l.start.y), (l.end.x, l.end.y)]),
            EntityType::LwPolyline(p) => Some(
                p.vertices
                    .iter()
                    .map(|v| (v.location.x, v.location.y))
                    .collect(),
            ),
            EntityType::Text(t) => Some(vec![(t.insertion_point.x, t.insertion_point.y)]),
            // Hachura: os pontos das bordas retas e poligonais. Arcos e splines não entram (não têm
            // vértices simples); se uma hachura só tiver essas bordas, não contribui com pontos.
            EntityType::Hatch(hc) => Some(
                hc.paths
                    .iter()
                    .flat_map(|caminho| caminho.edges.iter())
                    .flat_map(|borda| match borda {
                        ocs_plugin_api::host::document::entities::BoundaryEdge::Line(l) => {
                            vec![(l.start.x, l.start.y), (l.end.x, l.end.y)]
                        }
                        ocs_plugin_api::host::document::entities::BoundaryEdge::Polyline(p) => {
                            p.vertices.iter().map(|v| (v.x, v.y)).collect()
                        }
                        _ => Vec::new(),
                    })
                    .collect(),
            ),
            // Tipo que este teste não cobre: sem pontos. O teste conta esses casos e confere zero.
            _ => None,
        }
    }

    #[test]
    fn s1_pecas_de_secoes_cada_uma_numa_janela_e_rotulos_por_folha() {
        // Mesmo caso do x5 (intervalo 0,1 m, seções 1:200, várias folhas). Cada entidade de
        // TRS-PRANCHA-SECOES cai em exatamente uma janela de seções, e a janela k tem
        // min(por_folha, n − k·por_folha) rótulos de estaca "E …", com por_folha = rótulos da 1ª janela.
        let mut h = host_com_projeto("0,1", "");
        let dados = DadosPranchas {
            escala_secoes: "200".to_owned(),
            ..DadosPranchas::default()
        };
        executar_com(&mut h, dados);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        let secoes = janelas_de_secoes(&h);
        assert!(secoes.len() >= 3, "{}", secoes.len());
        let janelas: Vec<(f64, f64, f64, f64)> = secoes
            .iter()
            .map(|v| {
                let meia_l = v.view_height * v.width / v.height * 0.5;
                let meia_a = v.view_height * 0.5;
                (
                    v.view_target.x - meia_l,
                    v.view_target.x + meia_l,
                    v.view_target.y - meia_a,
                    v.view_target.y + meia_a,
                )
            })
            .collect();
        let mut rotulos = vec![0usize; janelas.len()];
        let mut entidades = 0;
        // Rótulos de cota da coluna 0, em x = x_col0 − 2 (caso M-d da revisão 2), que caem até 2 m à
        // esquerda da janela. Só esses são aceitos: texto numérico na coluna 0, e é contado. O resto da
        // camada tem de cair numa janela.
        let x_col0 = h
            .doc
            .entities()
            .filter(|e| e.common().layer == CAMADA_SECOES)
            .filter_map(|e| match e {
                EntityType::LwPolyline(p) => Some(p.vertices.iter().map(|v| v.location.x)),
                _ => None,
            })
            .flatten()
            .fold(f64::INFINITY, f64::min);
        assert!(x_col0.is_finite(), "sem polilinhas de seção");
        let mut excecoes_m_d = 0;
        let mut ignoradas = 0;
        for e in h
            .doc
            .entities()
            .filter(|e| e.common().layer == CAMADA_SECOES)
        {
            entidades += 1;
            if let EntityType::Text(t) = e {
                let (x, y) = (t.insertion_point.x, t.insertion_point.y);
                let a_esquerda = janelas.iter().any(|&(x0, _, y0, y1)| {
                    x >= x0 - 2.0 - TOL && x < x0 && y >= y0 - TOL && y <= y1 + TOL
                });
                if a_esquerda && (x - (x_col0 - 2.0)).abs() <= TOL && t.value.parse::<f64>().is_ok()
                {
                    excecoes_m_d += 1;
                    continue;
                }
            }
            let Some(pontos) = pontos_da_entidade(e) else {
                // Tipo sem pontos simples (ver pontos_da_entidade): ignorado, mas contado.
                ignoradas += 1;
                continue;
            };
            // Janela de cada ponto: exatamente uma, e a mesma para a entidade inteira.
            let mut janela_da_entidade: Option<usize> = None;
            for &(x, y) in &pontos {
                let ondes: Vec<usize> = janelas
                    .iter()
                    .enumerate()
                    .filter(|&(_, &(x0, x1, y0, y1))| {
                        x >= x0 - TOL && x <= x1 + TOL && y >= y0 - TOL && y <= y1 + TOL
                    })
                    .map(|(k, _)| k)
                    .collect();
                assert_eq!(
                    ondes.len(),
                    1,
                    "ponto ({x}, {y}) em {} janelas",
                    ondes.len()
                );
                let k = ondes[0];
                assert!(
                    janela_da_entidade.is_none_or(|anterior| anterior == k),
                    "entidade espalhada por mais de uma janela"
                );
                janela_da_entidade = Some(k);
            }
            if let (Some(k), EntityType::Text(t)) = (janela_da_entidade, e)
                && t.value.starts_with("E ")
            {
                rotulos[k] += 1;
            }
        }
        assert!(entidades > 50, "{entidades}");
        assert_eq!(
            excecoes_m_d, 502,
            "rótulos de cota da coluna 0 de {entidades}"
        );
        assert_eq!(ignoradas, 0, "entidades sem pontos simples");
        let total: usize = rotulos.iter().sum();
        let por_folha = rotulos[0];
        assert!(por_folha > 0, "{rotulos:?}");
        assert_eq!(secoes.len(), total.div_ceil(por_folha), "{rotulos:?}");
        for (k, &n) in rotulos.iter().enumerate() {
            let esperado = por_folha.min(total.saturating_sub(k * por_folha));
            assert_eq!(n, esperado, "janela {k}: {rotulos:?}");
        }
    }

    #[test]
    fn r1b_erro_do_publish_vence_o_arquivo_gravado() {
        let dir = dir_teste("r1b");
        let dwg = dir.join("teste-pranchas.dwg");
        let pdf = caminho_pdf(&dwg).unwrap();
        let mut h = host_com_projeto("50", "");
        h.caminho = Some(dwg);
        h.arquivo_do_comando = Some(pdf);
        h.resposta_comando = Some(Ok(CommandOutcome {
            error: Some("x".to_owned()),
            ..CommandOutcome::default()
        }));
        executar_com(&mut h, DadosPranchas::default());
        assert!(
            h.erros
                .iter()
                .any(|e| e == "TRS_PRANCHAS: falha ao gerar PDF: x"),
            "{:?}",
            h.erros
        );
        assert!(
            !h.infos.iter().any(|i| i.contains("PDF gravado")),
            "{:?}",
            h.infos
        );
    }

    #[test]
    fn r6_pdf_antigo_que_nao_se_apaga_nao_roda_o_publish() {
        // Um diretório não vazio no lugar do PDF: o `remove_file` falha (não é "não existe").
        let dir = dir_teste("r6");
        let dwg = dir.join("teste-pranchas.dwg");
        let pdf = caminho_pdf(&dwg).unwrap();
        std::fs::create_dir_all(pdf.join("preso")).unwrap();
        let mut h = host_com_projeto("50", "");
        h.caminho = Some(dwg);
        executar_com(&mut h, DadosPranchas::default());
        assert!(
            h.erros
                .iter()
                .any(|e| e.contains("não foi possível substituir")),
            "{:?}",
            h.erros
        );
        assert!(h.comandos.is_empty(), "{:?}", h.comandos);
    }

    #[test]
    fn limite_200_folhas_recusa() {
        let dados = DadosPranchas {
            escala_secoes: "50".to_owned(),
            ..DadosPranchas::default()
        };
        // Com intervalo 50 e plano.xml (3 seções), cabe fácil; testar escala 1:1 com 200+ folhas:
        // melhor: usar intervalo 0,1 m no plano.xml (1001 seções) com escala 1:100 (2x2 = 4/folha -> 251 folhas)
        let mut h2 = host_com_projeto("0,1", "");
        let dados2 = DadosPranchas {
            escala_secoes: "100".to_owned(),
            ..dados
        };
        executar_com(&mut h2, dados2);
        assert!(
            h2.erros.iter().any(|e| e.contains("limite de 200")),
            "{:?}",
            h2.erros
        );
        assert_eq!(contar_layouts(&h2, "TRS-"), 0);
    }

    /// Acrescenta ao desenho de teste uma camada `nome` com o handle `handle` e devolve o handle.
    fn adicionar_camada(h: &mut FakeHost, nome: &str, handle: u64) -> Handle {
        let handle = Handle::new(handle);
        let mut camada = Layer::new(nome);
        camada.handle = handle;
        h.doc.layers.add(camada).unwrap();
        handle
    }

    /// Host de teste com as camadas de nomes parecidos com o quadro do perfil (`TRS-DESVIO-PERFIL-2`,
    /// `TRS-DESVIO-EIXO`). Entram antes da camada real: uma comparação por prefixo pegaria a 1ª.
    fn host_com_vizinhas() -> FakeHost {
        let mut h = host_com_projeto("50", "");
        adicionar_camada(&mut h, "TRS-DESVIO-PERFIL-2", 0x2A5);
        adicionar_camada(&mut h, "TRS-DESVIO-EIXO", 0x2A6);
        h
    }

    /// Host de teste com as camadas vizinhas e o quadro do perfil `nome` (por último, como o
    /// `TRS_IMPORTARLANDXML` o deixa). Devolve o handle dele.
    fn host_com_camada_do_perfil(nome: &str) -> (FakeHost, Handle) {
        let mut h = host_com_vizinhas();
        let handle = adicionar_camada(&mut h, nome, 0x2A7);
        (h, handle)
    }

    /// Planta 1:100 (duas folhas TRS-PP, como em `x3_…`).
    fn dados_duas_folhas() -> DadosPranchas {
        DadosPranchas {
            escala_planta: "100".to_owned(),
            ..DadosPranchas::default()
        }
    }

    #[test]
    fn p1_planta_de_cada_folha_congela_a_camada_do_perfil_importado() {
        let (mut h, handle) = host_com_camada_do_perfil("TRS-DESVIO-PERFIL");
        executar_com(&mut h, dados_duas_folhas());
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert_eq!(contar_layouts(&h, "TRS-PP-"), 2);
        let vps = viewports(&h);
        let plantas: Vec<&Viewport> = vps
            .iter()
            .copied()
            .filter(|v| (v.height - 289.0).abs() < TOL)
            .collect();
        assert_eq!(plantas.len(), 2, "uma planta por folha TRS-PP");
        for planta in &plantas {
            assert_eq!(planta.frozen_layers, vec![handle]);
        }
    }

    #[test]
    fn p2_perfil_e_secoes_de_cada_folha_ficam_sem_camada_congelada() {
        let (mut h, _) = host_com_camada_do_perfil("TRS-DESVIO-PERFIL");
        executar_com(&mut h, dados_duas_folhas());
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        let vps = viewports(&h);
        let demais: Vec<&&Viewport> = vps
            .iter()
            .filter(|v| (v.height - 289.0).abs() > TOL)
            .collect();
        // Um perfil por folha TRS-PP e uma seção por folha TRS-SE.
        assert_eq!(
            demais.len(),
            contar_layouts(&h, "TRS-PP-") + contar_layouts(&h, "TRS-SE-")
        );
        assert!(demais.iter().all(|v| v.frozen_layers.is_empty()));
    }

    #[test]
    fn p3_sem_a_camada_nenhum_viewport_congela_e_nao_ha_aviso_novo() {
        let mut limpo = host_com_projeto("50", "");
        executar_com(&mut limpo, DadosPranchas::default());
        assert!(limpo.erros.is_empty(), "{:?}", limpo.erros);
        // Só as vizinhas no desenho: nenhuma é o quadro do perfil, então nada congela.
        let mut sem = host_com_vizinhas();
        executar_com(&mut sem, DadosPranchas::default());
        assert!(sem.erros.is_empty(), "{:?}", sem.erros);
        assert!(viewports(&sem).iter().all(|v| v.frozen_layers.is_empty()));
        assert_eq!(limpo.infos, sem.infos, "as vizinhas não mudam os avisos");
        let (mut com, _) = host_com_camada_do_perfil("TRS-DESVIO-PERFIL");
        executar_com(&mut com, DadosPranchas::default());
        assert_eq!(sem.infos, com.infos, "a camada não muda os avisos");
    }

    #[test]
    fn p4_nome_da_camada_nao_diferencia_maiusculas() {
        let (mut h, handle) = host_com_camada_do_perfil("trs-desvio-perfil");
        executar_com(&mut h, DadosPranchas::default());
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        let vps = viewports(&h);
        let planta = vp_com_altura(&vps, 289.0);
        assert_eq!(planta.frozen_layers, vec![handle]);
    }
}

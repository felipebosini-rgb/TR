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
use crate::desenho_eixo::{EXAGERO_VERTICAL, pontos_do_perfil};
use crate::folhas::{
    CARIMBO_ALTURA_MM, CARIMBO_LARGURA_MM, FAIXA_CARIMBO_MM, FormatoFolha, GradeSecoes,
    INTERVALO_PLANTA_PERFIL_MM, MARGEM_ESQUERDA_MM, MARGEM_PADRAO_MM, RECUO_VIEWPORT_MM,
    SOBREPOSICAO_PADRAO_M, TrechoFolha, folhas_de_planta, formato, grade_de_secoes,
};
use crate::importar_landxml::{Guarda, guardar, recusa_aecc, tirar};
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

/// Limite máximo de folhas por rodada.
pub(crate) const MAX_FOLHAS: usize = 200;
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
    if recusa_aecc(host, COMANDO, "gere as pranchas") {
        return;
    }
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
}

/// Monta o perfil longitudinal de um trecho `[estaca_ini, estaca_fim]` no espaço do modelo,
/// na camada `TRS-PRANCHA-PERFIL`, com exagero vertical 10x.
fn montar_perfil_folha(
    corredor: &CorredorDoProjeto,
    trecho: &TrechoFolha,
    folha_idx: usize,
    y_topo_folha: f64,
    x_base: f64,
    comprimento_estaca: f64,
) -> PerfilModelo {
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
    let largura = (est_fim.0 - est_ini.0).max(1.0);
    let altura = ((cota1 - cota0) * EXAGERO_VERTICAL).max(10.0);
    let y0 = y_topo_folha - altura;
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
        let y = y0 + (c - cota0) * EXAGERO_VERTICAL;
        entidades.push(linha_ent(
            [x0, y],
            [x0 + largura, y],
            CAMADA_PERFIL,
            "PRANCHA_PERFIL",
            None,
        ));
        entidades.push(texto_ent(
            [x0 - 8.0, y],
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
        for (est, cot) in &terreno {
            poly.add_point(Vector2::new(
                x0 + (est - est_ini.0),
                y0 + (cot - cota0) * EXAGERO_VERTICAL,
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
        for (est, cot) in &greide {
            poly.add_point(Vector2::new(
                x0 + (est - est_ini.0),
                y0 + (cot - cota0) * EXAGERO_VERTICAL,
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
        &format!("Perfil Longitudinal - Folha {folha_idx}"),
        CAMADA_PERFIL,
        "PRANCHA_PERFIL",
        None,
    ));

    PerfilModelo {
        centro: [x0 + largura * 0.5, y0 + altura * 0.5],
        entidades,
    }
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
            let cx = (ga.x + gb.x) * 0.5;
            let cy = (ga.y + gb.y) * 0.5;
            let ang = (gb.y - ga.y).atan2(gb.x - ga.x);
            ([cx, cy], -ang)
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

fn criar_viewport(
    center: [f64; 2],
    width: f64,
    height: f64,
    view_center: [f64; 2],
    view_height: f64,
    twist_angle: f64,
    dono: Option<Handle>,
) -> EntityType {
    let mut vp = Viewport::new();
    vp.center = Vector3::new(center[0], center[1], 0.0);
    vp.width = width;
    vp.height = height;
    vp.view_center = Vector3::new(view_center[0], view_center[1], 0.0);
    vp.view_target = Vector3::ZERO;
    vp.view_direction = Vector3::new(0.0, 0.0, 1.0);
    vp.view_height = view_height.max(1.0);
    vp.twist_angle = twist_angle;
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
    if recusa_aecc(host, COMANDO, "gere as pranchas") {
        return;
    }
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

    // Monta entidades de modelo para perfis e seções antes de abrir transação no host
    let mut entidades_modelo: Vec<EntityType> = Vec::new();
    let mut perfis_modelo: Vec<PerfilModelo> = Vec::with_capacity(n_pp);
    let y_topo_perfis = y0_orig - 200.0;
    for (i, trecho) in trechos.iter().enumerate() {
        let y_topo = y_topo_perfis - (i as f64) * 180.0;
        let mut pm = montar_perfil_folha(
            &corredor,
            trecho,
            i + 1,
            y_topo,
            x0_orig,
            projeto.comprimento_estaca,
        );
        entidades_modelo.append(&mut pm.entidades);
        perfis_modelo.push(pm);
    }

    let mut centros_secoes: Vec<[f64; 2]> = Vec::with_capacity(n_se);
    if let Some(g) = grade {
        let por_folha = g.colunas * g.linhas;
        let x_base_secoes = x0_orig;
        let y_base_secoes = y_topo_perfis - ((n_pp + 1) as f64) * 180.0;
        let largura_folha_m = (g.colunas as f64) * cel_w;
        let altura_folha_m = (g.linhas as f64) * cel_h;
        let stride_folha_y = altura_folha_m + 40.0;

        for f in 0..n_se {
            let fy0 = y_base_secoes - (f as f64) * stride_folha_y;
            centros_secoes.push([
                x_base_secoes + largura_folha_m * 0.5,
                fy0 - altura_folha_m * 0.5,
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
            let fy0 = y_base_secoes - (folha as f64) * stride_folha_y;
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
    let y_vp_perfil = MARGEM_PADRAO_MM + FAIXA_CARIMBO_MM;
    let y_vp_planta = y_vp_perfil + fmt.perfil_mm.1 + INTERVALO_PLANTA_PERFIL_MM;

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
        let vh_perfil = fmt.perfil_mm.1 * escala_planta / 1000.0;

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
        let vh_sec = fmt.viewport_secoes_mm.1 * escala_secoes / 1000.0;
        entidades_papel.push(criar_viewport(
            [
                x_vp + fmt.viewport_secoes_mm.0 * 0.5,
                y_vp_perfil + fmt.viewport_secoes_mm.1 * 0.5,
            ],
            fmt.viewport_secoes_mm.0,
            fmt.viewport_secoes_mm.1,
            *centro_sec,
            vh_sec,
            0.0,
            dono,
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

    if dados.gerar_pdf {
        match caminho_do_desenho(host).and_then(|dwg| caminho_pdf(&dwg)) {
            None => {
                host.push_info(
                    "aviso: o desenho ainda não foi salvo; as folhas foram criadas, mas o PDF não foi gerado (salve o desenho e rode de novo)",
                );
            }
            Some(pdf) => {
                let cmd = format!("-PUBLISH \"{}\" {}", pdf.display(), nomes_layouts.join(" "));
                match host.run_command(CommandRequest::Run { line: cmd }) {
                    Ok(_) => {
                        host.push_info(&format!("{COMANDO}: PDF gravado em {}", pdf.display()));
                    }
                    Err(motivo) => {
                        host.push_error(&format!("{COMANDO}: falha ao gerar PDF: {motivo}"));
                    }
                }
            }
        }
    }

    host.push_info(&format!(
        "{COMANDO}: {total_folhas} pranchas criadas ({n_pp} planta/perfil, {n_se} seções)"
    ));
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use crate::teste_host::{FakeHost, host_com_projeto};

    fn contar_layouts(h: &FakeHost, prefixo: &str) -> usize {
        h.doc
            .objects
            .values()
            .filter(|o| matches!(o, ObjectType::Layout(l) if l.name.starts_with(prefixo)))
            .count()
    }

    #[test]
    fn p1_cria_layouts_carimbo_e_xrecord() {
        let mut h = host_com_projeto("50", "");
        h.caminho = Some(PathBuf::from("/tmp/teste-pranchas.dwg"));
        let dados = DadosPranchas::default();
        executar_com(&mut h, dados);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert_eq!(contar_layouts(&h, "TRS-PP-"), 1);
        assert_eq!(contar_layouts(&h, "TRS-SE-"), 1);
        assert!(h.xrecords.contains_key(XRECORD_PRANCHAS));
        assert_eq!(h.comandos.len(), 1);
        match &h.comandos[0] {
            CommandRequest::Run { line: cmd } => {
                assert!(cmd.starts_with("-PUBLISH \"/tmp/teste-pranchas-pranchas.pdf\""));
                assert!(cmd.contains("TRS-PP-01"));
                assert!(cmd.contains("TRS-SE-01"));
            }
            other => panic!("esperado Run, veio {other:?}"),
        }
    }

    #[test]
    fn p2_rodar_de_novo_nao_duplica() {
        let mut h = host_com_projeto("50", "");
        h.caminho = Some(PathBuf::from("/tmp/teste-pranchas.dwg"));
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
}

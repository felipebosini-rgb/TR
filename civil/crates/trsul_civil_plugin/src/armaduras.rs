//! Comandos de armaduras na prancha (etapa 6 — passos 6.4 e 6.5):
//! `TRS_ARMADURAIFC`, `TRS_POSICAOAVULSA`, `TRS_LISTAFERROS` e `TRS_CHAMADAS`.
//!
//! Os cálculos de leitura IFC, corte, agrupamento de chamadas, etiquetas e coordenadas de
//! detalhes dobrados ficam em `aco_lista`; este módulo só serializa o XRecord `ARMADURAS` no
//! DWG, conversa com o usuário e desenha/atualiza entidades via `HostApi`.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

use aco_lista::{
    Aco, Barra3D, Bitola, ElementoCorte, ListaDeFerros, NovaAvulsa, PERDA_PADRAO, PlanoCorte,
    PosicaoLista, TipoDobra, agrupar_chamadas, gerar_detalhe_dobrado,
};
use civil_base::tol;
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue};
use ocs_plugin_api::host::document::entities::{Circle, Line, LwPolyline, Text};
use ocs_plugin_api::host::document::types::{Vector2, Vector3};
use ocs_plugin_api::host::{
    CommandStep, EntityType, ExtendedDataRecord, Handle, HostApi, InteractiveCommand, LayerConfig,
    XDataValue, XRecordEntry, XRecordValue,
};

use crate::canal_escrita::APP_XDATA;
use crate::csv_saida;
use crate::projeto::{caminho_completo, caminho_do_campo, tem_aecc, tem_projeto, vencido};
use crate::projeto_dwg::DICIONARIO;

/// Comando para importar armaduras de um arquivo IFC para o XRecord do desenho.
pub(crate) const COMANDO_IFC: &str = "TRS_ARMADURAIFC";
/// Comando interno disparado pela janela de `TRS_ARMADURAIFC`.
pub(crate) const COMANDO_IFC_EXECUTAR: &str = "TRS_ARMADURAIFC_EXECUTAR";

/// Comando para cadastrar uma posição avulsa (2D) na lista do desenho.
pub(crate) const COMANDO_AVULSA: &str = "TRS_POSICAOAVULSA";
/// Comando interno disparado pela janela de `TRS_POSICAOAVULSA`.
pub(crate) const COMANDO_AVULSA_EXECUTAR: &str = "TRS_POSICAOAVULSA_EXECUTAR";

/// Comando para gerar/atualizar o quadro gráfico da lista de ferros na prancha e exportar CSV.
pub(crate) const COMANDO_LISTA: &str = "TRS_LISTAFERROS";

/// Comando para desenhar corte, chamadas automáticas agrupadas e detalhes dobrados.
pub(crate) const COMANDO_CHAMADAS: &str = "TRS_CHAMADAS";

/// Nome do XRecord dentro do dicionário `TRSUL_CIVIL`.
pub(crate) const NOME_XRECORD: &str = "ARMADURAS";
const VERSAO_ESQUEMA: i16 = 1;

/// Camada do quadro da lista de ferros.
pub(crate) const CAMADA_QUADRO: &str = "TRS-ARMADURA-QUADRO";
/// Camada das chamadas automáticas e barras em corte.
pub(crate) const CAMADA_CHAMADAS: &str = "TRS-ARMADURA-CHAMADAS";
/// Camada dos detalhes dobrados e etiquetas.
pub(crate) const CAMADA_DETALHES: &str = "TRS-ARMADURA-DETALHES";

const CLASSE_QUADRO: &str = "ARMADURA_QUADRO";
const CLASSE_CORTE_BARRA: &str = "ARMADURA_CORTE_BARRA";
const CLASSE_CHAMADA_LINHA: &str = "ARMADURA_CHAMADA_LINHA";
const CLASSE_CHAMADA_TEXTO: &str = "ARMADURA_CHAMADA_TEXTO";
const CLASSE_DETALHE: &str = "ARMADURA_DETALHE";

const LOTE: usize = 5000;

static PENDENTE_IFC: Mutex<Option<(Instant, Result<PathBuf, String>)>> = Mutex::new(None);
static PENDENTE_AVULSA: Mutex<Option<(Instant, Result<NovaAvulsa, String>)>> = Mutex::new(None);

fn v3(x: f64, y: f64) -> Vector3 {
    Vector3::new(x, y, 0.0)
}

fn carimbo_simples(classe: &str) -> ExtendedDataRecord {
    let mut r = ExtendedDataRecord::new(APP_XDATA);
    r.add_value(XDataValue::String(classe.into()));
    r.add_value(XDataValue::Integer16(1));
    r
}

fn carimbo_chamada_texto(id_chamada: &str, orig: [f64; 2]) -> ExtendedDataRecord {
    let mut r = ExtendedDataRecord::new(APP_XDATA);
    r.add_value(XDataValue::String(CLASSE_CHAMADA_TEXTO.into()));
    r.add_value(XDataValue::Integer16(1));
    r.add_value(XDataValue::String(id_chamada.into()));
    r.add_value(XDataValue::String(format!("{:.6}", orig[0])));
    r.add_value(XDataValue::String(format!("{:.6}", orig[1])));
    r
}

fn classe_entidade(host: &dyn HostApi, handle: Handle) -> Option<String> {
    match host
        .read_record(handle, APP_XDATA)
        .and_then(|r| r.values.first())
    {
        Some(XDataValue::String(c)) => Some(c.clone()),
        _ => None,
    }
}

fn apagar_classes(host: &mut dyn HostApi, classes: &[&str]) -> Result<bool, String> {
    let velhos: Vec<Handle> = host
        .document()
        .entities()
        .map(|e| e.common().handle)
        .filter(|h| classe_entidade(host, *h).is_some_and(|c| classes.contains(&c.as_str())))
        .collect();
    let mut mudou = false;
    for lote in velhos.chunks(LOTE) {
        let total = lote.len();
        let apagadas = host.remove_entities(lote.to_vec());
        mudou |= apagadas.len() != total || apagadas.iter().any(|ok| *ok);
        if apagadas.len() != total || apagadas.iter().any(|ok| !*ok) {
            return Err("não foi possível apagar as anteriores (camada travada?)".to_owned());
        }
    }
    Ok(mudou)
}

fn garantir_camada(host: &mut dyn HostApi, nome: &str) {
    let cfg = LayerConfig {
        name: nome.into(),
        ..Default::default()
    };
    let _ = host.add_layer(cfg);
}

fn criar_texto(
    camada: &str,
    valor: &str,
    ponto: [f64; 2],
    altura: f64,
    carimbo: ExtendedDataRecord,
) -> EntityType {
    let mut t = Text::with_value(valor, v3(ponto[0], ponto[1]));
    t.height = altura;
    let mut e = EntityType::Text(t);
    e.common_mut().layer = camada.into();
    e.common_mut().extended_data.add_record(carimbo);
    e
}

fn criar_linha(camada: &str, a: [f64; 2], b: [f64; 2], carimbo: ExtendedDataRecord) -> EntityType {
    let mut e = EntityType::Line(Line::from_points(v3(a[0], a[1]), v3(b[0], b[1])));
    e.common_mut().layer = camada.into();
    e.common_mut().extended_data.add_record(carimbo);
    e
}

fn criar_poli2d(
    camada: &str,
    pontos: &[[f64; 2]],
    fechada: bool,
    carimbo: ExtendedDataRecord,
) -> EntityType {
    let mut poli = LwPolyline::new();
    for p in pontos {
        poli.add_point(Vector2::new(p[0], p[1]));
    }
    poli.is_closed = fechada;
    let mut e = EntityType::LwPolyline(poli);
    e.common_mut().layer = camada.into();
    e.common_mut().extended_data.add_record(carimbo);
    e
}

fn criar_circulo(
    camada: &str,
    centro: [f64; 2],
    raio: f64,
    carimbo: ExtendedDataRecord,
) -> EntityType {
    let c = Circle {
        center: v3(centro[0], centro[1]),
        radius: raio,
        ..Default::default()
    };
    let mut e = EntityType::Circle(c);
    e.common_mut().layer = camada.into();
    e.common_mut().extended_data.add_record(carimbo);
    e
}

// --------------------------------------------------------------------------
// Serialização lossless de ListaDeFerros <-> XRecord ARMADURAS
// --------------------------------------------------------------------------

fn formatar_params(params: &[(char, i32)]) -> String {
    params
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join(",")
}

fn parsear_params(s: &str) -> Vec<(char, i32)> {
    if s.is_empty() {
        return Vec::new();
    }
    s.split(',')
        .filter_map(|par| {
            let (k, v) = par.split_once('=')?;
            let ch = k.chars().next()?;
            let num = v.parse::<i32>().ok()?;
            Some((ch, num))
        })
        .collect()
}

fn aco_para_str(aco: Aco) -> &'static str {
    match aco {
        Aco::CA50 => "CA50",
        Aco::CA60 => "CA60",
    }
}

fn aco_de_str(s: &str) -> Option<Aco> {
    match s {
        "CA50" | "CA-50" => Some(Aco::CA50),
        "CA60" | "CA-60" => Some(Aco::CA60),
        _ => None,
    }
}

fn opt_u32_str(v: Option<u32>) -> String {
    v.map_or_else(|| "-".to_owned(), |n| n.to_string())
}

fn parse_opt_u32(s: &str) -> Result<Option<u32>, String> {
    if s == "-" {
        Ok(None)
    } else {
        s.parse::<u32>()
            .map(Some)
            .map_err(|_| format!("inteiro inválido no XRecord: «{s}»"))
    }
}

fn opt_bitola_str(v: Option<Bitola>) -> String {
    v.map_or_else(|| "-".to_owned(), |b| format!("{}", b.diametro_mm()))
}

fn parse_opt_bitola(s: &str) -> Result<Option<Bitola>, String> {
    if s == "-" {
        Ok(None)
    } else {
        let d = s
            .parse::<f64>()
            .map_err(|_| format!("bitola inválida no XRecord: «{s}»"))?;
        Bitola::de_mm(d).map(Some).map_err(|e| e.to_string())
    }
}

/// Converte uma [`ListaDeFerros`] para entradas do XRecord `ARMADURAS`.
pub(crate) fn lista_para_entradas(lista: &ListaDeFerros) -> Vec<XRecordEntry> {
    let mut entradas = Vec::with_capacity(1 + lista.posicoes.len() + lista.avisos.len());
    entradas.push(XRecordEntry::int16(70, VERSAO_ESQUEMA));
    for p in &lista.posicoes {
        let linha = format!(
            "P|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
            p.pos,
            aco_para_str(p.aco),
            p.bitola.diametro_mm(),
            p.quantidade,
            p.c_unt_cm,
            p.formato.replace('|', "/"),
            formatar_params(&p.parametros_cm),
            u8::from(p.avulsa),
            u8::from(p.ajustada),
            opt_u32_str(p.quant_modelo),
            opt_u32_str(p.c_unt_modelo_cm),
            opt_bitola_str(p.bitola_modelo),
        );
        entradas.push(XRecordEntry::string(1, linha));
    }
    for aviso in &lista.avisos {
        let limpo = aviso.replace(['\r', '\n'], " ");
        entradas.push(XRecordEntry::string(1, format!("A|{limpo}")));
    }
    entradas
}

/// Reconstrói uma [`ListaDeFerros`] a partir das entradas do XRecord `ARMADURAS`.
pub(crate) fn entradas_para_lista(entradas: &[XRecordEntry]) -> Result<ListaDeFerros, String> {
    let Some(primeira) = entradas.first() else {
        return Err("XRecord de armaduras vazio".to_owned());
    };
    match (primeira.code, &primeira.value) {
        (70, XRecordValue::Int16(v)) if *v == VERSAO_ESQUEMA => {}
        (70, XRecordValue::Int16(v)) => {
            return Err(format!(
                "esquema de armaduras {v} desconhecido (esperado {VERSAO_ESQUEMA})"
            ));
        }
        _ => return Err("XRecord de armaduras sem versão (código 70)".to_owned()),
    }

    let mut lista = ListaDeFerros::default();
    for entrada in entradas.iter().skip(1) {
        let XRecordValue::String(texto) = &entrada.value else {
            return Err("entrada inesperada no XRecord de armaduras".to_owned());
        };
        if let Some(aviso) = texto.strip_prefix("A|") {
            lista.avisos.push(aviso.to_owned());
            continue;
        }
        let Some(resto) = texto.strip_prefix("P|") else {
            return Err(format!("registro inválido no XRecord: «{texto}»"));
        };
        let campos: Vec<&str> = resto.split('|').collect();
        if campos.len() != 12 {
            return Err(format!("número de campos inválido em «{texto}»"));
        }
        let campo = |i: usize| -> Result<&str, String> {
            campos
                .get(i)
                .copied()
                .ok_or_else(|| "campo ausente".to_owned())
        };
        let pos = campo(0)?
            .parse::<u32>()
            .map_err(|_| "pos inválida".to_owned())?;
        let aco = aco_de_str(campo(1)?).ok_or_else(|| "aço inválido".to_owned())?;
        let diam = campo(2)?
            .parse::<f64>()
            .map_err(|_| "bitola inválida".to_owned())?;
        let bitola = Bitola::de_mm(diam).map_err(|e| e.to_string())?;
        let quantidade = campo(3)?
            .parse::<u32>()
            .map_err(|_| "quantidade inválida".to_owned())?;
        let c_unt_cm = campo(4)?
            .parse::<u32>()
            .map_err(|_| "comprimento inválido".to_owned())?;
        let formato = campo(5)?.to_owned();
        let parametros_cm = parsear_params(campo(6)?);
        let avulsa = campo(7)? == "1";
        let ajustada = campo(8)? == "1";
        let quant_modelo = parse_opt_u32(campo(9)?)?;
        let c_unt_modelo_cm = parse_opt_u32(campo(10)?)?;
        let bitola_modelo = parse_opt_bitola(campo(11)?)?;

        lista.posicoes.push(PosicaoLista {
            pos,
            aco,
            bitola,
            quantidade,
            c_unt_cm,
            formato,
            parametros_cm,
            avulsa,
            ajustada,
            quant_modelo,
            c_unt_modelo_cm,
            bitola_modelo,
        });
    }
    Ok(lista)
}

fn gravar_lista_dwg(host: &mut dyn HostApi, lista: &ListaDeFerros) -> Result<(), String> {
    let entradas = lista_para_entradas(lista);
    if host.read_xrecord(DICIONARIO, NOME_XRECORD).is_ok() {
        host.update_xrecord(DICIONARIO, NOME_XRECORD, entradas)
            .map(|_| ())
    } else {
        host.create_xrecord(DICIONARIO, NOME_XRECORD, entradas)
            .map(|_| ())
    }
}

/// Lê a lista de armaduras gravada no XRecord `ARMADURAS` do desenho.
pub(crate) fn ler_lista_dwg(host: &dyn HostApi) -> Result<ListaDeFerros, String> {
    let entradas = host.read_xrecord(DICIONARIO, NOME_XRECORD).map_err(|_| {
        "nenhuma lista de armaduras no desenho; rode TRS_ARMADURAIFC primeiro".to_owned()
    })?;
    entradas_para_lista(&entradas)
}

// --------------------------------------------------------------------------
// 1. TRS_ARMADURAIFC
// --------------------------------------------------------------------------

/// Janela modal do `TRS_ARMADURAIFC` para escolher o arquivo `.ifc`.
pub(crate) struct JanelaArmaduraIfc;

impl InteractiveCommand for JanelaArmaduraIfc {
    fn prompt(&self) -> String {
        COMANDO_IFC.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(
            DialogDef::new("TRSul: importar armaduras IFC").with_row(DialogRow::single(
                DialogControl::FilePicker {
                    id: "arquivo".into(),
                    label: "Arquivo IFC".into(),
                    default_path: String::new(),
                    filter_name: "Arquivos IFC".into(),
                    extensions: vec!["ifc".into()],
                    save: false,
                },
            )),
        )
    }

    fn on_dialog_response(&mut self, response: DialogResponse) -> CommandStep {
        let DialogResponse::Submitted(valores) = response else {
            return CommandStep::Cancel;
        };
        let res = match caminho_do_campo(&valores, "arquivo") {
            None => Err("escolha um arquivo IFC".to_owned()),
            Some(p) => caminho_completo(p),
        };
        if let Ok(mut g) = PENDENTE_IFC.lock() {
            *g = Some((Instant::now(), res));
        }
        CommandStep::Dispatch(COMANDO_IFC_EXECUTAR.into())
    }
}

/// Abre a janela do `TRS_ARMADURAIFC`.
pub(crate) fn despachar_ifc(host: &mut dyn HostApi) {
    if tem_aecc(host) && !tem_projeto(host) && host.read_xrecord(DICIONARIO, NOME_XRECORD).is_err()
    {
        host.push_info(&format!(
            "aviso: {COMANDO_IFC}: desenho com objetos do Civil 3D (AECC); dados de armaduras \
             serão gravados em TRSUL_CIVIL sem alterar os objetos AECC."
        ));
    }
    host.start_interactive(Box::new(JanelaArmaduraIfc));
}

/// Executa o pedido pendente de `TRS_ARMADURAIFC_EXECUTAR`.
pub(crate) fn executar_ifc(host: &mut dyn HostApi) {
    let pedido = PENDENTE_IFC.lock().ok().and_then(|mut g| g.take());
    let Some((instante, res)) = pedido else {
        host.push_error(&format!(
            "{COMANDO_IFC_EXECUTAR} é interno; use {COMANDO_IFC}"
        ));
        return;
    };
    if vencido(instante, Instant::now()) {
        host.push_error(&format!(
            "o pedido de {COMANDO_IFC} venceu; rode {COMANDO_IFC} de novo"
        ));
        return;
    }
    match res {
        Ok(caminho) => executar_ifc_com_caminho(host, &caminho),
        Err(motivo) => host.push_error(&format!("{COMANDO_IFC}: {motivo}")),
    }
}

/// Lê o arquivo IFC em `caminho`, consolida posições e grava no XRecord `ARMADURAS`.
pub(crate) fn executar_ifc_com_caminho(host: &mut dyn HostApi, caminho: &Path) {
    if tem_aecc(host) && !tem_projeto(host) && host.read_xrecord(DICIONARIO, NOME_XRECORD).is_err()
    {
        host.push_info(&format!(
            "aviso: {COMANDO_IFC}: desenho com objetos do Civil 3D (AECC); dados de armaduras \
             serão gravados em TRSUL_CIVIL sem alterar os objetos AECC."
        ));
    }
    let lista = match ListaDeFerros::ler_arquivo(caminho) {
        Ok(l) => l,
        Err(e) => {
            host.push_error(&format!("{COMANDO_IFC}: {e}"));
            return;
        }
    };
    let resumo = match lista.resumo(0.0) {
        Ok(r) => r,
        Err(e) => {
            host.push_error(&format!("{COMANDO_IFC}: {e}"));
            return;
        }
    };

    host.begin_undo_group("TRSul: importar armaduras IFC");
    let gravacao = gravar_lista_dwg(host, &lista);
    host.end_undo_group();

    if let Err(motivo) = gravacao {
        host.push_error(&format!("{COMANDO_IFC}: {motivo}"));
        return;
    }
    host.set_dirty();

    for aviso in &lista.avisos {
        host.push_info(&format!("aviso: {aviso}"));
    }
    host.push_info(&format!(
        "{COMANDO_IFC}: {} posições, {} barras, {:.2} kg (sem perda) gravadas no desenho",
        lista.posicoes.len(),
        resumo.total_barras,
        resumo.total_sem_perda_kg
    ));
}

// --------------------------------------------------------------------------
// 2. TRS_POSICAOAVULSA
// --------------------------------------------------------------------------

/// Janela modal do `TRS_POSICAOAVULSA`.
pub(crate) struct JanelaPosicaoAvulsa;

impl InteractiveCommand for JanelaPosicaoAvulsa {
    fn prompt(&self) -> String {
        COMANDO_AVULSA.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(
            DialogDef::new("TRSul: posição avulsa (2D)")
                .with_row(DialogRow::single(DialogControl::RadioGroup {
                    id: "aco".into(),
                    label: "Aço".into(),
                    options: vec!["CA-50".into(), "CA-60".into()],
                    default_index: 0,
                    horizontal: true,
                }))
                .with_row(DialogRow::single(DialogControl::Text {
                    id: "bitola".into(),
                    label: "Bitola (mm)".into(),
                    default: "12.5".into(),
                }))
                .with_row(DialogRow::single(DialogControl::Text {
                    id: "quantidade".into(),
                    label: "Quantidade".into(),
                    default: "1".into(),
                }))
                .with_row(DialogRow::single(DialogControl::Text {
                    id: "c_unt_cm".into(),
                    label: "Comprimento unitário (cm)".into(),
                    default: "100".into(),
                }))
                .with_row(DialogRow::single(DialogControl::Text {
                    id: "formato".into(),
                    label: "Formato (00=reta, 11=L, 21=U, 51=estribo)".into(),
                    default: "00".into(),
                })),
        )
    }

    fn on_dialog_response(&mut self, response: DialogResponse) -> CommandStep {
        let DialogResponse::Submitted(valores) = response else {
            return CommandStep::Cancel;
        };
        let texto = |k: &str| -> String {
            match valores.get(k) {
                Some(DialogValue::Text(s)) => s.trim().to_owned(),
                _ => String::new(),
            }
        };
        let res = (|| -> Result<NovaAvulsa, String> {
            let aco = match valores.get("aco") {
                Some(DialogValue::Choice { index: 1, .. }) => Aco::CA60,
                Some(DialogValue::Choice { index: 0, .. }) => Aco::CA50,
                _ => aco_de_str(&texto("aco")).ok_or_else(|| "aço inválido".to_owned())?,
            };
            let diam_str = texto("bitola").replace(',', ".");
            let diam = diam_str
                .parse::<f64>()
                .map_err(|_| "bitola inválida".to_owned())?;
            let bitola = Bitola::de_mm(diam).map_err(|e| e.to_string())?;
            let quantidade = texto("quantidade")
                .parse::<u32>()
                .map_err(|_| "quantidade inválida".to_owned())?;
            let c_unt_cm = texto("c_unt_cm")
                .parse::<u32>()
                .map_err(|_| "comprimento inválido".to_owned())?;
            let formato = texto("formato");
            Ok(NovaAvulsa {
                aco,
                bitola,
                quantidade,
                c_unt_cm,
                formato: if formato.is_empty() {
                    "00".to_owned()
                } else {
                    formato
                },
                parametros_cm: vec![('A', i32::try_from(c_unt_cm).unwrap_or(i32::MAX))],
            })
        })();

        if let Ok(mut g) = PENDENTE_AVULSA.lock() {
            *g = Some((Instant::now(), res));
        }
        CommandStep::Dispatch(COMANDO_AVULSA_EXECUTAR.into())
    }
}

/// Abre a janela de `TRS_POSICAOAVULSA`.
pub(crate) fn despachar_avulsa(host: &mut dyn HostApi) {
    host.start_interactive(Box::new(JanelaPosicaoAvulsa));
}

/// Executa o pedido pendente de `TRS_POSICAOAVULSA_EXECUTAR`.
pub(crate) fn executar_avulsa_pedido(host: &mut dyn HostApi) {
    let pedido = PENDENTE_AVULSA.lock().ok().and_then(|mut g| g.take());
    let Some((instante, res)) = pedido else {
        host.push_error(&format!(
            "{COMANDO_AVULSA_EXECUTAR} é interno; use {COMANDO_AVULSA}"
        ));
        return;
    };
    if vencido(instante, Instant::now()) {
        host.push_error(&format!(
            "o pedido de {COMANDO_AVULSA} venceu; rode {COMANDO_AVULSA} de novo"
        ));
        return;
    }
    match res {
        Ok(nova) => {
            let _ = executar_avulsa(host, nova);
        }
        Err(motivo) => host.push_error(&format!("{COMANDO_AVULSA}: {motivo}")),
    }
}

/// Cadastra uma posição avulsa na lista do desenho e grava no XRecord `ARMADURAS`.
pub(crate) fn executar_avulsa(host: &mut dyn HostApi, nova: NovaAvulsa) -> Result<u32, String> {
    let mut lista = ler_lista_dwg(host).unwrap_or_default();
    let avisos_antes = lista.avisos.len();
    let pos = lista.adicionar_avulsa(nova).map_err(|e| {
        let msg = e.to_string();
        host.push_error(&format!("{COMANDO_AVULSA}: {msg}"));
        msg
    })?;

    host.begin_undo_group("TRSul: posição avulsa");
    let gravacao = gravar_lista_dwg(host, &lista);
    host.end_undo_group();

    if let Err(motivo) = gravacao {
        host.push_error(&format!("{COMANDO_AVULSA}: {motivo}"));
        return Err(motivo);
    }
    host.set_dirty();

    for aviso in lista.avisos.iter().skip(avisos_antes) {
        host.push_info(&format!("aviso: {aviso}"));
    }
    host.push_info(&format!(
        "{COMANDO_AVULSA}: posição N{pos} (avulsa) cadastrada"
    ));
    Ok(pos)
}

// --------------------------------------------------------------------------
// 3. TRS_LISTAFERROS
// --------------------------------------------------------------------------

/// Desenha o quadro gráfico da lista de ferros na prancha e exporta o CSV.
pub(crate) fn executar_lista(host: &mut dyn HostApi) {
    executar_lista_em(host, [0.0, 0.0]);
}

/// Desenha o quadro gráfico da lista de ferros na origem `[x0, y0]` e exporta o CSV.
pub(crate) fn executar_lista_em(host: &mut dyn HostApi, origem: [f64; 2]) {
    let lista = match ler_lista_dwg(host) {
        Ok(l) => l,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO_LISTA}: {motivo}"));
            return;
        }
    };
    let resumo = match lista.resumo(PERDA_PADRAO) {
        Ok(r) => r,
        Err(e) => {
            host.push_error(&format!("{COMANDO_LISTA}: {e}"));
            return;
        }
    };
    let csv = match lista.exportar_csv(PERDA_PADRAO) {
        Ok(c) => c,
        Err(e) => {
            host.push_error(&format!("{COMANDO_LISTA}: {e}"));
            return;
        }
    };

    let mut entidades = Vec::new();
    let x0 = origem[0];
    let y0 = origem[1];
    let col_larguras = [1.6, 1.6, 1.8, 1.8, 2.2, 2.4]; // POS., BIT., QUANT., C.UNT., C.Tot., OBS.
    let largura_total: f64 = col_larguras.iter().sum();
    let h_linha = 0.6;
    let h_texto = 0.25;

    // Título do quadro
    entidades.push(criar_texto(
        CAMADA_QUADRO,
        "LISTA DE FERROS",
        [x0 + 0.2, y0 + 0.2],
        0.35,
        carimbo_simples(CLASSE_QUADRO),
    ));

    let headers = ["POS.", "BIT.", "QUANT.", "C.UNT.", "C.Tot.", "OBS."];
    let total_linhas = 1 + lista.posicoes.len();
    let y_topo = y0;
    let y_base = y_topo - (total_linhas as f64) * h_linha;

    // Borda externa e linhas horizontais da tabela principal
    entidades.push(criar_poli2d(
        CAMADA_QUADRO,
        &[
            [x0, y_topo],
            [x0 + largura_total, y_topo],
            [x0 + largura_total, y_base],
            [x0, y_base],
        ],
        true,
        carimbo_simples(CLASSE_QUADRO),
    ));
    for i in 1..total_linhas {
        let y = y_topo - (i as f64) * h_linha;
        entidades.push(criar_linha(
            CAMADA_QUADRO,
            [x0, y],
            [x0 + largura_total, y],
            carimbo_simples(CLASSE_QUADRO),
        ));
    }
    let mut cx = x0;
    for (idx, w) in col_larguras.iter().enumerate() {
        if idx > 0 {
            entidades.push(criar_linha(
                CAMADA_QUADRO,
                [cx, y_topo],
                [cx, y_base],
                carimbo_simples(CLASSE_QUADRO),
            ));
        }
        let h_txt = headers.get(idx).copied().unwrap_or("");
        entidades.push(criar_texto(
            CAMADA_QUADRO,
            h_txt,
            [cx + 0.12, y_topo - 0.42],
            h_texto,
            carimbo_simples(CLASSE_QUADRO),
        ));
        cx += w;
    }

    for (row_idx, p) in lista.posicoes.iter().enumerate() {
        let y_texto = y_topo - ((row_idx + 1) as f64) * h_linha - 0.42;
        let celulas = [
            format!("N{}", p.pos),
            p.bitola.texto_mm().to_owned(),
            p.quantidade.to_string(),
            p.c_unt_cm.to_string(),
            p.c_tot_cm().to_string(),
            p.observacao().to_owned(),
        ];
        let mut x_col = x0;
        for (col_idx, w) in col_larguras.iter().enumerate() {
            if let Some(val) = celulas.get(col_idx)
                && !val.is_empty()
            {
                entidades.push(criar_texto(
                    CAMADA_QUADRO,
                    val,
                    [x_col + 0.12, y_texto],
                    h_texto,
                    carimbo_simples(CLASSE_QUADRO),
                ));
            }
            x_col += w;
        }
    }

    // Bloco RESUMO abaixo da tabela principal
    let y_resumo = y_base - 0.8;
    let perda_pct = (PERDA_PADRAO * 100.0).round() as u32;
    entidades.push(criar_texto(
        CAMADA_QUADRO,
        &format!("RESUMO +{perda_pct}%"),
        [x0 + 0.12, y_resumo + 0.2],
        0.30,
        carimbo_simples(CLASSE_QUADRO),
    ));

    let res_cols = [2.2, 2.8, 3.0, 3.4];
    let res_larg: f64 = res_cols.iter().sum();
    let res_linhas = 2 + resumo.linhas.len();
    let y_res_base = y_resumo - (res_linhas as f64) * h_linha;
    entidades.push(criar_poli2d(
        CAMADA_QUADRO,
        &[
            [x0, y_resumo],
            [x0 + res_larg, y_resumo],
            [x0 + res_larg, y_res_base],
            [x0, y_res_base],
        ],
        true,
        carimbo_simples(CLASSE_QUADRO),
    ));
    let res_headers = ["Aço", "Diâmetro (mm)", "Total(m)", "Peso(kg)"];
    let mut rx = x0;
    for (idx, w) in res_cols.iter().enumerate() {
        if idx > 0 {
            entidades.push(criar_linha(
                CAMADA_QUADRO,
                [rx, y_resumo],
                [rx, y_res_base],
                carimbo_simples(CLASSE_QUADRO),
            ));
        }
        if let Some(h) = res_headers.get(idx) {
            entidades.push(criar_texto(
                CAMADA_QUADRO,
                h,
                [rx + 0.12, y_resumo - 0.42],
                h_texto,
                carimbo_simples(CLASSE_QUADRO),
            ));
        }
        rx += w;
    }
    for (i, l) in resumo.linhas.iter().enumerate() {
        let y_r = y_resumo - ((i + 1) as f64) * h_linha - 0.42;
        let vals = [
            l.aco.nome().to_owned(),
            l.bitola.texto_mm().to_owned(),
            format!("{:.2}", l.comprimento_com_perda_m).replace('.', ","),
            format!("{:.2}", l.massa_com_perda_kg).replace('.', ","),
        ];
        let mut x_c = x0;
        for (ci, w) in res_cols.iter().enumerate() {
            if let Some(v) = vals.get(ci) {
                entidades.push(criar_texto(
                    CAMADA_QUADRO,
                    v,
                    [x_c + 0.12, y_r],
                    h_texto,
                    carimbo_simples(CLASSE_QUADRO),
                ));
            }
            x_c += w;
        }
    }
    let y_tot = y_resumo - ((resumo.linhas.len() + 1) as f64) * h_linha - 0.42;
    entidades.push(criar_texto(
        CAMADA_QUADRO,
        "TOTAL",
        [x0 + res_cols[0] + res_cols[1] + 0.12, y_tot],
        h_texto,
        carimbo_simples(CLASSE_QUADRO),
    ));
    entidades.push(criar_texto(
        CAMADA_QUADRO,
        &format!("{:.2}", resumo.total_com_perda_kg).replace('.', ","),
        [x0 + res_cols[0] + res_cols[1] + res_cols[2] + 0.12, y_tot],
        h_texto,
        carimbo_simples(CLASSE_QUADRO),
    ));

    host.begin_undo_group("TRSul: lista de ferros");
    let mudanca_remocao = match apagar_classes(host, &[CLASSE_QUADRO]) {
        Ok(m) => m,
        Err(motivo) => {
            host.end_undo_group();
            host.push_error(&format!("{COMANDO_LISTA}: {motivo}"));
            return;
        }
    };
    garantir_camada(host, CAMADA_QUADRO);
    let esperadas = entidades.len();
    let criadas = host.add_entities(entidades);
    host.end_undo_group();

    if mudanca_remocao || criadas.iter().any(|h| !h.is_null()) {
        host.set_dirty();
    }
    if criadas.len() != esperadas || criadas.iter().any(|h| h.is_null()) {
        host.push_error(&format!(
            "{COMANDO_LISTA}: o desenho recusou entidades do quadro"
        ));
        return;
    }

    let (situacao_csv, aviso_csv) = csv_saida::gravar_ao_lado(host, "ferros", &csv);
    if let Some(aviso) = aviso_csv {
        host.push_info(&format!("aviso: {aviso}"));
    }
    host.push_info(&format!(
        "{COMANDO_LISTA}: quadro com {} posições na camada {CAMADA_QUADRO}; {situacao_csv}",
        lista.posicoes.len()
    ));
}

// --------------------------------------------------------------------------
// 4. TRS_CHAMADAS
// --------------------------------------------------------------------------

/// Coleta posições de textos de chamadas movidos pelo usuário (onde a posição atual no desenho
/// difere da posição padrão registrada no carimbo XDATA `ARMADURA_CHAMADA_TEXTO`).
fn posicoes_movidas_chamadas(host: &dyn HostApi) -> HashMap<String, [f64; 2]> {
    let mut movidas = HashMap::new();
    for ent in host.document().entities() {
        let EntityType::Text(t) = ent else {
            continue;
        };
        let Some(rec) = host.read_record(ent.common().handle, APP_XDATA) else {
            continue;
        };
        let Some(XDataValue::String(classe)) = rec.values.first() else {
            continue;
        };
        if classe != CLASSE_CHAMADA_TEXTO {
            continue;
        }
        let Some(XDataValue::String(id_chamada)) = rec.values.get(2) else {
            continue;
        };
        let orig_x = match rec.values.get(3) {
            Some(XDataValue::String(s)) => s.parse::<f64>().ok(),
            _ => None,
        };
        let orig_y = match rec.values.get(4) {
            Some(XDataValue::String(s)) => s.parse::<f64>().ok(),
            _ => None,
        };
        if let (Some(ox), Some(oy)) = (orig_x, orig_y) {
            let cx = t.insertion_point.x;
            let cy = t.insertion_point.y;
            if !tol::igual_comprimento(cx, ox) || !tol::igual_comprimento(cy, oy) {
                movidas.insert(id_chamada.clone(), [cx, cy]);
            }
        }
    }
    movidas
}

/// Desenha corte padrão com chamadas e detalhes dobrados a partir da lista gravada no DWG.
pub(crate) fn executar_chamadas(host: &mut dyn HostApi) {
    let lista = match ler_lista_dwg(host) {
        Ok(l) => l,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO_CHAMADAS}: {motivo}"));
            return;
        }
    };
    let plano = match PlanoCorte::xy(0.0, 1.0) {
        Ok(p) => p,
        Err(e) => {
            host.push_error(&format!("{COMANDO_CHAMADAS}: {e}"));
            return;
        }
    };
    // Monta barras representativas das posições para visualização do corte padrão.
    let mut barras = Vec::with_capacity(lista.posicoes.len());
    for (idx, p) in lista.posicoes.iter().enumerate() {
        let x = (idx as f64) * 0.25;
        barras.push(Barra3D {
            pos: p.pos,
            inicio: [x, 0.0, -0.5],
            fim: [x, 0.0, 0.5],
            diametro_mm: p.bitola.diametro_mm(),
        });
    }
    executar_chamadas_com_corte(host, &barras, &plano, 0.30, &BTreeMap::new());
}

/// Desenha o corte de `barras` segundo `plano`, as chamadas agrupadas (preservando textos movidos
/// via XDATA) e os detalhes dobrados com etiquetas no padrão do escritório.
pub(crate) fn executar_chamadas_com_corte(
    host: &mut dyn HostApi,
    barras: &[Barra3D],
    plano: &PlanoCorte,
    raio_agrupamento: f64,
    espacamentos_cm: &BTreeMap<u32, u32>,
) {
    let lista = match ler_lista_dwg(host) {
        Ok(l) => l,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO_CHAMADAS}: {motivo}"));
            return;
        }
    };

    let elementos = plano.cortar(barras);
    let chamadas = match agrupar_chamadas(&elementos, raio_agrupamento, [0.35, 0.35]) {
        Ok(c) => c,
        Err(e) => {
            host.push_error(&format!("{COMANDO_CHAMADAS}: {e}"));
            return;
        }
    };

    let movidas = posicoes_movidas_chamadas(host);
    let mut entidades = Vec::new();

    // 1. Barras no corte (pontos = círculos, no plano = linhas)
    for el in &elementos {
        match el {
            ElementoCorte::Ponto {
                centro,
                diametro_mm,
                ..
            } => {
                let raio = (diametro_mm / 2000.0).max(0.015);
                entidades.push(criar_circulo(
                    CAMADA_CHAMADAS,
                    *centro,
                    raio,
                    carimbo_simples(CLASSE_CORTE_BARRA),
                ));
            }
            ElementoCorte::Linha { inicio, fim, .. } => {
                entidades.push(criar_linha(
                    CAMADA_CHAMADAS,
                    *inicio,
                    *fim,
                    carimbo_simples(CLASSE_CORTE_BARRA),
                ));
            }
        }
    }

    // 2. Chamadas agrupadas (preservando posição movida pelo usuário)
    for ch in &chamadas {
        let orig = ch.ponto_texto;
        let pos_texto = movidas.get(&ch.id_chamada).copied().unwrap_or(orig);
        for ancora in &ch.ancoras {
            entidades.push(criar_linha(
                CAMADA_CHAMADAS,
                *ancora,
                pos_texto,
                carimbo_simples(CLASSE_CHAMADA_LINHA),
            ));
        }
        entidades.push(criar_texto(
            CAMADA_CHAMADAS,
            &ch.texto,
            pos_texto,
            0.22,
            carimbo_chamada_texto(&ch.id_chamada, orig),
        ));
    }

    // 3. Detalhes dobrados + etiquetas (N96 Ø12.5 mm C/15 cm C=500 cm)
    let mut y_detalhe = -4.0_f64;
    for p in &lista.posicoes {
        let dobra = TipoDobra::de_posicao(p);
        let esp = espacamentos_cm.get(&p.pos).copied();
        let Ok(det) = gerar_detalhe_dobrado(p.pos, p.bitola, esp, p.c_unt_cm, dobra, 0.01) else {
            continue;
        };
        let deslocar = |pt: [f64; 2]| -> [f64; 2] { [pt[0], pt[1] + y_detalhe] };
        let verts: Vec<[f64; 2]> = det.vertices.iter().map(|&pt| deslocar(pt)).collect();
        entidades.push(criar_poli2d(
            CAMADA_DETALHES,
            &verts,
            det.fechada,
            carimbo_simples(CLASSE_DETALHE),
        ));
        for &(ga, gb) in &det.ganchos {
            entidades.push(criar_linha(
                CAMADA_DETALHES,
                deslocar(ga),
                deslocar(gb),
                carimbo_simples(CLASSE_DETALHE),
            ));
        }
        for cota in &det.cotas {
            entidades.push(criar_linha(
                CAMADA_DETALHES,
                deslocar(cota.inicio),
                deslocar(cota.fim),
                carimbo_simples(CLASSE_DETALHE),
            ));
            entidades.push(criar_texto(
                CAMADA_DETALHES,
                &cota.texto,
                deslocar(cota.ponto_texto),
                0.15,
                carimbo_simples(CLASSE_DETALHE),
            ));
        }
        entidades.push(criar_texto(
            CAMADA_DETALHES,
            &det.etiqueta,
            deslocar(det.ponto_etiqueta),
            0.22,
            carimbo_simples(CLASSE_DETALHE),
        ));
        y_detalhe -= 3.0;
    }

    host.begin_undo_group("TRSul: chamadas e detalhes");
    let classes_limpar = [
        CLASSE_CORTE_BARRA,
        CLASSE_CHAMADA_LINHA,
        CLASSE_CHAMADA_TEXTO,
        CLASSE_DETALHE,
    ];
    let mudanca_remocao = match apagar_classes(host, &classes_limpar) {
        Ok(m) => m,
        Err(motivo) => {
            host.end_undo_group();
            host.push_error(&format!("{COMANDO_CHAMADAS}: {motivo}"));
            return;
        }
    };
    garantir_camada(host, CAMADA_CHAMADAS);
    garantir_camada(host, CAMADA_DETALHES);
    let esperadas = entidades.len();
    let criadas = host.add_entities(entidades);
    host.end_undo_group();

    if mudanca_remocao || criadas.iter().any(|h| !h.is_null()) {
        host.set_dirty();
    }
    if criadas.len() != esperadas || criadas.iter().any(|h| h.is_null()) {
        host.push_error(&format!(
            "{COMANDO_CHAMADAS}: o desenho recusou entidades de chamada"
        ));
        return;
    }

    host.push_info(&format!(
        "{COMANDO_CHAMADAS}: {} barras no corte, {} chamadas agrupadas, {} detalhes desenhados",
        elementos.len(),
        chamadas.len(),
        lista.posicoes.len()
    ));
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use crate::teste_host::FakeHost;

    fn ifc_exemplo_simples() -> &'static str {
        "\
ISO-10303-21;
DATA;
#10=IFCSIUNIT(*,.LENGTHUNIT.,.CENTI.,.METRE.);
#20=IFCPRODUCTDEFINITIONSHAPE($,$,(#21));
#21=IFCSHAPEREPRESENTATION(#1,'Body','SweptSolid',(#22,#23));
#30=IFCREINFORCINGBAR('g1',#1,'B1',$,'CA-50',#1,#20,$,$,1.25,$,500.0,$,$);
#31=IFCRELDEFINESBYPROPERTIES('r1',#1,$,$,(#30),#32);
#32=IFCPROPERTYSET('p1',#1,'Pset',$,(#33,#34,#35,#36));
#33=IFCPROPERTYSINGLEVALUE('ISOCD3766ShapeCode',$,21,$);
#34=IFCPROPERTYSINGLEVALUE('ISOCD3766ShapeParameter_A',$,56.0,$);
#35=IFCPROPERTYSINGLEVALUE('ISOCD3766ShapeParameter_B',$,394.0,$);
#36=IFCPROPERTYSINGLEVALUE('ISOCD3766ShapeParameter_C',$,56.0,$);
ENDSEC;
END-ISO-10303-21;
"
    }

    #[test]
    fn fluxo_completo_ifc_avulsa_quadro_chamadas_e_preserva_texto_movido() {
        let mut host = FakeHost::default();
        let pasta = std::env::temp_dir().join(format!("trsul-arm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&pasta);
        std::fs::create_dir_all(&pasta).unwrap();
        let ifc_path = pasta.join("exemplo.ifc");
        std::fs::write(&ifc_path, ifc_exemplo_simples()).unwrap();
        host.caminho = Some(pasta.join("prancha.dwg"));

        // 1. TRS_ARMADURAIFC
        executar_ifc_com_caminho(&mut host, &ifc_path);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let lista1 = ler_lista_dwg(&host).unwrap();
        assert_eq!(lista1.posicoes.len(), 1);
        assert_eq!(lista1.posicoes[0].c_unt_cm, 500);
        assert_eq!(lista1.posicoes[0].bitola, Bitola::D12_5);

        // 2. TRS_POSICAOAVULSA
        let pos_avulsa = executar_avulsa(
            &mut host,
            NovaAvulsa {
                aco: Aco::CA50,
                bitola: Bitola::D10,
                quantidade: 4,
                c_unt_cm: 180,
                formato: "11".to_owned(),
                parametros_cm: vec![('A', 40), ('B', 145)],
            },
        )
        .unwrap();
        assert_eq!(pos_avulsa, 2);
        let lista2 = ler_lista_dwg(&host).unwrap();
        assert_eq!(lista2.posicoes.len(), 2);
        assert!(lista2.posicoes[1].avulsa);
        assert_eq!(lista2.posicoes[1].observacao(), "avulsa");

        // 3. TRS_LISTAFERROS -> desenha quadro na prancha + exporta CSV
        executar_lista(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let textos_quadro: Vec<String> = host
            .doc
            .entities()
            .filter_map(|e| {
                let EntityType::Text(t) = e else {
                    return None;
                };
                if classe_entidade(&host, e.common().handle).as_deref() == Some(CLASSE_QUADRO) {
                    Some(t.value.clone())
                } else {
                    None
                }
            })
            .collect();
        assert!(textos_quadro.iter().any(|s| s == "POS."));
        assert!(textos_quadro.iter().any(|s| s == "LISTA DE FERROS"));
        assert!(textos_quadro.iter().any(|s| s == "avulsa"));
        assert!(textos_quadro.iter().any(|s| s.starts_with("RESUMO")));
        assert!(pasta.join("prancha-ferros.csv").is_file());

        // 4. TRS_CHAMADAS -> corte com N60 (1 barra) + 5N267 (5 barras) + detalhe N1 Ø12.5 mm C/15 cm C=500 cm
        let plano = PlanoCorte::xy(0.0, 1.0).unwrap();
        let mut barras = vec![Barra3D {
            pos: 60,
            inicio: [0.5, 0.5, -0.5],
            fim: [0.5, 0.5, 0.5],
            diametro_mm: 10.0,
        }];
        for i in 0..5 {
            barras.push(Barra3D {
                pos: 267,
                inicio: [4.0 + (i as f64) * 0.15, 0.5, -0.5],
                fim: [4.0 + (i as f64) * 0.15, 0.5, 0.5],
                diametro_mm: 16.0,
            });
        }
        let mut esp = BTreeMap::new();
        esp.insert(1, 15);

        executar_chamadas_com_corte(&mut host, &barras, &plano, 0.30, &esp);
        assert!(host.erros.is_empty(), "{:?}", host.erros);

        let tem_texto = |alvo: &str| -> bool {
            host.doc.entities().any(|e| match e {
                EntityType::Text(t) => t.value == alvo,
                _ => false,
            })
        };
        assert!(tem_texto("N60"));
        assert!(tem_texto("5N267"));
        assert!(tem_texto("N1 Ø12.5 mm C/15 cm C=500 cm"));

        // Usuário move o texto "5N267" para (9.5, 7.25)
        let handle_5n267 = host
            .doc
            .entities()
            .find_map(|e| match e {
                EntityType::Text(t) if t.value == "5N267" => Some(e.common().handle),
                _ => None,
            })
            .unwrap();
        for ent in host.doc.entities_mut() {
            if ent.common().handle == handle_5n267
                && let EntityType::Text(ref mut t) = *ent
            {
                t.insertion_point = Vector3::new(9.5, 7.25, 0.0);
            }
        }

        // Redesenhar TRS_CHAMADAS deve preservar (9.5, 7.25) para "5N267"!
        executar_chamadas_com_corte(&mut host, &barras, &plano, 0.30, &esp);
        assert!(host.erros.is_empty(), "{:?}", host.erros);

        let pos_apos = host
            .doc
            .entities()
            .find_map(|e| match e {
                EntityType::Text(t) if t.value == "5N267" => Some(t.insertion_point),
                _ => None,
            })
            .unwrap();
        assert!(
            (pos_apos.x - 9.5).abs() <= 1e-6 && (pos_apos.y - 7.25).abs() <= 1e-6,
            "posição movida deveria ser preservada em (9.5, 7.25), obtido ({}, {})",
            pos_apos.x,
            pos_apos.y
        );

        let _ = std::fs::remove_dir_all(&pasta);
    }
}

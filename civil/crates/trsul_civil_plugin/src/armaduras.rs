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

use aco_lista::conjunto::ConjuntoModelado;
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

use crate::armadura_concreto;
use crate::canal_escrita::APP_XDATA;
use crate::conjunto_dwg;
use crate::conjuntos_ifc;
use crate::convertidos_dwg;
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
/// Mensagem dos comandos que leem a lista completa quando não há lista nem conjunto no desenho.
pub(crate) const MSG_SEM_LISTA: &str =
    "nenhuma lista de armaduras no desenho; rode TRS_ARMADURAIFC primeiro";
/// Esquema atual: `C|` (tamanhos dos conjuntos de barras) logo depois do `P|`, e `E|` (eixo 3D das
/// barras) logo depois de cada `P|` com eixo. Só é gravado quando alguma posição tem conjuntos.
const VERSAO_ESQUEMA: i16 = 3;
/// Esquema gravado quando nenhuma posição tem conjuntos: o mesmo que versões anteriores leem.
const VERSAO_ESQUEMA_SEM_CONJUNTOS: i16 = 2;
/// Esquema mais antigo ainda lido (sem linhas `E|` nem `C|`).
const VERSAO_ESQUEMA_ANTIGO: i16 = 1;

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

pub(crate) fn garantir_camada(host: &mut dyn HostApi, nome: &str) {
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

/// Lê `x,y,z;x,y,z;...` (metros) de uma linha `E|`. Ponto sem três coordenadas ou não finito é erro.
fn parsear_eixo(texto: &str) -> Result<Vec<[f64; 3]>, String> {
    texto
        .split(';')
        .map(|ponto| {
            let coords: Vec<&str> = ponto.split(',').collect();
            let [x, y, z] = coords.as_slice() else {
                return Err(format!("ponto de eixo sem 3 coordenadas: «{ponto}»"));
            };
            let mut valores = [0.0_f64; 3];
            for (destino, texto_coord) in valores.iter_mut().zip([x, y, z]) {
                let valor = texto_coord
                    .parse::<f64>()
                    .map_err(|_| format!("coordenada inválida no eixo: «{ponto}»"))?;
                if !valor.is_finite() {
                    return Err(format!("coordenada não finita no eixo: «{ponto}»"));
                }
                *destino = valor;
            }
            Ok(valores)
        })
        .collect()
}

/// Converte uma [`ListaDeFerros`] para entradas do XRecord `ARMADURAS`.
pub(crate) fn lista_para_entradas(lista: &ListaDeFerros) -> Vec<XRecordEntry> {
    let mut entradas = Vec::with_capacity(1 + lista.posicoes.len() + lista.avisos.len());
    let esquema = if lista.posicoes.iter().any(|p| !p.conjuntos.is_empty()) {
        VERSAO_ESQUEMA
    } else {
        VERSAO_ESQUEMA_SEM_CONJUNTOS
    };
    entradas.push(XRecordEntry::int16(70, esquema));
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
        if !p.conjuntos.is_empty() {
            let tamanhos: Vec<String> = p.conjuntos.iter().map(u32::to_string).collect();
            entradas.push(XRecordEntry::string(
                1,
                format!("C|{}|{}", p.pos, tamanhos.join(",")),
            ));
        }
        for eixo in &p.eixos {
            let pontos: Vec<String> = eixo
                .iter()
                .map(|&[x, y, z]| format!("{x:.4},{y:.4},{z:.4}"))
                .collect();
            entradas.push(XRecordEntry::string(
                1,
                format!("E|{}|{}", p.pos, pontos.join(";")),
            ));
        }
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
    let esquema = match (primeira.code, &primeira.value) {
        (70, XRecordValue::Int16(v)) if (VERSAO_ESQUEMA_ANTIGO..=VERSAO_ESQUEMA).contains(v) => *v,
        (70, XRecordValue::Int16(v)) => {
            return Err(format!(
                "esquema de armaduras {v} desconhecido (esperado de {VERSAO_ESQUEMA_ANTIGO} a {VERSAO_ESQUEMA})"
            ));
        }
        _ => return Err("XRecord de armaduras sem versão (código 70)".to_owned()),
    };

    let mut lista = ListaDeFerros::default();
    for entrada in entradas.iter().skip(1) {
        let XRecordValue::String(texto) = &entrada.value else {
            return Err("entrada inesperada no XRecord de armaduras".to_owned());
        };
        if let Some(aviso) = texto.strip_prefix("A|") {
            lista.avisos.push(aviso.to_owned());
            continue;
        }
        if let Some(conjuntos) = texto.strip_prefix("C|") {
            if esquema < VERSAO_ESQUEMA {
                return Err(format!(
                    "linha de conjuntos num esquema {esquema} (só a partir do esquema {VERSAO_ESQUEMA}): «{texto}»"
                ));
            }
            let (pos_txt, lista_txt) = conjuntos
                .split_once('|')
                .ok_or_else(|| format!("registro de conjuntos inválido: «{texto}»"))?;
            let pos = pos_txt
                .parse::<u32>()
                .map_err(|_| format!("posição inválida nos conjuntos: «{texto}»"))?;
            let posicao = lista
                .posicoes
                .last_mut()
                .filter(|p| p.pos == pos)
                .ok_or_else(|| {
                    format!(
                        "conjuntos de N{pos} fora da própria posição (não é a última P|): «{texto}»"
                    )
                })?;
            if !posicao.conjuntos.is_empty() {
                return Err(format!("conjuntos de N{pos} repetidos: «{texto}»"));
            }
            posicao.conjuntos = parsear_conjuntos(lista_txt)?;
            continue;
        }
        if let Some(eixo) = texto.strip_prefix("E|") {
            let (pos_txt, pontos_txt) = eixo
                .split_once('|')
                .ok_or_else(|| format!("registro de eixo inválido: «{texto}»"))?;
            let pos = pos_txt
                .parse::<u32>()
                .map_err(|_| format!("posição inválida no eixo: «{texto}»"))?;
            let barra = parsear_eixo(pontos_txt)?;
            let posicao = lista
                .posicoes
                .iter_mut()
                .find(|p| p.pos == pos)
                .ok_or_else(|| format!("eixo de N{pos} antes da própria posição"))?;
            posicao.eixos.push(barra);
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
            eixos: Vec::new(),
            conjuntos: Vec::new(),
        });
    }
    for posicao in &lista.posicoes {
        if posicao.conjuntos.is_empty() {
            continue;
        }
        let soma: u64 = posicao.conjuntos.iter().map(|&n| u64::from(n)).sum();
        if usize::try_from(soma).ok() != Some(posicao.eixos.len()) {
            return Err(format!(
                "conjuntos não batem com os eixos da posição N{}: {soma} barras em conjuntos, {} eixos lidos",
                posicao.pos,
                posicao.eixos.len()
            ));
        }
    }
    Ok(lista)
}

/// Lê `n1,n2,...` de uma linha `C|`: inteiros maiores que zero.
fn parsear_conjuntos(texto: &str) -> Result<Vec<u32>, String> {
    texto
        .split(',')
        .map(|t| match t.parse::<u32>() {
            Ok(n) if n > 0 => Ok(n),
            _ => Err(format!("número de barras inválido no conjunto: «{t}»")),
        })
        .collect()
}

pub(crate) fn gravar_lista_dwg(
    host: &mut dyn HostApi,
    lista: &ListaDeFerros,
) -> Result<(), String> {
    let entradas = lista_para_entradas(lista);
    if host.read_xrecord(DICIONARIO, NOME_XRECORD).is_ok() {
        host.update_xrecord(DICIONARIO, NOME_XRECORD, entradas)
            .map(|_| ())
    } else {
        host.create_xrecord(DICIONARIO, NOME_XRECORD, entradas)
            .map(|_| ())
    }
}

/// Lê a lista de armaduras gravada no XRecord `ARMADURAS` do desenho (só a do Revit: os comandos que leem a lista
/// completa usam `conjunto_dwg::ler_lista_completa`). Nos testes, é a leitura direta do XRecord.
#[cfg(test)]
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

/// Tolerância da caixa dos eixos na conferência de «já lançada» (I7), em metros: 1 mm. `civil_base::tol` não tem
/// tolerância de 1 mm; o IFC grava os eixos com 9 casas (desvio medido de 1e-9 m na ida e volta); 1 mm cobre com folga,
/// então a mesma barra bate bem abaixo de 1 mm.
pub(crate) const TOL_CAIXA_EIXOS_M: f64 = 1e-3;

/// Diferença de comprimento, em cm inteiros, entre a posição do arquivo e o conjunto lançado de menor id do mesmo N
/// que ainda é a mesma barra (m1, pendência do B1): com mesmo aço e mesma bitola, a posição entra e vai para as
/// suspeitas (reeditar ou apagar um conjunto pode trocar o N em 1 cm). Diferença de 2 cm ou mais entra sem aviso;
/// diferença 0 é a regra de sempre (ver [`sem_ja_lancadas`]).
const TOL_COMPRIMENTO_SUSPEITA_CM: u32 = 1;

/// Conferência de I1a: posições do arquivo já lançadas no desenho (puladas) e suspeitas (mesma barra, outra quantidade,
/// outro comprimento ou eixos em outro lugar).
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct ConferenciaLancados {
    /// Quantas posições do arquivo estão em `pos_ja_lancadas` (contagem da mensagem).
    pub(crate) ja_lancadas: usize,
    /// Números das posições do arquivo cujos conjuntos lançados batem em tudo (N, barra, quantidade e eixos): não entram de novo.
    pub(crate) pos_ja_lancadas: Vec<u32>,
    /// Números das posições com a mesma barra lançada, mas com quantidade, comprimento (até [`TOL_COMPRIMENTO_SUSPEITA_CM`])
    /// ou eixos diferentes: entram, e são avisadas.
    pub(crate) suspeitas: Vec<u32>,
}

/// Caixa envolvente dos pontos de eixo: `[x_min, y_min, z_min, x_max, y_max, z_max]`. Sem ponto, `None`.
pub(crate) fn caixa_de_eixos<'a>(pontos: impl Iterator<Item = &'a [f64; 3]>) -> Option<[f64; 6]> {
    let mut caixa: Option<[f64; 6]> = None;
    for [x, y, z] in pontos.copied() {
        caixa = Some(match caixa {
            None => [x, y, z, x, y, z],
            Some([x0, y0, z0, x1, y1, z1]) => [
                x0.min(x),
                y0.min(y),
                z0.min(z),
                x1.max(x),
                y1.max(y),
                z1.max(z),
            ],
        });
    }
    caixa
}

/// Os eixos da posição do arquivo batem com os dos conjuntos lançados do mesmo N: as duas caixas envolventes saem iguais
/// com a tolerância de [`TOL_CAIXA_EIXOS_M`] em cada um dos seis números. Sem eixo de um dos lados, não batem.
fn eixos_batem(p: &PosicaoLista, do_n: &[&ConjuntoModelado], passo_rad: f64) -> bool {
    let Some(caixa_arquivo) = caixa_de_eixos(p.eixos.iter().flatten()) else {
        return false;
    };
    let mut pontos_lancados: Vec<[f64; 3]> = Vec::new();
    for c in do_n {
        let Ok(eixos) = conjuntos_ifc::eixos_do_modelado(c, passo_rad) else {
            return false;
        };
        pontos_lancados.extend(eixos.iter().flatten().copied());
    }
    caixa_de_eixos(pontos_lancados.iter()).is_some_and(|caixa_lancada| {
        caixa_arquivo
            .iter()
            .zip(caixa_lancada.iter())
            .all(|(a, b)| (a - b).abs() <= TOL_CAIXA_EIXOS_M)
    })
}

/// Regra I1a/I7 (função pura): tira da lista do arquivo as posições já lançadas no desenho como conjuntos modelados.
/// Para cada posição `p`, juntam-se os conjuntos de mesmo N. Se existem, todos têm o aço e a bitola de `p`, e o
/// comprimento unitário do de menor id do N (o que o quadro usa) é o de `p`, a posição é a mesma barra. Então ela sai
/// (já lançada) só se, além disso, a soma das quantidades bate com `p.quantidade` e a caixa dos eixos bate com a dos
/// lançados (ver [`eixos_batem`]). Com a mesma barra e outra soma ou outros eixos, entra e vai para as suspeitas.
/// Com mesmo aço e mesma bitola, mas comprimento a até [`TOL_COMPRIMENTO_SUSPEITA_CM`] do de menor id, entra e vai
/// para as suspeitas (m1). Sem conjunto de mesmo N, com barra diferente, ou com diferença de comprimento maior, entra
/// sem aviso. O comprimento não é comparado com os demais conjuntos do N (B1: o arredondamento ao cm é por conjunto).
pub(crate) fn sem_ja_lancadas(
    lista: ListaDeFerros,
    lancados: &[ConjuntoModelado],
) -> (ListaDeFerros, ConferenciaLancados) {
    let passo_rad = conjunto_dwg::PASSO_GRAUS.to_radians();
    let mut conferencia = ConferenciaLancados::default();
    let mut posicoes = Vec::with_capacity(lista.posicoes.len());
    for p in lista.posicoes {
        let do_n: Vec<&ConjuntoModelado> = lancados.iter().filter(|c| c.pos == p.pos).collect();
        let mesmo_aco = do_n.iter().all(|c| c.aco == p.aco);
        let mesma_bitola = do_n.iter().all(|c| c.bitola == p.bitola);
        // Sem conjunto de mesmo N não há diferença: `None` (entra sem aviso, como antes).
        let diferenca_cm = do_n
            .iter()
            .min_by_key(|c| c.id)
            .and_then(|primeiro| primeiro.c_unt_cm().ok())
            .map(|comprimento| comprimento.abs_diff(p.c_unt_cm));
        let mesma_barra = mesmo_aco && mesma_bitola && diferenca_cm == Some(0);
        let quase_a_mesma_barra = mesmo_aco
            && mesma_bitola
            && diferenca_cm.is_some_and(|d| (1..=TOL_COMPRIMENTO_SUSPEITA_CM).contains(&d));
        if quase_a_mesma_barra {
            conferencia.suspeitas.push(p.pos);
            posicoes.push(p);
            continue;
        }
        if !mesma_barra {
            posicoes.push(p);
            continue;
        }
        let soma: u64 = do_n.iter().map(|c| u64::from(c.distribuicao.n)).sum();
        if soma == u64::from(p.quantidade) && eixos_batem(&p, &do_n, passo_rad) {
            conferencia.ja_lancadas += 1;
            conferencia.pos_ja_lancadas.push(p.pos);
        } else {
            conferencia.suspeitas.push(p.pos);
            posicoes.push(p);
        }
    }
    let lista = ListaDeFerros {
        posicoes,
        avisos: lista.avisos,
    };
    (lista, conferencia)
}

/// Lista os N (até 10; o resto vira «…»), como `N1, N2, …`.
pub(crate) fn lista_de_ns(ns: &[u32]) -> String {
    let mut itens: Vec<String> = ns.iter().take(10).map(|n| format!("N{n}")).collect();
    if ns.len() > 10 {
        itens.push("…".to_owned());
    }
    itens.join(", ")
}

/// Mensagens de I1a, uma linha cada, só com contagem > 0. Até 10 N em cada lista (já lançadas e suspeitas).
fn mensagens_de_lancados(conferencia: &ConferenciaLancados) -> Vec<String> {
    let mut mensagens = Vec::new();
    if conferencia.ja_lancadas > 0 {
        mensagens.push(format!(
            "{} posição(ões) do arquivo já estão no desenho como conjuntos lançados e não foram importadas de novo ({}).",
            conferencia.ja_lancadas,
            lista_de_ns(&conferencia.pos_ja_lancadas)
        ));
    }
    if !conferencia.suspeitas.is_empty() {
        mensagens.push(format!(
            "{} posição(ões) do arquivo têm a mesma barra de conjuntos lançados no desenho, com outra quantidade, outro comprimento ou em outro lugar: confira se o aço não entrou em dobro ({}).",
            conferencia.suspeitas.len(),
            lista_de_ns(&conferencia.suspeitas)
        ));
    }
    mensagens
}

/// Conta, para a mensagem final, as posições que casaram (`casaram`), as novas e as que saíram.
fn contar_reimportacao(
    antiga: Option<&ListaDeFerros>,
    final_: &ListaDeFerros,
) -> (usize, usize, usize) {
    let Some(antiga) = antiga else {
        return (0, final_.posicoes.len(), 0);
    };
    let existe = |n: u32, lista: &ListaDeFerros| lista.posicoes.iter().any(|p| p.pos == n);
    let casaram = antiga
        .posicoes
        .iter()
        .filter(|p| !p.avulsa && existe(p.pos, final_))
        .count();
    let novas = final_
        .posicoes
        .iter()
        .filter(|p| !existe(p.pos, antiga))
        .count();
    let sairam = antiga
        .posicoes
        .iter()
        .filter(|p| !p.avulsa && !existe(p.pos, final_))
        .count();
    (casaram, novas, sairam)
}

/// Mensagens do concreto gravado: os avisos do leitor (no máximo 20) e a contagem.
fn emitir_concreto(host: &mut dyn HostApi, leitura: &aco_lista::LeituraConcreto) {
    for linha in armadura_concreto::linhas_avisos_concreto(&leitura.avisos) {
        host.push_info(&linha);
    }
    let (pecas, solidos, aberturas) = armadura_concreto::contar(&leitura.pecas);
    host.push_info(&format!(
        "{COMANDO_IFC}: concreto: {pecas} peças, {solidos} sólidos, {aberturas} aberturas guardados no desenho"
    ));
}

/// Lê o arquivo IFC em `caminho` e grava a lista no XRecord `ARMADURAS`. Se o desenho já tem
/// lista, a nova é mesclada nela: avulsas, ajustes `VAR.` e números de posição são preservados.
/// Se o XRecord existe mas não lê, nada é gravado.
pub(crate) fn executar_ifc_com_caminho(host: &mut dyn HostApi, caminho: &Path) {
    if tem_aecc(host) && !tem_projeto(host) && host.read_xrecord(DICIONARIO, NOME_XRECORD).is_err()
    {
        host.push_info(&format!(
            "aviso: {COMANDO_IFC}: desenho com objetos do Civil 3D (AECC); dados de armaduras \
             serão gravados em TRSUL_CIVIL sem alterar os objetos AECC."
        ));
    }
    let (nova, n_gravado) = match ListaDeFerros::ler_arquivo_com_origem(caminho) {
        Ok(par) => par,
        Err(e) => {
            host.push_error(&format!("{COMANDO_IFC}: {e}"));
            return;
        }
    };
    let concreto = match armadura_concreto::ler_concreto_do_arquivo(caminho) {
        Ok(leitura) => leitura,
        Err(e) => {
            host.push_error(&format!("{COMANDO_IFC}: {e}"));
            return;
        }
    };
    let tem_concreto = !concreto.pecas.is_empty();
    let sem_barras = nova.posicoes.is_empty();
    if !tem_concreto && sem_barras && !concreto.avisos.is_empty() {
        // IFC só de concreto, e nenhuma peça se leu: não há o que gravar. Seguir adiante mesclaria uma lista
        // vazia e tiraria do desenho todas as posições importadas.
        for aviso in &nova.avisos {
            host.push_info(&format!("aviso: {aviso}"));
        }
        for linha in armadura_concreto::linhas_avisos_concreto(&concreto.avisos) {
            host.push_info(&linha);
        }
        host.push_error(&format!(
            "{COMANDO_IFC}: o IFC não tem armaduras e nenhuma peça de concreto dele foi lida; nada foi gravado"
        ));
        return;
    }
    if tem_concreto && sem_barras {
        // R3: IFC só de concreto. A lista de armaduras do desenho não é lida nem tocada.
        host.begin_undo_group("TRSul: importar armaduras IFC");
        let gravacao = armadura_concreto::gravar_concreto_dwg(host, &concreto.pecas);
        host.end_undo_group();
        if let Err(motivo) = gravacao {
            host.push_error(&format!("{COMANDO_IFC}: {motivo}"));
            return;
        }
        host.set_dirty();
        for aviso in &nova.avisos {
            host.push_info(&format!("aviso: {aviso}"));
        }
        host.push_info(&format!(
            "{COMANDO_IFC}: o IFC não tem armaduras; a lista de armaduras do desenho ficou como estava"
        ));
        emitir_concreto(host, &concreto);
        return;
    }
    // I1a: só com N gravado pelo TRSul (arquivo do Revit não tem o conjunto de mesmo N como garantia). As posições já
    // lançadas no desenho saem antes da mescla; sem registro legível, a conferência não roda (sem aviso); o erro do
    // piso, logo abaixo, para o comando.
    let mut conferencia = ConferenciaLancados::default();
    // Ids dos conjuntos que já tiraram uma posição do arquivo: não tiram outro conjunto igual a eles.
    let mut lancados: Vec<u32> = Vec::new();
    let nova = if n_gravado {
        match conjunto_dwg::ler_registro(host) {
            Ok(registro) => {
                let (filtrada, conferido) = sem_ja_lancadas(nova, &registro.conjuntos);
                lancados.extend(
                    registro
                        .conjuntos
                        .iter()
                        .filter(|c| conferido.pos_ja_lancadas.contains(&c.pos))
                        .map(|c| c.id),
                );
                conferencia = conferido;
                filtrada
            }
            // Sem registro legível, a conta segue como antes; o erro do piso, logo abaixo, para o comando.
            Err(_) => nova,
        }
    } else {
        nova
    };
    // Os conjuntos já convertidos (marcas vivas) saem da lista antes da mescla, no IFC do Revit e no
    // do TRSul; marcas ilegíveis param o comando sem gravar nada.
    let tirados = match convertidos_dwg::tirar_do_ifc(host, nova, lancados) {
        Ok(tirados) => tirados,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO_IFC}: {motivo}; nada foi gravado"));
            return;
        }
    };
    let mut mensagens_convertidos = tirados.mensagens(n_gravado);
    // Num N que mudou (conjunto editado ou apagado), o conjunto que ficou igual também não entra de novo.
    let (nova, iguais) = if n_gravado {
        convertidos_dwg::sem_conjuntos_iguais(host, tirados.lista, &tirados.consumidos)
    } else {
        (tirados.lista, 0)
    };
    if iguais > 0 {
        mensagens_convertidos.push(format!(
            "{iguais} conjunto(s) do arquivo já estão iguais no desenho: não importado(s) de novo"
        ));
    }
    let convertidas_tiradas = tirados.casaram > 0 || iguais > 0;
    if n_gravado {
        // Um N que saiu da lista deixa de ser suspeito.
        conferencia
            .suspeitas
            .retain(|n| nova.posicoes.iter().any(|p| p.pos == *n));
        // Trecho de um convertido dividido, ou versão antiga de um convertido editado: a barra entra, com o aviso.
        match convertidos_dwg::no_lugar_de_convertido(host, &nova) {
            Ok(ns) => conferencia.suspeitas.extend(ns),
            Err(motivo) => {
                host.push_error(&format!("{COMANDO_IFC}: {motivo}; nada foi gravado"));
                return;
            }
        }
        conferencia.suspeitas.sort_unstable();
        conferencia.suspeitas.dedup();
    }
    let antiga = match host.read_xrecord(DICIONARIO, NOME_XRECORD) {
        Err(_) => None,
        Ok(entradas) => match entradas_para_lista(&entradas) {
            Ok(a) => Some(a),
            Err(motivo) => {
                host.push_error(&format!(
                    "{COMANDO_IFC}: lista de armaduras do desenho ilegível ({motivo}); nada foi gravado"
                ));
                return;
            }
        },
    };
    // O piso é o maior N já usado por conjunto modelado: as posições novas não repetem o N dele.
    let piso = match conjunto_dwg::ler_registro(host) {
        Ok(registro) => registro.piso(),
        Err(motivo) => {
            host.push_error(&format!("{COMANDO_IFC}: {motivo}; nada foi gravado"));
            return;
        }
    };
    // I6: arquivo do TRSul cujas posições estão todas já lançadas no desenho (ou convertidas) não grava nada: a lista
    // do desenho (Revit, quadro, XRecord) fica como estava. Sem grupo de desfazer vazio, sem mescla. Arquivo que já vem
    // sem posição nenhuma (nenhuma pulada, nenhuma tirada) segue o caminho de antes.
    if n_gravado
        && nova.posicoes.is_empty()
        && (!conferencia.pos_ja_lancadas.is_empty() || convertidas_tiradas)
    {
        for mensagem in &mensagens_convertidos {
            host.push_info(mensagem);
        }
        for aviso in &nova.avisos {
            host.push_info(&format!("aviso: {aviso}"));
        }
        for mensagem in mensagens_de_lancados(&conferencia) {
            host.push_info(&format!("aviso: {mensagem}"));
        }
        host.push_info(&format!(
            "{COMANDO_IFC}: Nada novo a importar: as posições do arquivo já estão lançadas neste desenho."
        ));
        return;
    }
    // N gravado no arquivo (IFC do civil) vale na mescla; IFC do Revit segue a regra antiga. Sem lista e sem conjunto
    // (piso 0), a lista entra com os N do arquivo; com piso e sem lista, renumera como antes.
    let (lista, mensagens) = match &antiga {
        Some(a) => {
            let (mesclada, relatorio) = a.mesclar_reimportacao_com_n(nova, piso, n_gravado);
            (mesclada, relatorio.mensagens)
        }
        None if piso == 0 => (nova, Vec::new()),
        None => {
            let (numerada, relatorio) =
                ListaDeFerros::default().mesclar_reimportacao_com_piso(nova, piso);
            (numerada, relatorio.mensagens)
        }
    };
    let (casaram, novas, sairam) = contar_reimportacao(antiga.as_ref(), &lista);
    let resumo = match lista.resumo(0.0) {
        Ok(r) => r,
        Err(e) => {
            host.push_error(&format!("{COMANDO_IFC}: {e}"));
            return;
        }
    };

    host.begin_undo_group("TRSul: importar armaduras IFC");
    if tem_concreto {
        // R1: o concreto é substituído antes da lista, no mesmo grupo de desfazer.
        if let Err(motivo) = armadura_concreto::gravar_concreto_dwg(host, &concreto.pecas) {
            host.end_undo_group();
            host.push_error(&format!("{COMANDO_IFC}: {motivo}"));
            return;
        }
        host.set_dirty();
    }
    let gravacao = gravar_lista_dwg(host, &lista);
    host.end_undo_group();

    if let Err(motivo) = gravacao {
        // Com o concreto já trocado no mesmo grupo, a mensagem diz que ele ficou no desenho.
        let motivo = if tem_concreto {
            format!("{motivo}; o concreto do IFC já foi guardado no desenho")
        } else {
            motivo
        };
        host.push_error(&format!("{COMANDO_IFC}: {motivo}"));
        return;
    }
    host.set_dirty();

    for mensagem in &mensagens {
        host.push_info(&format!("aviso: {mensagem}"));
    }
    for mensagem in &mensagens_convertidos {
        host.push_info(mensagem);
    }
    for aviso in &lista.avisos {
        host.push_info(&format!("aviso: {aviso}"));
    }
    for mensagem in mensagens_de_lancados(&conferencia) {
        host.push_info(&format!("aviso: {mensagem}"));
    }
    host.push_info(&format!(
        "{COMANDO_IFC}: {} posições na lista importada ({casaram} casaram, {novas} novas, {sairam} saíram), {} barras, {:.2} kg (sem perda) gravadas no desenho",
        lista.posicoes.len(),
        resumo.total_barras,
        resumo.total_sem_perda_kg
    ));
    if tem_concreto {
        emitir_concreto(host, &concreto);
        return;
    }
    for linha in armadura_concreto::linhas_avisos_concreto(&concreto.avisos) {
        host.push_info(&linha);
    }
    if host
        .read_xrecord(DICIONARIO, armadura_concreto::NOME_CONCRETO)
        .is_ok()
    {
        // R2: sem concreto no IFC, o concreto guardado no desenho não é tocado.
        host.push_info(&format!(
            "{COMANDO_IFC}: o IFC não tem peça de concreto lida; o concreto guardado no desenho ficou como estava"
        ));
    }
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
                }))
                .with_row(DialogRow::single(DialogControl::Text {
                    id: "cota_a".into(),
                    label: "Cota A (cm)".into(),
                    default: String::new(),
                }))
                .with_row(DialogRow::single(DialogControl::Text {
                    id: "cota_b".into(),
                    label: "Cota B (cm)".into(),
                    default: String::new(),
                }))
                .with_row(DialogRow::single(DialogControl::Text {
                    id: "cota_c".into(),
                    label: "Cota C (cm)".into(),
                    default: String::new(),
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
            let formato = if formato.is_empty() {
                "00".to_owned()
            } else {
                formato
            };
            // Cotas opcionais em cm: vazio = não informada; preenchida tem de ser inteira e > 0.
            let cota = |letra: char| -> Result<Option<u32>, String> {
                let campo = format!("cota_{}", letra.to_ascii_lowercase());
                let s = texto(&campo);
                if s.is_empty() {
                    return Ok(None);
                }
                match s.parse::<u32>() {
                    Ok(v) if v > 0 => Ok(Some(v)),
                    _ => Err(format!(
                        "cota {letra} inválida: use um número inteiro maior que zero (cm)"
                    )),
                }
            };
            let cota_a = cota('A')?;
            let cota_b = cota('B')?;
            let cota_c = cota('C')?;
            let pede_ab = matches!(formato.as_str(), "11" | "17" | "16" | "21" | "51");
            if pede_ab && (cota_a.is_none() || cota_b.is_none()) {
                return Err(format!("formato {formato} pede as cotas A e B"));
            }
            // Reta (00/01): A = cota A ou, vazia, o comprimento unitário.
            let a = if matches!(formato.as_str(), "00" | "01") {
                Some(cota_a.unwrap_or(c_unt_cm))
            } else {
                cota_a
            };
            let parametros_cm: Vec<(char, i32)> = [('A', a), ('B', cota_b), ('C', cota_c)]
                .into_iter()
                .filter_map(|(letra, valor)| {
                    valor.map(|v| (letra, i32::try_from(v).unwrap_or(i32::MAX)))
                })
                .collect();
            Ok(NovaAvulsa {
                aco,
                bitola,
                quantidade,
                c_unt_cm,
                formato,
                parametros_cm,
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
    // Sem XRecord, a avulsa inicia a lista; XRecord ilegível não é sobrescrito.
    let mut lista = match host.read_xrecord(DICIONARIO, NOME_XRECORD) {
        Err(_) => ListaDeFerros::default(),
        Ok(entradas) => match entradas_para_lista(&entradas) {
            Ok(l) => l,
            Err(motivo) => {
                let msg =
                    format!("lista de armaduras do desenho ilegível ({motivo}); nada foi gravado");
                host.push_error(&format!("{COMANDO_AVULSA}: {msg}"));
                return Err(msg);
            }
        },
    };
    // O piso é o maior N já usado por conjunto modelado: a avulsa não repete o N dele.
    let piso = match conjunto_dwg::ler_registro(host) {
        Ok(registro) => registro.piso(),
        Err(motivo) => {
            let msg = format!("{motivo}; nada foi gravado");
            host.push_error(&format!("{COMANDO_AVULSA}: {msg}"));
            return Err(msg);
        }
    };
    let avisos_antes = lista.avisos.len();
    let pos = lista.adicionar_avulsa_com_piso(nova, piso).map_err(|e| {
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
    let lista = match conjunto_dwg::ler_lista_completa(host, MSG_SEM_LISTA) {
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
    let situacao_xlsx = gravar_xlsx_da_lista(host, &lista, PERDA_PADRAO);
    host.push_info(&format!(
        "{COMANDO_LISTA}: quadro com {} posições na camada {CAMADA_QUADRO}; {situacao_csv}; {situacao_xlsx}",
        lista.posicoes.len()
    ));
    avisos_da_lista(host);
}

/// Avisos do `TRS_LISTAFERROS`, depois da mensagem normal: conjuntos cujas barras no desenho não batem com o `n` do
/// registro (ERASE ou COPY mexem nas barras, não na lista). Uma linha por aviso, e a última diz como tirar um
/// conjunto sem barras.
fn avisos_da_lista(host: &mut dyn HostApi) {
    let Ok(registro) = conjunto_dwg::ler_registro(host) else {
        return;
    };
    let avisos = conjunto_dwg::avisos_de_contagem(host, &registro);
    if avisos.is_empty() {
        return;
    }
    for linha in &avisos {
        host.push_info(&format!("{COMANDO_LISTA}: aviso: {linha}"));
    }
    host.push_info(&format!(
        "{COMANDO_LISTA}: aviso: a lista segue o registro; para tirar um conjunto sem barras, rode TRS_CONJUNTOAPAGAR e tecle Enter sem selecionar nada"
    ));
}

/// Grava a lista de ferros em `<desenho>-ferros.xlsx`, ao lado do desenho. Erro ao montar ou gravar
/// vira aviso e o comando segue (o quadro e o CSV já saíram). Devolve a situação para a mensagem.
fn gravar_xlsx_da_lista(
    host: &mut dyn HostApi,
    lista: &ListaDeFerros,
    perda_fracao: f64,
) -> String {
    let bytes = match civil_cli::cmd_ferros::xlsx_da_lista(lista, perda_fracao) {
        Ok(b) => b,
        Err(erro) => {
            host.push_info(&format!("aviso: {}", erro.mensagem));
            return "XLSX não gravado".to_owned();
        }
    };
    let (situacao, aviso) = csv_saida::gravar_xlsx_ao_lado(host, "ferros", &bytes);
    if let Some(aviso) = aviso {
        host.push_info(&format!("aviso: {aviso}"));
    }
    situacao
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

/// Desenha os detalhes dobrados a partir da lista gravada no DWG. Não há corte: as barras
/// fictícias foram retiradas e o corte com chamadas automáticas ainda não está disponível.
pub(crate) fn executar_chamadas(host: &mut dyn HostApi) {
    let plano = match PlanoCorte::xy(0.0, 1.0) {
        Ok(p) => p,
        Err(e) => {
            host.push_error(&format!("{COMANDO_CHAMADAS}: {e}"));
            return;
        }
    };
    executar_chamadas_com_corte(host, &[], &plano, 0.30, &BTreeMap::new());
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
    let lista = match conjunto_dwg::ler_lista_completa(host, MSG_SEM_LISTA) {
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

    // 3. Detalhes dobrados + etiquetas (N96 Ø12.5 mm C/15 cm C=500 cm), a partir de (15, 0),
    // um abaixo do outro, à direita do quadro da lista (largura 11,4 na origem).
    let mut y_detalhe = 0.0_f64;
    let mut sem_detalhe: Vec<u32> = Vec::new();
    let mut detalhes_desenhados: usize = 0;
    for p in &lista.posicoes {
        let Some(dobra) = TipoDobra::de_posicao(p) else {
            sem_detalhe.push(p.pos);
            continue;
        };
        let esp = espacamentos_cm.get(&p.pos).copied();
        let Ok(det) = gerar_detalhe_dobrado(p.pos, p.bitola, esp, p.c_unt_cm, dobra, 0.01) else {
            continue;
        };
        let deslocar = |pt: [f64; 2]| -> [f64; 2] { [pt[0] + 15.0, pt[1] + y_detalhe] };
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
        detalhes_desenhados += 1;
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

    if barras.is_empty() {
        host.push_info(&format!(
            "{COMANDO_CHAMADAS}: {detalhes_desenhados} detalhes desenhados (corte com chamadas automáticas ainda não disponível)"
        ));
    } else {
        host.push_info(&format!(
            "{COMANDO_CHAMADAS}: {} barras no corte, {} chamadas agrupadas, {} detalhes desenhados",
            elementos.len(),
            chamadas.len(),
            detalhes_desenhados
        ));
    }
    if !sem_detalhe.is_empty() {
        let nomes: Vec<String> = sem_detalhe.iter().map(|pos| format!("N{pos}")).collect();
        host.push_info(&format!(
            "aviso: TRS_CHAMADAS: sem detalhe automático para {} (formato não reconhecido ou cotas faltando)",
            nomes.join(", ")
        ));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use crate::conjuntos_ifc;
    use crate::teste_host::FakeHost;

    /// Janela do `TRS_BARRA` de um U (A e B iguais à C de 56 e 394, Ø conforme a `bitola`: índice 3 = Ø10, 4 = Ø12,5).
    fn mapa_u(a: &str, c: &str, bitola: usize) -> HashMap<String, DialogValue> {
        let mut m: HashMap<String, DialogValue> = HashMap::new();
        let esc = |index: usize| DialogValue::Choice {
            index,
            text: String::new(),
        };
        m.insert("modo".into(), esc(1));
        m.insert("plano".into(), esc(0));
        m.insert("cota_ref".into(), DialogValue::Text("0".into()));
        m.insert("formato".into(), esc(2));
        m.insert("aco".into(), esc(0));
        m.insert("bitola".into(), esc(bitola));
        m.insert("a".into(), DialogValue::Text(a.into()));
        m.insert("b".into(), DialogValue::Text("394".into()));
        m.insert("c".into(), DialogValue::Text(c.into()));
        m.insert("gancho_inicio".into(), esc(0));
        m.insert("gancho_fim".into(), esc(0));
        m.insert("cobrimento".into(), DialogValue::Text("5".into()));
        m.insert("peca".into(), DialogValue::Text("3".into()));
        m.insert("espacamento".into(), DialogValue::Text("15".into()));
        m.insert("quantidade".into(), DialogValue::Text(String::new()));
        m
    }

    /// Lança um U pelo caminho do `TRS_BARRA` (janela e desenho), sem peça.
    fn lancar_u(host: &mut FakeHost, a: &str, c: &str, bitola: usize) {
        let m = mapa_u(a, c, bitola);
        let e = crate::barra::escolhas_de(&m);
        crate::barra::desenhar(
            host,
            &e,
            [0.0, 0.0, 0.0],
            crate::conjunto_janela::campos_do_mapa(&m),
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
    }

    /// Caminho de um arquivo temporário deste teste (apagado antes de usar).
    fn caminho_tmp(nome: &str) -> PathBuf {
        let p =
            std::env::temp_dir().join(format!("h5b-armaduras-{}-{nome}.ifc", std::process::id()));
        let _ = std::fs::remove_file(&p);
        p
    }

    /// Exporta o desenho com «Todas» (IFC4) e devolve o texto do arquivo.
    fn exportar_texto(host: &mut FakeHost, nome: &str) -> String {
        let caminho = caminho_tmp(nome);
        crate::bim::exportar_ifc_para_arquivo(
            host,
            &caminho,
            civil_bim::VersaoIfc::Ifc4,
            "",
            false,
        )
        .expect("exportar");
        let texto = std::fs::read_to_string(&caminho).expect("ler IFC");
        let _ = std::fs::remove_file(&caminho);
        texto
    }

    /// Arquivo sem o `Pset_TRSulArmadura` (como o do Revit): o N não vem gravado.
    fn como_revit(texto: &str) -> String {
        texto.replace("Pset_TRSulArmadura", "Pset_OutroConjunto")
    }

    /// Grava o texto num arquivo temporário e importa no desenho.
    fn importar_texto(host: &mut FakeHost, nome: &str, texto: &str) {
        let caminho = caminho_tmp(nome);
        std::fs::write(&caminho, texto).expect("gravar IFC");
        executar_ifc_com_caminho(host, &caminho);
        let _ = std::fs::remove_file(&caminho);
    }

    /// Uma posição da lista com a barra dada (para a regra pura de I1a).
    fn posicao_lancada(n: u32, aco: Aco, bitola: Bitola, c_cm: u32, q: u32) -> PosicaoLista {
        PosicaoLista {
            pos: n,
            aco,
            bitola,
            quantidade: q,
            c_unt_cm: c_cm,
            formato: "00".to_owned(),
            parametros_cm: vec![('A', 300)],
            avulsa: false,
            ajustada: false,
            quant_modelo: None,
            c_unt_modelo_cm: None,
            bitola_modelo: None,
            eixos: Vec::new(),
            conjuntos: Vec::new(),
        }
    }

    fn lista_de(posicoes: Vec<PosicaoLista>) -> ListaDeFerros {
        ListaDeFerros {
            posicoes,
            avisos: Vec::new(),
        }
    }

    /// Dá à posição do arquivo os eixos do conjunto lançado (I7: sem eixos batendo, a posição não é «já lançada»).
    fn com_eixos_do_lancado(mut p: PosicaoLista, c: &ConjuntoModelado) -> PosicaoLista {
        p.eixos = conjuntos_ifc::eixos_do_modelado(c, conjunto_dwg::PASSO_GRAUS.to_radians())
            .expect("eixos do lançado");
        p
    }

    #[test]
    fn i1a_mesma_barra_e_mesma_quantidade_pula_a_posicao() {
        let mut h = FakeHost::default();
        lancar_u(&mut h, "56", "56", 4);
        let lancados = conjunto_dwg::ler_registro(&h).expect("registro").conjuntos;
        let c = lancados[0].c_unt_cm().expect("comprimento");
        let q = lancados[0].distribuicao.n;
        let nova = lista_de(vec![com_eixos_do_lancado(
            posicao_lancada(1, Aco::CA50, Bitola::D12_5, c, q),
            &lancados[0],
        )]);
        let (saida, conf) = sem_ja_lancadas(nova, &lancados);
        assert!(saida.posicoes.is_empty());
        assert_eq!(conf.ja_lancadas, 1);
        assert!(conf.suspeitas.is_empty());
    }

    #[test]
    fn i1a_mesma_barra_com_outra_quantidade_importa_e_suspeita() {
        let mut h = FakeHost::default();
        lancar_u(&mut h, "56", "56", 4);
        let lancados = conjunto_dwg::ler_registro(&h).expect("registro").conjuntos;
        let c = lancados[0].c_unt_cm().expect("comprimento");
        let q = lancados[0].distribuicao.n;
        let nova = lista_de(vec![posicao_lancada(1, Aco::CA50, Bitola::D12_5, c, q + 4)]);
        let (saida, conf) = sem_ja_lancadas(nova, &lancados);
        assert_eq!(saida.posicoes.len(), 1);
        assert_eq!(conf.ja_lancadas, 0);
        assert_eq!(conf.suspeitas, vec![1]);
    }

    #[test]
    fn i1a_mesmo_n_com_bitola_diferente_importa_sem_suspeita() {
        let mut h = FakeHost::default();
        lancar_u(&mut h, "56", "56", 4);
        let lancados = conjunto_dwg::ler_registro(&h).expect("registro").conjuntos;
        let c = lancados[0].c_unt_cm().expect("comprimento");
        let q = lancados[0].distribuicao.n;
        let nova = lista_de(vec![posicao_lancada(1, Aco::CA50, Bitola::D10, c, q)]);
        let (saida, conf) = sem_ja_lancadas(nova, &lancados);
        assert_eq!(saida.posicoes.len(), 1);
        assert_eq!(conf, ConferenciaLancados::default());
    }

    #[test]
    fn i1a_desenho_sem_modelados_nao_muda_nada() {
        let nova = lista_de(vec![posicao_lancada(1, Aco::CA50, Bitola::D12_5, 300, 5)]);
        let (saida, conf) = sem_ja_lancadas(nova.clone(), &[]);
        assert_eq!(saida, nova);
        assert_eq!(conf, ConferenciaLancados::default());
    }

    /// Um U lançado e a posição do arquivo que o repete (mesma barra, mesma quantidade, eixos iguais).
    fn lancado_e_posicao_igual() -> (Vec<ConjuntoModelado>, PosicaoLista) {
        let mut h = FakeHost::default();
        lancar_u(&mut h, "56", "56", 4);
        let lancados = conjunto_dwg::ler_registro(&h).expect("registro").conjuntos;
        let c = &lancados[0];
        let comprimento = c.c_unt_cm().expect("comprimento");
        let p = com_eixos_do_lancado(
            posicao_lancada(c.pos, c.aco, c.bitola, comprimento, c.distribuicao.n),
            c,
        );
        (lancados, p)
    }

    /// Um segundo conjunto com o mesmo N e a mesma geometria do primeiro (id novo).
    fn segundo_do_mesmo_n(lancados: &mut Vec<ConjuntoModelado>) {
        let mut segundo = lancados[0].clone();
        segundo.id += 1;
        lancados.push(segundo);
    }

    /// Desloca todos os eixos da posição do arquivo por `d` (metros).
    fn deslocar_eixos(p: &mut PosicaoLista, d: [f64; 3]) {
        for ponto in p.eixos.iter_mut().flatten() {
            for (v, dv) in ponto.iter_mut().zip(d) {
                *v += dv;
            }
        }
    }

    /// A posição do arquivo com os eixos deslocados por `d`, conferida contra o U lançado.
    fn conferir_com_eixos_deslocados(d: [f64; 3]) -> (ListaDeFerros, ConferenciaLancados) {
        let (lancados, mut p) = lancado_e_posicao_igual();
        deslocar_eixos(&mut p, d);
        sem_ja_lancadas(lista_de(vec![p]), &lancados)
    }

    #[test]
    fn i8_dois_conjuntos_do_mesmo_n_com_soma_igual_pulam_a_posicao() {
        let (mut lancados, mut p) = lancado_e_posicao_igual();
        segundo_do_mesmo_n(&mut lancados);
        p.quantidade *= 2;
        let (saida, conf) = sem_ja_lancadas(lista_de(vec![p]), &lancados);
        assert!(saida.posicoes.is_empty());
        assert_eq!(conf.pos_ja_lancadas, vec![lancados[0].pos]);
        assert!(conf.suspeitas.is_empty());
    }

    #[test]
    fn i8_dois_conjuntos_do_mesmo_n_com_bitola_diferente_entram_sem_suspeita() {
        let (mut lancados, p) = lancado_e_posicao_igual();
        segundo_do_mesmo_n(&mut lancados);
        lancados[1].bitola = if p.bitola == Bitola::D10 {
            Bitola::D12_5
        } else {
            Bitola::D10
        };
        let (saida, conf) = sem_ja_lancadas(lista_de(vec![p]), &lancados);
        assert_eq!(saida.posicoes.len(), 1);
        assert_eq!(conf, ConferenciaLancados::default());
    }

    #[test]
    fn i8_aco_diferente_entra_sem_suspeita() {
        let (lancados, mut p) = lancado_e_posicao_igual();
        p.aco = if p.aco == Aco::CA50 {
            Aco::CA60
        } else {
            Aco::CA50
        };
        let (saida, conf) = sem_ja_lancadas(lista_de(vec![p]), &lancados);
        assert_eq!(saida.posicoes.len(), 1);
        assert_eq!(conf, ConferenciaLancados::default());
    }

    #[test]
    fn i8_comprimento_diferente_entra_sem_suspeita() {
        let (lancados, mut p) = lancado_e_posicao_igual();
        p.c_unt_cm += 10;
        let (saida, conf) = sem_ja_lancadas(lista_de(vec![p]), &lancados);
        assert_eq!(saida.posicoes.len(), 1);
        assert_eq!(conf, ConferenciaLancados::default());
    }

    #[test]
    fn i8_soma_so_do_primeiro_conjunto_com_total_diferente_e_suspeita() {
        let (mut lancados, p) = lancado_e_posicao_igual();
        segundo_do_mesmo_n(&mut lancados);
        let n_lancado = lancados[0].pos;
        let (saida, conf) = sem_ja_lancadas(lista_de(vec![p]), &lancados);
        assert_eq!(saida.posicoes.len(), 1);
        assert!(conf.pos_ja_lancadas.is_empty());
        assert_eq!(conf.suspeitas, vec![n_lancado]);
    }

    #[test]
    fn i7_caixa_deslocada_50_m_em_x_e_suspeita() {
        let (saida, conf) = conferir_com_eixos_deslocados([50.0, 0.0, 0.0]);
        assert_eq!(saida.posicoes.len(), 1);
        assert!(conf.pos_ja_lancadas.is_empty());
        assert_eq!(conf.suspeitas.len(), 1);
    }

    #[test]
    fn i7_caixa_deslocada_50_m_em_z_e_suspeita() {
        let (saida, conf) = conferir_com_eixos_deslocados([0.0, 0.0, 50.0]);
        assert_eq!(saida.posicoes.len(), 1);
        assert!(conf.pos_ja_lancadas.is_empty());
        assert_eq!(conf.suspeitas.len(), 1);
    }

    #[test]
    fn i7_caixa_deslocada_meio_milimetro_e_pulada() {
        // Tolerância de 1 mm na caixa (I7): 0,5 mm cai dentro.
        let (saida, conf) = conferir_com_eixos_deslocados([0.0005, 0.0, 0.0]);
        assert!(saida.posicoes.is_empty());
        assert_eq!(conf.pos_ja_lancadas.len(), 1);
        assert!(conf.suspeitas.is_empty());
    }

    #[test]
    fn i7_caixa_deslocada_2_mm_e_suspeita() {
        let (saida, conf) = conferir_com_eixos_deslocados([0.002, 0.0, 0.0]);
        assert_eq!(saida.posicoes.len(), 1);
        assert!(conf.pos_ja_lancadas.is_empty());
        assert_eq!(conf.suspeitas.len(), 1);
    }

    /// Soma `d` ao x dos pontos de eixo da posição que estão no x extremo (`maximo`: o maior; senão, o menor). Devolve
    /// quantos pontos mudaram.
    fn mover_x_extremo(p: &mut PosicaoLista, maximo: bool, d: f64) -> usize {
        let xs = p.eixos.iter().flatten().map(|q| q[0]);
        let extremo = if maximo {
            xs.fold(f64::MIN, f64::max)
        } else {
            xs.fold(f64::MAX, f64::min)
        };
        let mut movidos = 0usize;
        for q in p.eixos.iter_mut().flatten() {
            if (q[0] - extremo).abs() < 1e-9 {
                q[0] += d;
                movidos += 1;
            }
        }
        movidos
    }

    #[test]
    fn m5_caixa_so_o_canto_maximo_muda_e_suspeita() {
        // Só o canto de x máximo sai do lugar (42 pontos): a caixa muda, e a posição entra como suspeita.
        let (lancados, mut p) = lancado_e_posicao_igual();
        assert_eq!(mover_x_extremo(&mut p, true, 0.05), 42);
        let (saida, conf) = sem_ja_lancadas(lista_de(vec![p]), &lancados);
        assert_eq!(saida.posicoes.len(), 1);
        assert!(conf.pos_ja_lancadas.is_empty());
        assert_eq!(conf.suspeitas.len(), 1);
    }

    #[test]
    fn m5_caixa_so_o_canto_minimo_muda_para_menos_e_suspeita() {
        // Só o canto de x mínimo sai do lugar, para menos (42 pontos): a caixa muda, e a posição entra como suspeita.
        let (lancados, mut p) = lancado_e_posicao_igual();
        assert_eq!(mover_x_extremo(&mut p, false, -0.05), 42);
        let (saida, conf) = sem_ja_lancadas(lista_de(vec![p]), &lancados);
        assert_eq!(saida.posicoes.len(), 1);
        assert!(conf.pos_ja_lancadas.is_empty());
        assert_eq!(conf.suspeitas.len(), 1);
    }

    #[test]
    fn m5_caixa_deslocada_menos_2_mm_e_suspeita() {
        // Deslocamento negativo de 2 mm (acima da tolerância de 1 mm): entra como suspeita.
        let (saida, conf) = conferir_com_eixos_deslocados([-0.002, 0.0, 0.0]);
        assert_eq!(saida.posicoes.len(), 1);
        assert!(conf.pos_ja_lancadas.is_empty());
        assert_eq!(conf.suspeitas.len(), 1);
    }

    #[test]
    fn m5_arquivo_sem_eixo_com_o_resto_igual_e_suspeita() {
        // Mesma barra, mesma quantidade e sem eixo no arquivo: não há como provar que é a mesma; entra como suspeita.
        let (lancados, mut p) = lancado_e_posicao_igual();
        p.eixos.clear();
        let n = p.pos;
        let (saida, conf) = sem_ja_lancadas(lista_de(vec![p]), &lancados);
        assert_eq!(saida.posicoes.len(), 1);
        assert!(conf.pos_ja_lancadas.is_empty());
        assert_eq!(conf.suspeitas, vec![n]);
    }

    #[test]
    fn i6_arquivo_so_com_lancados_nao_grava_e_deixa_a_lista_do_revit() {
        // Item 4 (I6): lista do Revit de 3 posições + 1 conjunto lançado. O arquivo traz só o conjunto (como o
        // «Só as lançadas»): nada novo, a lista e o XRecord ficam iguais e não há grupo de desfazer.
        let mut h = FakeHost::default();
        lancar_u(&mut h, "56", "56", 4);
        let revit = lista_de(vec![
            posicao_lancada(10, Aco::CA50, Bitola::D10, 200, 4),
            posicao_lancada(11, Aco::CA50, Bitola::D8, 150, 2),
            posicao_lancada(12, Aco::CA50, Bitola::D12_5, 300, 6),
        ]);
        h.xrecords
            .insert(NOME_XRECORD.to_owned(), lista_para_entradas(&revit));
        let xrecord_antes = h.xrecords.get(NOME_XRECORD).cloned();
        let caminho = caminho_tmp("so-lancadas");
        crate::bim::exportar_ifc_para_arquivo(
            &mut h,
            &caminho,
            civil_bim::VersaoIfc::Ifc4,
            "",
            true,
        )
        .expect("exportar");
        let texto = std::fs::read_to_string(&caminho).expect("ler IFC");
        let _ = std::fs::remove_file(&caminho);
        let eventos_antes = h.eventos.len();
        importar_texto(&mut h, "so-lancadas-imp", &texto);
        assert_eq!(h.xrecords.get(NOME_XRECORD).cloned(), xrecord_antes);
        assert!(
            !h.eventos[eventos_antes..]
                .iter()
                .any(|e| e.starts_with("begin:")),
            "{:?}",
            h.eventos
        );
        let lista = conjunto_dwg::lista_do_desenho(&h)
            .expect("lista")
            .expect("há lista");
        let ns: Vec<u32> = lista.posicoes.iter().map(|p| p.pos).collect();
        assert_eq!(ns, vec![10, 11, 12]);
        assert!(
            h.infos.iter().any(|m| m.contains(
                "Nada novo a importar: as posições do arquivo já estão lançadas neste desenho."
            )),
            "{:?}",
            h.infos
        );
    }

    #[test]
    fn nada_novo_com_concreto_no_arquivo_nao_grava_nada() {
        // Nada novo (revisão do rebase, I1): arquivo do TRSul com concreto e só posições já lançadas. Nada é gravado:
        // a lista (XRecord ARMADURAS) e o concreto guardado (XRecord ARMADURA_CONCRETO) ficam iguais byte a byte, sem
        // grupo de desfazer, sem marcar o desenho e sem a mensagem de concreto guardado.
        let mut h = FakeHost::default();
        lancar_u(&mut h, "56", "56", 4);
        let revit = lista_de(vec![
            posicao_lancada(10, Aco::CA50, Bitola::D10, 200, 4),
            posicao_lancada(11, Aco::CA50, Bitola::D8, 150, 2),
            posicao_lancada(12, Aco::CA50, Bitola::D12_5, 300, 6),
        ]);
        h.xrecords
            .insert(NOME_XRECORD.to_owned(), lista_para_entradas(&revit));
        let caminho = caminho_tmp("nada-novo-concreto");
        // IFC2X3, como o de concreto sintético e o de barras sintético dos outros testes (o corpo do concreto é IFC2X3).
        crate::bim::exportar_ifc_para_arquivo(
            &mut h,
            &caminho,
            civil_bim::VersaoIfc::Ifc2x3,
            "",
            true,
        )
        .expect("exportar");
        let barras = std::fs::read_to_string(&caminho).expect("ler IFC");
        let _ = std::fs::remove_file(&caminho);
        // Corpo do concreto sintético dentro do IFC das barras, com os ids deslocados (como o `misto` do corte). As
        // IFCSIUNIT do corpo saem: o leitor de barras acha o fator de comprimento por QUALQUER IFCSIUNIT do arquivo, e
        // as do concreto (centímetros) trocam o das barras (a bitola sai fora do catálogo).
        let concreto = include_str!("../../aco_lista/tests/dados/concreto_sintetico.ifc");
        let corpo = concreto
            .split("DATA;")
            .nth(1)
            .and_then(|t| t.split("ENDSEC;").next())
            .expect("corpo")
            .lines()
            .filter(|linha| !linha.contains("IFCSIUNIT("))
            .collect::<Vec<_>>()
            .join("\n")
            .replace('#', "#9000");
        let fim = barras.rfind("ENDSEC;").expect("fim");
        let texto = format!("{}{corpo}{}", &barras[..fim], &barras[fim..]);
        // Concreto já guardado no desenho, diferente do que o arquivo traz: só as duas primeiras peças do arquivo.
        // Se o ramo «Nada novo» regravasse o concreto, o XRecord mudaria e o teste pega.
        let do_arquivo = aco_lista::ler_ifc_concreto(&texto).expect("concreto do arquivo");
        let previo: Vec<_> = do_arquivo.pecas.iter().take(2).cloned().collect();
        assert!(previo.len() < do_arquivo.pecas.len());
        armadura_concreto::gravar_concreto_dwg(&mut h, &previo).expect("concreto prévio");
        let xrecord_antes = h.xrecords.get(NOME_XRECORD).cloned();
        let concreto_antes = h.xrecords.get(armadura_concreto::NOME_CONCRETO).cloned();
        assert!(concreto_antes.is_some());
        h.sujo = false;
        let eventos_antes = h.eventos.len();
        importar_texto(&mut h, "nada-novo-concreto-imp", &texto);
        assert_eq!(h.xrecords.get(NOME_XRECORD).cloned(), xrecord_antes);
        assert_eq!(
            h.xrecords.get(armadura_concreto::NOME_CONCRETO).cloned(),
            concreto_antes
        );
        assert!(
            !h.eventos[eventos_antes..]
                .iter()
                .any(|e| e.starts_with("begin:")
                    || e.starts_with("create_xrecord:")
                    || e.starts_with("update_xrecord:")),
            "eventos {:?} erros {:?}",
            h.eventos,
            h.erros
        );
        assert!(!h.sujo, "o desenho não deve ser marcado como alterado");
        assert!(
            h.infos.iter().any(|m| m.contains(
                "Nada novo a importar: as posições do arquivo já estão lançadas neste desenho."
            )),
            "{:?}",
            h.infos
        );
        assert!(
            !h.infos
                .iter()
                .any(|m| m.contains("concreto:") && m.contains("guardados no desenho")),
            "{:?}",
            h.infos
        );
    }

    #[test]
    fn i1a_mensagens_listam_ate_dez_ns() {
        let conf = ConferenciaLancados {
            ja_lancadas: 2,
            pos_ja_lancadas: vec![3, 4],
            suspeitas: (1..=12).collect(),
        };
        let msgs = mensagens_de_lancados(&conf);
        assert_eq!(msgs.len(), 2);
        assert!(msgs[0].starts_with("2 posição(ões) do arquivo já estão no desenho"));
        assert!(msgs[1].starts_with("12 posição(ões) do arquivo têm a mesma barra"));
        assert!(
            msgs[1].contains("(N1, N2, N3, N4, N5, N6, N7, N8, N9, N10, …)"),
            "{}",
            msgs[1]
        );
        assert!(mensagens_de_lancados(&ConferenciaLancados::default()).is_empty());
    }

    #[test]
    fn i1a_reimportar_o_proprio_arquivo_nao_dobra_o_aco() {
        let mut h = FakeHost::default();
        lancar_u(&mut h, "56", "56", 4);
        let antes = conjuntos_ifc::conjuntos_do_desenho(&h, false)
            .expect("antes")
            .len();
        let texto = exportar_texto(&mut h, "proprio");
        importar_texto(&mut h, "proprio-imp", &texto);
        assert!(
            h.infos
                .iter()
                .any(|m| m.contains("aviso: 1 posição(ões) do arquivo já estão no desenho")),
            "{:?}",
            h.infos
        );
        let lista = conjunto_dwg::lista_do_desenho(&h).expect("lista");
        assert!(lista.is_none_or(|l| l.posicoes.is_empty()));
        assert_eq!(
            conjuntos_ifc::conjuntos_do_desenho(&h, false)
                .expect("depois")
                .len(),
            antes
        );
    }

    #[test]
    fn i1a_arquivo_do_revit_segue_como_antes_sem_conferir() {
        // Sem N gravado (n_gravado = false), a conferência não roda: a posição entra como antes, sem a mensagem.
        let mut h = FakeHost::default();
        lancar_u(&mut h, "56", "56", 4);
        let texto = como_revit(&exportar_texto(&mut h, "revit"));
        importar_texto(&mut h, "revit-imp", &texto);
        assert!(
            !h.infos.iter().any(|m| m.contains("já estão no desenho")),
            "{:?}",
            h.infos
        );
        let lista = conjunto_dwg::lista_do_desenho(&h)
            .expect("lista")
            .expect("há lista");
        assert_eq!(lista.posicoes.len(), 1);
    }

    #[test]
    fn n_gravado_vale_na_mescla_dois_u_de_mesmo_c_reimportado_fica_n2() {
        // Dois U de mesmo C e cotas trocadas (N1, N2). N1 some na origem; o arquivo sem N1 é reimportado no mesmo destino:
        // a N2 casa pelo N gravado e fica N2 (com o mutante `false` ela casaria pela chave com a N1).
        let mut origem = FakeHost::default();
        lancar_u(&mut origem, "50", "60", 4);
        lancar_u(&mut origem, "60", "50", 4);
        let mut destino = FakeHost::default();
        importar_texto(
            &mut destino,
            "n2-cheio",
            &exportar_texto(&mut origem, "n2-cheio-src"),
        );
        let mut r = conjunto_dwg::ler_registro(&origem).expect("registro");
        assert!(r.remover(1));
        conjunto_dwg::gravar_registro(&mut origem, &r).expect("gravar");
        importar_texto(
            &mut destino,
            "n2-so-n2",
            &exportar_texto(&mut origem, "n2-so-n2-src"),
        );
        let lista = conjunto_dwg::lista_do_desenho(&destino)
            .expect("lista")
            .expect("há lista");
        let numeros: Vec<u32> = lista.posicoes.iter().map(|p| p.pos).collect();
        assert_eq!(numeros, vec![2]);
        assert!(
            lista.posicoes[0].parametros_cm.contains(&('A', 60)),
            "{:?}",
            lista.posicoes[0].parametros_cm
        );
    }

    #[test]
    fn revit_sem_n_gravado_casa_pela_chave_como_antes() {
        // Destino com N1 (A 50) e N2 (A 60), mesma chave. Arquivo do Revit (sem N gravado) com a barra Ø10 e a A 60:
        // pela chave, a A 60 cai na N1 (primeira livre de mesma chave), como antes. Com `true` cairia na N2.
        let mut origem1 = FakeHost::default();
        lancar_u(&mut origem1, "50", "60", 4);
        lancar_u(&mut origem1, "60", "50", 4);
        let mut destino = FakeHost::default();
        importar_texto(
            &mut destino,
            "revit-base",
            &exportar_texto(&mut origem1, "revit-base-src"),
        );
        let mut origem2 = FakeHost::default();
        lancar_u(&mut origem2, "56", "56", 3);
        lancar_u(&mut origem2, "60", "50", 4);
        let texto = como_revit(&exportar_texto(&mut origem2, "revit-src"));
        importar_texto(&mut destino, "revit-imp", &texto);
        let lista = conjunto_dwg::lista_do_desenho(&destino)
            .expect("lista")
            .expect("há lista");
        let numeros: Vec<u32> = lista.posicoes.iter().map(|p| p.pos).collect();
        assert_eq!(numeros, vec![1, 3]);
        assert!(
            lista.posicoes[0].parametros_cm.contains(&('A', 60)),
            "{:?}",
            lista.posicoes[0].parametros_cm
        );
    }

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
    fn chamadas_sem_detalhe_junta_os_n_num_aviso_unico() {
        // N1 (Ø8, formato de vergalhão sem código) não tem detalhe; N2 (Ø12,5, forma 16 com A e B)
        // tem. Esperado: um aviso só citando N1 e a contagem de 1 detalhe desenhado.
        let ifc = r#"ISO-10303-21;
DATA;
#10=IFCSIUNIT(*,.LENGTHUNIT.,.CENTI.,.METRE.);
#30=IFCREINFORCINGBAR('g',#1,'B',$,'CA-50',#1,#31,$,$,1.25,$,500.0,$,$);
#40=IFCRELDEFINESBYPROPERTIES('r',$,$,$,(#30),#41);
#41=IFCPROPERTYSET('p',$,'Pset',$,(#42,#43,#44));
#42=IFCPROPERTYSINGLEVALUE('ISOCD3766ShapeCode',$,IFCLABEL('16'),$);
#43=IFCPROPERTYSINGLEVALUE('ISOCD3766ShapeParameter_A',$,IFCLENGTHMEASURE(50.),$);
#44=IFCPROPERTYSINGLEVALUE('ISOCD3766ShapeParameter_B',$,IFCLENGTHMEASURE(100.),$);
#50=IFCREINFORCINGBAR('g',#1,'B',$,'CA-50',#1,#51,$,$,0.8,$,300.0,$,$);
#60=IFCRELDEFINESBYPROPERTIES('r',$,$,$,(#50),#61);
#61=IFCPROPERTYSET('p',$,'Pset',$,(#62));
#62=IFCPROPERTYSINGLEVALUE('ISOCD3766ShapeCode',$,IFCLABEL('Formato do vergalh\X\E3o 3'),$);
ENDSEC;
END-ISO-10303-21;
"#;
        let mut host = FakeHost::default();
        let pasta = std::env::temp_dir().join(format!("trsul-arm-aviso-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&pasta);
        std::fs::create_dir_all(&pasta).unwrap();
        let ifc_path = pasta.join("sem-detalhe.ifc");
        std::fs::write(&ifc_path, ifc).unwrap();
        host.caminho = Some(pasta.join("prancha.dwg"));

        executar_ifc_com_caminho(&mut host, &ifc_path);
        assert!(host.erros.is_empty(), "{:?}", host.erros);

        let plano = PlanoCorte::xy(0.0, 1.0).unwrap();
        let barras = vec![Barra3D {
            pos: 2,
            inicio: [0.5, 0.5, -0.5],
            fim: [0.5, 0.5, 0.5],
            diametro_mm: 12.5,
        }];
        executar_chamadas_com_corte(&mut host, &barras, &plano, 0.30, &BTreeMap::new());
        assert!(host.erros.is_empty(), "{:?}", host.erros);

        let avisos: Vec<&String> = host
            .infos
            .iter()
            .filter(|m| m.starts_with("aviso: TRS_CHAMADAS"))
            .collect();
        assert_eq!(avisos.len(), 1, "infos: {:?}", host.infos);
        assert!(
            avisos[0].contains("sem detalhe automático para N1 ("),
            "{}",
            avisos[0]
        );
        assert!(
            host.infos
                .iter()
                .any(|m| m.contains("1 detalhes desenhados")),
            "infos: {:?}",
            host.infos
        );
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

    /// Amostras para a conferência independente do `.xlsx` (`civil/scripts/conferir_xlsx.py`), no CI.
    /// Com `TRSUL_XLSX_AMOSTRAS` a pasta é usada e fica; sem ela, uma temporária é apagada no fim.
    #[test]
    fn amostras_xlsx_para_conferencia() {
        let (pasta, apagar) = match std::env::var_os("TRSUL_XLSX_AMOSTRAS") {
            Some(p) => (PathBuf::from(p), false),
            None => (pasta_teste("amostras-xlsx"), true),
        };
        std::fs::create_dir_all(&pasta).unwrap();

        // Lista de ferros: uma posição do IFC e duas avulsas, então o comando da lista.
        let mut host = FakeHost {
            caminho: Some(pasta.join("amostra.dwg")),
            ..FakeHost::default()
        };
        let ifc_path = pasta.join("amostra-entrada.ifc");
        std::fs::write(&ifc_path, ifc_exemplo_simples()).unwrap();
        executar_ifc_com_caminho(&mut host, &ifc_path);
        for nova in [
            NovaAvulsa {
                aco: Aco::CA50,
                bitola: Bitola::D10,
                quantidade: 10,
                c_unt_cm: 500,
                formato: "11".to_owned(),
                parametros_cm: vec![('A', 40), ('B', 145)],
            },
            NovaAvulsa {
                aco: Aco::CA50,
                bitola: Bitola::D12_5,
                quantidade: 3,
                c_unt_cm: 235,
                formato: "11".to_owned(),
                parametros_cm: vec![('A', 40), ('B', 145)],
            },
        ] {
            executar_avulsa(&mut host, nova).unwrap();
        }
        executar_lista(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(pasta.join("amostra-ferros.csv").is_file());
        assert!(pasta.join("amostra-ferros.xlsx").is_file());
        assert!(
            host.infos
                .iter()
                .any(|m| m.contains("; XLSX: ") && m.contains("amostra-ferros.xlsx")),
            "{:?}",
            host.infos
        );

        // Quantitativos BIM: os três elementos do b4, com "Térreo & <cobertura>" no P1 (escape).
        let mut host = FakeHost {
            caminho: Some(pasta.join("obra.dwg")),
            ..FakeHost::default()
        };
        let p1 = civil_bim::ElementoBim::PilarRetangular {
            id: "P1".into(),
            pavimento: "Térreo & <cobertura>".into(),
            base: [0.0, 0.0, 0.0],
            largura: 0.40,
            profundidade: 0.50,
            altura: 3.00,
            rotacao_rad: 0.0,
            material: civil_bim::MaterialConcreto::padrao(),
        };
        let v1 = civil_bim::ElementoBim::VigaRetangular {
            id: "V1".into(),
            pavimento: "Térreo".into(),
            inicio: [0.0, 0.0, 3.0],
            fim: [5.0, 0.0, 3.0],
            largura: 0.20,
            altura: 0.50,
            material: civil_bim::MaterialConcreto::padrao(),
        };
        let l1 = civil_bim::ElementoBim::LajeMacica {
            id: "L1".into(),
            pavimento: "Superior".into(),
            contorno_xy: vec![[0.0, 0.0], [5.0, 0.0], [5.0, 4.0], [0.0, 4.0]],
            cota_topo: 3.20,
            espessura: 0.15,
            material: civil_bim::MaterialConcreto::padrao(),
        };
        for elemento in [p1, v1, l1] {
            crate::bim::criar_elemento(&mut host, elemento).unwrap();
        }
        assert!(crate::comandos::despachar(
            &mut host,
            crate::bim::COMANDO_QUANTITATIVOS
        ));
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(pasta.join("obra-bim-quantitativos.csv").is_file());
        assert!(pasta.join("obra-bim-quantitativos.xlsx").is_file());
        assert!(
            format!("{:?}", host.paineis).contains("; XLSX: "),
            "{:?}",
            host.paineis
        );

        if apagar {
            let _ = std::fs::remove_dir_all(&pasta);
        }
    }

    #[test]
    fn lista_xlsx_com_erro_vira_aviso_e_o_comando_segue() {
        let mut host = FakeHost::default();
        let situacao = gravar_xlsx_da_lista(&mut host, &ListaDeFerros::default(), f64::NAN);
        assert_eq!(situacao, "XLSX não gravado");
        assert!(
            host.infos.iter().any(|m| m.starts_with("aviso: ")),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn lista_xlsx_que_nao_grava_deixa_o_csv_e_avisa() {
        let pasta = pasta_teste("xlsx-nao-grava");
        let mut host = FakeHost {
            caminho: Some(pasta.join("prancha.dwg")),
            ..FakeHost::default()
        };
        executar_avulsa(
            &mut host,
            avulsa_de_teste("11", vec![('A', 40), ('B', 145)]),
        )
        .unwrap();
        // Um diretório com o nome do .xlsx faz a gravação falhar; o CSV e o quadro saem mesmo assim.
        std::fs::create_dir(pasta.join("prancha-ferros.xlsx")).unwrap();
        executar_lista(&mut host);
        assert!(pasta.join("prancha-ferros.csv").is_file());
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            host.infos
                .iter()
                .any(|m| m.starts_with("aviso: ") && m.contains("não foi possível gravar")),
            "{:?}",
            host.infos
        );
        assert!(
            host.infos.iter().any(|m| m.contains("; XLSX não gravado")),
            "{:?}",
            host.infos
        );
        let _ = std::fs::remove_dir_all(&pasta);
    }

    fn pasta_teste(nome: &str) -> PathBuf {
        let pasta = std::env::temp_dir().join(format!("trsul-arm-{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&pasta);
        std::fs::create_dir_all(&pasta).unwrap();
        pasta
    }

    fn avulsa_de_teste(formato: &str, params: Vec<(char, i32)>) -> NovaAvulsa {
        NovaAvulsa {
            aco: Aco::CA50,
            bitola: Bitola::D10,
            quantidade: 4,
            c_unt_cm: 180,
            formato: formato.to_owned(),
            parametros_cm: params,
        }
    }

    const TOL_XRECORD_M: f64 = 0.5e-4;

    fn posicao_com_eixos(pos: u32, eixos: Vec<Vec<[f64; 3]>>) -> aco_lista::PosicaoLista {
        aco_lista::PosicaoLista {
            pos,
            aco: aco_lista::Aco::CA50,
            bitola: aco_lista::Bitola::D10,
            quantidade: 2,
            c_unt_cm: 150,
            formato: "00".to_owned(),
            parametros_cm: vec![('A', 150)],
            avulsa: false,
            ajustada: false,
            quant_modelo: None,
            c_unt_modelo_cm: None,
            bitola_modelo: None,
            eixos,
            conjuntos: Vec::new(),
        }
    }

    /// Linha `P|` de uma posição (sem eixo), tirada da própria gravação.
    fn linha_p(pos: u32) -> String {
        let lista = aco_lista::ListaDeFerros {
            posicoes: vec![posicao_com_eixos(pos, Vec::new())],
            avisos: Vec::new(),
        };
        match &lista_para_entradas(&lista)[1].value {
            XRecordValue::String(texto) => texto.clone(),
            _ => panic!("linha P esperada"),
        }
    }

    fn entradas_com(linhas: &[&str]) -> Vec<XRecordEntry> {
        let mut entradas = vec![XRecordEntry::int16(70, VERSAO_ESQUEMA)];
        entradas.extend(
            linhas
                .iter()
                .map(|l| XRecordEntry::string(1, (*l).to_owned())),
        );
        entradas
    }

    #[test]
    fn xrecord_eixo_vai_e_volta_com_utm() {
        let barra_a = vec![
            [500000.1234, 7500000.5678, 12.3456],
            [500_001.0, 7_500_002.25, 12.0],
        ];
        let barra_b = vec![[500_000.0, 7_500_000.0, 0.5], [500_000.0, 7_500_003.0, 0.5]];
        let lista = aco_lista::ListaDeFerros {
            posicoes: vec![posicao_com_eixos(1, vec![barra_a.clone(), barra_b.clone()])],
            avisos: Vec::new(),
        };
        let entradas = lista_para_entradas(&lista);
        let linhas_e = entradas
            .iter()
            .filter(|e| matches!(&e.value, XRecordValue::String(t) if t.starts_with("E|")))
            .count();
        assert_eq!(linhas_e, 2, "uma linha E| por barra");
        assert!(matches!(entradas[0].value, XRecordValue::Int16(2)));

        let volta = entradas_para_lista(&entradas).expect("leitura do esquema 2");
        let eixos = &volta.posicoes[0].eixos;
        assert_eq!(eixos.len(), 2);
        for (lido, esperado) in eixos.iter().zip([barra_a, barra_b]) {
            assert_eq!(lido.len(), esperado.len());
            for (p, q) in lido.iter().zip(esperado.iter()) {
                for k in 0..3 {
                    assert!((p[k] - q[k]).abs() <= TOL_XRECORD_M, "{p:?} != {q:?}");
                }
            }
        }
    }

    #[test]
    fn xrecord_esquema_1_sem_eixo_ainda_le() {
        let lista = aco_lista::ListaDeFerros {
            posicoes: vec![posicao_com_eixos(1, Vec::new())],
            avisos: Vec::new(),
        };
        let mut entradas = lista_para_entradas(&lista);
        entradas[0] = XRecordEntry::int16(70, VERSAO_ESQUEMA_ANTIGO);
        let volta = entradas_para_lista(&entradas).expect("esquema 1 ainda lido");
        assert_eq!(volta.posicoes.len(), 1);
        assert!(volta.posicoes[0].eixos.is_empty());
    }

    #[test]
    fn xrecord_eixo_ruim_da_erro_com_mensagem() {
        let p1 = linha_p(1);
        let antes_da_posicao = entradas_com(&["E|1|1.0,2.0,3.0;4.0,5.0,6.0", &p1]);
        let erro = entradas_para_lista(&antes_da_posicao).expect_err("eixo antes da posição");
        assert!(erro.contains("antes da própria posição"), "{erro}");

        let sem_pos = entradas_com(&[&p1, "E|7|1.0,2.0,3.0;4.0,5.0,6.0"]);
        let erro = entradas_para_lista(&sem_pos).expect_err("posição inexistente");
        assert!(erro.contains("N7"), "{erro}");

        let duas_coords = entradas_com(&[&p1, "E|1|1.0,2.0;4.0,5.0,6.0"]);
        let erro = entradas_para_lista(&duas_coords).expect_err("ponto com 2 coordenadas");
        assert!(erro.contains("sem 3 coordenadas"), "{erro}");

        let nao_finito = entradas_com(&[&p1, "E|1|1.0,NaN,3.0;4.0,5.0,6.0"]);
        let erro = entradas_para_lista(&nao_finito).expect_err("coordenada NaN");
        assert!(erro.contains("não finita"), "{erro}");

        let quatro_coords = entradas_com(&[&p1, "E|1|1.0,2.0,3.0,4.0;4.0,5.0,6.0"]);
        let erro = entradas_para_lista(&quatro_coords).expect_err("ponto com 4 coordenadas");
        assert!(erro.contains("sem 3 coordenadas"), "{erro}");

        let pos_ruim = entradas_com(&[&p1, "E|x|1.0,2.0,3.0;4.0,5.0,6.0"]);
        let erro = entradas_para_lista(&pos_ruim).expect_err("posição não numérica");
        assert!(erro.contains("posição inválida"), "{erro}");
    }

    #[test]
    fn xrecord_conjuntos_vai_e_volta_no_esquema_3() {
        let eixos = vec![
            vec![[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]],
            vec![[7.0, 8.0, 9.0], [10.0, 11.0, 12.0]],
            vec![[0.0, 0.0, 0.0], [1.0, 1.0, 1.0]],
            vec![[0.5, 0.5, 0.5], [0.6, 0.6, 0.6]],
            vec![[2.0, 2.0, 2.0], [3.0, 3.0, 3.0]],
        ];
        let mut p = posicao_com_eixos(1, eixos);
        p.conjuntos = vec![2, 3];
        let lista = aco_lista::ListaDeFerros {
            posicoes: vec![p],
            avisos: Vec::new(),
        };
        let entradas = lista_para_entradas(&lista);
        assert!(matches!(entradas[0].value, XRecordValue::Int16(3)));
        let linha_c = entradas
            .iter()
            .find(|e| matches!(&e.value, XRecordValue::String(t) if t.starts_with("C|")))
            .expect("linha C|");
        assert!(matches!(&linha_c.value, XRecordValue::String(t) if t.as_str() == "C|1|2,3"));
        let volta = entradas_para_lista(&entradas).expect("ida e volta");
        assert_eq!(volta.posicoes[0].conjuntos, vec![2, 3]);
        assert_eq!(volta.posicoes[0].eixos.len(), 5);
    }

    #[test]
    fn xrecord_sem_conjuntos_grava_esquema_2() {
        let lista = aco_lista::ListaDeFerros {
            posicoes: vec![posicao_com_eixos(
                1,
                vec![vec![[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]],
            )],
            avisos: Vec::new(),
        };
        let entradas = lista_para_entradas(&lista);
        assert!(matches!(entradas[0].value, XRecordValue::Int16(2)));
        assert!(
            !entradas
                .iter()
                .any(|e| matches!(&e.value, XRecordValue::String(t) if t.starts_with("C|")))
        );
    }

    #[test]
    fn xrecord_esquema_4_e_recusado_com_mensagem() {
        let mut entradas = entradas_com(&[&linha_p(1)]);
        entradas[0] = XRecordEntry::int16(70, VERSAO_ESQUEMA + 1);
        let erro = entradas_para_lista(&entradas).expect_err("esquema 4 ainda não existe");
        assert!(erro.contains("desconhecido"), "{erro}");
    }

    #[test]
    fn xrecord_esquema_0_e_recusado_com_mensagem() {
        let mut entradas = entradas_com(&[&linha_p(1)]);
        entradas[0] = XRecordEntry::int16(70, 0);
        let erro = entradas_para_lista(&entradas).expect_err("esquema 0 não existe");
        assert!(erro.contains("desconhecido"), "{erro}");
    }

    #[test]
    fn xrecord_conjuntos_so_na_segunda_posicao_grava_esquema_3() {
        // A decisão do esquema olha TODAS as posições: só a 2ª com conjuntos já manda gravar o 3, e
        // a linha C| da 2ª posição tem de ir junto (com o 2 o desenho não abre).
        let p1 = posicao_com_eixos(1, vec![vec![[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]]);
        let mut p2 = posicao_com_eixos(
            2,
            vec![
                vec![[7.0, 8.0, 9.0], [10.0, 11.0, 12.0]],
                vec![[0.0, 0.0, 0.0], [1.0, 1.0, 1.0]],
            ],
        );
        p2.conjuntos = vec![1, 1];
        let lista = aco_lista::ListaDeFerros {
            posicoes: vec![p1, p2],
            avisos: Vec::new(),
        };
        let entradas = lista_para_entradas(&lista);
        assert!(matches!(entradas[0].value, XRecordValue::Int16(3)));
        assert!(
            entradas
                .iter()
                .any(|e| matches!(&e.value, XRecordValue::String(t) if t.as_str() == "C|2|1,1"))
        );
        let volta = entradas_para_lista(&entradas).expect("ida e volta");
        assert!(volta.posicoes[0].conjuntos.is_empty());
        assert_eq!(volta.posicoes[1].conjuntos, vec![1, 1]);
    }

    #[test]
    fn xrecord_esquema_2_com_eixo_le_sem_conjuntos() {
        let mut entradas = entradas_com(&[&linha_p(1), "E|1|1.0,2.0,3.0;4.0,5.0,6.0"]);
        entradas[0] = XRecordEntry::int16(70, 2);
        let lista = entradas_para_lista(&entradas).expect("esquema 2 ainda lido");
        assert_eq!(lista.posicoes[0].eixos.len(), 1);
        assert!(lista.posicoes[0].conjuntos.is_empty());
    }

    #[test]
    fn xrecord_conjuntos_com_erro_dao_mensagem() {
        let p1 = linha_p(1);

        let soma_errada = entradas_com(&[&p1, "C|1|2", "E|1|1.0,2.0,3.0;4.0,5.0,6.0"]);
        let erro = entradas_para_lista(&soma_errada).expect_err("soma diferente dos eixos");
        assert!(
            erro.contains("conjuntos não batem com os eixos da posição N1"),
            "{erro}"
        );

        let outra_posicao = entradas_com(&[&p1, "C|2|1"]);
        let erro = entradas_para_lista(&outra_posicao).expect_err("C| de outra posição");
        assert!(erro.contains("fora da própria posição"), "{erro}");

        let mut velho = entradas_com(&[&p1, "C|1|1"]);
        velho[0] = XRecordEntry::int16(70, 2);
        let erro = entradas_para_lista(&velho).expect_err("C| no esquema 2");
        assert!(erro.contains("esquema 2"), "{erro}");

        for ruim in ["C|1|0,1", "C|1|x", "C|1|1,,1"] {
            let entradas = entradas_com(&[&p1, ruim]);
            let erro = entradas_para_lista(&entradas).expect_err("número inválido ou zero");
            assert!(erro.contains("número de barras inválido"), "{ruim}: {erro}");
        }

        let sem_barra = entradas_com(&[&p1, "C|1"]);
        let erro = entradas_para_lista(&sem_barra).expect_err("C| sem separador");
        assert!(erro.contains("registro de conjuntos inválido"), "{erro}");

        let repetida = entradas_com(&[&p1, "C|1|1", "C|1|1"]);
        let erro = entradas_para_lista(&repetida).expect_err("C| repetida");
        assert!(erro.contains("repetidos"), "{erro}");
    }

    /// Registro de conjuntos só com o piso `maior_pos` (sem conjuntos), gravado no desenho.
    fn registro_com_piso(host: &mut FakeHost, piso: u32) {
        let registro = aco_lista::conjunto::RegistroConjuntos {
            conjuntos: Vec::new(),
            maior_pos: piso,
            maior_id: 1,
        };
        crate::conjunto_dwg::gravar_registro(host, &registro).unwrap();
    }

    #[test]
    fn avulsa_com_lista_do_revit_pula_o_n_dos_conjuntos() {
        let mut lista = ListaDeFerros::default();
        for _ in 0..5 {
            lista
                .adicionar_avulsa(avulsa_de_teste("11", vec![('A', 40)]))
                .unwrap();
        }
        let mut host = FakeHost::default();
        host.xrecords
            .insert(NOME_XRECORD.to_owned(), lista_para_entradas(&lista));
        registro_com_piso(&mut host, 6);
        assert_eq!(
            executar_avulsa(&mut host, avulsa_de_teste("12", vec![('A', 50)])),
            Ok(7)
        );
    }

    #[test]
    fn avulsa_sem_lista_comeca_depois_do_piso() {
        let mut host = FakeHost::default();
        registro_com_piso(&mut host, 6);
        assert_eq!(
            executar_avulsa(&mut host, avulsa_de_teste("12", vec![('A', 50)])),
            Ok(7)
        );
    }

    #[test]
    fn ifc_sem_lista_antiga_numera_depois_do_piso() {
        let mut host = FakeHost::default();
        let pasta = pasta_teste("piso-ifc");
        let ifc = pasta.join("exemplo.ifc");
        std::fs::write(&ifc, ifc_exemplo_simples()).unwrap();
        host.caminho = Some(pasta.join("prancha.dwg"));
        registro_com_piso(&mut host, 6);
        executar_ifc_com_caminho(&mut host, &ifc);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let lista = ler_lista_dwg(&host).unwrap();
        let nums: Vec<u32> = lista.posicoes.iter().map(|p| p.pos).collect();
        assert_eq!(nums, vec![7]);
    }

    #[test]
    fn reimportar_com_piso_numera_a_posicao_nova_depois_do_piso() {
        let mut host = FakeHost::default();
        let pasta = pasta_teste("piso-reimp");
        let ifc = pasta.join("exemplo.ifc");
        std::fs::write(&ifc, ifc_exemplo_simples()).unwrap();
        host.caminho = Some(pasta.join("prancha.dwg"));
        executar_ifc_com_caminho(&mut host, &ifc);
        registro_com_piso(&mut host, 6);
        // Mesma barra, com a bitola trocada (Ø8 no lugar de Ø12,5): a posição nova não casa com a antiga.
        let trocado = ifc_exemplo_simples().replacen("1.25,$,500.0", "0.8,$,500.0", 1);
        let ifc2 = pasta.join("trocado.ifc");
        std::fs::write(&ifc2, trocado).unwrap();
        executar_ifc_com_caminho(&mut host, &ifc2);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let lista = ler_lista_dwg(&host).unwrap();
        let nums: Vec<u32> = lista.posicoes.iter().map(|p| p.pos).collect();
        assert_eq!(nums, vec![7]);
    }

    #[test]
    fn trs_listaferros_desenha_o_quadro_so_com_conjuntos_modelados() {
        let mut host = FakeHost::default();
        let mut registro = aco_lista::conjunto::RegistroConjuntos::default();
        registro
            .inserir(
                &ListaDeFerros::default(),
                aco_lista::conjunto::NovoConjunto {
                    aco: Aco::CA50,
                    bitola: Bitola::D10,
                    uso: aco_lista::formato::UsoDobra::Barra,
                    receita: aco_lista::formato::Receita::reta(100.0),
                    origem_m: [0.0, 0.0, 0.0],
                    eixo_x: [1.0, 0.0, 0.0],
                    eixo_y: [0.0, 1.0, 0.0],
                    distribuicao: aco_lista::encosto::Distribuicao::unica(),
                    cobrimento_cm: 0.0,
                },
            )
            .unwrap();
        crate::conjunto_dwg::gravar_registro(&mut host, &registro).unwrap();
        executar_lista_em(&mut host, [0.0, 0.0]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            host.infos
                .iter()
                .any(|m| m.contains("quadro com 1 posições")),
            "{:?}",
            host.infos
        );
    }

    /// Conjunto de uma reta de 100 cm, Ø10, CA-50, uma barra só, em N1 (sem barras no desenho).
    fn conjunto_reta_100() -> aco_lista::conjunto::NovoConjunto {
        aco_lista::conjunto::NovoConjunto {
            aco: Aco::CA50,
            bitola: Bitola::D10,
            uso: aco_lista::formato::UsoDobra::Barra,
            receita: aco_lista::formato::Receita::reta(100.0),
            origem_m: [0.0, 0.0, 0.0],
            eixo_x: [1.0, 0.0, 0.0],
            eixo_y: [0.0, 1.0, 0.0],
            distribuicao: aco_lista::encosto::Distribuicao::unica(),
            cobrimento_cm: 0.0,
        }
    }

    #[test]
    fn ifc_com_registro_de_conjuntos_ilegivel_nao_grava_nada() {
        let mut host = FakeHost::default();
        let pasta = pasta_teste("registro-ilegivel");
        let ifc = pasta.join("exemplo.ifc");
        std::fs::write(&ifc, ifc_exemplo_simples()).unwrap();
        host.caminho = Some(pasta.join("prancha.dwg"));
        host.xrecords.insert(
            crate::conjunto_dwg::NOME_CONJUNTOS.to_owned(),
            vec![XRecordEntry::int16(70, 2)],
        );
        executar_ifc_com_caminho(&mut host, &ifc);
        assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
        assert!(
            host.erros[0].contains("esquema de conjuntos 2")
                && host.erros[0].ends_with("nada foi gravado"),
            "{:?}",
            host.erros
        );
        assert!(!host.xrecords.contains_key(NOME_XRECORD));
    }

    #[test]
    fn chamadas_leem_o_desenho_so_com_conjuntos() {
        let mut host = FakeHost::default();
        let mut registro = aco_lista::conjunto::RegistroConjuntos::default();
        registro
            .inserir(&ListaDeFerros::default(), conjunto_reta_100())
            .unwrap();
        crate::conjunto_dwg::gravar_registro(&mut host, &registro).unwrap();
        executar_chamadas(&mut host);
        assert!(
            !host
                .erros
                .iter()
                .any(|e| e.contains("nenhuma lista de armaduras")),
            "{:?}",
            host.erros
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
    }

    #[test]
    fn trs_listaferros_avisa_conjunto_sem_barras_depois_da_mensagem_normal() {
        let mut host = FakeHost::default();
        let mut registro = aco_lista::conjunto::RegistroConjuntos::default();
        registro
            .inserir(&ListaDeFerros::default(), conjunto_reta_100())
            .unwrap();
        crate::conjunto_dwg::gravar_registro(&mut host, &registro).unwrap();
        executar_lista_em(&mut host, [0.0, 0.0]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let aviso =
            "TRS_LISTAFERROS: aviso: conjunto N1 (id 1): 1 barra(s) no registro e 0 no desenho";
        let normal = host
            .infos
            .iter()
            .position(|m| m.starts_with("TRS_LISTAFERROS: quadro com"))
            .expect("mensagem normal");
        let pos_aviso = host
            .infos
            .iter()
            .position(|m| m == aviso)
            .expect("aviso do conjunto");
        assert!(normal < pos_aviso, "{:?}", host.infos);
        assert!(
            host.infos.last().is_some_and(|m| m.starts_with(
                "TRS_LISTAFERROS: aviso: a lista segue o registro; para tirar um conjunto sem barras, rode TRS_CONJUNTOAPAGAR"
            )),
            "{:?}",
            host.infos
        );
    }

    fn barra_de_conjunto_de_teste(id: u32) -> ocs_plugin_api::host::document::entities::EntityType {
        use ocs_plugin_api::host::document::entities::{EntityType, Polyline3D};
        use ocs_plugin_api::host::document::types::Vector3;
        let mut e =
            EntityType::Polyline3D(Polyline3D::from_points(vec![Vector3::new(0.0, 0.0, 0.0)]));
        e.common_mut()
            .extended_data
            .add_record(crate::conjunto_dwg::carimbo_conjunto(id));
        e
    }

    #[test]
    fn lista_sem_aviso_nao_ganha_a_linha_final() {
        // Mutante 39: sem aviso de contagem, a lista não traz a linha «TRS_LISTAFERROS: aviso». (Os avisos de
        // CSV/XLSX não gravados, sem salvar o desenho, são de outra origem e ficam de fora.)
        let mut host = FakeHost::default();
        let mut registro = aco_lista::conjunto::RegistroConjuntos::default();
        registro
            .inserir(&ListaDeFerros::default(), conjunto_reta_100())
            .unwrap();
        crate::conjunto_dwg::gravar_registro(&mut host, &registro).unwrap();
        host.add_entities(vec![barra_de_conjunto_de_teste(1)]);
        executar_lista_em(&mut host, [0.0, 0.0]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            !host
                .infos
                .iter()
                .any(|m| m.starts_with("TRS_LISTAFERROS: aviso")),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn lista_mostra_um_aviso_por_conjunto_com_contagem_diferente() {
        // Mutante 40: só o 1º aviso sairia. Aqui os dois conjuntos não batem e os dois avisos têm de sair.
        let mut host = FakeHost::default();
        let mut registro = aco_lista::conjunto::RegistroConjuntos::default();
        registro
            .inserir(&ListaDeFerros::default(), conjunto_reta_100())
            .unwrap();
        let mut outro = conjunto_reta_100();
        outro.receita = aco_lista::formato::Receita::reta(200.0);
        registro.inserir(&ListaDeFerros::default(), outro).unwrap();
        crate::conjunto_dwg::gravar_registro(&mut host, &registro).unwrap();
        executar_lista_em(&mut host, [0.0, 0.0]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        for id in ["(id 1)", "(id 2)"] {
            assert!(
                host.infos
                    .iter()
                    .any(|m| m.contains("aviso") && m.contains(id)),
                "{id} faltando: {:?}",
                host.infos
            );
        }
    }

    #[test]
    fn reimportar_depois_de_avulsa_mantem_avulsa_e_numeros() {
        let mut host = FakeHost::default();
        let pasta = pasta_teste("reimp");
        let ifc = pasta.join("exemplo.ifc");
        std::fs::write(&ifc, ifc_exemplo_simples()).unwrap();
        host.caminho = Some(pasta.join("prancha.dwg"));

        executar_ifc_com_caminho(&mut host, &ifc);
        let avulsa = avulsa_de_teste("11", vec![('A', 40), ('B', 145)]);
        assert_eq!(executar_avulsa(&mut host, avulsa), Ok(2));
        executar_ifc_com_caminho(&mut host, &ifc);
        assert!(host.erros.is_empty(), "{:?}", host.erros);

        let lista = ler_lista_dwg(&host).unwrap();
        let nums: Vec<u32> = lista.posicoes.iter().map(|p| p.pos).collect();
        assert_eq!(nums, vec![1, 2]);
        assert!(lista.posicoes[1].avulsa);
        assert_eq!(lista.posicoes[1].quantidade, 4);
        assert!(
            host.infos
                .iter()
                .any(|m| m.contains("(1 casaram, 0 novas, 0 saíram)")),
            "{:?}",
            host.infos
        );
        let _ = std::fs::remove_dir_all(&pasta);
    }

    #[test]
    fn reimportar_publica_mensagem_da_mescla_e_mantem_var() {
        let mut host = FakeHost::default();
        let pasta = pasta_teste("msg");
        let ifc = pasta.join("exemplo.ifc");
        std::fs::write(&ifc, ifc_exemplo_simples()).unwrap();
        host.caminho = Some(pasta.join("prancha.dwg"));

        executar_ifc_com_caminho(&mut host, &ifc);
        let mut lista = ler_lista_dwg(&host).unwrap();
        lista.posicoes[0].quantidade = 7;
        lista.posicoes[0].quant_modelo = Some(999);
        lista.posicoes[0].ajustada = true;
        gravar_lista_dwg(&mut host, &lista).unwrap();

        executar_ifc_com_caminho(&mut host, &ifc);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let depois = ler_lista_dwg(&host).unwrap();
        assert_eq!(depois.posicoes[0].quantidade, 7);
        assert!(depois.posicoes[0].quant_modelo.is_some());
        assert!(
            host.infos.iter().any(|m| m
                .starts_with("aviso: N1: quantidade do modelo mudou de 999 para ")
                && m.ends_with("; mantida a adotada 7 (VAR.)")),
            "{:?}",
            host.infos
        );
        let _ = std::fs::remove_dir_all(&pasta);
    }

    #[test]
    fn xrecord_ilegivel_nao_e_sobrescrito_pelo_ifc() {
        let mut host = FakeHost::default();
        let pasta = pasta_teste("ilegivel-ifc");
        let ifc = pasta.join("exemplo.ifc");
        std::fs::write(&ifc, ifc_exemplo_simples()).unwrap();
        host.caminho = Some(pasta.join("prancha.dwg"));
        // Versão de esquema desconhecida: o XRecord existe mas não lê.
        host.xrecords
            .insert(NOME_XRECORD.to_owned(), vec![XRecordEntry::int16(70, 99)]);

        executar_ifc_com_caminho(&mut host, &ifc);

        assert!(
            host.erros.iter().any(|e| e
                .starts_with("TRS_ARMADURAIFC: lista de armaduras do desenho ilegível")
                && e.ends_with("nada foi gravado")),
            "{:?}",
            host.erros
        );
        let depois = host.xrecords.get(NOME_XRECORD).unwrap();
        assert_eq!(depois.len(), 1);
        assert!(matches!(depois[0].value, XRecordValue::Int16(99)));
        assert!(
            !host
                .eventos
                .iter()
                .any(|e| e.starts_with("update_xrecord") || e.starts_with("create_xrecord"))
        );
        let _ = std::fs::remove_dir_all(&pasta);
    }

    #[test]
    fn xrecord_ilegivel_nao_e_sobrescrito_pela_avulsa() {
        let mut host = FakeHost::default();
        host.xrecords
            .insert(NOME_XRECORD.to_owned(), vec![XRecordEntry::int16(70, 99)]);

        let res = executar_avulsa(&mut host, avulsa_de_teste("00", vec![('A', 180)]));

        assert!(res.is_err());
        assert!(
            host.erros.iter().any(|e| e
                .starts_with("TRS_POSICAOAVULSA: lista de armaduras do desenho ilegível")
                && e.ends_with("nada foi gravado")),
            "{:?}",
            host.erros
        );
        let depois = host.xrecords.get(NOME_XRECORD).unwrap();
        assert!(matches!(depois[0].value, XRecordValue::Int16(99)));
        assert!(
            !host
                .eventos
                .iter()
                .any(|e| e.starts_with("update_xrecord") || e.starts_with("create_xrecord"))
        );
    }

    #[test]
    fn avulsa_sem_xrecord_inicia_a_lista() {
        let mut host = FakeHost::default();
        assert_eq!(
            executar_avulsa(&mut host, avulsa_de_teste("00", vec![('A', 180)])),
            Ok(1)
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let lista = ler_lista_dwg(&host).unwrap();
        assert_eq!(lista.posicoes.len(), 1);
        assert!(lista.posicoes[0].avulsa);
    }

    fn resposta_avulsa(formato: &str, a: &str, b: &str, c: &str) -> DialogResponse {
        let campos = [
            ("aco", "CA-50"),
            ("bitola", "10"),
            ("quantidade", "2"),
            ("c_unt_cm", "200"),
            ("formato", formato),
            ("cota_a", a),
            ("cota_b", b),
            ("cota_c", c),
        ];
        DialogResponse::Submitted(
            campos
                .iter()
                .map(|(k, v)| ((*k).to_owned(), DialogValue::Text((*v).to_owned())))
                .collect(),
        )
    }

    /// Envia a resposta da janela e executa o pedido pendente, como a base faz no `Dispatch`.
    fn enviar_avulsa(host: &mut FakeHost, resposta: DialogResponse) {
        let mut janela = JanelaPosicaoAvulsa;
        let _ = janela.on_dialog_response(resposta);
        executar_avulsa_pedido(host);
    }

    #[test]
    fn dialogo_avulsa_valida_cotas_por_formato() {
        // Os pedidos usam um único estado estático: todos os casos ficam num teste só.
        let mut host = FakeHost::default();

        enviar_avulsa(&mut host, resposta_avulsa("21", "50", "", ""));
        assert_eq!(
            host.erros,
            vec!["TRS_POSICAOAVULSA: formato 21 pede as cotas A e B"]
        );
        assert!(ler_lista_dwg(&host).is_err(), "nada deve ser gravado");

        enviar_avulsa(&mut host, resposta_avulsa("51", "20", "", ""));
        assert_eq!(
            host.erros.last().map(String::as_str),
            Some("TRS_POSICAOAVULSA: formato 51 pede as cotas A e B")
        );

        enviar_avulsa(&mut host, resposta_avulsa("21", "50", "300", "30"));
        let lista = ler_lista_dwg(&host).unwrap();
        let p = lista.posicoes.last().unwrap();
        assert_eq!(p.formato, "21");
        assert_eq!(p.parametros_cm, vec![('A', 50), ('B', 300), ('C', 30)]);

        enviar_avulsa(&mut host, resposta_avulsa("00", "", "", ""));
        let lista = ler_lista_dwg(&host).unwrap();
        assert_eq!(
            lista.posicoes.last().unwrap().parametros_cm,
            vec![('A', 200)]
        );

        enviar_avulsa(&mut host, resposta_avulsa("11", "0", "20", ""));
        assert_eq!(
            host.erros.last().map(String::as_str),
            Some("TRS_POSICAOAVULSA: cota A inválida: use um número inteiro maior que zero (cm)")
        );
        enviar_avulsa(&mut host, resposta_avulsa("11", "10", "x", ""));
        assert!(
            host.erros
                .last()
                .is_some_and(|e| e.starts_with("TRS_POSICAOAVULSA: cota B inválida")),
            "{:?}",
            host.erros
        );

        // Formato fora da lista: aceito, com as cotas que vierem (sem cota, sem parâmetros).
        let antes = ler_lista_dwg(&host).unwrap().posicoes.len();
        enviar_avulsa(&mut host, resposta_avulsa("99", "", "", ""));
        let lista = ler_lista_dwg(&host).unwrap();
        assert_eq!(lista.posicoes.len(), antes + 1);
        let p = lista.posicoes.last().unwrap();
        assert_eq!(p.formato, "99");
        assert!(p.parametros_cm.is_empty());
        assert_eq!(host.erros.len(), 4, "{:?}", host.erros);
    }

    #[test]
    fn chamadas_sem_corte_desenha_so_detalhes_a_direita_do_quadro() {
        let mut host = FakeHost::default();
        let pasta = pasta_teste("sem-corte");
        let ifc = pasta.join("exemplo.ifc");
        std::fs::write(&ifc, ifc_exemplo_simples()).unwrap();
        host.caminho = Some(pasta.join("prancha.dwg"));
        executar_ifc_com_caminho(&mut host, &ifc);

        executar_chamadas(&mut host);

        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let proibidas = [
            CLASSE_CORTE_BARRA,
            CLASSE_CHAMADA_LINHA,
            CLASSE_CHAMADA_TEXTO,
        ];
        let no_corte = host
            .doc
            .entities()
            .filter(|e| {
                classe_entidade(&host, e.common().handle)
                    .is_some_and(|c| proibidas.contains(&c.as_str()))
            })
            .count();
        assert_eq!(no_corte, 0);

        let mut xs: Vec<f64> = Vec::new();
        let mut ys: Vec<f64> = Vec::new();
        let mut barras_x: Vec<f64> = Vec::new();
        for e in host.doc.entities() {
            if classe_entidade(&host, e.common().handle).as_deref() != Some(CLASSE_DETALHE) {
                continue;
            }
            match e {
                EntityType::Text(t) => {
                    xs.push(t.insertion_point.x);
                    ys.push(t.insertion_point.y);
                }
                EntityType::Line(l) => {
                    xs.extend([l.start.x, l.end.x]);
                    ys.extend([l.start.y, l.end.y]);
                }
                EntityType::LwPolyline(p) => {
                    for v in &p.vertices {
                        xs.push(v.location.x);
                        ys.push(v.location.y);
                        barras_x.push(v.location.x);
                    }
                }
                _ => {}
            }
        }
        assert!(!xs.is_empty(), "sem detalhes desenhados");
        // A barra do detalhe começa em x = 15 (a cota vertical pode sair 0,18 m para a esquerda);
        // nada fica do lado do quadro (largura 11,4 na origem).
        let menor_barra = barras_x.iter().copied().fold(f64::INFINITY, f64::min);
        assert!(menor_barra >= 15.0 - 1e-9, "x da barra = {menor_barra}");
        let menor = xs.iter().copied().fold(f64::INFINITY, f64::min);
        assert!(menor > 11.4, "detalhe invade o quadro: x = {menor}");
        assert!(
            ys.iter().all(|y| *y > -0.5 && *y < 1.0),
            "detalhes fora da faixa a partir de y = 0: {ys:?}"
        );
        assert!(
            host.infos.iter().any(|m| m.contains(
                "1 detalhes desenhados (corte com chamadas automáticas ainda não disponível)"
            )),
            "{:?}",
            host.infos
        );
        let _ = std::fs::remove_dir_all(&pasta);
    }
}

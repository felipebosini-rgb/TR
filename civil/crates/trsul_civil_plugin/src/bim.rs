//! Integração do motor BIM (`civil_bim`) no plugin CAD `trsul_civil_plugin`.
//!
//! Fornece criação 3D paramétrica de elementos estruturais e de infraestrutura (`TRS_PILAR`,
//! `TRS_VIGA`, `TRS_LAJE`, `TRS_SAPATA`, `TRS_MURO`, `TRS_BUEIRO`, `TRS_BIM`), quantitativos
//! agregados com painel dedicado e CSV (`TRS_BIMQUANTITATIVOS`), e exportação IFC4/IFC2X3
//! (`TRS_EXPORTARIFC`).
//!
//! Persistência no DWG:
//! - XData `"TRSBIM"` em cada entidade criada (`id`, `tipo`, `pavimento`, `fck_mpa`, `volume_m3`,
//!   `area_forma_m2`, `peso_kn`);
//! - XRecord `"TRS_BIM_PROJETO"` no dicionário `"TRSUL_CIVIL"` com a definição completa do
//!   `ProjetoBim`.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::OsString;
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use civil_base::tol;
use civil_bim::{
    ElementoBim, MalhaBim, MaterialConcreto, OpcoesIfc, ProjetoBim, QuantitativoElemento,
    ResumoProjetoBim, VersaoIfc, exportar_ifc_de_conjuntos, gerar_malha, normalizar_epsg,
    resumir_projeto,
};
use civil_xlsx::{Aba, Celula, Formato};
use ocs_plugin_api::dialog::{
    DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue, PanelDef,
};
use ocs_plugin_api::host::document::entities::{PolyfaceFace, PolyfaceMesh, PolyfaceVertex};
use ocs_plugin_api::host::document::types::Vector3;
use ocs_plugin_api::host::{
    CommandStep, EntityType, ExtendedDataRecord, Handle, HostApi, InteractiveCommand, LayerConfig,
    SolidOperation, SolidPrimitive, XDataValue, XRecordEntry, XRecordValue,
};

use crate::armaduras;
use crate::bim_prancha::CLASSE_BIM_PRANCHA;
use crate::concreto_comando;
use crate::concreto_registro;
use crate::conjunto_dwg;
use crate::conjuntos_ifc;
use crate::csv_saida::{caminho_do_desenho, gravar_ao_lado, gravar_xlsx_ao_lado, nome_do_desenho};
use crate::painel::{marcar_falha, mostrar};
use crate::projeto::vencido;
use crate::projeto_dwg::DICIONARIO;
use crate::pulso::com_pulso;

/// Aplicação XDATA para carimbo dos elementos BIM no desenho.
pub(crate) const APP_XDATA_BIM: &str = "TRSBIM";
/// Nome do XRecord que guarda o projeto BIM completo no dicionário `TRSUL_CIVIL`.
pub(crate) const XRECORD_BIM_PROJETO: &str = "TRS_BIM_PROJETO";
/// Nome do XRecord opcional para caminho/versão de exportação IFC automatizada.
pub(crate) const XRECORD_BIM_EXPORTAR: &str = "TRS_BIM_EXPORTAR";

/// Esquema e sistema de coordenadas (EPSG) lembrados pela janela de exportação IFC.
pub(crate) const XRECORD_BIM_GEORREF: &str = "TRS_BIM_GEORREF";
/// Camada padrão onde os elementos 3D BIM são criados.
pub(crate) const CAMADA_BIM: &str = "TRSul-BIM";
/// Id do painel lateral de quantitativos BIM.
pub(crate) const PAINEL_BIM: &str = "br.trsul.civil.bim";
/// Versão do esquema do XRecord `TRS_BIM_PROJETO`.
const VERSAO_ESQUEMA_BIM: i16 = 1;

/// Comando geral de acesso rápido ao módulo BIM.
pub(crate) const COMANDO_BIM: &str = "TRS_BIM";
/// Comando de criação de pilar 3D (retangular ou circular).
pub(crate) const COMANDO_PILAR: &str = "TRS_PILAR";
/// Comando de criação de viga 3D.
pub(crate) const COMANDO_VIGA: &str = "TRS_VIGA";
/// Comando de criação de laje maciça 3D.
pub(crate) const COMANDO_LAJE: &str = "TRS_LAJE";
/// Comando de criação de sapata isolada 3D.
pub(crate) const COMANDO_SAPATA: &str = "TRS_SAPATA";
/// Comando de criação de muro de arrimo 3D.
pub(crate) const COMANDO_MURO: &str = "TRS_MURO";
/// Comando de criação de bueiro celular 3D.
pub(crate) const COMANDO_BUEIRO: &str = "TRS_BUEIRO";
/// Comando interno que materializa o elemento pendente após submissão de diálogo.
pub(crate) const COMANDO_EXECUTAR_ELEMENTO: &str = "TRS_BIM_EXECUTAR";
/// Comando de quantitativos BIM (painel + CSV).
pub(crate) const COMANDO_QUANTITATIVOS: &str = "TRS_BIMQUANTITATIVOS";
/// Comando de exportação IFC.
pub(crate) const COMANDO_EXPORTAR_IFC: &str = "TRS_EXPORTARIFC";
/// Comando interno que grava o `.ifc` após submissão do diálogo `TRS_EXPORTARIFC`.
pub(crate) const COMANDO_EXPORTAR_IFC_EXECUTAR: &str = "TRS_EXPORTARIFC_EXECUTAR";

type PedidoIfc = (PathBuf, VersaoIfc, String);
type Pendente<T> = Mutex<Option<(Instant, Result<T, String>)>>;

static PENDENTE_ELEMENTO: Pendente<ElementoBim> = Mutex::new(None);
static PENDENTE_IFC: Pendente<PedidoIfc> = Mutex::new(None);
/// Escolha «Só as lançadas no TRSul» da janela, guardada junto do pedido de IFC (`false` = «Todas»).
static PENDENTE_SO_TRSUL: Mutex<bool> = Mutex::new(false);
/// Mensagem de «Só as lançadas no TRSul» sem conjunto modelado, com lista do Revit no desenho (m2b).
const MSG_SEM_TRSUL: &str = "nenhum conjunto lançado no TRSul neste desenho; escolha «Todas» para exportar a lista importada";
/// Mensagem de desenho sem peça BIM e sem armadura.
const MSG_SEM_NADA: &str = "desenho sem elementos BIM nem armaduras; crie elementos com TRS_PILAR, \
     TRS_VIGA, TRS_LAJE, TRS_SAPATA, TRS_MURO ou TRS_BUEIRO, marque um sólido com TRS_CONCRETO, ou \
     lance armaduras com TRS_BARRA";

fn guardar_elemento(res: Result<ElementoBim, String>) {
    if let Ok(mut g) = PENDENTE_ELEMENTO.lock() {
        *g = Some((Instant::now(), res));
    }
}

fn tirar_elemento() -> Result<Option<Result<ElementoBim, String>>, ()> {
    let mut g = PENDENTE_ELEMENTO.lock().map_err(|_| ())?;
    let item = g.take();
    Ok(item.and_then(|(quando, r)| (!vencido(quando, Instant::now())).then_some(r)))
}

fn guardar_ifc(res: Result<PedidoIfc, String>) {
    if let Ok(mut g) = PENDENTE_IFC.lock() {
        *g = Some((Instant::now(), res));
    }
}

fn tirar_ifc() -> Result<Option<Result<PedidoIfc, String>>, ()> {
    let mut g = PENDENTE_IFC.lock().map_err(|_| ())?;
    let item = g.take();
    Ok(item.and_then(|(quando, r)| (!vencido(quando, Instant::now())).then_some(r)))
}

fn guardar_so_trsul(so_trsul: bool) {
    if let Ok(mut g) = PENDENTE_SO_TRSUL.lock() {
        *g = so_trsul;
    }
}

/// Tira a escolha de barras do pedido (`false` se não há ou a trava estragou: vale «Todas»).
fn tirar_so_trsul() -> bool {
    PENDENTE_SO_TRSUL
        .lock()
        .map(|mut g| std::mem::take(&mut *g))
        .unwrap_or(false)
}

/// Projeto do IFC: o do desenho, com os elementos que existem. Sem projeto BIM (só armadura), vale o padrão, sem
/// elementos. Outro erro (projeto ilegível, id repetido) segue como erro.
fn projeto_para_exportar(host: &dyn HostApi) -> Result<ProjetoBim, String> {
    match carregar_projeto_ativo(host) {
        Ok(projeto) => Ok(projeto),
        Err(erro) => match ler_projeto_xrecord(host)? {
            // Sem XRecord e sem sólido BIM no desenho (só armadura): vale o padrão (m3). Com sólido, o erro volta.
            None if ids_bim_ativos_no_desenho(host).is_empty() => Ok(projeto_bim_padrao()),
            _ => Err(erro),
        },
    }
}

/// Mensagem quando não há o que exportar: com «Só as lançadas no TRSul» e só lista do Revit, o motivo é a escolha
/// (a lista do Revit nem é lida; basta a existência do XRecord). Sem nada, a mensagem de desenho vazio.
fn motivo_sem_nada(host: &dyn HostApi, so_trsul: bool) -> String {
    if so_trsul
        && host
            .read_xrecord(DICIONARIO, armaduras::NOME_XRECORD)
            .is_ok()
    {
        MSG_SEM_TRSUL.to_owned()
    } else {
        MSG_SEM_NADA.to_owned()
    }
}

// --------------------------------------------------------------------------
// Despacho dos comandos públicos e internos
// --------------------------------------------------------------------------

pub(crate) fn despachar_bim(host: &mut dyn HostApi) {
    host.start_interactive(Box::new(JanelaBim));
}

/// Próximo id livre do prefixo (`P1`, `P2`, …) segundo o projeto do XRecord `TRS_BIM_PROJETO`.
/// Sem projeto, ou com projeto ilegível, devolve o primeiro (`P1`).
pub(crate) fn proximo_id_livre(host: &dyn HostApi, prefixo: char) -> String {
    let mut existentes: BTreeSet<String> = ler_projeto_xrecord(host)
        .ok()
        .flatten()
        .map(|p| p.elementos.iter().map(|e| e.id().to_owned()).collect())
        .unwrap_or_default();
    // Concreto de sólido livre também tem id: o próximo `P`/`V`/… não pode repetir um dele.
    existentes.extend(concreto_registro::ids_livres(host));
    (1u32..)
        .map(|n| format!("{prefixo}{n}"))
        .find(|candidato| !existentes.contains(candidato))
        .unwrap_or_else(|| format!("{prefixo}1"))
}

pub(crate) fn despachar_pilar(host: &mut dyn HostApi) {
    let id = proximo_id_livre(host, 'P');
    host.start_interactive(Box::new(JanelaElemento::Pilar(id)));
}

pub(crate) fn despachar_viga(host: &mut dyn HostApi) {
    let id = proximo_id_livre(host, 'V');
    host.start_interactive(Box::new(JanelaElemento::Viga(id)));
}

pub(crate) fn despachar_laje(host: &mut dyn HostApi) {
    let id = proximo_id_livre(host, 'L');
    host.start_interactive(Box::new(JanelaElemento::Laje(id)));
}

pub(crate) fn despachar_sapata(host: &mut dyn HostApi) {
    let id = proximo_id_livre(host, 'S');
    host.start_interactive(Box::new(JanelaElemento::Sapata(id)));
}

pub(crate) fn despachar_muro(host: &mut dyn HostApi) {
    let id = proximo_id_livre(host, 'M');
    host.start_interactive(Box::new(JanelaElemento::Muro(id)));
}

pub(crate) fn despachar_bueiro(host: &mut dyn HostApi) {
    let id = proximo_id_livre(host, 'B');
    host.start_interactive(Box::new(JanelaElemento::Bueiro(id)));
}

pub(crate) fn executar_elemento_pendente(host: &mut dyn HostApi) {
    let pendente = match tirar_elemento() {
        Ok(p) => p,
        Err(()) => {
            host.push_error(&format!(
                "{COMANDO_EXECUTAR_ELEMENTO}: estado interno envenenado; repita o comando"
            ));
            return;
        }
    };
    let elemento = match pendente {
        None => {
            host.push_error(&format!(
                "{COMANDO_EXECUTAR_ELEMENTO} é interno; use TRS_PILAR, TRS_VIGA, TRS_LAJE, \
                 TRS_SAPATA, TRS_MURO ou TRS_BUEIRO"
            ));
            return;
        }
        Some(Err(motivo)) => {
            host.push_error(&format!("TRS_BIM: {motivo}"));
            return;
        }
        Some(Ok(elem)) => elem,
    };
    if let Err(erro) = criar_elemento(host, elemento) {
        host.push_error(&format!("TRS_BIM: {erro}"));
    }
}

pub(crate) fn executar_quantitativos(host: &mut dyn HostApi) {
    if let Err(erro) = rodar_quantitativos(host) {
        marcar_falha(host, PAINEL_BIM);
        host.push_error(&format!("{COMANDO_QUANTITATIVOS}: {erro}"));
    }
}

pub(crate) fn despachar_exportar_ifc(host: &mut dyn HostApi) {
    // Configuração por XRecord (caminho, versão, EPSG e escolha de barras). Com «Só as lançadas no TRSul», a lista do
    // Revit nem é lida (m2a); escolha desconhecida vale «Todas» e avisa uma vez (m2c).
    let config = ler_config_exportacao_xrecord(host);
    let so_trsul = config.is_some() && ler_so_trsul_xrecord(host);
    if config.is_some()
        && let Some(valor) = barras_desconhecidas_xrecord(host)
    {
        host.push_info(&format!(
            "aviso: {COMANDO_EXPORTAR_IFC}: escolha de barras «{valor}» desconhecida; usadas «Todas»"
        ));
    }
    // Com peça BIM ou com armadura (qualquer uma das duas basta); sem nenhuma, o erro sai antes da janela.
    let projeto = match projeto_para_exportar(host) {
        Ok(p) => p,
        Err(erro) => {
            host.push_error(&format!("{COMANDO_EXPORTAR_IFC}: {erro}"));
            return;
        }
    };
    let conjuntos = match conjuntos_ifc::conjuntos_do_desenho(host, so_trsul) {
        Ok(c) => c,
        Err(erro) => {
            host.push_error(&format!("{COMANDO_EXPORTAR_IFC}: {erro}"));
            return;
        }
    };
    if projeto.elementos.is_empty() && conjuntos.is_empty() {
        host.push_error(&format!(
            "{COMANDO_EXPORTAR_IFC}: {}",
            motivo_sem_nada(host, so_trsul)
        ));
        return;
    }

    if let Some((caminho, versao, epsg)) = config {
        if let Err(erro) = exportar_ifc_para_arquivo(host, &caminho, versao, &epsg, so_trsul) {
            host.push_error(&format!("{COMANDO_EXPORTAR_IFC}: {erro}"));
        }
        return;
    }

    let padrao = caminho_sugerido_ifc(caminho_do_desenho(host).as_deref());
    let epsg_padrao = ler_georref_xrecord(host);
    host.start_interactive(Box::new(JanelaExportarIfc {
        padrao,
        epsg_padrao,
    }));
}

pub(crate) fn executar_exportar_ifc(host: &mut dyn HostApi) {
    let pendente = match tirar_ifc() {
        Ok(p) => p,
        Err(()) => {
            host.push_error(&format!(
                "{COMANDO_EXPORTAR_IFC_EXECUTAR}: estado interno envenenado; repita o comando"
            ));
            return;
        }
    };
    let (caminho, versao, epsg) = match pendente {
        None => {
            host.push_error(&format!(
                "{COMANDO_EXPORTAR_IFC_EXECUTAR} é interno; use {COMANDO_EXPORTAR_IFC}"
            ));
            return;
        }
        Some(Err(motivo)) => {
            host.push_error(&format!("{COMANDO_EXPORTAR_IFC}: {motivo}"));
            return;
        }
        Some(Ok(par)) => par,
    };

    let so_trsul = tirar_so_trsul();
    match exportar_ifc_para_arquivo(host, &caminho, versao, &epsg, so_trsul) {
        Err(erro) => host.push_error(&format!("{COMANDO_EXPORTAR_IFC}: {erro}")),
        Ok(()) => {
            let lembrado = normalizar_epsg(&epsg).unwrap_or_default();
            if let Err(erro) = gravar_georref_xrecord(host, &lembrado) {
                host.push_error(&format!(
                    "{COMANDO_EXPORTAR_IFC}: sistema de coordenadas não foi lembrado: {erro}"
                ));
            }
        }
    }
}

// --------------------------------------------------------------------------
// Materialização 3D, XData "TRSBIM", idempotência e XRecord "TRS_BIM_PROJETO"
// --------------------------------------------------------------------------

/// Cria ou atualiza um elemento BIM no desenho:
/// 1. Valida geometria e calcula quantitativo;
/// 2. Remove entidades anteriores com o mesmo `id` em XData `"TRSBIM"` (idempotência);
/// 3. Materializa o sólido 3D (`SolidOperation::Create`) ou malha (`EntityType::PolyfaceMesh`);
/// 4. Grava o carimbo XData `"TRSBIM"` na entidade criada;
/// 5. Atualiza o XRecord `"TRS_BIM_PROJETO"`.
pub(crate) fn criar_elemento(
    host: &mut dyn HostApi,
    elemento: ElementoBim,
) -> Result<Handle, String> {
    if elemento.id() == CLASSE_BIM_PRANCHA {
        return Err(format!(
            "o id `{CLASSE_BIM_PRANCHA}` é reservado para a prancha BIM; escolha outro id"
        ));
    }
    // Id de concreto de sólido livre: recusa antes de abrir o grupo de desfazer ou mexer no XRecord.
    if concreto_registro::ids_livres(host).contains(elemento.id()) {
        return Err(format!(
            "o id `{}` já é de um concreto de sólido livre; escolha outro id",
            elemento.id()
        ));
    }
    elemento.validar().map_err(|e| e.to_string())?;
    let quantitativo = elemento.quantitativo().map_err(|e| e.to_string())?;

    // Recriar um id que já tem cópias não pode escolher uma delas: recusa antes de mexer no
    // desenho ou no XRecord.
    let existentes = handles_bim_por_id(host, elemento.id()).len();
    if existentes > 1 {
        return Err(mensagem_ids_repetidos(&[(
            elemento.id().to_owned(),
            existentes,
        )]));
    }
    // Sólido que sobrou dentro de bloco (ARRAY associativo, BLOCK, INSERT): recriar o id o apagaria.
    if ids_bim_em_bloco(host)
        .iter()
        .any(|id| id.as_str() == elemento.id())
    {
        return Err(mensagem_ids_em_bloco(&[elemento.id().to_owned()]));
    }

    host.add_layer(LayerConfig {
        name: CAMADA_BIM.to_owned(),
        ..Default::default()
    });

    host.begin_undo_group(&format!("TRSul BIM: {}", elemento.id()));

    let resultado = (|| -> Result<(Handle, bool), String> {
        let anteriores = handles_bim_por_id(host, elemento.id());
        let substituiu = !anteriores.is_empty();
        if substituiu {
            let removidos = host.remove_entities(anteriores.clone());
            let ok = removidos.len() == anteriores.len() && removidos.into_iter().all(|v| v);
            if !ok {
                return Err(format!(
                    "não foi possível remover a entidade anterior do elemento `{}`",
                    elemento.id()
                ));
            }
        }

        let handle = materializar_geometria(host, &elemento)?;
        let carimbo = montar_carimbo_bim(&elemento, &quantitativo);
        if !host.write_record(handle, carimbo) {
            let _ = host.remove_entity(handle);
            return Err(format!(
                "a base recusou gravar o carimbo XData `{APP_XDATA_BIM}` no elemento `{}`",
                elemento.id()
            ));
        }

        let mut projeto = ler_projeto_xrecord(host)?.unwrap_or_else(projeto_bim_padrao);
        if let Some(existente) = projeto
            .elementos
            .iter_mut()
            .find(|e| e.id() == elemento.id())
        {
            *existente = elemento.clone();
        } else {
            projeto.elementos.push(elemento.clone());
        }
        gravar_projeto_xrecord(host, &projeto)?;
        Ok((handle, substituiu))
    })();

    host.end_undo_group();

    match resultado {
        Ok((handle, substituiu)) => {
            host.set_dirty();
            let acao = if substituiu { "substituído" } else { "criado" };
            host.push_info(&format!(
                "TRSul BIM: {} `{}` {acao} ({:.3} m³, fôrma {:.3} m², {:.2} kN)",
                quantitativo.tipo.rotulo(),
                quantitativo.id,
                quantitativo.volume_m3,
                quantitativo.area_forma_m2,
                quantitativo.peso_kn
            ));
            Ok(handle)
        }
        Err(erro) => Err(erro),
    }
}

fn materializar_geometria(
    host: &mut dyn HostApi,
    elemento: &ElementoBim,
) -> Result<Handle, String> {
    if let Some(primitiva) = primitiva_ortogonal(elemento) {
        let handle = host.solid_operation(SolidOperation::Create {
            primitive: primitiva,
            layer: Some(CAMADA_BIM.to_owned()),
        })?;
        if handle.is_null() {
            return Err(format!(
                "a base retornou handle nulo ao criar sólido 3D para `{}`",
                elemento.id()
            ));
        }
        return Ok(handle);
    }

    let malha = gerar_malha(elemento).map_err(|e| e.to_string())?;
    let entidade = malha_para_polyface(&malha)?;
    let handle = host.add_entity(entidade);
    if handle.is_null() {
        return Err(format!(
            "a base recusou adicionar PolyfaceMesh para `{}`",
            elemento.id()
        ));
    }
    Ok(handle)
}

/// Retorna `Some(SolidPrimitive)` quando o elemento é prismático/cilíndrico ortogonal simples.
/// Elementos rotacionados, inclinados ou compostos retornam `None` e são materializados via
/// `PolyfaceMesh` a partir de `civil_bim::gerar_malha`.
fn primitiva_ortogonal(elemento: &ElementoBim) -> Option<SolidPrimitive> {
    match elemento {
        ElementoBim::PilarRetangular {
            base,
            largura,
            profundidade,
            altura,
            rotacao_rad,
            ..
        } if tol::nulo_angulo(*rotacao_rad) => Some(SolidPrimitive::Box {
            center: [base[0], base[1], base[2] + 0.5 * altura],
            size: [*largura, *profundidade, *altura],
        }),
        ElementoBim::PilarCircular {
            base,
            diametro,
            altura,
            ..
        } => Some(SolidPrimitive::Cylinder {
            center: *base,
            radius: 0.5 * diametro,
            height: *altura,
        }),
        ElementoBim::VigaRetangular {
            inicio,
            fim,
            largura,
            altura,
            ..
        } => {
            let dx = fim[0] - inicio[0];
            let dy = fim[1] - inicio[1];
            let dz = fim[2] - inicio[2];
            if !tol::nulo_comprimento(dz) {
                return None;
            }
            let centro = [
                0.5 * (inicio[0] + fim[0]),
                0.5 * (inicio[1] + fim[1]),
                inicio[2],
            ];
            if tol::nulo_comprimento(dy) && !tol::nulo_comprimento(dx) {
                Some(SolidPrimitive::Box {
                    center: centro,
                    size: [dx.abs(), *largura, *altura],
                })
            } else if tol::nulo_comprimento(dx) && !tol::nulo_comprimento(dy) {
                Some(SolidPrimitive::Box {
                    center: centro,
                    size: [*largura, dy.abs(), *altura],
                })
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Converte uma `MalhaBim` fechada em `EntityType::PolyfaceMesh` na camada `TRSul-BIM`.
fn malha_para_polyface(malha: &MalhaBim) -> Result<EntityType, String> {
    if malha.vertices.len() < 3 || malha.faces_triangulares.is_empty() {
        return Err("malha BIM sem vértices ou faces suficientes".to_owned());
    }
    let mut mesh = PolyfaceMesh::new();
    mesh.common.layer = CAMADA_BIM.to_owned();
    let mut ids_vertices = Vec::with_capacity(malha.vertices.len());
    for v in &malha.vertices {
        ids_vertices.push(mesh.add_vertex(PolyfaceVertex::new(Vector3::new(v[0], v[1], v[2]))));
    }
    for tri in &malha.faces_triangulares {
        let i0 = ids_vertices
            .get(tri[0])
            .copied()
            .ok_or_else(|| "índice de vértice fora da malha".to_owned())?;
        let i1 = ids_vertices
            .get(tri[1])
            .copied()
            .ok_or_else(|| "índice de vértice fora da malha".to_owned())?;
        let i2 = ids_vertices
            .get(tri[2])
            .copied()
            .ok_or_else(|| "índice de vértice fora da malha".to_owned())?;
        mesh.add_face(PolyfaceFace::triangle(i0, i1, i2));
    }
    Ok(EntityType::PolyfaceMesh(mesh))
}

pub(crate) fn montar_carimbo_bim(
    elem: &ElementoBim,
    q: &QuantitativoElemento,
) -> ExtendedDataRecord {
    let mut reg = ExtendedDataRecord::new(APP_XDATA_BIM);
    reg.add_value(XDataValue::String(q.id.clone()));
    reg.add_value(XDataValue::String(q.tipo.rotulo().to_owned()));
    reg.add_value(XDataValue::String(q.pavimento.clone()));
    reg.add_value(XDataValue::Real(material_do_elemento(elem).fck_mpa));
    reg.add_value(XDataValue::Real(q.volume_m3));
    reg.add_value(XDataValue::Real(q.area_forma_m2));
    reg.add_value(XDataValue::Real(q.peso_kn));
    reg
}

fn material_do_elemento(elem: &ElementoBim) -> &MaterialConcreto {
    match elem {
        ElementoBim::PilarRetangular { material, .. }
        | ElementoBim::PilarCircular { material, .. }
        | ElementoBim::VigaRetangular { material, .. }
        | ElementoBim::VigaT { material, .. }
        | ElementoBim::LajeMacica { material, .. }
        | ElementoBim::SapataIsolada { material, .. }
        | ElementoBim::MuroArrimo { material, .. }
        | ElementoBim::BueiroCelular { material, .. }
        | ElementoBim::SolidoLivre { material, .. } => material,
    }
}

pub(crate) fn id_do_carimbo_bim(host: &dyn HostApi, handle: Handle) -> Option<String> {
    let reg = host.read_record(handle, APP_XDATA_BIM)?;
    match reg.values.first() {
        Some(XDataValue::String(id))
            if !id.trim().is_empty() && id.as_str() != CLASSE_BIM_PRANCHA =>
        {
            Some(id.clone())
        }
        _ => None,
    }
}

fn handles_bim_por_id(host: &dyn HostApi, id: &str) -> Vec<Handle> {
    host.document()
        .entities()
        .filter_map(|e| {
            let h = e.common().handle;
            (id_do_carimbo_bim(host, h).as_deref() == Some(id)).then_some(h)
        })
        .collect()
}

pub(crate) fn ids_bim_ativos_no_desenho(host: &dyn HostApi) -> BTreeSet<String> {
    host.document()
        .entities()
        .filter_map(|e| id_do_carimbo_bim(host, e.common().handle))
        .collect()
}

/// Ids de peça BIM que aparecem em mais de um sólido do desenho (cópia com COPY ou MIRROR leva o
/// carimbo XDATA junto). Em ordem de id; só os com contagem maior que 1.
pub(crate) fn ids_bim_repetidos(host: &dyn HostApi) -> Vec<(String, usize)> {
    let mut contagem: BTreeMap<String, usize> = BTreeMap::new();
    for e in host.document().entities() {
        if let Some(id) = id_do_carimbo_bim(host, e.common().handle) {
            *contagem.entry(id).or_insert(0) += 1;
        }
    }
    contagem.into_iter().filter(|(_, n)| *n > 1).collect()
}

/// Ids de peça BIM com sólido dentro de bloco (ARRAY associativo, BLOCK ou INSERT: a base leva o
/// carimbo junto e põe o sólido num bloco). Em ordem de id, sem repetição.
pub(crate) fn ids_bim_em_bloco(host: &dyn HostApi) -> Vec<String> {
    let doc = host.document();
    let blocos: Vec<Handle> = doc
        .block_records
        .iter()
        .filter(|br| !br.is_model_space() && !br.is_paper_space())
        .map(|br| br.handle)
        .collect();
    let ids: BTreeSet<String> = doc
        .entities()
        .filter(|e| blocos.contains(&e.common().owner_handle))
        .filter_map(|e| id_do_carimbo_bim(host, e.common().handle))
        .collect();
    ids.into_iter().collect()
}

/// Mensagem de erro para ids de peça BIM repetidos no desenho.
pub(crate) fn mensagem_ids_repetidos(repetidos: &[(String, usize)]) -> String {
    let lista: Vec<String> = repetidos
        .iter()
        .map(|(id, n)| format!("`{id}` ({n} sólidos)"))
        .collect();
    format!(
        "o desenho tem cópias de peças BIM: {}. Uma cópia feita com COPY ou MIRROR não vira peça \
         BIM: apague as cópias ou crie a peça com o comando do elemento (TRS_PILAR, TRS_VIGA, \
         TRS_LAJE, TRS_SAPATA, TRS_MURO ou TRS_BUEIRO) usando outro id, ou, se for concreto de sólido \
         livre, rode TRS_CONCRETO na cópia com outro nome",
        lista.join(", ")
    )
}

/// Mensagem de erro para ids de peça BIM dentro de bloco.
pub(crate) fn mensagem_ids_em_bloco(ids: &[String]) -> String {
    let lista: Vec<String> = ids.iter().map(|id| format!("`{id}`")).collect();
    format!(
        "o desenho tem peças BIM dentro de bloco: {}. ARRAY associativo, BLOCK ou INSERT não viram \
         peça BIM: exploda o arranjo ou bloco e rode PURGE (a definição do bloco fica no desenho \
         depois do EXPLODE ou do ERASE), apague as cópias ou crie a peça com o comando do elemento \
         usando outro id",
        lista.join(", ")
    )
}

// --------------------------------------------------------------------------
// Quantitativos (TRS_BIMQUANTITATIVOS) e Exportação IFC (TRS_EXPORTARIFC)
// --------------------------------------------------------------------------

pub(crate) fn carregar_projeto_ativo(host: &dyn HostApi) -> Result<ProjetoBim, String> {
    // Sólido de peça BIM dentro de bloco (ARRAY associativo, BLOCK, INSERT): a base o põe num
    // bloco anônimo e o id ficaria contado uma vez, sem aviso. Recusa antes da contagem.
    let em_bloco = ids_bim_em_bloco(host);
    if !em_bloco.is_empty() {
        return Err(mensagem_ids_em_bloco(&em_bloco));
    }
    // Cópia de sólido BIM: quantitativo, IFC e prancha recusam o desenho em vez de contar o id
    // uma vez só (o CSV e o IFC ficariam errados sem aviso).
    let repetidos = ids_bim_repetidos(host);
    if !repetidos.is_empty() {
        return Err(mensagem_ids_repetidos(&repetidos));
    }
    // Concreto de sólido livre entra junto: sem XRecord do projeto, vale o projeto padrão.
    let livres = concreto_registro::elementos_livres(host)?;
    let mut projeto = match ler_projeto_xrecord(host)? {
        Some(projeto) => projeto,
        None if livres.is_empty() => {
            return Err(
                "nenhum projeto BIM encontrado no desenho (use TRS_PILAR, TRS_VIGA, TRS_LAJE, \
                 TRS_SAPATA, TRS_MURO, TRS_BUEIRO ou TRS_CONCRETO)"
                    .to_owned(),
            );
        }
        None => projeto_bim_padrao(),
    };
    projeto.elementos.extend(livres);
    let ativos = ids_bim_ativos_no_desenho(host);
    projeto.elementos.retain(|e| ativos.contains(e.id()));
    Ok(projeto)
}

pub(crate) fn rodar_quantitativos(host: &mut dyn HostApi) -> Result<ResumoProjetoBim, String> {
    let projeto = carregar_projeto_ativo(host)?;
    if projeto.elementos.is_empty() {
        return Err("o projeto BIM não possui elementos ativos no desenho".to_owned());
    }
    avisar_unidade_se_ha_concreto_livre(host, &projeto.elementos);
    let resumo = resumir_projeto(&projeto.elementos).map_err(|e| e.to_string())?;
    let csv = gerar_csv_quantitativos(&resumo);
    let (situacao_csv, aviso_csv) = gravar_ao_lado(host, "bim-quantitativos", &csv);
    let (situacao_xlsx, aviso_xlsx) = gravar_xlsx_quantitativos(host, &resumo);
    let avisos: Vec<String> = aviso_csv.into_iter().chain(aviso_xlsx).collect();
    let situacao = if avisos.is_empty() {
        format!(
            "{} — {situacao_csv}; {situacao_xlsx}",
            nome_do_desenho(host)
        )
    } else {
        format!(
            "{} — {situacao_csv}; {situacao_xlsx} ({})",
            nome_do_desenho(host),
            avisos.join("; ")
        )
    };
    let painel = montar_painel_bim(&projeto, &resumo, &situacao);
    mostrar(host, painel)?;

    host.push_info(&format!(
        "TRSul BIM Quantitativos: {} elemento(s) | volume {:.3} m³ | fôrma {:.3} m² | peso {:.2} kN ({:.3} t)",
        resumo.total_elementos,
        resumo.volume_total_m3,
        resumo.area_forma_total_m2,
        resumo.peso_total_kn,
        resumo.peso_total_ton
    ));
    Ok(resumo)
}

pub(crate) fn gerar_csv_quantitativos(resumo: &ResumoProjetoBim) -> String {
    let mut s = String::from(
        "escopo;id;tipo;pavimento;quantidade;volume_m3;area_forma_m2;peso_kn;peso_ton\n",
    );
    for q in &resumo.elementos {
        let _ = writeln!(
            s,
            "ELEMENTO;{};{};{};1;{:.4};{:.4};{:.3};{:.4}",
            limpar_csv(&q.id),
            limpar_csv(q.tipo.rotulo()),
            limpar_csv(&q.pavimento),
            q.volume_m3,
            q.area_forma_m2,
            q.peso_kn,
            q.peso_ton
        );
    }
    for (pav, tot) in &resumo.por_pavimento {
        let _ = writeln!(
            s,
            "PAVIMENTO;-;-;{};{};{:.4};{:.4};{:.3};{:.4}",
            limpar_csv(pav),
            tot.quantidade,
            tot.volume_m3,
            tot.area_forma_m2,
            tot.peso_kn,
            tot.peso_ton
        );
    }
    let _ = writeln!(
        s,
        "TOTAL;-;-;-;{};{:.4};{:.4};{:.3};{:.4}",
        resumo.total_elementos,
        resumo.volume_total_m3,
        resumo.area_forma_total_m2,
        resumo.peso_total_kn,
        resumo.peso_total_ton
    );
    s
}

/// Abas da planilha dos quantitativos: `Elementos` (uma linha por elemento e um TOTAL) e
/// `Pavimentos` (uma linha por pavimento e um TOTAL).
fn abas_quantitativos(resumo: &ResumoProjetoBim) -> Vec<Aba> {
    let texto = |t: &str| Celula::Texto(t.to_owned());
    let titulo = |t: &str| Celula::Titulo(t.to_owned());
    let cabecalho = |nomes: &[&str]| -> Vec<Celula> { nomes.iter().map(|n| titulo(n)).collect() };

    let mut elementos = vec![cabecalho(&[
        "Id",
        "Tipo",
        "Pavimento",
        "Volume (m³)",
        "Fôrma (m²)",
        "Peso (kN)",
        "Peso (t)",
    ])];
    for q in &resumo.elementos {
        elementos.push(vec![
            texto(&q.id),
            texto(q.tipo.rotulo()),
            texto(&q.pavimento),
            Celula::Numero(q.volume_m3, Formato::Casas3),
            Celula::Numero(q.area_forma_m2, Formato::Casas3),
            Celula::Numero(q.peso_kn, Formato::Casas2),
            Celula::Numero(q.peso_ton, Formato::Casas3),
        ]);
    }
    elementos.push(vec![
        titulo("TOTAL"),
        Celula::Vazia,
        Celula::Vazia,
        Celula::Numero(resumo.volume_total_m3, Formato::Casas3),
        Celula::Numero(resumo.area_forma_total_m2, Formato::Casas3),
        Celula::Numero(resumo.peso_total_kn, Formato::Casas2),
        Celula::Numero(resumo.peso_total_ton, Formato::Casas3),
    ]);

    let mut pavimentos = vec![cabecalho(&[
        "Pavimento",
        "Quantidade",
        "Volume (m³)",
        "Fôrma (m²)",
        "Peso (kN)",
        "Peso (t)",
    ])];
    for (pav, tot) in &resumo.por_pavimento {
        pavimentos.push(vec![
            texto(pav),
            Celula::Numero(tot.quantidade as f64, Formato::Geral),
            Celula::Numero(tot.volume_m3, Formato::Casas3),
            Celula::Numero(tot.area_forma_m2, Formato::Casas3),
            Celula::Numero(tot.peso_kn, Formato::Casas2),
            Celula::Numero(tot.peso_ton, Formato::Casas3),
        ]);
    }
    pavimentos.push(vec![
        titulo("TOTAL"),
        Celula::Numero(resumo.total_elementos as f64, Formato::Geral),
        Celula::Numero(resumo.volume_total_m3, Formato::Casas3),
        Celula::Numero(resumo.area_forma_total_m2, Formato::Casas3),
        Celula::Numero(resumo.peso_total_kn, Formato::Casas2),
        Celula::Numero(resumo.peso_total_ton, Formato::Casas3),
    ]);

    vec![
        Aba {
            nome: "Elementos".to_owned(),
            larguras: vec![10.0, 18.0, 14.0, 12.0, 12.0, 12.0, 12.0],
            linhas: elementos,
        },
        Aba {
            nome: "Pavimentos".to_owned(),
            larguras: vec![14.0, 12.0, 12.0, 12.0, 12.0, 12.0],
            linhas: pavimentos,
        },
    ]
}

/// Planilha `.xlsx` dos quantitativos (duas abas, ver [`abas_quantitativos`]). Valores sem
/// arredondar; o formato só muda a exibição; nenhuma fórmula.
pub(crate) fn gerar_xlsx_quantitativos(resumo: &ResumoProjetoBim) -> Result<Vec<u8>, String> {
    civil_xlsx::pasta(&abas_quantitativos(resumo)).map_err(|e| e.to_string())
}

/// Grava o `.xlsx` dos quantitativos ao lado do desenho. Erro ao montar ou gravar não derruba o
/// comando: vira aviso, e a situação diz que não foi gravado.
fn gravar_xlsx_quantitativos(
    host: &dyn HostApi,
    resumo: &ResumoProjetoBim,
) -> (String, Option<String>) {
    match gerar_xlsx_quantitativos(resumo) {
        Ok(bytes) => gravar_xlsx_ao_lado(host, "bim-quantitativos", &bytes),
        Err(motivo) => (
            "XLSX não gravado".to_owned(),
            Some(format!("não foi possível montar o XLSX: {motivo}")),
        ),
    }
}

fn limpar_csv(texto: &str) -> String {
    texto.replace(';', ",").replace(['\r', '\n'], " ")
}

fn montar_painel_bim(projeto: &ProjetoBim, resumo: &ResumoProjetoBim, situacao: &str) -> PanelDef {
    let linhas_elementos: Vec<Vec<String>> = resumo
        .elementos
        .iter()
        .map(|q| {
            vec![
                q.id.clone(),
                q.tipo.rotulo().to_owned(),
                q.pavimento.clone(),
                format!("{:.3}", q.volume_m3),
                format!("{:.3}", q.area_forma_m2),
                format!("{:.2}", q.peso_kn),
                format!("{:.3}", q.peso_ton),
            ]
        })
        .collect();

    let linhas_pavimento: Vec<Vec<String>> = resumo
        .por_pavimento
        .iter()
        .map(|(pav, tot)| {
            vec![
                pav.clone(),
                tot.quantidade.to_string(),
                format!("{:.3}", tot.volume_m3),
                format!("{:.3}", tot.area_forma_m2),
                format!("{:.2}", tot.peso_kn),
                format!("{:.3}", tot.peso_ton),
            ]
        })
        .collect();

    let linhas_tipo: Vec<Vec<String>> = resumo
        .por_tipo
        .iter()
        .map(|(tipo, tot)| {
            vec![
                tipo.rotulo().to_owned(),
                tot.quantidade.to_string(),
                format!("{:.3}", tot.volume_m3),
                format!("{:.3}", tot.area_forma_m2),
                format!("{:.2}", tot.peso_kn),
                format!("{:.3}", tot.peso_ton),
            ]
        })
        .collect();

    PanelDef::new(PAINEL_BIM, "TRSul: quantitativos BIM")
        .with_width(600.0)
        .with_control(DialogControl::Label {
            id: "situacao".to_owned(),
            text: situacao.to_owned(),
            align_h: None,
        })
        .with_control(DialogControl::InfoText {
            text: format!(
                "Projeto: {} | {} elemento(s) | Total: {:.3} m³ | Fôrma: {:.3} m² | Peso: {:.2} kN ({:.3} t)",
                projeto.nome,
                resumo.total_elementos,
                resumo.volume_total_m3,
                resumo.area_forma_total_m2,
                resumo.peso_total_kn,
                resumo.peso_total_ton
            ),
            align_h: None,
        })
        .with_control(DialogControl::Table {
            id: "bim_elementos".to_owned(),
            label: Some("Por elemento".to_owned()),
            headers: vec![
                "ID".to_owned(),
                "Tipo".to_owned(),
                "Pavimento".to_owned(),
                "Vol (m³)".to_owned(),
                "Fôrma (m²)".to_owned(),
                "Peso (kN)".to_owned(),
                "Peso (t)".to_owned(),
            ],
            rows: linhas_elementos,
            allow_add: false,
            allow_delete: false,
        })
        .with_control(DialogControl::Table {
            id: "bim_pavimentos".to_owned(),
            label: Some("Por pavimento".to_owned()),
            headers: vec![
                "Pavimento".to_owned(),
                "Qtd".to_owned(),
                "Vol (m³)".to_owned(),
                "Fôrma (m²)".to_owned(),
                "Peso (kN)".to_owned(),
                "Peso (t)".to_owned(),
            ],
            rows: linhas_pavimento,
            allow_add: false,
            allow_delete: false,
        })
        .with_control(DialogControl::Table {
            id: "bim_tipos".to_owned(),
            label: Some("Por tipo".to_owned()),
            headers: vec![
                "Tipo".to_owned(),
                "Qtd".to_owned(),
                "Vol (m³)".to_owned(),
                "Fôrma (m²)".to_owned(),
                "Peso (kN)".to_owned(),
                "Peso (t)".to_owned(),
            ],
            rows: linhas_tipo,
            allow_add: false,
            allow_delete: false,
        })
}

/// Com peça de concreto livre no quantitativo ou no IFC, repete o aviso de unidade (volume e fôrma supõem metro).
fn avisar_unidade_se_ha_concreto_livre(host: &mut dyn HostApi, elementos: &[ElementoBim]) {
    let ha_livre = elementos
        .iter()
        .any(|e| matches!(e, ElementoBim::SolidoLivre { .. }));
    if ha_livre && let Some(aviso) = concreto_comando::aviso_unidade(host) {
        host.push_info(&aviso);
    }
}

/// Grava o IFC do desenho. Elementos BIM e conjuntos de armadura (`so_trsul`: só os modelados) saem juntos; sem
/// nenhum dos dois, o erro sai antes de gravar. A conta roda no pulso dos comandos longos. Erro devolve o motivo,
/// sem o prefixo do comando, e nada é gravado.
pub(crate) fn exportar_ifc_para_arquivo(
    host: &mut dyn HostApi,
    caminho: &Path,
    versao: VersaoIfc,
    epsg: &str,
    so_trsul: bool,
) -> Result<(), String> {
    let projeto = projeto_para_exportar(host)?;
    avisar_unidade_se_ha_concreto_livre(host, &projeto.elementos);
    let conjuntos = conjuntos_ifc::conjuntos_do_desenho(host, so_trsul)?;
    if projeto.elementos.is_empty() && conjuntos.is_empty() {
        return Err(motivo_sem_nada(host, so_trsul));
    }
    // Linha ilegível da janela ou das malhas não para a exportação (I5): os conjuntos dela saem pela posição.
    let ilegiveis = conjuntos_ifc::linhas_ilegiveis(host);
    // Posições da lista do Revit com cota ilegível saem sem cotas (m4): a mensagem final as conta.
    let sem_cotas = if so_trsul {
        0
    } else {
        conjunto_dwg::lista_do_desenho(host)
            .ok()
            .flatten()
            .map_or(0, |lista| {
                conjuntos_ifc::posicoes_sem_cotas_legiveis(&lista)
            })
    };
    let opcoes = OpcoesIfc {
        versao,
        carimbo_unix: agora_unix(),
        codigo_epsg: epsg.to_owned(),
    };
    let n_elementos = projeto.elementos.len();
    let n_conjuntos = conjuntos.len();
    let tem_pecas = n_elementos > 0;
    let conta = com_pulso(host, "exportando IFC", move || {
        exportar_ifc_de_conjuntos(&projeto, &conjuntos, &opcoes)
    })
    .ok_or_else(|| "a conta do IFC foi interrompida".to_owned())?;
    let (conteudo, resumo) = conta.map_err(|e| e.to_string())?;
    gravar_arquivo_atomico(caminho, conteudo.as_bytes())?;
    let sistema = match normalizar_epsg(epsg) {
        Ok(codigo) if !codigo.is_empty() => format!("sistema de coordenadas {codigo}"),
        _ => "sem sistema de coordenadas".to_owned(),
    };
    // Sem armadura, a mensagem diz «0 grupo(s) de armadura», como no main (só peças BIM).
    let armadura = if n_conjuntos > 0 {
        format!(
            ", {n_conjuntos} conjunto(s) de armadura: {} pelo nome, {} pela posição, {} em grupo, {} sem peça",
            resumo.por_nome, resumo.pela_posicao, resumo.em_grupo, resumo.soltos
        )
    } else {
        ", 0 grupo(s) de armadura".to_owned()
    };
    host.push_info(&format!(
        "TRSul BIM: IFC {} exportado em «{}» ({n_elementos} elemento(s){armadura}; {sistema})",
        versao.schema(),
        caminho.display(),
    ));
    if tem_pecas && resumo.soltos > 0 {
        host.push_info(&format!(
            "TRSul BIM: aviso: {} conjunto(s) fora de todas as peças",
            resumo.soltos
        ));
    }
    if sem_cotas > 0 {
        host.push_info(&format!(
            "TRSul BIM: aviso: {sem_cotas} posição(ões) sem cotas no IFC (cotas ilegíveis)"
        ));
    }
    if ilegiveis > 0 {
        host.push_info(&format!(
            "TRSul BIM: aviso: {ilegiveis} linha(s) de dados de janela ilegíveis: o nome da peça desses conjuntos não foi lido."
        ));
    }
    Ok(())
}

/// Segundos desde 1970-01-01 UTC agora; relógio anterior à época vira `0`.
fn agora_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_secs()).ok())
        .unwrap_or(0)
}

fn gravar_arquivo_atomico(caminho: &Path, bytes: &[u8]) -> Result<(), String> {
    let pasta = caminho
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if !pasta.exists() {
        return Err(format!("a pasta «{}» não existe", pasta.display()));
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let tmp = pasta.join(format!(".trsul-ifc-{}-{nanos}.tmp", std::process::id()));
    let escrito = (|| -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        Ok(())
    })();
    if let Err(e) = escrito {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!(
            "não foi possível gravar «{}»: {e}",
            caminho.display()
        ));
    }
    if let Err(e) = std::fs::rename(&tmp, caminho) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!(
            "não foi possível finalizar «{}»: {e}",
            caminho.display()
        ));
    }
    Ok(())
}

fn caminho_sugerido_ifc(dwg: Option<&Path>) -> String {
    let Some(dwg) = dwg else {
        return String::new();
    };
    let Some(nome) = dwg.file_stem() else {
        return String::new();
    };
    let mut arq = nome.to_os_string();
    arq.push("-bim.ifc");
    let pasta = dwg.parent().unwrap_or_else(|| Path::new(""));
    pasta.join(arq).display().to_string()
}

fn ler_config_exportacao_xrecord(host: &dyn HostApi) -> Option<(PathBuf, VersaoIfc, String)> {
    let entradas = host.read_xrecord(DICIONARIO, XRECORD_BIM_EXPORTAR).ok()?;
    let mut caminho: Option<PathBuf> = None;
    let mut versao = VersaoIfc::Ifc4;
    let mut epsg: Option<String> = None;
    for e in entradas {
        if let XRecordValue::String(s) = e.value {
            let t = s.trim();
            if t.eq_ignore_ascii_case("IFC2X3") {
                versao = VersaoIfc::Ifc2x3;
            } else if t.eq_ignore_ascii_case("IFC4") {
                versao = VersaoIfc::Ifc4;
            } else if t.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("EPSG:")) {
                epsg = Some(t.to_owned());
            } else if t
                .get(..7)
                .is_some_and(|p| p.eq_ignore_ascii_case("BARRAS:"))
            {
                // Escolha de barras («BARRAS:TRSUL»): lida por `ler_so_trsul_xrecord`.
            } else if !t.is_empty() && caminho.is_none() {
                caminho = Some(PathBuf::from(t));
            }
        }
    }
    let epsg = epsg.unwrap_or_else(|| ler_georref_xrecord(host));
    caminho.map(|c| (c, versao, epsg))
}

/// Escolha de barras da configuração por XRecord com valor desconhecido (m2c): o texto dela, para o aviso. Vale
/// «Todas». Conhecidos: `BARRAS:TRSUL` e `BARRAS:TODAS` (sem espaço, sem diferença de maiúsculas).
fn barras_desconhecidas_xrecord(host: &dyn HostApi) -> Option<String> {
    let entradas = host.read_xrecord(DICIONARIO, XRECORD_BIM_EXPORTAR).ok()?;
    entradas.iter().find_map(|e| match &e.value {
        XRecordValue::String(s)
            if s.trim()
                .get(..7)
                .is_some_and(|p| p.eq_ignore_ascii_case("BARRAS:"))
                && !["BARRAS:TRSUL", "BARRAS:TODAS"]
                    .iter()
                    .any(|k| s.trim().eq_ignore_ascii_case(k)) =>
        {
            Some(s.trim().to_owned())
        }
        _ => None,
    })
}

/// `true` quando a configuração por XRecord pede só as barras lançadas no TRSul (texto `BARRAS:TRSUL`).
fn ler_so_trsul_xrecord(host: &dyn HostApi) -> bool {
    host.read_xrecord(DICIONARIO, XRECORD_BIM_EXPORTAR)
        .is_ok_and(|entradas| {
            entradas.iter().any(|e| {
                matches!(&e.value, XRecordValue::String(s) if s.trim().eq_ignore_ascii_case("BARRAS:TRSUL"))
            })
        })
}

/// Sistema de coordenadas lembrado (`TRS_BIM_GEORREF`: esquema `"1"` e depois o EPSG normalizado).
/// Conteúdo ilegível ou ausente vira texto vazio, sem erro.
fn ler_georref_xrecord(host: &dyn HostApi) -> String {
    let Ok(entradas) = host.read_xrecord(DICIONARIO, XRECORD_BIM_GEORREF) else {
        return String::new();
    };
    let textos: Vec<String> = entradas
        .into_iter()
        .filter_map(|e| match e.value {
            XRecordValue::String(s) => Some(s),
            _ => None,
        })
        .collect();
    match textos.as_slice() {
        [esquema, epsg] if esquema == "1" => normalizar_epsg(epsg).unwrap_or_default(),
        _ => String::new(),
    }
}

/// Grava (cria ou atualiza) o sistema de coordenadas lembrado; `epsg` já vem normalizado.
fn gravar_georref_xrecord(host: &mut dyn HostApi, epsg: &str) -> Result<(), String> {
    let entradas = vec![
        XRecordEntry {
            code: 1,
            value: XRecordValue::String("1".to_owned()),
        },
        XRecordEntry {
            code: 1,
            value: XRecordValue::String(epsg.to_owned()),
        },
    ];
    let existe = host
        .list_xrecords(DICIONARIO)
        .map(|nomes| nomes.iter().any(|n| n == XRECORD_BIM_GEORREF))
        .unwrap_or(false);
    if existe {
        host.update_xrecord(DICIONARIO, XRECORD_BIM_GEORREF, entradas)
            .map(|_| ())
    } else {
        host.create_xrecord(DICIONARIO, XRECORD_BIM_GEORREF, entradas)
            .map(|_| ())
    }
}

// --------------------------------------------------------------------------
// Persistência do ProjetoBim no XRecord "TRS_BIM_PROJETO"
// --------------------------------------------------------------------------

fn projeto_bim_padrao() -> ProjetoBim {
    ProjetoBim {
        nome: "Projeto BIM TRSul".to_owned(),
        autor: "TRSul Civil".to_owned(),
        organizacao: "TRSul".to_owned(),
        elementos: Vec::new(),
    }
}

pub(crate) fn ler_projeto_xrecord(host: &dyn HostApi) -> Result<Option<ProjetoBim>, String> {
    let entradas = match host.read_xrecord(DICIONARIO, XRECORD_BIM_PROJETO) {
        Ok(e) => e,
        Err(_) => return Ok(None),
    };
    entradas_para_projeto(&entradas).map(Some)
}

pub(crate) fn gravar_projeto_xrecord(
    host: &mut dyn HostApi,
    projeto: &ProjetoBim,
) -> Result<(), String> {
    let entradas = projeto_para_entradas(projeto);
    let existe = host
        .list_xrecords(DICIONARIO)
        .map(|nomes| nomes.iter().any(|n| n == XRECORD_BIM_PROJETO))
        .unwrap_or(false);
    if existe {
        host.update_xrecord(DICIONARIO, XRECORD_BIM_PROJETO, entradas)
            .map(|_| ())
    } else {
        host.create_xrecord(DICIONARIO, XRECORD_BIM_PROJETO, entradas)
            .map(|_| ())
    }
}

fn projeto_para_entradas(projeto: &ProjetoBim) -> Vec<XRecordEntry> {
    let mut entradas = vec![XRecordEntry {
        code: 70,
        value: XRecordValue::Int16(VERSAO_ESQUEMA_BIM),
    }];
    // O sólido livre não entra no XRecord do projeto: não conta no índice nem no total.
    let no_registro: Vec<&ElementoBim> = projeto
        .elementos
        .iter()
        .filter(|e| !matches!(e, ElementoBim::SolidoLivre { .. }))
        .collect();
    let mut linhas = vec![
        format!("projeto.nome = {}", limpar_valor(&projeto.nome)),
        format!("projeto.autor = {}", limpar_valor(&projeto.autor)),
        format!(
            "projeto.organizacao = {}",
            limpar_valor(&projeto.organizacao)
        ),
        format!("elementos.quantidade = {}", no_registro.len()),
    ];
    for (idx, elem) in no_registro.iter().enumerate() {
        let pref = format!("elemento.{idx}");
        let mat = material_do_elemento(elem);
        linhas.push(format!("{pref}.id = {}", limpar_valor(elem.id())));
        linhas.push(format!(
            "{pref}.pavimento = {}",
            limpar_valor(elem.pavimento())
        ));
        linhas.push(format!(
            "{pref}.material.nome = {}",
            limpar_valor(&mat.nome)
        ));
        linhas.push(format!("{pref}.material.fck_mpa = {}", mat.fck_mpa));
        linhas.push(format!(
            "{pref}.material.densidade_kn_m3 = {}",
            mat.densidade_kn_m3
        ));
        match elem {
            ElementoBim::PilarRetangular {
                base,
                largura,
                profundidade,
                altura,
                rotacao_rad,
                ..
            } => {
                linhas.push(format!("{pref}.tipo = PilarRetangular"));
                linhas.push(format!("{pref}.base = {},{},{}", base[0], base[1], base[2]));
                linhas.push(format!("{pref}.largura = {largura}"));
                linhas.push(format!("{pref}.profundidade = {profundidade}"));
                linhas.push(format!("{pref}.altura = {altura}"));
                linhas.push(format!("{pref}.rotacao_rad = {rotacao_rad}"));
            }
            ElementoBim::PilarCircular {
                base,
                diametro,
                altura,
                ..
            } => {
                linhas.push(format!("{pref}.tipo = PilarCircular"));
                linhas.push(format!("{pref}.base = {},{},{}", base[0], base[1], base[2]));
                linhas.push(format!("{pref}.diametro = {diametro}"));
                linhas.push(format!("{pref}.altura = {altura}"));
            }
            ElementoBim::VigaRetangular {
                inicio,
                fim,
                largura,
                altura,
                ..
            } => {
                linhas.push(format!("{pref}.tipo = VigaRetangular"));
                linhas.push(format!(
                    "{pref}.inicio = {},{},{}",
                    inicio[0], inicio[1], inicio[2]
                ));
                linhas.push(format!("{pref}.fim = {},{},{}", fim[0], fim[1], fim[2]));
                linhas.push(format!("{pref}.largura = {largura}"));
                linhas.push(format!("{pref}.altura = {altura}"));
            }
            ElementoBim::VigaT {
                inicio,
                fim,
                largura_mesa,
                espessura_mesa,
                largura_alma,
                altura_total,
                ..
            } => {
                linhas.push(format!("{pref}.tipo = VigaT"));
                linhas.push(format!(
                    "{pref}.inicio = {},{},{}",
                    inicio[0], inicio[1], inicio[2]
                ));
                linhas.push(format!("{pref}.fim = {},{},{}", fim[0], fim[1], fim[2]));
                linhas.push(format!("{pref}.largura_mesa = {largura_mesa}"));
                linhas.push(format!("{pref}.espessura_mesa = {espessura_mesa}"));
                linhas.push(format!("{pref}.largura_alma = {largura_alma}"));
                linhas.push(format!("{pref}.altura_total = {altura_total}"));
            }
            ElementoBim::LajeMacica {
                contorno_xy,
                cota_topo,
                espessura,
                ..
            } => {
                linhas.push(format!("{pref}.tipo = LajeMacica"));
                let pts: Vec<String> = contorno_xy
                    .iter()
                    .map(|p| format!("{},{}", p[0], p[1]))
                    .collect();
                linhas.push(format!("{pref}.contorno_xy = {}", pts.join(";")));
                linhas.push(format!("{pref}.cota_topo = {cota_topo}"));
                linhas.push(format!("{pref}.espessura = {espessura}"));
            }
            ElementoBim::SapataIsolada {
                centro_base,
                largura_x,
                largura_y,
                altura_base,
                altura_pescoco,
                topo_x,
                topo_y,
                ..
            } => {
                linhas.push(format!("{pref}.tipo = SapataIsolada"));
                linhas.push(format!(
                    "{pref}.centro_base = {},{},{}",
                    centro_base[0], centro_base[1], centro_base[2]
                ));
                linhas.push(format!("{pref}.largura_x = {largura_x}"));
                linhas.push(format!("{pref}.largura_y = {largura_y}"));
                linhas.push(format!("{pref}.altura_base = {altura_base}"));
                linhas.push(format!("{pref}.altura_pescoco = {altura_pescoco}"));
                linhas.push(format!("{pref}.topo_x = {topo_x}"));
                linhas.push(format!("{pref}.topo_y = {topo_y}"));
            }
            ElementoBim::MuroArrimo {
                inicio,
                fim,
                espessura_base,
                espessura_topo,
                altura,
                largura_sapata,
                espessura_sapata,
                ..
            } => {
                linhas.push(format!("{pref}.tipo = MuroArrimo"));
                linhas.push(format!(
                    "{pref}.inicio = {},{},{}",
                    inicio[0], inicio[1], inicio[2]
                ));
                linhas.push(format!("{pref}.fim = {},{},{}", fim[0], fim[1], fim[2]));
                linhas.push(format!("{pref}.espessura_base = {espessura_base}"));
                linhas.push(format!("{pref}.espessura_topo = {espessura_topo}"));
                linhas.push(format!("{pref}.altura = {altura}"));
                linhas.push(format!("{pref}.largura_sapata = {largura_sapata}"));
                linhas.push(format!("{pref}.espessura_sapata = {espessura_sapata}"));
            }
            ElementoBim::BueiroCelular {
                inicio,
                fim,
                celulas,
                largura_interna,
                altura_interna,
                espessura_parede,
                espessura_laje,
                ..
            } => {
                linhas.push(format!("{pref}.tipo = BueiroCelular"));
                linhas.push(format!(
                    "{pref}.inicio = {},{},{}",
                    inicio[0], inicio[1], inicio[2]
                ));
                linhas.push(format!("{pref}.fim = {},{},{}", fim[0], fim[1], fim[2]));
                linhas.push(format!("{pref}.celulas = {celulas}"));
                linhas.push(format!("{pref}.largura_interna = {largura_interna}"));
                linhas.push(format!("{pref}.altura_interna = {altura_interna}"));
                linhas.push(format!("{pref}.espessura_parede = {espessura_parede}"));
                linhas.push(format!("{pref}.espessura_laje = {espessura_laje}"));
            }
            // Filtrado acima: o sólido livre não vai ao XRecord.
            ElementoBim::SolidoLivre { .. } => {}
        }
    }
    for linha in linhas {
        entradas.push(XRecordEntry {
            code: 1,
            value: XRecordValue::String(linha),
        });
    }
    entradas
}

fn limpar_valor(s: &str) -> String {
    s.replace(['\r', '\n'], " ").trim().to_owned()
}

fn entradas_para_projeto(entradas: &[XRecordEntry]) -> Result<ProjetoBim, String> {
    let Some(primeira) = entradas.first() else {
        return Err("XRecord TRS_BIM_PROJETO vazio".to_owned());
    };
    match (&primeira.code, &primeira.value) {
        (70, XRecordValue::Int16(v)) if *v == VERSAO_ESQUEMA_BIM => {}
        (70, XRecordValue::Int16(v)) => {
            return Err(format!("versão desconhecida em TRS_BIM_PROJETO: {v}"));
        }
        _ => {
            return Err("TRS_BIM_PROJETO não começa com versão (código 70)".to_owned());
        }
    }

    let mut kv: HashMap<String, String> = HashMap::new();
    for entrada in entradas.iter().skip(1) {
        if let XRecordValue::String(linha) = &entrada.value
            && let Some((k, v)) = linha.split_once('=')
        {
            kv.insert(k.trim().to_owned(), v.trim().to_owned());
        }
    }

    let nome = kv
        .get("projeto.nome")
        .cloned()
        .unwrap_or_else(|| "Projeto BIM TRSul".to_owned());
    let autor = kv
        .get("projeto.autor")
        .cloned()
        .unwrap_or_else(|| "TRSul Civil".to_owned());
    let organizacao = kv
        .get("projeto.organizacao")
        .cloned()
        .unwrap_or_else(|| "TRSul".to_owned());
    let qtd: usize = kv
        .get("elementos.quantidade")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);

    if qtd > entradas.len() {
        return Err(format!(
            "quantidade de elementos ({qtd}) maior que o XRecord ({} entradas)",
            entradas.len()
        ));
    }
    let mut elementos = Vec::with_capacity(qtd.min(entradas.len()));
    for idx in 0..qtd {
        let pref = format!("elemento.{idx}");
        let get = |campo: &str| -> Result<&str, String> {
            kv.get(&format!("{pref}.{campo}"))
                .map(String::as_str)
                .ok_or_else(|| format!("campo `{pref}.{campo}` ausente em TRS_BIM_PROJETO"))
        };
        let get_f64 = |campo: &str| -> Result<f64, String> {
            get(campo)?
                .parse::<f64>()
                .map_err(|_| format!("número inválido em `{pref}.{campo}`"))
        };
        let get_u32 = |campo: &str| -> Result<u32, String> {
            get(campo)?
                .parse::<u32>()
                .map_err(|_| format!("inteiro inválido em `{pref}.{campo}`"))
        };
        let get_pt3 = |campo: &str| -> Result<[f64; 3], String> {
            let txt = get(campo)?;
            let partes: Vec<&str> = txt.split(',').collect();
            if partes.len() != 3 {
                return Err(format!("ponto 3D inválido em `{pref}.{campo}`"));
            }
            let x = partes
                .first()
                .and_then(|s| s.trim().parse::<f64>().ok())
                .ok_or_else(|| format!("coordenada X inválida em `{pref}.{campo}`"))?;
            let y = partes
                .get(1)
                .and_then(|s| s.trim().parse::<f64>().ok())
                .ok_or_else(|| format!("coordenada Y inválida em `{pref}.{campo}`"))?;
            let z = partes
                .get(2)
                .and_then(|s| s.trim().parse::<f64>().ok())
                .ok_or_else(|| format!("coordenada Z inválida em `{pref}.{campo}`"))?;
            Ok([x, y, z])
        };

        let id = get("id")?.to_owned();
        let pavimento = get("pavimento")?.to_owned();
        let material = MaterialConcreto {
            nome: get("material.nome")?.to_owned(),
            fck_mpa: get_f64("material.fck_mpa")?,
            densidade_kn_m3: get_f64("material.densidade_kn_m3")?,
        };
        let tipo = get("tipo")?;
        let elem = match tipo {
            "PilarRetangular" => ElementoBim::PilarRetangular {
                id,
                pavimento,
                base: get_pt3("base")?,
                largura: get_f64("largura")?,
                profundidade: get_f64("profundidade")?,
                altura: get_f64("altura")?,
                rotacao_rad: get_f64("rotacao_rad")?,
                material,
            },
            "PilarCircular" => ElementoBim::PilarCircular {
                id,
                pavimento,
                base: get_pt3("base")?,
                diametro: get_f64("diametro")?,
                altura: get_f64("altura")?,
                material,
            },
            "VigaRetangular" => ElementoBim::VigaRetangular {
                id,
                pavimento,
                inicio: get_pt3("inicio")?,
                fim: get_pt3("fim")?,
                largura: get_f64("largura")?,
                altura: get_f64("altura")?,
                material,
            },
            "VigaT" => ElementoBim::VigaT {
                id,
                pavimento,
                inicio: get_pt3("inicio")?,
                fim: get_pt3("fim")?,
                largura_mesa: get_f64("largura_mesa")?,
                espessura_mesa: get_f64("espessura_mesa")?,
                largura_alma: get_f64("largura_alma")?,
                altura_total: get_f64("altura_total")?,
                material,
            },
            "LajeMacica" => {
                let bruto = get("contorno_xy")?;
                let mut contorno_xy = Vec::new();
                for par in bruto.split(';').filter(|p| !p.trim().is_empty()) {
                    let xy: Vec<&str> = par.split(',').collect();
                    if xy.len() != 2 {
                        return Err(format!("vértice inválido em `{pref}.contorno_xy`"));
                    }
                    let x = xy
                        .first()
                        .and_then(|s| s.trim().parse::<f64>().ok())
                        .ok_or_else(|| format!("X inválido em `{pref}.contorno_xy`"))?;
                    let y = xy
                        .get(1)
                        .and_then(|s| s.trim().parse::<f64>().ok())
                        .ok_or_else(|| format!("Y inválido em `{pref}.contorno_xy`"))?;
                    contorno_xy.push([x, y]);
                }
                ElementoBim::LajeMacica {
                    id,
                    pavimento,
                    contorno_xy,
                    cota_topo: get_f64("cota_topo")?,
                    espessura: get_f64("espessura")?,
                    material,
                }
            }
            "SapataIsolada" => ElementoBim::SapataIsolada {
                id,
                pavimento,
                centro_base: get_pt3("centro_base")?,
                largura_x: get_f64("largura_x")?,
                largura_y: get_f64("largura_y")?,
                altura_base: get_f64("altura_base")?,
                altura_pescoco: get_f64("altura_pescoco")?,
                topo_x: get_f64("topo_x")?,
                topo_y: get_f64("topo_y")?,
                material,
            },
            "MuroArrimo" => ElementoBim::MuroArrimo {
                id,
                pavimento,
                inicio: get_pt3("inicio")?,
                fim: get_pt3("fim")?,
                espessura_base: get_f64("espessura_base")?,
                espessura_topo: get_f64("espessura_topo")?,
                altura: get_f64("altura")?,
                largura_sapata: get_f64("largura_sapata")?,
                espessura_sapata: get_f64("espessura_sapata")?,
                material,
            },
            "BueiroCelular" => ElementoBim::BueiroCelular {
                id,
                pavimento,
                inicio: get_pt3("inicio")?,
                fim: get_pt3("fim")?,
                celulas: get_u32("celulas")?,
                largura_interna: get_f64("largura_interna")?,
                altura_interna: get_f64("altura_interna")?,
                espessura_parede: get_f64("espessura_parede")?,
                espessura_laje: get_f64("espessura_laje")?,
                material,
            },
            outro => return Err(format!("tipo BIM desconhecido `{outro}` em `{pref}`")),
        };
        elementos.push(elem);
    }

    Ok(ProjetoBim {
        nome,
        autor,
        organizacao,
        elementos,
    })
}

// --------------------------------------------------------------------------
// Diálogos modais (TRS_BIM, TRS_PILAR..TRS_BUEIRO, TRS_EXPORTARIFC)
// --------------------------------------------------------------------------

#[derive(Debug)]
struct JanelaBim;

impl InteractiveCommand for JanelaBim {
    fn prompt(&self) -> String {
        COMANDO_BIM.to_owned()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(
            DialogDef::new("TRSul: motor BIM 3D")
                .with_row(DialogRow::single(DialogControl::InfoText {
                    text: "Escolha o comando BIM a executar no desenho atual.".to_owned(),
                    align_h: None,
                }))
                .with_row(DialogRow::single(DialogControl::RadioGroup {
                    id: "acao".to_owned(),
                    label: "Operação BIM".to_owned(),
                    options: vec![
                        "Criar Pilar (TRS_PILAR)".to_owned(),
                        "Criar Viga (TRS_VIGA)".to_owned(),
                        "Criar Laje (TRS_LAJE)".to_owned(),
                        "Criar Sapata (TRS_SAPATA)".to_owned(),
                        "Criar Muro de Arrimo (TRS_MURO)".to_owned(),
                        "Criar Bueiro Celular (TRS_BUEIRO)".to_owned(),
                        "Quantitativos BIM (TRS_BIMQUANTITATIVOS)".to_owned(),
                        "Exportar IFC (TRS_EXPORTARIFC)".to_owned(),
                    ],
                    default_index: 0,
                    horizontal: false,
                })),
        )
    }

    fn on_dialog_response(&mut self, resposta: DialogResponse) -> CommandStep {
        match resposta {
            DialogResponse::Submitted(mapa) => {
                let idx = match mapa.get("acao") {
                    Some(DialogValue::Choice { index, .. }) => *index,
                    _ => 0,
                };
                let cmd = match idx {
                    0 => COMANDO_PILAR,
                    1 => COMANDO_VIGA,
                    2 => COMANDO_LAJE,
                    3 => COMANDO_SAPATA,
                    4 => COMANDO_MURO,
                    5 => COMANDO_BUEIRO,
                    6 => COMANDO_QUANTITATIVOS,
                    _ => COMANDO_EXPORTAR_IFC,
                };
                CommandStep::Dispatch(cmd.to_owned())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

/// Janela de um elemento BIM. Cada variante carrega o id sugerido no campo `ID` da janela.
#[derive(Debug, Clone)]
pub(crate) enum JanelaElemento {
    Pilar(String),
    Viga(String),
    Laje(String),
    Sapata(String),
    Muro(String),
    Bueiro(String),
}

impl JanelaElemento {
    fn comando(&self) -> &'static str {
        match self {
            Self::Pilar(_) => COMANDO_PILAR,
            Self::Viga(_) => COMANDO_VIGA,
            Self::Laje(_) => COMANDO_LAJE,
            Self::Sapata(_) => COMANDO_SAPATA,
            Self::Muro(_) => COMANDO_MURO,
            Self::Bueiro(_) => COMANDO_BUEIRO,
        }
    }
}

impl InteractiveCommand for JanelaElemento {
    fn prompt(&self) -> String {
        self.comando().to_owned()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(match self {
            Self::Pilar(id) => dialog_pilar(id),
            Self::Viga(id) => dialog_viga(id),
            Self::Laje(id) => dialog_laje(id),
            Self::Sapata(id) => dialog_sapata(id),
            Self::Muro(id) => dialog_muro(id),
            Self::Bueiro(id) => dialog_bueiro(id),
        })
    }

    fn on_dialog_response(&mut self, resposta: DialogResponse) -> CommandStep {
        match resposta {
            DialogResponse::Submitted(mapa) => {
                let parsed = match self {
                    Self::Pilar(_) => parse_pilar(&mapa),
                    Self::Viga(_) => parse_viga(&mapa),
                    Self::Laje(_) => parse_laje(&mapa),
                    Self::Sapata(_) => parse_sapata(&mapa),
                    Self::Muro(_) => parse_muro(&mapa),
                    Self::Bueiro(_) => parse_bueiro(&mapa),
                };
                guardar_elemento(parsed);
                CommandStep::Dispatch(COMANDO_EXECUTAR_ELEMENTO.to_owned())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

pub(crate) fn campo_texto(id: &str, rotulo: &str, padrao: &str) -> DialogControl {
    DialogControl::Text {
        id: id.to_owned(),
        label: rotulo.to_owned(),
        default: padrao.to_owned(),
    }
}

/// Campo numérico das janelas do BIM. Usa `Text` (não `Number`): a base converte `Number` com
/// `parse::<f64>()` e, se falhar (ex.: "0,25"), devolve o padrão sem aviso. O padrão sai com
/// vírgula decimal, como o usuário digita; `ler_num_mapa` aceita vírgula e ponto.
fn campo_numero(id: &str, rotulo: &str, padrao: f64, unidade: Option<&str>) -> DialogControl {
    let label = match unidade {
        Some(u) => format!("{rotulo} ({u})"),
        None => rotulo.to_owned(),
    };
    DialogControl::Text {
        id: id.to_owned(),
        label,
        default: format!("{padrao}").replace('.', ","),
    }
}

fn grupo_campos(id: &str, titulo: Option<&str>, controls: Vec<DialogControl>) -> DialogRow {
    DialogRow::single(DialogControl::Fields {
        id: id.to_owned(),
        title: titulo.map(str::to_owned),
        controls,
        collapsed: false,
    })
}

/// Campo da resposta de janela: procura no nível de cima e depois dentro de cada grupo
/// `Fields` (a base aninha os campos dos grupos). Mesmo padrão de `barragem.rs`.
pub(crate) fn valor_da_resposta<'a>(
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

pub(crate) fn ler_texto_mapa(
    mapa: &HashMap<String, DialogValue>,
    id: &str,
) -> Result<String, String> {
    match valor_da_resposta(mapa, id) {
        Some(DialogValue::Text(s)) if !s.trim().is_empty() => Ok(s.trim().to_owned()),
        _ => Err(format!("campo `{id}` não pode ser vazio")),
    }
}

pub(crate) fn ler_num_mapa(mapa: &HashMap<String, DialogValue>, id: &str) -> Result<f64, String> {
    match valor_da_resposta(mapa, id) {
        Some(DialogValue::Number(v)) if v.is_finite() => Ok(*v),
        Some(DialogValue::Text(s)) => {
            let texto = s.trim();
            if texto.is_empty() {
                return Err(format!("informe um número em `{id}`"));
            }
            // Não adivinha milhar: "1.234,5" e "1,2,3" são recusados.
            let virgulas = texto.matches(',').count();
            if virgulas > 1 || (virgulas == 1 && texto.contains('.')) {
                return Err(format!("número inválido em `{id}`"));
            }
            texto
                .replace(',', ".")
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or_else(|| format!("número inválido em `{id}`"))
        }
        _ => Err(format!("valor ausente ou inválido em `{id}`")),
    }
}

fn ler_material_mapa(mapa: &HashMap<String, DialogValue>) -> Result<MaterialConcreto, String> {
    let fck = ler_num_mapa(mapa, "fck_mpa")?;
    Ok(MaterialConcreto::novo(format!("Concreto C{fck:.0}"), fck))
}

fn dialog_pilar(id: &str) -> DialogDef {
    DialogDef::new("TRSul BIM: Pilar 3D")
        .with_row(grupo_campos(
            "g1",
            None,
            vec![
                campo_texto("id", "ID", id),
                campo_texto("pavimento", "Pavimento", "Térreo"),
                campo_numero("fck_mpa", "fck", 30.0, Some("MPa")),
            ],
        ))
        .with_row(DialogRow::single(DialogControl::RadioGroup {
            id: "secao".to_owned(),
            label: "Seção".to_owned(),
            options: vec!["Retangular".to_owned(), "Circular".to_owned()],
            default_index: 0,
            horizontal: true,
        }))
        .with_row(grupo_campos(
            "g2",
            None,
            vec![
                campo_numero("x", "Base X", 0.0, Some("m")),
                campo_numero("y", "Base Y", 0.0, Some("m")),
                campo_numero("z", "Base Z", 0.0, Some("m")),
            ],
        ))
        .with_row(grupo_campos(
            "g3",
            None,
            vec![
                campo_numero("largura", "Largura / Diâmetro", 0.30, Some("m")),
                campo_numero("profundidade", "Profundidade", 0.40, Some("m")),
                campo_numero("altura", "Altura", 3.00, Some("m")),
                campo_numero("rotacao_graus", "Rotação", 0.0, Some("°")),
            ],
        ))
}

fn parse_pilar(mapa: &HashMap<String, DialogValue>) -> Result<ElementoBim, String> {
    let id = ler_texto_mapa(mapa, "id")?;
    let pavimento = ler_texto_mapa(mapa, "pavimento")?;
    let material = ler_material_mapa(mapa)?;
    let base = [
        ler_num_mapa(mapa, "x")?,
        ler_num_mapa(mapa, "y")?,
        ler_num_mapa(mapa, "z")?,
    ];
    let largura = ler_num_mapa(mapa, "largura")?;
    let altura = ler_num_mapa(mapa, "altura")?;
    let circular = matches!(
        valor_da_resposta(mapa, "secao"),
        Some(DialogValue::Choice { index: 1, .. })
    );
    if circular {
        Ok(ElementoBim::PilarCircular {
            id,
            pavimento,
            base,
            diametro: largura,
            altura,
            material,
        })
    } else {
        let profundidade = ler_num_mapa(mapa, "profundidade")?;
        let rotacao_rad = ler_num_mapa(mapa, "rotacao_graus")?.to_radians();
        Ok(ElementoBim::PilarRetangular {
            id,
            pavimento,
            base,
            largura,
            profundidade,
            altura,
            rotacao_rad,
            material,
        })
    }
}

fn dialog_viga(id: &str) -> DialogDef {
    DialogDef::new("TRSul BIM: Viga 3D")
        .with_row(grupo_campos(
            "g4",
            None,
            vec![
                campo_texto("id", "ID", id),
                campo_texto("pavimento", "Pavimento", "Térreo"),
                campo_numero("fck_mpa", "fck", 30.0, Some("MPa")),
            ],
        ))
        .with_row(grupo_campos(
            "g5",
            None,
            vec![
                campo_numero("x1", "Início X", 0.0, Some("m")),
                campo_numero("y1", "Início Y", 0.0, Some("m")),
                campo_numero("z1", "Início Z", 3.0, Some("m")),
            ],
        ))
        .with_row(grupo_campos(
            "g6",
            None,
            vec![
                campo_numero("x2", "Fim X", 5.0, Some("m")),
                campo_numero("y2", "Fim Y", 0.0, Some("m")),
                campo_numero("z2", "Fim Z", 3.0, Some("m")),
            ],
        ))
        .with_row(grupo_campos(
            "g7",
            None,
            vec![
                campo_numero("largura", "Largura", 0.20, Some("m")),
                campo_numero("altura", "Altura", 0.50, Some("m")),
            ],
        ))
}

fn parse_viga(mapa: &HashMap<String, DialogValue>) -> Result<ElementoBim, String> {
    Ok(ElementoBim::VigaRetangular {
        id: ler_texto_mapa(mapa, "id")?,
        pavimento: ler_texto_mapa(mapa, "pavimento")?,
        inicio: [
            ler_num_mapa(mapa, "x1")?,
            ler_num_mapa(mapa, "y1")?,
            ler_num_mapa(mapa, "z1")?,
        ],
        fim: [
            ler_num_mapa(mapa, "x2")?,
            ler_num_mapa(mapa, "y2")?,
            ler_num_mapa(mapa, "z2")?,
        ],
        largura: ler_num_mapa(mapa, "largura")?,
        altura: ler_num_mapa(mapa, "altura")?,
        material: ler_material_mapa(mapa)?,
    })
}

fn dialog_laje(id: &str) -> DialogDef {
    DialogDef::new("TRSul BIM: Laje Maciça 3D")
        .with_row(grupo_campos(
            "g8",
            None,
            vec![
                campo_texto("id", "ID", id),
                campo_texto("pavimento", "Pavimento", "Térreo"),
                campo_numero("fck_mpa", "fck", 30.0, Some("MPa")),
            ],
        ))
        .with_row(grupo_campos(
            "g9",
            None,
            vec![
                campo_numero("x", "Origem X", 0.0, Some("m")),
                campo_numero("y", "Origem Y", 0.0, Some("m")),
                campo_numero("largura_x", "Largura X", 5.0, Some("m")),
                campo_numero("largura_y", "Largura Y", 4.0, Some("m")),
            ],
        ))
        .with_row(grupo_campos(
            "g10",
            None,
            vec![
                campo_numero("cota_topo", "Cota topo", 3.25, Some("m")),
                campo_numero("espessura", "Espessura", 0.15, Some("m")),
            ],
        ))
}

fn parse_laje(mapa: &HashMap<String, DialogValue>) -> Result<ElementoBim, String> {
    let x = ler_num_mapa(mapa, "x")?;
    let y = ler_num_mapa(mapa, "y")?;
    let lx = ler_num_mapa(mapa, "largura_x")?;
    let ly = ler_num_mapa(mapa, "largura_y")?;
    Ok(ElementoBim::LajeMacica {
        id: ler_texto_mapa(mapa, "id")?,
        pavimento: ler_texto_mapa(mapa, "pavimento")?,
        contorno_xy: vec![[x, y], [x + lx, y], [x + lx, y + ly], [x, y + ly]],
        cota_topo: ler_num_mapa(mapa, "cota_topo")?,
        espessura: ler_num_mapa(mapa, "espessura")?,
        material: ler_material_mapa(mapa)?,
    })
}

fn dialog_sapata(id: &str) -> DialogDef {
    DialogDef::new("TRSul BIM: Sapata Isolada 3D")
        .with_row(grupo_campos(
            "g11",
            None,
            vec![
                campo_texto("id", "ID", id),
                campo_texto("pavimento", "Pavimento", "Fundação"),
                campo_numero("fck_mpa", "fck", 25.0, Some("MPa")),
            ],
        ))
        .with_row(grupo_campos(
            "g12",
            None,
            vec![
                campo_numero("x", "Centro X", 0.0, Some("m")),
                campo_numero("y", "Centro Y", 0.0, Some("m")),
                campo_numero("z", "Cota base Z", -1.5, Some("m")),
            ],
        ))
        .with_row(grupo_campos(
            "g13",
            None,
            vec![
                campo_numero("largura_x", "Base X", 1.80, Some("m")),
                campo_numero("largura_y", "Base Y", 1.80, Some("m")),
                campo_numero("altura_base", "Altura base", 0.30, Some("m")),
                campo_numero("altura_pescoco", "Altura tronco", 0.40, Some("m")),
            ],
        ))
        .with_row(grupo_campos(
            "g14",
            None,
            vec![
                campo_numero("topo_x", "Topo X", 0.50, Some("m")),
                campo_numero("topo_y", "Topo Y", 0.50, Some("m")),
            ],
        ))
}

fn parse_sapata(mapa: &HashMap<String, DialogValue>) -> Result<ElementoBim, String> {
    Ok(ElementoBim::SapataIsolada {
        id: ler_texto_mapa(mapa, "id")?,
        pavimento: ler_texto_mapa(mapa, "pavimento")?,
        centro_base: [
            ler_num_mapa(mapa, "x")?,
            ler_num_mapa(mapa, "y")?,
            ler_num_mapa(mapa, "z")?,
        ],
        largura_x: ler_num_mapa(mapa, "largura_x")?,
        largura_y: ler_num_mapa(mapa, "largura_y")?,
        altura_base: ler_num_mapa(mapa, "altura_base")?,
        altura_pescoco: ler_num_mapa(mapa, "altura_pescoco")?,
        topo_x: ler_num_mapa(mapa, "topo_x")?,
        topo_y: ler_num_mapa(mapa, "topo_y")?,
        material: ler_material_mapa(mapa)?,
    })
}

fn dialog_muro(id: &str) -> DialogDef {
    DialogDef::new("TRSul BIM: Muro de Arrimo 3D")
        .with_row(grupo_campos(
            "g15",
            None,
            vec![
                campo_texto("id", "ID", id),
                campo_texto("pavimento", "Pavimento", "Contenção"),
                campo_numero("fck_mpa", "fck", 30.0, Some("MPa")),
            ],
        ))
        .with_row(grupo_campos(
            "g16",
            None,
            vec![
                campo_numero("x1", "Início X", 0.0, Some("m")),
                campo_numero("y1", "Início Y", 0.0, Some("m")),
                campo_numero("z1", "Início Z", 0.0, Some("m")),
            ],
        ))
        .with_row(grupo_campos(
            "g17",
            None,
            vec![
                campo_numero("x2", "Fim X", 10.0, Some("m")),
                campo_numero("y2", "Fim Y", 0.0, Some("m")),
                campo_numero("z2", "Fim Z", 0.0, Some("m")),
            ],
        ))
        .with_row(grupo_campos(
            "g18",
            None,
            vec![
                campo_numero("espessura_base", "Esp. base", 0.45, Some("m")),
                campo_numero("espessura_topo", "Esp. topo", 0.25, Some("m")),
                campo_numero("altura", "Altura parede", 3.50, Some("m")),
            ],
        ))
        .with_row(grupo_campos(
            "g19",
            None,
            vec![
                campo_numero("largura_sapata", "Largura sapata", 2.00, Some("m")),
                campo_numero("espessura_sapata", "Esp. sapata", 0.40, Some("m")),
            ],
        ))
}

fn parse_muro(mapa: &HashMap<String, DialogValue>) -> Result<ElementoBim, String> {
    Ok(ElementoBim::MuroArrimo {
        id: ler_texto_mapa(mapa, "id")?,
        pavimento: ler_texto_mapa(mapa, "pavimento")?,
        inicio: [
            ler_num_mapa(mapa, "x1")?,
            ler_num_mapa(mapa, "y1")?,
            ler_num_mapa(mapa, "z1")?,
        ],
        fim: [
            ler_num_mapa(mapa, "x2")?,
            ler_num_mapa(mapa, "y2")?,
            ler_num_mapa(mapa, "z2")?,
        ],
        espessura_base: ler_num_mapa(mapa, "espessura_base")?,
        espessura_topo: ler_num_mapa(mapa, "espessura_topo")?,
        altura: ler_num_mapa(mapa, "altura")?,
        largura_sapata: ler_num_mapa(mapa, "largura_sapata")?,
        espessura_sapata: ler_num_mapa(mapa, "espessura_sapata")?,
        material: ler_material_mapa(mapa)?,
    })
}

fn dialog_bueiro(id: &str) -> DialogDef {
    DialogDef::new("TRSul BIM: Bueiro Celular 3D")
        .with_row(grupo_campos(
            "g20",
            None,
            vec![
                campo_texto("id", "ID", id),
                campo_texto("pavimento", "Pavimento", "Drenagem"),
                campo_numero("fck_mpa", "fck", 30.0, Some("MPa")),
            ],
        ))
        .with_row(grupo_campos(
            "g21",
            None,
            vec![
                campo_numero("x1", "Início X", 0.0, Some("m")),
                campo_numero("y1", "Início Y", 0.0, Some("m")),
                campo_numero("z1", "Início Z", 0.0, Some("m")),
            ],
        ))
        .with_row(grupo_campos(
            "g22",
            None,
            vec![
                campo_numero("x2", "Fim X", 12.0, Some("m")),
                campo_numero("y2", "Fim Y", 0.0, Some("m")),
                campo_numero("z2", "Fim Z", 0.0, Some("m")),
            ],
        ))
        .with_row(grupo_campos(
            "g23",
            None,
            vec![
                campo_numero("celulas", "Células", 2.0, None),
                campo_numero("largura_interna", "Largura int.", 2.00, Some("m")),
                campo_numero("altura_interna", "Altura int.", 2.00, Some("m")),
            ],
        ))
        .with_row(grupo_campos(
            "g24",
            None,
            vec![
                campo_numero("espessura_parede", "Esp. parede", 0.25, Some("m")),
                campo_numero("espessura_laje", "Esp. laje", 0.25, Some("m")),
            ],
        ))
}

fn parse_bueiro(mapa: &HashMap<String, DialogValue>) -> Result<ElementoBim, String> {
    let celulas_f = ler_num_mapa(mapa, "celulas")?;
    if !celulas_f.is_finite() || celulas_f < 1.0 {
        return Err("número de células deve ser >= 1".to_owned());
    }
    Ok(ElementoBim::BueiroCelular {
        id: ler_texto_mapa(mapa, "id")?,
        pavimento: ler_texto_mapa(mapa, "pavimento")?,
        inicio: [
            ler_num_mapa(mapa, "x1")?,
            ler_num_mapa(mapa, "y1")?,
            ler_num_mapa(mapa, "z1")?,
        ],
        fim: [
            ler_num_mapa(mapa, "x2")?,
            ler_num_mapa(mapa, "y2")?,
            ler_num_mapa(mapa, "z2")?,
        ],
        celulas: celulas_f.round() as u32,
        largura_interna: ler_num_mapa(mapa, "largura_interna")?,
        altura_interna: ler_num_mapa(mapa, "altura_interna")?,
        espessura_parede: ler_num_mapa(mapa, "espessura_parede")?,
        espessura_laje: ler_num_mapa(mapa, "espessura_laje")?,
        material: ler_material_mapa(mapa)?,
    })
}

#[derive(Debug)]
struct JanelaExportarIfc {
    padrao: String,
    epsg_padrao: String,
}

impl InteractiveCommand for JanelaExportarIfc {
    fn prompt(&self) -> String {
        COMANDO_EXPORTAR_IFC.to_owned()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(
            DialogDef::new("TRSul BIM: exportar IFC")
                .with_row(DialogRow::single(DialogControl::InfoText {
                    text: "Exporta os elementos BIM e as barras de armadura do desenho para \
                           arquivo STEP Physical File (.ifc), com Pset_TRSulQuantitativos e \
                           Pset_TRSulArmadura. Sem peça BIM, exporta só as armaduras."
                        .to_owned(),
                    align_h: None,
                }))
                .with_row(DialogRow::single(DialogControl::RadioGroup {
                    id: "versao".to_owned(),
                    label: "Esquema IFC".to_owned(),
                    options: vec!["IFC4".to_owned(), "IFC2X3".to_owned()],
                    default_index: 0,
                    horizontal: true,
                }))
                .with_row(DialogRow::single(DialogControl::RadioGroup {
                    id: "barras".to_owned(),
                    label: "Barras de armadura".to_owned(),
                    options: vec!["Todas".to_owned(), "Só as lançadas no TRSul".to_owned()],
                    default_index: 0,
                    horizontal: true,
                }))
                .with_row(DialogRow::single(DialogControl::Text {
                    id: "epsg".to_owned(),
                    label: "Sistema de coordenadas (código EPSG, ex.: 31982; vazio = sem nome)"
                        .to_owned(),
                    default: self.epsg_padrao.clone(),
                }))
                .with_row(DialogRow::single(DialogControl::FilePicker {
                    id: "arquivo".to_owned(),
                    label: "Arquivo IFC".to_owned(),
                    default_path: self.padrao.clone(),
                    filter_name: "IFC".to_owned(),
                    extensions: vec!["ifc".to_owned()],
                    save: true,
                })),
        )
    }

    fn on_dialog_response(&mut self, resposta: DialogResponse) -> CommandStep {
        match resposta {
            DialogResponse::Submitted(mapa) => {
                let res = parse_exportar_ifc(&mapa);
                guardar_ifc(res);
                guardar_so_trsul(parse_so_trsul(&mapa));
                CommandStep::Dispatch(COMANDO_EXPORTAR_IFC_EXECUTAR.to_owned())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

fn parse_exportar_ifc(
    mapa: &HashMap<String, DialogValue>,
) -> Result<(PathBuf, VersaoIfc, String), String> {
    let bruto = match mapa.get("arquivo") {
        Some(DialogValue::FilePath(s) | DialogValue::Text(s)) if !s.trim().is_empty() => s.trim(),
        _ => return Err("escolha o arquivo de saída `.ifc`".to_owned()),
    };
    let mut caminho = PathBuf::from(bruto);
    if !caminho
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("ifc"))
    {
        let mut nome: OsString = caminho.into_os_string();
        nome.push(".ifc");
        caminho = PathBuf::from(nome);
    }
    let versao = match mapa.get("versao") {
        Some(DialogValue::Choice { index: 1, .. }) => VersaoIfc::Ifc2x3,
        _ => VersaoIfc::Ifc4,
    };
    let epsg = match mapa.get("epsg") {
        Some(DialogValue::Text(texto)) => texto.clone(),
        _ => String::new(),
    };
    Ok((caminho, versao, epsg))
}

/// Barras pedidas na janela: `true` só com a segunda opção («Só as lançadas no TRSul»); o padrão é «Todas».
fn parse_so_trsul(mapa: &HashMap<String, DialogValue>) -> bool {
    matches!(
        mapa.get("barras"),
        Some(DialogValue::Choice { index: 1, .. })
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use crate::comandos;
    use crate::teste_host::FakeHost;
    use ocs_plugin_api::host::document::entities::Insert;
    use ocs_plugin_api::host::document::tables::BlockRecord;

    /// Trava dos testes que usam o pedido de IFC (`PENDENTE_IFC`), que é um estado global: sem ela,
    /// dois testes em paralelo se tiram o pedido um do outro.
    static TRAVA_IFC: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn trava_ifc() -> std::sync::MutexGuard<'static, ()> {
        TRAVA_IFC.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn parse_so_trsul_so_vale_a_segunda_opcao_da_janela() {
        let escolha = |index: usize| DialogValue::Choice {
            index,
            text: String::new(),
        };
        let mut mapa: HashMap<String, DialogValue> = HashMap::new();
        mapa.insert("barras".to_owned(), escolha(1));
        assert!(parse_so_trsul(&mapa));
        mapa.insert("barras".to_owned(), escolha(0));
        assert!(!parse_so_trsul(&mapa));
        mapa.clear();
        assert!(!parse_so_trsul(&mapa));
    }

    /// U de lançamento pelo caminho do `TRS_BARRA` (Ø conforme `bitola`: 3 = Ø10, 4 = Ø12,5), sem peça.
    fn lancar_u_barra(host: &mut FakeHost, a: &str, bitola: usize) {
        use ocs_plugin_api::dialog::DialogValue;
        let esc = |index: usize| DialogValue::Choice {
            index,
            text: String::new(),
        };
        let txt = |t: &str| DialogValue::Text(t.to_owned());
        let mut m = std::collections::HashMap::new();
        m.insert("modo".to_owned(), esc(1));
        m.insert("plano".to_owned(), esc(0));
        m.insert("cota_ref".to_owned(), txt("0"));
        m.insert("formato".to_owned(), esc(2));
        m.insert("aco".to_owned(), esc(0));
        m.insert("bitola".to_owned(), esc(bitola));
        m.insert("a".to_owned(), txt(a));
        m.insert("b".to_owned(), txt("394"));
        m.insert("c".to_owned(), txt("56"));
        m.insert("gancho_inicio".to_owned(), esc(0));
        m.insert("gancho_fim".to_owned(), esc(0));
        m.insert("cobrimento".to_owned(), txt("5"));
        m.insert("peca".to_owned(), txt("3"));
        m.insert("espacamento".to_owned(), txt("15"));
        m.insert("quantidade".to_owned(), txt(""));
        let e = crate::barra::escolhas_de(&m);
        crate::barra::desenhar(
            host,
            &e,
            [0.0, 0.0, 0.0],
            crate::conjunto_janela::campos_do_mapa(&m),
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
    }

    /// Configuração do IFC por XRecord: caminho, IFC4 e, se houver, a linha de barras.
    fn config_ifc(host: &mut FakeHost, caminho: &std::path::Path, barras: Option<&str>) {
        let mut v = vec![
            XRecordEntry {
                code: 1,
                value: XRecordValue::String(caminho.display().to_string()),
            },
            XRecordEntry {
                code: 1,
                value: XRecordValue::String("IFC4".to_owned()),
            },
        ];
        if let Some(b) = barras {
            v.push(XRecordEntry {
                code: 1,
                value: XRecordValue::String(b.to_owned()),
            });
        }
        host.xrecords.insert(XRECORD_BIM_EXPORTAR.to_owned(), v);
    }

    fn caminho_ifc_bim(nome: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("h5b-bim-{}-{nome}.ifc", std::process::id()));
        let _ = std::fs::remove_file(&p);
        p
    }

    /// Lista do Revit (XRecord `ARMADURAS`) com uma posição N9 sem divisão, de 4 barras, Ø12,5.
    fn lista_revit_n9(host: &mut FakeHost) {
        let lista = aco_lista::ListaDeFerros {
            posicoes: vec![aco_lista::PosicaoLista {
                pos: 9,
                aco: aco_lista::Aco::CA50,
                bitola: aco_lista::Bitola::D12_5,
                quantidade: 4,
                c_unt_cm: 300,
                formato: "00".to_owned(),
                parametros_cm: vec![('A', 300)],
                avulsa: false,
                ajustada: false,
                quant_modelo: None,
                c_unt_modelo_cm: None,
                bitola_modelo: None,
                eixos: Vec::new(),
                conjuntos: Vec::new(),
            }],
            avisos: Vec::new(),
        };
        host.xrecords.insert(
            crate::armaduras::NOME_XRECORD.to_owned(),
            crate::armaduras::lista_para_entradas(&lista),
        );
    }

    #[test]
    fn so_trsul_com_lista_do_revit_ilegivel_exporta_so_os_lancados() {
        // m2a: «Só as lançadas no TRSul» não lê a lista do Revit: uma lista ilegível não bloqueia.
        let caminho = caminho_ifc_bim("so-trsul-ilegivel");
        let mut host = FakeHost::default();
        lancar_u_barra(&mut host, "56", 4);
        host.xrecords.insert(
            crate::armaduras::NOME_XRECORD.to_owned(),
            vec![XRecordEntry::int16(70, 9)],
        );
        config_ifc(&mut host, &caminho, Some("BARRAS:TRSUL"));
        assert!(comandos::despachar(&mut host, COMANDO_EXPORTAR_IFC));
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let texto = std::fs::read_to_string(&caminho).expect("IFC");
        assert_eq!(texto.matches("=IFCREINFORCINGBAR(").count(), 1);
        let _ = std::fs::remove_file(&caminho);
    }

    #[test]
    fn so_trsul_sem_lancados_com_so_lista_do_revit_da_a_mensagem_da_escolha() {
        // m2b: só lista do Revit e «Só»: nada sai, e a mensagem manda escolher «Todas».
        let caminho = caminho_ifc_bim("so-trsul-revit");
        let mut host = FakeHost::default();
        lista_revit_n9(&mut host);
        config_ifc(&mut host, &caminho, Some("BARRAS:TRSUL"));
        assert!(comandos::despachar(&mut host, COMANDO_EXPORTAR_IFC));
        assert!(
            host.erros.iter().any(|e| e
                == "TRS_EXPORTARIFC: nenhum conjunto lançado no TRSul neste desenho; escolha «Todas» para exportar a lista importada"),
            "{:?}",
            host.erros
        );
        assert!(!caminho.exists());
    }

    #[test]
    fn escolha_de_barras_desconhecida_vale_todas_e_avisa_uma_vez() {
        // m2c: «BARRAS: TRSUL» (com espaço) não é a escolha: exporta «Todas» e avisa na linha de comando.
        let caminho = caminho_ifc_bim("barras-desconhecidas");
        let mut host = FakeHost::default();
        lancar_u_barra(&mut host, "56", 4);
        lista_revit_n9(&mut host);
        config_ifc(&mut host, &caminho, Some("BARRAS: TRSUL"));
        assert!(comandos::despachar(&mut host, COMANDO_EXPORTAR_IFC));
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let avisos = host
            .infos
            .iter()
            .filter(|i| {
                i.contains("escolha de barras «BARRAS: TRSUL» desconhecida; usadas «Todas»")
            })
            .count();
        assert_eq!(avisos, 1, "{:?}", host.infos);
        let texto = std::fs::read_to_string(&caminho).expect("IFC");
        assert_eq!(texto.matches("=IFCREINFORCINGBAR(").count(), 2);
        let _ = std::fs::remove_file(&caminho);
    }

    #[test]
    fn solido_bim_sem_projeto_no_xrecord_da_erro_mesmo_com_armadura() {
        // m3 (sonda s13): sólido BIM sem o XRecord do projeto não vira «0 elemento(s)» com o padrão.
        let caminho = caminho_ifc_bim("bim-sem-projeto");
        let mut host = FakeHost::default();
        criar_elemento(&mut host, pilar_de_teste("P1")).expect("pilar");
        host.xrecords.retain(|k, _| !k.contains("BIM_PROJETO"));
        lancar_u_barra(&mut host, "56", 4);
        let r = exportar_ifc_para_arquivo(&mut host, &caminho, VersaoIfc::Ifc4, "", false);
        assert!(r.is_err(), "{r:?}");
        assert!(!caminho.exists());
    }

    #[test]
    fn so_armadura_sem_solido_bim_segue_com_o_projeto_padrao() {
        // m3 (lado bom): sem sólido BIM no desenho, só armadura, o projeto padrão vale.
        let caminho = caminho_ifc_bim("so-armadura");
        let mut host = FakeHost::default();
        lancar_u_barra(&mut host, "56", 4);
        exportar_ifc_para_arquivo(&mut host, &caminho, VersaoIfc::Ifc4, "", false)
            .expect("exporta");
        let info = host.infos.last().cloned().unwrap_or_default();
        assert!(
            info.contains("(0 elemento(s), 1 conjunto(s) de armadura"),
            "{info}"
        );
        let _ = std::fs::remove_file(&caminho);
    }

    #[test]
    fn so_pecas_bim_mensagem_diz_zero_grupos_como_no_main() {
        // Mensagem final de desenho só com peças BIM: «0 grupo(s) de armadura», como o main.
        let caminho = caminho_ifc_bim("so-pecas-main");
        let mut host = FakeHost::default();
        criar_elemento(&mut host, pilar_de_teste("P1")).expect("pilar");
        exportar_ifc_para_arquivo(&mut host, &caminho, VersaoIfc::Ifc4, "", false)
            .expect("exporta");
        let info = host.infos.last().cloned().unwrap_or_default();
        assert!(
            info.contains("(1 elemento(s), 0 grupo(s) de armadura; "),
            "{info}"
        );
        let _ = std::fs::remove_file(&caminho);
    }

    #[test]
    fn posicao_com_cota_ilegivel_sai_sem_cotas_e_a_mensagem_conta() {
        // m4: a lista do Revit com cota de letra repetida não impede a exportação; sai sem cotas e a mensagem conta.
        let caminho = caminho_ifc_bim("cota-ilegivel");
        let mut host = FakeHost::default();
        let lista = aco_lista::ListaDeFerros {
            posicoes: vec![aco_lista::PosicaoLista {
                pos: 1,
                aco: aco_lista::Aco::CA50,
                bitola: aco_lista::Bitola::D10,
                quantidade: 5,
                c_unt_cm: 120,
                formato: "00".to_owned(),
                parametros_cm: vec![('A', 10), ('A', 10)],
                avulsa: false,
                ajustada: false,
                quant_modelo: None,
                c_unt_modelo_cm: None,
                bitola_modelo: None,
                eixos: Vec::new(),
                conjuntos: Vec::new(),
            }],
            avisos: Vec::new(),
        };
        host.xrecords.insert(
            crate::armaduras::NOME_XRECORD.to_owned(),
            crate::armaduras::lista_para_entradas(&lista),
        );
        exportar_ifc_para_arquivo(&mut host, &caminho, VersaoIfc::Ifc4, "", false)
            .expect("exporta");
        assert!(
            host.infos
                .iter()
                .any(|i| i.contains("aviso: 1 posição(ões) sem cotas no IFC (cotas ilegíveis)")),
            "{:?}",
            host.infos
        );
        let texto = std::fs::read_to_string(&caminho).expect("IFC");
        assert!(!texto.contains("ISOCD3766ShapeParameter_A"));
        let _ = std::fs::remove_file(&caminho);
    }

    #[test]
    fn ler_so_trsul_xrecord_so_vale_com_a_linha_barras_trsul() {
        let mut host = FakeHost::default();
        assert!(!ler_so_trsul_xrecord(&host));
        host.xrecords
            .insert(XRECORD_BIM_EXPORTAR.to_owned(), Vec::new());
        assert!(!ler_so_trsul_xrecord(&host));
        host.xrecords.insert(
            XRECORD_BIM_EXPORTAR.to_owned(),
            vec![XRecordEntry {
                code: 1,
                value: XRecordValue::String("BARRAS:TRSUL".to_owned()),
            }],
        );
        assert!(ler_so_trsul_xrecord(&host));
    }

    #[test]
    fn so_trsul_do_dialogo_vale_uma_vez_para_o_pedido() {
        let _trava = trava_ifc();
        guardar_so_trsul(true);
        assert!(tirar_so_trsul());
        assert!(!tirar_so_trsul());
        guardar_so_trsul(false);
        assert!(!tirar_so_trsul());
    }

    struct PastaTemp(PathBuf);

    impl PastaTemp {
        fn nova(nome: &str) -> Self {
            let p = std::env::temp_dir().join(format!("trsul-bim-{nome}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }

    impl Drop for PastaTemp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn mapa_submissao(pares: &[(&str, DialogValue)]) -> HashMap<String, DialogValue> {
        pares
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect()
    }

    #[test]
    fn b1_despacho_abre_janelas_dos_comandos_bim() {
        let mut host = FakeHost::default();
        for cmd in [
            COMANDO_BIM,
            COMANDO_PILAR,
            COMANDO_VIGA,
            COMANDO_LAJE,
            COMANDO_SAPATA,
            COMANDO_MURO,
            COMANDO_BUEIRO,
        ] {
            assert!(comandos::despachar(&mut host, cmd), "comando {cmd} falhou");
        }
        assert_eq!(host.janelas, 7);
    }

    #[test]
    fn b2_criacao_dos_elementos_solid3d_e_polyfacemesh_com_xdata_trsbim() {
        let mut host = FakeHost {
            cria_camadas: true,
            ..FakeHost::default()
        };

        // 1. Pilar retangular ortogonal -> SolidOperation::Create Box
        let h_p1 = criar_elemento(
            &mut host,
            ElementoBim::PilarRetangular {
                id: "P1".into(),
                pavimento: "Térreo".into(),
                base: [0.0, 0.0, 0.0],
                largura: 0.30,
                profundidade: 0.40,
                altura: 3.00,
                rotacao_rad: 0.0,
                material: MaterialConcreto::padrao(),
            },
        )
        .unwrap();

        // 2. Pilar circular -> SolidOperation::Create Cylinder
        let h_p2 = criar_elemento(
            &mut host,
            ElementoBim::PilarCircular {
                id: "P2".into(),
                pavimento: "Térreo".into(),
                base: [4.0, 0.0, 0.0],
                diametro: 0.50,
                altura: 3.00,
                material: MaterialConcreto::padrao(),
            },
        )
        .unwrap();

        // 3. Pilar rotacionado -> PolyfaceMesh
        let h_p3 = criar_elemento(
            &mut host,
            ElementoBim::PilarRetangular {
                id: "P3".into(),
                pavimento: "Térreo".into(),
                base: [8.0, 0.0, 0.0],
                largura: 0.30,
                profundidade: 0.40,
                altura: 3.00,
                rotacao_rad: 0.5,
                material: MaterialConcreto::padrao(),
            },
        )
        .unwrap();

        // 4. Viga retangular horizontal ortogonal -> SolidOperation::Create Box
        let h_v1 = criar_elemento(
            &mut host,
            ElementoBim::VigaRetangular {
                id: "V1".into(),
                pavimento: "Térreo".into(),
                inicio: [0.0, 0.0, 3.0],
                fim: [4.0, 0.0, 3.0],
                largura: 0.20,
                altura: 0.50,
                material: MaterialConcreto::padrao(),
            },
        )
        .unwrap();

        // 5. Laje maciça -> PolyfaceMesh
        let h_l1 = criar_elemento(
            &mut host,
            ElementoBim::LajeMacica {
                id: "L1".into(),
                pavimento: "Térreo".into(),
                contorno_xy: vec![[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]],
                cota_topo: 3.25,
                espessura: 0.15,
                material: MaterialConcreto::padrao(),
            },
        )
        .unwrap();

        // 6. Sapata isolada -> PolyfaceMesh
        let h_s1 = criar_elemento(
            &mut host,
            ElementoBim::SapataIsolada {
                id: "S1".into(),
                pavimento: "Fundação".into(),
                centro_base: [0.0, 0.0, -1.5],
                largura_x: 1.8,
                largura_y: 1.8,
                altura_base: 0.3,
                altura_pescoco: 0.4,
                topo_x: 0.5,
                topo_y: 0.5,
                material: MaterialConcreto::padrao(),
            },
        )
        .unwrap();

        // 7. Muro de arrimo -> PolyfaceMesh
        let h_m1 = criar_elemento(
            &mut host,
            ElementoBim::MuroArrimo {
                id: "M1".into(),
                pavimento: "Contenção".into(),
                inicio: [0.0, 6.0, 0.0],
                fim: [8.0, 6.0, 0.0],
                espessura_base: 0.45,
                espessura_topo: 0.25,
                altura: 3.5,
                largura_sapata: 2.0,
                espessura_sapata: 0.4,
                material: MaterialConcreto::padrao(),
            },
        )
        .unwrap();

        // 8. Bueiro celular -> PolyfaceMesh
        let h_b1 = criar_elemento(
            &mut host,
            ElementoBim::BueiroCelular {
                id: "B1".into(),
                pavimento: "Drenagem".into(),
                inicio: [0.0, 12.0, 0.0],
                fim: [10.0, 12.0, 0.0],
                celulas: 2,
                largura_interna: 2.0,
                altura_interna: 2.0,
                espessura_parede: 0.25,
                espessura_laje: 0.25,
                material: MaterialConcreto::padrao(),
            },
        )
        .unwrap();

        assert_eq!(host.operacoes_solidos.len(), 3);
        assert_eq!(host.doc.entities().count(), 8);

        let qtd_polyface = host
            .doc
            .entities()
            .filter(|e| matches!(e, EntityType::PolyfaceMesh(_)))
            .count();
        assert_eq!(qtd_polyface, 5);

        for (handle, id_esperado) in [
            (h_p1, "P1"),
            (h_p2, "P2"),
            (h_p3, "P3"),
            (h_v1, "V1"),
            (h_l1, "L1"),
            (h_s1, "S1"),
            (h_m1, "M1"),
            (h_b1, "B1"),
        ] {
            let xdata = host
                .read_record(handle, APP_XDATA_BIM)
                .expect("carimbo TRSBIM deve estar presente");
            assert_eq!(xdata.values.len(), 7);
            assert_eq!(xdata.values[0], XDataValue::String(id_esperado.into()));
            assert!(matches!(xdata.values[3], XDataValue::Real(f) if f > 0.0));
            assert!(matches!(xdata.values[4], XDataValue::Real(v) if v > 0.0));
            assert!(matches!(xdata.values[5], XDataValue::Real(a) if a > 0.0));
            assert!(matches!(xdata.values[6], XDataValue::Real(p) if p > 0.0));
        }

        let proj = ler_projeto_xrecord(&host).unwrap().unwrap();
        assert_eq!(proj.elementos.len(), 8);
    }

    #[test]
    fn b3_idempotencia_por_id_substitui_sem_duplicar() {
        let mut host = FakeHost::default();
        let h1 = criar_elemento(
            &mut host,
            ElementoBim::PilarRetangular {
                id: "P1".into(),
                pavimento: "Térreo".into(),
                base: [0.0, 0.0, 0.0],
                largura: 0.30,
                profundidade: 0.40,
                altura: 3.00,
                rotacao_rad: 0.0,
                material: MaterialConcreto::padrao(),
            },
        )
        .unwrap();
        assert_eq!(host.doc.entities().count(), 1);

        let h2 = criar_elemento(
            &mut host,
            ElementoBim::PilarRetangular {
                id: "P1".into(),
                pavimento: "Térreo".into(),
                base: [0.0, 0.0, 0.0],
                largura: 0.50,
                profundidade: 0.50,
                altura: 4.00,
                rotacao_rad: 0.0,
                material: MaterialConcreto::padrao(),
            },
        )
        .unwrap();

        assert_ne!(h1, h2);
        assert_eq!(host.doc.entities().count(), 1);
        let proj = ler_projeto_xrecord(&host).unwrap().unwrap();
        assert_eq!(proj.elementos.len(), 1);
        let reg = host.read_record(h2, APP_XDATA_BIM).unwrap();
        // Volume atualizado: 0.5 * 0.5 * 4.0 = 1.0 m³
        assert!(matches!(reg.values[4], XDataValue::Real(v) if (v - 1.0).abs() < 1e-9));
    }

    #[test]
    fn b4_quantitativos_somas_exatas_painel_e_csv() {
        let pasta = PastaTemp::nova("b4");
        let mut host = FakeHost {
            caminho: Some(pasta.0.join("obra.dwg")),
            ..FakeHost::default()
        };

        let p1 = ElementoBim::PilarRetangular {
            id: "P1".into(),
            pavimento: "Térreo".into(),
            base: [0.0, 0.0, 0.0],
            largura: 0.40,
            profundidade: 0.50,
            altura: 3.00,
            rotacao_rad: 0.0,
            material: MaterialConcreto::padrao(),
        };
        let v1 = ElementoBim::VigaRetangular {
            id: "V1".into(),
            pavimento: "Térreo".into(),
            inicio: [0.0, 0.0, 3.0],
            fim: [5.0, 0.0, 3.0],
            largura: 0.20,
            altura: 0.50,
            material: MaterialConcreto::padrao(),
        };
        let l1 = ElementoBim::LajeMacica {
            id: "L1".into(),
            pavimento: "Superior".into(),
            contorno_xy: vec![[0.0, 0.0], [5.0, 0.0], [5.0, 4.0], [0.0, 4.0]],
            cota_topo: 3.20,
            espessura: 0.15,
            material: MaterialConcreto::padrao(),
        };

        let q_p1 = p1.quantitativo().unwrap();
        let q_v1 = v1.quantitativo().unwrap();
        let q_l1 = l1.quantitativo().unwrap();
        let vol_esperado = q_p1.volume_m3 + q_v1.volume_m3 + q_l1.volume_m3;
        let forma_esperada = q_p1.area_forma_m2 + q_v1.area_forma_m2 + q_l1.area_forma_m2;
        let peso_esperado = q_p1.peso_kn + q_v1.peso_kn + q_l1.peso_kn;

        criar_elemento(&mut host, p1).unwrap();
        criar_elemento(&mut host, v1).unwrap();
        criar_elemento(&mut host, l1).unwrap();

        assert!(comandos::despachar(&mut host, COMANDO_QUANTITATIVOS));

        assert_eq!(host.paineis.len(), 1);
        assert_eq!(host.paineis[0].id, PAINEL_BIM);
        assert_eq!(host.mostrados, vec![(PAINEL_BIM.to_owned(), Some(true))]);

        let csv_path = pasta.0.join("obra-bim-quantitativos.csv");
        assert!(csv_path.is_file());
        let csv = std::fs::read_to_string(&csv_path).unwrap();
        assert!(csv.contains("ELEMENTO;P1;Pilar Retangular;Térreo"));
        assert!(csv.contains("ELEMENTO;V1;Viga Retangular;Térreo"));
        assert!(csv.contains("ELEMENTO;L1;Laje Maciça;Superior"));
        assert!(csv.contains("PAVIMENTO;-;-;Térreo;2;"));
        assert!(csv.contains("PAVIMENTO;-;-;Superior;1;"));
        assert!(csv.contains(&format!(
            "TOTAL;-;-;-;3;{vol_esperado:.4};{forma_esperada:.4};{peso_esperado:.3};"
        )));
    }

    #[test]
    fn q1_gerar_xlsx_quantitativos_duas_abas_com_total_somado() {
        let elementos = vec![
            ElementoBim::PilarRetangular {
                id: "P1".into(),
                pavimento: "Térreo".into(),
                base: [0.0, 0.0, 0.0],
                largura: 0.40,
                profundidade: 0.50,
                altura: 3.00,
                rotacao_rad: 0.0,
                material: MaterialConcreto::padrao(),
            },
            ElementoBim::VigaRetangular {
                id: "V1".into(),
                pavimento: "Térreo".into(),
                inicio: [0.0, 0.0, 3.0],
                fim: [5.0, 0.0, 3.0],
                largura: 0.20,
                altura: 0.50,
                material: MaterialConcreto::padrao(),
            },
            ElementoBim::LajeMacica {
                id: "L1".into(),
                pavimento: "Superior".into(),
                contorno_xy: vec![[0.0, 0.0], [5.0, 0.0], [5.0, 4.0], [0.0, 4.0]],
                cota_topo: 3.20,
                espessura: 0.15,
                material: MaterialConcreto::padrao(),
            },
        ];
        let resumo = resumir_projeto(&elementos).unwrap();
        let abas = abas_quantitativos(&resumo);
        let nomes: Vec<&str> = abas.iter().map(|a| a.nome.as_str()).collect();
        assert_eq!(nomes, ["Elementos", "Pavimentos"]);
        let linhas = &abas[0].linhas;
        assert_eq!(linhas.len(), 5, "cabeçalho, 3 elementos e TOTAL");
        assert!(matches!(&linhas[1][0], Celula::Texto(t) if t == "P1"));
        assert!(matches!(&linhas[4][0], Celula::Titulo(t) if t == "TOTAL"));
        let soma: f64 = resumo.elementos.iter().map(|q| q.volume_m3).sum();
        assert!(
            matches!(&linhas[4][3], Celula::Numero(v, Formato::Casas3) if (v - soma).abs() < 1e-9),
            "{:?}",
            linhas[4][3]
        );
        assert_eq!(
            abas[1].linhas.len(),
            4,
            "cabeçalho, 2 pavimentos (Térreo, Superior) e TOTAL"
        );
        assert_eq!(
            abas[0].larguras,
            vec![10.0, 18.0, 14.0, 12.0, 12.0, 12.0, 12.0]
        );
        assert_eq!(abas[1].larguras, vec![14.0, 12.0, 12.0, 12.0, 12.0, 12.0]);
        assert!(matches!(&linhas[1][3], Celula::Numero(_, Formato::Casas3)));
        assert!(matches!(&linhas[1][5], Celula::Numero(_, Formato::Casas2)));
        assert!(matches!(
            &abas[1].linhas[3][1],
            Celula::Numero(v, Formato::Geral) if (v - 3.0).abs() < 1e-9
        ));
        assert!(matches!(&abas[1].linhas[3][0], Celula::Titulo(t) if t == "TOTAL"));
        assert!(matches!(
            &abas[1].linhas[1][4],
            Celula::Numero(_, Formato::Casas2)
        ));
        // Cada célula numérica (linhas de elementos e de pavimentos, e os dois TOTAL) é o campo
        // do resumo, sem arredondar (tolerância 1e-12), no formato da coluna.
        let num = |c: &Celula, esperado: f64, formato: Formato| matches!(c, Celula::Numero(v, f) if (v - esperado).abs() < 1e-12 && *f == formato);
        for (i, q) in resumo.elementos.iter().enumerate() {
            let l = &abas[0].linhas[i + 1];
            assert!(
                num(&l[3], q.volume_m3, Formato::Casas3),
                "volume {i}: {:?}",
                l[3]
            );
            assert!(
                num(&l[4], q.area_forma_m2, Formato::Casas3),
                "fôrma {i}: {:?}",
                l[4]
            );
            assert!(num(&l[5], q.peso_kn, Formato::Casas2), "kN {i}: {:?}", l[5]);
            assert!(num(&l[6], q.peso_ton, Formato::Casas3), "t {i}: {:?}", l[6]);
        }
        let total = &abas[0].linhas[linhas.len() - 1];
        assert!(
            num(&total[3], resumo.volume_total_m3, Formato::Casas3),
            "{:?}",
            total[3]
        );
        assert!(
            num(&total[4], resumo.area_forma_total_m2, Formato::Casas3),
            "{:?}",
            total[4]
        );
        assert!(
            num(&total[5], resumo.peso_total_kn, Formato::Casas2),
            "{:?}",
            total[5]
        );
        assert!(
            num(&total[6], resumo.peso_total_ton, Formato::Casas3),
            "{:?}",
            total[6]
        );
        for (i, (_, tot)) in resumo.por_pavimento.iter().enumerate() {
            let l = &abas[1].linhas[i + 1];
            assert!(
                matches!(&l[1], Celula::Numero(v, Formato::Geral) if (v - tot.quantidade as f64).abs() < 1e-12),
                "quantidade {i}: {:?}",
                l[1]
            );
            assert!(
                num(&l[2], tot.volume_m3, Formato::Casas3),
                "volume pav {i}: {:?}",
                l[2]
            );
            assert!(
                num(&l[3], tot.area_forma_m2, Formato::Casas3),
                "fôrma pav {i}: {:?}",
                l[3]
            );
            assert!(
                num(&l[4], tot.peso_kn, Formato::Casas2),
                "kN pav {i}: {:?}",
                l[4]
            );
            assert!(
                num(&l[5], tot.peso_ton, Formato::Casas3),
                "t pav {i}: {:?}",
                l[5]
            );
        }
        let total_pav = &abas[1].linhas[abas[1].linhas.len() - 1];
        assert!(
            matches!(&total_pav[1], Celula::Numero(v, Formato::Geral) if (v - resumo.total_elementos as f64).abs() < 1e-12),
            "{:?}",
            total_pav[1]
        );
        assert!(num(&total_pav[2], resumo.volume_total_m3, Formato::Casas3));
        assert!(num(
            &total_pav[3],
            resumo.area_forma_total_m2,
            Formato::Casas3
        ));
        assert!(num(&total_pav[4], resumo.peso_total_kn, Formato::Casas2));
        assert!(num(&total_pav[5], resumo.peso_total_ton, Formato::Casas3));
        let bytes = gerar_xlsx_quantitativos(&resumo).unwrap();
        assert!(bytes.starts_with(b"PK"));
        // Os nomes das partes ficam sem compressão no zip: as duas abas aparecem nele.
        assert!(bytes.windows(24).any(|w| w == b"xl/worksheets/sheet2.xml"));
    }

    #[test]
    fn q2_quantitativos_com_valor_nao_finito_nao_grava_o_xlsx() {
        let elementos = vec![ElementoBim::PilarRetangular {
            id: "P1".into(),
            pavimento: "Térreo".into(),
            base: [0.0, 0.0, 0.0],
            largura: 0.40,
            profundidade: 0.50,
            altura: 3.00,
            rotacao_rad: 0.0,
            material: MaterialConcreto::padrao(),
        }];
        let mut resumo = resumir_projeto(&elementos).unwrap();
        resumo.volume_total_m3 = f64::NAN;
        assert!(gerar_xlsx_quantitativos(&resumo).is_err());
        let host = FakeHost::default();
        let (situacao, aviso) = gravar_xlsx_quantitativos(&host, &resumo);
        assert_eq!(situacao, "XLSX não gravado");
        assert!(aviso.unwrap().contains("não foi possível montar o XLSX"));
    }

    #[test]
    fn q3_erro_do_xlsx_diz_o_motivo_da_celula() {
        let elementos = vec![ElementoBim::LajeMacica {
            id: "L1".into(),
            pavimento: "Superior".into(),
            contorno_xy: vec![[0.0, 0.0], [5.0, 0.0], [5.0, 4.0], [0.0, 4.0]],
            cota_topo: 3.20,
            espessura: 0.15,
            material: MaterialConcreto::padrao(),
        }];
        let mut resumo = resumir_projeto(&elementos).unwrap();
        resumo.peso_total_kn = f64::INFINITY;
        let erro = gerar_xlsx_quantitativos(&resumo).unwrap_err();
        assert!(
            erro.contains("não é finito") && erro.contains("Elementos"),
            "{erro}"
        );
    }

    #[test]
    fn q4_xlsx_que_nao_grava_deixa_o_csv_e_avisa_no_painel() {
        let pasta = PastaTemp::nova("q4");
        let mut host = FakeHost {
            caminho: Some(pasta.0.join("obra.dwg")),
            ..FakeHost::default()
        };
        criar_elemento(&mut host, pilar_de_teste("P1")).unwrap();
        // Um diretório com o nome do .xlsx faz a gravação falhar; o CSV tem de sair mesmo assim.
        std::fs::create_dir(pasta.0.join("obra-bim-quantitativos.xlsx")).unwrap();
        assert!(comandos::despachar(&mut host, COMANDO_QUANTITATIVOS));
        assert!(pasta.0.join("obra-bim-quantitativos.csv").is_file());
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let situacao = host
            .paineis
            .iter()
            .flat_map(|p| p.controls.iter())
            .find_map(|c| match c {
                DialogControl::Label { id, text, .. } if id == "situacao" => Some(text.clone()),
                _ => None,
            })
            .unwrap_or_default();
        assert!(situacao.contains("CSV: "), "{situacao}");
        assert!(situacao.contains("XLSX não gravado"), "{situacao}");
        assert!(situacao.contains("não foi possível gravar"), "{situacao}");
    }

    #[test]
    fn b5_exportar_ifc_gera_arquivo_valido_com_pset_trsul() {
        let pasta = PastaTemp::nova("b5");
        let ifc_path = pasta.0.join("estrutura.ifc");
        let mut host = FakeHost::default();

        criar_elemento(
            &mut host,
            ElementoBim::PilarRetangular {
                id: "P1".into(),
                pavimento: "Térreo".into(),
                base: [0.0, 0.0, 0.0],
                largura: 0.30,
                profundidade: 0.40,
                altura: 3.00,
                rotacao_rad: 0.0,
                material: MaterialConcreto::padrao(),
            },
        )
        .unwrap();
        criar_elemento(
            &mut host,
            ElementoBim::SapataIsolada {
                id: "S1".into(),
                pavimento: "Fundação".into(),
                centro_base: [0.0, 0.0, -0.7],
                largura_x: 1.5,
                largura_y: 1.5,
                altura_base: 0.3,
                altura_pescoco: 0.4,
                topo_x: 0.4,
                topo_y: 0.4,
                material: MaterialConcreto::padrao(),
            },
        )
        .unwrap();

        host.xrecords.insert(
            XRECORD_BIM_EXPORTAR.to_owned(),
            vec![
                XRecordEntry {
                    code: 1,
                    value: XRecordValue::String(ifc_path.display().to_string()),
                },
                XRecordEntry {
                    code: 1,
                    value: XRecordValue::String("IFC4".to_owned()),
                },
            ],
        );

        assert!(comandos::despachar(&mut host, COMANDO_EXPORTAR_IFC));
        assert!(ifc_path.is_file());
        let texto = std::fs::read_to_string(&ifc_path).unwrap();
        assert!(texto.starts_with("ISO-10303-21;"));
        assert!(texto.contains("FILE_SCHEMA(('IFC4'))"));
        assert!(texto.contains("Pset_TRSulQuantitativos"));
        assert!(texto.contains("IFCCOLUMN"));
        assert!(texto.contains("IFCFOOTING"));
    }

    #[test]
    fn b6_fluxo_dialogo_janela_elemento_executa_comando_interno() {
        let mut host = FakeHost::default();
        let mut janela = JanelaElemento::Pilar("P1".to_owned());
        // Formato real da base: os campos dos grupos `Fields` vêm aninhados.
        let step = janela.on_dialog_response(DialogResponse::Submitted(mapa_submissao(&[
            (
                "g1",
                DialogValue::Fields(mapa_submissao(&[
                    ("id", DialogValue::Text("P10".into())),
                    ("pavimento", DialogValue::Text("Tipo 1".into())),
                    ("fck_mpa", DialogValue::Number(35.0)),
                ])),
            ),
            (
                "secao",
                DialogValue::Choice {
                    index: 0,
                    text: "Retangular".into(),
                },
            ),
            (
                "g2",
                DialogValue::Fields(mapa_submissao(&[
                    ("x", DialogValue::Number(1.0)),
                    ("y", DialogValue::Number(2.0)),
                    ("z", DialogValue::Number(0.0)),
                ])),
            ),
            (
                "g3",
                DialogValue::Fields(mapa_submissao(&[
                    ("largura", DialogValue::Number(0.30)),
                    ("profundidade", DialogValue::Number(0.60)),
                    ("altura", DialogValue::Number(2.80)),
                    ("rotacao_graus", DialogValue::Number(0.0)),
                ])),
            ),
        ])));
        assert!(matches!(
            step,
            CommandStep::Dispatch(ref cmd) if cmd == COMANDO_EXECUTAR_ELEMENTO
        ));
        assert!(comandos::despachar(&mut host, COMANDO_EXECUTAR_ELEMENTO));
        assert_eq!(host.doc.entities().count(), 1);
        assert_eq!(host.operacoes_solidos.len(), 1);
    }

    /// Resposta "padrão" montada a partir do `DialogDef`, no formato real da base: grupos
    /// `Fields` aninhados, `Text`/`Number` com o padrão, `RadioGroup` na opção 0.
    fn resposta_padrao(def: &DialogDef) -> HashMap<String, DialogValue> {
        fn preenche(controles: &[DialogControl], saida: &mut HashMap<String, DialogValue>) {
            for c in controles {
                match c {
                    DialogControl::Text { id, default, .. } => {
                        saida.insert(id.clone(), DialogValue::Text(default.clone()));
                    }
                    DialogControl::Number { id, default, .. } => {
                        saida.insert(id.clone(), DialogValue::Number(*default));
                    }
                    DialogControl::RadioGroup { id, options, .. } => {
                        let text = options.first().cloned().unwrap_or_default();
                        saida.insert(id.clone(), DialogValue::Choice { index: 0, text });
                    }
                    DialogControl::Fields {
                        id,
                        controls: filhos,
                        ..
                    } => {
                        let mut interno = HashMap::new();
                        preenche(filhos, &mut interno);
                        saida.insert(id.clone(), DialogValue::Fields(interno));
                    }
                    _ => {}
                }
            }
        }
        let mut mapa = HashMap::new();
        for linha in &def.rows {
            preenche(&linha.controls, &mut mapa);
        }
        mapa
    }

    /// Padrão de um campo `Text` da janela, procurando dentro dos grupos `Fields`.
    fn padrao_do_texto(def: &DialogDef, campo: &str) -> Option<String> {
        fn busca(controles: &[DialogControl], campo: &str) -> Option<String> {
            controles.iter().find_map(|c| match c {
                DialogControl::Text { id, default, .. } if id.as_str() == campo => {
                    Some(default.clone())
                }
                DialogControl::Fields {
                    controls: filhos, ..
                } => busca(filhos, campo),
                _ => None,
            })
        }
        def.rows
            .iter()
            .find_map(|linha| busca(&linha.controls, campo))
    }

    fn pilar_de_teste(id: &str) -> ElementoBim {
        ElementoBim::PilarRetangular {
            id: id.into(),
            pavimento: "Térreo".into(),
            base: [0.0, 0.0, 0.0],
            largura: 0.30,
            profundidade: 0.40,
            altura: 3.00,
            rotacao_rad: 0.0,
            material: MaterialConcreto::padrao(),
        }
    }

    #[test]
    fn a1_pilar_campos_aninhados() {
        let mapa = mapa_submissao(&[
            (
                "g1",
                DialogValue::Fields(mapa_submissao(&[
                    ("id", DialogValue::Text("P9".into())),
                    ("pavimento", DialogValue::Text("T".into())),
                    ("fck_mpa", DialogValue::Number(30.0)),
                ])),
            ),
            (
                "g2",
                DialogValue::Fields(mapa_submissao(&[
                    ("x", DialogValue::Number(0.0)),
                    ("y", DialogValue::Number(0.0)),
                    ("z", DialogValue::Number(0.0)),
                ])),
            ),
            (
                "g3",
                DialogValue::Fields(mapa_submissao(&[
                    ("largura", DialogValue::Number(0.30)),
                    ("profundidade", DialogValue::Number(0.40)),
                    ("altura", DialogValue::Number(3.00)),
                    ("rotacao_graus", DialogValue::Number(0.0)),
                ])),
            ),
            (
                "secao",
                DialogValue::Choice {
                    index: 0,
                    text: "Retangular".into(),
                },
            ),
        ]);
        let elemento = parse_pilar(&mapa).unwrap();
        assert!(matches!(elemento, ElementoBim::PilarRetangular { .. }));
        assert_eq!(elemento.id(), "P9");
        let volume = elemento.quantitativo().unwrap().volume_m3;
        assert!((volume - 0.36).abs() < 1e-12);
    }

    #[test]
    fn a1_pilar_circular_aninhado() {
        let mut mapa = resposta_padrao(&dialog_pilar("P8"));
        mapa.insert(
            "secao".to_owned(),
            DialogValue::Choice {
                index: 1,
                text: "Circular".into(),
            },
        );
        let elemento = parse_pilar(&mapa).unwrap();
        assert!(matches!(elemento, ElementoBim::PilarCircular { .. }));
        assert_eq!(elemento.id(), "P8");
    }

    #[test]
    fn a1_todos_os_dialogos_aninhados() {
        type Parser = fn(&HashMap<String, DialogValue>) -> Result<ElementoBim, String>;
        let casos: [(&str, DialogDef, Parser); 6] = [
            ("pilar", dialog_pilar("P1"), parse_pilar),
            ("viga", dialog_viga("V1"), parse_viga),
            ("laje", dialog_laje("L1"), parse_laje),
            ("sapata", dialog_sapata("S1"), parse_sapata),
            ("muro", dialog_muro("M1"), parse_muro),
            ("bueiro", dialog_bueiro("B1"), parse_bueiro),
        ];
        for (nome, def, parse) in casos {
            let mapa = resposta_padrao(&def);
            let r = parse(&mapa);
            assert!(r.is_ok(), "{nome}: {:?}", r.as_ref().err());
        }
    }

    #[test]
    fn a2_exportar_filepath() {
        let mapa = mapa_submissao(&[
            ("arquivo", DialogValue::FilePath("/tmp/x".into())),
            (
                "versao",
                DialogValue::Choice {
                    index: 1,
                    text: "IFC2X3".into(),
                },
            ),
        ]);
        assert_eq!(
            parse_exportar_ifc(&mapa),
            Ok((
                PathBuf::from("/tmp/x.ifc"),
                VersaoIfc::Ifc2x3,
                String::new()
            ))
        );
    }

    fn texto_xrecord(texto: &str) -> XRecordEntry {
        XRecordEntry {
            code: 1,
            value: XRecordValue::String(texto.to_owned()),
        }
    }

    #[test]
    fn g1_georreferencia_gravada_volta_normalizada() {
        let mut host = FakeHost::default();
        assert_eq!(ler_georref_xrecord(&host), "");
        gravar_georref_xrecord(&mut host, "EPSG:31982").unwrap();
        // Dois campos, ambos de código 1: esquema e o EPSG já normalizado.
        assert!(
            host.xrecords
                .get(XRECORD_BIM_GEORREF)
                .is_some_and(|v| v.len() == 2 && v.iter().all(|e| e.code == 1))
        );
        assert_eq!(ler_georref_xrecord(&host), "EPSG:31982");
        // Primeira gravação cria; as seguintes atualizam.
        let criacao = format!("create_xrecord:{XRECORD_BIM_GEORREF}");
        assert!(host.eventos.iter().any(|e| e == &criacao));
        gravar_georref_xrecord(&mut host, "EPSG:31983").unwrap();
        let atualizacao = format!("update_xrecord:{XRECORD_BIM_GEORREF}");
        assert!(host.eventos.iter().any(|e| e == &atualizacao));
        assert_eq!(ler_georref_xrecord(&host), "EPSG:31983");
        gravar_georref_xrecord(&mut host, "").unwrap();
        assert_eq!(ler_georref_xrecord(&host), "");
    }

    #[test]
    fn g2_georreferencia_ilegivel_vira_vazio_sem_erro() {
        let mut host = FakeHost::default();
        host.xrecords.insert(
            XRECORD_BIM_GEORREF.to_owned(),
            vec![texto_xrecord("2"), texto_xrecord("EPSG:31982")],
        );
        assert_eq!(ler_georref_xrecord(&host), "");
        host.xrecords.insert(
            XRECORD_BIM_GEORREF.to_owned(),
            vec![texto_xrecord("1"), texto_xrecord("EPSG:abc")],
        );
        assert_eq!(ler_georref_xrecord(&host), "");
        host.xrecords
            .insert(XRECORD_BIM_GEORREF.to_owned(), vec![texto_xrecord("1")]);
        assert_eq!(ler_georref_xrecord(&host), "");
    }

    #[test]
    fn g3_automacao_usa_epsg_da_entrada_ou_o_lembrado() {
        let mut host = FakeHost::default();
        host.xrecords.insert(
            XRECORD_BIM_GEORREF.to_owned(),
            vec![texto_xrecord("1"), texto_xrecord("EPSG:31982")],
        );
        host.xrecords.insert(
            XRECORD_BIM_EXPORTAR.to_owned(),
            vec![texto_xrecord("/tmp/a.ifc"), texto_xrecord("epsg:31983")],
        );
        assert_eq!(
            ler_config_exportacao_xrecord(&host),
            Some((
                PathBuf::from("/tmp/a.ifc"),
                VersaoIfc::Ifc4,
                "epsg:31983".to_owned()
            ))
        );
        host.xrecords.insert(
            XRECORD_BIM_EXPORTAR.to_owned(),
            vec![texto_xrecord("IFC2X3"), texto_xrecord("/tmp/a.ifc")],
        );
        assert_eq!(
            ler_config_exportacao_xrecord(&host),
            Some((
                PathBuf::from("/tmp/a.ifc"),
                VersaoIfc::Ifc2x3,
                "EPSG:31982".to_owned()
            ))
        );
    }

    #[test]
    fn g4_relogio_agora_e_depois_da_epoca() {
        // Segundos (não milissegundos) e depois da época; antes de 2100.
        let agora = agora_unix();
        assert!(agora > 1_700_000_000);
        assert!(agora < 4_102_444_800);
    }

    #[test]
    fn h1_parse_devolve_o_epsg_cru_da_janela() {
        let mapa = mapa_submissao(&[
            ("arquivo", DialogValue::FilePath("/tmp/x".into())),
            ("epsg", DialogValue::Text(" 31982 ".into())),
        ]);
        assert_eq!(
            parse_exportar_ifc(&mapa),
            Ok((
                PathBuf::from("/tmp/x.ifc"),
                VersaoIfc::Ifc4,
                " 31982 ".to_owned()
            ))
        );
    }

    #[test]
    fn h2_janela_mostra_o_epsg_lembrado_no_campo() {
        let janela = JanelaExportarIfc {
            padrao: "/tmp/x.ifc".to_owned(),
            epsg_padrao: "EPSG:31982".to_owned(),
        };
        let def = janela.modal_dialog().expect("janela modal");
        assert_eq!(padrao_do_texto(&def, "epsg").as_deref(), Some("EPSG:31982"));
    }

    #[test]
    fn h3_exportar_com_epsg_grava_projected_crs_e_lembra() {
        let _g = trava_ifc();
        let pasta = PastaTemp::nova("h3-epsg");
        let ifc_path = pasta.0.join("epsg.ifc");
        let mut host = FakeHost::default();
        criar_elemento(&mut host, pilar_40_50("P1", 0.0)).unwrap();
        guardar_ifc(Ok((ifc_path.clone(), VersaoIfc::Ifc4, "31982".to_owned())));
        executar_exportar_ifc(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let texto = std::fs::read_to_string(&ifc_path).unwrap();
        assert!(texto.contains("IFCPROJECTEDCRS('EPSG:31982'"), "{texto}");
        assert_eq!(ler_georref_xrecord(&host), "EPSG:31982");
        assert!(
            host.infos
                .iter()
                .any(|i| i.contains("sistema de coordenadas EPSG:31982")),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn h4_epsg_invalido_erra_sem_arquivo_e_sem_lembrar() {
        let _g = trava_ifc();
        let pasta = PastaTemp::nova("h4-epsg");
        let ifc_path = pasta.0.join("ruim.ifc");
        let mut host = FakeHost::default();
        criar_elemento(&mut host, pilar_40_50("P1", 0.0)).unwrap();
        guardar_ifc(Ok((ifc_path.clone(), VersaoIfc::Ifc4, "abc".to_owned())));
        executar_exportar_ifc(&mut host);
        assert!(
            host.erros.iter().any(|e| e.contains("abc")),
            "{:?}",
            host.erros
        );
        assert!(!ifc_path.exists());
        assert!(!host.xrecords.contains_key(XRECORD_BIM_GEORREF));
    }

    #[test]
    fn a3_tudo_apagado_nao_devolve_o_projeto_inteiro() {
        let mut host = FakeHost {
            cria_camadas: true,
            ..FakeHost::default()
        };
        criar_elemento(&mut host, pilar_de_teste("A")).unwrap();
        criar_elemento(&mut host, pilar_de_teste("B")).unwrap();
        let todos: Vec<Handle> = host.doc.entities().map(|e| e.common().handle).collect();
        assert!(!todos.is_empty());
        let _ = host.remove_entities(todos);
        assert_eq!(carregar_projeto_ativo(&host).unwrap().elementos.len(), 0);
    }

    #[test]
    fn a3_entidades_da_prancha_nao_contam_como_elementos() {
        use crate::bim_prancha::{CAMADA_BIM_PRANCHA, COMANDO_BIM_PRANCHA};
        let mut host = FakeHost {
            cria_camadas: true,
            ..FakeHost::default()
        };
        criar_elemento(&mut host, pilar_de_teste("A")).unwrap();
        assert!(comandos::despachar(&mut host, COMANDO_BIM_PRANCHA));
        let da_prancha = host
            .doc
            .entities()
            .filter(|e| e.common().layer == CAMADA_BIM_PRANCHA)
            .count();
        assert!(da_prancha > 0);
        assert!(!ids_bim_ativos_no_desenho(&host).contains(CLASSE_BIM_PRANCHA));
        let do_a = handles_bim_por_id(&host, "A");
        let _ = host.remove_entities(do_a);
        assert_eq!(carregar_projeto_ativo(&host).unwrap().elementos.len(), 0);
    }

    #[test]
    fn a3_id_bim_prancha_e_reservado() {
        let mut host = FakeHost {
            cria_camadas: true,
            ..FakeHost::default()
        };
        let erro = criar_elemento(&mut host, pilar_de_teste(CLASSE_BIM_PRANCHA))
            .err()
            .unwrap_or_default();
        assert!(erro.contains("reservado"), "{erro}");
        assert_eq!(host.doc.entities().count(), 0);
    }

    #[test]
    fn a4_quantidade_absurda_no_xrecord_da_erro_sem_aborto() {
        let entradas = vec![
            XRecordEntry {
                code: 70,
                value: XRecordValue::Int16(VERSAO_ESQUEMA_BIM),
            },
            XRecordEntry {
                code: 1,
                value: XRecordValue::String("elementos.quantidade = 1000000000000".to_owned()),
            },
        ];
        let erro = entradas_para_projeto(&entradas).err().unwrap_or_default();
        assert!(erro.contains("maior que o XRecord"), "{erro}");
    }

    #[test]
    fn a5_proximo_id_livre_considera_o_projeto() {
        let mut host = FakeHost::default();
        assert_eq!(proximo_id_livre(&host, 'P'), "P1");

        let mut projeto = projeto_bim_padrao();
        projeto.elementos.push(pilar_de_teste("P1"));
        projeto.elementos.push(pilar_de_teste("P2"));
        gravar_projeto_xrecord(&mut host, &projeto).unwrap();
        assert_eq!(proximo_id_livre(&host, 'P'), "P3");
        assert_eq!(proximo_id_livre(&host, 'V'), "V1");

        let janela = JanelaElemento::Pilar(proximo_id_livre(&host, 'P'));
        let def = janela.modal_dialog().unwrap();
        assert_eq!(padrao_do_texto(&def, "id").as_deref(), Some("P3"));

        let mut com_lacuna = FakeHost::default();
        let mut projeto_lacuna = projeto_bim_padrao();
        projeto_lacuna.elementos.push(pilar_de_teste("P1"));
        projeto_lacuna.elementos.push(pilar_de_teste("P3"));
        gravar_projeto_xrecord(&mut com_lacuna, &projeto_lacuna).unwrap();
        assert_eq!(proximo_id_livre(&com_lacuna, 'P'), "P2");
    }

    #[test]
    fn a5_criar_de_novo_diz_substituido() {
        let mut host = FakeHost {
            cria_camadas: true,
            ..FakeHost::default()
        };
        criar_elemento(&mut host, pilar_de_teste("P1")).unwrap();
        criar_elemento(&mut host, pilar_de_teste("P1")).unwrap();
        assert_eq!(host.infos.len(), 2);
        assert!(host.infos[0].contains("criado"), "{}", host.infos[0]);
        assert!(host.infos[1].contains("substituído"), "{}", host.infos[1]);
        assert_eq!(host.doc.entities().count(), 1);
    }

    #[test]
    fn m6_xrecord_do_projeto_deixa_o_solido_livre_de_fora_e_rele_igual() {
        // Sólido livre no projeto: o XRecord grava só o pilar (quantidade 1), e a leitura sai igual à de
        // um projeto só com o pilar.
        let solido = ElementoBim::SolidoLivre {
            id: "S1".into(),
            pavimento: "Térreo".into(),
            malha: civil_bim::MalhaBim {
                vertices: vec![
                    [0.0, 0.0, 0.0],
                    [1.0, 0.0, 0.0],
                    [0.0, 1.0, 0.0],
                    [0.0, 0.0, 1.0],
                ],
                faces_triangulares: vec![[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]],
            },
            area_forma_m2: 1.0,
            material: MaterialConcreto::padrao(),
        };
        let mut com_solido = FakeHost::default();
        let mut projeto = projeto_bim_padrao();
        projeto.elementos.push(pilar_de_teste("P1"));
        projeto.elementos.push(solido);
        gravar_projeto_xrecord(&mut com_solido, &projeto).unwrap();

        let mut so_pilar = FakeHost::default();
        let mut projeto_so_pilar = projeto_bim_padrao();
        projeto_so_pilar.elementos.push(pilar_de_teste("P1"));
        gravar_projeto_xrecord(&mut so_pilar, &projeto_so_pilar).unwrap();

        let lido = ler_projeto_xrecord(&com_solido).unwrap().unwrap();
        assert_eq!(lido.elementos.len(), 1);
        assert_eq!(lido.elementos[0].id(), "P1");
        assert_eq!(lido, ler_projeto_xrecord(&so_pilar).unwrap().unwrap());
    }

    fn texto_de(valor: &str) -> DialogValue {
        DialogValue::Text(valor.to_owned())
    }

    #[test]
    fn a_virgula_texto() {
        let m = mapa_submissao(&[("x", texto_de("0,25"))]);
        assert_eq!(ler_num_mapa(&m, "x"), Ok(0.25));
    }

    #[test]
    fn a_ponto_texto() {
        let m = mapa_submissao(&[("x", texto_de(" 0.45 "))]);
        assert_eq!(ler_num_mapa(&m, "x"), Ok(0.45));
    }

    #[test]
    fn a_vazio() {
        let m = mapa_submissao(&[("x", texto_de(""))]);
        let erro = ler_num_mapa(&m, "x").err().unwrap_or_default();
        assert!(erro.contains("informe um número"), "{erro}");
    }

    #[test]
    fn a_milhar() {
        for ruim in ["1.234,5", "1,2,3"] {
            let m = mapa_submissao(&[("x", texto_de(ruim))]);
            let erro = ler_num_mapa(&m, "x").err().unwrap_or_default();
            assert!(erro.contains("número inválido"), "{ruim}: {erro}");
        }
    }

    fn tem_number(controles: &[DialogControl]) -> bool {
        controles.iter().any(|c| match c {
            DialogControl::Number { .. } => true,
            DialogControl::Fields { controls, .. } => tem_number(controls),
            _ => false,
        })
    }

    #[test]
    fn a_sem_number() {
        for def in [
            dialog_pilar("P1"),
            dialog_viga("V1"),
            dialog_laje("L1"),
            dialog_sapata("S1"),
            dialog_muro("M1"),
            dialog_bueiro("B1"),
        ] {
            let achou = def.rows.iter().any(|linha| tem_number(&linha.controls));
            assert!(
                !achou,
                "janela {} ainda tem DialogControl::Number",
                def.title
            );
        }
    }

    #[test]
    fn a_padrao_com_virgula() {
        let def = dialog_pilar("P1");
        assert_eq!(padrao_do_texto(&def, "largura").as_deref(), Some("0,3"));
        assert_eq!(padrao_do_texto(&def, "altura").as_deref(), Some("3"));
        assert_eq!(padrao_do_texto(&def, "fck_mpa").as_deref(), Some("30"));
        assert_eq!(padrao_do_texto(&def, "x").as_deref(), Some("0"));
    }

    #[test]
    fn a_pilar_virgula() {
        let mut mapa = resposta_padrao(&dialog_pilar("P5"));
        if let Some(DialogValue::Fields(g3)) = mapa.get_mut("g3") {
            g3.insert("largura".to_owned(), texto_de("0,25"));
        }
        let elemento = parse_pilar(&mapa).unwrap();
        let volume = elemento.quantitativo().unwrap().volume_m3;
        assert!((volume - 0.25 * 0.40 * 3.00).abs() < 1e-12, "{volume}");
        let mut host = FakeHost {
            cria_camadas: true,
            ..FakeHost::default()
        };
        criar_elemento(&mut host, elemento).unwrap();
        assert_eq!(host.doc.entities().count(), 1);
    }

    fn pilar_40_50(id: &str, x: f64) -> ElementoBim {
        ElementoBim::PilarRetangular {
            id: id.into(),
            pavimento: "Térreo".into(),
            base: [x, 0.0, 0.0],
            largura: 0.40,
            profundidade: 0.50,
            altura: 3.00,
            rotacao_rad: 0.0,
            material: MaterialConcreto::padrao(),
        }
    }

    /// Desenho com P1 e P2, e uma cópia de P1 feita como o COPY da base (o carimbo vai junto).
    /// Devolve o host e o handle da cópia.
    fn desenho_com_copia() -> (FakeHost, Handle) {
        let mut host = FakeHost {
            cria_camadas: true,
            ..FakeHost::default()
        };
        let h1 = criar_elemento(&mut host, pilar_40_50("P1", 0.0)).unwrap();
        criar_elemento(&mut host, pilar_40_50("P2", 5.0)).unwrap();
        let mut copia = host.doc.get_entity(h1).unwrap().clone();
        let reg = host.read_record(h1, APP_XDATA_BIM).unwrap().clone();
        copia.common_mut().extended_data.add_record(reg);
        let hc = host.add_entity(copia);
        assert!(!hc.is_null());
        (host, hc)
    }

    #[test]
    fn c_copia_quantitativo() {
        let pasta = PastaTemp::nova("c-copia-quantitativo");
        let (mut host, _) = desenho_com_copia();
        host.caminho = Some(pasta.0.join("obra.dwg"));
        let erro = rodar_quantitativos(&mut host).err().unwrap_or_default();
        assert!(erro.contains("`P1` (2 sólidos)"), "{erro}");
        assert!(host.paineis.is_empty());
        assert!(host.infos.iter().all(|i| !i.contains("Quantitativos")));
        let csv_gravados: Vec<PathBuf> = std::fs::read_dir(&pasta.0)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.to_string_lossy().contains("bim-quantitativos"))
            .collect();
        assert!(csv_gravados.is_empty(), "{csv_gravados:?}");
    }

    #[test]
    fn c_copia_ifc() {
        let _g = trava_ifc();
        let pasta = PastaTemp::nova("c-copia-ifc");
        let ifc_path = pasta.0.join("copia.ifc");
        let (mut host, _) = desenho_com_copia();
        guardar_ifc(Ok((ifc_path.clone(), VersaoIfc::Ifc2x3, String::new())));
        executar_exportar_ifc(&mut host);
        assert!(
            host.erros.iter().any(|e| e.contains("`P1` (2 sólidos)")),
            "{:?}",
            host.erros
        );
        assert!(!ifc_path.exists());
    }

    #[test]
    fn c_copia_recriar() {
        let (mut host, _) = desenho_com_copia();
        let xrecords_antes = host.xrecords.clone();
        let erro = criar_elemento(&mut host, pilar_40_50("P1", 0.0))
            .err()
            .unwrap_or_default();
        assert!(erro.contains("`P1` (2 sólidos)"), "{erro}");
        assert_eq!(host.doc.entities().count(), 3);
        assert_eq!(host.xrecords, xrecords_antes);
    }

    #[test]
    fn c_apagar_copia_volta() {
        let (mut host, hc) = desenho_com_copia();
        assert!(host.remove_entity(hc));
        let resumo = rodar_quantitativos(&mut host).unwrap();
        assert_eq!(resumo.total_elementos, 2);
        assert!(
            (resumo.volume_total_m3 - 1.200).abs() < 1e-9,
            "{}",
            resumo.volume_total_m3
        );
    }

    #[test]
    fn c_mensagem() {
        let texto = mensagem_ids_repetidos(&[("P1".to_owned(), 2), ("V3".to_owned(), 3)]);
        assert_eq!(
            texto,
            "o desenho tem cópias de peças BIM: `P1` (2 sólidos), `V3` (3 sólidos). Uma cópia \
             feita com COPY ou MIRROR não vira peça BIM: apague as cópias ou crie a peça com o \
             comando do elemento (TRS_PILAR, TRS_VIGA, TRS_LAJE, TRS_SAPATA, TRS_MURO ou \
             TRS_BUEIRO) usando outro id, ou, se for concreto de sólido livre, rode TRS_CONCRETO na \
             cópia com outro nome"
        );
    }

    /// Desenho com P1 e P2, e o que o ARRAY associativo da base faz com P1 (ou BLOCK/INSERT): um
    /// clone de P1 (com o carimbo) num bloco `nome_bloco`, o original de P1 apagado e, se
    /// `com_inserts`, quatro INSERTs do bloco.
    fn desenho_com_bloco(nome_bloco: &str, com_inserts: bool) -> FakeHost {
        let mut host = FakeHost {
            cria_camadas: true,
            ..FakeHost::default()
        };
        let h1 = criar_elemento(&mut host, pilar_40_50("P1", 0.0)).unwrap();
        criar_elemento(&mut host, pilar_40_50("P2", 5.0)).unwrap();
        let mut bloco = BlockRecord::new(nome_bloco);
        bloco.handle = host.doc.allocate_handle();
        let dono = bloco.handle;
        host.doc.block_records.add(bloco).unwrap();
        let mut clone = host.doc.get_entity(h1).unwrap().clone();
        let reg = host.read_record(h1, APP_XDATA_BIM).unwrap().clone();
        clone.common_mut().extended_data.add_record(reg);
        clone.common_mut().handle = Handle::NULL;
        clone.common_mut().owner_handle = dono;
        assert!(!host.add_entity(clone).is_null());
        assert!(host.remove_entity(h1));
        if com_inserts {
            for x in [0.0, 10.0, 20.0, 30.0] {
                let insert = Insert::new(nome_bloco, Vector3::new(x, 0.0, 0.0));
                assert!(!host.add_entity(EntityType::Insert(insert)).is_null());
            }
        }
        host
    }

    fn desenho_com_array_associativo() -> FakeHost {
        desenho_com_bloco("*U9", true)
    }

    #[test]
    fn c_array_associativo_quantitativo() {
        let mut host = desenho_com_array_associativo();
        let erro = rodar_quantitativos(&mut host).err().unwrap_or_default();
        assert!(erro.contains("`P1`"), "{erro}");
        assert!(erro.contains("dentro de bloco"), "{erro}");
        assert!(host.paineis.is_empty());
        assert!(host.infos.iter().all(|i| !i.contains("Quantitativos")));
    }

    #[test]
    fn c_array_associativo_ifc() {
        let _g = trava_ifc();
        let pasta = PastaTemp::nova("c-array-ifc");
        let ifc_path = pasta.0.join("array.ifc");
        let mut host = desenho_com_array_associativo();
        guardar_ifc(Ok((ifc_path.clone(), VersaoIfc::Ifc2x3, String::new())));
        executar_exportar_ifc(&mut host);
        assert!(
            host.erros.iter().any(|e| e.contains("dentro de bloco")),
            "{:?}",
            host.erros
        );
        assert!(!ifc_path.exists());
    }

    #[test]
    fn c_array_associativo_recriar() {
        let mut host = desenho_com_array_associativo();
        let xrecords_antes = host.xrecords.clone();
        let entidades_antes = host.doc.entities().count();
        let erro = criar_elemento(&mut host, pilar_40_50("P1", 0.0))
            .err()
            .unwrap_or_default();
        assert!(erro.contains("dentro de bloco"), "{erro}");
        // O sólido de P1 dentro do bloco continua no desenho, e nada foi apagado nem gravado.
        assert_eq!(handles_bim_por_id(&host, "P1").len(), 1);
        assert_eq!(host.doc.entities().count(), entidades_antes);
        assert_eq!(host.xrecords, xrecords_antes);
    }

    #[test]
    fn c_mensagem_bloco() {
        let texto = mensagem_ids_em_bloco(&["P1".to_owned(), "V3".to_owned()]);
        assert_eq!(
            texto,
            "o desenho tem peças BIM dentro de bloco: `P1`, `V3`. ARRAY associativo, BLOCK ou \
             INSERT não viram peça BIM: exploda o arranjo ou bloco e rode PURGE (a definição do \
             bloco fica no desenho depois do EXPLODE ou do ERASE), apague as cópias ou crie a peça \
             com o comando do elemento usando outro id"
        );
    }

    #[test]
    fn c_bloco_nomeado_quantitativo() {
        let mut host = desenho_com_bloco("PILARES", true);
        let erro = rodar_quantitativos(&mut host).err().unwrap_or_default();
        assert!(erro.contains("`P1`"), "{erro}");
        assert!(erro.contains("dentro de bloco"), "{erro}");
    }

    #[test]
    fn c_peca_no_paper_space_nao_e_recusada() {
        let mut host = FakeHost {
            cria_camadas: true,
            ..FakeHost::default()
        };
        let h1 = criar_elemento(&mut host, pilar_40_50("P1", 0.0)).unwrap();
        criar_elemento(&mut host, pilar_40_50("P2", 5.0)).unwrap();
        let dono = host
            .doc
            .block_records
            .iter()
            .find(|b| b.is_paper_space())
            .map(|b| b.handle)
            .unwrap();
        let mut clone = host.doc.get_entity(h1).unwrap().clone();
        let reg = host.read_record(h1, APP_XDATA_BIM).unwrap().clone();
        clone.common_mut().extended_data.add_record(reg);
        clone.common_mut().handle = Handle::NULL;
        clone.common_mut().owner_handle = dono;
        assert!(!host.add_entity(clone).is_null());
        assert!(host.remove_entity(h1));
        let resumo = rodar_quantitativos(&mut host).unwrap();
        assert_eq!(resumo.total_elementos, 2);
    }

    #[test]
    fn c_bloco_sem_insert_recusa() {
        let mut host = desenho_com_bloco("*U9", false);
        let erro = rodar_quantitativos(&mut host).err().unwrap_or_default();
        assert!(erro.contains("dentro de bloco"), "{erro}");
    }

    #[test]
    fn msg_sem_nada_cita_o_trs_concreto() {
        assert!(MSG_SEM_NADA.contains("TRS_CONCRETO"), "{MSG_SEM_NADA}");
    }
}

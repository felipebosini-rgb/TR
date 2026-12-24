//! Desenho da prancha de armação (Partes 7C2 e 7C3): o que mexe no desenho. Criar, refazer e apagar passam por
//! aqui; a janela e o pedido ficam em `prancha_comando`.
//!
//! Ordem de `executar_pranchas`:
//! 1. `planejar` (só leitura): registro, lista, cortes, camadas travadas, desencontro; a caixa de cada corte (com
//!    refazer, a do que o refazer criaria, pela mesma conta de `prever_corte`); a montagem de cada prancha; as folhas
//!    que já existem. Qualquer erro sai aqui: sem grupo de desfazer, sem `set_dirty`, sem evento.
//! 2. Grupo de desfazer (`TRSul: prancha de armação`), que fecha sempre.
//! 3. Com `refazer_cortes`: `refazer_um_com_concreto` de cada corte das pranchas alvo, uma vez por corte.
//! 4. Grava o registro, cria as camadas e os estilos de texto que faltam (o que existe não muda).
//! 5. Por prancha: apaga as entidades dela (XDATA dela, dono num layout da família), cria as folhas (layouts
//!    `TRS-ARM-…`), as peças e os viewports. Folha que sobra sai se não tem desenho do usuário.
//! 6. Com `pdf`: um PDF por prancha, com as camadas de plotagem em preto, e as cores de volta no fim.
//!
//! Erro depois da primeira mudança termina em «; desfaça com U para voltar». `set_dirty` só se algo mudou.
//!
//! Viewport: centro, tamanho e alvo por `JanelaDaFolha`, `view_height` = altura da vista sem mínimo, travado.
//! XDATA de toda entidade: `[classe, 1, nome]`; viewport: mais `corte, folha, x, y` (6 casas) e, se o
//! usuário moveu o viewport, a marca `movida` (o centro atual passa a ser o centro pedido). A folha de um
//! viewport é a do layout onde ele está, não o que o XDATA diz.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use aco_lista::ListaDeFerros;
use aco_lista::PERDA_PADRAO;
use aco_lista::folha::FormatoFolha;
use aco_lista::prancha::{AcoDasPranchas, distribuir_aco};
use ocs_plugin_api::host::document::entities::{
    Line, LwPolyline, Text, TextHorizontalAlignment, TextVerticalAlignment, Viewport,
    ViewportStatusFlags,
};
use ocs_plugin_api::host::document::objects::ObjectType;
use ocs_plugin_api::host::document::types::{Color, LineWeight, Vector2, Vector3};
use ocs_plugin_api::host::{
    EntityType, ExtendedDataRecord, Handle, HostApi, LayerConfig, TableOperation, TextStyleConfig,
    XDataValue,
};

use crate::armadura_3d::criar_em_lotes;
use crate::armadura_concreto::pecas_do_desenho;
use crate::armadura_corte::{CLASSE_CORTE, CorteGravado, entidades_do_corte, montar_com_concreto};
use crate::armadura_corte_comando::{
    Deslocamento, camada_travada, confere_desencontro, deslocamento_do_corte, e_do_corte,
    ler_cortes, prever_corte, refazer_um_com_concreto,
};
use crate::canal_escrita::APP_XDATA;
use crate::conjunto_dwg::ler_lista_completa;
use crate::csv_saida::caminho_do_desenho;
use crate::prancha_montar::{
    CorteDaPrancha, JanelaDaFolha, JanelaMovida, PranchaMontada, caixa_da_entidade, montar_prancha,
    outras_que_mudam, pedidos,
};
use crate::prancha_registro::{
    PranchaGravada, RegistroPranchas, gravar_registro, indice_da_folha, ler_registro,
    nome_da_folha, slug,
};
use crate::prancha_selo::{Ancora, C_JANELA, CAMADAS, FormaPapel, PecaPapel};
use crate::pranchas::gerar_pdf;

/// Classe do XDATA das peças da prancha (linhas, polilinhas, textos).
pub(crate) const CLASSE_PRANCHA: &str = "ARMADURA_PRANCHA";
/// Classe do XDATA dos viewports da prancha.
pub(crate) const CLASSE_JANELA: &str = "ARMADURA_PRANCHA_JANELA";
/// Marca extra do XDATA de um viewport que o usuário moveu.
const MARCA_MOVIDA: &str = "movida";
/// Versão do XDATA desta prancha. Outra versão (de um desenho mais novo) é dado alheio.
const VERSAO_XDATA: i16 = 1;
/// Grupo de desfazer de todo comando de prancha.
pub(crate) const ROTULO_DESFAZER: &str = "TRSul: prancha de armação";
/// Entidades por chamada de `remove_entities`.
const LOTE: usize = 5000;
/// Movimento de um viewport, em mm (hipotenusa), a partir do qual ele conta como movido.
const TOL_MOVIDA_MM: f64 = 0.01;
/// Cor de plotagem preta (ACI 7).
const COR_PRETO: i16 = 7;
/// Prefixo das camadas do corte de armaduras; as que existem têm a cor trocada para preto no PDF.
const PREFIXO_CORTE: &str = "ARM_CORTE_";
/// Papel de cada formato, em mm (largura, altura).
const PAPEL_A1: [f64; 2] = [841.0, 594.0];
const PAPEL_A3: [f64; 2] = [420.0, 297.0];

/// Papel do formato, em mm.
#[must_use]
pub(crate) fn papel(formato: FormatoFolha) -> [f64; 2] {
    match formato {
        FormatoFolha::A1 => PAPEL_A1,
        FormatoFolha::A3 => PAPEL_A3,
    }
}

/// Um corte com o que `montar_prancha` precisa, sem a janela movida (que é de cada prancha).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CorteBase {
    pub corte: CorteGravado,
    pub caixa: [f64; 4],
    pub origem: [f64; 2],
}

/// Uma prancha montada: a gravada, as folhas e as janelas movidas dos cortes dela.
struct Montada {
    prancha: PranchaGravada,
    montagem: PranchaMontada,
    movidas: BTreeMap<String, JanelaMovida>,
}

/// Tudo o que `planejar` confere e calcula sem mudar o desenho. `desenhar` só grava isto.
struct Plano {
    avisos: Vec<String>,
    lista: ListaDeFerros,
    pecas: Vec<aco_lista::concreto::PecaConcreto>,
    refazer_cortes: bool,
    cortes_alvo: Vec<CorteGravado>,
    registro_novo: RegistroPranchas,
    montadas: Vec<Montada>,
    aco: AcoDasPranchas,
    aco_antes: AcoDasPranchas,
}

/// Saída de `desenhar`: as folhas de cada prancha, o aço depois e o erro do PDF (as folhas já estão prontas).
struct Saida {
    linhas: Vec<(String, usize, usize)>,
    aco: AcoDasPranchas,
    erro_pdf: Option<String>,
}

fn v3(p: [f64; 3]) -> Vector3 {
    Vector3::new(p[0], p[1], p[2])
}

/// XDATA de uma entidade da prancha: classe, versão 1, nome da prancha e os textos extras.
fn carimbo(classe: &str, nome: &str, extra: &[String]) -> ExtendedDataRecord {
    let mut r = ExtendedDataRecord::new(APP_XDATA);
    r.add_value(XDataValue::String(classe.into()));
    r.add_value(XDataValue::Integer16(VERSAO_XDATA));
    r.add_value(XDataValue::String(nome.into()));
    for texto in extra {
        r.add_value(XDataValue::String(texto.clone()));
    }
    r
}

/// Põe camada, dono e XDATA numa entidade.
fn com_dados(
    mut e: EntityType,
    dono: Handle,
    camada: &str,
    dados: ExtendedDataRecord,
) -> EntityType {
    e.common_mut().layer = camada.into();
    e.common_mut().owner_handle = dono;
    e.common_mut().extended_data.add_record(dados);
    e
}

/// Alinhamento horizontal e vertical de cada âncora de texto.
fn alinhamento(ancora: Ancora) -> (TextHorizontalAlignment, TextVerticalAlignment) {
    match ancora {
        Ancora::BaseEsquerda => (
            TextHorizontalAlignment::Left,
            TextVerticalAlignment::Baseline,
        ),
        Ancora::BaseCentro => (
            TextHorizontalAlignment::Center,
            TextVerticalAlignment::Baseline,
        ),
        Ancora::MeioEsquerda => (TextHorizontalAlignment::Left, TextVerticalAlignment::Middle),
        Ancora::MeioCentro => (
            TextHorizontalAlignment::Center,
            TextVerticalAlignment::Middle,
        ),
    }
}

/// Entidade de uma peça de papel, no layout de dono `dono`, com o XDATA da prancha `nome`.
pub(crate) fn peca_em_entidade(peca: &PecaPapel, dono: Handle, nome: &str) -> EntityType {
    let entidade = match &peca.forma {
        FormaPapel::Linha(a, b) => EntityType::Line(Line::from_points(
            v3([a[0], a[1], 0.0]),
            v3([b[0], b[1], 0.0]),
        )),
        FormaPapel::Polilinha { pontos, fechada } => {
            let mut poli = LwPolyline::new();
            for p in pontos {
                poli.add_point(Vector2::new(p[0], p[1]));
            }
            poli.is_closed = *fechada;
            EntityType::LwPolyline(poli)
        }
        FormaPapel::Texto {
            ponto,
            altura,
            angulo,
            valor,
            estilo,
            ancora,
        } => {
            let mut texto = Text::with_value(valor.as_str(), v3([ponto[0], ponto[1], 0.0]));
            texto.height = *altura;
            texto.rotation = *angulo;
            texto.style = estilo.nome().into();
            let (horizontal, vertical) = alinhamento(*ancora);
            let padrao = matches!(horizontal, TextHorizontalAlignment::Left)
                && matches!(vertical, TextVerticalAlignment::Baseline);
            if !padrao {
                texto.alignment_point = Some(v3([ponto[0], ponto[1], 0.0]));
            }
            texto.horizontal_alignment = horizontal;
            texto.vertical_alignment = vertical;
            EntityType::Text(texto)
        }
    };
    com_dados(
        entidade,
        dono,
        peca.camada,
        carimbo(CLASSE_PRANCHA, nome, &[]),
    )
}

/// Viewport de um corte na folha `folha` (0 a n−1): centro e tamanho no papel, alvo no modelo, altura da
/// vista sem mínimo, travado. `movida` acrescenta a marca do XDATA.
pub(crate) fn janela_em_entidade(
    j: &JanelaDaFolha,
    dono: Handle,
    nome: &str,
    folha: usize,
    movida: bool,
) -> EntityType {
    let mut vp = Viewport::new();
    vp.center = Vector3::new(j.centro_mm[0], j.centro_mm[1], 0.0);
    vp.width = j.tamanho_mm[0];
    vp.height = j.tamanho_mm[1];
    vp.status = ViewportStatusFlags::default_on();
    vp.status.locked = true;
    vp.view_center = Vector3::ZERO;
    vp.view_target = Vector3::new(j.alvo_modelo[0], j.alvo_modelo[1], 0.0);
    vp.view_direction = Vector3::new(0.0, 0.0, 1.0);
    vp.view_height = j.altura_vista_m;
    let mut extra = vec![
        j.corte.clone(),
        folha.to_string(),
        format!("{:.6}", j.centro_mm[0]),
        format!("{:.6}", j.centro_mm[1]),
    ];
    if movida {
        extra.push(MARCA_MOVIDA.to_owned());
    }
    com_dados(
        EntityType::Viewport(Box::new(vp)),
        dono,
        C_JANELA,
        carimbo(CLASSE_JANELA, nome, &extra),
    )
}

/// Caixa da união de duas caixas (`None` é a primeira).
fn unir(acumulada: Option<[f64; 4]>, caixa: [f64; 4]) -> [f64; 4] {
    match acumulada {
        None => caixa,
        Some(a) => [
            a[0].min(caixa[0]),
            a[1].min(caixa[1]),
            a[2].max(caixa[2]),
            a[3].max(caixa[3]),
        ],
    }
}

/// Caixa, quantas entidades há e quantas não são só o título, de um conjunto de entidades de um corte. Cada item é
/// a entidade e se ela é o título (`CORTE <nome>`).
fn medir<'a>(
    entidades: impl Iterator<Item = (&'a EntityType, bool)>,
) -> (Option<[f64; 4]>, usize, usize) {
    let mut caixa: Option<[f64; 4]> = None;
    let mut total = 0usize;
    let mut alem_do_titulo = 0usize;
    for (ent, titulo) in entidades {
        total += 1;
        if let Some(c) = caixa_da_entidade(ent) {
            caixa = Some(unir(caixa, c));
        }
        if !titulo {
            alem_do_titulo += 1;
        }
    }
    (caixa, total, alem_do_titulo)
}

/// `true` se a entidade do desenho é o título do corte (texto com a classe do corte).
fn titulo_do_host(host: &dyn HostApi, ent: &EntityType) -> bool {
    matches!(ent, EntityType::Text(_))
        && host
            .read_record(ent.common().handle, APP_XDATA)
            .is_some_and(
                |r| matches!(r.values.first(), Some(XDataValue::String(c)) if c == CLASSE_CORTE),
            )
}

/// `true` se a entidade prevista (ainda fora do desenho) é o título do corte.
fn titulo_da_previsao(ent: &EntityType) -> bool {
    matches!(ent, EntityType::Text(_))
        && ent.common().extended_data.records().iter().any(|r| {
            r.application_name == APP_XDATA
                && matches!(r.values.first(), Some(XDataValue::String(c)) if c == CLASSE_CORTE)
        })
}

/// Medidas do corte `nome` no desenho: a caixa (`None` se não tem entidade com caixa), quantas entidades ele
/// tem e quantas não são só o título (`CORTE <nome>`, texto com a classe do corte, não a dos textos). Só conta o
/// que está no modelo: um corte que tenha ido para uma folha (desenho estragado) não existe aqui, e dá o erro
/// «não está no desenho» em vez de uma folha em branco.
fn medidas_do_corte(host: &dyn HostApi, nome: &str) -> (Option<[f64; 4]>, usize, usize) {
    let doc = host.document();
    let folhas: Vec<Handle> = doc
        .objects
        .values()
        .filter_map(|o| match o {
            ObjectType::Layout(l) if !l.name.eq_ignore_ascii_case("Model") => Some(l.block_record),
            _ => None,
        })
        .collect();
    let itens = doc
        .entities()
        .filter(|e| !folhas.contains(&e.common().owner_handle))
        .filter(|e| e_do_corte(host, e.common().handle, nome))
        .map(|e| (e, titulo_do_host(host, e)));
    medir(itens)
}

/// Base de um corte para a prancha: a inserção usada (gravada mais o deslocamento de quem o moveu sem refazer),
/// a caixa no desenho e a origem da caixa em (u, v). Corte sem entidade além do título é erro. Com refazer, a
/// caixa é a do que o refazer criaria (`prever_corte`); sem refazer, aviso se as entidades são de outra conta
/// (corte desatualizado).
fn base_do_corte(
    host: &dyn HostApi,
    corte: &CorteGravado,
    lista: &ListaDeFerros,
    pecas: &[aco_lista::concreto::PecaConcreto],
    refazer: bool,
    avisos: &mut Vec<String>,
) -> Result<CorteBase, String> {
    let nome = corte.nome.as_str();
    if refazer {
        let previsto = prever_corte(host, corte, lista, pecas)?;
        let itens = previsto
            .entidades
            .iter()
            .map(|e| (e, titulo_da_previsao(e)));
        let (caixa, _, alem_do_titulo) = medir(itens);
        let caixa = match caixa {
            Some(c) if alem_do_titulo > 0 => c,
            _ => {
                return Err(format!(
                    "o corte {nome} não está no desenho; rode TRS_ARMADURACORTEREFAZER"
                ));
            }
        };
        return Ok(CorteBase {
            corte: previsto.corte,
            caixa,
            origem: previsto.montagem.desenho.origem_caixa,
        });
    }
    let d = match deslocamento_do_corte(host, corte) {
        Deslocamento::Corte(d) => d,
        Deslocamento::Nenhum => [0.0, 0.0],
        Deslocamento::Desencontrado => {
            return Err(format!(
                "as barras do corte {nome} saíram do lugar de modos diferentes"
            ));
        }
    };
    let (caixa, total, alem_do_titulo) = medidas_do_corte(host, nome);
    let caixa = match caixa {
        Some(c) if alem_do_titulo > 0 => c,
        _ => {
            return Err(format!(
                "o corte {nome} não está no desenho; rode TRS_ARMADURACORTEREFAZER"
            ));
        }
    };
    let usado = CorteGravado {
        insercao: [corte.insercao[0] + d[0], corte.insercao[1] + d[1]],
        ..corte.clone()
    };
    let montagem = montar_com_concreto(&usado, lista, pecas)?;
    let esperadas = entidades_do_corte(
        nome,
        &montagem.desenho,
        &BTreeMap::new(),
        &montagem.larguras,
    )
    .len();
    if esperadas != total {
        avisos.push(format!(
            "o corte {nome} está desatualizado; rode TRS_ARMADURACORTEREFAZER"
        ));
    }
    Ok(CorteBase {
        corte: usado,
        caixa,
        origem: montagem.desenho.origem_caixa,
    })
}

/// Lista de nomes de corte das pranchas `alvos`, sem repetir, na ordem das pranchas.
fn nomes_dos_cortes(registro: &RegistroPranchas, alvos: &[String]) -> Vec<String> {
    let mut nomes: Vec<String> = Vec::new();
    for alvo in alvos {
        if let Some(p) = registro.pranchas.iter().find(|p| p.nome == *alvo) {
            for c in &p.cortes {
                if !nomes.contains(c) {
                    nomes.push(c.clone());
                }
            }
        }
    }
    nomes
}

/// Os cortes da prancha `nomes` (na ordem), com a janela movida dela.
pub(crate) fn cortes_da_prancha(
    bases: &[CorteBase],
    nomes: &[String],
    movidas: &BTreeMap<String, JanelaMovida>,
) -> Vec<CorteDaPrancha> {
    nomes
        .iter()
        .filter_map(|nome| bases.iter().find(|b| b.corte.nome == *nome))
        .map(|b| CorteDaPrancha {
            corte: b.corte.clone(),
            caixa_desenho: b.caixa,
            origem_caixa: b.origem,
            janela_movida: movidas.get(&b.corte.nome).copied(),
        })
        .collect()
}

/// Aço das pranchas de `registro` com os cortes e a lista dados.
fn aco_das_pranchas(
    registro: &RegistroPranchas,
    cortes: &[CorteGravado],
    lista: &ListaDeFerros,
) -> Result<AcoDasPranchas, String> {
    let (lista_de_pedidos, _avisos) = pedidos(registro, cortes, lista);
    distribuir_aco(lista, &lista_de_pedidos).map_err(|e| e.to_string())
}

/// `true` se o XDATA é desta prancha: classe de peça ou de viewport, versão 1 e o nome dela. Outra versão ou outro
/// nome é dado alheio.
fn e_xdata_da_prancha(r: &ExtendedDataRecord, nome: &str) -> bool {
    matches!(
        (r.values.first(), r.values.get(1), r.values.get(2)),
        (Some(XDataValue::String(classe)), Some(XDataValue::Integer16(VERSAO_XDATA)), Some(XDataValue::String(n)))
            if (classe == CLASSE_PRANCHA || classe == CLASSE_JANELA) && n == nome
    )
}

/// `true` se a entidade tem o XDATA desta prancha `nome`.
fn e_nossa(host: &dyn HostApi, handle: Handle, nome: &str) -> bool {
    host.read_record(handle, APP_XDATA)
        .is_some_and(|r| e_xdata_da_prancha(r, nome))
}

/// `true` se o layout de bloco `bloco` tem entidade que não é desta prancha: nem o viewport 1 da base (que
/// todo layout tem) nem a de nenhuma outra peça ou viewport da prancha (que conta como alheia).
fn tem_entidade_alheia(host: &dyn HostApi, bloco: Handle, nome: &str) -> bool {
    host.document().entities().any(|e| {
        let c = e.common();
        if c.owner_handle != bloco {
            return false;
        }
        if e_nossa(host, c.handle, nome) {
            return false;
        }
        !matches!(e, EntityType::Viewport(vp) if vp.id == 1)
    })
}

/// Layouts da família de folhas da prancha `prancha`: nome, índice (a partir de 0) e bloco.
fn layouts_da_familia(host: &dyn HostApi, prancha: &str) -> Vec<(String, usize, Handle)> {
    host.document()
        .objects
        .values()
        .filter_map(|obj| match obj {
            ObjectType::Layout(l) => {
                indice_da_folha(prancha, &l.name).map(|k| (l.name.clone(), k, l.block_record))
            }
            _ => None,
        })
        .collect()
}

/// Entidades desta prancha: dono é o bloco de um layout da família e o XDATA é o dela (B2). Um layout copiado
/// pelo usuário (`TRS-ARM-P1-01 COPIA`) não é da família, e as cópias das entidades nele não entram.
fn entidades_nossas(host: &dyn HostApi, nome: &str) -> Vec<Handle> {
    let blocos: Vec<Handle> = layouts_da_familia(host, nome)
        .into_iter()
        .map(|(_, _, b)| b)
        .collect();
    host.document()
        .entities()
        .filter(|e| {
            blocos.contains(&e.common().owner_handle) && e_nossa(host, e.common().handle, nome)
        })
        .map(|e| e.common().handle)
        .collect()
}

/// Dos blocos `blocos` (de layouts da família), os que têm entidade desta prancha.
fn blocos_com_nossas(host: &dyn HostApi, nome: &str, blocos: &[Handle]) -> Vec<Handle> {
    let mut saida: Vec<Handle> = Vec::new();
    for e in host.document().entities() {
        let dono = e.common().owner_handle;
        if blocos.contains(&dono)
            && !saida.contains(&dono)
            && e_nossa(host, e.common().handle, nome)
        {
            saida.push(dono);
        }
    }
    saida
}

/// Bloco do layout `nome` (sem diferença de maiúscula), se existe.
fn bloco_do_layout(host: &dyn HostApi, nome: &str) -> Option<Handle> {
    host.document().objects.values().find_map(|obj| match obj {
        ObjectType::Layout(l) if l.name.eq_ignore_ascii_case(nome) => Some(l.block_record),
        _ => None,
    })
}

/// `true` se existe layout com o nome (sem diferença de maiúscula).
fn layout_existe(host: &dyn HostApi, nome: &str) -> bool {
    bloco_do_layout(host, nome).is_some()
}

/// Primeira camada de `CAMADAS` travada no desenho, ou `None`. Lê a tabela de camadas uma vez.
fn camada_da_prancha_travada(host: &dyn HostApi) -> Option<String> {
    let doc = host.document();
    CAMADAS
        .iter()
        .find(|camada| {
            doc.layers
                .iter()
                .any(|l| l.flags.locked && l.name.eq_ignore_ascii_case(camada.nome))
        })
        .map(|camada| camada.nome.to_owned())
}

/// Folhas `k < n` que a prancha vai usar. Se a prancha já está gravada no registro atual, os layouts que existem
/// são reusados (o que é do usuário neles fica). Prancha nova com um layout de nome igual é recusada, sem mudar nada.
fn conferir_folhas_livres(
    host: &dyn HostApi,
    registro_atual: &RegistroPranchas,
    prancha: &str,
    folhas: usize,
) -> Result<(), String> {
    if registro_atual.pranchas.iter().any(|p| p.nome == prancha) {
        return Ok(());
    }
    for k in 0..folhas {
        let layout = nome_da_folha(prancha, k);
        if layout_existe(host, &layout) {
            return Err(format!(
                "já existe um layout {layout} que não é da prancha; apague ou renomeie o layout e rode de novo"
            ));
        }
    }
    Ok(())
}

/// Um viewport achado para um corte: a folha do layout onde ele está, a folha que o XDATA diz, o centro atual, o
/// desvio do centro gravado e a marca `movida`.
#[derive(Clone, Copy)]
struct Achado {
    folha: usize,
    folha_do_xdata: usize,
    centro: [f64; 2],
    desvio: f64,
    marcada: bool,
}

/// Viewports movidos pelo usuário da prancha `prancha`: corte → folha e centro atual. A folha é a do layout onde
/// o viewport está. Só entram os viewports desta prancha num layout da família. Um corte com mais de um viewport
/// (uma cópia do usuário, por exemplo) fica com o da folha que o XDATA diz; entre esses, o do centro gravado; e
/// depois, o de menor desvio. O aviso diz quantos havia. Um viewport conta como movido se a marca `movida` está no
/// XDATA, se o centro saiu do gravado por mais de 0,01 mm, ou se ele está numa folha que não é a do XDATA.
pub(crate) fn janelas_movidas(
    host: &dyn HostApi,
    prancha: &str,
) -> (BTreeMap<String, JanelaMovida>, Vec<String>) {
    let familia = layouts_da_familia(host, prancha);
    let mut achados: BTreeMap<String, Vec<Achado>> = BTreeMap::new();
    for ent in host.document().entities() {
        let EntityType::Viewport(vp) = ent else {
            continue;
        };
        let dono = ent.common().owner_handle;
        let Some(folha) = familia
            .iter()
            .find(|(_, _, b)| *b == dono)
            .map(|(_, k, _)| *k)
        else {
            continue;
        };
        let Some(r) = host.read_record(ent.common().handle, APP_XDATA) else {
            continue;
        };
        if !matches!(r.values.first(), Some(XDataValue::String(c)) if c == CLASSE_JANELA)
            || !e_xdata_da_prancha(r, prancha)
        {
            continue;
        }
        let (
            Some(XDataValue::String(corte)),
            Some(XDataValue::String(folha_x)),
            Some(XDataValue::String(x)),
            Some(XDataValue::String(y)),
        ) = (
            r.values.get(3),
            r.values.get(4),
            r.values.get(5),
            r.values.get(6),
        )
        else {
            continue;
        };
        let (Ok(folha_do_xdata), Ok(x), Ok(y)) =
            (folha_x.parse::<usize>(), x.parse::<f64>(), y.parse::<f64>())
        else {
            continue;
        };
        let centro = [vp.center.x, vp.center.y];
        let marcada = matches!(r.values.get(7), Some(XDataValue::String(m)) if m == MARCA_MOVIDA);
        let desvio = (centro[0] - x).hypot(centro[1] - y);
        achados.entry(corte.clone()).or_default().push(Achado {
            folha,
            folha_do_xdata,
            centro,
            desvio,
            marcada,
        });
    }
    let mut saida: BTreeMap<String, JanelaMovida> = BTreeMap::new();
    let mut avisos: Vec<String> = Vec::new();
    for (corte, lista) in achados {
        let total = lista.len();
        // Primeiro a folha do XDATA; entre elas, o que está no centro gravado; depois, o de menor desvio.
        let escolhido = lista.iter().copied().min_by(|a, b| {
            (a.folha != a.folha_do_xdata)
                .cmp(&(b.folha != b.folha_do_xdata))
                .then((a.desvio > TOL_MOVIDA_MM).cmp(&(b.desvio > TOL_MOVIDA_MM)))
                .then(a.desvio.partial_cmp(&b.desvio).unwrap_or(Ordering::Equal))
        });
        let Some(escolha) = escolhido else {
            continue;
        };
        if total > 1 {
            avisos.push(format!(
                "o corte {corte} tinha {total} janelas na prancha {prancha}; ficou uma"
            ));
        }
        let movida = escolha.marcada
            || escolha.desvio > TOL_MOVIDA_MM
            || escolha.folha != escolha.folha_do_xdata;
        if movida {
            saida.insert(
                corte,
                JanelaMovida {
                    folha: escolha.folha,
                    centro_mm: escolha.centro,
                },
            );
        }
    }
    (saida, avisos)
}

/// Garante as camadas de `CAMADAS` que faltam, com cor, espessura e plotagem. As que existem não mudam.
/// Lê os nomes que existem uma vez, antes do laço (cada `document()` depois de uma mudança custa uma cópia).
fn garantir_camadas(host: &mut dyn HostApi) {
    let existentes: HashSet<String> = host
        .document()
        .layers
        .iter()
        .map(|l| l.name.to_ascii_uppercase())
        .collect();
    for camada in CAMADAS.iter() {
        if !existentes.contains(&camada.nome.to_ascii_uppercase()) {
            host.add_layer(LayerConfig {
                name: camada.nome.into(),
                color: Some(Color::from_index(camada.cor)),
                lineweight: Some(LineWeight::from_value(camada.espessura)),
                plottable: Some(camada.plota),
                ..Default::default()
            });
        }
    }
}

/// Garante os três estilos de texto da prancha. Os que existem não mudam. Lê os nomes uma vez, como as camadas.
fn garantir_estilos(host: &mut dyn HostApi) -> Result<(), String> {
    let estilos: [(&str, &str, Option<f64>); 3] = [
        ("SELO-01", "GOTHIC.TTF", None),
        ("SELO-02", "GOTHICB.TTF", None),
        ("ARM-PRANCHA", "GOTHIC.TTF", Some(0.9)),
    ];
    let existentes: HashSet<String> = host
        .document()
        .text_styles
        .iter()
        .map(|s| s.name.to_ascii_uppercase())
        .collect();
    for (nome, fonte, largura) in estilos {
        if existentes.contains(&nome.to_ascii_uppercase()) {
            continue;
        }
        host.table_operation(TableOperation::TextStyleCreate {
            config: TextStyleConfig {
                name: nome.into(),
                height: Some(0.0),
                width_factor: largura,
                font_file: Some(fonte.into()),
                ..Default::default()
            },
        })
        .map_err(|e| format!("não criou o estilo de texto {nome}: {e}"))?;
    }
    Ok(())
}

/// Apaga as entidades desta prancha `nome` (ver `entidades_nossas`), em lotes. Devolve quantas.
fn apagar_nossas_entidades(host: &mut dyn HostApi, nome: &str) -> Result<usize, String> {
    let velhas = entidades_nossas(host, nome);
    for lote in velhas.chunks(LOTE) {
        let resultado = host.remove_entities(lote.to_vec());
        if resultado.len() != lote.len() || resultado.iter().any(|ok| !*ok) {
            return Err(format!(
                "não foi possível apagar as entidades da prancha {nome} (camada travada?)"
            ));
        }
    }
    Ok(velhas.len())
}

/// Cores de plotagem: as camadas de `CAMADAS` que plotam e as `ARM_CORTE_*` que existem, com cor que não é 7.
/// Devolve o nome e a cor de antes, para voltar. Lê a tabela de camadas uma vez.
fn camadas_para_preto(host: &dyn HostApi) -> Vec<(String, Color)> {
    let doc = host.document();
    let mut saida: Vec<(String, Color)> = Vec::new();
    for camada in CAMADAS.iter().filter(|c| c.plota) {
        if let Some(l) = doc
            .layers
            .iter()
            .find(|l| l.name.eq_ignore_ascii_case(camada.nome))
            && l.color.index() != Some(7)
        {
            saida.push((l.name.clone(), l.color));
        }
    }
    for l in doc.layers.iter() {
        let corte = l.name.to_ascii_uppercase().starts_with(PREFIXO_CORTE);
        let ja = saida.iter().any(|(n, _)| n.eq_ignore_ascii_case(&l.name));
        if corte && !ja && l.color.index() != Some(7) {
            saida.push((l.name.clone(), l.color));
        }
    }
    saida
}

/// Muda a cor de uma camada por `LayerModify`. O erro sai como texto.
fn pinta_camada(host: &mut dyn HostApi, nome: &str, cor: Color) -> Result<(), String> {
    host.table_operation(TableOperation::LayerModify {
        config: LayerConfig {
            name: nome.into(),
            color: Some(cor),
            ..Default::default()
        },
    })
    .map(|_| ())
}

/// Um PDF por prancha, ao lado do DWG: `<stem>-<slug>.pdf`. Com as camadas de plotagem em preto; as cores de
/// antes voltam sempre, também se o `-PUBLISH` falha. Devolve o erro (com todas as camadas que não voltaram) ou
/// `None`. Sem o desenho salvo, só avisa.
fn gerar_pdfs(
    host: &mut dyn HostApi,
    comando: &str,
    pdfs: &[(String, Vec<String>)],
) -> Option<String> {
    let Some(dwg) = caminho_do_desenho(host) else {
        host.push_info(&format!(
            "aviso: {comando}: o desenho ainda não foi salvo; as folhas foram criadas, mas o PDF não foi gerado (salve o desenho e rode de novo)"
        ));
        return None;
    };
    let antes = camadas_para_preto(host);
    let mut mudadas: Vec<(String, Color)> = Vec::new();
    let mut partes: Vec<String> = Vec::new();
    for (nome, cor) in &antes {
        match pinta_camada(host, nome, Color::Index(COR_PRETO as u8)) {
            Ok(()) => mudadas.push((nome.clone(), *cor)),
            Err(motivo) => {
                partes.push(format!(
                    "não mudou a cor da camada {nome}: {motivo}; o PDF não foi gerado"
                ));
                break;
            }
        }
    }
    if partes.is_empty() {
        for (prancha, nomes) in pdfs {
            if let Some(pdf) = caminho_pdf_prancha(&dwg, prancha) {
                gerar_pdf(host, comando, &pdf, nomes);
            }
        }
    }
    for (nome, cor) in &mudadas {
        if let Err(motivo) = pinta_camada(host, nome, *cor) {
            partes.push(format!("a cor da camada {nome} não voltou: {motivo}"));
        }
    }
    if partes.is_empty() {
        None
    } else {
        Some(partes.join("; "))
    }
}

/// `<pasta>/<stem>-<slug>.pdf` ao lado do DWG.
pub(crate) fn caminho_pdf_prancha(dwg: &Path, prancha: &str) -> Option<PathBuf> {
    let pasta = dwg.parent().filter(|p| !p.as_os_str().is_empty())?;
    let stem = dwg.file_stem()?.to_str()?;
    Some(pasta.join(format!("{stem}-{}.pdf", slug(prancha))))
}

/// Confere e calcula tudo que a execução precisa, sem mudar o desenho. Erro aqui não tem grupo nem `set_dirty`.
fn planejar(
    host: &dyn HostApi,
    registro_novo: &RegistroPranchas,
    alvos: &[String],
    refazer_cortes: bool,
) -> Result<Plano, String> {
    let registro_atual = ler_registro(host)?;
    for alvo in alvos {
        if !registro_novo.pranchas.iter().any(|p| p.nome == *alvo) {
            return Err(format!("a prancha {alvo} não existe"));
        }
    }
    let lista = ler_lista_completa(
        host,
        &format!(
            "nenhuma lista de armaduras no desenho; importe o IFC com {}",
            crate::armaduras::COMANDO_IFC
        ),
    )?;
    let (pecas, avisos_bim) = pecas_do_desenho(host)?;
    let mut avisos: Vec<String> = avisos_bim;
    let cortes_gravados = ler_cortes(host)?;
    let nomes_cortes = nomes_dos_cortes(registro_novo, alvos);
    let cortes_alvo: Vec<CorteGravado> = nomes_cortes
        .iter()
        .filter_map(|n| cortes_gravados.iter().find(|c| c.nome == *n).cloned())
        .collect();
    if let Some(camada) = camada_travada(host) {
        return Err(format!("camada {camada} travada; destrave e refaça"));
    }
    confere_desencontro(host, &cortes_alvo)?;
    if let Some(camada) = camada_da_prancha_travada(host) {
        return Err(format!("camada {camada} travada; destrave e refaça"));
    }
    // O aço não muda com a inserção do corte (o plano de corte só usa a geometria dele): vale o gravado agora.
    let aco_antes = aco_das_pranchas(&registro_atual, &cortes_gravados, &lista)?;
    let aco = aco_das_pranchas(registro_novo, &cortes_gravados, &lista)?;
    let mut bases: Vec<CorteBase> = Vec::new();
    for nome in &nomes_cortes {
        if let Some(corte) = cortes_gravados.iter().find(|c| c.nome == *nome) {
            bases.push(base_do_corte(
                host,
                corte,
                &lista,
                &pecas,
                refazer_cortes,
                &mut avisos,
            )?);
        }
    }
    let mut montadas: Vec<Montada> = Vec::new();
    for alvo in alvos {
        let Some((idx, prancha)) = registro_novo
            .pranchas
            .iter()
            .enumerate()
            .find(|(_, p)| p.nome == *alvo)
        else {
            return Err(format!("a prancha {alvo} não existe"));
        };
        let (mut movidas, avisos_movidas) = janelas_movidas(host, alvo);
        avisos.extend(avisos_movidas);
        let antes = registro_atual.pranchas.iter().find(|p| p.nome == *alvo);
        if let (Some(a), Some(n)) = (antes, registro_novo.pranchas.get(idx))
            && a.formato != n.formato
            && !movidas.is_empty()
        {
            avisos.push(format!(
                "prancha {alvo}: o formato mudou; as posições movidas dos viewports voltaram ao arranjo"
            ));
            movidas.clear();
        }
        let cortes_p = cortes_da_prancha(&bases, &prancha.cortes, &movidas);
        let montagem = montar_prancha(registro_novo, idx, &cortes_p, &lista, &aco, PERDA_PADRAO)?;
        conferir_folhas_livres(host, &registro_atual, alvo, montagem.folhas.len())?;
        avisos.extend(montagem.avisos.iter().cloned());
        montadas.push(Montada {
            prancha: prancha.clone(),
            montagem,
            movidas,
        });
    }
    Ok(Plano {
        avisos,
        lista,
        pecas,
        refazer_cortes,
        cortes_alvo,
        registro_novo: registro_novo.clone(),
        montadas,
        aco,
        aco_antes,
    })
}

/// Desenha as pranchas `alvos` de `registro_novo`. Planeja antes; depois, tudo no grupo de desfazer.
/// Mensagens: avisos, o que mudou em outras pranchas, o que sobra, uma linha por prancha e o erro do PDF.
pub(crate) fn executar_pranchas(
    host: &mut dyn HostApi,
    comando: &str,
    registro_novo: &RegistroPranchas,
    alvos: &[String],
    refazer_cortes: bool,
    pdf: bool,
) {
    let plano = match planejar(host, registro_novo, alvos, refazer_cortes) {
        Ok(p) => p,
        Err(motivo) => {
            host.push_error(&format!("{comando}: {motivo}"));
            return;
        }
    };
    let mut avisos: Vec<String> = plano.avisos.clone();
    let mut mudou = false;
    host.begin_undo_group(ROTULO_DESFAZER);
    let feito = desenhar(host, comando, &plano, pdf, &mut mudou, &mut avisos);
    host.end_undo_group();
    if mudou {
        host.set_dirty();
    }
    imprimir_avisos(host, &avisos);
    match feito {
        Err(motivo) => {
            let sufixo = if mudou {
                "; desfaça com U para voltar"
            } else {
                ""
            };
            host.push_error(&format!("{comando}: {motivo}{sufixo}"));
        }
        Ok(saida) => {
            let outras = outras_que_mudam(&plano.aco_antes, &saida.aco, alvos);
            if !outras.is_empty() {
                host.push_info(&format!(
                    "aviso: {}; rode TRS_ARMADURAPRANCHAREFAZER",
                    texto_mudaram(&outras)
                ));
            }
            // Todos os avisos de aço de `distribuir_aco` (I10): a quantidade ajustada, o conjunto e a posição de fora.
            imprimir_avisos(host, &saida.aco.avisos);
            let verbo = if comando.eq_ignore_ascii_case(crate::prancha_comando::COMANDO_REFAZER) {
                "refeita"
            } else {
                "desenhada"
            };
            for (nome, folhas, cortes) in &saida.linhas {
                host.push_info(&format!(
                    "{comando}: prancha {nome} {verbo}: {folhas} folha(s), {cortes} corte(s)"
                ));
            }
            if let Some(erro) = saida.erro_pdf {
                host.push_error(&format!("{comando}: {erro}"));
            }
        }
    }
}

/// O que muda o desenho, a partir do plano: refazer dos cortes, registro, camadas e estilos, folhas de cada prancha
/// e PDF. `mudou` vira verdadeiro logo antes de cada refazer de corte e, sem refazer, logo depois da gravação do
/// registro (é ele que põe «desfaça com U» na mensagem de erro).
fn desenhar(
    host: &mut dyn HostApi,
    comando: &str,
    plano: &Plano,
    pdf: bool,
    mudou: &mut bool,
    avisos: &mut Vec<String>,
) -> Result<Saida, String> {
    if plano.refazer_cortes {
        // Antes de cada refazer: o plano já conferiu as mesmas condições dele (camadas, barras, conta).
        for corte in &plano.cortes_alvo {
            *mudou = true;
            refazer_um_com_concreto(host, corte, &plano.lista, &plano.pecas)?;
        }
    }
    gravar_registro(host, &plano.registro_novo)?;
    // Só depois da primeira gravação que deu certo: se ela falha, nada mudou e «desfaça com U» não cabe.
    *mudou = true;
    garantir_camadas(host);
    garantir_estilos(host)?;

    let mut linhas: Vec<(String, usize, usize)> = Vec::new();
    let mut pdfs: Vec<(String, Vec<String>)> = Vec::new();
    for m in &plano.montadas {
        let nome = m.prancha.nome.as_str();
        let folhas = &m.montagem.folhas;
        let n = folhas.len();
        // Antes de apagar: quais layouts da família têm desenho nosso (só eles saem, se sobrarem).
        let familia = layouts_da_familia(host, nome);
        let blocos: Vec<Handle> = familia.iter().map(|(_, _, b)| *b).collect();
        let com_nossas = blocos_com_nossas(host, nome, &blocos);
        apagar_nossas_entidades(host, nome)?;
        let mut nomes_layouts: Vec<String> = Vec::new();
        for (k, folha) in folhas.iter().enumerate() {
            let layout = nome_da_folha(nome, k);
            let bloco = match familia.iter().find(|(_, kk, _)| *kk == k) {
                Some((_, _, bloco)) => *bloco,
                None => {
                    host.table_operation(TableOperation::LayoutCreate {
                        name: layout.clone(),
                    })
                    .map_err(|e| format!("não criou a folha {layout}: {e}"))?;
                    bloco_do_layout(host, &layout)
                        .ok_or_else(|| format!("a folha {layout} não tem bloco"))?
                }
            };
            host.table_operation(TableOperation::LayoutSetPage {
                name: layout.clone(),
                paper_size: Some(papel(m.prancha.formato)),
                rotation: Some(0),
                scale: Some([1.0, 1.0]),
            })
            .map_err(|e| format!("não ajustou a página da folha {layout}: {e}"))?;
            let mut entidades: Vec<EntityType> = folha
                .pecas
                .iter()
                .map(|p| peca_em_entidade(p, bloco, nome))
                .collect();
            for j in &folha.janelas {
                entidades.push(janela_em_entidade(
                    j,
                    bloco,
                    nome,
                    k,
                    m.movidas.contains_key(&j.corte),
                ));
            }
            let total = entidades.len();
            let criadas = criar_em_lotes(host, entidades);
            if criadas != total {
                return Err(format!(
                    "o desenho recusou {} de {} entidades da folha {layout}",
                    total.saturating_sub(criadas),
                    total
                ));
            }
            nomes_layouts.push(layout);
        }
        // Folha que sobrou com desenho nosso: sai (sem o nosso), se não tem desenho do usuário; senão fica e avisa.
        // Folha que sobrou sem nada nosso: fica como está, sem aviso.
        for (layout, k, bloco) in &familia {
            if *k < n || !com_nossas.contains(bloco) {
                continue;
            }
            if tem_entidade_alheia(host, *bloco, nome) {
                avisos.push(format!(
                    "a folha {layout} não é mais usada, mas tem desenhos seus; apague à mão"
                ));
            } else {
                host.table_operation(TableOperation::LayoutDelete {
                    name: layout.clone(),
                })
                .map_err(|e| format!("não apagou a folha {layout}: {e}"))?;
                avisos.push(format!("a folha {layout} saiu: não é mais usada"));
            }
        }
        let cortes_com_folha = folhas
            .iter()
            .flat_map(|f| f.janelas.iter().map(|j| j.corte.clone()))
            .collect::<BTreeSet<String>>()
            .len();
        linhas.push((nome.to_owned(), n, cortes_com_folha));
        pdfs.push((nome.to_owned(), nomes_layouts));
    }

    let erro_pdf = if pdf {
        gerar_pdfs(host, comando, &pdfs)
    } else {
        None
    };
    Ok(Saida {
        linhas,
        aco: plano.aco.clone(),
        erro_pdf,
    })
}

/// «a prancha P2 mudou» ou «as pranchas P2, P3 mudaram».
fn texto_mudaram(nomes: &[String]) -> String {
    if nomes.len() == 1 {
        format!("a prancha {} mudou", nomes.join(", "))
    } else {
        format!("as pranchas {} mudaram", nomes.join(", "))
    }
}

/// Mensagens de aviso sem repetição, com o prefixo `aviso: `.
fn imprimir_avisos(host: &mut dyn HostApi, avisos: &[String]) {
    let mut vistos: BTreeSet<&str> = BTreeSet::new();
    for aviso in avisos {
        if vistos.insert(aviso.as_str()) {
            host.push_info(&format!("aviso: {aviso}"));
        }
    }
}

/// Apaga a prancha `nome`: tira do registro, apaga as entidades dela e os layouts sem desenho do usuário.
/// Os cortes ficam. Um grupo só. Camada da prancha travada recusa antes do grupo (I1).
pub(crate) fn apagar_prancha(host: &mut dyn HostApi, comando: &str, nome: &str) {
    let registro = match ler_registro(host) {
        Ok(r) => r,
        Err(motivo) => {
            host.push_error(&format!("{comando}: {motivo}"));
            return;
        }
    };
    let Some(idx) = registro.pranchas.iter().position(|p| p.nome == nome) else {
        host.push_error(&format!("{comando}: a prancha {nome} não existe"));
        return;
    };
    if let Some(camada) = camada_da_prancha_travada(host) {
        host.push_error(&format!(
            "{comando}: camada {camada} travada; destrave e refaça"
        ));
        return;
    }
    let mut novo = registro.clone();
    novo.pranchas.remove(idx);
    let mut avisos: Vec<String> = Vec::new();
    let outras = match outras_da_exclusao(host, &registro, &novo, nome) {
        Ok(v) => v,
        Err(motivo) => {
            avisos.push(format!(
                "não deu para conferir as outras pranchas: {motivo}"
            ));
            Vec::new()
        }
    };
    let mut mudou = false;
    host.begin_undo_group(ROTULO_DESFAZER);
    let feito = apagar_no_desenho(host, nome, &novo, &mut mudou);
    host.end_undo_group();
    if mudou {
        host.set_dirty();
    }
    match feito {
        Err(motivo) => {
            imprimir_avisos(host, &avisos);
            let sufixo = if mudou {
                "; desfaça com U para voltar"
            } else {
                ""
            };
            host.push_error(&format!("{comando}: {motivo}{sufixo}"));
        }
        Ok(do_desenho) => {
            avisos.extend(do_desenho);
            imprimir_avisos(host, &avisos);
            if !outras.is_empty() {
                host.push_info(&format!(
                    "aviso: {}; rode TRS_ARMADURAPRANCHAREFAZER",
                    texto_mudaram(&outras)
                ));
            }
            host.push_info(&format!(
                "{comando}: prancha {nome} apagada; as folhas somem e os cortes ficam"
            ));
        }
    }
}

/// As outras pranchas cujo aço muda com a exclusão de `nome`. Erro se a lista ou os cortes não se leem.
fn outras_da_exclusao(
    host: &dyn HostApi,
    antes: &RegistroPranchas,
    depois: &RegistroPranchas,
    nome: &str,
) -> Result<Vec<String>, String> {
    let lista = ler_lista_completa(host, crate::armaduras::COMANDO_IFC)?;
    let cortes = ler_cortes(host)?;
    let a = aco_das_pranchas(antes, &cortes, &lista)?;
    let d = aco_das_pranchas(depois, &cortes, &lista)?;
    Ok(outras_que_mudam(&a, &d, &[nome.to_owned()]))
}

/// Corpo de `apagar_prancha` com o grupo aberto. Devolve os avisos do desenho.
fn apagar_no_desenho(
    host: &mut dyn HostApi,
    nome: &str,
    novo: &RegistroPranchas,
    mudou: &mut bool,
) -> Result<Vec<String>, String> {
    *mudou = true;
    apagar_nossas_entidades(host, nome)?;
    let mut avisos: Vec<String> = Vec::new();
    for (layout, _, bloco) in layouts_da_familia(host, nome) {
        if tem_entidade_alheia(host, bloco, nome) {
            avisos.push(format!(
                "a folha {layout} não é mais usada, mas tem desenhos seus; apague à mão"
            ));
        } else {
            host.table_operation(TableOperation::LayoutDelete {
                name: layout.clone(),
            })
            .map_err(|e| format!("não apagou a folha {layout}: {e}"))?;
        }
    }
    gravar_registro(host, novo)?;
    Ok(avisos)
}

#[cfg(test)]
pub(crate) mod testes;

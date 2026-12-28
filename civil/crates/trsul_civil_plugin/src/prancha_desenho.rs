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
use aco_lista::concreto::PecaConcreto;
use aco_lista::cortes_da_peca::PlanoProposto;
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
use crate::armadura_corte::{
    CLASSE_CORTE, CorteGravado, entidades_do_corte, montar_com_concreto, seis_casas,
};
use crate::armadura_corte_comando::{
    Deslocamento, camada_travada, confere_desencontro, deslocamento_do_corte, e_do_corte,
    gravar_cortes, insercao_e_movidas, ler_cortes, prever_corte, refazer_um_com_concreto,
};
use crate::armar_dwg::OrigemPeca;
use crate::bim::id_do_carimbo_bim;
use crate::canal_escrita::APP_XDATA;
use crate::conjunto_dwg::ler_lista_completa;
use crate::csv_saida::caminho_do_desenho;
use crate::prancha_montar::{
    CorteComOpcoes, CorteDaPrancha, JanelaDaFolha, JanelaMovida, OpcaoDoCorte, PranchaMontada,
    caixa_da_entidade, escolher_folha_com, montar_prancha_com, outras_que_mudam, pedidos_com_pecas,
};
use crate::prancha_peca::{
    ESCALAS, Leitura, Modelo, PecaArmada, caixa_do_ponto, canto_da_peca, canto_livre,
    conjuntos_da_peca, corte_gravado, cortes_propostos, gravada_de, nome_do_corte,
    opcoes_do_corte_movidas, por_em_fila, vertices_do_solido,
};
use crate::prancha_registro::{
    PecaDaPrancha, PranchaGravada, RegistroPranchas, gravar_registro, indice_da_folha,
    ler_registro, nome_da_folha, slug,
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
/// Um corte com o que `montar_prancha_com` precisa, sem a janela movida (que é de cada prancha).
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
    /// Cortes a refazer no desenho (todos com «refazer os cortes», senão os novos e os de peça trocados).
    cortes_alvo: Vec<CorteGravado>,
    /// Lista única de cortes depois do pedido (gravados, novos e trocados): o que o registro de cortes guarda.
    cortes_mesclados: Vec<CorteGravado>,
    cortes_mudaram: bool,
    registro_novo: RegistroPranchas,
    montadas: Vec<Montada>,
    aco: AcoDasPranchas,
    aco_antes: AcoDasPranchas,
}

/// Saída de `desenhar`: as folhas de cada prancha, o aço depois e o erro do PDF (as folhas já estão prontas).
struct Saida {
    /// Prancha, folhas, cortes com folha e formato de cada prancha desenhada.
    linhas: Vec<(String, usize, usize, FormatoFolha)>,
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
pub(crate) fn unir(acumulada: Option<[f64; 4]>, caixa: [f64; 4]) -> [f64; 4] {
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
pub(crate) fn medir<'a>(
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
pub(crate) fn medidas_do_corte(host: &dyn HostApi, nome: &str) -> (Option<[f64; 4]>, usize, usize) {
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

/// Mensagem do corte que não está no desenho (sem barra nem concreto que o desenhe).
fn sem_desenho(nome: &str) -> String {
    format!("o corte {nome} não está no desenho; rode TRS_ARMADURACORTEREFAZER")
}

/// Por que a prancha de peça `alvo` não se desenha: a peça não está mais armada e um dos cortes dela sai vazio. `None`
/// se a prancha pode ser refeita.
#[allow(clippy::too_many_arguments)]
fn sem_peca_no_desenho(
    host: &dyn HostApi,
    leitura: &Leitura,
    registro: &RegistroPranchas,
    alvo: &str,
    lista: &ListaDeFerros,
    pecas: &[aco_lista::concreto::PecaConcreto],
    refazer: bool,
    cortes: &[CorteGravado],
) -> Result<Option<String>, String> {
    let Some(prancha) = registro.pranchas.iter().find(|p| p.nome == alvo) else {
        return Ok(None);
    };
    let Some(gravada) = &prancha.peca else {
        return Ok(None);
    };
    if leitura.peca_gravada(gravada)?.is_some() {
        return Ok(None);
    }
    let vazio = prancha
        .cortes
        .iter()
        .filter_map(|n| cortes.iter().find(|c| c.nome == *n))
        .any(|corte| {
            base_do_corte(host, corte, lista, pecas, refazer, &mut Vec::new())
                .err()
                .is_some_and(|motivo| motivo == sem_desenho(&corte.nome))
        });
    Ok(vazio.then(|| {
        format!(
            "a peça {} não está mais no desenho; apague a prancha {} com {}",
            nome_para_aviso(gravada),
            prancha.nome,
            crate::prancha_comando::COMANDO_APAGAR
        )
    }))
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
                return Err(sem_desenho(nome));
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
            return Err(sem_desenho(nome));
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

/// Ponto ou vetor do acadrust em `[x, y, z]`.
fn v3_plano(v: ocs_plugin_api::host::document::types::Vector3) -> [f64; 3] {
    [v.x, v.y, v.z]
}

/// Folga (1 mm, em m) do aviso de outro desenho na área de um corte: a entidade tem de entrar mais que isto na caixa.
const FOLGA_AREA_AVISO_M: f64 = 0.001;

/// Caixa em planta de uma entidade para o aviso de área: a de `caixa_da_entidade_inteira` (linha de espessura zero
/// conta). Sólido 3D sem caixa (o acadrust a zera) vale pelos vértices da peça BIM dele, achada pelo carimbo `TRSBIM`;
/// sem peça com esse id, não há caixa e não se avisa.
#[cfg(test)]
fn caixa_para_aviso(
    host: &dyn HostApi,
    ent: &EntityType,
    pecas: &[PecaConcreto],
) -> Option<[f64; 4]> {
    caixa_para_aviso_com(host, &Modelo::new(host.document()), ent, pecas)
}

/// Caixa de uma entidade para o aviso de área (ver [`Modelo::caixa`]); sólido sem caixa, pela peça BIM dele.
fn caixa_para_aviso_com(
    host: &dyn HostApi,
    modelo: &Modelo,
    ent: &EntityType,
    pecas: &[PecaConcreto],
) -> Option<[f64; 4]> {
    // Bloco sem desenho (definição vazia) não tem caixa para o aviso: o ponto de inserção não conta (m7).
    if let EntityType::Insert(ins) = ent {
        return modelo.caixa_de_desenho(ins);
    }
    if let Some(caixa) = modelo.caixa(ent) {
        return Some(caixa);
    }
    if !matches!(ent, EntityType::Solid3D(_)) {
        return None;
    }
    let id = id_do_carimbo_bim(host, ent.common().handle)?;
    let peca = pecas.iter().find(|p| p.id == id)?;
    peca.solidos
        .iter()
        .flat_map(vertices_do_solido)
        .filter_map(caixa_do_ponto)
        .fold(None, |acumulada, caixa| Some(unir(acumulada, caixa)))
}

/// `true` se a reta (ou a semirreta, a partir de `base`, se `semirreta`) em planta cruza a caixa `[x0, y0, x1, y1]`
/// (interseção de reta com retângulo, por recorte de Liang-Barsky), com a mesma folga de 1 mm da área do corte: quem
/// só toca a faixa da borda não conta. Linha de construção (XLINE) e raio (RAY) vão até o infinito: a caixa delas não
/// serve para o aviso de área (m7).
pub(crate) fn reta_cruza_caixa(
    base: [f64; 3],
    direcao: [f64; 3],
    semirreta: bool,
    caixa: [f64; 4],
) -> bool {
    let [x0, y0, x1, y1] = caixa;
    let (x0, y0) = (x0 + FOLGA_AREA_AVISO_M, y0 + FOLGA_AREA_AVISO_M);
    let (x1, y1) = (x1 - FOLGA_AREA_AVISO_M, y1 - FOLGA_AREA_AVISO_M);
    let mut t0 = if semirreta { 0.0 } else { f64::NEG_INFINITY };
    let mut t1 = f64::INFINITY;
    for (p, d, lo, hi) in [(base[0], direcao[0], x0, x1), (base[1], direcao[1], y0, y1)] {
        if d.abs() < 1e-12 {
            if p < lo || p > hi {
                return false;
            }
            continue;
        }
        let (ta, tb) = ((lo - p) / d, (hi - p) / d);
        let (ta, tb) = if ta <= tb { (ta, tb) } else { (tb, ta) };
        t0 = t0.max(ta);
        t1 = t1.min(tb);
    }
    t0 <= t1
}

/// `true` se a caixa `ent` entra na caixa do corte mais de 1 mm em x e em y. Eixo em que `ent` não tem espessura (uma
/// linha): basta a coordenada cair na caixa do corte encolhida 1 mm de cada lado.
fn entra_na_area(ent: [f64; 4], corte: [f64; 4]) -> bool {
    let eixo = |a0: f64, a1: f64, c0: f64, c1: f64| {
        if a1 > a0 {
            a1.min(c1) - a0.max(c0) > FOLGA_AREA_AVISO_M
        } else {
            a0 >= c0 + FOLGA_AREA_AVISO_M && a0 <= c1 - FOLGA_AREA_AVISO_M
        }
    };
    eixo(ent[0], ent[2], corte[0], corte[2]) && eixo(ent[1], ent[3], corte[1], corte[3])
}

/// Aviso «há outro desenho na área do corte X; ele sai na prancha», uma vez por corte. Uma passada pelas entidades do
/// Model (ver [`Modelo`]): sai o que é das folhas de papel, o que é do próprio corte e o que está em camada desligada
/// ou congelada. Camada que não está na tabela conta como ligada. Os cortes novos da prancha ainda não estão no
/// desenho, então não se avisam entre si.
fn avisa_desenho_na_area(
    host: &dyn HostApi,
    cortes: &[CorteBase],
    pecas: &[PecaConcreto],
    avisos: &mut Vec<String>,
) {
    if cortes.is_empty() {
        return;
    }
    let doc = host.document();
    let modelo = Modelo::new(doc);
    let desligadas: BTreeSet<String> = doc
        .layers
        .iter()
        .filter(|c| c.flags.off || c.flags.frozen)
        .map(|c| c.name.to_ascii_lowercase())
        .collect();
    let mut avisados = vec![false; cortes.len()];
    for ent in modelo.entidades() {
        // Entidade invisível não se desenha, e não avisa (m7).
        if ent.common().invisible || desligadas.contains(&ent.common().layer.to_ascii_lowercase()) {
            continue;
        }
        let infinita = match ent {
            EntityType::XLine(x) => Some((v3_plano(x.base_point), v3_plano(x.direction), false)),
            EntityType::Ray(r) => Some((v3_plano(r.base_point), v3_plano(r.direction), true)),
            _ => None,
        };
        let caixa = match infinita {
            Some(_) => None,
            None => caixa_para_aviso_com(host, &modelo, ent, pecas),
        };
        if infinita.is_none() && caixa.is_none() {
            continue;
        }
        for (corte, avisado) in cortes.iter().zip(avisados.iter_mut()) {
            let entra = match (infinita, caixa) {
                (Some((base, direcao, semirreta)), _) => {
                    reta_cruza_caixa(base, direcao, semirreta, corte.caixa)
                }
                (None, Some(caixa)) => entra_na_area(caixa, corte.caixa),
                (None, None) => false,
            };
            if *avisado || !entra || e_do_corte(host, ent.common().handle, &corte.corte.nome) {
                continue;
            }
            *avisado = true;
            avisos.push(format!(
                "há outro desenho na área do corte {}; ele sai na prancha",
                corte.corte.nome
            ));
        }
    }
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
    da_peca: &BTreeMap<String, Vec<usize>>,
) -> Result<AcoDasPranchas, String> {
    let (lista_de_pedidos, _avisos) = pedidos_com_pecas(registro, cortes, lista, da_peca);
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

/// Pedido de desenhar pranchas: o registro com os campos novos, as pranchas alvo, as opções da janela e, se for a
/// prancha nova de uma peça, a peça (7D2b).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PedidoDesenho {
    pub registro: RegistroPranchas,
    pub alvos: Vec<String>,
    pub refazer_cortes: bool,
    pub pdf: bool,
    /// Pranchas com formato «Automático»: o desenho escolhe a menor folha que serve.
    pub automatico: Vec<String>,
    /// Prancha nova de uma peça armada: os cortes automáticos dela entram no desenho.
    pub nova: Option<NovaPeca>,
}

/// Prancha nova de uma peça: a prancha (já no registro), a peça e a escala (`None` = Automática).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct NovaPeca {
    pub prancha: String,
    pub peca: PecaArmada,
    pub escala: Option<f64>,
}

/// Formatos que o «Automático» tenta, do menor para o maior.
const FORMATOS_AUTOMATICOS: [FormatoFolha; 3] =
    [FormatoFolha::A3, FormatoFolha::A2, FormatoFolha::A1];

/// Texto do formato na mensagem final.
fn texto_formato(formato: FormatoFolha) -> &'static str {
    match formato {
        FormatoFolha::A1 => "A1",
        FormatoFolha::A2 => "A2",
        FormatoFolha::A3 => "A3",
    }
}

/// Conjuntos de cada prancha de peça do registro: os índices (na lista) das barras da peça dela. Peça que não está
/// mais armada conta vazio, e sai como aviso se `avisos` é dado.
///
/// Peça ilegível e erro de leitura saem como erro (o comando para antes de mudar o desenho). Peça que mudou desde a
/// armação, ou que não está mais armada, sai como aviso.
///
/// # Errors
/// Registro de conjuntos ilegível; armação de peça ilegível; leitura do concreto que falhou.
pub(crate) fn mapa_das_pecas_com(
    leitura: &Leitura,
    registro: &RegistroPranchas,
    lista: &ListaDeFerros,
    alvos: &[String],
    avisos: &mut Vec<String>,
) -> Result<BTreeMap<String, Vec<usize>>, String> {
    let conjuntos = leitura.conjuntos()?;
    let mut mapa = BTreeMap::new();
    for prancha in &registro.pranchas {
        let Some(gravada) = &prancha.peca else {
            continue;
        };
        // Avisos só das pranchas do pedido (I2); o aço de todas sai igual.
        let do_pedido = alvos.contains(&prancha.nome);
        let indices = match leitura.peca_gravada(gravada)? {
            Some(peca) => {
                if do_pedido {
                    avisos.extend(aviso_da_peca(&peca, &prancha.nome));
                }
                conjuntos_da_peca(conjuntos, lista, &peca.dados)
            }
            None => {
                if do_pedido {
                    avisos.push(format!(
                        "a peça {} não está mais armada; a prancha {} ficou sem aço",
                        nome_para_aviso(gravada),
                        prancha.nome
                    ));
                }
                Vec::new()
            }
        };
        mapa.insert(prancha.nome.clone(), indices);
    }
    Ok(mapa)
}

/// Aviso de que a prancha passou a seguir a peça de hoje (a armação dela tem outra forma). `peca` tem de vir
/// da gravada de antes do refazer: a gravada nova já é a de hoje, e não diz que mudou.
fn aviso_de_seguir(peca: &PecaArmada, prancha: &str) -> Option<String> {
    peca.seguiu_mudanca.then(|| {
        format!(
            "a prancha {prancha} passou a seguir a peça {} de hoje (a peça mudou no modelo)",
            nome_para_aviso(&gravada_de(peca))
        )
    })
}

/// Avisos de uma peça que a prancha segue (I2): a peça mudou desde a armação (com o nome e a prancha), ou a prancha
/// passou a seguir a peça de hoje (a armação dela tem outra forma).
fn aviso_da_peca(peca: &PecaArmada, prancha: &str) -> Vec<String> {
    let mut saida = Vec::new();
    if peca.aviso.is_some() {
        saida.push(format!(
            "a peça {} mudou desde a armação (prancha {prancha}); rode TRS_ARMAR nela",
            nome_para_aviso(&gravada_de(peca))
        ));
    }
    saida.extend(aviso_de_seguir(peca, prancha));
    saida
}

/// [`mapa_das_pecas_com`] com uma leitura nova e sem erro (um erro vira mapa vazio); todas as pranchas são do pedido.
#[cfg(test)]
pub(crate) fn mapa_das_pecas(
    host: &dyn HostApi,
    registro: &RegistroPranchas,
    lista: &ListaDeFerros,
    avisos: &mut Vec<String>,
) -> BTreeMap<String, Vec<usize>> {
    let todas: Vec<String> = registro.pranchas.iter().map(|p| p.nome.clone()).collect();
    mapa_das_pecas_com(&Leitura::new(host), registro, lista, &todas, avisos).unwrap_or_default()
}

/// Lista de aço para o plano. Sem lista nenhuma (saiu a última armação) e com alguma prancha de peça, a lista é vazia:
/// a prancha de peça sai com o aviso de que ficou sem aço, em vez de o refazer parar. Sem peça, a falta de lista é o
/// erro de sempre.
fn lista_do_plano(
    host: &dyn HostApi,
    registro: &RegistroPranchas,
) -> Result<ListaDeFerros, String> {
    let com_peca = registro.pranchas.iter().any(|p| p.peca.is_some());
    let sem_armacao = crate::conjunto_dwg::lista_do_desenho(host)?.is_none()
        && crate::conjunto_dwg::ler_registro(host)?
            .conjuntos
            .is_empty();
    if com_peca && sem_armacao {
        return Ok(ListaDeFerros::default());
    }
    ler_lista_completa(
        host,
        &format!(
            "nenhuma lista de armaduras no desenho; importe o IFC com {}",
            crate::armaduras::COMANDO_IFC
        ),
    )
}

/// Nome da peça gravada para as mensagens: o nome gravado; sem ele (a peça BIM não tem `_nome`), o id BIM ou o texto
/// do IFC; e, por último, o número da armação.
pub(crate) fn nome_para_aviso(gravada: &PecaDaPrancha) -> String {
    if !gravada.nome.trim().is_empty() {
        return gravada.nome.clone();
    }
    match &gravada.origem {
        OrigemPeca::Bim(id) => id.clone(),
        OrigemPeca::Ifc(texto) if !texto.trim().is_empty() => texto.clone(),
        OrigemPeca::Ifc(_) => format!("nº {}", gravada.armacao),
    }
}

/// Troca o plano de um corte pelo proposto, guardando inserção, escala e estilo (são do desenho, não da peça).
fn trocar_plano(antigo: &CorteGravado, plano: &PlanoProposto) -> CorteGravado {
    CorteGravado {
        escala: antigo.escala,
        estilo: antigo.estilo,
        insercao: antigo.insercao,
        ..corte_gravado(antigo.nome.clone(), plano, antigo.escala, antigo.insercao)
    }
}

/// Escala de um corte para a escolha: a opção que casa com `escala` (a escala é inteira, 1:20 a 1:100).
fn caixa_da_escala(corte: &CorteComOpcoes, escala: f64) -> Option<[f64; 4]> {
    corte
        .opcoes
        .iter()
        .find(|o| (o.escala - escala).abs() < 0.5)
        .map(|o| o.caixa_desenho)
}

/// Confere e calcula tudo que a execução precisa, sem mudar o desenho. Erro aqui não tem grupo nem `set_dirty`.
///
/// Ordem: pranchas alvo; cortes automáticos da peça nova (ou sua troca, no REFAZER de peça); cortes desenhados; aço
/// (com as contas das pranchas de peça); escolha de folha e escala das pranchas «Automático» e da prancha nova; e a
/// montagem de cada alvo.
fn planejar(host: &dyn HostApi, pedido: &PedidoDesenho) -> Result<Plano, String> {
    let registro_atual = ler_registro(host)?;
    let mut registro_novo = pedido.registro.clone();
    let alvos = pedido.alvos.as_slice();
    for alvo in alvos {
        if !registro_novo.pranchas.iter().any(|p| p.nome == *alvo) {
            return Err(format!("a prancha {alvo} não existe"));
        }
    }
    let lista = lista_do_plano(host, &registro_novo)?;
    let (pecas, avisos_bim) = pecas_do_desenho(host)?;
    let mut avisos: Vec<String> = avisos_bim;
    let gravados = ler_cortes(host)?;
    let mut mesclados: Vec<CorteGravado> = gravados.clone();
    // Cortes que entram no desenho mesmo sem «refazer os cortes»: os novos e os de peça cujo plano mudou.
    let mut trocados: Vec<String> = Vec::new();
    if let Some(camada) = camada_travada(host) {
        return Err(format!("camada {camada} travada; destrave e refaça"));
    }
    let leitura = Leitura::new(host);
    let reg_conj = leitura.conjuntos()?;
    // I3: prancha de peça que não está mais armada e cujos cortes saem vazios: em «Todas», pula com aviso e refaz as
    // outras; sozinha, é o erro, sem mudar nada.
    let mut vivas: Vec<String> = Vec::new();
    let mut mortas: Vec<String> = Vec::new();
    for alvo in alvos {
        match sem_peca_no_desenho(
            host,
            &leitura,
            &registro_novo,
            alvo,
            &lista,
            &pecas,
            pedido.refazer_cortes,
            &mesclados,
        )? {
            None => vivas.push(alvo.clone()),
            Some(frase) => mortas.push(frase),
        }
    }
    if vivas.is_empty() && !mortas.is_empty() {
        return Err(mortas.join("; "));
    }
    avisos.extend(mortas);
    let alvos: &[String] = &vivas;
    // Peça achada agora: o registro novo guarda a armação, a origem e o nome atuais dela (renumeração do IFC,
    // TRS_ARMAR de novo na peça). Peça que não está mais armada fica como está (o aviso sai no laço abaixo).
    for alvo in alvos {
        let Some(gravada) = registro_novo
            .pranchas
            .iter()
            .find(|p| p.nome == *alvo)
            .and_then(|p| p.peca.clone())
        else {
            continue;
        };
        let Some(peca) = leitura.peca_gravada(&gravada)? else {
            continue;
        };
        // O aviso de seguir sai daqui, da gravada de antes: depois de gravar, o mapa das peças já vê a de hoje.
        avisos.extend(aviso_de_seguir(&peca, alvo));
        let atual = gravada_de(&peca);
        if let Some(p) = registro_novo.pranchas.iter_mut().find(|p| p.nome == *alvo) {
            p.peca = Some(atual);
        }
    }
    if pedido.refazer_cortes {
        for alvo in alvos {
            // A prancha nova não tem cortes gravados: os cortes dela entram abaixo, como cortes novos.
            if pedido.nova.as_ref().is_some_and(|n| n.prancha == *alvo) {
                continue;
            }
            let Some(prancha) = registro_novo.pranchas.iter().find(|p| p.nome == *alvo) else {
                continue;
            };
            let Some(gravada) = prancha.peca.clone() else {
                continue;
            };
            // Peça que não está mais armada não refaz nada: o aviso sai do mapa das pranchas.
            let Some(peca) = leitura.peca_gravada(&gravada)? else {
                continue;
            };
            let indices = conjuntos_da_peca(reg_conj, &lista, &peca.dados);
            let propostos = cortes_propostos(&lista, &indices, &peca)?;
            for prop in &propostos {
                let nome = nome_do_corte(&prancha.nome, &prop.papel);
                match mesclados.iter().position(|m| m.nome == nome) {
                    Some(i) if prancha.cortes.contains(&nome) => {
                        if let Some(m) = mesclados.get_mut(i) {
                            let novo_plano = trocar_plano(m, &prop.plano);
                            *m = novo_plano;
                        }
                        trocados.push(nome);
                    }
                    _ => avisos.push(format!(
                        "a peça {} agora pede o corte «{}», que não está na prancha {}; para incluir, apague a prancha e crie de novo",
                        nome_para_aviso(&gravada), prop.papel, prancha.nome
                    )),
                }
            }
            for nome in &prancha.cortes {
                let Some(papel) = nome.strip_prefix(format!("{} ", prancha.nome).as_str()) else {
                    continue;
                };
                if aco_lista::cortes_da_peca::papel_automatico(papel)
                    && !propostos.iter().any(|p| p.papel == papel)
                {
                    avisos.push(format!(
                        "a peça {} não pede mais o corte «{}», que segue na prancha {}",
                        nome_para_aviso(&gravada),
                        papel,
                        prancha.nome
                    ));
                }
            }
        }
    }
    let mut criados: Vec<String> = Vec::new();
    if let Some(nova) = &pedido.nova {
        if !registro_novo
            .pranchas
            .iter()
            .any(|p| p.nome == nova.prancha)
        {
            return Err(format!("a prancha {} não existe", nova.prancha));
        }
        let indices = conjuntos_da_peca(reg_conj, &lista, &nova.peca.dados);
        let escala_inicial = nova.escala.unwrap_or(ESCALAS[0]);
        for prop in cortes_propostos(&lista, &indices, &nova.peca)? {
            let nome = nome_do_corte(&nova.prancha, &prop.papel);
            if let Some(outra) = registro_novo
                .pranchas
                .iter()
                .find(|p| p.nome != nova.prancha && p.cortes.contains(&nome))
            {
                return Err(format!(
                    "o corte {nome} já está na prancha {}; escolha outro nome para a prancha",
                    outra.nome
                ));
            }
            let gravado = corte_gravado(nome.clone(), &prop.plano, escala_inicial, [0.0, 0.0]);
            match mesclados.iter().position(|m| m.nome == nome) {
                Some(i) => {
                    avisos.push(format!(
                        "o corte {nome} já existia: foi refeito na posição em que estava"
                    ));
                    if let Some(m) = mesclados.get_mut(i) {
                        *m = CorteGravado {
                            insercao: m.insercao,
                            ..gravado
                        };
                    }
                }
                None => {
                    mesclados.push(gravado);
                    criados.push(nome.clone());
                }
            }
            trocados.push(nome);
        }
    }
    let aco_antes = aco_das_pranchas(
        &registro_atual,
        &gravados,
        &lista,
        &mapa_das_pecas_com(&leitura, &registro_atual, &lista, &[], &mut Vec::new())?,
    )?;
    let da_peca = mapa_das_pecas_com(&leitura, &registro_novo, &lista, alvos, &mut avisos)?;
    // O aço não depende da escala nem da folha: a conta da escolha é a final.
    let aco = aco_das_pranchas(&registro_novo, &mesclados, &lista, &da_peca)?;
    let mut caixas_por_nome: Vec<(String, [f64; 4])> = Vec::new();
    for alvo in alvos {
        let automatico = pedido.automatico.contains(alvo);
        let eh_nova = pedido.nova.as_ref().is_some_and(|n| n.prancha == *alvo);
        // Opções da janela da peça (fixa ou Automática): a frase do erro fala da janela (m4).
        let pela_janela = eh_nova;
        if !automatico && !eh_nova {
            continue;
        }
        let Some((idx, prancha_alvo)) = registro_novo
            .pranchas
            .iter()
            .enumerate()
            .find(|(_, p)| p.nome == *alvo)
        else {
            return Err(format!("a prancha {alvo} não existe"));
        };
        let nomes: Vec<String> = prancha_alvo.cortes.clone();
        let mut com_opcoes: Vec<CorteComOpcoes> = Vec::new();
        for nome in &nomes {
            let Some(corte) = mesclados.iter().find(|m| m.nome == *nome).cloned() else {
                return Err(format!("o corte {nome} não existe"));
            };
            // I4: corte que este pedido não refaz sai como está no desenho: a única opção é a caixa dele.
            if !(pedido.refazer_cortes || trocados.contains(nome)) {
                let base = base_do_corte(host, &corte, &lista, &pecas, false, &mut Vec::new())?;
                com_opcoes.push(CorteComOpcoes {
                    corte: base.corte,
                    opcoes: vec![OpcaoDoCorte {
                        escala: corte.escala,
                        caixa_desenho: base.caixa,
                        origem_caixa: base.origem,
                    }],
                });
                continue;
            }
            let escalas: Vec<f64> = match &pedido.nova {
                Some(n) if eh_nova && trocados.contains(nome) => {
                    n.escala.map_or_else(|| ESCALAS.to_vec(), |e| vec![e])
                }
                _ => vec![corte.escala],
            };
            // Medido como o refazer desenha o corte: inserção real e textos movidos (posições absolutas).
            let (real, movidas, _) = insercao_e_movidas(host, &corte)?;
            com_opcoes.push(opcoes_do_corte_movidas(
                &real, &escalas, &lista, &pecas, &movidas,
            )?);
        }
        let formatos: Vec<FormatoFolha> = if automatico {
            FORMATOS_AUTOMATICOS.to_vec()
        } else {
            vec![prancha_alvo.formato]
        };
        let escolhida = escolher_folha_com(
            &registro_novo,
            idx,
            &formatos,
            &com_opcoes,
            &lista,
            &aco,
            da_peca.get(alvo).map(Vec::as_slice),
            PERDA_PADRAO,
            pela_janela,
        )?;
        for ((nome, opcoes), escala) in nomes.iter().zip(&com_opcoes).zip(&escolhida.escalas) {
            if !(eh_nova && trocados.contains(nome)) {
                continue;
            }
            if let Some(m) = mesclados.iter_mut().find(|m| m.nome == *nome) {
                m.escala = seis_casas(*escala);
            }
            if let Some(caixa) = caixa_da_escala(opcoes, *escala) {
                caixas_por_nome.push((nome.clone(), caixa));
            }
        }
        if let Some(prancha) = registro_novo.pranchas.get_mut(idx) {
            prancha.formato = escolhida.formato;
        }
    }
    // Cortes criados da prancha nova: em fila a partir do canto livre (com a base da peça). Os reusados ficam onde
    // estavam.
    let canto = match &pedido.nova {
        Some(n) => {
            let indices = conjuntos_da_peca(reg_conj, &lista, &n.peca.dados);
            canto_da_peca(host, &n.peca, &lista, &indices)
        }
        None => canto_livre(host),
    };
    let mut posicoes: Vec<usize> = Vec::new();
    let mut copias: Vec<CorteGravado> = Vec::new();
    let mut caixas: Vec<[f64; 4]> = Vec::new();
    for nome in &criados {
        let Some(i) = mesclados.iter().position(|m| m.nome == *nome) else {
            continue;
        };
        let Some((_, caixa)) = caixas_por_nome.iter().find(|(n, _)| n == nome) else {
            continue;
        };
        let Some(atual) = mesclados.get(i).cloned() else {
            continue;
        };
        posicoes.push(i);
        copias.push(atual);
        caixas.push(*caixa);
    }
    por_em_fila(&mut copias, &caixas, canto);
    for (i, copia) in posicoes.into_iter().zip(copias) {
        if let Some(m) = mesclados.get_mut(i) {
            m.insercao = copia.insercao;
        }
    }
    if let Some(camada) = camada_da_prancha_travada(host) {
        return Err(format!("camada {camada} travada; destrave e refaça"));
    }
    let nomes_cortes = nomes_dos_cortes(&registro_novo, alvos);
    let cortes_alvo: Vec<CorteGravado> = nomes_cortes
        .iter()
        .filter_map(|n| mesclados.iter().find(|c| c.nome == *n).cloned())
        .collect();
    confere_desencontro(host, &cortes_alvo)?;
    let mut bases: Vec<CorteBase> = Vec::new();
    for nome in &nomes_cortes {
        if let Some(corte) = mesclados.iter().find(|c| c.nome == *nome) {
            let refazer = pedido.refazer_cortes || trocados.contains(nome);
            let base = base_do_corte(host, corte, &lista, &pecas, refazer, &mut avisos);
            // Corte refeito que sai vazio: a peça mudou e não o pede mais; refazer os cortes não resolve.
            let da_peca = registro_novo
                .pranchas
                .iter()
                .find(|p| p.peca.is_some() && p.cortes.contains(nome));
            bases.push(base.map_err(|motivo| match da_peca {
                Some(p) if refazer && motivo == sem_desenho(nome) => format!(
                    "o corte {nome} ficou sem desenho, porque a peça mudou; apague a prancha {} com {} e crie de novo",
                    p.nome,
                    crate::prancha_comando::COMANDO_APAGAR
                ),
                _ => motivo,
            })?);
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
        let montagem = montar_prancha_com(
            &registro_novo,
            idx,
            &cortes_p,
            &lista,
            &aco,
            PERDA_PADRAO,
            da_peca.get(alvo).map(Vec::as_slice),
        )?;
        conferir_folhas_livres(host, &registro_atual, alvo, montagem.folhas.len())?;
        avisos.extend(montagem.avisos.iter().cloned());
        montadas.push(Montada {
            prancha: prancha.clone(),
            montagem,
            movidas,
        });
    }
    avisa_desenho_na_area(host, &bases, &pecas, &mut avisos);
    let cortes_mudaram = mesclados != gravados;
    let mut a_refazer: Vec<CorteGravado> = if pedido.refazer_cortes {
        cortes_alvo.clone()
    } else {
        Vec::new()
    };
    for nome in &trocados {
        if !a_refazer.iter().any(|c| c.nome == *nome)
            && let Some(c) = mesclados.iter().find(|c| c.nome == *nome)
        {
            a_refazer.push(c.clone());
        }
    }
    Ok(Plano {
        avisos,
        lista,
        pecas,
        cortes_alvo: a_refazer,
        cortes_mesclados: mesclados,
        cortes_mudaram,
        registro_novo,
        montadas,
        aco,
        aco_antes,
    })
}

/// Desenha as pranchas de um pedido. Planeja antes; depois, tudo no grupo de desfazer.
/// Mensagens: avisos, o que mudou em outras pranchas, o que sobra, uma linha por prancha e o erro do PDF.
pub(crate) fn executar_pedido(host: &mut dyn HostApi, comando: &str, pedido: &PedidoDesenho) {
    let plano = match planejar(host, pedido) {
        Ok(p) => p,
        Err(motivo) => {
            host.push_error(&format!("{comando}: {motivo}"));
            return;
        }
    };
    let mut avisos: Vec<String> = plano.avisos.clone();
    let mut mudou = false;
    host.begin_undo_group(ROTULO_DESFAZER);
    let feito = desenhar(host, comando, &plano, pedido.pdf, &mut mudou, &mut avisos);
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
            let outras = outras_que_mudam(&plano.aco_antes, &saida.aco, &pedido.alvos);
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
            for (nome, folhas, cortes, formato) in &saida.linhas {
                host.push_info(&format!(
                    "{comando}: prancha {nome} {verbo}: {folhas} folha(s) {}, {cortes} corte(s)",
                    texto_formato(*formato)
                ));
            }
            if let Some(erro) = saida.erro_pdf {
                host.push_error(&format!("{comando}: {erro}"));
            }
        }
    }
}

/// Desenha as pranchas `alvos` de `registro_novo` sem as opções de B2 (automático, peça nova). Só testes usam.
#[cfg(test)]
pub(crate) fn executar_pranchas(
    host: &mut dyn HostApi,
    comando: &str,
    registro_novo: &RegistroPranchas,
    alvos: &[String],
    refazer_cortes: bool,
    pdf: bool,
) {
    let pedido = PedidoDesenho {
        registro: registro_novo.clone(),
        alvos: alvos.to_vec(),
        refazer_cortes,
        pdf,
        automatico: Vec::new(),
        nova: None,
    };
    executar_pedido(host, comando, &pedido);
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
    if plano.cortes_mudaram {
        gravar_cortes(host, &plano.cortes_mesclados)?;
        *mudou = true;
    }
    // Antes de cada refazer: o plano já conferiu as mesmas condições dele (camadas, barras, conta).
    for corte in &plano.cortes_alvo {
        *mudou = true;
        refazer_um_com_concreto(host, corte, &plano.lista, &plano.pecas)?;
    }
    gravar_registro(host, &plano.registro_novo)?;
    // Só depois da primeira gravação que deu certo: se ela falha, nada mudou e «desfaça com U» não cabe.
    *mudou = true;
    garantir_camadas(host);
    garantir_estilos(host)?;

    let mut linhas: Vec<(String, usize, usize, FormatoFolha)> = Vec::new();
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
                paper_size: Some(m.prancha.formato.papel_mm()),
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
        linhas.push((nome.to_owned(), n, cortes_com_folha, m.prancha.formato));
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
    let lista = lista_do_plano(host, antes)?;
    let cortes = ler_cortes(host)?;
    let leitura = Leitura::new(host);
    let a = aco_das_pranchas(
        antes,
        &cortes,
        &lista,
        &mapa_das_pecas_com(&leitura, antes, &lista, &[], &mut Vec::new())?,
    )?;
    let d = aco_das_pranchas(
        depois,
        &cortes,
        &lista,
        &mapa_das_pecas_com(&leitura, depois, &lista, &[], &mut Vec::new())?,
    )?;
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

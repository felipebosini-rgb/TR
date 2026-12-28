//! `TRS_ARMADURA3D` (Etapa 6B, Parte 2B-1): desenha cada barra com eixo como `Polyline3D`, nas
//! posições que o usuário escolhe, a partir da lista do XRecord `ARMADURAS` (`TRS_ARMADURAIFC`).
//!
//! Redesenhar uma posição apaga as barras 3D que ela já tinha (XDATA `ARMADURA_3D`), dentro do
//! mesmo grupo de desfazer. Com `*`, apaga também as barras 3D de posições que saíram da lista
//! (órfãs). Cada barra leva o XDATA `[ARMADURA_3D, Integer16(1), pos como String]`: a posição vai
//! como texto porque é o que a leitura do XDATA aceita (igual a `ARMADURA_CHAMADA_TEXTO`).
//!
//! Se a remoção falhar no meio (um lote recusado), o grupo fecha com o que já saiu e nada é criado;
//! um `undo` desfaz. Se a base recusar alguma barra nova, a mensagem é de erro, com a contagem.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::time::Instant;

use aco_lista::corte::{ConjuntoBarras, conjuntos_da_lista};
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue};
use ocs_plugin_api::host::document::entities::Polyline3D;
use ocs_plugin_api::host::document::types::Vector3;
use ocs_plugin_api::host::{
    CommandStep, EntityType, ExtendedDataRecord, Handle, HostApi, InteractiveCommand, XDataValue,
};

use crate::armadura_corte::{camada_bitola, ler_posicoes};
use crate::armaduras::{self, NOME_XRECORD};
use crate::canal_escrita::APP_XDATA;
use crate::conjunto_dwg;
use crate::projeto::vencido;
use crate::projeto_dwg::DICIONARIO;

/// Comando do usuário.
pub(crate) const COMANDO: &str = "TRS_ARMADURA3D";
/// Comando interno disparado pela janela de `TRS_ARMADURA3D`.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_ARMADURA3D_EXECUTAR";

/// Classe do XDATA das barras 3D desenhadas por este comando.
const CLASSE: &str = "ARMADURA_3D";
const ID_POSICOES: &str = "posicoes";
const ID_TABELA: &str = "tabela";
/// Entidades por chamada de `add_entities` e `remove_entities`.
const LOTE: usize = 5000;
/// Posições listadas por extenso numa mensagem; as demais viram «e mais <k>».
const MAX_LISTADAS: usize = 10;
/// Rótulo do grupo de desfazer.
const ROTULO_DESFAZER: &str = "TRSul: barras 3D das armaduras";

static PENDENTE: Mutex<Option<(Instant, String)>> = Mutex::new(None);

/// Janela de `TRS_ARMADURA3D`: tabela das posições do desenho e o campo «Posições».
pub(crate) struct JanelaArmadura3d {
    linhas: Vec<Vec<String>>,
}

impl InteractiveCommand for JanelaArmadura3d {
    fn prompt(&self) -> String {
        COMANDO.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(
            DialogDef::new("TRSul: barras 3D das armaduras")
                .with_row(DialogRow::single(DialogControl::Table {
                    id: ID_TABELA.into(),
                    label: Some("Posições do desenho".into()),
                    headers: vec!["N".into(), "Ø mm".into(), "Barras".into(), "C cm".into()],
                    rows: self.linhas.clone(),
                    allow_add: false,
                    allow_delete: false,
                }))
                .with_row(DialogRow::single(DialogControl::Text {
                    id: ID_POSICOES.into(),
                    label: "Posições".into(),
                    default: "*".into(),
                }))
                .with_row(DialogRow::single(DialogControl::InfoText {
                    text: "ex.: * ou N1, N3-N7".into(),
                    align_h: None,
                })),
        )
    }

    fn on_dialog_response(&mut self, response: DialogResponse) -> CommandStep {
        match response {
            DialogResponse::Submitted(mapa) => {
                let texto = match mapa.get(ID_POSICOES) {
                    Some(DialogValue::Text(s)) => s.clone(),
                    _ => String::new(),
                };
                if let Ok(mut guarda) = PENDENTE.lock() {
                    *guarda = Some((Instant::now(), texto));
                }
                CommandStep::Dispatch(COMANDO_EXECUTAR.into())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

/// Abre a janela de `TRS_ARMADURA3D`. Sem lista no desenho, ou sem nenhuma posição com eixo, só
/// dá a mensagem.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    let lista = match ler_lista(host) {
        Ok(l) => l,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let conjuntos = conjuntos_da_lista(&lista);
    if conjuntos.is_empty() {
        host.push_error(&format!(
            "{COMANDO}: {}",
            sem_eixo(lista.posicoes.is_empty())
        ));
        return;
    }
    host.start_interactive(Box::new(JanelaArmadura3d {
        linhas: linhas_da_tabela(&conjuntos),
    }));
}

/// Executa o pedido pendente de `TRS_ARMADURA3D_EXECUTAR` (texto e instante guardados pela janela).
pub(crate) fn executar(host: &mut dyn HostApi) {
    let pedido = PENDENTE.lock().ok().and_then(|mut g| g.take());
    let Some((instante, texto)) = pedido else {
        host.push_error(&format!("{COMANDO_EXECUTAR} é interno; use {COMANDO}"));
        return;
    };
    executar_com(host, &texto, instante, Instant::now());
}

/// Corpo do executor. `instante` é quando a janela pediu; `agora`, quando o executor roda. Separado
/// de `executar` para o teste de validade não depender do relógio nem do estado global.
fn executar_com(host: &mut dyn HostApi, texto: &str, instante: Instant, agora: Instant) {
    if vencido(instante, agora) {
        host.push_error(&format!(
            "o pedido de {COMANDO} venceu; rode {COMANDO} de novo"
        ));
        return;
    }
    let lista = match ler_lista(host) {
        Ok(l) => l,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    if lista.posicoes.is_empty() {
        // Lista vazia com conjuntos no registro: as barras da lista já são do TRSul (IFC todo convertido).
        if conjunto_dwg::ler_registro(host).is_ok_and(|r| !r.conjuntos.is_empty()) {
            host.push_info(&format!(
                "{COMANDO}: todas as barras da lista já são do TRSul; nada a desenhar"
            ));
            return;
        }
        host.push_error(&format!("{COMANDO}: {}", sem_eixo(true)));
        return;
    }
    let existentes: Vec<u32> = lista.posicoes.iter().map(|p| p.pos).collect();
    let (pedidas, ignoradas) = match ler_posicoes(texto, &existentes) {
        Ok(p) => p,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let conjuntos = conjuntos_da_lista(&lista);
    let com_eixo: BTreeSet<u32> = conjuntos.iter().map(|c| c.pos).collect();
    let (escolhidas, sem_eixo_pedidas): (Vec<u32>, Vec<u32>) =
        pedidas.iter().copied().partition(|p| com_eixo.contains(p));
    if escolhidas.is_empty() {
        host.push_error(&format!(
            "{COMANDO}: {} sem eixo 3D (reimporte o IFC)",
            listar_posicoes(&sem_eixo_pedidas)
        ));
        return;
    }
    let escolhidos: Vec<ConjuntoBarras> = conjuntos
        .into_iter()
        .filter(|c| escolhidas.contains(&c.pos))
        .collect();
    let entidades = barras_3d(&escolhidos);
    if entidades.is_empty() {
        host.push_error(&format!("{COMANDO}: {}", sem_eixo(false)));
        return;
    }

    let pedidas_barras = entidades.len();
    let posicoes_desenhadas = escolhidos
        .iter()
        .map(|c| c.pos)
        .collect::<BTreeSet<u32>>()
        .len();
    // Com `*`, as órfãs (posições fora da lista) também saem.
    let lista_completa = pede_todas(texto).then_some(existentes.as_slice());

    host.begin_undo_group(ROTULO_DESFAZER);
    let (apagadas, orfas) = match apagar_anteriores(host, &escolhidas, lista_completa, &com_eixo) {
        Ok(n) => n,
        Err(motivo) => {
            host.end_undo_group();
            host.push_error(&format!("{COMANDO}: {motivo}"));
            return;
        }
    };
    let criadas = criar_em_lotes(host, entidades);
    host.end_undo_group();
    if criadas + apagadas > 0 {
        host.set_dirty();
    }

    if criadas != pedidas_barras {
        host.push_error(&format!(
            "{COMANDO}: o desenho recusou {} de {} barras",
            pedidas_barras.saturating_sub(criadas),
            pedidas_barras
        ));
        return;
    }
    host.push_info(&format!(
        "{COMANDO}: {} de {} {} ({})",
        contagem(pedidas_barras, "barra", "barras"),
        contagem(posicoes_desenhadas, "posição", "posições"),
        if pedidas_barras == 1 {
            "desenhada"
        } else {
            "desenhadas"
        },
        resumo_apagadas(apagadas, orfas)
    ));
    if !ignoradas.is_empty() {
        host.push_info(&format!(
            "posições ignoradas: {}",
            listar_posicoes(&ignoradas)
        ));
    }
    if !sem_eixo_pedidas.is_empty() {
        host.push_info(&format!(
            "{} sem eixo 3D (reimporte o IFC)",
            listar_posicoes(&sem_eixo_pedidas)
        ));
    }
}

/// Lista do XRecord `ARMADURAS`, com a mensagem pedida quando ela não existe.
pub(crate) fn ler_lista(host: &dyn HostApi) -> Result<aco_lista::ListaDeFerros, String> {
    let entradas = host.read_xrecord(DICIONARIO, NOME_XRECORD).map_err(|_| {
        "nenhuma lista de armaduras no desenho; importe o IFC com TRS_ARMADURAIFC".to_owned()
    })?;
    armaduras::entradas_para_lista(&entradas)
}

fn sem_eixo(lista_vazia: bool) -> &'static str {
    if lista_vazia {
        "a lista não tem posições; importe o IFC com TRS_ARMADURAIFC"
    } else {
        "as posições não têm eixo 3D; reimporte o IFC"
    }
}

/// `1 barra`, `0 barras`, `2 barras`: singular só para um.
fn contagem(n: usize, um: &str, varios: &str) -> String {
    if n == 1 {
        format!("1 {um}")
    } else {
        format!("{n} {varios}")
    }
}

/// «N1, N3, N4»; com mais de `MAX_LISTADAS`, corta e diz quantas faltam.
fn listar_posicoes(posicoes: &[u32]) -> String {
    let mut texto = posicoes
        .iter()
        .take(MAX_LISTADAS)
        .map(|n| format!("N{n}"))
        .collect::<Vec<String>>()
        .join(", ");
    let resto = posicoes.len().saturating_sub(MAX_LISTADAS);
    if resto > 0 {
        texto.push_str(&format!(" e mais {resto}"));
    }
    texto
}

/// Verdadeiro se algum item da lista é `*` (todas as posições).
fn pede_todas(texto: &str) -> bool {
    texto
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .any(|t| t == "*")
}

/// «5 apagadas» ou «3 apagadas; 1 órfã de posição que saiu da lista».
fn resumo_apagadas(apagadas: usize, orfas: usize) -> String {
    let base = contagem(apagadas, "apagada", "apagadas");
    match orfas {
        0 => base,
        1 => format!("{base}; 1 órfã de posição que saiu da lista"),
        n => format!("{base}; {n} órfãs de posições que saíram da lista"),
    }
}

/// Uma linha por posição: N, Ø mm, barras (soma dos conjuntos) e C cm.
fn linhas_da_tabela(conjuntos: &[ConjuntoBarras]) -> Vec<Vec<String>> {
    let mut por_pos: BTreeMap<u32, (f64, u32, usize)> = BTreeMap::new();
    for c in conjuntos {
        let linha = por_pos
            .entry(c.pos)
            .or_insert((c.diametro_m, c.c_unt_cm, 0));
        linha.2 += c.barras.len();
    }
    por_pos
        .into_iter()
        .map(|(pos, (diametro_m, c_unt_cm, barras))| {
            vec![
                pos.to_string(),
                format!("{:.1}", diametro_m * 1000.0),
                barras.to_string(),
                c_unt_cm.to_string(),
            ]
        })
        .collect()
}

/// Uma `Polyline3D` aberta por barra com eixo válido (pelo menos dois pontos, coordenadas
/// finitas). Barra sem eixo válido não gera entidade.
fn barras_3d(conjuntos: &[ConjuntoBarras]) -> Vec<EntityType> {
    let mut saida = Vec::new();
    for c in conjuntos {
        let camada = camada_bitola(c.diametro_m);
        for barra in &c.barras {
            if barra.len() < 2 || !barra.iter().all(|p| p.iter().all(|v| v.is_finite())) {
                continue;
            }
            let pontos: Vec<Vector3> = barra
                .iter()
                .map(|&[x, y, z]| Vector3::new(x, y, z))
                .collect();
            let mut e = EntityType::Polyline3D(Polyline3D::from_points(pontos));
            e.common_mut().layer = camada.clone();
            e.common_mut().extended_data.add_record(carimbo(c.pos));
            saida.push(e);
        }
    }
    saida
}

/// XDATA da barra: classe, versão e a posição como texto.
pub(crate) fn carimbo(pos: u32) -> ExtendedDataRecord {
    let mut r = ExtendedDataRecord::new(APP_XDATA);
    r.add_value(XDataValue::String(CLASSE.into()));
    r.add_value(XDataValue::Integer16(1));
    r.add_value(XDataValue::String(pos.to_string()));
    r
}

/// Posição de uma barra 3D deste comando (XDATA `ARMADURA_3D`), ou `None` para qualquer outra entidade.
pub(crate) fn pos_da_barra(host: &dyn HostApi, handle: Handle) -> Option<u32> {
    let r = host.read_record(handle, APP_XDATA)?;
    if !matches!(r.values.first(), Some(XDataValue::String(c)) if c == CLASSE) {
        return None;
    }
    match r.values.get(2) {
        Some(XDataValue::String(p)) => p.parse::<u32>().ok(),
        _ => None,
    }
}

/// Apaga as barras 3D das posições escolhidas e, quando `lista_completa` é `Some` (pedido com `*`),
/// também as que sobraram de posições sem eixo (`com_eixo` não as tem: perderam o eixo numa
/// reimportação) e as órfãs (posição fora de `lista_completa`). Devolve (apagadas no total, órfãs).
fn apagar_anteriores(
    host: &mut dyn HostApi,
    posicoes: &[u32],
    lista_completa: Option<&[u32]>,
    com_eixo: &BTreeSet<u32>,
) -> Result<(usize, usize), String> {
    let mut velhas: Vec<Handle> = Vec::new();
    let mut orfas = 0usize;
    for handle in host.document().entities().map(|e| e.common().handle) {
        let Some(pos) = pos_da_barra(host, handle) else {
            continue;
        };
        if posicoes.contains(&pos) {
            velhas.push(handle);
        } else if let Some(lista) = lista_completa {
            if !lista.contains(&pos) {
                velhas.push(handle);
                orfas += 1;
            } else if !com_eixo.contains(&pos) {
                velhas.push(handle);
            }
        }
    }
    let mut apagadas = 0usize;
    for lote in velhas.chunks(LOTE) {
        let resultado = host.remove_entities(lote.to_vec());
        if resultado.len() != lote.len() || resultado.iter().any(|ok| !*ok) {
            return Err(
                "não foi possível apagar as barras 3D anteriores (camada travada?)".to_owned(),
            );
        }
        apagadas += lote.len();
    }
    Ok((apagadas, orfas))
}

/// Cria as entidades em lotes de `LOTE`, garantindo antes a camada de cada bitola. Devolve quantas
/// a base aceitou (handle não nulo).
pub(crate) fn criar_em_lotes(host: &mut dyn HostApi, entidades: Vec<EntityType>) -> usize {
    let mut camadas: BTreeSet<String> = BTreeSet::new();
    for e in &entidades {
        camadas.insert(e.common().layer.clone());
    }
    for camada in &camadas {
        armaduras::garantir_camada(host, camada);
    }
    let mut criadas = 0usize;
    let mut restantes = entidades;
    while !restantes.is_empty() {
        let resto = restantes.split_off(LOTE.min(restantes.len()));
        let lote = std::mem::replace(&mut restantes, resto);
        criadas += host
            .add_entities(lote)
            .iter()
            .filter(|h| !h.is_null())
            .count();
    }
    criadas
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use std::collections::HashMap;
    use std::time::Duration;

    /// `PENDENTE` é estado global: os dois testes que o usam (a janela grava, o fluxo tira) rodam
    /// um de cada vez, senão um pega o pedido do outro.
    static TRAVA_PENDENTE: std::sync::Mutex<()> = std::sync::Mutex::new(());

    use aco_lista::{Aco, Bitola, ListaDeFerros, PosicaoLista};

    use super::*;
    use crate::teste_host::FakeHost;

    fn conjunto(pos: u32, diametro_m: f64, barras: Vec<Vec<[f64; 3]>>) -> ConjuntoBarras {
        ConjuntoBarras {
            pos,
            diametro_m,
            c_unt_cm: 300,
            espacamento_cm: None,
            barras,
        }
    }

    #[test]
    fn barra_sem_dois_pontos_nao_vira_entidade() {
        let cs = [conjunto(
            1,
            0.0125,
            vec![
                vec![[0.0, 0.0, 0.0]],
                vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
                vec![[0.0, 0.0, 0.0], [f64::NAN, 0.0, 0.0]],
            ],
        )];
        let saida = barras_3d(&cs);
        assert_eq!(saida.len(), 1);
        assert_eq!(saida[0].common().layer, "ARM_12.5");
    }

    #[test]
    fn carimbo_leva_classe_versao_e_posicao() {
        let r = carimbo(7);
        assert_eq!(r.values.first(), Some(&XDataValue::String(CLASSE.into())));
        assert_eq!(r.values.get(2), Some(&XDataValue::String("7".into())));
    }

    #[test]
    fn tabela_soma_barras_por_posicao() {
        let cs = [
            conjunto(2, 0.01, vec![vec![[0.0; 3], [1.0, 0.0, 0.0]]]),
            conjunto(
                2,
                0.01,
                vec![
                    vec![[0.0; 3], [1.0, 0.0, 0.0]],
                    vec![[0.0; 3], [1.0, 0.0, 0.0]],
                ],
            ),
            conjunto(1, 0.008, vec![vec![[0.0; 3], [1.0, 0.0, 0.0]]]),
        ];
        let linhas = linhas_da_tabela(&cs);
        assert_eq!(linhas[0], vec!["1", "8.0", "1", "300"]);
        assert_eq!(linhas[1], vec!["2", "10.0", "3", "300"]);
    }

    #[test]
    fn contagens_no_singular_e_no_plural() {
        assert_eq!(contagem(1, "barra", "barras"), "1 barra");
        assert_eq!(contagem(0, "barra", "barras"), "0 barras");
        assert_eq!(contagem(2, "barra", "barras"), "2 barras");
        assert_eq!(resumo_apagadas(1, 0), "1 apagada");
        assert_eq!(resumo_apagadas(0, 0), "0 apagadas");
        assert_eq!(
            resumo_apagadas(3, 1),
            "3 apagadas; 1 órfã de posição que saiu da lista"
        );
        assert_eq!(
            resumo_apagadas(3, 2),
            "3 apagadas; 2 órfãs de posições que saíram da lista"
        );
    }

    #[test]
    fn lista_de_posicoes_corta_em_dez() {
        let doze: Vec<u32> = (1..=12).collect();
        assert_eq!(
            listar_posicoes(&doze),
            "N1, N2, N3, N4, N5, N6, N7, N8, N9, N10 e mais 2"
        );
        assert_eq!(listar_posicoes(&[4]), "N4");
        assert!(pede_todas("N1 *"));
        assert!(pede_todas("N2;*"));
        assert!(!pede_todas("N1, N3-5"));
    }

    // ---- executor com o `FakeHost` ----

    fn posicao(pos: u32, bitola: Bitola, eixos: Vec<Vec<[f64; 3]>>) -> PosicaoLista {
        let conjuntos = if eixos.is_empty() {
            Vec::new()
        } else {
            vec![u32::try_from(eixos.len()).expect("tamanho")]
        };
        PosicaoLista {
            pos,
            aco: Aco::CA50,
            bitola,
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
            conjuntos,
        }
    }

    /// N1 (Ø8, duas barras), N2 (sem eixo), N3 (Ø10, uma barra com x, y e z distintos) e
    /// N4 (Ø12,5, uma barra com x e y distintos, z = 0,5).
    fn lista_de_teste() -> ListaDeFerros {
        ListaDeFerros {
            posicoes: vec![
                posicao(
                    1,
                    Bitola::D8,
                    vec![
                        vec![[0.0, 0.0, 0.0], [5.0, 0.0, 0.0]],
                        vec![[0.0, 1.0, 0.0], [5.0, 1.0, 0.0]],
                    ],
                ),
                posicao(2, Bitola::D8, Vec::new()),
                posicao(3, Bitola::D10, vec![vec![[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]]),
                posicao(
                    4,
                    Bitola::D12_5,
                    vec![vec![[10.1, 20.0, 0.5], [9.9, 23.0, 0.5]]],
                ),
            ],
            avisos: Vec::new(),
        }
    }

    fn host_com(lista: &ListaDeFerros) -> FakeHost {
        let mut host = FakeHost::default();
        host.xrecords.insert(
            NOME_XRECORD.to_owned(),
            armaduras::lista_para_entradas(lista),
        );
        host
    }

    /// Uma barra 3D do desenho, com o que o teste confere.
    struct Barra {
        handle: Handle,
        camada: String,
        pos: String,
        vertices: Vec<[f64; 3]>,
        xdata: Vec<XDataValue>,
    }

    fn barras(host: &FakeHost) -> Vec<Barra> {
        host.doc
            .entities()
            .filter_map(|e| {
                let EntityType::Polyline3D(p) = e else {
                    return None;
                };
                let handle = e.common().handle;
                let r = host.read_record(handle, APP_XDATA)?;
                if !matches!(r.values.first(), Some(XDataValue::String(c)) if c == CLASSE) {
                    return None;
                }
                let pos = match r.values.get(2) {
                    Some(XDataValue::String(s)) => s.clone(),
                    _ => String::new(),
                };
                Some(Barra {
                    handle,
                    camada: e.common().layer.clone(),
                    pos,
                    vertices: p
                        .vertices
                        .iter()
                        .map(|v| [v.position.x, v.position.y, v.position.z])
                        .collect(),
                    xdata: r.values.clone(),
                })
            })
            .collect()
    }

    /// Roda o executor com o pedido feito agora (dentro da validade).
    fn executa(host: &mut FakeHost, texto: &str) {
        let agora = Instant::now();
        executar_com(host, texto, agora, agora);
    }

    #[test]
    fn janela_despacha_o_executor_e_cancelar_nao() {
        let _trava = TRAVA_PENDENTE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut janela = JanelaArmadura3d { linhas: Vec::new() };
        let mut mapa = HashMap::new();
        mapa.insert(ID_POSICOES.to_owned(), DialogValue::Text("N1".to_owned()));
        let passo = janela.on_dialog_response(DialogResponse::Submitted(mapa));
        assert!(matches!(passo, CommandStep::Dispatch(ref c) if c.as_str() == COMANDO_EXECUTAR));
        assert!(matches!(
            janela.on_dialog_response(DialogResponse::Cancelled),
            CommandStep::Cancel
        ));
    }

    #[test]
    fn fluxo_da_janela_ate_o_desenho() {
        let _trava = TRAVA_PENDENTE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut host = host_com(&lista_de_teste());
        despachar(&mut host);
        assert_eq!(host.janelas, 1);
        let mut janela = host.janela_aberta.take().expect("janela aberta");
        let mut mapa = HashMap::new();
        mapa.insert(ID_POSICOES.to_owned(), DialogValue::Text("N3".to_owned()));
        let passo = janela.on_dialog_response(DialogResponse::Submitted(mapa));
        assert!(matches!(passo, CommandStep::Dispatch(ref c) if c.as_str() == COMANDO_EXECUTAR));
        // O executor lê o pedido guardado pela janela (estado global: o teste segura a trava).
        executar(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let b = barras(&host);
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].pos, "3");
    }

    #[test]
    fn lista_vazia_com_conjuntos_diz_que_ja_sao_do_trsul() {
        let mut host = host_com(&ListaDeFerros::default());
        let mut registro = aco_lista::conjunto::RegistroConjuntos::default();
        registro
            .inserir(
                &ListaDeFerros::default(),
                aco_lista::conjunto::NovoConjunto {
                    aco: Aco::CA50,
                    bitola: Bitola::D10,
                    uso: aco_lista::formato::UsoDobra::Barra,
                    receita: aco_lista::formato::Receita::reta(300.0),
                    origem_m: [0.0; 3],
                    eixo_x: [1.0, 0.0, 0.0],
                    eixo_y: [0.0, 1.0, 0.0],
                    distribuicao: aco_lista::encosto::Distribuicao {
                        inicio_cm: 0.0,
                        passo_cm: 0.0,
                        n: 1,
                    },
                    cobrimento_cm: 0.0,
                },
            )
            .expect("inserir");
        conjunto_dwg::gravar_registro(&mut host, &registro).expect("gravar");
        executa(&mut host, "*");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(
            host.infos,
            vec!["TRS_ARMADURA3D: todas as barras da lista já são do TRSul; nada a desenhar"]
        );
        assert!(barras(&host).is_empty());
    }

    #[test]
    fn sem_lista_no_desenho_pede_o_ifc() {
        let mut host = FakeHost::default();
        executa(&mut host, "*");
        assert!(
            host.erros
                .iter()
                .any(|e| e.contains("importe o IFC com TRS_ARMADURAIFC")),
            "{:?}",
            host.erros
        );
        assert!(barras(&host).is_empty());
    }

    #[test]
    fn desenha_so_as_escolhidas_nas_camadas_de_cada_bitola() {
        let mut host = host_com(&lista_de_teste());
        executa(&mut host, "N1, N3");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let b = barras(&host);
        assert_eq!(b.len(), 3);
        assert!(b.iter().all(|x| x.pos != "4" && x.pos != "2"));
        assert!(
            b.iter()
                .filter(|x| x.pos == "1")
                .all(|x| x.camada == "ARM_8.0")
        );
        assert!(
            b.iter()
                .filter(|x| x.pos == "3")
                .all(|x| x.camada == "ARM_10.0")
        );
    }

    #[test]
    fn vertices_seguem_o_eixo_sem_trocar_x_e_y() {
        let mut host = host_com(&lista_de_teste());
        executa(&mut host, "N3, N4");
        let b = barras(&host);
        let n3 = b.iter().find(|x| x.pos == "3").expect("N3 desenhada");
        assert_eq!(n3.vertices, vec![[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]);
        let n4 = b.iter().find(|x| x.pos == "4").expect("N4 desenhada");
        assert_eq!(n4.vertices, vec![[10.1, 20.0, 0.5], [9.9, 23.0, 0.5]]);
        assert_eq!(n4.camada, "ARM_12.5");
    }

    #[test]
    fn xdata_tem_classe_versao_e_posicao() {
        let mut host = host_com(&lista_de_teste());
        executa(&mut host, "N3");
        let b = barras(&host);
        assert_eq!(b.len(), 1);
        assert_eq!(
            b[0].xdata,
            vec![
                XDataValue::String(CLASSE.into()),
                XDataValue::Integer16(1),
                XDataValue::String("3".into()),
            ]
        );
    }

    #[test]
    fn redesenhar_troca_so_as_escolhidas_e_abre_um_grupo_de_desfazer() {
        let mut host = host_com(&lista_de_teste());
        executa(&mut host, "*");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(barras(&host).len(), 4);
        let antes_n1: Vec<Handle> = barras(&host)
            .iter()
            .filter(|x| x.pos == "1")
            .map(|x| x.handle)
            .collect();
        let antes_n3: Vec<Handle> = barras(&host)
            .iter()
            .filter(|x| x.pos == "3")
            .map(|x| x.handle)
            .collect();
        host.infos.clear();
        host.sequencia.clear();

        executa(&mut host, "N1");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let depois = barras(&host);
        assert_eq!(depois.len(), 4, "troca, não soma");
        assert!(depois.iter().all(|x| !antes_n1.contains(&x.handle)));
        let n3_depois: Vec<Handle> = depois
            .iter()
            .filter(|x| x.pos == "3")
            .map(|x| x.handle)
            .collect();
        assert_eq!(n3_depois, antes_n3, "N3 não foi tocada");
        assert!(
            host.infos
                .iter()
                .any(|m| m == "TRS_ARMADURA3D: 2 barras de 1 posição desenhadas (2 apagadas)"),
            "{:?}",
            host.infos
        );
        let aberturas = host
            .sequencia
            .iter()
            .filter(|s| s.starts_with("begin:"))
            .count();
        let fechamentos = host.sequencia.iter().filter(|s| *s == "end").count();
        assert_eq!((aberturas, fechamentos), (1, 1));
        assert!(
            host.sequencia
                .first()
                .is_some_and(|s| s.starts_with("begin:"))
        );
        assert_eq!(host.sequencia.last().map(String::as_str), Some("end"));
    }

    #[test]
    fn mensagem_no_singular_e_posicao_sem_eixo_em_linha_propria() {
        let mut host = host_com(&lista_de_teste());
        executa(&mut host, "N3");
        assert!(
            host.infos
                .iter()
                .any(|m| m == "TRS_ARMADURA3D: 1 barra de 1 posição desenhada (0 apagadas)"),
            "{:?}",
            host.infos
        );
        host.infos.clear();
        executa(&mut host, "N1, N2");
        assert!(
            host.infos
                .iter()
                .any(|m| m == "N2 sem eixo 3D (reimporte o IFC)"),
            "{:?}",
            host.infos
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
    }

    #[test]
    fn so_posicao_sem_eixo_da_erro_proprio() {
        let mut host = host_com(&lista_de_teste());
        executa(&mut host, "N2");
        assert!(
            host.erros
                .iter()
                .any(|e| e == "TRS_ARMADURA3D: N2 sem eixo 3D (reimporte o IFC)"),
            "{:?}",
            host.erros
        );
        assert!(barras(&host).is_empty());
    }

    #[test]
    fn texto_invalido_ou_posicao_que_nao_existe_da_erro_sem_desenhar() {
        let mut host = host_com(&lista_de_teste());
        executa(&mut host, "N99");
        executa(&mut host, "5-3");
        assert_eq!(host.erros.len(), 2, "{:?}", host.erros);
        assert!(host.erros[0].contains("nenhuma das posições pedidas existe"));
        assert!(host.erros[1].contains("faixa invertida"));
        assert!(barras(&host).is_empty());
    }

    #[test]
    fn posicoes_que_nao_existem_entram_na_linha_de_ignoradas() {
        let mut host = host_com(&lista_de_teste());
        executa(&mut host, "N1, N90, N91");
        assert!(
            host.infos
                .iter()
                .any(|m| m == "posições ignoradas: N90, N91"),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn falha_ao_apagar_nao_cria_nada() {
        let mut host = host_com(&lista_de_teste());
        executa(&mut host, "*");
        let total = barras(&host).len();
        host.falha_remocao = true;
        host.sequencia.clear();
        host.infos.clear();
        executa(&mut host, "N1");
        assert!(
            host.erros
                .iter()
                .any(|e| e.contains("não foi possível apagar")),
            "{:?}",
            host.erros
        );
        assert_eq!(barras(&host).len(), total);
        assert!(!host.sequencia.iter().any(|s| s == "add"));
        assert!(host.infos.is_empty(), "{:?}", host.infos);
        // O grupo de desfazer abriu e fechou, mesmo com a falha (um grupo aberto contamina o próximo).
        assert!(
            host.sequencia
                .first()
                .is_some_and(|s| s.starts_with("begin:"))
        );
        assert_eq!(host.sequencia.last().map(String::as_str), Some("end"));
    }

    #[test]
    fn remocao_que_devolve_menos_respostas_da_erro_e_nao_cria() {
        let mut host = host_com(&lista_de_teste());
        executa(&mut host, "*");
        let total = barras(&host).len();
        host.remocao_vazia = true;
        host.sequencia.clear();
        executa(&mut host, "N1");
        assert!(
            host.erros
                .iter()
                .any(|e| e.contains("não foi possível apagar")),
            "{:?}",
            host.erros
        );
        assert_eq!(barras(&host).len(), total);
        assert!(!host.sequencia.iter().any(|s| s == "add"));
        assert_eq!(host.sequencia.last().map(String::as_str), Some("end"));
    }

    #[test]
    fn camada_de_cada_bitola_e_garantida_e_desenho_marca_sujo() {
        let mut host = host_com(&lista_de_teste());
        host.cria_camadas = true;
        executa(&mut host, "N1, N3");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(host.camadas.iter().any(|(nome, _)| nome == "ARM_8.0"));
        assert!(host.camadas.iter().any(|(nome, _)| nome == "ARM_10.0"));
        assert!(host.sujo, "criar barras marca o desenho como alterado");
    }

    #[test]
    fn base_que_recusa_barras_da_erro_com_contagem_e_sem_sucesso() {
        let mut host = host_com(&lista_de_teste());
        host.recusa_a_partir_de = Some(3);
        executa(&mut host, "*");
        assert!(
            host.erros
                .iter()
                .any(|e| e == "TRS_ARMADURA3D: o desenho recusou 2 de 4 barras"),
            "{:?}",
            host.erros
        );
        assert!(
            !host.infos.iter().any(|m| m.contains("desenhad")),
            "{:?}",
            host.infos
        );

        let mut vazia = host_com(&lista_de_teste());
        vazia.lote_vazio = true;
        executa(&mut vazia, "N1");
        assert!(
            vazia
                .erros
                .iter()
                .any(|e| e == "TRS_ARMADURA3D: o desenho recusou 2 de 2 barras"),
            "{:?}",
            vazia.erros
        );
    }

    #[test]
    fn criacao_em_lotes_de_5000() {
        let eixos: Vec<Vec<[f64; 3]>> = (0..5001u32)
            .map(|i| vec![[0.0, f64::from(i) * 0.01, 0.0], [1.0, 0.0, 0.0]])
            .collect();
        let lista = ListaDeFerros {
            posicoes: vec![posicao(1, Bitola::D8, eixos)],
            avisos: Vec::new(),
        };
        let mut host = host_com(&lista);
        executa(&mut host, "N1");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(host.lotes_adicionados, vec![5000, 1]);
        assert!(
            host.infos
                .iter()
                .any(|m| m == "TRS_ARMADURA3D: 5001 barras de 1 posição desenhadas (0 apagadas)"),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn pedido_vencido_nao_desenha() {
        let mut host = host_com(&lista_de_teste());
        let t = Instant::now();
        executar_com(&mut host, "N3", t, t + Duration::from_secs(11));
        assert!(
            host.erros.iter().any(|e| e.contains("venceu")),
            "{:?}",
            host.erros
        );
        assert!(barras(&host).is_empty());
        executar_com(&mut host, "N3", t, t);
        assert_eq!(barras(&host).len(), 1);
    }

    #[test]
    fn com_asterisco_sai_a_barra_de_posicao_que_perdeu_o_eixo() {
        let mut host = host_com(&lista_de_teste());
        executa(&mut host, "*");
        // N2 continua na lista, mas sem eixo: a barra 3D que sobrou dela (de uma importação antiga).
        let mut sobra = EntityType::Polyline3D(Polyline3D::from_points(vec![
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(1.0, 0.0, 0.0),
        ]));
        sobra.common_mut().layer = "ARM_8.0".to_owned();
        sobra.common_mut().extended_data.add_record(carimbo(2));
        host.add_entities(vec![sobra]);
        assert!(barras(&host).iter().any(|x| x.pos == "2"));

        // Sem `*`, a sobra fica (é posição escolhida que não tem eixo, não órfã).
        executa(&mut host, "N1");
        assert!(
            barras(&host).iter().any(|x| x.pos == "2"),
            "sem * a sobra fica"
        );

        // Com `*`, ela sai, e N2 segue sem eixo na mensagem.
        host.infos.clear();
        executa(&mut host, "*");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(barras(&host).iter().all(|x| x.pos != "2"));
        assert!(
            host.infos
                .iter()
                .any(|m| m == "TRS_ARMADURA3D: 4 barras de 3 posições desenhadas (5 apagadas)"),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn com_asterisco_as_orfas_saem_e_sem_asterisco_ficam() {
        let mut host = host_com(&lista_de_teste());
        executa(&mut host, "*");
        // A lista nova não tem mais N3: as barras dela viram órfãs.
        let mut lista = lista_de_teste();
        lista.posicoes.retain(|p| p.pos != 3);
        host.xrecords.insert(
            NOME_XRECORD.to_owned(),
            armaduras::lista_para_entradas(&lista),
        );

        executa(&mut host, "N1");
        assert!(
            barras(&host).iter().any(|x| x.pos == "3"),
            "sem * a órfã fica"
        );
        host.infos.clear();

        executa(&mut host, "*");
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(barras(&host).iter().all(|x| x.pos != "3"));
        assert!(
            host.infos
                .iter()
                .any(|m| m.contains("(4 apagadas; 1 órfã de posição que saiu da lista)")),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn lista_vazia_sem_conjuntos_segue_como_erro() {
        let mut host = host_com(&ListaDeFerros::default());
        executa(&mut host, "*");
        assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
        assert!(host.infos.is_empty(), "{:?}", host.infos);
    }
}

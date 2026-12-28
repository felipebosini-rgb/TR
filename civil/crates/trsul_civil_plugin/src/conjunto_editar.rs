//! `TRS_CONJUNTOEDITAR` (Etapa 6B, Parte 3D2): o usuário clica numa barra de um conjunto, a janela do `TRS_BARRA`
//! abre com o que foi digitado no lançamento, ele muda o que quiser, e o conjunto é refeito no mesmo lugar: mesmo
//! contorno, mesmo lado de referência (a âncora), mesma referência de corte. O id não muda; o N segue a regra do
//! `substituir` da biblioteca.
//!
//! Não se troca na edição o modo (por cotas × no contorno), o plano (no lugar × corte vertical) nem o contorno. Troca-se
//! o formato: vale como clicar de novo no mesmo lado. No corte vertical vale sempre a referência guardada (o campo de
//! cota da janela é ignorado). Vértice movido: a barra acompanha o lado. Vértice acrescentado ou tirado: erro, apague o
//! conjunto e lance de novo. No formato Livre (Parte 8A) a barra é a própria polilinha aberta: a edição a relê inteira,
//! e aceita vértice movido, acrescentado ou tirado.
//!
//! Três passos, como os outros comandos de conjunto: `PegarBarra` (clique na barra) → `TRS_CONJUNTOEDITAR_JANELA`
//! (abre a janela com os dados guardados) → `TRS_CONJUNTOEDITAR_EXECUTAR` (conta, troca as barras e o registro num só
//! grupo de desfazer). O pedido passa de um passo ao outro pelos estados `ALVO` e `EDICAO`, com a hora em que foi
//! guardado, pela mesma regra de prazo dos outros comandos.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

use aco_lista::conjunto::{NovoConjunto, RegistroConjuntos};
use civil_base::Ponto2;
use ocs_plugin_api::dialog::{DialogDef, DialogResponse, DialogValue};
use ocs_plugin_api::host::{CommandStep, EntityType, Handle, HostApi, InteractiveCommand};

use crate::armadura_3d::criar_em_lotes;
use crate::armar_dwg;
use crate::barra::{self, Escolhas, Formato, Modo, Planejado, Plano};
use crate::barra_contorno;
use crate::conjunto_dwg::{self, Remocao};
use crate::conjunto_editar_registro;
use crate::conjunto_janela::{self, Alvo, DadosJanela};
use crate::malha_dwg;
use crate::projeto::vencido;

/// Comando do usuário: pede a barra do conjunto a editar.
pub(crate) const COMANDO: &str = "TRS_CONJUNTOEDITAR";
/// Passo interno: resolve a barra clicada e abre a janela com os dados guardados.
pub(crate) const COMANDO_JANELA: &str = "TRS_CONJUNTOEDITAR_JANELA";
/// Passo interno: conta o conjunto editado, troca as barras e o registro.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_CONJUNTOEDITAR_EXECUTAR";

const ROTULO_DESFAZER: &str = "TRSul: editar conjunto";
const PREFIXO_BARRA: &str = "TRS_BARRA: ";
const HINT_UNDO: &str = "desfaça (undo) para voltar ao conjunto anterior";

/// Barra clicada e a hora do clique (`PegarBarra` → `COMANDO_JANELA`).
static ALVO: Mutex<Option<(Instant, Handle)>> = Mutex::new(None);

/// Dados da janela do conjunto e o que o usuário confirmou (o mapa da janela).
type Edicao = (DadosJanela, HashMap<String, DialogValue>);

/// Dados da janela e o que o usuário confirmou, com a hora da confirmação (`JanelaEditar` → `EXECUTAR`).
static EDICAO: Mutex<Option<(Instant, Edicao)>> = Mutex::new(None);

fn guardar_alvo(instante: Instant, handle: Handle) {
    if let Ok(mut guarda) = ALVO.lock() {
        *guarda = Some((instante, handle));
    }
}

fn guardar_edicao(instante: Instant, edicao: Edicao) {
    if let Ok(mut guarda) = EDICAO.lock() {
        *guarda = Some((instante, edicao));
    }
}

/// Mensagem com o prefixo deste comando: o de `TRS_BARRA` (do motor e da janela) é trocado pelo deste.
fn com_prefixo(motivo: String) -> String {
    let resto = motivo.strip_prefix(PREFIXO_BARRA).unwrap_or(&motivo);
    format!("{COMANDO}: {resto}")
}

/// Motivo sem o prefixo de `TRS_BARRA`, para entrar numa mensagem deste comando.
fn sem_prefixo(motivo: &str) -> &str {
    motivo.strip_prefix(PREFIXO_BARRA).unwrap_or(motivo)
}

/// Abre `TRS_CONJUNTOEDITAR`: pede a barra do conjunto a editar.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    host.start_interactive(Box::new(PegarBarra));
}

/// Passo de clique: a barra clicada. Clique no vazio não cancela: pede de novo.
struct PegarBarra;

impl InteractiveCommand for PegarBarra {
    fn prompt(&self) -> String {
        "TRS_CONJUNTOEDITAR: clique numa barra do conjunto a editar".into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::NeedPoint
    }

    fn needs_object_pick(&self) -> bool {
        true
    }

    fn on_object_pick(&mut self, handle: Handle, _pt: [f64; 3]) -> CommandStep {
        guardar_alvo(Instant::now(), handle);
        CommandStep::Dispatch(COMANDO_JANELA.into())
    }
}

/// Passo `TRS_CONJUNTOEDITAR_JANELA`: resolve a barra clicada e abre a janela. Com erro (não é barra de conjunto,
/// órfã, sem dados da janela), a mensagem sai e a janela não abre.
pub(crate) fn despachar_janela(host: &mut dyn HostApi) {
    let guardado = ALVO.lock().ok().and_then(|mut g| g.take());
    despachar_janela_com(host, guardado, Instant::now());
}

fn despachar_janela_com(
    host: &mut dyn HostApi,
    guardado: Option<(Instant, Handle)>,
    agora: Instant,
) {
    let Some((instante, handle)) = guardado else {
        host.push_error(&format!("{COMANDO_JANELA} é interno; use {COMANDO}"));
        return;
    };
    if vencido(instante, agora) {
        host.push_error(&format!(
            "o pedido de {COMANDO} venceu; rode {COMANDO} de novo"
        ));
        return;
    }
    match dados_da_barra(host, handle) {
        Ok((dados, pos)) => host.start_interactive(Box::new(JanelaEditar { dados, pos })),
        Err(motivo) => host.push_error(&motivo),
    }
}

/// Dados da janela da barra clicada e o N do conjunto. Erro, sem janela, se o objeto não é barra de conjunto, se o
/// conjunto não está no registro (barra órfã), se o conjunto não tem dados da janela, ou se o registro não se lê.
pub(crate) fn dados_da_barra(
    host: &dyn HostApi,
    handle: Handle,
) -> Result<(DadosJanela, u32), String> {
    let id = host
        .document()
        .get_entity(handle)
        .and_then(conjunto_dwg::id_do_carimbo)
        .ok_or_else(|| format!("{COMANDO}: o objeto clicado não é barra de conjunto"))?;
    let registro =
        conjunto_dwg::ler_registro(host).map_err(|motivo| format!("{COMANDO}: {motivo}"))?;
    let conjunto = registro
        .conjuntos
        .iter()
        .find(|c| c.id == id)
        .ok_or_else(|| {
            format!(
                "{COMANDO}: o conjunto {id} não está no registro (barra órfã); use TRS_CONJUNTOAPAGAR"
            )
        })?;
    // Conjunto de malha (TRS_MALHA): a edição é a da malha, não a do conjunto.
    if malha_dwg::ler(host).is_ok_and(|lido| lido.legiveis.iter().any(|m| m.contem(id))) {
        return Err(format!(
            "{COMANDO}: o conjunto N{} é de uma malha; use TRS_MALHAEDITAR",
            conjunto.pos
        ));
    }
    // Conjunto de armação de peça (TRS_ARMAR): a edição é a da peça, refazendo a armação dela.
    if armar_dwg::ler(host).is_ok_and(|lido| lido.legiveis.iter().any(|p| p.contem(id))) {
        return Err(format!(
            "{COMANDO}: o conjunto N{} é da armação de uma peça; use TRS_ARMAR na peça",
            conjunto.pos
        ));
    }
    // Leitura tolerante: só a linha deste id importa. Se ela é ilegível, ou não existe, não dá para editar.
    let (guardados, ilegiveis) = conjunto_janela::ler_tolerante_com_ids(host)
        .map_err(|motivo| format!("{COMANDO}: {motivo}"))?;
    if let Some(dados) = guardados.into_iter().find(|d| d.id == id) {
        return Ok((dados, conjunto.pos));
    }
    if ilegiveis.contains(&Some(id)) {
        return Err(format!(
            "{COMANDO}: os dados da janela do conjunto N{} estão ilegíveis; apague e lance de novo",
            conjunto.pos
        ));
    }
    Err(format!(
        "{COMANDO}: o conjunto N{} não guarda os dados da janela (lançado por versão anterior); apague e lance de novo",
        conjunto.pos
    ))
}

/// Janela de edição: a do `TRS_BARRA`, com os valores do lançamento como padrão.
struct JanelaEditar {
    dados: DadosJanela,
    pos: u32,
}

impl InteractiveCommand for JanelaEditar {
    fn prompt(&self) -> String {
        COMANDO.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(barra::janela_barra(
            &format!("TRSul: editar conjunto N{}", self.pos),
            &self.dados.campos,
        ))
    }

    fn on_dialog_response(&mut self, response: DialogResponse) -> CommandStep {
        match response {
            DialogResponse::Submitted(mapa) => {
                guardar_edicao(Instant::now(), (self.dados.clone(), mapa));
                CommandStep::Dispatch(COMANDO_EXECUTAR.into())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

/// Passo `TRS_CONJUNTOEDITAR_EXECUTAR`: refaz o conjunto com a janela confirmada.
pub(crate) fn executar(host: &mut dyn HostApi) {
    let guardado = EDICAO.lock().ok().and_then(|mut g| g.take());
    executar_com(host, guardado, Instant::now());
}

fn executar_com(host: &mut dyn HostApi, guardado: Option<(Instant, Edicao)>, agora: Instant) {
    let Some((instante, (dados, mapa))) = guardado else {
        host.push_error(&format!("{COMANDO_EXECUTAR} é interno; use {COMANDO}"));
        return;
    };
    if vencido(instante, agora) {
        host.push_error(&format!(
            "o pedido de {COMANDO} venceu; rode {COMANDO} de novo"
        ));
        return;
    }
    if let Err(motivo) = editar(host, &dados, &mapa) {
        host.push_error(&motivo);
    }
}

/// Refaz o conjunto com a janela editada: conta, troca no registro e no desenho, e guarda os dados da janela. Erro
/// antes de qualquer troca não muda nada; erro depois da troca vem com o que ficou e com o aviso de desfazer.
pub(crate) fn editar(
    host: &mut dyn HostApi,
    dados: &DadosJanela,
    mapa: &HashMap<String, DialogValue>,
) -> Result<(), String> {
    // Nome da peça conferido antes de qualquer troca (o campo vem da janela, como no lançamento).
    conjunto_janela::validar_nome_nos_campos(&conjunto_janela::campos_do_mapa(mapa), COMANDO)?;
    let e = barra::escolhas_de_edicao(mapa, dados.referencia.is_some());
    let planejado = planejar(host, dados, mapa, &e)?;
    let lista = conjunto_dwg::lista_do_desenho(host).map_err(|motivo| sem_troca(&motivo))?;
    let mut registro = conjunto_dwg::ler_registro(host).map_err(|motivo| sem_troca(&motivo))?;
    let novo = NovoConjunto {
        aco: e.aco,
        bitola: e.bitola,
        uso: planejado.montagem.uso,
        receita: planejado.montagem.receita.clone(),
        origem_m: planejado.pose.origem_m,
        eixo_x: planejado.pose.eixo_x,
        eixo_y: planejado.pose.eixo_y,
        distribuicao: planejado.montagem.distribuicao,
        cobrimento_cm: planejado.montagem.cobrimento_cm,
    };
    let pos = registro
        .substituir(&lista.unwrap_or_default(), dados.id, novo)
        .map_err(|erro| format!("{COMANDO}: {erro}"))?;
    let conjunto = registro
        .conjuntos
        .iter()
        .find(|c| c.id == dados.id)
        .ok_or_else(|| format!("{COMANDO}: conjunto {} não está no registro", dados.id))?;
    let entidades = barra::entidades_do_conjunto(conjunto).map_err(com_prefixo)?;
    let confirmados = conjunto_janela::campos_do_mapa(mapa);
    let novos = DadosJanela {
        id: dados.id,
        campos: match dados.alvo {
            // Conjunto convertido do Revit: a linha da janela é a da conversão, com o nome digitado.
            Alvo::Registro => conjunto_editar_registro::campos_da_janela(conjunto, &confirmados),
            _ => confirmados,
        },
        alvo: dados.alvo,
        referencia: planejado.referencia,
        ancora: planejado.ancora,
    };
    let aviso_janela = trocar_conjunto(host, &registro, dados.id, entidades, novos)?;
    host.push_info(&barra::mensagem_final(
        COMANDO,
        &e,
        &planejado.montagem,
        pos,
    ));
    if let Some(aviso) = planejado.aviso {
        host.push_info(&com_prefixo(aviso));
    }
    if let Some(aviso) = aviso_janela {
        host.push_info(&aviso);
    }
    Ok(())
}

/// Motivo de uma falha antes de qualquer troca: o registro e as barras seguem como estavam.
fn sem_troca(motivo: &str) -> String {
    format!("{COMANDO}: {motivo}; nada mudou")
}

/// Conta do conjunto convertido do Revit (Parte C3): o registro dele e a regra de `conjunto_editar_registro`.
fn planejar_registro(
    host: &dyn HostApi,
    dados: &DadosJanela,
    mapa: &HashMap<String, DialogValue>,
    e: &Escolhas,
) -> Result<Planejado, String> {
    let registro =
        conjunto_dwg::ler_registro(host).map_err(|motivo| format!("{COMANDO}: {motivo}"))?;
    let conjunto = registro
        .conjuntos
        .iter()
        .find(|c| c.id == dados.id)
        .ok_or_else(|| format!("{COMANDO}: o conjunto {} não está no registro", dados.id))?;
    conjunto_editar_registro::planejar(
        conjunto,
        &dados.campos,
        &conjunto_janela::campos_do_mapa(mapa),
        e,
    )
    .map_err(|motivo| {
        if motivo.starts_with(PREFIXO_BARRA) {
            com_prefixo(motivo)
        } else {
            motivo
        }
    })
}

/// Conta do conjunto editado, sem desenhar. A troca de modo ou de família de plano (no lugar × corte vertical) não é
/// feita aqui: sai o erro. No contorno, o contorno é lido de novo pelo handle e servido pela âncora guardada.
fn planejar(
    host: &dyn HostApi,
    dados: &DadosJanela,
    mapa: &HashMap<String, DialogValue>,
    e: &Escolhas,
) -> Result<Planejado, String> {
    let modo_do_lancamento = match dados.alvo {
        Alvo::Ponto(_) => Modo::PorCotas,
        Alvo::Lado { .. } => Modo::NoContorno,
        Alvo::Registro => return planejar_registro(host, dados, mapa, e),
    };
    let mesma_familia = (e.plano == Plano::NoLugar) == dados.referencia.is_none();
    if e.modo != modo_do_lancamento || !mesma_familia {
        return Err(format!(
            "{COMANDO}: o lançamento (modo e plano) não se troca na edição; apague e lance de novo"
        ));
    }
    match dados.alvo {
        Alvo::Ponto(ponto) => barra::planejar_por_cotas(e, ponto).map_err(com_prefixo),
        Alvo::Lado { handle, clique } => {
            let (contorno, elevacao_m) = contorno_da_barra(host, handle, e.formato)?;
            let Some(ancora) = dados.ancora else {
                return Err(format!(
                    "{COMANDO}: o conjunto não guarda a âncora do lançamento; apague e lance de novo"
                ));
            };
            barra::validar_sem_contorno(e).map_err(com_prefixo)?;
            barra::planejar_no_contorno(
                e,
                &contorno,
                elevacao_m,
                clique,
                Some(ancora),
                dados.referencia,
            )
            .map_err(com_prefixo)
        }
        Alvo::Registro => planejar_registro(host, dados, mapa, e),
    }
}

/// Vértices da polilinha guardada no lançamento: tem de existir e servir ao formato da janela (fechada, ou aberta no
/// Livre; lados retos, no plano XY).
fn contorno_da_barra(
    host: &dyn HostApi,
    handle: Handle,
    formato: Formato,
) -> Result<(Vec<Ponto2>, f64), String> {
    let lido = match host.document().get_entity(handle) {
        Some(entidade) => barra_contorno::entidade_do_lado(entidade, formato),
        None => Err("a polilinha não existe mais".to_owned()),
    };
    lido.map_err(|motivo| {
        format!(
            "{COMANDO}: o contorno do conjunto não existe mais ou não serve ({}); apague e lance de novo",
            sem_prefixo(&motivo)
        )
    })
}

/// Troca as barras e o registro num só grupo de desfazer: apaga as barras do id, cria as novas, grava o registro e
/// guarda os dados da janela. Devolve o aviso dos dados da janela (linhas ilegíveis puladas, ou a falha), se houver.
fn trocar_conjunto(
    host: &mut dyn HostApi,
    registro: &RegistroConjuntos,
    id: u32,
    entidades: Vec<EntityType>,
    novos: DadosJanela,
) -> Result<Option<String>, String> {
    let mut mudou = false;
    host.begin_undo_group(ROTULO_DESFAZER);
    let resultado = trocar_barras_e_registro(host, registro, id, entidades, novos, &mut mudou);
    host.end_undo_group();
    if mudou {
        host.set_dirty();
    }
    resultado
}

fn trocar_barras_e_registro(
    host: &mut dyn HostApi,
    registro: &RegistroConjuntos,
    id: u32,
    entidades: Vec<EntityType>,
    novos: DadosJanela,
    mudou: &mut bool,
) -> Result<Option<String>, String> {
    let antigas = conjunto_dwg::handles_dos_conjuntos(host, &[id]);
    let remocao = conjunto_dwg::apagar_entidades(host, &antigas);
    *mudou |= remocao.saiu > 0;
    if remocao.recusou > 0 {
        return Err(recusa_apagar(remocao));
    }
    let total = entidades.len();
    let criadas = criar_em_lotes(host, entidades);
    *mudou |= criadas > 0;
    if criadas != total {
        let ficaram = barra::apagar_do_conjunto(host, id);
        let motivo = barra::com_ficaram(barra::mensagem_recusa(total, criadas), ficaram);
        return Err(format!("{COMANDO}: {motivo}; {HINT_UNDO}"));
    }
    if let Err(motivo) = conjunto_dwg::gravar_registro(host, registro) {
        let ficaram = barra::apagar_do_conjunto(host, id);
        return Err(format!(
            "{COMANDO}: {}; {HINT_UNDO}",
            barra::com_ficaram(motivo, ficaram)
        ));
    }
    Ok(
        match conjunto_janela::atualizar(host, registro, Some(novos)) {
            Ok(0) => None,
            Ok(perdidos) => Some(conjunto_janela::aviso_perdidos(COMANDO, perdidos)),
            Err(motivo) => Some(format!(
                "{COMANDO}: aviso: os dados da janela não foram atualizados ({motivo}); a próxima edição pode mostrar os valores anteriores"
            )),
        },
    )
}

/// Mensagem de remoção que a base recusou: quantas barras ficaram, e quantas já saíram (o undo as traz de volta).
fn recusa_apagar(remocao: Remocao) -> String {
    let mut texto = format!(
        "{COMANDO}: o desenho recusou apagar {} barra(s) (camada travada?); nada mudou no registro",
        remocao.recusou
    );
    if remocao.saiu > 0 {
        texto.push_str(&format!(
            "; {} barra(s) já saíram do desenho: desfaça (undo) para trazê-las de volta",
            remocao.saiu
        ));
    }
    texto
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use crate::conjunto_dwg::{NOME_CONJUNTOS, id_do_carimbo, ler_registro};
    use crate::conjunto_janela::{Ancora, CampoJanela, NOME_JANELA};
    use crate::teste_host::FakeHost;
    use aco_lista::encosto::Distribuicao;
    use aco_lista::formato::{Receita, UsoDobra};
    use aco_lista::{Aco, Bitola, ListaDeFerros};
    use ocs_plugin_api::host::document::entities::LwPolyline;
    use ocs_plugin_api::host::document::types::Vector2;
    use ocs_plugin_api::host::{XRecordEntry, XRecordValue};

    #[test]
    fn conjunto_convertido_modo_trocado_da_erro_e_nada_muda() {
        let mut host = FakeHost::default();
        let mut registro = RegistroConjuntos::default();
        let novo = NovoConjunto {
            aco: Aco::CA50,
            bitola: Bitola::D10,
            uso: UsoDobra::Barra,
            receita: Receita::reta(300.0),
            origem_m: [0.0; 3],
            eixo_x: [1.0, 0.0, 0.0],
            eixo_y: [0.0, 1.0, 0.0],
            distribuicao: Distribuicao::unica(),
            cobrimento_cm: 0.0,
        };
        registro
            .inserir(&ListaDeFerros::default(), novo)
            .expect("inserir");
        conjunto_dwg::gravar_registro(&mut host, &registro).expect("gravar");
        let dados = DadosJanela {
            id: 1,
            campos: Vec::new(),
            alvo: Alvo::Registro,
            referencia: None,
            ancora: None,
        };
        for modo in [0, 1] {
            let index = DialogValue::Choice {
                index: modo,
                text: String::new(),
            };
            assert_eq!(
                editar(&mut host, &dados, &mapa_u(&[("modo", index)])),
                Err(
                    "TRS_CONJUNTOEDITAR: o lançamento (modo e plano) não se troca na edição; apague e lance de novo"
                        .to_owned()
                )
            );
        }
        assert_eq!(ler_registro(&host), Ok(registro));
    }

    /// Mapa como a janela devolve: U (índice 2), CA-50, Ø12,5 (índice 4), cotas 56/_/56, sem ganchos, cobrimento 5,
    /// peça 3 m, espaçamento 15, quantidade vazia, no contorno e no lugar. `pares` troca ou acrescenta campos.
    fn mapa_u(pares: &[(&str, DialogValue)]) -> HashMap<String, DialogValue> {
        let choice = |index: usize| DialogValue::Choice {
            index,
            text: String::new(),
        };
        let texto = |s: &str| DialogValue::Text(s.to_owned());
        let mut mapa: HashMap<String, DialogValue> = HashMap::new();
        mapa.insert("modo".into(), choice(0));
        mapa.insert("plano".into(), choice(0));
        mapa.insert("cota_ref".into(), texto("0"));
        mapa.insert("formato".into(), choice(2));
        mapa.insert("aco".into(), choice(0));
        mapa.insert("bitola".into(), choice(4));
        mapa.insert("a".into(), texto("56"));
        mapa.insert("b".into(), texto(""));
        mapa.insert("c".into(), texto("56"));
        mapa.insert("gancho_inicio".into(), choice(0));
        mapa.insert("gancho_fim".into(), choice(0));
        mapa.insert("cobrimento".into(), texto("5"));
        mapa.insert("peca".into(), texto("3"));
        mapa.insert("espacamento".into(), texto("15"));
        mapa.insert("quantidade".into(), texto(""));
        for (chave, valor) in pares {
            mapa.insert((*chave).to_owned(), valor.clone());
        }
        mapa
    }

    /// Polilinha fechada anti-horária (0; 0) (4; 0) (4; 0,3) (0; 0,3), elevação 0: o contorno do A10.
    fn contorno_a10(host: &mut FakeHost) -> Handle {
        let mut p = LwPolyline::from_points(vec![
            Vector2::new(0.0, 0.0),
            Vector2::new(4.0, 0.0),
            Vector2::new(4.0, 0.3),
            Vector2::new(0.0, 0.3),
        ]);
        p.is_closed = true;
        host.add_entity(EntityType::LwPolyline(p))
    }

    /// Lança o U do A10 no contorno, pelo mesmo caminho do `TRS_BARRA` (janela → clique), e devolve o conjunto (id 1).
    fn lancar_u(host: &mut FakeHost, h: Handle, mapa: &HashMap<String, DialogValue>) {
        let e = barra::escolhas_de(mapa);
        let nova = barra::desenhar_no_contorno_com(
            host,
            &e,
            h,
            [4.02, 0.15, 0.0],
            None,
            None,
            conjunto_janela::campos_do_mapa(mapa),
        );
        assert!(nova.is_none());
        assert!(host.erros.is_empty(), "{:?}", host.erros);
    }

    /// Edita o conjunto `id` pela janela confirmada com `mapa`: o que `TRS_CONJUNTOEDITAR` faz depois do clique.
    fn editar_barra(host: &mut FakeHost, id: u32, mapa: &HashMap<String, DialogValue>) {
        let h = handle_da_barra(host, id);
        let (dados, _) = dados_da_barra(host, h).expect("dados da barra");
        executar_com(
            host,
            Some((Instant::now(), (dados, mapa.clone()))),
            Instant::now(),
        );
    }

    #[test]
    fn nome_da_peca_se_guarda_relê_e_se_mantem_na_edicao() {
        let mut host = FakeHost::default();
        let h = contorno_a10(&mut host);
        let mapa = mapa_u(&[(
            conjunto_janela::ID_NOME_PECA,
            DialogValue::Text("BL-1".to_owned()),
        )]);
        lancar_u(&mut host, h, &mapa);
        let nomes = crate::conjuntos_ifc::nomes_de_peca(&host).expect("nomes");
        assert_eq!(nomes.get(&1).map(String::as_str), Some("BL-1"));
        // A edição reabre a janela com o nome do lançamento e, confirmada sem troca, mantém o mesmo nome.
        let (dados, _) = dados_da_barra(&host, handle_da_barra(&host, 1)).expect("dados");
        assert_eq!(conjunto_janela::nome_dos_campos(&dados.campos), "BL-1");
        editar_barra(&mut host, 1, &mapa);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let nomes = crate::conjuntos_ifc::nomes_de_peca(&host).expect("nomes");
        assert_eq!(nomes.get(&1).map(String::as_str), Some("BL-1"));
        // Nome com separador recusa a edição antes de qualquer troca.
        let ruim = mapa_u(&[(
            conjunto_janela::ID_NOME_PECA,
            DialogValue::Text("BL;1".to_owned()),
        )]);
        let antes = barras(&host, 1);
        editar_barra(&mut host, 1, &ruim);
        assert!(
            host.erros
                .iter()
                .any(|e| e.starts_with("TRS_CONJUNTOEDITAR: nome da peça")),
            "{:?}",
            host.erros
        );
        assert_eq!(barras(&host, 1), antes);
    }

    /// Barras (polilinhas) com o carimbo do id: vértices e camada de cada uma, em ordem fixa (a ordem do desenho muda
    /// quando uma entidade sai, por isso não se compara pela posição no documento).
    fn barras(host: &FakeHost, id: u32) -> Vec<(Vec<[f64; 3]>, String)> {
        let mut todas: Vec<(Vec<[f64; 3]>, String)> = host
            .doc
            .entities()
            .filter(|e| id_do_carimbo(e) == Some(id))
            .filter_map(|e| match e {
                EntityType::Polyline3D(p) => Some((
                    p.vertices
                        .iter()
                        .map(|v| [v.position.x, v.position.y, v.position.z])
                        .collect(),
                    e.common().layer.clone(),
                )),
                _ => None,
            })
            .collect();
        todas.sort_by_key(|a| format!("{:?}", a.0));
        todas
    }

    /// Z (m) de cada barra, em ordem crescente.
    fn zs(host: &FakeHost, id: u32) -> Vec<f64> {
        let mut z: Vec<f64> = barras(host, id).iter().map(|(v, _)| v[0][2]).collect();
        z.sort_by(f64::total_cmp);
        z
    }

    fn perto(x: f64, y: f64) -> bool {
        (x - y).abs() <= 1e-6
    }

    /// Ponta inicial e final (x) da primeira barra de z mínimo, em m.
    fn pontas_x(host: &FakeHost, id: u32) -> (f64, f64) {
        let mut todas = barras(host, id);
        todas.sort_by(|a, b| a.0[0][2].total_cmp(&b.0[0][2]));
        let primeira = &todas[0].0;
        (primeira[0][0], primeira[primeira.len() - 1][0])
    }

    /// Cria o desenho do A10 com o U (21 barras, N1) e devolve (host, contorno).
    fn desenho_a10() -> (FakeHost, Handle) {
        let mut host = FakeHost::default();
        let h = contorno_a10(&mut host);
        lancar_u(&mut host, h, &mapa_u(&[]));
        (host, h)
    }

    fn registro_de(host: &FakeHost) -> RegistroConjuntos {
        ler_registro(host).expect("registro")
    }

    #[test]
    fn caso_a_espacamento_10_da_30_barras_e_mantem_a_janela_do_lancamento() {
        let (mut host, _) = desenho_a10();
        assert_eq!(barras(&host, 1).len(), 21);
        editar_barra(
            &mut host,
            1,
            &mapa_u(&[("espacamento", DialogValue::Text("10".into()))]),
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let z = zs(&host, 1);
        assert_eq!(z.len(), 30);
        assert!(perto(z[0], 0.05625) && perto(z[29], 2.94375), "{z:?}");
        assert!(perto(z[1] - z[0], 0.0995689655), "{}", z[1] - z[0]);
        assert_eq!(registro_de(&host).conjuntos[0].pos, 1);
        assert!(
            barras(&host, 1)
                .iter()
                .all(|(_, camada)| camada == "ARM_12.5")
        );
        let (ini, fim) = pontas_x(&host, 1);
        assert!(perto(ini, 3.39) && perto(fim, 3.39), "{ini} {fim}");
    }

    #[test]
    fn caso_b_bitola_10_troca_a_camada_e_o_passo() {
        let (mut host, _) = desenho_a10();
        editar_barra(
            &mut host,
            1,
            &mapa_u(&[
                ("espacamento", DialogValue::Text("10".into())),
                (
                    "bitola",
                    DialogValue::Choice {
                        index: 3,
                        text: String::new(),
                    },
                ),
            ]),
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let z = zs(&host, 1);
        assert_eq!(z.len(), 30);
        assert!(perto(z[0], 0.055) && perto(z[29], 2.945), "{z:?}");
        assert!(perto(z[1] - z[0], 0.0996551724), "{}", z[1] - z[0]);
        // Camada da bitola: a do Ø10 pela mesma função que o desenho usa.
        let camada = crate::armadura_corte::camada_bitola(0.01);
        assert!(barras(&host, 1).iter().all(|(_, c)| *c == camada));
        assert!(!barras(&host, 1).iter().any(|(_, c)| c == "ARM_12.5"));
    }

    #[test]
    fn caso_c_contorno_movido_segue_o_contorno_novo_pelos_lados_guardados() {
        let (mut host, h) = desenho_a10();
        // Move os vértices 1 e 2 de x = 4 para x = 5 (o U fica com a perna de 500 cm).
        if let Some(EntityType::LwPolyline(pl)) = host.doc.get_entity_mut(h) {
            pl.vertices[1].location.x = 5.0;
            pl.vertices[2].location.x = 5.0;
        }
        editar_barra(&mut host, 1, &mapa_u(&[]));
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(barras(&host, 1).len(), 21);
        let (ini, fim) = pontas_x(&host, 1);
        assert!(perto(ini, 4.39) && perto(fim, 4.39), "{ini} {fim}");
        assert_eq!(registro_de(&host).conjuntos[0].distribuicao.n, 21);
    }

    #[test]
    fn erro_do_contorno_sai_sem_o_prefixo_de_trs_barra() {
        let (mut host, h) = desenho_a10();
        // Um vértice com arco: o contorno deixa de servir (só lados retos).
        if let Some(EntityType::LwPolyline(pl)) = host.doc.get_entity_mut(h) {
            pl.vertices[0].bulge = 0.5;
        }
        let antes = barras(&host, 1);
        let (dados, _) = dados_da_barra(&host, handle_da_barra(&host, 1)).expect("dados");
        let erro = editar(
            &mut host,
            &dados,
            &mapa_u(&[("espacamento", DialogValue::Text("10".into()))]),
        )
        .unwrap_err();
        assert!(
            erro.contains("não serve (contorno com arco ainda não é aceito (só lados retos))"),
            "{erro}"
        );
        assert!(!erro.contains("TRS_BARRA"), "{erro}");
        assert_eq!(barras(&host, 1), antes);
    }

    #[test]
    fn dados_da_barra_devolve_o_n_do_conjunto_clicado() {
        let mut host = FakeHost::default();
        let h = contorno_a10(&mut host);
        lancar_u(&mut host, h, &mapa_u(&[]));
        // Segundo conjunto com a cota a = 70 (a chave é cotas, desvios e ganchos): outro conjunto, com N2.
        let mapa = mapa_u(&[("a", DialogValue::Text("70".into()))]);
        let e = barra::escolhas_de(&mapa);
        barra::desenhar_no_contorno_com(
            &mut host,
            &e,
            h,
            [4.02, 0.15, 0.0],
            None,
            None,
            conjunto_janela::campos_do_mapa(&mapa),
        );
        let id2 = barras_ids(&host).into_iter().max().expect("id 2");
        let (_, pos) =
            dados_da_barra(&host, handle_da_barra(&host, id2)).expect("dados do segundo");
        assert_eq!(pos, 2);
    }

    #[test]
    fn barra_recusada_no_meio_apaga_as_criadas_e_manda_desfazer() {
        let (mut host, _) = desenho_a10();
        let (dados, _) = dados_da_barra(&host, handle_da_barra(&host, 1)).expect("dados");
        // A base recusa a 5ª barra nova: quatro entram, e a troca tem de desfazer essas quatro.
        host.pedidas = 0;
        host.recusa_a_partir_de = Some(5);
        let erro = editar(
            &mut host,
            &dados,
            &mapa_u(&[("espacamento", DialogValue::Text("10".into()))]),
        )
        .unwrap_err();
        assert!(erro.contains("recusou"), "{erro}");
        assert!(
            erro.ends_with("; desfaça (undo) para voltar ao conjunto anterior"),
            "{erro}"
        );
        assert!(barras(&host, 1).is_empty(), "{:?}", barras(&host, 1));
    }

    #[test]
    fn executar_com_erro_vai_para_a_mensagem() {
        let (mut host, h) = desenho_a10();
        assert!(host.remove_entity(h));
        let (dados, _) = dados_da_barra(&host, handle_da_barra(&host, 1)).expect("dados");
        let agora = Instant::now();
        executar_com(
            &mut host,
            Some((
                agora,
                (
                    dados,
                    mapa_u(&[("espacamento", DialogValue::Text("10".into()))]),
                ),
            )),
            agora,
        );
        assert!(
            host.erros.last().is_some_and(
                |m| m.starts_with("TRS_CONJUNTOEDITAR: o contorno do conjunto não existe mais")
            ),
            "{:?}",
            host.erros
        );
    }

    #[test]
    fn remocao_sem_nada_criado_marca_o_desenho_sujo() {
        let (mut host, _) = desenho_a10();
        let (dados, _) = dados_da_barra(&host, handle_da_barra(&host, 1)).expect("dados");
        host.sujo = false;
        // A base recusa a 1ª barra nova: as 21 antigas saem e nenhuma entra; o desenho mudou.
        host.pedidas = 0;
        host.recusa_a_partir_de = Some(1);
        let _ = editar(
            &mut host,
            &dados,
            &mapa_u(&[("espacamento", DialogValue::Text("10".into()))]),
        );
        assert!(
            host.sujo,
            "remover barras sem criar nenhuma tem de marcar o desenho sujo"
        );
    }

    #[test]
    fn aviso_de_folga_da_edicao_sai_com_o_prefixo_deste_comando() {
        let (mut host, _) = desenho_a10();
        editar_barra(
            &mut host,
            1,
            &mapa_u(&[
                (
                    "formato",
                    DialogValue::Choice {
                        index: 0,
                        text: String::new(),
                    },
                ),
                ("a", DialogValue::Text("500".into())),
            ]),
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            host.infos
                .iter()
                .any(|m| m == "TRS_CONJUNTOEDITAR: aviso: a barra encosta ou sai do contorno"),
            "{:?}",
            host.infos
        );
    }

    /// Handle de uma barra do conjunto `id` (a primeira que aparece no desenho).
    fn handle_da_barra(host: &FakeHost, id: u32) -> Handle {
        host.doc
            .entities()
            .find(|e| id_do_carimbo(e) == Some(id))
            .map(|e| e.common().handle)
            .expect("barra")
    }

    #[test]
    fn janela_do_conjunto_vem_com_os_valores_do_lancamento() {
        let (mut host, _) = desenho_a10();
        let h = handle_da_barra(&host, 1);
        despachar_janela_com(&mut host, Some((Instant::now(), h)), Instant::now());
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(
            host.titulos.last().map(String::as_str),
            Some("TRSul: editar conjunto N1")
        );
        let janela = host.janela_aberta.take().expect("janela");
        let dialogo = janela.modal_dialog().expect("diálogo");
        // Formato U (índice 2) e cota c «56» aparecem como padrão da janela.
        let formato = dialogo
            .rows
            .iter()
            .flat_map(|r| r.controls.iter())
            .find_map(|c| match c {
                ocs_plugin_api::dialog::DialogControl::Choice {
                    id, default_index, ..
                } if id == "formato" => Some(*default_index),
                _ => None,
            });
        assert_eq!(formato, Some(2));
        let c = dialogo
            .rows
            .iter()
            .flat_map(|r| r.controls.iter())
            .find_map(|c| match c {
                ocs_plugin_api::dialog::DialogControl::Text { id, default, .. } if id == "c" => {
                    Some(default.clone())
                }
                _ => None,
            });
        assert_eq!(c.as_deref(), Some("56"));
    }

    #[test]
    fn por_cotas_troca_a_cota_a_e_refaz_no_ponto_guardado() {
        let mut host = FakeHost::default();
        let mapa = mapa_u(&[
            (
                "modo",
                DialogValue::Choice {
                    index: 1,
                    text: String::new(),
                },
            ),
            ("b", DialogValue::Text("20".into())),
            ("peca", DialogValue::Text(String::new())),
        ]);
        let e = barra::escolhas_de(&mapa);
        barra::desenhar(
            &mut host,
            &e,
            [1.0, 2.0, 0.0],
            conjunto_janela::campos_do_mapa(&mapa),
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let antes = barras(&host, 1)[0].0.clone();
        let nova = mapa_u(&[
            (
                "modo",
                DialogValue::Choice {
                    index: 1,
                    text: String::new(),
                },
            ),
            ("b", DialogValue::Text("20".into())),
            ("peca", DialogValue::Text(String::new())),
            ("a", DialogValue::Text("70".into())),
        ]);
        editar_barra(&mut host, 1, &nova);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let depois = barras(&host, 1)[0].0.clone();
        assert_ne!(antes, depois);
        assert!(
            perto(depois[0][0], 1.0) && perto(depois[0][1], 2.0),
            "{depois:?}"
        );
        let guardados = conjunto_janela::ler(&host).expect("ler");
        assert!(
            guardados.iter().all(|d| d.ancora.is_none()),
            "{guardados:?}"
        );
    }

    #[test]
    fn trocar_modo_ou_familia_de_plano_da_erro_e_nada_muda() {
        let (mut host, _) = desenho_a10();
        let antes = barras(&host, 1);
        let reg_antes = registro_de(&host);
        // Por cotas no lugar do contorno.
        let (dados, _) = dados_da_barra(&host, handle_da_barra(&host, 1)).expect("dados");
        let por_cotas = mapa_u(&[(
            "modo",
            DialogValue::Choice {
                index: 1,
                text: String::new(),
            },
        )]);
        assert_eq!(
            editar(&mut host, &dados, &por_cotas),
            Err("TRS_CONJUNTOEDITAR: o lançamento (modo e plano) não se troca na edição; apague e lance de novo".to_owned())
        );
        // Corte vertical num lançamento no lugar.
        let vertical = mapa_u(&[(
            "plano",
            DialogValue::Choice {
                index: 1,
                text: String::new(),
            },
        )]);
        assert!(editar(&mut host, &dados, &vertical).is_err());
        assert_eq!(barras(&host, 1), antes);
        assert_eq!(registro_de(&host), reg_antes);
    }

    #[test]
    fn contorno_apagado_da_erro_com_o_n_e_nada_muda() {
        let (mut host, h) = desenho_a10();
        let antes = barras(&host, 1);
        assert!(host.remove_entity(h));
        let (dados, _) = dados_da_barra(&host, handle_da_barra(&host, 1)).expect("dados");
        let erro = editar(
            &mut host,
            &dados,
            &mapa_u(&[("espacamento", DialogValue::Text("10".into()))]),
        )
        .unwrap_err();
        assert!(
            erro.starts_with(
                "TRS_CONJUNTOEDITAR: o contorno do conjunto não existe mais ou não serve ("
            ),
            "{erro}"
        );
        assert!(erro.ends_with("); apague e lance de novo"), "{erro}");
        assert!(erro.contains("(a polilinha não existe mais)"), "{erro}");
        assert_eq!(barras(&host, 1), antes);
    }

    #[test]
    fn barra_orfa_e_conjunto_sem_dados_e_nao_barra_nao_abrem_janela() {
        let (mut host, h) = desenho_a10();
        // Não barra: a polilinha do contorno.
        despachar_janela_com(&mut host, Some((Instant::now(), h)), Instant::now());
        assert_eq!(
            host.erros.last().map(String::as_str),
            Some("TRS_CONJUNTOEDITAR: o objeto clicado não é barra de conjunto")
        );
        assert_eq!(host.janelas, 0);
        // Órfã: o registro perdeu o conjunto mas a barra ficou.
        let mut reg = registro_de(&host);
        reg.remover(1);
        conjunto_dwg::gravar_registro(&mut host, &reg).expect("gravar");
        let h1 = handle_da_barra(&host, 1);
        despachar_janela_com(&mut host, Some((Instant::now(), h1)), Instant::now());
        assert_eq!(
            host.erros.last().map(String::as_str),
            Some(
                "TRS_CONJUNTOEDITAR: o conjunto 1 não está no registro (barra órfã); use TRS_CONJUNTOAPAGAR"
            )
        );
        assert_eq!(host.janelas, 0);
    }

    #[test]
    fn conjunto_sem_dados_da_janela_nao_abre_e_manda_apagar() {
        let (mut host, _) = desenho_a10();
        host.xrecords.remove(NOME_JANELA);
        let h1 = handle_da_barra(&host, 1);
        despachar_janela_com(&mut host, Some((Instant::now(), h1)), Instant::now());
        assert_eq!(
            host.erros.last().map(String::as_str),
            Some(
                "TRS_CONJUNTOEDITAR: o conjunto N1 não guarda os dados da janela (lançado por versão anterior); apague e lance de novo"
            )
        );
        assert_eq!(host.janelas, 0);
    }

    #[test]
    fn camada_travada_recusa_e_registro_e_dados_ficam_iguais() {
        let (mut host, _) = desenho_a10();
        let reg_antes = registro_de(&host);
        let dados_antes = conjunto_janela::ler(&host).expect("dados");
        host.falha_remocao = true;
        let (dados, _) = dados_da_barra(&host, handle_da_barra(&host, 1)).expect("dados");
        let erro = editar(
            &mut host,
            &dados,
            &mapa_u(&[("espacamento", DialogValue::Text("10".into()))]),
        )
        .unwrap_err();
        assert!(erro.starts_with("TRS_CONJUNTOEDITAR: o desenho recusou apagar 21 barra(s) (camada travada?); nada mudou no registro"), "{erro}");
        assert_eq!(registro_de(&host), reg_antes);
        assert_eq!(conjunto_janela::ler(&host).expect("dados"), dados_antes);
    }

    #[test]
    fn dois_iguais_em_n1_e_n2_pela_regra_f_e_de_volta_a_n1_pela_regra_d() {
        let mut host = FakeHost::default();
        let h = contorno_a10(&mut host);
        lancar_u(&mut host, h, &mapa_u(&[]));
        // Segundo conjunto igual, num lugar diferente (o mesmo contorno, clique do outro lado).
        let mapa = mapa_u(&[]);
        let e = barra::escolhas_de(&mapa);
        barra::desenhar_no_contorno_com(
            &mut host,
            &e,
            h,
            [4.02, 0.15, 0.0],
            None,
            None,
            conjunto_janela::campos_do_mapa(&mapa),
        );
        assert_eq!(
            registro_de(&host)
                .conjuntos
                .iter()
                .map(|c| c.pos)
                .collect::<Vec<_>>(),
            vec![1, 1]
        );
        // Edita o id 2 com a cota a = 70 (muda a chave, que é cotas, desvios e ganchos): vira outro conjunto, com N2.
        let id2 = barras_ids(&host).into_iter().max().expect("id 2");
        editar_barra(
            &mut host,
            id2,
            &mapa_u(&[("a", DialogValue::Text("70".into()))]),
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let pos_do = |reg: &RegistroConjuntos, id: u32| {
            reg.conjuntos.iter().find(|c| c.id == id).map(|c| c.pos)
        };
        assert_eq!(pos_do(&registro_de(&host), id2), Some(2));
        assert_eq!(pos_do(&registro_de(&host), 1), Some(1));
        // Volta o id 2 para a cota 56, igual ao do id 1: volta a N1.
        editar_barra(&mut host, id2, &mapa_u(&[]));
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(pos_do(&registro_de(&host), id2), Some(1));
    }

    /// Ids de conjunto presentes no desenho, em ordem.
    fn barras_ids(host: &FakeHost) -> Vec<u32> {
        let mut ids: Vec<u32> = host.doc.entities().filter_map(id_do_carimbo).collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    #[test]
    fn conjunto_sozinho_que_muda_de_bitola_mantem_o_n() {
        let (mut host, _) = desenho_a10();
        editar_barra(
            &mut host,
            1,
            &mapa_u(&[(
                "bitola",
                DialogValue::Choice {
                    index: 3,
                    text: String::new(),
                },
            )]),
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(registro_de(&host).conjuntos[0].pos, 1);
        assert_eq!(
            registro_de(&host).conjuntos[0].bitola,
            aco_lista::Bitola::D10
        );
    }

    #[test]
    fn a_edicao_e_um_so_grupo_de_desfazer() {
        let (mut host, _) = desenho_a10();
        let antes = host
            .eventos
            .iter()
            .filter(|s| s.starts_with("begin:"))
            .count();
        editar_barra(
            &mut host,
            1,
            &mapa_u(&[("espacamento", DialogValue::Text("10".into()))]),
        );
        let depois = host
            .eventos
            .iter()
            .filter(|s| s.starts_with("begin:"))
            .count();
        assert_eq!(depois - antes, 1);
        assert!(
            host.eventos
                .iter()
                .any(|s| s == "begin:TRSul: editar conjunto")
        );
    }

    #[test]
    fn dados_da_janela_guardam_os_campos_novos_e_uma_linha_so() {
        let (mut host, _) = desenho_a10();
        editar_barra(
            &mut host,
            1,
            &mapa_u(&[("espacamento", DialogValue::Text("10".into()))]),
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let dados = conjunto_janela::ler(&host).expect("dados");
        assert_eq!(dados.len(), 1);
        assert!(dados[0].campos.contains(&(
            "espacamento".to_owned(),
            CampoJanela::Texto("10".to_owned())
        )));
        assert!(matches!(dados[0].alvo, Alvo::Lado { .. }));
        assert_eq!(
            dados[0].ancora,
            Some(Ancora {
                lado: 1,
                perto_do_inicio: true,
                vertices: 4,
                vertice: 1,
                anti_horario: true,
            })
        );
        assert!(host.xrecords.contains_key(NOME_JANELA));
        assert!(host.xrecords.contains_key(NOME_CONJUNTOS));
    }

    #[test]
    fn prazo_vencido_nos_dois_saltos_da_venceu() {
        let (mut host, _) = desenho_a10();
        let antigo = Instant::now() - std::time::Duration::from_secs(3600);
        let h1 = handle_da_barra(&host, 1);
        despachar_janela_com(&mut host, Some((antigo, h1)), Instant::now());
        assert_eq!(
            host.erros.last().map(String::as_str),
            Some("o pedido de TRS_CONJUNTOEDITAR venceu; rode TRS_CONJUNTOEDITAR de novo")
        );
        let (dados, _) = dados_da_barra(&host, handle_da_barra(&host, 1)).expect("dados");
        host.erros.clear();
        executar_com(
            &mut host,
            Some((antigo, (dados, mapa_u(&[])))),
            Instant::now(),
        );
        assert_eq!(
            host.erros.last().map(String::as_str),
            Some("o pedido de TRS_CONJUNTOEDITAR venceu; rode TRS_CONJUNTOEDITAR de novo")
        );
    }

    #[test]
    fn mensagem_final_usa_o_prefixo_deste_comando() {
        let (mut host, _) = desenho_a10();
        editar_barra(
            &mut host,
            1,
            &mapa_u(&[("espacamento", DialogValue::Text("10".into()))]),
        );
        let final_ = host.infos.last().expect("mensagem");
        assert!(
            final_.starts_with("TRS_CONJUNTOEDITAR: N1, 30 × U Ø12.5 CA-50"),
            "{final_}"
        );
    }

    #[test]
    fn pedido_interno_sem_guarda_da_a_mensagem_de_uso() {
        let mut host = FakeHost::default();
        executar_com(&mut host, None, Instant::now());
        assert_eq!(
            host.erros,
            vec!["TRS_CONJUNTOEDITAR_EXECUTAR é interno; use TRS_CONJUNTOEDITAR".to_owned()]
        );
        let mut host = FakeHost::default();
        despachar_janela_com(&mut host, None, Instant::now());
        assert_eq!(
            host.erros,
            vec!["TRS_CONJUNTOEDITAR_JANELA é interno; use TRS_CONJUNTOEDITAR".to_owned()]
        );
    }

    #[test]
    fn com_prefixo_troca_o_de_trs_barra() {
        assert_eq!(
            com_prefixo("TRS_BARRA: valor fora da faixa".to_owned()),
            "TRS_CONJUNTOEDITAR: valor fora da faixa"
        );
        assert_eq!(
            com_prefixo("sem prefixo".to_owned()),
            "TRS_CONJUNTOEDITAR: sem prefixo"
        );
    }

    #[test]
    fn recusa_apagar_diz_quantas_ficaram_e_quantas_sairam() {
        let r = Remocao {
            saiu: 0,
            recusou: 21,
        };
        assert_eq!(
            recusa_apagar(r),
            "TRS_CONJUNTOEDITAR: o desenho recusou apagar 21 barra(s) (camada travada?); nada mudou no registro"
        );
        let r = Remocao {
            saiu: 2,
            recusou: 19,
        };
        assert!(recusa_apagar(r).ends_with(
            "; 2 barra(s) já saíram do desenho: desfaça (undo) para trazê-las de volta"
        ));
    }

    #[test]
    fn falha_ao_gravar_o_registro_manda_desfazer() {
        let (mut host, _) = desenho_a10();
        let registro = registro_de(&host);
        let entidades = barra::entidades_do_conjunto(&registro.conjuntos[0]).expect("entidades");
        let novos = DadosJanela {
            id: 1,
            campos: Vec::new(),
            alvo: Alvo::Lado {
                handle: handle_da_barra(&host, 1),
                clique: [4.02, 0.15, 0.0],
            },
            referencia: None,
            ancora: Some(Ancora {
                lado: 1,
                perto_do_inicio: true,
                vertices: 4,
                vertice: 1,
                anti_horario: true,
            }),
        };
        // Sem o XRecord do registro, a gravação tenta criar, e a base recusa.
        host.xrecords.remove(NOME_CONJUNTOS);
        host.falha_create = true;
        let erro = trocar_barras_e_registro(&mut host, &registro, 1, entidades, novos, &mut false)
            .unwrap_err();
        assert!(
            erro.starts_with("TRS_CONJUNTOEDITAR: não gravou o registro de conjuntos"),
            "{erro}"
        );
        assert!(
            erro.ends_with("; desfaça (undo) para voltar ao conjunto anterior"),
            "{erro}"
        );
        // As barras novas saíram de novo; o que sobrou sem conjunto é o que o retrocesso não apagou (nenhuma aqui).
        assert_eq!(barras(&host, 1).len(), 0);
    }

    /// Desenho do A12: polilinha (100; 50) (104; 50) (104; 50,3) (100; 50,3), elevação 7, para o corte vertical.
    fn contorno_a12(host: &mut FakeHost) -> Handle {
        let mut p = LwPolyline::from_points(vec![
            Vector2::new(100.0, 50.0),
            Vector2::new(104.0, 50.0),
            Vector2::new(104.0, 50.3),
            Vector2::new(100.0, 50.3),
        ]);
        p.is_closed = true;
        p.elevation = 7.0;
        host.add_entity(EntityType::LwPolyline(p))
    }

    #[test]
    fn corte_vertical_usa_a_referencia_guardada_e_ignora_a_cota_da_janela() {
        let mut host = FakeHost::default();
        let h = contorno_a12(&mut host);
        let nova = Some([
            [100.0, 50.0, 0.0],
            [650000.0, 7000000.0, 0.0],
            [650000.0, 7000010.0, 0.0],
        ]);
        let mapa = mapa_u(&[(
            "plano",
            DialogValue::Choice {
                index: 1,
                text: String::new(),
            },
        )]);
        let e = barra::escolhas_de(&mapa);
        barra::desenhar_no_contorno_com(
            &mut host,
            &e,
            h,
            [104.02, 50.15, 102.5],
            nova,
            None,
            conjunto_janela::campos_do_mapa(&mapa),
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let antes = barras(&host, 1);
        assert_eq!(antes.len(), 21);
        // Mesma referência, com outra cota no campo: a barra não sai do lugar.
        let mapa2 = mapa_u(&[
            (
                "plano",
                DialogValue::Choice {
                    index: 2,
                    text: String::new(),
                },
            ),
            ("cota_ref", DialogValue::Text("2".into())),
        ]);
        editar_barra(&mut host, 1, &mapa2);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(barras(&host, 1), antes);
        // Trocar para o plano no lugar, num conjunto de corte vertical: a edição recusa e nada muda.
        let h1 = handle_da_barra(&host, 1);
        let (dados, _) = dados_da_barra(&host, h1).expect("dados");
        assert!(editar(&mut host, &dados, &mapa_u(&[])).is_err());
        assert_eq!(barras(&host, 1), antes);
    }

    /// Os cinco lados do protótipo (`cinco_lados` / 100), em metros, a partir de (100; 50): o desenho do A69.
    const LINHA_LIVRE_M: [(f64, f64); 6] = [
        (100.0, 50.0),
        (100.0, 49.68),
        (101.77, 49.68),
        (101.77, 50.36),
        (101.03, 50.36),
        (101.03, 47.72),
    ];

    fn escolha(index: usize) -> DialogValue {
        DialogValue::Choice {
            index,
            text: String::new(),
        }
    }

    /// Janela do Livre: índice 4, Ø20, peça de 1 m, 4 barras. As cotas digitadas (lixo) não são lidas.
    fn mapa_livre(pares: &[(&str, DialogValue)]) -> HashMap<String, DialogValue> {
        let mut mapa = mapa_u(&[
            ("formato", escolha(4)),
            ("bitola", escolha(6)),
            ("a", DialogValue::Text("abc".into())),
            ("peca", DialogValue::Text("1".into())),
            ("quantidade", DialogValue::Text("4".into())),
        ]);
        for (chave, valor) in pares {
            mapa.insert((*chave).to_owned(), valor.clone());
        }
        mapa
    }

    fn linha_livre(host: &mut FakeHost, pontos: &[(f64, f64)]) -> Handle {
        let mut p =
            LwPolyline::from_points(pontos.iter().map(|(x, y)| Vector2::new(*x, *y)).collect());
        p.elevation = 7.0;
        host.add_entity(EntityType::LwPolyline(p))
    }

    /// Muda os vértices da polilinha `h` (o que o usuário faz com os grips).
    fn muda_linha(host: &mut FakeHost, h: Handle, mudar: impl Fn(&mut LwPolyline)) {
        match host.doc.get_entity_mut(h) {
            Some(EntityType::LwPolyline(p)) => mudar(p),
            _ => panic!("a polilinha {h:?} não existe"),
        }
    }

    /// Desenho com uma polilinha aberta e o Livre lançado nela (id 1).
    fn desenho_livre(pontos: &[(f64, f64)]) -> (FakeHost, Handle) {
        let mut host = FakeHost::default();
        let h = linha_livre(&mut host, pontos);
        lancar_u(&mut host, h, &mapa_livre(&[]));
        (host, h)
    }

    #[test]
    fn livre_editado_segue_a_polilinha_com_vertice_movido_acrescentado_ou_tirado() {
        let (mut host, h) = desenho_livre(&LINHA_LIVRE_M);
        // Cada passo muda a mesma polilinha e edita; o resultado é o de um lançamento novo naquela linha.
        type Mudanca = fn(&mut LwPolyline);
        let passos: [(Mudanca, usize); 3] = [
            (|p| p.vertices[5].location.y = 47.50, 6),
            (
                |p| {
                    let mut novo = p.vertices[5];
                    novo.location.x = 102.0;
                    p.vertices.push(novo);
                },
                7,
            ),
            (|p| p.vertices.truncate(3), 3),
        ];
        for (mudar, vertices) in passos {
            muda_linha(&mut host, h, mudar);
            let pontos: Vec<(f64, f64)> = match host.doc.get_entity(h) {
                Some(EntityType::LwPolyline(p)) => p
                    .vertices
                    .iter()
                    .map(|v| (v.location.x, v.location.y))
                    .collect(),
                _ => Vec::new(),
            };
            editar_barra(&mut host, 1, &mapa_livre(&[]));
            assert!(host.erros.is_empty(), "{:?}", host.erros);
            assert_eq!(barras(&host, 1).len(), 4);
            let (novo, _) = desenho_livre(&pontos);
            assert_iguais(&host, &novo);
            let (dados, pos) = dados_da_barra(&host, handle_da_barra(&host, 1)).expect("dados");
            assert_eq!(pos, 1);
            assert_eq!(dados.ancora.map(|a| a.vertices), Some(vertices));
        }
        assert!(
            host.infos
                .last()
                .is_some_and(|m| m
                    .starts_with("TRS_CONJUNTOEDITAR: N1, 4 × Livre Ø20 CA-50, cotas 33 × 178 cm")),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn livre_reta_de_dois_vertices_guarda_a_ancora_e_reabre_a_janela_no_livre() {
        // A âncora de uma linha de 2 vértices (nenhum contorno tem tão poucos) tem de se ler de volta.
        let (mut host, _) = desenho_livre(&[(0.0, 0.0), (3.0, 4.0)]);
        let h = handle_da_barra(&host, 1);
        let (dados, _) = dados_da_barra(&host, h).expect("dados");
        assert_eq!(
            dados.ancora,
            Some(Ancora {
                lado: 0,
                perto_do_inicio: true,
                vertices: 2,
                vertice: 0,
                anti_horario: false,
            })
        );
        despachar_janela_com(&mut host, Some((Instant::now(), h)), Instant::now());
        let janela = host.janela_aberta.take().expect("janela");
        let dialogo = janela.modal_dialog().expect("diálogo");
        let formato = dialogo
            .rows
            .iter()
            .flat_map(|r| r.controls.iter())
            .find_map(|c| match c {
                ocs_plugin_api::dialog::DialogControl::Choice {
                    id, default_index, ..
                } if id == "formato" => Some(*default_index),
                _ => None,
            });
        assert_eq!(formato, Some(4));
        // No quadro é a «Reta» de 500 cm: o nome da lista sai da receita, não da janela.
        let c = &registro_de(&host).conjuntos[0];
        assert_eq!(c.formato(), "Reta");
        assert_eq!(c.parametros_cm(), vec![('A', 500)]);
    }

    #[test]
    fn livre_em_corte_vertical_vai_para_o_lugar_real_e_a_edicao_usa_a_referencia_guardada() {
        let mut host = FakeHost::default();
        let h = linha_livre(&mut host, &LINHA_LIVRE_M);
        let mapa = mapa_livre(&[
            ("plano", escolha(1)),
            ("cota_ref", DialogValue::Text("102,5".into())),
        ]);
        // A→B para +x e depois para +y: o +X do desenho segue A→B, a peça vai para a esquerda.
        let referencia = Some([
            [100.0, 50.0, 0.0],
            [650_000.0, 7_000_000.0, 0.0],
            [650_000.0, 7_000_010.0, 0.0],
        ]);
        barra::desenhar_no_contorno_com(
            &mut host,
            &barra::escolhas_de(&mapa),
            h,
            [100.0, 49.84, 0.0],
            referencia,
            None,
            conjunto_janela::campos_do_mapa(&mapa),
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        // Desenho (x; y) → real (649999 + k; 7000000 + (x − 100); 102,5 + (y − 50)), com k de 0,06 a 0,94.
        let confere = |host: &FakeHost, fim: (f64, f64)| {
            let todas = barras(host, 1);
            assert_eq!(todas.len(), 4);
            let mut ks: Vec<f64> = Vec::new();
            for (pontos, _) in &todas {
                let (a, b) = (pontos[0], pontos[pontos.len() - 1]);
                assert!(perto(a[1], 7_000_000.0) && perto(a[2], 102.5), "{a:?}");
                assert!(
                    perto(b[1], 7_000_000.0 + fim.0 - 100.0) && perto(b[2], 102.5 + fim.1 - 50.0),
                    "{b:?}"
                );
                assert!(perto(a[0], b[0]));
                ks.push(a[0] - 649_999.0);
            }
            ks.sort_by(f64::total_cmp);
            assert!(perto(ks[0], 0.06) && perto(ks[3], 0.94), "{ks:?}");
        };
        confere(&host, (101.03, 47.72));
        muda_linha(&mut host, h, |p| p.vertices[5].location.y = 47.50);
        // «Mesma referência» e outra cota no campo: vale a referência guardada no lançamento.
        editar_barra(
            &mut host,
            1,
            &mapa_livre(&[
                ("plano", escolha(2)),
                ("cota_ref", DialogValue::Text("9".into())),
            ]),
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        confere(&host, (101.03, 47.50));
    }

    #[test]
    fn livre_que_nao_se_edita_da_erro_e_nada_muda() {
        type Mudanca = fn(&mut FakeHost, Handle);
        let casos: [(Mudanca, HashMap<String, DialogValue>, &str); 6] = [
            (
                |host, h| {
                    host.remove_entities(vec![h]);
                },
                mapa_livre(&[]),
                "a polilinha não existe mais",
            ),
            (
                |host, h| muda_linha(host, h, |p| p.is_closed = true),
                mapa_livre(&[]),
                "o formato Livre pede uma polilinha aberta",
            ),
            (
                |host, h| muda_linha(host, h, |p| p.vertices[0].bulge = 0.5),
                mapa_livre(&[]),
                "contorno com arco",
            ),
            (
                |_, _| {},
                mapa_livre(&[("gancho_inicio", escolha(1))]),
                "o formato Livre não usa gancho",
            ),
            (
                |_, _| {},
                mapa_u(&[]),
                "o objeto clicado não é uma polilinha fechada",
            ),
            (
                |host, h| muda_linha(host, h, |p| p.vertices.truncate(1)),
                mapa_livre(&[]),
                "menos de 2 pontos ou volta de 180°",
            ),
        ];
        for (mudar, mapa, esperado) in casos {
            let (mut host, h) = desenho_livre(&LINHA_LIVRE_M);
            let (antes, registro) = (barras(&host, 1), registro_de(&host));
            let janela = host.xrecords.clone();
            mudar(&mut host, h);
            editar_barra(&mut host, 1, &mapa);
            assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
            let erro = &host.erros[0];
            assert!(erro.starts_with("TRS_CONJUNTOEDITAR: "), "{erro}");
            assert!(erro.contains(esperado), "{erro}");
            assert!(!erro.contains("TRS_BARRA"), "{erro}");
            assert_eq!(barras(&host, 1), antes, "{esperado}");
            assert_eq!(registro_de(&host), registro, "{esperado}");
            assert_eq!(host.xrecords, janela, "{esperado}");
        }
    }

    #[test]
    fn trocar_entre_livre_e_u_so_serve_depois_de_abrir_ou_fechar_a_polilinha() {
        // U no contorno fechado → Livre: a polilinha fechada recusa; aberta, a barra passa a ser ela.
        let (mut host, h) = desenho_a10();
        let antes = barras(&host, 1);
        editar_barra(&mut host, 1, &mapa_livre(&[]));
        assert!(
            host.erros
                .iter()
                .any(|e| e.contains("o formato Livre pede uma polilinha aberta")),
            "{:?}",
            host.erros
        );
        assert_eq!(barras(&host, 1), antes);
        host.erros.clear();
        muda_linha(&mut host, h, |p| p.is_closed = false);
        editar_barra(&mut host, 1, &mapa_livre(&[]));
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let (novo, _) = desenho_livre(&[(0.0, 0.0), (4.0, 0.0), (4.0, 0.3), (0.0, 0.3)]);
        let xy = |host: &FakeHost| -> Vec<[f64; 2]> {
            barras(host, 1)[0].0.iter().map(|v| [v[0], v[1]]).collect()
        };
        assert_eq!(xy(&host), xy(&novo));
        // E de volta: fechada de novo, a âncora do Livre serve ao U só se o contorno for horário.
        muda_linha(&mut host, h, |p| {
            p.is_closed = true;
            p.vertices.reverse();
        });
        editar_barra(&mut host, 1, &mapa_u(&[]));
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(registro_de(&host).conjuntos[0].formato(), "U");
    }

    /// Linha de `TRS_BARRA` ilegível no XRecord da janela (o id 7 não tem conjunto).
    const LINHA_RUIM: &str = "W|7|lixo";

    #[test]
    fn linha_ruim_de_outro_id_nao_impede_editar_e_nao_avisa_perda() {
        let (mut host, _) = desenho_a10();
        host.xrecords
            .get_mut(NOME_JANELA)
            .expect("xrecord da janela")
            .push(XRecordEntry::string(1, LINHA_RUIM.to_owned()));
        editar_barra(
            &mut host,
            1,
            &mapa_u(&[("a", DialogValue::Text("60".to_owned()))]),
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(barras(&host, 1).len(), 21);
        // O 7 não é conjunto do registro: a linha sai, e nenhum conjunto perde nada, então não há aviso de perda.
        assert!(
            !host.infos.iter().any(|i| i.contains("perderam")),
            "{:?}",
            host.infos
        );
        // A gravação regravou só as legíveis: a linha ruim saiu.
        let linhas: Vec<&XRecordEntry> = host.xrecords[NOME_JANELA]
            .iter()
            .filter(|e| matches!(&e.value, XRecordValue::String(l) if l == LINHA_RUIM))
            .collect();
        assert!(linhas.is_empty());
    }

    #[test]
    fn editar_o_id_da_linha_ruim_da_erro_de_dados_ilegiveis() {
        let (mut host, _) = desenho_a10();
        host.xrecords.insert(
            NOME_JANELA.to_owned(),
            vec![
                XRecordEntry::int16(70, 1),
                XRecordEntry::string(1, "W|1|lixo".to_owned()),
            ],
        );
        let h_barra = handle_da_barra(&host, 1);
        let erro = dados_da_barra(&host, h_barra).expect_err("erro");
        assert!(
            erro.contains("dados da janela do conjunto N1 estão ilegíveis"),
            "{erro}"
        );
    }

    #[test]
    fn trocar_formato_no_contorno_iguala_um_lancamento_novo_no_mesmo_lado() {
        let (mut host, _) = desenho_a10();
        let para_l = mapa_u(&[
            (
                "formato",
                DialogValue::Choice {
                    index: 1,
                    text: String::new(),
                },
            ),
            ("a", DialogValue::Text(String::new())),
            ("b", DialogValue::Text("20".to_owned())),
        ]);
        editar_barra(&mut host, 1, &para_l);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        // Mesmo contorno, lançamento novo de L com o mesmo clique (4.02; 0.15).
        let (mut novo, hn) = sem_barra();
        lancar_u(&mut novo, hn, &para_l);
        assert_iguais(&host, &novo);
        // Voltar para U: as pontas voltam para o que o U novo daria.
        editar_barra(&mut host, 1, &mapa_u(&[]));
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let (u_novo, _) = desenho_a10();
        assert_iguais(&host, &u_novo);
    }

    /// Só o contorno do A10, sem barra nenhuma.
    fn sem_barra() -> (FakeHost, Handle) {
        let mut host = FakeHost::default();
        let h = contorno_a10(&mut host);
        (host, h)
    }

    /// As barras e a mensagem (sem o prefixo do comando) dos dois desenhos são as mesmas, em 1e-6.
    fn assert_iguais(a: &FakeHost, b: &FakeHost) {
        let (ba, bb) = (barras(a, 1), barras(b, 1));
        assert_eq!(ba.len(), bb.len());
        for (x, y) in ba.iter().zip(bb.iter()) {
            assert_eq!(x.0.len(), y.0.len(), "{:?} | {:?}", a.infos, b.infos);
            for (p, q) in x.0.iter().zip(y.0.iter()) {
                for k in 0..3 {
                    assert!((p[k] - q[k]).abs() <= 1e-6, "{p:?} x {q:?}");
                }
            }
        }
        let depois_do_prefixo =
            |m: Option<&String>| m.and_then(|t| t.split_once(": ")).map(|p| p.1.to_owned());
        assert_eq!(
            depois_do_prefixo(a.infos.last()),
            depois_do_prefixo(b.infos.last())
        );
    }

    #[test]
    fn vertice_acrescentado_no_contorno_da_erro_e_nada_muda() {
        let (mut host, h) = desenho_a10();
        let antes = barras(&host, 1);
        if let Some(EntityType::LwPolyline(pl)) = host.doc.get_entity_mut(h) {
            let mut extra = pl.vertices[1];
            extra.location.x = 2.0;
            extra.location.y = 0.0;
            pl.vertices.insert(1, extra);
        }
        editar_barra(
            &mut host,
            1,
            &mapa_u(&[("a", DialogValue::Text("60".to_owned()))]),
        );
        assert_eq!(
            host.erros,
            vec!["TRS_CONJUNTOEDITAR: o contorno mudou de número de lados desde o lançamento; apague o conjunto e lance de novo".to_owned()]
        );
        assert_eq!(barras(&host, 1), antes);
        assert_eq!(registro_de(&host).conjuntos[0].distribuicao.n, 21);
    }

    #[test]
    fn recusa_parcial_na_remocao_da_edicao_nao_cria_nada() {
        let (mut host, _) = desenho_a10();
        // As 10 primeiras saem; a 11ª em diante é recusada: 11 ficam.
        host.recusa_remocao_a_partir_de = Some(10);
        editar_barra(
            &mut host,
            1,
            &mapa_u(&[("a", DialogValue::Text("60".to_owned()))]),
        );
        assert!(
            host.erros
                .iter()
                .any(|e| e.starts_with("TRS_CONJUNTOEDITAR: o desenho recusou apagar 11 barra(s)")),
            "{:?}",
            host.erros
        );
        assert_eq!(barras(&host, 1).len(), 11, "nenhuma barra nova");
        assert_eq!(
            registro_de(&host).conjuntos[0].distribuicao.n,
            21,
            "o registro não mudou"
        );
    }

    #[test]
    fn substituir_que_nao_forma_eixo_da_erro_e_nao_troca_o_registro() {
        let lista = ListaDeFerros::default();
        let mut registro = RegistroConjuntos::default();
        let base = NovoConjunto {
            aco: Aco::CA50,
            bitola: Bitola::D10,
            uso: UsoDobra::Barra,
            receita: Receita::reta(100.0),
            origem_m: [0.0, 0.0, 0.0],
            eixo_x: [1.0, 0.0, 0.0],
            eixo_y: [0.0, 1.0, 0.0],
            distribuicao: Distribuicao::unica(),
            cobrimento_cm: 0.0,
        };
        let (id, _) = registro.inserir(&lista, base.clone()).expect("inserir");
        // Valida (cotas finitas), mas o eixo não se forma: a troca é recusada.
        let ruim = NovoConjunto {
            receita: Receita::reta(0.0),
            ..base
        };
        assert!(registro.substituir(&lista, id, ruim).is_err());
        assert_eq!(registro.conjuntos[0].receita.cotas_cm, vec![100.0]);
    }

    /// E08: a gravação dos dados da janela falha na edição. O conjunto e o registro seguem (a edição vale), e o aviso
    /// sai com o motivo, para o usuário saber que a próxima edição pode mostrar valores antigos.
    #[test]
    fn falha_ao_gravar_os_dados_da_janela_na_edicao_avisa_e_o_conjunto_segue() {
        let (mut host, _) = desenho_a10();
        host.falha_update = Some(NOME_JANELA.to_owned());
        editar_barra(
            &mut host,
            1,
            &mapa_u(&[("a", DialogValue::Text("60".to_owned()))]),
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(barras(&host, 1).len(), 21);
        assert!(
            host.infos.iter().any(|i| i.starts_with(
                "TRS_CONJUNTOEDITAR: aviso: os dados da janela não foram atualizados (não gravou os dados da janela: falha simulada ao atualizar o XRecord); a próxima edição pode mostrar os valores anteriores"
            )),
            "{:?}",
            host.infos
        );
    }

    /// N12 (M7): no corte vertical, a edição usa a referência guardada; uma cota de R escrita à mão, inválida, não
    /// trava a edição.
    #[test]
    fn corte_vertical_com_cota_de_r_ilegivel_na_edicao_usa_a_referencia_guardada() {
        let mut host = FakeHost::default();
        let h = contorno_a12(&mut host);
        let nova = Some([
            [100.0, 50.0, 0.0],
            [650000.0, 7000000.0, 0.0],
            [650000.0, 7000010.0, 0.0],
        ]);
        let mapa = mapa_u(&[(
            "plano",
            DialogValue::Choice {
                index: 1,
                text: String::new(),
            },
        )]);
        let e = barra::escolhas_de(&mapa);
        barra::desenhar_no_contorno_com(
            &mut host,
            &e,
            h,
            [104.02, 50.15, 102.5],
            nova,
            None,
            conjunto_janela::campos_do_mapa(&mapa),
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let antes = barras(&host, 1);
        assert_eq!(antes.len(), 21);
        let mapa2 = mapa_u(&[
            (
                "plano",
                DialogValue::Choice {
                    index: 1,
                    text: String::new(),
                },
            ),
            ("cota_ref", DialogValue::Text("abc".into())),
        ]);
        editar_barra(&mut host, 1, &mapa2);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(barras(&host, 1), antes);
    }

    /// N24: o corte vertical da edição usa a âncora guardada. O contorno cresce (vértices 1 e 2 vão de x = 104 para
    /// x = 105): o clique original (104,02; 50,15) já não é o lado mais perto, mas a barra segue o lado guardado.
    #[test]
    fn corte_vertical_editado_depois_de_mover_o_contorno_segue_o_lado_guardado() {
        let mut host = FakeHost::default();
        let h = contorno_a12(&mut host);
        let nova = Some([
            [100.0, 50.0, 0.0],
            [650000.0, 7000000.0, 0.0],
            [650000.0, 7000010.0, 0.0],
        ]);
        let mapa = mapa_u(&[(
            "plano",
            DialogValue::Choice {
                index: 1,
                text: String::new(),
            },
        )]);
        let e = barra::escolhas_de(&mapa);
        barra::desenhar_no_contorno_com(
            &mut host,
            &e,
            h,
            [104.02, 50.15, 102.5],
            nova,
            None,
            conjunto_janela::campos_do_mapa(&mapa),
        );
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        if let Some(EntityType::LwPolyline(pl)) = host.doc.get_entity_mut(h) {
            pl.vertices[1].location.x = 105.0;
            pl.vertices[2].location.x = 105.0;
        }
        let mapa2 = mapa_u(&[(
            "plano",
            DialogValue::Choice {
                index: 2,
                text: String::new(),
            },
        )]);
        host.infos.clear();
        editar_barra(&mut host, 1, &mapa2);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(barras(&host, 1).len(), 21);
        assert!(
            host.infos.iter().any(|i| i.contains("C = 126,28 cm")),
            "{:?}",
            host.infos
        );
    }

    /// Contorno invertido desde o lançamento: a edição recusa com o prefixo deste comando, e nada muda.
    #[test]
    fn contorno_invertido_na_edicao_da_erro_com_o_prefixo_e_nada_muda() {
        let (mut host, h) = desenho_a10();
        let antes = barras(&host, 1);
        if let Some(EntityType::LwPolyline(pl)) = host.doc.get_entity_mut(h) {
            pl.vertices.reverse();
        }
        editar_barra(&mut host, 1, &mapa_u(&[]));
        assert!(
            host.erros.iter().any(|e| e
                == "TRS_CONJUNTOEDITAR: o contorno foi invertido desde o lançamento; apague o conjunto e lance de novo"),
            "{:?}",
            host.erros
        );
        assert_eq!(barras(&host, 1), antes);
    }

    /// N16: o conjunto não tem linha da janela (lançado por versão anterior) e outra linha ilegível existe no desenho:
    /// a mensagem é a de «não guarda os dados», e não a de «ilegíveis» (que é só para a linha deste id).
    #[test]
    fn sem_linha_do_id_com_outra_linha_ruim_diz_que_nao_guarda() {
        let (mut host, _) = desenho_a10();
        host.xrecords.insert(
            NOME_JANELA.to_owned(),
            vec![
                XRecordEntry::int16(70, 1),
                XRecordEntry::string(1, LINHA_RUIM.to_owned()),
            ],
        );
        let h_barra = handle_da_barra(&host, 1);
        let erro = dados_da_barra(&host, h_barra).expect_err("erro");
        assert!(erro.contains("não guarda os dados da janela"), "{erro}");
        assert!(!erro.contains("ilegíveis"), "{erro}");
    }
}

#[cfg(test)]
mod testes_de_malha {
    use super::*;
    use crate::conjunto_dwg::id_do_carimbo;
    use crate::malha::testes::{laje_a1, pares_a1, pedido};
    use crate::teste_host::FakeHost;

    #[test]
    fn barra_de_malha_manda_para_trs_malhaeditar() {
        let mut host = FakeHost::default();
        let (c, a) = laje_a1(&mut host);
        crate::malha::lancar(&mut host, &pedido(&pares_a1(), c, vec![a])).expect("lança");
        let h = host
            .doc
            .entities()
            .find(|e| id_do_carimbo(e).is_some())
            .map(|e| e.common().handle)
            .expect("barra");
        despachar_janela_com(&mut host, Some((Instant::now(), h)), Instant::now());
        assert!(
            host.erros
                .iter()
                .any(|e| e.starts_with("TRS_CONJUNTOEDITAR: o conjunto N")
                    && e.ends_with("é de uma malha; use TRS_MALHAEDITAR")),
            "{:?}",
            host.erros
        );
        assert!(host.janela_aberta.is_none());
    }
}

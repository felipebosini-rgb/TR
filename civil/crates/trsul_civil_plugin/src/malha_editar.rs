//! `TRS_MALHAEDITAR` e `TRS_MALHAAPAGAR` (Parte 4B): editar e apagar uma malha inteira pela barra clicada ou selecionada.
//! Editar clica numa barra, abre a janela com os valores guardados, refaz a malha no mesmo contorno e troca todos os
//! conjuntos ainda existentes da faixa. Apagar tira as barras, os conjuntos e a linha da malha de cada barra
//! selecionada, num grupo de desfazer.

use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;
use std::time::Instant;

use civil_base::Ponto2;
use ocs_plugin_api::dialog::{DialogDef, DialogResponse, DialogValue};
use ocs_plugin_api::host::{CommandStep, Handle, HostApi, InteractiveCommand};

use crate::conjunto_apagar;
use crate::conjunto_dwg;
use crate::conjunto_janela::{self, CampoJanela};
use crate::malha::{self, Gravacao, HINT_UNDO};
use crate::malha_dwg::{self, DadosMalha};
use crate::malha_plano::{self, Escolhas};
use crate::projeto::vencido;
use crate::traspasse_plano;

/// Comando de edição.
pub(crate) const COMANDO_EDITAR: &str = "TRS_MALHAEDITAR";
/// Passo da janela de edição (com a barra clicada).
pub(crate) const COMANDO_JANELA: &str = "TRS_MALHAEDITAR_JANELA";
/// Passo da seleção das aberturas (só com «Escolher de novo»).
pub(crate) const COMANDO_ABERTURAS_EDITAR: &str = "TRS_MALHAEDITAR_ABERTURAS";
/// Passo que refaz a malha com a janela editada.
pub(crate) const COMANDO_EXECUTAR_EDITAR: &str = "TRS_MALHAEDITAR_EXECUTAR";
/// Comando de apagar.
pub(crate) const COMANDO_APAGAR: &str = "TRS_MALHAAPAGAR";
/// Passo que apaga as malhas da seleção guardada.
pub(crate) const COMANDO_APAGAR_EXECUTAR: &str = "TRS_MALHAAPAGAR_EXECUTAR";
/// Rótulo do grupo de desfazer da edição.
const ROTULO_EDITAR: &str = "TRSul: editar malha";
/// Rótulo do grupo de desfazer do apagar.
const ROTULO_APAGAR: &str = "TRSul: apagar malha";
/// Título da janela de edição.
const TITULO_EDITAR: &str = "TRSul: editar malha";

/// Barra clicada para a edição, com a hora do clique.
static ALVO: Mutex<Option<(Instant, Handle)>> = Mutex::new(None);
/// Edição pronta entre a janela e o desenho.
pub(crate) static EDICAO: Mutex<Option<(Instant, Edicao)>> = Mutex::new(None);
/// Handles selecionados para apagar, entre a seleção e o desenho.
static APAGAR: Mutex<Option<(Instant, Vec<Handle>)>> = Mutex::new(None);

/// Uma edição: a malha guardada, os campos e as escolhas da janela e as aberturas novas (se foram escolhidas).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Edicao {
    /// Malha como estava no desenho.
    pub dados: DadosMalha,
    /// Campos da janela, para guardar de novo.
    pub campos: Vec<(String, CampoJanela)>,
    /// Escolhas validadas (ou o erro da janela, que sai no desenho).
    pub escolhas: Result<Escolhas, String>,
    /// Aberturas escolhidas de novo (handles).
    pub aberturas: Vec<Handle>,
}

/// Contorno da malha: tem de existir e servir; senão, o erro da edição.
fn contorno_da_malha(host: &dyn HostApi, handle: Handle) -> Result<(Vec<Ponto2>, f64), String> {
    let lido = match host.document().get_entity(handle) {
        Some(entidade) => crate::barra_contorno::contorno_cm(entidade),
        None => Err("a polilinha não existe mais".to_owned()),
    };
    lido.map_err(|motivo| {
        format!(
            "{COMANDO_EDITAR}: o contorno da malha não existe mais ou não serve ({}); apague e lance de novo",
            crate::malha::sem_prefixo_barra(&motivo)
        )
    })
}

/// Malha da barra clicada, pelo conjunto dela. Barra que não é de malha, ou sem a linha da malha, é erro.
pub(crate) fn dados_da_malha(host: &dyn HostApi, handle: Handle) -> Result<DadosMalha, String> {
    let id = host
        .document()
        .get_entity(handle)
        .and_then(conjunto_dwg::id_do_carimbo);
    let lido = malha_dwg::ler(host).map_err(|motivo| format!("{COMANDO_EDITAR}: {motivo}"))?;
    id.and_then(|id| lido.legiveis.into_iter().find(|m| m.contem(id)))
        .ok_or_else(|| {
            format!("{COMANDO_EDITAR}: a barra clicada não é de malha; use TRS_CONJUNTOEDITAR")
        })
}

/// Abre `TRS_MALHAEDITAR`: pede a barra da malha.
pub(crate) fn despachar_editar(host: &mut dyn HostApi) {
    host.start_interactive(Box::new(PegarBarraMalha));
}

/// Clique numa barra da malha. Clique no vazio pede de novo.
struct PegarBarraMalha;

impl InteractiveCommand for PegarBarraMalha {
    fn prompt(&self) -> String {
        "TRS_MALHAEDITAR: clique numa barra da malha a editar".into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::NeedPoint
    }

    fn needs_object_pick(&self) -> bool {
        true
    }

    fn on_object_pick(&mut self, handle: Handle, _pt: [f64; 3]) -> CommandStep {
        if let Ok(mut guarda) = ALVO.lock() {
            *guarda = Some((Instant::now(), handle));
        }
        CommandStep::Dispatch(COMANDO_JANELA.into())
    }
}

/// Passo `TRS_MALHAEDITAR_JANELA`: resolve a barra e abre a janela com os valores guardados.
pub(crate) fn despachar_janela(host: &mut dyn HostApi) {
    let guardado = ALVO.lock().ok().and_then(|mut g| g.take());
    let Some((instante, handle)) = guardado else {
        return host.push_error(&format!("{COMANDO_JANELA} é interno; use {COMANDO_EDITAR}"));
    };
    if vencido(instante, Instant::now()) {
        return host.push_error(&format!(
            "o pedido de {COMANDO_EDITAR} venceu; rode {COMANDO_EDITAR} de novo"
        ));
    }
    match dados_da_malha(host, handle) {
        Ok(dados) => host.start_interactive(Box::new(JanelaEditarMalha { dados })),
        Err(motivo) => host.push_error(&motivo),
    }
}

/// Janela de edição: a do lançamento, com os valores guardados como padrão e o campo «aberturas».
pub(crate) struct JanelaEditarMalha {
    pub(crate) dados: DadosMalha,
}

impl InteractiveCommand for JanelaEditarMalha {
    fn prompt(&self) -> String {
        COMANDO_EDITAR.into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Cancel
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        Some(malha::janela_malha(
            TITULO_EDITAR,
            &padroes_da_edicao(&self.dados),
            true,
        ))
    }

    fn on_dialog_response(&mut self, response: DialogResponse) -> CommandStep {
        match response {
            DialogResponse::Submitted(mapa) => {
                let edicao = edicao_da_janela(&self.dados, &mapa);
                let escolher = edicao.escolhas.as_ref().is_ok_and(|e| e.escolher_aberturas);
                if let Ok(mut guarda) = EDICAO.lock() {
                    *guarda = Some((Instant::now(), edicao));
                }
                let proximo = if escolher {
                    COMANDO_ABERTURAS_EDITAR
                } else {
                    COMANDO_EXECUTAR_EDITAR
                };
                CommandStep::Dispatch(proximo.into())
            }
            DialogResponse::Cancelled => CommandStep::Cancel,
        }
    }
}

/// Padrões da janela de edição: os campos guardados, com a cota de R que a malha usa de fato. Na «mesma referência» o
/// campo digitado no lançamento não valeu, e mostrá-lo enganaria.
fn padroes_da_edicao(dados: &DadosMalha) -> Vec<(String, CampoJanela)> {
    let mut padroes = dados.campos.clone();
    if !padroes
        .iter()
        .any(|(chave, _)| chave == traspasse_plano::ID_FCK)
    {
        zera_traspasse_antigo(&mut padroes);
    }
    if let Some(r) = &dados.referencia {
        padroes.retain(|(chave, _)| chave != malha_plano::ID_COTA_REF);
        let cota = r.cota_m.to_string().replace('.', ",");
        padroes.push((
            malha_plano::ID_COTA_REF.to_owned(),
            CampoJanela::Texto(cota),
        ));
    }
    padroes
}

/// Malha de antes do fck: o traspasse vazio queria dizer «não emendar», e agora vazio é «calcular». Então o que não é
/// número nos dois traspasses vira «0», para a edição manter o que a malha fazia.
fn zera_traspasse_antigo(padroes: &mut [(String, CampoJanela)]) {
    for (chave, campo) in padroes.iter_mut() {
        let traspasse = chave.as_str() == malha_plano::ID_TRASPASSE1
            || chave.as_str() == malha_plano::ID_TRASPASSE2;
        let CampoJanela::Texto(texto) = campo else {
            continue;
        };
        if traspasse && texto.trim().replace(',', ".").parse::<f64>().is_err() {
            *texto = "0".to_owned();
        }
    }
}

/// Edição a partir do mapa da janela (as escolhas ficam com o erro, se houver, para sair no desenho).
///
/// «Aberturas» vale só para esta edição (a próxima abre em «Manter»), e a cota de R fica a do lançamento, que é a
/// que vale na edição.
pub(crate) fn edicao_da_janela(dados: &DadosMalha, mapa: &HashMap<String, DialogValue>) -> Edicao {
    let mut campos = conjunto_janela::campos_do_mapa(mapa);
    campos.retain(|(chave, _)| {
        chave != malha_plano::ID_ABERTURAS && chave != malha_plano::ID_COTA_REF
    });
    campos.extend(
        dados
            .campos
            .iter()
            .filter(|(chave, _)| chave == malha_plano::ID_COTA_REF)
            .cloned(),
    );
    Edicao {
        dados: dados.clone(),
        campos,
        // Nome inválido (m1) vale como erro das escolhas: a seleção das aberturas nem abre.
        escolhas: malha_plano::escolhas_de(mapa, COMANDO_EDITAR, true)
            .and_then(|e| conjunto_janela::nome_da_peca(mapa, COMANDO_EDITAR).map(|_| e)),
        aberturas: Vec::new(),
    }
}

/// Passo `TRS_MALHAEDITAR_ABERTURAS`: seleção das aberturas novas.
pub(crate) fn despachar_aberturas(host: &mut dyn HostApi) {
    let guardado = EDICAO.lock().ok().and_then(|mut g| g.take());
    let Some((instante, edicao)) = guardado else {
        return host.push_error(&format!(
            "{COMANDO_ABERTURAS_EDITAR} é interno; use {COMANDO_EDITAR}"
        ));
    };
    if vencido(instante, Instant::now()) {
        return host.push_error(&format!(
            "o pedido de {COMANDO_EDITAR} venceu; rode {COMANDO_EDITAR} de novo"
        ));
    }
    host.start_interactive(Box::new(PegarAberturasEditar { edicao }));
}

/// Seleção das aberturas da edição. Enter sem seleção = sem aberturas.
pub(crate) struct PegarAberturasEditar {
    pub(crate) edicao: Edicao,
}

impl InteractiveCommand for PegarAberturasEditar {
    fn prompt(&self) -> String {
        "TRS_MALHAEDITAR: selecione as aberturas (polilinhas fechadas ou círculos) e tecle Enter; Enter sem seleção = sem aberturas".into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::NeedPoint
    }

    fn is_selection_gathering(&self) -> bool {
        true
    }

    fn accepts_drag_selection(&self) -> bool {
        true
    }

    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CommandStep {
        for h in handles {
            if !self.edicao.aberturas.contains(&h) {
                self.edicao.aberturas.push(h);
            }
        }
        CommandStep::NeedPoint
    }

    fn on_enter(&mut self) -> CommandStep {
        if let Ok(mut guarda) = EDICAO.lock() {
            *guarda = Some((Instant::now(), self.edicao.clone()));
        }
        CommandStep::Dispatch(COMANDO_EXECUTAR_EDITAR.into())
    }
}

/// Passo `TRS_MALHAEDITAR_EXECUTAR`: refaz a malha com a edição guardada.
pub(crate) fn executar_editar(host: &mut dyn HostApi) {
    let guardado = EDICAO.lock().ok().and_then(|mut g| g.take());
    let Some((instante, edicao)) = guardado else {
        return host.push_error(&format!(
            "{COMANDO_EXECUTAR_EDITAR} é interno; use {COMANDO_EDITAR}"
        ));
    };
    if vencido(instante, Instant::now()) {
        return host.push_error(&format!(
            "o pedido de {COMANDO_EDITAR} venceu; rode {COMANDO_EDITAR} de novo"
        ));
    }
    match editar(host, &edicao) {
        Ok(linhas) => {
            for linha in linhas {
                host.push_info(&linha);
            }
        }
        Err(motivo) => host.push_error(&motivo),
    }
}

/// Refaz a malha: conta com o contorno relido pelo handle, troca os conjuntos existentes da faixa e grava a linha.
pub(crate) fn editar(host: &mut dyn HostApi, edicao: &Edicao) -> Result<Vec<String>, String> {
    // Nome da peça conferido antes de qualquer troca: erro sai com o prefixo do comando e nada muda.
    conjunto_janela::validar_nome_nos_campos(&edicao.campos, COMANDO_EDITAR)?;
    let e = edicao.escolhas.clone()?;
    let dados = &edicao.dados;
    if e.plano.vertical() != dados.referencia.is_some() {
        return Err(format!(
            "{COMANDO_EDITAR}: o plano não se troca na edição; apague e lance de novo"
        ));
    }
    let (contorno, elevacao_m) = contorno_da_malha(host, dados.contorno)?;
    let aberturas = if e.escolher_aberturas {
        malha::aberturas_da_selecao(host, &edicao.aberturas, dados.contorno, COMANDO_EDITAR)?
    } else {
        malha::aberturas_guardadas(host, &dados.aberturas, COMANDO_EDITAR)?
    };
    let poligonos: Vec<Vec<Ponto2>> = aberturas.iter().map(|(_, p)| p.clone()).collect();
    let conta = malha_plano::conta(
        &e,
        &contorno,
        &poligonos,
        elevacao_m,
        dados.referencia.as_ref(),
        COMANDO_EDITAR,
    )?;
    if conta.malha.conjuntos.is_empty() {
        return Err(format!(
            "{COMANDO_EDITAR}: nenhuma barra coube no contorno; nada mudou"
        ));
    }
    let registro = conjunto_dwg::ler_registro(host)
        .map_err(|m| format!("{COMANDO_EDITAR}: {m}; nada mudou"))?;
    let antigos = malha_plano::ids_do_registro(&registro, dados.primeiro, dados.ultimo);
    let g = Gravacao {
        comando: COMANDO_EDITAR,
        rotulo: ROTULO_EDITAR,
        id: dados.id,
        campos: edicao.campos.clone(),
        contorno: dados.contorno,
        aberturas: aberturas.iter().map(|(h, _)| *h).collect(),
        referencia: dados.referencia,
        antigos,
        ordem: Some(dados.ordem),
    };
    let gravado = malha::gravar(host, g, &conta)?;
    malha::mensagens(&e, &conta, &gravado, COMANDO_EDITAR)
}

/// Abre `TRS_MALHAAPAGAR`: com seleção, apaga direto; sem ela, pede as barras.
pub(crate) fn despachar_apagar(host: &mut dyn HostApi) {
    let selecao = host.selection();
    if !selecao.is_empty() {
        apagar(host, &selecao);
        return;
    }
    host.start_interactive(Box::new(SelecionarMalhas {
        handles: BTreeSet::new(),
    }));
}

/// Seleção das barras das malhas a apagar, até o Enter.
struct SelecionarMalhas {
    handles: BTreeSet<Handle>,
}

impl InteractiveCommand for SelecionarMalhas {
    fn prompt(&self) -> String {
        "TRS_MALHAAPAGAR: selecione barras das malhas a apagar e tecle Enter".into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::NeedPoint
    }

    fn is_selection_gathering(&self) -> bool {
        true
    }

    fn accepts_drag_selection(&self) -> bool {
        true
    }

    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CommandStep {
        self.handles.extend(handles);
        CommandStep::NeedPoint
    }

    fn on_enter(&mut self) -> CommandStep {
        if let Ok(mut guarda) = APAGAR.lock() {
            *guarda = Some((Instant::now(), self.handles.iter().copied().collect()));
        }
        CommandStep::Dispatch(COMANDO_APAGAR_EXECUTAR.into())
    }
}

/// Passo `TRS_MALHAAPAGAR_EXECUTAR`: apaga as malhas da seleção guardada.
pub(crate) fn executar_apagar(host: &mut dyn HostApi) {
    let guardado = APAGAR.lock().ok().and_then(|mut g| g.take());
    let Some((instante, handles)) = guardado else {
        return host.push_error(&format!(
            "{COMANDO_APAGAR_EXECUTAR} é interno; use {COMANDO_APAGAR}"
        ));
    };
    if vencido(instante, Instant::now()) {
        return host.push_error(&format!(
            "o pedido de {COMANDO_APAGAR} venceu; rode {COMANDO_APAGAR} de novo"
        ));
    }
    apagar(host, &handles);
}

/// Apaga as malhas de cada barra da seleção. Seleção sem barra de malha é erro, e nada muda.
fn apagar(host: &mut dyn HostApi, selecao: &[Handle]) {
    let ids: BTreeSet<u32> = conjunto_apagar::ids_da_selecao(host, selecao);
    match apagar_malhas(host, &ids) {
        Ok(mensagem) => host.push_info(&mensagem),
        Err(motivo) => host.push_error(&motivo),
    }
}

/// Apaga as malhas que têm conjunto em `ids`: barras, conjuntos e linhas, num grupo de desfazer. Devolve a mensagem.
pub(crate) fn apagar_malhas(host: &mut dyn HostApi, ids: &BTreeSet<u32>) -> Result<String, String> {
    let lido = malha_dwg::ler(host).map_err(|m| format!("{COMANDO_APAGAR}: {m}; nada mudou"))?;
    let alvo: Vec<DadosMalha> = lido
        .legiveis
        .iter()
        .filter(|m| ids.iter().any(|id| m.contem(*id)))
        .cloned()
        .collect();
    if alvo.is_empty() {
        return Err(format!(
            "{COMANDO_APAGAR}: a seleção não tem barra de malha; nada mudou"
        ));
    }
    let mut registro = conjunto_dwg::ler_registro(host)
        .map_err(|m| format!("{COMANDO_APAGAR}: {m}; nada mudou"))?;
    let conjuntos: BTreeSet<u32> = alvo
        .iter()
        .flat_map(|m| malha_plano::ids_do_registro(&registro, m.primeiro, m.ultimo))
        .collect();
    let lista: Vec<u32> = conjuntos.iter().copied().collect();
    let previstas: usize = registro
        .conjuntos
        .iter()
        .filter(|c| lista.contains(&c.id))
        .map(|c| c.distribuicao.n as usize)
        .sum();
    let handles = conjunto_dwg::handles_dos_conjuntos(host, &lista);

    host.begin_undo_group(ROTULO_APAGAR);
    let remocao = conjunto_dwg::apagar_entidades(host, &handles);
    let mut registro_gravado = false;
    let resultado = if remocao.recusou > 0 {
        Err(format!(
            "{COMANDO_APAGAR}: o desenho recusou apagar {} barra(s) (camada travada?); nada mudou no registro{}",
            remocao.recusou,
            if remocao.saiu > 0 {
                format!(
                    "; {} barra(s) já saíram do desenho; {HINT_UNDO}",
                    remocao.saiu
                )
            } else {
                String::new()
            }
        ))
    } else {
        for id in &lista {
            registro.remover(*id);
        }
        conjunto_dwg::gravar_registro(host, &registro)
            .and_then(|()| {
                registro_gravado = true;
                malha_dwg::atualizar(host, &registro, None)
            })
            .map_err(|motivo| {
                let de_fato = remocao.saiu > 0 || registro_gravado;
                format!("{COMANDO_APAGAR}: {motivo}; {}", malha::dica(de_fato))
            })
    };
    host.end_undo_group();
    // Só suja o desenho se algo saiu dele ou se o registro foi gravado (como o molde).
    if remocao.saiu > 0 || registro_gravado {
        host.set_dirty();
    }
    let copiadas = remocao.saiu.saturating_sub(previstas);
    resultado.map(|()| {
        let mut texto = format!(
            "{COMANDO_APAGAR}: {} malha(s) apagada(s), {} conjunto(s), {} barra(s)",
            alvo.len(),
            lista.len(),
            remocao.saiu
        );
        if copiadas > 0 {
            texto.push_str(&format!(
                "; {}",
                malha_plano::aviso_copiadas(u32::try_from(copiadas).unwrap_or(u32::MAX))
            ));
        }
        texto
    })
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::conjunto_apagar;
    use crate::conjunto_dwg::{id_do_carimbo, ler_registro};
    use crate::malha::testes::{laje_a1, pares_a1, pedido, total_de_barras};
    use crate::malha_plano::testes::{mapa, texto};
    use crate::teste_host::FakeHost;
    use ocs_plugin_api::dialog::DialogControl;

    /// m1: nome inválido com «Escolher de novo» não abre a seleção das aberturas: o erro sai antes, na janela.
    #[test]
    fn edicao_com_nome_invalido_da_erro_antes_da_selecao_das_aberturas() {
        let mut h = FakeHost::default();
        let (c, a) = laje_a1(&mut h);
        let mut pares = pares_a1();
        pares.push((conjunto_janela::ID_NOME_PECA, texto("LAJE-1")));
        let mut p = pedido(&pares, c, vec![a]);
        p.campos = conjunto_janela::campos_do_mapa(&mapa(&pares));
        malha::lancar(&mut h, &p).expect("lança");
        let dados = malha_dwg::ler(&h).expect("malhas").legiveis[0].clone();
        let mut trocas = pares_a1();
        trocas.push((conjunto_janela::ID_NOME_PECA, texto("L|1")));
        trocas.push((
            malha_plano::ID_ABERTURAS,
            DialogValue::Choice {
                index: 1,
                text: String::new(),
            },
        ));
        let erro = edicao_da_janela(&dados, &mapa(&trocas))
            .escolhas
            .expect_err("nome inválido");
        assert!(erro.starts_with("TRS_MALHAEDITAR: "), "{erro}");
        let mut validas = pares_a1();
        validas.push((conjunto_janela::ID_NOME_PECA, texto("LAJE-1")));
        validas.push((
            malha_plano::ID_ABERTURAS,
            DialogValue::Choice {
                index: 1,
                text: String::new(),
            },
        ));
        let ok = edicao_da_janela(&dados, &mapa(&validas))
            .escolhas
            .expect("nome válido");
        assert!(ok.escolher_aberturas);
    }

    /// Lança a A1 no desenho de teste e devolve o host e os handles (contorno, abertura).
    fn desenho_a1() -> (FakeHost, Handle, Handle) {
        let mut host = FakeHost::default();
        let (c, a) = laje_a1(&mut host);
        malha::lancar(&mut host, &pedido(&pares_a1(), c, vec![a])).expect("lança");
        (host, c, a)
    }

    /// Handle da primeira barra de malha do desenho.
    fn primeira_barra(host: &FakeHost) -> Handle {
        host.doc
            .entities()
            .find(|e| id_do_carimbo(e).is_some())
            .map(|e| e.common().handle)
            .expect("barra")
    }

    /// Edição sobre a malha da barra `h`: a janela da A1 com `trocas` por cima (a janela reabre com os valores guardados).
    fn edicao_com(host: &FakeHost, h: Handle, trocas: &[(&str, DialogValue)]) -> Edicao {
        let dados = dados_da_malha(host, h).expect("malha da barra");
        let mut pares = pares_a1();
        pares.extend(trocas.iter().map(|(k, v)| (*k, v.clone())));
        let m = mapa(&pares);
        Edicao {
            dados,
            campos: conjunto_janela::campos_do_mapa(&m),
            escolhas: malha_plano::escolhas_de(&m, COMANDO_EDITAR, true),
            aberturas: Vec::new(),
        }
    }

    /// N dos conjuntos com a bitola de Ø12,5 (direção 1 da A1), em ordem.
    fn n_da_direcao_1(host: &FakeHost) -> Vec<u32> {
        let registro = ler_registro(host).expect("registro");
        let mut ns: Vec<u32> = registro
            .conjuntos
            .iter()
            .filter(|c| c.bitola == aco_lista::Bitola::D12_5)
            .map(|c| c.pos)
            .collect();
        ns.sort_unstable();
        ns
    }

    #[test]
    fn editar_so_o_espacamento_da_direcao_2_e_voltar_mantem_os_n_da_direcao_1() {
        let (mut host, _, _) = desenho_a1();
        let antes = n_da_direcao_1(&host);
        let h = primeira_barra(&host);
        let alterada = edicao_com(&host, h, &[(malha_plano::ID_ESPACAMENTO2, texto("25"))]);
        editar(&mut host, &alterada).expect("edita espaçamento 2");
        assert_eq!(n_da_direcao_1(&host), antes);
        let h2 = primeira_barra(&host);
        let volta = edicao_com(&host, h2, &[(malha_plano::ID_ESPACAMENTO2, texto("20"))]);
        editar(&mut host, &volta).expect("volta ao espaçamento 20");
        assert_eq!(n_da_direcao_1(&host), antes);
        assert_eq!(total_de_barras(&host), 148);
    }

    #[test]
    fn trocar_planta_por_vertical_recusa_na_edicao() {
        let (host, _, _) = desenho_a1();
        let h = primeira_barra(&host);
        let edicao = edicao_com(
            &host,
            h,
            &[
                (malha_plano::ID_PLANO, malha_plano::testes::escolha(2)),
                (malha_plano::ID_COTA_REF, texto("50")),
            ],
        );
        let erro = editar(&mut FakeHost::default(), &edicao).expect_err("recusa");
        assert!(erro.contains("o plano não se troca na edição"), "{erro}");
    }

    #[test]
    fn abertura_apagada_com_manter_recusa_e_nada_muda() {
        let (mut host, _, a) = desenho_a1();
        let antes = total_de_barras(&host);
        host.remove_entity(a);
        let h = primeira_barra(&host);
        let edicao = edicao_com(&host, h, &[]);
        let erro = editar(&mut host, &edicao).expect_err("abertura sumiu");
        assert!(
            erro.contains("uma abertura do lançamento não existe mais"),
            "{erro}"
        );
        assert!(erro.contains("Escolher de novo"), "{erro}");
        assert_eq!(total_de_barras(&host), antes);
    }

    #[test]
    fn apagar_a_malha_tira_barras_conjuntos_e_linha_num_grupo_de_desfazer() {
        let (mut host, _, _) = desenho_a1();
        let ids: BTreeSet<u32> = ler_registro(&host)
            .expect("registro")
            .conjuntos
            .iter()
            .map(|c| c.id)
            .collect();
        let msg = apagar_malhas(&mut host, &ids).expect("apaga");
        assert_eq!(
            msg,
            "TRS_MALHAAPAGAR: 1 malha(s) apagada(s), 16 conjunto(s), 148 barra(s)"
        );
        assert!(ler_registro(&host).expect("registro").conjuntos.is_empty());
        assert!(malha_dwg::ler(&host).expect("malhas").legiveis.is_empty());
        assert_eq!(total_de_barras(&host), 0);
        assert!(
            host.sequencia
                .iter()
                .any(|s| s == "begin:TRSul: apagar malha")
        );
    }

    #[test]
    fn apagar_sem_barra_de_malha_erra_e_nada_muda() {
        let mut host = FakeHost::default();
        let ids: BTreeSet<u32> = [1].into_iter().collect();
        let erro = apagar_malhas(&mut host, &ids).expect_err("sem malha");
        assert_eq!(
            erro,
            "TRS_MALHAAPAGAR: a seleção não tem barra de malha; nada mudou"
        );
    }

    #[test]
    fn conjunto_apagar_numa_barra_de_malha_tira_so_o_conjunto_e_editar_recria() {
        let (mut host, _, _) = desenho_a1();
        let h = primeira_barra(&host);
        host.selecao = vec![h];
        conjunto_apagar::despachar(&mut host);
        assert_eq!(ler_registro(&host).expect("registro").conjuntos.len(), 15);
        assert_eq!(malha_dwg::ler(&host).expect("malhas").legiveis.len(), 1);
        let h2 = primeira_barra(&host);
        let edicao = edicao_com(&host, h2, &[]);
        editar(&mut host, &edicao).expect("recria");
        assert_eq!(ler_registro(&host).expect("registro").conjuntos.len(), 16);
        assert_eq!(total_de_barras(&host), 148);
    }

    #[test]
    fn barra_que_nao_e_de_malha_nao_entra_na_edicao_de_malha() {
        let mut host = FakeHost::default();
        let (c, _) = laje_a1(&mut host);
        let erro = dados_da_malha(&host, c).expect_err("não é de malha");
        assert_eq!(
            erro,
            "TRS_MALHAEDITAR: a barra clicada não é de malha; use TRS_CONJUNTOEDITAR"
        );
    }

    /// Lança a A1 com o nome da peça (a janela devolve o campo como texto).
    fn desenho_a1_com_nome(nome: &str) -> (FakeHost, Handle, Handle) {
        let mut host = FakeHost::default();
        let (c, a) = laje_a1(&mut host);
        let mut pares = pares_a1();
        pares.push((conjunto_janela::ID_NOME_PECA, texto(nome)));
        let mut p = pedido(&pares, c, vec![a]);
        p.campos = conjunto_janela::campos_do_mapa(&mapa(&pares));
        malha::lancar(&mut host, &p).expect("lança");
        (host, c, a)
    }

    /// Nome da peça de cada conjunto do registro, em ordem de id. A edição refaz os conjuntos com ids novos: quem
    /// compara é o nome, não o id.
    fn nomes_dos_conjuntos(host: &FakeHost) -> Vec<String> {
        let nomes = crate::conjuntos_ifc::nomes_de_peca(host).expect("nomes");
        let registro = ler_registro(host).expect("registro");
        registro
            .conjuntos
            .iter()
            .map(|c| nomes.get(&c.id).cloned().unwrap_or_default())
            .collect()
    }

    #[test]
    fn malha_com_nome_da_a_todos_os_conjuntos_e_a_janela_de_edicao_mostra() {
        let (host, _, _) = desenho_a1_com_nome("LAJE-1");
        let nomes = nomes_dos_conjuntos(&host);
        assert!(!nomes.is_empty());
        assert!(nomes.iter().all(|n| n == "LAJE-1"), "{nomes:?}");
        let h = primeira_barra(&host);
        let dados = dados_da_malha(&host, h).expect("malha");
        let janela = malha::janela_malha(TITULO_EDITAR, &padroes_da_edicao(&dados), true);
        let mostrado = janela
            .rows
            .iter()
            .flat_map(|r| r.controls.iter())
            .find_map(|c| match c {
                DialogControl::Text { id, default, .. } if id == conjunto_janela::ID_NOME_PECA => {
                    Some(default.clone())
                }
                _ => None,
            });
        assert_eq!(mostrado.as_deref(), Some("LAJE-1"));
    }

    #[test]
    fn editar_malha_mantendo_o_nome_nao_muda_os_nomes() {
        let (mut host, _, _) = desenho_a1_com_nome("LAJE-1");
        let antes = nomes_dos_conjuntos(&host);
        let h = primeira_barra(&host);
        let mantida = edicao_com(
            &host,
            h,
            &[(conjunto_janela::ID_NOME_PECA, texto("LAJE-1"))],
        );
        editar(&mut host, &mantida).expect("edita sem mudar nada");
        assert_eq!(nomes_dos_conjuntos(&host), antes);
    }

    #[test]
    fn editar_malha_digitando_o_nome_da_laje_troca_o_nome_de_todos() {
        let (mut host, _, _) = desenho_a1_com_nome("");
        assert!(nomes_dos_conjuntos(&host).iter().all(String::is_empty));
        let h = primeira_barra(&host);
        let trocada = edicao_com(
            &host,
            h,
            &[(conjunto_janela::ID_NOME_PECA, texto("LAJE-1"))],
        );
        editar(&mut host, &trocada).expect("digita o nome");
        assert!(nomes_dos_conjuntos(&host).iter().all(|n| n == "LAJE-1"));
    }

    #[test]
    fn nome_com_pipe_na_edicao_da_malha_recusa_e_nada_muda() {
        let (mut host, _, _) = desenho_a1_com_nome("LAJE-1");
        let antes = nomes_dos_conjuntos(&host);
        let total_antes = total_de_barras(&host);
        let h = primeira_barra(&host);
        let ruim = edicao_com(&host, h, &[(conjunto_janela::ID_NOME_PECA, texto("L|1"))]);
        let erro = editar(&mut host, &ruim).expect_err("separador no nome");
        assert!(erro.starts_with("TRS_MALHAEDITAR: "), "{erro}");
        assert_eq!(nomes_dos_conjuntos(&host), antes);
        assert_eq!(total_de_barras(&host), total_antes);
    }
}

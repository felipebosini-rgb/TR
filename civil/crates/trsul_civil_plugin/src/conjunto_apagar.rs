//! `TRS_CONJUNTOAPAGAR` (Etapa 6B, Partes 3B1 e 3B2): apaga conjuntos modelados a partir das barras selecionadas.
//!
//! Com barras de conjunto na seleção (feita antes do comando, ou pedida depois dele), apaga essas barras e tira do
//! registro os conjuntos a que pertencem. As barras saem ANTES: o registro só é gravado se a base tirou todas; se
//! ela recusar alguma, o registro fica como estava. Id que não está no registro (cópia órfã) só tem as barras
//! apagadas.
//!
//! Sem barra de conjunto na seleção (seleção vazia, ou só entidades que não são barras de conjunto), tira do
//! registro os conjuntos que não têm nenhuma barra no desenho: é a saída para o conjunto que ficou sem barras
//! (ERASE comum, por exemplo, não mexe no registro).

use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;
use std::time::Instant;

use ocs_plugin_api::host::{CommandStep, Handle, HostApi, InteractiveCommand};

use crate::conjunto_dwg;
use crate::conjunto_janela;
use crate::projeto::vencido;

/// Comando do usuário.
pub(crate) const COMANDO: &str = "TRS_CONJUNTOAPAGAR";
/// Passo interno: apaga as barras da seleção guardada.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_CONJUNTOAPAGAR_EXECUTAR";
const ROTULO_DESFAZER: &str = "TRSul: apagar conjunto";

/// Seleção guardada entre o comando de seleção e o passo de apagar, com o instante em que foi guardada.
static PENDENTE: Mutex<Option<(Instant, Vec<Handle>)>> = Mutex::new(None);

/// Comando de seleção: junta as barras escolhidas até o Enter.
struct SelecionarBarras {
    handles: BTreeSet<Handle>,
}

impl InteractiveCommand for SelecionarBarras {
    fn prompt(&self) -> String {
        "TRS_CONJUNTOAPAGAR: selecione barras dos conjuntos a apagar e tecle Enter".into()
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
        if let Ok(mut guarda) = PENDENTE.lock() {
            *guarda = Some((Instant::now(), self.handles.iter().copied().collect()));
        }
        CommandStep::Dispatch(COMANDO_EXECUTAR.into())
    }
}

/// Aviso dos dados da janela depois de apagar: linhas ilegíveis puladas (os conjuntos delas não poderão ser editados),
/// ou a falha da gravação. `fecho` é o fim da frase (o apagar ou a limpeza «vale»).
fn aviso_da_janela(resultado: Result<usize, String>, fecho: &str) -> Option<String> {
    match resultado {
        Ok(0) => None,
        Ok(perdidos) => Some(conjunto_janela::aviso_perdidos(COMANDO, perdidos)),
        Err(motivo) => Some(format!(
            "{COMANDO}: aviso: os dados da janela não foram atualizados ({motivo}); {fecho}"
        )),
    }
}

/// Abre `TRS_CONJUNTOAPAGAR`: com seleção, apaga direto; sem ela, pede a seleção.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    let selecao = host.selection();
    if !selecao.is_empty() {
        apagar(host, &selecao);
        return;
    }
    host.start_interactive(Box::new(SelecionarBarras {
        handles: BTreeSet::new(),
    }));
}

/// Passo `TRS_CONJUNTOAPAGAR_EXECUTAR`: apaga as barras guardadas pelo comando de seleção.
pub(crate) fn executar(host: &mut dyn HostApi) {
    let guardado = PENDENTE.lock().ok().and_then(|mut g| g.take());
    let Some((instante, handles)) = guardado else {
        host.push_error(&format!("{COMANDO_EXECUTAR} é interno; use {COMANDO}"));
        return;
    };
    if vencido(instante, Instant::now()) {
        host.push_error(&format!(
            "o pedido de {COMANDO} venceu; rode {COMANDO} de novo"
        ));
        return;
    }
    apagar(host, &handles);
}

/// Apaga os conjuntos ligados à seleção. Sem barra de conjunto nela, cai na limpeza dos conjuntos sem barras.
fn apagar(host: &mut dyn HostApi, selecao: &[Handle]) {
    let ids = ids_da_selecao(host, selecao);
    if ids.is_empty() {
        limpar_sem_barras(host);
        return;
    }
    let mut registro = match conjunto_dwg::ler_registro(host) {
        Ok(registro) => registro,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}; nada mudou"));
            return;
        }
    };
    // Os N dos conjuntos que saem (sem repetição, em ordem), e quantos conjuntos eram.
    let posicoes: BTreeSet<u32> = registro
        .conjuntos
        .iter()
        .filter(|c| ids.contains(&c.id))
        .map(|c| c.pos)
        .collect();
    let mut k = 0usize;
    for id in &ids {
        if registro.remover(*id) {
            k += 1;
        }
    }
    let ids_vec: Vec<u32> = ids.iter().copied().collect();
    let alvo = conjunto_dwg::handles_dos_conjuntos(host, &ids_vec);

    host.begin_undo_group(ROTULO_DESFAZER);
    // As barras saem antes: o registro só é gravado se a base tirou todas.
    let remocao = conjunto_dwg::apagar_entidades(host, &alvo);
    let mut aviso_janela = None;
    let resultado = if remocao.recusou > 0 {
        Err(format!(
            "o desenho recusou apagar {} barra(s) (camada travada?); nada mudou no registro{}",
            remocao.recusou,
            barras_que_sairam(remocao.saiu)
        ))
    } else if k > 0 {
        match conjunto_dwg::gravar_registro(host, &registro) {
            Ok(()) => {
                // Os dados da janela seguem o registro, no mesmo grupo de desfazer.
                aviso_janela = aviso_da_janela(
                    conjunto_janela::atualizar(host, &registro, None),
                    "o apagar vale",
                );
                Ok(())
            }
            Err(motivo) => Err(format!("{motivo}{}", barras_que_sairam(remocao.saiu))),
        }
    } else {
        Ok(())
    };
    host.end_undo_group();
    if remocao.saiu > 0 || k > 0 {
        host.set_dirty();
    }
    match resultado {
        Err(motivo) => host.push_error(&format!("{COMANDO}: {motivo}")),
        Ok(()) => {
            host.push_info(&mensagem(k, &posicoes, remocao.saiu));
            if let Some(aviso) = aviso_janela {
                host.push_info(&aviso);
            }
        }
    }
}

/// Trecho que a mensagem de erro acrescenta quando a base já tirou barras do desenho antes de recusar ou de falhar ao
/// gravar o registro: elas não voltam sozinhas, e o undo as traz (N1 da revisão 2). Vazio quando nenhuma saiu.
fn barras_que_sairam(saiu: usize) -> String {
    if saiu == 0 {
        String::new()
    } else {
        format!("; {saiu} barra(s) já saíram do desenho: desfaça (undo) para trazê-las de volta")
    }
}

/// Seleção sem barra de conjunto (ou vazia): tira do registro os conjuntos com zero barras no desenho. Um grupo de
/// desfazer; se não há nenhum, diz isso com erro e não muda nada.
fn limpar_sem_barras(host: &mut dyn HostApi) {
    let mut registro = match conjunto_dwg::ler_registro(host) {
        Ok(registro) => registro,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}; nada mudou"));
            return;
        }
    };
    let contagem: HashMap<u32, u32> = conjunto_dwg::barras_por_conjunto(host);
    let vazios: Vec<(u32, u32)> = registro
        .conjuntos
        .iter()
        .filter(|c| contagem.get(&c.id).copied().unwrap_or(0) == 0)
        .map(|c| (c.id, c.pos))
        .collect();
    if vazios.is_empty() {
        host.push_error(&format!(
            "{COMANDO}: nenhuma barra de conjunto selecionada e nenhum conjunto sem barras no registro"
        ));
        return;
    }
    let mut posicoes: BTreeSet<u32> = BTreeSet::new();
    for (id, pos) in &vazios {
        registro.remover(*id);
        posicoes.insert(*pos);
    }
    host.begin_undo_group(ROTULO_DESFAZER);
    let gravado = conjunto_dwg::gravar_registro(host, &registro);
    let aviso_janela = match gravado {
        Ok(()) => aviso_da_janela(
            conjunto_janela::atualizar(host, &registro, None),
            "a limpeza vale",
        ),
        Err(_) => None,
    };
    host.end_undo_group();
    match gravado {
        Err(motivo) => host.push_error(&format!("{COMANDO}: {motivo}")),
        Ok(()) => {
            host.set_dirty();
            let nos: Vec<String> = posicoes.iter().map(|n| format!("N{n}")).collect();
            host.push_info(&format!(
                "{COMANDO}: {} conjunto(s) sem barras tirado(s) do registro ({})",
                vazios.len(),
                nos.join(", ")
            ));
            if let Some(aviso) = aviso_janela {
                host.push_info(&aviso);
            }
        }
    }
}

/// Ids dos conjuntos das entidades selecionadas, sem repetição.
pub(crate) fn ids_da_selecao(host: &dyn HostApi, selecao: &[Handle]) -> BTreeSet<u32> {
    let escolhidas: BTreeSet<Handle> = selecao.iter().copied().collect();
    host.document()
        .entities()
        .filter(|e| escolhidas.contains(&e.common().handle))
        .filter_map(conjunto_dwg::id_do_carimbo)
        .collect()
}

/// `TRS_CONJUNTOAPAGAR: 2 conjunto(s) apagado(s) (N6, N7), 42 barra(s) do desenho`. Sem conjunto (cópia órfã), sem
/// o trecho entre parênteses.
fn mensagem(k: usize, posicoes: &BTreeSet<u32>, barras: usize) -> String {
    let nos: Vec<String> = posicoes.iter().map(|n| format!("N{n}")).collect();
    let lista = if nos.is_empty() {
        String::new()
    } else {
        format!(" ({})", nos.join(", "))
    };
    format!("{COMANDO}: {k} conjunto(s) apagado(s){lista}, {barras} barra(s) do desenho")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use std::sync::Mutex as TravaMutex;
    use std::time::Duration;

    use aco_lista::conjunto::{NovoConjunto, RegistroConjuntos};
    use aco_lista::encosto::Distribuicao;
    use aco_lista::formato::{Receita, UsoDobra};
    use aco_lista::{Aco, Bitola, ListaDeFerros};
    use ocs_plugin_api::host::EntityType;
    use ocs_plugin_api::host::document::entities::Polyline3D;
    use ocs_plugin_api::host::document::types::Vector3;
    use ocs_plugin_api::host::{ExtendedDataRecord, XDataValue};

    use super::*;
    use crate::canal_escrita::APP_XDATA;
    use crate::conjunto_dwg::{
        NOME_CONJUNTOS, carimbo_conjunto, gravar_registro, id_do_carimbo, ler_registro,
    };
    use crate::teste_host::FakeHost;

    /// `PENDENTE` é estado global: os testes que o usam rodam um de cada vez.
    static TRAVA: TravaMutex<()> = TravaMutex::new(());

    fn trava() -> std::sync::MutexGuard<'static, ()> {
        TRAVA
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn novo(a_cm: f64) -> NovoConjunto {
        NovoConjunto {
            aco: Aco::CA50,
            bitola: Bitola::D10,
            uso: UsoDobra::Barra,
            receita: Receita::reta(a_cm),
            origem_m: [0.0, 0.0, 0.0],
            eixo_x: [1.0, 0.0, 0.0],
            eixo_y: [0.0, 1.0, 0.0],
            distribuicao: Distribuicao::unica(),
            cobrimento_cm: 0.0,
        }
    }

    /// Barra 3D, com o carimbo `CONJUNTO` do id dado (ou sem carimbo).
    fn barra_de(id: Option<u32>) -> EntityType {
        let vertices = vec![Vector3::new(0.0, 0.0, 0.0), Vector3::new(1.0, 0.0, 0.0)];
        let mut e = EntityType::Polyline3D(Polyline3D::from_points(vertices));
        if let Some(id) = id {
            e.common_mut()
                .extended_data
                .add_record(carimbo_conjunto(id));
        }
        e
    }

    /// Barra 3D com o carimbo `TRSUL_CIVIL` de OUTRA classe (`ARMADURA_3D`), com o mesmo id.
    fn barra_de_outra_classe(id: u32) -> EntityType {
        let vertices = vec![Vector3::new(0.0, 0.0, 0.0), Vector3::new(1.0, 0.0, 0.0)];
        let mut e = EntityType::Polyline3D(Polyline3D::from_points(vertices));
        let mut r = ExtendedDataRecord::new(APP_XDATA);
        r.add_value(XDataValue::String("ARMADURA_3D".into()));
        r.add_value(XDataValue::Integer16(1));
        r.add_value(XDataValue::String(id.to_string()));
        e.common_mut().extended_data.add_record(r);
        e
    }

    /// Dois conjuntos (id 1 em N1, id 2 em N2; a 2ª com 2 barras) e uma barra sem carimbo.
    /// Handles na ordem: barra do id 1, duas do id 2, barra sem carimbo.
    fn cenario() -> (FakeHost, Vec<Handle>) {
        let mut host = FakeHost::default();
        let mut registro = RegistroConjuntos::default();
        registro
            .inserir(&ListaDeFerros::default(), novo(100.0))
            .unwrap();
        registro
            .inserir(&ListaDeFerros::default(), novo(200.0))
            .unwrap();
        gravar_registro(&mut host, &registro).unwrap();
        let mut handles = host.add_entities(vec![barra_de(Some(1))]);
        handles.extend(host.add_entities(vec![barra_de(Some(2)), barra_de(Some(2))]));
        handles.extend(host.add_entities(vec![barra_de(None)]));
        (host, handles)
    }

    fn barras_com_id(host: &FakeHost, id: u32) -> usize {
        host.doc
            .entities()
            .filter(|e| id_do_carimbo(e) == Some(id))
            .count()
    }

    fn sem_pendente() {
        PENDENTE.lock().unwrap().take();
    }

    #[test]
    fn apaga_o_conjunto_da_barra_selecionada_e_so_ele() {
        let _t = trava();
        let (mut host, h) = cenario();
        host.set_selection(&[h[1]]).unwrap();
        despachar(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(host.sujo, "apagar muda o desenho");
        let registro = ler_registro(&host).unwrap();
        let ids: Vec<u32> = registro.conjuntos.iter().map(|c| c.id).collect();
        assert_eq!(ids, vec![1]);
        assert_eq!((registro.maior_pos, registro.maior_id), (2, 2));
        assert_eq!(barras_com_id(&host, 2), 0);
        assert_eq!(barras_com_id(&host, 1), 1);
        assert_eq!(
            host.infos,
            vec![
                "TRS_CONJUNTOAPAGAR: 1 conjunto(s) apagado(s) (N2), 2 barra(s) do desenho"
                    .to_owned()
            ]
        );
    }

    #[test]
    fn dois_conjuntos_na_selecao_listam_os_n_em_ordem() {
        let _t = trava();
        let (mut host, h) = cenario();
        host.set_selection(&[h[2], h[0], h[1]]).unwrap();
        despachar(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(ler_registro(&host).unwrap().conjuntos.is_empty());
        assert_eq!(barras_com_id(&host, 1), 0);
        assert_eq!(barras_com_id(&host, 2), 0);
        assert_eq!(
            host.infos,
            vec![
                "TRS_CONJUNTOAPAGAR: 2 conjunto(s) apagado(s) (N1, N2), 3 barra(s) do desenho"
                    .to_owned()
            ]
        );
    }

    #[test]
    fn camada_travada_da_erro_e_o_registro_nao_muda() {
        let _t = trava();
        let (mut host, h) = cenario();
        host.falha_remocao = true;
        host.set_selection(&[h[1]]).unwrap();
        despachar(&mut host);
        assert_eq!(
            host.erros,
            vec![
                "TRS_CONJUNTOAPAGAR: o desenho recusou apagar 2 barra(s) (camada travada?); nada mudou no registro"
                    .to_owned()
            ]
        );
        assert!(host.infos.is_empty());
        // O registro não foi gravado: o conjunto 2 segue nele, com as duas barras que ainda estão no desenho.
        let registro = ler_registro(&host).unwrap();
        assert_eq!(registro.conjuntos.len(), 2);
        assert_eq!(barras_com_id(&host, 2), 2);
        assert!(!host.eventos.iter().any(|s| s.starts_with("update_xrecord")));
        assert_eq!(host.eventos.last().map(String::as_str), Some("end"));
    }

    #[test]
    fn barras_saem_antes_de_o_registro_ser_gravado() {
        let _t = trava();
        let (mut host, h) = cenario();
        host.set_selection(&[h[1]]).unwrap();
        despachar(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let ultimo_apagar = host
            .eventos
            .iter()
            .rposition(|s| s == "remove_entity")
            .expect("apagou");
        let gravacao = host
            .eventos
            .iter()
            .position(|s| s == "update_xrecord:ARMADURA_CONJUNTOS")
            .expect("gravou o registro");
        assert!(ultimo_apagar < gravacao, "{:?}", host.eventos);
        assert_eq!(
            host.eventos
                .iter()
                .filter(|s| s.starts_with("begin:"))
                .count(),
            1
        );
    }

    #[test]
    fn selecao_sem_barra_de_conjunto_nao_apaga_conjunto_com_barras() {
        let _t = trava();
        let (mut host, h) = cenario();
        let antes = host.doc.entities().count();
        host.set_selection(&[h[3]]).unwrap();
        despachar(&mut host);
        assert_eq!(
            host.erros,
            vec![
                "TRS_CONJUNTOAPAGAR: nenhuma barra de conjunto selecionada e nenhum conjunto sem barras no registro"
                    .to_owned()
            ]
        );
        assert_eq!(host.doc.entities().count(), antes);
        assert!(!host.eventos.iter().any(|s| s.starts_with("begin:")));
        assert_eq!(ler_registro(&host).unwrap().conjuntos.len(), 2);
    }

    #[test]
    fn barra_orfa_sem_registro_e_apagada_so_das_barras() {
        let _t = trava();
        let mut host = FakeHost::default();
        let handles = host.add_entities(vec![barra_de(Some(9))]);
        host.set_selection(&handles).unwrap();
        despachar(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(barras_com_id(&host, 9), 0);
        assert!(!host.xrecords.contains_key(NOME_CONJUNTOS));
        assert!(host.sujo, "apagar a cópia órfã muda o desenho");
        assert_eq!(
            host.infos,
            vec!["TRS_CONJUNTOAPAGAR: 0 conjunto(s) apagado(s), 1 barra(s) do desenho".to_owned()]
        );
    }

    #[test]
    fn barra_de_outra_classe_com_o_mesmo_id_nao_e_apagada() {
        let _t = trava();
        let (mut host, _h) = cenario();
        let intrusa = host.add_entities(vec![barra_de_outra_classe(1)]);
        host.set_selection(&intrusa).unwrap();
        despachar(&mut host);
        assert_eq!(host.erros.len(), 1, "{:?}", host.erros);
        assert!(
            host.doc.entities().any(|e| e.common().handle == intrusa[0]),
            "a entidade de outra classe não sai"
        );
        // O conjunto 1 tem a barra dele e continua no registro.
        assert_eq!(barras_com_id(&host, 1), 1);
        assert_eq!(ler_registro(&host).unwrap().conjuntos.len(), 2);
    }

    #[test]
    fn sem_selecao_abre_a_selecao_e_apaga_no_passo_interno() {
        let _t = trava();
        let (mut host, h) = cenario();
        sem_pendente();
        despachar(&mut host);
        assert_eq!(host.janelas, 1);
        let mut cmd = host.janela_aberta.take().expect("janela de seleção");
        assert!(cmd.is_selection_gathering());
        cmd.on_selection_complete(vec![h[0]]);
        let passo = cmd.on_enter();
        assert!(matches!(passo, CommandStep::Dispatch(ref c) if c.as_str() == COMANDO_EXECUTAR));
        executar(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(barras_com_id(&host, 1), 0);
        assert!(
            ler_registro(&host)
                .unwrap()
                .conjuntos
                .iter()
                .all(|c| c.id != 1)
        );
    }

    #[test]
    fn enter_sem_selecao_sem_conjunto_vazio_da_erro_e_nada_muda() {
        let _t = trava();
        let (mut host, _h) = cenario();
        sem_pendente();
        despachar(&mut host);
        let mut cmd = host.janela_aberta.take().expect("janela de seleção");
        cmd.on_enter();
        executar(&mut host);
        assert_eq!(
            host.erros,
            vec![
                "TRS_CONJUNTOAPAGAR: nenhuma barra de conjunto selecionada e nenhum conjunto sem barras no registro"
                    .to_owned()
            ]
        );
        assert_eq!(ler_registro(&host).unwrap().conjuntos.len(), 2);
    }

    #[test]
    fn enter_sem_selecao_tira_do_registro_o_conjunto_sem_barras() {
        let _t = trava();
        let (mut host, h) = cenario();
        // Apaga as barras do id 1 pela automação (como o ERASE): o conjunto 1 fica sem barras.
        host.remove_entities(vec![h[0]]);
        sem_pendente();
        despachar(&mut host);
        let mut cmd = host.janela_aberta.take().expect("janela de seleção");
        cmd.on_enter();
        executar(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(
            host.infos,
            vec![
                "TRS_CONJUNTOAPAGAR: 1 conjunto(s) sem barras tirado(s) do registro (N1)"
                    .to_owned()
            ]
        );
        let ids: Vec<u32> = ler_registro(&host)
            .unwrap()
            .conjuntos
            .iter()
            .map(|c| c.id)
            .collect();
        assert_eq!(ids, vec![2]);
        assert!(host.sujo);
        assert_eq!(
            host.eventos
                .iter()
                .filter(|s| s.starts_with("begin:"))
                .count(),
            1
        );
        assert_eq!(barras_com_id(&host, 2), 2, "as barras do conjunto 2 ficam");
    }

    #[test]
    fn selecao_de_entidades_sem_carimbo_tambem_limpa_os_conjuntos_sem_barras() {
        let _t = trava();
        let (mut host, h) = cenario();
        host.remove_entities(vec![h[0]]);
        // A barra sem carimbo (h[3]) está na seleção: não é barra de conjunto, então vale a limpeza.
        host.set_selection(&[h[3]]).unwrap();
        despachar(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(
            host.infos,
            vec![
                "TRS_CONJUNTOAPAGAR: 1 conjunto(s) sem barras tirado(s) do registro (N1)"
                    .to_owned()
            ]
        );
        assert_eq!(ler_registro(&host).unwrap().conjuntos.len(), 1);
    }

    #[test]
    fn limpeza_sem_conjunto_vazio_nao_mexe_no_registro() {
        let _t = trava();
        let (mut host, h) = cenario();
        // Os dois conjuntos têm barras: nada a tirar.
        host.set_selection(&[h[3]]).unwrap();
        despachar(&mut host);
        assert_eq!(host.erros.len(), 1);
        assert!(!host.sujo);
        assert!(!host.eventos.iter().any(|s| s.starts_with("update_xrecord")));
        assert_eq!(ler_registro(&host).unwrap().conjuntos.len(), 2);
    }

    #[test]
    fn passo_interno_sem_pedido_da_mensagem_de_uso() {
        let _t = trava();
        let mut host = FakeHost::default();
        sem_pendente();
        executar(&mut host);
        assert_eq!(
            host.erros,
            vec!["TRS_CONJUNTOAPAGAR_EXECUTAR é interno; use TRS_CONJUNTOAPAGAR".to_owned()]
        );
    }

    #[test]
    fn pedido_vencido_da_erro_e_nao_apaga() {
        let _t = trava();
        let (mut host, h) = cenario();
        let antigo = Instant::now() - Duration::from_secs(3600);
        *PENDENTE.lock().unwrap() = Some((antigo, vec![h[0]]));
        executar(&mut host);
        assert_eq!(
            host.erros,
            vec![
                "o pedido de TRS_CONJUNTOAPAGAR venceu; rode TRS_CONJUNTOAPAGAR de novo".to_owned()
            ]
        );
        assert_eq!(barras_com_id(&host, 1), 1);
    }

    /// Dados da janela de exemplo para o conjunto `id` (ponto de inserção na origem).
    fn janela_de(id: u32) -> crate::conjunto_janela::DadosJanela {
        crate::conjunto_janela::DadosJanela {
            id,
            campos: Vec::new(),
            alvo: crate::conjunto_janela::Alvo::Ponto([0.0, 0.0, 0.0]),
            referencia: None,
            ancora: None,
        }
    }

    #[test]
    fn apagar_regrava_os_dados_da_janela_sem_o_id_apagado() {
        let _t = trava();
        let (mut host, h) = cenario();
        crate::conjunto_janela::gravar(&mut host, &[janela_de(1), janela_de(2)]).unwrap();
        host.set_selection(&[h[1]]).unwrap();
        despachar(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(host.infos.len(), 1, "{:?}", host.infos);
        let ids: Vec<u32> = crate::conjunto_janela::ler(&host)
            .unwrap()
            .iter()
            .map(|d| d.id)
            .collect();
        assert_eq!(ids, vec![1]);
    }

    #[test]
    fn apagar_com_dados_da_janela_ilegiveis_vale_e_da_aviso() {
        let _t = trava();
        let (mut host, h) = cenario();
        host.xrecords.insert(
            crate::conjunto_janela::NOME_JANELA.to_owned(),
            vec![ocs_plugin_api::host::XRecordEntry::int16(70, 2)],
        );
        host.set_selection(&[h[1]]).unwrap();
        despachar(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(ler_registro(&host).unwrap().conjuntos.len(), 1);
        assert_eq!(
            host.infos,
            vec![
                "TRS_CONJUNTOAPAGAR: 1 conjunto(s) apagado(s) (N2), 2 barra(s) do desenho".to_owned(),
                "TRS_CONJUNTOAPAGAR: aviso: os dados da janela não foram atualizados (esquema dos dados da janela 2 desconhecido (esperado 1)); o apagar vale".to_owned(),
            ]
        );
    }

    #[test]
    fn recusa_parcial_diz_quantas_barras_sairam_e_nao_muda_o_registro() {
        // N01 e N18: uma das 2 barras do id 2 sai e a outra é recusada. A mensagem conta a recusa (1), não as barras
        // do alvo (2), e diz que 1 saiu; o registro fica como estava.
        let _t = trava();
        let (mut host, h) = cenario();
        host.recusa_remocao_a_partir_de = Some(1);
        host.set_selection(&[h[1], h[2]]).unwrap();
        despachar(&mut host);
        assert_eq!(
            host.erros,
            vec![
                "TRS_CONJUNTOAPAGAR: o desenho recusou apagar 1 barra(s) (camada travada?); nada mudou no registro; 1 barra(s) já saíram do desenho: desfaça (undo) para trazê-las de volta"
                    .to_owned()
            ]
        );
        assert!(host.infos.is_empty());
        assert_eq!(ler_registro(&host).unwrap().conjuntos.len(), 2);
        assert_eq!(barras_com_id(&host, 2), 1);
    }

    #[test]
    fn barras_saem_depois_de_abrir_o_grupo_de_desfazer() {
        // N05: a remoção das barras tem de estar dentro do grupo de desfazer.
        let _t = trava();
        let (mut host, h) = cenario();
        host.set_selection(&[h[1]]).unwrap();
        despachar(&mut host);
        let abre = host
            .sequencia
            .iter()
            .position(|s| s.starts_with("begin:"))
            .expect("grupo");
        let primeira_remocao = host
            .sequencia
            .iter()
            .position(|s| s == "remove")
            .expect("remoção");
        assert!(abre < primeira_remocao, "{:?}", host.sequencia);
    }

    #[test]
    fn limpeza_regrava_os_dados_da_janela_sem_o_conjunto_tirado() {
        let _t = trava();
        let (mut host, h) = cenario();
        crate::conjunto_janela::gravar(&mut host, &[janela_de(1), janela_de(2)]).unwrap();
        // O conjunto 2 fica sem barras (apagadas pela automação, como o ERASE).
        host.remove_entities(vec![h[1], h[2]]);
        limpar_sem_barras(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        let ids: Vec<u32> = crate::conjunto_janela::ler(&host)
            .unwrap()
            .iter()
            .map(|d| d.id)
            .collect();
        assert_eq!(ids, vec![1]);
    }

    #[test]
    fn limpeza_nao_tira_conjunto_com_barras_a_menos_que_n() {
        // N02: um conjunto de n = 3 com 1 barra no desenho tem barras: a limpeza não o tira.
        let _t = trava();
        let mut host = FakeHost::default();
        let mut registro = RegistroConjuntos::default();
        let trio = NovoConjunto {
            distribuicao: Distribuicao {
                inicio_cm: 0.0,
                passo_cm: 10.0,
                n: 3,
            },
            ..novo(100.0)
        };
        registro.inserir(&ListaDeFerros::default(), trio).unwrap();
        gravar_registro(&mut host, &registro).unwrap();
        host.add_entities(vec![barra_de(Some(1))]);
        limpar_sem_barras(&mut host);
        assert_eq!(
            host.erros,
            vec![
                "TRS_CONJUNTOAPAGAR: nenhuma barra de conjunto selecionada e nenhum conjunto sem barras no registro"
                    .to_owned()
            ]
        );
        assert_eq!(ler_registro(&host).unwrap().conjuntos.len(), 1);
    }

    #[test]
    fn limpeza_conta_conjuntos_e_nao_posicoes() {
        // N19: dois conjuntos vazios no mesmo N1 são duas linhas da mensagem, não uma.
        let _t = trava();
        let mut host = FakeHost::default();
        let mut registro = RegistroConjuntos::default();
        registro
            .inserir(&ListaDeFerros::default(), novo(100.0))
            .unwrap();
        registro
            .inserir(&ListaDeFerros::default(), novo(100.0))
            .unwrap();
        gravar_registro(&mut host, &registro).unwrap();
        limpar_sem_barras(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(
            host.infos,
            vec![
                "TRS_CONJUNTOAPAGAR: 2 conjunto(s) sem barras tirado(s) do registro (N1)"
                    .to_owned()
            ]
        );
        assert!(ler_registro(&host).unwrap().conjuntos.is_empty());
    }

    #[test]
    fn limpeza_com_linha_ilegivel_de_outro_id_nao_avisa_perda() {
        let _t = trava();
        let (mut host, h) = cenario();
        crate::conjunto_janela::gravar(&mut host, &[janela_de(1), janela_de(2)]).unwrap();
        // A linha do 9 não tem conjunto no registro: não é perda de nada.
        host.xrecords
            .get_mut(crate::conjunto_janela::NOME_JANELA)
            .expect("xrecord da janela")
            .push(ocs_plugin_api::host::XRecordEntry::string(
                1,
                "W|9|lixo".to_owned(),
            ));
        host.remove_entities(vec![h[1], h[2]]);
        limpar_sem_barras(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            !host.infos.iter().any(|i| i.contains("perderam")),
            "{:?}",
            host.infos
        );
    }

    #[test]
    fn limpeza_com_linha_ilegivel_de_conjunto_que_fica_avisa_a_perda() {
        let _t = trava();
        let (mut host, h) = cenario();
        crate::conjunto_janela::gravar(&mut host, &[janela_de(1), janela_de(2)]).unwrap();
        // A linha do 1 é ilegível e o conjunto 1 continua no registro: esse conjunto perde os dados da janela.
        host.xrecords
            .get_mut(crate::conjunto_janela::NOME_JANELA)
            .expect("xrecord da janela")
            .push(ocs_plugin_api::host::XRecordEntry::string(
                1,
                "W|1|lixo".to_owned(),
            ));
        host.remove_entities(vec![h[1], h[2]]);
        limpar_sem_barras(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(
            host.infos.iter().any(|i| i
                == "TRS_CONJUNTOAPAGAR: aviso: 1 conjunto(s) perderam os dados da janela (linha ilegível) e não poderão ser editados"),
            "{:?}",
            host.infos
        );
    }
}

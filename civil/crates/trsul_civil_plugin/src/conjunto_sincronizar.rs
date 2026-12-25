//! `TRS_CONJUNTOSINCRONIZAR` (Etapa 6B, Parte 3D1): redesenha as barras dos conjuntos a partir do registro. Serve para
//! consertar barras apagadas, copiadas ou movidas à mão: o desenho segue o registro. O registro não muda, e o contorno
//! que a edição usa não entra aqui (a mudança do contorno é da edição, Parte 3D2).
//!
//! Alvos: os ids de conjunto das barras selecionadas; sem nenhuma barra de conjunto na seleção (Enter sem nada, ou
//! seleção sem barra de conjunto), todos os conjuntos do registro. Para cada alvo que está no registro, apaga todas
//! as barras com o carimbo do id (cópias inclusive) e cria as `n` barras de novo. Se a base recusar apagar, o
//! conjunto não é redesenhado; se recusar criar, as criadas saem de novo. Ids que não estão no registro (órfãos)
//! não são tocados e são contados. Tudo num só grupo de desfazer.

use std::collections::BTreeSet;
use std::sync::Mutex;
use std::time::Instant;

use aco_lista::conjunto::ConjuntoModelado;
use ocs_plugin_api::host::{CommandStep, Handle, HostApi, InteractiveCommand};

use crate::armadura_3d::criar_em_lotes;
use crate::barra::entidades_do_conjunto;
use crate::conjunto_apagar::ids_da_selecao;
use crate::conjunto_dwg;
use crate::projeto::vencido;

/// Comando do usuário.
pub(crate) const COMANDO: &str = "TRS_CONJUNTOSINCRONIZAR";
/// Passo interno: redesenha com a seleção guardada.
pub(crate) const COMANDO_EXECUTAR: &str = "TRS_CONJUNTOSINCRONIZAR_EXECUTAR";
const ROTULO_DESFAZER: &str = "TRSul: sincronizar conjuntos";

/// Seleção guardada entre o comando de seleção e o passo de redesenhar, com o instante em que foi guardada.
static PENDENTE: Mutex<Option<(Instant, Vec<Handle>)>> = Mutex::new(None);

/// Comando de seleção: junta as barras escolhidas até o Enter (Enter sem nada = todos os conjuntos).
struct SelecionarBarras {
    handles: BTreeSet<Handle>,
}

impl InteractiveCommand for SelecionarBarras {
    fn prompt(&self) -> String {
        "TRS_CONJUNTOSINCRONIZAR: selecione barras dos conjuntos a redesenhar e tecle Enter (sem seleção: todos)"
            .into()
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

/// Abre `TRS_CONJUNTOSINCRONIZAR`: com seleção, redesenha direto; sem ela, pede a seleção.
pub(crate) fn despachar(host: &mut dyn HostApi) {
    let selecao = host.selection();
    if !selecao.is_empty() {
        sincronizar(host, &selecao);
        return;
    }
    host.start_interactive(Box::new(SelecionarBarras {
        handles: BTreeSet::new(),
    }));
}

/// Passo `TRS_CONJUNTOSINCRONIZAR_EXECUTAR`: redesenha com a seleção guardada pelo comando de seleção.
pub(crate) fn executar(host: &mut dyn HostApi) {
    let guardado = PENDENTE.lock().ok().and_then(|mut g| g.take());
    executar_com(host, guardado, Instant::now());
}

fn executar_com(host: &mut dyn HostApi, guardado: Option<(Instant, Vec<Handle>)>, agora: Instant) {
    let Some((instante, handles)) = guardado else {
        host.push_error(&format!("{COMANDO_EXECUTAR} é interno; use {COMANDO}"));
        return;
    };
    if vencido(instante, agora) {
        host.push_error(&format!(
            "o pedido de {COMANDO} venceu; rode {COMANDO} de novo"
        ));
        return;
    }
    sincronizar(host, &handles);
}

/// O que aconteceu com os conjuntos alvo.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Resumo {
    /// Conjuntos redesenhados por inteiro.
    redesenhados: usize,
    /// Barras criadas nesses conjuntos.
    barras: usize,
    /// Conjuntos que não foram redesenhados porque a base recusou apagar barras.
    recusou_apagar: usize,
    /// Conjuntos que não foram redesenhados porque a base recusou criar barras.
    recusou_criar: usize,
    /// Barras que saíram de conjuntos que ficaram sem redesenho (o undo as traz de volta).
    saiu_sem_redesenho: usize,
    /// Alguma barra saiu ou entrou no desenho (para marcar o desenho como sujo).
    mudou: bool,
}

/// Redesenha os conjuntos alvo: os da seleção (os que estão no registro), ou todos se a seleção não tem barra de
/// conjunto. Um só grupo de desfazer. O registro não muda.
fn sincronizar(host: &mut dyn HostApi, selecao: &[Handle]) {
    let registro = match conjunto_dwg::ler_registro(host) {
        Ok(registro) => registro,
        Err(motivo) => {
            host.push_error(&format!("{COMANDO}: {motivo}; nada mudou"));
            return;
        }
    };
    if registro.conjuntos.is_empty() {
        host.push_error(&format!("{COMANDO}: o desenho não tem conjuntos modelados"));
        return;
    }
    let no_registro: BTreeSet<u32> = registro.conjuntos.iter().map(|c| c.id).collect();
    let ids_selecionados = ids_da_selecao(host, selecao);
    let contagem = conjunto_dwg::barras_por_conjunto(host);
    // Órfãos: barras com carimbo de id que não está no registro (só os selecionados, ou todos no modo TODOS).
    let orfas: usize = contagem
        .iter()
        .filter(|(id, _)| !no_registro.contains(id))
        .filter(|(id, _)| ids_selecionados.is_empty() || ids_selecionados.contains(id))
        .map(|(_, barras)| *barras as usize)
        .sum();
    let alvos: Vec<&ConjuntoModelado> = registro
        .conjuntos
        .iter()
        .filter(|c| ids_selecionados.is_empty() || ids_selecionados.contains(&c.id))
        .collect();

    let mut resumo = Resumo::default();
    if !alvos.is_empty() {
        host.begin_undo_group(ROTULO_DESFAZER);
        for conjunto in alvos {
            redesenhar(host, conjunto, &mut resumo);
        }
        host.end_undo_group();
    }
    if resumo.mudou {
        host.set_dirty();
    }
    host.push_info(&mensagem(&resumo, orfas));
}

/// Apaga as barras do conjunto (todas, cópias inclusive) e cria as `n` de novo. Se a base recusar apagar, não cria;
/// se recusar criar, tira o que criou. Em qualquer recusa, o conjunto conta como não redesenhado.
fn redesenhar(host: &mut dyn HostApi, conjunto: &ConjuntoModelado, resumo: &mut Resumo) {
    let entidades = match entidades_do_conjunto(conjunto) {
        Ok(entidades) => entidades,
        Err(motivo) => {
            // Não acontece com registro lido (a validação já passou); sai como erro e o conjunto fica como está.
            host.push_error(&motivo);
            return;
        }
    };
    let total = entidades.len();
    let handles = conjunto_dwg::handles_dos_conjuntos(host, &[conjunto.id]);
    let remocao = conjunto_dwg::apagar_entidades(host, &handles);
    if remocao.saiu > 0 {
        resumo.mudou = true;
    }
    if remocao.recusou > 0 {
        resumo.recusou_apagar += 1;
        resumo.saiu_sem_redesenho += remocao.saiu;
        return;
    }
    let criadas = criar_em_lotes(host, entidades);
    if criadas > 0 {
        resumo.mudou = true;
    }
    if criadas != total {
        // A base recusou algumas barras: tira as que entraram, e o conjunto fica sem redesenho.
        let entraram = conjunto_dwg::handles_dos_conjuntos(host, &[conjunto.id]);
        conjunto_dwg::apagar_entidades(host, &entraram);
        resumo.recusou_criar += 1;
        resumo.saiu_sem_redesenho += remocao.saiu;
        return;
    }
    resumo.redesenhados += 1;
    resumo.barras += total;
}

/// Mensagem: `TRS_CONJUNTOSINCRONIZAR: q conjunto(s) redesenhado(s), b barra(s)`, com os trechos de recusa, de barras
/// que saíram sem voltar e de órfãos quando há.
fn mensagem(resumo: &Resumo, orfas: usize) -> String {
    let mut texto = format!(
        "{COMANDO}: {} conjunto(s) redesenhado(s), {} barra(s)",
        resumo.redesenhados, resumo.barras
    );
    if resumo.recusou_apagar > 0 {
        texto.push_str(&format!(
            "; {} conjunto(s) não redesenhado(s): o desenho recusou apagar barras (camada travada?)",
            resumo.recusou_apagar
        ));
    }
    if resumo.recusou_criar > 0 {
        texto.push_str(&format!(
            "; {} conjunto(s) não redesenhado(s): o desenho recusou criar barras",
            resumo.recusou_criar
        ));
    }
    if resumo.saiu_sem_redesenho > 0 {
        texto.push_str(&format!(
            "; {} barra(s) já saíram do desenho: desfaça (undo) para trazê-las de volta",
            resumo.saiu_sem_redesenho
        ));
    }
    if orfas > 0 {
        texto.push_str(&format!(
            "; {orfas} barra(s) de conjunto fora do registro (use TRS_CONJUNTOAPAGAR)"
        ));
    }
    texto
}

#[cfg(test)]
mod testes {
    use std::f64::consts::FRAC_PI_2;

    use aco_lista::conjunto::{NovoConjunto, RegistroConjuntos};
    use aco_lista::encosto::Distribuicao;
    use aco_lista::formato::{Receita, UsoDobra};
    use aco_lista::{Aco, Bitola, ListaDeFerros};
    use ocs_plugin_api::host::document::entities::Polyline3D;
    use ocs_plugin_api::host::document::types::Vector3;
    use ocs_plugin_api::host::{EntityType, XRecordEntry};

    use super::*;
    use crate::conjunto_dwg::{self, gravar_registro, id_do_carimbo, ler_registro};
    use crate::teste_host::FakeHost;

    #[test]
    fn mensagem_sem_recusa_nem_orfa_e_so_o_resultado() {
        let resumo = Resumo {
            redesenhados: 1,
            barras: 21,
            ..Resumo::default()
        };
        assert_eq!(
            mensagem(&resumo, 0),
            "TRS_CONJUNTOSINCRONIZAR: 1 conjunto(s) redesenhado(s), 21 barra(s)"
        );
    }

    #[test]
    fn mensagem_com_recusa_saidas_e_orfas_na_ordem_do_briefing() {
        let resumo = Resumo {
            redesenhados: 0,
            barras: 0,
            recusou_apagar: 1,
            saiu_sem_redesenho: 3,
            ..Resumo::default()
        };
        assert_eq!(
            mensagem(&resumo, 2),
            "TRS_CONJUNTOSINCRONIZAR: 0 conjunto(s) redesenhado(s), 0 barra(s); 1 conjunto(s) não redesenhado(s): o desenho recusou apagar barras (camada travada?); 3 barra(s) já saíram do desenho: desfaça (undo) para trazê-las de volta; 2 barra(s) de conjunto fora do registro (use TRS_CONJUNTOAPAGAR)"
        );
    }

    #[test]
    fn mensagem_de_recusa_de_criar_tem_o_seu_trecho() {
        let resumo = Resumo {
            recusou_criar: 2,
            ..Resumo::default()
        };
        assert_eq!(
            mensagem(&resumo, 0),
            "TRS_CONJUNTOSINCRONIZAR: 0 conjunto(s) redesenhado(s), 0 barra(s); 2 conjunto(s) não redesenhado(s): o desenho recusou criar barras"
        );
    }

    #[test]
    fn executar_sem_pedido_da_mensagem_de_uso() {
        let mut host = crate::teste_host::FakeHost::default();
        executar_com(&mut host, None, Instant::now());
        assert_eq!(
            host.erros,
            vec![
                "TRS_CONJUNTOSINCRONIZAR_EXECUTAR é interno; use TRS_CONJUNTOSINCRONIZAR"
                    .to_owned()
            ]
        );
    }

    #[test]
    fn pedido_vencido_da_erro_e_nao_redesenha() {
        let mut host = crate::teste_host::FakeHost::default();
        let guardado = Instant::now();
        let agora = guardado + std::time::Duration::from_secs(11);
        executar_com(&mut host, Some((guardado, Vec::new())), agora);
        assert_eq!(
            host.erros,
            vec![
                "o pedido de TRS_CONJUNTOSINCRONIZAR venceu; rode TRS_CONJUNTOSINCRONIZAR de novo"
                    .to_owned()
            ]
        );
        assert!(!host.sujo);
    }

    /// U de 56 × 20 × 56, Ø12,5 CA-50, com `n` barras (como o A10 do roteiro, com 21).
    fn novo_u(n: u32) -> NovoConjunto {
        NovoConjunto {
            aco: Aco::CA50,
            bitola: Bitola::D12_5,
            uso: UsoDobra::Barra,
            receita: Receita {
                desvios_rad: vec![FRAC_PI_2, FRAC_PI_2],
                ..Receita::u(56.0, 20.0, 56.0)
            },
            origem_m: [650003.39, 7000000.05625, 102.5],
            eixo_x: [1.0, 0.0, 0.0],
            eixo_y: [0.0, 1.0, 0.0],
            distribuicao: Distribuicao {
                inicio_cm: 5.625,
                passo_cm: 14.4375,
                n,
            },
            cobrimento_cm: 5.0,
        }
    }

    /// Reta de 250 cm, Ø12,5, uma barra.
    fn novo_reta() -> NovoConjunto {
        NovoConjunto {
            receita: Receita::reta(250.0),
            distribuicao: Distribuicao::unica(),
            ..novo_u(1)
        }
    }

    /// Grava no FakeHost um registro com os conjuntos dados (ids 1, 2, ...); devolve o registro.
    fn registro_com(host: &mut FakeHost, novos: Vec<NovoConjunto>) -> RegistroConjuntos {
        let mut reg = RegistroConjuntos::default();
        for novo in novos {
            reg.inserir(&ListaDeFerros::default(), novo)
                .expect("inserir");
        }
        gravar_registro(host, &reg).expect("gravar");
        reg
    }

    /// Uma barra de conjunto (carimbo do id dado) no desenho; devolve o handle.
    fn barra(host: &mut FakeHost, id: u32) -> Handle {
        barra_z(host, id, 0.0)
    }

    /// Como `barra`, com os vértices `z` acima: a base dá handle novo a cada entidade criada (inclusive as cópias).
    fn barra_z(host: &mut FakeHost, id: u32, z: f64) -> Handle {
        let mut e = EntityType::Polyline3D(Polyline3D::from_points(vec![
            Vector3::new(0.0, 0.0, z),
            Vector3::new(1.0, 0.0, z),
        ]));
        e.common_mut()
            .extended_data
            .add_record(crate::conjunto_dwg::carimbo_conjunto(id));
        host.add_entities(vec![e])[0]
    }

    fn barras_do(host: &FakeHost, id: u32) -> usize {
        host.doc
            .entities()
            .filter(|e| id_do_carimbo(e) == Some(id))
            .count()
    }

    fn ultima_info(host: &FakeHost) -> String {
        host.infos.last().cloned().unwrap_or_default()
    }

    fn grupos_de_desfazer(host: &FakeHost) -> usize {
        host.sequencia
            .iter()
            .filter(|s| s.starts_with("begin:"))
            .count()
    }

    #[test]
    fn caso_a13_apagadas_copiadas_e_movidas_voltam_as_21_barras() {
        let mut host = FakeHost::default();
        registro_com(&mut host, vec![novo_u(21)]);
        sincronizar(&mut host, &[]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(
            ultima_info(&host),
            "TRS_CONJUNTOSINCRONIZAR: 1 conjunto(s) redesenhado(s), 21 barra(s)"
        );
        assert_eq!(barras_do(&host, 1), 21);
        // Desarruma o desenho: apaga 5 barras, copia 2 e move 1 (sai e volta com o mesmo carimbo, em outro lugar).
        let todas = conjunto_dwg::handles_dos_conjuntos(&host, &[1]);
        let apagadas: Vec<Handle> = todas.iter().take(5).copied().collect();
        host.remove_entities(apagadas);
        let restantes = conjunto_dwg::handles_dos_conjuntos(&host, &[1]);
        // Duas cópias (barras novas com o mesmo carimbo) e uma movida: sai e volta 3 m acima.
        barra(&mut host, 1);
        barra(&mut host, 1);
        let movida = restantes[2];
        host.remove_entities(vec![movida]);
        barra_z(&mut host, 1, 3.0);
        assert_eq!(barras_do(&host, 1), 18, "16 + 2 cópias");

        let antes = ler_registro(&host).expect("registro").para_linhas();
        host.sequencia.clear();
        sincronizar(&mut host, &[]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(
            ultima_info(&host),
            "TRS_CONJUNTOSINCRONIZAR: 1 conjunto(s) redesenhado(s), 21 barra(s)"
        );
        assert_eq!(barras_do(&host, 1), 21);
        assert_eq!(
            ler_registro(&host).expect("registro").para_linhas(),
            antes,
            "o registro não muda"
        );
        assert_eq!(grupos_de_desfazer(&host), 1, "um só grupo de desfazer");

        // Com a camada travada (a base recusa apagar), o conjunto não é redesenhado e as 21 barras ficam.
        host.falha_remocao = true;
        sincronizar(&mut host, &[]);
        assert_eq!(
            ultima_info(&host),
            "TRS_CONJUNTOSINCRONIZAR: 0 conjunto(s) redesenhado(s), 0 barra(s); 1 conjunto(s) não redesenhado(s): o desenho recusou apagar barras (camada travada?)"
        );
        assert_eq!(barras_do(&host, 1), 21);
    }

    #[test]
    fn livre_de_cinco_lados_volta_do_registro_com_a_mesma_forma() {
        let linha = [
            (0.0, 0.0),
            (0.0, -32.0),
            (177.0, -32.0),
            (177.0, 36.0),
            (103.0, 36.0),
            (103.0, -228.0),
        ]
        .map(|(x, y)| civil_base::Ponto2::novo(x, y));
        let encosto = aco_lista::encosto::pela_linha(&linha, 4.375, 1.25).expect("linha");
        let livre = NovoConjunto {
            receita: encosto.receita.clone(),
            ..novo_u(3)
        };
        let mut host = FakeHost::default();
        registro_com(&mut host, vec![livre]);
        sincronizar(&mut host, &[]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(barras_do(&host, 1), 3);
        // Fim da barra no referencial do 1º lado: (228; 103) cm a partir da origem (650003,39; 7000000,05625).
        let fim = host
            .doc
            .entities()
            .find_map(|e| match e {
                EntityType::Polyline3D(p) if id_do_carimbo(e) == Some(1) => {
                    p.vertices.last().map(|v| v.position)
                }
                _ => None,
            })
            .expect("barra");
        assert!((fim.x - 650_005.67).abs() <= 1e-6, "{}", fim.x);
        assert!((fim.y - 7_000_001.086_25).abs() <= 1e-6, "{}", fim.y);
    }

    #[test]
    fn selecao_de_um_conjunto_entre_dois_redesenha_so_ele() {
        let mut host = FakeHost::default();
        registro_com(&mut host, vec![novo_u(2), novo_reta()]);
        let h2 = barra(&mut host, 2);
        sincronizar(&mut host, &[h2]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(
            ultima_info(&host),
            "TRS_CONJUNTOSINCRONIZAR: 1 conjunto(s) redesenhado(s), 1 barra(s)"
        );
        assert_eq!(barras_do(&host, 1), 0, "o conjunto 1 não foi selecionado");
        assert_eq!(barras_do(&host, 2), 1);
        assert!(
            host.doc.get_entity(h2).is_none(),
            "a barra selecionada saiu"
        );
    }

    #[test]
    fn orfao_na_selecao_nao_e_tocado_e_e_contado() {
        let mut host = FakeHost::default();
        registro_com(&mut host, vec![novo_u(21)]);
        let orfao = barra(&mut host, 99);
        sincronizar(&mut host, &[orfao]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(
            ultima_info(&host),
            "TRS_CONJUNTOSINCRONIZAR: 0 conjunto(s) redesenhado(s), 0 barra(s); 1 barra(s) de conjunto fora do registro (use TRS_CONJUNTOAPAGAR)"
        );
        assert!(host.doc.get_entity(orfao).is_some());
        assert_eq!(barras_do(&host, 1), 0);
    }

    #[test]
    fn todos_contam_as_barras_orfas_do_desenho() {
        let mut host = FakeHost::default();
        registro_com(&mut host, vec![novo_u(21)]);
        barra(&mut host, 99);
        sincronizar(&mut host, &[]);
        assert_eq!(
            ultima_info(&host),
            "TRS_CONJUNTOSINCRONIZAR: 1 conjunto(s) redesenhado(s), 21 barra(s); 1 barra(s) de conjunto fora do registro (use TRS_CONJUNTOAPAGAR)"
        );
        assert_eq!(barras_do(&host, 99), 1, "a órfã fica");
    }

    #[test]
    fn criar_recusado_no_meio_tira_o_que_entrou_e_diz_o_que_saiu() {
        let mut host = FakeHost::default();
        registro_com(&mut host, vec![novo_u(21)]);
        sincronizar(&mut host, &[]);
        assert_eq!(barras_do(&host, 1), 21);
        // Na próxima sincronização, a base aceita 3 barras novas e recusa o resto.
        host.recusa_a_partir_de = Some(host.pedidas + 4);
        sincronizar(&mut host, &[]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(
            ultima_info(&host),
            "TRS_CONJUNTOSINCRONIZAR: 0 conjunto(s) redesenhado(s), 0 barra(s); 1 conjunto(s) não redesenhado(s): o desenho recusou criar barras; 21 barra(s) já saíram do desenho: desfaça (undo) para trazê-las de volta"
        );
        assert_eq!(barras_do(&host, 1), 0, "as que entraram saíram de novo");
    }

    #[test]
    fn registro_vazio_da_erro_e_nada_muda() {
        let mut host = FakeHost::default();
        sincronizar(&mut host, &[]);
        assert_eq!(
            host.erros,
            vec!["TRS_CONJUNTOSINCRONIZAR: o desenho não tem conjuntos modelados".to_owned()]
        );
        assert!(!host.sujo);
        assert!(host.doc.entities().next().is_none());
    }

    #[test]
    fn registro_ilegivel_da_erro_com_o_motivo_e_nada_muda() {
        let mut host = FakeHost::default();
        host.xrecords.insert(
            crate::conjunto_dwg::NOME_CONJUNTOS.to_owned(),
            vec![XRecordEntry::int16(70, 2)],
        );
        let h = barra(&mut host, 1);
        sincronizar(&mut host, &[]);
        assert_eq!(
            host.erros,
            vec![
                "TRS_CONJUNTOSINCRONIZAR: esquema de conjuntos 2 desconhecido (esperado 1); nada mudou"
                    .to_owned()
            ]
        );
        assert!(host.doc.get_entity(h).is_some());
        assert!(!host.sujo);
    }

    #[test]
    fn executar_com_selecao_vazia_redesenha_todos() {
        // Enter sem nada: o passo interno recebe a seleção vazia e redesenha todos os conjuntos.
        let mut host = FakeHost::default();
        registro_com(&mut host, vec![novo_u(2)]);
        executar_com(
            &mut host,
            Some((Instant::now(), Vec::new())),
            Instant::now(),
        );
        assert_eq!(
            ultima_info(&host),
            "TRS_CONJUNTOSINCRONIZAR: 1 conjunto(s) redesenhado(s), 2 barra(s)"
        );
    }

    #[test]
    fn uma_barra_recusada_deixa_o_conjunto_sem_redesenho() {
        let mut host = FakeHost::default();
        registro_com(&mut host, vec![novo_reta()]);
        barra(&mut host, 1);
        host.recusa_remocao_a_partir_de = Some(0);
        sincronizar(&mut host, &[]);
        assert_eq!(
            barras_do(&host, 1),
            1,
            "a barra recusada fica e nada é criado"
        );
        assert!(
            ultima_info(&host).contains("recusou"),
            "{}",
            ultima_info(&host)
        );
    }

    #[test]
    fn redesenho_de_varios_conjuntos_e_um_so_grupo_de_desfazer() {
        let mut host = FakeHost::default();
        registro_com(&mut host, vec![novo_u(3), novo_u(4)]);
        sincronizar(&mut host, &[]);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(grupos_de_desfazer(&host), 1);
        assert_eq!((barras_do(&host, 1), barras_do(&host, 2)), (3, 4));
    }

    #[test]
    fn selecao_previa_redesenha_so_o_conjunto_dela() {
        let mut host = FakeHost::default();
        registro_com(&mut host, vec![novo_u(3), novo_u(4)]);
        let h1 = barra(&mut host, 1);
        host.set_selection(&[h1]).expect("seleção");
        despachar(&mut host);
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert_eq!(
            barras_do(&host, 1),
            3,
            "o conjunto da seleção foi redesenhado"
        );
        assert_eq!(barras_do(&host, 2), 0, "o outro não foi tocado");
    }

    #[test]
    fn redesenho_marca_o_desenho_como_sujo() {
        let mut host = FakeHost::default();
        registro_com(&mut host, vec![novo_u(1)]);
        let h = barra(&mut host, 1);
        executar_com(&mut host, Some((Instant::now(), vec![h])), Instant::now());
        assert!(host.erros.is_empty(), "{:?}", host.erros);
        assert!(host.sujo, "barras saíram e entraram: o desenho fica sujo");
    }
}

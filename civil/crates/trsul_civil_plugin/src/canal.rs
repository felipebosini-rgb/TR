//! Comando `TRS_CANALDESVIO` (passo 4C, C5): desenha a planta do canal de desvio (pé, crista,
//! bermas, linha e texto de estaca), a malha de escavação e o terreno final (a escavação colada no
//! terreno, na camada `TRS-DESVIO-TERRENO-FINAL`, desligada), a partir do projeto do desenho. Sem
//! janela: lê o projeto, calcula num fio com pulso, apaga o que é deste comando e desenha.
//!
//! As partes que o `TRS_CANALCOMPLETO` também usa (o cálculo, as camadas e a linha de resumo) são
//! `pub(crate)`; o desenho em si é de quem chama (aqui, `desenhar_em`).

use civil_cli::projeto::Projeto;
use civil_cli::{
    CorredorDoProjeto, ErroCli, corredor_do_projeto_com, estaca_texto, terreno_final_do_projeto_com,
};
use ocs_plugin_api::host::HostApi;

use crate::canal_escrita::{Camada, Desenhado, desenhar_em};
use crate::desenho_canal::{
    CONTEXTO_CANAL, ContextoDesenho, Peca, pecas_da_planta_em, pecas_do_terreno_final,
};
use crate::projeto::gravar_registro;
use crate::projeto_calculo::{
    FonteCalculo, entrada_da_fonte, projeto_de_texto, projeto_do_registro,
};
use crate::pulso::com_pulso;

/// Nome do comando.
pub(crate) const COMANDO: &str = "TRS_CANALDESVIO";
/// Rótulo do grupo de desfazer.
const ROTULO: &str = "TRSul: canal de desvio";

/// Corredor e peças do canal, com os avisos do cálculo (o do projeto sai à parte).
pub(crate) struct Calculado {
    /// Corredor calculado (seções, estacas e malha).
    pub corredor: CorredorDoProjeto,
    /// Peças a desenhar (pé, crista, bermas, estacas, malha e, se houver, terreno final).
    pub pecas: Vec<Peca>,
    /// Avisos do corredor e das peças, sem o prefixo `aviso:`.
    pub avisos: Vec<String>,
}

/// Calcula o corredor e as peças do canal a partir do projeto e da fonte, num fio com pulso. Não
/// desenha nem grava. Erro: a mensagem (sem o prefixo do comando) e os avisos do cálculo.
pub(crate) fn calcular(
    host: &mut dyn HostApi,
    projeto: &Projeto,
    fonte: &FonteCalculo,
    ctx: &ContextoDesenho,
) -> Result<Calculado, (String, Vec<String>)> {
    let para_o_fio = projeto.clone();
    let fonte_do_fio = fonte.clone();
    let ctx_copia = *ctx;
    let com_terreno_final = ctx.camada_terreno_final.is_some();
    let calculado = com_pulso(host, "calculando o corredor", move || {
        let entrada = entrada_da_fonte(&para_o_fio, &fonte_do_fio)?;
        if com_terreno_final {
            let terreno = terreno_final_do_projeto_com(&para_o_fio, &entrada)?;
            let (mut pecas, mut avisos) =
                pecas_da_planta_em(&terreno.corredor, &para_o_fio, &ctx_copia);
            if let Some(tin) = &terreno.terreno_final {
                let (do_terreno, avisos_do_terreno) = pecas_do_terreno_final(tin);
                pecas.extend(do_terreno);
                avisos.extend(avisos_do_terreno);
            }
            Ok::<(CorredorDoProjeto, Vec<Peca>, Vec<String>), ErroCli>((
                terreno.corredor,
                pecas,
                avisos,
            ))
        } else {
            let corredor = corredor_do_projeto_com(&para_o_fio, &entrada)?;
            let (pecas, avisos) = pecas_da_planta_em(&corredor, &para_o_fio, &ctx_copia);
            Ok::<(CorredorDoProjeto, Vec<Peca>, Vec<String>), ErroCli>((corredor, pecas, avisos))
        }
    });
    match calculado {
        None => Err(("o cálculo falhou sem resposta".to_owned(), Vec::new())),
        Some(Err(erro)) => Err((erro.mensagem, erro.avisos)),
        Some(Ok((corredor, pecas, avisos_das_pecas))) => {
            let avisos = juntar_avisos(&corredor.avisos, avisos_das_pecas);
            Ok(Calculado {
                corredor,
                pecas,
                avisos,
            })
        }
    }
}

/// Avisos do corredor e os das peças, nessa ordem (função pura: `calcular` a usa, e o teste a confere).
pub(crate) fn juntar_avisos(do_corredor: &[String], das_pecas: Vec<String>) -> Vec<String> {
    let mut avisos = do_corredor.to_vec();
    avisos.extend(das_pecas);
    avisos
}

/// Camadas do canal: a planta (ligada), a malha de escavação e, se o contexto tem, o terreno final
/// (as duas desligadas).
pub(crate) fn camadas_do_canal(ctx: &ContextoDesenho) -> Vec<Camada> {
    let mut camadas: Vec<Camada> = vec![(ctx.camada_planta, false), (ctx.camada_escavacao, true)];
    if let Some(tf) = ctx.camada_terreno_final {
        camadas.push((tf, true));
    }
    camadas
}

/// Linha de resumo do canal desenhado: seções, estaca inicial e final, faces da malha e, com
/// terreno final, as faces dele. Camada criada desligada vem com «(desligada)».
pub(crate) fn resumo_do_canal(
    comando: &str,
    ctx: &ContextoDesenho,
    comprimento_estaca: f64,
    corredor: &CorredorDoProjeto,
    desenhado: &Desenhado,
) -> String {
    let secoes = corredor.corredor.secoes();
    let (ini, fim) = match (secoes.first(), secoes.last()) {
        (Some(a), Some(b)) => (
            estaca_texto(a.estaca, comprimento_estaca),
            estaca_texto(b.estaca, comprimento_estaca),
        ),
        _ => (String::new(), String::new()),
    };
    let desligada = if desenhado.camadas_criadas.contains(&ctx.camada_escavacao) {
        " (desligada)"
    } else {
        ""
    };
    if let Some(tf) = ctx.camada_terreno_final {
        let desligada_terreno = if desenhado.camadas_criadas.contains(&tf) {
            " (desligada)"
        } else {
            ""
        };
        format!(
            "{comando}: {} seções de {ini} a {fim}; malha de escavação com {} faces na camada {}{desligada}; terreno final com {} faces na camada {tf}{desligada_terreno}",
            secoes.len(),
            desenhado.faces,
            ctx.camada_escavacao,
            desenhado.faces_terreno_final
        )
    } else {
        format!(
            "{comando}: {} seções de {ini} a {fim}; malha de escavação com {} faces na camada {}{desligada}",
            secoes.len(),
            desenhado.faces,
            ctx.camada_escavacao,
        )
    }
}

/// Executa `TRS_CANALDESVIO`. Os erros saem por `push_error`, com o prefixo do comando.
pub(crate) fn executar(host: &mut dyn HostApi) {
    executar_em(
        host,
        COMANDO,
        ROTULO,
        crate::projeto_dwg::NOME,
        None,
        &CONTEXTO_CANAL,
        None,
    );
}

/// Versão parametrizada para canal ou acesso. Com `texto_novo`, lê o projeto desse texto (o que o
/// usuário acabou de digitar) em vez do XRecord, e grava o registro dentro do grupo de desfazer do
/// desenho: uma rodada, um grupo. Se o cálculo não sair, o texto é gravado sozinho num grupo
/// próprio, para o usuário não perder o que digitou.
pub(crate) fn executar_em(
    host: &mut dyn HostApi,
    comando: &str,
    rotulo: &str,
    registro: &str,
    marca_registro: Option<&str>,
    ctx: &ContextoDesenho,
    texto_novo: Option<&str>,
) {
    let lido = match texto_novo {
        Some(texto) => projeto_de_texto(host, texto),
        None => projeto_do_registro(host, registro),
    };
    let (projeto, fonte, avisos_do_projeto) = match lido {
        Ok(lido) => lido,
        Err(motivo) => {
            guardar_sem_calculo(host, comando, rotulo, registro, texto_novo);
            host.push_error(&format!("{comando}: {motivo}"));
            return;
        }
    };
    let calculo = match calcular(host, &projeto, &fonte, ctx) {
        Ok(calculo) => calculo,
        Err((mensagem, avisos_do_calculo)) => {
            guardar_sem_calculo(host, comando, rotulo, registro, texto_novo);
            avisos(host, &avisos_do_projeto);
            avisos(host, &avisos_do_calculo);
            host.push_error(&format!("{comando}: {mensagem}"));
            return;
        }
    };

    let mut todos: Vec<String> = avisos_do_projeto;
    todos.extend(calculo.avisos.iter().cloned());
    let classes = ctx.classes_planta();
    let desenhado = match desenhar_em(
        host,
        rotulo,
        &classes,
        marca_registro,
        texto_novo.map(|texto| (registro, texto)),
        &calculo.pecas,
        &camadas_do_canal(ctx),
        projeto.comprimento_estaca,
        ctx.classe_escavacao,
        ctx.classe_terreno_final,
    ) {
        Ok(d) => d,
        Err(motivo) => {
            avisos(host, &todos);
            host.push_error(&format!("{comando}: {motivo}"));
            return;
        }
    };

    avisos(host, &todos);
    avisos(host, &desenhado.avisos);
    host.push_info(&resumo_do_canal(
        comando,
        ctx,
        projeto.comprimento_estaca,
        &calculo.corredor,
        &desenhado,
    ));
}

/// Põe cada aviso na saída como `aviso: …`.
pub(crate) fn avisos(host: &mut dyn HostApi, lista: &[String]) {
    for aviso in lista {
        host.push_info(&format!("aviso: {aviso}"));
    }
}

/// Grava `texto_novo` sozinho, num grupo de desfazer próprio, quando o cálculo não sai. Sem
/// `texto_novo` (canal), não faz nada. Falha de gravação vai para `push_error`.
fn guardar_sem_calculo(
    host: &mut dyn HostApi,
    comando: &str,
    rotulo: &str,
    registro: &str,
    texto_novo: Option<&str>,
) {
    let Some(texto) = texto_novo else {
        return;
    };
    host.begin_undo_group(rotulo);
    let gravado = gravar_registro(host, registro, texto);
    host.end_undo_group();
    match gravado {
        Ok(_) => host.set_dirty(),
        Err(motivo) => host.push_error(&format!(
            "{comando}: não foi possível gravar o registro {registro}: {motivo}"
        )),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use crate::desenho_canal::CAMADA_TERRENO_FINAL;
    use crate::teste_host::{FakeHost, PLANO_XML, host_com_projeto, host_com_texto, marcar};
    use ocs_plugin_api::host::{EntityType, Handle, XDataValue};

    fn classes_de(host: &FakeHost, classe: &str) -> usize {
        host.doc
            .entities()
            .filter(|e| {
                host.read_record(e.common().handle, "TRSUL_CIVIL")
                    .and_then(|r| r.values.first())
                    .is_some_and(|v| matches!(v, XDataValue::String(s) if s == classe))
            })
            .count()
    }

    fn existe(host: &FakeHost, handle: Handle) -> bool {
        host.doc.entities().any(|e| e.common().handle == handle)
    }

    #[test]
    fn sem_projeto_erro_e_nada_criado() {
        let mut h = FakeHost::default();
        executar(&mut h);
        assert!(
            h.erros
                .first()
                .is_some_and(|e| e.starts_with("TRS_CANALDESVIO: o desenho não tem projeto TRSul")),
            "{:?}",
            h.erros
        );
        assert_eq!(h.doc.entities().count(), 0);
        assert!(h.eventos.is_empty(), "{:?}", h.eventos);
        assert!(h.comandos.is_empty());
    }

    #[test]
    fn desenha_e_apaga_so_as_suas_entidades() {
        let mut h = host_com_projeto("50", "");
        let eixo = marcar(&mut h, "EIXO");
        let face = marcar(&mut h, "SECAO_FACE");
        let velha = marcar(&mut h, "CANAL_PE");
        h.eventos.clear();
        executar(&mut h);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert!(existe(&h, eixo), "o EIXO foi apagado");
        assert!(existe(&h, face), "a SECAO_FACE foi apagada");
        assert!(!existe(&h, velha), "o CANAL_PE anterior ficou");
        assert_eq!(classes_de(&h, "CANAL_PE"), 2, "um pé por lado");
        assert_eq!(
            classes_de(&h, "CANAL_ESTACA"),
            6,
            "linha e texto em 3 estacas"
        );
        assert_eq!(classes_de(&h, "CANAL_ESCAVACAO"), faces_da_malha(&h));
        assert!(
            h.infos.iter().any(|i| i.starts_with(
                "TRS_CANALDESVIO: 3 seções de E 0+0,000 a E 5+0,000; malha de escavação com "
            ) && i
                .contains("faces na camada TRS-DESVIO-ESCAVACAO; terreno final com ")),
            "{:?}",
            h.infos
        );
        assert_eq!(
            h.eventos.first().map(String::as_str),
            Some("begin:TRSul: canal de desvio")
        );
        assert_eq!(h.eventos.last().map(String::as_str), Some("end"));
        assert!(h.comandos.is_empty(), "{:?}", h.comandos);
        assert!(h.sujo);
    }

    /// Faces da malha de escavação do plano, pelo próprio cálculo (não repete o número da TIN).
    fn faces_da_malha(h: &FakeHost) -> usize {
        let (projeto, _, _) = crate::projeto_calculo::projeto_para_calcular(h).unwrap();
        let c = civil_cli::corredor_do_projeto(&projeto).unwrap();
        c.corredor.escavacao().numero_de_triangulos()
    }

    /// Faces do terreno final do plano, pelo próprio cálculo do `civil_cli`.
    fn faces_do_terreno_final(h: &FakeHost) -> usize {
        let (projeto, _, _) = crate::projeto_calculo::projeto_para_calcular(h).unwrap();
        let t = civil_cli::terreno_final_do_projeto(&projeto).unwrap();
        t.terreno_final.unwrap().numero_de_triangulos()
    }

    #[test]
    fn terreno_final_sai_em_faces_na_camada_nova_e_nao_duplica() {
        let mut h = host_com_projeto("50", "");
        h.cria_camadas = true;
        executar(&mut h);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        let esperado = faces_do_terreno_final(&h);
        assert_eq!(classes_de(&h, "CANAL_TERRENO_FINAL"), esperado);
        let na_camada = h
            .doc
            .entities()
            .filter(|e| {
                matches!(e, EntityType::Face3D(_)) && e.common().layer == CAMADA_TERRENO_FINAL
            })
            .count();
        assert_eq!(na_camada, esperado);
        assert!(
            h.camadas.contains(&(CAMADA_TERRENO_FINAL.to_owned(), true)),
            "{:?}",
            h.camadas
        );
        let antes = h.doc.entities().count();
        executar(&mut h);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert_eq!(h.doc.entities().count(), antes, "rodar de novo duplicou");
        assert_eq!(classes_de(&h, "CANAL_TERRENO_FINAL"), esperado);
    }

    #[test]
    fn rodar_de_novo_nao_duplica() {
        let mut h = host_com_projeto("50", "");
        executar(&mut h);
        let antes = h.doc.entities().count();
        let estacas_antes = classes_de(&h, "CANAL_ESTACA");
        executar(&mut h);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert_eq!(h.doc.entities().count(), antes);
        assert_eq!(classes_de(&h, "CANAL_ESTACA"), estacas_antes);
    }

    #[test]
    fn falha_ao_apagar_da_erro_e_nao_desenha() {
        let mut h = host_com_projeto("50", "");
        let velha = marcar(&mut h, "CANAL_PE");
        h.falha_remocao = true;
        executar(&mut h);
        assert!(
            h.erros.iter().any(|e| e.contains("camada travada")),
            "{:?}",
            h.erros
        );
        assert!(existe(&h, velha));
        assert_eq!(h.doc.entities().count(), 1, "algo foi desenhado");
        assert!(!h.sujo, "nada mudou");
        assert_eq!(h.eventos.last().map(String::as_str), Some("end"));
    }

    #[test]
    fn entidade_recusada_apaga_as_criadas_e_fecha_o_grupo() {
        let mut h = host_com_projeto("50", "");
        h.recusa_entidades = true;
        executar(&mut h);
        assert!(
            h.erros
                .iter()
                .any(|e| e.contains("o desenho não aceitou")
                    && e.contains("rode de novo ou desfaça")),
            "{:?}",
            h.erros
        );
        assert_eq!(h.doc.entities().count(), 0);
        assert!(!h.sujo, "nada mudou");
        assert_eq!(h.eventos.last().map(String::as_str), Some("end"));
    }

    #[test]
    fn recusa_no_meio_apaga_as_criadas_antes_de_sair() {
        // As quatro primeiras são aceitas; a partir da quinta o desenho recusa. As quatro saem.
        let mut h = host_com_projeto("50", "");
        h.recusa_a_partir_de = Some(5);
        executar(&mut h);
        assert!(
            h.erros
                .iter()
                .any(|e| e.contains("o desenho não aceitou")
                    && e.contains("rode de novo ou desfaça")),
            "{:?}",
            h.erros
        );
        assert_eq!(h.doc.entities().count(), 0, "ficou entidade da rodada");
        assert!(h.sujo, "4 criadas e apagadas");
        assert_eq!(h.eventos.last().map(String::as_str), Some("end"));
    }

    #[test]
    fn lote_que_volta_vazio_conta_como_recusado() {
        let mut h = host_com_projeto("50", "");
        h.lote_vazio = true;
        executar(&mut h);
        assert!(
            h.erros.iter().any(|e| e.contains("o desenho não aceitou")),
            "{:?}",
            h.erros
        );
        assert_eq!(h.doc.entities().count(), 0);
        assert!(!h.sujo, "nada mudou");
        assert_eq!(h.eventos.last().map(String::as_str), Some("end"));
    }

    #[test]
    fn remocao_que_volta_vazia_e_falha_ao_apagar() {
        let mut h = host_com_projeto("50", "");
        let velha = marcar(&mut h, "CANAL_PE");
        h.remocao_vazia = true;
        executar(&mut h);
        assert!(
            h.erros
                .iter()
                .any(|e| e.contains("não foi possível apagar")),
            "{:?}",
            h.erros
        );
        assert!(existe(&h, velha), "a anterior não devia ter saído");
        assert!(h.sujo, "resposta curta: pode ter apagado");
        assert_eq!(h.eventos.last().map(String::as_str), Some("end"));
    }

    #[test]
    fn recusa_depois_de_apagar_as_anteriores_marca_o_desenho() {
        let mut h = host_com_projeto("50", "");
        let velha = marcar(&mut h, "CANAL_PE");
        h.recusa_entidades = true; // depois do marcar, que também usa add_entity
        executar(&mut h);
        assert!(
            h.erros.iter().any(|e| e.contains("o desenho não aceitou")),
            "{:?}",
            h.erros
        );
        assert!(!existe(&h, velha), "a anterior devia ter saído");
        assert!(h.sujo, "as anteriores saíram: o desenho mudou");
        assert_eq!(h.eventos.last().map(String::as_str), Some("end"));
    }

    #[test]
    fn escavacao_nasce_desligada_e_so_na_rodada_que_cria_a_camada() {
        let mut h = host_com_projeto("50", "");
        h.cria_camadas = true;
        executar(&mut h);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert!(
            h.camadas
                .contains(&("TRS-DESVIO-ESCAVACAO".to_owned(), true)),
            "{:?}",
            h.camadas
        );
        assert!(
            h.camadas
                .contains(&("TRS-DESVIO-TERRENO-FINAL".to_owned(), true)),
            "{:?}",
            h.camadas
        );
        assert!(
            h.camadas.contains(&("TRS-DESVIO-CANAL".to_owned(), false)),
            "{:?}",
            h.camadas
        );
        assert!(
            h.infos.iter().any(|i| i
                .contains("TRS-DESVIO-ESCAVACAO (desligada); terreno final com ")
                && i.ends_with("TRS-DESVIO-TERRENO-FINAL (desligada)")),
            "{:?}",
            h.infos
        );
        // Segunda rodada: a camada já existe e a mensagem não diz (desligada).
        executar(&mut h);
        assert!(
            h.infos
                .last()
                .is_some_and(|i| i.ends_with("faces na camada TRS-DESVIO-TERRENO-FINAL")),
            "{:?}",
            h.infos
        );
        assert_eq!(h.camadas.len(), 3);
    }

    #[test]
    fn carimbos_de_estaca_levam_a_estaca_e_o_de_pe_nao() {
        let mut h = host_com_projeto("50", "");
        executar(&mut h);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        let esperado_50 = vec![
            XDataValue::String("CANAL_ESTACA".into()),
            XDataValue::Integer16(1),
            XDataValue::String("50,000".into()),
        ];
        let mut estacas = 0;
        let mut pes = 0;
        let handles: Vec<Handle> = h.doc.entities().map(|e| e.common().handle).collect();
        for handle in handles {
            let valores = h
                .read_record(handle, "TRSUL_CIVIL")
                .map(|r| r.values.clone())
                .unwrap_or_default();
            match valores.first() {
                Some(XDataValue::String(s)) if s == "CANAL_ESTACA" => {
                    estacas += 1;
                    assert_eq!(valores.len(), 3, "{valores:?}");
                    assert!(
                        valores
                            .get(2)
                            .is_some_and(|v| matches!(v, XDataValue::String(_))),
                        "{valores:?}"
                    );
                }
                Some(XDataValue::String(s)) if s == "CANAL_PE" => {
                    pes += 1;
                    assert_eq!(valores.len(), 2, "{valores:?}");
                }
                _ => {}
            }
        }
        assert_eq!(pes, 2);
        assert_eq!(estacas, 6);
        let com_50 = h
            .doc
            .entities()
            .filter(|e| {
                h.read_record(e.common().handle, "TRSUL_CIVIL")
                    .map(|r| r.values.clone())
                    .is_some_and(|v| {
                        v.first().is_some_and(
                            |c| matches!(c, XDataValue::String(s) if s == "CANAL_ESTACA"),
                        ) && v == esperado_50
                    })
            })
            .count();
        assert_eq!(com_50, 2, "linha e texto da estaca 50");
    }

    #[test]
    fn juntar_avisos_poe_os_do_corredor_antes_dos_das_pecas() {
        let corredor = vec!["c1".to_owned(), "c2".to_owned()];
        let pecas = vec!["p1".to_owned()];
        assert_eq!(
            juntar_avisos(&corredor, pecas),
            vec!["c1", "c2", "p1"],
            "a ordem é a do corredor e depois a das peças"
        );
        assert!(
            juntar_avisos(&[], Vec::new()).is_empty(),
            "sem avisos, lista vazia"
        );
        assert_eq!(
            juntar_avisos(&[], vec!["so_pecas".to_owned()]),
            vec!["so_pecas"],
            "só das peças"
        );
    }

    #[test]
    fn erro_do_calculo_leva_os_avisos_do_projeto() {
        // Sem eixo, o cálculo falha; o aviso de ponto decimal do projeto (1.000) tem de sair antes.
        let texto = format!(
            "landxml = {PLANO_XML}\nsuperficie.terreno = TERRENO\neixo = Nada\nperfil = Perfil\n\
             estacas.intervalo = 1.000\nsecao.largura_fundo = 4\nsecao.talude_solo = 1\n\
             secao.talude_aterro = 2\nsecao.talude_rocha = 0,25\n"
        );
        let mut h = host_com_texto(&texto);
        executar(&mut h);
        assert!(
            h.infos
                .iter()
                .any(|i| i.starts_with("aviso: linha ") && i.contains("lido como 1,000")),
            "{:?}",
            h.infos
        );
        assert!(
            h.erros.iter().any(|e| e.starts_with("TRS_CANALDESVIO: ")),
            "{:?}",
            h.erros
        );
        assert_eq!(h.doc.entities().count(), 0);
    }
}

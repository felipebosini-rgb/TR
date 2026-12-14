//! Comando `TRS_SECOES` (passo 4C, C5): desenha as seções transversais do canal, uma célula por
//! estaca, em grade e na escala 1:1, com a área de cada corte. Sem janela; não mexe na planta do
//! `TRS_CANALDESVIO` (só apaga as entidades `SECAO_*` que ele mesmo criou antes).

use civil_cli::{ErroCli, corredor_do_projeto_com};
use ocs_plugin_api::host::HostApi;

use crate::canal::avisos;
use crate::canal_escrita::{Camada, desenhar_em};
use crate::desenho_canal::{CONTEXTO_CANAL, ContextoDesenho, Peca, pecas_das_secoes_em};
use crate::projeto_calculo::{entrada_da_fonte, projeto_do_registro};
use crate::pulso::com_pulso;

/// Nome do comando.
pub(crate) const COMANDO: &str = "TRS_SECOES";
/// Rótulo do grupo de desfazer.
const ROTULO: &str = "TRSul: seções";

/// Executa `TRS_SECOES`. Os erros saem por `push_error`, com o prefixo do comando.
pub(crate) fn executar(host: &mut dyn HostApi) {
    executar_em(
        host,
        COMANDO,
        ROTULO,
        crate::projeto_dwg::NOME,
        None,
        &CONTEXTO_CANAL,
    );
}

/// Versão parametrizada para canal ou acesso.
pub(crate) fn executar_em(
    host: &mut dyn HostApi,
    comando: &str,
    rotulo: &str,
    registro: &str,
    marca_registro: Option<&str>,
    ctx: &ContextoDesenho,
) {
    let (projeto, fonte, avisos_do_projeto) = match projeto_do_registro(host, registro) {
        Ok(lido) => lido,
        Err(motivo) => {
            host.push_error(&format!("{comando}: {motivo}"));
            return;
        }
    };
    let para_o_fio = projeto.clone();
    let ctx_copia = *ctx;
    let calculado = com_pulso(host, "calculando o corredor", move || {
        let entrada = entrada_da_fonte(&para_o_fio, &fonte)?;
        let corredor = corredor_do_projeto_com(&para_o_fio, &entrada)?;
        let pecas: Result<Vec<Peca>, String> =
            pecas_das_secoes_em(&corredor, &para_o_fio, &ctx_copia);
        Ok::<_, ErroCli>((corredor, pecas))
    });
    let (corredor, pecas) = match calculado {
        None => {
            avisos(host, &avisos_do_projeto);
            host.push_error(&format!("{comando}: o cálculo falhou sem resposta"));
            return;
        }
        Some(Err(erro)) => {
            avisos(host, &avisos_do_projeto);
            avisos(host, &erro.avisos);
            host.push_error(&format!("{comando}: {}", erro.mensagem));
            return;
        }
        // Recusa das peças (seções acima do limite): os avisos do projeto e do corredor saem antes.
        Some(Ok((corredor, Err(motivo)))) => {
            avisos(host, &avisos_do_projeto);
            avisos(host, &corredor.avisos);
            host.push_error(&format!("{comando}: {motivo}"));
            return;
        }
        Some(Ok((corredor, Ok(pecas)))) => (corredor, pecas),
    };

    let mut todos: Vec<String> = avisos_do_projeto;
    todos.extend(corredor.avisos.iter().cloned());
    let camadas: [Camada; 1] = [(ctx.camada_secoes, false)];
    let classes = ctx.classes_secoes();
    let desenhado = match desenhar_em(
        host,
        rotulo,
        &classes,
        marca_registro,
        None,
        &pecas,
        &camadas,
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
    host.push_info(&format!(
        "{comando}: {} seções desenhadas",
        corredor.corredor.secoes().len()
    ));
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use crate::teste_host::{FakeHost, PLANO_XML, host_com_projeto, host_com_texto, marcar};
    use ocs_plugin_api::host::{Handle, XDataValue};

    fn existe(host: &FakeHost, handle: Handle) -> bool {
        host.doc.entities().any(|e| e.common().handle == handle)
    }

    fn com_classe(host: &FakeHost, classe: &str) -> usize {
        host.doc
            .entities()
            .filter(|e| {
                host.read_record(e.common().handle, "TRSUL_CIVIL")
                    .and_then(|r| r.values.first())
                    .is_some_and(|v| matches!(v, XDataValue::String(s) if s == classe))
            })
            .count()
    }

    #[test]
    fn t8_secoes_apaga_so_a_secao_e_mantem_eixo_e_canal() {
        let mut h = host_com_projeto("50", "");
        let eixo = marcar(&mut h, "EIXO");
        let face = marcar(&mut h, "SECAO_FACE");
        let pe = marcar(&mut h, "CANAL_PE");
        executar(&mut h);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert!(existe(&h, eixo), "o EIXO foi apagado");
        assert!(existe(&h, pe), "o CANAL_PE foi apagado");
        assert!(!existe(&h, face), "a SECAO_FACE anterior ficou");
        assert!(
            h.infos
                .iter()
                .any(|i| i == "TRS_SECOES: 3 seções desenhadas"),
            "{:?}",
            h.infos
        );
    }

    #[test]
    fn rodar_de_novo_nao_duplica_e_nao_toca_no_canal() {
        let mut h = host_com_projeto("50", "");
        crate::canal::executar(&mut h);
        let pe = com_classe(&h, "CANAL_PE");
        executar(&mut h);
        let total = h.doc.entities().count();
        executar(&mut h);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert_eq!(h.doc.entities().count(), total, "a segunda rodada duplicou");
        assert_eq!(com_classe(&h, "CANAL_PE"), pe);
    }

    #[test]
    fn mais_de_2000_secoes_recusa_sem_desenhar() {
        // 100 m de eixo com intervalo de 0,04 m: 2501 seções.
        let mut h = host_com_projeto("0,04", "");
        executar(&mut h);
        assert!(
            h.erros
                .iter()
                .any(|e| e.starts_with("TRS_SECOES: ") && e.contains("passam do limite de 2000")),
            "{:?}",
            h.erros
        );
        assert_eq!(h.doc.entities().count(), 0);
        assert!(h.eventos.is_empty(), "{:?}", h.eventos);
    }

    #[test]
    fn acima_do_limite_os_avisos_do_projeto_saem_antes_do_erro() {
        // 4.000 gera o aviso de ponto decimal (vem do corredor); o registro do LandXML com outro
        // tamanho gera o aviso do projeto. Com 2501 seções o comando recusa.
        let texto = format!(
            "landxml = {PLANO_XML}\nsuperficie.terreno = TERRENO\neixo = Eixo\nperfil = Perfil\n\
             estacas.intervalo = 0,04\nsecao.largura_fundo = 4.000\nsecao.talude_solo = 1\n\
             secao.talude_aterro = 2\nsecao.talude_rocha = 0,25\n"
        );
        let mut h = host_com_texto(&texto);
        let arquivo = crate::landxml_dwg::do_arquivo(std::path::Path::new(PLANO_XML)).unwrap();
        let salvo = crate::landxml_dwg::RegistroLandXml {
            tamanho: arquivo.tamanho + 1,
            ..arquivo
        };
        h.xrecords.insert(
            crate::landxml_dwg::NOME.to_owned(),
            crate::landxml_dwg::para_entradas(&salvo),
        );
        executar(&mut h);
        assert!(
            h.infos
                .iter()
                .any(|i| i.starts_with("aviso: o LandXML mudou desde a importação")),
            "{:?}",
            h.infos
        );
        assert!(
            h.erros
                .iter()
                .any(|e| e.starts_with("TRS_SECOES: ") && e.contains("passam do limite de 2000")),
            "{:?}",
            h.erros
        );
        assert!(
            h.infos
                .iter()
                .any(|i| i.starts_with("aviso: linha ") && i.contains("lido como 4,000")),
            "{:?}",
            h.infos
        );
        assert_eq!(h.doc.entities().count(), 0);
    }

    #[test]
    fn hachura_recusada_vira_aviso_e_o_comando_segue() {
        let mut h = host_com_projeto(
            "50",
            "revestimento.espessura_fundo = 0,15\nrevestimento.espessura_taludes = 0,10\nrevestimento.altura = 3\nrevestimento.material = concreto\n",
        );
        h.recusa_hachura = true;
        executar(&mut h);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert!(
            h.infos
                .iter()
                .any(|i| i.starts_with("aviso: estaca E 0+0,000: hachura não desenhada")),
            "{:?}",
            h.infos
        );
        assert!(
            h.infos
                .iter()
                .any(|i| i == "TRS_SECOES: 3 seções desenhadas"),
            "{:?}",
            h.infos
        );
        assert_eq!(h.eventos.last().map(String::as_str), Some("end"));
    }
}

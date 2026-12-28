//! Comando `TRS_VOLUMES` (passo 4D, D3): volumes por semissoma e volume entre superfícies, num fio
//! com pulso. Sem janela e sem gravar no desenho: sai o CSV ao lado do DWG e o painel lateral.

use civil_cli::{Corpo, ErroCli, superficies_do_projeto_com, volumes_do_projeto_com};
#[cfg(test)]
use civil_cli::{superficies_do_projeto, volumes_do_projeto};
use ocs_plugin_api::host::HostApi;

use crate::canal::avisos;
use crate::csv_saida::{gravar_ao_lado, nome_do_desenho};
use crate::painel::{
    PAINEL_VOLUMES, estacas_do_volume, marcar_falha, mostrar, painel_volumes_em, sem_repetir,
    situacao_volumes,
};
use crate::projeto_calculo::{entrada_da_fonte, projeto_do_registro};
use crate::pulso::com_pulso;

/// Nome do comando.
pub(crate) const COMANDO: &str = "TRS_VOLUMES";

/// Executa `TRS_VOLUMES`. Erros saem por `push_error` com o prefixo do comando.
pub(crate) fn executar(host: &mut dyn HostApi) {
    executar_em(
        host,
        COMANDO,
        crate::projeto_dwg::NOME,
        PAINEL_VOLUMES,
        "TRSul: volumes",
        "volumes",
        &[],
    );
}

/// Versão parametrizada de cálculo e exibição de volumes (canal ou acesso). `ja_mostrados` são os
/// avisos que o chamador já pôs na saída; eles não se repetem aqui. Devolve `false` quando os volumes
/// não saíram (erro já dado por `push_error`).
pub(crate) fn executar_em(
    host: &mut dyn HostApi,
    comando: &str,
    registro: &str,
    painel_id: &str,
    painel_titulo: &str,
    sufixo_csv: &str,
    ja_mostrados: &[String],
) -> bool {
    // 1. Projeto para calcular.
    let (projeto, fonte, avisos_do_projeto) = match projeto_do_registro(host, registro) {
        Ok(lido) => lido,
        Err(motivo) => {
            marcar_falha(host, painel_id);
            host.push_error(&format!("{comando}: {motivo}"));
            return false;
        }
    };

    // 2. Volume e, só se ele deu certo, as superfícies, no mesmo fio com pulso.
    let para_o_fio = projeto.clone();
    let calculado = com_pulso(host, "calculando volumes", move || {
        let entrada = entrada_da_fonte(&para_o_fio, &fonte)?;
        let volume = volumes_do_projeto_com(&para_o_fio, &entrada)?;
        Ok::<(Corpo, Result<Corpo, ErroCli>), ErroCli>((
            volume,
            superficies_do_projeto_com(&para_o_fio, &entrada),
        ))
    });
    let (volume, tin) = match calculado {
        None => {
            avisos(host, &sem_ja_mostrados(&avisos_do_projeto, ja_mostrados));
            marcar_falha(host, painel_id);
            host.push_error(&format!("{comando}: o cálculo falhou sem resposta"));
            return false;
        }
        Some(Err(erro)) => {
            avisos(
                host,
                &sem_ja_mostrados(
                    &sem_repetir(&[avisos_do_projeto.as_slice(), erro.avisos.as_slice()]),
                    ja_mostrados,
                ),
            );
            marcar_falha(host, painel_id);
            host.push_error(&format!("{comando}: {}", erro.mensagem));
            return false;
        }
        Some(Ok(par)) => par,
    };

    // 3. Superfícies: falha vira aviso e o painel mostra a semissoma no lugar.
    let (tin_csv, tin_avisos): (Result<String, String>, Vec<String>) = match tin {
        Ok(corpo) => (Ok(corpo.csv), corpo.avisos),
        Err(erro) => {
            let mut lista = vec![format!(
                "volume entre superfícies não calculado: {}",
                erro.mensagem
            )];
            lista.extend(erro.avisos);
            (Err(erro.mensagem), lista)
        }
    };
    let tin_falhou = tin_csv.is_err();

    // 4. Avisos (sem o do CSV, que sai depois de gravar).
    let mut lista_avisos = sem_ja_mostrados(
        &sem_repetir(&[
            avisos_do_projeto.as_slice(),
            volume.avisos.as_slice(),
            tin_avisos.as_slice(),
        ]),
        ja_mostrados,
    );

    // 5. CSV: volume, linha em branco e superfícies (só o volume se as superfícies falharam).
    let mut conteudo = volume.csv.clone();
    if let Ok(csv) = &tin_csv {
        conteudo.push('\n');
        conteudo.push_str(csv);
    }
    let (texto_csv, aviso_csv) = gravar_ao_lado(host, sufixo_csv, &conteudo);
    let arquivo = nome_do_desenho(host);
    let situacao = situacao_volumes(&arquivo, &volume.csv, &texto_csv, tin_falhou);
    if let Some(aviso) = aviso_csv
        && !lista_avisos.contains(&aviso)
    {
        lista_avisos.push(aviso);
    }
    avisos(host, &lista_avisos);

    // 6. Painel.
    let tin_para_painel: Result<&str, &str> = match &tin_csv {
        Ok(csv) => Ok(csv.as_str()),
        Err(motivo) => Err(motivo.as_str()),
    };
    let painel = painel_volumes_em(
        painel_id,
        painel_titulo,
        comando,
        &volume.csv,
        tin_para_painel,
        &situacao,
    );
    if let Err(motivo) = mostrar(host, painel) {
        host.push_error(&format!("{comando}: {motivo}"));
        return false;
    }

    // 7. Resumo.
    let (estacas, total) = estacas_do_volume(&volume.csv);
    let primeira = estacas
        .first()
        .and_then(|l| l.first().cloned())
        .unwrap_or_default();
    let ultima = estacas
        .last()
        .and_then(|l| l.first().cloned())
        .unwrap_or_default();
    let corte = total.get(12).cloned().unwrap_or_default();
    let aterro = total.get(15).cloned().unwrap_or_default();
    host.push_info(&format!(
        "{comando}: {} estacas de {primeira} a {ultima}; corte total {corte} m³ e aterro {aterro} m³ (semissoma); painel «{painel_titulo}»",
        estacas.len()
    ));
    true
}

/// Avisos da lista que ainda não foram mostrados (os que o chamador já pôs na saída saem daqui).
fn sem_ja_mostrados(lista: &[String], ja_mostrados: &[String]) -> Vec<String> {
    lista
        .iter()
        .filter(|aviso| !ja_mostrados.contains(aviso))
        .cloned()
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes {
    use super::*;
    use crate::projeto::texto_do_desenho;
    use crate::teste_host::{FakeHost, host_com_projeto};
    use civil_cli::projeto::Projeto;
    use std::path::Path;

    #[test]
    fn v1_sem_projeto_recusa_e_marca_o_painel() {
        let mut h = FakeHost::default();
        executar(&mut h);
        assert!(
            h.erros
                .first()
                .is_some_and(|e| e.starts_with("TRS_VOLUMES: o desenho não tem projeto TRSul")),
            "{:?}",
            h.erros
        );
        assert!(h.paineis.is_empty());
        assert_eq!(h.atualizacoes.len(), 1);
        let (id, valores) = &h.atualizacoes[0];
        assert_eq!(id, PAINEL_VOLUMES);
        assert_eq!(
            valores.get("situacao"),
            Some(&ocs_plugin_api::dialog::DialogValue::Text(
                crate::painel::AVISO_FALHOU.to_owned()
            ))
        );
    }

    #[test]
    fn v2_sem_desenho_salvo_calcula_mas_nao_grava_csv() {
        let mut h = host_com_projeto("5", "");
        executar(&mut h);
        assert!(h.erros.is_empty(), "{:?}", h.erros);
        assert_eq!(h.paineis.len(), 1);
        assert_eq!(h.paineis[0].id, PAINEL_VOLUMES);
        let (_, valores) = &h.atualizacoes[0];
        assert_eq!(
            valores
                .values()
                .filter(|v| **v == ocs_plugin_api::dialog::DialogValue::Enabled(false))
                .count(),
            4
        );
        assert!(
            h.infos.iter().any(|i| i.contains("ainda não foi salvo")),
            "{:?}",
            h.infos
        );
        assert!(
            h.infos.iter().any(|i| i.starts_with("TRS_VOLUMES: ")),
            "{:?}",
            h.infos
        );
        assert!(h.eventos.is_empty(), "{:?}", h.eventos);
        assert!(!h.sujo);
    }

    #[test]
    fn v3_grava_o_csv_com_bom_ao_lado_do_desenho() {
        let pasta = std::env::temp_dir().join(format!("trsul-4d-v3-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&pasta);
        std::fs::create_dir_all(&pasta).unwrap();
        let mut h = host_com_projeto("5", "");
        h.caminho = Some(pasta.join("teste 4d.dwg"));
        executar(&mut h);
        let arquivo = pasta.join("teste 4d-volumes.csv");
        let bytes = std::fs::read(&arquivo);
        let resultado = (|| -> Result<(), String> {
            let bytes = bytes.map_err(|e| e.to_string())?;
            assert_eq!(&bytes[..3], &[0xEF, 0xBB, 0xBF]);
            let texto = String::from_utf8(bytes[3..].to_vec()).map_err(|e| e.to_string())?;
            let do_desenho = texto_do_desenho(&h)?.ok_or_else(|| "sem projeto".to_owned())?;
            let p = Projeto::ler(&do_desenho, Path::new("")).map_err(|e| e.to_string())?;
            let esperado = format!(
                "{}\n{}",
                volumes_do_projeto(&p).map_err(|e| e.to_string())?.csv,
                superficies_do_projeto(&p).map_err(|e| e.to_string())?.csv
            );
            assert_eq!(texto, esperado);
            Ok(())
        })();
        let _ = std::fs::remove_dir_all(&pasta);
        resultado.unwrap();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod testes_rev1 {
    use super::*;
    use crate::painel::AVISO_FALHOU;
    use crate::teste_host::{PLANO_XML, host_com_projeto, host_com_texto};
    use ocs_plugin_api::dialog::DialogValue;

    /// O exemplo (com rocha: corte total != corte em solo) com o `landxml` absoluto.
    fn exemplo_absoluto() -> String {
        let sint = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../civil_cli/tests/dados/sintetico.xml"
        );
        let exemplo = include_str!("../../civil_cli/exemplos/projeto-exemplo.txt");
        let mut t: String = exemplo
            .lines()
            .map(|l| {
                if l.starts_with("landxml") {
                    format!("landxml = {sint}")
                } else {
                    l.to_owned()
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        t.push('\n');
        t
    }

    #[test]
    fn r16_v_info_exata_com_a_total_do_csv() {
        let mut h = host_com_texto(&exemplo_absoluto());
        executar(&mut h);
        assert!(
            h.infos.contains(
                &"TRS_VOLUMES: 13 estacas de E 0+0,000 a E 10+2,832; corte total \
                18298,769 m³ e aterro 0,000 m³ (semissoma); painel «TRSul: volumes»"
                    .to_owned()
            ),
            "{:?}",
            h.infos
        );
    }

    #[test]
    fn r17_v_erro_do_calculo_marca_o_painel() {
        let texto = format!(
            "landxml = {PLANO_XML}\nsuperficie.terreno = TERRENO\neixo = NaoExiste\nperfil = Perfil\n\
             estacas.intervalo = 5\nsecao.largura_fundo = 4\nsecao.talude_solo = 1\n\
             secao.talude_aterro = 2\nsecao.talude_rocha = 0,25\n"
        );
        let mut h = host_com_texto(&texto);
        executar(&mut h);
        assert_eq!(h.erros.len(), 1, "{:?}", h.erros);
        assert!(h.erros[0].starts_with("TRS_VOLUMES: "), "{:?}", h.erros);
        assert!(h.paineis.is_empty());
        assert!(h.atualizacoes.iter().any(|(id, v)| id == PAINEL_VOLUMES
            && v.get("situacao") == Some(&DialogValue::Text(AVISO_FALHOU.to_owned()))));
    }

    #[test]
    fn r18_v_painel_recusado_da_erro_e_nao_da_o_resumo() {
        let mut h = host_com_projeto("5", "");
        h.recusa_painel = true;
        executar(&mut h);
        assert_eq!(
            h.erros,
            vec!["TRS_VOLUMES: a base recusou o painel «TRSul: volumes»".to_owned()]
        );
        assert!(
            !h.infos.iter().any(|i| i.starts_with("TRS_VOLUMES: ")),
            "{:?}",
            h.infos
        );
    }
}
